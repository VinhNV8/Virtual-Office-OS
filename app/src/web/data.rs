//! Đọc dữ liệu từ index SQLite cho các trang web.

use anyhow::Result;
use rusqlite::{Connection, Row};

#[derive(Debug, Clone)]
pub struct TaskRow {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub owner: String,
    /// Phòng ban (rỗng nếu task không ghi `dept`)
    pub dept: String,
    /// G14: yêu cầu (đợt) của task, rỗng nếu task cũ
    pub request: String,
    pub status: String,
    pub priority: String,
    pub depends_on: Vec<String>,
    pub attempts: i64,
    pub budget_tokens: i64,
    pub created: String,
    pub deadline: String,
    pub blocked_reason: String,
    pub criteria_done: i64,
    pub criteria_total: i64,
    pub path: String,
}

#[derive(Debug, Clone)]
pub struct ProjectRow {
    pub id: String,
    pub title: String,
    pub status: String,
    pub goal: String,
    pub deadline: String,
    pub budget_tokens: i64,
    /// G14: các yêu cầu (đợt) của dự án, theo thứ tự thêm vào
    pub requests: Vec<String>,
    /// G14: dự án thường trực
    pub ongoing: bool,
    pub path: String,
}

#[derive(Debug, Clone)]
pub struct RequestRow {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub created: String,
    pub project_id: String,
    pub path: String,
    pub updated: String,
}

#[derive(Debug, Clone)]
pub struct RunRow {
    pub id: String,
    pub task_id: String,
    pub agent: String,
    pub started: String,
    pub duration_ms: i64,
    pub num_turns: i64,
    pub input_tokens: i64,
    pub cache_creation_tokens: i64,
    pub cache_read_tokens: i64,
    pub output_tokens: i64,
    pub cost_usd: f64,
    pub exit: String,
    pub summary: String,
    pub path: String,
}

impl RunRow {
    /// Token mới = vào + ghi cache + ra (không tính cache đọc). Xem PLAN mục 4.2.
    pub fn fresh_tokens(&self) -> i64 {
        self.input_tokens + self.cache_creation_tokens + self.output_tokens
    }
    pub fn day(&self) -> &str {
        self.started.get(..10).unwrap_or("")
    }
}

#[derive(Debug, Clone)]
pub struct EventRow {
    pub ts: String,
    pub actor: String,
    pub ref_id: String,
    pub message: String,
    pub path: String,
}

fn s(r: &Row, i: usize) -> rusqlite::Result<String> {
    Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default())
}
fn n(r: &Row, i: usize) -> rusqlite::Result<i64> {
    Ok(r.get::<_, Option<i64>>(i)?.unwrap_or(0))
}

pub fn tasks(c: &Connection, filter: &str) -> Result<Vec<TaskRow>> {
    let sql = format!(
        "SELECT id, project_id, title, owner, status, priority, depends_on, attempts, budget_tokens,
                created, deadline, blocked_reason, criteria_done, criteria_total, path, dept, request_id
         FROM tasks {filter} ORDER BY id"
    );
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map([], |r| {
        Ok(TaskRow {
            id: s(r, 0)?,
            project_id: s(r, 1)?,
            title: s(r, 2)?,
            owner: s(r, 3)?,
            status: s(r, 4)?,
            priority: s(r, 5)?,
            depends_on: serde_json::from_str(&s(r, 6)?).unwrap_or_default(),
            attempts: n(r, 7)?,
            budget_tokens: n(r, 8)?,
            created: s(r, 9)?,
            deadline: s(r, 10)?,
            blocked_reason: s(r, 11)?,
            criteria_done: n(r, 12)?,
            criteria_total: n(r, 13)?,
            path: s(r, 14)?,
            dept: s(r, 15)?,
            request: s(r, 16)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn projects(c: &Connection) -> Result<Vec<ProjectRow>> {
    let mut st = c.prepare("SELECT id, title, status, goal, deadline, budget_tokens, request_id, path, ongoing FROM projects ORDER BY id")?;
    let rows = st.query_map([], |r| {
        Ok(ProjectRow {
            id: s(r, 0)?,
            title: s(r, 1)?,
            status: s(r, 2)?,
            goal: s(r, 3)?,
            deadline: s(r, 4)?,
            budget_tokens: n(r, 5)?,
            requests: s(r, 6)?.split(',').filter(|x| !x.is_empty()).map(String::from).collect(),
            path: s(r, 7)?,
            ongoing: n(r, 8)? != 0,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn requests(c: &Connection) -> Result<Vec<RequestRow>> {
    let mut st = c.prepare("SELECT id, title, status, priority, created, project_id, path, updated FROM requests ORDER BY id DESC")?;
    let rows = st.query_map([], |r| {
        Ok(RequestRow {
            id: s(r, 0)?,
            title: s(r, 1)?,
            status: s(r, 2)?,
            priority: s(r, 3)?,
            created: s(r, 4)?,
            project_id: s(r, 5)?,
            path: s(r, 6)?,
            updated: s(r, 7)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Lần chạy bắt đầu từ ngày `since` (YYYY-MM-DD) trở đi, mới nhất trước. `since` rỗng = tất cả.
pub fn runs(c: &Connection, since: &str) -> Result<Vec<RunRow>> {
    let mut st = c.prepare(
        "SELECT id, task_id, agent, started, duration_ms, num_turns, input_tokens, cache_creation_tokens,
                cache_read_tokens, output_tokens, cost_usd, exit, summary, path
         FROM runs WHERE started >= ?1 ORDER BY started DESC, id DESC",
    )?;
    let rows = st.query_map([since], |r| {
        Ok(RunRow {
            id: s(r, 0)?,
            task_id: s(r, 1)?,
            agent: s(r, 2)?,
            started: s(r, 3)?,
            duration_ms: n(r, 4)?,
            num_turns: n(r, 5)?,
            input_tokens: n(r, 6)?,
            cache_creation_tokens: n(r, 7)?,
            cache_read_tokens: n(r, 8)?,
            output_tokens: n(r, 9)?,
            cost_usd: r.get::<_, Option<f64>>(10)?.unwrap_or(0.0),
            exit: s(r, 11)?,
            summary: s(r, 12)?,
            path: s(r, 13)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Sự kiện (dòng Log), mới nhất trước. `ref_ids` rỗng = mọi đối tượng.
pub fn events(c: &Connection, ref_ids: &[&str], limit: usize) -> Result<Vec<EventRow>> {
    let filter = if ref_ids.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = ref_ids.iter().map(|i| format!("'{}'", i.replace('\'', "''"))).collect();
        format!("WHERE ref_id IN ({})", list.join(","))
    };
    let sql = format!("SELECT ts, actor, ref_id, message, path FROM events {filter} ORDER BY ts DESC, id DESC LIMIT {limit}");
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map([], |r| {
        Ok(EventRow { ts: s(r, 0)?, actor: s(r, 1)?, ref_id: s(r, 2)?, message: s(r, 3)?, path: s(r, 4)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn indexed_at(c: &Connection) -> String {
    c.query_row("SELECT value FROM meta WHERE key='indexed_at'", [], |r| r.get(0)).unwrap_or_default()
}

/// Giờ dòng Log cuối của từng đối tượng (task, REQ): `ref_id → ts`. Dùng cho "thời gian ở trạng thái" (G10).
pub fn last_event_at(c: &Connection) -> Result<std::collections::HashMap<String, String>> {
    let mut st = c.prepare("SELECT ref_id, MAX(ts) FROM events WHERE ref_id <> '' GROUP BY ref_id")?;
    let rows = st.query_map([], |r| Ok((s(r, 0)?, s(r, 1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}
