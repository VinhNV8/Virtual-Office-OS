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
}
