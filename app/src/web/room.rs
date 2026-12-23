//! Phòng dự án trên web (G9.5, spec G9 mục 11): danh sách chủ đề, 1 chủ đề + ô nhắn của CEO, phần Phòng trong trang
//! task và trang lần chạy, nút "Bỏ qua" của task đang chờ. Đọc từ index SQLite (bảng `threads`, `messages`, dựng lại từ
//! nhật ký); ghi qua [`crate::ops::Ceo::room_post`] / [`crate::ops::Ceo::skip_wait`] như mọi thao tác khác của CEO.

use super::fmt::{self, esc};
use super::pages::{self, Nav};
use super::{AppState, F, Page, back, done, forbidden, html, not_found, val};
use anyhow::Result;
use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use rusqlite::Connection;
use std::collections::HashMap;

/// 1 chủ đề (bảng `threads`).
#[derive(Debug, Clone)]
pub struct ThreadRow {
    pub id: String,
    pub title: String,
    pub project: String,
    pub task: String,
    pub opened_by: String,
    pub opened: String,
    pub last: String,
    pub waiting_on: Vec<String>,
    pub closed: bool,
    pub messages: i64,
}

/// 1 tin (bảng `messages`).
#[derive(Debug, Clone)]
pub struct MsgRow {
    pub id: String,
    pub ts: String,
    pub thread: String,
    pub task: String,
    pub from: String,
    pub as_task: String,
    pub run: String,
    pub to: Vec<String>,
    pub kind: String,
    pub text: String,
    pub seen: Vec<String>,
    pub fallback: String,
    pub new_tasks: Vec<String>,
}

fn list(s: String) -> Vec<String> {
    serde_json::from_str(&s).unwrap_or_default()
}

fn threads_where(c: &Connection, cond: &str, p: &[&dyn rusqlite::ToSql]) -> Result<Vec<ThreadRow>> {
    let mut st = c.prepare(&format!("SELECT id, title, project_id, task_id, opened_by, opened, last, waiting_on, closed, messages FROM threads {cond} ORDER BY last DESC"))?;
    let rows = st.query_map(p, |r| {
        Ok(ThreadRow {
            id: r.get(0)?,
            title: r.get(1)?,
            project: r.get(2)?,
            task: r.get(3)?,
            opened_by: r.get(4)?,
            opened: r.get(5)?,
            last: r.get(6)?,
            waiting_on: list(r.get(7)?),
            closed: r.get::<_, i64>(8)? != 0,
            messages: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn messages_where(c: &Connection, cond: &str, p: &[&dyn rusqlite::ToSql]) -> Result<Vec<MsgRow>> {
    let mut st = c.prepare(&format!(
        "SELECT id, ts, thread_id, task_id, sender, as_task, run_id, recipients, kind, text, seen, fallback, new_tasks FROM messages {cond} ORDER BY ts, id"
    ))?;
    let rows = st.query_map(p, |r| {
        Ok(MsgRow {
            id: r.get(0)?,
            ts: r.get(1)?,
            thread: r.get(2)?,
            task: r.get(3)?,
            from: r.get(4)?,
            as_task: r.get(5)?,
            run: r.get(6)?,
            to: list(r.get(7)?),
            kind: r.get(8)?,
            text: r.get(9)?,
            seen: list(r.get(10)?),
            fallback: r.get(11)?,
            new_tasks: list(r.get(12)?),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Số chủ đề đang mở chờ CEO trả lời (huy hiệu trên thanh bên). Index lỗi thì 0.
pub fn ceo_waiting(c: &Connection) -> usize {
    c.query_row("SELECT count(*) FROM threads WHERE closed = 0 AND waiting_on LIKE '%\"ceo\"%'", [], |r| r.get::<_, i64>(0)).map(|n| n as usize).unwrap_or(0)
}

/// G17 Đợt 2: các chủ đề đang chờ CEO trả lời, thuộc 1 trong các task `tasks`.
pub fn ceo_waiting_of(c: &Connection, tasks: &[&str]) -> Vec<ThreadRow> {
    threads_where(c, "WHERE closed = 0 AND waiting_on LIKE '%\"ceo\"%'", &[]).unwrap_or_default().into_iter().filter(|t| tasks.contains(&t.task.as_str())).collect()
}

/// Nhãn + lớp CSS của trạng thái chủ đề.
fn state(t: &ThreadRow) -> (String, &'static str) {
    if t.closed {
        ("Đã đóng".into(), "st-done")
    } else if t.waiting_on.iter().any(|w| w == "ceo") {
        ("Chờ CEO".into(), "st-blocked")
    } else if !t.waiting_on.is_empty() {
        (format!("Chờ {}", t.waiting_on.iter().map(|w| format!("@{w}")).collect::<Vec<_>>().join(" ")), "st-review")
    } else {
        ("Đang mở".into(), "st-doing")
    }
}

const KIND_LABELS: &[(&str, &str)] = &[("hoi", "Hỏi"), ("tra_loi", "Trả lời"), ("de_xuat_task", "Đề xuất task"), ("quyet_dinh", "Quyết định"), ("thong_bao", "Thông báo")];

fn kind_label(k: &str) -> &str {
    KIND_LABELS.iter().find(|(x, _)| *x == k).map(|(_, l)| *l).unwrap_or(k)
}

/// Ai nói: vai trò (+ task), CEO, hệ thống.
fn who(m: &MsgRow) -> String {
    match m.from.as_str() {
        "ceo" => "CEO".into(),
        "system" => "Hệ thống".into(),
        f if m.as_task.is_empty() => fmt::agent_label(f),
        f => format!("{} ({})", fmt::agent_label(f), m.as_task),
    }
}

fn task_link(id: &str) -> String {
    if id.starts_with("T-") { format!("<a href=\"/tasks/{0}\"><code>{0}</code></a>", esc(id)) } else { esc(id) }
}

/// 1 tin dạng HTML (dùng chung cho trang chủ đề, trang task, trang lần chạy).
fn message_html(m: &MsgRow, with_thread: bool) -> String {
    let to = m.to.iter().map(|t| if t.starts_with("T-") { format!("@{}", task_link(t)) } else { format!("@{}", esc(t)) }).collect::<Vec<_>>().join(" ");
    let cls = match m.from.as_str() {
        "ceo" => " msg-ceo",
        "system" => " msg-sys",
        _ => "",
    };
    let mut s = format!(
        "<li class=\"msg{cls}\" id=\"{}\"><div class=\"msg-h\"><strong>{}</strong> → {to} <span class=\"tag\">{}</span><span class=\"small muted\"> {}</span>",
        esc(&m.id),
        esc(&who(m)),
        esc(kind_label(&m.kind)),
        esc(&m.ts.replace('T', " "))
    );
    if with_thread {
        s += &format!(" · <a href=\"/room/{0}\"><code>{0}</code></a>", esc(&m.thread));
    }
    if !m.run.is_empty() {
        s += &format!(" · <a class=\"small\" href=\"/runs/{0}\">{0}</a>", esc(&m.run));
    }
    s += "</div>";
    s += &format!("<div class=\"msg-b\">{}</div>", esc(&m.text).replace('\n', "<br>"));
    if !m.seen.is_empty() {
        s += &format!("<div class=\"small muted\">Đã xem: {}</div>", m.seen.iter().map(|x| format!("<code>{}</code>", esc(x))).collect::<Vec<_>>().join(", "));
    }
    if !m.fallback.is_empty() {
        s += &format!("<div class=\"small muted\">Nếu không có trả lời: {}</div>", esc(&m.fallback));
    }
    if !m.new_tasks.is_empty() {
        s += &format!("<div class=\"small\">Task phát sinh: {}</div>", m.new_tasks.iter().map(|t| task_link(t)).collect::<Vec<_>>().join(", "));
    }
    s + "</li>"
}

// ---------- /room ----------

pub struct ListRow {
    pub id: String,
    pub title: String,
    pub project: String,
    pub task: String,
    pub state: String,
    pub state_class: &'static str,
    pub last: String,
    pub messages: i64,
}

#[derive(Template)]
#[template(path = "room.html")]
struct RoomPage {
    nav: Nav,
    rows: Vec<ListRow>,
    projects: Vec<String>,
    project: String,
    task: String,
    state: String,
    total: usize,
    ceo: usize,
    /// Task chưa xong (để CEO mở chủ đề mới): (mã, tên)
    open_tasks: Vec<(String, String)>,
}

pub fn room_page(s: &AppState, q: &HashMap<String, String>) -> Result<askama::Result<String>> {
    let c = s.conn()?;
    let all = threads_where(&c, "", &[])?;
    let get = |k: &str| q.get(k).map(|v| v.trim().to_string()).unwrap_or_default();
    let (project, task, st) = (get("project"), get("task"), get("state"));
    let mut projects: Vec<String> = all.iter().map(|t| t.project.clone()).collect();
    projects.sort();
    projects.dedup();
    let ceo = all.iter().filter(|t| !t.closed && t.waiting_on.iter().any(|w| w == "ceo")).count();
    let rows: Vec<ListRow> = all
        .iter()
        .filter(|t| project.is_empty() || t.project == project)
        .filter(|t| task.is_empty() || t.task == task)
        .filter(|t| match st.as_str() {
            "ceo" => !t.closed && t.waiting_on.iter().any(|w| w == "ceo"),
            "open" => !t.closed,
            "closed" => t.closed,
            _ => true,
        })
        .map(|t| {
            let (state, state_class) = state(t);
            ListRow { id: t.id.clone(), title: t.title.clone(), project: t.project.clone(), task: t.task.clone(), state, state_class, last: t.last.replace('T', " "), messages: t.messages }
        })
        .collect();
    let mut st_ = c.prepare("SELECT id, title FROM tasks WHERE status NOT IN ('done', 'cancelled') ORDER BY id")?;
    let open_tasks = st_.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(RoomPage { nav: pages::nav_for(s, "room")?, total: all.len(), rows, projects, project, task, state: st, ceo, open_tasks }.render())
}

// ---------- /room/TH-… ----------

#[derive(Template)]
#[template(path = "room_thread.html")]
struct ThreadPage {
    nav: Nav,
    id: String,
    title: String,
    project: String,
    task: String,
    opened: String,
    state: String,
    state_class: &'static str,
    closed: bool,
    messages: String,
    /// Người CEO gắn tên được: (giá trị, nhãn, chọn sẵn)
    targets: Vec<(String, String, bool)>,
    /// Task đang chờ chủ đề này (có nút Bỏ qua)
    waiting: Vec<String>,
    /// Chủ đề đã đủ số tin tối đa: nhân viên không trả lời nữa, cần CEO chốt
    full: u32,
}

pub fn thread_page(s: &AppState, id: &str) -> Result<Option<askama::Result<String>>> {
    let c = s.conn()?;
    let Some(t) = threads_where(&c, "WHERE id = ?1", &[&id])?.into_iter().next() else { return Ok(None) };
    let ms = messages_where(&c, "WHERE thread_id = ?1", &[&id])?;
    let (state, state_class) = state(&t);
    // Gắn tên: pm, all và mọi task có mặt trong chủ đề; chọn sẵn người đang được chờ (trừ CEO)
    let mut ids: Vec<String> = vec![t.task.clone()];
    for m in &ms {
        ids.extend([m.task.clone(), m.as_task.clone()]);
        ids.extend(m.to.iter().cloned());
    }
    ids.retain(|x| x.starts_with("T-"));
    ids.sort();
    ids.dedup();
    let asker = ms.iter().rev().find(|m| matches!(m.kind.as_str(), "hoi" | "de_xuat_task") && !m.as_task.is_empty()).map(|m| m.as_task.clone());
    let mut targets = vec![("pm".to_string(), "@pm".to_string(), false), ("all".to_string(), "@all (mọi người)".to_string(), false)];
    targets.extend(ids.iter().map(|x| (x.clone(), format!("@{x}"), asker.as_deref() == Some(x.as_str()))));
    let waiting: Vec<String> = {
        let mut st = c.prepare("SELECT id FROM tasks WHERE status = 'waiting' ORDER BY id")?;
        let w: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        w.into_iter().filter(|x| ids.contains(x)).collect()
    };
    let html = ms.iter().map(|m| message_html(m, false)).collect::<String>();
    let max = s.config().map(|c| c.room.messages_per_thread).unwrap_or(0);
    let full = if !t.closed && max > 0 && t.messages >= max as i64 { max } else { 0 };
    Ok(Some(
        ThreadPage {
            nav: pages::nav_for(s, "room")?,
            id: t.id.clone(),
            title: t.title.clone(),
            project: t.project.clone(),
            task: t.task.clone(),
            opened: format!("{} lúc {}", if t.opened_by == "ceo" { "CEO".to_string() } else { fmt::agent_label(&t.opened_by) }, t.opened.replace('T', " ")),
            state,
            state_class,
            closed: t.closed,
            messages: html,
            targets,
            waiting,
            full,
        }
        .render(),
    ))
}

// ---------- Phần chèn vào trang khác ----------

/// Phần "Phòng dự án" của trang task: chủ đề dính tới task (mở trước), task `waiting` thì nói đang chờ ai + nút Bỏ qua.
/// Rỗng khi không có gì.
pub fn task_panel(c: &Connection, id: &str, status: &str) -> String {
    let pat = format!("%\"{id}\"%");
    let ts = threads_where(
        c,
        "WHERE task_id = ?1 OR id IN (SELECT thread_id FROM messages WHERE task_id = ?1 OR as_task = ?1 OR recipients LIKE ?2)",
        &[&id, &pat],
    )
    .unwrap_or_default();
    if ts.is_empty() && status != "waiting" {
        return String::new();
    }
    let mut s = String::from("<section class=\"card pad\"><h2>Phòng dự án</h2>");
    if status == "waiting" {
        let waits: Vec<String> = ts
            .iter()
            .filter(|t| !t.closed && !t.waiting_on.is_empty())
            .map(|t| format!("{} ở <a href=\"/room/{1}\"><code>{1}</code></a>", esc(&t.waiting_on.iter().map(|w| format!("@{w}")).collect::<Vec<_>>().join(" ")), esc(&t.id)))
            .collect();
        let what = if waits.is_empty() { "không còn câu hỏi nào đang mở".to_string() } else { format!("đang chờ {}", waits.join("; ")) };
        s += &format!(
            "<div class=\"alert\"><strong>Chờ đồng nghiệp:</strong> {what}.</div>\
             <form method=\"post\" action=\"/tasks/{0}/skip\" class=\"act-form\"><input type=\"hidden\" name=\"back\" value=\"/tasks/{0}\">\
             <input name=\"note\" placeholder=\"Ghi chú (không bắt buộc)\" maxlength=\"300\"> \
             <button class=\"btn\">Bỏ qua, làm theo phương án mặc định</button></form>",
            esc(id)
        );
    }
    if !ts.is_empty() {
        s += "<ul class=\"threads\">";
        for t in &ts {
            let (l, cl) = state(t);
            s += &format!(
                "<li><a href=\"/room/{0}\"><code>{0}</code> {1}</a> <span class=\"tag {cl}\">{2}</span> <span class=\"small muted\">{3} tin · {4}</span></li>",
                esc(&t.id),
                esc(&t.title),
                esc(&l),
                t.messages,
                esc(&t.last.replace('T', " "))
            );
        }
        s += "</ul>";
    }
    s + "</section>"
}

/// Tin nhắn agent gửi trong 1 lần chạy (trang lần chạy). Rỗng khi không có.
pub fn run_panel(c: &Connection, run: &str) -> String {
    let ms = messages_where(c, "WHERE run_id = ?1", &[&run]).unwrap_or_default();
    if ms.is_empty() {
        return String::new();
    }
    format!(
        "<section class=\"card pad\"><h2>Tin nhắn trong phòng dự án ({})</h2><ul class=\"msgs\">{}</ul></section>",
        ms.len(),
        ms.iter().map(|m| message_html(m, true)).collect::<String>()
    )
}

// ---------- Handler ----------

pub async fn list_get(State(s): State<AppState>, Query(q): Query<HashMap<String, String>>) -> Page {
    html(room_page(&s, &q)?)
}

pub async fn thread_get(State(s): State<AppState>, Path(id): Path<String>) -> Page {
    match thread_page(&s, &id)? {
        Some(r) => html(r),
        None => not_found(&id),
    }
}

/// CEO nhắn: `/room/TH-…/post` (vào chủ đề) hoặc `/room/new/post` (mở chủ đề mới, cần `task` và `title`).
/// Người nhận: các ô `to_<pm|all|T-xxxx>`.
pub async fn post(State(s): State<AppState>, Path(id): Path<String>, h: HeaderMap, axum::Form(f): F) -> Page {
    if !super::same_origin(&h) {
        return forbidden();
    }
    let new = id == "new";
    let mut to: Vec<String> = f.keys().filter_map(|k| k.strip_prefix("to_")).map(String::from).collect();
    to.sort();
    let input = crate::room::PostInput {
        thread: if new { String::new() } else { id.clone() },
        title: val(&f, "title").trim().to_string(),
        to,
        kind: val(&f, "kind").to_string(),
        text: val(&f, "text").replace("\r\n", "\n"),
        task: val(&f, "task").to_string(),
        ..Default::default()
    };
    let target = if new { String::new() } else { id.clone() };
    let r = s.apply(&target, |c| c.room_post(&input));
    let to = match (&r, new) {
        (Ok(ch), true) => ch.subject.strip_prefix("ceo: nhắn ").map(|t| format!("/room/{t}")).unwrap_or_else(|| "/room".into()),
        (_, true) => back(&f, "/room"),
        _ => back(&f, &format!("/room/{id}")),
    };
    done(&s, r, to)
}

/// Nút "Bỏ qua, làm theo phương án mặc định" của task đang chờ.
pub async fn skip(State(s): State<AppState>, Path(id): Path<String>, h: HeaderMap, axum::Form(f): F) -> Page {
    if !super::same_origin(&h) {
        return forbidden();
    }
    let to = back(&f, &format!("/tasks/{id}"));
    let r = s.apply(&id, |c| c.skip_wait(&id, val(&f, "note")));
    done(&s, r, to)
}
