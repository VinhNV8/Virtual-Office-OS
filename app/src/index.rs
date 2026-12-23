//! Index SQLite (`office/.vo/index.db`). Chỉ là bản sao để tra cứu nhanh:
//! file mới là gốc. Xoá DB thì `vo reindex` dựng lại y hệt.

use crate::store::Office;
use anyhow::Result;
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

pub const SCHEMA: &str = r#"
CREATE TABLE requests (
  id TEXT PRIMARY KEY, title TEXT, status TEXT, priority TEXT, needs_plan_approval INT,
  created TEXT, deadline TEXT, project_id TEXT, path TEXT, updated TEXT
);
CREATE TABLE projects (
  id TEXT PRIMARY KEY, title TEXT, status TEXT, goal TEXT, deadline TEXT,
  budget_tokens INT, request_id TEXT, path TEXT, updated TEXT, ongoing INT
);
CREATE TABLE tasks (
  id TEXT PRIMARY KEY, project_id TEXT, title TEXT, owner TEXT, status TEXT, priority TEXT,
  depends_on TEXT, attempts INT, budget_tokens INT, created TEXT, deadline TEXT,
  blocked_reason TEXT, criteria_done INT, criteria_total INT, path TEXT, updated TEXT, dept TEXT, request_id TEXT
);
CREATE TABLE runs (
  id TEXT PRIMARY KEY, task_id TEXT, agent TEXT, started TEXT, ended TEXT, duration_ms INT,
  num_turns INT, input_tokens INT, cache_creation_tokens INT, cache_read_tokens INT,
  output_tokens INT, cost_usd REAL, exit TEXT, session_id TEXT, summary TEXT, path TEXT
);
CREATE TABLE events (
  id INTEGER PRIMARY KEY, ts TEXT, actor TEXT, kind TEXT, ref_id TEXT, message TEXT, path TEXT, line INT
);
CREATE TABLE messages (
  id TEXT PRIMARY KEY, ts TEXT, thread_id TEXT, title TEXT, project_id TEXT, task_id TEXT, sender TEXT, as_task TEXT,
  run_id TEXT, recipients TEXT, kind TEXT, text TEXT, seen TEXT, fallback TEXT, new_tasks TEXT, path TEXT, line INT
);
CREATE TABLE threads (
  id TEXT PRIMARY KEY, title TEXT, project_id TEXT, task_id TEXT, opened_by TEXT, opened TEXT, last TEXT,
  waiting_on TEXT, closed INT, messages INT, agent_messages INT
);
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
CREATE INDEX tasks_status ON tasks(status);
CREATE INDEX tasks_project ON tasks(project_id);
CREATE INDEX runs_task ON runs(task_id);
CREATE INDEX events_ts ON events(ts);
CREATE INDEX messages_thread ON messages(thread_id, ts);
CREATE INDEX threads_project ON threads(project_id);
"#;

const TABLES: &[&str] = &["requests", "projects", "tasks", "runs", "events", "messages", "threads", "meta"];

pub fn db_path(office_root: &Path) -> PathBuf {
    office_root.join(".vo").join("index.db")
}

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let c = Connection::open(path)?;
    c.pragma_update(None, "journal_mode", "WAL")?;
    Ok(c)
}

/// Số dòng đã ghi vào từng bảng.
#[derive(Debug, Default, PartialEq)]
pub struct Counts {
    pub requests: usize,
    pub projects: usize,
    pub tasks: usize,
    pub runs: usize,
    pub events: usize,
    pub messages: usize,
}

/// Xoá sạch rồi dựng lại toàn bộ index trong 1 transaction.
/// Đối tượng có ID trùng: giữ bản đọc trước (vo validate sẽ báo lỗi).
pub fn reindex(c: &mut Connection, o: &Office) -> Result<Counts> {
    let tx = c.transaction()?;
    for t in TABLES {
        tx.execute_batch(&format!("DROP TABLE IF EXISTS {t};"))?;
    }
    tx.execute_batch(SCHEMA)?;
    let mut n = Counts::default();
    let mtime = |rel: &str| modified(&o.root.join(rel));
    {
        let mut ev = tx.prepare("INSERT INTO events (ts, actor, kind, ref_id, message, path, line) VALUES (?1, ?2, 'log', ?3, ?4, ?5, ?6)")?;

        let mut st = tx.prepare("INSERT OR IGNORE INTO requests VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)")?;
        for r in &o.requests {
            n.requests += st.execute(params![
                r.id, r.title, r.status.as_str(), r.priority.as_str(), r.needs_plan_approval,
                r.created, r.deadline, r.project, r.path, mtime(&r.path)
            ])?;
            for l in &r.log {
                n.events += ev.execute(params![l.ts, l.actor, r.id, l.message, r.path, l.line as i64])?;
            }
        }

        let mut st = tx.prepare("INSERT OR IGNORE INTO projects VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)")?;
        for p in &o.projects {
            n.projects += st.execute(params![
                p.id, p.title, p.status.as_str(), p.goal, p.deadline, p.budget_tokens as i64,
                p.requests.join(","), p.path, mtime(&p.path), p.ongoing
            ])?;
            for l in &p.log {
                n.events += ev.execute(params![l.ts, l.actor, p.id, l.message, p.path, l.line as i64])?;
            }
        }

        let mut st = tx.prepare("INSERT OR IGNORE INTO tasks VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)")?;
        for t in &o.tasks {
            n.tasks += st.execute(params![
                t.id, t.project, t.title, t.owner, t.status.as_str(), t.priority.as_str(),
                serde_json::to_string(&t.depends_on)?, t.attempts, t.budget_tokens as i64,
                t.created, t.deadline, t.blocked_reason, t.criteria_done as i64, t.criteria_total as i64,
                t.path, mtime(&t.path), t.dept, t.request
            ])?;
            for l in &t.log {
                n.events += ev.execute(params![l.ts, l.actor, t.id, l.message, t.path, l.line as i64])?;
            }
        }

        let mut st = tx.prepare("INSERT OR IGNORE INTO runs VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)")?;
        for r in &o.runs {
            n.runs += st.execute(params![
                r.id, r.task, r.agent, r.started, r.ended, r.duration_ms as i64, r.num_turns,
                r.input_tokens as i64, r.cache_creation_tokens as i64, r.cache_read_tokens as i64,
                r.output_tokens as i64, r.cost_usd_equivalent, r.exit, r.session_id, r.summary, r.path
            ])?;
        }

        // Phòng dự án (G9.2): tin nhắn và chủ đề (chủ đề tính từ tin nhắn, [`crate::room::threads`])
        let mut st = tx.prepare("INSERT OR IGNORE INTO messages VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)")?;
        for m in &o.messages {
            n.messages += st.execute(params![
                m.id, m.ts, m.thread, m.title, m.project, m.task, m.from, m.as_task, m.run,
                serde_json::to_string(&m.to)?, m.kind, m.text, serde_json::to_string(&m.seen)?, m.fallback,
                serde_json::to_string(&m.new_tasks)?, m.path, m.line as i64
            ])?;
        }
        let mut st = tx.prepare("INSERT OR IGNORE INTO threads VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)")?;
        for t in crate::room::threads(o) {
            st.execute(params![
                t.id, t.title, t.project, t.task, t.opened_by, t.opened, t.last,
                serde_json::to_string(&t.waiting_on)?, t.closed, t.messages.len() as i64, t.agent_messages as i64
            ])?;
        }

        // Lần chạy thiếu task/agent (file .log của G1): ghép từ dòng Log có mã RUN.
        // Agent = vai trò đầu tiên (không phải dispatcher/ceo) ghi mã RUN đó.
        // Đối tượng: PM thì ưu tiên REQ, vai trò khác ưu tiên task.
        tx.execute_batch(
            "UPDATE runs SET agent = (SELECT e.actor FROM events e
                 WHERE instr(e.message, runs.id) > 0 AND e.actor NOT IN ('dispatcher','ceo','system')
                 ORDER BY e.ts, e.id LIMIT 1)
             WHERE agent = '';
             UPDATE runs SET task_id = (SELECT e.ref_id FROM events e
                 WHERE instr(e.message, runs.id) > 0 AND e.actor = runs.agent
                 ORDER BY CASE WHEN runs.agent = 'pm' THEN e.ref_id NOT LIKE 'REQ-%' ELSE e.ref_id NOT LIKE 'T-%' END, e.ts, e.id
                 LIMIT 1)
             WHERE task_id = '' AND agent IS NOT NULL;
             UPDATE runs SET agent = '' WHERE agent IS NULL;
             UPDATE runs SET task_id = '' WHERE task_id IS NULL;",
        )?;

        tx.execute(
            "INSERT INTO meta VALUES ('indexed_at', ?1)",
            [chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()],
        )?;
    }
    tx.commit()?;
    Ok(n)
}

fn modified(p: &Path) -> String {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}
