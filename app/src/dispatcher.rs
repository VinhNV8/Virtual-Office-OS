//! Dispatcher (G6): chọn việc tiếp theo cho công ty tự chạy.
//!
//! Thứ tự (PLAN 6.1, 6.3, G9 mục 8.5): **(0)** REQ `new`/`planning` → PM lập kế hoạch, **(1)** chủ đề trong phòng dự án
//! đang chờ 1 nhân viên → `/reply`, **(2)** task `review` → Reviewer, **(3)** task `todo` → agent phụ trách. Trong mỗi nhóm: ưu tiên `urgent > high > medium > low` → hạn gần hơn
//! → tạo trước → mã nhỏ hơn.
//!
//! Chạy cùng lúc tối đa `workers` việc (vo.toml). 2 việc chỉ chạy cùng lúc khi vùng ghi của chúng không thể trùng nhau
//! ([`runner::conflict`]): task khác nhau ghi vào `outputs/<mã task>/` riêng nên chạy song song được; PM (ghi được mọi task)
//! chạy một mình; Reviewer chỉ ghi file task (bài học, đóng dự án do hệ thống ghi, [`crate::wrapup`]) nên duyệt
//! nhiều task cùng lúc được, kể cả trong 1 dự án.
//!
//! Điều kiện chạy dùng chung với nút ▶ ([`runner::check`]). Thêm 1 luật chống lặp đốt token: lần chạy trước
//! trên cùng mã không có tiến triển (dòng Log cuối là của `[dispatcher]`) thì **không tự chạy lại**, chờ CEO
//! xem (bấm ▶ tay, gỡ chặn, hoặc yêu cầu PM sửa). Ngoại lệ: bị giới hạn gói, hoặc khôi phục sau khi app tắt đột ngột, thì chạy lại.

use crate::config::Config;
use crate::model::{LogEntry, Priority, RequestStatus, TaskStatus};
use crate::runner::{self, Cmd, RATE_LIMIT_LOG, RECOVER_LOG, REPLIED_LOG, TEST_RED_LOG, TRANSIENT_LOG};
use crate::store::Office;
use chrono::NaiveDateTime;

/// 1 việc trong hàng đợi.
#[derive(Debug, Clone)]
pub struct Item {
    pub target: String,
    /// Task liên quan: = `target`, lượt `/reply` là task của người hỏi, REQ là mã REQ
    pub task: String,
    pub cmd: Cmd,
    pub agent: String,
    pub title: String,
    pub priority: Priority,
    pub deadline: String,
    pub created: String,
    /// `None` = sẵn sàng chạy. `Some(lý do)` = đang chờ.
    pub wait: Option<String>,
    /// Chờ vì 1 lần chạy đang diễn ra (cùng việc hoặc cùng vùng ghi), không phải vì điều kiện của việc
    pub held: bool,
    /// Vùng bị khoá nếu chạy ([`runner::lock`]). Rỗng khi việc chưa chạy được vì lý do khác
    pub lock: Vec<String>,
}

impl Item {
    pub fn ready(&self) -> bool {
        self.wait.is_none()
    }
    pub fn href(&self) -> String {
        if self.target.starts_with("REQ-") { "/inbox".into() } else { format!("/tasks/{}", self.task) }
    }
}

fn prio_rank(p: Priority) -> u8 {
    match p {
        Priority::Urgent => 0,
        Priority::High => 1,
        Priority::Medium => 2,
        Priority::Low => 3,
    }
}

/// Lần chạy trước không có tiến triển: dòng Log cuối do Runner ghi (trừ khi bị giới hạn gói, khôi phục sau khi app tắt,
/// hoặc lỗi tạm thời: xem [`transient_wait`]).
pub fn stalled(log: &[LogEntry]) -> Option<String> {
    let last = log.last()?;
    (last.actor == "dispatcher" && ![RATE_LIMIT_LOG, RECOVER_LOG, REPLIED_LOG, TRANSIENT_LOG, TEST_RED_LOG].iter().any(|m| last.message.contains(m)))
        .then(|| format!("Lần chạy trước chưa có kết quả ({}). CEO xem rồi bấm ▶ để chạy lại", last.message))
}

/// Lỗi tạm thời (G11 1.5). `k` = số dòng [`TRANSIENT_LOG`] trong chuỗi dòng `[dispatcher]` liên tiếp ở cuối Log
/// (dòng của agent hay CEO cắt chuỗi). `1 ≤ k ≤ transient_retries`: chờ backoff tính từ giờ của dòng đó rồi chạy lại.
/// `k > transient_retries`: dừng chờ CEO.
pub fn transient_wait(log: &[LogEntry], cfg: &Config, now: NaiveDateTime) -> Option<String> {
    let last = log.last().filter(|l| l.actor == "dispatcher" && l.message.contains(TRANSIENT_LOG))?;
    let k = log.iter().rev().take_while(|l| l.actor == "dispatcher").filter(|l| l.message.contains(TRANSIENT_LOG)).count() as u32;
    let max = cfg.dispatcher.transient_retries;
    if k > max {
        return Some(format!("{TRANSIENT_LOG} {k} lần liền (mạng/API, tối đa tự chạy lại {max} lần). CEO xem rồi bấm ▶ để chạy lại"));
    }
    let at = NaiveDateTime::parse_from_str(&last.ts, "%Y-%m-%d %H:%M").ok()? + chrono::Duration::minutes(runner::transient_backoff(cfg, k) as i64);
    (now < at).then(|| format!("{TRANSIENT_LOG} (mạng/API): tự chạy lại lúc {} (lần {k}/{max})", at.format("%H:%M")))
}

/// Hàng đợi theo đúng thứ tự Dispatcher sẽ chạy. Gồm cả việc đang chờ (kèm lý do), để hiện trên UI.
/// `busy`: các lần chạy đang diễn ra. Việc trùng vùng ghi với 1 trong số đó thì chờ ([`runner::conflict`]).
pub fn queue(o: &Office, cfg: &Config, now: NaiveDateTime, busy: &[runner::Peer]) -> Vec<Item> {
    // (lý do chờ, chờ vì lần chạy khác, vùng khoá)
    let wait = |target: &str, log: &[LogEntry]| -> (Option<String>, bool, Vec<String>) {
        let c = match runner::check(o, cfg, target, now, busy) {
            Ok(c) => c,
            Err(e) => {
                // Đang chạy thì lỗi trạng thái (vd đang `doing`) không phải lý do thật
                // Ngân sách đang giữ trước cho việc khác: hết chờ khi 1 việc xong
                return match busy.iter().find(|p| p.target == target) {
                    Some(p) => (Some(format!("Đang chạy ({}).", p.run_id)), true, vec![]),
                    None => {
                        let m = format!("{e:#}");
                        let held = m.contains(runner::RESERVED_LOG);
                        (Some(m), held, vec![])
                    }
                };
            }
        };
        let lock = c.lock();
        if let Some(why) = runner::conflict(target, &lock, busy) {
            return (Some(why), true, lock);
        }
        (stalled(log).or_else(|| transient_wait(log, cfg, now)), false, lock)
    };
    let mut items: Vec<(u8, Item)> = vec![];
    for r in &o.requests {
        if matches!(r.status, RequestStatus::New | RequestStatus::Planning) {
            let (wait, held, lock) = wait(&r.id, &r.log);
            items.push((
                0,
                Item {
                    target: r.id.clone(),
                    task: r.id.clone(),
                    cmd: Cmd::Plan,
                    agent: "pm".into(),
                    title: r.title.clone(),
                    priority: r.priority,
                    deadline: r.deadline.clone(),
                    created: r.created.clone(),
                    wait,
                    held,
                    lock,
                },
            ));
        }
    }
    // (1) Chủ đề đang chờ 1 nhân viên trả lời → `/reply` (G9.3). Chỉ chờ @ceo thì không vào hàng đợi
    if cfg.room.enabled {
        for th in crate::room::threads(o) {
            let running = busy.iter().any(|p| p.target == th.id);
            if th.closed || (!running && !th.waiting_on.iter().any(|w| w != "ceo")) {
                continue;
            }
            let who = th.pending.iter().map(|(_, w, _)| w.clone()).find(|w| w != "ceo").unwrap_or_default();
            let agent = if who.starts_with("T-") { o.tasks.iter().find(|x| x.id == who).map(|x| x.owner.clone()).unwrap_or_default() } else { who.clone() };
            let asker = th.pending.iter().find(|(_, w, _)| *w == who).map(|(a, _, _)| a.clone()).filter(|a| a.starts_with("T-")).unwrap_or_else(|| th.task.clone());
            let t = o.tasks.iter().find(|x| x.id == asker);
            let (wait, held, lock) = match runner::check(o, cfg, &th.id, now, busy) {
                Ok(c) => {
                    let lock = c.lock();
                    match runner::conflict(&th.id, &lock, busy) {
                        Some(why) => (Some(why), true, lock),
                        None => (None, false, lock),
                    }
                }
                Err(e) => match busy.iter().find(|p| p.target == th.id) {
                    Some(p) => (Some(format!("Đang chạy ({}).", p.run_id)), true, vec![]),
                    None => {
                        let m = format!("{e:#}");
                        let held = m.contains(runner::RESERVED_LOG);
                        // Đã có lượt không ra kết quả, hoặc đã đủ lượt: chờ CEO, không hiện như việc kẹt
                        if !held && m.contains("chờ CEO") {
                            continue;
                        }
                        (Some(m), held, vec![])
                    }
                },
            };
            items.push((
                1,
                Item {
                    target: th.id.clone(),
                    task: asker.clone(),
                    cmd: Cmd::Reply,
                    agent,
                    title: format!("@{who}: {}", th.title),
                    priority: t.map(|t| t.priority).unwrap_or_default(),
                    deadline: t.map(|t| t.deadline.clone()).unwrap_or_default(),
                    created: th.opened.clone(),
                    wait,
                    held,
                    lock,
                },
            ));
        }
    }
    for t in &o.tasks {
        let (g, cmd, agent) = match t.status {
            TaskStatus::Review => (2, Cmd::Review, "reviewer".to_string()),
            TaskStatus::Todo => (3, Cmd::Work, t.owner.clone()),
            // Đang làm mà có lần chạy: hiện trong hàng đợi là đang chạy
            TaskStatus::Doing if busy.iter().any(|p| p.target == t.id) => (3, Cmd::Work, t.owner.clone()),
            _ => continue,
        };
        let (wait, held, lock) = wait(&t.id, &t.log);
        items.push((
            g,
            Item {
                target: t.id.clone(),
                task: t.id.clone(),
                cmd,
                agent,
                title: t.title.clone(),
                priority: t.priority,
                deadline: t.deadline.clone(),
                created: t.created.clone(),
                wait,
                held,
                lock,
            },
        ));
    }
    // Hạn rỗng xếp sau mọi hạn có ngày
    items.sort_by(|(ga, a), (gb, b)| {
        let key = |g: &u8, i: &Item| (*g, prio_rank(i.priority), i.deadline.is_empty(), i.deadline.clone(), i.created.clone(), i.target.clone());
        key(ga, a).cmp(&key(gb, b))
    });
    items.into_iter().map(|(_, i)| i).collect()
}

// ---------- `workers = "auto"`: tự điều chỉnh số việc chạy cùng lúc ----------

/// Mức bắt đầu khi chưa học được gì.
pub const AUTO_START: u32 = 2;
/// Số lần chạy ổn liên tiếp (và có việc phải chờ chỗ) thì tăng thêm 1.
pub const AUTO_GROW_AFTER: u32 = 3;

/// Trạng thái tự điều chỉnh: tăng dần khi chạy ổn và còn việc phải chờ chỗ, giảm một nửa khi bị giới hạn gói.
/// Chỉ quyết định số chỗ; việc nào chạy song song được vẫn do vùng ghi và ngân sách quyết định.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Adapt {
    /// Mức hiện tại. 0 = chưa có (dùng [`AUTO_START`])
    pub limit: u32,
    /// Số lần chạy ổn liên tiếp từ lần đổi mức gần nhất
    pub ok: u32,
    /// Từ lần đổi mức gần nhất, đã có lúc việc sẵn sàng phải chờ vì hết chỗ
    pub wanted: bool,
    /// Lần đổi mức gần nhất và lý do
    pub note: String,
}

impl Adapt {
    /// Số chỗ đang dùng, trong khoảng 1..=`max`.
    pub fn cap(&self, max: u32) -> u32 {
        let max = max.max(1);
        if self.limit == 0 { AUTO_START.min(max) } else { self.limit.clamp(1, max) }
    }

    /// 1 lần chạy xong ổn. Trả `true` nếu tăng mức.
    pub fn on_ok(&mut self, max: u32, at: &str) -> bool {
        let cur = self.cap(max);
        self.limit = cur;
        self.ok += 1;
        if self.ok >= AUTO_GROW_AFTER && self.wanted && cur < max.max(1) {
            self.limit = cur + 1;
            self.ok = 0;
            self.wanted = false;
            self.note = format!("{at} tăng {cur} → {}: {AUTO_GROW_AFTER} lần chạy ổn liên tiếp, còn việc phải chờ chỗ.", cur + 1);
            return true;
        }
        false
    }

    /// Bị giới hạn gói (1 lần cho cả đợt). Giảm một nửa, ít nhất 1. Trả `true` nếu giảm.
    pub fn on_limited(&mut self, max: u32, at: &str) -> bool {
        let cur = self.cap(max);
        let new = (cur / 2).max(1);
        self.limit = new;
        self.ok = 0;
        self.wanted = false;
        if new == cur {
            self.note = format!("{at} giữ {cur}: bị giới hạn gói Claude (đã ở mức thấp nhất).");
            return false;
        }
        self.note = format!("{at} giảm {cur} → {new}: bị giới hạn gói Claude.");
        true
    }
}

/// Việc đầu tiên sẵn sàng chạy.
pub fn next(items: &[Item]) -> Option<&Item> {
    items.iter().find(|i| i.ready())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(actor: &str, msg: &str) -> LogEntry {
        LogEntry { ts: "2026-12-03 10:00".into(), actor: actor.into(), message: msg.into(), line: 1 }
    }

    #[test]
    fn auto_workers() {
        let mut a = Adapt::default();
        assert_eq!(a.cap(4), 2, "bắt đầu từ 2");
        assert_eq!(a.cap(1), 1, "không vượt trần");
        // Chạy ổn nhưng không ai phải chờ chỗ: không tăng
        for _ in 0..5 {
            assert!(!a.on_ok(4, "t"));
        }
        assert_eq!(a.cap(4), 2);
        a.wanted = true;
        assert!(a.on_ok(4, "10:00"), "đã đủ 3 lần ổn và có việc chờ chỗ");
        assert_eq!(a.cap(4), 3);
        assert!(a.note.contains("2 → 3"), "{}", a.note);
        a.wanted = true;
        assert!(!a.on_ok(4, "t") && !a.on_ok(4, "t"));
        assert!(a.on_ok(4, "t"));
        assert_eq!(a.cap(4), 4);
        a.wanted = true;
        for _ in 0..5 {
            assert!(!a.on_ok(4, "t"), "đã chạm trần");
        }
        assert!(a.on_limited(4, "14:20"));
        assert_eq!(a.cap(4), 2);
        assert!(a.note.contains("4 → 2") && a.note.contains("giới hạn gói"), "{}", a.note);
        assert!(a.on_limited(4, "t"));
        assert_eq!(a.cap(4), 1);
        assert!(!a.on_limited(4, "t"), "thấp nhất là 1");
        assert_eq!(a.cap(4), 1);
        a.limit = 9;
        assert_eq!(a.cap(4), 4, "CEO hạ trần thì theo trần");
    }

    #[test]
    fn stalled_rules() {
        assert!(stalled(&[]).is_none());
        assert!(stalled(&[e("dispatcher", "Giao cho marketing (RUN-1)"), e("marketing", "Xong")]).is_none());
        assert!(stalled(&[e("marketing", "x"), e("dispatcher", "Chặn task: lỗi")]).is_some());
        assert!(stalled(&[e("dispatcher", &format!("{RATE_LIMIT_LOG}, trả về Cần làm"))]).is_none());
        assert!(stalled(&[e("dispatcher", "x"), e("ceo", "Gỡ chặn")]).is_none());
        assert!(stalled(&[e("dispatcher", &format!("{RECOVER_LOG} (RUN-1): trả về Cần làm"))]).is_none());
        assert!(stalled(&[e("dispatcher", &format!("{TRANSIENT_LOG} (mạng/API), trả về Cần làm"))]).is_none());
    }

    #[test]
    fn transient_backoff_and_limit() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample/vo.toml")).unwrap();
        let mut cfg = Config::parse(&text).unwrap();
        let at = |h: u32, m: u32| chrono::NaiveDate::from_ymd_opt(2026, 12, 3).unwrap().and_hms_opt(h, m, 0).unwrap();
        let tl = |ts: &str| LogEntry { ts: ts.into(), actor: "dispatcher".into(), message: format!("{TRANSIENT_LOG} (mạng/API): x (RUN-1)"), line: 1 };
        let giao = e("dispatcher", "Giao cho coder (RUN-2)");
        assert!(transient_wait(&[e("coder", "Xong")], &cfg, at(10, 0)).is_none());
        // Lần 1: chờ 1 phút
        let l1 = vec![giao.clone(), tl("2026-12-03 10:00")];
        assert!(transient_wait(&l1, &cfg, at(10, 0)).unwrap().contains("10:01 (lần 1/3)"));
        assert!(transient_wait(&l1, &cfg, at(10, 1)).is_none(), "hết backoff thì chạy lại");
        // Lần 2 (chuỗi dispatcher liên tiếp): chờ 5 phút
        let l2 = vec![giao.clone(), tl("2026-12-03 09:59"), giao.clone(), tl("2026-12-03 10:00")];
        assert!(transient_wait(&l2, &cfg, at(10, 4)).unwrap().contains("10:05 (lần 2/3)"));
        assert!(transient_wait(&l2, &cfg, at(10, 5)).is_none());
        // Dòng của agent cắt chuỗi: lại là lần 1
        let cut = vec![tl("2026-12-03 09:50"), e("coder", "Bắt đầu"), giao.clone(), tl("2026-12-03 10:00")];
        assert!(transient_wait(&cut, &cfg, at(10, 0)).unwrap().contains("lần 1/3"));
        // Quá 3 lần: chờ CEO
        let l4: Vec<LogEntry> = (0..4).flat_map(|_| [giao.clone(), tl("2026-12-03 10:00")]).collect();
        assert!(transient_wait(&l4, &cfg, at(12, 0)).unwrap().contains("CEO xem"));
        // Danh sách ngắn hơn số lần: dùng phần tử cuối; tắt (0) thì chờ CEO ngay
        cfg.dispatcher.transient_backoff_minutes = vec![2];
        assert!(transient_wait(&l2, &cfg, at(10, 1)).unwrap().contains("10:02"));
        cfg.dispatcher.transient_retries = 0;
        assert!(transient_wait(&l1, &cfg, at(11, 0)).unwrap().contains("CEO xem"));
        // Nhận diện cho cả Claude và Codex
        assert!(runner::is_transient("API Error: Can't reach the API server — check your internet or DNS (ENOTFOUND)"));
        assert!(runner::is_transient("stream error: error sending request for url (https://api.openai.com/v1/responses)"));
        assert!(runner::is_transient("read ECONNRESET"));
        assert!(!runner::is_transient("Không có dòng result (mã thoát Some(1)). fake-claude: lỗi giả lập"));
    }
}
