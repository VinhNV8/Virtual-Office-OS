//! Dựng từng trang: lấy dữ liệu, tính sẵn chuỗi hiển thị, đổ vào template askama.

use super::AppState;
use super::data::{self, EventRow, ProjectRow, RunRow, TaskRow};
use super::fmt::{self, esc};
use crate::frontmatter;
use crate::model::Level;
use crate::office_view;
use anyhow::Result;
use askama::Template;
use chrono::{Datelike, Duration, Local, NaiveDate};
use std::collections::{BTreeMap, HashMap};

type R = Result<askama::Result<String>>;

// ---------- Khung chung ----------

pub struct Nav {
    pub active: &'static str,
    pub office: String,
    pub decisions: usize,
    pub inbox_new: usize,
    /// G17 Đợt 2: hội thoại đang mở mà tin cuối là của PM (chờ CEO trả lời)
    pub chat_waiting: usize,
    pub tasks: usize,
    pub projects: usize,
    pub agents: usize,
    pub today_tok: String,
    pub budget_tok: String,
    pub today_pct: i64,
    pub errors: usize,
    pub flash_msg: String,
    pub flash_err: bool,
    /// Lần chạy đang diễn ra: mã RUN, mô tả
    pub running: String,
    pub running_label: String,
    /// Dispatcher: `on` · `paused` · `limited` · `off` (chưa bật vòng tự chạy)
    pub disp_state: &'static str,
    pub disp_note: String,
    /// Việc Dispatcher sẽ giao tiếp theo
    pub disp_next: String,
    pub disp_next_href: String,
    /// G10: hiện mục Văn phòng; số chỗ tắc mức Cao (huy hiệu đỏ)
    pub office_on: bool,
    pub office_jam: usize,
    /// Số việc chạy cùng lúc (cố định hoặc tự điều chỉnh)
    pub disp_workers: String,
    /// G9.5: số chủ đề trong phòng dự án đang chờ CEO trả lời
    pub room_ceo: usize,
    /// B2.5: số đề xuất của nhân viên đang chờ CEO duyệt
    pub proposals: usize,
}

impl Nav {
    fn with_dispatcher(mut self, s: &AppState) -> Nav {
        let a = s.auto();
        self.disp_state = if !a.looping {
            "off"
        } else if a.paused {
            "paused"
        } else if a.until.is_some() {
            "limited"
        } else {
            "on"
        };
        self.disp_note = a.last;
        self.disp_workers = s.workers_label();
        if let Some(i) = crate::dispatcher::next(&s.queue()) {
            self.disp_next = format!("{} {} · {}", i.cmd.label(), i.target, fmt::agent_label(&i.agent));
            self.disp_next_href = i.href();
        }
        self
    }
    fn with_flash(mut self, f: Option<super::Flash>) -> Nav {
        if let Some(f) = f {
            self.flash_msg = f.msg;
            self.flash_err = f.error;
        }
        self
    }
    fn with_office(mut self, c: &Ctx) -> Nav {
        self.office_on = office_enabled(&c.s);
        if self.office_on {
            self.office_jam = office_input(c).map(|i| office_view::build(&i).high).unwrap_or(0);
        }
        self
    }
}

/// Dữ liệu dùng chung cho mọi trang (đọc 1 lần mỗi request).
struct Ctx {
    tasks: Vec<TaskRow>,
    projects: Vec<ProjectRow>,
    requests: Vec<data::RequestRow>,
    runs_all: Vec<RunRow>,
    agents: Vec<String>,
    /// Phòng ban trong vo.toml (`[depts.*]`)
    depts: Vec<String>,
    enabled: HashMap<String, bool>,
    daily_budget: i64,
    today: NaiveDate,
    indexed_at: String,
    s: AppState,
    c: rusqlite::Connection,
}

impl Ctx {
    fn load(s: &AppState) -> Result<Ctx> {
        let c = s.conn()?;
        let cfg = s.config();
        // G16: thứ tự theo `order` trong vo.toml, mặc định `ROLE_ORDER` / `DEPT_ORDER`
        let agents: Vec<String> = cfg.as_ref().map(|c| c.roles_sorted()).unwrap_or_default();
        let depts: Vec<String> = cfg.as_ref().map(|c| c.depts_sorted()).unwrap_or_default();
        Ok(Ctx {
            depts,
            tasks: data::tasks(&c, "")?,
            projects: data::projects(&c)?,
            requests: data::requests(&c)?,
            runs_all: data::runs(&c, "")?,
            enabled: cfg.as_ref().map(|c| c.agents.iter().map(|(k, v)| (k.clone(), v.enabled)).collect()).unwrap_or_default(),
            daily_budget: cfg.as_ref().map(|c| c.budget.daily_tokens as i64).unwrap_or(0),
            agents,
            today: s.0.today.lock().unwrap().unwrap_or_else(|| Local::now().date_naive()),
            indexed_at: data::indexed_at(&c),
            s: s.clone(),
            c,
        })
    }

    fn day(&self) -> String {
        self.today.format("%Y-%m-%d").to_string()
    }

    fn week_start(&self) -> String {
        (self.today - Duration::days(self.today.weekday().num_days_from_monday() as i64)).format("%Y-%m-%d").to_string()
    }

    fn runs_since(&self, since: &str) -> impl Iterator<Item = &RunRow> {
        let since = since.to_string();
        self.runs_all.iter().filter(move |r| r.started.as_str() >= since.as_str())
    }

    fn today_tokens(&self) -> i64 {
        let d = self.day();
        self.runs_since(&d).map(RunRow::fresh_tokens).sum()
    }

    fn decision_count(&self) -> usize {
        self.requests.iter().filter(|r| r.status == "awaiting_approval").count()
            + self.tasks.iter().filter(|t| t.status == "blocked").count()
            + self.s.error_count().min(1)
    }

    fn nav(&self, active: &'static str) -> Nav {
        let today = self.today_tokens();
        let runs = self.s.active_runs();
        Nav {
            active,
            office: self.s.config().map(|c| c.office.name).unwrap_or_else(|| "Virtual Office".into()),
            decisions: self.decision_count(),
            inbox_new: self.requests.iter().filter(|r| matches!(r.status.as_str(), "new" | "planning" | "awaiting_approval")).count(),
            chat_waiting: crate::chat::list(&self.s.0.root).iter().filter(|c| c.awaiting_ceo()).count(),
            tasks: self.tasks.iter().filter(|t| t.status != "cancelled").count(),
            projects: self.projects.iter().filter(|p| p.status != "cancelled").count(),
            agents: self.agents.len(),
            today_tok: fmt::tok(today),
            budget_tok: fmt::tok(self.daily_budget),
            today_pct: fmt::pct(today, self.daily_budget),
            errors: self.s.error_count(),
            flash_msg: String::new(),
            flash_err: false,
            running: runs.first().map(|r| r.spec.run_id.clone()).unwrap_or_default(),
            running_label: runs
                .first()
                .map(|r| {
                    let more = if runs.len() > 1 { format!(" (+{} việc khác)", runs.len() - 1) } else { String::new() };
                    format!("{} {} · {}{more}", r.spec.cmd.label(), r.spec.target, fmt::agent_label(&r.spec.agent))
                })
                .unwrap_or_default(),
            disp_state: "",
            disp_note: String::new(),
            disp_next: String::new(),
            disp_next_href: String::new(),
            disp_workers: String::new(),
            office_on: false,
            office_jam: 0,
            room_ceo: super::room::ceo_waiting(&self.c),
            proposals: crate::proposal::open_count(&self.s.0.root),
        }
        .with_dispatcher(&self.s)
        .with_flash(self.s.take_flash())
        .with_office(self)
    }

    fn task(&self, id: &str) -> Option<&TaskRow> {
        self.tasks.iter().find(|t| t.id == id)
    }

    /// Token mới đã dùng cho 1 task (hoặc REQ/dự án), và cache đọc.
    fn used_by(&self, ids: &[&str]) -> (i64, i64) {
        self.runs_all
            .iter()
            .filter(|r| ids.contains(&r.task_id.as_str()))
            .fold((0, 0), |(a, b), r| (a + r.fresh_tokens(), b + r.cache_read_tokens))
    }
}

/// Thanh bên cho trang ngoài file này (G9.5 phòng dự án).
pub(super) fn nav_for(s: &AppState, active: &'static str) -> Result<Nav> {
    Ok(Ctx::load(s)?.nav(active))
}

pub fn file_href(path: &str) -> String {
    format!("/file?path={}", urlencode(path))
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'/' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Link tới đối tượng theo ID: task → trang task, P → dự án, REQ → file.
fn ref_href(c: &Ctx, id: &str) -> String {
    if id.starts_with("T-") {
        format!("/tasks/{id}")
    } else if id.starts_with("P-") {
        format!("/projects?id={id}")
    } else if crate::chat::valid_id(id) {
        format!("/chat/{id}")
    } else if let Some(r) = c.requests.iter().find(|r| r.id == id) {
        file_href(&r.path)
    } else {
        String::new()
    }
}

// ---------- Mảnh dùng lại ----------

pub struct EventItem {
    pub when: String,
    pub who: String,
    pub color: &'static str,
    pub ref_id: String,
    pub href: String,
    pub msg: String,
    pub file: String,
    pub file_href: String,
}

fn event_items(c: &Ctx, ev: Vec<EventRow>) -> Vec<EventItem> {
    let today = c.day();
    ev.into_iter()
        .map(|e| {
            let (who, _, color) = fmt::agent(&e.actor);
            EventItem {
                when: if e.ts.starts_with(&today) { fmt::hhmm(&e.ts) } else { format!("{} {}", fmt::date_vn(&e.ts).get(..5).unwrap_or(""), fmt::hhmm(&e.ts)) },
                who,
                color,
                href: ref_href(c, &e.ref_id),
                ref_id: e.ref_id,
                msg: e.message,
                file_href: file_href(&e.path),
                file: e.path,
            }
        })
        .collect()
}

pub struct RunItem {
    pub id: String,
    pub href: String,
    pub task: String,
    pub task_href: String,
    pub agent: String,
    pub color: &'static str,
    pub started: String,
    pub dur: String,
    pub turns: i64,
    pub fresh: String,
    pub cache: String,
    pub cost: String,
    pub exit_label: &'static str,
    pub exit_class: &'static str,
    pub summary: String,
}

fn run_items<'a>(c: &Ctx, runs: impl Iterator<Item = &'a RunRow>) -> Vec<RunItem> {
    runs.map(|r| {
        let (label, _, color) = fmt::agent(&r.agent);
        let (el, ec) = fmt::status(&r.exit);
        RunItem {
            id: r.id.clone(),
            href: format!("/runs/{}", r.id),
            task: if r.task_id.is_empty() { "—".into() } else { r.task_id.clone() },
            task_href: ref_href(c, &r.task_id),
            agent: label,
            color,
            started: format!("{} {}", fmt::date_vn(&r.started), fmt::hhmm(&r.started)),
            dur: fmt::dur(r.duration_ms),
            turns: r.num_turns,
            fresh: fmt::tok(r.fresh_tokens()),
            cache: fmt::tok(r.cache_read_tokens),
            cost: fmt::usd(r.cost_usd),
            exit_label: el,
            exit_class: ec,
            summary: r.summary.chars().take(160).collect(),
        }
    })
    .collect()
}

pub struct Section {
    pub title: String,
    pub html: String,
}

/// Đọc file Markdown trong office, trả các mục (trừ những mục trong `skip`).
fn file_sections(c: &Ctx, rel: &str, skip: &[&str]) -> (Vec<Section>, String) {
    let raw = std::fs::read_to_string(c.s.0.root.join(rel)).unwrap_or_default();
    let body = frontmatter::parse(&raw).map(|d| d.body).unwrap_or_default();
    let secs = fmt::split_sections(&body)
        .into_iter()
        .filter(|(h, _)| !skip.contains(&h.as_str()))
        .map(|(title, md)| Section { title, html: fmt::markdown(&md) })
        .collect();
    (secs, raw)
}

pub struct Opt {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

pub(super) fn prio_opts(sel: &str) -> Vec<Opt> {
    ["urgent", "high", "medium", "low"]
        .iter()
        .map(|p| Opt { value: p.to_string(), label: fmt::priority(p).0.into(), selected: *p == sel })
        .collect()
}

// ---------- Tổng quan ----------

pub struct DecisionItem {
    pub tag: &'static str,
    pub tag_class: &'static str,
    pub title: String,
    pub meta: String,
    pub href: String,
    pub since: String,
}

fn decision_items(c: &Ctx) -> Vec<DecisionItem> {
    let mut v = vec![];
    for r in c.requests.iter().filter(|r| r.status == "awaiting_approval") {
        let p = c.projects.iter().find(|p| p.id == r.project_id);
        let n = p.map(|p| c.tasks.iter().filter(|t| t.project_id == p.id && wave_of(p, t) == r.id).count()).unwrap_or(0);
        let extends = p.is_some_and(|p| p.ongoing || p.requests.iter().any(|x| x != &r.id));
        v.push(DecisionItem {
            tag: "Duyệt kế hoạch",
            tag_class: "st-doing",
            title: format!("{} · {}", r.id, r.title),
            meta: if r.project_id.is_empty() {
                "PM đã lập kế hoạch".into()
            } else if extends {
                format!("PM thêm đợt vào {} ({n} việc)", r.project_id)
            } else {
                format!("PM đề xuất {} ({n} việc)", r.project_id)
            },
            href: format!("/decisions#{}", r.id),
            since: format!("cập nhật {}", r.updated.get(..16).map(fmt::hhmm).unwrap_or_default()),
        });
    }
    for t in c.tasks.iter().filter(|t| t.status == "blocked") {
        v.push(DecisionItem {
            tag: "Việc bị chặn",
            tag_class: "st-blocked",
            title: format!("{} · {}", t.id, t.title),
            meta: format!("{}: {}", fmt::agent_label(&t.owner), t.blocked_reason),
            href: format!("/tasks/{}", t.id),
            since: String::new(),
        });
    }
    for (id, title) in crate::proposal::worse_edits(&c.s.0.root) {
        v.push(DecisionItem {
            tag: "Bản sửa kém hơn",
            tag_class: "st-blocked",
            title: format!("{id} · {title}"),
            meta: "Đo 5 việc sau khi áp: đạt ngay lần đầu thấp hơn lúc duyệt. Xem và cân nhắc Hoàn tác".into(),
            href: format!("/proposals#{id}"),
            since: String::new(),
        });
    }
    let errors = c.s.error_count();
    if errors > 0 {
        v.push(DecisionItem {
            tag: "Lỗi dữ liệu",
            tag_class: "st-blocked",
            title: format!("{errors} lỗi trong file office/"),
            meta: "Hệ thống không chạy việc có file lỗi. Xem chi tiết để sửa".into(),
            href: "/decisions".into(),
            since: String::new(),
        });
    }
    v
}

pub struct ProjectProgress {
    pub id: String,
    pub title: String,
    pub done: usize,
    pub total: usize,
    pub pct: i64,
    pub status_label: &'static str,
    pub status_class: &'static str,
    pub lead: String,
    pub due: String,
    pub late: bool,
    pub selected: bool,
}

fn project_progress(c: &Ctx, p: &ProjectRow) -> ProjectProgress {
    let ts: Vec<&TaskRow> = c.tasks.iter().filter(|t| t.project_id == p.id && t.status != "cancelled").collect();
    let done = ts.iter().filter(|t| t.status == "done").count();
    let mut owners: Vec<String> = ts.iter().map(|t| fmt::agent_label(&t.owner)).collect();
    owners.sort();
    owners.dedup();
    let (sl, sc) = fmt::status(&p.status);
    let late = !p.deadline.is_empty() && p.status != "done" && p.deadline < c.day();
    ProjectProgress {
        id: p.id.clone(),
        title: p.title.clone(),
        done,
        total: ts.len(),
        pct: fmt::pct(done as i64, ts.len() as i64),
        status_label: sl,
        status_class: sc,
        lead: if owners.is_empty() { "PM".into() } else { format!("PM · {}", owners.join(", ")) },
        due: if p.deadline.is_empty() { "Không đặt hạn".into() } else if late { format!("Hạn {} · trễ hạn", fmt::date_vn(&p.deadline)) } else { format!("Hạn {}", fmt::date_vn(&p.deadline)) },
        late,
        selected: false,
    }
}

pub struct QueueItem {
    pub id: String,
    pub title: String,
    pub agent: String,
}

/// 1 dòng hàng đợi Dispatcher trên Tổng quan (G6.9).
pub struct DispItem {
    pub n: usize,
    pub target: String,
    pub href: String,
    pub title: String,
    pub cmd: &'static str,
    pub agent: String,
    pub prio_label: String,
    pub prio_class: String,
    pub wait: String,
    /// G12.4: "chạy bằng Codex (dự phòng)" khi bộ não của vai trò đang hết lượt gói
    pub brain_note: String,
}

pub struct AgentLine {
    pub name: String,
    pub label: String,
    pub ini: String,
    pub color: &'static str,
    pub now: String,
    pub state: &'static str,
    pub dot: &'static str,
    pub week_tok: String,
    pub selected: bool,
}

fn agent_line(c: &Ctx, name: &str) -> AgentLine {
    let (label, ini, color) = fmt::agent(name);
    let enabled = c.enabled.get(name).copied().unwrap_or(false);
    let doing = c.tasks.iter().find(|t| t.owner == name && t.status == "doing");
    let review_own = c.tasks.iter().find(|t| t.owner == name && t.status == "review");
    let review_all = c.tasks.iter().filter(|t| t.status == "review").count();
    let (now, state, dot) = if !enabled {
        ("Đã tắt".to_string(), "Tắt", "dot-off")
    } else if let Some(t) = doing {
        (format!("Đang làm {} · {}", t.id, t.title), "Đang làm", "dot-doing")
    } else if name == "reviewer" && review_all > 0 {
        (format!("{review_all} việc chờ kiểm duyệt"), "Có việc", "dot-wait")
    } else if let Some(t) = review_own {
        (format!("Chờ · {} đang chờ kiểm duyệt", t.id), "Chờ", "dot-wait")
    } else {
        let last = c.runs_all.iter().find(|r| r.agent == name);
        (
            match last {
                Some(r) => format!("Rảnh · lần chạy cuối {} {}", fmt::date_vn(&r.started), fmt::hhmm(&r.started)),
                None => "Rảnh · chưa chạy lần nào".into(),
            },
            "Rảnh",
            "dot-idle",
        )
    };
    let week = c.week_start();
    AgentLine {
        name: name.into(),
        label,
        ini,
        color,
        now,
        state,
        dot,
        week_tok: fmt::tok(c.runs_since(&week).filter(|r| r.agent == name).map(RunRow::fresh_tokens).sum()),
        selected: false,
    }
}

#[derive(Template)]
#[template(path = "dashboard.html")]
struct DashboardPage {
    nav: Nav,
    date_line: String,
    summary: String,
    decisions: Vec<DecisionItem>,
    doing: Vec<QueueItem>,
    review: usize,
    /// G9.5: task chờ đồng nghiệp trả lời
    waiting: usize,
    blocked: usize,
    blocked_hint: String,
    done_week: usize,
    /// "↑ 4 so với tuần trước (12)"
    done_trend: String,
    today_tok: String,
    budget_tok: String,
    today_pct: i64,
    cache_today: String,
    projects: Vec<ProjectProgress>,
    queue: Vec<DispItem>,
    queue_more: usize,
    agents: Vec<AgentLine>,
    events: Vec<EventItem>,
}

fn queue_items<'a>(ts: impl Iterator<Item = &'a TaskRow>) -> Vec<QueueItem> {
    ts.map(|t| QueueItem { id: t.id.clone(), title: t.title.clone(), agent: fmt::agent_label(&t.owner) }).collect()
}

/// Hàng đợi đúng thứ tự Dispatcher sẽ chạy (`dispatcher::queue`), kèm lý do việc nào đang chờ.
fn disp_items(s: &AppState) -> Vec<DispItem> {
    s.queue()
        .into_iter()
        .enumerate()
        .map(|(i, mut q)| {
            let (pl, pc) = fmt::priority(q.priority.as_str());
            let brain_note = limit_wait(s, &mut q).map(|b| format!("chạy bằng {} (dự phòng)", b.label())).unwrap_or_default();
            DispItem {
                n: i + 1,
                href: q.href(),
                title: q.title.clone(),
                cmd: q.cmd.label(),
                agent: fmt::agent_label(&q.agent),
                prio_label: pl.to_string(),
                prio_class: pc.to_string(),
                wait: q.wait.clone().unwrap_or_default(),
                brain_note,
                target: q.target,
            }
        })
        .collect()
}

/// G12.4: việc sẵn sàng mà bộ não của vai trò (và bộ não dự phòng) đang hết lượt gói thì ghi lý do chờ vào `q.wait`.
/// Trả về bộ não dự phòng nếu việc sẽ chạy bằng nó.
fn limit_wait(s: &AppState, q: &mut crate::dispatcher::Item) -> Option<crate::brain::Brain> {
    if !q.ready() {
        return None;
    }
    match s.brain_for(q) {
        Ok(b) => b,
        Err(why) => {
            q.wait = Some(why);
            None
        }
    }
}

pub fn dashboard(s: &AppState) -> R {
    let c = Ctx::load(s)?;
    let decisions = decision_items(&c);
    let active = c.projects.iter().filter(|p| p.status == "active").count();
    let working = c.tasks.iter().filter(|t| t.status == "doing").count();
    let blocked: Vec<&TaskRow> = c.tasks.iter().filter(|t| t.status == "blocked").collect();
    let week = c.week_start();
    let prev_week = (c.today - Duration::days(c.today.weekday().num_days_from_monday() as i64 + 7)).format("%Y-%m-%d").to_string();
    // Giờ dòng Log cuối của mỗi task đã xong ≈ lúc xong: đếm tuần này và tuần trước (để so sánh)
    let done_at: Vec<String> = c
        .tasks
        .iter()
        .filter(|t| t.status == "done")
        .filter_map(|t| data::events(&c.c, &[t.id.as_str()], 1).ok().and_then(|e| e.into_iter().next()).map(|e| e.ts))
        .collect();
    let done_week = done_at.iter().filter(|ts| **ts >= week).count();
    let done_prev = done_at.iter().filter(|ts| **ts >= prev_week && **ts < week).count();
    let today = c.today_tokens();
    let d = c.day();
    let page = DashboardPage {
        date_line: format!(
            "{}, {} · cập nhật {}",
            fmt::weekday_vn(c.today),
            c.today.format("%d/%m/%Y"),
            fmt::hhmm(&c.indexed_at)
        ),
        summary: format!("{active} dự án đang chạy · {working} việc đang làm · {} việc cần bạn quyết định", decisions.len()),
        doing: queue_items(c.tasks.iter().filter(|t| t.status == "doing")),
        review: c.tasks.iter().filter(|t| t.status == "review").count(),
        waiting: c.tasks.iter().filter(|t| t.status == "waiting").count(),
        blocked: blocked.len(),
        blocked_hint: blocked.first().map(|t| format!("{} · {}", t.id, t.blocked_reason)).unwrap_or_else(|| "Không có việc nào bị chặn".into()),
        done_week,
        done_trend: match done_week as i64 - done_prev as i64 {
            0 => format!("bằng tuần trước ({done_prev})"),
            d if d > 0 => format!("↑ {d} so với tuần trước ({done_prev})"),
            d => format!("↓ {} so với tuần trước ({done_prev})", -d),
        },
        today_tok: fmt::tok(today),
        budget_tok: fmt::tok(c.daily_budget),
        today_pct: fmt::pct(today, c.daily_budget),
        cache_today: fmt::tok(c.runs_since(&d).map(|r| r.cache_read_tokens).sum()),
        projects: {
            // Dự án đang chạy / chờ duyệt trước, rồi dự án mới nhất; tối đa 5
            let mut ps: Vec<&ProjectRow> = c.projects.iter().filter(|p| p.status != "cancelled").collect();
            ps.sort_by_key(|p| (!matches!(p.status.as_str(), "active" | "proposed"), std::cmp::Reverse(p.id.clone())));
            ps.into_iter().take(5).map(|p| project_progress(&c, p)).collect()
        },
        queue: {
            let mut q = disp_items(s);
            q.truncate(10);
            q
        },
        queue_more: s.queue().len().saturating_sub(10),
        agents: c.agents.iter().map(|a| agent_line(&c, a)).collect(),
        events: event_items(&c, data::events(&c.c, &[], 10)?),
        decisions,
        nav: c.nav("dashboard"),
    };
    Ok(page.render())
}

// ---------- Văn phòng trực quan (G10) ----------

/// "2026-12-03 14:11", "2026-12-03T14:11:01"… → giờ. Không đọc được → `None` (không đoán thời gian).
fn parse_ts(ts: &str) -> Option<chrono::NaiveDateTime> {
    let t = ts.trim().replace('T', " ");
    let t = t.get(..16).unwrap_or(&t);
    chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").ok()
}

/// Gom dữ liệu đang có (index, hàng đợi Dispatcher, lần chạy đang diễn ra) cho [`office_view::build`].
fn office_input(c: &Ctx) -> Result<office_view::Input> {
    let cfg = c.s.config();
    let last = data::last_event_at(&c.c)?;
    let since = |id: &str| last.get(id).and_then(|t| parse_ts(t));
    let a = c.s.auto();
    Ok(office_view::Input {
        now: Some(crate::runner::now()),
        cfg: cfg.as_ref().map(|c| c.office_view.clone()).unwrap_or_default(),
        depts: c
            .depts
            .iter()
            .map(|d| (d.clone(), fmt::dept_label(d), cfg.as_ref().and_then(|c| c.depts.get(d)).is_some_and(|x| x.enabled)))
            .collect(),
        roles: c.agents.iter().map(|r| (r.clone(), fmt::agent_label(r), c.enabled.get(r).copied().unwrap_or(false))).collect(),
        tasks: c
            .tasks
            .iter()
            .map(|t| office_view::TaskIn {
                id: t.id.clone(),
                title: t.title.clone(),
                owner: t.owner.clone(),
                dept: t.dept.clone(),
                status: t.status.clone(),
                priority: t.priority.clone(),
                attempts: t.attempts,
                depends_on: t.depends_on.clone(),
                blocked_reason: t.blocked_reason.clone(),
                since: since(&t.id),
            })
            .collect(),
        requests: c
            .requests
            .iter()
            .map(|r| office_view::ReqIn {
                id: r.id.clone(),
                title: r.title.clone(),
                status: r.status.clone(),
                priority: r.priority.clone(),
                since: since(&r.id).or_else(|| parse_ts(&r.updated)),
            })
            .collect(),
        queue: c
            .s
            .queue()
            .into_iter()
            .map(|mut q| {
                limit_wait(&c.s, &mut q);
                q
            })
            .map(|q| office_view::QueueIn { target: q.target, agent: q.agent, title: q.title, priority: q.priority.as_str().to_string(), wait: q.wait })
            .collect(),
        runs: c
            .s
            .active_runs()
            .iter()
            .filter(|r| !r.done())
            .map(|r| {
                let ev = r.events.lock().unwrap();
                office_view::RunIn {
                    run_id: r.spec.run_id.clone(),
                    target: r.spec.target.clone(),
                    agent: r.spec.agent.clone(),
                    started: r.spec.started,
                    timeout_minutes: (r.spec.timeout.as_secs() / 60) as i64,
                    last_tool: ev.iter().rev().find(|e| e.kind == "tool").map(|e| e.text.clone()).unwrap_or_default(),
                    last_event_t: ev.last().map(|e| e.t),
                }
            })
            .collect(),
        disp: office_view::DispIn {
            looping: a.looping,
            paused: a.paused,
            limited_until: a.until,
            slots: c.s.workers(),
            workers_label: c.s.workers_label(),
            note: a.last,
            daily_used: c.today_tokens(),
            daily_budget: c.daily_budget,
        },
        errors: c.s.error_count(),
    })
}

/// Màn Văn phòng đã dựng, hoặc `None` khi `[office_view] enabled = false`.
pub fn office_view_of(s: &AppState) -> Result<Option<office_view::View>> {
    if !office_enabled(s) {
        return Ok(None);
    }
    let c = Ctx::load(s)?;
    Ok(Some(office_view::build(&office_input(&c)?)))
}

pub fn office_enabled(s: &AppState) -> bool {
    s.config().is_some_and(|c| c.office_view.enabled)
}

#[derive(Template)]
#[template(path = "office.html")]
struct OfficePage {
    nav: Nav,
    v: office_view::View,
    clock: String,
}

#[derive(Template)]
#[template(path = "office_body.html")]
struct OfficeBody {
    v: office_view::View,
    clock: String,
}

fn clock() -> String {
    crate::runner::now().format("%H:%M:%S").to_string()
}

/// Trang `/office`. `None` = đang tắt.
pub fn office(s: &AppState) -> Result<Option<askama::Result<String>>> {
    if !office_enabled(s) {
        return Ok(None);
    }
    let c = Ctx::load(s)?;
    let v = office_view::build(&office_input(&c)?);
    Ok(Some(OfficePage { nav: c.nav("office"), v, clock: clock() }.render()))
}

/// Phần thân của `/office` (trang hỏi lại mỗi 2 giây rồi thay vào, không tải lại cả trang).
pub fn office_live(s: &AppState) -> Result<Option<askama::Result<String>>> {
    Ok(office_view_of(s)?.map(|v| OfficeBody { v, clock: clock() }.render()))
}

// ---------- Bảng công việc ----------

pub struct Card {
    pub id: String,
    pub title: String,
    pub project: String,
    pub owner: String,
    /// Tên phòng ban hiển thị (rỗng nếu task không ghi `dept`)
    pub dept: String,
    pub color: &'static str,
    pub pr_label: &'static str,
    pub pr_class: &'static str,
    pub criteria: String,
    pub attempts: i64,
    pub blocked_reason: String,
}

pub struct Column {
    pub label: &'static str,
    pub class: &'static str,
    pub cards: Vec<Card>,
}

#[derive(Template)]
#[template(path = "board.html")]
struct BoardPage {
    nav: Nav,
    projects: Vec<Opt>,
    owners: Vec<Opt>,
    depts: Vec<Opt>,
    columns: Vec<Column>,
    shown: usize,
    filtered: bool,
}

pub fn board(s: &AppState, project: Option<&str>, owner: Option<&str>, dept: Option<&str>) -> R {
    let c = Ctx::load(s)?;
    let project = project.filter(|p| !p.is_empty());
    let owner = owner.filter(|p| !p.is_empty());
    let dept = dept.filter(|p| !p.is_empty());
    let keep = |t: &&TaskRow| {
        project.is_none_or(|p| t.project_id == p) && owner.is_none_or(|o| t.owner == o) && dept.is_none_or(|d| t.dept == d)
    };
    let mut columns = vec![];
    let mut shown = 0;
    for st in ["todo", "doing", "waiting", "review", "done", "blocked"] {
        let (label, class) = fmt::status(st);
        let mut ts: Vec<&TaskRow> = c.tasks.iter().filter(|t| t.status == st).filter(keep).collect();
        // G9.3: cột "Chờ đồng nghiệp" chỉ hiện khi có task đang chờ
        if st == "waiting" && ts.is_empty() {
            continue;
        }
        ts.sort_by(|a, b| (fmt::priority_rank(&a.priority), &a.id).cmp(&(fmt::priority_rank(&b.priority), &b.id)));
        shown += ts.len();
        columns.push(Column {
            label,
            class,
            cards: ts
                .into_iter()
                .map(|t| {
                    let (owner, _, color) = fmt::agent(&t.owner);
                    let (pl, pc) = fmt::priority(&t.priority);
                    Card {
                        id: t.id.clone(),
                        title: t.title.clone(),
                        project: t.project_id.clone(),
                        owner,
                        dept: fmt::dept_label(&t.dept),
                        color,
                        pr_label: pl,
                        pr_class: pc,
                        criteria: if t.criteria_total > 0 { format!("{}/{}", t.criteria_done, t.criteria_total) } else { String::new() },
                        attempts: t.attempts,
                        blocked_reason: t.blocked_reason.clone(),
                    }
                })
                .collect(),
        });
    }
    let page = BoardPage {
        projects: c.projects.iter().map(|p| Opt { value: p.id.clone(), label: format!("{} · {}", p.id, p.title), selected: project == Some(p.id.as_str()) }).collect(),
        owners: c.agents.iter().map(|a| Opt { value: a.clone(), label: fmt::agent_label(a), selected: owner == Some(a.as_str()) }).collect(),
        depts: c.depts.iter().map(|d| Opt { value: d.clone(), label: fmt::dept_label(d), selected: dept == Some(d.as_str()) }).collect(),
        columns,
        shown,
        filtered: project.is_some() || owner.is_some() || dept.is_some(),
        nav: c.nav("board"),
    };
    Ok(page.render())
}

// ---------- Chi tiết task ----------

pub struct DepItem {
    pub id: String,
    pub title: String,
    pub status_label: &'static str,
    pub status_class: &'static str,
}

pub struct FileLink {
    pub path: String,
    pub href: String,
    pub exists: bool,
}

#[derive(Template)]
#[template(path = "task.html")]
struct TaskPage {
    nav: Nav,
    id: String,
    title: String,
    project_id: String,
    project_title: String,
    status_label: &'static str,
    status_class: &'static str,
    pr_label: &'static str,
    pr_class: &'static str,
    owner: String,
    owner_color: &'static str,
    /// Mã phòng ban (để lọc Board) và tên hiển thị. Rỗng nếu task không ghi `dept`
    dept: String,
    dept_label: String,
    attempts: i64,
    created: String,
    deadline: String,
    blocked_reason: String,
    criteria: String,
    path: String,
    path_href: String,
    tab: String,
    sections: Vec<Section>,
    outputs: Vec<FileLink>,
    events: Vec<EventItem>,
    runs: Vec<RunItem>,
    raw: String,
    /// G9.5: phần Phòng dự án (HTML dựng sẵn, rỗng nếu không có)
    room: String,
    /// B6: phần Repo code thật (HTML dựng sẵn, rỗng nếu task không có `repo`)
    repo: String,
    deps: Vec<DepItem>,
    dependents: Vec<DepItem>,
    used: String,
    cache: String,
    budget: String,
    used_pct: i64,
    over: bool,
    // G4: điều hành
    status: String,
    locked: bool,
    closed: bool,
    prio_opts: Vec<Opt>,
    deadline_raw: String,
    unblock: BlockedCard,
    criteria_open: i64,
    // G5: chạy agent
    run_label: String,
    run_note: String,
    active_run: String,
}

fn dep_item(c: &Ctx, id: &str) -> DepItem {
    match c.task(id) {
        Some(t) => {
            let (l, cl) = fmt::status(&t.status);
            DepItem { id: id.into(), title: t.title.clone(), status_label: l, status_class: cl }
        }
        None => DepItem { id: id.into(), title: "không tồn tại".into(), status_label: "Lỗi", status_class: "st-blocked" },
    }
}

/// Nút chạy agent trên trang task: (nhãn nút, ghi chú/lý do không chạy được, mã RUN đang chạy trên task này).
fn run_button(c: &Ctx, t: &TaskRow) -> (String, String, String) {
    let runs = c.s.active_runs();
    if let Some(r) = runs.iter().find(|r| r.spec.target == t.id) {
        return (String::new(), String::new(), r.spec.run_id.clone());
    }
    let workers = c.s.workers();
    if runs.len() >= workers && matches!(t.status.as_str(), "todo" | "doing" | "review") {
        let ids: Vec<String> = runs.iter().map(|r| format!("{} ({})", r.spec.run_id, r.spec.target)).collect();
        return (String::new(), format!("Đang chạy đủ {workers} việc: {}. Chờ 1 việc xong.", ids.join(", ")), String::new());
    }
    // Trùng vùng ghi với 1 việc đang chạy
    if let Some(w) = c.s.queue().into_iter().find(|i| i.target == t.id && i.held).and_then(|i| i.wait) {
        return (String::new(), w, String::new());
    }
    let who = fmt::agent_label(&t.owner);
    match t.status.as_str() {
        "todo" => {
            let open: Vec<&str> = t.depends_on.iter().filter(|d| c.task(d).is_none_or(|x| x.status != "done")).map(String::as_str).collect();
            let active = c.projects.iter().any(|p| p.id == t.project_id && p.status == "active");
            if !open.is_empty() {
                (String::new(), format!("Chờ {} xong mới chạy được.", open.join(", ")), String::new())
            } else if !active {
                (String::new(), format!("Dự án {} chưa được duyệt.", t.project_id), String::new())
            } else if !t.request.is_empty() && !c.requests.iter().any(|r| r.id == t.request && matches!(r.status.as_str(), "approved" | "done")) {
                (String::new(), format!("Đợt {} chưa được duyệt kế hoạch.", t.request), String::new())
            } else {
                (format!("▶ Giao {who} làm"), format!("Giao {} cho nhân viên AI. Việc chuyển sang Đang làm.", t.id), String::new())
            }
        }
        "doing" => ("▶ Chạy lại".into(), "Việc đang làm nhưng không có lượt chạy nào (máy tắt giữa chừng?).".into(), String::new()),
        "review" => ("▶ Giao Reviewer kiểm duyệt".into(), format!("Chạy /review {} bằng Claude.", t.id), String::new()),
        "waiting" => (String::new(), "Đang chờ đồng nghiệp trả lời trong phòng dự án (xem Log). Có trả lời thì Điều phối tự giao lại.".into(), String::new()),
        _ => (String::new(), String::new(), String::new()),
    }
}

pub fn task(s: &AppState, id: &str, tab: &str) -> Result<Option<askama::Result<String>>> {
    let c = Ctx::load(s)?;
    let Some(t) = c.task(id) else { return Ok(None) };
    let (sections, raw) = file_sections(&c, &t.path, &["Log"]);
    let project_dir = t.path.split("/tasks/").next().unwrap_or("").to_string();
    // Mục Output: mỗi dòng "- đường/dẫn" là 1 file đầu ra (tính từ office/ hoặc từ thư mục dự án)
    let outputs = raw
        .replace("\r\n", "\n")
        .split("\n## Output")
        .nth(1)
        .map(|rest| rest.split("\n## ").next().unwrap_or("").to_string())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().strip_prefix("- "))
        .map(|l| l.trim().trim_matches('`').split_whitespace().next().unwrap_or("").to_string())
        .filter(|p| !p.is_empty())
        .map(|p| {
            let full = if c.s.0.root.join(&p).exists() { p.clone() } else { format!("{project_dir}/{p}") };
            let exists = c.s.0.root.join(&full).is_file();
            FileLink { href: file_href(&full), path: full, exists }
        })
        .collect();
    let (used, cache) = c.used_by(&[id]);
    let run_btn = run_button(&c, t);
    let (sl, sc) = fmt::status(&t.status);
    let (pl, pc) = fmt::priority(&t.priority);
    let (owner, _, owner_color) = fmt::agent(&t.owner);
    let page = TaskPage {
        id: t.id.clone(),
        title: t.title.clone(),
        project_title: c.projects.iter().find(|p| p.id == t.project_id).map(|p| p.title.clone()).unwrap_or_default(),
        project_id: t.project_id.clone(),
        status_label: sl,
        status_class: sc,
        pr_label: pl,
        pr_class: pc,
        owner,
        owner_color,
        dept: t.dept.clone(),
        dept_label: fmt::dept_label(&t.dept),
        attempts: t.attempts,
        created: fmt::date_vn(&t.created),
        deadline: if t.deadline.is_empty() { "Không đặt".into() } else { fmt::date_vn(&t.deadline) },
        blocked_reason: t.blocked_reason.clone(),
        criteria: format!("{}/{}", t.criteria_done, t.criteria_total),
        path_href: file_href(&t.path),
        path: t.path.clone(),
        tab: if ["overview", "log", "raw"].contains(&tab) { tab.into() } else { "overview".into() },
        sections,
        outputs,
        events: event_items(&c, data::events(&c.c, &[id], 500)?),
        runs: run_items(&c, c.runs_all.iter().filter(|r| r.task_id == id)),
        room: super::room::task_panel(&c.c, &t.id, &t.status),
        repo: super::repo::task_panel(&c.s.0.root, c.s.config().as_ref(), &t.path, &t.id, &t.status, &c.runs_all.iter().filter(|r| r.task_id == id).map(|r| r.id.clone()).collect::<Vec<_>>()),
        raw,
        deps: t.depends_on.iter().map(|d| dep_item(&c, d)).collect(),
        dependents: c.tasks.iter().filter(|x| x.depends_on.iter().any(|d| d == id)).map(|x| dep_item(&c, &x.id)).collect(),
        used: fmt::tok(used),
        cache: fmt::tok(cache),
        budget: fmt::tok(t.budget_tokens),
        used_pct: fmt::pct(used, t.budget_tokens),
        over: used > t.budget_tokens && t.budget_tokens > 0,
        status: t.status.clone(),
        locked: t.status == "doing",
        closed: matches!(t.status.as_str(), "done" | "cancelled"),
        prio_opts: prio_opts(&t.priority),
        deadline_raw: t.deadline.clone(),
        criteria_open: t.criteria_total - t.criteria_done,
        run_label: run_btn.0,
        run_note: run_btn.1,
        active_run: run_btn.2,
        unblock: blocked_card(t, c.s.config().map(|c| c.dispatcher.max_attempts).unwrap_or(2), format!("/tasks/{id}")),
        nav: c.nav("board"),
    };
    Ok(Some(page.render()))
}

// ---------- Dự án ----------

pub struct MixSeg {
    pub label: &'static str,
    pub class: &'static str,
    pub count: usize,
    pub pct: i64,
}

pub struct TaskLine {
    pub id: String,
    pub title: String,
    pub owner: String,
    pub color: &'static str,
    pub status_label: &'static str,
    pub status_class: &'static str,
    pub tok: String,
}

/// G14: 1 đợt của dự án = 1 yêu cầu (REQ) và các việc của nó.
pub struct Wave {
    /// Mã REQ, rỗng = nhóm "Việc khác" (task cũ không ghi đợt, giao ban...)
    pub id: String,
    pub title: String,
    pub href: String,
    pub status_label: &'static str,
    pub status_class: &'static str,
    pub done: usize,
    pub total: usize,
    pub pct: i64,
    pub tok: String,
    /// Mở sẵn khi đợt còn việc chưa xong
    pub open: bool,
    pub tasks: Vec<TaskLine>,
}

pub struct ProjectDetail {
    pub p: ProjectProgress,
    pub goal: String,
    pub ongoing: bool,
    pub used: String,
    pub budget: String,
    pub used_pct: i64,
    pub mix: Vec<MixSeg>,
    pub waves: Vec<Wave>,
    pub sections: Vec<Section>,
    pub events: Vec<EventItem>,
    pub path_href: String,
}

/// Mục trong danh sách dự án, kèm tiêu đề nhóm khi bắt đầu 1 nhóm mới.
pub struct ProjectListItem {
    pub p: ProjectProgress,
    /// Tiêu đề nhóm (Thường trực / Đang mở / Đã xong), rỗng nếu cùng nhóm với mục trước
    pub group: &'static str,
    pub ongoing: bool,
    pub waves: usize,
}

#[derive(Template)]
#[template(path = "projects.html")]
struct ProjectsPage {
    nav: Nav,
    list: Vec<ProjectListItem>,
    cur: Option<ProjectDetail>,
}

/// Nhóm của dự án trong danh sách: 0 thường trực, 1 đang mở, 2 đã xong / huỷ.
fn project_group(p: &ProjectRow) -> u8 {
    if p.ongoing {
        0
    } else if matches!(p.status.as_str(), "active" | "proposed") {
        1
    } else {
        2
    }
}

/// Đợt của task: `request` nếu có; task cũ trong dự án chỉ có 1 yêu cầu thì thuộc yêu cầu đó; còn lại là "Việc khác".
fn wave_of<'a>(p: &'a ProjectRow, t: &'a TaskRow) -> &'a str {
    if !t.request.is_empty() {
        &t.request
    } else if p.requests.len() == 1 {
        &p.requests[0]
    } else {
        ""
    }
}

fn task_line(c: &Ctx, t: &TaskRow) -> TaskLine {
    let (owner, _, color) = fmt::agent(&t.owner);
    let (l, cl) = fmt::status(&t.status);
    TaskLine { id: t.id.clone(), title: t.title.clone(), owner, color, status_label: l, status_class: cl, tok: fmt::tok(c.used_by(&[t.id.as_str()]).0) }
}

fn project_waves(c: &Ctx, p: &ProjectRow, ts: &[&TaskRow]) -> Vec<Wave> {
    let mut keys: Vec<&str> = p.requests.iter().map(String::as_str).collect();
    for t in ts {
        let w = wave_of(p, t);
        if !keys.contains(&w) {
            keys.push(w);
        }
    }
    // Đợt mới nhất lên trên; "Việc khác" cuối cùng
    let (named, other): (Vec<&str>, Vec<&str>) = keys.into_iter().partition(|k| !k.is_empty());
    named
        .into_iter()
        .rev()
        .chain(other)
        .map(|k| {
            let wt: Vec<&&TaskRow> = ts.iter().filter(|t| wave_of(p, t) == k).collect();
            let live: Vec<&&&TaskRow> = wt.iter().filter(|t| t.status != "cancelled").collect();
            let done = live.iter().filter(|t| t.status == "done").count();
            let mut ids: Vec<&str> = wt.iter().map(|t| t.id.as_str()).collect();
            if !k.is_empty() {
                ids.push(k);
            }
            let req = c.requests.iter().find(|r| r.id == k);
            let (sl, sc) = req.map(|r| fmt::status(&r.status)).unwrap_or(("", ""));
            Wave {
                id: k.to_string(),
                title: if k.is_empty() { "Việc khác (không ghi đợt)".into() } else { req.map(|r| r.title.clone()).unwrap_or_default() },
                href: if k.is_empty() { String::new() } else { ref_href(c, k) },
                status_label: sl,
                status_class: sc,
                done,
                total: live.len(),
                pct: fmt::pct(done as i64, live.len() as i64),
                tok: fmt::tok(c.used_by(&ids).0),
                open: done < live.len() || live.is_empty(),
                tasks: wt.iter().map(|t| task_line(c, t)).collect(),
            }
        })
        .collect()
}

pub fn projects(s: &AppState, id: Option<&str>) -> R {
    let c = Ctx::load(s)?;
    let pick = id
        .and_then(|id| c.projects.iter().find(|p| p.id == id))
        .or_else(|| c.projects.iter().rev().find(|p| p.status == "active" && !p.ongoing))
        .or_else(|| c.projects.iter().find(|p| p.status == "active"))
        .or_else(|| c.projects.last());
    let cur = pick.map(|p| {
        let ts: Vec<&TaskRow> = c.tasks.iter().filter(|t| t.project_id == p.id).collect();
        let mut ids: Vec<&str> = ts.iter().map(|t| t.id.as_str()).collect();
        ids.push(&p.id);
        ids.extend(p.requests.iter().map(String::as_str));
        let (used, _) = c.used_by(&ids);
        let total = ts.iter().filter(|t| t.status != "cancelled").count();
        let mix = ["done", "review", "doing", "todo", "blocked"]
            .iter()
            .map(|st| {
                let n = ts.iter().filter(|t| t.status == *st).count();
                let (l, cl) = fmt::status(st);
                MixSeg { label: l, class: cl, count: n, pct: fmt::pct(n as i64, total as i64) }
            })
            .filter(|m| m.count > 0)
            .collect();
        let (sections, _) = file_sections(&c, &p.path, &["Log"]);
        let mut ev_ids: Vec<&str> = vec![p.id.as_str()];
        ev_ids.extend(p.requests.iter().map(String::as_str));
        ProjectDetail {
            p: project_progress(&c, p),
            goal: p.goal.clone(),
            ongoing: p.ongoing,
            used: fmt::tok(used),
            budget: fmt::tok(p.budget_tokens),
            used_pct: fmt::pct(used, p.budget_tokens),
            mix,
            waves: project_waves(&c, p, &ts),
            sections,
            events: event_items(&c, data::events(&c.c, &ev_ids, 50).unwrap_or_default()),
            path_href: file_href(&p.path),
        }
    });
    // Thường trực → đang mở → đã xong; trong nhóm, mới nhất trước
    let mut ps: Vec<&ProjectRow> = c.projects.iter().collect();
    ps.sort_by(|a, b| project_group(a).cmp(&project_group(b)).then(b.id.cmp(&a.id)));
    let mut last = u8::MAX;
    let list = ps
        .into_iter()
        .map(|p| {
            let g = project_group(p);
            let group = if g == last { "" } else { ["Thường trực", "Đang mở", "Đã xong"][g as usize] };
            last = g;
            ProjectListItem { p: ProjectProgress { selected: pick.is_some_and(|x| x.id == p.id), ..project_progress(&c, p) }, group, ongoing: p.ongoing, waves: p.requests.len() }
        })
        .collect();
    Ok(ProjectsPage { list, cur, nav: c.nav("projects") }.render())
}

// ---------- Nhân viên AI ----------

pub struct StatusCount {
    pub label: &'static str,
    pub class: &'static str,
    pub count: usize,
}

pub struct AgentDetail {
    pub a: AgentLine,
    pub enabled: bool,
    pub weekly: String,
    pub week_used: String,
    pub week_pct: i64,
    pub tools: Vec<String>,
    pub write: Vec<String>,
    /// G12.4: bộ não, bộ não dự phòng, kèm trạng thái giới hạn gói
    pub brain: String,
    pub fallback: String,
    /// Bộ não không lọc được theo công cụ (Codex, Antigravity): nói rõ cái gì giữ phạm vi
    pub tools_note: String,
    pub counts: Vec<StatusCount>,
    pub owned: usize,
    pub returned: usize,
    pub runs_count: usize,
    /// G15 bước A: "2/3" task xong đạt ngay lần đầu trong 28 ngày, kèm dòng phụ (%, token / task xong)
    pub quality: String,
    pub quality_note: String,
    pub avg_tok: String,
    pub avg_dur: String,
    pub runs: Vec<RunItem>,
    pub prompt_html: String,
    pub prompt_path: String,
    pub prompt_href: String,
}

#[derive(Template)]
#[template(path = "agents.html")]
struct AgentsPage {
    nav: Nav,
    list: Vec<AgentLine>,
    cur: Option<AgentDetail>,
}

pub fn agents(s: &AppState, name: Option<&str>) -> R {
    let c = Ctx::load(s)?;
    let pick = name.filter(|n| c.agents.iter().any(|a| a == n)).or(c.agents.first().map(String::as_str)).map(String::from);
    let cfg = s.config();
    let (limits, now) = (s.limits(), crate::runner::now());
    let quality = match (&cfg, &pick) {
        (Some(cfg), Some(_)) => {
            let (from, to) = crate::metrics::window(now.date());
            crate::metrics::role_quality(&crate::store::Office::load(&s.0.root), cfg, from, to)
        }
        _ => vec![],
    };
    let cur = pick.as_deref().map(|name| {
        let ac = cfg.as_ref().and_then(|c| c.agents.get(name));
        let q = quality.iter().find(|(r, _)| r == name).map(|(_, q)| q);
        let owned: Vec<&TaskRow> = c.tasks.iter().filter(|t| t.owner == name).collect();
        let runs: Vec<&RunRow> = c.runs_all.iter().filter(|r| r.agent == name).collect();
        let week = c.week_start();
        let week_used: i64 = runs.iter().filter(|r| r.started.as_str() >= week.as_str()).map(|r| r.fresh_tokens()).sum();
        let weekly = ac.map(|a| a.weekly_tokens as i64).unwrap_or(0);
        let n = runs.len() as i64;
        let prompt_path = crate::store::role_file(name);
        let prompt = std::fs::read_to_string(c.s.0.root.join(&prompt_path)).unwrap_or_else(|_| format!("(không có file `{prompt_path}`)"));
        AgentDetail {
            a: agent_line(&c, name),
            enabled: ac.is_some_and(|a| a.enabled),
            weekly: fmt::tok(weekly),
            week_used: fmt::tok(week_used),
            week_pct: fmt::pct(week_used, weekly),
            tools: ac.map(|a| a.allowed_tools.clone()).unwrap_or_default(),
            write: ac.map(|a| a.write.clone()).unwrap_or_default(),
            brain: ac.map(|a| brain_line(a.brain, &limits, now)).unwrap_or_default(),
            fallback: ac.and_then(|a| a.fallback.filter(|f| *f != a.brain)).map(|f| brain_line(f, &limits, now)).unwrap_or_else(|| "Không có: bộ não chính hết lượt gói thì việc chờ".into()),
            tools_note: match ac.map(|a| a.brain) {
                Some(b @ (crate::brain::Brain::Codex | crate::brain::Brain::Antigravity)) => {
                    format!("{} không lọc theo danh sách này: phạm vi ghi do hệ thống kiểm sau mỗi lần chạy, file ghi sai chỗ bị hoàn tác.", b.label())
                }
                _ => String::new(),
            },
            counts: ["todo", "doing", "review", "done", "blocked"]
                .iter()
                .map(|st| {
                    let (l, cl) = fmt::status(st);
                    StatusCount { label: l, class: cl, count: owned.iter().filter(|t| t.status == *st).count() }
                })
                .collect(),
            owned: owned.len(),
            returned: owned.iter().filter(|t| t.attempts > 0).count(),
            runs_count: runs.len(),
            quality: q.filter(|q| !q.done.is_empty()).map_or("—".into(), |q| format!("{}/{}", q.first_pass, q.done.len())),
            quality_note: quality_note(q),
            avg_tok: if n > 0 { fmt::tok(runs.iter().map(|r| r.fresh_tokens()).sum::<i64>() / n) } else { "—".into() },
            avg_dur: if n > 0 { fmt::dur(runs.iter().map(|r| r.duration_ms).sum::<i64>() / n) } else { "—".into() },
            runs: run_items(&c, runs.into_iter().take(10)),
            prompt_html: fmt::markdown(&frontmatter::normalize(&prompt)),
            prompt_href: file_href(&prompt_path),
            prompt_path,
        }
    });
    let list = c.agents.iter().map(|a| AgentLine { selected: pick.as_deref() == Some(a.as_str()), ..agent_line(&c, a) }).collect();
    Ok(AgentsPage { list, cur, nav: c.nav("agents") }.render())
}

/// Dòng phụ của ô "Đạt ngay lần đầu": "67% · 41K token / việc xong · ít dữ liệu".
fn quality_note(q: Option<&crate::metrics::RoleQuality>) -> String {
    let Some(q) = q.filter(|q| !q.done.is_empty()) else { return format!("Chưa có việc xong trong {} ngày", crate::metrics::WINDOW_DAYS) };
    let mut v = vec![format!("{}%", q.first_pass_pct().unwrap_or(0))];
    if let Some(t) = q.tokens_per_done() {
        v.push(format!("{} token / việc xong", fmt::tok(t as i64)));
    }
    if q.few_data() {
        v.push("ít dữ liệu".into());
    }
    v.join(" · ")
}

/// "Claude", "Codex · hết lượt gói tới 14:30"
fn brain_line(b: crate::brain::Brain, limits: &std::collections::BTreeMap<crate::brain::Brain, super::Limit>, now: chrono::NaiveDateTime) -> String {
    match limits.get(&b).filter(|l| l.active(now)).and_then(|l| l.until) {
        Some(u) => format!("{} · hết lượt gói tới {}", b.label(), u.format("%H:%M")),
        None => b.label().to_string(),
    }
}

// ---------- Runs & Token ----------

pub struct Legend {
    pub label: String,
    pub color: &'static str,
}

pub struct Share {
    pub label: String,
    pub href: String,
    pub tok: String,
    pub pct: i64,
}

#[derive(Template)]
#[template(path = "runs.html")]
struct RunsPage {
    nav: Nav,
    ranges: Vec<Opt>,
    days: i64,
    n_runs: usize,
    fresh: String,
    cache: String,
    cost: String,
    avg_dur: String,
    chart: String,
    legend: Vec<Legend>,
    shares: Vec<Share>,
    runs: Vec<RunItem>,
}

pub fn runs(s: &AppState, days: i64) -> R {
    let c = Ctx::load(s)?;
    let start = c.today - Duration::days(days - 1);
    let since = start.format("%Y-%m-%d").to_string();
    let rs: Vec<&RunRow> = c.runs_since(&since).collect();
    let n = rs.len() as i64;

    // Biểu đồ: token mới mỗi ngày, xếp chồng theo agent
    let mut agents: Vec<String> = rs.iter().map(|r| r.agent.clone()).collect();
    agents.sort_by_key(|a| (c.agents.iter().position(|x| x == a).unwrap_or(99), a.clone()));
    agents.dedup();
    let mut per_day: BTreeMap<String, HashMap<String, i64>> = BTreeMap::new();
    for i in 0..days {
        per_day.insert((start + Duration::days(i)).format("%Y-%m-%d").to_string(), HashMap::new());
    }
    for r in &rs {
        if let Some(d) = per_day.get_mut(r.day()) {
            *d.entry(r.agent.clone()).or_default() += r.fresh_tokens();
        }
    }
    let chart = bar_chart(&per_day, &agents);

    // Phân bổ theo dự án
    let total: i64 = rs.iter().map(|r| r.fresh_tokens()).sum();
    let mut by: BTreeMap<String, i64> = BTreeMap::new();
    for r in &rs {
        let key = if let Some(t) = c.task(&r.task_id) {
            t.project_id.clone()
        } else if r.task_id.starts_with("P-") {
            r.task_id.clone()
        } else if let Some(q) = c.requests.iter().find(|q| q.id == r.task_id) {
            q.project_id.clone()
        } else {
            String::new()
        };
        *by.entry(key).or_default() += r.fresh_tokens();
    }
    let mut shares: Vec<Share> = by
        .into_iter()
        .map(|(k, v)| Share {
            label: if k.is_empty() {
                "Khác (báo cáo, chạy không gắn việc)".into()
            } else {
                format!("{k} · {}", c.projects.iter().find(|p| p.id == k).map(|p| p.title.as_str()).unwrap_or(""))
            },
            href: if k.is_empty() { String::new() } else { format!("/projects?id={k}") },
            tok: fmt::tok(v),
            pct: fmt::pct(v, total),
        })
        .collect();
    shares.sort_by_key(|s| -s.pct);

    let page = RunsPage {
        ranges: [7, 30, 90].iter().map(|d| Opt { value: d.to_string(), label: format!("{d} ngày"), selected: *d == days }).collect(),
        days,
        n_runs: rs.len(),
        fresh: fmt::tok(total),
        cache: fmt::tok(rs.iter().map(|r| r.cache_read_tokens).sum()),
        cost: fmt::usd(rs.iter().map(|r| r.cost_usd).sum()),
        avg_dur: if n > 0 { fmt::dur(rs.iter().map(|r| r.duration_ms).sum::<i64>() / n) } else { "—".into() },
        chart,
        legend: agents
            .iter()
            .map(|a| {
                let (label, _, color) = fmt::agent(a);
                Legend { label: if a.is_empty() { "Không gắn agent".into() } else { label }, color }
            })
            .collect(),
        shares,
        runs: run_items(&c, rs.into_iter()),
        nav: c.nav("runs"),
    };
    Ok(page.render())
}

/// Biểu đồ cột xếp chồng bằng SVG, dựng sẵn ở server.
fn bar_chart(per_day: &BTreeMap<String, HashMap<String, i64>>, agents: &[String]) -> String {
    let (w, h, left, bottom, top) = (720.0_f64, 220.0_f64, 48.0, 24.0, 8.0);
    let max = per_day.values().map(|m| m.values().sum::<i64>()).max().unwrap_or(0).max(1);
    let step = nice_step(max);
    let ymax = (((max as f64) / step as f64).ceil() as i64).max(1) * step;
    let ph = h - bottom - top;
    let n = per_day.len().max(1) as f64;
    let slot = (w - left) / n;
    let bw = (slot * 0.6).min(36.0);
    let mut svg = format!(r#"<svg viewBox="0 0 {w} {h}" role="img" aria-label="Token mỗi ngày theo nhân viên" class="chart">"#);
    for i in 0..=4 {
        let v = ymax * i / 4;
        let y = top + ph - ph * (v as f64) / (ymax as f64);
        svg += &format!(r##"<line x1="{left}" x2="{w}" y1="{y:.1}" y2="{y:.1}" stroke="#EAECF0"/><text x="{:.1}" y="{:.1}" text-anchor="end" class="ax">{}</text>"##, left - 6.0, y + 4.0, fmt::tok(v));
    }
    let every = if n > 31.0 { 10 } else if n > 8.0 { 5 } else { 1 };
    for (i, (day, m)) in per_day.iter().enumerate() {
        let x = left + slot * i as f64 + (slot - bw) / 2.0;
        let mut y = top + ph;
        for a in agents {
            let v = m.get(a).copied().unwrap_or(0);
            if v == 0 {
                continue;
            }
            let bh = ph * v as f64 / ymax as f64;
            y -= bh;
            let (label, _, color) = fmt::agent(a);
            svg += &format!(
                r#"<rect x="{x:.1}" y="{y:.1}" width="{bw:.1}" height="{bh:.1}" fill="{color}"><title>{} · {}: {} token</title></rect>"#,
                fmt::date_vn(day),
                esc(&label),
                fmt::tok(v)
            );
        }
        if i % every == 0 || i + 1 == per_day.len() {
            svg += &format!(r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" class="ax">{}</text>"#, x + bw / 2.0, h - 6.0, fmt::date_vn(day).get(..5).unwrap_or(""));
        }
    }
    svg + "</svg>"
}

fn nice_step(max: i64) -> i64 {
    let raw = (max as f64 / 4.0).max(1.0);
    let mag = 10f64.powf(raw.log10().floor());
    let r = raw / mag;
    let nice = if r <= 1.0 { 1.0 } else if r <= 2.0 { 2.0 } else if r <= 5.0 { 5.0 } else { 10.0 };
    (nice * mag) as i64
}

// ---------- Yêu cầu, Cần duyệt ----------

pub struct ReqItem {
    pub id: String,
    pub title: String,
    pub status_label: &'static str,
    pub status_class: &'static str,
    pub pr_label: &'static str,
    pub pr_class: &'static str,
    pub created: String,
    pub project: String,
    pub href: String,
    pub can_plan: bool,
    /// G17 Đợt 2: hội thoại đã tạo ra yêu cầu này (rỗng nếu giao bằng form)
    pub chat: String,
}

#[derive(Template)]
#[template(path = "inbox.html")]
struct InboxPage {
    nav: Nav,
    reqs: Vec<ReqItem>,
    /// Mã RUN đang chạy (rỗng = rảnh)
    busy: String,
}

pub fn inbox(s: &AppState) -> R {
    let c = Ctx::load(s)?;
    let chats: HashMap<String, String> = crate::chat::list(&s.0.root)
        .into_iter()
        .filter_map(|ch| match ch.state() {
            crate::chat::State::Assigned(r) => Some((r, ch.id)),
            _ => None,
        })
        .collect();
    let reqs = c
        .requests
        .iter()
        .map(|r| {
            let (sl, sc) = fmt::status(&r.status);
            let (pl, pc) = fmt::priority(&r.priority);
            ReqItem {
                id: r.id.clone(),
                title: r.title.clone(),
                status_label: sl,
                status_class: sc,
                pr_label: pl,
                pr_class: pc,
                created: fmt::date_vn(&r.created),
                project: r.project_id.clone(),
                href: file_href(&r.path),
                can_plan: matches!(r.status.as_str(), "new" | "planning"),
                chat: chats.get(&r.id).cloned().unwrap_or_default(),
            }
        })
        .collect();
    // PM ghi được mọi task và REQ nên phải chạy một mình: có việc đang chạy thì khoá nút
    let busy = s.active_runs().iter().map(|r| r.spec.run_id.clone()).collect::<Vec<_>>().join(", ");
    Ok(InboxPage { reqs, busy, nav: c.nav("inbox") }.render())
}

pub struct IssueItem {
    pub loc: String,
    pub href: String,
    pub error: bool,
    pub msg: String,
}

pub struct PlanTask {
    pub id: String,
    pub title: String,
    pub owner: String,
    pub owner_color: &'static str,
    pub deps: String,
    pub budget: String,
}

/// Kế hoạch PM chờ CEO duyệt (REQ `awaiting_approval`).
pub struct PlanCard {
    pub req_id: String,
    pub req_title: String,
    pub req_href: String,
    pub pr_label: &'static str,
    pub pr_class: &'static str,
    pub project_id: String,
    pub project_title: String,
    pub project_href: String,
    pub goal: String,
    pub budget: String,
    pub deadline: String,
    pub tasks: Vec<PlanTask>,
    /// G14: kế hoạch thêm 1 đợt vào dự án đang có (không phải dự án mới)
    pub extends: bool,
    /// Tổng `budget_tokens` các việc của đợt
    pub wave_budget: String,
}

/// Task bị chặn chờ CEO gỡ.
pub struct BlockedCard {
    pub id: String,
    pub title: String,
    pub owner: String,
    pub owner_color: &'static str,
    pub reason: String,
    pub attempts: i64,
    pub max_attempts: u32,
    pub project_id: String,
    /// Trang quay về sau khi gỡ chặn.
    pub back: String,
}

fn blocked_card(t: &TaskRow, max_attempts: u32, back: String) -> BlockedCard {
    let (owner, _, color) = fmt::agent(&t.owner);
    BlockedCard {
        id: t.id.clone(),
        title: t.title.clone(),
        owner,
        owner_color: color,
        reason: t.blocked_reason.clone(),
        attempts: t.attempts,
        max_attempts,
        project_id: t.project_id.clone(),
        back,
    }
}

#[derive(Template)]
#[template(path = "decisions.html")]
struct DecisionsPage {
    nav: Nav,
    plans: Vec<PlanCard>,
    blocked: Vec<BlockedCard>,
    issues: Vec<IssueItem>,
}

/// Thẻ duyệt kế hoạch của REQ `r` (trang Cần duyệt và hội thoại G17).
fn plan_card(c: &Ctx, r: &data::RequestRow) -> PlanCard {
    let p = c.projects.iter().find(|p| p.id == r.project_id).or_else(|| c.projects.iter().find(|p| p.requests.contains(&r.id)));
    let (pl, pc) = fmt::priority(&r.priority);
    // G14: chỉ các việc của đợt này; dự án đã có đợt khác thì là "thêm đợt"
    let wave: Vec<&TaskRow> = p.map(|p| c.tasks.iter().filter(|t| t.project_id == p.id && wave_of(p, t) == r.id).collect()).unwrap_or_default();
    let extends = p.is_some_and(|p| p.ongoing || p.requests.iter().any(|x| x != &r.id));
    PlanCard {
        extends,
        wave_budget: fmt::tok(wave.iter().map(|t| t.budget_tokens).sum()),
        req_id: r.id.clone(),
        req_title: r.title.clone(),
        req_href: file_href(&r.path),
        pr_label: pl,
        pr_class: pc,
        project_id: p.map(|p| p.id.clone()).unwrap_or_default(),
        project_title: p.map(|p| p.title.clone()).unwrap_or_default(),
        project_href: p.map(|p| format!("/projects?id={}", p.id)).unwrap_or_default(),
        goal: p.map(|p| p.goal.clone()).unwrap_or_default(),
        budget: p.map(|p| fmt::tok(p.budget_tokens)).unwrap_or_default(),
        deadline: p.map(|p| if p.deadline.is_empty() { "Không đặt".into() } else { fmt::date_vn(&p.deadline) }).unwrap_or_default(),
        tasks: wave
            .iter()
            .map(|t| {
                let (owner, _, color) = fmt::agent(&t.owner);
                PlanTask {
                    id: t.id.clone(),
                    title: t.title.clone(),
                    owner,
                    owner_color: color,
                    deps: if t.depends_on.is_empty() { "—".into() } else { t.depends_on.join(", ") },
                    budget: fmt::tok(t.budget_tokens),
                }
            })
            .collect(),
    }
}

pub fn decisions(s: &AppState) -> R {
    let c = Ctx::load(s)?;
    let issues = s
        .issues()
        .into_iter()
        .map(|i| IssueItem { loc: format!("{}:{}", i.path, i.line), href: file_href(&i.path), error: i.level == Level::Error, msg: i.message })
        .collect();
    let plans = c
        .requests
        .iter()
        .filter(|r| r.status == "awaiting_approval")
        .map(|r| plan_card(&c, r))
        .collect();
    let max_attempts = s.config().map(|c| c.dispatcher.max_attempts).unwrap_or(2);
    let blocked = c
        .tasks
        .iter()
        .filter(|t| t.status == "blocked")
        .map(|t| blocked_card(t, max_attempts, "/decisions".into()))
        .collect();
    Ok(DecisionsPage { plans, blocked, issues, nav: c.nav("decisions") }.render())
}

// ---------- G17 Đợt 2: theo dõi yêu cầu trong hội thoại ----------

/// 1 mốc hiện xen giữa các tin ([`crate::chat::milestones`]).
pub struct MilestoneItem {
    /// `YYYY-MM-DD HH:MM`
    pub ts: String,
    pub kind: &'static str,
    pub text: String,
    pub href: String,
    /// Mốc "bị chặn" và task vẫn còn bị chặn: link tới nút Gỡ chặn trên thẻ tiến độ
    pub unblock: String,
}

pub struct FollowTask {
    pub id: String,
    pub title: String,
    pub owner: String,
    pub owner_color: &'static str,
    pub status_label: &'static str,
    pub status_class: &'static str,
    /// Dòng Log cuối (cắt 80 ký tự) và giờ của nó
    pub last: String,
    pub last_ts: String,
}

pub struct FollowThread {
    pub id: String,
    pub title: String,
    pub task: String,
}

/// Thẻ tiến độ cuối hội thoại đã giao (spec G17 mục 5.3) + mốc + thẻ duyệt kế hoạch (mục 5.4).
pub struct ChatFollow {
    pub req_id: String,
    pub req_title: String,
    pub req_href: String,
    pub status_label: &'static str,
    pub status_class: &'static str,
    pub project_id: String,
    pub project_title: String,
    pub done_n: usize,
    pub total: usize,
    pub pct: i64,
    pub tasks: Vec<FollowTask>,
    pub blocked: Vec<BlockedCard>,
    pub threads: Vec<FollowThread>,
    pub plan: Option<PlanCard>,
    pub done: bool,
    pub milestones: Vec<MilestoneItem>,
}

/// Thanh bên của trang hội thoại, kèm phần theo dõi nếu hội thoại đã giao thành `req` lúc `since` (giờ tin `giao`).
/// REQ chưa có trong index (vừa tạo, chưa dựng lại) thì chưa có phần theo dõi.
pub(super) fn chat_follow(s: &AppState, assigned: Option<(&str, &str)>, back: &str) -> Result<(Nav, Option<ChatFollow>)> {
    let c = Ctx::load(s)?;
    let nav = c.nav("inbox");
    let Some((req, since)) = assigned else { return Ok((nav, None)) };
    let Some(r) = c.requests.iter().find(|r| r.id == req) else { return Ok((nav, None)) };
    let p = c.projects.iter().find(|p| p.id == r.project_id).or_else(|| c.projects.iter().find(|p| p.requests.contains(&r.id)));
    let wave: Vec<&TaskRow> = p.map(|p| c.tasks.iter().filter(|t| t.project_id == p.id && wave_of(p, t) == r.id).collect()).unwrap_or_default();
    let ids: Vec<&str> = wave.iter().map(|t| t.id.as_str()).collect();
    let mut refs: Vec<&str> = vec![r.id.as_str()];
    if let Some(p) = p {
        refs.push(&p.id);
    }
    refs.extend(&ids);
    let mut ev = data::events(&c.c, &refs, 5000)?;
    ev.reverse(); // cũ trước
    let since = crate::chat::minute(since);
    let evs: Vec<crate::chat::Ev> = ev.iter().map(|e| crate::chat::Ev { ts: &e.ts, actor: &e.actor, ref_id: &e.ref_id, message: &e.message }).collect();
    let done = r.status == "done";
    let project_id = p.map(|p| p.id.clone()).unwrap_or_default();
    let milestones = crate::chat::milestones(&evs, &r.id, &project_id, &ids, &since, done)
        .into_iter()
        .map(|m| MilestoneItem {
            href: ref_href(&c, &m.ref_id),
            unblock: if m.kind == "blocked" && c.task(&m.ref_id).is_some_and(|t| t.status == "blocked") { format!("#ub-card-{}", m.ref_id) } else { String::new() },
            ts: m.ts,
            kind: m.kind,
            text: m.text,
        })
        .collect();
    let last_of = |id: &str| ev.iter().rev().find(|e| e.ref_id == id);
    let live: Vec<&&TaskRow> = wave.iter().filter(|t| t.status != "cancelled").collect();
    let done_n = live.iter().filter(|t| t.status == "done").count();
    let max_attempts = s.config().map(|c| c.dispatcher.max_attempts).unwrap_or(2);
    let (sl, sc) = fmt::status(&r.status);
    let follow = ChatFollow {
        req_id: r.id.clone(),
        req_title: r.title.clone(),
        req_href: file_href(&r.path),
        status_label: sl,
        status_class: sc,
        project_title: p.map(|p| p.title.clone()).unwrap_or_default(),
        project_id,
        done_n,
        total: live.len(),
        pct: fmt::pct(done_n as i64, live.len() as i64),
        tasks: wave
            .iter()
            .map(|t| {
                let (owner, _, color) = fmt::agent(&t.owner);
                let (l, cl) = fmt::status(&t.status);
                let e = last_of(&t.id);
                FollowTask {
                    id: t.id.clone(),
                    title: t.title.clone(),
                    owner,
                    owner_color: color,
                    status_label: l,
                    status_class: cl,
                    last: e.map(|e| crate::chat::cut(&format!("[{}] {}", e.actor, e.message), 80)).unwrap_or_default(),
                    last_ts: e.map(|e| e.ts.clone()).unwrap_or_default(),
                }
            })
            .collect(),
        blocked: wave.iter().filter(|t| t.status == "blocked").map(|t| blocked_card(t, max_attempts, back.to_string())).collect(),
        threads: super::room::ceo_waiting_of(&c.c, &ids).into_iter().map(|t| FollowThread { id: t.id, title: t.title, task: t.task }).collect(),
        plan: (r.status == "awaiting_approval").then(|| plan_card(&c, r)),
        done,
        milestones,
    };
    Ok((nav, Some(follow)))
}

// ---------- Giao việc mới ----------

#[derive(Template)]
#[template(path = "inbox_new.html")]
struct NewRequestPage {
    nav: Nav,
    f: crate::ops::NewRequest,
    prio_opts: Vec<Opt>,
    errors: Vec<String>,
    preview: String,
    preview_path: String,
    today: String,
}

/// Form giao việc. `show_preview` = hiện nội dung file sẽ tạo.
pub fn new_request(s: &AppState, f: &crate::ops::NewRequest, errors: Vec<String>, show_preview: bool) -> R {
    let c = Ctx::load(s)?;
    let ceo = crate::ops::Ceo::new(&s.0.root);
    let id = ceo.next_request_id();
    let (preview, preview_path) = if show_preview { (ceo.render_request(&id, f), format!("inbox/{id}.md")) } else { (String::new(), String::new()) };
    Ok(NewRequestPage { prio_opts: prio_opts(&f.priority), f: f.clone(), errors, preview, preview_path, today: c.day(), nav: c.nav("inbox") }.render())
}

// ---------- Xem file ----------

#[derive(Template)]
#[template(path = "file.html")]
struct FilePage {
    nav: Nav,
    path: String,
    href: String,
    raw_mode: bool,
    is_md: bool,
    fields: Vec<(String, String)>,
    html: String,
    text: String,
}

/// Xem 1 file trong office/ (chỉ đọc). Chặn đường dẫn ra ngoài office/ và thư mục `.vo`, `.git`.
pub fn file(s: &AppState, rel: &str, raw_mode: bool) -> Result<Option<askama::Result<String>>> {
    let rel = rel.replace('\\', "/");
    if rel.is_empty() || rel.starts_with('/') || rel.contains(':') || rel.split('/').any(|p| p == ".." || p == ".vo" || p == ".git") {
        return Ok(None);
    }
    let root = s.0.root.canonicalize()?;
    let Ok(full) = root.join(&rel).canonicalize() else { return Ok(None) };
    if !full.starts_with(&root) || !full.is_file() {
        return Ok(None);
    }
    let bytes = std::fs::read(&full)?;
    let text = match String::from_utf8(bytes) {
        Ok(t) if t.len() <= 2_000_000 => frontmatter::normalize(&t),
        Ok(_) => "(file quá lớn để hiển thị)".into(),
        Err(_) => "(file nhị phân, không hiển thị)".into(),
    };
    let c = Ctx::load(s)?;
    let is_md = rel.ends_with(".md");
    let (fields, html) = if is_md && !raw_mode {
        match frontmatter::parse(&text) {
            Ok(d) => (d.fields.iter().map(|(k, v)| (k.clone(), crate::model::value_str(v))).collect(), fmt::markdown(&d.body)),
            Err(_) => (vec![], fmt::markdown(&text)),
        }
    } else {
        (vec![], String::new())
    };
    let page = FilePage { href: file_href(&rel), path: rel, raw_mode: raw_mode || !is_md, is_md, fields, html, text, nav: c.nav("") };
    Ok(Some(page.render()))
}

// ---------- Báo cáo (G7) ----------

pub struct ReportLink {
    pub path: String,
    pub label: String,
    pub on: bool,
}

#[derive(Template)]
#[template(path = "reports.html")]
struct ReportsPage {
    nav: Nav,
    daily: Vec<ReportLink>,
    weekly: Vec<ReportLink>,
    path: String,
    html: String,
    daily_at: String,
    weekly_on: String,
    backup_dir: String,
    backups: Vec<String>,
    chores: String,
}

fn report_links(s: &AppState, sub: &str, cur: &str) -> Vec<ReportLink> {
    let mut v: Vec<ReportLink> = std::fs::read_dir(s.0.root.join("reports").join(sub))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().filter(|n| n.ends_with(".md")).map(String::from))
        .map(|n| {
            let path = format!("reports/{sub}/{n}");
            ReportLink { on: path == cur, label: n.trim_end_matches(".md").to_string(), path }
        })
        .collect();
    v.sort_by(|a, b| b.label.cmp(&a.label));
    v
}

pub fn reports(s: &AppState, sel: Option<&str>) -> R {
    let c = Ctx::load(s)?;
    let all_d = report_links(s, "daily", "");
    let all_w = report_links(s, "weekly", "");
    let path = sel
        .filter(|p| all_d.iter().chain(&all_w).any(|l| l.path == *p))
        .map(String::from)
        .or_else(|| all_d.first().map(|l| l.path.clone()))
        .unwrap_or_default();
    let html = if path.is_empty() {
        String::new()
    } else {
        let t = frontmatter::normalize(&std::fs::read_to_string(s.0.root.join(&path)).unwrap_or_default());
        fmt::markdown(&t)
    };
    let cfg = s.config();
    let bdir = cfg.as_ref().map(|c| crate::backup::dir(&s.0.root, c)).unwrap_or_default();
    let mut backups: Vec<String> = std::fs::read_dir(&bdir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_str()?.to_string();
            let kb = e.metadata().ok()?.len() / 1024;
            n.ends_with(".bundle").then(|| format!("{n} · {kb} KB"))
        })
        .collect();
    backups.sort_by(|a, b| b.cmp(a));
    let page = ReportsPage {
        daily: report_links(s, "daily", &path),
        weekly: report_links(s, "weekly", &path),
        path,
        html,
        daily_at: cfg.as_ref().map(|c| c.reports.daily_at.clone()).unwrap_or_default(),
        weekly_on: cfg.as_ref().map(|c| c.reports.weekly_on.clone()).unwrap_or_default(),
        backup_dir: std::path::absolute(&bdir).unwrap_or(bdir).display().to_string(),
        backups,
        chores: s.auto().chores,
        nav: c.nav("reports"),
    };
    Ok(page.render())
}

// ---------- Live run (G5) ----------

#[derive(Template)]
#[template(path = "run.html")]
struct RunPage {
    nav: Nav,
    id: String,
    target: String,
    target_href: String,
    cmd: String,
    agent: String,
    color: &'static str,
    started: String,
    running: bool,
    stopping: bool,
    exit_label: &'static str,
    exit_class: &'static str,
    note: String,
    summary: String,
    events: Vec<crate::live::LiveEvent>,
    /// Số sự kiện đã có (kể cả `delta` không hiện), để màn Live hỏi tiếp từ đó
    next: usize,
    changed: Vec<String>,
    reverted: Vec<String>,
    violations: Vec<String>,
    /// G9.5: tin nhắn của lần chạy trong phòng dự án (HTML dựng sẵn)
    room: String,
    tokens: String,
    cache: String,
    dur: String,
    turns: u64,
    /// G11 1.6: model ghi trong RUN json (rỗng = bản ghi cũ hoặc model mặc định của CLI)
    model: String,
    log_href: String,
    json_href: String,
}

fn str_list(v: &serde_json::Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// Màn 1 lần chạy: đang chạy thì log cập nhật từng giây (app.js hỏi /api/runs/{id}); xong thì đọc từ file RUN.
pub fn run(s: &AppState, id: &str) -> Result<Option<askama::Result<String>>> {
    if !id.starts_with("RUN-") || id.contains(['/', '\\', '.']) {
        return Ok(None);
    }
    let c = Ctx::load(s)?;
    let h = s.run_handle(id);
    let row = c.runs_all.iter().find(|r| r.id == id);
    let month = id.get(4..8).zip(id.get(8..10)).map(|(y, m)| format!("runs/{y}-{m}")).unwrap_or_default();
    // Đường dẫn theo index nếu có (run cũ của G1 có thể nằm thư mục khác), không thì theo quy ước runs/YYYY-MM/
    let log_rel = row.map(|r| r.path.trim_end_matches(".json").trim_end_matches(".log").to_string() + ".log").unwrap_or_else(|| format!("{month}/{id}.log"));
    let json_rel = log_rel.trim_end_matches(".log").to_string() + ".json";
    if h.is_none() && row.is_none() && !s.0.root.join(&log_rel).exists() {
        return Ok(None);
    }
    let json: serde_json::Value = std::fs::read_to_string(s.0.root.join(&json_rel)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let running = h.as_ref().is_some_and(|h| !h.done());
    let root = s.0.root.to_string_lossy().to_string();
    let events = match &h {
        Some(h) => h.events.lock().unwrap().clone(),
        None => {
            let brain = crate::brain::Brain::from_record(json["brain"].as_str().unwrap_or(""));
            std::fs::read_to_string(s.0.root.join(&log_rel)).unwrap_or_default().lines().flat_map(|l| brain.describe(l, 0, &root)).collect()
        }
    };
    // G17 Đợt 2: mẩu chữ `delta` chỉ dùng cho màn Live; đoạn đủ (`text`) đã có sau đó
    let next = events.len();
    let events: Vec<crate::live::LiveEvent> = events.into_iter().filter(|e| e.kind != "delta").collect();
    let (target, agent, cmd) = match &h {
        Some(h) => (h.spec.target.clone(), h.spec.agent.clone(), h.spec.cmd.label().to_string()),
        None => (
            row.map(|r| r.task_id.clone()).unwrap_or_default(),
            row.map(|r| r.agent.clone()).unwrap_or_default(),
            match json["command"].as_str() {
                Some("work") => "Làm việc".into(),
                Some("review") => "Kiểm duyệt".into(),
                Some("plan") => "Lập kế hoạch".into(),
                _ => String::new(),
            },
        ),
    };
    let note = match h.as_ref().and_then(|h| h.outcome.lock().unwrap().clone()) {
        Some(Ok(o)) => o.note,
        Some(Err(e)) => format!("Lỗi: {e}"),
        None => String::new(),
    };
    let exit = if running { "doing".to_string() } else { row.map(|r| r.exit.clone()).or_else(|| json["exit"].as_str().map(String::from)).unwrap_or_default() };
    let (el, ec) = if running { ("Đang chạy", "st-doing") } else { fmt::status(&exit) };
    let (alabel, _, color) = fmt::agent(&agent);
    let started = row.map(|r| r.started.clone()).unwrap_or_else(|| h.as_ref().map(|h| h.spec.started.format("%Y-%m-%dT%H:%M:%S").to_string()).unwrap_or_default());
    let page = RunPage {
        id: id.to_string(),
        target_href: ref_href(&c, &target),
        target,
        cmd,
        agent: alabel,
        color,
        started: if started.len() >= 16 { format!("{} {}", fmt::date_vn(&started), fmt::hhmm(&started)) } else { String::new() },
        running,
        stopping: running && h.as_ref().is_some_and(|h| *h.stop.borrow()),
        exit_label: el,
        exit_class: ec,
        note,
        summary: json["summary"].as_str().unwrap_or("").to_string(),
        events,
        next,
        changed: str_list(&json["changed"]),
        reverted: str_list(&json["reverted"]),
        violations: str_list(&json["violations"]),
        room: super::room::run_panel(&c.c, id),
        tokens: row.map(|r| fmt::tok(r.fresh_tokens())).unwrap_or_default(),
        cache: row.map(|r| fmt::tok(r.cache_read_tokens)).unwrap_or_default(),
        dur: row.map(|r| fmt::dur(r.duration_ms)).unwrap_or_default(),
        turns: row.map(|r| r.num_turns as u64).unwrap_or(0),
        model: json["model"].as_str().map(String::from).or_else(|| h.as_ref().map(|h| h.spec.model.clone())).unwrap_or_default(),
        log_href: file_href(&log_rel),
        json_href: if s.0.root.join(&json_rel).exists() { file_href(&json_rel) } else { String::new() },
        nav: c.nav("runs"),
    };
    Ok(Some(page.render()))
}
