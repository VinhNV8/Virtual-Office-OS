//! Giao việc bằng trò chuyện trên web (G17, spec mục 4.6): danh sách hội thoại, 1 hội thoại + ô nhập, thẻ bản nháp.
//! Đọc thẳng file `chat/CHAT-xxxx.jsonl` (nhỏ, chỉ CEO mở). Ghi qua [`crate::ops::Ceo`] (`apply`), lượt PM qua `start_run`.

use super::fmt::{self, esc};
use super::pages::{self, Nav, Opt};
use super::{AppState, F, Page, done, forbidden, html, not_found, val};
use crate::chat::{Chat, Message, State as CState};
use askama::Template;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect};

pub struct Row {
    pub id: String,
    pub title: String,
    pub started: String,
    pub state: &'static str,
    pub state_class: &'static str,
    pub req: String,
}

#[derive(Template)]
#[template(path = "chat_list.html")]
struct ListPage {
    nav: Nav,
    rows: Vec<Row>,
}

/// Các ô của thẻ bản nháp (CEO sửa được trước khi bấm Giao việc).
pub struct DraftView {
    pub msg: String,
    pub title: String,
    pub prio_opts: Vec<Opt>,
    pub deadline: String,
    pub outcome: String,
    pub constraints: String,
    pub notes: String,
    pub needs_plan_approval: bool,
}

#[derive(Template)]
#[template(path = "chat.html")]
struct ChatPage {
    nav: Nav,
    /// Rỗng = hội thoại mới (chưa có tin)
    id: String,
    messages: String,
    /// Lần chạy đang trả lời (rỗng = không)
    running: String,
    open: bool,
    /// Tin cuối của CEO chưa có trả lời và không có lần chạy: hiện nút Gửi lại cho PM
    stalled: bool,
    /// PM đã hết lượt
    out_of_turns: bool,
    max_turns: u32,
    max_text: u32,
    turns: u32,
    req: String,
    draft: Option<DraftView>,
    today: String,
}

fn state(c: &Chat) -> (&'static str, &'static str, String) {
    match c.state() {
        CState::Open if c.awaiting_pm() => ("Chờ PM", "st-doing", String::new()),
        CState::Open if c.last_draft().is_some() => ("Có bản nháp", "st-review", String::new()),
        CState::Open => ("Đang trao đổi", "st-todo", String::new()),
        CState::Assigned(r) => ("Đã giao", "st-done", r),
        CState::Closed => ("Đã đóng", "", String::new()),
    }
}

fn message_html(m: &Message) -> String {
    let (cls, who) = match (m.from.as_str(), m.kind.as_str()) {
        ("ceo", "dong") => ("cm cm-sys", "CEO".to_string()),
        ("ceo", _) => ("cm cm-ceo", "CEO".to_string()),
        ("pm", _) => ("cm cm-pm", fmt::agent_label("pm")),
        (_, "loi") => ("cm cm-err", "Hệ thống".to_string()),
        _ => ("cm cm-sys", "Hệ thống".to_string()),
    };
    let mut h = format!("<li class=\"{cls}\" id=\"{}\"><div class=\"cm-h\"><strong>{}</strong> <span class=\"small muted\">{}</span>", esc(&m.id), esc(&who), esc(&m.ts.replace('T', " ").chars().take(16).collect::<String>()));
    if !m.run.is_empty() {
        h += &format!(" · <a class=\"small muted\" href=\"/runs/{0}\">{0}</a>", esc(&m.run));
    }
    h += "</div>";
    let body = if m.from == "pm" { fmt::markdown(&m.text) } else { format!("<p>{}</p>", esc(&m.text).replace('\n', "<br>")) };
    h += &format!("<div class=\"cm-b\">{body}</div>");
    if m.kind == "giao" && !m.req.is_empty() {
        h += &format!("<div class=\"cm-b\"><a class=\"btn sm\" href=\"/inbox#{0}\">Xem {0}</a></div>", esc(&m.req));
    }
    if m.kind == "nhap" && m.draft.is_some() {
        h += "<div class=\"small muted\">Bản nháp yêu cầu ở dưới.</div>";
    }
    h + "</li>"
}

fn running_of(s: &AppState, id: &str) -> String {
    s.active_runs().iter().find(|r| r.spec.target == id && r.spec.cmd == crate::runner::Cmd::Intake).map(|r| r.spec.run_id.clone()).unwrap_or_default()
}

fn chat_page(s: &AppState, c: Option<&Chat>) -> anyhow::Result<askama::Result<String>> {
    let cfg = s.config().map(|c| c.intake).unwrap_or_default();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let Some(c) = c else {
        return Ok(ChatPage {
            nav: pages::nav_for(s, "inbox")?,
            id: String::new(),
            messages: String::new(),
            running: String::new(),
            open: true,
            stalled: false,
            out_of_turns: false,
            max_turns: cfg.max_turns,
            max_text: cfg.max_text,
            turns: 0,
            req: String::new(),
            draft: None,
            today,
        }
        .render());
    };
    let running = running_of(s, &c.id);
    let (_, _, req) = state(c);
    let draft = c.last_draft().filter(|_| c.is_open() && running.is_empty()).and_then(|m| {
        let d = m.draft.as_ref()?;
        Some(DraftView {
            msg: m.id.clone(),
            title: d.title.clone(),
            prio_opts: pages::prio_opts(&d.priority),
            deadline: d.deadline.clone(),
            outcome: d.outcome.clone(),
            constraints: d.constraints.join("\n"),
            notes: d.notes.clone(),
            needs_plan_approval: d.needs_plan_approval,
        })
    });
    Ok(ChatPage {
        nav: pages::nav_for(s, "inbox")?,
        id: c.id.clone(),
        messages: c.messages.iter().map(message_html).collect(),
        stalled: running.is_empty() && c.awaiting_pm() && c.pm_turns() < cfg.max_turns,
        running,
        open: c.is_open(),
        out_of_turns: c.pm_turns() >= cfg.max_turns,
        max_turns: cfg.max_turns,
        max_text: cfg.max_text,
        turns: c.pm_turns(),
        req,
        draft,
        today,
    }
    .render())
}

// ---------- Handler ----------

pub async fn list_get(State(s): State<AppState>) -> Page {
    let rows = crate::chat::list(&s.0.root)
        .iter()
        .map(|c| {
            let (state, state_class, req) = state(c);
            Row { id: c.id.clone(), title: c.title(), started: c.started().replace('T', " ").chars().take(16).collect(), state, state_class, req }
        })
        .collect();
    html(ListPage { nav: pages::nav_for(&s, "inbox")?, rows }.render())
}

pub async fn new_get(State(s): State<AppState>) -> Page {
    if s.config().is_some_and(|c| !c.intake.enabled) {
        return Ok(Redirect::to("/inbox/new").into_response());
    }
    html(chat_page(&s, None)?)
}

pub async fn get(State(s): State<AppState>, Path(id): Path<String>) -> Page {
    match crate::chat::load(&s.0.root, &id) {
        Ok(c) => html(chat_page(&s, Some(&c))?),
        Err(_) => not_found(&id),
    }
}

/// Bắt đầu lượt PM. Không bắt đầu được (ngân sách, đang trả lời hội thoại khác…) thì báo đỏ; tin của CEO vẫn còn.
fn ask_pm(s: &AppState, id: &str) {
    if let Err(e) = s.start_run(id) {
        s.set_flash(&format!("PM chưa trả lời được: {e:#}"), true);
    }
}

pub async fn new_post(State(s): State<AppState>, h: HeaderMap, axum::Form(f): F) -> Page {
    if !super::same_origin(&h) {
        return forbidden();
    }
    let mut id = String::new();
    let r = s.apply("", |c| {
        let (i, ch) = c.chat_start(val(&f, "text"))?;
        id = i;
        Ok(ch)
    });
    if r.is_err() {
        return done(&s, r, "/chat/new".into());
    }
    ask_pm(&s, &id);
    Ok(Redirect::to(&format!("/chat/{id}")).into_response())
}

pub async fn post(State(s): State<AppState>, Path((id, action)): Path<(String, String)>, h: HeaderMap, axum::Form(f): F) -> Page {
    if !super::same_origin(&h) {
        return forbidden();
    }
    if !crate::chat::valid_id(&id) {
        return not_found(&id);
    }
    let to = format!("/chat/{id}");
    match action.as_str() {
        "send" => {
            let r = s.apply(&id, |c| c.chat_send(&id, val(&f, "text")));
            if r.is_ok() {
                ask_pm(&s, &id);
            }
            done(&s, r, to)
        }
        "retry" => {
            ask_pm(&s, &id);
            Ok(Redirect::to(&to).into_response())
        }
        "giao" => {
            let req = super::request_from(&f);
            let r = s.apply(&id, |c| c.chat_assign(&id, val(&f, "msg"), &req).map(|(_, ch)| ch));
            done(&s, r, to)
        }
        "dong" => {
            let r = s.apply(&id, |c| c.chat_close(&id));
            done(&s, r, to)
        }
        "stop" => {
            let run = running_of(&s, &id);
            if run.is_empty() || !s.stop_run(&run) {
                s.set_flash("PM không còn đang trả lời.", true);
            }
            Ok(Redirect::to(&to).into_response())
        }
        _ => not_found(&action),
    }
}
