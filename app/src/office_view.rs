//! Văn phòng trực quan (G10, `specs/G10-van-phong-truc-quan.md`): gom trạng thái thật của công ty thành
//! phòng → bàn, và tìm chỗ tắc theo luật T1–T10. Hàm thuần: không đọc đĩa, không giữ trạng thái, 0 token.
//!
//! Lý do chờ lấy nguyên văn từ Dispatcher ([`crate::dispatcher::queue`], [`crate::runner::check`]);
//! module này chỉ **phân loại** lý do đó (chờ hệ thống bình thường, chờ người, hay tắc), không viết lại luật chạy.

use crate::config::OfficeViewCfg;
use crate::runner::RESERVED_LOG;
use chrono::NaiveDateTime;
use serde::Serialize;
use std::collections::HashMap;

// ---------- Đầu vào ----------

/// 1 task (từ index). `since` = giờ dòng Log cuối của task (thời gian ở trạng thái hiện tại).
#[derive(Debug, Clone, Default)]
pub struct TaskIn {
    pub id: String,
    pub title: String,
    pub owner: String,
    pub dept: String,
    pub status: String,
    pub priority: String,
    pub attempts: i64,
    pub depends_on: Vec<String>,
    pub blocked_reason: String,
    pub since: Option<NaiveDateTime>,
}

/// 1 yêu cầu (REQ).
#[derive(Debug, Clone, Default)]
pub struct ReqIn {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub since: Option<NaiveDateTime>,
}

/// 1 việc trong hàng đợi Dispatcher: `wait` = lý do chờ nguyên văn, `None` = sẵn sàng.
#[derive(Debug, Clone, Default)]
pub struct QueueIn {
    pub target: String,
    pub agent: String,
    pub title: String,
    pub priority: String,
    pub wait: Option<String>,
}

/// 1 lần chạy đang diễn ra.
#[derive(Debug, Clone)]
pub struct RunIn {
    pub run_id: String,
    pub target: String,
    pub agent: String,
    pub started: NaiveDateTime,
    pub timeout_minutes: i64,
    /// Công cụ gọi gần nhất trong stream, vd `Edit app/src/x.rs`
    pub last_tool: String,
    /// Giây (tính từ lúc bắt đầu) của sự kiện cuối cùng. `None` = chưa có sự kiện nào
    pub last_event_t: Option<u64>,
}

/// Trạng thái Dispatcher.
#[derive(Debug, Clone, Default)]
pub struct DispIn {
    /// Vòng tự chạy đã bật (`vo serve`)
    pub looping: bool,
    pub paused: bool,
    pub limited_until: Option<NaiveDateTime>,
    pub slots: usize,
    pub workers_label: String,
    pub note: String,
    pub daily_used: i64,
    pub daily_budget: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Input {
    pub now: Option<NaiveDateTime>,
    pub cfg: OfficeViewCfg,
    /// Phòng ban trong vo.toml theo thứ tự hiển thị: (mã, tên hiển thị, đang bật)
    pub depts: Vec<(String, String, bool)>,
    /// Vai trò: (mã, tên hiển thị, đang bật)
    pub roles: Vec<(String, String, bool)>,
    pub tasks: Vec<TaskIn>,
    pub requests: Vec<ReqIn>,
    pub queue: Vec<QueueIn>,
    pub runs: Vec<RunIn>,
    pub disp: DispIn,
    /// Số lỗi dữ liệu (`vo validate`)
    pub errors: usize,
}

// ---------- Đầu ra ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Low,
    Medium,
    High,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::High => "Cao",
            Level::Medium => "Trung bình",
            Level::Low => "Thấp",
        }
    }
    pub fn class(self) -> &'static str {
        match self {
            Level::High => "lv-high",
            Level::Medium => "lv-med",
            Level::Low => "lv-low",
        }
    }
}

/// 1 chỗ tắc.
#[derive(Debug, Clone, Serialize)]
pub struct Jam {
    /// `T1`…`T10` (mục 5.1 của spec)
    pub code: &'static str,
    pub level: Level,
    pub text: String,
    /// Ai gỡ được
    pub who: String,
    pub href: String,
    #[serde(skip)]
    rank: (u8, i64),
}

impl Jam {
    pub fn level_label(&self) -> &'static str {
        self.level.label()
    }
    pub fn level_class(&self) -> &'static str {
        self.level.class()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeskState {
    /// ◉ Có lần chạy đang diễn ra
    Running,
    /// ● Chờ Reviewer / CEO / người khác trả lời
    Person,
    /// ◌ Chờ điều kiện tự hết (chỗ chạy, vùng ghi, phụ thuộc, ngân sách giữ trước)
    System,
    /// ▲ Vượt ngưỡng
    Jam,
}

impl DeskState {
    pub fn label(self) -> &'static str {
        match self {
            DeskState::Running => "Đang chạy",
            DeskState::Person => "Chờ người",
            DeskState::System => "Chờ hệ thống",
            DeskState::Jam => "Tắc",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            DeskState::Running => "◉",
            DeskState::Person => "●",
            DeskState::System => "◌",
            DeskState::Jam => "▲",
        }
    }
    pub fn class(self) -> &'static str {
        match self {
            DeskState::Running => "dk-run",
            DeskState::Person => "dk-person",
            DeskState::System => "dk-system",
            DeskState::Jam => "dk-jam",
        }
    }
    /// Thứ tự trong phòng: tắc trước, rồi đang chạy, chờ người, chờ hệ thống.
    fn order(self) -> u8 {
        match self {
            DeskState::Jam => 0,
            DeskState::Running => 1,
            DeskState::Person => 2,
            DeskState::System => 3,
        }
    }
}

/// 1 bàn = 1 việc (task hoặc REQ).
#[derive(Debug, Clone, Serialize)]
pub struct Desk {
    pub target: String,
    pub title: String,
    pub href: String,
    pub state: DeskState,
    pub state_label: &'static str,
    pub icon: &'static str,
    pub class: &'static str,
    pub role: String,
    pub reason: String,
    /// "5 giờ", "6 phút"; rỗng nếu không biết
    pub since: String,
    pub jam: Option<Jam>,
    #[serde(skip)]
    prio: u8,
    #[serde(skip)]
    age: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Room {
    /// `plan`, `review`, mã phòng ban, hoặc `other`
    pub key: String,
    pub name: String,
    pub sub: String,
    pub enabled: bool,
    pub level: Option<Level>,
    pub class: &'static str,
    /// "2 đang chạy · 1 chờ người"
    pub counts: String,
    pub desks: Vec<Desk>,
    pub more: usize,
    pub more_href: String,
    /// Tắc của cả phòng (vd T5 dồn review)
    pub jams: Vec<Jam>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CeoDesk {
    pub plans: usize,
    pub blocked: usize,
    pub waiting: usize,
    pub errors: usize,
    pub total: usize,
    pub level: Option<Level>,
    pub class: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Machine {
    /// `on` · `paused` · `limited` · `off`
    pub state: &'static str,
    pub state_label: String,
    pub running: usize,
    pub slots: usize,
    pub workers_label: String,
    pub daily_used: i64,
    pub daily_budget: i64,
    pub daily_pct: i64,
    pub note: String,
    pub jams: Vec<Jam>,
    pub level: Option<Level>,
    pub class: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct View {
    /// Chỗ tắc lớn nhất (dải trên cùng)
    pub top: Option<Jam>,
    /// Dòng hiện khi không có chỗ tắc
    pub calm: String,
    /// Mọi chỗ tắc, nặng nhất trước
    pub jams: Vec<Jam>,
    /// Số chỗ tắc mức Cao (huy hiệu trên thanh bên)
    pub high: usize,
    pub ceo: CeoDesk,
    pub machine: Machine,
    pub rooms: Vec<Room>,
}

impl Room {
    /// Không có bàn, không tắc: gộp vào ô "Phòng đang trống" thay vì 1 ô riêng.
    pub fn is_idle(&self) -> bool {
        self.desks.is_empty() && self.jams.is_empty() && self.more == 0
    }

    /// Phòng nhiều việc (từ 3 bàn) chiếm 2 cột trên mặt bằng.
    pub fn is_wide(&self) -> bool {
        self.desks.len() + self.more >= 3
    }
}

impl Desk {
    /// Chữ trên hình đại diện của bàn: "Writer" → "WR", "Sales Lead" → "SL", "PM" → "PM".
    pub fn ini(&self) -> String {
        initials(&self.role)
    }
}

/// Dòng tool của Live run ("Read projects/P-004/tasks/T-0009.md") → lời thường cho bàn đang chạy
/// ("Đang đọc T-0009.md"). Chi tiết đủ vẫn ở trang Live run.
fn doing_text(tool: &str) -> String {
    let (name, arg) = tool.split_once(' ').unwrap_or((tool, ""));
    let file = arg.trim().rsplit(['/', '\\']).next().unwrap_or("").to_string();
    let with = |verb: &str| if file.is_empty() { verb.to_string() } else { format!("{verb} {file}") };
    match name {
        "Read" => with("Đang đọc"),
        "Write" => with("Đang viết"),
        "Edit" | "NotebookEdit" => with("Đang sửa"),
        "Glob" | "Grep" => "Đang tìm trong tài liệu".into(),
        "Bash" | "PowerShell" => "Đang chạy lệnh".into(),
        "WebSearch" | "WebFetch" => "Đang tra cứu trên mạng".into(),
        n if n.starts_with("mcp__") => "Đang trao đổi với đồng nghiệp".into(),
        n => format!("Đang dùng {n}"),
    }
}

fn initials(role: &str) -> String {
    let words: Vec<&str> = role.split_whitespace().collect();
    let s: String = match words.as_slice() {
        [] => "?".into(),
        [w] => w.chars().take(2).collect(),
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    s.to_uppercase()
}

impl View {
    pub fn idle_rooms(&self) -> usize {
        self.rooms.iter().filter(|r| r.is_idle()).count()
    }
}

/// Số bàn tối đa mỗi phòng, còn lại gộp thành "và N việc khác".
pub const MAX_DESKS: usize = 5;

// ---------- Phân loại lý do chờ ----------

/// Lý do chờ (nguyên văn của Dispatcher) thuộc loại nào.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitKind {
    /// Có lần chạy trên đúng việc này
    Running,
    /// Ngân sách đang giữ trước cho việc đang chạy: tự hết khi 1 việc xong
    Reserved,
    /// Trùng vùng ghi với 1 lần chạy
    Lock,
    /// Chờ `depends_on`
    Deps,
    /// Hết ngân sách ngày / tuần / task (T3)
    Budget,
    /// Dự án chưa duyệt, bị trả lại quá số lần: CEO quyết
    Ceo,
    /// Vai trò / phòng ban tắt trong vo.toml
    Off,
    /// Lần chạy trước không có kết quả (T7)
    Stalled,
    Other,
}

pub fn wait_kind(msg: &str) -> WaitKind {
    // Lý do "lần chạy trước" chứa nguyên dòng Log cũ trong ngoặc, nên xét trước các mẫu khác
    if msg.starts_with("Đang chạy (") {
        WaitKind::Running
    } else if msg.starts_with("Lần chạy trước chưa có kết quả") {
        WaitKind::Stalled
    } else if msg.contains(RESERVED_LOG) {
        WaitKind::Reserved
    } else if msg.contains("cùng vùng ghi") {
        WaitKind::Lock
    } else if msg.contains(" còn chờ ") {
        WaitKind::Deps
    } else if msg.contains("token") && (msg.contains("đã dùng") || msg.contains("ngân sách")) {
        WaitKind::Budget
    } else if msg.contains("CEO cần quyết định") || msg.contains("chưa được duyệt") {
        WaitKind::Ceo
    } else if msg.contains("đang tắt trong vo.toml") {
        WaitKind::Off
    } else {
        WaitKind::Other
    }
}

// ---------- Dựng ----------

fn prio_rank(p: &str) -> u8 {
    match p {
        "urgent" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

/// "40 phút", "5 giờ", "2 ngày". Âm (giờ máy lệch) = 0 phút.
pub fn ago(mins: i64) -> String {
    let m = mins.max(0);
    if m < 60 {
        format!("{m} phút")
    } else if m < 48 * 60 {
        let h = m / 60;
        let r = m % 60;
        if h < 10 && r >= 10 { format!("{h} giờ {r} phút") } else { format!("{h} giờ") }
    } else {
        format!("{} ngày", m / (24 * 60))
    }
}

fn href(target: &str) -> String {
    if target.starts_with("REQ-") {
        "/inbox".into()
    } else if target.starts_with("CHAT-") {
        format!("/chat/{target}")
    } else {
        format!("/tasks/{target}")
    }
}

struct B<'a> {
    i: &'a Input,
    now: NaiveDateTime,
    names: HashMap<&'a str, &'a str>,
}

impl B<'_> {
    fn mins(&self, t: Option<NaiveDateTime>) -> Option<i64> {
        t.map(|t| (self.now - t).num_minutes())
    }
    fn role(&self, r: &str) -> String {
        self.names.get(r).map(|s| s.to_string()).unwrap_or_else(|| r.to_string())
    }
    fn jam(&self, code: &'static str, level: Level, text: String, who: &str, href: String, prio: u8, age: i64) -> Jam {
        Jam { code, level, text, who: who.into(), href, rank: (prio, age) }
    }
    fn task(&self, id: &str) -> Option<&TaskIn> {
        self.i.tasks.iter().find(|t| t.id == id)
    }
}

/// Dựng toàn bộ màn hình từ dữ liệu đã có.
pub fn build(i: &Input) -> View {
    let now = i.now.unwrap_or_else(|| chrono::Local::now().naive_local());
    let names = i.roles.iter().map(|(k, l, _)| (k.as_str(), l.as_str())).collect();
    let b = B { i, now, names };
    let cfg = &i.cfg;
    let mut desks: Vec<(String, Desk)> = vec![];
    let mut seen: Vec<String> = vec![];

    // Phòng của 1 việc: REQ → Kế hoạch, task chờ review → Kiểm duyệt, còn lại theo `dept`
    // G17: lượt trò chuyện giao việc của PM ngồi ở phòng Kế hoạch
    let room_of = |target: &str| -> String {
        if target.starts_with("REQ-") || target.starts_with("CHAT-") {
            return "plan".into();
        }
        match b.task(target) {
            Some(t) if t.status == "review" => "review".into(),
            Some(t) if i.depts.iter().any(|(d, _, _)| *d == t.dept) => t.dept.clone(),
            _ => "other".into(),
        }
    };
    let info = |target: &str| -> (u8, Option<NaiveDateTime>) {
        if let Some(t) = b.task(target) {
            (prio_rank(&t.priority), t.since)
        } else if let Some(r) = i.requests.iter().find(|r| r.id == target) {
            (prio_rank(&r.priority), r.since)
        } else {
            (3, None)
        }
    };
    let mk = |target: &str, title: &str, role: String, state: DeskState, reason: String, mins: Option<i64>, jam: Option<Jam>| {
        let (prio, _) = info(target);
        let state = if jam.is_some() { DeskState::Jam } else { state };
        Desk {
            target: target.into(),
            title: title.into(),
            href: href(target),
            state,
            state_label: state.label(),
            icon: state.icon(),
            class: state.class(),
            role,
            reason,
            since: mins.map(ago).unwrap_or_default(),
            jam,
            prio,
            age: mins.unwrap_or(0),
        }
    };

    // 1. Lần chạy đang diễn ra (T6)
    for r in &i.runs {
        let elapsed_s = (now - r.started).num_seconds().max(0);
        let mins = elapsed_s / 60;
        let (prio, _) = info(&r.target);
        let quiet = r.last_event_t.map_or(elapsed_s, |t| elapsed_s - t as i64) / 60;
        let jam = if r.timeout_minutes > 0 && mins * 10 >= r.timeout_minutes * 7 {
            Some(b.jam("T6", Level::Medium, format!("{} chạy {mins} phút, gần quá giờ ({} phút)", r.target, r.timeout_minutes), "Tự dừng khi quá giờ; CEO bấm Dừng", format!("/runs/{}", r.run_id), prio, mins))
        } else if cfg.silent_minutes > 0 && quiet >= cfg.silent_minutes {
            Some(b.jam("T6", Level::Medium, format!("{} không có sự kiện mới {quiet} phút", r.target), "CEO xem Live run, bấm Dừng nếu treo", format!("/runs/{}", r.run_id), prio, quiet))
        } else {
            None
        };
        let title = b.task(&r.target).map(|t| t.title.clone()).or_else(|| i.requests.iter().find(|q| q.id == r.target).map(|q| q.title.clone())).unwrap_or_default();
        let reason = if r.last_tool.is_empty() { "Vừa bắt đầu".to_string() } else { doing_text(&r.last_tool) };
        let mut d = mk(&r.target, &title, b.role(&r.agent), DeskState::Running, reason, Some(mins), jam);
        d.href = format!("/runs/{}", r.run_id);
        desks.push((room_of(&r.target), d));
        seen.push(r.target.clone());
    }

    // 2. Hàng đợi
    let ready_waiting = i.queue.iter().filter(|q| q.wait.is_none() && !seen.contains(&q.target)).count();
    let full = i.runs.len() >= i.disp.slots.max(1);
    let todo: Vec<&QueueIn> = i.queue.iter().filter(|q| !seen.contains(&q.target)).collect();
    for q in todo {
        let (prio, since) = info(&q.target);
        let mins = b.mins(since);
        let role = b.role(&q.agent);
        let is_review = b.task(&q.target).is_some_and(|t| t.status == "review");
        let (state, reason, jam) = match &q.wait {
            None => {
                let reason = if !i.disp.looping {
                    "Sẵn sàng · bấm ▶ trên trang việc (Điều phối chưa bật)".to_string()
                } else if i.disp.paused {
                    "Sẵn sàng · Điều phối đang tạm dừng".to_string()
                } else if i.disp.limited_until.is_some() {
                    "Sẵn sàng · chờ hết giới hạn gói".to_string()
                } else if full {
                    format!("Sẵn sàng · chờ chỗ chạy ({}/{} đang dùng)", i.runs.len(), i.disp.slots)
                } else {
                    "Sẵn sàng · Điều phối giao ở vòng tới".to_string()
                };
                let jam = (i.disp.looping && !i.disp.paused && i.disp.limited_until.is_none() && full && cfg.slot_wait_minutes > 0 && mins.is_some_and(|m| m >= cfg.slot_wait_minutes))
                    .then(|| b.jam("T10", Level::Low, format!("{} sẵn sàng nhưng chờ chỗ chạy {}", q.target, ago(mins.unwrap_or(0))), "Tự hết; CEO nâng max_workers nếu lặp lại", href(&q.target), prio, mins.unwrap_or(0)));
                let state = if is_review { DeskState::Person } else { DeskState::System };
                (state, reason, jam)
            }
            Some(w) => match wait_kind(w) {
                WaitKind::Budget => (DeskState::System, w.clone(), Some(b.jam("T3", Level::High, format!("Hết ngân sách: {w}"), "CEO nâng ngân sách, hoặc chờ sang ngày/tuần", href(&q.target), prio, mins.unwrap_or(0)))),
                WaitKind::Stalled => (DeskState::Person, w.clone(), Some(b.jam("T7", Level::Medium, format!("{}: lần chạy trước không có kết quả", q.target), "CEO xem rồi bấm ▶", href(&q.target), prio, mins.unwrap_or(0)))),
                WaitKind::Ceo => {
                    let jam = mins.filter(|m| *m >= cfg.ceo_hours * 60).map(|m| b.jam("T4", Level::High, format!("{} chờ CEO {}: {w}", q.target, ago(m)), "CEO", href(&q.target), prio, m));
                    (DeskState::Person, w.clone(), jam)
                }
                WaitKind::Off => (DeskState::Person, w.clone(), None),
                _ => (DeskState::System, w.clone(), None),
            },
        };
        // T5: task chờ review quá lâu
        let jam = jam.or_else(|| {
            (is_review && cfg.review_hours > 0)
                .then_some(mins)
                .flatten()
                .filter(|m| *m >= cfg.review_hours * 60)
                .map(|m| b.jam("T5", Level::Medium, format!("{} chờ kiểm duyệt {} (ngưỡng {} giờ)", q.target, ago(m), cfg.review_hours), "Reviewer (Điều phối giao); CEO xem nếu Reviewer không chạy", href(&q.target), prio, m))
        });
        // T8: bị trả lại, đang chờ làm lại
        let jam = jam.or_else(|| {
            b.task(&q.target)
                .filter(|t| t.status == "todo" && t.attempts >= 1)
                .map(|t| b.jam("T8", Level::Low, format!("{} bị trả lại {} lần, đang chờ làm lại", t.id, t.attempts), "Tự chạy lại; CEO xem nếu lặp", href(&t.id), prio, mins.unwrap_or(0)))
        });
        let reason = if is_review && q.wait.is_none() { format!("Chờ Reviewer · {reason}") } else { reason };
        desks.push((room_of(&q.target), mk(&q.target, &q.title, role, state, reason, mins, jam)));
        seen.push(q.target.clone());
    }

    // 3. Việc không nằm trong hàng đợi nhưng đang chờ người: task bị chặn / chờ trả lời (G9), kế hoạch chờ duyệt
    let held: Vec<&TaskIn> = i.tasks.iter().filter(|t| matches!(t.status.as_str(), "blocked" | "waiting") && !seen.contains(&t.id)).collect();
    for t in held {
        let mins = b.mins(t.since);
        let (reason, jam) = if t.status == "blocked" {
            let r = if t.blocked_reason.is_empty() { "Bị chặn, chờ CEO".to_string() } else { format!("Chờ CEO: {}", t.blocked_reason) };
            let jam = mins.filter(|m| *m >= i.cfg.ceo_hours * 60).map(|m| b.jam("T4", Level::High, format!("{} bị chặn {}: {}", t.id, ago(m), t.blocked_reason), "CEO", href(&t.id), prio_rank(&t.priority), m));
            (r, jam)
        } else {
            (if t.blocked_reason.is_empty() { "Chờ câu trả lời trong phòng dự án".to_string() } else { t.blocked_reason.clone() }, None)
        };
        desks.push((room_of(&t.id), mk(&t.id, &t.title, b.role(&t.owner), DeskState::Person, reason, mins, jam)));
        seen.push(t.id.clone());
    }
    let plans_wait: Vec<&ReqIn> = i.requests.iter().filter(|r| r.status == "awaiting_approval" && !seen.contains(&r.id)).collect();
    for r in plans_wait {
        let mins = b.mins(r.since);
        let jam = mins.filter(|m| *m >= i.cfg.ceo_hours * 60).map(|m| b.jam("T4", Level::High, format!("Kế hoạch {} chờ CEO duyệt {}", r.id, ago(m)), "CEO", "/decisions".into(), prio_rank(&r.priority), m));
        let mut d = mk(&r.id, &r.title, b.role("pm"), DeskState::Person, "Chờ CEO duyệt kế hoạch".into(), mins, jam);
        d.href = format!("/decisions#{}", r.id);
        desks.push(("plan".into(), d));
        seen.push(r.id.clone());
    }

    // T9: 1 task chưa xong mà ≥ 2 task khác đang chờ nó
    let mut waiters: HashMap<&str, usize> = HashMap::new();
    for t in i.tasks.iter().filter(|t| t.status == "todo") {
        for d in &t.depends_on {
            if b.task(d).is_some_and(|x| x.status != "done" && x.status != "cancelled") {
                *waiters.entry(d.as_str()).or_default() += 1;
            }
        }
    }
    for (_, d) in desks.iter_mut() {
        if d.jam.is_none()
            && let Some(n) = waiters.get(d.target.as_str()).filter(|n| **n >= 2)
        {
            d.jam = Some(b.jam("T9", Level::Low, format!("{} việc đang chờ {} xong", n, d.target), "Ưu tiên việc này", d.href.clone(), d.prio, d.age));
            d.state = DeskState::Jam;
            d.state_label = d.state.label();
            d.icon = d.state.icon();
            d.class = d.state.class();
        }
    }

    // ---------- Phòng ----------
    let mut rooms: Vec<Room> = vec![];
    let role_state = |name: &str| -> String {
        let enabled = i.roles.iter().find(|(k, _, _)| k == name).is_some_and(|(_, _, e)| *e);
        if !enabled {
            return format!("{} · tắt", b.role(name));
        }
        let n = i.runs.iter().filter(|r| r.agent == name).count();
        if n > 0 { format!("{} · đang chạy {n} việc", b.role(name)) } else { format!("{} · rảnh", b.role(name)) }
    };
    rooms.push(room("plan", "Phòng Kế hoạch", role_state("pm"), true, "/inbox"));
    rooms.push(room("review", "Phòng Kiểm duyệt", role_state("reviewer"), true, "/board"));
    for (d, label, enabled) in &i.depts {
        rooms.push(room(d, label, String::new(), *enabled, &format!("/board?dept={d}")));
    }
    if desks.iter().any(|(k, _)| k == "other") {
        rooms.push(room("other", "Chưa gắn phòng ban", "Task không ghi dept, hoặc phòng ban không có trong vo.toml".into(), true, "/board"));
    }
    for (k, d) in desks {
        if let Some(r) = rooms.iter_mut().find(|r| r.key == k) {
            r.desks.push(d);
        }
    }
    // T5: dồn review theo số lượng
    let reviews = i.tasks.iter().filter(|t| t.status == "review").count();
    if cfg.review_pile > 0 && reviews >= cfg.review_pile {
        let oldest = i.tasks.iter().filter(|t| t.status == "review").filter_map(|t| b.mins(t.since)).max().unwrap_or(0);
        let j = b.jam("T5", Level::Medium, format!("{reviews} việc chờ kiểm duyệt (ngưỡng {})", cfg.review_pile), "Reviewer (Điều phối giao); CEO xem nếu Reviewer không chạy", "/board".into(), 2, oldest);
        if let Some(r) = rooms.iter_mut().find(|r| r.key == "review") {
            r.jams.push(j);
        }
    }
    for r in rooms.iter_mut() {
        r.desks.sort_by(|a, b| (a.state.order(), a.jam.as_ref().map(|j| std::cmp::Reverse(j.level)), a.prio, std::cmp::Reverse(a.age)).cmp(&(b.state.order(), b.jam.as_ref().map(|j| std::cmp::Reverse(j.level)), b.prio, std::cmp::Reverse(b.age))));
        let count = |s: DeskState| r.desks.iter().filter(|d| d.state == s).count();
        let parts: Vec<String> = [(DeskState::Running, "đang chạy"), (DeskState::Person, "chờ người"), (DeskState::System, "chờ hệ thống"), (DeskState::Jam, "tắc")]
            .into_iter()
            .filter_map(|(s, l)| {
                let n = count(s);
                (n > 0).then(|| format!("{n} {l}"))
            })
            .collect();
        r.counts = if !r.enabled { "Tắt".into() } else if parts.is_empty() { "Trống".into() } else { parts.join(" · ") };
        r.level = r.desks.iter().filter_map(|d| d.jam.as_ref().map(|j| j.level)).chain(r.jams.iter().map(|j| j.level)).max();
        r.class = r.level.map_or(if r.enabled { "" } else { "off" }, Level::class);
        r.more = r.desks.len().saturating_sub(MAX_DESKS);
    }

    // ---------- Bàn CEO ----------
    let plans = i.requests.iter().filter(|r| r.status == "awaiting_approval").count();
    let blocked = i.tasks.iter().filter(|t| t.status == "blocked").count();
    let waiting_ceo = i.queue.iter().filter(|q| q.wait.as_deref().is_some_and(|w| wait_kind(w) == WaitKind::Ceo)).count();
    let mut ceo = CeoDesk { plans, blocked, waiting: waiting_ceo, errors: i.errors, total: plans + blocked + waiting_ceo + i.errors.min(1), level: None, class: "" };

    // ---------- Phòng máy (T1, T2) ----------
    let d = &i.disp;
    let mut mjams = vec![];
    let (state, state_label) = if !d.looping {
        ("off", "Chưa bật (chỉ tự chạy khi mở vo serve)".to_string())
    } else if d.paused {
        ("paused", "Tạm dừng".to_string())
    } else if let Some(u) = d.limited_until {
        ("limited", format!("Giới hạn gói · tự chạy lại lúc {} (còn {})", u.format("%H:%M"), ago((u - now).num_minutes().max(0))))
    } else {
        ("on", "Tự chạy".to_string())
    };
    if d.looping && d.paused && ready_waiting > 0 {
        mjams.push(b.jam("T1", Level::High, format!("Điều phối đang tạm dừng, {ready_waiting} việc sẵn sàng phải chờ"), "CEO bấm Tiếp tục", "/office#machine".into(), 0, 0));
    }
    if d.looping && let Some(u) = d.limited_until {
        mjams.push(b.jam("T2", Level::High, format!("Bị giới hạn gói Claude, tự chạy lại lúc {} (còn {})", u.format("%H:%M"), ago((u - now).num_minutes().max(0))), "Tự hết; CEO bấm Tiếp tục để thử sớm", "/office#machine".into(), 0, 0));
    }
    let mut machine = Machine {
        state,
        state_label,
        running: i.runs.len(),
        slots: d.slots,
        workers_label: d.workers_label.clone(),
        daily_used: d.daily_used,
        daily_budget: d.daily_budget,
        daily_pct: if d.daily_budget > 0 { (d.daily_used * 100 / d.daily_budget).clamp(0, 100) } else { 0 },
        note: d.note.clone(),
        level: mjams.iter().map(|j| j.level).max(),
        class: "",
        jams: mjams,
    };
    machine.class = machine.level.map_or("", Level::class);

    // ---------- Xếp hạng ----------
    let mut jams: Vec<Jam> = machine.jams.clone();
    for r in &rooms {
        jams.extend(r.jams.iter().cloned());
        jams.extend(r.desks.iter().filter_map(|d| d.jam.clone()));
    }
    jams.sort_by(|a, b| (std::cmp::Reverse(a.level), a.rank.0, std::cmp::Reverse(a.rank.1), a.code).cmp(&(std::cmp::Reverse(b.level), b.rank.0, std::cmp::Reverse(b.rank.1), b.code)));
    ceo.level = jams.iter().filter(|j| j.code == "T4").map(|j| j.level).max();
    ceo.class = ceo.level.map_or("", Level::class);
    for r in rooms.iter_mut() {
        r.desks.truncate(MAX_DESKS);
    }
    let queued = i.queue.iter().filter(|q| !i.runs.iter().any(|r| r.target == q.target)).count();
    View {
        top: jams.first().cloned(),
        calm: format!("Không có chỗ tắc. {} việc đang chạy, {queued} việc trong hàng đợi.", i.runs.len()),
        high: jams.iter().filter(|j| j.level == Level::High).count(),
        jams,
        ceo,
        machine,
        rooms,
    }
}

fn room(key: &str, name: &str, sub: String, enabled: bool, more_href: &str) -> Room {
    Room {
        key: key.into(),
        name: name.into(),
        sub,
        enabled,
        level: None,
        class: "",
        counts: String::new(),
        desks: vec![],
        more: 0,
        more_href: more_href.into(),
        jams: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 21).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    fn base() -> Input {
        Input {
            now: Some(at(12, 0)),
            cfg: OfficeViewCfg::default(),
            depts: vec![("engineering".into(), "Kỹ thuật".into(), true), ("marketing".into(), "Marketing".into(), true), ("finance".into(), "Tài chính".into(), false)],
            roles: vec![("pm".into(), "PM".into(), true), ("coder".into(), "Coder".into(), true), ("writer".into(), "Writer".into(), true), ("reviewer".into(), "Reviewer".into(), true)],
            disp: DispIn { looping: true, slots: 2, daily_budget: 1000, ..Default::default() },
            ..Default::default()
        }
    }

    fn task(id: &str, dept: &str, status: &str, since: NaiveDateTime) -> TaskIn {
        TaskIn { id: id.into(), title: format!("Việc {id}"), owner: "coder".into(), dept: dept.into(), status: status.into(), priority: "medium".into(), since: Some(since), ..Default::default() }
    }

    fn q(target: &str, agent: &str, wait: Option<&str>) -> QueueIn {
        QueueIn { target: target.into(), agent: agent.into(), title: format!("Việc {target}"), priority: "medium".into(), wait: wait.map(str::to_string) }
    }

    fn desk<'a>(v: &'a View, target: &str) -> &'a Desk {
        v.rooms.iter().flat_map(|r| &r.desks).find(|d| d.target == target).unwrap_or_else(|| panic!("không có bàn {target}"))
    }

    fn room_of<'a>(v: &'a View, key: &str) -> &'a Room {
        v.rooms.iter().find(|r| r.key == key).unwrap()
    }

    #[test]
    fn rooms_follow_vo_toml() {
        let mut i = base();
        let v = build(&i);
        let keys: Vec<&str> = v.rooms.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["plan", "review", "engineering", "marketing", "finance"]);
        assert_eq!(room_of(&v, "finance").counts, "Tắt");
        assert_eq!(room_of(&v, "marketing").counts, "Trống");
        assert!(v.top.is_none());
        assert!(v.calm.starts_with("Không có chỗ tắc"));
        // Thêm phòng ban mới trong vo.toml → có phòng mới, không sửa code
        i.depts.push(("studio".into(), "Studio".into(), true));
        assert!(build(&i).rooms.iter().any(|r| r.key == "studio" && r.name == "Studio"));
    }

    #[test]
    fn review_too_old_and_pile() {
        let mut i = base();
        i.tasks = vec![task("T-1", "engineering", "review", at(7, 0))];
        i.queue = vec![q("T-1", "reviewer", None)];
        let v = build(&i);
        let d = desk(&v, "T-1");
        assert_eq!(d.state, DeskState::Jam);
        assert_eq!(d.jam.as_ref().unwrap().code, "T5");
        assert_eq!(d.since, "5 giờ");
        assert_eq!(room_of(&v, "review").level, Some(Level::Medium), "task chờ review nằm ở Phòng Kiểm duyệt");
        // 3 task mới chờ review: dồn theo số lượng
        let mut i = base();
        for n in 1..=3 {
            i.tasks.push(task(&format!("T-{n}"), "engineering", "review", at(11, 30)));
            i.queue.push(q(&format!("T-{n}"), "reviewer", None));
        }
        let v = build(&i);
        assert_eq!(desk(&v, "T-1").state, DeskState::Person);
        assert_eq!(room_of(&v, "review").jams[0].code, "T5");
        assert!(v.top.as_ref().unwrap().text.contains("3 việc chờ kiểm duyệt"));
    }

    #[test]
    fn paused_dispatcher_beats_review() {
        let mut i = base();
        i.disp.paused = true;
        i.tasks = vec![task("T-1", "engineering", "review", at(6, 0)), task("T-2", "marketing", "todo", at(11, 0))];
        i.queue = vec![q("T-1", "reviewer", None), q("T-2", "writer", None)];
        let v = build(&i);
        let top = v.top.unwrap();
        assert_eq!((top.code, top.level), ("T1", Level::High));
        assert!(top.text.contains("2 việc sẵn sàng"));
        assert_eq!(v.machine.state, "paused");
        assert_eq!(v.high, 1);
    }

    #[test]
    fn rate_limited_is_company_wide() {
        let mut i = base();
        i.disp.limited_until = Some(at(12, 25));
        i.tasks = vec![task("T-2", "marketing", "todo", at(11, 0))];
        i.queue = vec![q("T-2", "writer", None)];
        let v = build(&i);
        assert_eq!(v.top.as_ref().unwrap().code, "T2");
        assert!(v.top.as_ref().unwrap().text.contains("còn 25 phút"));
        assert_eq!(desk(&v, "T-2").state, DeskState::System, "không tô từng bàn");
        assert_eq!(v.machine.state, "limited");
    }

    #[test]
    fn normal_waits_are_not_jams() {
        let mut i = base();
        i.runs = vec![RunIn { run_id: "RUN-1".into(), target: "T-1".into(), agent: "coder".into(), started: at(11, 58), timeout_minutes: 20, last_tool: "Edit app.rs".into(), last_event_t: Some(100) }];
        i.disp.slots = 1;
        i.tasks = vec![task("T-1", "engineering", "doing", at(11, 58)), task("T-2", "engineering", "todo", at(11, 58)), task("T-3", "engineering", "todo", at(11, 0))];
        i.queue = vec![
            q("T-1", "coder", Some("Đang chạy (RUN-1).")),
            q("T-2", "coder", Some("Chờ RUN-1 (T-1) xong: cùng vùng ghi `memory/lessons.md`.")),
            q("T-3", "coder", None),
        ];
        let v = build(&i);
        assert_eq!(desk(&v, "T-1").state, DeskState::Running);
        assert_eq!(desk(&v, "T-1").reason, "Đang sửa app.rs");
        assert_eq!(desk(&v, "T-1").href, "/runs/RUN-1");
        assert_eq!(desk(&v, "T-2").state, DeskState::System);
        assert_eq!(desk(&v, "T-2").reason, "Chờ RUN-1 (T-1) xong: cùng vùng ghi `memory/lessons.md`.", "lý do nguyên văn của Dispatcher");
        // Chờ chỗ 60 phút ≥ 30 → T10
        assert_eq!(desk(&v, "T-3").jam.as_ref().unwrap().code, "T10");
        assert!(desk(&v, "T-3").reason.contains("chờ chỗ chạy (1/1"));
    }

    #[test]
    fn long_or_silent_run() {
        let mut i = base();
        i.tasks = vec![task("T-1", "engineering", "doing", at(11, 40))];
        let run = RunIn { run_id: "RUN-1".into(), target: "T-1".into(), agent: "coder".into(), started: at(11, 45), timeout_minutes: 20, last_tool: String::new(), last_event_t: Some(14 * 60) };
        i.runs = vec![run.clone()];
        let v = build(&i);
        assert!(desk(&v, "T-1").jam.as_ref().unwrap().text.contains("gần quá giờ"), "15/20 phút ≥ 70%");
        i.runs = vec![RunIn { started: at(11, 50), timeout_minutes: 60, last_event_t: Some(60), ..run }];
        let v = build(&i);
        assert!(desk(&v, "T-1").jam.as_ref().unwrap().text.contains("không có sự kiện mới 9 phút"));
    }

    #[test]
    fn budget_stalled_and_ceo_waits() {
        let mut i = base();
        i.tasks = vec![
            task("T-1", "engineering", "todo", at(11, 0)),
            task("T-2", "marketing", "todo", at(11, 0)),
            TaskIn { blocked_reason: "Thiếu số liệu giá".into(), ..task("T-3", "marketing", "blocked", at(1, 0)) },
            task("T-4", "marketing", "todo", at(11, 0)),
        ];
        i.requests = vec![ReqIn { id: "REQ-9".into(), title: "Kế hoạch".into(), status: "awaiting_approval".into(), priority: "high".into(), since: Some(at(11, 0)) }];
        i.queue = vec![
            q("T-1", "coder", Some("coder đã dùng 4000000 / 4000000 token tuần này.")),
            q("T-2", "writer", Some("Lần chạy trước chưa có kết quả (quá giờ). CEO xem rồi bấm ▶ để chạy lại")),
            q("T-4", "writer", Some("Dự án P-001 chưa ở trạng thái Đang chạy (chưa được duyệt?).")),
        ];
        let v = build(&i);
        assert_eq!(desk(&v, "T-1").jam.as_ref().unwrap().code, "T3");
        assert_eq!(desk(&v, "T-2").jam.as_ref().unwrap().code, "T7");
        assert_eq!(desk(&v, "T-3").jam.as_ref().unwrap().code, "T4", "bị chặn 11 giờ ≥ 8");
        assert_eq!(desk(&v, "T-3").reason, "Chờ CEO: Thiếu số liệu giá");
        assert_eq!(desk(&v, "T-4").state, DeskState::Person);
        assert_eq!(desk(&v, "REQ-9").state, DeskState::Person, "kế hoạch 1 giờ chưa quá ngưỡng");
        assert_eq!(room_of(&v, "plan").desks[0].target, "REQ-9");
        assert_eq!((v.ceo.plans, v.ceo.blocked, v.ceo.waiting), (1, 1, 1));
        assert_eq!(v.ceo.level, Some(Level::High));
        // Cao trước Trung bình; cùng mức thì ưu tiên/chờ lâu hơn trước
        let codes: Vec<&str> = v.jams.iter().map(|j| j.code).collect();
        assert_eq!(codes, ["T4", "T3", "T7"]);
    }

    #[test]
    fn bottleneck_and_returned() {
        let mut i = base();
        i.tasks = vec![
            task("T-1", "engineering", "todo", at(11, 0)),
            TaskIn { depends_on: vec!["T-1".into()], ..task("T-2", "engineering", "todo", at(11, 0)) },
            TaskIn { depends_on: vec!["T-1".into()], ..task("T-3", "marketing", "todo", at(11, 0)) },
            TaskIn { attempts: 1, ..task("T-4", "marketing", "todo", at(11, 50)) },
        ];
        i.queue = vec![q("T-1", "coder", Some("Lý do lạ")), q("T-2", "coder", Some("T-2 còn chờ T-1 xong.")), q("T-3", "coder", Some("T-3 còn chờ T-1 xong.")), q("T-4", "writer", None)];
        let v = build(&i);
        assert_eq!(desk(&v, "T-1").jam.as_ref().unwrap().code, "T9");
        assert_eq!(desk(&v, "T-2").state, DeskState::System);
        assert_eq!(desk(&v, "T-4").jam.as_ref().unwrap().code, "T8");
    }

    #[test]
    fn unknown_since_and_overflow() {
        let mut i = base();
        for n in 1..=8 {
            i.tasks.push(TaskIn { since: None, ..task(&format!("T-{n}"), "engineering", "todo", at(0, 0)) });
            i.queue.push(q(&format!("T-{n}"), "coder", Some("x còn chờ y xong.")));
        }
        let v = build(&i);
        let r = room_of(&v, "engineering");
        assert_eq!((r.desks.len(), r.more), (5, 3));
        assert_eq!(r.desks[0].since, "", "không có dòng Log thì không đoán thời gian");
        assert_eq!(r.more_href, "/board?dept=engineering");
    }

    #[test]
    fn task_without_known_dept_and_g9_waiting() {
        let mut i = base();
        i.tasks = vec![task("T-1", "", "todo", at(11, 0)), TaskIn { blocked_reason: "Chờ @pm trả lời · TH-0004".into(), ..task("T-2", "marketing", "waiting", at(11, 30)) }];
        i.queue = vec![q("T-1", "coder", Some("x còn chờ y xong."))];
        let v = build(&i);
        assert_eq!(room_of(&v, "other").desks[0].target, "T-1");
        let d = desk(&v, "T-2");
        assert_eq!((d.state, d.reason.as_str()), (DeskState::Person, "Chờ @pm trả lời · TH-0004"));
    }

    #[test]
    fn ago_text() {
        assert_eq!(ago(-3), "0 phút");
        assert_eq!(ago(40), "40 phút");
        assert_eq!(ago(135), "2 giờ 15 phút");
        assert_eq!(ago(300), "5 giờ");
        assert_eq!(ago(3 * 24 * 60), "3 ngày");
    }

    #[test]
    fn desk_initials() {
        assert_eq!(initials("Writer"), "WR");
        assert_eq!(initials("PM"), "PM");
        assert_eq!(initials("Sales Lead"), "SL");
        assert_eq!(initials("Đạo diễn"), "ĐD");
        assert_eq!(initials(""), "?");
    }

    #[test]
    fn running_desk_text_is_plain() {
        assert_eq!(doing_text("Read projects/P-004-x/tasks/T-0009.md"), "Đang đọc T-0009.md");
        assert_eq!(doing_text("Write outputs\\bai.md"), "Đang viết bai.md");
        assert_eq!(doing_text("Bash git status"), "Đang chạy lệnh");
        assert_eq!(doing_text("mcp__vo__room_post {}"), "Đang trao đổi với đồng nghiệp");
        assert_eq!(doing_text("TodoWrite"), "Đang dùng TodoWrite");
    }
}
