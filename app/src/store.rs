//! Quét thư mục `office/`, đọc mọi file thành đối tượng. Ghi file an toàn.

use crate::config::Config;
use crate::frontmatter::{self, Doc};
use crate::model::*;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Toàn bộ dữ liệu công ty đọc từ file, kèm các vấn đề gặp khi đọc.
#[derive(Debug, Default)]
pub struct Office {
    pub root: PathBuf,
    pub config: Option<Config>,
    /// Tên các file `agents/roles/*.md` (không đuôi): vai trò.
    pub agent_files: Vec<String>,
    /// Tên các file `agents/depts/*.md` (không đuôi): phòng ban.
    pub dept_files: Vec<String>,
    /// Tên được phép trong `[...]` của Log: vai trò + phòng ban (phòng ban để đọc được Log cũ, trước khi tách).
    pub log_names: Vec<String>,
    pub requests: Vec<Request>,
    pub projects: Vec<Project>,
    pub tasks: Vec<Task>,
    /// Đề xuất của nhân viên (B2.5): `proposals/DX-*.md`.
    pub proposals: Vec<Proposal>,
    pub runs: Vec<Run>,
    /// Tin nhắn trong phòng dự án (G9.2), xếp theo giờ. Đọc từ các file nhật ký `.jsonl` ([`crate::room`]).
    pub messages: Vec<crate::room::Message>,
    pub issues: Vec<Issue>,
}

/// Prompt vai trò: `agents/roles/<role>.md`.
pub const ROLES_DIR: &str = "agents/roles";
/// Prompt phòng ban: `agents/depts/<dept>.md`.
pub const DEPTS_DIR: &str = "agents/depts";

pub fn role_file(role: &str) -> String {
    format!("{ROLES_DIR}/{role}.md")
}
pub fn dept_file(dept: &str) -> String {
    format!("{DEPTS_DIR}/{dept}.md")
}

pub const REQUEST_KEYS: &[&str] = &["id", "title", "status", "priority", "needs_plan_approval", "created", "deadline", "project"];
pub const PROJECT_KEYS: &[&str] = &["id", "title", "status", "goal", "deadline", "budget_tokens", "request", "requests", "ongoing"];
pub const PROPOSALS_DIR: &str = "proposals";
pub const PROPOSAL_KEYS: &[&str] = &["id", "title", "status", "kind", "from", "dept", "source", "tokens", "auto", "created", "request", "file", "role", "measure", "baseline", "applied"];
pub const TASK_KEYS: &[&str] = &[
    "id", "project", "title", "owner", "dept", "status", "priority", "depends_on", "attempts",
    "budget_tokens", "created", "deadline", "blocked_reason", "repo", "pr", "merged", "request",
];

/// G14: `requests: [REQ-1, REQ-2]` (mới) hoặc `request: REQ-1` (cũ, được rỗng). Phải có 1 trong 2. Có cả 2 thì gộp, bỏ trùng.
fn project_requests(f: &mut Fields) -> Vec<String> {
    let mut v = if f.has("requests") { f.str_list("requests") } else { vec![] };
    if f.has("request") || !f.has("requests") {
        let one = f.present_str("request");
        if !one.is_empty() {
            v.insert(0, one);
        }
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|x| !x.is_empty() && seen.insert(x.clone()));
    v
}

impl Office {
    pub fn load(root: &Path) -> Office {
        let mut o = Office { root: root.to_path_buf(), ..Default::default() };
        o.load_config();
        let names = |dir: &str| -> Vec<String> { list(&root.join(dir), |n| n.ends_with(".md")).into_iter().map(|p| stem(&p)).collect() };
        o.agent_files = names(ROLES_DIR);
        o.dept_files = names(DEPTS_DIR);
        o.log_names = o.agent_files.iter().chain(&o.dept_files).cloned().collect();
        if let Some(c) = &o.config {
            o.log_names.extend(c.agents.keys().chain(c.depts.keys()).cloned());
        }

        for p in list(&root.join("inbox"), |n| n.starts_with("REQ-") && n.ends_with(".md")) {
            if let Some(r) = o.read_doc(&p).map(|(d, rel)| o.parse_request(&d, rel)) {
                o.requests.push(r);
            }
        }

        let mut dirs = list(&root.join("projects"), |_| true);
        dirs.retain(|p| p.is_dir());
        for dir in dirs {
            let rel_dir = o.rel(&dir);
            let name = file_name(&dir);
            if !name.starts_with("P-") {
                o.issues.push(Issue::warning(&rel_dir, 1, "thư mục dự án phải bắt đầu bằng `P-`"));
                continue;
            }
            let pfile = dir.join("project.md");
            if pfile.exists() {
                if let Some((d, rel)) = o.read_doc(&pfile) {
                    let p = o.parse_project(&d, rel, rel_dir.clone());
                    o.projects.push(p);
                }
            } else {
                o.issues.push(Issue::error(&rel_dir, 1, "thiếu file `project.md`"));
            }
            let tdir = dir.join("tasks");
            for f in list(&tdir, |_| true) {
                let n = file_name(&f);
                if !(n.starts_with("T-") && n.ends_with(".md")) {
                    let rel = o.rel(&f);
                    o.issues.push(Issue::warning(&rel, 1, "file lạ trong `tasks/` (chỉ chứa `T-xxxx.md`)"));
                    continue;
                }
                if let Some(t) = o.read_doc(&f).map(|(d, rel)| o.parse_task(&d, rel)) {
                    o.tasks.push(t);
                }
            }
        }

        for p in list(&root.join(PROPOSALS_DIR), |n| n.starts_with("DX-") && n.ends_with(".md")) {
            if let Some(x) = o.read_doc(&p).map(|(d, rel)| o.parse_proposal(&d, rel)) {
                o.proposals.push(x);
            }
        }

        let runs_dir = root.join("runs");
        if runs_dir.is_dir() {
            for e in walkdir::WalkDir::new(&runs_dir).sort_by_file_name().into_iter().flatten() {
                let n = e.file_name().to_string_lossy();
                // `RUN-….mcp.json` là cấu hình MCP của lần chạy (G9.2), không phải bản ghi lần chạy
                if n.starts_with("RUN-") && n.ends_with(".json") && !n.ends_with(".mcp.json") {
                    o.load_run(e.path());
                } else if n.starts_with("RUN-") && n.ends_with(".log") && !e.path().with_extension("json").exists() {
                    o.load_run_log(e.path());
                }
            }
        }
        let mut issues = vec![];
        o.messages = crate::room::load(root, &mut issues);
        o.issues.extend(issues);
        o
    }

    fn load_config(&mut self) {
        let path = self.root.join("vo.toml");
        match fs::read_to_string(&path) {
            Err(e) => self.issues.push(Issue::error("vo.toml", 1, format!("không đọc được: {e}"))),
            Ok(text) => match Config::parse(&frontmatter::normalize(&text)) {
                Ok(c) => self.config = Some(c),
                Err(e) => {
                    let line = e
                        .lines()
                        .find_map(|l| l.strip_prefix("TOML parse error at line ").and_then(|r| r.split(',').next()?.parse().ok()))
                        .unwrap_or(1);
                    let msg = e.lines().last().unwrap_or(&e).to_string();
                    self.issues.push(Issue::error("vo.toml", line, msg));
                }
            },
        }
    }

    /// Đường dẫn tương đối từ `office/`, dùng `/`.
    pub fn rel(&self, p: &Path) -> String {
        p.strip_prefix(&self.root).unwrap_or(p).to_string_lossy().replace('\\', "/")
    }

    fn read_doc(&mut self, p: &Path) -> Option<(Doc, String)> {
        let rel = self.rel(p);
        let text = match fs::read(p) {
            Ok(b) => match String::from_utf8(b) {
                Ok(s) => s,
                Err(_) => {
                    self.issues.push(Issue::error(&rel, 1, "file không phải UTF-8"));
                    return None;
                }
            },
            Err(e) => {
                self.issues.push(Issue::error(&rel, 1, format!("không đọc được: {e}")));
                return None;
            }
        };
        match frontmatter::parse(&text) {
            Ok(d) => Some((d, rel)),
            Err(e) => {
                self.issues.push(Issue::error(&rel, e.line, e.message));
                None
            }
        }
    }

    fn parse_request(&mut self, d: &Doc, path: String) -> Request {
        let mut f = Fields { doc: d, path: &path, issues: &mut self.issues };
        f.warn_unknown(REQUEST_KEYS);
        let r = Request {
            id: f.req_str("id"),
            title: f.req_str("title"),
            status: f.req_enum("status", RequestStatus::ALL, RequestStatus::parse),
            priority: f.req_enum("priority", Priority::ALL, Priority::parse),
            needs_plan_approval: f.req_bool("needs_plan_approval"),
            created: f.date("created", true),
            deadline: f.date("deadline", false),
            project: f.present_str("project"),
            lines: f.lines(),
            log: vec![],
            path: String::new(),
        };
        let log = log(d, &path, &self.log_names, &mut self.issues);
        Request { log, path, ..r }
    }

    fn parse_project(&mut self, d: &Doc, path: String, dir: String) -> Project {
        let mut f = Fields { doc: d, path: &path, issues: &mut self.issues };
        f.warn_unknown(PROJECT_KEYS);
        let p = Project {
            id: f.req_str("id"),
            title: f.req_str("title"),
            status: f.req_enum("status", ProjectStatus::ALL, ProjectStatus::parse),
            goal: f.req_str("goal"),
            deadline: f.date("deadline", false),
            budget_tokens: f.req_u64("budget_tokens"),
            requests: project_requests(&mut f),
            ongoing: f.opt_bool("ongoing"),
            lines: f.lines(),
            ..Default::default()
        };
        let log = log(d, &path, &self.log_names, &mut self.issues);
        Project { log, path, dir, ..p }
    }

    fn parse_task(&mut self, d: &Doc, path: String) -> Task {
        let mut f = Fields { doc: d, path: &path, issues: &mut self.issues };
        f.warn_unknown(TASK_KEYS);
        let t = Task {
            id: f.req_str("id"),
            project: f.req_str("project"),
            title: f.req_str("title"),
            owner: f.req_str("owner"),
            dept: f.opt_str("dept"),
            repo: f.opt_str("repo"),
            pr: f.opt_str("pr"),
            merged: f.opt_str("merged"),
            request: f.opt_str("request"),
            status: f.req_enum("status", TaskStatus::ALL, TaskStatus::parse),
            priority: f.req_enum("priority", Priority::ALL, Priority::parse),
            depends_on: f.str_list("depends_on"),
            attempts: f.req_u64("attempts") as u32,
            budget_tokens: f.req_u64("budget_tokens"),
            created: f.date("created", true),
            deadline: f.date("deadline", false),
            blocked_reason: f.present_str("blocked_reason"),
            lines: f.lines(),
            ..Default::default()
        };
        let (criteria_done, criteria_total) = criteria(d);
        let sections = sections(d);
        let outputs = outputs(d);
        let handoff = section_text(d, "Bàn giao");
        let ideas = section_text(d, "Đề xuất");
        let review_last = review_last(d);
        let log = log(d, &path, &self.log_names, &mut self.issues);
        Task { criteria_done, criteria_total, outputs, sections, handoff, ideas, review_last, log, path, ..t }
    }

    fn parse_proposal(&mut self, d: &Doc, path: String) -> Proposal {
        let mut f = Fields { doc: d, path: &path, issues: &mut self.issues };
        f.warn_unknown(PROPOSAL_KEYS);
        let x = Proposal {
            id: f.req_str("id"),
            title: f.req_str("title"),
            status: f.req_enum("status", ProposalStatus::ALL, ProposalStatus::parse),
            kind: f.req_enum("kind", ProposalKind::ALL, ProposalKind::parse),
            from: f.req_str("from"),
            dept: f.opt_str("dept"),
            source: f.req_str("source"),
            tokens: f.req_u64("tokens"),
            auto: f.req_bool("auto"),
            created: f.date("created", true),
            request: f.present_str("request"),
            file: f.opt_str("file"),
            role: f.opt_str("role"),
            measure: f.opt_str("measure"),
            baseline: f.opt_str("baseline"),
            applied: f.opt_str("applied"),
            lines: f.lines(),
            ..Default::default()
        };
        let (reason, outcome, kpi) = (section_text(d, "Lý do"), section_text(d, "Kết quả mong muốn"), section_text(d, "KPI"));
        let (find, replace) = (crate::proposal::unfence(&section_text(d, "Tìm")), crate::proposal::unfence(&section_text(d, "Thay bằng")));
        let log = log(d, &path, &self.log_names, &mut self.issues);
        Proposal { reason, outcome, kpi, find, replace, log, path, ..x }
    }

    fn load_run(&mut self, p: &Path) {
        let rel = self.rel(p);
        let parsed = fs::read_to_string(p)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Run>(t.trim_start_matches('\u{feff}')).map_err(|e| e.to_string()));
        match parsed {
            Ok(mut r) => {
                if RunExit::parse(&r.exit).is_none() {
                    self.issues.push(Issue::error(&rel, 1, format!("`exit: {}` không hợp lệ. Chọn: {}", r.exit, RunExit::ALL.join(", "))));
                }
                r.path = rel;
                self.runs.push(r);
            }
            Err(e) => self.issues.push(Issue::error(&rel, 1, format!("JSON lỗi: {e}"))),
        }
    }
}

impl Office {
    /// Lần chạy chỉ có file stream `.log` (G1 chạy bằng script, chưa có `.json`).
    /// Số liệu lấy từ dòng `result`; `task`, `agent` để trống, index sẽ ghép từ dòng Log có mã RUN.
    fn load_run_log(&mut self, p: &Path) {
        let rel = self.rel(p);
        let id = stem(p);
        let text = match fs::read_to_string(p) {
            Ok(t) => t,
            Err(e) => return self.issues.push(Issue::error(&rel, 1, format!("không đọc được: {e}"))),
        };
        let r = crate::claude_output::parse_stream(&text);
        let started = chrono::NaiveDateTime::parse_from_str(id.trim_start_matches("RUN-"), "%Y%m%d-%H%M%S").ok();
        let fmt = |t: chrono::NaiveDateTime| t.format("%Y-%m-%dT%H:%M:%S").to_string();
        self.runs.push(Run {
            id,
            task: String::new(),
            agent: String::new(),
            dept: String::new(),
            started: started.map(fmt).unwrap_or_default(),
            ended: started
                .map(|t| fmt(t + chrono::Duration::milliseconds(r.duration_ms as i64)))
                .unwrap_or_default(),
            duration_ms: r.duration_ms,
            num_turns: r.num_turns,
            input_tokens: r.input_tokens,
            cache_creation_tokens: r.cache_creation_tokens,
            cache_read_tokens: r.cache_read_tokens,
            output_tokens: r.output_tokens,
            cost_usd_equivalent: r.cost_usd,
            session_id: r.session_id,
            exit: r.exit.as_str().into(),
            summary: r.summary,
            thread: String::new(),
            reply_for: String::new(),
            brain: String::new(),
            test: None,
            reverted: vec![],
            denied_tools: vec![],
            path: rel,
        });
    }
}

/// Liệt kê các mục trong thư mục (không đệ quy), sắp theo tên. Thư mục không có thì trả rỗng.
fn list(dir: &Path, keep: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| keep(&file_name(p)))
        .collect();
    v.sort();
    v
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Ghi file an toàn: ghi ra file tạm cùng thư mục, flush xuống đĩa, rồi đổi tên đè lên file đích.
/// Nếu máy tắt giữa chừng, file đích vẫn là bản cũ nguyên vẹn.
pub fn write_atomic(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    // G11 1.3: thêm số thứ tự trong tiến trình, để 2 luồng ghi cùng file không dùng chung 1 file tạm
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{}.tmp-{}-{seq}", file_name(path), std::process::id()));
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(content)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("thư mục có dấu cách").join("a.md");
        write_atomic(&p, "cũ".as_bytes()).unwrap();
        write_atomic(&p, "mới".as_bytes()).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "mới");
        assert_eq!(fs::read_dir(p.parent().unwrap()).unwrap().count(), 1, "không còn file tạm");
    }

    #[test]
    fn atomic_write_concurrent_threads() {
        // G11 1.3: nhiều luồng cùng ghi 1 file: không lỗi, file đích là 1 bản trọn vẹn, không sót `.tmp-*`
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.md");
        std::thread::scope(|s| {
            for t in 0..8 {
                let p = &p;
                s.spawn(move || {
                    for i in 0..40 {
                        write_atomic(p, format!("luồng {t} lần {i}\n").repeat(200).as_bytes()).unwrap();
                    }
                });
            }
        });
        let text = fs::read_to_string(&p).unwrap();
        let first = text.lines().next().unwrap();
        assert!(text.lines().all(|l| l == first) && text.lines().count() == 200, "không bị trộn nội dung");
        let names: Vec<String> = fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["a.md"], "không còn file tạm");
    }
}
