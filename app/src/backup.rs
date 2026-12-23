//! Sao lưu (G7.6). `office/` là git repo, nên sao lưu = 1 file `git bundle` chứa toàn bộ lịch sử.
//!
//! - File: `<[backup] dir>/office-YYYYMMDD-HHMM.bundle` (mặc định `../backups`, nằm ngoài office/). Giữ `keep` bản mới nhất.
//! - Khôi phục: `git clone office-….bundle office`.
//! - Tuỳ chọn: `[backup] remote = "origin"` thì đẩy thêm lên remote riêng tư (`git push --all`).
//!
//! Chỉ sao lưu những gì **đã commit**. File chưa commit được báo ra để CEO biết.

use crate::config::Config;
use crate::git;
use anyhow::{Context, Result, bail};
use chrono::NaiveDateTime;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct Done {
    pub file: PathBuf,
    pub removed: usize,
    pub uncommitted: usize,
    /// Kết quả đẩy remote: `None` = không cấu hình remote.
    pub pushed: Option<Result<(), String>>,
}

impl Done {
    pub fn message(&self) -> String {
        let mut s = format!("Đã sao lưu: {}", self.file.display());
        if self.removed > 0 {
            s.push_str(&format!(" (xoá {} bản cũ)", self.removed));
        }
        if self.uncommitted > 0 {
            s.push_str(&format!(". Lưu ý: {} file chưa commit nên không có trong bản sao lưu", self.uncommitted));
        }
        match &self.pushed {
            Some(Ok(())) => s.push_str(". Đã đẩy lên remote"),
            Some(Err(e)) => s.push_str(&format!(". Đẩy remote lỗi: {e}")),
            None => {}
        }
        s
    }
}

pub fn dir(root: &Path, cfg: &Config) -> PathBuf {
    let d = Path::new(&cfg.backup.dir);
    if d.is_absolute() { d.to_path_buf() } else { root.join(d) }
}

pub fn run(root: &Path, cfg: &Config, now: NaiveDateTime) -> Result<Done> {
    if !git::is_repo(root) {
        bail!("office/ chưa là git repo (chạy `git init` trong office/)");
    }
    if !git::has_commits(root) {
        bail!("office/ chưa có commit nào. Tạo commit đầu tiên rồi sao lưu");
    }
    let d = dir(root, cfg);
    std::fs::create_dir_all(&d).with_context(|| format!("không tạo được {}", d.display()))?;
    // Đường dẫn gọn (không `..`); bỏ tiền tố `\\?\` của Windows vì git không hiểu
    let d = d.canonicalize().map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\").to_string())).unwrap_or(d);
    let base = format!("office-{}", now.format("%Y%m%d-%H%M"));
    let mut file = d.join(format!("{base}.bundle"));
    let mut n = 2;
    while file.exists() {
        file = d.join(format!("{base}-{n}.bundle"));
        n += 1;
    }
    git::bundle(root, &file).context("git bundle lỗi")?;

    // Giữ `keep` bản mới nhất (tên có ngày giờ nên sắp theo tên là theo thời gian)
    let mut all: Vec<PathBuf> = std::fs::read_dir(&d)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("office-") && n.ends_with(".bundle")))
        .collect();
    all.sort();
    let keep = cfg.backup.keep.max(1);
    let mut removed = 0;
    while all.len() > keep {
        if std::fs::remove_file(all.remove(0)).is_ok() {
            removed += 1;
        }
    }
    let uncommitted = git::dirty(root).map(|v| v.len()).unwrap_or(0);
    let pushed = (!cfg.backup.remote.trim().is_empty()).then(|| git::push(root, cfg.backup.remote.trim()).map_err(|e| format!("{e:#}")));
    Ok(Done { file, removed, uncommitted, pushed })
}

/// Hôm nay đã có bản sao lưu chưa.
pub fn done_today(root: &Path, cfg: &Config, now: NaiveDateTime) -> bool {
    let prefix = format!("office-{}", now.format("%Y%m%d"));
    std::fs::read_dir(dir(root, cfg))
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(&prefix)))
}

// ---------- G11 1.7: log thô của lần chạy không vào git ----------

/// Mẫu `.gitignore` cho log thô. `RUN-*.json`, `.room.jsonl`, `.mcp.json` vẫn commit.
pub const RAW_LOG_IGNORE: &[&str] = &["runs/**/RUN-*.log", "runs/**/RUN-*.stderr", "runs/**/RUN-*.profile.md", "runs/**/RUN-*.reverted/"];

/// `rel` (tương đối từ office/) là log thô của lần chạy: `runs/…/RUN-*.log|.stderr|.profile.md`, hoặc nằm trong `runs/…/RUN-*.reverted/`.
pub fn is_raw_log(rel: &str) -> bool {
    let rel = rel.replace('\\', "/");
    let mut parts = rel.split('/');
    if parts.next() != Some("runs") {
        return false;
    }
    let parts: Vec<&str> = parts.collect();
    let Some((name, dirs)) = parts.split_last() else { return false };
    let run = |s: &str| s.starts_with("RUN-");
    dirs.iter().any(|d| run(d) && d.ends_with(".reverted")) || (run(name) && [".log", ".stderr", ".profile.md"].iter().any(|e| name.ends_with(e)))
}

/// `[backup] include_raw_logs` trong `office/vo.toml` (chỉ đọc mục `[backup]`; thiếu/lỗi = `false`).
pub fn include_raw_logs(root: &Path) -> bool {
    #[derive(serde::Deserialize, Default)]
    struct Part {
        #[serde(default)]
        backup: crate::config::BackupCfg,
    }
    std::fs::read_to_string(root.join("vo.toml")).ok().and_then(|t| toml::from_str::<Part>(&t).ok()).unwrap_or_default().backup.include_raw_logs
}

/// Bỏ log thô khỏi danh sách file cần commit (trừ khi `include_raw_logs = true`).
pub fn drop_raw_logs(root: &Path, files: &mut Vec<String>) {
    if !include_raw_logs(root) {
        files.retain(|f| !is_raw_log(f));
    }
}

/// Mẫu nào trong `RAW_LOG_IGNORE` còn thiếu ở `office/.gitignore`.
pub fn missing_ignores(root: &Path) -> Vec<&'static str> {
    let text = std::fs::read_to_string(root.join(".gitignore")).unwrap_or_default();
    RAW_LOG_IGNORE.iter().copied().filter(|p| !text.lines().any(|l| l.trim() == *p)).collect()
}

/// Thêm mẫu log thô còn thiếu vào `office/.gitignore` (khi `include_raw_logs = false`). Trả `true` nếu đã sửa file.
/// File cũ đã commit vẫn giữ trong git (không viết lại lịch sử); chỉ file mới không vào git nữa.
pub fn ignore_raw_logs(root: &Path) -> Result<bool> {
    let miss = missing_ignores(root);
    if include_raw_logs(root) || miss.is_empty() {
        return Ok(false);
    }
    let p = root.join(".gitignore");
    let mut text = std::fs::read_to_string(&p).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("# G11 1.7: log thô của lần chạy giữ trên đĩa, không commit ([backup] include_raw_logs = false)\n");
    for m in miss {
        text.push_str(m);
        text.push('\n');
    }
    crate::store::write_atomic(&p, text.as_bytes())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_logs() {
        for f in ["runs/2026-12/RUN-20261221-1.log", "runs/2026-12/RUN-1.stderr", "runs/2026-12/RUN-1.profile.md", "runs/2026-12/RUN-1.reverted/company/a.md", r"runs\2026-12\RUN-1.log"] {
            assert!(is_raw_log(f), "{f}");
        }
        for f in ["runs/2026-12/RUN-1.json", "runs/2026-12/RUN-1.room.jsonl", "runs/2026-12/RUN-1.mcp.json", "projects/P-1/a.log", "runs/2026-12/ghi-chu.log"] {
            assert!(!is_raw_log(f), "{f}");
        }
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(".gitignore"), ".vo/").unwrap();
        let mut files = vec!["runs/2026-12/RUN-1.log".to_string(), "runs/2026-12/RUN-1.json".into()];
        drop_raw_logs(d.path(), &mut files);
        assert_eq!(files, ["runs/2026-12/RUN-1.json"], "thiếu vo.toml/[backup] = không commit log thô");
        assert!(ignore_raw_logs(d.path()).unwrap());
        assert!(!ignore_raw_logs(d.path()).unwrap(), "đã có thì không thêm lại");
        let g = std::fs::read_to_string(d.path().join(".gitignore")).unwrap();
        assert!(g.starts_with(".vo/\n# G11 1.7") && g.ends_with("runs/**/RUN-*.reverted/\n"), "{g}");
        assert!(missing_ignores(d.path()).is_empty());

        std::fs::write(d.path().join("vo.toml"), "[backup]\ninclude_raw_logs = true\n").unwrap();
        let mut files = vec!["runs/2026-12/RUN-1.log".to_string()];
        drop_raw_logs(d.path(), &mut files);
        assert_eq!(files.len(), 1, "include_raw_logs = true: commit như cũ");
    }
}
