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
    /// Chuỗi, cách nhau dấu phẩy
    StrList,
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
fn parse(f: &Field, raw: &str) -> Result<(String, toml_edit::Value), String> {
    let s = raw.trim();
    let int_in = |s: &str, min: i64, max: i64| -> Result<i64, String> {
        let n: i64 = s.replace(['_', ' '], "").parse().map_err(|_| format!("cần 1 số nguyên, không phải \"{s}\""))?;
        if n < min || n > max { Err(format!("cần từ {min} tới {max}")) } else { Ok(n) }
    };
    Ok(match f.kind {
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
        Kind::StrList => {
            let v: Vec<&str> = s.split(',').map(str::trim).filter(|x| !x.is_empty()).collect();
            if v.is_empty() {
                return Err("cần ít nhất 1 mục".into());
            }
            (v.join(", "), v.iter().copied().collect::<toml_edit::Array>().into())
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
        match parse(f, raw) {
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
}
