//! G15 bước A: số đo chất lượng theo vai trò (Rust, 0 token). Spec `specs/G15-tu-cai-thien.md` mục 3, DEC-0052.
//!
//! Đây là "điểm thi" để so trước và sau mỗi thay đổi tự cải thiện (sửa prompt, đổi model, luật máy). Agent không ghi
//! được số đo: chỉ Rust tính từ file Log của task và `runs/*.json`.
//!
//! - **Task xong**: task `done`, `owner` = vai trò, dòng Log cuối nằm trong khoảng ngày (như báo cáo ngày/tuần).
//! - **Đạt ngay lần đầu**: task xong mà Log chưa từng có lần trả lại ([`return_source`]).
//! - **Trả lại**: mọi lần trả lại trong khoảng của task thuộc vai trò (task xong hay chưa), gom theo nguồn.
//! - **Token / chi phí mỗi task xong**: tổng mọi lần chạy có `task` = task xong đó (người làm, Reviewer…), chia số task.
//! - **Lần chạy**: lần chạy của vai trò bắt đầu trong khoảng; lỗi = `exit` khác `ok`, có file bị hoàn tác, có công cụ bị từ chối.

use crate::checks::{BLOCK_LOG, RETURN_LOG};
use crate::config::{Config, ROLE_ORDER};
use crate::model::{LogEntry, TaskStatus};
use crate::repo::TEST_RED_LOG;
use crate::runner::counted;
use crate::store::Office;
use chrono::{Duration, NaiveDate};
use std::collections::BTreeMap;

/// Số ngày của cửa sổ đo mặc định (báo cáo tuần, trang Nhân viên).
pub const WINDOW_DAYS: i64 = 28;

/// Dưới mức này thì ghi "(ít dữ liệu)".
pub const FEW: usize = 3;

/// Số đo của 1 vai trò trong 1 khoảng ngày.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoleQuality {
    /// Mã các task xong trong khoảng
    pub done: Vec<String>,
    /// Số task xong chưa từng bị trả lại
    pub first_pass: usize,
    /// Nguồn trả lại → (số lần, mã task không trùng, theo thứ tự gặp)
    pub returns: BTreeMap<String, (usize, Vec<String>)>,
    /// Tổng token tính ngân sách của mọi lần chạy thuộc các task xong
    pub tokens: u64,
    /// Tổng `cost_usd_equivalent` của các lần chạy đó
    pub cost_usd: f64,
    pub runs: usize,
    /// `exit` khác `ok`
    pub runs_bad: usize,
    /// Có file bị guard hoàn tác
    pub runs_reverted: usize,
    /// Có công cụ bị từ chối
    pub runs_denied: usize,
}

impl RoleQuality {
    /// % đạt ngay lần đầu (làm tròn xuống). `None` khi chưa có task xong.
    pub fn first_pass_pct(&self) -> Option<u64> {
        (!self.done.is_empty()).then(|| self.first_pass as u64 * 100 / self.done.len() as u64)
    }

    pub fn tokens_per_done(&self) -> Option<u64> {
        (!self.done.is_empty()).then(|| self.tokens / self.done.len() as u64)
    }

    pub fn cost_per_done(&self) -> Option<f64> {
        (!self.done.is_empty()).then(|| self.cost_usd / self.done.len() as f64)
    }

    pub fn few_data(&self) -> bool {
        self.done.len() < FEW
    }

    pub fn returns_total(&self) -> usize {
        self.returns.values().map(|(n, _)| n).sum()
    }
}

/// Dòng Log này có phải 1 lần trả lại không, và từ nguồn nào.
/// - `[reviewer] Trả lại…`: Reviewer trả lại
/// - `[dispatcher] Test đỏ…`: B6, lệnh test của repo đỏ (trả lại hoặc chặn task)
/// - `[system] Kiểm tra máy: trả lại…` / `…: chặn task…`: G15 bước B, luật máy trượt
pub fn return_source(e: &LogEntry) -> Option<&'static str> {
    match e.actor.as_str() {
        "reviewer" if e.message.starts_with("Trả lại") => Some("Reviewer"),
        "dispatcher" if e.message.starts_with(TEST_RED_LOG) => Some("Test đỏ"),
        "system" if e.message.starts_with(RETURN_LOG) || e.message.starts_with(BLOCK_LOG) => Some("Kiểm tra máy"),
        _ => None,
    }
}

/// Nhóm trả lại để đếm: nguồn, riêng luật máy tách theo mã luật (`Kiểm tra máy K-001`), 1 dòng trượt nhiều luật thì
/// tính cho từng luật.
pub fn return_keys(e: &LogEntry) -> Vec<String> {
    match return_source(e) {
        Some("Kiểm tra máy") => {
            let mut v: Vec<String> = vec![];
            for w in e.message.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
                if w.len() == 5 && w.starts_with("K-") && w[2..].chars().all(|c| c.is_ascii_digit()) && !v.iter().any(|x| x.ends_with(w)) {
                    v.push(format!("Kiểm tra máy {w}"));
                }
            }
            if v.is_empty() { vec!["Kiểm tra máy".into()] } else { v }
        }
        Some(s) => vec![s.to_string()],
        None => vec![],
    }
}

fn day(ts: &str) -> &str {
    ts.get(..10).unwrap_or("")
}

/// Thứ tự hiện: theo `ROLE_ORDER`, vai trò lạ xếp sau theo tên.
fn rank(role: &str) -> (usize, &str) {
    (ROLE_ORDER.iter().position(|r| *r == role).unwrap_or(ROLE_ORDER.len()), role)
}

/// Số đo theo vai trò trong khoảng ngày [from, to]. Chỉ có vai trò có task xong, lần trả lại hoặc lần chạy trong khoảng.
pub fn role_quality(o: &Office, cfg: &Config, from: NaiveDate, to: NaiveDate) -> Vec<(String, RoleQuality)> {
    let (f, t) = (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string());
    let inr = |ts: &str| {
        let d = day(ts);
        d >= f.as_str() && d <= t.as_str()
    };
    let mut m: BTreeMap<String, RoleQuality> = BTreeMap::new();
    for task in o.tasks.iter().filter(|x| !x.owner.is_empty()) {
        for e in task.log.iter().filter(|e| inr(&e.ts)) {
            for key in return_keys(e) {
                let q = m.entry(task.owner.clone()).or_default();
                let r = q.returns.entry(key).or_default();
                r.0 += 1;
                if !r.1.contains(&task.id) {
                    r.1.push(task.id.clone());
                }
            }
        }
        if task.status != TaskStatus::Done || !task.log.last().is_some_and(|e| inr(&e.ts)) {
            continue;
        }
        let q = m.entry(task.owner.clone()).or_default();
        q.done.push(task.id.clone());
        if !task.log.iter().any(|e| return_source(e).is_some()) {
            q.first_pass += 1;
        }
        for r in o.runs.iter().filter(|r| r.task == task.id) {
            q.tokens += counted(r, cfg.budget.count_cache_reads);
            q.cost_usd += r.cost_usd_equivalent;
        }
    }
    let who = crate::report::run_agents(o);
    for r in o.runs.iter().filter(|r| inr(&r.started)) {
        let Some(a) = who.get(&r.id) else { continue };
        let q = m.entry(a.clone()).or_default();
        q.runs += 1;
        q.runs_bad += usize::from(r.exit != "ok");
        q.runs_reverted += usize::from(!r.reverted.is_empty());
        q.runs_denied += usize::from(!r.denied_tools.is_empty());
    }
    let mut v: Vec<(String, RoleQuality)> = m.into_iter().collect();
    v.sort_by(|a, b| rank(&a.0).cmp(&rank(&b.0)));
    v
}

/// Cửa sổ [WINDOW_DAYS] ngày kết thúc ở `to`.
pub fn window(to: NaiveDate) -> (NaiveDate, NaiveDate) {
    (to - Duration::days(WINDOW_DAYS - 1), to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(actor: &str, message: &str) -> LogEntry {
        LogEntry { ts: "2026-12-22 10:00".into(), actor: actor.into(), message: message.into(), line: 1 }
    }

    #[test]
    fn sources() {
        assert_eq!(return_source(&e("reviewer", "Trả lại (RUN-1): thiếu README")), Some("Reviewer"));
        assert_eq!(return_source(&e("dispatcher", "Test đỏ (`node --test`, mã 1): trả lại coder (lần 1/2)")), Some("Test đỏ"));
        assert_eq!(return_source(&e("dispatcher", "Test xanh (`node --test`, 1 giây): chờ Reviewer")), None);
        assert_eq!(return_source(&e("reviewer", "Duyệt: đạt 5/5")), None);
        assert_eq!(return_source(&e("coder", "Trả lại cho mình: sửa tiếp")), None, "chỉ Reviewer trả lại được");
        let k = e("system", "Kiểm tra máy: trả lại designer (lần 1/2), không qua Reviewer: K-001 Thiếu README: …; K-003 Số từ: …");
        assert_eq!(return_keys(&k), vec!["Kiểm tra máy K-001".to_string(), "Kiểm tra máy K-003".into()]);
        assert_eq!(return_keys(&e("system", "Kiểm tra máy: chặn task (lần 2/2): K-002 x")), vec!["Kiểm tra máy K-002".to_string()]);
        assert!(return_keys(&e("system", "Kiểm tra máy: đạt 3 luật, chờ Reviewer")).is_empty());
    }

    #[test]
    fn pct_and_window() {
        let q = RoleQuality { done: vec!["T-1".into(), "T-2".into(), "T-3".into()], first_pass: 2, tokens: 300, ..Default::default() };
        assert_eq!((q.first_pass_pct(), q.tokens_per_done(), q.few_data()), (Some(66), Some(100), false));
        assert_eq!(RoleQuality::default().first_pass_pct(), None);
        let d = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        assert_eq!(window(d).0, NaiveDate::from_ymd_opt(2026, 11, 25).unwrap());
    }
}
