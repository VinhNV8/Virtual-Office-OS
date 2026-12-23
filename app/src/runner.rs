//! Runner (G5): chạy 1 lệnh của công ty bằng `claude -p`, giống `scripts/run-task.sh` của G1.
//!
//! 1. [`prepare`]: chọn lệnh theo trạng thái (todo/doing → `/work`, review → `/review`, REQ new/planning → `/plan`),
//!    kiểm tra phụ thuộc, dự án đã duyệt, ngân sách; đóng vai Dispatcher chuyển task todo → doing.
//! 2. [`execute`]: gọi claude (cwd = office/, prompt qua stdin, tham số dạng mảng), ghi stream vào `.log`,
//!    đẩy từng dòng ra màn Live; Dừng/timeout thì kill cả cây tiến trình.
//! 3. [`finalize`]: so sánh file trước/sau (guard), sai phạm vi hoặc sai luật chuyển trạng thái thì hoàn tác
//!    và chặn task; ghi `RUN-*.json`.

use crate::brain::Brain;
use crate::claude_output::RunResult;
use crate::config::Config;
use crate::edit::{append_log, one_line, set_field, yaml_str};
use crate::frontmatter::{self, normalize};
use crate::guard::{self, Changed, Kind, Snapshot};
use crate::live::LiveEvent;
use crate::model::{Level, RunExit, TaskStatus};
use crate::store::{Office, dept_file, role_file, write_atomic};
use crate::rules;
pub use crate::repo::TEST_RED_LOG;
use anyhow::{Context, Result, bail};
use chrono::{Datelike, Duration as CDuration, Local, NaiveDateTime};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    Work,
    Review,
    Plan,
    /// G9.3: trả lời 1 chủ đề trong phòng dự án (đích `TH-…`)
    Reply,
    /// G17: PM trả lời CEO trong hội thoại giao việc (đích `CHAT-…`), chỉ đọc
    Intake,
}

impl Cmd {
    pub fn name(self) -> &'static str {
        match self {
            Cmd::Work => "work",
            Cmd::Review => "review",
            Cmd::Plan => "plan",
            Cmd::Reply => "reply",
            Cmd::Intake => "intake",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Cmd::Work => "Làm task",
            Cmd::Review => "Kiểm duyệt",
            Cmd::Plan => "Lập kế hoạch",
            Cmd::Reply => "Trả lời trong phòng",
            Cmd::Intake => "Trò chuyện giao việc",
        }
    }
}

/// G17: công cụ của lượt `/intake` (thay `allowed_tools` của PM): chỉ đọc.
pub const INTAKE_TOOLS: &[&str] = &["Read", "Glob", "Grep"];

/// Ghi đè cho test: đường dẫn claude (fake-claude) và thời gian tối đa.
#[derive(Debug, Clone, Default)]
pub struct Options {
    pub bin: Option<PathBuf>,
    pub timeout: Option<Duration>,
}

#[derive(Debug, Clone)]
pub struct Spec {
    pub run_id: String,
    pub cmd: Cmd,
    /// `T-xxxx`, `REQ-xxxx` hoặc `TH-…` (chủ đề, lượt `/reply`)
    pub target: String,
    /// File Runner ghi Log giao việc, tương đối từ office/. Lượt `/reply`: file task của người hỏi
    pub target_path: String,
    /// Task tính ngân sách và ghi vào RUN json: = `target`, trừ lượt `/reply` (task của người hỏi)
    pub task: String,
    /// Lượt `/reply`: trả lời thay ai (`pm` hoặc `T-xxxx`)
    pub reply_for: String,
    pub agent: String,
    /// Phòng ban của task (rỗng nếu không có)
    pub dept: String,
    pub prompt: String,
    /// G12: CLI chạy lần này (theo vai trò)
    pub brain: Brain,
    pub bin: PathBuf,
    pub args: Vec<String>,
    pub timeout: Duration,
    /// Phạm vi ghi cụ thể của lần chạy (vo.toml `write`, đã thay `<task>`, `<outputs>`: [`guard::expand`])
    pub write: Vec<String>,
    pub started: NaiveDateTime,
    pub needs_plan_approval: bool,
    /// Các file Runner đã ghi trước khi chạy (giao việc)
    pub pre_files: Vec<String>,
    /// Token còn được dùng; vượt thì Runner dừng lần chạy (G6.6). `None` = không giới hạn.
    pub budget_left: Option<u64>,
    pub count_cache_reads: bool,
    /// G11 1.6: model truyền cho CLI theo vo.toml (rỗng = model mặc định của CLI). RUN json ghi model stream báo, không có thì ghi giá trị này
    pub model: String,
    /// B6: thư mục chạy CLI (worktree của task có `repo`). `None` = office/
    pub cwd: Option<PathBuf>,
    /// B6: task có `repo` (lần `/work` hoặc `/review`)
    pub repo: Option<RepoRun>,
}

/// B6: repo code thật của 1 lần chạy.
#[derive(Debug, Clone)]
pub struct RepoRun {
    /// Khoá `[repos.<name>]`
    pub name: String,
    pub cfg: crate::config::RepoCfg,
    /// Worktree (tuyệt đối) và tương đối từ office/ (`.vo/worktrees/<mã task>`)
    pub worktree: PathBuf,
    pub worktree_rel: String,
    pub branch: String,
    /// Người ký commit khi repo chưa đặt `user.name`/`user.email` (`[git]` của office/)
    pub git_name: String,
    pub git_email: String,
}

impl Spec {
    pub fn dir(&self) -> String {
        format!("runs/{}", self.started.format("%Y-%m"))
    }
    pub fn log_rel(&self) -> String {
        format!("{}/{}.log", self.dir(), self.run_id)
    }
    pub fn json_rel(&self) -> String {
        format!("{}/{}.json", self.dir(), self.run_id)
    }
    pub fn stderr_rel(&self) -> String {
        format!("{}/{}.stderr", self.dir(), self.run_id)
    }
    /// B6: kết quả đầy đủ của lệnh test (log thô, không commit).
    pub fn test_rel(&self) -> String {
        format!("{}/{}.test.log", self.dir(), self.run_id)
    }
    /// Hồ sơ nhân viên (vai trò + phòng ban) đã nạp qua `--append-system-prompt-file`.
    pub fn profile_rel(&self) -> String {
        format!("{}/{}.profile.md", self.dir(), self.run_id)
    }
    /// Bản agent viết của các file bị hoàn tác (để CEO xem lại).
    pub fn reverted_rel(&self) -> String {
        format!("{}/{}.reverted", self.dir(), self.run_id)
    }
    fn runner_owned(&self, rel: &str) -> bool {
        rel.starts_with(&format!("{}/{}.", self.dir(), self.run_id))
    }
    /// Lần chạy này nhìn từ lần chạy khác diễn ra cùng lúc.
    pub fn peer(&self) -> Peer {
        Peer {
            run_id: self.run_id.clone(),
            target: self.target.clone(),
            dir: self.dir(),
            lock: lock(&self.write, &self.target_path),
            agent: self.agent.clone(),
            dept: self.dept.clone(),
            reserve: self.budget_left,
        }
    }
}

/// Vùng bị khoá khi chạy: phạm vi ghi + file của việc được giao (Runner ghi vào đó trước và sau khi chạy).
pub fn lock(write: &[String], target_path: &str) -> Vec<String> {
    let mut v = write.to_vec();
    if !v.iter().any(|w| w == target_path) {
        v.push(target_path.to_string());
    }
    v
}

/// 1 lần chạy khác diễn ra cùng lúc (dù chỉ 1 đoạn) với lần chạy đang xét.
/// File trong vùng của nó, và file nhật ký `runs/.../<run_id>.*` của nó, không tính cho lần chạy đang xét.
#[derive(Debug, Clone)]
pub struct Peer {
    pub run_id: String,
    pub target: String,
    /// `runs/YYYY-MM`
    pub dir: String,
    pub lock: Vec<String>,
    pub agent: String,
    pub dept: String,
    /// Token giữ trước cho lần chạy này: trần của nó (`Spec::budget_left`). Runner dừng nó khi vượt,
    /// nên việc khác chỉ được dùng phần còn lại. `None` = không giới hạn.
    pub reserve: Option<u64>,
}

impl Peer {
    pub fn owns(&self, rel: &str) -> bool {
        // Đúng đường dẫn trong vùng khoá cũng tính (G17: file chat của lượt `/intake` nằm ngoài mọi phạm vi ghi, `guard::allowed` = false)
        rel.starts_with(&format!("{}/{}.", self.dir, self.run_id)) || self.lock.iter().any(|l| l == rel) || guard::allowed(&self.lock, rel)
    }
    pub fn log_rel(&self) -> String {
        format!("{}/{}.log", self.dir, self.run_id)
    }
}

/// Lý do `lock` phải chờ 1 lần chạy đang diễn ra (`None` = chạy cùng lúc được).
pub fn conflict(target: &str, lock: &[String], busy: &[Peer]) -> Option<String> {
    busy.iter().find_map(|p| {
        if p.target == target {
            return Some(format!("Đang chạy ({}).", p.run_id));
        }
        guard::scopes_overlap(lock, &p.lock).map(|(a, b)| {
            let same = if a == b { format!("`{a}`") } else { format!("`{a}` và `{b}`") };
            format!("Chờ {} ({}) xong: cùng vùng ghi {same}.", p.run_id, p.target)
        })
    })
}

// ---------- 1. Chuẩn bị ----------

fn ts(now: NaiveDateTime) -> String {
    now.format("%Y-%m-%d %H:%M").to_string()
}

/// Token tính vào ngân sách: vào + ghi cache + ra (+ đọc cache nếu `count_cache_reads`).
pub fn counted(r: &crate::model::Run, with_cache_reads: bool) -> u64 {
    r.input_tokens + r.cache_creation_tokens + r.output_tokens + if with_cache_reads { r.cache_read_tokens } else { 0 }
}

/// Tìm file chạy trong PATH (có đuôi .exe/.cmd trên Windows). Còn thử `~/.local/bin` (claude bản native) và `%LOCALAPPDATA%\agy\bin`.
pub fn find_bin(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.components().count() > 1 || p.is_absolute() {
        return p.is_file().then(|| p.to_path_buf());
    }
    let exts: Vec<String> = if cfg!(windows) { vec![".exe".into(), ".cmd".into(), ".bat".into(), String::new()] } else { vec![String::new()] };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default();
    if let Some(h) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        dirs.push(PathBuf::from(h).join(".local").join("bin"));
    }
    // Trình cài Antigravity CLI trên Windows đặt `agy` ở đây (G12.3)
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(l).join("agy").join("bin"));
    }
    dirs.iter().flat_map(|d| exts.iter().map(move |e| d.join(format!("{name}{e}")))).find(|f| f.is_file())
}

/// Prompt = nội dung `.claude/commands/<lệnh>.md` (bỏ frontmatter), thay `$ARGUMENTS`, thêm mã lần chạy (DEC-0013).
pub fn prompt(root: &Path, cmd: Cmd, target: &str, run_id: &str) -> Result<String> {
    let rel = format!(".claude/commands/{}.md", cmd.name());
    let t = normalize(&fs::read_to_string(root.join(&rel)).with_context(|| format!("không đọc được {rel}"))?);
    let body = frontmatter::parse(&t).map(|d| d.body).unwrap_or(t);
    Ok(format!("{}\n\nMã lần chạy: {run_id}", body.trim().replace("$ARGUMENTS", target)))
}

/// Đọc file prompt, bỏ frontmatter (nếu có).
fn read_body(root: &Path, rel: &str) -> Result<String> {
    let t = normalize(&fs::read_to_string(root.join(rel)).with_context(|| format!("không đọc được {rel}"))?);
    Ok(frontmatter::parse(&t).map(|d| d.body).unwrap_or(t).trim().to_string())
}

/// Mỗi mục Bàn giao nạp vào hồ sơ dài tối đa bấy nhiêu ký tự (G9.1).
pub const HANDOFF_MAX_CHARS: usize = 1500;

/// Cắt `s` còn tối đa `max` ký tự, ở ranh giới dòng, ghi `…(đã cắt)`.
fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out = String::new();
    for l in s.lines() {
        if out.chars().count() + l.chars().count() + 1 > max {
            break;
        }
        out.push_str(l);
        out.push('\n');
    }
    if out.is_empty() {
        // 1 dòng rất dài: cắt giữa dòng
        out = s.chars().take(max).collect();
        out.push('\n');
    }
    out + "…(đã cắt)"
}

/// Phần "Bàn giao từ các task trước" cho task `t` (G9.1): mỗi task trực tiếp trong `depends_on` (không đi tiếp xuống)
/// gồm tên, người làm, trạng thái, Output, mục `## Bàn giao` (cắt [`HANDOFF_MAX_CHARS`]) và lần chấm gần nhất.
/// Task cũ chưa có Bàn giao: dòng Log cuối của người làm. `None` khi task không phụ thuộc task nào.
pub fn handoffs(o: &Office, t: &crate::model::Task) -> Option<String> {
    if t.depends_on.is_empty() {
        return None;
    }
    let mut parts = vec![
        "## Bàn giao từ các task trước (hệ thống nạp sẵn)\n\n\
         Tóm tắt người làm các task trong `depends_on` để lại. Cần chi tiết thì mở file Output."
            .to_string(),
    ];
    for d in &t.depends_on {
        let Some(x) = o.tasks.iter().find(|x| &x.id == d) else {
            parts.push(format!("### {d}\n(Không tìm thấy task này.)"));
            continue;
        };
        let who = if x.dept.is_empty() { x.owner.clone() } else { format!("{}/{}", x.owner, x.dept) };
        let mut s = format!("### {} · {} · {who} · {}\n", x.id, x.title, x.status);
        if !x.outputs.is_empty() {
            s += &format!("Output: {}\n", x.outputs.join(", "));
        }
        if x.handoff.is_empty() {
            s += "(Chưa có mục Bàn giao. Đọc file Output.)\n";
            if let Some(e) = x.log.iter().rev().find(|e| e.actor == x.owner) {
                s += &format!("Log cuối của {}: {} {}\n", x.owner, e.ts, e.message);
            }
        } else {
            s += &clip(&x.handoff, HANDOFF_MAX_CHARS);
            s.push('\n');
        }
        if !x.review_last.is_empty() {
            s += &format!("Review gần nhất: {}\n", x.review_last);
        }
        parts.push(s.trim_end().to_string());
    }
    Some(parts.join("\n\n"))
}

/// Số `quyet_dinh` gần nhất của dự án nạp vào hồ sơ (G9.3).
pub const DECISIONS_IN_PROFILE: usize = 5;

fn decisions_text(o: &Office, project: &str) -> Option<String> {
    let ds = crate::room::decisions(o, project, DECISIONS_IN_PROFILE);
    (!ds.is_empty()).then(|| format!("### Quyết định gần đây trong phòng dự án {project}\n\n{}", ds.iter().map(|m| format!("{} {}", m.thread, crate::room::render_message(m))).collect::<String>().trim_end()))
}

/// Phần "Phòng dự án" của hồ sơ `/work` (`work = true`) và `/review` (G9.3, spec mục 8.4): các chủ đề dính tới task
/// (đủ nội dung), và với `/work` thêm danh sách chủ đề đang mở của dự án (chỉ tiêu đề) và các quyết định gần đây.
/// `None` khi không có gì để nạp.
pub fn room_context(o: &Office, t: &crate::model::Task, work: bool) -> Option<String> {
    use crate::room;
    let all = room::threads(o);
    let mine: Vec<&room::Thread> = all.iter().filter(|x| x.project == t.project && room::linked(o, x, &t.id)).collect();
    let mut parts = vec![];
    if !mine.is_empty() {
        let body: Vec<String> = mine.iter().map(|x| room::render_thread(o, x, 30).trim_end().to_string()).collect();
        let note = if work {
            "Đọc trước khi làm tiếp: câu trả lời của đồng nghiệp, quyết định của PM, CEO có hiệu lực với task này."
        } else {
            "`quyet_dinh` của PM về cách hiểu tiêu chí có hiệu lực khi chấm (PM không đổi được nội dung tiêu chí)."
        };
        parts.push(format!("### Chủ đề trong phòng dự án dính tới {}\n\n{note}\n\n{}", t.id, body.join("\n\n")));
    }
    if work {
        let others: Vec<&room::Thread> = all.iter().filter(|x| x.project == t.project && x.is_open() && !mine.iter().any(|m| m.id == x.id)).collect();
        if !others.is_empty() {
            parts.push(format!("### Chủ đề khác đang mở trong dự án {}\n\n{}", t.project, room::render_list(o, &others).trim_end()));
        }
        parts.extend(decisions_text(o, &t.project));
    }
    (!parts.is_empty()).then(|| format!("## Phòng dự án (hệ thống nạp sẵn)\n\n{}", parts.join("\n\n")))
}

/// Phần nạp sẵn cho lượt `/reply` (spec mục 8.2): trả lời với tư cách ai, Bàn giao của task được hỏi,
/// toàn bộ chủ đề, các quyết định gần đây của dự án.
pub fn reply_context(o: &Office, thread: &str, who: &str) -> String {
    use crate::room;
    let all = room::threads(o);
    let Some(th) = all.iter().find(|t| t.id == thread) else {
        return format!("## Lượt trả lời\n\n(Không tìm thấy chủ đề {thread}.)");
    };
    let mut parts = vec![if who == "pm" {
        format!("## Lượt trả lời trong phòng dự án (hệ thống nạp sẵn)\n\nBạn trả lời chủ đề `{thread}` với tư cách `@pm`.")
    } else {
        format!(
            "## Lượt trả lời trong phòng dự án (hệ thống nạp sẵn)\n\nBạn trả lời chủ đề `{thread}` với tư cách người làm `{who}`: \
             đồng nghiệp hỏi về task bạn đã làm. Dưới đây là phần bạn đã bàn giao."
        )
    }];
    if let Some(x) = o.tasks.iter().find(|x| x.id == who) {
        let mut s = format!("### {} · {} · {}\n", x.id, x.title, x.status);
        if !x.outputs.is_empty() {
            s += &format!("Output: {}\n", x.outputs.join(", "));
        }
        s += &if x.handoff.is_empty() { "(Chưa có mục Bàn giao. Đọc file Output.)".to_string() } else { clip(&x.handoff, HANDOFF_MAX_CHARS) };
        parts.push(s.trim_end().to_string());
    }
    parts.push(format!("### Chủ đề\n\n{}", room::render_thread(o, th, 100).trim_end()));
    parts.extend(decisions_text(o, &th.project));
    // PM xử lý `de_xuat_task` (G9.4): giới hạn tự duyệt của chủ đề này
    if who == "pm" {
        let lim = spawn_limits(o, th, "");
        let dir = o.tasks.iter().find(|t| t.id == th.task).map(|t| spawn_scope(&t.path)).unwrap_or_default();
        let budget = lim.budget_left.map_or("không giới hạn".to_string(), |l| format!("{l} token"));
        parts.push(format!(
            "### Task phát sinh (khi chủ đề có `de_xuat_task`)\n\n\
             - Chỉ tạo **file mới** `{dir}` (đánh mã tiếp theo theo `CLAUDE.md` mục 3), không sửa task có sẵn, rồi gửi `quyet_dinh` có `new_tasks`.\n\
             - Tự duyệt (`status: todo`): còn **{}** task trong chủ đề này, tổng `budget_tokens` của chúng không quá **{budget}** (phần còn lại của ngân sách dự án).\n\
             - Vượt giới hạn, hoặc việc nằm ngoài \"Phạm vi\" của `project.md`: tạo `status: blocked`, `blocked_reason: \"{SPAWN_BLOCKED} từ {}: <lý do>\"`. CEO duyệt bằng nút Gỡ chặn.\n\
             - Không cần thêm việc: gửi `quyet_dinh` không có `new_tasks`, ghi lý do.\n\
             - Hệ thống tự thêm task mới vào `depends_on` của task đề xuất. Không tự sửa task đó.",
            lim.slots, th.id
        ));
    }
    parts.join("\n\n")
}

/// Hồ sơ nhân viên Rust nạp sẵn qua `--append-system-prompt-file` (agent không cần tự mở các file này):
/// file vai trò + file phòng ban của task. Reviewer được nạp thêm file vai trò của người làm để lấy "Tiêu chí duyệt".
/// `extra`: phần thêm ở cuối (G9: Bàn giao từ các task trước, [`handoffs`]).
pub fn profile(root: &Path, agent: &str, dept: &str, doer: Option<&str>, extra: Option<&str>) -> Result<String> {
    let mut parts = vec![format!(
        "# Hồ sơ nhân viên (hệ thống đã nạp sẵn, không cần mở lại các file dưới đây)\n\n\
         Bạn là vai trò `{agent}`{}. Trong `[...]` của Log, ghi đúng `{agent}`.",
        if dept.is_empty() { String::new() } else { format!(", làm cho phòng ban `{dept}`") }
    )];
    let role = role_file(agent);
    parts.push(format!("## Vai trò của bạn: `{agent}` (nguồn: `{role}`)\n\n{}", read_body(root, &role)?));
    if let Some(d) = doer.filter(|d| *d != agent) {
        let f = role_file(d);
        parts.push(format!("## Vai trò của người làm task: `{d}` (nguồn: `{f}`). Dùng mục \"Tiêu chí duyệt\" để chấm\n\n{}", read_body(root, &f)?));
    }
    if !dept.is_empty() {
        let f = dept_file(dept);
        parts.push(format!("## Phòng ban: `{dept}` (nguồn: `{f}`)\n\n{}", read_body(root, &f)?));
    }
    if let Some(x) = extra {
        parts.push(x.to_string());
    }
    Ok(parts.join("\n\n---\n\n") + "\n")
}

/// G14: lý do task chưa chạy được vì đợt (yêu cầu) của nó chưa được duyệt. `None` = được chạy (hoặc task không ghi `request`).
pub fn wave_wait(o: &Office, t: &crate::model::Task) -> Option<String> {
    use crate::model::RequestStatus as R;
    if t.request.is_empty() {
        return None;
    }
    match o.requests.iter().find(|r| r.id == t.request).map(|r| r.status) {
        Some(R::Approved | R::Done) => None,
        Some(R::Rejected) => Some(format!("Đợt {} đã bị CEO từ chối.", t.request)),
        Some(_) => Some(format!("Đợt {} chưa được duyệt kế hoạch.", t.request)),
        None => Some(format!("Không tìm thấy yêu cầu {} của task.", t.request)),
    }
}

/// Tiêu đề mục Đội hiện có trong hồ sơ PM (G16).
pub const TEAM_TITLE: &str = "## Đội hiện có (hệ thống nạp sẵn từ vo.toml)";

/// G16 (spec mục 4b.3): các vai trò thực thi và phòng ban đang bật, theo thứ tự hiện, kèm tên hiển thị và mô tả.
/// PM chỉ được giao `owner`/`dept` trong 2 bảng này.
pub fn team_context(cfg: &Config) -> String {
    let cell = |s: &str| s.replace('|', "/").replace('\n', " ");
    let mut s = format!(
        "{TEAM_TITLE}\n\nDanh sách này mới hơn mọi danh sách vai trò ghi trong `pm.md`. `owner` chỉ được là 1 vai trò ở bảng 1, \
         `dept` chỉ được là 1 phòng ban ở bảng 2. Cột \"Làm gì\" trống thì đọc file vai trò/phòng ban để biết.\n\n\
         | Vai trò (`owner`) | Tên | Làm gì |\n|---|---|---|\n"
    );
    for name in cfg.roles_sorted().iter().filter(|n| !matches!(n.as_str(), "pm" | "reviewer")) {
        let a = &cfg.agents[name];
        if a.enabled {
            s += &format!("| `{name}` | {} | {} |\n", cell(if a.label.is_empty() { crate::web::fmt::agent_label(name) } else { a.label.clone() }.as_str()), cell(&a.description));
        }
    }
    s += "\n| Phòng ban (`dept`) | Tên | Làm gì |\n|---|---|---|\n";
    for name in cfg.depts_sorted() {
        let d = &cfg.depts[&name];
        if d.enabled {
            s += &format!("| `{name}` | {} | {} |\n", cell(if d.label.is_empty() { crate::web::fmt::dept_label(&name) } else { d.label.clone() }.as_str()), cell(&d.description));
        }
    }
    s.trim_end().to_string()
}

/// G14: phần hồ sơ thêm cho lượt lập kế hoạch của PM: các dự án đang có, để chọn thêm đợt vào dự án cũ hay mở dự án mới.
pub fn plan_context(o: &Office) -> Option<String> {
    use crate::model::ProjectStatus as P;
    let mut ps: Vec<&crate::model::Project> = o.projects.iter().filter(|p| p.status != P::Cancelled).collect();
    if ps.is_empty() {
        return None;
    }
    // Đang mở trước, rồi mới nhất trước; tối đa 15 dự án
    ps.sort_by(|a, b| (a.status == P::Done).cmp(&(b.status == P::Done)).then(b.id.cmp(&a.id)));
    ps.truncate(15);
    let mut s = String::from(
        "## Dự án đang có (hệ thống nạp sẵn)\n\n\
         Trước khi tạo dự án mới, xem yêu cầu có cùng mục tiêu, là giai đoạn sau, hoặc là việc vận hành của 1 dự án dưới đây không. \
         Có thì **thêm đợt vào dự án đó** (vai trò PM, mục \"Thêm đợt\").\n\n\
         | Dự án | Tên | Trạng thái | Đợt (yêu cầu) | Việc xong/tổng | Mục tiêu |\n|---|---|---|---|---|---|\n",
    );
    for p in ps {
        let ts: Vec<&crate::model::Task> = o.tasks.iter().filter(|t| t.project == p.id && t.status != TaskStatus::Cancelled).collect();
        let done = ts.iter().filter(|t| t.status == TaskStatus::Done).count();
        let st = if p.ongoing { format!("{} · thường trực", p.status.as_str()) } else { p.status.as_str().to_string() };
        let reqs = if p.requests.is_empty() { "—".to_string() } else { p.requests.join(", ") };
        s.push_str(&format!("| {} | {} | {st} | {reqs} | {done}/{} | {} |\n", p.id, one_line(&p.title), ts.len(), one_line(&p.goal)));
    }
    s.push_str("\nChi tiết 1 dự án: đọc `projects/<thư mục>/project.md`.");
    Some(s)
}

/// Kết quả kiểm tra điều kiện chạy 1 mã (dùng chung cho nút ▶ và Dispatcher).
#[derive(Debug, Clone)]
pub struct Checked {
    pub cmd: Cmd,
    pub target_path: String,
    pub agent: String,
    /// Phòng ban của task (rỗng nếu là REQ hoặc task không ghi `dept`)
    pub dept: String,
    /// Vai trò của người làm task (để Reviewer lấy Tiêu chí duyệt)
    pub doer: Option<String>,
    pub needs_plan_approval: bool,
    /// Phải chuyển todo → doing khi giao
    pub dispatch: bool,
    /// Token còn được dùng trong lần chạy này (nhỏ nhất của task, ngày, tuần). `None` = không giới hạn.
    pub budget_left: Option<u64>,
    /// Phạm vi ghi cụ thể ([`guard::expand`])
    pub write: Vec<String>,
    /// Task tính ngân sách ([`Spec::task`])
    pub task: String,
    /// Lượt `/reply`: trả lời thay ai ([`Spec::reply_for`])
    pub reply_for: String,
}

impl Checked {
    /// Vùng bị khoá nếu chạy ([`lock`]).
    pub fn lock(&self) -> Vec<String> {
        lock(&self.write, &self.target_path)
    }
}

/// Câu trong lý do chờ khi ngân sách còn nhưng đang giữ trước cho việc đang chạy (Dispatcher nhận ra để hiện là "chờ việc khác").
pub const RESERVED_LOG: &str = "đang giữ trước cho việc đang chạy";

/// Kiểm tra điều kiện chạy `target` (không ghi gì): trạng thái, phụ thuộc, dự án đã duyệt, agent bật, ngân sách.
/// `busy`: các lần chạy đang diễn ra. Trần token của chúng được giữ trước: trừ vào ngân sách ngày, tuần của
/// cùng vai trò và cùng phòng ban, để nhiều việc chạy cùng lúc không tiêu quá giới hạn.
pub fn check(o: &Office, cfg: &Config, target: &str, now: NaiveDateTime, busy: &[Peer]) -> Result<Checked> {
    let today = now.format("%Y-%m-%d").to_string();
    let week = (now.date() - CDuration::days(now.weekday().num_days_from_monday() as i64)).format("%Y-%m-%d").to_string();
    let with_cache = cfg.budget.count_cache_reads;

    let mut dept = String::new();
    let mut doer = None;
    let mut outputs = vec![];
    let mut task_id = target.to_string();
    let mut reply_for = String::new();
    let (cmd, target_path, agent, needs_plan_approval, dispatch) = if target.starts_with("TH-") {
        if !cfg.room.enabled {
            bail!("Phòng dự án đang tắt (`[room] enabled = false` trong vo.toml).");
        }
        let all = crate::room::threads(o);
        let th = all.iter().find(|t| t.id == target).with_context(|| format!("không có chủ đề {target}"))?;
        if th.closed {
            bail!("{target} đã đóng (có quyết định, hoặc task đã xong).");
        }
        let (who, asker) = reply_due(o, cfg, th, now)?;
        let t = o.tasks.iter().find(|t| t.id == asker).with_context(|| format!("không tìm thấy task {asker} của người hỏi"))?;
        let agent = if who == "pm" {
            "pm".to_string()
        } else {
            let x = o.tasks.iter().find(|x| x.id == who).with_context(|| format!("không tìm thấy {who}"))?;
            dept = x.dept.clone();
            x.owner.clone()
        };
        task_id = t.id.clone();
        reply_for = who;
        (Cmd::Reply, t.path.clone(), agent, false, false)
    } else if target.starts_with("T-") {
        let t = o.tasks.iter().find(|t| t.id == target).with_context(|| format!("không tìm thấy {target} (hoặc file lỗi)"))?;
        dept = t.dept.clone();
        doer = Some(t.owner.clone());
        outputs = guard::output_scope(&t.path, &t.id, &t.outputs);
        match t.status {
            TaskStatus::Todo => {
                let open: Vec<String> = t
                    .depends_on
                    .iter()
                    .filter(|d| o.tasks.iter().find(|x| &&x.id == d).is_none_or(|x| x.status != TaskStatus::Done))
                    .cloned()
                    .collect();
                if !open.is_empty() {
                    bail!("{target} còn chờ {} xong.", open.join(", "));
                }
                let p = o.projects.iter().find(|p| p.id == t.project);
                if p.is_none_or(|p| p.status != crate::model::ProjectStatus::Active) {
                    bail!("Dự án {} chưa ở trạng thái Đang chạy (chưa được duyệt?).", t.project);
                }
                // G14: đợt (yêu cầu) của task phải được duyệt, kể cả khi dự án đã chạy từ trước
                if let Some(why) = wave_wait(o, t) {
                    bail!("{why}");
                }
                if t.attempts >= cfg.dispatcher.max_attempts {
                    bail!("{target} đã bị trả lại {} lần (tối đa {}). CEO cần quyết định trước.", t.attempts, cfg.dispatcher.max_attempts);
                }
                (Cmd::Work, t.path.clone(), t.owner.clone(), false, true)
            }
            TaskStatus::Doing => (Cmd::Work, t.path.clone(), t.owner.clone(), false, false),
            TaskStatus::Review => (Cmd::Review, t.path.clone(), "reviewer".to_string(), false, false),
            s => bail!("{target} đang {}: không có gì để chạy.", s.as_str()),
        }
    } else if target.starts_with("REQ-") {
        let r = o.requests.iter().find(|r| r.id == target).with_context(|| format!("không tìm thấy {target}"))?;
        use crate::model::RequestStatus as R;
        if !matches!(r.status, R::New | R::Planning) {
            bail!("{target} đang {}: PM chỉ lập kế hoạch cho yêu cầu mới hoặc đang lập.", r.status.as_str());
        }
        (Cmd::Plan, r.path.clone(), "pm".to_string(), r.needs_plan_approval, false)
    } else if target.starts_with("CHAT-") {
        // G17: lượt PM trả lời CEO. Chỉ đọc; tin của PM do Runner ghi vào file chat sau bước guard
        if !cfg.intake.enabled {
            bail!("Giao việc bằng trò chuyện đang tắt (`[intake] enabled = false` trong vo.toml).");
        }
        let c = crate::chat::load(&o.root, target)?;
        if !c.is_open() {
            bail!("{target} đã giao hoặc đã đóng.");
        }
        if !c.awaiting_pm() {
            bail!("{target} không có tin nào của CEO đang chờ PM trả lời.");
        }
        if c.pm_turns() >= cfg.intake.max_turns {
            bail!("PM đã trả lời đủ {} lượt trong {target}.", cfg.intake.max_turns);
        }
        (Cmd::Intake, c.rel(), "pm".to_string(), false, false)
    } else {
        bail!("mã không hợp lệ: {target}");
    };

    let a = cfg.agents.get(&agent).with_context(|| format!("vo.toml không có agent `{agent}`"))?;
    if !a.enabled {
        bail!("Agent {agent} đang tắt trong vo.toml.");
    }
    // B6: task sửa repo code thật. Repo phải có trong vo.toml; lần `/work` đầu cần repo dùng được để tạo worktree
    if matches!(cmd, Cmd::Work | Cmd::Review)
        && let Some(t) = o.tasks.iter().find(|t| t.id == target)
        && let Some(rc) = crate::repo::of_task(cfg, t)?
        && cmd == Cmd::Work
        && !o.root.join(crate::repo::worktree_rel(&t.id)).join(".git").exists()
    {
        crate::repo::check_repo(&o.root, &t.repo, rc)?;
    }
    // Bộ não chưa gắn được phòng dự án (G12.5): không nhận lượt `/reply`
    if cmd == Cmd::Reply && !a.brain.supports_room(cfg) {
        bail!("{agent} dùng {}, chưa trả lời được trong phòng dự án ({}). CEO trả lời thay, hoặc bấm Bỏ qua.", a.brain.label(), a.brain.no_room_hint());
    }
    let d = if dept.is_empty() {
        None
    } else {
        let d = cfg.depts.get(&dept).with_context(|| format!("vo.toml không có phòng ban `{dept}`"))?;
        // Phòng ban tắt: không giao việc mới, nhưng việc đang chờ duyệt vẫn được duyệt cho xong
        if !d.enabled && cmd == Cmd::Work {
            bail!("Phòng ban {dept} đang tắt trong vo.toml.");
        }
        Some(d)
    };

    // Ngân sách (token mới; cache đọc tính hay không theo vo.toml)
    let used = |f: &dyn Fn(&crate::model::Run) -> bool| -> u64 { o.runs.iter().filter(|r| f(r)).map(|r| counted(r, with_cache)).sum() };
    // Token giữ trước cho các lần chạy đang diễn ra, theo từng loại giới hạn. Phần đã tiêu tới giờ đã nằm trong
    // `o.runs` (đọc từ `.log` khi chưa có `.json`), nên chỉ giữ thêm phần còn lại tới trần. Đã có `.json` = đã xong.
    let live: Vec<(&Peer, u64)> = busy
        .iter()
        .filter(|p| p.target != target && !o.root.join(format!("{}/{}.json", p.dir, p.run_id)).exists())
        .filter_map(|p| {
            let spent = o.runs.iter().find(|r| r.id == p.run_id).map_or(0, |r| counted(r, with_cache));
            p.reserve.map(|c| (p, c.saturating_sub(spent)))
        })
        .collect();
    let held = |f: &dyn Fn(&Peer) -> bool| -> (u64, usize) {
        let ps: Vec<u64> = live.iter().filter(|(p, _)| f(p)).map(|(_, r)| *r).collect();
        (ps.iter().sum(), ps.len())
    };
    let wait_for = |what: &str, limit: u64, u: u64, (r, n): (u64, usize)| -> Result<u64> {
        if limit > 0 && r > 0 && u + r >= limit {
            bail!("{what}: còn {} / {limit} token nhưng {RESERVED_LOG} ({n} việc giữ {r}). Chờ 1 việc xong.", limit - u);
        }
        Ok(u + r)
    };
    let mut left: Option<u64> = None;
    let mut cap = |limit: u64, u: u64| {
        if limit > 0 {
            let l = limit.saturating_sub(u);
            left = Some(left.map_or(l, |x| x.min(l)));
        }
    };
    if !matches!(cmd, Cmd::Plan | Cmd::Intake) {
        // Lượt `/reply` tính vào ngân sách task của người hỏi (spec G9 mục 8.2)
        let t = o.tasks.iter().find(|t| t.id == task_id).unwrap();
        let u = used(&|r| r.task == task_id);
        if t.budget_tokens > 0 && u >= t.budget_tokens {
            bail!("{task_id} đã dùng {u} / {} token ngân sách. CEO tăng `budget_tokens` hoặc huỷ task.", t.budget_tokens);
        }
        cap(t.budget_tokens, u);
    }
    let u = used(&|r| r.started.as_str() >= today.as_str());
    if cfg.budget.daily_tokens > 0 && u >= cfg.budget.daily_tokens {
        bail!("Hôm nay đã dùng {u} / {} token. Chờ sang ngày mai hoặc tăng `daily_tokens`.", cfg.budget.daily_tokens);
    }
    let u = wait_for("Ngân sách ngày", cfg.budget.daily_tokens, u, held(&|_| true))?;
    cap(cfg.budget.daily_tokens, u);
    let u = used(&|r| r.agent == agent && r.started.as_str() >= week.as_str());
    if a.weekly_tokens > 0 && u >= a.weekly_tokens {
        bail!("{agent} đã dùng {u} / {} token tuần này.", a.weekly_tokens);
    }
    let u = wait_for(&format!("Ngân sách tuần của {agent}"), a.weekly_tokens, u, held(&|p| p.agent == agent))?;
    cap(a.weekly_tokens, u);
    if let Some(d) = d {
        let u = used(&|r| r.dept == dept && r.started.as_str() >= week.as_str());
        if d.weekly_tokens > 0 && u >= d.weekly_tokens {
            bail!("Phòng ban {dept} đã dùng {u} / {} token tuần này.", d.weekly_tokens);
        }
        let u = wait_for(&format!("Ngân sách tuần của phòng {dept}"), d.weekly_tokens, u, held(&|p| p.dept == dept))?;
        cap(d.weekly_tokens, u);
    }
    let task_file = if cmd == Cmd::Plan { "" } else { target_path.as_str() };
    // Lượt `/reply`: chỉ nhắn, không ghi file nào. PM được tạo task phát sinh trong dự án của chủ đề (G9.4, kiểm ở `violations`)
    let write = match cmd {
        Cmd::Reply if agent == "pm" => vec![spawn_scope(&target_path)],
        Cmd::Reply | Cmd::Intake => vec![],
        _ => guard::expand(&a.write, task_file, &outputs),
    };
    Ok(Checked { cmd, target_path, agent, dept, doer, needs_plan_approval, dispatch, budget_left: left, write, task: task_id, reply_for })
}

/// Người cần trả lời tiếp trong chủ đề `th` (theo thứ tự được hỏi) và task của người hỏi (tính ngân sách).
/// Bỏ qua: `@ceo` (CEO tự trả lời trên web); người đã trả lời đủ `replies_per_agent` lần; người đã có 1 lượt
/// trả lời sau câu hỏi mà không ra kết quả (trừ khi bị giới hạn gói hoặc app tắt giữa chừng): chờ CEO.
pub fn reply_due(o: &Office, cfg: &Config, th: &crate::room::Thread, now: NaiveDateTime) -> Result<(String, String)> {
    let mut why = vec![];
    if th.agent_messages >= cfg.room.messages_per_thread as usize {
        bail!("{} đã đủ {} tin của nhân viên: chờ CEO chốt.", th.id, cfg.room.messages_per_thread);
    }
    for (asker, who, at) in &th.pending {
        if who == "ceo" {
            continue;
        }
        let n = crate::room::replies(o, th, who);
        if n >= cfg.room.replies_per_agent as usize {
            why.push(format!("@{who} đã trả lời {n} lần (tối đa {}): chờ CEO chốt", cfg.room.replies_per_agent));
            continue;
        }
        let mine: Vec<&crate::model::Run> = o.runs.iter().filter(|r| r.thread == th.id && &r.reply_for == who && r.started.as_str() >= at.as_str()).collect();
        // Lỗi tạm thời (G11 1.5): chưa quá số lần thì không tính là "đã thử", nhưng chờ backoff
        let k = mine.iter().filter(|r| r.exit == RunExit::Transient.as_str()).count() as u32;
        let retry = k > 0 && k <= cfg.dispatcher.transient_retries;
        let tried = mine
            .iter()
            .rfind(|r| r.exit != RunExit::RateLimited.as_str() && !r.summary.contains(RECOVER_LOG) && !(retry && r.exit == RunExit::Transient.as_str()));
        if let Some(r) = tried {
            why.push(format!("lượt trả lời của @{who} ({}) kết thúc `{}` mà chưa có câu trả lời: chờ CEO", r.id, r.exit));
            continue;
        }
        if retry && let Some(r) = mine.iter().rfind(|r| r.exit == RunExit::Transient.as_str()) {
            let ended = NaiveDateTime::parse_from_str(&r.ended, "%Y-%m-%dT%H:%M:%S").unwrap_or(now);
            let at = ended + CDuration::minutes(transient_backoff(cfg, k) as i64);
            if now < at {
                why.push(format!("{TRANSIENT_LOG} (mạng/API) ở lượt trả lời của @{who}: tự chạy lại lúc {} (lần {k}/{})", at.format("%H:%M"), cfg.dispatcher.transient_retries));
                continue;
            }
        }
        let asker = if asker.starts_with("T-") { asker.clone() } else { th.task.clone() };
        return Ok((who.clone(), asker));
    }
    if why.is_empty() {
        bail!("{} không chờ nhân viên nào trả lời.", th.id);
    }
    bail!("{}: {}.", th.id, why.join("; "))
}

/// Kiểm tra điều kiện, chọn lệnh, giao việc (todo → doing). Lỗi = không ghi gì.
/// `busy`: các lần chạy đang diễn ra. Vùng ghi trùng với 1 trong số đó thì không chạy ([`conflict`]).
pub fn prepare(root: &Path, opts: &Options, target: &str, now: NaiveDateTime, busy: &[Peer]) -> Result<Spec> {
    prepare_as(root, opts, target, now, busy, None)
}

/// Như [`prepare`], chạy bằng bộ não `brain` thay cho bộ não của vai trò (G12.4: bộ não dự phòng khi bị giới hạn gói).
/// Bộ não khác bộ não của vai trò thì không dùng `model` của vai trò (dùng model mặc định của bộ não đó).
pub fn prepare_as(root: &Path, opts: &Options, target: &str, now: NaiveDateTime, busy: &[Peer], brain: Option<Brain>) -> Result<Spec> {
    let o = Office::load(root);
    let cfg: &Config = o.config.as_ref().context("vo.toml lỗi, xem trang Cần duyệt")?;
    let checked = check(&o, cfg, target, now, busy)?;
    if let Some(why) = conflict(target, &checked.lock(), busy) {
        bail!("{target}: {why}");
    }
    let Checked { cmd, target_path, agent, dept, doer, needs_plan_approval, dispatch, budget_left, write, task, reply_for } = checked;
    let role = &cfg.agents[&agent];
    let brain = brain.unwrap_or(role.brain);
    if cmd == Cmd::Reply && !brain.supports_room(cfg) {
        bail!("{target}: {} chưa trả lời được trong phòng dự án ({}).", brain.label(), brain.no_room_hint());
    }
    let mut own = role.clone();
    if brain != role.brain {
        own.model.clear();
    }
    // G17: lượt trò chuyện chỉ đọc file, model riêng nếu `[intake] model` có đặt
    if cmd == Cmd::Intake {
        own.allowed_tools = INTAKE_TOOLS.iter().map(|s| s.to_string()).collect();
        if brain == role.brain && !cfg.intake.model.trim().is_empty() {
            own.model = cfg.intake.model.trim().to_string();
        }
    }
    // B6: task có `repo`. `/work`: tạo (hoặc dùng lại) worktree, chạy trong đó, thêm công cụ của repo. `/review`: chỉ đọc
    let repo_task = o.tasks.iter().find(|t| t.id == target && !t.repo.is_empty() && matches!(cmd, Cmd::Work | Cmd::Review));
    let repo_run = match repo_task {
        Some(t) => {
            if brain != Brain::Claude {
                bail!("{target} sửa repo `{}`: B6 mới chạy được với Claude ({} chưa hỗ trợ chạy trong worktree).", t.repo, brain.label());
            }
            let rc = crate::repo::of_task(cfg, t)?.unwrap().clone();
            let rel = crate::repo::worktree_rel(&t.id);
            let worktree = if cmd == Cmd::Work { crate::repo::ensure_worktree(root, &t.repo, &rc, &t.id)? } else { root.join(&rel) };
            if cmd == Cmd::Work {
                own.allowed_tools.extend(rc.allowed_tools.iter().filter(|x| !role.allowed_tools.contains(x)).cloned());
            }
            Some(RepoRun { name: t.repo.clone(), cfg: rc, worktree, worktree_rel: rel, branch: crate::repo::branch(&t.id), git_name: cfg.git.name.clone(), git_email: cfg.git.email.clone() })
        }
        None => None,
    };
    let a = &own;
    let model = brain.cli_model(a).unwrap_or_default();
    // Bộ não chưa gắn được phòng dự án (G12.5): chạy như phòng tắt (lượt `/reply` đã bị [`check`] chặn)
    let room_on = cfg.room.enabled && brain.supports_room(cfg);
    let extra = match cmd {
        Cmd::Work => o.tasks.iter().find(|t| t.id == target).and_then(|t| {
            let checks = cfg.checks.enabled.then(|| crate::checks::profile_part(root, t)).flatten();
            let parts: Vec<String> = [handoffs(&o, t), room_on.then(|| room_context(&o, t, true)).flatten(), crate::proposal::profile_part(&o, cfg, t), checks, crate::lessons::profile_part(root, &t.owner, &t.dept)].into_iter().flatten().collect();
            (!parts.is_empty()).then(|| parts.join("\n\n---\n\n"))
        }),
        Cmd::Review => o.tasks.iter().find(|t| t.id == target).and_then(|t| room_on.then(|| room_context(&o, t, false)).flatten()),
        Cmd::Reply => Some(reply_context(&o, target, &reply_for)),
        Cmd::Plan => plan_context(&o),
        Cmd::Intake => {
            let parts: Vec<String> = [plan_context(&o), crate::chat::recent_requests(&o)].into_iter().flatten().collect();
            (!parts.is_empty()).then(|| parts.join("\n\n---\n\n"))
        }
    };
    // B6: phần repo code thật (worktree, lệnh được phép, test đỏ lần trước / diff cho Reviewer)
    let extra = match (repo_task, &repo_run) {
        (Some(t), Some(r)) => {
            let last = last_test(&o, &t.id);
            let part = if cmd == Cmd::Work {
                let red = last.filter(|(_, x)| !x.passed).map(|(run, x)| {
                    let out = fs::read_to_string(root.join(&x.log)).unwrap_or_default();
                    (run, x.cmd.clone(), crate::repo::tail(&out, crate::repo::TEST_TAIL_LINES, crate::repo::TEST_TAIL_CHARS))
                });
                crate::repo::work_context(root, &r.name, &r.cfg, t, &r.worktree, red)
            } else {
                crate::repo::review_context(root, &r.name, &r.cfg, t, &r.worktree, last.map(|(run, x)| (run, x.passed, x.cmd)))
            };
            Some(match extra {
                Some(e) => format!("{part}\n\n---\n\n{e}"),
                None => part,
            })
        }
        _ => extra,
    };
    // G16 (spec mục 4b.3): PM lập kế hoạch / tạo task phát sinh theo đội đang có trong vo.toml, không theo danh sách cứng trong pm.md
    // G17: lượt trò chuyện cũng cần biết đội, để hỏi CEO đúng việc mà đội làm được
    let extra = if agent == "pm" && matches!(cmd, Cmd::Plan | Cmd::Reply | Cmd::Intake) {
        let team = team_context(cfg);
        Some(match extra {
            Some(e) => format!("{e}\n\n---\n\n{team}"),
            None => team,
        })
    } else {
        extra
    };
    let profile_text = profile(root, &agent, &dept, doer.as_deref().filter(|_| cmd == Cmd::Review), extra.as_deref())?;

    // Mã lần chạy (không trùng)
    let base = format!("RUN-{}", now.format("%Y%m%d-%H%M%S"));
    let dir = root.join(format!("runs/{}", now.format("%Y-%m")));
    let mut run_id = base.clone();
    let mut n = 2;
    // Có .profile.md = lần chạy khác bắt đầu cùng giây (chưa kịp có .log)
    while ["log", "json", "profile.md"].iter().any(|e| dir.join(format!("{run_id}.{e}")).exists()) {
        run_id = format!("{base}-{n}");
        n += 1;
    }

    let bin_name = opts.bin.clone().or_else(|| std::env::var_os(brain.bin_env()).map(PathBuf::from)).unwrap_or_else(|| PathBuf::from(brain.bin(cfg)));
    let bin = find_bin(&bin_name.to_string_lossy()).with_context(|| format!("không tìm thấy `{}`. {}", bin_name.display(), brain.install_hint()))?;
    // Hồ sơ nhân viên ghi ra file cạnh log của lần chạy (để CEO xem lại agent đã được dặn gì)
    let profile_rel = format!("runs/{}/{run_id}.profile.md", now.format("%Y-%m"));
    let mut args = brain.args(&crate::brain::Invocation { cfg, agent: a, profile: &root.join(&profile_rel) });
    if cmd == Cmd::Intake && cfg.intake.typing {
        // G17 Đợt 2: chữ của PM hiện dần trong trang chat
        args.extend(brain.partial_flag().map(String::from));
    }
    let mut task_prompt = prompt(root, cmd, target, &run_id)?;
    if cmd == Cmd::Intake {
        let c = crate::chat::load(root, target)?;
        task_prompt = format!("{task_prompt}\n\n{}", crate::chat::turn_context(&c, cfg.intake.history_chars as usize, cfg.intake.max_turns));
    }
    let prompt = brain.full_prompt(root, task_prompt, &profile_text);
    // B6: `/work` chạy trong worktree, office/ thêm bằng `--add-dir`; `/review` chạy trong office/, đọc được worktree
    let cwd = repo_run.as_ref().filter(|_| cmd == Cmd::Work).map(|r| r.worktree.clone());
    if let Some(r) = &repo_run {
        let extra_dir = if cmd == Cmd::Work { Some(crate::repo::plain(root)) } else { r.worktree.join(".git").exists().then(|| crate::repo::plain(&r.worktree)) };
        if let Some(d) = extra_dir {
            args.extend(["--add-dir".to_string(), d.to_string_lossy().into_owned()]);
        }
    }
    fs::create_dir_all(&dir)?;
    write_atomic(&root.join(&profile_rel), profile_text.as_bytes())?;
    // Phòng dự án (G9.2): gắn MCP server `vo mcp` của riêng lần chạy này, cho phép thêm đúng các công cụ của nó (DEC-0033)
    if room_on && matches!(cmd, Cmd::Work | Cmd::Review | Cmd::Reply) {
        // Lượt `/reply` thay người làm T-xxxx: nhắn với tư cách T-xxxx (để chủ đề tính là T-xxxx đã trả lời)
        let (as_task, thread) = match cmd {
            Cmd::Reply if reply_for.starts_with("T-") => (reply_for.clone(), target.to_string()),
            Cmd::Reply => (task.clone(), target.to_string()),
            _ => (target.to_string(), String::new()),
        };
        let ident = crate::mcp::Ident { run: run_id.clone(), agent: agent.clone(), task: as_task, cmd: cmd.name().into(), thread };
        let exe = crate::mcp::vo_exe(&bin).context("không tìm thấy vo.exe để chạy phòng dự án (đặt biến VO_BIN, hoặc tắt [room] trong vo.toml)")?;
        let rel = mcp_rel(&run_id, now);
        let office = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let office = PathBuf::from(office.to_string_lossy().trim_start_matches(r"\\?\"));
        let server = crate::mcp::config_json(&exe, &office, &ident);
        write_atomic(&root.join(&rel), serde_json::to_string_pretty(&server)?.as_bytes())?;
        brain.attach_mcp(&mut args, &root.join(&rel), &server, &crate::mcp::allowed(&ident));
    }

    // Giao việc: ghi file TRƯỚC khi chụp trạng thái, nên không bị tính là thay đổi của agent
    let msg = match (cmd, dispatch) {
        (Cmd::Work, true) => format!("Giao cho {agent} ({run_id})"),
        (Cmd::Work, false) => format!("Chạy lại cho {agent} ({run_id})"),
        (Cmd::Review, _) => format!("Giao Reviewer kiểm duyệt ({run_id})"),
        (Cmd::Plan, _) => format!("Giao PM lập kế hoạch ({run_id})"),
        (Cmd::Reply, _) if reply_for.starts_with("T-") => format!("Giao {agent} trả lời {target} thay @{reply_for} ({run_id})"),
        (Cmd::Reply, _) => format!("Giao {agent} trả lời {target} ({run_id})"),
        (Cmd::Intake, _) => String::new(),
    };
    if cmd == Cmd::Intake {
        // File chat là JSONL, không có Log: ghi dấu lần chạy -> hội thoại để khôi phục khi app tắt giữa chừng ([`recover`])
        write_atomic(&dir.join(format!("{run_id}.chat")), target.as_bytes())?;
    } else {
        let full = root.join(&target_path);
        let mut text = normalize(&fs::read_to_string(&full)?);
        if dispatch {
            text = set_field(&text, "status", "doing")?;
        }
        text = append_log(&text, &format!("- {} [dispatcher] {msg}", ts(now)));
        write_atomic(&full, text.as_bytes())?;
    }

    Ok(Spec {
        run_id,
        cmd,
        target: target.to_string(),
        target_path: target_path.clone(),
        task,
        reply_for,
        agent,
        dept,
        prompt,
        brain,
        bin,
        args,
        timeout: opts.timeout.unwrap_or_else(|| if cmd == Cmd::Intake { Duration::from_secs(cfg.intake.timeout_secs.max(10)) } else { brain.timeout(cfg) }),
        write,
        started: now,
        needs_plan_approval,
        pre_files: if cmd == Cmd::Intake { vec![] } else { vec![target_path] },
        budget_left,
        count_cache_reads: cfg.budget.count_cache_reads,
        model,
        cwd,
        repo: repo_run,
    })
}

// ---------- 2. Chạy ----------

/// Sự kiện hiển thị trên màn Live (chia sẻ giữa lần chạy và web).
pub type Events = Arc<Mutex<Vec<LiveEvent>>>;

#[derive(Debug, Default)]
pub struct Exec {
    pub stream: String,
    pub stderr: String,
    pub code: Option<i32>,
    /// Killed (bấm Dừng) hoặc Timeout
    pub stopped: Option<RunExit>,
    pub duration_ms: u64,
    pub spawn_error: Option<String>,
    /// Bị dừng vì vượt ngân sách: (token đã dùng, giới hạn)
    pub over_budget: Option<(u64, u64)>,
    /// B6: commit trong worktree sau lần `/work` (Ok(mã) / Ok(None) = không có gì / Err(lý do))
    pub repo_commit: Option<std::result::Result<Option<String>, String>>,
    /// B6: kết quả lệnh test (chỉ khi agent kết thúc ổn và task đã sang `review`)
    pub test: Option<crate::repo::TestRun>,
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Kill cả cây tiến trình (claude có thể sinh tiến trình con: node, bash...).
pub fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill").args(["/F", "/T", "/PID", &pid.to_string()]).creation_flags(CREATE_NO_WINDOW).output();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("kill").args(["-9", &format!("-{pid}")]).output();
        let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).output();
    }
}

pub async fn execute(root: &Path, spec: &Spec, events: &Events, mut stop: tokio::sync::watch::Receiver<bool>) -> Exec {
    let t0 = Instant::now();
    let push = |e: Vec<LiveEvent>| events.lock().unwrap().extend(e);
    let secs = || t0.elapsed().as_secs();
    let mut ex = Exec::default();
    let root_s = root.to_string_lossy().to_string();

    let log_path = root.join(spec.log_rel());
    let _ = fs::create_dir_all(log_path.parent().unwrap());
    let mut log = fs::File::create(&log_path).ok();

    let mut c = tokio::process::Command::new(&spec.bin);
    c.args(&spec.args).current_dir(spec.cwd.as_deref().unwrap_or(root)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    let mut child = match c.spawn() {
        Ok(ch) => ch,
        Err(e) => {
            ex.spawn_error = Some(format!("không chạy được {}: {e}", spec.bin.display()));
            push(vec![LiveEvent { t: 0, kind: "error", text: ex.spawn_error.clone().unwrap() }]);
            return ex;
        }
    };
    let pid = child.id().unwrap_or(0);
    push(vec![LiveEvent { t: 0, kind: "info", text: format!("Bắt đầu /{} {} · {} · PID {pid}", spec.cmd.name(), spec.target, spec.agent) }]);

    if let Some(mut si) = child.stdin.take() {
        let p = spec.prompt.clone();
        tokio::spawn(async move {
            let _ = si.write_all(p.as_bytes()).await;
            let _ = si.shutdown().await;
        });
    }
    let err_task = child.stderr.take().map(|mut se| {
        tokio::spawn(async move {
            let mut s = String::new();
            let _ = se.read_to_string(&mut s).await;
            s
        })
    });

    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let deadline = tokio::time::sleep(spec.timeout);
    tokio::pin!(deadline);
    let mut stop_alive = true;
    if *stop.borrow() {
        ex.stopped = Some(RunExit::Killed);
    }
    // Token đã dùng tới giờ, theo từng tin nhắn (1 tin nhắn có thể xuất hiện nhiều dòng)
    let mut usage: std::collections::HashMap<String, [u64; 4]> = Default::default();
    while ex.stopped.is_none() {
        tokio::select! {
            l = lines.next_line() => match l {
                Ok(Some(l)) => {
                    if let Some(f) = log.as_mut() { let _ = writeln!(f, "{l}"); let _ = f.flush(); }
                    push(spec.brain.describe(&l, secs(), &root_s));
                    ex.stream.push_str(&l);
                    ex.stream.push('\n');
                    if let (Some(limit), Some((id, u))) = (spec.budget_left, spec.brain.usage(&l)) {
                        let e = usage.entry(id).or_default();
                        for i in 0..4 { e[i] = e[i].max(u[i]); }
                        let total: u64 = usage.values().map(|u| u[0] + u[1] + u[3] + if spec.count_cache_reads { u[2] } else { 0 }).sum();
                        if total > limit {
                            ex.over_budget = Some((total, limit));
                            ex.stopped = Some(RunExit::Killed);
                        }
                    }
                }
                _ => break,
            },
            _ = &mut deadline => { ex.stopped = Some(RunExit::Timeout); }
            r = stop.changed(), if stop_alive => match r {
                Ok(()) if *stop.borrow() => { ex.stopped = Some(RunExit::Killed); }
                Ok(()) => {}
                Err(_) => stop_alive = false,
            },
        }
    }
    if let Some(s) = ex.stopped {
        let why = match (s, ex.over_budget) {
            (_, Some((u, l))) => format!("vượt ngân sách: {u} / {l} token"),
            (RunExit::Killed, _) => "CEO bấm Dừng".into(),
            _ => "quá thời gian".into(),
        };
        push(vec![LiveEvent { t: secs(), kind: "error", text: format!("Dừng ({why}): kill cả cây tiến trình PID {pid}") }]);
        kill_tree(pid);
        let _ = child.start_kill();
    }
    ex.code = match tokio::time::timeout(Duration::from_secs(15), child.wait()).await {
        Ok(Ok(st)) => st.code(),
        _ => None,
    };
    if let Some(t) = err_task {
        ex.stderr = tokio::time::timeout(Duration::from_secs(5), t).await.ok().and_then(|r| r.ok()).unwrap_or_default();
    }
    // B6: commit thay đổi trong worktree, rồi chạy test nếu task đã sang `review`. Làm ở đây (chưa giữ khoá ghi của office/)
    // vì test có thể chạy lâu. `finalize` chỉ áp kết quả
    if let Some(r) = spec.repo.as_ref().filter(|_| spec.cmd == Cmd::Work && ex.stopped.is_none() && ex.spawn_error.is_none()) {
        let (r2, root2, msg) = (r.clone(), root.to_path_buf(), format!("{} {}: {}\n\nLần chạy {} của Virtual Office OS.", spec.target, spec.agent, {
            let s = spec.brain.parse_stream(&ex.stream).summary;
            one_line(s.lines().next().unwrap_or("")).chars().take(72).collect::<String>()
        }, spec.run_id));
        let commit = tokio::task::spawn_blocking(move || crate::repo::commit_all(&root2, &r2.worktree, &msg, &r2.git_name, &r2.git_email).map_err(|e| format!("{e:#}"))).await.unwrap_or_else(|e| Err(e.to_string()));
        ex.repo_commit = Some(commit);
        let ok = spec.brain.has_result(&ex.stream) && spec.brain.parse_stream(&ex.stream).exit == RunExit::Ok;
        let review = fs::read(root.join(&spec.target_path)).ok().and_then(|b| field(&b, "status")).is_some_and(|s| s == "review");
        if ok && review && !r.cfg.test.trim().is_empty() {
            push(vec![LiveEvent { t: secs(), kind: "info", text: format!("Chạy test: {}", r.cfg.test.trim()) }]);
            let (wt, cmd, to) = (r.worktree.clone(), r.cfg.test.trim().to_string(), Duration::from_secs(r.cfg.test_timeout_minutes.max(1) as u64 * 60));
            if let Ok(tr) = tokio::task::spawn_blocking(move || crate::repo::run_test(&wt, &cmd, to)).await {
                push(vec![LiveEvent { t: secs(), kind: if tr.passed { "info" } else { "error" }, text: format!("Test {} ({})", if tr.passed { "xanh" } else { "đỏ" }, tr.why()) }]);
                ex.test = Some(tr);
            }
        }
    }
    ex.duration_ms = t0.elapsed().as_millis() as u64;
    ex
}

// ---------- 3. Kiểm tra sau khi chạy ----------

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub exit: RunExit,
    pub summary: String,
    pub changed: Vec<String>,
    pub reverted: Vec<String>,
    pub violations: Vec<String>,
    /// Câu báo kết quả cho CEO
    pub note: String,
    pub files: Vec<String>,
    /// File hệ thống ghi thay agent sau khi duyệt (bài học, đóng dự án): nằm ngoài vùng ghi của lần chạy,
    /// nên các lần chạy khác đang diễn ra phải coi là thay đổi từ ngoài (như CEO sửa qua web).
    pub system_files: Vec<String>,
    pub commit_subject: String,
    pub result: RunResult,
}

fn field(b: &[u8], key: &str) -> Option<String> {
    let d = frontmatter::parse(&normalize(&String::from_utf8_lossy(b))).ok()?;
    d.fields.get(key).map(crate::model::value_str)
}

fn is_doc(p: &str) -> bool {
    (p.starts_with("projects/") && (p.ends_with("/project.md") || (p.contains("/tasks/T-") && p.ends_with(".md"))))
        || (p.starts_with("inbox/REQ-") && p.ends_with(".md"))
}

/// Các lỗi quy trình của agent trong lần chạy (rỗng = đạt).
pub fn violations(root: &Path, spec: &Spec, before: &Snapshot, after: &Snapshot, changes: &[Changed]) -> Vec<String> {
    let mut v = vec![];
    for c in changes {
        let p = c.path.as_str();
        if !guard::allowed(&spec.write, p) {
            v.push(format!("ghi ngoài phạm vi: {}", c.label()));
            continue;
        }
        // Lượt `/reply` của PM: chỉ tạo mới task, `todo` hoặc `blocked` chờ CEO duyệt (spec mục 7.6)
        if spec.cmd == Cmd::Reply {
            if c.kind != Kind::Added {
                v.push(format!("lượt trả lời chỉ được tạo task mới, không sửa hay xoá: {}", c.label()));
            } else {
                let st = after.0.get(p).and_then(|b| field(b, "status")).unwrap_or_default();
                let why = after.0.get(p).and_then(|b| field(b, "blocked_reason")).unwrap_or_default();
                if !(st == "todo" || (st == "blocked" && why.starts_with(SPAWN_BLOCKED))) {
                    v.push(format!("tạo {p} với trạng thái `{st}`: task phát sinh phải `todo`, hoặc `blocked` với lý do \"{SPAWN_BLOCKED} từ TH-…: …\""));
                }
            }
            continue;
        }
        if c.kind == Kind::Deleted && is_doc(p) {
            v.push(format!("xoá file {p}"));
            continue;
        }
        if !is_doc(p) {
            continue;
        }
        let a = before.0.get(p).and_then(|b| field(b, "status"));
        let b = after.0.get(p).and_then(|b| field(b, "status"));
        let (a, b) = (a.as_deref().unwrap_or(""), b.as_deref().unwrap_or(""));
        if c.kind == Kind::Added {
            // G14: task PM thêm vào dự án đã có phải ghi đợt `request: <REQ đang lập>`, để duyệt/từ chối đúng đợt
            if spec.cmd == Cmd::Plan && p.contains("/tasks/") {
                let req = after.0.get(p).and_then(|x| field(x, "request")).unwrap_or_default();
                let proj_md = p.split("/tasks/").next().map(|d| format!("{d}/project.md")).unwrap_or_default();
                if !req.is_empty() && req != spec.target {
                    v.push(format!("tạo {p} với `request: {req}`: task của lượt này phải ghi `request: {}`", spec.target));
                } else if req.is_empty() && before.0.contains_key(&proj_md) {
                    v.push(format!("tạo {p} trong dự án đã có nhưng thiếu `request: {}` (đợt mới phải ghi đợt)", spec.target));
                }
            }
            let ok = if p.contains("/tasks/") {
                b == "todo"
            } else if p.ends_with("/project.md") {
                b == "proposed" || (b == "active" && !spec.needs_plan_approval)
            } else {
                false
            };
            if !ok {
                v.push(format!("tạo {p} với trạng thái `{b}` không đúng luật"));
            }
            continue;
        }
        if a == b {
            continue;
        }
        let target = p == spec.target_path;
        let ok = match (spec.cmd, target) {
            (Cmd::Work, true) => a == "doing" && matches!(b, "review" | "blocked"),
            (Cmd::Review, true) => {
                let att = |s: &Snapshot| s.0.get(p).and_then(|x| field(x, "attempts")).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
                a == "review" && (matches!(b, "done" | "blocked") || (b == "todo" && att(after) == att(before) + 1))
            }
            (Cmd::Plan, true) => {
                matches!(a, "new" | "planning") && (matches!(b, "planning" | "awaiting_approval") || (b == "approved" && !spec.needs_plan_approval))
            }
            // G14: PM mở lại dự án đã xong để thêm đợt
            (Cmd::Plan, false) => a == "done" && b == "active" && p.ends_with("/project.md"),
            // Reviewer đóng đợt (REQ) và dự án khi mọi task xong. Dự án thường trực không đóng
            (Cmd::Review, false) => {
                let ongoing = after.0.get(p).and_then(|x| field(x, "ongoing")).is_some_and(|x| x == "true");
                b == "done" && !p.contains("/tasks/") && !(ongoing && p.ends_with("/project.md"))
            }
            _ => false,
        };
        if !ok {
            v.push(format!("đổi trạng thái {p}: `{a}` → `{b}` không đúng luật (mục 4.3)"));
        }
    }
    // File agent đã ghi phải hợp lệ
    let changed: BTreeSet<&str> = changes.iter().map(|c| c.path.as_str()).collect();
    for i in rules::validate(&Office::load(root)) {
        if i.level == Level::Error && changed.contains(i.path.as_str()) {
            v.push(format!("file lỗi {}:{} {}", i.path, i.line, i.message));
        }
    }
    if spec.cmd == Cmd::Reply && spec.agent == "pm" {
        v.extend(spawn_violations(root, spec, changes));
    }
    v
}

fn set_status(root: &Path, rel: &str, fields: &[(&str, String)], log: &str) -> Result<()> {
    let full = root.join(rel);
    let mut t = normalize(&fs::read_to_string(&full)?);
    for (k, val) in fields {
        t = set_field(&t, k, val)?;
    }
    t = append_log(&t, log);
    write_atomic(&full, t.as_bytes())?;
    Ok(())
}

/// Dòng Log khi bị giới hạn gói. Dispatcher nhận ra dòng này để chạy lại sau (không coi là kẹt).
pub const RATE_LIMIT_LOG: &str = "Hết lượt gói";

/// Dòng Log khi task đang chờ đã có trả lời. Dispatcher thấy dòng này thì vẫn tự giao (không coi là "không tiến triển").
pub const REPLIED_LOG: &str = "Đồng nghiệp đã trả lời";

/// Dòng Log khi lần chạy gặp lỗi tạm thời (mạng/API, G11 1.5). Dispatcher đếm các dòng này để tự chạy lại có giới hạn.
pub const TRANSIENT_LOG: &str = "Lỗi tạm thời";

/// Dấu hiệu lỗi mạng/API thoáng qua trong `summary` hoặc `stderr` (không phân biệt hoa thường).
const TRANSIENT_PATTERNS: &[&str] =
    &["enotfound", "eai_again", "econnreset", "econnrefused", "etimedout", "can't reach the api server", "connection_failed", "overloaded", "error sending request"];

/// Lỗi mạng/API thoáng qua, nên tự chạy lại ([`TRANSIENT_PATTERNS`]).
pub fn is_transient(text: &str) -> bool {
    let t = text.to_lowercase();
    TRANSIENT_PATTERNS.iter().any(|p| t.contains(p))
}

/// Phút chờ trước lần chạy lại thứ `k` (từ 1). Danh sách cấu hình ngắn hơn thì dùng phần tử cuối; rỗng thì 1 phút.
pub fn transient_backoff(cfg: &Config, k: u32) -> u64 {
    let b = &cfg.dispatcher.transient_backoff_minutes;
    b.get((k.max(1) - 1) as usize).or(b.last()).copied().unwrap_or(1)
}

/// Kết thúc lượt `/reply` (spec mục 8.3). Trả câu báo kết quả. Không đổi trạng thái task: việc đưa task chờ về
/// `todo` do [`release_waiting`] làm ở cuối [`finalize`].
fn reply_done(root: &Path, spec: &Spec, exit: RunExit, summary: &str, now: NaiveDateTime, files: &mut Vec<String>) -> Result<String> {
    let log = |m: &str| format!("- {} [dispatcher] {} ({})", ts(now), one_line(m), spec.run_id);
    let who = if spec.reply_for.starts_with("T-") { format!("{} (người làm {})", spec.agent, spec.reply_for) } else { spec.agent.clone() };
    if exit == RunExit::RateLimited {
        set_status(root, &spec.target_path, &[], &log(&format!("{RATE_LIMIT_LOG} {}, lượt trả lời {} chạy lại sau: {summary}", spec.brain.label(), spec.target)))?;
        return Ok(format!("{RATE_LIMIT_LOG} {}. Lượt trả lời {} chạy lại sau.", spec.brain.label(), spec.target));
    }
    let o = Office::load(root);
    let posted = o.messages.iter().filter(|m| m.run == spec.run_id && m.thread == spec.target).count();
    if posted > 0 {
        files.extend(apply_spawn(root, spec, now)?);
        set_status(root, &spec.target_path, &[], &log(&format!("{who} đã nhắn {posted} tin trong {}", spec.target)))?;
        return Ok(format!("{who} đã trả lời {}.", spec.target));
    }
    // Lỗi tạm thời (G11 1.5): chưa quá số lần thì để Dispatcher tự chạy lại ([`reply_due`]), quá rồi thì báo CEO như dưới
    if exit == RunExit::Transient {
        let max = o.config.as_ref().map(|c| c.dispatcher.transient_retries).unwrap_or(0);
        let k = 1 + o.runs.iter().filter(|r| r.thread == spec.target && r.reply_for == spec.reply_for && r.exit == RunExit::Transient.as_str()).count() as u32;
        if k <= max {
            set_status(root, &spec.target_path, &[], &log(&format!("{TRANSIENT_LOG} (mạng/API), lượt trả lời {} tự chạy lại sau: {}", spec.target, one_line(summary).chars().take(200).collect::<String>())))?;
            return Ok(format!("{TRANSIENT_LOG} (mạng/API). Lượt trả lời {} tự chạy lại sau (lần {k}/{max}).", spec.target));
        }
    }
    // Không nhắn gì: báo CEO, task người hỏi vẫn chờ (Dispatcher không xếp lượt lại cho người này)
    let why = if exit == RunExit::Ok { "kết thúc mà không nhắn gì".to_string() } else { format!("kết thúc `{}`: {}", exit.as_str(), one_line(summary).chars().take(200).collect::<String>()) };
    if let Some(th) = crate::room::threads(&o).iter().find(|t| t.id == spec.target) {
        let text = format!("{who} không trả lời được (lượt {} {why}). CEO trả lời giúp, hoặc bấm Bỏ qua để người hỏi làm theo phương án mặc định.", spec.run_id);
        files.push(crate::room::system_post(&o, th, &["ceo"], "hoi", &text, now)?);
    }
    set_status(root, &spec.target_path, &[], &log(&format!("Lượt trả lời {} không có kết quả ({why}), chờ CEO", spec.target)))?;
    Ok(format!("{who} không trả lời {}: {why}. Đã báo CEO.", spec.target))
}

// ---------- Task phát sinh (G9.4, spec mục 7) ----------

/// Đầu `blocked_reason` của task phát sinh vượt giới hạn tự duyệt: CEO duyệt bằng nút Gỡ chặn.
pub const SPAWN_BLOCKED: &str = "Chờ CEO duyệt task phát sinh";

/// Vùng PM được tạo task phát sinh: `projects/<dự án>/tasks/T-*.md` của dự án chứa `task_path`.
pub fn spawn_scope(task_path: &str) -> String {
    match task_path.rfind('/') {
        Some(i) => format!("{}/T-*.md", &task_path[..i]),
        None => "T-*.md".into(),
    }
}

/// Giới hạn tự duyệt task phát sinh của 1 chủ đề.
#[derive(Debug, Clone)]
pub struct SpawnLimits {
    /// Còn được tạo bấy nhiêu task `todo` (đã trừ task phát sinh trước đó của chủ đề)
    pub slots: usize,
    /// Token còn lại của dự án (`budget_tokens` − đã dùng). `None` = dự án không giới hạn
    pub budget_left: Option<u64>,
}

/// `skip_run`: không tính task phát sinh do lần chạy này gửi (khi kiểm chính lần chạy đó).
pub fn spawn_limits(o: &Office, th: &crate::room::Thread, skip_run: &str) -> SpawnLimits {
    let cfg = o.config.as_ref();
    let cap = cfg.map_or(2, |c| c.room.spawn_tasks_per_thread) as usize;
    let mut before: Vec<&String> = th.messages.iter().map(|&i| &o.messages[i]).filter(|m| m.run != skip_run || skip_run.is_empty()).flat_map(|m| &m.new_tasks).collect();
    before.sort();
    before.dedup();
    let budget_left = o.projects.iter().find(|p| p.id == th.project).filter(|p| p.budget_tokens > 0).map(|p| {
        let with_cache = cfg.is_some_and(|c| c.budget.count_cache_reads);
        let used: u64 = o.runs.iter().filter(|r| o.tasks.iter().any(|t| t.id == r.task && t.project == p.id)).map(|r| counted(r, with_cache)).sum();
        p.budget_tokens.saturating_sub(used)
    });
    SpawnLimits { slots: cap.saturating_sub(before.len()), budget_left }
}

/// Lỗi của lượt `/reply` PM tạo task phát sinh (sau khi đã kiểm từng file): `new_tasks` phải đúng là các task vừa tạo,
/// task `todo` phải nằm trong giới hạn tự duyệt.
fn spawn_violations(root: &Path, spec: &Spec, changes: &[Changed]) -> Vec<String> {
    let o = Office::load(root);
    let all = crate::room::threads(&o);
    let Some(th) = all.iter().find(|t| t.id == spec.target) else { return vec![] };
    let created: Vec<&crate::model::Task> = o.tasks.iter().filter(|t| changes.iter().any(|c| c.kind == Kind::Added && c.path == t.path)).collect();
    let mut announced: Vec<String> = o.messages.iter().filter(|m| m.run == spec.run_id && m.thread == spec.target && m.kind == "quyet_dinh").flat_map(|m| m.new_tasks.clone()).collect();
    announced.sort();
    announced.dedup();
    let mut v = vec![];
    for t in &created {
        if !announced.contains(&t.id) {
            v.push(format!("tạo {} nhưng không ghi vào `new_tasks` của `quyet_dinh`", t.id));
        }
    }
    for a in &announced {
        if !created.iter().any(|t| &t.id == a) {
            v.push(format!("`new_tasks` có {a} nhưng đó không phải task vừa tạo trong lượt này"));
        }
    }
    let lim = spawn_limits(&o, th, &spec.run_id);
    let todo: Vec<&&crate::model::Task> = created.iter().filter(|t| t.status == TaskStatus::Todo).collect();
    let ids = || todo.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join(", ");
    if todo.len() > lim.slots {
        v.push(format!("tự duyệt {} task `todo` ({}) nhưng chủ đề chỉ còn {} chỗ: phần vượt phải `blocked` \"{SPAWN_BLOCKED} …\"", todo.len(), ids(), lim.slots));
    }
    let sum: u64 = todo.iter().map(|t| t.budget_tokens).sum();
    if let Some(left) = lim.budget_left.filter(|l| sum > *l) {
        v.push(format!("task phát sinh `todo` ({}) cộng {sum} `budget_tokens`, vượt {left} token còn lại của dự án: phải `blocked` chờ CEO duyệt", ids()));
    }
    v
}

/// Sau lượt PM có `quyet_dinh` kèm `new_tasks` (spec mục 7.3): thêm các task mới vào `depends_on` của task đã đề xuất
/// (người gửi `de_xuat_task` trong chủ đề, mặc định task của chủ đề) nếu task đó đang chờ hoặc chưa làm. Task mới cần
/// CEO duyệt thì báo `@ceo`. Trả các file đã sửa.
fn apply_spawn(root: &Path, spec: &Spec, now: NaiveDateTime) -> Result<Vec<String>> {
    let o = Office::load(root);
    let all = crate::room::threads(&o);
    let Some(th) = all.iter().find(|t| t.id == spec.target) else { return Ok(vec![]) };
    let mut new: Vec<String> = o.messages.iter().filter(|m| m.run == spec.run_id && m.thread == th.id && m.kind == "quyet_dinh").flat_map(|m| m.new_tasks.clone()).collect();
    new.sort();
    new.dedup();
    if new.is_empty() {
        return Ok(vec![]);
    }
    let mut askers: Vec<String> = th.messages.iter().map(|&i| &o.messages[i]).filter(|m| m.kind == "de_xuat_task" && m.as_task.starts_with("T-")).map(|m| m.as_task.clone()).collect();
    if askers.is_empty() && th.task.starts_with("T-") {
        askers.push(th.task.clone());
    }
    askers.sort();
    askers.dedup();
    let mut files = vec![];
    for a in o.tasks.iter().filter(|t| askers.contains(&t.id) && matches!(t.status, TaskStatus::Waiting | TaskStatus::Todo)) {
        // Không nối nếu task mới lại phụ thuộc task đang chờ (sẽ thành vòng)
        let add: Vec<&String> = new
            .iter()
            .filter(|n| !a.depends_on.contains(n) && !o.tasks.iter().any(|x| &x.id == *n && x.depends_on.contains(&a.id)))
            .collect();
        if add.is_empty() {
            continue;
        }
        let deps: Vec<String> = a.depends_on.iter().cloned().chain(add.iter().map(|s| s.to_string())).collect();
        let msg = format!("- {} [dispatcher] {REPLIED_LOG}: thêm depends_on {} (task phát sinh từ {}) ({})", ts(now), add.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "), th.id, spec.run_id);
        set_status(root, &a.path, &[("depends_on", format!("[{}]", deps.join(", ")))], &msg)?;
        files.push(a.path.clone());
    }
    let held: Vec<&crate::model::Task> = o.tasks.iter().filter(|t| new.contains(&t.id) && t.status == TaskStatus::Blocked).collect();
    if !held.is_empty() {
        let ids: Vec<&str> = held.iter().map(|t| t.id.as_str()).collect();
        let text = format!("PM tạo task phát sinh {} chờ CEO duyệt (nút Gỡ chặn ở trang task): {}", ids.join(", "), one_line(&held[0].blocked_reason));
        files.push(crate::room::system_post(&o, th, &["ceo"], "thong_bao", &text, now)?);
    }
    Ok(files)
}

/// Task `waiting` không còn chủ đề nào chặn (câu hỏi đã có trả lời, hoặc chủ đề đã đóng) → `todo` + Log.
/// Gọi cuối mỗi lần chạy (G9.3), và sau khi CEO nhắn (G9.5). Trả các file đã sửa.
pub fn release_waiting(root: &Path, run_id: &str, now: NaiveDateTime) -> Result<Vec<String>> {
    let o = Office::load(root);
    let all = crate::room::threads(&o);
    let mut out = vec![];
    for t in o.tasks.iter().filter(|t| t.status == TaskStatus::Waiting) {
        if !crate::room::blocking(&all, &t.id).is_empty() {
            continue;
        }
        let tag = if run_id.is_empty() { String::new() } else { format!(" ({run_id})") };
        set_status(root, &t.path, &[("status", "todo".into())], &format!("- {} [dispatcher] {REPLIED_LOG}, trả về Cần làm{tag}", ts(now)))?;
        out.push(t.path.clone());
    }
    Ok(out)
}

fn budget_msg(ex: &Exec) -> String {
    let (u, l) = ex.over_budget.unwrap_or_default();
    format!("Hết ngân sách: lần chạy dùng {u} token, chỉ còn {l}")
}

/// Thay đổi tính cho lần chạy `spec` trong số file đã đổi từ lúc bắt đầu, và các lỗi ghi lấn vùng của lần chạy khác.
///
/// Bỏ qua: nhật ký của Runner, file CEO sửa qua web (`external`), file trong vùng của lần chạy khác diễn ra cùng lúc (`peers`).
/// File nằm ngoài mọi vùng thì xem stream của các lần chạy (tool Write/Edit): lần chạy khác ghi mà lần này không ghi thì bỏ qua,
/// để nó tự chịu khi kết thúc. Không ai nhận thì tính cho lần này (như khi chỉ chạy 1 việc).
/// Lần này ghi vào vùng của lần chạy khác: là lỗi, nhưng không hoàn tác file đó (có thể đã chứa việc của lần chạy kia).
pub fn changes_of(root: &Path, spec: &Spec, stream: &str, diff: Vec<Changed>, external: &BTreeSet<String>, peers: &[Peer]) -> (Vec<Changed>, Vec<String>) {
    let mine = guard::written(stream, root);
    let mut theirs: Option<BTreeSet<String>> = None;
    let mut intrusions = vec![];
    let changes = diff
        .into_iter()
        .filter(|c| {
            let p = c.path.as_str();
            if spec.runner_owned(p) || external.contains(p) {
                return false;
            }
            if let Some(peer) = peers.iter().find(|x| x.owns(p)) {
                if mine.contains(p) && !guard::allowed(&spec.write, p) {
                    intrusions.push(format!("ghi vào vùng của lần chạy {} ({}): {}", peer.run_id, peer.target, c.label()));
                }
                return false;
            }
            if peers.is_empty() || guard::allowed(&spec.write, p) || mine.contains(p) {
                return true;
            }
            let theirs = theirs.get_or_insert_with(|| peers.iter().flat_map(|x| guard::written(&fs::read_to_string(root.join(x.log_rel())).unwrap_or_default(), root)).collect());
            !theirs.contains(p)
        })
        .collect();
    (changes, intrusions)
}

/// Kiểm tra, hoàn tác nếu sai, cập nhật trạng thái theo kết quả, ghi `RUN-*.json`.
/// `external`: file CEO sửa qua web trong lúc chạy (không tính là của agent).
/// `peers`: các lần chạy khác diễn ra cùng lúc ([`changes_of`]).
/// Agent đôi khi ghi giờ Log sai: đoán giờ thay vì chép kết quả `date` (gặp thật 22/12/2026: `date` trả 10:12, agent
/// ghi 10:13, đứng trước dòng 10:12 của Dispatcher). Dòng Log agent **mới thêm** trong lần chạy (không có trong file
/// trước khi chạy) mà ghi giờ sau lúc kết thúc thì kéo về lúc kết thúc, trước lúc bắt đầu thì kéo về lúc bắt đầu.
/// Trả số dòng đã sửa.
pub fn fix_log_times(root: &Path, before: &Snapshot, changes: &[Changed], started: NaiveDateTime, now: NaiveDateTime) -> Result<usize> {
    let minute = |t: NaiveDateTime| NaiveDateTime::parse_from_str(&ts(t), "%Y-%m-%d %H:%M").unwrap_or(t);
    let (lo, hi) = (minute(started), minute(now));
    let mut fixed = 0;
    for c in changes.iter().filter(|c| c.path.ends_with(".md")) {
        let p = root.join(&c.path);
        let Ok(text) = fs::read_to_string(&p) else { continue };
        let old = before.0.get(&c.path).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
        let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for l in old.lines() {
            *seen.entry(l.trim_end()).or_default() += 1;
        }
        let mut n = 0;
        let out: Vec<String> = text
            .split_inclusive('\n')
            .map(|raw| {
                let l = raw.trim_end_matches(['\n', '\r']);
                // Dòng có trong file cũ (đếm cả số lần) là của người khác: giữ nguyên
                if let Some(k) = seen.get_mut(l.trim_end()).filter(|k| **k > 0) {
                    *k -= 1;
                    return raw.to_string();
                }
                let Some(t) = l.strip_prefix("- ").and_then(|r| r.get(..16)).and_then(|s| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").ok()) else { return raw.to_string() };
                if !l[18..].trim_start().starts_with('[') {
                    return raw.to_string();
                }
                let good = t.clamp(lo, hi);
                if good == t {
                    return raw.to_string();
                }
                n += 1;
                format!("- {}{}", ts(good), &raw[18..])
            })
            .collect();
        if n > 0 {
            crate::store::write_atomic(&p, out.concat().as_bytes())?;
            fixed += n;
        }
    }
    Ok(fixed)
}

/// B6: lần test gần nhất của task: (mã lần chạy, kết quả).
pub fn last_test(o: &Office, task: &str) -> Option<(String, crate::model::TestRecord)> {
    o.runs
        .iter()
        .filter(|r| r.task == task)
        .filter_map(|r| r.test.clone().map(|x| (r.started.as_str(), r.id.as_str(), x)))
        .max_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)))
        .map(|(_, id, x)| (id.to_string(), x))
}

/// B6, sau 1 lần `/work` hợp lệ của task có `repo`: áp kết quả commit và test mà [`execute`] đã làm (ngoài khoá ghi).
/// Test xanh: giữ `review` cho Reviewer. Đỏ: trả lại người làm ngay (`todo`, `attempts` + 1; tới `max_attempts` thì
/// `blocked`), không tốn lượt Reviewer. Agent kết thúc không ổn hoặc task không ở `review` thì test không chạy.
/// Trả (mã commit, (câu báo kết quả, bản ghi test) nếu đã chạy test).
type AfterWork = (Option<String>, Option<(String, crate::model::TestRecord)>);
fn repo_after_work(root: &Path, spec: &Spec, r: &RepoRun, ex: &Exec, exit: RunExit, now: NaiveDateTime, files: &mut Vec<String>) -> Result<AfterWork> {
    let cfg = Office::load(root).config;
    let commit = match &ex.repo_commit {
        Some(Ok(h)) => h.clone(),
        Some(Err(e)) => {
            set_status(root, &spec.target_path, &[], &format!("- {} [dispatcher] Chưa commit được worktree {}: {} ({})", ts(now), r.worktree_rel, one_line(e), spec.run_id))?;
            None
        }
        None => None,
    };
    let cur = fs::read(root.join(&spec.target_path)).ok().and_then(|b| field(&b, "status")).unwrap_or_default();
    let Some(tr) = ex.test.as_ref().filter(|_| cur == "review" && exit == RunExit::Ok) else {
        return Ok((commit, None));
    };
    let log_rel = spec.test_rel();
    write_atomic(&root.join(&log_rel), format!("$ {}\n# cwd: {}\n# {} · {} ms\n\n{}", tr.cmd, r.worktree_rel, tr.why(), tr.duration_ms, tr.output).as_bytes())?;
    files.push(log_rel.clone());
    let rec = crate::model::TestRecord { cmd: tr.cmd.clone(), passed: tr.passed, code: tr.code, duration_ms: tr.duration_ms, log: log_rel.clone() };
    let secs = tr.duration_ms.div_ceil(1000);
    let log = |m: &str| format!("- {} [dispatcher] {} ({})", ts(now), one_line(m), spec.run_id);
    if tr.passed {
        set_status(root, &spec.target_path, &[], &log(&format!("Test xanh (`{}`, {secs} giây): chờ Reviewer", tr.cmd)))?;
        return Ok((commit, Some((format!("Xong. Test xanh (`{}`, {secs} giây). {} chờ Reviewer.", tr.cmd, spec.target), rec))));
    }
    let attempts = fs::read(root.join(&spec.target_path)).ok().and_then(|b| field(&b, "attempts")).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0) + 1;
    let max = cfg.as_ref().map(|c| c.dispatcher.max_attempts).unwrap_or(2);
    let last = one_line(&crate::repo::tail(&tr.output, 3, 200));
    let what = format!("{TEST_RED_LOG} (`{}`, {})", tr.cmd, tr.why());
    let note = if attempts >= max {
        let reason = format!("{what} lần {attempts}/{max}: CEO xem {log_rel} ({})", spec.run_id);
        set_status(
            root,
            &spec.target_path,
            &[("status", "blocked".into()), ("attempts", attempts.to_string()), ("blocked_reason", yaml_str(&reason))],
            &log(&format!("{what}, lần {attempts}/{max}: chặn task. Cuối kết quả: {last}")),
        )?;
        format!("{what}. {} bị trả lại {attempts} lần (tối đa {max}): chặn, chờ CEO.", spec.target)
    } else {
        set_status(
            root,
            &spec.target_path,
            &[("status", "todo".into()), ("attempts", attempts.to_string())],
            &log(&format!("{what}: trả lại {} (lần {attempts}/{max}), không qua Reviewer. Cuối kết quả: {last}", spec.agent)),
        )?;
        format!("{what}. {} quay về Cần làm cho {} sửa (lần {attempts}/{max}).", spec.target, spec.agent)
    };
    Ok((commit, Some((note, rec))))
}

/// G15 bước B (DEC-0053): luật máy trong `agents/kiem-tra.toml` khi task vừa sang `review`. Đạt: Log 1 dòng, giữ `review`
/// cho Reviewer. Trượt: như test đỏ B6, `todo` + `attempts` + 1 (tới `max_attempts` thì `blocked`), không qua Reviewer.
/// Log ghi `[system]` (Dispatcher không coi là "không tiến triển", tự giao lại). Không có luật áp cho task = không làm gì.
/// Trả (câu báo kết quả, `true` = thay câu cũ vì task đã đổi trạng thái).
fn checks_after_work(root: &Path, spec: &Spec, now: NaiveDateTime) -> Result<Option<(String, bool)>> {
    let cur = fs::read(root.join(&spec.target_path)).ok().and_then(|b| field(&b, "status")).unwrap_or_default();
    if cur != "review" {
        return Ok(None);
    }
    let o = Office::load(root);
    let Some(cfg) = o.config.as_ref().filter(|c| c.checks.enabled) else { return Ok(None) };
    let Some(t) = o.tasks.iter().find(|t| t.id == spec.target) else { return Ok(None) };
    let rules = crate::checks::load(root).rules;
    let (n, fails) = crate::checks::check(root, t, &rules);
    if n == 0 {
        return Ok(None);
    }
    let log = |m: &str| format!("- {} [system] {} ({})", ts(now), one_line(m), spec.run_id);
    if fails.is_empty() {
        set_status(root, &spec.target_path, &[], &log(&format!("{}: đạt {n} luật, chờ Reviewer", crate::checks::LOG)))?;
        return Ok(Some((format!("{}: đạt {n} luật.", crate::checks::LOG), false)));
    }
    let what = fails.iter().map(|f| f.to_string()).collect::<Vec<_>>().join("; ");
    let attempts = t.attempts + 1;
    let max = cfg.dispatcher.max_attempts;
    if attempts >= max {
        let reason = format!("{} lần {attempts}/{max}: {what} ({})", crate::checks::LOG, spec.run_id);
        set_status(
            root,
            &spec.target_path,
            &[("status", "blocked".into()), ("attempts", attempts.to_string()), ("blocked_reason", yaml_str(&reason))],
            &log(&format!("{} (lần {attempts}/{max}): {what}", crate::checks::BLOCK_LOG)),
        )?;
        return Ok(Some((format!("{}: trượt {} luật. {} bị trả lại {attempts} lần (tối đa {max}): chặn, chờ CEO.", crate::checks::LOG, fails.len(), spec.target), true)));
    }
    set_status(
        root,
        &spec.target_path,
        &[("status", "todo".into()), ("attempts", attempts.to_string())],
        &log(&format!("{} {} (lần {attempts}/{max}), không qua Reviewer: {what}", crate::checks::RETURN_LOG, spec.agent)),
    )?;
    Ok(Some((format!("{}: trượt {} luật. {} quay về Cần làm cho {} sửa (lần {attempts}/{max}).", crate::checks::LOG, fails.len(), spec.target, spec.agent), true)))
}

pub fn finalize(root: &Path, spec: &Spec, before: &Snapshot, ex: &Exec, external: &BTreeSet<String>, peers: &[Peer], now: NaiveDateTime) -> Result<Outcome> {
    let has_result = spec.brain.has_result(&ex.stream);
    let mut res = spec.brain.parse_stream(&ex.stream);
    res.denied_tools.extend(spec.brain.denied(&ex.stderr));
    let exit = match ex.stopped {
        Some(s) => s,
        None if has_result => res.exit,
        None => RunExit::Error,
    };
    let mut summary = if has_result && ex.stopped.is_none() {
        res.summary.clone()
    } else if let Some(e) = &ex.spawn_error {
        e.clone()
    } else {
        match exit {
            RunExit::Killed if ex.over_budget.is_some() => budget_msg(ex),
            RunExit::Killed => "CEO dừng lần chạy".into(),
            RunExit::Timeout => format!("Quá thời gian {} phút", spec.timeout.as_secs() / 60),
            _ => format!("Không có dòng result (mã thoát {:?}). {}", ex.code, one_line(&ex.stderr).chars().take(300).collect::<String>()),
        }
    };
    // G11 1.5: lỗi mạng/API thoáng qua (không phải lỗi khởi động tiến trình) → `transient`, Dispatcher tự chạy lại
    let exit = if exit == RunExit::Error && ex.spawn_error.is_none() && (is_transient(&summary) || is_transient(&ex.stderr)) { RunExit::Transient } else { exit };

    let after = Snapshot::take(root);
    let (changes, intrusions) = changes_of(root, spec, &ex.stream, Snapshot::diff(before, &after), external, peers);
    let mut viol = violations(root, spec, before, &after, &changes);
    viol.extend(intrusions);
    // B6: worktree chỉ người làm task đó được ghi. Guard không chụp `.vo/` nên không hoàn tác được: chặn task, CEO xem
    let own_wt = spec.repo.as_ref().filter(|_| spec.cmd == Cmd::Work).map(|r| format!("{}/", r.worktree_rel));
    for p in guard::written(&ex.stream, root) {
        if p.starts_with(&format!("{}/", crate::repo::WORKTREES)) && own_wt.as_ref().is_none_or(|w| !p.starts_with(w.as_str())) {
            viol.push(format!("ghi vào worktree không phải của lần chạy này: {p}"));
        }
    }
    let mut out = Outcome { exit, changed: changes.iter().map(Changed::label).collect(), result: res.clone(), ..Default::default() };
    let mut files: Vec<String> = spec.pre_files.clone();
    files.extend(changes.iter().map(|c| c.path.clone()));
    let mut repo_commit: Option<String> = None;
    let mut test_rec: Option<crate::model::TestRecord> = None;
    let log = |m: &str| format!("- {} [dispatcher] {} ({})", ts(now), one_line(m), spec.run_id);

    if !viol.is_empty() {
        guard::revert(root, before, &changes, &spec.reverted_rel()).context("hoàn tác thất bại")?;
        out.reverted = changes.iter().map(|c| c.path.clone()).collect();
        let first = viol[0].clone();
        if spec.cmd == Cmd::Intake {
            // Không có file nào để chặn: tin lỗi trong hội thoại (ghi ở dưới) báo CEO
        } else if spec.cmd == Cmd::Plan {
            set_status(root, &spec.target_path, &[], &log(&format!("Hoàn tác {} file vì agent vi phạm quy trình: {first}", changes.len())))?;
        } else if spec.cmd == Cmd::Reply {
            // Tin nhắn vẫn giữ (trao đổi đã diễn ra), task của người hỏi không bị chặn: báo CEO
            set_status(root, &spec.target_path, &[], &log(&format!("Lượt trả lời {} vi phạm, hoàn tác {} file: {first}", spec.target, changes.len())))?;
            let o = Office::load(root);
            if let Some(th) = crate::room::threads(&o).iter().find(|t| t.id == spec.target) {
                let text = format!("Lượt trả lời của {} ({}) vi phạm quy trình, đã hoàn tác file: {first}. CEO xem lại câu trả lời.", spec.agent, spec.run_id);
                files.push(crate::room::system_post(&o, th, &["ceo"], "thong_bao", &text, now)?);
            }
        } else {
            let reason = format!("Agent vi phạm quy trình ({}): {first}. Đã hoàn tác, bản của agent ở {}/", spec.run_id, spec.reverted_rel());
            set_status(
                root,
                &spec.target_path,
                &[("status", "blocked".into()), ("blocked_reason", yaml_str(&reason))],
                &log(&format!("Hoàn tác {} file, chặn task: {first}", changes.len())),
            )?;
        }
        out.note = if spec.cmd == Cmd::Reply {
            format!("Vi phạm: {}. Đã hoàn tác {} file, giữ tin nhắn, báo CEO.", viol.join("; "), changes.len())
        } else if spec.cmd == Cmd::Intake {
            format!("Vi phạm: {}. Đã hoàn tác {} file, báo CEO trong {}.", viol.join("; "), changes.len(), spec.target)
        } else {
            format!("Vi phạm: {}. Đã hoàn tác {} file và chặn {}.", viol.join("; "), changes.len(), spec.target)
        };
        summary = format!("VI PHẠM: {}. {summary}", viol.join("; "));
        files.extend(walkdir::WalkDir::new(root.join(spec.reverted_rel())).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| {
            e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/")
        }));
        out.violations = viol;
    } else {
        fix_log_times(root, before, &changes, spec.started, now)?;
        let cur = fs::read(root.join(&spec.target_path)).ok().and_then(|b| field(&b, "status")).unwrap_or_default();
        // `/work` kết thúc ổn, task vẫn `doing`, và còn câu hỏi của task này chưa ai trả lời → `waiting` (spec mục 8.1)
        let asked: Option<String> = (spec.cmd == Cmd::Work && cur == "doing" && exit == RunExit::Ok)
            .then(|| {
                let o = Office::load(root);
                let all = crate::room::threads(&o);
                let ws: Vec<String> = crate::room::blocking(&all, &spec.target)
                    .iter()
                    .map(|t| {
                        let who: Vec<String> = t.pending.iter().filter(|(a, _, _)| a == &spec.target).map(|(_, w, _)| format!("@{w}")).collect();
                        format!("{} trả lời {}", who.join(" "), t.id)
                    })
                    .collect();
                (!ws.is_empty()).then(|| ws.join("; "))
            })
            .flatten();
        out.note = match (spec.cmd, cur.as_str(), exit) {
            (Cmd::Intake, _, RunExit::Ok) => format!("PM đã trả lời trong {}.", spec.target),
            (Cmd::Intake, _, e) => format!("Lượt trả lời trong {} kết thúc `{}`.", spec.target, e.as_str()),
            (Cmd::Reply, _, e) => reply_done(root, spec, e, &summary, now, &mut files)?,
            (Cmd::Work, "doing", RunExit::Ok) if asked.is_some() => {
                let w = asked.unwrap();
                set_status(root, &spec.target_path, &[("status", "waiting".into())], &log(&format!("Chờ {w}")))?;
                format!("{} chờ đồng nghiệp: {w}. Có trả lời thì tự chạy tiếp.", spec.target)
            }
            (Cmd::Work, "doing", RunExit::RateLimited) => {
                set_status(root, &spec.target_path, &[("status", "todo".into())], &log(&format!("{RATE_LIMIT_LOG} {}, trả về Cần làm: {summary}", spec.brain.label())))?;
                format!("{RATE_LIMIT_LOG} {}. {} quay về Cần làm, chạy lại sau.", spec.brain.label(), spec.target)
            }
            (_, _, RunExit::RateLimited) => {
                set_status(root, &spec.target_path, &[], &log(&format!("{RATE_LIMIT_LOG} {}, chạy lại sau: {summary}", spec.brain.label())))?;
                format!("{RATE_LIMIT_LOG} {}. {} vẫn ở `{cur}`, chạy lại sau.", spec.brain.label(), spec.target)
            }
            (Cmd::Work, "doing", RunExit::Transient) => {
                let s: String = summary.chars().take(200).collect();
                set_status(root, &spec.target_path, &[("status", "todo".into())], &log(&format!("{TRANSIENT_LOG} (mạng/API), trả về Cần làm, tự chạy lại sau: {s}")))?;
                format!("{TRANSIENT_LOG} (mạng/API). {} quay về Cần làm, tự chạy lại sau.", spec.target)
            }
            (_, _, RunExit::Transient) => {
                let s: String = summary.chars().take(200).collect();
                set_status(root, &spec.target_path, &[], &log(&format!("{TRANSIENT_LOG} (mạng/API), tự chạy lại sau: {s}")))?;
                format!("{TRANSIENT_LOG} (mạng/API). {} vẫn ở `{cur}`, tự chạy lại sau.", spec.target)
            }
            (Cmd::Work, "doing", e) => {
                let why = match e {
                    RunExit::Ok => "Agent kết thúc nhưng không chuyển task sang review".to_string(),
                    RunExit::Killed if ex.over_budget.is_some() => budget_msg(ex),
                    RunExit::Killed => "CEO dừng lần chạy".into(),
                    RunExit::Timeout => format!("Quá thời gian {} phút", spec.timeout.as_secs() / 60),
                    RunExit::MaxTurns => "Hết số lượt cho phép (max_turns)".into(),
                    _ => format!("Lỗi khi chạy: {}", summary.chars().take(200).collect::<String>()),
                };
                let reason = format!("{why} ({})", spec.run_id);
                set_status(root, &spec.target_path, &[("status", "blocked".into()), ("blocked_reason", yaml_str(&reason))], &log(&format!("Chặn task: {why}")))?;
                format!("{} bị chặn: {why}.", spec.target)
            }
            (_, _, RunExit::Ok) => format!("Xong. {} giờ ở trạng thái `{cur}`.", spec.target),
            (_, _, e) => {
                set_status(root, &spec.target_path, &[], &log(&format!("Lần chạy kết thúc `{}`: {summary}", e.as_str())))?;
                format!("Lần chạy kết thúc `{}`. {} vẫn ở `{cur}`.", e.as_str(), spec.target)
            }
        };
        if spec.cmd == Cmd::Review && exit == RunExit::Ok {
            match wrap_up(root, spec, now) {
                Ok((sys, note)) => {
                    files.extend(sys.iter().cloned());
                    out.system_files = sys;
                    out.note.push_str(&note);
                }
                Err(e) => out.note.push_str(&format!(" (Chưa chép bài học / đóng dự án được: {e:#})")),
            }
        }
        // B6: commit thay đổi trong worktree lên nhánh; task sang `review` thì chạy test, đỏ thì trả lại người làm ngay
        if let Some(r) = spec.repo.as_ref().filter(|_| spec.cmd == Cmd::Work) {
            let (rc, rt) = repo_after_work(root, spec, r, ex, exit, now, &mut files)?;
            repo_commit = rc;
            if let Some((note, rec)) = rt {
                out.note = note;
                test_rec = Some(rec);
            }
            if let Some(h) = &repo_commit {
                out.note.push_str(&format!(" Code: commit {h} trên nhánh {}.", r.branch));
            }
        }
        // G15 bước B: task đã sang `review` (test repo xanh hoặc không có) thì chạy luật máy trước Reviewer
        if spec.cmd == Cmd::Work && exit == RunExit::Ok {
            match checks_after_work(root, spec, now)? {
                Some((note, true)) => out.note = note,
                Some((note, false)) => out.note = format!("{} {note}", out.note.trim_end()),
                None => {}
            }
        }
    }

    // G17: tin của PM vào hội thoại. Ghi SAU bước guard (agent không ghi được `chat/`), commit cùng lần chạy
    if spec.cmd == Cmd::Intake {
        files.push(intake_reply(root, spec, exit, &summary, &out.violations, now)?);
        files.push(format!("{}/{}.chat", spec.dir(), spec.run_id));
    }

    // RUN-*.json
    let ended = spec.started + CDuration::milliseconds(ex.duration_ms as i64);
    let fmt = |t: NaiveDateTime| t.format("%Y-%m-%dT%H:%M:%S").to_string();
    let mut json = serde_json::json!({
        "id": spec.run_id,
        "task": spec.task,
        "agent": spec.agent,
        "dept": spec.dept,
        "brain": spec.brain.name(),
        "command": spec.cmd.name(),
        "started": fmt(spec.started),
        "ended": fmt(ended),
        "duration_ms": if has_result && res.duration_ms > 0 { res.duration_ms } else { ex.duration_ms },
        "num_turns": res.num_turns,
        "input_tokens": res.input_tokens,
        "cache_creation_tokens": res.cache_creation_tokens,
        "cache_read_tokens": res.cache_read_tokens,
        "output_tokens": res.output_tokens,
        "cost_usd_equivalent": res.cost_usd,
        "session_id": res.session_id,
        "exit": exit.as_str(),
        "summary": summary,
        "changed": out.changed,
        "reverted": out.reverted,
        "violations": out.violations,
        "denied_tools": res.denied_tools,
    });
    if let Some(r) = &spec.repo {
        json["repo"] = serde_json::json!({"name": r.name, "branch": r.branch, "commit": repo_commit});
    }
    if let Some(t) = &test_rec {
        json["test"] = serde_json::to_value(t)?;
    }
    if spec.cmd == Cmd::Reply {
        json["thread"] = spec.target.clone().into();
        json["reply_for"] = spec.reply_for.clone().into();
    }
    // G11 1.6: model thực tế (stream báo), không có thì model cấu hình; không biết thì bỏ trường
    if let Some(m) = spec.brain.stream_model(&ex.stream).or_else(|| (!spec.model.is_empty()).then(|| spec.model.clone())) {
        json["model"] = m.into();
    }
    write_atomic(&root.join(spec.json_rel()), serde_json::to_string_pretty(&json)?.as_bytes())?;
    if !ex.stderr.trim().is_empty() {
        write_atomic(&root.join(spec.stderr_rel()), ex.stderr.as_bytes())?;
        files.push(spec.stderr_rel());
    }
    if root.join(spec.profile_rel()).exists() {
        files.push(spec.profile_rel());
    }
    // G9.2: cấu hình MCP và tin nhắn agent gửi trong lần chạy (cả khi bị hoàn tác: trao đổi đã diễn ra)
    for f in [mcp_rel(&spec.run_id, spec.started), crate::room::run_journal(&spec.run_id)] {
        if root.join(&f).exists() {
            files.push(f);
        }
    }
    // G9.3: task đang chờ mà mọi câu hỏi đã có trả lời (hoặc chủ đề đã đóng) → `todo`
    files.extend(release_waiting(root, &spec.run_id, now)?);
    files.push(spec.log_rel());
    files.push(spec.json_rel());
    let mut seen = BTreeSet::new();
    // File agent tạo rồi bị hoàn tác không còn nữa: `git add` sẽ lỗi cả commit. Giữ file đã có trước lần chạy (xoá thật)
    files.retain(|f| seen.insert(f.clone()) && (root.join(f).exists() || before.0.contains_key(f)));
    // G11 1.7: log thô (.log, .stderr, .profile.md, .reverted/) giữ trên đĩa, không commit (trừ khi [backup] include_raw_logs = true)
    crate::backup::drop_raw_logs(root, &mut files);
    out.files = files;
    let head: String = one_line(summary.lines().next().unwrap_or("")).chars().take(72).collect();
    out.commit_subject = format!("{} {} {}: {}", spec.run_id, spec.target, spec.agent, head);
    out.summary = summary;
    Ok(out)
}

/// Sau 1 lần duyệt ổn: chép bài học Reviewer viết trong file task sang `memory/lessons.md`, và đóng dự án
/// (cùng REQ) khi mọi task đã đóng. Reviewer chỉ ghi file task, phần chung này hệ thống ghi ([`crate::wrapup`]).
/// Trả (file hệ thống đã ghi, câu thêm vào thông báo).
fn wrap_up(root: &Path, spec: &Spec, now: NaiveDateTime) -> Result<(Vec<String>, String)> {
    let mut files = vec![];
    let mut note = String::new();
    let ids = crate::wrapup::harvest_lessons(root, &spec.target_path, &now.format("%Y-%m-%d").to_string())?;
    if !ids.is_empty() {
        files.push(crate::wrapup::LESSONS.to_string());
        note.push_str(&format!(" Chép bài học {} vào {}.", ids.join(", "), crate::wrapup::LESSONS));
    }
    let o = Office::load(root);
    if let Some(t) = o.tasks.iter().find(|t| t.path == spec.target_path) {
        let edits = crate::wrapup::close_project(&o, t, None);
        if !edits.is_empty() {
            files.extend(crate::wrapup::apply(root, &edits, |m| format!("- {} [system] {} ({})", ts(now), one_line(m), spec.run_id))?);
            note.push_str(&crate::wrapup::summary(&edits));
        }
    }
    Ok((files, note))
}

// ---------- 4. Khôi phục khi khởi động (G7.4) ----------

/// Dòng Log khi khôi phục. Dispatcher thấy dòng này thì vẫn tự chạy lại (không coi là "không tiến triển").
pub const RECOVER_LOG: &str = "Khôi phục: app tắt đột ngột giữa lần chạy";

#[derive(Debug, Default)]
pub struct Recovered {
    /// File đã sửa/tạo (để commit).
    pub files: Vec<String>,
    /// Mỗi việc đã khôi phục 1 dòng.
    pub notes: Vec<String>,
}

/// Dòng giao việc của Dispatcher: (mã RUN, agent).
fn assignment(e: &crate::model::LogEntry) -> Option<(String, String)> {
    if e.actor != "dispatcher" {
        return None;
    }
    let m = &e.message;
    let agent = if let Some(x) = m.strip_prefix("Giao cho ").or_else(|| m.strip_prefix("Chạy lại cho ")) {
        x.split_whitespace().next()?.to_string()
    } else if m.starts_with("Giao Reviewer") {
        "reviewer".into()
    } else if m.starts_with("Giao PM") {
        "pm".into()
    } else if let Some(x) = m.strip_prefix("Giao ").filter(|x| x.contains(" trả lời TH-")) {
        x.split_whitespace().next()?.to_string()
    } else {
        return None;
    };
    let i = m.rfind("(RUN-")?;
    let id = m[i + 1..].trim_end_matches(')').to_string();
    Some((id, agent))
}

fn run_dir(run_id: &str) -> String {
    let d = run_id.trim_start_matches("RUN-");
    format!("runs/{}-{}", d.get(..4).unwrap_or("0000"), d.get(4..6).unwrap_or("00"))
}

/// Chạy lúc mở `vo serve` (chưa có lần chạy nào): app tắt đột ngột thì
/// - task còn `doing` → `todo` + Log;
/// - việc có lần chạy dở (dòng giao việc cuối cùng của Dispatcher chưa có `RUN-*.json`) → ghi Log để Dispatcher chạy lại;
/// - lần chạy dở → ghi `RUN-*.json` (`exit: error`, token lấy từ `.log` nếu có) để ngân sách tính đúng.
pub fn recover(root: &Path, now: NaiveDateTime) -> Result<Recovered> {
    let o = Office::load(root);
    let mut out = Recovered::default();
    use crate::model::RequestStatus as R;
    let mut targets: Vec<(&str, &str, &[crate::model::LogEntry], bool, bool)> = vec![];
    for t in &o.tasks {
        let doing = t.status == TaskStatus::Doing;
        // `waiting`: có thể có lượt `/reply` dở (dòng giao việc ghi trên task của người hỏi)
        targets.push((&t.id, &t.path, &t.log, doing, doing || matches!(t.status, TaskStatus::Review | TaskStatus::Waiting)));
    }
    for r in &o.requests {
        targets.push((&r.id, &r.path, &r.log, false, matches!(r.status, R::New | R::Planning)));
    }
    for (id, path, log, doing, open) in targets {
        if !open {
            continue;
        }
        // Dòng giao việc cuối cùng, và chưa có dòng nào của Dispatcher sau nó
        let last = log.iter().rposition(|e| e.actor == "dispatcher");
        let run = last.and_then(|i| assignment(&log[i]));
        let run = run.filter(|(rid, _)| !root.join(format!("{}/{rid}.json", run_dir(rid))).exists());
        if !doing && run.is_none() {
            continue;
        }
        let tag = run.as_ref().map(|(r, _)| format!(" ({r})")).unwrap_or_default();
        let (fields, what): (Vec<(&str, String)>, &str) =
            if doing { (vec![("status", "todo".into())], "trả về Cần làm, Dispatcher sẽ giao lại") } else { (vec![], "Dispatcher sẽ chạy lại") };
        set_status(root, path, &fields, &format!("- {} [dispatcher] {RECOVER_LOG}{tag}: {what}", ts(now)))?;
        out.files.push(path.to_string());
        out.notes.push(format!("{id}{tag}: {what}"));

        if let Some((rid, agent)) = run {
            let dir = run_dir(&rid);
            let log_rel = format!("{dir}/{rid}.log");
            let stream = fs::read_to_string(root.join(&log_rel)).unwrap_or_default();
            // Bộ não theo vai trò hiện tại trong vo.toml (lần chạy dở chưa có RUN json ghi bộ não)
            let role = o.config.as_ref().and_then(|c| c.agents.get(&agent));
            let brain = role.map(|a| a.brain).unwrap_or_default();
            let res = brain.parse_stream(&stream);
            let model = brain.stream_model(&stream).or_else(|| role.and_then(|a| brain.cli_model(a)));
            let started = NaiveDateTime::parse_from_str(rid.trim_start_matches("RUN-").get(..15).unwrap_or(""), "%Y%m%d-%H%M%S").unwrap_or(now);
            let fmt = |t: NaiveDateTime| t.format("%Y-%m-%dT%H:%M:%S").to_string();
            let mut json = serde_json::json!({
                "id": rid,
                "task": id,
                "agent": agent,
                "dept": o.tasks.iter().find(|t| t.id == id).map(|t| t.dept.as_str()).unwrap_or(""),
                "brain": brain.name(),
                "started": fmt(started),
                "ended": fmt(started + CDuration::milliseconds(res.duration_ms as i64)),
                "duration_ms": res.duration_ms,
                "num_turns": res.num_turns,
                "input_tokens": res.input_tokens,
                "cache_creation_tokens": res.cache_creation_tokens,
                "cache_read_tokens": res.cache_read_tokens,
                "output_tokens": res.output_tokens,
                "cost_usd_equivalent": res.cost_usd,
                "session_id": res.session_id,
                "exit": "error",
                "summary": format!("{RECOVER_LOG}. Phát hiện lúc mở lại app {}", now.format("%Y-%m-%d %H:%M")),
            });
            // Lượt `/reply` dở: "Giao <agent> trả lời TH-… [thay @T-xxxx] (RUN-…)"
            if let Some(m) = last.map(|i| log[i].message.as_str()).filter(|m| m.contains(" trả lời TH-")) {
                let mut w = m.split_whitespace().skip_while(|w| *w != "lời").skip(1);
                json["thread"] = w.next().unwrap_or("").into();
                let who = m.split_whitespace().find_map(|w| w.strip_prefix("@T-")).map(|x| format!("T-{x}")).unwrap_or_else(|| "pm".into());
                json["reply_for"] = who.into();
            }
            if let Some(m) = model {
                json["model"] = m.into();
            }
            let json_rel = format!("{dir}/{rid}.json");
            write_atomic(&root.join(&json_rel), serde_json::to_string_pretty(&json)?.as_bytes())?;
            out.files.push(json_rel);
            if root.join(&log_rel).exists() {
                out.files.push(log_rel);
            }
            let profile_rel = format!("{dir}/{rid}.profile.md");
            if root.join(&profile_rel).exists() {
                out.files.push(profile_rel);
            }
        }
    }
    // G17: lượt `/intake` dở (có dấu `.chat`, chưa có `.json`): ghi RUN json + báo lỗi trong hội thoại để CEO gửi lại
    for e in walkdir::WalkDir::new(root.join("runs")).into_iter().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some(rid) = n.strip_suffix(".chat").filter(|r| r.starts_with("RUN-")) else { continue };
        let json_path = e.path().with_extension("json");
        if json_path.exists() {
            continue;
        }
        let chat_id = fs::read_to_string(e.path()).unwrap_or_default().trim().to_string();
        let dir = run_dir(rid);
        let started = NaiveDateTime::parse_from_str(rid.trim_start_matches("RUN-").get(..15).unwrap_or(""), "%Y%m%d-%H%M%S").unwrap_or(now);
        let fmt = |t: NaiveDateTime| t.format("%Y-%m-%dT%H:%M:%S").to_string();
        let role = o.config.as_ref().and_then(|c| c.agents.get("pm"));
        let brain = role.map(|a| a.brain).unwrap_or_default();
        let res = brain.parse_stream(&fs::read_to_string(root.join(format!("{dir}/{rid}.log"))).unwrap_or_default());
        let json = serde_json::json!({
            "id": rid, "task": chat_id, "agent": "pm", "dept": "", "brain": brain.name(), "command": Cmd::Intake.name(),
            "started": fmt(started), "ended": fmt(started + CDuration::milliseconds(res.duration_ms as i64)),
            "duration_ms": res.duration_ms, "num_turns": res.num_turns, "input_tokens": res.input_tokens,
            "cache_creation_tokens": res.cache_creation_tokens, "cache_read_tokens": res.cache_read_tokens, "output_tokens": res.output_tokens,
            "cost_usd_equivalent": res.cost_usd, "session_id": res.session_id, "exit": "error",
            "summary": format!("{RECOVER_LOG}. Phát hiện lúc mở lại app {}", now.format("%Y-%m-%d %H:%M")),
        });
        let json_rel = format!("{dir}/{rid}.json");
        write_atomic(&root.join(&json_rel), serde_json::to_string_pretty(&json)?.as_bytes())?;
        out.files.extend([json_rel, format!("{dir}/{rid}.chat"), format!("{dir}/{rid}.log"), format!("{dir}/{rid}.profile.md")].into_iter().filter(|f| root.join(f).exists()));
        if let Ok(c) = crate::chat::load(root, &chat_id)
            && c.is_open()
        {
            let mut m = c.message("system", "loi", "PM chưa trả lời được: app tắt giữa lượt trả lời. Bấm Gửi lại cho PM.", now);
            m.run = rid.to_string();
            write_atomic(&root.join(c.rel()), c.with(&m)?.as_bytes())?;
            out.files.push(c.rel());
        }
        out.notes.push(format!("{chat_id} ({rid}): lượt trả lời dở, báo trong hội thoại"));
    }
    crate::backup::drop_raw_logs(root, &mut out.files);
    Ok(out)
}

/// G17: ghi tin của PM (hoặc tin lỗi) vào cuối hội thoại sau lượt `/intake`. Trả đường dẫn file chat.
fn intake_reply(root: &Path, spec: &Spec, exit: RunExit, summary: &str, viol: &[String], now: NaiveDateTime) -> Result<String> {
    let c = crate::chat::load(root, &spec.target)?;
    let mut m = if viol.is_empty() && exit == RunExit::Ok {
        let r = crate::chat::parse_reply(summary, &now.format("%Y-%m-%d").to_string());
        let mut m = c.message("pm", if r.draft.is_some() { "nhap" } else { "tin" }, &r.text, now);
        if !r.error.is_empty() {
            m.text = format!("{}\n\n_(Bản nháp chưa hợp lệ: {} PM sẽ sửa ở lượt sau.)_", m.text, r.error).trim().to_string();
            m.draft_error = r.error;
        }
        if m.text.is_empty() && r.draft.is_none() {
            m.text = "(PM kết thúc lượt mà không viết gì.)".into();
        }
        m.draft = r.draft;
        m
    } else {
        let why = if !viol.is_empty() {
            format!("PM vi phạm quy trình, đã hoàn tác: {}", viol.join("; "))
        } else {
            match exit {
                RunExit::Killed if summary.contains("ngân sách") => one_line(summary),
                RunExit::Killed => "CEO dừng lượt trả lời".into(),
                RunExit::Timeout => format!("quá thời gian {} giây", spec.timeout.as_secs()),
                RunExit::RateLimited => format!("{RATE_LIMIT_LOG} {}, thử lại sau", spec.brain.label()),
                RunExit::MaxTurns => "hết số bước cho phép (max_turns) trước khi viết xong".into(),
                _ => one_line(summary).chars().take(300).collect(),
            }
        };
        c.message("system", "loi", &format!("PM chưa trả lời được: {why}."), now)
    };
    m.run = spec.run_id.clone();
    write_atomic(&root.join(c.rel()), c.with(&m)?.as_bytes())?;
    Ok(c.rel())
}

/// Giờ hiện tại theo máy (Runner dùng; test truyền giờ cố định vào `prepare`/`finalize`).
pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

/// File `--mcp-config` của lần chạy (G9.2): `runs/<tháng>/RUN-….mcp.json`. Runner sở hữu như `.log`, `.json`.
pub fn mcp_rel(run_id: &str, started: NaiveDateTime) -> String {
    format!("runs/{}/{run_id}.mcp.json", started.format("%Y-%m"))
}
