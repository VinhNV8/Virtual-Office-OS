//! Tự đề xuất và tự chủ (B2.5, spec `doi-nhan-su-ai-3-mang.md` mục 13). **0 token**: chỉ đọc/ghi file.
//!
//! - Người làm task viết mục `## Đề xuất` (luật ở `agents/de-xuat.md`, Runner nạp vào hồ sơ lần chạy `work`).
//! - Task `done` → [`harvest`] lấy từng đề xuất ra `proposals/DX-0001.md`, ghi đúng 1 dòng `[system] Đề xuất: …` vào Log
//!   của task (đánh dấu đã lấy).
//! - Bậc 2: đề xuất `nội bộ`, nhỏ, trong hạn mức tuần, không nằm trong chuỗi tự duyệt → Rust tự tạo REQ.
//! - Giao ban tuần ([`meeting`]): đúng `meeting_on` + `meeting_at`, Rust tạo 1 dự án + 1 task `analyst` để nhìn lại tuần
//!   và đề xuất việc mới, không qua PM.
//!
//! CEO duyệt / từ chối ở [`crate::ops::Ceo::approve_proposal`] / [`crate::ops::Ceo::reject_proposal`].

use crate::config::{AutonomyCfg, Config};
use crate::edit::{append_log, one_line, yaml_str};
use crate::frontmatter::normalize;
use crate::model::{Proposal, ProposalKind, ProposalStatus, Task, TaskStatus};
use crate::ops::{Ceo, NewRequest};
use crate::store::{Office, PROPOSALS_DIR, write_atomic};
use anyhow::{Context, Result};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use std::fs;
use std::path::Path;

/// Dòng Log `[system]` đánh dấu task đã được lấy đề xuất.
pub const MARK: &str = "Đề xuất:";
/// File luật đề xuất cho agent (CEO sửa được).
pub const RULES_FILE: &str = "agents/de-xuat.md";
/// Thư mục dự án giao ban: `P-NNN-giao-ban-<năm>-w<tuần>`.
const MEETING_SLUG: &str = "giao-ban-";

/// 1 đề xuất đọc được từ mục `## Đề xuất` của task.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Idea {
    pub title: String,
    pub kind: ProposalKind,
    pub dept: String,
    pub tokens: Option<u64>,
    pub reason: String,
    pub outcome: String,
    pub kpi: String,
}

impl Idea {
    /// Trường bắt buộc còn thiếu.
    pub fn missing(&self) -> Vec<&'static str> {
        let mut v = vec![];
        if self.tokens.is_none() {
            v.push("Token");
        }
        if self.reason.trim().is_empty() {
            v.push("Lý do");
        }
        if self.outcome.trim().is_empty() {
            v.push("Kết quả mong muốn");
        }
        v
    }
}

/// Số token: `300000`, `300_000`, `300.000`, `300k`, `1.5M`, `1,5 triệu`, `300000 token`. `None` nếu không đọc được.
pub fn parse_tokens(s: &str) -> Option<u64> {
    let s = s.trim().trim_start_matches('~').trim();
    let num: String = s.chars().take_while(|c| c.is_ascii_digit() || "._, ".contains(*c)).collect();
    let rest = s[num.len()..].trim().to_lowercase();
    let num = num.trim().replace(['_', ' '], "");
    if num.is_empty() {
        return None;
    }
    let mult = if rest.starts_with('k') || rest.starts_with("nghìn") || rest.starts_with("ngàn") {
        1_000.0
    } else if rest.starts_with('m') || rest.starts_with("triệu") {
        1_000_000.0
    } else {
        1.0
    };
    let v: f64 = if mult > 1.0 {
        // có hậu tố: `.` hoặc `,` là dấu thập phân (1.5M, 1,5 triệu)
        num.replace(',', ".").parse().ok()?
    } else {
        // không hậu tố: `.` và `,` là dấu nhóm nghìn (300.000, 300,000)
        num.replace(['.', ','], "").parse().ok()?
    };
    (v > 0.0).then(|| (v * mult).round() as u64)
}

/// Khoá trường (chữ thường, bỏ `**`) → tên trường.
fn field_of(key: &str) -> Option<&'static str> {
    let k = key.trim().trim_matches('*').trim().to_lowercase();
    Some(match k.as_str() {
        "loại" | "loai" | "kind" => "kind",
        "phòng ban" | "phòng" | "phong ban" | "dept" => "dept",
        "token" | "tokens" | "token ước tính" | "ngân sách" => "tokens",
        "lý do" | "ly do" => "reason",
        "kết quả mong muốn" | "kết quả" | "ket qua mong muon" => "outcome",
        "kpi" => "kpi",
        _ => return None,
    })
}

fn kind_of(v: &str) -> ProposalKind {
    let v = v.trim().to_lowercase();
    if v.starts_with("nội bộ") || v.starts_with("noi bo") || v.starts_with("noi_bo") { ProposalKind::NoiBo } else { ProposalKind::CanDuyet }
}

/// Đọc mục `## Đề xuất` (nội dung, không có dòng tiêu đề `##`). Mỗi đề xuất bắt đầu bằng `### <tiêu đề>`, theo sau là
/// các dòng `- Trường: giá trị`; dòng không bắt đầu bằng `- ` nối vào trường trước. Phần trước `###` đầu tiên bỏ qua
/// (thường là `Không có.`).
pub fn parse_ideas(text: &str) -> Vec<Idea> {
    let mut out: Vec<Idea> = vec![];
    let mut last: Option<&'static str> = None;
    for l in text.lines() {
        let t = l.trim();
        if let Some(h) = t.strip_prefix("### ") {
            out.push(Idea { title: one_line(h.trim_matches('*')), ..Default::default() });
            last = None;
            continue;
        }
        let Some(cur) = out.last_mut() else { continue };
        if t.is_empty() {
            continue;
        }
        let (field, value) = match t.strip_prefix("- ").and_then(|r| r.split_once(':')).and_then(|(k, v)| field_of(k).map(|f| (f, v.trim()))) {
            Some((f, v)) => {
                last = Some(f);
                (f, v.to_string())
            }
            None => match last {
                Some(f) => (f, t.to_string()),
                None => continue,
            },
        };
        let join = |old: &mut String, v: &str| {
            if old.is_empty() {
                *old = v.to_string();
            } else {
                *old = format!("{old} {v}");
            }
        };
        match field {
            "kind" => cur.kind = kind_of(&value),
            "dept" => cur.dept = value.trim_matches('`').trim().to_string(),
            "tokens" => cur.tokens = parse_tokens(&value),
            "reason" => join(&mut cur.reason, &value),
            "outcome" => join(&mut cur.outcome, &value),
            "kpi" => join(&mut cur.kpi, &value),
            _ => {}
        }
    }
    out
}

/// Task đã được lấy đề xuất chưa.
pub fn harvested(t: &Task) -> bool {
    t.log.iter().any(|e| e.actor == "system" && e.message.starts_with(MARK))
}

/// Đầu tiêu đề task giao ban (G14: nhận ra task giao ban nằm trong dự án thường trực).
const MEETING_TITLE: &str = "Giao ban tuần ";

/// Task giao ban: thuộc dự án giao ban riêng (cách cũ), hoặc task giao ban trong dự án thường trực (G14).
pub fn is_meeting(o: &Office, t: &Task) -> bool {
    o.projects
        .iter()
        .find(|p| p.id == t.project)
        .is_some_and(|p| p.dir.contains(&format!("-{MEETING_SLUG}")) || (p.ongoing && t.title.starts_with(MEETING_TITLE)))
}

/// G14: dự án thường trực đang mở (nhận giao ban tuần). Nhiều dự án thì lấy mã nhỏ nhất.
pub fn ongoing_project(o: &Office) -> Option<&crate::model::Project> {
    o.projects.iter().filter(|p| p.ongoing && p.status == crate::model::ProjectStatus::Active).min_by(|a, b| a.id.cmp(&b.id))
}

/// Phần hồ sơ thêm vào lần chạy `work` (Runner): luật đề xuất + số đề xuất tối đa của task này.
pub fn profile_part(o: &Office, cfg: &Config, t: &Task) -> Option<String> {
    let a = &cfg.autonomy;
    if !a.enabled {
        return None;
    }
    let text = fs::read_to_string(o.root.join(RULES_FILE)).ok()?;
    let body = crate::frontmatter::parse(&normalize(&text)).map(|d| d.body).unwrap_or(text);
    let max = if is_meeting(o, t) { a.per_meeting } else { a.per_task };
    Some(format!("## Đề xuất việc mới (nguồn: `{RULES_FILE}`)\n\n{}\n\nTask này được ghi tối đa **{max}** đề xuất.", body.trim()))
}

/// Tiêu đề chuẩn hoá để so trùng: chữ thường, chỉ chữ và số.
fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Số lớn nhất của các file `<prefix>NNN….md` trong thư mục (0 nếu không có).
fn max_num(dir: &Path, prefix: &str) -> u32 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let r = n.strip_prefix(prefix)?;
            r.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<u32>().ok()
        })
        .max()
        .unwrap_or(0)
}

/// Tuần ISO của ngày `YYYY-MM-DD…`.
fn week_of(d: &str) -> Option<(i32, u32)> {
    let w = NaiveDate::parse_from_str(d.get(..10)?, "%Y-%m-%d").ok()?.iso_week();
    Some((w.year(), w.week()))
}

/// Số đề xuất đã tự duyệt trong tuần ISO của `now`.
pub fn auto_this_week(o: &Office, now: NaiveDateTime) -> usize {
    let w = now.date().iso_week();
    o.proposals.iter().filter(|p| p.auto && week_of(&p.created) == Some((w.year(), w.week()))).count()
}

/// Task `t` nằm trong REQ do 1 đề xuất tự duyệt tạo ra (chặn chuỗi tự đẻ việc).
fn in_auto_chain(o: &Office, t: &Task) -> bool {
    // G14: task ghi đợt thì xét đúng đợt đó; task cũ thì xét mọi yêu cầu của dự án
    let reqs: Vec<&str> = if !t.request.is_empty() {
        vec![t.request.as_str()]
    } else {
        let Some(p) = o.projects.iter().find(|p| p.id == t.project) else { return false };
        p.requests.iter().map(String::as_str).collect()
    };
    o.proposals.iter().any(|x| x.auto && !x.request.is_empty() && reqs.contains(&x.request.as_str()))
}

/// Nội dung file đề xuất.
fn render(id: &str, i: &Idea, from: &str, source: &str, status: ProposalStatus, auto: bool, request: &str, now: NaiveDateTime, log: &[String]) -> String {
    let or = |s: &str, d: &str| if s.trim().is_empty() { d.to_string() } else { s.trim().to_string() };
    format!(
        "---\nid: {id}\ntitle: {}\nstatus: {status}\nkind: {}\nfrom: {from}\ndept: {}\nsource: {source}\ntokens: {}\nauto: {auto}\ncreated: {}\nrequest: {}\n---\n\
         ## Lý do\n{}\n\n## Kết quả mong muốn\n{}\n\n## KPI\n{}\n\n## Log\n{}\n",
        yaml_str(&i.title),
        i.kind,
        if i.dept.is_empty() { "\"\"".into() } else { yaml_str(&i.dept) },
        i.tokens.unwrap_or(0),
        now.format("%Y-%m-%d"),
        if request.is_empty() { "\"\"".into() } else { request.to_string() },
        or(&i.reason, "Không có."),
        or(&i.outcome, "Không có."),
        or(&i.kpi, "Không ghi."),
        log.join("\n"),
    )
}

/// Ghi chú REQ tạo từ đề xuất (CEO duyệt hoặc tự duyệt).
pub fn request_notes(p: &Proposal) -> String {
    let mut s = format!("Từ đề xuất {} của `{}` (task {}).\n\nLý do: {}", p.id, p.from, p.source, one_line(&p.reason));
    if !p.kpi.trim().is_empty() {
        s += &format!("\n\nKPI: {}", one_line(&p.kpi));
    }
    if !p.dept.is_empty() {
        s += &format!("\n\nPhòng ban đề xuất: `{}`.", p.dept);
    }
    s += &format!("\n\nToken ước tính: {}.", p.tokens);
    s
}

/// Kết quả 1 lượt việc định kỳ: file đã ghi (để commit), ghi chú cho CEO.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Chores {
    pub files: Vec<String>,
    pub notes: Vec<String>,
}

/// Lấy đề xuất từ các task `done` chưa lấy. Tự duyệt (bậc 2) khi đủ điều kiện.
pub fn harvest(root: &Path, now: NaiveDateTime) -> Result<Chores> {
    let o = Office::load(root);
    let Some(cfg) = o.config.as_ref() else { return Ok(Chores::default()) };
    let a: &AutonomyCfg = &cfg.autonomy;
    if !a.enabled {
        return Ok(Chores::default());
    }
    let todo: Vec<&Task> = o.tasks.iter().filter(|t| t.status == TaskStatus::Done && !t.ideas.trim().is_empty() && !harvested(t)).collect();
    if todo.is_empty() {
        return Ok(Chores::default());
    }
    let mut out = Chores::default();
    let ceo = Ceo::at(root, now);
    let ts = now.format("%Y-%m-%d %H:%M");
    let mut next_dx = max_num(&root.join(PROPOSALS_DIR), "DX-");
    let mut open: Vec<String> = o.proposals.iter().filter(|p| p.status == ProposalStatus::New).map(|p| norm(&p.title)).collect();
    let mut autos = auto_this_week(&o, now);
    let depts: Vec<&String> = cfg.depts.keys().collect();
    fs::create_dir_all(root.join(PROPOSALS_DIR)).context("không tạo được thư mục proposals/")?;

    for t in todo {
        let ideas = parse_ideas(&t.ideas);
        let max = if is_meeting(&o, t) { a.per_meeting } else { a.per_task };
        let chain = in_auto_chain(&o, t);
        let (mut took, mut skipped) = (vec![], vec![]);
        for (n, mut i) in ideas.into_iter().enumerate() {
            let name = if i.title.is_empty() { format!("mục {}", n + 1) } else { format!("\"{}\"", i.title) };
            if n >= max {
                skipped.push(format!("{name} vượt {max} đề xuất mỗi task"));
                continue;
            }
            let miss = i.missing();
            if i.title.is_empty() || !miss.is_empty() {
                let mut m = miss;
                if i.title.is_empty() {
                    m.insert(0, "tiêu đề");
                }
                skipped.push(format!("{name} thiếu {}", m.join(", ")));
                continue;
            }
            if i.title.chars().count() > 120 {
                i.title = i.title.chars().take(119).collect::<String>() + "…";
            }
            // G15 bước B (LES-0005, DEC-0053): phòng ban phải có file trong agents/depts/, sai thì bỏ đề xuất (trước đây xoá trống)
            if !i.dept.is_empty() && !(depts.iter().any(|d| **d == i.dept) && root.join(format!("agents/depts/{}.md", i.dept)).is_file()) {
                skipped.push(format!("{name}: phòng ban `{}` không có trong agents/depts/", i.dept));
                continue;
            }
            if open.contains(&norm(&i.title)) {
                skipped.push(format!("{name} trùng đề xuất đang chờ"));
                continue;
            }
            if open.len() >= a.max_open {
                skipped.push(format!("{name}: hộp đề xuất đầy ({} đang chờ CEO)", a.max_open));
                continue;
            }
            next_dx += 1;
            let id = format!("DX-{next_dx:04}");
            let mut log = vec![format!("- {ts} [system] Lấy từ {} ({})", t.id, t.owner)];
            let auto_ok = i.kind == ProposalKind::NoiBo && i.tokens.unwrap_or(u64::MAX) <= a.auto_max_tokens && autos < a.auto_per_week && !chain;
            let (status, request) = if auto_ok {
                let req_id = ceo.next_request_id();
                let p = Proposal {
                    id: id.clone(),
                    title: i.title.clone(),
                    from: t.owner.clone(),
                    dept: i.dept.clone(),
                    source: t.id.clone(),
                    tokens: i.tokens.unwrap_or(0),
                    reason: i.reason.clone(),
                    kpi: i.kpi.clone(),
                    ..Default::default()
                };
                let r = NewRequest {
                    title: i.title.clone(),
                    priority: "low".into(),
                    needs_plan_approval: false,
                    outcome: i.outcome.clone(),
                    notes: request_notes(&p),
                    ..Default::default()
                };
                let rel = format!("inbox/{req_id}.md");
                let text = ceo.render_request_by(&req_id, &r, "system", &format!("Tạo từ {id} (tự duyệt bậc 2)"));
                write_atomic(&root.join(&rel), text.as_bytes()).with_context(|| format!("không ghi được {rel}"))?;
                out.files.push(rel);
                log.push(format!("- {ts} [system] Tự duyệt bậc 2 → {req_id} (nội bộ, {} token, lần {}/{} tuần này)", i.tokens.unwrap_or(0), autos + 1, a.auto_per_week));
                autos += 1;
                (ProposalStatus::Approved, req_id)
            } else {
                open.push(norm(&i.title));
                (ProposalStatus::New, String::new())
            };
            let rel = format!("{PROPOSALS_DIR}/{id}.md");
            let text = render(&id, &i, &t.owner, &t.id, status, auto_ok, &request, now, &log);
            write_atomic(&root.join(&rel), text.as_bytes()).with_context(|| format!("không ghi được {rel}"))?;
            out.files.push(rel);
            took.push(if auto_ok { format!("{id} (tự duyệt → {request})") } else { id });
        }
        let mut msg = if took.is_empty() { format!("{MARK} không có") } else { format!("{MARK} đã lấy {}", took.join(", ")) };
        if !skipped.is_empty() {
            msg += &format!(". Bỏ: {}", skipped.join("; "));
        }
        let text = normalize(&fs::read_to_string(root.join(&t.path)).with_context(|| format!("không đọc được {}", t.path))?);
        write_atomic(&root.join(&t.path), append_log(&text, &format!("- {ts} [system] {}", one_line(&msg))).as_bytes())
            .with_context(|| format!("không ghi được {}", t.path))?;
        out.files.push(t.path.clone());
        if !took.is_empty() {
            out.notes.push(format!("{}: {}", t.id, took.join(", ")));
        }
    }
    Ok(out)
}

/// Số đề xuất đang chờ CEO (thanh bên web). Chỉ đọc frontmatter của `proposals/DX-*.md`.
pub fn open_count(root: &Path) -> usize {
    fs::read_dir(root.join(PROPOSALS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("DX-"))
        .filter_map(|e| fs::read_to_string(e.path()).ok())
        .filter(|t| crate::frontmatter::parse(&normalize(t)).is_ok_and(|d| d.fields.get("status").and_then(|v| v.as_str()) == Some("new")))
        .count()
}

// ---------- Giao ban tuần ----------

/// Giờ giao ban; `None` = tắt.
fn meeting_time(a: &AutonomyCfg) -> Option<(Weekday, NaiveTime)> {
    if !a.enabled {
        return None;
    }
    let day: Weekday = a.meeting_on.trim().parse().ok()?;
    let at = NaiveTime::parse_from_str(a.meeting_at.trim(), "%H:%M").ok()?;
    Some((day, at))
}

/// Tên thư mục dự án giao ban của tuần (không có `P-NNN-`).
pub fn meeting_slug(now: NaiveDateTime) -> String {
    let w = now.date().iso_week();
    format!("{MEETING_SLUG}{}-w{:02}", w.year(), w.week())
}

/// Tuần này cần tạo giao ban chưa: đã qua giờ giao ban của tuần ISO hiện tại, chưa có dự án giao ban tuần này.
/// Mở máy muộn (sau giờ, cùng tuần) thì vẫn tạo; tuần đã qua thì không tạo bù.
pub fn meeting_due(o: &Office, now: NaiveDateTime) -> bool {
    let Some(cfg) = o.config.as_ref() else { return false };
    let Some((day, at)) = meeting_time(&cfg.autonomy) else { return false };
    let (d, today) = (day.num_days_from_monday(), now.weekday().num_days_from_monday());
    if today < d || (today == d && now.time() < at) {
        return false;
    }
    let slug = format!("-{}", meeting_slug(now));
    let w = now.date().iso_week();
    let title = format!("{MEETING_TITLE}{}-W{:02}:", w.year(), w.week());
    !o.projects.iter().any(|p| p.dir.ends_with(&slug)) && !o.tasks.iter().any(|t| t.title.starts_with(&title) && is_meeting(o, t))
}

/// Tạo dự án + task giao ban của tuần nếu đến hạn.
pub fn meeting(root: &Path, now: NaiveDateTime) -> Result<Chores> {
    let o = Office::load(root);
    if !meeting_due(&o, now) {
        return Ok(Chores::default());
    }
    let cfg = o.config.as_ref().context("vo.toml lỗi")?;
    let a = &cfg.autonomy;
    let w = now.date().iso_week();
    let week = format!("{}-W{:02}", w.year(), w.week());
    let tid = format!("T-{:04}", o.tasks.iter().filter_map(|t| t.id.strip_prefix("T-")?.parse::<u32>().ok()).max().unwrap_or(0) + 1);
    // G14: có dự án thường trực thì giao ban là 1 task trong đó, không mở dự án mới mỗi tuần
    let home = ongoing_project(&o);
    let pid = home.map(|p| p.id.clone()).unwrap_or_else(|| format!("P-{:03}", max_num(&root.join("projects"), "P-") + 1));
    let dir = home.map(|p| p.dir.clone()).unwrap_or_else(|| format!("projects/{pid}-{}", meeting_slug(now)));
    let (ts, day) = (now.format("%Y-%m-%d %H:%M"), now.format("%Y-%m-%d"));
    let out_file = format!("{dir}/outputs/{tid}/giao-ban.md");
    let project = format!(
        "---\nid: {pid}\ntitle: Giao ban tuần {week}\nstatus: active\ngoal: \"Nhìn lại tuần {week} và đề xuất việc nên làm tiếp\"\ndeadline: \"\"\nbudget_tokens: {tok}\nrequests: []\n---\n\
         ## Phạm vi\n- Làm: nhìn lại tuần bằng số liệu có trong `office/`, đề xuất tối đa {max} việc mới vào hộp đề xuất.\n\
         - Không làm: tự giao việc, sửa file ngoài task và thư mục output của task.\n\n\
         ## Kế hoạch\n| Task | Việc | Người làm | Phụ thuộc |\n|---|---|---|---|\n| {tid} | Giao ban tuần {week}: nhìn lại và đề xuất | analyst | — |\n\n\
         ## Rủi ro\n- Chưa có số liệu kênh (B5): nhìn lại chỉ dựa trên task, lần chạy, báo cáo trong `office/`.\n\n\
         ## Log\n- {ts} [system] Tạo giao ban tuần (B2.5, `[autonomy]` meeting_on = {on}, meeting_at = {at})\n",
        tok = a.meeting_tokens,
        max = a.per_meeting,
        on = a.meeting_on,
        at = a.meeting_at,
    );
    let task = format!(
        "---\nid: {tid}\nproject: {pid}\ntitle: {title}\nowner: analyst\ndept: \"\"\nstatus: todo\npriority: medium\ndepends_on: []\nattempts: 0\n\
         budget_tokens: {tok}\ncreated: {day}\ndeadline: \"\"\nblocked_reason: \"\"\n---\n\
         ## Mô tả\nGiao ban hằng tuần (hệ thống tự tạo, không qua PM). Mục đích: công ty không chỉ chờ CEO giao việc. Bạn nhìn lại tuần qua \
         bằng số liệu có thật, rồi đề xuất tối đa {max} việc nên làm tiếp. CEO duyệt đề xuất trên trang Đề xuất.\n\n\
         Đọc (chỉ đọc, không sửa):\n\
         - Báo cáo tuần gần nhất trong `reports/weekly/` và báo cáo ngày 7 ngày qua trong `reports/daily/`\n\
         - `company/goals.md`, `company/priorities.md`\n\
         - 10 mục cuối của `memory/decisions.md` và `memory/lessons.md`\n\
         - `knowledge/competitors.md`, `knowledge/playbooks.md`\n\
         - Các dự án `done` trong 7 ngày qua (`projects/*/project.md`, mục Bàn giao của task)\n\
         - `proposals/`: đề xuất đang chờ (`status: new`) và bị từ chối 28 ngày qua (đọc lý do CEO từ chối)\n\n\
         ## Acceptance Criteria\n\
         - [ ] `{out_file}` có 2 mục: `## Nhìn lại tuần` (tối đa 5 gạch, mỗi gạch có số liệu và dẫn file làm căn cứ) và `## Rủi ro`\n\
         - [ ] Mục `## Đề xuất` của task có 1–{max} đề xuất, đủ các trường bắt buộc; `Lý do` dẫn ít nhất 1 file trong `office/`\n\
         - [ ] Không đề xuất trùng đề xuất đang chờ hoặc bị từ chối 28 ngày qua, trừ khi `Lý do` nêu điều mới so với lần trước\n\n\
         ## Output\n- {out_file}\n\n\
         ## Log\n- {ts} [system] Tạo task giao ban tuần {week}\n",
        tok = a.meeting_tokens,
        max = a.per_meeting,
        title = yaml_str(&format!("Giao ban tuần {week}: nhìn lại và đề xuất việc mới")),
    );
    let files = vec![format!("{dir}/project.md"), format!("{dir}/tasks/{tid}.md")];
    fs::create_dir_all(root.join(&dir).join("tasks")).with_context(|| format!("không tạo được {dir}"))?;
    let project = match home {
        Some(p) => {
            let cur = normalize(&fs::read_to_string(root.join(&p.path)).with_context(|| format!("không đọc được {}", p.path))?);
            crate::edit::append_log(&cur, &format!("- {ts} [system] Thêm task giao ban tuần {week}: {tid}"))
        }
        None => project,
    };
    write_atomic(&root.join(&files[0]), project.as_bytes()).with_context(|| format!("không ghi được {}", files[0]))?;
    write_atomic(&root.join(&files[1]), task.as_bytes()).with_context(|| format!("không ghi được {}", files[1]))?;
    Ok(Chores { files, notes: vec![format!("giao ban {week}: {pid} / {tid}")] })
}

/// Việc định kỳ của B2.5 (gọi từ `vo serve`): tạo giao ban đến hạn, rồi lấy đề xuất.
pub fn chores(root: &Path, now: NaiveDateTime) -> Result<Chores> {
    let mut c = meeting(root, now)?;
    let h = harvest(root, now)?;
    c.files.extend(h.files);
    c.notes.extend(h.notes);
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens() {
        for (s, v) in [("300000", 300_000), ("300_000", 300_000), ("300.000", 300_000), ("300,000 token", 300_000), ("300k", 300_000), ("1.5M", 1_500_000), ("1,5 triệu", 1_500_000), ("~200 nghìn", 200_000)] {
            assert_eq!(parse_tokens(s), Some(v), "{s}");
        }
        assert_eq!(parse_tokens("nhiều"), None);
        assert_eq!(parse_tokens("0"), None);
    }

    #[test]
    fn ideas() {
        let text = "Ghi chú trước\n\n### Viết loạt 3 bài\n- Loại: nội bộ\n- Phòng ban: `facebook`\n- **Token**: 300k\n- Lý do: T-0019 có 2 câu hỏi\n  (outputs/T-0019/bai-b.md)\n- Kết quả mong muốn: 3 bài nháp\n- KPI: share/bài\n\n### Làm video\n- Token: 1M\n- Lý do: x\n";
        let v = parse_ideas(text);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].title, "Viết loạt 3 bài");
        assert_eq!(v[0].kind, ProposalKind::NoiBo);
        assert_eq!(v[0].dept, "facebook");
        assert_eq!(v[0].tokens, Some(300_000));
        assert_eq!(v[0].reason, "T-0019 có 2 câu hỏi (outputs/T-0019/bai-b.md)", "dòng tiếp nối nối vào trường trước");
        assert!(v[0].missing().is_empty());
        assert_eq!(v[1].kind, ProposalKind::CanDuyet, "thiếu Loại = cần duyệt");
        assert_eq!(v[1].missing(), vec!["Kết quả mong muốn"]);
        assert!(parse_ideas("Không có.").is_empty());
    }

    #[test]
    fn title_norm() {
        assert_eq!(norm("Viết  loạt 3 bài \"lỗi\"!"), norm("viết loạt 3 bài lỗi"));
    }
}
