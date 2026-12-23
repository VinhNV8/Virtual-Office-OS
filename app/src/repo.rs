//! B6 (G11 mục 3.5): không gian repo code thật cho người làm task.
//!
//! - Task ghi `repo: <tên>` (khoá `[repos.<tên>]` trong vo.toml). Lần `/work` đầu tiên tạo 1 `git worktree` riêng
//!   ở `office/.vo/worktrees/<mã task>`, trên nhánh `vo/<mã task>` tách từ `base`. Các lần sau (bị trả lại) làm tiếp ở đó.
//! - Agent chạy với cwd = worktree, office/ được thêm bằng `--add-dir` (Claude Code chặn `cd <thư mục> && lệnh`
//!   khi chỉ cho phép `Bash(lệnh:*)`, thử thật 22/12/2026 với 2.1.353). Worktree nằm trong `.vo/`: guard không chụp,
//!   git của office/ bỏ qua.
//! - Sau mỗi lần `/work`, Rust commit mọi thay đổi trong worktree lên nhánh. Task sang `review` thì Rust chạy lệnh `test`:
//!   đỏ thì trả lại người làm ngay (không tốn lượt Reviewer).
//! - Task xong, CEO bấm Tạo PR draft: đẩy nhánh lên `remote`, `gh pr create --draft`, **không merge**.

use crate::config::{Config, RepoCfg};
use crate::model::Task;
use anyhow::{Context, Result, bail};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Thư mục chứa worktree, tính từ office/ (nằm trong `.vo/`: không chụp, không commit).
pub const WORKTREES: &str = ".vo/worktrees";

/// Dòng Log khi test đỏ trả lại người làm. Dispatcher thấy dòng này thì vẫn tự giao lại (không coi là "không tiến triển").
pub const TEST_RED_LOG: &str = "Test đỏ";

/// Mỗi lần nạp phần cuối kết quả test vào hồ sơ: tối đa bấy nhiêu dòng / ký tự.
pub const TEST_TAIL_LINES: usize = 60;
pub const TEST_TAIL_CHARS: usize = 4000;
/// Diff nạp vào hồ sơ Reviewer: tối đa bấy nhiêu ký tự.
pub const DIFF_MAX_CHARS: usize = 15000;

pub fn worktree_rel(task: &str) -> String {
    format!("{WORKTREES}/{task}")
}

pub fn branch(task: &str) -> String {
    format!("vo/{task}")
}

/// Bỏ tiền tố `\\?\` của `canonicalize` trên Windows (CLI và git không hiểu).
pub fn plain(p: &Path) -> PathBuf {
    let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    PathBuf::from(c.to_string_lossy().trim_start_matches(r"\\?\").to_string())
}

/// Thư mục repo: `path` tính từ office/ (hoặc tuyệt đối).
pub fn repo_dir(root: &Path, rc: &RepoCfg) -> PathBuf {
    let p = Path::new(rc.path.trim());
    if p.is_absolute() { p.to_path_buf() } else { root.join(p) }
}

/// Repo của task (`None` = task không ghi `repo`). Lỗi khi vo.toml không có repo đó.
pub fn of_task<'a>(cfg: &'a Config, t: &Task) -> Result<Option<&'a RepoCfg>> {
    if t.repo.is_empty() {
        return Ok(None);
    }
    let names: Vec<&str> = cfg.repos.keys().map(String::as_str).collect();
    cfg.repos.get(&t.repo).map(Some).with_context(|| {
        format!("{}: `repo: {}` không có trong vo.toml (các repo: {}). Thêm mục `[repos.{}]` hoặc sửa task.", t.id, t.repo, if names.is_empty() { "chưa có".into() } else { names.join(", ") }, t.repo)
    })
}

/// Kiểm tra repo dùng được: thư mục là git repo, có nhánh `base`. Trả câu lỗi cho CEO.
pub fn check_repo(root: &Path, name: &str, rc: &RepoCfg) -> Result<PathBuf> {
    let dir = repo_dir(root, rc);
    if rc.path.trim().is_empty() {
        bail!("[repos.{name}] chưa ghi `path`.");
    }
    if !dir.join(".git").exists() {
        bail!("[repos.{name}] path = {:?}: {} không phải git repo.", rc.path, dir.display());
    }
    let ok = git(root, &dir).args(["rev-parse", "--verify", "--quiet", &format!("{}^{{commit}}", rc.base)]).output().map(|o| o.status.success()).unwrap_or(false);
    if !ok {
        bail!("[repos.{name}]: repo {} không có nhánh `{}` (base).", dir.display(), rc.base);
    }
    Ok(dir)
}

/// `git -C <dir>`, dùng `git` theo `[git] bin` của office/.
fn git(root: &Path, dir: &Path) -> Command {
    let mut c = Command::new(crate::git::find_bin(&crate::git::configured(root)).unwrap_or_else(|| PathBuf::from("git")));
    c.arg("-C").arg(dir);
    no_window(&mut c);
    c
}

fn no_window(_c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        _c.creation_flags(0x0800_0000);
    }
}

fn run(mut c: Command, what: &str) -> Result<String> {
    let out = c.output().with_context(|| format!("không chạy được {what}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let err = if err.trim().is_empty() { String::from_utf8_lossy(&out.stdout).to_string() } else { err.to_string() };
        bail!("{what}: {}", err.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

/// Worktree của task (tạo nếu chưa có): nhánh `vo/<task>` đã có thì gắn lại, chưa có thì tách từ `base`. Trả đường dẫn tuyệt đối.
pub fn ensure_worktree(root: &Path, name: &str, rc: &RepoCfg, task: &str) -> Result<PathBuf> {
    let wt = root.join(worktree_rel(task));
    if wt.join(".git").exists() {
        return Ok(wt);
    }
    let dir = check_repo(root, name, rc)?;
    std::fs::create_dir_all(root.join(WORKTREES))?;
    // Worktree cũ đã bị xoá tay: dọn mục treo trong repo trước khi tạo lại
    let _ = git(root, &dir).args(["worktree", "prune"]).output();
    let br = branch(task);
    let has = git(root, &dir).args(["rev-parse", "--verify", "--quiet", &format!("refs/heads/{br}")]).output().map(|o| o.status.success()).unwrap_or(false);
    let mut c = git(root, &dir);
    c.args(["worktree", "add"]);
    if has {
        c.arg(&wt).arg(&br);
    } else {
        c.arg("-b").arg(&br).arg(&wt).arg(&rc.base);
    }
    run(c, &format!("git worktree add ({br})"))?;
    Ok(wt)
}

/// Commit mọi thay đổi trong worktree (kể cả file mới). Trả mã commit ngắn, `None` khi không có gì để commit.
/// Repo chưa đặt `user.name`/`user.email` thì dùng `name`/`email` (`[git]` trong vo.toml).
pub fn commit_all(root: &Path, wt: &Path, message: &str, name: &str, email: &str) -> Result<Option<String>> {
    let mut add = git(root, wt);
    add.args(["add", "-A"]);
    run(add, "git add")?;
    let staged = git(root, wt).args(["diff", "--cached", "--quiet"]).status().context("không chạy được git diff")?;
    if staged.success() {
        return Ok(None);
    }
    let has = |k: &str| git(root, wt).args(["config", "--get", k]).output().map(|o| o.status.success()).unwrap_or(false);
    let mut c = git(root, wt);
    if !has("user.name") {
        c.arg("-c").arg(format!("user.name={name}"));
    }
    if !has("user.email") {
        c.arg("-c").arg(format!("user.email={email}"));
    }
    c.args(["commit", "-q", "--no-verify", "-F", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut ch = c.spawn().context("không chạy được git commit")?;
    {
        use std::io::Write;
        let mut si = ch.stdin.take().unwrap();
        si.write_all(message.as_bytes())?;
    }
    let out = ch.wait_with_output()?;
    if !out.status.success() {
        bail!("git commit: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let mut h = git(root, wt);
    h.args(["rev-parse", "--short", "HEAD"]);
    Ok(Some(run(h, "git rev-parse")?))
}

/// Số commit của nhánh worktree tính từ `base`.
pub fn ahead(root: &Path, wt: &Path, base: &str) -> usize {
    let mut c = git(root, wt);
    c.args(["rev-list", "--count", &format!("{base}..HEAD")]);
    run(c, "git rev-list").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

/// `git diff --stat base...HEAD` (thay đổi của nhánh so với chỗ tách).
pub fn diff_stat(root: &Path, wt: &Path, base: &str) -> String {
    let mut c = git(root, wt);
    c.args(["diff", "--stat", &format!("{base}...HEAD")]);
    run(c, "git diff --stat").unwrap_or_else(|e| format!("({e})"))
}

/// `git diff base...HEAD`, cắt còn `max` ký tự.
pub fn diff(root: &Path, wt: &Path, base: &str, max: usize) -> String {
    let mut c = git(root, wt);
    c.args(["diff", &format!("{base}...HEAD")]);
    let d = run(c, "git diff").unwrap_or_else(|e| format!("({e})"));
    if d.chars().count() <= max { d } else { d.chars().take(max).collect::<String>() + "\n…(đã cắt, xem đủ bằng git diff trong worktree)" }
}

/// Kết quả 1 lần chạy lệnh test.
#[derive(Debug, Clone, Default)]
pub struct TestRun {
    pub cmd: String,
    pub passed: bool,
    pub code: Option<i32>,
    pub timed_out: bool,
    pub duration_ms: u64,
    /// stdout rồi stderr
    pub output: String,
}

impl TestRun {
    /// Câu ngắn: `mã thoát 1`, `quá 15 phút`.
    pub fn why(&self) -> String {
        if self.timed_out {
            "quá thời gian".into()
        } else {
            match self.code {
                Some(c) => format!("mã thoát {c}"),
                None => "không chạy được".into(),
            }
        }
    }
}

/// Chạy `cmd` trong `dir` qua shell (`cmd /D /S /C` trên Windows, `sh -c` nơi khác), tối đa `timeout`.
/// Quá giờ thì kill cả cây tiến trình.
pub fn run_test(dir: &Path, cmd: &str, timeout: Duration) -> TestRun {
    let t0 = Instant::now();
    let mut r = TestRun { cmd: cmd.to_string(), ..Default::default() };
    #[cfg(windows)]
    let mut c = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.args(["/D", "/S", "/C"]).raw_arg(format!("\"{cmd}\""));
        c
    };
    #[cfg(not(windows))]
    let mut c = {
        let mut c = Command::new("sh");
        c.arg("-c").arg(cmd);
        c
    };
    c.current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).env("CI", "1");
    no_window(&mut c);
    let mut ch = match c.spawn() {
        Ok(ch) => ch,
        Err(e) => {
            r.output = format!("không chạy được lệnh test: {e}");
            return r;
        }
    };
    let pipe = |p: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            if let Some(mut p) = p {
                let _ = p.read_to_end(&mut b);
            }
            String::from_utf8_lossy(&b).into_owned()
        })
    };
    let out = pipe(ch.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = pipe(ch.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let status = loop {
        match ch.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if t0.elapsed() >= timeout => {
                r.timed_out = true;
                crate::runner::kill_tree(ch.id());
                let _ = ch.kill();
                let _ = ch.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break None,
        }
    };
    let (o, e) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    r.output = if e.trim().is_empty() { o } else if o.trim().is_empty() { e } else { format!("{o}\n--- stderr ---\n{e}") };
    r.code = status.and_then(|s| s.code());
    r.passed = !r.timed_out && status.is_some_and(|s| s.success());
    r.duration_ms = t0.elapsed().as_millis() as u64;
    r
}

/// Phần cuối của `s`: tối đa `lines` dòng và `max` ký tự.
pub fn tail(s: &str, lines: usize, max: usize) -> String {
    let all: Vec<&str> = s.trim_end().lines().collect();
    let mut v: Vec<&str> = all[all.len().saturating_sub(lines)..].to_vec();
    while v.len() > 1 && v.iter().map(|l| l.chars().count() + 1).sum::<usize>() > max {
        v.remove(0);
    }
    let mut t = v.join("\n");
    if t.chars().count() > max {
        t = t.chars().skip(t.chars().count() - max).collect();
    }
    if v.len() < all.len() { format!("…(bỏ phần đầu)\n{t}") } else { t }
}

/// Phần "Repo code thật" của hồ sơ `/work` (người làm). `last_red`: (mã lần chạy, phần cuối kết quả) của lần test đỏ gần nhất.
pub fn work_context(root: &Path, name: &str, rc: &RepoCfg, t: &Task, wt: &Path, last_red: Option<(String, String, String)>) -> String {
    let office = plain(root);
    let wt = plain(wt);
    let tools = if rc.allowed_tools.is_empty() { "không có lệnh nào thêm".to_string() } else { rc.allowed_tools.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ") };
    let test = if rc.test.trim().is_empty() { "chưa cấu hình (Reviewer tự xem code)".to_string() } else { format!("`{}`", rc.test) };
    let mut s = format!(
        "## Repo code thật (B6, hệ thống nạp sẵn)\n\n\
         Task này sửa code của repo `{name}`. Bạn đang chạy **trong worktree riêng của task**, không phải trong office/.\n\n\
         - Thư mục làm việc (cwd): `{}` = nhánh `{}`, tách từ `{}`. Sửa code, thêm file, chạy lệnh ở đây.\n\
         - Office: `{}`. File task, Output, knowledge: **dùng đường dẫn tuyệt đối** bắt đầu bằng thư mục này (ví dụ `{}`).\n\
         - Lệnh được phép thêm cho repo này: {tools}. Chạy thẳng trong cwd, **không** dùng `cd … &&` (bị chặn).\n\
         - Không chạy `git` (commit, đổi nhánh, push). Hết lượt, hệ thống tự commit mọi thay đổi trong worktree lên nhánh `{}`.\n\
         - Lệnh test hệ thống chạy sau khi bạn chuyển task sang `review`: {test}. Đỏ thì task quay lại bạn ngay, kèm kết quả.\n\
         - Mục `## Output` của task: ghi đường dẫn file đã sửa **trong repo** (tương đối từ gốc repo) và nhánh `{}`. Mục `## Bàn giao`: tóm tắt thay đổi, cách chạy, phần chưa làm.",
        wt.display(),
        branch(&t.id),
        rc.base,
        office.display(),
        office.join(&t.path).display(),
        branch(&t.id),
        branch(&t.id),
    );
    let n = ahead(root, &wt, &rc.base);
    if n > 0 {
        s += &format!("\n\n### Nhánh đã có {n} commit từ các lần trước\n\n```\n{}\n```", diff_stat(root, &wt, &rc.base));
    }
    if let Some((run, cmd, out)) = last_red {
        s += &format!("\n\n### Test đỏ ở lần trước ({run}): `{cmd}`\n\nSửa cho test xanh trước khi chuyển `review`. Phần cuối kết quả:\n\n```\n{out}\n```");
    }
    s
}

/// Phần "Repo code thật" của hồ sơ `/review`: diff của nhánh, kết quả test gần nhất.
pub fn review_context(root: &Path, name: &str, rc: &RepoCfg, t: &Task, wt: &Path, last_test: Option<(String, bool, String)>) -> String {
    let w = plain(wt);
    let mut s = format!(
        "## Repo code thật (B6, hệ thống nạp sẵn)\n\n\
         Task này sửa code của repo `{name}` trên nhánh `{}` (tách từ `{}`). Worktree: `{}` (chỉ đọc, **không sửa** file ở đó).\n\
         Chấm theo diff dưới đây và các file trong worktree. Bạn không chạy được test: dùng kết quả hệ thống đã chạy.",
        branch(&t.id),
        rc.base,
        w.display()
    );
    match last_test {
        Some((run, true, cmd)) => s += &format!("\n\n- Test `{cmd}`: **xanh** ({run})."),
        Some((run, false, cmd)) => s += &format!("\n\n- Test `{cmd}`: **đỏ** ({run}). Không đạt tiêu chí cần test."),
        None if rc.test.trim().is_empty() => s += "\n\n- Repo chưa cấu hình lệnh test.",
        None => s += "\n\n- Chưa có kết quả test.",
    }
    if wt.join(".git").exists() {
        s += &format!(
            "\n\n### Thay đổi ({} commit)\n\n```\n{}\n```\n\n### Diff\n\n```diff\n{}\n```",
            ahead(root, wt, &rc.base),
            diff_stat(root, wt, &rc.base),
            diff(root, wt, &rc.base, DIFF_MAX_CHARS)
        );
    } else {
        s += "\n\n(Không thấy worktree của task: người làm chưa chạy lần nào?)";
    }
    s
}

/// File chạy `gh`: biến VO_GH_BIN, rồi PATH, rồi nơi cài chuẩn trên Windows.
pub fn gh_bin() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VO_GH_BIN") {
        return Some(PathBuf::from(p));
    }
    crate::runner::find_bin("gh").or_else(|| {
        let p = PathBuf::from(r"C:\Program Files\GitHub CLI\gh.exe");
        (cfg!(windows) && p.is_file()).then_some(p)
    })
}

/// Link PR đầu tiên trong `s` (`https://…/pull/…`).
fn pr_url(s: &str) -> Option<String> {
    s.split_whitespace().find(|w| w.starts_with("https://") && w.contains("/pull/")).map(|w| w.trim_end_matches(['.', ',', ')']).to_string())
}

/// CEO bấm Tạo PR draft: commit nốt thay đổi còn lại trong worktree, đẩy nhánh `vo/<task>` lên `remote`,
/// `gh pr create --draft` nhắm vào `base`. Không merge. Xong thì gỡ worktree (nhánh vẫn giữ). Trả link PR.
pub fn open_pr(root: &Path, cfg: &Config, t: &Task) -> Result<String> {
    let (rc, dir, br, wt) = ready_branch(root, cfg, t)?;
    let mut push = git(root, &dir);
    push.args(["push", "-u", &rc.remote, &format!("{br}:{br}")]);
    run(push, &format!("git push {} {br}", rc.remote))?;

    let gh = gh_bin().context("không tìm thấy `gh` (GitHub CLI). Cài từ https://cli.github.com rồi chạy `gh auth login` 1 lần")?;
    let title = format!("{}: {}", t.id, t.title);
    let body = format!(
        "Task {} của Virtual Office OS ({}).\n\nNhánh `{br}` do agent `{}` làm, Reviewer đã duyệt. PR draft: người review rồi tự merge.\n\n{}",
        t.id,
        t.project,
        t.owner,
        if t.handoff.is_empty() { String::new() } else { format!("## Bàn giao\n\n{}", t.handoff.trim()) }
    );
    let mut c = Command::new(&gh);
    c.args(["pr", "create", "--draft", "--base", &rc.base, "--head", &br, "--title", &title, "--body", &body]).current_dir(&dir);
    no_window(&mut c);
    let out = c.output().with_context(|| format!("không chạy được {}", gh.display()))?;
    let (so, se) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    // Đã có PR cho nhánh này: gh báo lỗi kèm link, dùng link đó
    let url = pr_url(&so).or_else(|| pr_url(&se));
    let url = match (out.status.success(), url) {
        (_, Some(u)) => u,
        (true, None) => bail!("gh pr create không trả link PR: {}", so.trim()),
        (false, None) => bail!("gh pr create: {}", if se.trim().is_empty() { so.trim() } else { se.trim() }),
    };
    remove_worktree(root, &dir, &wt);
    Ok(url)
}

/// CEO bấm Duyệt code thì làm gì ([`RepoCfg::approve`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approve {
    /// Merge `vo/<task>` vào `base` ngay trên máy
    Merge,
    /// Đẩy nhánh + PR draft trên GitHub
    Pr,
    /// Chỉ giữ nhánh, CEO tự merge
    Branch,
}

/// Repo có remote `remote` thật (đã `git remote add`).
pub fn has_remote(root: &Path, rc: &RepoCfg) -> bool {
    !rc.remote.trim().is_empty() && git(root, &repo_dir(root, rc)).args(["remote", "get-url", rc.remote.trim()]).output().is_ok_and(|o| o.status.success())
}

/// Cách duyệt của repo: theo `approve`; rỗng thì có `remote` (đã khai báo trong repo) và có `gh` → PR, không thì merge.
pub fn approve_mode(root: &Path, rc: &RepoCfg) -> Approve {
    match rc.approve.trim() {
        "merge" => Approve::Merge,
        "pr" => Approve::Pr,
        "branch" => Approve::Branch,
        _ if has_remote(root, rc) && gh_bin().is_some() => Approve::Pr,
        _ => Approve::Merge,
    }
}

/// Nhánh của task đã có trong repo, và có ít nhất 1 commit so với `base`. Commit nốt phần còn lại trong worktree trước.
fn ready_branch(root: &Path, cfg: &Config, t: &Task) -> Result<(RepoCfg, PathBuf, String, PathBuf)> {
    let rc = of_task(cfg, t)?.context("task không ghi `repo`")?.clone();
    let dir = check_repo(root, &t.repo, &rc)?;
    let br = branch(&t.id);
    let wt = root.join(worktree_rel(&t.id));
    if wt.join(".git").exists() {
        commit_all(root, &wt, &format!("{}: phần còn lại trước khi duyệt", t.id), &cfg.git.name, &cfg.git.email)?;
    }
    let has = git(root, &dir).args(["rev-parse", "--verify", "--quiet", &format!("refs/heads/{br}")]).output().map(|o| o.status.success()).unwrap_or(false);
    if !has {
        bail!("Repo {} không có nhánh `{br}` (người làm chưa chạy lần nào, hoặc nhánh đã bị xoá).", dir.display());
    }
    let mut c = git(root, &dir);
    c.args(["rev-list", "--count", &format!("{}..{br}", rc.base)]);
    if run(c, "git rev-list")?.trim() == "0" {
        bail!("Nhánh `{br}` chưa có commit nào so với `{}`: không có gì để duyệt.", rc.base);
    }
    Ok((rc, dir, br, wt))
}

fn remove_worktree(root: &Path, dir: &Path, wt: &Path) {
    if wt.exists() {
        let _ = git(root, dir).arg("worktree").arg("remove").arg("--force").arg(wt).output();
    }
}

/// CEO duyệt code, repo không có GitHub: merge `vo/<task>` vào `base` ngay trong repo (`git merge --no-ff`).
/// Chỉ làm khi repo đang ở nhánh `base` và không có thay đổi chưa commit (không ghi đè việc đang dở). Xung đột: huỷ merge.
/// `base` đã có commit mới từ lúc tách nhánh thì chạy lại lệnh `test` trên kết quả merge: đỏ thì hoàn tác merge.
/// Xong thì gỡ worktree, xoá nhánh. Trả mã commit merge (ngắn). Lỗi = repo như trước khi bấm.
pub fn merge_local(root: &Path, cfg: &Config, t: &Task) -> Result<String> {
    let (rc, dir, br, wt) = ready_branch(root, cfg, t)?;
    let mut c = git(root, &dir);
    c.args(["symbolic-ref", "--quiet", "--short", "HEAD"]);
    let cur = run(c, "git symbolic-ref").unwrap_or_default();
    if cur.trim() != rc.base {
        bail!("Repo {} đang ở nhánh `{}`, không phải `{}`: chuyển về `{}` rồi bấm lại, hoặc bấm Giữ nhánh để tự merge.", dir.display(), if cur.is_empty() { "(detached)" } else { cur.trim() }, rc.base, rc.base);
    }
    let mut c = git(root, &dir);
    c.args(["status", "--porcelain", "--untracked-files=no"]);
    let dirty = run(c, "git status")?;
    if !dirty.trim().is_empty() {
        let files: Vec<&str> = dirty.lines().map(|l| l.get(3..).unwrap_or(l)).take(5).collect();
        bail!(
            "Repo {} có {} file đang sửa dở chưa commit ({}{}): không merge để khỏi ghi đè. Commit hoặc cất (stash) rồi bấm lại, hoặc bấm Giữ nhánh để tự merge.",
            dir.display(),
            dirty.lines().count(),
            files.join(", "),
            if dirty.lines().count() > 5 { ", …" } else { "" }
        );
    }
    let mut c = git(root, &dir);
    c.args(["rev-parse", "HEAD"]);
    let old = run(c, "git rev-parse")?;
    let mut c = git(root, &dir);
    c.args(["merge-base", "HEAD", &br]);
    let moved = run(c, "git merge-base")?.trim() != old.trim();

    let (name, email) = (cfg.git.name.as_str(), cfg.git.email.as_str());
    let has = |k: &str| git(root, &dir).args(["config", "--get", k]).output().map(|o| o.status.success()).unwrap_or(false);
    let mut m = git(root, &dir);
    if !has("user.name") {
        m.arg("-c").arg(format!("user.name={name}"));
    }
    if !has("user.email") {
        m.arg("-c").arg(format!("user.email={email}"));
    }
    m.args(["merge", "--no-ff", "--no-edit", "-m", &format!("Merge {br}: {} ({}, CEO duyệt)", t.title, t.id), &br]);
    if let Err(e) = run(m, &format!("git merge {br}")) {
        let mut c = git(root, &dir);
        c.args(["diff", "--name-only", "--diff-filter=U"]);
        let conflicts = run(c, "git diff").unwrap_or_default();
        let _ = git(root, &dir).args(["merge", "--abort"]).output();
        if conflicts.trim().is_empty() {
            bail!("Không merge được `{br}` vào `{}`: {e:#}. Đã huỷ merge, repo như cũ.", rc.base);
        }
        bail!(
            "Xung đột khi merge `{br}` vào `{}` ({}). Đã huỷ merge, repo như cũ. Bấm Giữ nhánh để tự merge, hoặc tạo task sửa cho coder.",
            rc.base,
            conflicts.lines().take(5).collect::<Vec<_>>().join(", ")
        );
    }
    if moved && !rc.test.trim().is_empty() {
        let tr = run_test(&dir, rc.test.trim(), Duration::from_secs(rc.test_timeout_minutes.max(1) as u64 * 60));
        if !tr.passed {
            let _ = git(root, &dir).args(["reset", "--keep", old.trim()]).output();
            bail!(
                "`{}` đã có commit mới từ lúc tách nhánh, test `{}` trên kết quả merge bị đỏ ({}). Đã hoàn tác merge. Cuối kết quả: {}",
                rc.base,
                tr.cmd,
                tr.why(),
                tail(&tr.output, 3, 300).replace('\n', " · ")
            );
        }
    }
    let mut c = git(root, &dir);
    c.args(["rev-parse", "--short", "HEAD"]);
    let hash = run(c, "git rev-parse")?;
    remove_worktree(root, &dir, &wt);
    let _ = git(root, &dir).args(["branch", "-d", &br]).output();
    Ok(hash)
}

/// CEO duyệt code nhưng tự merge (nút Giữ nhánh): commit nốt, gỡ worktree, **giữ** nhánh `vo/<task>`. Trả tên nhánh.
pub fn keep_branch(root: &Path, cfg: &Config, t: &Task) -> Result<String> {
    let (_, dir, br, wt) = ready_branch(root, cfg, t)?;
    remove_worktree(root, &dir, &wt);
    Ok(br)
}

#[cfg(test)]
mod tests {
    #[test]
    fn tail_keeps_last_lines_within_limit() {
        let s: String = (1..=100).map(|i| format!("dòng {i}\n")).collect();
        let t = super::tail(&s, 5, 1000);
        assert!(t.starts_with("…(bỏ phần đầu)\ndòng 96"), "{t}");
        assert!(t.ends_with("dòng 100"));
        assert_eq!(super::tail("a\nb", 5, 1000), "a\nb");
        assert!(super::tail(&s, 100, 30).chars().count() < 50);
    }

    #[test]
    fn finds_pr_url() {
        assert_eq!(super::pr_url("Creating draft…\nhttps://github.com/a/b/pull/7\n").as_deref(), Some("https://github.com/a/b/pull/7"));
        assert_eq!(super::pr_url("a pull request for branch \"vo/T-1\" already exists:\nhttps://github.com/a/b/pull/3.").as_deref(), Some("https://github.com/a/b/pull/3"));
        assert_eq!(super::pr_url("lỗi"), None);
    }
}
