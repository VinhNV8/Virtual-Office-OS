//! Trang Cài đặt (G16, spec `G16-cau-hinh-tren-giao-dien.md` mục 3–4c): tab Chung, Mô-đun (form cho các khoá trong
//! [`crate::settings::FIELDS`]), Vai trò, Phòng ban (cấu hình + file prompt, thêm, xoá), Repo (`[repos.*]`, nút Kiểm tra),
//! Luật & tài liệu (`agents/kiem-tra.toml`, `company/*.md`, `knowledge/*.md`) và Lịch sử (git log của `vo.toml`, xem khác
//! biệt, khôi phục). Ghi qua [`crate::ops::Ceo::save_files`] trong `AppState::apply`, nên sửa lúc agent đang chạy vẫn an toàn.

use super::pages::{self, Nav};
use super::{AppState, F, Page, forbidden, html, val};
use crate::frontmatter::normalize;
use crate::settings::{self as st, Group, Item, Kind, Tab};
use crate::store::Office;
use anyhow::Result;
use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect};
use std::collections::HashMap;

pub struct FieldView {
    pub name: String,
    pub label: &'static str,
    pub help: &'static str,
    /// `bool`, `int`, `choice`, `time`, `color`, `text`
    pub kind: &'static str,
    pub value: String,
    pub checked: bool,
    pub options: Vec<String>,
    /// Ô `choice` có lựa chọn trống (tuỳ chọn)
    pub optional: bool,
    pub min: String,
    pub max: String,
    pub error: String,
    pub restart: bool,
}

pub struct SectionView {
    pub title: &'static str,
    pub name: &'static str,
    pub fields: Vec<FieldView>,
}

pub struct HistView {
    pub hash: String,
    pub date: String,
    pub author: String,
    pub subject: String,
    pub open: bool,
}

pub struct DiffLine {
    pub class: &'static str,
    pub text: String,
}

/// 1 dòng trong danh sách vai trò / phòng ban.
pub struct EntryRow {
    pub name: String,
    pub label: String,
    pub color: &'static str,
    pub enabled: bool,
    pub on: bool,
}

/// 1 dòng kết quả nút Kiểm tra repo: (class của nhãn, nhãn, nội dung, cách sửa).
pub struct CheckLine {
    pub class: &'static str,
    pub label: &'static str,
    pub text: String,
    pub fix: String,
}

/// Form của 1 vai trò / phòng ban / repo.
pub struct EntryView {
    pub name: String,
    pub label: String,
    /// Tên bảng trong vo.toml, vd `agents.pm`
    pub table: String,
    pub fields: Vec<FieldView>,
    /// Trống = mục không có file prompt (repo)
    pub prompt_path: String,
    pub prompt: String,
    pub prompt_base: String,
    pub warnings: Vec<String>,
    pub blockers: Vec<String>,
    /// Thử đường dẫn (chỉ vai trò): đường dẫn đã nhập, và (glob, kết quả)
    pub thu: String,
    pub thu_result: Vec<(String, String)>,
    /// Kết quả nút Kiểm tra (chỉ repo, khi CEO bấm)
    pub checks: Vec<CheckLine>,
}

/// 1 file trong danh sách tab Luật & tài liệu.
pub struct DocRow {
    pub rel: String,
    pub on: bool,
}

/// Trình sửa 1 file ở tab Luật & tài liệu.
pub struct DocView {
    pub rel: String,
    pub text: String,
    pub base: String,
    pub warnings: Vec<String>,
    pub history: Vec<HistView>,
}

#[derive(Template)]
#[template(path = "settings.html")]
struct SettingsPage {
    nav: Nav,
    tab: &'static str,
    sections: Vec<SectionView>,
    base: String,
    /// Lỗi chung (không gắn ô nào): xung đột, vo.toml lỗi…
    errors: Vec<String>,
    note: String,
    git: bool,
    history: Vec<HistView>,
    diff: Vec<DiffLine>,
    config_ok: bool,
    /// Tab Vai trò / Phòng ban
    noun: &'static str,
    entries: Vec<EntryRow>,
    cur: Option<EntryView>,
    /// Lựa chọn "sao chép từ" khi thêm: (tên, tên hiển thị)
    copy_opts: Vec<(String, String)>,
    new_name: String,
    new_label: String,
    /// Tab Repo: `path` của repo mới
    new_path: String,
    /// Tab Luật & tài liệu
    docs: Vec<DocRow>,
    doc: Option<DocView>,
    doc_dirs: Vec<&'static str>,
    new_dir: String,
}

fn read_rel(s: &AppState, rel: &str) -> String {
    std::fs::read_to_string(s.0.root.join(rel)).map(|t| normalize(&t)).unwrap_or_default()
}

fn read_text(s: &AppState) -> String {
    read_rel(s, st::FILE)
}

fn kind_view(k: Kind) -> (&'static str, Vec<String>, String, String) {
    match k {
        Kind::Bool => ("bool", vec![], String::new(), String::new()),
        Kind::Int { min, max } => ("int", vec![], min.to_string(), max.to_string()),
        Kind::Choice(o) => ("choice", o.iter().map(|x| x.to_string()).collect(), String::new(), String::new()),
        Kind::Weekday => ("choice", ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map(String::from).to_vec(), String::new(), String::new()),
        Kind::Time { .. } => ("time", vec![], String::new(), String::new()),
        Kind::Color => ("color", vec![], String::new(), String::new()),
        _ => ("text", vec![], String::new(), String::new()),
    }
}

/// Giá trị hiện trên form: CEO vừa gửi (có lỗi) hoặc giá trị đang có hiệu lực.
fn shown(form: Option<&HashMap<String, String>>, name: &str, cur: String) -> (String, bool) {
    match form {
        Some(m) => (m.get(name).cloned().unwrap_or_default(), m.get(name).is_some_and(|v| matches!(v.as_str(), "true" | "on" | "1"))),
        None => {
            let c = cur == "true";
            (cur, c)
        }
    }
}

fn err_of(errs: &[(String, String)], name: &str) -> String {
    errs.iter().find(|(n, _)| n == name).map(|(_, e)| e.clone()).unwrap_or_default()
}

fn item_views<T>(items: &[Item<T>], cur: &T, form: Option<&HashMap<String, String>>, errs: &[(String, String)]) -> Vec<FieldView> {
    items
        .iter()
        .map(|it| {
            let (value, checked) = shown(form, it.key, (it.get)(cur));
            let (kind, options, min, max) = kind_view(it.kind);
            FieldView { name: it.key.into(), label: it.label, help: it.help, kind, value, checked, options, optional: it.optional, min, max, error: err_of(errs, it.key), restart: false }
        })
        .collect()
}

/// Cảnh báo thêm cho người sửa `rel`: đề xuất G15 đang đo kết quả sửa file này.
fn measuring_warnings(o: &Office, rel: &str, what: &str) -> Vec<String> {
    o.proposals
        .iter()
        .filter(|p| p.file == rel && p.measure == crate::proposal::MEASURING)
        .map(|p| format!("Đề xuất {} đang đo kết quả sửa {what} này (G15). Sửa tay lúc này làm số đo lẫn lộn.", p.id))
        .collect()
}

/// Cảnh báo, lý do không xoá được, kết quả thử đường dẫn của 1 mục. `kiem`: CEO bấm Kiểm tra (repo).
#[allow(clippy::too_many_arguments)]
fn entry_view(s: &AppState, cfg: &crate::config::Config, g: Group, name: &str, form: Option<&HashMap<String, String>>, errs: &[(String, String)], thu: &str, kiem: bool) -> EntryView {
    let o = Office::load(&s.0.root);
    let rel = g.prompt_file(name).unwrap_or_default();
    let cur_prompt = if rel.is_empty() { String::new() } else { read_rel(s, &rel) };
    let (fields, label) = match g {
        Group::Roles => (item_views(st::ROLE_ITEMS, &cfg.agents[name], form, errs), super::fmt::agent_label(name)),
        Group::Depts => (item_views(st::DEPT_ITEMS, &cfg.depts[name], form, errs), super::fmt::dept_label(name)),
        Group::Repos => (item_views(st::REPO_ITEMS, &cfg.repos[name], form, errs), name.to_string()),
    };
    let checks = match (g, kiem) {
        (Group::Repos, true) => crate::doctor::check_one_repo(&s.0.root, name, &cfg.repos[name])
            .into_iter()
            .map(|c| CheckLine {
                class: match c.status {
                    crate::doctor::Status::Ok => "st-done",
                    crate::doctor::Status::Warn => "st-review",
                    crate::doctor::Status::Err => "st-blocked",
                },
                label: c.status.label(),
                text: c.text,
                fix: c.fix,
            })
            .collect(),
        _ => vec![],
    };
    let mut warnings = vec![];
    if g == Group::Roles && name == "reviewer" {
        warnings.push("Đây là người chấm: sửa prompt hay model là đổi cách chấm của cả công ty.".to_string());
    }
    if g == Group::Roles && matches!(name, "pm" | "reviewer") {
        warnings.push(format!("Quy trình luôn dùng `{name}` (G16 mục 2.3). Tắt thì {} dừng lại.", if name == "pm" { "việc lập kế hoạch" } else { "việc chấm bài" }));
    }
    if !rel.is_empty() && !s.0.root.join(&rel).is_file() {
        warnings.push(format!("Chưa có file `{rel}`: lưu với nội dung bên dưới để tạo."));
    }
    if !rel.is_empty() {
        warnings.extend(measuring_warnings(&o, &rel, "prompt"));
    }
    let thu_result = match (g, thu.trim()) {
        (Group::Roles, p) if !p.is_empty() => cfg.agents[name]
            .write
            .iter()
            .map(|w| {
                let r = if w.contains('<') {
                    "chỉ biết lúc chạy (theo task được giao)".to_string()
                } else if crate::guard::glob_match(w, p) {
                    "khớp: được ghi".to_string()
                } else {
                    "không khớp".to_string()
                };
                (w.clone(), r)
            })
            .collect(),
        _ => vec![],
    };
    EntryView {
        name: name.into(),
        label,
        table: format!("{}.{name}", g.section()),
        fields,
        prompt_path: rel,
        prompt: form.map(|m| val(m, "prompt").replace("\r\n", "\n")).unwrap_or_else(|| cur_prompt.clone()),
        prompt_base: st::hash(&cur_prompt),
        warnings,
        blockers: st::delete_blockers(&o, g, name),
        thu: thu.into(),
        thu_result,
        checks,
    }
}

/// Trình sửa 1 file của tab Luật & tài liệu (`rel` đã nằm trong [`st::doc_files`]).
fn doc_view(s: &AppState, rel: &str, form: Option<&HashMap<String, String>>) -> DocView {
    let cur = read_rel(s, rel);
    let mut warnings = measuring_warnings(&Office::load(&s.0.root), rel, "file");
    if rel == crate::checks::FILE {
        warnings.push("Luật máy chạy trước Reviewer mỗi khi task chuyển sang review. Lưu xong là áp dụng cho lần chuyển sau.".into());
    }
    let history = crate::git::file_log(&s.0.root, rel, 5)
        .unwrap_or_default()
        .into_iter()
        .map(|c| HistView { open: false, hash: c.hash, date: c.date, author: c.author, subject: c.subject })
        .collect();
    DocView {
        rel: rel.into(),
        text: form.map(|m| val(m, "text").replace("\r\n", "\n")).unwrap_or_else(|| cur.clone()),
        base: st::hash(&cur),
        warnings,
        history,
    }
}

/// Dựng trang. `form`: giá trị CEO vừa gửi (hiện lại khi có lỗi); `errs`: (tên ô, lỗi), tên rỗng = lỗi chung.
/// `q`: tham số trên URL (`commit`, `name`, `thu`).
fn page(s: &AppState, tab: &str, form: Option<&HashMap<String, String>>, errs: &[(String, String)], q: &HashMap<String, String>) -> Result<askama::Result<String>> {
    let cfg = s.config();
    let text = read_text(s);
    let mut sections: Vec<SectionView> = vec![];
    if let (Some(t), Some(c)) = (Tab::parse(tab), &cfg) {
        for f in st::fields(t) {
            let name = f.name();
            let (value, checked) = shown(form, &name, (f.get)(c));
            let (kind, options, min, max) = kind_view(f.kind);
            let error = err_of(errs, &name);
            let fv = FieldView { name, label: f.label, help: f.help, kind, value, checked, options, optional: false, min, max, error, restart: f.restart };
            match sections.last_mut() {
                Some(sv) if sv.name == f.section => sv.fields.push(fv),
                _ => sections.push(SectionView { title: st::section_title(f.section), name: f.section, fields: vec![fv] }),
            }
        }
    }
    let (mut entries, mut cur, mut copy_opts, mut noun) = (vec![], None, vec![], "");
    if let (Some(g), Some(c)) = (Group::parse(tab), &cfg) {
        noun = g.noun();
        let names = g.names(c);
        let pick = q.get("name").filter(|n| g.has(c, n)).cloned().or_else(|| names.first().cloned());
        for n in &names {
            let (label, _, color) = super::fmt::agent(n);
            let (label, enabled) = match g {
                Group::Roles => (label, c.agents[n].enabled),
                Group::Depts => (super::fmt::dept_label(n), c.depts[n].enabled),
                Group::Repos => (n.clone(), true),
            };
            copy_opts.push((n.clone(), label.clone()));
            entries.push(EntryRow { name: n.clone(), label, color, enabled, on: pick.as_deref() == Some(n.as_str()) });
        }
        // Lỗi của form thêm mới không thuộc mục đang chọn: chỉ hiện form của mục đó khi lỗi là của nó
        let adding = form.is_some_and(|m| m.contains_key("new_name"));
        let thu = q.get("thu").map(String::as_str).unwrap_or("");
        cur = pick.map(|n| entry_view(s, c, g, &n, form.filter(|_| !adding), if adding { &[] } else { errs }, thu, q.contains_key("kiem")));
    }
    let (mut docs, mut doc) = (vec![], None);
    if tab == "tai-lieu" {
        let files = st::doc_files(&s.0.root);
        let adding = form.is_some_and(|m| m.contains_key("new_name"));
        let want = q.get("file").or_else(|| form.filter(|_| !adding).and_then(|m| m.get("file")));
        let pick = want.filter(|f| files.contains(f)).cloned().or_else(|| files.first().cloned());
        docs = files.iter().map(|f| DocRow { rel: f.clone(), on: pick.as_deref() == Some(f.as_str()) }).collect();
        doc = pick.map(|f| doc_view(s, &f, form.filter(|_| !adding)));
    }
    let git = crate::git::is_repo(&s.0.root);
    let (mut history, mut diff) = (vec![], vec![]);
    let commit = q.get("commit").map(String::as_str);
    if tab == "lich-su" && git {
        history = crate::git::file_log(&s.0.root, st::FILE, 30)
            .unwrap_or_default()
            .into_iter()
            .map(|c| HistView { open: commit == Some(c.hash.as_str()), hash: c.hash, date: c.date, author: c.author, subject: c.subject })
            .collect();
        if let Some(h) = commit.filter(|h| crate::git::is_hash(h))
            && let Ok(d) = crate::git::show_diff(&s.0.root, h, st::FILE)
        {
            diff = d
                .lines()
                .filter(|l| !(l.starts_with("diff --git") || l.starts_with("index ") || l.starts_with("--- ") || l.starts_with("+++ ")))
                .map(|l| DiffLine {
                    class: if l.starts_with("@@") { "hunk" } else if l.starts_with('+') { "add" } else if l.starts_with('-') { "del" } else { "" },
                    text: l.to_string(),
                })
                .collect();
        }
    }
    let mut errors: Vec<String> = errs.iter().filter(|(n, _)| n.is_empty()).map(|(_, e)| e.clone()).collect();
    if !errs.is_empty() && errors.is_empty() {
        errors.push(format!("{} ô chưa đúng, xem chữ đỏ bên dưới. Chưa lưu gì.", errs.len()));
    }
    Ok(SettingsPage {
        nav: pages::nav_for(s, "settings")?,
        tab: match tab {
            "mo-dun" => "mo-dun",
            "vai-tro" => "vai-tro",
            "phong-ban" => "phong-ban",
            "repo" => "repo",
            "tai-lieu" => "tai-lieu",
            "lich-su" => "lich-su",
            _ => "chung",
        },
        sections,
        base: st::hash(&text),
        errors,
        note: form.map(|m| val(m, "note").to_string()).unwrap_or_default(),
        git,
        history,
        diff,
        config_ok: cfg.is_some(),
        noun,
        entries,
        cur,
        copy_opts,
        new_name: form.map(|m| val(m, "new_name").to_string()).unwrap_or_default(),
        new_label: form.map(|m| val(m, "new_label").to_string()).unwrap_or_default(),
        new_path: form.map(|m| val(m, "new_path").to_string()).unwrap_or_default(),
        docs,
        doc,
        doc_dirs: st::DOC_DIRS.to_vec(),
        new_dir: form.map(|m| val(m, "new_dir").to_string()).unwrap_or_default(),
    }
    .render())
}

pub async fn get(State(s): State<AppState>, Query(q): Query<HashMap<String, String>>) -> Page {
    let tab = q.get("tab").map(String::as_str).unwrap_or("chung").to_string();
    html(page(&s, &tab, None, &[], &q)?)
}

fn saved_flash(n: usize, restart: &[&str]) -> String {
    let mut m = format!("Đã lưu {n} thay đổi. Lần chạy đang diễn ra vẫn dùng cài đặt cũ, lần sau dùng cài đặt mới.");
    if !restart.is_empty() {
        m.push_str(&format!(" Cần mở lại vo serve để áp dụng: {}.", restart.join(", ")));
    }
    m
}

const BROKEN: &str = "vo.toml đang lỗi nên chưa sửa trên web được. Khôi phục bản tốt ở tab Lịch sử, hoặc sửa tay.";

fn q1(k: &str, v: &str) -> HashMap<String, String> {
    HashMap::from([(k.to_string(), v.to_string())])
}

/// Lưu tab Chung / Mô-đun, hoặc thêm 1 vai trò / phòng ban (tab Vai trò / Phòng ban).
pub async fn post(State(s): State<AppState>, Path(tab): Path<String>, h: HeaderMap, axum::Form(f): F) -> Page {
    if !super::same_origin(&h) {
        return forbidden();
    }
    if let Some(g) = Group::parse(&tab) {
        return add(s, g, f).await;
    }
    if tab == "tai-lieu" {
        return if f.contains_key("new_name") { add_doc(s, f).await } else { save_doc(s, f).await };
    }
    let Some(t) = Tab::parse(&tab) else { return super::not_found(&format!("tab {tab}")) };
    let none = HashMap::new();
    let Some(cfg) = s.config() else {
        return html(page(&s, &tab, Some(&f), &[(String::new(), BROKEN.into())], &none)?);
    };
    let text = read_text(&s);
    let to = format!("/settings?tab={}", t.slug());
    match st::edit(&text, &cfg, t, &f) {
        Err(errs) => html(page(&s, &tab, Some(&f), &errs, &none)?),
        Ok(e) if e.diffs.is_empty() => {
            s.set_flash("Không có gì thay đổi.", false);
            Ok(Redirect::to(&to).into_response())
        }
        Ok(e) => {
            let (subject, body) = st::commit_text(&e.diffs, val(&f, "note"));
            let restart: Vec<&str> = e.diffs.iter().filter(|d| d.restart).map(|d| d.name.as_str()).collect();
            match s.apply("", |c| c.save_config(val(&f, "base"), &e.text, subject, body, saved_flash(e.diffs.len(), &restart))) {
                Ok(_) => Ok(Redirect::to(&to).into_response()),
                Err(err) => html(page(&s, &tab, Some(&f), &[(String::new(), format!("{err:#}"))], &none)?),
            }
        }
    }
}

/// Thêm vai trò / phòng ban: `new_name`, `new_label`, `copy` (trống = prompt mẫu), luôn tắt.
/// Thêm repo: `new_name`, `new_path`, `copy`.
async fn add(s: AppState, g: Group, f: HashMap<String, String>) -> Page {
    let tab = g.slug();
    let Some(cfg) = s.config() else {
        return html(page(&s, tab, Some(&f), &[(String::new(), BROKEN.into())], &HashMap::new())?);
    };
    let name = val(&f, "new_name").trim().to_string();
    let label = val(&f, "new_label").trim().to_string();
    let copy = Some(val(&f, "copy")).filter(|c| !c.is_empty());
    let rel = g.prompt_file(&name);
    let err = |e: String| -> Page { html(page(&s, tab, Some(&f), &[(String::new(), e)], &HashMap::new())?) };
    if let Err(e) = st::check_name(&cfg, g, &name, rel.as_ref().is_some_and(|r| s.0.root.join(r).exists())) {
        return err(e);
    }
    let text = read_text(&s);
    let init: Vec<(&str, &str)> = match g {
        Group::Repos => vec![("path", val(&f, "new_path"))],
        _ => vec![("label", label.as_str())],
    };
    let new_text = match st::add_entry(&text, g, &name, copy, &init) {
        Ok(t) => t,
        Err(e) => return err(e),
    };
    let prompt = match copy.and_then(|c| g.prompt_file(c)) {
        Some(c) => {
            let p = read_rel(&s, &c);
            if p.is_empty() { st::prompt_template(g, &name, &label) } else { p }
        }
        None => st::prompt_template(g, &name, &label),
    };
    let subject = match copy {
        Some(c) => format!("CEO thêm {} {name} (sao chép từ {c})", g.noun()),
        None => format!("CEO thêm {} {name}", g.noun()),
    };
    let flash = if g.has_enabled() {
        format!("Đã thêm {} `{name}`, đang tắt. Sửa prompt và cấu hình rồi bật.", g.noun())
    } else {
        format!("Đã thêm repo `{name}`. Bấm Kiểm tra để xem repo dùng được chưa.")
    };
    let base = st::hash(&text);
    let mut files: Vec<(&str, &str, Option<&str>)> = vec![(st::FILE, &base, Some(&new_text))];
    let empty = st::hash("");
    if let Some(r) = &rel {
        files.push((r, &empty, Some(&prompt)));
    }
    let r = s.apply("", |c| c.save_files(&files, subject, String::new(), flash));
    match r {
        Ok(_) => Ok(Redirect::to(&format!("/settings?tab={tab}&name={name}")).into_response()),
        Err(e) => err(format!("{e:#}")),
    }
}

/// Lưu 1 vai trò / phòng ban: cấu hình trong vo.toml + file prompt, 1 commit.
pub async fn post_entry(State(s): State<AppState>, Path((tab, name)): Path<(String, String)>, h: HeaderMap, axum::Form(f): F) -> Page {
    if !super::same_origin(&h) {
        return forbidden();
    }
    let Some(g) = Group::parse(&tab) else { return super::not_found(&format!("tab {tab}")) };
    let q = q1("name", &name);
    let Some(cfg) = s.config() else {
        return html(page(&s, &tab, Some(&f), &[(String::new(), BROKEN.into())], &q)?);
    };
    if !g.has(&cfg, &name) {
        return super::not_found(&format!("{} {name}", g.noun()));
    }
    let text = read_text(&s);
    let e = match st::edit_entry(&text, &cfg, g, &name, &f) {
        Ok(e) => e,
        Err(errs) => return html(page(&s, &tab, Some(&f), &errs, &q)?),
    };
    let rel = g.prompt_file(&name).unwrap_or_default();
    let cur_prompt = if rel.is_empty() { String::new() } else { read_rel(&s, &rel) };
    let mut prompt = val(&f, "prompt").replace("\r\n", "\n");
    if !prompt.is_empty() && !prompt.ends_with('\n') {
        prompt.push('\n');
    }
    let prompt_changed = !rel.is_empty() && f.contains_key("prompt") && prompt != cur_prompt;
    if prompt_changed && prompt.trim().is_empty() {
        return html(page(&s, &tab, Some(&f), &[("prompt".into(), "prompt không được để trống".into())], &q)?);
    }
    let n = e.diffs.len() + usize::from(prompt_changed);
    let to = format!("/settings?tab={tab}&name={name}");
    if n == 0 {
        s.set_flash("Không có gì thay đổi.", false);
        return Ok(Redirect::to(&to).into_response());
    }
    let (_, mut body) = st::commit_text(&e.diffs, "");
    let mut what: Vec<&str> = e.diffs.iter().map(|d| d.name.rsplit('.').next().unwrap_or("")).collect();
    if prompt_changed {
        what.push("prompt");
        body = format!("{}- {rel}: sửa nội dung", if body.is_empty() { String::new() } else { format!("{body}\n") });
    }
    let note = val(&f, "note").trim();
    if !note.is_empty() {
        body = format!("{body}\n\n{note}");
    }
    let subject = format!("CEO sửa {} {name}: {}", g.noun(), what.join(", "));
    let mut files: Vec<(&str, &str, Option<&str>)> = vec![];
    if !e.diffs.is_empty() {
        files.push((st::FILE, val(&f, "toml_base"), Some(&e.text)));
    }
    if prompt_changed {
        files.push((&rel, val(&f, "prompt_base"), Some(&prompt)));
    }
    match s.apply("", |c| c.save_files(&files, subject, body, saved_flash(n, &[]))) {
        Ok(_) => Ok(Redirect::to(&to).into_response()),
        Err(err) => html(page(&s, &tab, Some(&f), &[(String::new(), format!("{err:#}"))], &q)?),
    }
}

/// Xoá 1 vai trò / phòng ban (bảng trong vo.toml + file prompt), 1 commit. Chặn theo [`st::delete_blockers`].
pub async fn delete(State(s): State<AppState>, Path((tab, name)): Path<(String, String)>, h: HeaderMap, axum::Form(f): F) -> Page {
    if !super::same_origin(&h) {
        return forbidden();
    }
    let Some(g) = Group::parse(&tab) else { return super::not_found(&format!("tab {tab}")) };
    let rel = g.prompt_file(&name).unwrap_or_default();
    let r = s.apply("", |c| {
        let blockers = st::delete_blockers(&Office::load(&s.0.root), g, &name);
        if !blockers.is_empty() {
            anyhow::bail!("Chưa xoá được {} {name}: {}.", g.noun(), blockers.join("; "));
        }
        let text = read_text(&s);
        let new_text = st::remove_entry(&text, g, &name).map_err(anyhow::Error::msg)?;
        let prompt_base = if rel.is_empty() { String::new() } else { st::hash(&read_rel(&s, &rel)) };
        let mut files: Vec<(&str, &str, Option<&str>)> = vec![(st::FILE, val(&f, "base"), Some(&new_text))];
        if !rel.is_empty() && s.0.root.join(&rel).exists() {
            files.push((&rel, &prompt_base, None));
        }
        let flash = if rel.is_empty() {
            format!("Đã xoá {} `{name}`. Khôi phục được ở tab Lịch sử.", g.noun())
        } else {
            format!("Đã xoá {} `{name}`. Khôi phục được ở tab Lịch sử (vo.toml) hoặc bằng git (file prompt).", g.noun())
        };
        c.save_files(&files, format!("CEO xoá {} {name}", g.noun()), String::new(), flash)
    });
    match r {
        Ok(_) => Ok(Redirect::to(&format!("/settings?tab={tab}")).into_response()),
        Err(e) => {
            s.set_flash(&format!("{e:#}"), true);
            Ok(Redirect::to(&format!("/settings?tab={tab}&name={name}")).into_response())
        }
    }
}

/// Lưu 1 file của tab Luật & tài liệu: `file` (phải nằm trong [`st::doc_files`]), `base`, `text`, `note`. 1 commit.
async fn save_doc(s: AppState, f: HashMap<String, String>) -> Page {
    const TAB: &str = "tai-lieu";
    let rel = val(&f, "file").to_string();
    if !st::doc_files(&s.0.root).contains(&rel) {
        return super::not_found(&format!("file {rel} (chỉ sửa được luật máy, company/*.md, knowledge/*.md)"));
    }
    let q = q1("file", &rel);
    let err = |e: Vec<(String, String)>| -> Page { html(page(&s, TAB, Some(&f), &e, &q)?) };
    let Some(cfg) = s.config() else { return err(vec![(String::new(), BROKEN.into())]) };
    let mut text = val(&f, "text").replace("\r\n", "\n");
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    let to = format!("/settings?tab={TAB}&file={rel}");
    if text == read_rel(&s, &rel) {
        s.set_flash("Không có gì thay đổi.", false);
        return Ok(Redirect::to(&to).into_response());
    }
    let problems = st::check_doc(&rel, &text, &cfg);
    if !problems.is_empty() {
        return err(problems.into_iter().map(|p| (String::new(), p)).collect());
    }
    let note = val(&f, "note").trim().to_string();
    let flash = if rel == crate::checks::FILE { "Đã lưu luật máy. Lần chuyển task sang review sau dùng luật mới." } else { "Đã lưu. Lần chạy sau của nhân viên đọc bản mới." };
    match s.apply("", |c| c.save_files(&[(&rel, val(&f, "base"), Some(&text))], format!("CEO sửa {rel}"), note, flash.into())) {
        Ok(_) => Ok(Redirect::to(&to).into_response()),
        Err(e) => err(vec![(String::new(), format!("{e:#}"))]),
    }
}

/// Thêm 1 tài liệu `.md`: `new_dir` (company / knowledge), `new_name`. Nội dung ban đầu `# <tên>`.
async fn add_doc(s: AppState, f: HashMap<String, String>) -> Page {
    let rel = match st::new_doc(&s.0.root, val(&f, "new_dir"), val(&f, "new_name")) {
        Ok(r) => r,
        Err(e) => return html(page(&s, "tai-lieu", Some(&f), &[(String::new(), e)], &HashMap::new())?),
    };
    let title = rel.rsplit('/').next().unwrap_or(&rel).trim_end_matches(".md").to_string();
    let r = s.apply("", |c| c.save_files(&[(&rel, &st::hash(""), Some(&format!("# {title}\n")))], format!("CEO thêm {rel}"), String::new(), format!("Đã thêm `{rel}`. Viết nội dung rồi lưu.")));
    match r {
        Ok(_) => Ok(Redirect::to(&format!("/settings?tab=tai-lieu&file={rel}")).into_response()),
        Err(e) => html(page(&s, "tai-lieu", Some(&f), &[(String::new(), format!("{e:#}"))], &HashMap::new())?),
    }
}

/// Khôi phục `vo.toml` về bản ở commit `hash` (là 1 commit mới).
pub async fn restore(State(s): State<AppState>, h: HeaderMap, axum::Form(f): F) -> Page {
    if !super::same_origin(&h) {
        return forbidden();
    }
    let hash = val(&f, "hash").to_string();
    let r = crate::git::show_file(&s.0.root, &hash, st::FILE).and_then(|text| {
        let text = normalize(&text);
        if text == read_text(&s) {
            anyhow::bail!("vo.toml đang giống hệt bản {hash}, không có gì để khôi phục.");
        }
        s.apply("", |c| {
            c.save_config(
                val(&f, "base"),
                &text,
                format!("CEO khôi phục cài đặt về bản {hash}"),
                String::new(),
                format!("Đã khôi phục vo.toml về bản {hash}. Lần chạy sau dùng cài đặt này."),
            )
        })
    });
    if let Err(e) = r {
        s.set_flash(&format!("{e:#}"), true);
    }
    let to = if crate::git::is_hash(&hash) { format!("/settings?tab=lich-su&commit={hash}") } else { "/settings?tab=lich-su".into() };
    Ok(Redirect::to(&to).into_response())
}
