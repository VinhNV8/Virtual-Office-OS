//! Runner (G5): chạy 1 lệnh của công ty bằng `claude -p`, giống `scripts/run-task.sh` của G1.
//!
//! 1. [`prepare`]: chọn lệnh theo trạng thái (todo/doing → `/work`, review → `/review`, REQ new/planning → `/plan`),
//!    kiểm tra phụ thuộc, dự án đã duyệt, ngân sách; đóng vai Dispatcher chuyển task todo → doing.
//! 2. [`execute`]: gọi claude (cwd = office/, prompt qua stdin, tham số dạng mảng), ghi stream vào `.log`,
//!    đẩy từng dòng ra màn Live; Dừng/timeout thì kill cả cây tiến trình.
//! 3. [`finalize`]: so sánh file trước/sau (guard), sai phạm vi hoặc sai luật chuyển trạng thái thì hoàn tác
//!    và chặn task; ghi `RUN-*.json`.

use crate::claude_output::{RunResult, parse_stream};
use crate::config::Config;
use crate::edit::{append_log, one_line, set_field, yaml_str};
use crate::frontmatter::{self, normalize};
use crate::guard::{self, Changed, Kind, Snapshot};
use crate::live::{LiveEvent, describe};
use crate::model::{Level, RunExit, TaskStatus};
use crate::store::{Office, dept_file, role_file, write_atomic};
use crate::rules;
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
}

impl Cmd {
    pub fn name(self) -> &'static str {
        match self {
            Cmd::Work => "work",
            Cmd::Review => "review",
            Cmd::Plan => "plan",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Cmd::Work => "Làm task",
            Cmd::Review => "Kiểm duyệt",
            Cmd::Plan => "Lập kế hoạch",
        }
    }
}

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
    /// `T-xxxx` hoặc `REQ-xxxx`
    pub target: String,
    /// File của target, tương đối từ office/
    pub target_path: String,
    pub agent: String,
    /// Phòng ban của task (rỗng nếu không có)
    pub dept: String,
    pub prompt: String,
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
        rel.starts_with(&format!("{}/{}.", self.dir, self.run_id)) || guard::allowed(&self.lock, rel)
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

/// Tìm file chạy trong PATH (có đuôi .exe/.cmd trên Windows). Với `claude` còn thử `~/.local/bin` (trình cài native).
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
    let (cmd, target_path, agent, needs_plan_approval, dispatch) = if target.starts_with("T-") {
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
    } else {
        bail!("mã không hợp lệ: {target}");
    };

    let a = cfg.agents.get(&agent).with_context(|| format!("vo.toml không có agent `{agent}`"))?;
    if !a.enabled {
        bail!("Agent {agent} đang tắt trong vo.toml.");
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
    if cmd != Cmd::Plan {
        let t = o.tasks.iter().find(|t| t.id == target).unwrap();
        let u = used(&|r| r.task == target);
        if t.budget_tokens > 0 && u >= t.budget_tokens {
            bail!("{target} đã dùng {u} / {} token ngân sách. CEO tăng `budget_tokens` hoặc huỷ task.", t.budget_tokens);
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
    let write = guard::expand(&a.write, task_file, &outputs);
    Ok(Checked { cmd, target_path, agent, dept, doer, needs_plan_approval, dispatch, budget_left: left, write })
}

/// Kiểm tra điều kiện, chọn lệnh, giao việc (todo → doing). Lỗi = không ghi gì.
/// `busy`: các lần chạy đang diễn ra. Vùng ghi trùng với 1 trong số đó thì không chạy ([`conflict`]).
pub fn prepare(root: &Path, opts: &Options, target: &str, now: NaiveDateTime, busy: &[Peer]) -> Result<Spec> {
    let o = Office::load(root);
    let cfg: &Config = o.config.as_ref().context("vo.toml lỗi, xem trang Cần duyệt")?;
    let checked = check(&o, cfg, target, now, busy)?;
    if let Some(why) = conflict(target, &checked.lock(), busy) {
        bail!("{target}: {why}");
    }
    let Checked { cmd, target_path, agent, dept, doer, needs_plan_approval, dispatch, budget_left, write } = checked;
    let a = &cfg.agents[&agent];
    let extra = match cmd {
        Cmd::Work => o.tasks.iter().find(|t| t.id == target).and_then(|t| handoffs(&o, t)),
        _ => None,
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

    let bin_name = opts.bin.clone().or_else(|| std::env::var_os("VO_CLAUDE_BIN").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from(&cfg.claude.bin));
    let bin = find_bin(&bin_name.to_string_lossy()).with_context(|| format!("không tìm thấy `{}`. Cài Claude Code (bản native) hoặc sửa [claude] bin trong vo.toml", bin_name.display()))?;
    // Hồ sơ nhân viên ghi ra file cạnh log của lần chạy (để CEO xem lại agent đã được dặn gì)
    let profile_rel = format!("runs/{}/{run_id}.profile.md", now.format("%Y-%m"));
    let mut args: Vec<String> = vec![
        "-p".into(),
        "--output-format".into(),
        "stream-json".into(),
        "--verbose".into(),
        "--max-turns".into(),
        cfg.claude.max_turns.to_string(),
        "--tools".into(),
        cfg.claude.tools.join(","),
        "--allowedTools".into(),
        a.allowed_tools.join(","),
        "--permission-mode".into(),
        "dontAsk".into(),
        "--strict-mcp-config".into(),
        "--append-system-prompt-file".into(),
        root.join(&profile_rel).to_string_lossy().into_owned(),
    ];
    if !a.model.is_empty() {
        args.extend(["--model".to_string(), a.model.clone()]);
    }
    let prompt = prompt(root, cmd, target, &run_id)?;
    fs::create_dir_all(&dir)?;
    write_atomic(&root.join(&profile_rel), profile_text.as_bytes())?;

    // Giao việc: ghi file TRƯỚC khi chụp trạng thái, nên không bị tính là thay đổi của agent
    let msg = match (cmd, dispatch) {
        (Cmd::Work, true) => format!("Giao cho {agent} ({run_id})"),
        (Cmd::Work, false) => format!("Chạy lại cho {agent} ({run_id})"),
        (Cmd::Review, _) => format!("Giao Reviewer kiểm duyệt ({run_id})"),
        (Cmd::Plan, _) => format!("Giao PM lập kế hoạch ({run_id})"),
    };
    let full = root.join(&target_path);
    let mut text = normalize(&fs::read_to_string(&full)?);
    if dispatch {
        text = set_field(&text, "status", "doing")?;
    }
    text = append_log(&text, &format!("- {} [dispatcher] {msg}", ts(now)));
    write_atomic(&full, text.as_bytes())?;

    Ok(Spec {
        run_id,
        cmd,
        target: target.to_string(),
        target_path: target_path.clone(),
        agent,
        dept,
        prompt,
        bin,
        args,
        timeout: opts.timeout.unwrap_or(Duration::from_secs(cfg.claude.timeout_minutes as u64 * 60)),
        write,
        started: now,
        needs_plan_approval,
        pre_files: vec![target_path],
        budget_left,
        count_cache_reads: cfg.budget.count_cache_reads,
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
    c.args(&spec.args).current_dir(root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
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
                    push(describe(&l, secs(), &root_s));
                    ex.stream.push_str(&l);
                    ex.stream.push('\n');
                    if let (Some(limit), Some((id, u))) = (spec.budget_left, crate::live::usage(&l)) {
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
            // Reviewer đóng dự án và REQ khi mọi task xong
            (Cmd::Review, false) => b == "done" && !p.contains("/tasks/"),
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
pub const RATE_LIMIT_LOG: &str = "Hết lượt gói Claude";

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
pub fn finalize(root: &Path, spec: &Spec, before: &Snapshot, ex: &Exec, external: &BTreeSet<String>, peers: &[Peer], now: NaiveDateTime) -> Result<Outcome> {
    let has_result = ex.stream.lines().any(|l| l.contains("\"type\":\"result\""));
    let res = with_partial_usage(parse_stream(&ex.stream), &ex.stream, has_result);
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

    let after = Snapshot::take(root);
    let (changes, intrusions) = changes_of(root, spec, &ex.stream, Snapshot::diff(before, &after), external, peers);
    let mut viol = violations(root, spec, before, &after, &changes);
    viol.extend(intrusions);
    let mut out = Outcome { exit, changed: changes.iter().map(Changed::label).collect(), result: res.clone(), ..Default::default() };
    let mut files: Vec<String> = spec.pre_files.clone();
    files.extend(changes.iter().map(|c| c.path.clone()));
    let log = |m: &str| format!("- {} [dispatcher] {} ({})", ts(now), one_line(m), spec.run_id);

    if !viol.is_empty() {
        guard::revert(root, before, &changes, &spec.reverted_rel()).context("hoàn tác thất bại")?;
        out.reverted = changes.iter().map(|c| c.path.clone()).collect();
        let first = viol[0].clone();
        if spec.cmd == Cmd::Plan {
            set_status(root, &spec.target_path, &[], &log(&format!("Hoàn tác {} file vì agent vi phạm quy trình: {first}", changes.len())))?;
        } else {
            let reason = format!("Agent vi phạm quy trình ({}): {first}. Đã hoàn tác, bản của agent ở {}/", spec.run_id, spec.reverted_rel());
            set_status(
                root,
                &spec.target_path,
                &[("status", "blocked".into()), ("blocked_reason", yaml_str(&reason))],
                &log(&format!("Hoàn tác {} file, chặn task: {first}", changes.len())),
            )?;
        }
        out.note = format!("Vi phạm: {}. Đã hoàn tác {} file và chặn {}.", viol.join("; "), changes.len(), spec.target);
        summary = format!("VI PHẠM: {}. {summary}", viol.join("; "));
        files.extend(walkdir::WalkDir::new(root.join(spec.reverted_rel())).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| {
            e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/")
        }));
        out.violations = viol;
    } else {
        let cur = fs::read(root.join(&spec.target_path)).ok().and_then(|b| field(&b, "status")).unwrap_or_default();
        out.note = match (spec.cmd, cur.as_str(), exit) {
            (Cmd::Work, "doing", RunExit::RateLimited) => {
                set_status(root, &spec.target_path, &[("status", "todo".into())], &log(&format!("{RATE_LIMIT_LOG}, trả về Cần làm: {summary}")))?;
                format!("Hết lượt gói Claude. {} quay về Cần làm, chạy lại sau.", spec.target)
            }
            (_, _, RunExit::RateLimited) => {
                set_status(root, &spec.target_path, &[], &log(&format!("{RATE_LIMIT_LOG}, chạy lại sau: {summary}")))?;
                format!("Hết lượt gói Claude. {} vẫn ở `{cur}`, chạy lại sau.", spec.target)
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
    }

    // RUN-*.json
    let ended = spec.started + CDuration::milliseconds(ex.duration_ms as i64);
    let fmt = |t: NaiveDateTime| t.format("%Y-%m-%dT%H:%M:%S").to_string();
    let json = serde_json::json!({
        "id": spec.run_id,
        "task": spec.target,
        "agent": spec.agent,
        "dept": spec.dept,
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
    write_atomic(&root.join(spec.json_rel()), serde_json::to_string_pretty(&json)?.as_bytes())?;
    if !ex.stderr.trim().is_empty() {
        write_atomic(&root.join(spec.stderr_rel()), ex.stderr.as_bytes())?;
        files.push(spec.stderr_rel());
    }
    if root.join(spec.profile_rel()).exists() {
        files.push(spec.profile_rel());
    }
    files.push(spec.log_rel());
    files.push(spec.json_rel());
    let mut seen = BTreeSet::new();
    files.retain(|f| seen.insert(f.clone()));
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
        let edits = crate::wrapup::close_project(&o, &t.project, None);
        if !edits.is_empty() {
            files.extend(crate::wrapup::apply(root, &edits, |m| format!("- {} [system] {} ({})", ts(now), one_line(m), spec.run_id))?);
            note.push_str(&format!(" Dự án {} xong: đã đóng {}.", t.project, edits.iter().map(|e| e.0.as_str()).collect::<Vec<_>>().join(", ")));
        }
    }
    Ok((files, note))
}

/// Không có dòng `result` (bị dừng giữa chừng): lấy token cộng từ từng tin nhắn, để ngân sách vẫn bị trừ.
fn with_partial_usage(mut r: RunResult, stream: &str, has_result: bool) -> RunResult {
    if !has_result {
        let u = crate::live::usage_total(stream);
        (r.input_tokens, r.cache_creation_tokens, r.cache_read_tokens, r.output_tokens) = (u[0], u[1], u[2], u[3]);
    }
    r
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
        targets.push((&t.id, &t.path, &t.log, doing, doing || t.status == TaskStatus::Review));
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
            let has_result = stream.lines().any(|l| l.contains("\"type\":\"result\""));
            let res = with_partial_usage(parse_stream(&stream), &stream, has_result);
            let started = NaiveDateTime::parse_from_str(rid.trim_start_matches("RUN-").get(..15).unwrap_or(""), "%Y%m%d-%H%M%S").unwrap_or(now);
            let fmt = |t: NaiveDateTime| t.format("%Y-%m-%dT%H:%M:%S").to_string();
            let json = serde_json::json!({
                "id": rid,
                "task": id,
                "agent": agent,
                "dept": o.tasks.iter().find(|t| t.id == id).map(|t| t.dept.as_str()).unwrap_or(""),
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
    Ok(out)
}

/// Giờ hiện tại theo máy (Runner dùng; test truyền giờ cố định vào `prepare`/`finalize`).
pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}
