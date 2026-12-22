//! Báo cáo ngày / tuần (G7.1, G7.2): Rust tổng hợp số liệu từ file, không dùng AI, không tốn token.
//!
//! - Ngày: `reports/daily/YYYY-MM-DD.md`, tự viết sau giờ `[reports] daily_at` (mặc định 18:00).
//! - Tuần: `reports/weekly/YYYY-Www.md` (tuần ISO, thứ Hai → Chủ nhật), tự viết vào `[reports] weekly_on`.
//! - Mở app muộn: viết bù báo cáo hôm qua và báo cáo tuần trước nếu còn thiếu và có hoạt động.
//!
//! Đã có file (ví dụ CEO chạy `/report`) thì không tự ghi đè. Lệnh `vo report` thì luôn ghi đè.

use crate::config::Config;
use crate::dispatcher;
use crate::metrics;
use crate::model::{LogEntry, RequestStatus, TaskStatus};
use crate::runner::counted;
use crate::store::{Office, write_atomic};
use anyhow::Result;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Daily,
    Weekly,
}

/// Đường dẫn (từ office/) của báo cáo chứa ngày `d`.
pub fn path(kind: Kind, d: NaiveDate) -> String {
    match kind {
        Kind::Daily => format!("reports/daily/{}.md", d.format("%Y-%m-%d")),
        Kind::Weekly => {
            let w = d.iso_week();
            format!("reports/weekly/{}-W{:02}.md", w.year(), w.week())
        }
    }
}

fn day(ts: &str) -> &str {
    ts.get(..10).unwrap_or("")
}

fn monday(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

fn fmt_n(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// USD 2 chữ số thập phân, kiểu Việt Nam: `1.234,50`.
fn fmt_usd(x: f64) -> String {
    let cents = (x.max(0.0) * 100.0).round() as u64;
    format!("{},{:02}", fmt_n(cents / 100), cents % 100)
}

/// Agent của từng lần chạy. Lần chạy G1 (chỉ có `.log`) thì lấy vai trò đầu tiên ghi mã RUN đó vào Log.
pub(crate) fn run_agents(o: &Office) -> HashMap<String, String> {
    let mut m: HashMap<String, String> = o.runs.iter().filter(|r| !r.agent.is_empty()).map(|r| (r.id.clone(), r.agent.clone())).collect();
    let mut logs: Vec<&LogEntry> = o.tasks.iter().flat_map(|t| &t.log).chain(o.requests.iter().flat_map(|r| &r.log)).collect();
    logs.sort_by(|a, b| a.ts.cmp(&b.ts));
    for r in o.runs.iter().filter(|r| r.agent.is_empty()) {
        if let Some(e) = logs.iter().find(|e| !matches!(e.actor.as_str(), "dispatcher" | "ceo" | "system") && e.message.contains(&r.id)) {
            m.insert(r.id.clone(), e.actor.clone());
        }
    }
    m
}

/// Bài học trong `memory/lessons.md`: (mã, ngày, nhãn, nội dung "Bài học").
pub fn lessons(root: &Path) -> Vec<(String, String, String, String)> {
    let text = std::fs::read_to_string(root.join("memory/lessons.md")).unwrap_or_default();
    let mut out: Vec<(String, String, String, String)> = vec![];
    for l in text.lines() {
        if let Some(h) = l.strip_prefix("## LES-") {
            let parts: Vec<&str> = h.split('·').map(str::trim).collect();
            out.push((format!("LES-{}", parts[0]), parts.get(1).unwrap_or(&"").to_string(), parts.get(2).unwrap_or(&"").to_string(), String::new()));
        } else if let (Some(last), Some(b)) = (out.last_mut(), l.trim_start().strip_prefix("- Bài học:")) {
            last.3 = b.trim().to_string();
        }
    }
    out
}

/// Số liệu của 1 khoảng ngày [from, to].
#[derive(Default)]
struct Stats {
    done: Vec<String>,
    returned: Vec<String>,
    new_tasks: usize,
    new_reqs: usize,
    runs: usize,
    runs_bad: BTreeMap<String, usize>,
    /// agent → (số lần chạy, token tính ngân sách, token đọc cache)
    agents: BTreeMap<String, (usize, u64, u64)>,
    tokens: u64,
    cache_reads: u64,
    /// Tổng `cost_usd_equivalent` (giá API quy đổi do CLI báo; Codex, Antigravity không báo = 0)
    cost_usd: f64,
    lessons: Vec<String>,
}

fn stats(o: &Office, cfg: &Config, from: NaiveDate, to: NaiveDate) -> Stats {
    let (f, t) = (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string());
    let inr = |d: &str| d >= f.as_str() && d <= t.as_str();
    let mut s = Stats::default();
    for task in &o.tasks {
        if task.status == TaskStatus::Done && task.log.last().is_some_and(|e| inr(day(&e.ts))) {
            s.done.push(format!("{} · {} · {}", task.id, task.title, task.owner));
        }
        for _ in task.log.iter().filter(|e| e.actor == "reviewer" && inr(day(&e.ts)) && e.message.starts_with("Trả lại")) {
            s.returned.push(task.id.clone());
        }
        if inr(&task.created) {
            s.new_tasks += 1;
        }
    }
    s.new_reqs = o.requests.iter().filter(|r| inr(&r.created)).count();
    let who = run_agents(o);
    for r in o.runs.iter().filter(|r| inr(day(&r.started))) {
        s.runs += 1;
        if r.exit != "ok" {
            *s.runs_bad.entry(r.exit.clone()).or_default() += 1;
        }
        let c = counted(r, cfg.budget.count_cache_reads);
        let a = who.get(&r.id).cloned().unwrap_or_else(|| "(chưa rõ)".into());
        let e = s.agents.entry(a).or_default();
        e.0 += 1;
        e.1 += c;
        e.2 += r.cache_read_tokens;
        s.tokens += c;
        s.cache_reads += r.cache_read_tokens;
        s.cost_usd += r.cost_usd_equivalent;
    }
    s.lessons = lessons(&o.root)
        .into_iter()
        .filter(|l| inr(&l.1))
        .map(|(id, _, tags, b)| format!("{id} {tags}: {}", if b.is_empty() { "(xem memory/lessons.md)".into() } else { b }))
        .collect();
    s
}

fn list(out: &mut String, items: &[String]) {
    if items.is_empty() {
        out.push_str("- Không có\n");
    }
    for i in items {
        let _ = writeln!(out, "- {i}");
    }
}

/// Mục "Cần CEO xử lý": REQ chờ duyệt, task bị chặn, lỗi dữ liệu.
fn ceo_section(o: &Office, out: &mut String) {
    let mut v: Vec<String> = o
        .requests
        .iter()
        .filter(|r| r.status == RequestStatus::AwaitingApproval)
        .map(|r| format!("{} · {}: chờ duyệt kế hoạch {}", r.id, r.title, r.project))
        .collect();
    v.extend(o.tasks.iter().filter(|t| t.status == TaskStatus::Blocked).map(|t| format!("{} · {}: bị chặn. {}", t.id, t.title, t.blocked_reason)));
    let errors = o.issues.iter().filter(|i| i.level == crate::model::Level::Error).count();
    if errors > 0 {
        v.push(format!("{errors} lỗi dữ liệu (xem trang Cần duyệt hoặc chạy `vo validate`)"));
    }
    out.push_str("## Cần CEO xử lý\n");
    list(out, &v);
}

fn projects_section(o: &Office, out: &mut String) {
    out.push_str("\n## Dự án đang mở\n");
    let open: Vec<_> = o.projects.iter().filter(|p| matches!(p.status, crate::model::ProjectStatus::Active | crate::model::ProjectStatus::Proposed)).collect();
    if open.is_empty() {
        out.push_str("- Không có\n");
        return;
    }
    out.push_str("| Dự án | Trạng thái | Xong/Tổng | Bị chặn | Hạn |\n|---|---|---|---|---|\n");
    for p in open {
        let ts: Vec<_> = o.tasks.iter().filter(|t| t.project == p.id && t.status != TaskStatus::Cancelled).collect();
        let done = ts.iter().filter(|t| t.status == TaskStatus::Done).count();
        let blocked = ts.iter().filter(|t| t.status == TaskStatus::Blocked).count();
        let _ = writeln!(out, "| {} · {} | {} | {done}/{} | {blocked} | {} |", p.id, p.title, p.status.as_str(), ts.len(), if p.deadline.is_empty() { "—" } else { &p.deadline });
    }
}

fn agents_table(s: &Stats, cfg: &Config, week: Option<&Stats>, out: &mut String) {
    if s.agents.is_empty() {
        out.push_str("- Chưa có lần chạy nào\n");
        return;
    }
    let weekly = week.is_some();
    out.push_str(if weekly { "| Vai trò | Lần chạy | Token | Đọc cache | Tuần này / ngân sách tuần |\n|---|---|---|---|---|\n" } else { "| Vai trò | Lần chạy | Token | Đọc cache |\n|---|---|---|---|\n" });
    for (a, (n, c, cr)) in &s.agents {
        let _ = write!(out, "| {a} | {n} | {} | {} |", fmt_n(*c), fmt_n(*cr));
        if let Some(w) = week {
            let used = w.agents.get(a).map_or(0, |x| x.1);
            match cfg.agents.get(a).map(|x| x.weekly_tokens).filter(|x| *x > 0) {
                Some(lim) => {
                    let _ = write!(out, " {} / {} ({}%) |", fmt_n(used), fmt_n(lim), used * 100 / lim);
                }
                None => out.push_str(" — |"),
            }
        }
        out.push('\n');
    }
}

/// G15 bước A: bảng "Chất lượng theo vai trò", 28 ngày kết thúc ở `to` (DEC-0052).
fn quality_table(o: &Office, cfg: &Config, to: NaiveDate, out: &mut String) {
    let (from, to) = metrics::window(to);
    let _ = writeln!(out, "\n## Chất lượng theo vai trò ({} ngày: {} → {})\n", metrics::WINDOW_DAYS, from.format("%d/%m"), to.format("%d/%m/%Y"));
    let rows = metrics::role_quality(o, cfg, from, to);
    if rows.is_empty() {
        out.push_str("- Chưa có task xong hay lần chạy nào\n");
        return;
    }
    out.push_str("| Vai trò | Task xong | Đạt ngay lần đầu | Trả lại | Token / task xong | Chi phí / task xong (USD) | Lần chạy |\n|---|---|---|---|---|---|---|\n");
    for (role, q) in &rows {
        let pass = match q.first_pass_pct() {
            Some(p) => format!("{}/{} ({p}%){}", q.first_pass, q.done.len(), if q.few_data() { " (ít dữ liệu)" } else { "" }),
            None => "—".into(),
        };
        let ret: Vec<String> = q.returns.iter().map(|(src, (n, ids))| format!("{src} {n} ({})", ids.join(", "))).collect();
        let mut bad = vec![];
        for (n, what) in [(q.runs_bad, "lỗi"), (q.runs_reverted, "bị hoàn tác"), (q.runs_denied, "bị từ chối công cụ")] {
            if n > 0 {
                bad.push(format!("{n} {what}"));
            }
        }
        let _ = writeln!(
            out,
            "| {role} | {} | {pass} | {} | {} | {} | {}{} |",
            q.done.len(),
            if ret.is_empty() { "—".into() } else { ret.join("; ") },
            q.tokens_per_done().map_or("—".into(), fmt_n),
            q.cost_per_done().map_or("—".into(), fmt_usd),
            q.runs,
            if bad.is_empty() { String::new() } else { format!(" ({})", bad.join(", ")) }
        );
    }
    out.push_str(
        "\n> Đạt ngay lần đầu: task xong mà Log chưa từng bị trả lại (`[reviewer] Trả lại`, `Test đỏ`, `Kiểm tra máy`). Trả lại: mọi lần trả lại trong khoảng, luật máy tách theo mã luật, \
         kể cả task chưa xong. Token và chi phí: mọi lần chạy của task xong (người làm, Reviewer…). Lần chạy: của chính vai trò, bắt đầu trong khoảng.\n",
    );
}

fn runs_line(s: &Stats) -> String {
    let bad: Vec<String> = s.runs_bad.iter().map(|(k, v)| format!("{v} {k}")).collect();
    if bad.is_empty() { format!("{}", s.runs) } else { format!("{} (không ổn: {})", s.runs, bad.join(", ")) }
}

/// G9.5: "Phòng: N tin, M chủ đề mới, K chờ CEO, X task phát sinh" trong khoảng ngày (K tính tại lúc viết).
pub fn room_line(o: &Office, from: NaiveDate, to: NaiveDate) -> String {
    let (f, t) = (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string());
    let inr = |ts: &str| { let d = day(ts); d >= f.as_str() && d <= t.as_str() };
    let n = o.messages.iter().filter(|m| inr(&m.ts)).count();
    let ths = crate::room::threads(o);
    let opened = ths.iter().filter(|th| inr(&th.opened)).count();
    let ceo = ths.iter().filter(|th| !th.closed && th.waiting_on.iter().any(|w| w == "ceo")).count();
    let spawned: usize = o.messages.iter().filter(|m| inr(&m.ts)).map(|m| m.new_tasks.len()).sum();
    format!("Phòng: {n} tin, {opened} chủ đề mới, {ceo} chờ CEO, {spawned} task phát sinh")
}

fn header(out: &mut String, title: &str, now: NaiveDateTime, cfg: &Config) {
    let _ = writeln!(out, "# {title}\n");
    let _ = writeln!(
        out,
        "> Hệ thống tự tổng hợp lúc {} từ file trong office/ (không dùng AI). Token tính {}.\n",
        now.format("%Y-%m-%d %H:%M"),
        if cfg.budget.count_cache_reads { "cả token đọc cache" } else { "token mới (không tính đọc cache)" }
    );
}

/// Nội dung báo cáo ngày `d`.
pub fn daily(o: &Office, cfg: &Config, d: NaiveDate, now: NaiveDateTime) -> String {
    let s = stats(o, cfg, d, d);
    let w = stats(o, cfg, monday(d), d);
    let mut out = String::new();
    header(&mut out, &format!("Báo cáo ngày {}", d.format("%Y-%m-%d")), now, cfg);
    ceo_section(o, &mut out);

    out.push_str("\n## Trong ngày\n");
    let _ = writeln!(out, "- Task xong: {}", s.done.len());
    for t in &s.done {
        let _ = writeln!(out, "  - {t}");
    }
    let _ = writeln!(out, "- Task bị trả lại: {}{}", s.returned.len(), if s.returned.is_empty() { String::new() } else { format!(" ({})", s.returned.join(", ")) });
    let _ = writeln!(out, "- Task mới tạo: {}", s.new_tasks);
    let _ = writeln!(out, "- Yêu cầu mới: {}", s.new_reqs);
    let _ = writeln!(out, "- Lần chạy agent: {}", runs_line(&s));
    let _ = writeln!(out, "- {}", room_line(o, d, d));

    projects_section(o, &mut out);

    out.push_str("\n## Hàng đợi\n");
    let doing: Vec<String> = o.tasks.iter().filter(|t| t.status == TaskStatus::Doing).map(|t| format!("{} ({})", t.id, t.owner)).collect();
    let _ = writeln!(out, "- Đang làm: {}", if doing.is_empty() { "Không có".into() } else { doing.join(", ") });
    let q = dispatcher::queue(o, cfg, now, &[]);
    let ready: Vec<String> = q.iter().filter(|i| i.ready()).take(5).map(|i| format!("{} {} ({})", i.cmd.label(), i.target, i.agent)).collect();
    let _ = writeln!(out, "- Sắp chạy: {}", if ready.is_empty() { "Không có".into() } else { ready.join(" → ") });
    let waiting: Vec<&dispatcher::Item> = q.iter().filter(|i| !i.ready()).collect();
    let _ = writeln!(out, "- Đang chờ: {}", waiting.len());
    for i in waiting.iter().take(5) {
        let _ = writeln!(out, "  - {}: {}", i.target, i.wait.as_deref().unwrap_or(""));
    }

    out.push_str("\n## Token\n");
    let lim = cfg.budget.daily_tokens;
    let _ = writeln!(
        out,
        "- Hôm nay: **{}**{} · đọc cache {}\n",
        fmt_n(s.tokens),
        if lim > 0 { format!(" / {} ({}%)", fmt_n(lim), s.tokens * 100 / lim) } else { String::new() },
        fmt_n(s.cache_reads)
    );
    agents_table(&s, cfg, Some(&w), &mut out);

    out.push_str("\n## Bài học mới\n");
    list(&mut out, &s.lessons);
    out
}

/// Nội dung báo cáo tuần chứa ngày `d` (thứ Hai → `d`), so với cả tuần trước.
pub fn weekly(o: &Office, cfg: &Config, d: NaiveDate, now: NaiveDateTime) -> String {
    let from = monday(d);
    let end = from + Duration::days(6);
    let s = stats(o, cfg, from, d.min(end));
    let p = stats(o, cfg, from - Duration::days(7), from - Duration::days(1));
    let w = d.iso_week();
    let mut out = String::new();
    header(&mut out, &format!("Báo cáo tuần {}-W{:02} ({} → {})", w.year(), w.week(), from.format("%d/%m"), end.format("%d/%m/%Y")), now, cfg);
    ceo_section(o, &mut out);

    out.push_str("\n## So với tuần trước\n| Chỉ số | Tuần này | Tuần trước | Thay đổi |\n|---|---|---|---|\n");
    let row = |out: &mut String, name: &str, a: u64, b: u64, num: bool| {
        let f = |x: u64| if num { fmt_n(x) } else { x.to_string() };
        let ch = if a >= b { format!("+{}", f(a - b)) } else { format!("−{}", f(b - a)) };
        let _ = writeln!(out, "| {name} | {} | {} | {ch} |", f(a), f(b));
    };
    row(&mut out, "Task xong", s.done.len() as u64, p.done.len() as u64, false);
    row(&mut out, "Task bị trả lại", s.returned.len() as u64, p.returned.len() as u64, false);
    row(&mut out, "Task mới tạo", s.new_tasks as u64, p.new_tasks as u64, false);
    row(&mut out, "Yêu cầu mới", s.new_reqs as u64, p.new_reqs as u64, false);
    row(&mut out, "Lần chạy agent", s.runs as u64, p.runs as u64, false);
    row(&mut out, "Lần chạy không ổn", s.runs_bad.values().sum::<usize>() as u64, p.runs_bad.values().sum::<usize>() as u64, false);
    let with_cache = cfg.budget.count_cache_reads;
    row(&mut out, if with_cache { "Token (gồm đọc cache)" } else { "Token mới" }, s.tokens, p.tokens, true);
    row(&mut out, "Đọc cache", s.cache_reads, p.cache_reads, true);
    let ch = if s.cost_usd >= p.cost_usd { format!("+{}", fmt_usd(s.cost_usd - p.cost_usd)) } else { format!("−{}", fmt_usd(p.cost_usd - s.cost_usd)) };
    let _ = writeln!(out, "| Chi phí quy đổi (USD) | {} | {} | {ch} |", fmt_usd(s.cost_usd), fmt_usd(p.cost_usd));
    let _ = writeln!(
        out,
        "\n> Dòng token {} (`[budget] count_cache_reads = {with_cache}`), như ngân sách. Dòng Đọc cache tính riêng{}. \
         Chi phí quy đổi là giá API tương đương do CLI báo (`cost_usd_equivalent`), không phải tiền trả thêm khi dùng gói thuê bao; Codex, Antigravity không báo nên tính 0.",
        if with_cache { "gồm vào + ghi cache + ra + đọc cache" } else { "gồm vào + ghi cache + ra, không tính đọc cache" },
        if with_cache { " (đã nằm trong dòng token)" } else { " để tham khảo, không trừ ngân sách" }
    );
    let _ = writeln!(out, "\n{}", room_line(o, from, d.min(end)));
    if !s.done.is_empty() {
        let _ = writeln!(out, "\nToken trung bình mỗi task xong: {}", fmt_n(s.tokens / s.done.len() as u64));
    }

    out.push_str("\n## Task xong trong tuần\n");
    list(&mut out, &s.done);
    projects_section(o, &mut out);
    out.push_str("\n## Token theo vai trò\n");
    agents_table(&s, cfg, Some(&s), &mut out);
    quality_table(o, cfg, d.min(end), &mut out);
    out.push_str("\n## Bài học trong tuần\n");
    list(&mut out, &s.lessons);
    out
}

/// Có hoạt động trong khoảng ngày (lần chạy hoặc dòng Log) không.
fn active(o: &Office, from: NaiveDate, to: NaiveDate) -> bool {
    let (f, t) = (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string());
    let inr = |d: &str| d >= f.as_str() && d <= t.as_str();
    o.runs.iter().any(|r| inr(day(&r.started)))
        || o.tasks.iter().flat_map(|x| &x.log).chain(o.requests.iter().flat_map(|x| &x.log)).any(|e| inr(day(&e.ts)))
}

/// Các báo cáo đến hạn mà chưa có file: (loại, ngày).
pub fn due(o: &Office, cfg: &Config, now: NaiveDateTime) -> Vec<(Kind, NaiveDate)> {
    let at = NaiveTime::parse_from_str(&cfg.reports.daily_at, "%H:%M").unwrap_or(NaiveTime::from_hms_opt(18, 0, 0).unwrap());
    let wd: Weekday = cfg.reports.weekly_on.parse().unwrap_or(Weekday::Fri);
    let today = now.date();
    let missing = |k: Kind, d: NaiveDate| !o.root.join(path(k, d)).exists();
    let mut v = vec![];
    let y = today - Duration::days(1);
    if missing(Kind::Daily, y) && active(o, y, y) {
        v.push((Kind::Daily, y));
    }
    if now.time() >= at && missing(Kind::Daily, today) {
        v.push((Kind::Daily, today));
    }
    // Ngày báo cáo tuần gần nhất (≤ hôm nay; hôm nay thì phải qua giờ báo cáo)
    let mut d = today;
    while d.weekday() != wd || (d == today && now.time() < at) {
        d -= Duration::days(1);
    }
    if missing(Kind::Weekly, d) && (d == today || active(o, monday(d), d)) {
        v.push((Kind::Weekly, d));
    }
    v
}

/// Viết 1 báo cáo (ghi đè). Trả đường dẫn từ office/.
pub fn write(o: &Office, cfg: &Config, kind: Kind, d: NaiveDate, now: NaiveDateTime) -> Result<String> {
    let rel = path(kind, d);
    let text = match kind {
        Kind::Daily => daily(o, cfg, d, now),
        Kind::Weekly => weekly(o, cfg, d, now),
    };
    let full = o.root.join(&rel);
    std::fs::create_dir_all(full.parent().unwrap())?;
    write_atomic(&full, text.as_bytes())?;
    Ok(rel)
}

/// Viết mọi báo cáo đến hạn còn thiếu. Trả các file đã viết.
pub fn write_due(root: &Path, now: NaiveDateTime) -> Result<Vec<(Kind, String)>> {
    let o = Office::load(root);
    let Some(cfg) = o.config.clone() else { return Ok(vec![]) };
    due(&o, &cfg, now).into_iter().map(|(k, d)| write(&o, &cfg, k, d, now).map(|p| (k, p))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_numbers() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(path(Kind::Daily, d), "reports/daily/2026-12-04.md");
        assert_eq!(path(Kind::Weekly, d), "reports/weekly/2026-W49.md");
        assert_eq!(fmt_n(1234567), "1.234.567");
        assert_eq!(fmt_n(12), "12");
        assert_eq!((fmt_usd(0.0), fmt_usd(6.3449), fmt_usd(1234.5)), ("0,00".into(), "6,34".into(), "1.234,50".into()));
        assert_eq!(monday(d), NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
    }
}
