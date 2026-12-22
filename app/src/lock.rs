//! Khoá đơn phiên `office/.vo/server.lock` (G11 1.1): mỗi `office/` chỉ 1 `vo serve`.
//!
//! Khoá do hệ điều hành giữ theo file đang mở, nên tiến trình chết đột ngột thì khoá tự nhả:
//! - Windows: mở file với chế độ chia sẻ chỉ-đọc (bản khác không mở để ghi được, nhưng vẫn đọc được PID/cổng).
//! - Nơi khác: `File::try_lock` (khoá advisory).
//!
//! Nội dung file: `pid`, `port`, `started_at` (dạng TOML), chỉ để báo cho người xem; khoá thật là file đang mở.

use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Thông tin bản `vo serve` đang giữ khoá.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Holder {
    pub pid: u32,
    pub port: u16,
    pub started_at: String,
}

/// Khoá đang giữ. Thả (drop) = nhả khoá.
#[derive(Debug)]
pub struct ServerLock {
    _file: File,
}

pub fn path(root: &Path) -> PathBuf {
    root.join(".vo").join("server.lock")
}

/// Đọc PID/cổng ghi trong file khoá (có thể là của lần chạy cũ: chỉ đúng khi khoá đang bị giữ).
pub fn read_holder(root: &Path) -> Option<Holder> {
    toml::from_str(&fs::read_to_string(path(root)).ok()?).ok()
}

/// Mở file khoá và giữ khoá. `Ok(None)` = bản khác đang giữ.
fn open_locked(p: &Path) -> io::Result<Option<File>> {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const ERROR_SHARING_VIOLATION: i32 = 32;
        match OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(FILE_SHARE_READ).open(p) {
            Ok(f) => Ok(Some(f)),
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Ok(None),
            Err(e) => Err(e),
        }
    }
    #[cfg(not(windows))]
    {
        let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(p)?;
        match f.try_lock() {
            Ok(()) => Ok(Some(f)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) => Err(e),
        }
    }
}

/// Giữ khoá cho `vo serve` ở `port`. `Err(Some(h))` / `Err(None)` = bản khác đang chạy (đọc được / không đọc được PID).
pub fn acquire(root: &Path, port: u16, started_at: &str) -> io::Result<Result<ServerLock, Option<Holder>>> {
    let p = path(root);
    let Some(mut f) = open_locked(&p)? else { return Ok(Err(read_holder(root))) };
    let h = Holder { pid: std::process::id(), port, started_at: started_at.to_string() };
    f.set_len(0)?;
    f.write_all(toml::to_string(&h).unwrap_or_default().as_bytes())?;
    f.sync_all()?;
    Ok(Ok(ServerLock { _file: f }))
}

/// Có bản `vo serve` nào đang giữ khoá không (thử mở rồi nhả ngay). `Some(h)` = đang chạy.
pub fn held(root: &Path) -> Option<Option<Holder>> {
    let p = path(root);
    if !p.exists() {
        return None;
    }
    match open_locked(&p) {
        Ok(Some(_)) => None,
        Ok(None) => Some(read_holder(root)),
        Err(_) => None,
    }
}

/// Lời báo khi `vo serve` thứ 2 mở cùng `office/`.
pub fn busy_message(root: &Path, h: &Option<Holder>) -> String {
    match h {
        Some(h) => format!(
            "office/ này đang được 1 `vo serve` khác dùng (PID {}, cổng {}, mở lúc {}). Mở http://127.0.0.1:{} để dùng bản đó, hoặc tắt nó (Ctrl+C, hay `taskkill /PID {}`) rồi chạy lại",
            h.pid, h.port, h.started_at, h.port, h.pid
        ),
        None => format!("office/ này đang được 1 `vo serve` khác dùng (khoá {}). Tắt bản đó rồi chạy lại", path(root).display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_lock_is_refused_until_released() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(held(d.path()), None, "chưa có file khoá");
        let first = acquire(d.path(), 7878, "2026-12-22 10:00").unwrap().expect("bản 1 giữ khoá");
        let h = Holder { pid: std::process::id(), port: 7878, started_at: "2026-12-22 10:00".into() };
        assert_eq!(acquire(d.path(), 7879, "2026-12-22 10:01").unwrap().unwrap_err(), Some(h.clone()), "bản 2 bị từ chối, đọc được PID và cổng");
        assert_eq!(held(d.path()), Some(Some(h.clone())));
        assert!(busy_message(d.path(), &Some(h)).contains("cổng 7878"));
        drop(first);
        assert_eq!(held(d.path()), None, "nhả khoá thì không còn ai giữ");
        let again = acquire(d.path(), 7879, "2026-12-22 10:02").unwrap().expect("chiếm lại được");
        assert_eq!(read_holder(d.path()).unwrap().port, 7879);
        drop(again);
    }
}
