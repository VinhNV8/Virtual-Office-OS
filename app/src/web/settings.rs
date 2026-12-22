//! Trang Cài đặt (G16 Đợt 1, spec `G16-cau-hinh-tren-giao-dien.md` mục 3–4): tab Chung, Mô-đun (form cho các khoá trong
//! [`crate::settings::FIELDS`]) và Lịch sử (git log của `vo.toml`, xem khác biệt, khôi phục). Ghi qua
//! [`crate::ops::Ceo::save_config`] trong `AppState::apply`, nên sửa lúc agent đang chạy vẫn an toàn.

use super::pages::{self, Nav};
use super::{AppState, F, Page, forbidden, html, val};
use crate::settings::{self as st, Kind, Tab};
use crate::frontmatter::normalize;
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
    /// `bool`, `int`, `choice`, `weekday`, `text`
    pub kind: &'static str,
    pub value: String,
    pub checked: bool,
    pub options: Vec<String>,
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
}

fn read_text(s: &AppState) -> String {
    std::fs::read_to_string(s.0.root.join(st::FILE)).map(|t| normalize(&t)).unwrap_or_default()
}

/// Dựng trang. `form`: giá trị CEO vừa gửi (hiện lại khi có lỗi); `errs`: (tên ô, lỗi), tên rỗng = lỗi chung.
fn page(s: &AppState, tab: &str, form: Option<&HashMap<String, String>>, errs: &[(String, String)], commit: Option<&str>) -> Result<askama::Result<String>> {
    let cfg = s.config();
    let text = read_text(s);
    let mut sections: Vec<SectionView> = vec![];
    if let (Some(t), Some(c)) = (Tab::parse(tab), &cfg) {
        for f in st::fields(t) {
            let name = f.name();
            let cur = (f.get)(c);
            let value = form.map(|m| m.get(&name).cloned().unwrap_or_default()).unwrap_or_else(|| cur.clone());
            let checked = match form {
                Some(m) => m.get(&name).is_some_and(|v| matches!(v.as_str(), "true" | "on" | "1")),
                None => cur == "true",
            };
            let (kind, options, min, max) = match f.kind {
                Kind::Bool => ("bool", vec![], String::new(), String::new()),
                Kind::Int { min, max } => ("int", vec![], min.to_string(), max.to_string()),
                Kind::Choice(o) => ("choice", o.iter().map(|x| x.to_string()).collect(), String::new(), String::new()),
                Kind::Weekday => ("choice", ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map(String::from).to_vec(), String::new(), String::new()),
                Kind::Time { .. } => ("time", vec![], String::new(), String::new()),
                _ => ("text", vec![], String::new(), String::new()),
            };
            let error = errs.iter().find(|(n, _)| *n == name).map(|(_, e)| e.clone()).unwrap_or_default();
            let fv = FieldView { name, label: f.label, help: f.help, kind, value, checked, options, min, max, error, restart: f.restart };
            match sections.last_mut() {
                Some(sv) if sv.name == f.section => sv.fields.push(fv),
                _ => sections.push(SectionView { title: st::section_title(f.section), name: f.section, fields: vec![fv] }),
            }
        }
    }
    let git = crate::git::is_repo(&s.0.root);
    let (mut history, mut diff) = (vec![], vec![]);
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
    }
    .render())
}

pub async fn get(State(s): State<AppState>, Query(q): Query<HashMap<String, String>>) -> Page {
    let tab = q.get("tab").map(String::as_str).unwrap_or("chung");
    html(page(&s, tab, None, &[], q.get("commit").map(String::as_str))?)
}

fn saved_flash(diffs: &[st::Diff]) -> String {
    let mut m = format!("Đã lưu {} thay đổi. Lần chạy đang diễn ra vẫn dùng cài đặt cũ, lần sau dùng cài đặt mới.", diffs.len());
    let restart: Vec<&str> = diffs.iter().filter(|d| d.restart).map(|d| d.name.as_str()).collect();
    if !restart.is_empty() {
        m.push_str(&format!(" Cần mở lại vo serve để áp dụng: {}.", restart.join(", ")));
    }
    m
}

/// Lưu 1 tab (`chung`, `mo-dun`).
pub async fn post(State(s): State<AppState>, Path(tab): Path<String>, h: HeaderMap, axum::Form(f): F) -> Page {
    if !super::same_origin(&h) {
        return forbidden();
    }
    let Some(t) = Tab::parse(&tab) else { return super::not_found(&format!("tab {tab}")) };
    let Some(cfg) = s.config() else {
        return html(page(&s, &tab, Some(&f), &[(String::new(), "vo.toml đang lỗi nên chưa sửa trên web được. Khôi phục bản tốt ở tab Lịch sử, hoặc sửa tay.".into())], None)?);
    };
    let text = read_text(&s);
    let to = format!("/settings?tab={}", t.slug());
    match st::edit(&text, &cfg, t, &f) {
        Err(errs) => html(page(&s, &tab, Some(&f), &errs, None)?),
        Ok(e) if e.diffs.is_empty() => {
            s.set_flash("Không có gì thay đổi.", false);
            Ok(Redirect::to(&to).into_response())
        }
        Ok(e) => {
            let (subject, body) = st::commit_text(&e.diffs, val(&f, "note"));
            match s.apply("", |c| c.save_config(val(&f, "base"), &e.text, subject, body, saved_flash(&e.diffs))) {
                Ok(_) => Ok(Redirect::to(&to).into_response()),
                Err(err) => html(page(&s, &tab, Some(&f), &[(String::new(), format!("{err:#}"))], None)?),
            }
        }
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
