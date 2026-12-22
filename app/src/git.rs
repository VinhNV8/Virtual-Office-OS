//! Commit thay đổi của CEO vào git của `office/` (mỗi thao tác 1 commit `ceo: ...`).

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Nơi cài Git chuẩn trên Windows, thử sau `PATH` (G11 1.2).
fn standard_paths() -> Vec<PathBuf> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let mut v = vec![PathBuf::from(r"C:\Program Files\Git\cmd\git.exe"), PathBuf::from(r"C:\Program Files (x86)\Git\cmd\git.exe")];
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        v.push(PathBuf::from(l).join("Programs").join("Git").join("cmd").join("git.exe"));
    }
    v
}

/// Tìm `git` (G11 1.2): `configured` (`[git] bin` trong vo.toml) khác rỗng thì chỉ dùng nó;
/// rỗng thì thử `PATH`, rồi các nơi cài Git chuẩn trên Windows. `None` = không tìm thấy.
pub fn find_bin(configured: &str) -> Option<PathBuf> {
    let c = configured.trim();
    if !c.is_empty() {
        return crate::runner::find_bin(c);
    }
    crate::runner::find_bin("git").or_else(|| standard_paths().into_iter().find(|p| p.is_file()))
}

/// `[git] bin` trong `office/vo.toml` (chỉ đọc mục `[git]`: vo.toml lỗi chỗ khác vẫn dùng được).
pub fn configured(root: &Path) -> String {
    #[derive(serde::Deserialize, Default)]
    struct Part {
        #[serde(default)]
        git: crate::config::GitCfg,
    }
    std::fs::read_to_string(root.join("vo.toml")).ok().and_then(|t| toml::from_str::<Part>(&t).ok()).unwrap_or_default().git.bin
}

/// Lệnh `git -C <root>`, dùng `git` tìm được bằng `find_bin`. Không tìm thấy thì để `git` trần (lỗi báo khi chạy).
pub fn command(root: &Path) -> Command {
    let mut c = Command::new(find_bin(&configured(root)).unwrap_or_else(|| PathBuf::from("git")));
    c.arg("-C").arg(root);
    c
}

fn git(root: &Path) -> Command {
    command(root)
}

fn run(mut c: Command) -> Result<String> {
    let out = c.output().context(
        "không chạy được `git`: chưa cài Git, hoặc không thấy trong PATH lẫn C:\\Program Files\\Git. Cài Git, hoặc đặt `[git] bin = \"…\\git.exe\"` trong vo.toml",
    )?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    // Chỉ cắt cuối: `status --porcelain` có cột đầu là dấu cách (" M file")
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

/// `office/` có phải git repo không.
pub fn is_repo(root: &Path) -> bool {
    root.join(".git").exists()
}

/// Commit đúng các file `files` (đường dẫn tương đối từ office/). Trả mã commit ngắn.
/// Repo chưa đặt `user.name`/`user.email` thì dùng `name`/`email` (mặc định "CEO" trong vo.toml `[git]`).
pub fn commit(root: &Path, files: &[String], message: &str, name: &str, email: &str) -> Result<String> {
    let files = not_ignored(root, files);
    if files.is_empty() {
        bail!("không có file nào để commit (các file đều bị .gitignore bỏ qua)");
    }
    let files = &files[..];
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

/// Bỏ các file bị `.gitignore` bỏ qua (G11 1.7): `git add` gặp 1 file như vậy là lỗi cả lệnh.
/// File git đang theo dõi thì `check-ignore` không báo, nên vẫn được commit.
fn not_ignored(root: &Path, files: &[String]) -> Vec<String> {
    if files.is_empty() {
        return vec![];
    }
    let mut c = git(root);
    c.args(["-c", "core.quotepath=false", "check-ignore", "--"]).args(files);
    // Mã 0 = có file bị bỏ qua; 1 = không file nào; khác = lỗi (giữ nguyên danh sách, để `git add` báo lỗi thật)
    let Ok(out) = c.output() else { return files.to_vec() };
    if out.status.code() != Some(0) {
        return files.to_vec();
    }
    let norm = |s: &str| s.replace('\\', "/");
    let ignored: std::collections::HashSet<String> = String::from_utf8_lossy(&out.stdout).lines().filter(|s| !s.is_empty()).map(norm).collect();
    files.iter().filter(|f| !ignored.contains(&norm(f))).cloned().collect()
}

/// Các dòng `git log --oneline` mới nhất (dùng cho test và trang xem).
pub fn log_oneline(root: &Path, n: usize) -> Result<Vec<String>> {
    let mut c = git(root);
    c.args(["log", "--format=%s", &format!("-{n}")]);
    Ok(run(c)?.lines().map(String::from).collect())
}

/// 1 commit đã đổi 1 file (G16: tab Lịch sử của trang Cài đặt).
#[derive(Debug, Clone)]
pub struct FileCommit {
    pub hash: String,
    pub date: String,
    pub author: String,
    pub subject: String,
}

/// `n` commit mới nhất đã đổi `path` (tương đối từ office/).
pub fn file_log(root: &Path, path: &str, n: usize) -> Result<Vec<FileCommit>> {
    let mut c = git(root);
    c.args(["log", &format!("-{n}"), "--format=%h%x09%ad%x09%an%x09%s", "--date=format:%Y-%m-%d %H:%M", "--", path]);
    Ok(run(c)?
        .lines()
        .filter_map(|l| {
            let mut p = l.splitn(4, '\t');
            Some(FileCommit { hash: p.next()?.into(), date: p.next()?.into(), author: p.next()?.into(), subject: p.next().unwrap_or("").into() })
        })
        .collect())
}

/// Mã commit an toàn để đưa vào lệnh git: 4–40 chữ số hex.
pub fn is_hash(h: &str) -> bool {
    (4..=40).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Nội dung `path` ở commit `hash`.
pub fn show_file(root: &Path, hash: &str, path: &str) -> Result<String> {
    if !is_hash(hash) {
        bail!("mã commit lạ: {hash}");
    }
    let mut c = git(root);
    c.args(["show", &format!("{hash}:{path}")]);
    Ok(run(c)? + "\n")
}

/// Khác biệt của `path` trong commit `hash` (chỉ phần diff).
pub fn show_diff(root: &Path, hash: &str, path: &str) -> Result<String> {
    if !is_hash(hash) {
        bail!("mã commit lạ: {hash}");
    }
    let mut c = git(root);
    c.args(["-c", "core.quotepath=false", "show", "--format=", "--no-color", hash, "--", path]);
    run(c)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_bin_config_and_fallback() {
        let d = tempfile::tempdir().unwrap();
        let fake = d.path().join("git-rieng.exe");
        std::fs::write(&fake, "").unwrap();
        assert_eq!(find_bin(&fake.to_string_lossy()), Some(fake.clone()), "[git] bin có thì dùng đúng nó");
        assert_eq!(find_bin(&d.path().join("khong-co.exe").to_string_lossy()), None, "[git] bin sai thì báo không thấy, không tự đoán");
        if standard_paths().iter().any(|p| p.is_file()) {
            assert!(find_bin("").is_some(), "Git cài ở nơi chuẩn thì tìm được dù không có trong PATH");
        }
        // Chỉ đọc mục [git]: vo.toml thiếu mục khác vẫn lấy được `bin`
        std::fs::write(d.path().join("vo.toml"), "[git]\nbin = 'D:/git/git.exe'\n[office]\nname = 1\n").unwrap();
        assert_eq!(configured(d.path()), "D:/git/git.exe");
        assert_eq!(configured(&d.path().join("khong-co")), "", "không có vo.toml = tự tìm");
    }
}
