//! Virtual Office OS: lõi đọc, kiểm tra và index dữ liệu công ty trong `office/`.

pub mod antigravity_output;
pub mod backup;
pub mod brain;
pub mod chat;
pub mod checks;
pub mod claude_output;
pub mod codex_output;
pub mod config;
pub mod dispatcher;
pub mod doctor;
pub mod edit;
pub mod frontmatter;
pub mod git;
pub mod guard;
pub mod index;
pub mod live;
pub mod lessons;
pub mod lock;
pub mod mcp;
pub mod metrics;
pub mod model;
pub mod office_view;
pub mod ops;
pub mod proposal;
pub mod report;
pub mod repo;
pub mod room;
pub mod rules;
pub mod runner;
pub mod settings;
pub mod standup;
pub mod store;
pub mod watch;
pub mod wrapup;
pub mod web;

use std::path::{Path, PathBuf};

/// Tìm thư mục `office/`: tham số → biến `VO_OFFICE` → thư mục hiện tại, `./office`, `../office`
/// (thư mục nào có `vo.toml`).
pub fn find_office(arg: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = arg {
        return Some(p.to_path_buf());
    }
    if let Some(p) = std::env::var_os("VO_OFFICE") {
        return Some(PathBuf::from(p));
    }
    let cwd = std::env::current_dir().ok()?;
    [cwd.clone(), cwd.join("office"), cwd.join("..").join("office")]
        .into_iter()
        .find(|p| p.join("vo.toml").is_file())
}
