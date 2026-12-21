//! Commit thay đổi của CEO vào git của `office/` (mỗi thao tác 1 commit `ceo: ...`).

use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

fn git(root: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("-C").arg(root);
    c
}

fn run(mut c: Command) -> Result<String> {
    let out = c.output().context("không chạy được `git` (đã cài git chưa?)")?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// `office/` có phải git repo không.
pub fn is_repo(root: &Path) -> bool {
    root.join(".git").exists()
}

/// Commit đúng các file `files` (đường dẫn tương đối từ office/). Trả mã commit ngắn.
/// Repo chưa đặt `user.name`/`user.email` thì dùng `name`/`email` (mặc định "CEO" trong vo.toml `[git]`).
pub fn commit(root: &Path, files: &[String], message: &str, name: &str, email: &str) -> Result<String> {
    let mut add = git(root);
    add.args(["add", "--"]).args(files);
    run(add)?;

    let has = |k: &str| {
        let mut c = git(root);
        c.args(["config", "--get", k]);
        run(c).map(|v| !v.is_empty()).unwrap_or(false)
    };
    let mut c = git(root);
    if !has("user.name") || !has("user.email") {
        c.args(["-c", &format!("user.name={name}"), "-c", &format!("user.email={email}")]);
    }
    c.args(["commit", "-q", "-m", message, "--"]).args(files);
    run(c)?;

    let mut h = git(root);
    h.args(["rev-parse", "--short", "HEAD"]);
    run(h)
}

/// Các dòng `git log --oneline` mới nhất (dùng cho test và trang xem).
pub fn log_oneline(root: &Path, n: usize) -> Result<Vec<String>> {
    let mut c = git(root);
    c.args(["log", "--format=%s", &format!("-{n}")]);
    Ok(run(c)?.lines().map(String::from).collect())
}

/// Repo đã có ít nhất 1 commit chưa.
pub fn has_commits(root: &Path) -> bool {
    let mut c = git(root);
    c.args(["rev-parse", "--verify", "-q", "HEAD"]);
    run(c).is_ok()
}

/// Số file chưa commit (`git status --porcelain`).
pub fn dirty(root: &Path) -> Result<Vec<String>> {
    let mut c = git(root);
    c.args(["status", "--porcelain", "-uall"]);
    Ok(run(c)?.lines().map(|l| l.get(3..).unwrap_or(l).to_string()).collect())
}

/// `git bundle create <file> --all`: 1 file chứa toàn bộ lịch sử, khôi phục bằng `git clone <file>`.
pub fn bundle(root: &Path, file: &Path) -> Result<()> {
    let mut c = git(root);
    c.args(["bundle", "create"]).arg(file).arg("--all");
    run(c).map(|_| ())
}

/// `git push <remote> --all`.
pub fn push(root: &Path, remote: &str) -> Result<()> {
    let mut c = git(root);
    c.args(["push", "-q", remote, "--all"]);
    run(c).map(|_| ())
}

/// File đã `git add` mà chưa commit (commit bị ngắt giữa chừng).
pub fn staged(root: &Path) -> Result<Vec<String>> {
    let mut c = git(root);
    c.args(["-c", "core.quotepath=false", "diff", "--cached", "--name-only"]);
    Ok(run(c)?.lines().map(String::from).collect())
}
