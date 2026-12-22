//! Trang Đề xuất (B2.5, spec `doi-nhan-su-ai-3-mang.md` mục 13.5): đề xuất của nhân viên chờ CEO duyệt, 2 nút Duyệt / Từ
//! chối, lịch sử 30 ngày. Đọc thẳng `proposals/*.md` (ít file); ghi qua [`crate::ops::Ceo::approve_proposal`] /
//! [`crate::ops::Ceo::reject_proposal`] như mọi thao tác khác của CEO.

use super::fmt;
use super::pages::{self, Nav};
use super::{AppState, F, Page, back, done, forbidden, html, val};
use crate::model::{ProposalKind, ProposalStatus};
use crate::proposal::{MEASURED, MEASURING, UNDONE, WORSE, edits_file};
use crate::store::Office;
use anyhow::Result;
use askama::Template;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use chrono::Duration;

pub struct Card {
    pub id: String,
    pub title: String,
    pub from: String,
    pub source: String,
    pub dept: String,
    pub kind: &'static str,
    pub kind_class: &'static str,
    pub tokens: String,
    pub reason: String,
    pub outcome: String,
    pub kpi: String,
    pub created: String,
    /// Lịch sử: trạng thái, REQ, dòng Log cuối
    pub status: &'static str,
    pub status_class: &'static str,
    pub request: String,
    pub note: String,
    /// G15 bước C: đề xuất áp bản sửa vào file (sửa prompt, đổi model)
    pub edit: bool,
    pub file: String,
    pub find: String,
    pub replace: String,
    pub approve_label: &'static str,
    /// Trạng thái đo: rỗng | "Đang đo" | "Không kém hơn" | "Kém hơn" | "Đã hoàn tác"
    pub measure: &'static str,
    pub measure_class: &'static str,
    pub baseline: String,
    pub applied: String,
    pub can_undo: bool,
}

#[derive(Template)]
#[template(path = "proposals.html")]
struct ProposalsPage {
    nav: Nav,
    enabled: bool,
    open: Vec<Card>,
    applied: Vec<Card>,
    history: Vec<Card>,
    auto_used: usize,
    auto_max: usize,
}

pub fn page(s: &AppState) -> Result<askama::Result<String>> {
    let o = Office::load(&s.0.root);
    let now = crate::runner::now();
    let a = o.config.as_ref().map(|c| c.autonomy.clone()).unwrap_or_default();
    let since = (now.date() - Duration::days(30)).format("%Y-%m-%d").to_string();
    let card = |p: &crate::model::Proposal| {
        let (status, status_class) = match (p.status, p.auto) {
            (ProposalStatus::New, _) => ("Chờ duyệt", "st-review"),
            (ProposalStatus::Approved, true) => ("Tự duyệt", "st-done"),
            (ProposalStatus::Approved, false) => ("Đã duyệt", "st-done"),
            (ProposalStatus::Rejected, _) => ("Từ chối", "st-blocked"),
        };
        let (kind, kind_class) = match p.kind {
            ProposalKind::NoiBo => ("Nội bộ", "st-todo"),
            ProposalKind::CanDuyet => ("Cần duyệt", "st-review"),
            ProposalKind::SuaPrompt => ("Sửa prompt", "st-doing"),
            ProposalKind::LuatMay => ("Luật máy", "st-doing"),
            ProposalKind::DoiModel => ("Đổi model", "st-doing"),
        };
        let (measure, measure_class) = match p.measure.as_str() {
            MEASURING => ("Đang đo", "st-doing"),
            MEASURED => ("Không kém hơn", "st-done"),
            WORSE => ("Kém hơn", "st-blocked"),
            UNDONE => ("Đã hoàn tác", "st-todo"),
            _ => ("", ""),
        };
        let approve_label = match p.kind {
            ProposalKind::SuaPrompt => "Duyệt → áp bản sửa ngay",
            ProposalKind::DoiModel => "Duyệt → đổi model ngay",
            ProposalKind::LuatMay => "Duyệt ý (thêm luật sau)",
            _ => "Duyệt → tạo yêu cầu",
        };
        Card {
            id: p.id.clone(),
            title: p.title.clone(),
            from: fmt::agent_label(&p.from),
            source: p.source.clone(),
            dept: if p.dept.is_empty() { String::new() } else { fmt::dept_label(&p.dept) },
            kind,
            kind_class,
            tokens: fmt::tok(p.tokens as i64),
            reason: p.reason.clone(),
            outcome: p.outcome.clone(),
            kpi: p.kpi.clone(),
            created: p.created.clone(),
            status,
            status_class,
            request: p.request.clone(),
            note: p.log.last().map(|e| format!("{} [{}] {}", e.ts, e.actor, e.message)).unwrap_or_default(),
            edit: edits_file(p.kind),
            file: p.file.clone(),
            find: p.find.clone(),
            replace: p.replace.clone(),
            approve_label,
            measure,
            measure_class,
            baseline: p.baseline.clone(),
            applied: p.applied.clone(),
            can_undo: edits_file(p.kind) && p.status == ProposalStatus::Approved && !p.measure.is_empty() && p.measure != UNDONE,
        }
    };
    let mut open: Vec<Card> = o.proposals.iter().filter(|p| p.status == ProposalStatus::New).map(card).collect();
    open.sort_by(|a, b| a.id.cmp(&b.id));
    let mut applied: Vec<Card> = o.proposals.iter().filter(|p| edits_file(p.kind) && p.status == ProposalStatus::Approved && !p.measure.is_empty() && p.measure != UNDONE).map(card).collect();
    applied.sort_by(|a, b| b.id.cmp(&a.id));
    let mut history: Vec<Card> = o.proposals.iter().filter(|p| p.status != ProposalStatus::New && p.created >= since).map(card).collect();
    history.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(ProposalsPage {
        nav: pages::nav_for(s, "proposals")?,
        enabled: a.enabled,
        open,
        applied,
        history,
        auto_used: crate::proposal::auto_this_week(&o, now),
        auto_max: a.auto_per_week,
    }
    .render())
}

pub async fn list_get(State(s): State<AppState>) -> Page {
    html(page(&s)?)
}

/// Nút Duyệt (`priority`, ô `plan` = PM lập kế hoạch xong chờ CEO duyệt) và Từ chối (`reason` bắt buộc).
pub async fn post(State(s): State<AppState>, Path((id, action)): Path<(String, String)>, h: HeaderMap, axum::Form(f): F) -> Page {
    if !super::same_origin(&h) {
        return forbidden();
    }
    let to = back(&f, "/proposals");
    let r = match action.as_str() {
        "approve" => {
            let pr = match val(&f, "priority") {
                "" => "medium",
                p => p,
            };
            s.apply("", |c| c.approve_proposal(&id, pr, f.contains_key("plan")))
        }
        "reject" => s.apply("", |c| c.reject_proposal(&id, val(&f, "reason"))),
        "undo" => s.apply("", |c| c.undo_proposal(&id, val(&f, "note"))),
        _ => Err(anyhow::anyhow!("Thao tác lạ: {action}")),
    };
    done(&s, r, to)
}
