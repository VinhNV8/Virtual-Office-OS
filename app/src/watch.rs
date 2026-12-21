//! Theo dõi thư mục `office/`: file đổi (sửa bằng VS Code, agent ghi...) thì dựng lại index.
//! Gộp các thay đổi liên tiếp trong 500 ms thành 1 lần.

use crate::web::AppState;
use anyhow::Result;
use notify_debouncer_mini::notify::RecursiveMode;
use notify_debouncer_mini::{DebounceEventResult, DebouncedEventBatch, Debouncer, new_debouncer};
use std::path::Path;
use std::time::Duration;

/// Bỏ qua thay đổi trong `.vo/` (chính index), `.git/` và file tạm của editor.
pub fn relevant(root: &Path, p: &Path) -> bool {
    let rel = p.strip_prefix(root).unwrap_or(p);
    let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
    if matches!(first.as_str(), ".vo" | ".git") {
        return false;
    }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    !(name.ends_with('~') || name.ends_with(".swp") || name.ends_with(".tmp") || name.contains(".tmp-"))
}

/// Bắt đầu theo dõi. Giữ giá trị trả về sống suốt thời gian chạy server.
pub fn start(state: AppState) -> Result<Debouncer<notify_debouncer_mini::notify::RecommendedWatcher>> {
    let root = state.0.root.clone();
    let st = state.clone();
    let mut d = new_debouncer(Duration::from_millis(500), move |res: DebounceEventResult| match res {
        Ok(DebouncedEventBatch::Rescan) => {
            if let Err(e) = st.refresh() {
                eprintln!("[watch] lỗi dựng lại index: {e:#}");
            }
        }
        Ok(DebouncedEventBatch::Events(events)) => {
            let changed: Vec<_> = events.iter().filter(|e| relevant(&st.0.root, &e.path)).collect();
            if let Some(first) = changed.first() {
                let rel = first.path.strip_prefix(&st.0.root).unwrap_or(&first.path).display().to_string();
                match st.refresh() {
                    Ok(_) => eprintln!("[watch] {} file đổi ({rel}...) → đã dựng lại index", changed.len()),
                    Err(e) => eprintln!("[watch] lỗi dựng lại index: {e:#}"),
                }
            }
        }
        Ok(_) => {}
        Err(e) => eprintln!("[watch] lỗi theo dõi file: {e}"),
    })?;
    d.watcher().watch(&root, RecursiveMode::Recursive)?;
    Ok(d)
}
