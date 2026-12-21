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
