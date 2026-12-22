//! Phòng dự án (G9.2): tin nhắn giữa các nhân viên AI, CEO và hệ thống. Xem `specs/G9-trao-doi-giua-nhan-vien.md`.
//!
//! - **Nhật ký là gốc** (DEC-0031, cách B): mỗi tin 1 dòng JSON, chỉ ghi thêm. Agent ghi qua `vo mcp` vào
//!   `runs/<tháng>/RUN-….room.jsonl` của lần chạy đó; CEO vào `room/ceo-<tháng>.jsonl`; hệ thống vào `room/system-<tháng>.jsonl`.
//!   Mỗi người ghi file riêng, nên chạy song song không ghi đè nhau. SQLite chỉ là index ([`crate::index`]).
//! - **Trạng thái chủ đề** tính từ tin nhắn ([`threads`]), không lưu riêng.
//! - **Luật gửi** ([`check_post`]) kiểm tra ngay lúc gửi; sai thì trả lỗi để agent tự sửa, không ghi gì.

use crate::config::RoomCfg;
use crate::model::{Issue, TaskStatus};
use crate::store::Office;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::Path;

/// Loại tin (spec 5.4).
pub const KINDS: &[&str] = &["hoi", "tra_loi", "de_xuat_task", "quyet_dinh", "thong_bao"];
/// Tên đặc biệt trong `to` (ngoài mã task `T-xxxx`).
pub const TARGETS: &[&str] = &["pm", "all", "ceo"];
/// Người gửi không phải agent: không tính vào trần tin của agent.
pub const NON_AGENTS: &[&str] = &["ceo", "system"];
/// Giới hạn độ dài.
pub const MAX_TEXT: usize = 1500;
pub const MAX_TITLE: usize = 120;

/// 1 tin nhắn = 1 dòng trong nhật ký.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    /// `YYYY-MM-DDTHH:MM:SS`, giờ máy
    pub ts: String,
    pub thread: String,
    /// Chỉ tin mở chủ đề có tiêu đề
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub project: String,
    /// Task liên quan
    #[serde(default)]
    pub task: String,
    /// Vai trò người gửi, hoặc `ceo`, `system`. Rust điền, agent không tự khai
    pub from: String,
    /// Gửi với tư cách người làm task nào (rỗng với PM, CEO, hệ thống)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub as_task: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub run: String,
    #[serde(default)]
    pub to: Vec<String>,
    pub kind: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fallback: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub new_tasks: Vec<String>,
    /// File nhật ký (tương đối từ office/) và số dòng: để báo lỗi
    #[serde(skip)]
    pub path: String,
    #[serde(skip)]
    pub line: usize,
}

impl Message {
    /// "Ai đang nói", cùng cách gọi với `to`: `pm`, `ceo`, `system`, `reviewer`, hoặc mã task của người làm.
    pub fn speaker(&self) -> String {
        speaker(&self.from, &self.as_task)
    }
    pub fn is_agent(&self) -> bool {
        !NON_AGENTS.contains(&self.from.as_str())
    }
}

pub fn speaker(from: &str, as_task: &str) -> String {
    if matches!(from, "pm" | "ceo" | "system" | "reviewer") || as_task.is_empty() { from.to_string() } else { as_task.to_string() }
}

// ---------- Đọc nhật ký ----------

/// Nhật ký của 1 lần chạy: `runs/<tháng>/RUN-….room.jsonl`.
pub fn run_journal(run_id: &str) -> String {
    let d = run_id.trim_start_matches("RUN-");
    format!("runs/{}-{}/{run_id}.room.jsonl", d.get(..4).unwrap_or("0000"), d.get(4..6).unwrap_or("00"))
}

/// Nhật ký của CEO hoặc hệ thống trong tháng `YYYY-MM`.
pub fn shared_journal(who: &str, month: &str) -> String {
    format!("room/{who}-{month}.jsonl")
}

/// Mọi file nhật ký trong office/ (tương đối), theo thứ tự tên.
pub fn journal_files(root: &Path) -> Vec<String> {
    let mut out = vec![];
    for dir in ["runs", "room"] {
        let d = root.join(dir);
        if !d.is_dir() {
            continue;
        }
        for e in walkdir::WalkDir::new(&d).sort_by_file_name().into_iter().flatten() {
            let n = e.file_name().to_string_lossy();
            let ok = if dir == "runs" { n.starts_with("RUN-") && n.ends_with(".room.jsonl") } else { n.ends_with(".jsonl") };
            if ok && e.file_type().is_file() {
                out.push(e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out
}

/// Đọc mọi nhật ký. Dòng hỏng thì ghi lỗi (đúng file, dòng) vào `issues` và bỏ qua. Kết quả xếp theo giờ rồi mã.
pub fn load(root: &Path, issues: &mut Vec<Issue>) -> Vec<Message> {
    let mut out = vec![];
    for rel in journal_files(root) {
        let text = match fs::read_to_string(root.join(&rel)) {
            Ok(t) => t,
            Err(e) => {
                issues.push(Issue::error(&rel, 1, format!("không đọc được: {e}")));
                continue;
            }
        };
        for (i, l) in text.lines().enumerate() {
            let l = l.trim().trim_start_matches('\u{feff}');
            if l.is_empty() {
                continue;
            }
            match serde_json::from_str::<Message>(l) {
                Ok(mut m) => {
                    m.path = rel.clone();
                    m.line = i + 1;
                    out.push(m);
                }
                Err(e) => issues.push(Issue::error(&rel, i + 1, format!("tin nhắn lỗi (JSON): {e}"))),
            }
        }
    }
    // Theo giờ; cùng giây thì giữ thứ tự đọc (trong 1 file là thứ tự ghi)
    out.sort_by(|a, b| a.ts.cmp(&b.ts));
    out
}

// ---------- Chủ đề ----------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Thread {
    pub id: String,
    pub title: String,
    pub project: String,
    /// Task của tin mở chủ đề
    pub task: String,
    /// Người mở chủ đề ([`Message::speaker`]) và vai trò
    pub opened_by: String,
    pub opened_from: String,
    pub opened: String,
    pub last: String,
    /// Chỉ số các tin trong `Office::messages`, theo thời gian
    pub messages: Vec<usize>,
    /// Đang chờ ai trả lời (`pm`, `T-xxxx`, `ceo`), theo thứ tự được hỏi
    pub waiting_on: Vec<String>,
    /// Câu hỏi chưa có trả lời: (người hỏi, người được hỏi, thời điểm hỏi), mỗi cặp 1 lần (câu hỏi cuối)
    pub pending: Vec<(String, String, String)>,
    /// Có `quyet_dinh`, hoặc task của chủ đề đã xong/huỷ
    pub closed: bool,
    /// Số tin của agent (không tính CEO, hệ thống)
    pub agent_messages: usize,
}

impl Thread {
    pub fn is_open(&self) -> bool {
        !self.closed
    }
    /// Đang chờ người này trả lời
    pub fn waits_for(&self, who: &str) -> bool {
        !self.closed && self.waiting_on.iter().any(|w| w == who)
    }
}

/// Chủ đề tính từ tin nhắn. Thứ tự: chủ đề mở trước đứng trước.
pub fn threads(o: &Office) -> Vec<Thread> {
    let mut out: Vec<Thread> = vec![];
    for (i, m) in o.messages.iter().enumerate() {
        let t = match out.iter_mut().find(|t| t.id == m.thread) {
            Some(t) => t,
            None => {
                out.push(Thread {
                    id: m.thread.clone(),
                    title: m.title.clone(),
                    project: m.project.clone(),
                    task: m.task.clone(),
                    opened_by: m.speaker(),
                    opened_from: m.from.clone(),
                    opened: m.ts.clone(),
                    ..Default::default()
                });
                out.last_mut().unwrap()
            }
        };
        // Tin có `title` là tin mở chủ đề, kể cả khi cùng giây với tin trả lời ở file khác
        if t.title.is_empty() && !m.title.is_empty() {
            (t.title, t.task, t.opened_by, t.opened_from, t.opened) = (m.title.clone(), m.task.clone(), m.speaker(), m.from.clone(), m.ts.clone());
        }
        t.messages.push(i);
        t.last = m.ts.clone();
        if m.is_agent() {
            t.agent_messages += 1;
        }
        if m.kind == "quyet_dinh" {
            t.closed = true;
        }
    }
    for t in &mut out {
        let ms: Vec<&Message> = t.messages.iter().map(|&i| &o.messages[i]).collect();
        for (k, m) in ms.iter().enumerate() {
            if !matches!(m.kind.as_str(), "hoi" | "de_xuat_task") {
                continue;
            }
            for who in m.to.iter().filter(|w| *w != "all") {
                // CEO nhắn sau câu hỏi = đã trả lời thay mọi người (CEO chốt)
                let answered = ms[k + 1..].iter().any(|x| x.speaker() == *who || x.from == "ceo");
                if answered {
                    continue;
                }
                if !t.waiting_on.contains(who) {
                    t.waiting_on.push(who.clone());
                }
                let asker = m.speaker();
                t.pending.retain(|(a, w, _)| !(a == &asker && w == who));
                t.pending.push((asker, who.clone(), m.ts.clone()));
            }
        }
        // Tin gửi @ceo (trả lời, thông báo, cả tin của hệ thống) mà CEO chưa nhắn gì sau đó: chờ CEO đọc và chốt.
        // Gặp thật 22/12/2026: PM trả lời "giọng văn là quyết định của CEO" cho T-0018 và @ceo; task xong làm chủ đề
        // đóng, CEO không còn ô nhắn.
        let last_ceo = ms.iter().rposition(|m| m.from == "ceo");
        let to_ceo = ms.iter().enumerate().any(|(k, m)| m.from != "ceo" && m.to.iter().any(|w| w == "ceo") && last_ceo.is_none_or(|c| k > c));
        if to_ceo && !t.waiting_on.iter().any(|w| w == "ceo") {
            t.waiting_on.push("ceo".into());
        }
        if o.tasks.iter().any(|x| x.id == t.task && matches!(x.status, TaskStatus::Done | TaskStatus::Cancelled)) {
            if to_ceo && !t.closed {
                // Task xong: hết chờ đồng nghiệp, chỉ còn chờ CEO. CEO nhắn (hoặc quyết định) thì chủ đề đóng
                t.waiting_on.retain(|w| w == "ceo");
                t.pending.retain(|(_, w, _)| w == "ceo");
            } else {
                t.closed = true;
            }
        }
    }
    out
}

// ---------- Dùng cho Runner, Dispatcher (G9.3) ----------

/// Các chủ đề đang chặn task `task`: còn câu hỏi của người làm task đó (`T-xxxx`) chưa ai trả lời.
pub fn blocking<'a>(all: &'a [Thread], task: &str) -> Vec<&'a Thread> {
    all.iter().filter(|t| t.is_open() && t.pending.iter().any(|(a, _, _)| a == task)).collect()
}

/// Chủ đề có dính tới task `task`: mở từ task đó, hoặc có tin của / gửi cho / về task đó.
pub fn linked(o: &Office, t: &Thread, task: &str) -> bool {
    t.task == task || t.messages.iter().map(|&i| &o.messages[i]).any(|m| m.task == task || m.as_task == task || m.to.iter().any(|x| x == task))
}

/// Số tin `who` (`pm`, `T-xxxx`) đã gửi trong chủ đề.
pub fn replies(o: &Office, t: &Thread, who: &str) -> usize {
    t.messages.iter().filter(|&&i| o.messages[i].speaker() == who).count()
}

/// Các `quyet_dinh` gần nhất (tối đa `n`) của dự án, cũ trước mới sau.
pub fn decisions<'a>(o: &'a Office, project: &str, n: usize) -> Vec<&'a Message> {
    let v: Vec<&Message> = o.messages.iter().filter(|m| m.project == project && m.kind == "quyet_dinh").collect();
    v[v.len().saturating_sub(n)..].to_vec()
}

/// Hệ thống nhắn vào chủ đề có sẵn (vd báo `@ceo` khi lượt trả lời không có kết quả). Ghi `room/system-<tháng>.jsonl`.
/// Không qua [`check_post`] (hệ thống không bị luật của agent). Trả đường dẫn file đã ghi.
pub fn system_post(o: &Office, thread: &Thread, to: &[&str], kind: &str, text: &str, now: chrono::NaiveDateTime) -> std::io::Result<String> {
    let base = format!("SYS-{}", now.format("%Y%m%d-%H%M%S"));
    let n = o.messages.iter().filter(|m| m.id.starts_with(&format!("{base}-m"))).count() + 1;
    let m = Message {
        id: format!("{base}-m{n}"),
        ts: now.format("%Y-%m-%dT%H:%M:%S").to_string(),
        thread: thread.id.clone(),
        project: thread.project.clone(),
        task: thread.task.clone(),
        from: "system".into(),
        to: to.iter().map(|s| s.to_string()).collect(),
        kind: kind.into(),
        text: text.chars().take(MAX_TEXT).collect(),
        ..Default::default()
    };
    let rel = shared_journal("system", &now.format("%Y-%m").to_string());
    append(&o.root, &rel, &m)?;
    Ok(rel)
}

// ---------- Gửi tin ----------

/// Người gửi. Agent: lấy từ tham số tiến trình `vo mcp` (Runner truyền), không lấy từ nội dung agent gửi.
#[derive(Debug, Clone, Default)]
pub struct Poster {
    /// Vai trò (`writer`, `pm`...), hoặc `ceo`
    pub from: String,
    /// Task của lần chạy (rỗng với CEO)
    pub task: String,
    /// Mã lần chạy (agent) hoặc gốc mã cho CEO (`CEO-20261221-153000`)
    pub base: String,
    pub run: String,
}

impl Poster {
    pub fn agent(from: &str, task: &str, run: &str) -> Poster {
        Poster { from: from.into(), task: task.into(), base: run.into(), run: run.into() }
    }
    pub fn ceo(now: chrono::NaiveDateTime) -> Poster {
        Poster { from: "ceo".into(), base: format!("CEO-{}", now.format("%Y%m%d-%H%M%S")), ..Default::default() }
    }
    /// Với tư cách người làm task nào (PM, CEO, Reviewer: không có)
    pub fn as_task(&self) -> String {
        if matches!(self.from.as_str(), "pm" | "ceo" | "system" | "reviewer") { String::new() } else { self.task.clone() }
    }
    pub fn speaker(&self) -> String {
        speaker(&self.from, &self.as_task())
    }
    /// File nhật ký người này ghi vào.
    pub fn journal(&self, now: chrono::NaiveDateTime) -> String {
        if self.run.is_empty() { shared_journal(&self.from, &now.format("%Y-%m").to_string()) } else { run_journal(&self.run) }
    }
}

/// Nội dung agent (hoặc CEO) muốn gửi, chưa kiểm tra.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PostInput {
    pub thread: String,
    pub title: String,
    #[serde(deserialize_with = "one_or_many")]
    pub to: Vec<String>,
    pub kind: String,
    pub text: String,
    pub task: String,
    #[serde(deserialize_with = "one_or_many")]
    pub seen: Vec<String>,
    pub fallback: String,
    #[serde(deserialize_with = "one_or_many")]
    pub new_tasks: Vec<String>,
}

/// Nhận cả `"pm"` lẫn `["pm"]` (model hay gửi 1 chuỗi).
fn one_or_many<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum V {
        One(String),
        Many(Vec<String>),
        Null(()),
    }
    Ok(match V::deserialize(d)? {
        V::One(s) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        V::Many(v) => v,
        V::Null(()) => vec![],
    })
}

/// `@PM` → `pm`, `t-0006` → `T-0006`.
pub fn normalize_target(s: &str) -> String {
    let s = s.trim().trim_start_matches('@').trim();
    if s.len() > 2 && s.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("t-")) { format!("T-{}", &s[2..]) } else { s.to_lowercase() }
}

/// Kiểm tra 1 tin theo luật spec 6.3, 6.4. Đúng thì trả tin hoàn chỉnh (chưa ghi). Sai thì trả lý do, viết để agent đọc và sửa.
pub fn check_post(o: &Office, cfg: &RoomCfg, me: &Poster, input: &PostInput, now: chrono::NaiveDateTime) -> Result<Message, String> {
    let all = threads(o);
    let ceo = me.from == "ceo";
    let reviewer = me.from == "reviewer";
    let pm = me.from == "pm";
    let speaker = me.speaker();

    // Dự án: theo task của người gửi, hoặc theo chủ đề / task ghi trong tin (CEO)
    let thread = (!input.thread.trim().is_empty()).then(|| input.thread.trim().to_string());
    let th = match &thread {
        Some(id) => Some(all.iter().find(|t| &t.id == id).ok_or_else(|| format!("Không có chủ đề `{id}`. Gọi room_read để xem mã chủ đề, hoặc bỏ trống `thread` để mở chủ đề mới."))?),
        None => None,
    };
    let task_id = if !input.task.trim().is_empty() {
        normalize_target(&input.task)
    } else if let Some(t) = th.filter(|_| me.task.is_empty()) {
        t.task.clone()
    } else {
        me.task.clone()
    };
    let task = o.tasks.iter().find(|t| t.id == task_id);
    let my_project = o.tasks.iter().find(|t| t.id == me.task).map(|t| t.project.clone());
    let project = match (&my_project, task, th) {
        (Some(p), _, _) => p.clone(),
        (None, Some(t), _) => t.project.clone(),
        (None, None, Some(t)) => t.project.clone(),
        _ => return Err("Thiếu task hoặc chủ đề: không biết tin này thuộc dự án nào.".into()),
    };
    if let Some(t) = task {
        if t.project != project {
            return Err(format!("{} thuộc dự án {}, không phải dự án {project} của bạn. Chỉ nhắn trong dự án của mình.", t.id, t.project));
        }
    } else if !task_id.is_empty() {
        return Err(format!("Không có task `{task_id}`."));
    }
    if let Some(t) = th {
        if t.project != project {
            return Err(format!("Chủ đề {} thuộc dự án {}, không phải dự án {project} của bạn.", t.id, t.project));
        }
        if t.closed {
            return Err(format!("Chủ đề {} đã đóng (đã có quyết định hoặc task đã xong). Mở chủ đề mới nếu cần.", t.id));
        }
    }

    // Loại tin và người gửi
    let kind = input.kind.trim().to_lowercase();
    if !KINDS.contains(&kind.as_str()) {
        return Err(format!("`kind: {kind}` không hợp lệ. Chọn: {}.", KINDS.join(", ")));
    }
    if reviewer && kind != "thong_bao" {
        return Err("Reviewer chỉ gửi được `thong_bao` (không hỏi, không trả lời trong phòng).".into());
    }
    if kind == "quyet_dinh" && !(pm || ceo) {
        return Err("Chỉ PM hoặc CEO được gửi `quyet_dinh`. Muốn đề xuất thì gửi `de_xuat_task` cho `pm`, muốn hỏi thì gửi `hoi`.".into());
    }
    if kind == "de_xuat_task" && (pm || ceo || reviewer) {
        return Err("`de_xuat_task` dành cho người làm task, gửi cho `pm`. PM tạo task trực tiếp rồi gửi `quyet_dinh`.".into());
    }
    if kind == "tra_loi" && th.is_none() {
        return Err("`tra_loi` phải nằm trong chủ đề có sẵn: ghi `thread`.".into());
    }
    if !input.new_tasks.is_empty() && !(kind == "quyet_dinh" && pm) {
        return Err("`new_tasks` chỉ dùng trong `quyet_dinh` của PM.".into());
    }

    // Người nhận
    let mut to: Vec<String> = vec![];
    for t in input.to.iter().map(|t| normalize_target(t)).filter(|t| !t.is_empty()) {
        if t == "reviewer" {
            return Err("Không gắn tên `reviewer` được. Hỏi `pm` về cách hiểu tiêu chí.".into());
        }
        if t.starts_with("T-") {
            match o.tasks.iter().find(|x| x.id == t) {
                None => return Err(format!("Không có task `{t}`.")),
                Some(x) if x.project != project => return Err(format!("{t} thuộc dự án khác ({}). Chỉ gắn tên người trong dự án {project}.", x.project)),
                Some(_) => {}
            }
        } else if !TARGETS.contains(&t.as_str()) {
            return Err(format!("Người nhận `{t}` không hợp lệ. Dùng `pm`, `ceo`, `all`, hoặc mã task cùng dự án (vd `T-0006`) để gọi người làm task đó."));
        }
        if t == speaker {
            return Err(format!("Không tự gắn tên mình (`{t}`)."));
        }
        if !to.contains(&t) {
            to.push(t);
        }
    }
    let asks: Vec<&String> = to.iter().filter(|t| *t != "all").collect();
    match kind.as_str() {
        "hoi" if asks.is_empty() => return Err("`hoi` phải gắn tên người cần trả lời: `pm`, `ceo` hoặc mã task cùng dự án.".into()),
        "de_xuat_task" if to != ["pm"] => return Err("`de_xuat_task` gửi đúng 1 người nhận: `pm`.".into()),
        _ => {}
    }
    if to.is_empty() {
        to.push("all".into());
    }
    if kind == "hoi" && !ceo {
        if input.seen.iter().all(|s| s.trim().is_empty()) {
            return Err("`hoi` phải có `seen`: các file bạn đã tự xem trước khi hỏi.".into());
        }
        if input.fallback.trim().is_empty() {
            return Err("`hoi` phải có `fallback`: nếu không ai trả lời thì bạn sẽ làm gì.".into());
        }
    }
    // `seen` là bằng chứng đã tự tìm: phải là file (hoặc thư mục) có thật trong office/
    for s in input.seen.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let rel = s.trim_start_matches("./").replace('\\', "/");
        if rel.split('/').any(|c| c == ".." || c == "...") || Path::new(&rel).is_absolute() || !o.root.join(&rel).exists() {
            return Err(format!("`seen`: không có `{s}`. Ghi đường dẫn thật, tương đối từ office/, của file bạn đã đọc (vd `inbox/REQ-0002.md`)."));
        }
    }
    for n in &input.new_tasks {
        match o.tasks.iter().find(|x| &x.id == n) {
            Some(x) if x.project == project => {}
            Some(x) => return Err(format!("{n} thuộc dự án khác ({}).", x.project)),
            None => return Err(format!("`new_tasks`: chưa có file task {n}. Tạo file task trước rồi mới gửi quyết định.")),
        }
    }

    // Nội dung
    let text = input.text.trim();
    if text.is_empty() {
        return Err("`text` trống.".into());
    }
    if text.chars().count() > MAX_TEXT {
        return Err(format!("`text` dài {} ký tự, tối đa {MAX_TEXT}. Viết ngắn lại, chi tiết để trong file.", text.chars().count()));
    }
    let title = input.title.trim();
    if th.is_none() && title.is_empty() {
        return Err("Mở chủ đề mới cần `title` (1 dòng ngắn). Muốn nhắn vào chủ đề có sẵn thì ghi `thread`.".into());
    }
    if title.chars().count() > MAX_TITLE {
        return Err(format!("`title` tối đa {MAX_TITLE} ký tự."));
    }

    // Trần (spec 6.4). CEO không bị trần
    let mine: Vec<&Message> = o.messages.iter().filter(|m| m.id.starts_with(&format!("{}-m", me.base))).collect();
    if !ceo {
        if !me.run.is_empty() && mine.len() >= cfg.messages_per_run as usize {
            return Err(format!("Mỗi lần chạy gửi tối đa {} tin. Đã đủ: làm tiếp việc của bạn, hoặc tự quyết theo `fallback`.", cfg.messages_per_run));
        }
        match th {
            None => {
                let opened = all.iter().filter(|t| t.opened_by == speaker && !speaker.is_empty() && t.task == me.task && !me.task.is_empty()).count();
                if opened >= cfg.threads_per_task as usize {
                    return Err(format!("Task {} đã mở {opened} chủ đề (tối đa {}). Nhắn vào chủ đề có sẵn, tự quyết theo `fallback`, hoặc báo CEO (`blocked`).", me.task, cfg.threads_per_task));
                }
            }
            Some(t) if t.agent_messages >= cfg.messages_per_thread as usize => {
                return Err(format!("Chủ đề {} đã đủ {} tin của nhân viên. CEO sẽ chốt. Làm tiếp theo `fallback` hoặc báo CEO (`blocked`).", t.id, cfg.messages_per_thread));
            }
            _ => {}
        }
    }

    let n = mine.len() + 1;
    let thread_id = match th {
        Some(t) => t.id.clone(),
        None => {
            let base = me.base.trim_start_matches("RUN-");
            let k = all.iter().filter(|t| t.id.starts_with(&format!("TH-{base}-"))).count() + 1;
            format!("TH-{base}-{k}")
        }
    };
    Ok(Message {
        id: format!("{}-m{n}", me.base),
        ts: now.format("%Y-%m-%dT%H:%M:%S").to_string(),
        thread: thread_id,
        title: if th.is_none() { title.to_string() } else { String::new() },
        project,
        task: task_id,
        from: me.from.clone(),
        as_task: me.as_task(),
        run: me.run.clone(),
        to,
        kind,
        text: text.to_string(),
        seen: input.seen.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        fallback: input.fallback.trim().to_string(),
        new_tasks: input.new_tasks.iter().map(|t| normalize_target(t)).collect(),
        path: String::new(),
        line: 0,
    })
}

/// Ghi thêm 1 tin vào cuối file nhật ký `rel` (tạo nếu chưa có).
pub fn append(root: &Path, rel: &str, m: &Message) -> std::io::Result<()> {
    let p = root.join(rel);
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    let mut f = fs::OpenOptions::new().create(true).append(true).open(&p)?;
    let line = serde_json::to_string(m).map_err(std::io::Error::other)?;
    f.write_all(format!("{line}\n").as_bytes())?;
    f.flush()
}

// ---------- Hiển thị cho agent ----------

fn hhmm(ts: &str) -> String {
    ts.replace('T', " ").get(..16).unwrap_or(ts).to_string()
}

fn who(m: &Message) -> String {
    if m.as_task.is_empty() { m.from.clone() } else { format!("{} ({})", m.from, m.as_task) }
}

/// 1 tin, dạng văn bản cho agent đọc.
pub fn render_message(m: &Message) -> String {
    let to = m.to.iter().map(|t| format!("@{t}")).collect::<Vec<_>>().join(" ");
    let mut s = format!("[{}] {} → {to} · {}\n", hhmm(&m.ts), who(m), m.kind);
    for l in m.text.lines() {
        s += &format!("  {l}\n");
    }
    if !m.seen.is_empty() {
        s += &format!("  Đã xem: {}\n", m.seen.join(", "));
    }
    if !m.fallback.is_empty() {
        s += &format!("  Nếu không có trả lời: {}\n", m.fallback);
    }
    if !m.new_tasks.is_empty() {
        s += &format!("  Task phát sinh: {}\n", m.new_tasks.join(", "));
    }
    s
}

fn state(t: &Thread) -> String {
    if t.closed {
        "đã đóng".into()
    } else if t.waiting_on.is_empty() {
        "đang mở".into()
    } else {
        format!("đang chờ {}", t.waiting_on.iter().map(|w| format!("@{w}")).collect::<Vec<_>>().join(" "))
    }
}

/// Toàn bộ 1 chủ đề (tối đa `limit` tin cuối).
pub fn render_thread(o: &Office, t: &Thread, limit: usize) -> String {
    let mut s = format!("{} · {} · task {} · {}\n", t.id, t.title, if t.task.is_empty() { "-" } else { &t.task }, state(t));
    let skip = t.messages.len().saturating_sub(limit);
    if skip > 0 {
        s += &format!("({skip} tin cũ hơn không hiện)\n");
    }
    for &i in &t.messages[skip..] {
        s += &render_message(&o.messages[i]);
    }
    s
}

/// Danh sách chủ đề của dự án (mỗi chủ đề 1 dòng + tin cuối).
pub fn render_list(o: &Office, ts: &[&Thread]) -> String {
    if ts.is_empty() {
        return "Chưa có chủ đề nào.".into();
    }
    let mut s = String::new();
    for t in ts {
        let last = &o.messages[*t.messages.last().unwrap()];
        let snippet: String = last.text.lines().next().unwrap_or("").chars().take(100).collect();
        s += &format!("- {} · {} · task {} · {} · tin cuối {} {}: {snippet}\n", t.id, t.title, if t.task.is_empty() { "-" } else { &t.task }, state(t), hhmm(&last.ts), who(last));
    }
    s
}

/// Đầu vào của `room_read`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ReadInput {
    pub thread: String,
    pub task: String,
    pub open_only: bool,
    pub limit: usize,
}

impl Default for ReadInput {
    fn default() -> Self {
        ReadInput { thread: String::new(), task: String::new(), open_only: true, limit: 30 }
    }
}

/// `room_read`: 1 chủ đề (có `thread`), hoặc danh sách chủ đề của dự án. Chỉ trong dự án của người đọc.
pub fn read(o: &Office, me: &Poster, input: &ReadInput) -> Result<String, String> {
    let project = o.tasks.iter().find(|t| t.id == me.task).map(|t| t.project.clone()).ok_or("Không biết dự án của lần chạy này.")?;
    let all = threads(o);
    let limit = if input.limit == 0 { 30 } else { input.limit.min(100) };
    if !input.thread.trim().is_empty() {
        let id = input.thread.trim();
        let t = all.iter().find(|t| t.id == id && t.project == project).ok_or_else(|| format!("Không có chủ đề `{id}` trong dự án {project}."))?;
        return Ok(render_thread(o, t, limit));
    }
    let task = normalize_target(&input.task);
    let ts: Vec<&Thread> = all
        .iter()
        .filter(|t| t.project == project && (!input.open_only || t.is_open()) && (task.is_empty() || t.task == task))
        .collect();
    let head = format!("Phòng dự án {project}{}: {} chủ đề{}\n", if task.is_empty() { String::new() } else { format!(", task {task}") }, ts.len(), if input.open_only { " đang mở" } else { "" });
    Ok(head + &render_list(o, &ts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_and_journals() {
        assert_eq!(normalize_target("@PM"), "pm");
        assert_eq!(normalize_target(" t-0006 "), "T-0006");
        assert_eq!(run_journal("RUN-20261221-153012-2"), "runs/2026-12/RUN-20261221-153012-2.room.jsonl");
        assert_eq!(shared_journal("ceo", "2026-12"), "room/ceo-2026-12.jsonl");
        assert_eq!(speaker("writer", "T-0014"), "T-0014");
        assert_eq!(speaker("pm", ""), "pm");
        assert_eq!(speaker("reviewer", "T-0014"), "reviewer");
        let p: PostInput = serde_json::from_str(r#"{"to":"pm, T-0006","kind":"hoi","text":"x","seen":"a.md"}"#).unwrap();
        assert_eq!((p.to, p.seen), (vec!["pm".to_string(), "T-0006".to_string()], vec!["a.md".to_string()]));
    }
}
