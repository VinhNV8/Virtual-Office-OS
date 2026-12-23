//! Kiểu dữ liệu của công ty: REQ, Project, Task, Run. Theo hợp đồng dữ liệu (PLAN.md mục 4).

use crate::frontmatter::Doc;
use serde_json::Value;
use std::fmt;

// ---------- Báo lỗi ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warning,
}

/// Một vấn đề tìm thấy trong file: `path:line: mức: nội dung`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Issue {
    pub path: String,
    pub line: usize,
    pub level: Level,
    pub message: String,
}

impl Issue {
    pub fn error(path: &str, line: usize, message: impl Into<String>) -> Self {
        Issue { path: path.into(), line, level: Level::Error, message: message.into() }
    }
    pub fn warning(path: &str, line: usize, message: impl Into<String>) -> Self {
        Issue { path: path.into(), line, level: Level::Warning, message: message.into() }
    }
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lv = match self.level {
            Level::Error => "lỗi",
            Level::Warning => "cảnh báo",
        };
        write!(f, "{}:{}: {}: {}", self.path, self.line, lv, self.message)
    }
}

// ---------- Trạng thái ----------

macro_rules! str_enum {
    ($name:ident default $def:ident { $($var:ident = $s:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($var),+ }
        impl Default for $name { fn default() -> Self { Self::$def } }
        impl $name {
            pub const ALL: &'static [&'static str] = &[$($s),+];
            pub fn as_str(self) -> &'static str { match self { $(Self::$var => $s),+ } }
            pub fn parse(s: &str) -> Option<Self> { match s { $($s => Some(Self::$var),)+ _ => None } }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(self.as_str()) }
        }
    };
}

str_enum!(TaskStatus default Todo { Todo = "todo", Doing = "doing", Waiting = "waiting", Review = "review", Done = "done", Blocked = "blocked", Cancelled = "cancelled" });
str_enum!(ProjectStatus default Proposed { Proposed = "proposed", Active = "active", Done = "done", Cancelled = "cancelled" });
str_enum!(RequestStatus default New { New = "new", Planning = "planning", AwaitingApproval = "awaiting_approval", Approved = "approved", Rejected = "rejected", Done = "done" });
str_enum!(Priority default Medium { Urgent = "urgent", High = "high", Medium = "medium", Low = "low" });
str_enum!(ProposalStatus default New { New = "new", Approved = "approved", Rejected = "rejected" });
str_enum!(ProposalKind default CanDuyet { NoiBo = "noi_bo", CanDuyet = "can_duyet", SuaPrompt = "sua_prompt", LuatMay = "luat_may", DoiModel = "doi_model" });
str_enum!(RunExit default Error { Ok = "ok", Error = "error", Timeout = "timeout", Killed = "killed", RateLimited = "rate_limited", MaxTurns = "max_turns", Transient = "transient" });

/// Vai trò được phép xuất hiện trong `[...]` của dòng Log, ngoài các vai trò/phòng ban có file trong `agents/roles/`, `agents/depts/` (G7.5: thêm
/// phòng ban chỉ cần thêm file, không sửa code).
pub const LOG_ACTORS: &[&str] = &["dispatcher", "ceo", "system"];

// ---------- Đối tượng ----------

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub id: String,
    pub title: String,
    pub status: RequestStatus,
    pub priority: Priority,
    pub needs_plan_approval: bool,
    pub created: String,
    pub deadline: String,
    pub project: String,
    pub log: Vec<LogEntry>,
    pub path: String,
    pub lines: Lines,
}

#[derive(Debug, Clone, Default)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub status: ProjectStatus,
    pub goal: String,
    pub deadline: String,
    pub budget_tokens: u64,
    /// G14: các yêu cầu (đợt) của dự án, theo thứ tự thêm vào. Đọc từ `requests: [..]`, hoặc `request:` cũ (1 yêu cầu).
    pub requests: Vec<String>,
    /// G14: dự án thường trực (vd Vận hành văn phòng): luôn `active`, Reviewer không đóng.
    pub ongoing: bool,
    pub log: Vec<LogEntry>,
    /// `projects/P-001-slug`
    pub dir: String,
    pub path: String,
    pub lines: Lines,
}

#[derive(Debug, Clone, Default)]
pub struct Task {
    pub id: String,
    pub project: String,
    pub title: String,
    /// Vai trò làm task (kỹ năng): khoá `[agents.<owner>]` trong vo.toml.
    pub owner: String,
    /// Phòng ban được phục vụ (bối cảnh). Rỗng = không nạp bối cảnh phòng ban.
    pub dept: String,
    /// B6: repo code thật (`[repos.<repo>]` trong vo.toml). Rỗng = task chỉ làm trong office/.
    pub repo: String,
    /// B6: link PR draft Rust ghi sau khi CEO bấm Tạo PR draft. Rỗng = chưa tạo.
    pub pr: String,
    /// B6: Rust ghi khi CEO duyệt code không qua PR: mã commit merge vào `base`, hoặc `branch` (giữ nhánh, CEO tự merge).
    pub merged: String,
    /// G14: yêu cầu (đợt) sinh ra task này. Rỗng = task cũ hoặc do hệ thống tạo: không chặn theo đợt.
    pub request: String,
    pub status: TaskStatus,
    pub priority: Priority,
    pub depends_on: Vec<String>,
    pub attempts: u32,
    pub budget_tokens: u64,
    pub created: String,
    pub deadline: String,
    pub blocked_reason: String,
    pub criteria_done: usize,
    pub criteria_total: usize,
    /// Các đường dẫn ghi trong mục `## Output` (nguyên văn, bỏ `- ` và dấu `` ` ``).
    pub outputs: Vec<String>,
    pub sections: Vec<String>,
    /// Nội dung mục `## Bàn giao` (G9.1), rỗng nếu chưa có.
    pub handoff: String,
    /// Nội dung mục `## Đề xuất` (B2.5), rỗng nếu chưa có.
    pub ideas: String,
    /// Tóm tắt lần chấm gần nhất trong `## Review`, vd `Lần 2 · 2026-12-03 10:41: Đạt 4, Không đạt 0`. Rỗng nếu chưa chấm.
    pub review_last: String,
    pub log: Vec<LogEntry>,
    pub path: String,
    pub lines: Lines,
}

/// Đề xuất của nhân viên (B2.5): `proposals/DX-0001.md`. Rust tạo từ mục `## Đề xuất` của task đã xong.
#[derive(Debug, Clone, Default)]
pub struct Proposal {
    pub id: String,
    pub title: String,
    pub status: ProposalStatus,
    pub kind: ProposalKind,
    /// Vai trò người đề xuất.
    pub from: String,
    pub dept: String,
    /// Task chứa đề xuất.
    pub source: String,
    pub tokens: u64,
    /// Rust tự duyệt (bậc 2).
    pub auto: bool,
    pub created: String,
    /// REQ tạo ra khi duyệt.
    pub request: String,
    pub reason: String,
    pub outcome: String,
    pub kpi: String,
    /// G15 bước C (`sua_prompt`, `doi_model`): file được sửa (`agents/roles/coder.md`, `vo.toml`)
    pub file: String,
    /// `doi_model`: vai trò đổi model
    pub role: String,
    /// Đo sau khi áp: rỗng | `dang_do` | `xong` | `kem_hon` | `hoan_tac`
    pub measure: String,
    /// Đạt ngay lần đầu lúc duyệt (28 ngày), `x/y`
    pub baseline: String,
    /// Lúc áp bản sửa (`YYYY-MM-DD HH:MM`): đo các việc xong sau mốc này
    pub applied: String,
    /// Mục `## Tìm` / `## Thay bằng` (nội dung khối mã, nguyên văn)
    pub find: String,
    pub replace: String,
    pub log: Vec<LogEntry>,
    pub path: String,
    pub lines: Lines,
}

/// Bản ghi 1 lần chạy agent: `runs/YYYY-MM/RUN-*.json` (Rust ghi từ G5).
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct Run {
    pub id: String,
    pub task: String,
    pub agent: String,
    /// Phòng ban của task lúc chạy (rỗng với PM/lập kế hoạch và các bản ghi cũ).
    #[serde(default)]
    pub dept: String,
    pub started: String,
    #[serde(default)]
    pub ended: String,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub num_turns: u32,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub cache_creation_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cost_usd_equivalent: f64,
    #[serde(default)]
    pub session_id: String,
    pub exit: String,
    #[serde(default)]
    pub summary: String,
    /// G9.3: lượt `/reply` trả lời chủ đề này (`task` là task của người hỏi, token trừ vào task đó)
    #[serde(default)]
    pub thread: String,
    /// G9.3: người được hỏi mà lượt `/reply` trả lời thay (`pm` hoặc `T-xxxx`)
    #[serde(default)]
    pub reply_for: String,
    /// G12: bộ não của lần chạy (`claude`). Rỗng = bản ghi trước G12 (Claude)
    #[serde(default)]
    pub brain: String,
    /// B6: lệnh test Rust chạy sau lần `/work` của task có `repo`. Không có = không chạy test
    #[serde(default)]
    pub test: Option<TestRecord>,
    /// File guard hoàn tác vì ghi ngoài phạm vi (tương đối từ office/). G15: đếm vào "Lần chạy lỗi"
    #[serde(default)]
    pub reverted: Vec<String>,
    /// Công cụ bị từ chối trong lần chạy (vd `Bash`). G15: đếm vào "Lần chạy lỗi"
    #[serde(default)]
    pub denied_tools: Vec<String>,
    #[serde(skip)]
    pub path: String,
}

/// B6: kết quả lệnh test của 1 lần chạy (trường `test` của RUN json).
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct TestRecord {
    pub cmd: String,
    pub passed: bool,
    #[serde(default)]
    pub code: Option<i32>,
    #[serde(default)]
    pub duration_ms: u64,
    /// File kết quả đầy đủ, tương đối từ office/ (log thô, không commit)
    #[serde(default)]
    pub log: String,
}

/// Dòng Log: `- 2026-12-03 10:30 [engineering] Nội dung`.
#[derive(Debug, Clone, PartialEq)]
pub struct LogEntry {
    pub ts: String,
    pub actor: String,
    pub message: String,
    pub line: usize,
}

/// Số dòng của từng khoá frontmatter (để báo lỗi đúng dòng).
#[derive(Debug, Clone, Default)]
pub struct Lines(pub Vec<(String, usize)>);

impl Lines {
    pub fn of(&self, key: &str) -> usize {
        self.0.iter().find(|(k, _)| k == key).map(|(_, l)| *l).unwrap_or(1)
    }
}

impl Project {
    /// Dòng ghi yêu cầu (`requests`, hoặc `request` cũ).
    pub fn requests_line(&self) -> usize {
        if self.lines.0.iter().any(|(k, _)| k == "requests") { self.lines.of("requests") } else { self.lines.of("request") }
    }

    /// Yêu cầu đầu tiên (đợt mở dự án). Rỗng nếu dự án không do REQ nào tạo (vd giao ban).
    pub fn first_request(&self) -> &str {
        self.requests.first().map(String::as_str).unwrap_or("")
    }
}

// ---------- Đọc trường frontmatter ----------

/// Đọc trường từ frontmatter, ghi lỗi vào `issues` thay vì dừng.
pub struct Fields<'a> {
    pub doc: &'a Doc,
    pub path: &'a str,
    pub issues: &'a mut Vec<Issue>,
}

impl Fields<'_> {
    fn err(&mut self, key: &str, msg: String) {
        let line = self.doc.line_of(key);
        self.issues.push(Issue::error(self.path, line, msg));
    }

    fn get(&self, key: &str) -> Option<&Value> {
        self.doc.fields.get(key).filter(|v| !v.is_null())
    }

    /// Chuỗi bắt buộc, không rỗng.
    pub fn req_str(&mut self, key: &str) -> String {
        let s = self.opt_str(key);
        if s.is_empty() && !self.has_type_error(key) {
            self.err(key, format!("thiếu trường `{key}` hoặc để trống"));
        }
        s
    }

    fn has_type_error(&self, key: &str) -> bool {
        matches!(self.get(key), Some(v) if !v.is_string() && !v.is_number())
    }

    /// Chuỗi tuỳ chọn. Thiếu hoặc null = rỗng. Số được đổi sang chuỗi.
    pub fn opt_str(&mut self, key: &str) -> String {
        match self.get(key).cloned() {
            None => String::new(),
            Some(Value::String(s)) => s.trim().to_string(),
            Some(Value::Number(n)) => n.to_string(),
            Some(_) => {
                self.err(key, format!("trường `{key}` phải là chuỗi"));
                String::new()
            }
        }
    }

    /// Trường phải có mặt (được phép rỗng `""`).
    pub fn present_str(&mut self, key: &str) -> String {
        if !self.doc.fields.contains_key(key) {
            self.issues.push(Issue::error(self.path, 1, format!("thiếu trường `{key}`")));
        }
        self.opt_str(key)
    }

    pub fn req_u64(&mut self, key: &str) -> u64 {
        match self.get(key).cloned() {
            Some(Value::Number(n)) if n.as_u64().is_some() => n.as_u64().unwrap(),
            None => {
                self.err(key, format!("thiếu trường `{key}`"));
                0
            }
            Some(v) => {
                self.err(key, format!("`{key}` phải là số nguyên ≥ 0, đang là {v}"));
                0
            }
        }
    }

    pub fn req_bool(&mut self, key: &str) -> bool {
        match self.get(key) {
            Some(Value::Bool(b)) => *b,
            None => {
                self.err(key, format!("thiếu trường `{key}`"));
                false
            }
            Some(v) => {
                let v = v.to_string();
                self.err(key, format!("`{key}` phải là true hoặc false, đang là {v}"));
                false
            }
        }
    }

    /// Có trường `key` trong frontmatter không.
    pub fn has(&self, key: &str) -> bool {
        self.doc.fields.contains_key(key)
    }

    /// Bool tuỳ chọn: thiếu = `false`.
    pub fn opt_bool(&mut self, key: &str) -> bool {
        if self.has(key) { self.req_bool(key) } else { false }
    }

    pub fn str_list(&mut self, key: &str) -> Vec<String> {
        match self.get(key).cloned() {
            None => {
                self.err(key, format!("thiếu trường `{key}` (rỗng thì ghi `[]`)"));
                vec![]
            }
            Some(Value::Array(items)) => items
                .into_iter()
                .filter_map(|v| match v {
                    Value::String(s) => Some(s.trim().to_string()),
                    other => {
                        self.err(key, format!("phần tử của `{key}` phải là chuỗi: {other}"));
                        None
                    }
                })
                .collect(),
            Some(v) => {
                self.err(key, format!("`{key}` phải là danh sách, ví dụ `[T-0001]`, đang là {v}"));
                vec![]
            }
        }
    }

    /// Giá trị enum bắt buộc.
    pub fn req_enum<T: Default>(&mut self, key: &str, all: &[&str], parse: fn(&str) -> Option<T>) -> T {
        let s = self.req_str(key);
        if s.is_empty() {
            return T::default();
        }
        parse(&s).unwrap_or_else(|| {
            self.err(key, format!("`{key}: {s}` không hợp lệ. Chọn: {}", all.join(", ")));
            T::default()
        })
    }

    /// Ngày `YYYY-MM-DD`. `required = false` thì cho phép rỗng.
    pub fn date(&mut self, key: &str, required: bool) -> String {
        let s = if required { self.req_str(key) } else { self.opt_str(key) };
        if !s.is_empty() && chrono::NaiveDate::parse_from_str(&s, "%Y-%m-%d").is_err() {
            self.err(key, format!("`{key}: {s}` không phải ngày dạng YYYY-MM-DD"));
        }
        s
    }

    /// Cảnh báo trường lạ (CLAUDE.md mục 3: không thêm trường lạ).
    pub fn warn_unknown(&mut self, known: &[&str]) {
        for (k, line) in &self.doc.key_lines {
            if !known.contains(&k.as_str()) {
                self.issues.push(Issue::warning(self.path, *line, format!("trường lạ `{k}`")));
            }
        }
    }

    pub fn lines(&self) -> Lines {
        Lines(self.doc.key_lines.clone())
    }
}

// ---------- Thân bài ----------

/// Tiêu đề `## ...` trong thân bài.
pub fn sections(doc: &Doc) -> Vec<String> {
    doc.body
        .lines()
        .filter_map(|l| l.strip_prefix("## "))
        .map(|s| s.trim().to_string())
        .collect()
}

/// Đếm tiêu chí `- [x]` / `- [ ]` trong mục `## Acceptance Criteria`.
pub fn criteria(doc: &Doc) -> (usize, usize) {
    let (mut done, mut total) = (0, 0);
    for l in section_lines(doc, "Acceptance Criteria") {
        let t = l.1.trim_start();
        if t.starts_with("- [x]") || t.starts_with("- [X]") {
            done += 1;
            total += 1;
        } else if t.starts_with("- [ ]") {
            total += 1;
        }
    }
    (done, total)
}

/// Đường dẫn trong mục `## Output`: mỗi dòng `- <đường dẫn>` (bỏ dấu `` ` ``, lấy phần trước khoảng trắng đầu tiên).
/// G15 bước B: phần khai báo cho luật máy sau `: ` (`- outputs/a.md: 300–600 từ; ## A`) không thuộc đường dẫn.
pub fn outputs(doc: &Doc) -> Vec<String> {
    section_lines(doc, "Output")
        .into_iter()
        .filter_map(|(_, l)| l.trim_start().strip_prefix("- "))
        .filter_map(|l| l.trim().trim_start_matches('`').split(['`', ' ', '\t']).next().map(|p| p.trim_end_matches(':').to_string()))
        .filter(|p| !p.is_empty())
        .collect()
}

/// Nội dung mục `## name` (bỏ dòng trống ở đầu và cuối). Rỗng nếu không có mục.
pub fn section_text(doc: &Doc, name: &str) -> String {
    section_lines(doc, name).iter().map(|(_, l)| *l).collect::<Vec<_>>().join("\n").trim().to_string()
}

/// Lần chấm cuối trong `## Review`: tiêu đề `### Lần N · …` cuối cùng và số dòng `[Đạt]` / `[Không đạt]` dưới nó.
pub fn review_last(doc: &Doc) -> String {
    let lines = section_lines(doc, "Review");
    let Some(i) = lines.iter().rposition(|(_, l)| l.starts_with("### ")) else {
        return String::new();
    };
    let head = lines[i].1.trim_start_matches('#').trim();
    let rest = &lines[i + 1..];
    let count = |tag: &str| rest.iter().filter(|(_, l)| l.trim_start().starts_with(&format!("- {tag}"))).count();
    format!("{head}: Đạt {}, Không đạt {}", count("[Đạt]"), count("[Không đạt]"))
}

/// Đầu khối mã (```` ``` ```` hoặc `~~~`, từ 3 ký tự): (ký tự, độ dài).
pub fn fence_of(line: &str) -> Option<(char, usize)> {
    let t = line.trim_start();
    let c = t.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = t.chars().take_while(|x| *x == c).count();
    (n >= 3).then_some((c, n))
}

/// Dòng đóng khối mã đang mở `open`: chỉ gồm ký tự đó, ít nhất cùng độ dài.
pub fn closes_fence(line: &str, open: (char, usize)) -> bool {
    let t = line.trim();
    t.chars().count() >= open.1 && t.chars().all(|x| x == open.0)
}

/// Các dòng (kèm số dòng) thuộc mục `## name`. G15 bước C: dòng `## …` nằm trong khối mã không phải tiêu đề mục (đoạn "Tìm" của đề xuất
/// sửa prompt thường chép cả tiêu đề của hồ sơ vai trò).
fn section_lines<'a>(doc: &'a Doc, name: &str) -> Vec<(usize, &'a str)> {
    let mut inside = false;
    let mut fence: Option<(char, usize)> = None;
    let mut out = vec![];
    for (i, l) in doc.body.lines().enumerate() {
        match fence {
            Some(f) if closes_fence(l, f) => fence = None,
            Some(_) => {}
            None => fence = fence_of(l),
        }
        let in_code = fence.is_some() || fence_of(l).is_some();
        if let Some(h) = l.strip_prefix("## ").filter(|_| !in_code) {
            inside = h.trim() == name;
            continue;
        }
        if inside {
            out.push((doc.body_line + i, l));
        }
    }
    out
}

/// Đọc mục `## Log`. Dòng sai format, hoặc vai trò không có trong `agents` và [`LOG_ACTORS`], thì cảnh báo.
pub fn log(doc: &Doc, path: &str, agents: &[String], issues: &mut Vec<Issue>) -> Vec<LogEntry> {
    let mut out = vec![];
    for (line, l) in section_lines(doc, "Log") {
        let l = l.trim_end();
        if l.trim().is_empty() {
            continue;
        }
        match parse_log_line(l) {
            Some((ts, actor, message)) => {
                if !LOG_ACTORS.contains(&actor) && !agents.iter().any(|a| a == actor) {
                    issues.push(Issue::warning(path, line, format!("Log: vai trò lạ `[{actor}]`")));
                }
                out.push(LogEntry { ts: ts.into(), actor: actor.into(), message: message.into(), line });
            }
            None if l.starts_with("  ") => {} // dòng tiếp nối của mục trên
            None => issues.push(Issue::warning(
                path,
                line,
                "Log sai format, cần `- YYYY-MM-DD HH:MM [vai-trò] nội dung`",
            )),
        }
    }
    out
}

/// `- 2026-12-03 10:30 [pm] text` → (ts, actor, text).
pub fn parse_log_line(l: &str) -> Option<(&str, &str, &str)> {
    let rest = l.strip_prefix("- ")?;
    let ts = rest.get(..16)?;
    chrono::NaiveDateTime::parse_from_str(ts, "%Y-%m-%d %H:%M").ok()?;
    let rest = rest[16..].strip_prefix(" [")?;
    let (actor, msg) = rest.split_once(']')?;
    Some((ts, actor, msg.trim()))
}

pub fn value_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontmatter;

    #[test]
    fn log_line() {
        assert_eq!(
            parse_log_line("- 2026-12-03 14:12 [marketing] Bắt đầu làm (RUN-1)"),
            Some(("2026-12-03 14:12", "marketing", "Bắt đầu làm (RUN-1)"))
        );
        assert_eq!(parse_log_line("- 2026-12-03 [pm] thiếu giờ"), None);
        assert_eq!(parse_log_line("- 2026-13-03 10:00 [pm] tháng 13"), None);
    }

    #[test]
    fn criteria_and_log() {
        let d = frontmatter::parse(
            "---\nid: T-1\n---\n## Acceptance Criteria\n- [x] Một\n- [ ] Hai\n## Log\n- 2026-12-03 10:00 [pm] Tạo task\n- hôm qua [pm] sai\n",
        )
        .unwrap();
        assert_eq!(criteria(&d), (1, 2));
        let mut issues = vec![];
        let log = log(&d, "x.md", &["pm".to_string(), "marketing".to_string()], &mut issues);
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].line, 8);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].line, 9);
    }

    #[test]
    fn handoff_and_review_last() {
        let d = frontmatter::parse(
            "---\nid: T-1\n---\n## Bàn giao\n\n- Kết quả: a\n- Lưu ý: b\n\n## Review\n### Lần 1 · 2026-12-03 10:41\n- [Đạt] x\n- [Không đạt] y\n- Gợi ý: z\n### Lần 2 · 2026-12-04 09:00\n- [Đạt] x\n- [Đạt] y\n## Log\n",
        )
        .unwrap();
        assert_eq!(section_text(&d, "Bàn giao"), "- Kết quả: a\n- Lưu ý: b");
        assert_eq!(section_text(&d, "Không có"), "");
        assert_eq!(review_last(&d), "Lần 2 · 2026-12-04 09:00: Đạt 2, Không đạt 0");
        let none = frontmatter::parse("---\nid: T-1\n---\n## Log\n").unwrap();
        assert_eq!(review_last(&none), "");
    }

    #[test]
    fn fields_errors_have_lines() {
        let d = frontmatter::parse("---\nid: T-1\nstatus: xong\nattempts: -1\ndepends_on: T-2\n---\n").unwrap();
        let mut issues = vec![];
        let mut f = Fields { doc: &d, path: "t.md", issues: &mut issues };
        f.req_enum("status", TaskStatus::ALL, TaskStatus::parse);
        f.req_u64("attempts");
        f.str_list("depends_on");
        f.req_str("title");
        let lines: Vec<usize> = issues.iter().map(|i| i.line).collect();
        assert_eq!(lines, vec![3, 4, 5, 1]);
    }
}
