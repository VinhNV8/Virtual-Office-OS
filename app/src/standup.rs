//! Họp đứng tự động (G9.6, spec G9 mục 10): mỗi ngày, sau `[room] standup_at`, Rust gửi 1 `thong_bao` vào kênh
//! họp đứng của mỗi dự án `active`. Lấy từ các lần chạy, task, hàng đợi Dispatcher và phòng. **0 token**.
//!
//! Mỗi dự án có 1 chủ đề cố định `TH-hop-dung-<dự án>` (tin đầu tiên mở chủ đề). Đã có tin họp đứng của hôm nay thì
//! không gửi nữa. Mở máy muộn thì gửi ngay khi `vo serve` chạy việc định kỳ (chỉ hôm nay, không gửi bù ngày cũ:
//! họp đứng của hôm qua đã cũ).

use crate::dispatcher;
use crate::model::{ProjectStatus, Task, TaskStatus};
use crate::room::{self, Message};
use crate::store::Office;
use anyhow::{Context, Result};
use chrono::{Duration, NaiveDateTime, NaiveTime};
use std::collections::BTreeMap;
use std::path::Path;

/// Mã chủ đề họp đứng của dự án.
pub fn thread_id(project: &str) -> String {
    format!("TH-hop-dung-{project}")
}

/// Giờ họp đứng; `None` = tắt (phòng tắt, `standup_at = ""` hoặc sai định dạng).
fn at(o: &Office) -> Option<NaiveTime> {
    let c = o.config.as_ref()?;
    if !c.room.enabled {
        return None;
    }
    NaiveTime::parse_from_str(c.room.standup_at.trim(), "%H:%M").ok()
}

/// Hôm nay dự án đã có tin họp đứng chưa.
fn sent_today(o: &Office, project: &str, now: NaiveDateTime) -> bool {
    let (th, d) = (thread_id(project), now.format("%Y-%m-%d").to_string());
    o.messages.iter().any(|m| m.thread == th && m.from == "system" && m.ts.starts_with(&d))
}

/// Các dự án cần gửi họp đứng lúc `now`.
pub fn due(o: &Office, now: NaiveDateTime) -> Vec<String> {
    let Some(t) = at(o) else { return vec![] };
    if now.time() < t {
        return vec![];
    }
    o.projects.iter().filter(|p| p.status == ProjectStatus::Active && !new_today(o, p, now) && !sent_today(o, &p.id, now)).map(|p| p.id.clone()).collect()
}

/// Dự án mới lập hôm nay: chưa có "hôm qua" để báo, bỏ họp đứng hôm nay (gặp thật 22/12/2026: tin họp đứng gửi
/// ngay sau khi PM lập kế hoạch, gần như trống). Ngày lập = ngày sớm nhất trong Log của `project.md`, không có Log
/// thì ngày `created` sớm nhất của các task.
fn new_today(o: &Office, p: &crate::model::Project, now: NaiveDateTime) -> bool {
    let day = |s: &str| s.get(..10).unwrap_or("").to_string();
    let first = p.log.iter().map(|e| day(&e.ts)).filter(|d| !d.is_empty()).min().or_else(|| o.tasks.iter().filter(|t| t.project == p.id).map(|t| day(&t.created)).filter(|d| !d.is_empty()).min());
    first.is_some_and(|d| d == now.format("%Y-%m-%d").to_string())
}

/// "từ 15:30", "từ 15:30 hôm qua", "từ 18/12 15:30".
fn since(ts: &str, now: NaiveDateTime) -> String {
    let Ok(t) = NaiveDateTime::parse_from_str(ts, "%Y-%m-%dT%H:%M:%S") else { return String::new() };
    let hm = t.format("%H:%M");
    if t.date() == now.date() {
        format!("từ {hm}")
    } else if t.date() == now.date() - Duration::days(1) {
        format!("từ {hm} hôm qua")
    } else {
        format!("từ {} {hm}", t.format("%d/%m"))
    }
}

fn join(v: &[String]) -> String {
    v.join(", ")
}

/// Nội dung họp đứng của dự án `project` lúc `now`. `None` khi không có gì để nói (không ai chạy hôm qua, không còn
/// việc, không chờ ai).
pub fn text(o: &Office, project: &str, now: NaiveDateTime) -> Option<String> {
    let cfg = o.config.as_ref()?;
    let tasks: Vec<&Task> = o.tasks.iter().filter(|t| t.project == project).collect();
    let task = |id: &str| tasks.iter().find(|t| t.id == id).copied();
    let yesterday = (now.date() - Duration::days(1)).format("%Y-%m-%d").to_string();
    let q = dispatcher::queue(o, cfg, now, &[]);
    let q: Vec<&dispatcher::Item> = q.iter().filter(|i| task(&i.task).is_some()).collect();

    // Hôm qua mỗi vai trò làm gì (lần chạy bắt đầu hôm qua, của task trong dự án)
    let mut done: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in o.runs.iter().filter(|r| r.started.starts_with(&yesterday)) {
        let Some(t) = task(&r.task) else { continue };
        let what = if !r.thread.is_empty() {
            format!("trả lời {}", r.thread)
        } else if r.agent == "reviewer" {
            format!("duyệt {} (→ {})", t.id, t.status)
        } else {
            format!("{} (→ {})", t.id, t.status)
        };
        let what = if r.exit == "ok" { what } else { format!("{what}, lần chạy {}", r.exit) };
        let v = done.entry(r.agent.clone()).or_default();
        if !v.contains(&what) {
            v.push(what);
        }
    }
    // Vai trò có mặt: chạy hôm qua, hoặc còn việc chưa xong trong dự án, hoặc có lượt trong hàng đợi
    let mut roles: Vec<String> = done.keys().cloned().collect();
    roles.extend(tasks.iter().filter(|t| !matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled)).map(|t| t.owner.clone()));
    roles.extend(q.iter().map(|i| i.agent.clone()));
    let order = ["pm", "product", "coder", "writer", "researcher", "designer", "producer", "analyst", "reviewer"];
    roles.sort_by_key(|a| (order.iter().position(|o| o == a).unwrap_or(99), a.clone()));
    roles.dedup();

    let all = room::threads(o);
    let mut lines = vec![];
    for role in &roles {
        let y = match done.get(role) {
            Some(v) => format!("hôm qua {}", join(v)),
            None => "hôm qua không chạy".into(),
        };
        let mine: Vec<&&dispatcher::Item> = q.iter().filter(|i| &i.agent == role).collect();
        let ready: Vec<String> = mine.iter().filter(|i| i.ready()).map(|i| if i.target.starts_with("TH-") { format!("trả lời {}", i.target) } else { i.target.clone() }).collect();
        let today = if !ready.is_empty() {
            join(&ready)
        } else if let Some(i) = mine.first() {
            // Lý do chờ của Dispatcher, thường đã mở đầu bằng mã việc ("T-0004 còn chờ T-0002 xong")
            let r = i.wait.as_deref().unwrap_or("đang chờ").trim_end_matches('.');
            if r.starts_with(&i.target) { r.to_string() } else { format!("{} ({r})", i.target) }
        } else {
            "không có việc".into()
        };
        let stuck: Vec<String> = tasks
            .iter()
            .filter(|t| &t.owner == role)
            .filter_map(|t| match t.status {
                TaskStatus::Blocked => Some(format!("{} bị chặn", t.id)),
                TaskStatus::Waiting => {
                    let who: Vec<String> = room::blocking(&all, &t.id).iter().flat_map(|th| th.pending.iter().filter(|(a, _, _)| a == &t.id).map(|(_, w, _)| format!("@{w}"))).collect();
                    Some(if who.is_empty() { format!("{} chờ đồng nghiệp", t.id) } else { format!("{} chờ {}", t.id, who.join(" ")) })
                }
                _ => None,
            })
            .collect();
        let stuck = if stuck.is_empty() { "không".into() } else { join(&stuck) };
        lines.push(format!("- {role}: {y}. Hôm nay: {today}. Vướng: {stuck}"));
    }
    // Câu hỏi đang chờ trong phòng của dự án (trừ chờ CEO, ghi ở dòng sau)
    for th in all.iter().filter(|t| t.project == project && t.is_open()) {
        let ws: Vec<String> = th.pending.iter().filter(|(_, w, _)| w != "ceo").map(|(_, w, ts)| format!("@{w} ({})", since(ts, now))).collect();
        if !ws.is_empty() {
            lines.push(format!("- Đang chờ: {} chờ {}", th.id, ws.join(", ")));
        }
    }
    let mut ceo: Vec<String> = tasks.iter().filter(|t| t.status == TaskStatus::Blocked).map(|t| format!("{} bị chặn: \"{}\"", t.id, t.blocked_reason.trim())).collect();
    ceo.extend(all.iter().filter(|t| t.project == project && t.is_open() && t.waiting_on.iter().any(|w| w == "ceo")).map(|t| format!("{} chờ CEO trả lời", t.id)));
    if !ceo.is_empty() {
        lines.push(format!("- Chờ CEO: {}", ceo.join("; ")));
    }
    if done.is_empty() && q.is_empty() && lines.iter().all(|l| l.contains("hôm qua không chạy. Hôm nay: không có việc. Vướng: không")) {
        return None;
    }
    let head = format!("Họp đứng {} · {project}", now.format("%d/%m"));
    let mut s = format!("{head}\n{}", lines.join("\n"));
    if s.chars().count() > room::MAX_TEXT {
        s = s.chars().take(room::MAX_TEXT - 1).collect::<String>() + "…";
    }
    Some(s)
}

/// Gửi họp đứng của các dự án đến hạn. Trả các file nhật ký đã ghi (để commit) và các dự án đã gửi.
pub fn post_due(root: &Path, now: NaiveDateTime) -> Result<(Vec<String>, Vec<String>)> {
    let o = Office::load(root);
    let rel = room::shared_journal("system", &now.format("%Y-%m").to_string());
    let mut sent = vec![];
    for p in due(&o, now) {
        let Some(text) = text(&o, &p, now) else { continue };
        let th = thread_id(&p);
        let opened = o.messages.iter().any(|m| m.thread == th);
        let base = format!("SYS-{}", now.format("%Y%m%d-%H%M%S"));
        let n = o.messages.iter().filter(|m| m.id.starts_with(&format!("{base}-m"))).count() + sent.len() + 1;
        let m = Message {
            id: format!("{base}-m{n}"),
            ts: now.format("%Y-%m-%dT%H:%M:%S").to_string(),
            thread: th,
            title: if opened { String::new() } else { format!("Họp đứng hằng ngày · {p}") },
            project: p.clone(),
            from: "system".into(),
            to: vec!["all".into()],
            kind: "thong_bao".into(),
            text,
            ..Default::default()
        };
        room::append(root, &rel, &m).with_context(|| format!("không ghi được {rel}"))?;
        sent.push(p);
    }
    Ok((if sent.is_empty() { vec![] } else { vec![rel] }, sent))
}
