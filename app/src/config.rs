//! Đọc `office/vo.toml`.

use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub office: OfficeCfg,
    pub claude: ClaudeCfg,
    pub budget: BudgetCfg,
    pub dispatcher: DispatcherCfg,
    pub reports: ReportsCfg,
    /// Vai trò (kỹ năng): `[agents.<role>]`, prompt ở `agents/roles/<role>.md`.
    #[serde(default)]
    pub agents: BTreeMap<String, AgentCfg>,
    /// Phòng ban (bối cảnh): `[depts.<dept>]`, prompt ở `agents/depts/<dept>.md`.
    #[serde(default)]
    pub depts: BTreeMap<String, DeptCfg>,
    #[serde(default)]
    pub git: GitCfg,
    #[serde(default)]
    pub backup: BackupCfg,
}

/// Sao lưu (G7.6): `git bundle` toàn bộ lịch sử `office/` ra thư mục ngoài, tuỳ chọn đẩy lên remote riêng tư.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct BackupCfg {
    /// Thư mục chứa file `.bundle`, tính từ office/ (mặc định `../backups`, nằm ngoài office/).
    pub dir: String,
    /// Giữ bao nhiêu bản mới nhất.
    pub keep: usize,
    /// Tên remote git (ví dụ `origin`). Rỗng = không đẩy.
    pub remote: String,
}

impl Default for BackupCfg {
    fn default() -> Self {
        BackupCfg { dir: "../backups".into(), keep: 14, remote: String::new() }
    }
}

/// Người ký commit khi CEO thao tác trên web (chỉ dùng khi repo `office/` chưa đặt `user.name`/`user.email`).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct GitCfg {
    pub name: String,
    pub email: String,
}

impl Default for GitCfg {
    fn default() -> Self {
        GitCfg { name: "CEO".into(), email: "ceo@virtual-office.local".into() }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct OfficeCfg {
    pub name: String,
    pub timezone: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClaudeCfg {
    pub bin: String,
    pub max_turns: u32,
    pub timeout_minutes: u32,
    pub tools: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BudgetCfg {
    pub daily_tokens: u64,
    /// Tính cả token đọc từ cache vào ngân sách? Mặc định không (đọc cache rẻ, chiếm ~90% số token).
    #[serde(default)]
    pub count_cache_reads: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DispatcherCfg {
    pub workers: u32,
    pub poll_seconds: u64,
    pub max_attempts: u32,
    pub rate_limit_pause_minutes: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReportsCfg {
    pub daily_at: String,
    pub weekly_on: String,
    pub ai_comment: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AgentCfg {
    pub enabled: bool,
    pub weekly_tokens: u64,
    pub allowed_tools: Vec<String>,
    pub write: Vec<String>,
    /// Model cho vai trò này (`haiku`, `sonnet`, `opus` hoặc mã đầy đủ). Rỗng = mặc định của claude.
    #[serde(default)]
    pub model: String,
}

/// Phòng ban: chỉ là bối cảnh (kiến thức, giọng văn, KPI). Quyền và công cụ thuộc về vai trò.
#[derive(Debug, Clone, Deserialize)]
pub struct DeptCfg {
    pub enabled: bool,
    /// Ngân sách tuần cho mọi lần chạy làm cho phòng này. 0 = không giới hạn (chỉ để thống kê).
    #[serde(default)]
    pub weekly_tokens: u64,
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn real_vo_toml() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample/vo.toml")).unwrap();
        let c = super::Config::parse(&text).unwrap();
        assert_eq!(c.budget.daily_tokens, 2_000_000);
        assert_eq!(c.dispatcher.max_attempts, 2);
        assert!(c.agents.contains_key("marketing"));
        assert!(c.agents["reviewer"].write.iter().any(|w| w == "memory/lessons.md"));
    }
}
