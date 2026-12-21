//! Dispatcher (G6): chọn việc tiếp theo cho công ty tự chạy.
//!
//! Thứ tự (PLAN 6.1, 6.3): **(1)** REQ `new`/`planning` → PM lập kế hoạch, **(2)** task `review` → Reviewer,
//! **(3)** task `todo` → agent phụ trách. Trong mỗi nhóm: ưu tiên `urgent > high > medium > low` → hạn gần hơn
//! → tạo trước → mã nhỏ hơn.
//!
//! Điều kiện chạy dùng chung với nút ▶ ([`runner::check`]). Thêm 1 luật chống lặp đốt token: lần chạy trước
//! trên cùng mã không có tiến triển (dòng Log cuối là của `[dispatcher]`) thì **không tự chạy lại**, chờ CEO
//! xem (bấm ▶ tay, gỡ chặn, hoặc yêu cầu PM sửa). Ngoại lệ: bị giới hạn gói, hoặc khôi phục sau khi app tắt đột ngột, thì chạy lại.

use crate::config::Config;
use crate::model::{LogEntry, Priority, RequestStatus, TaskStatus};
use crate::runner::{self, Cmd, RATE_LIMIT_LOG, RECOVER_LOG};
use crate::store::Office;
use chrono::NaiveDateTime;

/// 1 việc trong hàng đợi.
#[derive(Debug, Clone)]
pub struct Item {
    pub target: String,
    pub cmd: Cmd,
    pub agent: String,
    pub title: String,
    pub priority: Priority,
    pub deadline: String,
    pub created: String,
    /// `None` = sẵn sàng chạy. `Some(lý do)` = đang chờ.
    pub wait: Option<String>,
}

impl Item {
    pub fn ready(&self) -> bool {
        self.wait.is_none()
    }
    pub fn href(&self) -> String {
        if self.target.starts_with("REQ-") { "/inbox".into() } else { format!("/tasks/{}", self.target) }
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

/// Lần chạy trước không có tiến triển: dòng Log cuối do Runner ghi (trừ khi bị giới hạn gói, hoặc khôi phục sau khi app tắt).
pub fn stalled(log: &[LogEntry]) -> Option<String> {
    let last = log.last()?;
    (last.actor == "dispatcher" && !last.message.contains(RATE_LIMIT_LOG) && !last.message.contains(RECOVER_LOG))
        .then(|| format!("Lần chạy trước chưa có kết quả ({}). CEO xem rồi bấm ▶ để chạy lại", last.message))
}

/// Hàng đợi theo đúng thứ tự Dispatcher sẽ chạy. Gồm cả việc đang chờ (kèm lý do), để hiện trên UI.
pub fn queue(o: &Office, cfg: &Config, now: NaiveDateTime) -> Vec<Item> {
    let wait = |target: &str, log: &[LogEntry]| -> Option<String> {
        if let Err(e) = runner::check(o, cfg, target, now) {
            return Some(format!("{e:#}"));
        }
        stalled(log)
    };
    let mut items: Vec<(u8, Item)> = vec![];
    for r in &o.requests {
        if matches!(r.status, RequestStatus::New | RequestStatus::Planning) {
            items.push((
                0,
                Item {
                    target: r.id.clone(),
                    cmd: Cmd::Plan,
                    agent: "pm".into(),
                    title: r.title.clone(),
                    priority: r.priority,
                    deadline: r.deadline.clone(),
                    created: r.created.clone(),
                    wait: wait(&r.id, &r.log),
                },
            ));
        }
    }
    for t in &o.tasks {
        let (g, cmd, agent) = match t.status {
            TaskStatus::Review => (1, Cmd::Review, "reviewer".to_string()),
            TaskStatus::Todo => (2, Cmd::Work, t.owner.clone()),
            _ => continue,
        };
        items.push((
            g,
            Item {
                target: t.id.clone(),
                cmd,
                agent,
                title: t.title.clone(),
                priority: t.priority,
                deadline: t.deadline.clone(),
                created: t.created.clone(),
                wait: wait(&t.id, &t.log),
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
    fn stalled_rules() {
        assert!(stalled(&[]).is_none());
        assert!(stalled(&[e("dispatcher", "Giao cho marketing (RUN-1)"), e("marketing", "Xong")]).is_none());
        assert!(stalled(&[e("marketing", "x"), e("dispatcher", "Chặn task: lỗi")]).is_some());
        assert!(stalled(&[e("dispatcher", &format!("{RATE_LIMIT_LOG}, trả về Cần làm"))]).is_none());
        assert!(stalled(&[e("dispatcher", "x"), e("ceo", "Gỡ chặn")]).is_none());
        assert!(stalled(&[e("dispatcher", &format!("{RECOVER_LOG} (RUN-1): trả về Cần làm"))]).is_none());
    }
}
