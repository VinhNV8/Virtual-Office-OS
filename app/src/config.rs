//! Đọc `office/vo.toml`.

use serde::Deserialize;
use std::collections::BTreeMap;

/// Thứ tự hiện vai trò trên web và trong họp đứng, theo chuỗi làm việc. Vai trò không có ở đây xếp cuối, theo tên.
pub const ROLE_ORDER: [&str; 11] = ["pm", "product", "cto", "tester", "coder", "writer", "researcher", "designer", "producer", "analyst", "reviewer"];

/// Thứ tự mặc định của phòng ban (G16: trước đây cứng trong `web/pages.rs`).
pub const DEPT_ORDER: [&str; 7] = ["software", "engineering", "facebook", "youtube", "marketing", "sales", "finance"];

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
    /// Tự đề xuất, tự chủ (B2.5): `[autonomy]`. Thiếu = tắt, app như trước B2.5.
    #[serde(default)]
    pub autonomy: AutonomyCfg,
    /// Bộ não Codex (G12.2): `[codex]`. Thiếu = mặc định, chỉ dùng khi có vai trò `brain = "codex"`.
    #[serde(default)]
    pub codex: CodexCfg,
    /// Bộ não Antigravity (G12.3): `[antigravity]`. Thiếu = mặc định, chỉ dùng khi có vai trò `brain = "antigravity"`.
    #[serde(default)]
    pub antigravity: AntigravityCfg,
    /// Repo code thật (B6): `[repos.<tên>]`. Task ghi `repo: <tên>` thì coder làm trong 1 git worktree riêng của repo đó.
    #[serde(default)]
    pub repos: BTreeMap<String, RepoCfg>,
    /// Luật máy trước Reviewer (G15 bước B, DEC-0053): `[checks]`. Thiếu = bật (luật ở `agents/kiem-tra.toml`).
    #[serde(default)]
    pub checks: ChecksCfg,
    /// Giao việc bằng trò chuyện (G17): `[intake]`. Thiếu = bật, mặc định như dưới.
    #[serde(default)]
    pub intake: IntakeCfg,
}

/// `[checks]` (G15 bước B). `enabled = false` = không chạy luật máy, task sang Reviewer như trước.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct ChecksCfg {
    pub enabled: bool,
}

impl Default for ChecksCfg {
    fn default() -> Self {
        ChecksCfg { enabled: true }
    }
}

/// 1 repo code thật (B6, G11 mục 3.5). Mỗi task `repo: <tên>` có 1 `git worktree` riêng ở `office/.vo/worktrees/<mã task>`,
/// trên nhánh `vo/<mã task>` tách từ `base`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct RepoCfg {
    /// Thư mục repo (đã `git init`), tính từ office/ hoặc tuyệt đối
    pub path: String,
    /// Nhánh gốc: worktree tách từ đây, PR draft nhắm vào đây
    pub base: String,
    /// Lệnh test chạy trong worktree sau khi coder chuyển task sang review (qua `cmd /C` trên Windows, `sh -c` nơi khác).
    /// Đỏ (mã thoát khác 0) thì trả lại coder ngay, không tốn lượt Reviewer. Rỗng = không chạy test
    pub test: String,
    pub test_timeout_minutes: u32,
    /// Công cụ thêm cho người làm task của repo này, vd `["Bash(cargo build:*)", "Bash(cargo test:*)"]`
    pub allowed_tools: Vec<String>,
    /// Remote để đẩy nhánh khi CEO bấm Tạo PR draft
    pub remote: String,
    /// CEO bấm Duyệt code thì làm gì: `merge` (merge vào `base` ngay trên máy), `pr` (đẩy nhánh + PR draft trên GitHub),
    /// `branch` (chỉ giữ nhánh, CEO tự merge). Rỗng = tự chọn: có `remote` và `gh` thì `pr`, không thì `merge`
    pub approve: String,
}

impl Default for RepoCfg {
    fn default() -> Self {
        RepoCfg { path: String::new(), base: "main".into(), test: String::new(), test_timeout_minutes: 15, allowed_tools: vec![], remote: "origin".into(), approve: String::new() }
    }
}

/// `agy -p` (G12.3, DEC-0042).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct AntigravityCfg {
    /// Biến môi trường VO_AGY_BIN ghi đè
    pub bin: String,
    pub timeout_minutes: u32,
    /// `--mode`: `accept-edits` (sửa file không hỏi, lệnh cần duyệt bị bỏ qua) hoặc `plan`. Không dùng `auto`
    pub mode: String,
}

impl Default for AntigravityCfg {
    fn default() -> Self {
        AntigravityCfg { bin: "agy".into(), timeout_minutes: 20, mode: "accept-edits".into() }
    }
}

/// `codex exec` (G12.2, DEC-0038).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct CodexCfg {
    /// Biến môi trường VO_CODEX_BIN ghi đè
    pub bin: String,
    pub timeout_minutes: u32,
    /// `--sandbox`: `workspace-write` (ghi được trong office/) hoặc `read-only`
    pub sandbox: String,
    /// G12.5: gắn phòng dự án (MCP `vo mcp` qua `-c mcp_servers.vo.*`). Mặc định tắt: bật sau khi đã thử với codex thật
    pub room: bool,
}

impl Default for CodexCfg {
    fn default() -> Self {
        CodexCfg { bin: "codex".into(), timeout_minutes: 20, sandbox: "workspace-write".into(), room: false }
    }
}

/// Tự đề xuất và tự chủ bậc 1–2 (spec doi-nhan-su-ai-3-mang.md mục 13).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct AutonomyCfg {
    /// `false` = không nạp `agents/de-xuat.md`, không lấy đề xuất, không giao ban.
    pub enabled: bool,
    /// Đề xuất tối đa mỗi task thường.
    pub per_task: usize,
    /// Đề xuất tối đa của task giao ban.
    pub per_meeting: usize,
    /// Số đề xuất `new` tối đa trong hộp; đầy thì bỏ đề xuất mới.
    pub max_open: usize,
    /// Bậc 2: trần token mỗi đề xuất tự duyệt.
    pub auto_max_tokens: u64,
    /// Bậc 2: số lần tự duyệt mỗi tuần ISO. 0 = tắt bậc 2.
    pub auto_per_week: usize,
    /// Ngày giao ban (`Mon`…`Sun`).
    pub meeting_on: String,
    /// Giờ giao ban `HH:MM`. Rỗng = tắt giao ban.
    pub meeting_at: String,
    /// Ngân sách token của task giao ban.
    pub meeting_tokens: u64,
}

impl Default for AutonomyCfg {
    fn default() -> Self {
        AutonomyCfg {
            enabled: false,
            per_task: 2,
            per_meeting: 3,
            max_open: 10,
            auto_max_tokens: 300_000,
            auto_per_week: 0,
            meeting_on: "Mon".into(),
            meeting_at: "08:00".into(),
            meeting_tokens: 300_000,
        }
    }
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
    /// G11 1.7: commit cả log thô của lần chạy (`RUN-*.log`, `.stderr`, `.profile.md`, `.reverted/`). Mặc định không: chỉ giữ trên đĩa
    pub include_raw_logs: bool,
}

impl Default for BackupCfg {
    fn default() -> Self {
        BackupCfg { dir: "../backups".into(), keep: 14, remote: String::new(), include_raw_logs: false }
    }
}

/// Người ký commit khi CEO thao tác trên web (chỉ dùng khi repo `office/` chưa đặt `user.name`/`user.email`).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct GitCfg {
    pub name: String,
    pub email: String,
    /// G11 1.2: đường dẫn `git` (vd `C:\Program Files\Git\cmd\git.exe`). Rỗng = tự tìm: PATH rồi nơi cài Git chuẩn trên Windows
    pub bin: String,
}

impl Default for GitCfg {
    fn default() -> Self {
        GitCfg { name: "CEO".into(), email: "ceo@virtual-office.local".into(), bin: String::new() }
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
    /// G11 1.5: số lần tự chạy lại khi lỗi tạm thời (mạng/API). 0 = không tự chạy lại
    #[serde(default = "default_transient_retries")]
    pub transient_retries: u32,
    /// Phút chờ trước lần chạy lại thứ 1, 2, 3… (thiếu thì dùng phần tử cuối)
    #[serde(default = "default_transient_backoff")]
    pub transient_backoff_minutes: Vec<u64>,
}

fn default_transient_retries() -> u32 {
    3
}
fn default_transient_backoff() -> Vec<u64> {
    vec![1, 5, 15]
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
    /// G12: CLI chạy vai trò này (`claude`, `codex`). Thiếu = claude. Với codex, `model` là tên Claude (haiku, sonnet, opus, claude-*) thì dùng model mặc định của codex
    #[serde(default)]
    pub brain: crate::brain::Brain,
    /// G12.4: bộ não dự phòng khi `brain` bị giới hạn gói (Dispatcher tự chuyển; model của `brain` không dùng cho bộ não này).
    /// Thiếu = không có, vai trò chờ hết giới hạn
    #[serde(default)]
    pub fallback: Option<crate::brain::Brain>,
    /// G16: tên hiển thị trên web. Rỗng = bảng mặc định trong `web/fmt.rs`
    #[serde(default)]
    pub label: String,
    /// G16: màu `#RRGGBB` trên web. Rỗng = bảng mặc định
    #[serde(default)]
    pub color: String,
    /// G16: thứ tự hiện, số nhỏ đứng trước. Thiếu = theo [`ROLE_ORDER`]
    #[serde(default)]
    pub order: Option<i64>,
    /// G16: 1 câu "làm việc gì", nạp cho PM ở mục Đội hiện có
    #[serde(default)]
    pub description: String,
}

/// Phòng ban: chỉ là bối cảnh (kiến thức, giọng văn, KPI). Quyền và công cụ thuộc về vai trò.
#[derive(Debug, Clone, Deserialize)]
pub struct DeptCfg {
    pub enabled: bool,
    /// Ngân sách tuần cho mọi lần chạy làm cho phòng này. 0 = không giới hạn (chỉ để thống kê).
    #[serde(default)]
    pub weekly_tokens: u64,
    /// G16: như [`AgentCfg::label`], [`AgentCfg::color`], [`AgentCfg::order`] (thiếu = theo [`DEPT_ORDER`]), [`AgentCfg::description`]
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub order: Option<i64>,
    #[serde(default)]
    pub description: String,
}

/// Thứ tự mặc định: vị trí trong `list` (bắt đầu 10, cách 10), không có thì 1000.
fn default_rank(list: &[&str], name: &str) -> i64 {
    list.iter().position(|r| *r == name).map(|i| (i as i64 + 1) * 10).unwrap_or(1000)
}

/// Thứ tự mặc định của 1 vai trò (G16: ô `order` để trống thì dùng số này).
pub fn default_role_order(name: &str) -> i64 {
    default_rank(&ROLE_ORDER, name)
}

/// Thứ tự mặc định của 1 phòng ban.
pub fn default_dept_order(name: &str) -> i64 {
    default_rank(&DEPT_ORDER, name)
}

impl Config {
    /// Khoá sắp xếp của vai trò: `order` trong vo.toml, không có thì [`default_role_order`], rồi tới tên.
    pub fn role_rank(&self, name: &str) -> (i64, String) {
        (self.agents.get(name).and_then(|a| a.order).unwrap_or_else(|| default_role_order(name)), name.to_string())
    }

    /// Khoá sắp xếp của phòng ban.
    pub fn dept_rank(&self, name: &str) -> (i64, String) {
        (self.depts.get(name).and_then(|d| d.order).unwrap_or_else(|| default_dept_order(name)), name.to_string())
    }

    /// Tên vai trò theo thứ tự hiện.
    pub fn roles_sorted(&self) -> Vec<String> {
        let mut v: Vec<String> = self.agents.keys().cloned().collect();
        v.sort_by_key(|a| self.role_rank(a));
        v
    }

    /// Tên phòng ban theo thứ tự hiện.
    pub fn depts_sorted(&self) -> Vec<String> {
        let mut v: Vec<String> = self.depts.keys().cloned().collect();
        v.sort_by_key(|d| self.dept_rank(d));
        v
    }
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

/// `[intake]` (G17): CEO trò chuyện với PM để giao việc. Mỗi lượt PM trả lời là 1 lần chạy chỉ đọc (`/intake`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct IntakeCfg {
    /// `false` = nút Giao việc mở form cũ (`/inbox/new`) như trước G17.
    pub enabled: bool,
    /// Model của lượt trò chuyện. Rỗng = model của `[agents.pm]`.
    pub model: String,
    /// Lượt trả lời của PM mỗi hội thoại.
    pub max_turns: u32,
    /// Ký tự tối đa mỗi tin của CEO.
    pub max_text: u32,
    /// Độ dài hội thoại tối đa đưa vào prompt (ký tự).
    pub history_chars: u32,
    /// Thời gian tối đa 1 lượt trả lời (giây).
    pub timeout_secs: u64,
    /// Số lượt trò chuyện chạy cùng lúc trên cả hệ thống (không tính vào `workers`).
    pub parallel: u32,
    /// Đợt 2: chữ của PM hiện dần khi đang trả lời (Claude, `--include-partial-messages`).
    pub typing: bool,
}

impl Default for IntakeCfg {
    fn default() -> Self {
        IntakeCfg { enabled: true, model: String::new(), max_turns: 8, max_text: 4000, history_chars: 12000, timeout_secs: 180, parallel: 2, typing: true }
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
        assert_eq!(c.agents["reviewer"].write, ["<task>"], "Reviewer chỉ ghi file task");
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
        assert!(!c.autonomy.enabled, "thiếu [autonomy] = tắt");
        let a = super::Config::parse(&format!("{text}\n[autonomy]\nenabled = true\nauto_per_week = 2\n")).unwrap().autonomy;
        assert!(a.enabled);
        assert_eq!((a.auto_per_week, a.per_task, a.meeting_at.as_str()), (2, 2, "08:00"));
        assert_eq!((c.dispatcher.transient_retries, c.dispatcher.transient_backoff_minutes.clone()), (3, vec![1, 5, 15]), "G11 1.5: mặc định");
    }
}
