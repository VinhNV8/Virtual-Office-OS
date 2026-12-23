//! Trang Cài đặt (G16 Đợt 1, spec `G16-cau-hinh-tren-giao-dien.md` mục 4): bảng mô tả các khoá của `vo.toml` mà CEO sửa
//! được trên web, kiểm tra ô nhập, và sửa văn bản `vo.toml` bằng `toml_edit` (giữ ghi chú, chỉ thay khoá đã đổi).
//! Không ghi file: [`crate::ops::Ceo::save_config`] ghi, qua `AppState::apply` như mọi thao tác khác của CEO.

use crate::config::{Config, Workers};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

pub const FILE: &str = "vo.toml";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Bool,
    Int { min: i64, max: i64 },
    Text { empty_ok: bool },
    /// `HH:MM`
    Time { empty_ok: bool },
    /// `Mon`…`Sun`
    Weekday,
    Choice(&'static [&'static str]),
    /// Chuỗi, cách nhau dấu phẩy, ít nhất 1 mục
    StrList,
    /// Như `StrList` nhưng được để trống (G16 Đợt 2: `write`)
    StrListOpt,
    /// `#RRGGBB` (G16 Đợt 2)
    Color,
    IntList { min: i64, max: i64 },
    /// `auto` hoặc 1–64
    Workers,
}

pub struct Field {
    pub tab: Tab,
    pub section: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    /// Giá trị đang có hiệu lực (kể cả mặc định khi khoá không có trong file), dạng ô nhập
    pub get: fn(&Config) -> String,
    /// Chỉ đọc lúc mở `vo serve`
    pub restart: bool,
}

impl Field {
    /// Tên ô trong form: `<mục>.<khoá>`.
    pub fn name(&self) -> String {
        format!("{}.{}", self.section, self.key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tab {
    General,
    Modules,
}

impl Tab {
    pub fn parse(s: &str) -> Option<Tab> {
        match s {
            "chung" => Some(Tab::General),
            "mo-dun" => Some(Tab::Modules),
            _ => None,
        }
    }
    pub fn slug(self) -> &'static str {
        match self {
            Tab::General => "chung",
            Tab::Modules => "mo-dun",
        }
    }
}

/// Tên hiển thị của 1 mục.
pub fn section_title(section: &str) -> &'static str {
    match section {
        "office" => "Văn phòng",
        "claude" => "Claude Code",
        "budget" => "Ngân sách",
        "dispatcher" => "Điều phối",
        "reports" => "Báo cáo tự động",
        "backup" => "Sao lưu",
        "git" => "Git",
        "room" => "Phòng dự án (G9)",
        "autonomy" => "Tự đề xuất (B2.5)",
        "office_view" => "Trang Văn phòng (G10)",
        "checks" => "Luật máy trước Reviewer (G15)",
        "intake" => "Giao việc bằng trò chuyện (G17)",
        "codex" => "Bộ não Codex",
        "antigravity" => "Bộ não Antigravity",
        _ => "",
    }
}

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn b(v: bool) -> String {
    v.to_string()
}
fn join<T: ToString>(v: &[T]) -> String {
    v.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

macro_rules! f {
    ($tab:ident, $sec:literal, $key:literal, $label:literal, $help:literal, $kind:expr, $get:expr) => {
        f!($tab, $sec, $key, $label, $help, $kind, $get, false)
    };
    ($tab:ident, $sec:literal, $key:literal, $label:literal, $help:literal, $kind:expr, $get:expr, $restart:expr) => {
        Field { tab: Tab::$tab, section: $sec, key: $key, label: $label, help: $help, kind: $kind, get: $get, restart: $restart }
    };
}

const fn int(min: i64, max: i64) -> Kind {
    Kind::Int { min, max }
}
const TEXT: Kind = Kind::Text { empty_ok: false };
const TEXT_OPT: Kind = Kind::Text { empty_ok: true };

/// Các khoá sửa được trên web (Đợt 1). Thứ tự = thứ tự hiện trên form.
pub const FIELDS: &[Field] = &[
    // ---------- Chung ----------
    f!(General, "office", "name", "Tên văn phòng", "Hiện ở góc trên thanh bên.", TEXT, |c| c.office.name.clone()),
    f!(General, "claude", "bin", "File chạy Claude", "Đường dẫn hoặc tên lệnh. Biến môi trường VO_CLAUDE_BIN ghi đè.", TEXT, |c| c.claude.bin.clone()),
    f!(General, "claude", "max_turns", "Số lượt tối đa mỗi lần chạy", "", int(1, 500), |c| c.claude.max_turns.to_string()),
    f!(General, "claude", "timeout_minutes", "Hết giờ sau (phút)", "", int(1, 600), |c| c.claude.timeout_minutes.to_string()),
    f!(General, "claude", "tools", "Công cụ được nạp", "DEC-0015: mọi lần chạy chỉ có các công cụ này; quyền thật của từng vai trò ở allowed_tools.", Kind::StrList, |c| join(&c.claude.tools)),
    f!(General, "budget", "daily_tokens", "Ngân sách token mỗi ngày", "", int(1, 1_000_000_000_000), |c| c.budget.daily_tokens.to_string()),
    f!(General, "budget", "count_cache_reads", "Tính cả token đọc cache", "Mặc định không: đọc cache rẻ, chiếm khoảng 90% số token.", Kind::Bool, |c| b(c.budget.count_cache_reads)),
    f!(General, "dispatcher", "workers", "Số việc chạy cùng lúc", "\"auto\" = tự điều chỉnh (bắt đầu 2, tối đa bằng ô dưới), hoặc 1 số cố định từ 1 tới 64.", Kind::Workers, |c| match c.dispatcher.workers {
        Workers::Auto => "auto".into(),
        Workers::Fixed(n) => n.to_string(),
    }),
    f!(General, "dispatcher", "max_workers", "Trần khi tự điều chỉnh", "", int(1, 64), |c| c.dispatcher.max_workers.to_string()),
    f!(General, "dispatcher", "poll_seconds", "Xem hàng đợi mỗi (giây)", "", int(1, 3600), |c| c.dispatcher.poll_seconds.to_string()),
    f!(General, "dispatcher", "max_attempts", "Số lần thử tối đa mỗi việc", "D7: quá số này thì task bị chặn chờ CEO.", int(1, 20), |c| c.dispatcher.max_attempts.to_string()),
    f!(General, "dispatcher", "rate_limit_pause_minutes", "Nghỉ khi hết lượt gói (phút)", "", int(1, 1440), |c| c.dispatcher.rate_limit_pause_minutes.to_string()),
    f!(General, "dispatcher", "transient_retries", "Tự chạy lại khi lỗi tạm thời", "Lỗi mạng/API (5xx, ENOTFOUND…). 0 = không tự chạy lại.", int(0, 20), |c| c.dispatcher.transient_retries.to_string()),
    f!(General, "dispatcher", "transient_backoff_minutes", "Phút chờ trước mỗi lần chạy lại", "Cách nhau dấu phẩy, vd 1, 5, 15. Thiếu thì dùng số cuối.", Kind::IntList { min: 0, max: 1440 }, |c| join(&c.dispatcher.transient_backoff_minutes)),
    f!(General, "reports", "daily_at", "Giờ viết báo cáo ngày", "HH:MM. Mở máy muộn thì viết bù.", Kind::Time { empty_ok: false }, |c| c.reports.daily_at.clone()),
    f!(General, "reports", "weekly_on", "Ngày viết báo cáo tuần", "", Kind::Weekday, |c| c.reports.weekly_on.clone()),
    f!(General, "backup", "dir", "Thư mục sao lưu", "Tính từ office/ hoặc tuyệt đối. Nên nằm ngoài office/.", TEXT, |c| c.backup.dir.clone()),
    f!(General, "backup", "keep", "Giữ bao nhiêu bản", "", int(1, 1000), |c| c.backup.keep.to_string()),
    f!(General, "backup", "remote", "Remote git để đẩy thêm", "Trống = không đẩy.", TEXT_OPT, |c| c.backup.remote.clone()),
    f!(General, "backup", "include_raw_logs", "Commit cả log thô của lần chạy", "RUN-*.log, .stderr, .profile.md, .reverted/.", Kind::Bool, |c| b(c.backup.include_raw_logs), true),
    f!(General, "git", "name", "Tên người ký commit của CEO", "Chỉ dùng khi repo office/ chưa đặt user.name.", TEXT, |c| c.git.name.clone()),
    f!(General, "git", "email", "Email người ký commit của CEO", "Chỉ dùng khi repo office/ chưa đặt user.email.", TEXT, |c| c.git.email.clone()),
    f!(General, "git", "bin", "File chạy git", "Trống = tự tìm (PATH, rồi nơi cài Git chuẩn).", TEXT_OPT, |c| c.git.bin.clone()),
    // ---------- Mô-đun ----------
    f!(Modules, "room", "enabled", "Bật phòng dự án", "Nhân viên nhắn nhau qua room_read/room_post.", Kind::Bool, |c| b(c.room.enabled)),
    f!(Modules, "room", "threads_per_task", "Chủ đề mới mỗi task", "", int(0, 50), |c| c.room.threads_per_task.to_string()),
    f!(Modules, "room", "messages_per_thread", "Tin mỗi chủ đề", "Đủ số này thì chủ đề chuyển CEO chốt.", int(1, 100), |c| c.room.messages_per_thread.to_string()),
    f!(Modules, "room", "messages_per_run", "Tin mỗi lần chạy", "", int(0, 50), |c| c.room.messages_per_run.to_string()),
    f!(Modules, "room", "replies_per_agent", "Lượt trả lời của 1 người mỗi chủ đề", "", int(0, 50), |c| c.room.replies_per_agent.to_string()),
    f!(Modules, "room", "spawn_tasks_per_thread", "Task phát sinh PM tự duyệt mỗi chủ đề", "", int(0, 50), |c| c.room.spawn_tasks_per_thread.to_string()),
    f!(Modules, "room", "standup_at", "Giờ họp đứng", "HH:MM. Trống = tắt.", Kind::Time { empty_ok: true }, |c| c.room.standup_at.clone()),
    f!(Modules, "autonomy", "enabled", "Bật tự đề xuất", "Nhân viên đề xuất việc mới vào hộp Đề xuất.", Kind::Bool, |c| b(c.autonomy.enabled)),
    f!(Modules, "autonomy", "per_task", "Đề xuất tối đa mỗi task", "", int(0, 20), |c| c.autonomy.per_task.to_string()),
    f!(Modules, "autonomy", "per_meeting", "Đề xuất tối đa của giao ban", "", int(0, 20), |c| c.autonomy.per_meeting.to_string()),
    f!(Modules, "autonomy", "max_open", "Số đề xuất chờ tối đa", "Hộp đầy thì bỏ đề xuất mới.", int(1, 200), |c| c.autonomy.max_open.to_string()),
    f!(Modules, "autonomy", "auto_max_tokens", "Trần token để tự duyệt", "Bậc 2: đề xuất nội bộ dưới mức này được tự duyệt.", int(0, 1_000_000_000), |c| c.autonomy.auto_max_tokens.to_string()),
    f!(Modules, "autonomy", "auto_per_week", "Số lần tự duyệt mỗi tuần", "0 = tắt bậc 2.", int(0, 100), |c| c.autonomy.auto_per_week.to_string()),
    f!(Modules, "autonomy", "meeting_on", "Ngày giao ban tuần", "", Kind::Weekday, |c| c.autonomy.meeting_on.clone()),
    f!(Modules, "autonomy", "meeting_at", "Giờ giao ban", "HH:MM. Trống = tắt giao ban.", Kind::Time { empty_ok: true }, |c| c.autonomy.meeting_at.clone()),
    f!(Modules, "autonomy", "meeting_tokens", "Ngân sách task giao ban", "", int(0, 1_000_000_000), |c| c.autonomy.meeting_tokens.to_string()),
    f!(Modules, "office_view", "enabled", "Hiện trang Văn phòng", "", Kind::Bool, |c| b(c.office_view.enabled)),
    f!(Modules, "office_view", "ceo_hours", "Báo tắc khi chờ CEO quá (giờ)", "", int(1, 720), |c| c.office_view.ceo_hours.to_string()),
    f!(Modules, "office_view", "review_pile", "Báo tắc khi số task chờ review từ", "", int(1, 100), |c| c.office_view.review_pile.to_string()),
    f!(Modules, "office_view", "review_hours", "Báo tắc khi chờ review quá (giờ)", "", int(1, 720), |c| c.office_view.review_hours.to_string()),
    f!(Modules, "office_view", "silent_minutes", "Báo lần chạy im lặng quá (phút)", "", int(1, 600), |c| c.office_view.silent_minutes.to_string()),
    f!(Modules, "office_view", "slot_wait_minutes", "Báo việc chờ chỗ chạy quá (phút)", "", int(1, 1440), |c| c.office_view.slot_wait_minutes.to_string()),
    f!(Modules, "checks", "enabled", "Bật luật máy", "Kiểm tra trong agents/kiem-tra.toml chạy trước Reviewer, 0 token.", Kind::Bool, |c| b(c.checks.enabled)),
    f!(Modules, "intake", "enabled", "Bật giao việc bằng trò chuyện", "Tắt = nút Giao việc mở form cũ.", Kind::Bool, |c| b(c.intake.enabled)),
    f!(Modules, "intake", "model", "Model của lượt trò chuyện", "Trống = model của PM.", TEXT_OPT, |c| c.intake.model.clone()),
    f!(Modules, "intake", "max_turns", "Lượt trả lời của PM mỗi hội thoại", "", int(1, 50), |c| c.intake.max_turns.to_string()),
    f!(Modules, "intake", "max_text", "Ký tự tối đa mỗi tin của CEO", "", int(100, 50_000), |c| c.intake.max_text.to_string()),
    f!(Modules, "intake", "history_chars", "Độ dài hội thoại đưa vào prompt (ký tự)", "Dài hơn thì giữ tin đầu và các tin cuối.", int(1000, 200_000), |c| c.intake.history_chars.to_string()),
    f!(Modules, "intake", "timeout_secs", "Hết giờ sau (giây)", "", int(10, 3600), |c| c.intake.timeout_secs.to_string()),
    f!(Modules, "intake", "parallel", "Lượt trò chuyện chạy cùng lúc", "Không tính vào số việc chạy cùng lúc (workers).", int(1, 10), |c| c.intake.parallel.to_string()),
    f!(Modules, "intake", "typing", "Chữ của PM hiện dần", "Chỉ khi PM chạy bằng Claude. Tắt = hiện cả đoạn khi viết xong.", Kind::Bool, |c| b(c.intake.typing)),
    f!(Modules, "codex", "bin", "File chạy Codex", "Biến môi trường VO_CODEX_BIN ghi đè.", TEXT, |c| c.codex.bin.clone()),
    f!(Modules, "codex", "timeout_minutes", "Hết giờ sau (phút)", "", int(1, 600), |c| c.codex.timeout_minutes.to_string()),
    f!(Modules, "codex", "sandbox", "Sandbox", "", Kind::Choice(&["workspace-write", "read-only"]), |c| c.codex.sandbox.clone()),
    f!(Modules, "codex", "room", "Gắn phòng dự án cho Codex", "Bật sau khi đã thử với codex thật.", Kind::Bool, |c| b(c.codex.room)),
    f!(Modules, "antigravity", "bin", "File chạy Antigravity", "Biến môi trường VO_AGY_BIN ghi đè.", TEXT, |c| c.antigravity.bin.clone()),
    f!(Modules, "antigravity", "timeout_minutes", "Hết giờ sau (phút)", "", int(1, 600), |c| c.antigravity.timeout_minutes.to_string()),
    f!(Modules, "antigravity", "mode", "Chế độ", "", Kind::Choice(&["accept-edits", "plan"]), |c| c.antigravity.mode.clone()),
];

pub fn fields(tab: Tab) -> impl Iterator<Item = &'static Field> {
    FIELDS.iter().filter(move |f| f.tab == tab)
}

/// Mã băm nội dung file (ô ẩn `base` của form): lúc lưu mà file đã khác thì từ chối.
pub fn hash(text: &str) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Giá trị ô đã kiểm tra: dạng hiển thị chuẩn (so với [`Field::get`]) và giá trị TOML để ghi.
fn parse(kind: Kind, raw: &str) -> Result<(String, toml_edit::Value), String> {
    let s = raw.trim();
    let int_in = |s: &str, min: i64, max: i64| -> Result<i64, String> {
        let n: i64 = s.replace(['_', ' '], "").parse().map_err(|_| format!("cần 1 số nguyên, không phải \"{s}\""))?;
        if n < min || n > max { Err(format!("cần từ {min} tới {max}")) } else { Ok(n) }
    };
    Ok(match kind {
        Kind::Bool => {
            let v = matches!(s, "true" | "on" | "1");
            (v.to_string(), v.into())
        }
        Kind::Int { min, max } => {
            let n = int_in(s, min, max)?;
            (n.to_string(), n.into())
        }
        Kind::Text { empty_ok } => {
            if s.is_empty() && !empty_ok {
                return Err("không được để trống".into());
            }
            (s.to_string(), s.into())
        }
        Kind::Time { empty_ok } => {
            if s.is_empty() {
                if empty_ok {
                    return Ok((String::new(), "".into()));
                }
                return Err("cần giờ dạng HH:MM".into());
            }
            if s.len() != 5 || chrono::NaiveTime::parse_from_str(s, "%H:%M").is_err() {
                return Err(format!("cần giờ dạng HH:MM (vd 08:30), không phải \"{s}\""));
            }
            (s.to_string(), s.into())
        }
        Kind::Weekday => match WEEKDAYS.iter().find(|d| d.eq_ignore_ascii_case(s)) {
            Some(d) => (d.to_string(), (*d).into()),
            None => return Err(format!("cần 1 trong {}", WEEKDAYS.join(", "))),
        },
        Kind::Choice(opts) => match opts.iter().find(|o| **o == s) {
            Some(o) => (o.to_string(), (*o).into()),
            None => return Err(format!("cần 1 trong {}", opts.join(", "))),
        },
        Kind::StrList | Kind::StrListOpt => {
            let v: Vec<&str> = s.split([',', '\n']).map(str::trim).filter(|x| !x.is_empty()).collect();
            if v.is_empty() && kind == Kind::StrList {
                return Err("cần ít nhất 1 mục".into());
            }
            (v.join(", "), v.iter().copied().collect::<toml_edit::Array>().into())
        }
        Kind::Color => {
            if !crate::web::fmt::is_color(s) {
                return Err(format!("cần màu dạng #RRGGBB (vd #3B5BDB), không phải \"{s}\""));
            }
            (s.to_uppercase(), s.to_uppercase().into())
        }
        Kind::IntList { min, max } => {
            let v = s.split(',').map(str::trim).filter(|x| !x.is_empty()).map(|x| int_in(x, min, max)).collect::<Result<Vec<_>, _>>()?;
            if v.is_empty() {
                return Err("cần ít nhất 1 số".into());
            }
            (join(&v), v.iter().copied().collect::<toml_edit::Array>().into())
        }
        Kind::Workers => {
            if s.eq_ignore_ascii_case("auto") {
                ("auto".into(), "auto".into())
            } else {
                let n = int_in(s, 1, 64).map_err(|_| "cần \"auto\" hoặc 1 số từ 1 tới 64".to_string())?;
                (n.to_string(), n.into())
            }
        }
    })
}

/// 1 khoá đã đổi.
#[derive(Debug, Clone, PartialEq)]
pub struct Diff {
    pub name: String,
    pub old: String,
    pub new: String,
    pub restart: bool,
}

/// Kết quả lưu 1 tab.
#[derive(Debug, Default)]
pub struct Edited {
    /// Văn bản `vo.toml` mới (chỉ có nghĩa khi `diffs` khác rỗng)
    pub text: String,
    pub diffs: Vec<Diff>,
}

/// Đặt `section.key = v` trong văn bản, giữ ghi chú cuối dòng của khoá cũ. Thiếu mục thì thêm mục.
fn set(doc: &mut toml_edit::DocumentMut, section: &str, key: &str, mut v: toml_edit::Value) -> Result<(), String> {
    if doc.get(section).is_none() {
        doc.insert(section, toml_edit::table());
    }
    let tbl = doc[section].as_table_mut().ok_or_else(|| format!("[{section}] trong vo.toml không phải 1 bảng thường"))?;
    match tbl.get_mut(key).and_then(|i| i.as_value_mut()) {
        Some(old) => {
            *v.decor_mut() = old.decor().clone();
            *old = v;
        }
        None => {
            tbl.insert(key, toml_edit::Item::Value(v));
        }
    }
    Ok(())
}

/// Áp các ô của `tab` từ form lên văn bản `text`. Lỗi ô nào thì trả `Err` gồm (tên ô, lỗi); văn bản không đổi.
/// Ô `Bool` không có trong form = `false` (checkbox không tích thì trình duyệt không gửi).
pub fn edit(text: &str, cfg: &Config, tab: Tab, form: &HashMap<String, String>) -> Result<Edited, Vec<(String, String)>> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| vec![(String::new(), format!("vo.toml lỗi cú pháp: {e}"))])?;
    let (mut diffs, mut errs) = (vec![], vec![]);
    for f in fields(tab) {
        let name = f.name();
        let raw = form.get(&name).map(String::as_str).unwrap_or(if f.kind == Kind::Bool { "false" } else { "" });
        match parse(f.kind, raw) {
            Err(e) => errs.push((name, e)),
            Ok((shown, v)) => {
                let old = (f.get)(cfg);
                if shown != old {
                    if let Err(e) = set(&mut doc, f.section, f.key, v) {
                        errs.push((name.clone(), e));
                    }
                    diffs.push(Diff { name, old, new: shown, restart: f.restart });
                }
            }
        }
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    let text = doc.to_string();
    if !diffs.is_empty()
        && let Err(e) = Config::parse(&text)
    {
        return Err(vec![(String::new(), format!("vo.toml mới không đọc được: {e}"))]);
    }
    Ok(Edited { text, diffs })
}

/// Dòng đầu và thân commit cho 1 lần lưu.
pub fn commit_text(diffs: &[Diff], note: &str) -> (String, String) {
    let names: Vec<&str> = diffs.iter().map(|d| d.name.as_str()).collect();
    let subject = if names.len() <= 3 { format!("CEO sửa cài đặt: {}", names.join(", ")) } else { format!("CEO sửa cài đặt: {}, … ({} khoá)", names[..3].join(", "), names.len()) };
    let show = |s: &str| if s.is_empty() { "(trống)".to_string() } else { s.to_string() };
    let mut body: Vec<String> = diffs.iter().map(|d| format!("- {}: {} → {}", d.name, show(&d.old), show(&d.new))).collect();
    let note = note.trim();
    if !note.is_empty() {
        body.push(String::new());
        body.push(note.to_string());
    }
    (subject, body.join("\n"))
}

// ---------- Đợt 2: vai trò, phòng ban (spec mục 4b) ----------

use crate::brain::Brain;
use crate::config::{AgentCfg, DeptCfg, RepoCfg};

/// Loại mục có nhiều bản: `[agents.<tên>]` (vai trò), `[depts.<tên>]` (phòng ban) hoặc `[repos.<tên>]` (repo, Đợt 3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Group {
    Roles,
    Depts,
    Repos,
}

impl Group {
    pub fn parse(s: &str) -> Option<Group> {
        match s {
            "vai-tro" => Some(Group::Roles),
            "phong-ban" => Some(Group::Depts),
            "repo" => Some(Group::Repos),
            _ => None,
        }
    }
    pub fn slug(self) -> &'static str {
        match self {
            Group::Roles => "vai-tro",
            Group::Depts => "phong-ban",
            Group::Repos => "repo",
        }
    }
    /// Mục cha trong vo.toml.
    pub fn section(self) -> &'static str {
        match self {
            Group::Roles => "agents",
            Group::Depts => "depts",
            Group::Repos => "repos",
        }
    }
    pub fn noun(self) -> &'static str {
        match self {
            Group::Roles => "vai trò",
            Group::Depts => "phòng ban",
            Group::Repos => "repo",
        }
    }
    /// File prompt, tương đối từ office/. Repo không có.
    pub fn prompt_file(self, name: &str) -> Option<String> {
        match self {
            Group::Roles => Some(crate::store::role_file(name)),
            Group::Depts => Some(crate::store::dept_file(name)),
            Group::Repos => None,
        }
    }
    /// Có khoá `enabled` (mục mới thêm vào luôn tắt).
    pub fn has_enabled(self) -> bool {
        self != Group::Repos
    }
    /// Tên theo thứ tự hiện.
    pub fn names(self, cfg: &Config) -> Vec<String> {
        match self {
            Group::Roles => cfg.roles_sorted(),
            Group::Depts => cfg.depts_sorted(),
            Group::Repos => cfg.repos.keys().cloned().collect(),
        }
    }
    pub fn has(self, cfg: &Config, name: &str) -> bool {
        match self {
            Group::Roles => cfg.agents.contains_key(name),
            Group::Depts => cfg.depts.contains_key(name),
            Group::Repos => cfg.repos.contains_key(name),
        }
    }
}

/// 1 ô của form vai trò / phòng ban. `optional`: để trống thì xoá khoá khỏi vo.toml (dùng mặc định).
pub struct Item<T: 'static> {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    pub optional: bool,
    pub get: fn(&T) -> String,
}

pub fn brain_str(b: Brain) -> &'static str {
    match b {
        Brain::Claude => "claude",
        Brain::Codex => "codex",
        Brain::Antigravity => "antigravity",
    }
}

const BRAINS: &[&str] = &["claude", "codex", "antigravity"];

macro_rules! it {
    ($key:literal, $label:literal, $help:literal, $kind:expr, $opt:expr, $get:expr) => {
        Item { key: $key, label: $label, help: $help, kind: $kind, optional: $opt, get: $get }
    };
}

fn opt_i64(v: Option<i64>) -> String {
    v.map(|x| x.to_string()).unwrap_or_default()
}

pub const ROLE_ITEMS: &[Item<AgentCfg>] = &[
    it!("enabled", "Đang bật", "Tắt: không giao việc mới cho vai trò này.", Kind::Bool, false, |a| b(a.enabled)),
    it!("label", "Tên hiển thị", "Trống = tên mặc định.", TEXT_OPT, true, |a| a.label.clone()),
    it!("description", "Làm việc gì", "1 câu. PM đọc ở mục Đội hiện có để biết giao việc gì cho vai trò này.", TEXT_OPT, true, |a| a.description.clone()),
    it!("color", "Màu", "#RRGGBB. Trống = màu mặc định.", Kind::Color, true, |a| a.color.clone()),
    it!("order", "Thứ tự", "Số nhỏ đứng trước. Trống = mặc định (pm 10, product 20, cto 30, …; vai trò mới 1000).", int(-100_000, 100_000), true, |a| opt_i64(a.order)),
    it!("model", "Model", "haiku, sonnet, opus hoặc mã đầy đủ. Trống = mặc định của bộ não.", TEXT_OPT, true, |a| a.model.clone()),
    it!("brain", "Bộ não", "CLI chạy vai trò này.", Kind::Choice(BRAINS), false, |a| brain_str(a.brain).into()),
    it!("fallback", "Bộ não dự phòng", "Dùng khi bộ não chính bị giới hạn gói. Trống = chờ hết giới hạn.", Kind::Choice(BRAINS), true, |a| a.fallback.map(brain_str).unwrap_or_default().into()),
    it!("weekly_tokens", "Ngân sách token mỗi tuần", "", int(0, 1_000_000_000_000), false, |a| a.weekly_tokens.to_string()),
    it!("allowed_tools", "Công cụ được dùng", "Cách nhau dấu phẩy, vd Read, Glob, Bash(date:*). Chỉ có tác dụng với công cụ có trong [claude] tools.", Kind::StrList, false, |a| join(&a.allowed_tools)),
    it!("write", "Phạm vi được ghi", "Glob tính từ office/, cách nhau dấu phẩy. <task> = file task đang làm, <outputs> = thư mục output riêng của task.", Kind::StrListOpt, false, |a| join(&a.write)),
];

pub const DEPT_ITEMS: &[Item<DeptCfg>] = &[
    it!("enabled", "Đang bật", "Tắt: không giao việc mới cho phòng này (việc đang chờ duyệt vẫn được duyệt).", Kind::Bool, false, |d| b(d.enabled)),
    it!("label", "Tên hiển thị", "Trống = tên mặc định.", TEXT_OPT, true, |d| d.label.clone()),
    it!("description", "Làm việc gì", "1 câu. PM đọc ở mục Đội hiện có.", TEXT_OPT, true, |d| d.description.clone()),
    it!("color", "Màu", "#RRGGBB. Trống = màu mặc định.", Kind::Color, true, |d| d.color.clone()),
    it!("order", "Thứ tự", "Số nhỏ đứng trước. Trống = mặc định (software 10, …; phòng mới 1000).", int(-100_000, 100_000), true, |d| opt_i64(d.order)),
    it!("weekly_tokens", "Ngân sách token mỗi tuần", "Của cả phòng. 0 = không giới hạn, chỉ thống kê.", int(0, 1_000_000_000_000), false, |d| d.weekly_tokens.to_string()),
];

const APPROVE: &[&str] = &["merge", "pr", "branch"];

pub const REPO_ITEMS: &[Item<RepoCfg>] = &[
    it!("path", "Thư mục repo", "Đã git init, có ít nhất 1 commit. Tuyệt đối, hoặc tính từ office/.", TEXT, false, |r| r.path.clone()),
    it!("base", "Nhánh gốc", "Worktree của task tách từ nhánh này; Duyệt code merge vào đây.", TEXT, false, |r| r.base.clone()),
    it!("test", "Lệnh test", "Chạy trong worktree khi coder chuyển task sang review. Đỏ thì trả lại coder, không tốn lượt Reviewer. Trống = không chạy test.", TEXT_OPT, true, |r| r.test.clone()),
    it!("test_timeout_minutes", "Giới hạn thời gian test (phút)", "", int(1, 1440), false, |r| r.test_timeout_minutes.to_string()),
    it!("allowed_tools", "Công cụ thêm cho người làm", "Cách nhau dấu phẩy, vd Bash(cargo test:*). Cộng thêm vào công cụ của vai trò khi task thuộc repo này.", Kind::StrListOpt, true, |r| join(&r.allowed_tools)),
    it!("remote", "Remote", "Remote để đẩy nhánh khi tạo PR draft.", TEXT, false, |r| r.remote.clone()),
    it!("approve", "Bấm Duyệt code thì", "merge = merge vào nhánh gốc trên máy; pr = đẩy nhánh, mở PR draft; branch = chỉ giữ nhánh. Trống = có remote và gh thì pr, không thì merge.", Kind::Choice(APPROVE), true, |r| r.approve.trim().to_string()),
];

/// Bảng ở `path` (vd `["agents", "pm"]`); thiếu thì tạo (bảng cha tạo dạng ẩn, không có dòng `[agents]` riêng).
fn table_at<'a>(doc: &'a mut toml_edit::DocumentMut, path: &[&str]) -> Result<&'a mut toml_edit::Table, String> {
    let mut t = doc.as_table_mut();
    for (i, k) in path.iter().enumerate() {
        if t.get(k).is_none() {
            let mut n = toml_edit::Table::new();
            n.set_implicit(i + 1 < path.len());
            t.insert(k, toml_edit::Item::Table(n));
        }
        t = t[*k].as_table_mut().ok_or_else(|| format!("[{}] trong vo.toml không phải 1 bảng thường", path[..=i].join(".")))?;
    }
    Ok(t)
}

/// Đặt hoặc xoá (`None`) 1 khoá, giữ ghi chú cuối dòng của khoá cũ.
fn put(t: &mut toml_edit::Table, key: &str, v: Option<toml_edit::Value>) {
    match v {
        None => {
            t.remove(key);
        }
        Some(mut v) => match t.get_mut(key).and_then(|i| i.as_value_mut()) {
            Some(old) => {
                *v.decor_mut() = old.decor().clone();
                *old = v;
            }
            None => {
                t.insert(key, toml_edit::Item::Value(v));
            }
        },
    }
}

fn edit_items<T>(t: &mut toml_edit::Table, prefix: &str, items: &[Item<T>], cur: &T, form: &HashMap<String, String>, diffs: &mut Vec<Diff>, errs: &mut Vec<(String, String)>) {
    for it in items {
        let raw = form.get(it.key).map(String::as_str).unwrap_or(if it.kind == Kind::Bool { "false" } else { "" });
        let old = (it.get)(cur);
        let parsed = if it.optional && raw.trim().is_empty() { Ok((String::new(), None)) } else { parse(it.kind, raw).map(|(s, v)| (s, Some(v))) };
        match parsed {
            Err(e) => errs.push((it.key.to_string(), e)),
            Ok((shown, v)) if shown != old => {
                put(t, it.key, v);
                diffs.push(Diff { name: format!("{prefix}.{}", it.key), old, new: shown, restart: false });
            }
            Ok(_) => {}
        }
    }
}

/// Áp form của 1 vai trò / phòng ban lên văn bản vo.toml. Tên ô = tên khoá (`model`, `write`…).
pub fn edit_entry(text: &str, cfg: &Config, g: Group, name: &str, form: &HashMap<String, String>) -> Result<Edited, Vec<(String, String)>> {
    let one = |e: String| vec![(String::new(), e)];
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| one(format!("vo.toml lỗi cú pháp: {e}")))?;
    let prefix = format!("{}.{name}", g.section());
    let t = table_at(&mut doc, &[g.section(), name]).map_err(one)?;
    let (mut diffs, mut errs) = (vec![], vec![]);
    match g {
        Group::Roles => edit_items(t, &prefix, ROLE_ITEMS, cfg.agents.get(name).ok_or_else(|| one(format!("không có vai trò `{name}`")))?, form, &mut diffs, &mut errs),
        Group::Depts => edit_items(t, &prefix, DEPT_ITEMS, cfg.depts.get(name).ok_or_else(|| one(format!("không có phòng ban `{name}`")))?, form, &mut diffs, &mut errs),
        Group::Repos => edit_items(t, &prefix, REPO_ITEMS, cfg.repos.get(name).ok_or_else(|| one(format!("không có repo `{name}`")))?, form, &mut diffs, &mut errs),
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    let text = doc.to_string();
    if !diffs.is_empty()
        && let Err(e) = Config::parse(&text)
    {
        return Err(one(format!("vo.toml mới không đọc được: {e}")));
    }
    Ok(Edited { text, diffs })
}

/// Tên mới hợp lệ cho 1 vai trò / phòng ban. `file_exists`: đã có file prompt cùng tên.
pub fn check_name(cfg: &Config, g: Group, name: &str, file_exists: bool) -> Result<(), String> {
    let mut c = name.chars();
    let ok = name.len() <= 31 && c.next().is_some_and(|f| f.is_ascii_lowercase()) && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '-' || x == '_');
    if !ok {
        return Err(format!("tên `{name}` cần bắt đầu bằng chữ thường a–z, chỉ gồm a–z, 0–9, - và _, tối đa 31 ký tự"));
    }
    if matches!(name, "ceo" | "system" | "dispatcher" | "all") {
        return Err(format!("`{name}` là tên dành riêng của hệ thống"));
    }
    if g.has(cfg, name) {
        return Err(format!("đã có {} `{name}`", g.noun()));
    }
    if let (true, Some(f)) = (file_exists, g.prompt_file(name)) {
        return Err(format!("đã có file `{f}` (không có trong vo.toml). Xoá hoặc đổi tên file đó trước"));
    }
    Ok(())
}

/// Đẩy mọi bảng có vị trí sau `after` lùi 1 chỗ (để chèn bảng mới ngay sau `after`).
fn bump(t: &mut toml_edit::Table, after: isize) {
    if let Some(p) = t.position()
        && p > after
    {
        t.set_position(Some(p + 1));
    }
    for (_, it) in t.iter_mut() {
        if let Some(c) = it.as_table_mut() {
            bump(c, after);
        }
    }
}

/// Thêm `[<mục>.<name>]`: sao chép từ `copy` (cấu hình, trừ tên hiển thị, màu, thứ tự, mô tả; với repo trừ `path`)
/// hoặc từ mặc định, rồi đặt các khoá trong `init` (giá trị trống thì bỏ qua): `label` cho vai trò / phòng ban, `path` cho repo.
/// Vai trò, phòng ban mới luôn tắt. Đặt ngay sau các mục cùng loại.
pub fn add_entry(text: &str, g: Group, name: &str, copy: Option<&str>, init: &[(&str, &str)]) -> Result<String, String> {
    if g == Group::Repos && !init.iter().any(|(k, v)| *k == "path" && !v.trim().is_empty()) {
        return Err("repo mới cần `path` (thư mục repo)".into());
    }
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| format!("vo.toml lỗi cú pháp: {e}"))?;
    let parent = table_at(&mut doc, &[g.section()])?;
    let mut t = match copy {
        Some(src) => {
            let mut t = parent.get(src).and_then(|i| i.as_table()).cloned().ok_or_else(|| format!("không có {} `{src}` để sao chép", g.noun()))?;
            t.decor_mut().clear();
            for k in ["label", "color", "order", "description", "path"] {
                t.remove(k);
            }
            t
        }
        None => {
            let mut t = toml_edit::Table::new();
            if g.has_enabled() {
                t.insert("enabled", toml_edit::value(false));
            }
            match g {
                Group::Roles => {
                    t.insert("model", toml_edit::value("sonnet"));
                    t.insert("weekly_tokens", toml_edit::value(1_000_000));
                    let tools: toml_edit::Array = ["Read", "Glob", "Grep", "Write", "Edit", "Bash(date:*)", "Bash(wc:*)", "Bash(grep:*)"].iter().copied().collect();
                    t.insert("allowed_tools", toml_edit::value(tools));
                    t.insert("write", toml_edit::value(["<outputs>", "<task>"].iter().copied().collect::<toml_edit::Array>()));
                }
                Group::Depts => {
                    t.insert("weekly_tokens", toml_edit::value(0));
                }
                Group::Repos => {
                    t.insert("path", toml_edit::value(""));
                    t.insert("base", toml_edit::value("main"));
                }
            }
            t
        }
    };
    if g.has_enabled() {
        put(&mut t, "enabled", Some(false.into()));
    }
    for (k, v) in init {
        if !v.trim().is_empty() {
            put(&mut t, k, Some(v.trim().into()));
        }
    }
    let last = parent.iter().filter_map(|(_, i)| i.as_table()?.position()).max();
    t.set_position(None);
    if let Some(p) = last {
        bump(doc.as_table_mut(), p);
        t.set_position(Some(p + 1));
    }
    table_at(&mut doc, &[g.section()])?.insert(name, toml_edit::Item::Table(t));
    let text = doc.to_string();
    Config::parse(&text).map_err(|e| format!("vo.toml mới không đọc được: {e}"))?;
    Ok(text)
}

/// Xoá `[<mục>.<name>]`.
pub fn remove_entry(text: &str, g: Group, name: &str) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| format!("vo.toml lỗi cú pháp: {e}"))?;
    table_at(&mut doc, &[g.section()])?.remove(name).ok_or_else(|| format!("không có {} `{name}`", g.noun()))?;
    let text = doc.to_string();
    Config::parse(&text).map_err(|e| format!("vo.toml mới không đọc được: {e}"))?;
    Ok(text)
}

/// Lý do không xoá được 1 vai trò / phòng ban. Rỗng = xoá được.
pub fn delete_blockers(o: &crate::store::Office, g: Group, name: &str) -> Vec<String> {
    use crate::model::TaskStatus;
    let mut v = vec![];
    if g == Group::Roles && matches!(name, "pm" | "reviewer") {
        v.push(format!("`{name}` là vai trò quy trình cần (lập kế hoạch / chấm bài), không xoá được. Muốn ngừng thì tắt"));
    }
    let open: Vec<&str> = o
        .tasks
        .iter()
        .filter(|t| !matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled))
        .filter(|t| match g {
            Group::Roles => t.owner == name,
            Group::Depts => t.dept == name,
            Group::Repos => t.repo == name,
        })
        .map(|t| t.id.as_str())
        .collect();
    if !open.is_empty() {
        v.push(format!("còn {} việc chưa xong: {}. Xong hoặc huỷ các việc đó trước", open.len(), open.join(", ")));
    }
    v
}

/// Prompt mẫu cho mục mới không sao chép từ đâu.
pub fn prompt_template(g: Group, name: &str, label: &str) -> String {
    let label = if label.trim().is_empty() { name } else { label.trim() };
    match g {
        Group::Roles => format!(
            "# {label}: <mô tả ngắn>\n\n## Kỹ năng\n<Vai trò này làm ra cái gì, tiêu chuẩn chất lượng.>\n\n## Đọc trước khi làm\n- File task được giao\n\n\
             ## Được phép ghi\n- Thư mục riêng của task: `projects/<P>/outputs/<mã task>/`, và các file ghi trong mục `## Output` của task\n\
             - File task được giao: trường `status`, `blocked_reason`, đánh dấu `[x]` ở Acceptance Criteria, thêm dòng mới vào `## Log`\n\n\
             ## KHÔNG được\n- Bịa số liệu. Thiếu thì ghi `[CẦN XÁC NHẬN: ...]`\n- Sửa task khác, `project.md`, `company/`, `agents/`, `memory/`, `knowledge/`\n\n\
             ## Cách làm\n1. Nếu task có `attempts` > 0: đọc kỹ dòng Log `[reviewer]` gần nhất, sửa đúng các điểm bị trả lại trước.\n2. <Các bước.>\n\n\
             ## Tiêu chí duyệt\nReviewer dùng các tiêu chí này cùng với Acceptance Criteria của task:\n- <Tiêu chí.>\n\n\
             ## Khi xong\n1. Viết mục `## Bàn giao` (2–5 gạch đầu dòng: kết quả, giả định, việc còn lại).\n2. Chuyển `status` sang `review`, thêm dòng Log `[{name}]`.\n"
        ),
        Group::Depts => format!(
            "# Phòng {label}\n\n## Phục vụ việc gì\n<Phòng này làm cho ai, việc gì.>\n\n## Mục tiêu & KPI\n- <KPI.>\n\n\
             ## Khán giả & giọng văn\n- <Người đọc, giọng văn.>\n\n## Kiến thức cần đọc\n- `knowledge/products.md`\n\n## Lưu ý riêng\n- <Lưu ý.>\n"
        ),
        Group::Repos => String::new(),
    }
}

// ---------- Đợt 3: luật máy và tài liệu (spec mục 4c.2) ----------

/// Thư mục có tài liệu `.md` CEO sửa được trên web.
pub const DOC_DIRS: [&str; 2] = ["company", "knowledge"];
/// Cỡ tối đa 1 tài liệu `.md`.
pub const DOC_MAX: usize = 256 * 1024;

/// Các file sửa được ở tab Luật & tài liệu, theo thứ tự hiện: luật máy, rồi `company/*.md`, `knowledge/*.md` (đang có).
pub fn doc_files(root: &std::path::Path) -> Vec<String> {
    let mut v = vec![crate::checks::FILE.to_string()];
    for d in DOC_DIRS {
        let mut names: Vec<String> = std::fs::read_dir(root.join(d))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .filter(|n| n.ends_with(".md"))
            .collect();
        names.sort();
        v.extend(names.into_iter().map(|n| format!("{d}/{n}")));
    }
    v
}

/// Lỗi của nội dung mới cho `rel` (rỗng = ghi được).
pub fn check_doc(rel: &str, text: &str, cfg: &Config) -> Vec<String> {
    if rel == crate::checks::FILE {
        return crate::checks::check_text(text, cfg);
    }
    let mut v = vec![];
    if text.trim().is_empty() {
        v.push("nội dung không được để trống".to_string());
    }
    if text.len() > DOC_MAX {
        v.push(format!("file dài {} KB, tối đa {} KB", text.len() / 1024, DOC_MAX / 1024));
    }
    v
}

/// Đường dẫn của tài liệu mới `<dir>/<name>.md` (chưa có).
pub fn new_doc(root: &std::path::Path, dir: &str, name: &str) -> Result<String, String> {
    if !DOC_DIRS.contains(&dir) {
        return Err(format!("chỉ thêm được vào {}", DOC_DIRS.join("/, ") + "/"));
    }
    let name = name.trim().trim_end_matches(".md");
    let ok = !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && !name.starts_with('-');
    if !ok {
        return Err(format!("tên `{name}` chỉ gồm a–z, 0–9 và -, tối đa 40 ký tự"));
    }
    let rel = format!("{dir}/{name}.md");
    if root.join(&rel).exists() {
        return Err(format!("đã có file `{rel}`"));
    }
    Ok(rel)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# đầu file\n[office]\nname = \"VO\"\ntimezone = \"Asia/Ho_Chi_Minh\"\n\n[claude]\nbin = \"claude\"\nmax_turns = 30\ntimeout_minutes = 20\ntools = [\"Read\"]\n\n[budget]\ndaily_tokens = 2_000_000  # ghi chú ngân sách\n\n[dispatcher]\nworkers = \"auto\"          # ghi chú workers\n                          # dòng ghi chú tiếp\nmax_workers = 4\npoll_seconds = 30\nmax_attempts = 2\nrate_limit_pause_minutes = 30\n\n[reports]\ndaily_at = \"18:00\"\nweekly_on = \"Fri\"\nai_comment = false\n\n[agents.pm]\nenabled = true\nweekly_tokens = 1\nallowed_tools = []\nwrite = []\n";

    /// Form có đủ ô của tab, giá trị như hiện tại.
    fn form(cfg: &Config, tab: Tab) -> HashMap<String, String> {
        fields(tab).filter(|f| !(f.kind == Kind::Bool && (f.get)(cfg) == "false")).map(|f| (f.name(), (f.get)(cfg))).collect()
    }

    fn cfg() -> Config {
        Config::parse(TEXT).unwrap()
    }

    #[test]
    fn unchanged_form_changes_nothing() {
        for tab in [Tab::General, Tab::Modules] {
            let e = edit(TEXT, &cfg(), tab, &form(&cfg(), tab)).unwrap();
            assert!(e.diffs.is_empty(), "{tab:?}: {:?}", e.diffs);
        }
    }

    #[test]
    fn change_keeps_comments_and_other_lines() {
        let mut f = form(&cfg(), Tab::General);
        f.insert("dispatcher.workers".into(), "3".into());
        let e = edit(TEXT, &cfg(), Tab::General, &f).unwrap();
        assert_eq!(e.diffs, vec![Diff { name: "dispatcher.workers".into(), old: "auto".into(), new: "3".into(), restart: false }]);
        assert!(e.text.contains("workers = 3          # ghi chú workers\n                          # dòng ghi chú tiếp\n"), "{}", e.text);
        assert!(e.text.contains("daily_tokens = 2_000_000  # ghi chú ngân sách"), "khoá không đổi giữ nguyên cách viết số");
        assert!(e.text.starts_with("# đầu file\n"));
        assert!(e.text.contains("ai_comment = false\n\n[agents.pm]"), "khoá ngoài bảng giữ nguyên");
        assert_eq!(Config::parse(&e.text).unwrap().dispatcher.workers, Workers::Fixed(3));
    }

    #[test]
    fn missing_section_and_key_are_added() {
        let mut f = form(&cfg(), Tab::Modules);
        f.insert("room.enabled".into(), "on".into());
        f.insert("room.standup_at".into(), "".into());
        let e = edit(TEXT, &cfg(), Tab::Modules, &f).unwrap();
        let names: Vec<&str> = e.diffs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["room.enabled", "room.standup_at"]);
        let c = Config::parse(&e.text).unwrap();
        assert!(c.room.enabled);
        assert_eq!(c.room.standup_at, "");
        assert_eq!(c.room.messages_per_thread, 6, "khoá khác của mục mới lấy mặc định");
    }

    #[test]
    fn unchecked_bool_is_false() {
        let t = TEXT.replace("daily_tokens = 2_000_000", "daily_tokens = 2_000_000\ncount_cache_reads = true");
        let c = Config::parse(&t).unwrap();
        let mut f = form(&c, Tab::General);
        f.remove("budget.count_cache_reads");
        let e = edit(&t, &c, Tab::General, &f).unwrap();
        assert_eq!(e.diffs.len(), 1);
        assert!(e.text.contains("count_cache_reads = false"));
    }

    #[test]
    fn bad_inputs_name_the_field() {
        let mut f = form(&cfg(), Tab::General);
        f.insert("dispatcher.workers".into(), "0".into());
        f.insert("reports.daily_at".into(), "25:00".into());
        f.insert("claude.max_turns".into(), "-1".into());
        f.insert("reports.weekly_on".into(), "Thứ 6".into());
        f.insert("dispatcher.transient_backoff_minutes".into(), "1, x".into());
        let errs = edit(TEXT, &cfg(), Tab::General, &f).unwrap_err();
        let names: Vec<&str> = errs.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["claude.max_turns", "dispatcher.workers", "dispatcher.transient_backoff_minutes", "reports.daily_at", "reports.weekly_on"]);
    }

    #[test]
    fn lists_and_normalising() {
        let mut f = form(&cfg(), Tab::General);
        f.insert("claude.tools".into(), " Read , Glob,,".into());
        f.insert("dispatcher.transient_backoff_minutes".into(), "2,10".into());
        f.insert("reports.weekly_on".into(), "mon".into());
        f.insert("budget.daily_tokens".into(), "3_000_000".into());
        let e = edit(TEXT, &cfg(), Tab::General, &f).unwrap();
        let c = Config::parse(&e.text).unwrap();
        assert_eq!(c.claude.tools, ["Read", "Glob"]);
        assert_eq!(c.dispatcher.transient_backoff_minutes, [2, 10]);
        assert_eq!(c.reports.weekly_on, "Mon");
        assert_eq!(c.budget.daily_tokens, 3_000_000);
        let (subject, body) = commit_text(&e.diffs, "thử");
        assert!(subject.starts_with("CEO sửa cài đặt: claude.tools, budget.daily_tokens, dispatcher.transient_backoff_minutes, … (4 khoá)"), "{subject}");
        assert!(body.contains("- claude.tools: Read → Read, Glob") && body.ends_with("\n\nthử"), "{body}");
    }

    #[test]
    fn every_field_reads_real_sample() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample/vo.toml")).unwrap();
        let c = Config::parse(&text).unwrap();
        for tab in [Tab::General, Tab::Modules] {
            assert!(edit(&text, &c, tab, &form(&c, tab)).unwrap().diffs.is_empty(), "{tab:?}");
        }
        for f in FIELDS {
            assert!(!section_title(f.section).is_empty(), "{}", f.name());
        }
    }

    // ---------- Đợt 2 ----------

    const TEAM: &str = "[office]\nname = \"VO\"\ntimezone = \"x\"\n[claude]\nbin = \"claude\"\nmax_turns = 30\ntimeout_minutes = 20\ntools = [\"Read\"]\n[budget]\ndaily_tokens = 1\n[dispatcher]\nworkers = 1\npoll_seconds = 30\nmax_attempts = 2\nrate_limit_pause_minutes = 30\n[reports]\ndaily_at = \"18:00\"\nweekly_on = \"Fri\"\nai_comment = false\n\n# ---- Vai trò ----\n[agents.pm]\nenabled = true\nmodel = \"sonnet\"   # ghi chú model\nweekly_tokens = 1\nallowed_tools = [\"Read\"]\nwrite = [\"inbox/REQ-*.md\"]\n\n[agents.coder]           # người viết code\nenabled = true\nweekly_tokens = 2\nallowed_tools = [\"Read\", \"Edit\"]\nwrite = [\"<outputs>\", \"<task>\"]\nlabel = \"Lập trình\"\n\n# ---- Phòng ban ----\n[depts.software]\nenabled = true\nweekly_tokens = 0\n\n[room]\nenabled = false\n";

    fn entry_form<T>(items: &[Item<T>], cur: &T) -> HashMap<String, String> {
        items.iter().filter(|i| !(i.kind == Kind::Bool && (i.get)(cur) == "false")).map(|i| (i.key.to_string(), (i.get)(cur))).collect()
    }

    #[test]
    fn edit_role_keeps_comments_and_drops_empty_optional() {
        let c = Config::parse(TEAM).unwrap();
        let mut f = entry_form(ROLE_ITEMS, &c.agents["pm"]);
        assert!(edit_entry(TEAM, &c, Group::Roles, "pm", &f).unwrap().diffs.is_empty(), "form không đổi = không có thay đổi");
        f.insert("model".into(), "opus".into());
        f.insert("color".into(), "#3b5bdb".into());
        f.insert("fallback".into(), "codex".into());
        let e = edit_entry(TEAM, &c, Group::Roles, "pm", &f).unwrap();
        assert!(e.text.contains("model = \"opus\"   # ghi chú model"), "{}", e.text);
        let n = Config::parse(&e.text).unwrap();
        assert_eq!((n.agents["pm"].color.as_str(), n.agents["pm"].fallback), ("#3B5BDB", Some(Brain::Codex)));
        // Ô tuỳ chọn để trống = xoá khoá
        let mut f = entry_form(ROLE_ITEMS, &c.agents["coder"]);
        f.insert("label".into(), "".into());
        let e = edit_entry(TEAM, &c, Group::Roles, "coder", &f).unwrap();
        assert_eq!(e.diffs.len(), 1);
        assert!(!e.text.contains("Lập trình") && e.text.contains("[agents.coder]           # người viết code"), "{}", e.text);
        // Ô sai
        let mut f = entry_form(ROLE_ITEMS, &c.agents["pm"]);
        f.insert("color".into(), "xanh".into());
        f.insert("brain".into(), "gpt".into());
        let errs = edit_entry(TEAM, &c, Group::Roles, "pm", &f).unwrap_err();
        assert_eq!(errs.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["color", "brain"]);
    }

    #[test]
    fn every_entry_reads_real_sample() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample/vo.toml")).unwrap();
        let c = Config::parse(&text).unwrap();
        for (name, a) in &c.agents {
            assert!(edit_entry(&text, &c, Group::Roles, name, &entry_form(ROLE_ITEMS, a)).unwrap().diffs.is_empty(), "{name}");
        }
        for (name, d) in &c.depts {
            assert!(edit_entry(&text, &c, Group::Depts, name, &entry_form(DEPT_ITEMS, d)).unwrap().diffs.is_empty(), "{name}");
        }
    }

    #[test]
    fn add_copy_and_remove() {
        let c = Config::parse(TEAM).unwrap();
        let t = add_entry(TEAM, Group::Roles, "tester", Some("coder"), &[("label", "Kiểm thử")]).unwrap();
        let n = Config::parse(&t).unwrap();
        let a = &n.agents["tester"];
        assert!(!a.enabled, "mục mới luôn tắt");
        assert_eq!((a.label.as_str(), a.weekly_tokens, a.write.clone()), ("Kiểm thử", 2, vec!["<outputs>".to_string(), "<task>".into()]));
        let (i_new, i_dept) = (t.find("[agents.tester]").unwrap(), t.find("# ---- Phòng ban ----").unwrap());
        assert!(t.find("[agents.coder]").unwrap() < i_new && i_new < i_dept, "nằm ngay sau các vai trò:\n{t}");
        assert!(!t.contains("[agents.tester]           # người viết code"), "không chép ghi chú tiêu đề");
        let t2 = add_entry(TEAM, Group::Depts, "hr", None, &[]).unwrap();
        let n2 = Config::parse(&t2).unwrap();
        assert!(!n2.depts["hr"].enabled);
        assert!(t2.find("[depts.hr]").unwrap() < t2.find("[room]").unwrap(), "{t2}");
        let back = remove_entry(&t, Group::Roles, "tester").unwrap();
        assert!(!Config::parse(&back).unwrap().agents.contains_key("tester"));
        assert!(remove_entry(TEAM, Group::Roles, "khong-co").is_err());
        assert!(add_entry(TEAM, Group::Roles, "x", Some("khong-co"), &[]).is_err());
        // Tên
        assert!(check_name(&c, Group::Roles, "data-1", false).is_ok());
        for bad in ["Data", "1a", "a b", "ceo", "all", "coder", ""] {
            assert!(check_name(&c, Group::Roles, bad, false).is_err(), "{bad}");
        }
        assert!(check_name(&c, Group::Roles, "moi", true).unwrap_err().contains("đã có file"));
    }

    // ---------- Đợt 3 ----------

    fn with_repo() -> String {
        format!("{TEAM}\n[repos.web]                # repo thử\npath = \"D:/web\"\nbase = \"main\"\ntest = \"npm test\"   # chạy test\ntest_timeout_minutes = 5\nallowed_tools = [\"Bash(npm test:*)\"]\nremote = \"origin\"\n")
    }

    #[test]
    fn edit_repo_and_unchanged_form_changes_nothing() {
        let text = with_repo();
        let c = Config::parse(&text).unwrap();
        let mut f = entry_form(REPO_ITEMS, &c.repos["web"]);
        assert!(edit_entry(&text, &c, Group::Repos, "web", &f).unwrap().diffs.is_empty());
        f.insert("test".into(), "npm run test".into());
        f.insert("approve".into(), "branch".into());
        let e = edit_entry(&text, &c, Group::Repos, "web", &f).unwrap();
        assert_eq!(e.diffs.len(), 2);
        assert!(e.text.contains("test = \"npm run test\"   # chạy test") && e.text.contains("[repos.web]                # repo thử"), "{}", e.text);
        assert_eq!(Config::parse(&e.text).unwrap().repos["web"].approve, "branch");
        // Bắt buộc và khoảng số
        f.insert("path".into(), " ".into());
        f.insert("test_timeout_minutes".into(), "0".into());
        f.insert("approve".into(), "push".into());
        let errs = edit_entry(&text, &c, Group::Repos, "web", &f).unwrap_err();
        assert_eq!(errs.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["path", "test_timeout_minutes", "approve"]);
    }

    #[test]
    fn add_repo_sets_path_without_enabled() {
        let text = with_repo();
        assert!(add_entry(&text, Group::Repos, "api", None, &[("path", " ")]).unwrap_err().contains("path"));
        let t = add_entry(&text, Group::Repos, "api", None, &[("path", "D:/api")]).unwrap();
        let r = &Config::parse(&t).unwrap().repos["api"];
        assert_eq!((r.path.as_str(), r.base.as_str()), ("D:/api", "main"));
        let block = &t[t.find("[repos.api]").unwrap()..];
        assert!(!block.contains("enabled"), "repo không có enabled:\n{block}");
        // Sao chép: lấy cấu hình, không lấy path
        let t = add_entry(&text, Group::Repos, "web2", Some("web"), &[("path", "D:/web2")]).unwrap();
        let r = &Config::parse(&t).unwrap().repos["web2"];
        assert_eq!((r.path.as_str(), r.test.as_str(), r.test_timeout_minutes), ("D:/web2", "npm test", 5));
        let c = Config::parse(&text).unwrap();
        assert!(check_name(&c, Group::Repos, "web", false).is_err());
        assert!(check_name(&c, Group::Repos, "api", true).is_ok(), "repo không có file prompt");
    }

    #[test]
    fn rules_file_checked_before_saving() {
        let c = Config::parse(TEAM).unwrap();
        let rel = crate::checks::FILE;
        assert!(check_doc(rel, "", &c).is_empty(), "file rỗng = không có luật");
        assert!(check_doc(rel, "[[luat]]\nma = \"K-001\"\nvai_tro = [\"coder\"]\nloai = \"so_tu\"\n", &c).is_empty());
        assert!(check_doc(rel, "[[luat]\nma = 1", &c)[0].contains("TOML"));
        let p = check_doc(rel, "[[luat]]\nma = \"K-1\"\nloai = \"so_tu\"\n[[luat]]\nma = \"K-002\"\nloai = \"la\"\n[[luat]]\nma = \"K-003\"\nloai = \"co_file\"\n", &c);
        assert_eq!(p.len(), 3, "{p:?}");
        let p = check_doc(rel, "[[luat]]\nma = \"K-001\"\nvai_tro = [\"nguoi-la\"]\nphong = [\"software\", \"hr\"]\nloai = \"so_tu\"\n", &c);
        assert!(p.len() == 2 && p[0].contains("nguoi-la") && p[1].contains("hr"), "{p:?}");
        // Tài liệu .md
        assert!(check_doc("knowledge/a.md", "# A\n", &c).is_empty());
        assert!(!check_doc("knowledge/a.md", " \n", &c).is_empty());
        assert!(!check_doc("knowledge/a.md", &"x".repeat(DOC_MAX + 1), &c).is_empty());
    }

    #[test]
    fn doc_list_and_new_names() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        for f in ["knowledge/b.md", "knowledge/a.md", "company/goals.md", "company/ghi-chu.txt"] {
            std::fs::create_dir_all(r.join(f).parent().unwrap()).unwrap();
            std::fs::write(r.join(f), "x").unwrap();
        }
        assert_eq!(doc_files(r), ["agents/kiem-tra.toml", "company/goals.md", "knowledge/a.md", "knowledge/b.md"]);
        assert_eq!(new_doc(r, "knowledge", "bang-gia").unwrap(), "knowledge/bang-gia.md");
        assert_eq!(new_doc(r, "company", "moi.md").unwrap(), "company/moi.md");
        for (d, n) in [("knowledge", "a"), ("agents", "x"), ("..", "x"), ("knowledge", "../x"), ("knowledge", "Bang Gia"), ("knowledge", ""), ("knowledge", "-x")] {
            assert!(new_doc(r, d, n).is_err(), "{d}/{n}");
        }
    }
}
