//! Định dạng hiển thị: số token, trạng thái, tên agent, Markdown.

use pulldown_cmark::{Event, Options, Parser, html};
use std::collections::{BTreeMap, HashSet};
use std::sync::{Mutex, RwLock};

/// G16: tên và màu hiển thị lấy từ `vo.toml` (`label`, `color` của `[agents.*]`, `[depts.*]`). Dựng lại mỗi lần
/// `AppState::refresh`. Rỗng = dùng bảng mặc định trong [`agent`], [`dept_label`].
#[derive(Default)]
struct Display {
    agents: BTreeMap<String, (String, &'static str)>,
    depts: BTreeMap<String, (String, &'static str)>,
}

static DISPLAY: RwLock<Option<Display>> = RwLock::new(None);
/// Màu đã dùng (giữ suốt đời tiến trình để trả `&'static str`; số màu khác nhau thì ít).
static COLORS: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

fn intern(c: &str) -> &'static str {
    let mut g = COLORS.lock().unwrap();
    let set = g.get_or_insert_with(HashSet::new);
    if let Some(x) = set.get(c) {
        return x;
    }
    let x: &'static str = Box::leak(c.to_string().into_boxed_str());
    set.insert(x);
    x
}

/// Màu hợp lệ `#RRGGBB`.
pub fn is_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Nạp tên/màu từ cấu hình (G16). `None` = bỏ, dùng bảng mặc định.
pub fn set_display(cfg: Option<&crate::config::Config>) {
    let d = cfg.map(|c| {
        let pick = |label: &str, color: &str| (label.trim().to_string(), if is_color(color) { intern(color) } else { "" });
        Display {
            agents: c.agents.iter().map(|(k, a)| (k.clone(), pick(&a.label, &a.color))).collect(),
            depts: c.depts.iter().map(|(k, d)| (k.clone(), pick(&d.label, &d.color))).collect(),
        }
    });
    *DISPLAY.write().unwrap() = d;
}

/// (tên, màu) đặt trong vo.toml cho `name`: vai trò trước, rồi phòng ban. Rỗng = chưa đặt.
fn custom(name: &str, dept_first: bool) -> (String, &'static str) {
    let g = DISPLAY.read().unwrap();
    let Some(d) = g.as_ref() else { return (String::new(), "") };
    let (a, b) = if dept_first { (&d.depts, &d.agents) } else { (&d.agents, &d.depts) };
    let x = a.get(name).cloned().unwrap_or_default();
    let y = b.get(name).cloned().unwrap_or_default();
    (if x.0.is_empty() { y.0 } else { x.0 }, if x.1.is_empty() { y.1 } else { x.1 })
}

/// 1_180_000 → "1,18M"; 612_000 → "612K"; 950 → "950".
pub fn tok(n: i64) -> String {
    let n = n.max(0) as f64;
    let s = if n >= 1_000_000.0 {
        format!("{:.2}M", n / 1_000_000.0)
    } else if n >= 10_000.0 {
        format!("{:.0}K", n / 1000.0)
    } else if n >= 1000.0 {
        format!("{:.1}K", n / 1000.0)
    } else {
        format!("{n:.0}")
    };
    s.replace('.', ",")
}

pub fn usd(x: f64) -> String {
    format!("${x:.2}").replace('.', ",")
}

/// 64_000 ms → "1 phút 4 giây"; 38_000 → "38 giây".
pub fn dur(ms: i64) -> String {
    let s = ms / 1000;
    if s >= 60 {
        format!("{} phút {} giây", s / 60, s % 60)
    } else {
        format!("{s} giây")
    }
}

pub fn pct(part: i64, total: i64) -> i64 {
    if total <= 0 { 0 } else { (part * 100 / total).clamp(0, 100) }
}

/// Nhãn tiếng Việt + lớp CSS cho trạng thái task / dự án / yêu cầu / lần chạy.
pub fn status(s: &str) -> (&'static str, &'static str) {
    match s {
        "todo" => ("Cần làm", "st-todo"),
        "doing" => ("Đang làm", "st-doing"),
        "waiting" => ("Chờ đồng nghiệp", "st-review"),
        "review" => ("Chờ kiểm duyệt", "st-review"),
        "done" => ("Hoàn thành", "st-done"),
        "blocked" => ("Bị chặn", "st-blocked"),
        "cancelled" => ("Đã huỷ", "st-todo"),
        "proposed" => ("Chờ duyệt", "st-review"),
        "active" => ("Đang chạy", "st-doing"),
        "new" => ("Mới", "st-todo"),
        "planning" => ("Đang lập kế hoạch", "st-doing"),
        "awaiting_approval" => ("Chờ duyệt", "st-review"),
        "approved" => ("Đã duyệt", "st-doing"),
        "rejected" => ("Từ chối", "st-blocked"),
        "ok" => ("Thành công", "st-done"),
        "error" => ("Lỗi", "st-blocked"),
        "timeout" => ("Quá giờ", "st-blocked"),
        "killed" => ("Bị dừng", "st-blocked"),
        "rate_limited" => ("Hết lượt gói", "st-review"),
        "max_turns" => ("Hết lượt", "st-review"),
        "transient" => ("Lỗi tạm (mạng)", "st-review"),
        _ => ("?", "st-todo"),
    }
}

pub fn priority(p: &str) -> (&'static str, &'static str) {
    match p {
        "urgent" => ("Khẩn", "pr-urgent"),
        "high" => ("Cao", "pr-high"),
        "medium" => ("Vừa", "pr-medium"),
        "low" => ("Thấp", "pr-low"),
        _ => ("?", "pr-low"),
    }
}

pub fn priority_rank(p: &str) -> u8 {
    match p {
        "urgent" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

/// Tên hiển thị, chữ viết tắt, màu của agent.
pub fn agent(name: &str) -> (String, String, &'static str) {
    let (label, color) = match name {
        "pm" => ("PM", "#3B5BDB"),
        "cto" => ("CTO", "#344054"),
        "tester" => ("Tester", "#DC6803"),
        "coder" => ("Coder", "#0E7C86"),
        "writer" => ("Writer", "#C4320A"),
        "analyst" => ("Analyst", "#027A48"),
        "product" => ("Product", "#3B5BDB"),
        "researcher" => ("Researcher", "#B54708"),
        "designer" => ("Designer", "#C11574"),
        "producer" => ("Producer", "#5925DC"),
        "engineering" => ("Engineering", "#0E7C86"),
        "software" => ("Software", "#0E7C86"),
        "facebook" => ("Facebook", "#1570EF"),
        "youtube" => ("YouTube", "#D92D20"),
        "marketing" => ("Marketing", "#C4320A"),
        "reviewer" => ("Reviewer", "#6941C6"),
        "finance" => ("Finance", "#027A48"),
        "sales" => ("Sales", "#B42318"),
        "dispatcher" => ("Điều phối", "#475467"),
        "ceo" => ("CEO", "#101828"),
        "" => ("—", "#98A2B3"),
        _ => ("", "#667085"),
    };
    let (my_label, my_color) = custom(name, false);
    let color = if my_color.is_empty() { color } else { my_color };
    let label = if !my_label.is_empty() {
        my_label
    } else if label.is_empty() {
        let mut c = name.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    } else {
        label.to_string()
    };
    let ini: String = if (name == "pm" || name == "ceo") && label.chars().count() <= 3 {
        label.clone()
    } else {
        label.chars().take(2).collect::<String>().to_uppercase()
    };
    (label, ini, color)
}

pub fn agent_label(name: &str) -> String {
    agent(name).0
}

/// Tên phòng ban để hiển thị. Rỗng (task không ghi `dept`) → "".
pub fn dept_label(name: &str) -> String {
    let (my, _) = if name.is_empty() { (String::new(), "") } else { custom(name, true) };
    if !my.is_empty() {
        return my;
    }
    match name {
        "" => String::new(),
        "engineering" => "Kỹ thuật".into(),
        "software" => "Phần mềm".into(),
        "facebook" => "Facebook".into(),
        "youtube" => "YouTube".into(),
        "marketing" => "Marketing".into(),
        "sales" => "Kinh doanh".into(),
        "finance" => "Tài chính".into(),
        _ => {
            let mut c = name.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

/// "2026-12-03" → "03/12/2026"; rỗng → "".
pub fn date_vn(d: &str) -> String {
    match chrono::NaiveDate::parse_from_str(d.get(..10).unwrap_or(d), "%Y-%m-%d") {
        Ok(x) => x.format("%d/%m/%Y").to_string(),
        Err(_) => d.to_string(),
    }
}

/// "2026-12-03T14:11:01" hoặc "2026-12-03 14:11" → "14:11".
pub fn hhmm(ts: &str) -> String {
    ts.get(11..16).unwrap_or("").to_string()
}

pub fn weekday_vn(d: chrono::NaiveDate) -> &'static str {
    use chrono::Datelike;
    ["Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật"][d.weekday().num_days_from_monday() as usize]
}

/// Markdown → HTML. HTML có sẵn trong file bị hiện ra dạng chữ (file do agent viết, không tin được).
pub fn markdown(md: &str) -> String {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let events = Parser::new_ext(md, opts).map(|e| match e {
        Event::Html(t) | Event::InlineHtml(t) => Event::Text(t),
        other => other,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

/// Chia thân Markdown theo tiêu đề `## `: [(tiêu đề, nội dung)]. Phần trước tiêu đề đầu tiên có tiêu đề rỗng.
pub fn split_sections(body: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![(String::new(), String::new())];
    for line in body.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            out.push((h.trim().to_string(), String::new()));
        } else {
            let last = out.last_mut().unwrap();
            last.1.push_str(line);
            last.1.push('\n');
        }
    }
    out.retain(|(h, b)| !h.is_empty() || !b.trim().is_empty());
    out
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(tok(1_180_000), "1,18M");
        assert_eq!(tok(612_400), "612K");
        assert_eq!(tok(1_460), "1,5K");
        assert_eq!(tok(950), "950");
        assert_eq!(dur(64_000), "1 phút 4 giây");
        assert_eq!(pct(1, 3), 33);
    }

    #[test]
    fn markdown_escapes_html() {
        let h = markdown("**đậm** <script>alert(1)</script>\n\n- [x] xong");
        assert!(h.contains("<strong>đậm</strong>"));
        assert!(!h.contains("<script>"));
        assert!(h.contains("checkbox"));
    }

    #[test]
    fn sections() {
        let s = split_sections("## Mô tả\nA\n## Log\n- x\n");
        assert_eq!(s, vec![("Mô tả".into(), "A\n".into()), ("Log".into(), "- x\n".into())]);
    }
}
