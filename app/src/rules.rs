//! Kiểm tra quan hệ giữa các file: ID, tham chiếu, vòng phụ thuộc, trạng thái.
//! Lỗi từng trường riêng lẻ đã được báo lúc đọc (store.rs).

use crate::model::*;
use crate::store::{Office, dept_file, role_file};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Từ ngày này (bật G9.1), task tạo mới mà tới `review`/`done` chưa viết mục `## Bàn giao` thì bị cảnh báo.
/// Task tạo trước đó không bị cảnh báo.
pub const HANDOFF_SINCE: &str = "2026-12-22";

/// Toàn bộ vấn đề của công ty: lỗi lúc đọc + lỗi quan hệ. Đã sắp theo file, dòng.
pub fn validate(o: &Office) -> Vec<Issue> {
    let mut v = o.issues.clone();
    check_ids(o, &mut v);
    check_refs(o, &mut v);
    check_cycles(o, &mut v);
    check_states(o, &mut v);
    check_room(o, &mut v);
    check_proposals(o, &mut v);
    check_rules_file(o, &mut v);
    v.sort();
    v.dedup();
    v
}

fn file_stem(path: &str) -> String {
    crate::store::stem(Path::new(path))
}

fn check_ids(o: &Office, v: &mut Vec<Issue>) {
    // ID khớp tên file
    for r in &o.requests {
        if !r.id.is_empty() && r.id != file_stem(&r.path) {
            v.push(Issue::error(&r.path, r.lines.of("id"), format!("`id: {}` không khớp tên file", r.id)));
        }
        if !r.id.is_empty() && !is_id(&r.id, "REQ-", 4) {
            v.push(Issue::error(&r.path, r.lines.of("id"), format!("`{}` sai dạng, cần `REQ-0001`", r.id)));
        }
    }
    for p in &o.projects {
        let folder = p.dir.rsplit('/').next().unwrap_or("");
        if !p.id.is_empty() && !(folder == p.id || folder.starts_with(&format!("{}-", p.id))) {
            v.push(Issue::error(&p.path, p.lines.of("id"), format!("`id: {}` không khớp thư mục `{folder}`", p.id)));
        }
        if !p.id.is_empty() && !is_id(&p.id, "P-", 3) {
            v.push(Issue::error(&p.path, p.lines.of("id"), format!("`{}` sai dạng, cần `P-001`", p.id)));
        }
    }
    for t in &o.tasks {
        if !t.id.is_empty() && t.id != file_stem(&t.path) {
            v.push(Issue::error(&t.path, t.lines.of("id"), format!("`id: {}` không khớp tên file", t.id)));
        }
        if !t.id.is_empty() && !is_id(&t.id, "T-", 4) {
            v.push(Issue::error(&t.path, t.lines.of("id"), format!("`{}` sai dạng, cần `T-0001`", t.id)));
        }
    }

    // ID trùng
    dup(o.requests.iter().map(|r| (&r.id, &r.path, r.lines.of("id"))), v);
    dup(o.projects.iter().map(|p| (&p.id, &p.path, p.lines.of("id"))), v);
    dup(o.tasks.iter().map(|t| (&t.id, &t.path, t.lines.of("id"))), v);
}

/// `PREFIX` + ít nhất `digits` chữ số.
fn is_id(id: &str, prefix: &str, digits: usize) -> bool {
    id.strip_prefix(prefix)
        .is_some_and(|n| n.len() >= digits && n.chars().all(|c| c.is_ascii_digit()))
}

fn dup<'a>(items: impl Iterator<Item = (&'a String, &'a String, usize)>, v: &mut Vec<Issue>) {
    let mut seen: HashMap<&str, &str> = HashMap::new();
    for (id, path, line) in items {
        if id.is_empty() {
            continue;
        }
        if let Some(first) = seen.get(id.as_str()) {
            v.push(Issue::error(path, line, format!("ID `{id}` trùng với {first}")));
        } else {
            seen.insert(id, path);
        }
    }
}

fn check_refs(o: &Office, v: &mut Vec<Issue>) {
    let reqs: HashSet<&str> = o.requests.iter().map(|r| r.id.as_str()).collect();
    let projects: HashMap<&str, &Project> = o.projects.iter().map(|p| (p.id.as_str(), p)).collect();
    let tasks: HashSet<&str> = o.tasks.iter().map(|t| t.id.as_str()).collect();

    // Vai trò, phòng ban hợp lệ: theo vo.toml, nếu đọc được; không thì theo agents/roles/*.md, agents/depts/*.md
    let (agents, depts): (Vec<String>, Vec<String>) = match &o.config {
        Some(c) => (c.agents.keys().cloned().collect(), c.depts.keys().cloned().collect()),
        None => (o.agent_files.clone(), o.dept_files.clone()),
    };
    if let Some(c) = &o.config {
        for name in c.agents.keys() {
            if !o.agent_files.contains(name) {
                v.push(Issue::warning("vo.toml", 1, format!("vai trò `{name}` không có file `{}`", role_file(name))));
            }
        }
        for name in c.depts.keys() {
            if !o.dept_files.contains(name) {
                v.push(Issue::warning("vo.toml", 1, format!("phòng ban `{name}` không có file `{}`", dept_file(name))));
            }
        }
    }

    for r in &o.requests {
        if !r.project.is_empty() && !projects.contains_key(r.project.as_str()) {
            v.push(Issue::error(&r.path, r.lines.of("project"), format!("dự án `{}` không tồn tại", r.project)));
        }
    }
    // G14: 1 yêu cầu chỉ thuộc 1 dự án; REQ ghi `project: P` thì P phải liệt kê REQ đó
    let mut owner_of: HashMap<&str, &str> = HashMap::new();
    for p in &o.projects {
        for r in &p.requests {
            if !reqs.contains(r.as_str()) {
                v.push(Issue::error(&p.path, p.requests_line(), format!("yêu cầu `{r}` không tồn tại")));
            } else if let Some(first) = owner_of.get(r.as_str()).filter(|x| **x != p.id) {
                v.push(Issue::error(&p.path, p.requests_line(), format!("yêu cầu `{r}` đã thuộc dự án {first}: 1 yêu cầu chỉ thuộc 1 dự án")));
            } else {
                owner_of.insert(r, &p.id);
            }
        }
    }
    for r in &o.requests {
        if let Some(p) = projects.get(r.project.as_str())
            && !p.requests.contains(&r.id)
        {
            v.push(Issue::error(&r.path, r.lines.of("project"), format!("`project: {}` nhưng `requests` của {} chưa có {}: thêm {} vào `requests` của dự án", p.id, p.id, r.id, r.id)));
        }
    }
    for t in &o.tasks {
        let folder_project = o
            .projects
            .iter()
            .find(|p| t.path.starts_with(&format!("{}/", p.dir)))
            .map(|p| p.id.as_str());
        if !t.project.is_empty() {
            if !projects.contains_key(t.project.as_str()) {
                v.push(Issue::error(&t.path, t.lines.of("project"), format!("dự án `{}` không tồn tại", t.project)));
            } else if folder_project.is_some_and(|fp| fp != t.project) {
                v.push(Issue::error(
                    &t.path,
                    t.lines.of("project"),
                    format!("`project: {}` nhưng file nằm trong thư mục của {}", t.project, folder_project.unwrap()),
                ));
            }
        }
        // G14: đợt của task
        if !t.request.is_empty() {
            if !reqs.contains(t.request.as_str()) {
                v.push(Issue::error(&t.path, t.lines.of("request"), format!("yêu cầu `{}` không tồn tại", t.request)));
            } else if let Some(p) = projects.get(t.project.as_str())
                && !p.requests.contains(&t.request)
            {
                v.push(Issue::error(&t.path, t.lines.of("request"), format!("`request: {}` không có trong `requests` của dự án {}", t.request, p.id)));
            }
        }
        if !t.owner.is_empty() && !agents.contains(&t.owner) {
            v.push(Issue::error(
                &t.path,
                t.lines.of("owner"),
                format!("`owner: {}` không phải vai trò. Chọn: {}", t.owner, agents.join(", ")),
            ));
        }
        if !t.dept.is_empty() && !depts.contains(&t.dept) {
            v.push(Issue::error(
                &t.path,
                t.lines.of("dept"),
                format!("`dept: {}` không phải phòng ban. Chọn: {}", t.dept, depts.join(", ")),
            ));
        }
        // B6: repo code thật phải khai báo trong vo.toml (`[repos.<tên>]`)
        if let Some(c) = &o.config
            && !t.repo.is_empty()
            && !c.repos.contains_key(&t.repo)
        {
            let names: Vec<&str> = c.repos.keys().map(String::as_str).collect();
            v.push(Issue::error(
                &t.path,
                t.lines.of("repo"),
                format!("`repo: {}` không có trong vo.toml. {}", t.repo, if names.is_empty() { "Chưa khai báo repo nào (`[repos.<tên>]`)".to_string() } else { format!("Chọn: {}", names.join(", ")) }),
            ));
        }
        for d in &t.depends_on {
            if d == &t.id {
                v.push(Issue::error(&t.path, t.lines.of("depends_on"), "task phụ thuộc vào chính nó"));
            } else if !tasks.contains(d.as_str()) {
                v.push(Issue::error(&t.path, t.lines.of("depends_on"), format!("`depends_on` trỏ tới `{d}` không tồn tại")));
            }
        }
    }
}

/// Tìm vòng phụ thuộc (T-1 → T-2 → T-1). Báo 1 lần cho mỗi vòng, tại task đầu vòng.
fn check_cycles(o: &Office, v: &mut Vec<Issue>) {
    let by_id: HashMap<&str, &Task> = o.tasks.iter().map(|t| (t.id.as_str(), t)).collect();
    // 0 = chưa thăm, 1 = đang trên đường đi, 2 = xong
    let mut state: HashMap<&str, u8> = HashMap::new();

    fn visit<'a>(
        id: &'a str,
        by_id: &HashMap<&'a str, &'a Task>,
        state: &mut HashMap<&'a str, u8>,
        stack: &mut Vec<&'a str>,
        v: &mut Vec<Issue>,
    ) {
        state.insert(id, 1);
        stack.push(id);
        if let Some(t) = by_id.get(id) {
            for d in &t.depends_on {
                let d = d.as_str();
                if d == id || !by_id.contains_key(d) {
                    continue; // đã báo ở check_refs
                }
                match state.get(d).copied().unwrap_or(0) {
                    0 => visit(d, by_id, state, stack, v),
                    1 => {
                        let start = stack.iter().position(|s| *s == d).unwrap_or(0);
                        let mut cycle: Vec<&str> = stack[start..].to_vec();
                        cycle.push(d);
                        let head = by_id[d];
                        v.push(Issue::error(&head.path, head.lines.of("depends_on"), format!("vòng phụ thuộc: {}", cycle.join(" → "))));
                    }
                    _ => {}
                }
            }
        }
        stack.pop();
        state.insert(id, 2);
    }

    let mut ids: Vec<&str> = by_id.keys().copied().collect();
    ids.sort();
    for id in ids {
        if state.get(id).copied().unwrap_or(0) == 0 {
            visit(id, &by_id, &mut state, &mut vec![], v);
        }
    }
}

fn check_states(o: &Office, v: &mut Vec<Issue>) {
    let max_attempts = o.config.as_ref().map(|c| c.dispatcher.max_attempts).unwrap_or(2);
    for t in &o.tasks {
        if t.status == TaskStatus::Blocked && t.blocked_reason.is_empty() {
            v.push(Issue::error(&t.path, t.lines.of("blocked_reason"), "task `blocked` phải ghi `blocked_reason`"));
        }
        if t.attempts >= max_attempts && matches!(t.status, TaskStatus::Todo | TaskStatus::Doing) {
            v.push(Issue::warning(
                &t.path,
                t.lines.of("attempts"),
                format!("`attempts: {}` ≥ {max_attempts} nhưng vẫn `{}` (lẽ ra phải `blocked`)", t.attempts, t.status),
            ));
        }
        for s in ["Mô tả", "Acceptance Criteria", "Output", "Log"] {
            if !t.sections.iter().any(|x| x == s) {
                v.push(Issue::warning(&t.path, 1, format!("thiếu mục `## {s}`")));
            }
        }
        if matches!(t.status, TaskStatus::Review | TaskStatus::Done) && t.created.as_str() >= HANDOFF_SINCE && t.handoff.is_empty() {
            v.push(Issue::warning(&t.path, 1, format!("task `{}` nhưng mục `## Bàn giao` chưa có hoặc để trống (G9.1)", t.status)));
        }
        if t.status == TaskStatus::Done && t.criteria_done < t.criteria_total {
            v.push(Issue::warning(
                &t.path,
                1,
                format!("task `done` nhưng mới đạt {}/{} tiêu chí", t.criteria_done, t.criteria_total),
            ));
        }
    }
    for p in &o.projects {
        if p.ongoing && matches!(p.status, ProjectStatus::Done | ProjectStatus::Proposed) {
            v.push(Issue::warning(&p.path, p.lines.of("status"), format!("dự án thường trực (`ongoing: true`) nên luôn `active`, đang là `{}`", p.status.as_str())));
        }
        if p.status == ProjectStatus::Done {
            let open: Vec<&str> = o
                .tasks
                .iter()
                .filter(|t| t.project == p.id && !matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled))
                .map(|t| t.id.as_str())
                .collect();
            if !open.is_empty() {
                v.push(Issue::warning(&p.path, p.lines.of("status"), format!("dự án `done` nhưng còn task chưa xong: {}", open.join(", "))));
            }
        }
    }
}

/// Nhật ký phòng dự án (G9.2): mã tin trùng, chủ đề không có tin mở đầu, dự án / task / người nhận / loại tin không hợp lệ.
/// Tin hỏng JSON đã được báo lúc đọc ([`crate::room::load`]).
fn check_room(o: &Office, v: &mut Vec<Issue>) {
    use crate::room::{KINDS, TARGETS};
    let mut seen: HashMap<&str, (&str, usize)> = HashMap::new();
    // Tin có `title` mở chủ đề (không dựa vào thứ tự: tin cùng giây ở file khác có thể đứng trước)
    let opened: HashMap<&str, &str> = o.messages.iter().filter(|m| !m.title.is_empty()).map(|m| (m.thread.as_str(), m.project.as_str())).collect();
    for m in &o.messages {
        let err = |v: &mut Vec<Issue>, msg: String| v.push(Issue::error(&m.path, m.line, format!("tin {}: {msg}", m.id)));
        if let Some((p, l)) = seen.insert(&m.id, (&m.path, m.line)) {
            err(v, format!("mã tin trùng với {p}:{l}"));
        }
        if !KINDS.contains(&m.kind.as_str()) {
            err(v, format!("`kind: {}` không hợp lệ. Chọn: {}", m.kind, KINDS.join(", ")));
        }
        match opened.get(m.thread.as_str()) {
            None => err(v, format!("chủ đề {} chưa có tin mở đầu (tin mở chủ đề phải có `title`)", m.thread)),
            Some(p) if *p != m.project => err(v, format!("chủ đề {} thuộc dự án {p}, tin này lại ghi dự án {}", m.thread, m.project)),
            Some(_) => {}
        }
        if !o.projects.iter().any(|p| p.id == m.project) {
            err(v, format!("không có dự án {}", m.project));
        }
        for t in [&m.task, &m.as_task].into_iter().filter(|t| !t.is_empty()) {
            if !o.tasks.iter().any(|x| &x.id == t) {
                err(v, format!("không có task {t}"));
            }
        }
        // Task phát sinh bị hoàn tác (lượt PM vi phạm) thì tin vẫn còn: chỉ cảnh báo
        for t in m.new_tasks.iter().filter(|t| !o.tasks.iter().any(|x| &x.id == *t)) {
            v.push(Issue::warning(&m.path, m.line, format!("tin {}: task phát sinh {t} không còn (đã bị hoàn tác?)", m.id)));
        }
        for t in &m.to {
            if !(TARGETS.contains(&t.as_str()) || is_id(t, "T-", 4)) {
                err(v, format!("người nhận `{t}` không hợp lệ (pm, ceo, all hoặc T-xxxx)"));
            }
        }
    }
    // G9.3: `waiting` chỉ có nghĩa khi task còn câu hỏi chưa ai trả lời
    let all = crate::room::threads(o);
    for t in o.tasks.iter().filter(|t| t.status == TaskStatus::Waiting) {
        if crate::room::blocking(&all, &t.id).is_empty() {
            v.push(Issue::warning(&t.path, 1, "task `waiting` nhưng không còn câu hỏi nào đang chờ trả lời trong phòng dự án. CEO bấm Bỏ qua hoặc chuyển `todo`".to_string()));
        }
    }
}

/// Hộp đề xuất (B2.5): mã khớp tên file, không trùng; `source` là task có thật; `approved` phải có REQ có thật;
/// vai trò, phòng ban hợp lệ.
fn check_proposals(o: &Office, v: &mut Vec<Issue>) {
    for p in &o.proposals {
        if !p.id.is_empty() && p.id != file_stem(&p.path) {
            v.push(Issue::error(&p.path, p.lines.of("id"), format!("`id: {}` không khớp tên file", p.id)));
        }
        if !p.id.is_empty() && !is_id(&p.id, "DX-", 4) {
            v.push(Issue::error(&p.path, p.lines.of("id"), format!("`{}` sai dạng, cần `DX-0001`", p.id)));
        }
        if !p.source.is_empty() && !o.tasks.iter().any(|t| t.id == p.source) {
            v.push(Issue::error(&p.path, p.lines.of("source"), format!("`source: {}`: task không tồn tại", p.source)));
        }
        if p.status == ProposalStatus::Approved && p.request.is_empty() && matches!(p.kind, ProposalKind::NoiBo | ProposalKind::CanDuyet) {
            v.push(Issue::error(&p.path, p.lines.of("request"), "đề xuất `approved` phải ghi `request` (REQ tạo ra khi duyệt)"));
        }
        if crate::proposal::edits_file(p.kind) {
            use crate::proposal::{MEASURED, MEASURING, UNDONE, WORSE};
            if !["", MEASURING, MEASURED, WORSE, UNDONE].contains(&p.measure.as_str()) {
                v.push(Issue::warning(&p.path, p.lines.of("measure"), format!("`measure: {}` lạ. Chọn: {MEASURING}, {MEASURED}, {WORSE}, {UNDONE}", p.measure)));
            }
            if p.file.is_empty() || p.find.trim().is_empty() || p.replace.trim().is_empty() {
                v.push(Issue::error(&p.path, p.lines.of("file"), format!("đề xuất `{}` cần `file`, mục `## Tìm` và `## Thay bằng`", p.kind)));
            }
        }
        if !p.request.is_empty() && !o.requests.iter().any(|r| r.id == p.request) {
            v.push(Issue::error(&p.path, p.lines.of("request"), format!("yêu cầu `{}` không tồn tại", p.request)));
        }
        if let Some(c) = &o.config {
            if !p.from.is_empty() && p.from != "system" && !c.agents.contains_key(&p.from) {
                v.push(Issue::warning(&p.path, p.lines.of("from"), format!("`from: {}` không phải vai trò", p.from)));
            }
            if !p.dept.is_empty() && !c.depts.contains_key(&p.dept) {
                v.push(Issue::warning(&p.path, p.lines.of("dept"), format!("`dept: {}` không phải phòng ban", p.dept)));
            }
        }
    }
    dup(o.proposals.iter().map(|p| (&p.id, &p.path, p.lines.of("id"))), v);
}

/// G15 bước B: `agents/kiem-tra.toml` (luật máy). Luật lỗi là lỗi (server bỏ qua luật đó). Vai trò / phòng lạ là cảnh báo.
fn check_rules_file(o: &Office, v: &mut Vec<Issue>) {
    let f = crate::checks::FILE;
    let loaded = crate::checks::load(&o.root);
    for p in &loaded.problems {
        v.push(Issue::error(f, 1, p.clone()));
    }
    let Some(c) = &o.config else { return };
    for r in &loaded.rules {
        for a in r.vai_tro.iter().filter(|a| !c.agents.contains_key(*a)) {
            v.push(Issue::warning(f, 1, format!("{}: `vai_tro` có `{a}`, không phải vai trò trong vo.toml", r.ma)));
        }
        for d in r.phong.iter().filter(|d| !c.depts.contains_key(*d)) {
            v.push(Issue::warning(f, 1, format!("{}: `phong` có `{d}`, không phải phòng ban trong vo.toml", r.ma)));
        }
    }
}
