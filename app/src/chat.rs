//! Giao việc bằng trò chuyện (G17, `specs/G17-giao-viec-bang-tro-chuyen.md`).
//!
//! - **Nhật ký là gốc**: 1 hội thoại = `chat/CHAT-xxxx.jsonl`, mỗi tin 1 dòng JSON, chỉ ghi thêm (như phòng dự án, DEC-0031).
//!   Tin của CEO do thao tác CEO ghi ([`crate::ops::Ceo`]); tin của PM do Runner ghi sau bước guard ([`crate::runner::finalize`]).
//! - **Trạng thái tính từ tin** ([`Chat::state`]), không lưu riêng. "Đang trả lời" do web biết (lần chạy đang diễn ra).
//! - **Bản nháp**: PM kết thúc tin bằng 1 khối ```` ```yeu-cau {json} ```` ([`parse_reply`]). Chỉ CEO bấm Giao việc mới tạo REQ.

use crate::ops::NewRequest;
use crate::store::Office;
use anyhow::{Context, Result, bail};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const DIR: &str = "chat";
/// Thẻ mở khối bản nháp trong tin của PM.
pub const FENCE: &str = "```yeu-cau";
/// Loại tin.
pub const KINDS: &[&str] = &["tin", "nhap", "loi", "giao", "dong"];

/// Bản nháp yêu cầu PM đề xuất: đúng các ô của form Giao việc.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub title: String,
    #[serde(default = "medium")]
    pub priority: String,
    #[serde(default)]
    pub deadline: String,
    pub outcome: String,
    #[serde(default)]
    pub constraints: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default = "yes")]
    pub needs_plan_approval: bool,
}

fn medium() -> String {
    "medium".into()
}
fn yes() -> bool {
    true
}

impl Draft {
    pub fn to_request(&self) -> NewRequest {
        NewRequest {
            title: self.title.trim().to_string(),
            priority: self.priority.trim().to_string(),
            needs_plan_approval: self.needs_plan_approval,
            deadline: self.deadline.trim().to_string(),
            outcome: self.outcome.trim().to_string(),
            constraints: self.constraints.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect::<Vec<_>>().join("\n"),
            notes: self.notes.trim().to_string(),
        }
    }
}

/// 1 tin = 1 dòng trong `chat/CHAT-xxxx.jsonl`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// `CHAT-0001-03`
    pub id: String,
    /// `YYYY-MM-DDTHH:MM:SS`, giờ máy
    pub ts: String,
    /// `ceo`, `pm`, `system`
    pub from: String,
    /// [`KINDS`]
    pub kind: String,
    pub text: String,
    /// Lần chạy đã viết tin này (tin của PM, tin lỗi)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub run: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
    /// Bản nháp PM viết nhưng không hợp lệ: lỗi này được nhắc ở lượt sau
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub draft_error: String,
    /// Tin `giao`: REQ đã tạo
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub req: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Đang trao đổi
    Open,
    /// Đã tạo REQ
    Assigned(String),
    /// CEO đóng, không tạo REQ
    Closed,
}

#[derive(Debug, Clone, Default)]
pub struct Chat {
    pub id: String,
    pub messages: Vec<Message>,
}

impl Chat {
    pub fn rel(&self) -> String {
        rel(&self.id)
    }

    pub fn state(&self) -> State {
        for m in self.messages.iter().rev() {
            match m.kind.as_str() {
                "giao" => return State::Assigned(m.req.clone()),
                "dong" => return State::Closed,
                _ => {}
            }
        }
        State::Open
    }

    pub fn is_open(&self) -> bool {
        self.state() == State::Open
    }

    /// Số lượt trả lời của PM (cả lượt lỗi: mỗi lượt là 1 lần chạy tốn token).
    pub fn pm_turns(&self) -> u32 {
        self.messages.iter().filter(|m| m.from == "pm" || !m.run.is_empty()).count() as u32
    }

    /// Tin cuối là của CEO (hoặc lỗi): đang chờ PM trả lời.
    pub fn awaiting_pm(&self) -> bool {
        self.is_open() && self.messages.last().is_some_and(|m| m.from == "ceo" || m.kind == "loi")
    }

    /// Đợt 2: hội thoại mở, PM đã trả lời và đang chờ CEO (đếm ở thanh bên).
    pub fn awaiting_ceo(&self) -> bool {
        self.is_open() && self.messages.last().is_some_and(|m| m.from == "pm")
    }

    /// Bản nháp mới nhất, chỉ khi nó là tin cuối cùng của PM (CEO gõ tiếp thì vẫn dùng được cho tới khi PM gửi bản mới).
    pub fn last_draft(&self) -> Option<&Message> {
        self.messages.iter().rev().find(|m| m.from == "pm").filter(|m| m.kind == "nhap" && m.draft.is_some())
    }

    /// Tiêu đề hiển thị: tin đầu của CEO, 1 dòng, tối đa 80 ký tự.
    pub fn title(&self) -> String {
        let t = self.messages.iter().find(|m| m.from == "ceo").map(|m| crate::edit::one_line(&m.text)).unwrap_or_default();
        if t.chars().count() > 80 { format!("{}…", t.chars().take(80).collect::<String>()) } else { t }
    }

    pub fn started(&self) -> &str {
        self.messages.first().map_or("", |m| m.ts.as_str())
    }

    /// Mã tin tiếp theo.
    pub fn next_msg_id(&self) -> String {
        format!("{}-{:02}", self.id, self.messages.len() + 1)
    }

    /// Tin mới (chưa ghi).
    pub fn message(&self, from: &str, kind: &str, text: &str, now: NaiveDateTime) -> Message {
        Message { id: self.next_msg_id(), ts: now.format("%Y-%m-%dT%H:%M:%S").to_string(), from: from.into(), kind: kind.into(), text: text.trim().to_string(), ..Default::default() }
    }

    /// Nội dung file sau khi thêm `m` vào cuối.
    pub fn with(&self, m: &Message) -> Result<String> {
        let mut s = String::new();
        for x in self.messages.iter().chain(std::iter::once(m)) {
            s.push_str(&serde_json::to_string(x)?);
            s.push('\n');
        }
        Ok(s)
    }
}

pub fn rel(id: &str) -> String {
    format!("{DIR}/{id}.jsonl")
}

pub fn valid_id(id: &str) -> bool {
    id.strip_prefix("CHAT-").is_some_and(|n| n.len() == 4 && n.chars().all(|c| c.is_ascii_digit()))
}

/// Đọc 1 hội thoại. Dòng hỏng bị bỏ qua (file chỉ ghi thêm, dòng cuối có thể dở dang khi mất điện).
pub fn load(root: &Path, id: &str) -> Result<Chat> {
    if !valid_id(id) {
        bail!("mã hội thoại không hợp lệ: {id}");
    }
    let t = fs::read_to_string(root.join(rel(id))).with_context(|| format!("không có hội thoại {id}"))?;
    let messages = t.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str::<Message>(l).ok()).collect();
    Ok(Chat { id: id.to_string(), messages })
}

/// Mọi hội thoại, mới nhất trước.
pub fn list(root: &Path) -> Vec<Chat> {
    let mut ids: Vec<String> = fs::read_dir(root.join(DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".jsonl").map(String::from))
        .filter(|id| valid_id(id))
        .collect();
    ids.sort();
    ids.reverse();
    ids.iter().filter_map(|id| load(root, id).ok()).collect()
}

/// Mã hội thoại tiếp theo: số lớn nhất + 1.
pub fn next_id(root: &Path) -> String {
    let n = fs::read_dir(root.join(DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_string_lossy().strip_prefix("CHAT-")?.strip_suffix(".jsonl")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("CHAT-{:04}", n + 1)
}

/// Tin của PM sau khi tách bản nháp.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// Phần chữ (đã bỏ khối bản nháp)
    pub text: String,
    /// Bản nháp hợp lệ
    pub draft: Option<Draft>,
    /// Có khối bản nháp nhưng không dùng được
    pub error: String,
}

/// Tách khối ```` ```yeu-cau ```` cuối cùng khỏi tin của PM và kiểm như form Giao việc ([`NewRequest::check`]).
pub fn parse_reply(text: &str, today: &str) -> Reply {
    let text = text.replace("\r\n", "\n");
    let Some(i) = text.rfind(FENCE) else {
        return Reply { text: text.trim().to_string(), draft: None, error: String::new() };
    };
    let after = &text[i + FENCE.len()..];
    let (body, rest) = match after.find("```") {
        Some(j) => (&after[..j], &after[j + 3..]),
        None => (after, ""),
    };
    let shown = format!("{}\n{}", text[..i].trim_end(), rest.trim()).trim().to_string();
    let err = |e: String| Reply { text: shown.clone(), draft: None, error: e };
    let d: Draft = match serde_json::from_str(body.trim()) {
        Ok(d) => d,
        Err(e) => return err(format!("khối yeu-cau không phải JSON đúng mẫu ({e})")),
    };
    let errs = d.to_request().check(today);
    if !errs.is_empty() {
        return err(errs.join(" "));
    }
    Reply { text: shown, draft: Some(d), error: String::new() }
}

/// Hội thoại cho prompt: mỗi tin 1 mục `### [người] giờ`. Dài quá `max` ký tự thì giữ tin đầu và các tin cuối.
pub fn transcript(c: &Chat, max: usize) -> String {
    let item = |m: &Message| {
        let who = if m.kind == "loi" { "system".to_string() } else { m.from.clone() };
        let mut s = format!("### [{who}] {}\n{}\n", m.ts.replace('T', " ").get(..16).unwrap_or(&m.ts), m.text.trim());
        if let Some(d) = &m.draft {
            s.push_str(&format!("{FENCE}\n{}\n```\n", serde_json::to_string(d).unwrap_or_default()));
        }
        s
    };
    let all: Vec<String> = c.messages.iter().filter(|m| matches!(m.kind.as_str(), "tin" | "nhap" | "loi")).map(item).collect();
    let total: usize = all.iter().map(|s| s.chars().count()).sum();
    if total <= max || all.len() <= 2 {
        return all.join("\n");
    }
    let first = &all[0];
    let mut budget = max.saturating_sub(first.chars().count());
    let mut tail = vec![];
    for s in all[1..].iter().rev() {
        let n = s.chars().count();
        if n > budget && !tail.is_empty() {
            break;
        }
        budget = budget.saturating_sub(n);
        tail.push(s.clone());
    }
    tail.reverse();
    let skipped = all.len() - 1 - tail.len();
    let mut out = vec![first.clone()];
    if skipped > 0 {
        out.push(format!("…(đã lược {skipped} tin)\n"));
    }
    out.extend(tail);
    out.join("\n")
}

/// Phần việc của lượt `/intake` thêm vào prompt: hội thoại + lỗi bản nháp lượt trước + lượt cuối.
pub fn turn_context(c: &Chat, history_chars: usize, max_turns: u32) -> String {
    let mut s = format!("## Hội thoại {} (hệ thống nạp sẵn, theo thứ tự)\n\n{}", c.id, transcript(c, history_chars));
    if let Some(e) = c.messages.iter().rev().find(|m| m.from == "pm").map(|m| m.draft_error.as_str()).filter(|e| !e.is_empty()) {
        s.push_str(&format!("\n\n**Bản nháp trước chưa hợp lệ: {e}. Sửa lại.**"));
    }
    if c.pm_turns() + 1 >= max_turns {
        s.push_str("\n\n**Đây là lượt trả lời cuối của bạn trong hội thoại này: gửi bản nháp tốt nhất có thể, ghi rõ các giả định trong `notes`, và nói với CEO là đã hết lượt hỏi.**");
    }
    s
}

/// Giờ của tin chat (`YYYY-MM-DDTHH:MM:SS`) theo cách viết của Log (`YYYY-MM-DD HH:MM`), để xếp mốc xen giữa các tin.
pub fn minute(ts: &str) -> String {
    ts.get(..16).unwrap_or(ts).replace('T', " ")
}

/// Đợt 2 · 1 dòng Log (bảng `events`) đưa vào [`milestones`].
#[derive(Debug, Clone, Copy)]
pub struct Ev<'a> {
    /// `YYYY-MM-DD HH:MM`
    pub ts: &'a str,
    pub actor: &'a str,
    pub ref_id: &'a str,
    pub message: &'a str,
}

/// Đợt 2 · 1 mốc của yêu cầu, hiện xen giữa các tin (mục 5.2 của spec).
#[derive(Debug, Clone, PartialEq)]
pub struct Milestone {
    /// `YYYY-MM-DD HH:MM`
    pub ts: String,
    /// `plan_start`, `plan`, `ceo`, `start`, `review`, `blocked`, `undo`, `done`
    pub kind: &'static str,
    pub text: String,
    /// Đối tượng để link tới (task, dự án, REQ)
    pub ref_id: String,
}

/// Số mốc hiện sẵn; còn lại nằm trong "Xem tất cả".
pub const MILESTONES_SHOWN: usize = 30;

/// Bỏ các đoạn ` (RUN-…)` khỏi dòng Log: CEO không cần mã lần chạy ở đây.
fn strip_runs(s: &str) -> String {
    let mut out = s.to_string();
    while let Some(i) = out.find(" (RUN-") {
        match out[i..].find(')') {
            Some(j) => out.replace_range(i..i + j + 1, ""),
            None => break,
        }
    }
    out
}

/// Cắt còn `n` ký tự, thêm "…" nếu bị cắt.
pub fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n).collect::<String>().trim_end()) }
}

/// Đợt 2 · Mốc của yêu cầu `req` từ Log, theo bảng ở mục 5.2 của spec. Hàm thuần, không đọc file.
/// - `events`: dòng Log của REQ, dự án và các task của đợt, cũ trước (các dòng cùng phút giữ thứ tự này).
/// - `project`: dự án của REQ (rỗng nếu chưa có). `tasks`: mã các task của đợt. `since`: giờ giao (`YYYY-MM-DD HH:MM`), dòng cũ hơn bị bỏ.
/// - `done`: REQ đã `done`; mốc "Xong" lấy giờ dòng Log cuối của task.
pub fn milestones(events: &[Ev], req: &str, project: &str, tasks: &[&str], since: &str, done: bool) -> Vec<Milestone> {
    let mut evs: Vec<&Ev> = events.iter().filter(|e| e.ts >= since).collect();
    evs.sort_by(|a, b| a.ts.cmp(b.ts));
    let is_task = |id: &str| tasks.contains(&id);
    let mut out: Vec<Milestone> = vec![];
    let mut started: Vec<&str> = vec![];
    let mut skipped_giao = false;
    let mut last_task_ts = "";
    let m = |ts: &str, kind: &'static str, text: String, r: &str| Milestone { ts: ts.to_string(), kind, text, ref_id: r.to_string() };
    for e in evs {
        let msg = e.message.trim();
        if is_task(e.ref_id) {
            last_task_ts = last_task_ts.max(e.ts);
            match e.actor {
                "pm" if msg.starts_with("Tạo task") => {
                    // gộp theo phút: các task tạo cùng 1 phút là 1 lần lập kế hoạch
                    match out.iter_mut().rev().find(|x| x.kind == "plan" && x.ts == e.ts) {
                        Some(x) => x.text.push_str(&format!(",{}", e.ref_id)),
                        None => out.push(m(e.ts, "plan", e.ref_id.to_string(), if project.is_empty() { e.ref_id } else { project })),
                    }
                }
                "dispatcher" if msg.starts_with("Giao cho ") && !started.contains(&e.ref_id) => {
                    started.push(e.ref_id);
                    let role = strip_runs(&msg["Giao cho ".len()..]);
                    out.push(m(e.ts, "start", format!("{} bắt đầu · {}", e.ref_id, role.trim()), e.ref_id));
                }
                "reviewer" => out.push(m(e.ts, "review", cut(&format!("{} · Reviewer: {}", e.ref_id, strip_runs(msg)), 120), e.ref_id)),
                "dispatcher" if msg.starts_with("Chặn task") => {
                    let why = msg.trim_start_matches("Chặn task").trim_start_matches(':').trim();
                    out.push(m(e.ts, "blocked", cut(&format!("{} bị chặn: {}", e.ref_id, strip_runs(why)), 160), e.ref_id));
                }
                "system" if msg.starts_with(crate::checks::BLOCK_LOG) => {
                    out.push(m(e.ts, "blocked", cut(&format!("{} bị chặn: {}", e.ref_id, strip_runs(msg)), 160), e.ref_id));
                }
                "dispatcher" if msg.starts_with("Hoàn tác") => out.push(m(e.ts, "undo", format!("{}: {}", e.ref_id, strip_runs(msg)), e.ref_id)),
                _ => {}
            }
        } else if e.ref_id == req {
            match e.actor {
                "dispatcher" if msg.starts_with("Giao PM lập kế hoạch") => out.push(m(e.ts, "plan_start", "PM đang lập kế hoạch".into(), req)),
                "ceo" if !skipped_giao && msg.starts_with("Giao việc") => skipped_giao = true,
                "ceo" => out.push(m(e.ts, "ceo", format!("CEO: {}", strip_runs(msg)), req)),
                "dispatcher" if msg.starts_with("Hoàn tác") => out.push(m(e.ts, "undo", cut(&strip_runs(msg), 200), req)),
                _ => {}
            }
        } else if e.actor == "dispatcher" && msg.starts_with("Hoàn tác") {
            // dự án của REQ
            out.push(m(e.ts, "undo", format!("{}: {}", e.ref_id, strip_runs(msg)), e.ref_id));
        }
    }
    for x in out.iter_mut().filter(|x| x.kind == "plan") {
        let n = x.text.split(',').count();
        x.text = if project.is_empty() { format!("PM lập kế hoạch: {n} việc") } else { format!("PM lập kế hoạch: {project}, {n} việc") };
    }
    if done {
        let ts = if last_task_ts.is_empty() { out.last().map(|x| x.ts.clone()).unwrap_or_else(|| since.to_string()) } else { last_task_ts.to_string() };
        out.push(m(&ts, "done", "Yêu cầu đã xong".into(), req));
    }
    out
}

/// Hồ sơ thêm cho lượt `/intake`: 10 yêu cầu gần nhất (để PM biết CEO đã giao gì).
pub fn recent_requests(o: &Office) -> Option<String> {
    let mut rs: Vec<&crate::model::Request> = o.requests.iter().collect();
    if rs.is_empty() {
        return None;
    }
    rs.sort_by(|a, b| b.id.cmp(&a.id));
    rs.truncate(10);
    let mut s = String::from("## Yêu cầu gần đây (hệ thống nạp sẵn)\n\n| Mã | Tên | Trạng thái | Dự án |\n|---|---|---|---|\n");
    for r in rs {
        s.push_str(&format!("| {} | {} | {} | {} |\n", r.id, crate::edit::one_line(&r.title), r.status.as_str(), if r.project.is_empty() { "—" } else { &r.project }));
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-12-22 17:05:00", "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn chat(msgs: &[(&str, &str, &str)]) -> Chat {
        let mut c = Chat { id: "CHAT-0001".into(), messages: vec![] };
        for (from, kind, text) in msgs {
            let m = c.message(from, kind, text, now());
            c.messages.push(m);
        }
        c
    }

    const OK: &str = r#"{"title":"Landing page khoá học","priority":"high","deadline":"","outcome":"1 trang HTML","constraints":["Tiếng Việt"," "],"notes":"Giả định: không cần form","needs_plan_approval":true}"#;

    #[test]
    fn draft_parsed_and_removed_from_text() {
        let r = parse_reply(&format!("Tôi hiểu thế này.\n\n```yeu-cau\n{OK}\n```\n"), "2026-12-22");
        assert_eq!(r.error, "");
        assert_eq!(r.text, "Tôi hiểu thế này.");
        let d = r.draft.unwrap();
        assert_eq!((d.title.as_str(), d.priority.as_str()), ("Landing page khoá học", "high"));
        assert_eq!(d.to_request().constraints, "Tiếng Việt");
    }

    #[test]
    fn no_draft_is_plain_message() {
        let r = parse_reply("1. Cho ai dùng?\n2. Hạn khi nào?", "2026-12-22");
        assert_eq!((r.draft, r.error.as_str()), (None, ""));
        assert!(r.text.starts_with("1. Cho ai"));
    }

    #[test]
    fn bad_drafts_report_error() {
        let bad_json = parse_reply("x\n```yeu-cau\n{title: 1}\n```", "2026-12-22");
        assert!(bad_json.draft.is_none() && bad_json.error.contains("JSON"), "{bad_json:?}");
        assert_eq!(bad_json.text, "x");
        let no_outcome = parse_reply("```yeu-cau\n{\"title\":\"a\",\"outcome\":\" \"}\n```", "2026-12-22");
        assert!(no_outcome.error.contains("kết quả mong muốn"), "{no_outcome:?}");
        let past = parse_reply("```yeu-cau\n{\"title\":\"a\",\"outcome\":\"b\",\"deadline\":\"2026-12-01\"}\n```", "2026-12-22");
        assert!(past.error.contains("Hạn đã qua"), "{past:?}");
        let prio = parse_reply("```yeu-cau\n{\"title\":\"a\",\"outcome\":\"b\",\"priority\":\"gấp\"}\n```", "2026-12-22");
        assert!(prio.error.contains("ưu tiên"), "{prio:?}");
    }

    #[test]
    fn last_block_wins() {
        let r = parse_reply(&format!("```yeu-cau\n{{\"title\":\"cũ\",\"outcome\":\"x\"}}\n```\nSửa lại:\n```yeu-cau\n{OK}\n```"), "2026-12-22");
        assert_eq!(r.draft.unwrap().title, "Landing page khoá học");
    }

    #[test]
    fn defaults_when_fields_missing() {
        let r = parse_reply("```yeu-cau\n{\"title\":\"a\",\"outcome\":\"b\"}\n```", "2026-12-22");
        let d = r.draft.unwrap();
        assert_eq!((d.priority.as_str(), d.needs_plan_approval), ("medium", true));
    }

    #[test]
    fn state_and_turns() {
        let mut c = chat(&[("ceo", "tin", "Làm landing page"), ("pm", "tin", "Cho ai?")]);
        assert_eq!(c.state(), State::Open);
        assert_eq!(c.pm_turns(), 1);
        assert!(!c.awaiting_pm());
        c.messages.push(c.message("ceo", "tin", "Học viên", now()));
        assert!(c.awaiting_pm());
        assert_eq!(c.next_msg_id(), "CHAT-0001-04");
        let mut g = c.message("system", "giao", "Đã tạo REQ-0042", now());
        g.req = "REQ-0042".into();
        c.messages.push(g);
        assert_eq!(c.state(), State::Assigned("REQ-0042".into()));
        assert!(!c.awaiting_pm());
    }

    #[test]
    fn last_draft_only_if_latest_pm_message() {
        let mut c = chat(&[("ceo", "tin", "a")]);
        let mut d = c.message("pm", "nhap", "nháp", now());
        d.draft = Some(Draft { title: "a".into(), outcome: "b".into(), ..Default::default() });
        c.messages.push(d);
        c.messages.push(c.message("ceo", "tin", "sửa hạn", now()));
        assert_eq!(c.last_draft().map(|m| m.id.as_str()), Some("CHAT-0001-02"), "CEO gõ tiếp: thẻ vẫn dùng được");
        c.messages.push(c.message("pm", "tin", "Hạn ngày nào?", now()));
        assert!(c.last_draft().is_none(), "PM đã trả lời tin khác: thẻ cũ hết hiệu lực");
    }

    #[test]
    fn transcript_keeps_first_and_last() {
        let long = "x".repeat(300);
        let msgs: Vec<(&str, &str, &str)> = (0..10).map(|i| (if i % 2 == 0 { "ceo" } else { "pm" }, "tin", long.as_str())).collect();
        let mut c = chat(&msgs);
        c.messages[0].text = "ĐẦU TIÊN".into();
        c.messages[9].text = "CUỐI CÙNG".into();
        let t = transcript(&c, 1000);
        assert!(t.starts_with("### [ceo] 2026-12-22 17:05\nĐẦU TIÊN"), "{t}");
        assert!(t.contains("CUỐI CÙNG") && t.contains("…(đã lược"), "{t}");
        assert!(t.chars().count() < 1400, "{}", t.chars().count());
        let full = transcript(&c, 100_000);
        assert!(!full.contains("đã lược"));
        assert_eq!(full.matches("### [").count(), 10);
    }

    #[test]
    fn turn_context_mentions_error_and_last_turn() {
        let mut c = chat(&[("ceo", "tin", "a")]);
        let mut p = c.message("pm", "tin", "x", now());
        p.draft_error = "Hạn đã qua.".into();
        c.messages.push(p);
        c.messages.push(c.message("ceo", "tin", "ok", now()));
        let s = turn_context(&c, 10_000, 2);
        assert!(s.contains("Bản nháp trước chưa hợp lệ: Hạn đã qua."), "{s}");
        assert!(s.contains("lượt trả lời cuối"), "{s}");
        assert!(!turn_context(&c, 10_000, 8).contains("lượt trả lời cuối"));
    }

    #[test]
    fn roundtrip_file() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert_eq!(next_id(root), "CHAT-0001");
        let c = Chat { id: "CHAT-0001".into(), messages: vec![] };
        let m = c.message("ceo", "tin", "Xin chào", now());
        fs::create_dir_all(root.join(DIR)).unwrap();
        fs::write(root.join(c.rel()), c.with(&m).unwrap() + "{hỏng\n").unwrap();
        let back = load(root, "CHAT-0001").unwrap();
        assert_eq!(back.messages, vec![m]);
        assert_eq!(next_id(root), "CHAT-0002");
        assert_eq!(list(root).len(), 1);
        assert!(load(root, "../vo").is_err());
    }

    /// Log thật của REQ-0010, P-011 và T-0025 (office 22/12/2026), dạng `(ts, actor, ref, message)`.
    const REAL: &[(&str, &str, &str, &str)] = &[
        ("2026-12-22 12:26", "ceo", "REQ-0010", "Giao việc"),
        ("2026-12-22 12:27", "dispatcher", "REQ-0010", "Giao PM lập kế hoạch (RUN-20261222-122704)"),
        ("2026-12-22 12:27", "dispatcher", "REQ-0010", "Hoàn tác 4 file vì agent vi phạm quy trình: ghi ngoài phạm vi: sửa knowledge/products.md (RUN-20261222-122704)"),
        ("2026-12-22 12:28", "ceo", "REQ-0010", "Khôi phục kế hoạch P-011 của RUN-20261222-122704 từ thư mục .reverted: PM không vi phạm"),
        ("2026-12-22 12:29", "ceo", "REQ-0010", "Duyệt kế hoạch (DEC-0047)"),
        ("2026-12-22 12:28", "pm", "P-011", "Lập kế hoạch từ REQ-0010"),
        ("2026-12-22 12:29", "ceo", "P-011", "Duyệt kế hoạch (DEC-0047), bắt đầu dự án"),
        ("2026-12-22 12:30", "reviewer", "P-011", "Duyệt T-0025, mọi task đã done. Dự án xong (RUN-20261222-123015)"),
        ("2026-12-22 12:28", "pm", "T-0025", "Tạo task"),
        ("2026-12-22 12:29", "dispatcher", "T-0025", "Giao cho product (RUN-20261222-122908)"),
        ("2026-12-22 12:29", "product", "T-0025", "Bắt đầu (RUN-20261222-122908)"),
        ("2026-12-22 12:29", "product", "T-0025", "Xong: tạo outputs/T-0025/spec.md (1351 từ theo wc -w, 3 US, 12 edge case). Chuyển review"),
        ("2026-12-22 12:30", "dispatcher", "T-0025", "Giao Reviewer kiểm duyệt (RUN-20261222-123015)"),
        ("2026-12-22 12:30", "reviewer", "T-0025", "Duyệt (RUN-20261222-123015): đạt cả 5 tiêu chí và các Tiêu chí duyệt của product/software, wc -w = 1351"),
        ("2026-12-22 12:31", "system", "T-0025", "Đề xuất: không có"),
    ];

    fn evs(rows: &[(&'static str, &'static str, &'static str, &'static str)]) -> Vec<Ev<'static>> {
        rows.iter().map(|&(ts, actor, ref_id, message)| Ev { ts, actor, ref_id, message }).collect()
    }

    #[test]
    fn milestones_from_real_log() {
        let e = evs(REAL);
        let ms = milestones(&e, "REQ-0010", "P-011", &["T-0025"], "2026-12-22 12:26", true);
        let got: Vec<(&str, &str)> = ms.iter().map(|m| (m.kind, m.text.as_str())).collect();
        assert_eq!(
            got,
            vec![
                ("plan_start", "PM đang lập kế hoạch"),
                ("undo", "Hoàn tác 4 file vì agent vi phạm quy trình: ghi ngoài phạm vi: sửa knowledge/products.md"),
                ("ceo", "CEO: Khôi phục kế hoạch P-011 của RUN-20261222-122704 từ thư mục .reverted: PM không vi phạm"),
                ("plan", "PM lập kế hoạch: P-011, 1 việc"),
                ("ceo", "CEO: Duyệt kế hoạch (DEC-0047)"),
                ("start", "T-0025 bắt đầu · product"),
                ("review", "T-0025 · Reviewer: Duyệt: đạt cả 5 tiêu chí và các Tiêu chí duyệt của product/software, wc -w = 1351"),
                ("done", "Yêu cầu đã xong"),
            ]
        );
        assert_eq!(ms[3].ref_id, "P-011");
        assert_eq!(ms.last().unwrap().ts, "2026-12-22 12:31", "giờ xong = dòng Log cuối của task");
    }

    #[test]
    fn milestones_group_block_cut_and_since() {
        let long = "x".repeat(300);
        let rows: Vec<(&str, &str, &str, &str)> = vec![
            ("2026-12-22 08:00", "dispatcher", "T-0001", "Giao cho coder (RUN-0)"), // trước lúc giao: bỏ
            ("2026-12-22 09:00", "pm", "T-0001", "Tạo task"),
            ("2026-12-22 09:00", "pm", "T-0002", "Tạo task"),
            ("2026-12-22 09:05", "pm", "T-0003", "Tạo task"),
            ("2026-12-22 09:10", "dispatcher", "T-0001", "Giao cho coder (RUN-1)"),
            ("2026-12-22 09:20", "dispatcher", "T-0001", "Giao cho coder (RUN-2)"), // lần 2: bỏ
            ("2026-12-22 09:21", "dispatcher", "T-0001", "Giao Reviewer kiểm duyệt (RUN-3)"),
            ("2026-12-22 09:22", "reviewer", "T-0001", Box::leak(format!("Trả lại: {long}").into_boxed_str())),
            ("2026-12-22 09:30", "system", "T-0002", "Kiểm tra máy: chặn task (lần 3/3): cargo test đỏ"),
            ("2026-12-22 09:31", "dispatcher", "T-0003", "Chặn task: hết ngân sách (RUN-4)"),
            ("2026-12-22 09:32", "writer", "T-0003", "Xong"),
            ("2026-12-22 09:40", "dispatcher", "T-0009", "Giao cho coder (RUN-5)"), // task đợt khác: bỏ
        ];
        let ms = milestones(&evs(&rows), "REQ-0001", "", &["T-0001", "T-0002", "T-0003"], "2026-12-22 09:00", false);
        let kinds: Vec<&str> = ms.iter().map(|m| m.kind).collect();
        assert_eq!(kinds, vec!["plan", "plan", "start", "review", "blocked", "blocked"]);
        assert_eq!(ms[0].text, "PM lập kế hoạch: 2 việc");
        assert_eq!(ms[1].text, "PM lập kế hoạch: 1 việc");
        assert!(ms[3].text.chars().count() <= 121 && ms[3].text.ends_with('…'), "{}", ms[3].text);
        assert_eq!(ms[4].text, "T-0002 bị chặn: Kiểm tra máy: chặn task (lần 3/3): cargo test đỏ");
        assert_eq!(ms[5].text, "T-0003 bị chặn: hết ngân sách");
        assert_eq!(ms[5].ref_id, "T-0003");
        assert_eq!(minute("2026-12-22T09:05:41"), "2026-12-22 09:05");
    }
}
