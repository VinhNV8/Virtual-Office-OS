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
    /// Phòng dự án (G9): `[room]`. Thiếu = tắt, app như trước G9.
    #[serde(default)]
    pub room: RoomCfg,
    #[serde(default)]
    pub git: GitCfg,
    #[serde(default)]
    pub backup: BackupCfg,
    #[serde(default)]
    pub office_view: OfficeViewCfg,
}

/// Văn phòng trực quan (G10): trang `/office` và ngưỡng phát hiện chỗ tắc. Agent không đọc mục này.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct OfficeViewCfg {
    /// `false` = ẩn trang `/office` và mục trên thanh bên, app như trước G10.
    pub enabled: bool,
    /// T4: task bị chặn / kế hoạch chờ CEO quá số giờ này.
    pub ceo_hours: i64,
    /// T5: số task chờ review cùng lúc.
    pub review_pile: usize,
    /// T5: task chờ review lâu nhất quá số giờ này.
    pub review_hours: i64,
    /// T6: lần chạy không có sự kiện mới trong số phút này.
    pub silent_minutes: i64,
    /// T10: việc sẵn sàng phải chờ chỗ chạy quá số phút này.
    pub slot_wait_minutes: i64,
}

impl Default for OfficeViewCfg {
    fn default() -> Self {
        OfficeViewCfg { enabled: true, ceo_hours: 8, review_pile: 3, review_hours: 4, silent_minutes: 5, slot_wait_minutes: 30 }
    }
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

/// Số việc chạy cùng lúc: số cố định, hoặc `"auto"` (tự điều chỉnh từ 1 tới `max_workers` theo giới hạn gói).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(try_from = "WorkersRaw")]
pub enum Workers {
    Fixed(u32),
    Auto,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WorkersRaw {
    N(i64),
    S(String),
}

impl TryFrom<WorkersRaw> for Workers {
    type Error = String;
    fn try_from(r: WorkersRaw) -> Result<Self, String> {
        match r {
            WorkersRaw::N(n) if (1..=64).contains(&n) => Ok(Workers::Fixed(n as u32)),
            WorkersRaw::S(s) if s.trim().eq_ignore_ascii_case("auto") => Ok(Workers::Auto),
            WorkersRaw::N(n) => Err(format!("workers = {n}: cần từ 1 tới 64, hoặc \"auto\"")),
            WorkersRaw::S(s) => Err(format!("workers = \"{s}\": cần 1 số (vd 2) hoặc \"auto\"")),
        }
    }
}

fn default_max_workers() -> u32 {
    4
}

#[derive(Debug, Clone, Deserialize)]
pub struct DispatcherCfg {
    pub workers: Workers,
    /// Trần khi `workers = "auto"`. Mặc định 4.
    #[serde(default = "default_max_workers")]
    pub max_workers: u32,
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

/// Phòng dự án (G9, spec mục 9): nhân viên nhắn nhau qua công cụ `room_read`, `room_post` (MCP server `vo mcp`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct RoomCfg {
    /// `false` = không gắn MCP server vào lần chạy, agent làm như trước G9.
    pub enabled: bool,
    /// Chủ đề mới mỗi task.
    pub threads_per_task: u32,
    /// Tin của agent mỗi chủ đề. Đủ thì chủ đề chuyển CEO chốt.
    pub messages_per_thread: u32,
    /// Tin mỗi lần chạy.
    pub messages_per_run: u32,
    /// Lượt trả lời của 1 người trong 1 chủ đề (Dispatcher, G9.3).
    pub replies_per_agent: u32,
    /// Task phát sinh PM tự duyệt mỗi chủ đề (G9.4).
    pub spawn_tasks_per_thread: u32,
    /// Giờ họp đứng tự động (G9.6). Rỗng = tắt.
    pub standup_at: String,
}

impl Default for RoomCfg {
    fn default() -> Self {
        RoomCfg {
            enabled: false,
            threads_per_task: 2,
            messages_per_thread: 6,
            messages_per_run: 3,
            replies_per_agent: 2,
            spawn_tasks_per_thread: 2,
            standup_at: "08:30".into(),
        }
    }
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
        assert_eq!(c.dispatcher.workers, super::Workers::Fixed(1));
        assert_eq!(c.dispatcher.max_workers, 4, "mặc định");
        let w = |v: &str| super::Config::parse(&text.replacen("workers = 1 ", &format!("workers = {v} "), 1)).map(|c| c.dispatcher.workers);
        assert_eq!(w("\"auto\""), Ok(super::Workers::Auto));
        assert_eq!(w("3"), Ok(super::Workers::Fixed(3)));
        assert!(w("0").unwrap_err().contains("từ 1 tới 64"));
        assert!(w("\"nhiều\"").unwrap_err().contains("\"auto\""));
        assert_eq!(c.office_view, super::OfficeViewCfg::default(), "thiếu [office_view] = mặc định, bật");
        let ov = super::Config::parse(&format!("{text}\n[office_view]\nenabled = false\nreview_hours = 2\n")).unwrap().office_view;
        assert!(!ov.enabled);
        assert_eq!((ov.review_hours, ov.review_pile), (2, 3), "thiếu khoá nào thì lấy mặc định khoá đó");
    }
}
