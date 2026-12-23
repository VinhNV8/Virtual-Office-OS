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
    /// G15 bước C, `sửa prompt`: file sửa, khối `#### Tìm`, khối `#### Thay bằng` (nguyên văn trong khối mã)
    pub file: String,
    pub find: String,
    pub replace: String,
}

impl Idea {
    /// Trường bắt buộc còn thiếu.
    pub fn missing(&self) -> Vec<&'static str> {
        let mut v = vec![];
        // Sửa prompt, luật máy: không tốn token làm việc (Rust áp / CEO thêm luật), không bắt buộc Token
        if self.tokens.is_none() && matches!(self.kind, ProposalKind::NoiBo | ProposalKind::CanDuyet) {
            v.push("Token");
        }
        if self.kind == ProposalKind::SuaPrompt {
            if self.file.trim().is_empty() {
                v.push("File");
            }
            if self.find.trim().is_empty() {
                v.push("Tìm");
            }
            if self.replace.trim().is_empty() {
                v.push("Thay bằng");
            }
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
        "file" | "tệp" | "file sửa" => "file",
        _ => return None,
    })
}

fn kind_of(v: &str) -> ProposalKind {
    let v = v.trim().to_lowercase();
    let any = |xs: &[&str]| xs.iter().any(|x| v.starts_with(x));
    if any(&["nội bộ", "noi bo", "noi_bo"]) {
        ProposalKind::NoiBo
    } else if any(&["sửa prompt", "sua prompt", "sua_prompt"]) {
        ProposalKind::SuaPrompt
    } else if any(&["luật máy", "luat may", "luat_may"]) {
        ProposalKind::LuatMay
    } else {
        ProposalKind::CanDuyet
    }
}

/// Tiêu đề khối nguyên văn của đề xuất sửa prompt: `#### Tìm`, `#### Thay bằng`.
fn block_of(t: &str) -> Option<&'static str> {
    match t.strip_prefix("#### ")?.trim().trim_end_matches(':').to_lowercase().as_str() {
        "tìm" | "tim" => Some("find"),
        "thay bằng" | "thay bang" => Some("replace"),
        _ => None,
    }
}

/// Nội dung khối mã đầu tiên của `s` (bỏ dòng mở và đóng). Không có khối mã thì trả nguyên `s` (đã trim).
pub fn unfence(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let Some(start) = lines.iter().position(|l| crate::model::fence_of(l).is_some()) else { return s.trim().to_string() };
    let f = crate::model::fence_of(lines[start]).unwrap();
    let body: Vec<&str> = lines[start + 1..].iter().take_while(|l| !crate::model::closes_fence(l, f)).copied().collect();
    body.join("\n")
}

/// Khối mã bao `s` an toàn: dấu `` ` `` dài hơn mọi dãy `` ` `` trong `s` (ít nhất 3).
fn fenced(s: &str) -> String {
    let longest = s.lines().filter_map(crate::model::fence_of).filter(|(c, _)| *c == '`').map(|(_, n)| n).max().unwrap_or(0);
    let f = "`".repeat((longest + 1).max(3));
    format!("{f}text\n{s}\n{f}")
}

/// Đọc mục `## Đề xuất` (nội dung, không có dòng tiêu đề `##`). Mỗi đề xuất bắt đầu bằng `### <tiêu đề>`, theo sau là
/// các dòng `- Trường: giá trị`; dòng không bắt đầu bằng `- ` nối vào trường trước. Phần trước `###` đầu tiên bỏ qua
/// (thường là `Không có.`). G15 bước C: `#### Tìm` / `#### Thay bằng` + 1 khối mã = đoạn văn nguyên văn.
pub fn parse_ideas(text: &str) -> Vec<Idea> {
    let mut out: Vec<Idea> = vec![];
    let mut last: Option<&'static str> = None;
    // Đang đọc khối nguyên văn: (trường, khối mã đã mở, các dòng)
    let mut cap: Option<(&'static str, Option<(char, usize)>, Vec<String>)> = None;
    for l in text.lines() {
        if let Some((which, fence, buf)) = cap.as_mut() {
            match *fence {
                Some(f) if crate::model::closes_fence(l, f) => {
                    let v = buf.join("\n");
                    if let Some(cur) = out.last_mut() {
                        if *which == "find" { cur.find = v } else { cur.replace = v }
                    }
                    cap = None;
                    continue;
                }
                Some(_) => {
                    buf.push(l.to_string());
                    continue;
                }
                None if l.trim().is_empty() => continue,
                None => match crate::model::fence_of(l) {
                    Some(f) => {
                        *fence = Some(f);
                        continue;
                    }
                    // Tiêu đề khối không có khối mã theo sau: bỏ, đọc dòng này như thường
                    None => cap = None,
                },
            }
        }
        let t = l.trim();
        if let Some(which) = block_of(t).filter(|_| !out.is_empty()) {
            cap = Some((which, None, vec![]));
            last = None;
            continue;
        }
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
            "file" => cur.file = value.trim_matches('`').trim().replace('\\', "/"),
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

/// File agent không bao giờ được đề xuất sửa (DEC-0054): Reviewer chấm điểm, luật đề xuất, luật máy, hướng dẫn chung.
pub const NEVER_EDIT: [&str; 6] = ["agents/roles/reviewer.md", RULES_FILE, crate::checks::FILE, "CLAUDE.md", "AGENTS.md", "vo.toml"];

/// Mã `T-NNNN` nhắc trong văn bản (không trùng, theo thứ tự gặp).
pub fn cited_tasks(text: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for w in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        if w.len() == 6 && w.starts_with("T-") && w[2..].chars().all(|c| c.is_ascii_digit()) && !v.iter().any(|x| x == w) {
            v.push(w.to_string());
        }
    }
    v
}

/// File sửa prompt hợp lệ: `agents/roles/*.md` hoặc `agents/depts/*.md`, không phải file cấm.
pub fn prompt_file_ok(f: &str) -> bool {
    (f.starts_with("agents/roles/") || f.starts_with("agents/depts/"))
        && f.ends_with(".md")
        && !f.contains("..")
        && f.matches('/').count() == 2
        && !NEVER_EDIT.contains(&f)
}

/// Số lần `find` xuất hiện trong `text` (cả hai đã chuẩn hoá xuống dòng).
pub fn occurrences(text: &str, find: &str) -> usize {
    let (t, f) = (normalize(text), normalize(find));
    if f.is_empty() { 0 } else { t.matches(f.as_str()).count() }
}

/// Đề xuất `sửa prompt` / `luật máy` hợp lệ chưa (G15 bước C, spec mục 5.2). `Err(lý do bỏ)`.
/// `busy`: file đang có đề xuất sửa prompt chờ duyệt hoặc đang đo (kể cả đề xuất vừa lấy trong lượt này).
fn check_edit(o: &Office, t: &Task, i: &Idea, busy: &[String]) -> std::result::Result<(), String> {
    if !is_meeting(o, t) {
        return Err(format!("`{}` chỉ được đề xuất từ task giao ban", i.kind));
    }
    // ≥ 2 task (khác task nguồn) có lần trả lại thật
    let returned: Vec<String> = cited_tasks(&i.reason)
        .into_iter()
        .filter(|id| *id != t.id && o.tasks.iter().any(|x| x.id == *id && x.log.iter().any(|e| crate::metrics::return_source(e).is_some())))
        .collect();
    if returned.len() < 2 {
        return Err(format!("Lý do phải dẫn ít nhất 2 task đã bị trả lại (thấy {})", returned.len()));
    }
    if i.kind != ProposalKind::SuaPrompt {
        return Ok(());
    }
    if !prompt_file_ok(&i.file) {
        return Err(format!("không được sửa `{}` (chỉ agents/roles/*.md, agents/depts/*.md, trừ reviewer.md)", i.file));
    }
    let Ok(text) = fs::read_to_string(o.root.join(&i.file)) else { return Err(format!("không có file `{}`", i.file)) };
    match occurrences(&text, &i.find) {
        1 => {}
        0 => return Err(format!("đoạn Tìm không có trong `{}`", i.file)),
        n => return Err(format!("đoạn Tìm xuất hiện {n} lần trong `{}`, cần đúng 1", i.file)),
    }
    if normalize(&i.find).trim() == normalize(&i.replace).trim() {
        return Err("Thay bằng giống hệt Tìm".into());
    }
    if busy.contains(&i.file) {
        return Err(format!("`{}` đang có đề xuất sửa prompt chờ duyệt hoặc đang đo", i.file));
    }
    Ok(())
}

/// File đang có đề xuất sửa prompt chờ duyệt hoặc đang đo (1 file chỉ 1 thay đổi một lúc để đo được).
fn busy_files(o: &Office) -> Vec<String> {
    o.proposals
        .iter()
        .filter(|p| p.kind == ProposalKind::SuaPrompt && (p.status == ProposalStatus::New || p.measure == MEASURING))
        .map(|p| p.file.clone())
        .collect()
}

/// Giá trị `measure`.
pub const MEASURING: &str = "dang_do";
pub const MEASURED: &str = "xong";
pub const WORSE: &str = "kem_hon";
pub const UNDONE: &str = "hoan_tac";

/// Đề xuất có áp bản sửa vào file (sửa prompt, đổi model): có `file`, `measure`, mục Tìm / Thay bằng.
pub fn edits_file(k: ProposalKind) -> bool {
    matches!(k, ProposalKind::SuaPrompt | ProposalKind::DoiModel)
}

/// Nội dung file đề xuất. Mục `## Tìm` / `## Thay bằng` nằm **sau** `## Log`: đoạn nguyên văn có thể chứa dòng `## Log`
/// của hồ sơ vai trò, mà [`append_log`] ghi vào mục `## Log` đầu tiên.
pub fn render_doc(p: &Proposal, log: &[String]) -> String {
    let or = |s: &str, d: &str| if s.trim().is_empty() { d.to_string() } else { s.trim().to_string() };
    let q = |s: &str| if s.is_empty() { "\"\"".to_string() } else { yaml_str(s) };
    let mut head = format!(
        "---\nid: {}\ntitle: {}\nstatus: {}\nkind: {}\nfrom: {}\ndept: {}\nsource: {}\ntokens: {}\nauto: {}\ncreated: {}\nrequest: {}\n",
        p.id,
        yaml_str(&p.title),
        p.status,
        p.kind,
        p.from,
        q(&p.dept),
        p.source,
        p.tokens,
        p.auto,
        p.created,
        if p.request.is_empty() { "\"\"".into() } else { p.request.clone() },
    );
    if edits_file(p.kind) {
        head += &format!("file: {}\nrole: {}\nmeasure: {}\nbaseline: {}\napplied: {}\n", q(&p.file), q(&p.role), q(&p.measure), q(&p.baseline), q(&p.applied));
    }
    let mut s = format!(
        "{head}---\n## Lý do\n{}\n\n## Kết quả mong muốn\n{}\n\n## KPI\n{}\n\n## Log\n{}\n",
        or(&p.reason, "Không có."),
        or(&p.outcome, "Không có."),
        or(&p.kpi, "Không ghi."),
        log.join("\n"),
    );
    if edits_file(p.kind) {
        s += &format!("\n## Tìm\n{}\n\n## Thay bằng\n{}\n", fenced(&p.find), fenced(&p.replace));
    }
    s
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
    let mut busy = busy_files(&o);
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
            if matches!(i.kind, ProposalKind::SuaPrompt | ProposalKind::LuatMay) {
                if let Err(why) = check_edit(&o, t, &i, &busy) {
                    skipped.push(format!("{name}: {why}"));
                    continue;
                }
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
                if i.kind == ProposalKind::SuaPrompt {
                    busy.push(i.file.clone());
                }
                (ProposalStatus::New, String::new())
            };
            let rel = format!("{PROPOSALS_DIR}/{id}.md");
            let doc = Proposal {
                id: id.clone(),
                title: i.title.clone(),
                status,
                kind: i.kind,
                from: t.owner.clone(),
                dept: i.dept.clone(),
                source: t.id.clone(),
                tokens: i.tokens.unwrap_or(0),
                auto: auto_ok,
                created: now.format("%Y-%m-%d").to_string(),
                request: request.clone(),
                reason: i.reason.clone(),
                outcome: i.outcome.clone(),
                kpi: i.kpi.clone(),
                file: i.file.clone(),
                find: i.find.clone(),
                replace: i.replace.clone(),
                ..Default::default()
            };
            let text = render_doc(&doc, &log);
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

/// Bản sửa đã áp mà đo ra kém hơn (`measure: kem_hon`): (mã, tiêu đề). Hộp Cần quyết định; chỉ đọc frontmatter.
pub fn worse_edits(root: &Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = fs::read_dir(root.join(PROPOSALS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("DX-"))
        .filter_map(|e| fs::read_to_string(e.path()).ok())
        .filter_map(|t| {
            let d = crate::frontmatter::parse(&normalize(&t)).ok()?;
            let s = |k: &str| d.fields.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            (s("measure") == WORSE).then(|| (s("id"), s("title")))
        })
        .collect();
    v.sort();
    v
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
         Có ≥ 2 lần trả lại cùng nguyên nhân của 1 vai trò thì được đề xuất `sửa prompt` cho vai trò đó (cách viết ở `{RULES_FILE}`).\n\n\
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

// ---------- G15 bước C: đo sau khi áp, gợi ý đổi model ----------

/// Số việc xong sau khi áp bản sửa thì chốt kết quả đo.
pub const MEASURE_N: usize = 5;

/// Đối tượng đo của 1 đề xuất sửa file: vai trò (`agents/roles/X.md`, `doi_model`) hoặc phòng (`agents/depts/D.md`).
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Role(String),
    Dept(String),
}

impl Target {
    pub fn of(p: &Proposal) -> Option<Target> {
        if p.kind == ProposalKind::DoiModel {
            return (!p.role.is_empty()).then(|| Target::Role(p.role.clone()));
        }
        let stem = |pre: &str| p.file.strip_prefix(pre).and_then(|r| r.strip_suffix(".md")).map(String::from);
        stem("agents/roles/").map(Target::Role).or_else(|| stem("agents/depts/").map(Target::Dept))
    }

    fn hits(&self, t: &Task) -> bool {
        match self {
            Target::Role(r) => t.owner == *r,
            Target::Dept(d) => t.dept == *d,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Target::Role(r) => format!("vai trò `{r}`"),
            Target::Dept(d) => format!("phòng `{d}`"),
        }
    }
}

/// Lúc task xong = dòng Log cuối.
fn done_at(t: &Task) -> &str {
    t.log.last().map(|e| e.ts.as_str()).unwrap_or("")
}

fn first_pass(t: &Task) -> bool {
    !t.log.iter().any(|e| crate::metrics::return_source(e).is_some())
}

/// Đạt ngay lần đầu của đối tượng trong [`crate::metrics::WINDOW_DAYS`] ngày tới `now`: `(đạt, xong)`.
pub fn pass_rate(o: &Office, target: &Target, now: NaiveDateTime) -> (usize, usize) {
    let (from, to) = crate::metrics::window(now.date());
    let (f, t) = (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string());
    let done: Vec<&Task> = o
        .tasks
        .iter()
        .filter(|x| x.status == TaskStatus::Done && target.hits(x))
        .filter(|x| done_at(x).get(..10).is_some_and(|d| d >= f.as_str() && d <= t.as_str()))
        .collect();
    (done.iter().filter(|x| first_pass(x)).count(), done.len())
}

fn ratio(s: &str) -> Option<(usize, usize)> {
    let (a, b) = s.split_once('/')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

/// Đề xuất đang đo đủ [`MEASURE_N`] việc xong sau `applied` thì chốt: ghi kết quả vào Log, `measure: xong | kem_hon`.
pub fn measure(root: &Path, now: NaiveDateTime) -> Result<Chores> {
    let o = Office::load(root);
    let mut out = Chores::default();
    let ts = now.format("%Y-%m-%d %H:%M");
    for p in o.proposals.iter().filter(|p| p.measure == MEASURING && !p.applied.is_empty()) {
        let Some(target) = Target::of(p) else { continue };
        let mut after: Vec<&Task> = o.tasks.iter().filter(|t| t.status == TaskStatus::Done && target.hits(t) && done_at(t) > p.applied.as_str()).collect();
        if after.len() < MEASURE_N {
            continue;
        }
        after.sort_by(|a, b| done_at(a).cmp(done_at(b)));
        after.truncate(MEASURE_N);
        let x = after.iter().filter(|t| first_pass(t)).count();
        let ids: Vec<&str> = after.iter().map(|t| t.id.as_str()).collect();
        let (worse, base) = match ratio(&p.baseline) {
            Some((a, b)) if b > 0 => (x * b < a * MEASURE_N, format!("{a}/{b}")),
            _ => (false, "chưa có".into()),
        };
        let verdict = if worse { "kém hơn, CEO xem và cân nhắc Hoàn tác" } else { "không kém hơn" };
        let line = format!("- {ts} [system] Sau {MEASURE_N} việc ({}): đạt ngay lần đầu {x}/{MEASURE_N} (lúc duyệt: {base}), {verdict}", ids.join(", "));
        let text = normalize(&fs::read_to_string(root.join(&p.path)).with_context(|| format!("không đọc được {}", p.path))?);
        let text = crate::edit::set_field(&text, "measure", if worse { WORSE } else { MEASURED })?;
        write_atomic(&root.join(&p.path), append_log(&text, &line).as_bytes()).with_context(|| format!("không ghi được {}", p.path))?;
        out.files.push(p.path.clone());
        out.notes.push(format!("{} đo xong: {x}/{MEASURE_N}{}", p.id, if worse { " (kém hơn)" } else { "" }));
    }
    Ok(out)
}

/// Gợi ý đổi model: đủ việc, đạt ngay lần đầu cao thì thử model rẻ hơn.
pub const HINT_MIN_DONE: usize = 10;
pub const HINT_MIN_PCT: u64 = 90;

/// Model rẻ hơn 1 bậc (chỉ tên ngắn của Claude).
pub fn cheaper(model: &str) -> Option<&'static str> {
    match model.trim() {
        "opus" => Some("sonnet"),
        "sonnet" => Some("haiku"),
        _ => None,
    }
}

/// Mỗi tuần ISO tối đa 1 gợi ý `doi_model` (hệ thống tạo, 0 token), sau giờ giao ban. CEO duyệt thì Rust sửa
/// `model` của `[agents.<vai trò>]` trong `vo.toml` và đo [`MEASURE_N`] việc như sửa prompt.
pub fn model_hint(root: &Path, now: NaiveDateTime) -> Result<Chores> {
    let o = Office::load(root);
    let Some(cfg) = o.config.as_ref() else { return Ok(Chores::default()) };
    let Some((day, at)) = meeting_time(&cfg.autonomy) else { return Ok(Chores::default()) };
    let (d, today) = (day.num_days_from_monday(), now.weekday().num_days_from_monday());
    if today < d || (today == d && now.time() < at) {
        return Ok(Chores::default());
    }
    let w = now.date().iso_week();
    let hints: Vec<&Proposal> = o.proposals.iter().filter(|p| p.kind == ProposalKind::DoiModel).collect();
    if hints.iter().any(|p| week_of(&p.created) == Some((w.year(), w.week()))) {
        return Ok(Chores::default());
    }
    let cutoff = (now.date() - chrono::Duration::days(crate::metrics::WINDOW_DAYS)).format("%Y-%m-%d").to_string();
    let quality = crate::metrics::role_quality(&o, cfg, crate::metrics::window(now.date()).0, now.date());
    let pick = quality.iter().find_map(|(role, q)| {
        let a = cfg.agents.get(role)?;
        if role == "reviewer" || !a.enabled || a.brain != crate::brain::Brain::Claude || q.done.len() < HINT_MIN_DONE || q.first_pass_pct()? < HINT_MIN_PCT {
            return None;
        }
        let to = cheaper(&a.model)?;
        let taken = hints.iter().any(|p| {
            p.role == *role && (p.status == ProposalStatus::New || p.measure == MEASURING || (p.status == ProposalStatus::Rejected && p.created.as_str() >= cutoff.as_str()))
        });
        (!taken).then(|| (role.clone(), a.model.trim().to_string(), to, q.clone()))
    });
    let Some((role, from, to, q)) = pick else { return Ok(Chores::default()) };
    let week = format!("{}-W{:02}", w.year(), w.week());
    // Nguồn = task giao ban tuần này (tạo cùng lượt, trước bước này). Chưa có giao ban thì chưa gợi ý.
    let Some(source) = o.tasks.iter().find(|t| t.title.starts_with(&format!("{MEETING_TITLE}{week}:")) && is_meeting(&o, t)).map(|t| t.id.clone()) else {
        return Ok(Chores::default());
    };
    let id = format!("DX-{:04}", max_num(&root.join(PROPOSALS_DIR), "DX-") + 1);
    let cost = q.cost_per_done().filter(|c| *c > 0.0).map(|c| format!("{c:.2} USD/việc")).unwrap_or_else(|| "chưa đủ số liệu giá".into());
    let p = Proposal {
        id: id.clone(),
        title: format!("Thử model {to} cho {role} (đang {from})"),
        status: ProposalStatus::New,
        kind: ProposalKind::DoiModel,
        from: "system".into(),
        source,
        created: now.format("%Y-%m-%d").to_string(),
        reason: format!(
            "28 ngày qua `{role}` xong {} việc, đạt ngay lần đầu {}/{} ({}%). Chi phí hiện tại: {cost}. Model rẻ hơn có thể đủ tốt.",
            q.done.len(),
            q.first_pass,
            q.done.len(),
            q.first_pass_pct().unwrap_or(0)
        ),
        outcome: format!("`{role}` chạy model `{to}`, chi phí mỗi việc giảm mà đạt ngay lần đầu không kém hơn sau {MEASURE_N} việc."),
        kpi: format!("Đạt ngay lần đầu của {MEASURE_N} việc sau khi đổi, so với lúc duyệt."),
        file: "vo.toml".into(),
        role: role.clone(),
        find: format!("model = \"{from}\""),
        replace: format!("model = \"{to}\""),
        ..Default::default()
    };
    fs::create_dir_all(root.join(PROPOSALS_DIR)).context("không tạo được thư mục proposals/")?;
    let rel = format!("{PROPOSALS_DIR}/{id}.md");
    let log = [format!("- {} [system] Gợi ý đổi model (G15, 0 token)", now.format("%Y-%m-%d %H:%M"))];
    write_atomic(&root.join(&rel), render_doc(&p, &log).as_bytes()).with_context(|| format!("không ghi được {rel}"))?;
    Ok(Chores { files: vec![rel], notes: vec![format!("{id}: gợi ý {role} {from} → {to}")] })
}

/// Giá trị trong ngoặc kép của dòng `model = "…"` (`find` / `replace` của `doi_model`).
pub fn model_value(line: &str) -> Option<String> {
    let (k, v) = line.split_once('=')?;
    if k.trim() != "model" {
        return None;
    }
    let v = v.trim().strip_prefix('"')?;
    Some(v[..v.find('"')?].to_string())
}

/// Đổi `model = "<from>"` thành `"<to>"` **chỉ trong bảng** `[agents.<role>]` của `vo.toml`, giữ chú thích cuối dòng.
pub fn set_model(toml: &str, role: &str, from: &str, to: &str) -> Result<String> {
    let head = format!("[agents.{role}]");
    let mut inside = false;
    let mut done = false;
    let mut out: Vec<String> = vec![];
    for l in toml.split('\n') {
        let t = l.trim_start();
        if t.starts_with('[') {
            inside = t.split('#').next().is_some_and(|h| h.trim() == head);
        }
        if inside && !done && model_value(t).is_some() {
            let cur = model_value(t).unwrap_or_default();
            if cur != from {
                anyhow::bail!("`{head}` đang dùng model `{cur}`, không phải `{from}`: đề xuất đã cũ");
            }
            let at = l.find('"').context("dòng model không có ngoặc kép")?;
            let end = at + 1 + l[at + 1..].find('"').context("dòng model thiếu ngoặc kép đóng")?;
            out.push(format!("{}\"{to}\"{}", &l[..at], &l[end + 1..]));
            done = true;
            continue;
        }
        out.push(l.to_string());
    }
    if !done {
        anyhow::bail!("không thấy dòng `model = \"…\"` trong `{head}` của vo.toml");
    }
    Ok(out.join("\n"))
}

/// Áp hoặc gỡ bản sửa của đề xuất `sua_prompt` / `doi_model` vào văn bản file. `undo` = đổi ngược (Thay bằng → Tìm).
pub fn apply_edit(p: &Proposal, text: &str, undo: bool) -> Result<String> {
    let (from, to) = if undo { (&p.replace, &p.find) } else { (&p.find, &p.replace) };
    if p.kind == ProposalKind::DoiModel {
        let (a, b) = (model_value(from).context("Tìm không có dạng model = \"…\"")?, model_value(to).context("Thay bằng không có dạng model = \"…\"")?);
        return set_model(text, &p.role, &a, &b);
    }
    let (t, f) = (normalize(text), normalize(from));
    match occurrences(&t, &f) {
        1 => Ok(t.replacen(f.as_str(), &normalize(to), 1)),
        0 => anyhow::bail!("đoạn {} không còn trong `{}` (file đã bị sửa sau đó)", if undo { "Thay bằng" } else { "Tìm" }, p.file),
        n => anyhow::bail!("đoạn {} xuất hiện {n} lần trong `{}`, cần đúng 1", if undo { "Thay bằng" } else { "Tìm" }, p.file),
    }
}

/// Việc định kỳ của B2.5 (gọi từ `vo serve`): tạo giao ban đến hạn, lấy đề xuất, chốt đo, gợi ý đổi model.
pub fn chores(root: &Path, now: NaiveDateTime) -> Result<Chores> {
    let mut c = meeting(root, now)?;
    for f in [harvest, measure, model_hint] {
        let h = f(root, now)?;
        c.files.extend(h.files);
        c.notes.extend(h.notes);
    }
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
    fn ideas_with_fenced_blocks() {
        // khối Tìm chứa dòng `### ` và `- Lý do:` (không được hiểu là đề xuất / trường mới), khối Thay bằng có ``` bên trong
        let text = "### Sửa coder\n- Loại: sửa prompt\n- File: `agents\\roles\\coder.md`\n- Lý do: T-0001, T-0002\n- Kết quả mong muốn: ít trả lại\n\n#### Tìm\n```text\n### Cách làm\n- Lý do: giả\n```\n\n#### Thay bằng:\n````md\n### Cách làm\n```sh\ncargo test\n```\n````\n- KPI: đạt ngay\n";
        let v = parse_ideas(text);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].kind, ProposalKind::SuaPrompt);
        assert_eq!(v[0].file, "agents/roles/coder.md");
        assert_eq!(v[0].reason, "T-0001, T-0002");
        assert_eq!(v[0].find, "### Cách làm\n- Lý do: giả");
        assert_eq!(v[0].replace, "### Cách làm\n```sh\ncargo test\n```");
        assert_eq!(v[0].kpi, "đạt ngay", "đọc tiếp trường sau khối");
        assert!(v[0].missing().is_empty(), "sửa prompt không bắt buộc Token");
        let fenced_back = fenced(&v[0].replace);
        assert!(fenced_back.starts_with("````text\n"), "{fenced_back}");
        assert_eq!(unfence(&fenced_back), v[0].replace);
        // thiếu khối
        let v = parse_ideas("### X\n- Loại: sửa prompt\n- File: agents/roles/a.md\n- Lý do: a\n- Kết quả mong muốn: b\n");
        assert_eq!(v[0].missing(), vec!["Tìm", "Thay bằng"]);
    }

    #[test]
    fn prompt_files_and_citations() {
        assert!(prompt_file_ok("agents/roles/coder.md") && prompt_file_ok("agents/depts/facebook.md"));
        for f in ["agents/roles/reviewer.md", "agents/de-xuat.md", "agents/kiem-tra.toml", "vo.toml", "CLAUDE.md", "agents/roles/../x.md", "agents/roles/a/b.md", "agents/roles/a.txt"] {
            assert!(!prompt_file_ok(f), "{f}");
        }
        assert_eq!(cited_tasks("T-0001, T-0002 và T-0001; T-00012 không"), vec!["T-0001", "T-0002"]);
        assert_eq!(occurrences("a\r\nb\na\nb", "a\nb"), 2);
    }

    #[test]
    fn model_edit_stays_in_table() {
        let t = "[agents.pm]\nmodel = \"sonnet\"\n\n[agents.coder]   # người viết code\nenabled = true\nmodel   = \"sonnet\"   # đủ\n\n[agents.x]\nmodel = \"sonnet\"\n";
        let out = set_model(t, "coder", "sonnet", "haiku").unwrap();
        assert_eq!(out, t.replace("model   = \"sonnet\"   # đủ", "model   = \"haiku\"   # đủ"));
        assert!(set_model(t, "coder", "opus", "sonnet").unwrap_err().to_string().contains("đang dùng model `sonnet`"));
        assert!(set_model(t, "khong", "sonnet", "haiku").is_err());
        assert_eq!(model_value("model = \"opus\" # x"), Some("opus".into()));
        assert_eq!(model_value("models = \"opus\""), None);
        assert_eq!((cheaper("opus"), cheaper("sonnet"), cheaper("haiku"), cheaper("claude-opus-4")), (Some("sonnet"), Some("haiku"), None, None));
    }

    #[test]
    fn render_parses_back() {
        let p = Proposal {
            id: "DX-0001".into(),
            title: "Sửa: coder".into(),
            kind: ProposalKind::SuaPrompt,
            from: "analyst".into(),
            source: "T-0001".into(),
            created: "2026-12-22".into(),
            file: "agents/roles/coder.md".into(),
            find: "## Log\n- a".into(),
            replace: "## Log\n- b".into(),
            reason: "r".into(),
            ..Default::default()
        };
        let s = render_doc(&p, &["- 2026-12-22 10:00 [system] Lấy từ T-0001 (analyst)".into()]);
        assert!(s.contains("measure: \"\"") && s.contains("file: agents/roles/coder.md"), "{s}");
        let s = append_log(&s, "- 2026-12-22 11:00 [ceo] Duyệt");
        let log_at = s.find("[ceo] Duyệt").unwrap();
        assert!(log_at < s.find("## Tìm").unwrap(), "Log ghi vào mục Log thật, không vào khối Tìm: {s}");
        let d = crate::frontmatter::parse(&s).unwrap();
        let sec = |h: &str| {
            let lines: Vec<&str> = s.lines().collect();
            let i = lines.iter().position(|l| *l == h).unwrap();
            unfence(&lines[i + 1..].join("\n"))
        };
        assert_eq!(d.fields.get("kind").and_then(|v| v.as_str()), Some("sua_prompt"));
        assert_eq!(sec("## Tìm"), "## Log\n- a");
        assert_eq!(sec("## Thay bằng"), "## Log\n- b");
    }

    #[test]
    fn title_norm() {
        assert_eq!(norm("Viết  loạt 3 bài \"lỗi\"!"), norm("viết loạt 3 bài lỗi"));
    }
}
