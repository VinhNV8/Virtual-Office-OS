//! Thao tác của CEO (G4): chỉ ghi file `.md` trong `office/`, không đụng DB.
//! Mỗi thao tác trả về [`Change`]: các file đã ghi + nội dung commit. Web gọi git và reindex sau đó.
//!
//! Quyết định (duyệt/sửa/từ chối kế hoạch, gỡ chặn, huỷ, nghiệm thu) có mục DEC trong `memory/decisions.md`.
//! Giao việc mới và sửa ưu tiên/hạn chỉ ghi Log `[ceo]` (file REQ/task đã là bản ghi).

use crate::edit::{append_log, one_line, set_field, yaml_str};
use crate::frontmatter::normalize;
use crate::model::{Priority, Project, ProjectStatus, Proposal, ProposalKind, ProposalStatus, Request, RequestStatus, Task, TaskStatus};
use crate::store::{Office, write_atomic};
use anyhow::{Context, Result, bail};
use chrono::{Local, NaiveDate, NaiveDateTime};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const DECISIONS: &str = "memory/decisions.md";

/// Kết quả 1 thao tác: file đã ghi (tương đối từ office/), dòng đầu commit, thân commit, câu báo cho CEO.
#[derive(Debug, Clone)]
pub struct Change {
    pub files: Vec<String>,
    pub subject: String,
    pub body: String,
    pub flash: String,
}

impl Change {
    pub fn commit_message(&self) -> String {
        if self.body.is_empty() { self.subject.clone() } else { format!("{}\n\n{}", self.subject, self.body) }
    }
}

pub struct Ceo {
    root: PathBuf,
    now: NaiveDateTime,
}

/// Các file sẽ ghi; chỉ ghi khi mọi bước kiểm tra đã qua.
#[derive(Default)]
struct Pending(Vec<(String, String)>);

impl Pending {
    fn put(&mut self, rel: &str, text: String) {
        match self.0.iter_mut().find(|(r, _)| r == rel) {
            Some(e) => e.1 = text,
            None => self.0.push((rel.to_string(), text)),
        }
    }
}

impl Ceo {
    pub fn new(root: &Path) -> Ceo {
        Ceo { root: root.to_path_buf(), now: Local::now().naive_local() }
    }

    /// Cố định thời điểm (cho test).
    pub fn at(root: &Path, now: NaiveDateTime) -> Ceo {
        Ceo { root: root.to_path_buf(), now }
    }

    fn today(&self) -> String {
        self.now.format("%Y-%m-%d").to_string()
    }

    fn log(&self, msg: &str) -> String {
        format!("- {} [ceo] {}", self.now.format("%Y-%m-%d %H:%M"), one_line(msg))
    }

    fn read(&self, p: &Pending, rel: &str) -> Result<String> {
        if let Some((_, t)) = p.0.iter().find(|(r, _)| r == rel) {
            return Ok(t.clone());
        }
        let t = fs::read_to_string(self.root.join(rel)).with_context(|| format!("không đọc được {rel}"))?;
        Ok(normalize(&t))
    }

    fn edit(&self, p: &mut Pending, rel: &str, fields: &[(&str, String)], log: &str) -> Result<()> {
        let mut t = self.read(p, rel)?;
        for (k, v) in fields {
            t = set_field(&t, k, v).with_context(|| rel.to_string())?;
        }
        if !log.is_empty() {
            t = append_log(&t, &self.log(log));
        }
        p.put(rel, t);
        Ok(())
    }

    fn commit(&self, p: Pending, subject: String, body: String, flash: String) -> Result<Change> {
        for (rel, text) in &p.0 {
            write_atomic(&self.root.join(rel), text.as_bytes()).with_context(|| format!("không ghi được {rel}"))?;
        }
        Ok(Change { files: p.0.into_iter().map(|(r, _)| r).collect(), subject, body, flash })
    }

    fn load(&self) -> Office {
        Office::load(&self.root)
    }

    /// Thêm mục DEC vào cuối `memory/decisions.md`, trả mã DEC.
    fn decide(&self, p: &mut Pending, decision: &str, reason: &str, related: &[&str]) -> Result<String> {
        let mut t = if self.root.join(DECISIONS).exists() { self.read(p, DECISIONS)? } else { "# Quyết định\n".into() };
        let n = t
            .lines()
            .filter_map(|l| l.strip_prefix("## DEC-"))
            .filter_map(|r| r.get(..4)?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        let id = format!("DEC-{:04}", n + 1);
        let reason = reason.trim();
        let reason = if reason.is_empty() { "CEO không ghi chú.".to_string() } else { reason.lines().map(str::trim_end).collect::<Vec<_>>().join("\n  ") };
        let rel: Vec<&str> = related.iter().copied().filter(|r| !r.is_empty()).collect();
        t = format!(
            "{}\n\n## {id} · {}\n- **Quyết định:** {decision}\n- **Lý do:** {reason}\n- **Liên quan:** {} · CEO quyết trên web\n",
            t.trim_end(),
            self.today(),
            rel.join(", ")
        );
        p.put(DECISIONS, t);
        Ok(id)
    }
}

// ---------- 4.1 Giao việc ----------

#[derive(Debug, Clone, Default)]
pub struct NewRequest {
    pub title: String,
    pub priority: String,
    pub needs_plan_approval: bool,
    pub deadline: String,
    pub outcome: String,
    pub constraints: String,
    pub notes: String,
}

impl NewRequest {
    /// Lỗi nhập liệu, rỗng = hợp lệ.
    pub fn check(&self, today: &str) -> Vec<String> {
        let mut e = vec![];
        let title = self.title.trim();
        if title.is_empty() {
            e.push("Cần nhập tên yêu cầu.".into());
        } else if title.chars().count() > 120 {
            e.push("Tên yêu cầu tối đa 120 ký tự.".into());
        }
        if Priority::parse(&self.priority).is_none() {
            e.push("Chọn mức ưu tiên.".into());
        }
        let d = self.deadline.trim();
        if !d.is_empty() {
            match NaiveDate::parse_from_str(d, "%Y-%m-%d") {
                Err(_) => e.push("Hạn phải có dạng YYYY-MM-DD.".into()),
                Ok(_) if d < today => e.push("Hạn đã qua.".into()),
                Ok(_) => {}
            }
        }
        if self.outcome.trim().is_empty() {
            e.push("Cần mô tả kết quả mong muốn (PM dựa vào đây để lập kế hoạch).".into());
        }
        e
    }
}

fn bullets(s: &str, empty: &str) -> String {
    let v: Vec<String> = s
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| if l.starts_with("- ") || l.starts_with("* ") { format!("- {}", &l[2..]) } else { format!("- {l}") })
        .collect();
    if v.is_empty() { format!("- {empty}") } else { v.join("\n") }
}

fn paragraph(s: &str, empty: &str) -> String {
    let t: Vec<&str> = s.lines().map(str::trim_end).collect();
    let t = t.join("\n").trim().to_string();
    if t.is_empty() { empty.to_string() } else { t }
}

impl Ceo {
    /// Mã REQ tiếp theo: số lớn nhất trong `inbox/` + 1.
    pub fn next_request_id(&self) -> String {
        let n = fs::read_dir(self.root.join("inbox"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.strip_prefix("REQ-")?.strip_suffix(".md")?.parse::<u32>().ok()
            })
            .max()
            .unwrap_or(0);
        format!("REQ-{:04}", n + 1)
    }

    /// Nội dung file REQ sẽ tạo (dùng cho xem trước và cho ghi thật).
    pub fn render_request(&self, id: &str, r: &NewRequest) -> String {
        self.render_request_by(id, r, "ceo", "Giao việc")
    }

    /// Như [`Self::render_request`], dòng Log đầu tiên ghi `[actor] log` (B2.5: `[system]` khi tự duyệt đề xuất).
    pub fn render_request_by(&self, id: &str, r: &NewRequest, actor: &str, log: &str) -> String {
        let deadline = r.deadline.trim();
        format!(
            "---\nid: {id}\ntitle: {}\nstatus: new\npriority: {}\nneeds_plan_approval: {}\ncreated: {}\ndeadline: {}\nproject: \"\"\n---\n\
             ## Kết quả mong muốn\n{}\n\n## Ràng buộc\n{}\n\n## Ghi chú thêm\n{}\n\n## Log\n{}\n",
            yaml_str(&one_line(&r.title)),
            r.priority,
            r.needs_plan_approval,
            self.today(),
            if deadline.is_empty() { "\"\"".into() } else { deadline.to_string() },
            paragraph(&r.outcome, ""),
            bullets(&r.constraints, "Không có"),
            paragraph(&r.notes, "Không có."),
            format!("- {} [{actor}] {}", self.now.format("%Y-%m-%d %H:%M"), one_line(log)),
        )
    }

    pub fn create_request(&self, r: &NewRequest) -> Result<(String, Change)> {
        let errs = r.check(&self.today());
        if !errs.is_empty() {
            bail!("{}", errs.join(" "));
        }
        let id = self.next_request_id();
        let rel = format!("inbox/{id}.md");
        if self.root.join(&rel).exists() {
            bail!("{rel} đã tồn tại, thử lại");
        }
        let mut p = Pending::default();
        p.put(&rel, self.render_request(&id, r));
        let title = one_line(&r.title);
        let c = self.commit(
            p,
            format!("ceo: giao việc {id} · {title}"),
            format!("Ưu tiên: {}. Duyệt kế hoạch: {}.", r.priority, if r.needs_plan_approval { "có" } else { "không" }),
            format!("Đã tạo {id}. PM sẽ lập kế hoạch cho yêu cầu này."),
        )?;
        Ok((id, c))
    }
}

// ---------- 4.2 Duyệt kế hoạch PM ----------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Plan {
    /// Duyệt: REQ approved, dự án active.
    Approve,
    /// Yêu cầu PM sửa: REQ về planning, dự án vẫn proposed.
    Revise,
    /// Từ chối: REQ rejected, dự án và các task chưa xong bị huỷ.
    Reject,
}

impl Plan {
    pub fn parse(s: &str) -> Option<Plan> {
        match s {
            "approve" => Some(Plan::Approve),
            "revise" => Some(Plan::Revise),
            "reject" => Some(Plan::Reject),
            _ => None,
        }
    }
}

fn find_req<'a>(o: &'a Office, id: &str) -> Result<&'a Request> {
    o.requests.iter().find(|r| r.id == id).with_context(|| format!("không tìm thấy {id} (hoặc file đang lỗi, xem Cần duyệt)"))
}

fn plan_of<'a>(o: &'a Office, r: &Request) -> Option<&'a Project> {
    o.projects
        .iter()
        .find(|p| !r.project.is_empty() && p.id == r.project)
        .or_else(|| o.projects.iter().find(|p| p.requests.contains(&r.id)))
}

/// G14: các task thuộc đợt `req` của dự án `p`. Dự án chưa task nào ghi `request` (kiểu cũ: 1 dự án = 1 yêu cầu) thì lấy mọi task.
pub fn wave_tasks<'a>(o: &'a Office, p: &Project, req: &str) -> Vec<&'a Task> {
    let all: Vec<&Task> = o.tasks.iter().filter(|t| t.project == p.id).collect();
    if all.iter().any(|t| t.request == req) {
        all.into_iter().filter(|t| t.request == req).collect()
    } else if all.iter().any(|t| !t.request.is_empty()) {
        vec![]
    } else {
        all
    }
}

/// G14: dự án chỉ có đợt `req` (mở ra cho yêu cầu này): từ chối thì huỷ cả dự án. Ngược lại chỉ huỷ việc của đợt.
fn only_wave(p: &Project, req: &str) -> bool {
    !p.ongoing && p.requests.iter().all(|r| r == req)
}

impl Ceo {
    pub fn decide_plan(&self, req_id: &str, d: Plan, note: &str) -> Result<Change> {
        let o = self.load();
        let r = find_req(&o, req_id)?;
        if r.status != RequestStatus::AwaitingApproval {
            bail!("{req_id} không ở trạng thái chờ duyệt (hiện: {}). Có thể đã có người xử lý, tải lại trang.", r.status.as_str());
        }
        if d != Plan::Approve && note.trim().is_empty() {
            bail!("Cần ghi lý do để PM biết phải sửa gì.");
        }
        let proj = plan_of(&o, r);
        let tasks: Vec<&Task> = proj.map(|p| wave_tasks(&o, p, req_id)).unwrap_or_default();
        let new_project = proj.is_none_or(|p| only_wave(p, req_id));
        let pid = proj.map(|p| p.id.as_str()).unwrap_or("");
        let mut p = Pending::default();
        let n = one_line(note);
        let with_note = |s: &str| if n.is_empty() { s.to_string() } else { format!("{s}: {n}") };

        let (decision, subject, flash) = match d {
            Plan::Approve => {
                let Some(pr) = proj else { bail!("{req_id} chưa có dự án nào để duyệt (PM chưa ghi trường `project`).") };
                let wave_tok: u64 = tasks.iter().map(|t| t.budget_tokens).sum();
                if new_project {
                    (
                        format!("Duyệt kế hoạch {} ({req_id} · {}): {} task, ngân sách {} token.", pr.id, r.title, tasks.len(), pr.budget_tokens),
                        format!("ceo: duyệt kế hoạch {} ({req_id})", pr.id),
                        format!("Đã duyệt kế hoạch {}. Dự án chuyển sang Đang chạy.", pr.id),
                    )
                } else {
                    (
                        format!("Duyệt đợt {req_id} ({}) của dự án {}: thêm {} task, {} token.", r.title, pr.id, tasks.len(), wave_tok),
                        format!("ceo: duyệt đợt {req_id} của {}", pr.id),
                        format!("Đã duyệt đợt {req_id}. Các việc mới của {} được chạy.", pr.id),
                    )
                }
            }
            Plan::Revise => (
                format!("Yêu cầu PM sửa kế hoạch {} ({req_id} · {}).", if pid.is_empty() { "(chưa có dự án)" } else { pid }, r.title),
                format!("ceo: yêu cầu sửa kế hoạch {req_id}"),
                format!("Đã trả kế hoạch {req_id} về cho PM sửa."),
            ),
            Plan::Reject => (
                format!(
                    "Từ chối {req_id} · {}{}.",
                    r.title,
                    if pid.is_empty() {
                        String::new()
                    } else if new_project {
                        format!(", huỷ dự án {pid}")
                    } else {
                        format!(", huỷ {} việc của đợt trong {pid}", tasks.iter().filter(|t| !matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled)).count())
                    }
                ),
                format!("ceo: từ chối {req_id}"),
                format!("Đã từ chối {req_id}."),
            ),
        };
        let dec = self.decide(&mut p, &decision, note, &[req_id, pid])?;

        match d {
            Plan::Approve => {
                self.edit(&mut p, &r.path, &[("status", RequestStatus::Approved.as_str().into())], &with_note(&format!("Duyệt kế hoạch ({dec})")))?;
                if let Some(pr) = proj {
                    // Dự án đã xong mà PM quên mở lại khi thêm đợt: mở lại luôn, để việc mới chạy được
                    let fields = if matches!(pr.status, ProjectStatus::Proposed | ProjectStatus::Done) { vec![("status", ProjectStatus::Active.as_str().into())] } else { vec![] };
                    let msg = if new_project { format!("Duyệt kế hoạch ({dec}), bắt đầu dự án") } else { format!("Duyệt đợt {req_id} ({dec})") };
                    self.edit(&mut p, &pr.path, &fields, &msg)?;
                }
            }
            Plan::Revise => {
                self.edit(&mut p, &r.path, &[("status", RequestStatus::Planning.as_str().into())], &with_note(&format!("Yêu cầu sửa kế hoạch ({dec})")))?;
                if let Some(pr) = proj {
                    self.edit(&mut p, &pr.path, &[], &with_note(&format!("Yêu cầu sửa kế hoạch ({dec})")))?;
                }
            }
            Plan::Reject => {
                self.edit(&mut p, &r.path, &[("status", RequestStatus::Rejected.as_str().into())], &with_note(&format!("Từ chối ({dec})")))?;
                if let Some(pr) = proj {
                    if new_project {
                        self.edit(&mut p, &pr.path, &[("status", ProjectStatus::Cancelled.as_str().into())], &format!("Huỷ dự án vì CEO từ chối {req_id} ({dec})"))?;
                    } else {
                        // Chỉ bỏ đợt này. Dự án mở lại cho đợt này mà không còn việc nào khác đang mở: trả về `done`
                        let ids: HashSet<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
                        let others_open = o.tasks.iter().any(|t| t.project == pr.id && !ids.contains(t.id.as_str()) && !matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled));
                        let fields = if pr.status == ProjectStatus::Active && !pr.ongoing && !others_open { vec![("status", ProjectStatus::Done.as_str().into())] } else { vec![] };
                        self.edit(&mut p, &pr.path, &fields, &format!("Bỏ đợt {req_id} vì CEO từ chối ({dec})"))?;
                    }
                    for t in tasks.iter().filter(|t| !matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled)) {
                        self.edit(&mut p, &t.path, &[("status", TaskStatus::Cancelled.as_str().into())], &format!("Huỷ vì CEO từ chối {req_id} ({dec})"))?;
                    }
                }
            }
        }
        self.commit(p, subject, format!("{dec}. {}", if n.is_empty() { "Không ghi chú.".into() } else { n.clone() }), format!("{flash} Ghi {dec}."))
    }
}

// ---------- 4.3 / 4.4 Task ----------

#[derive(Debug, Clone, PartialEq)]
pub enum TaskAction {
    /// blocked → todo. `reset` = đặt lại số lần bị trả về 0.
    Unblock { reset: bool },
    /// bất kỳ (trừ done/cancelled) → cancelled.
    Cancel,
    /// review → done (CEO nghiệm thu thay Reviewer).
    Accept,
    /// Đổi ưu tiên / hạn.
    Update { priority: String, deadline: String },
    /// B6: task `done` có `repo` → duyệt code theo `[repos] approve`: merge vào `base` trên máy (ghi `merged`), hoặc đẩy nhánh +
    /// PR draft (ghi `pr`), hoặc giữ nhánh.
    ApproveCode,
    /// B6: duyệt code nhưng CEO tự merge: gỡ worktree, giữ nhánh `vo/<mã>`, ghi `merged: branch`.
    KeepBranch,
}

fn find_task<'a>(o: &'a Office, id: &str) -> Result<&'a Task> {
    o.tasks.iter().find(|t| t.id == id).with_context(|| format!("không tìm thấy {id} (hoặc file đang lỗi, xem Cần duyệt)"))
}

/// Task đang `doing` thì agent đang ghi file: CEO không được sửa (tránh ghi đè).
pub fn locked(t: &Task) -> bool {
    t.status == TaskStatus::Doing
}

impl Ceo {
    /// Task `t` vừa đóng (nghiệm thu / huỷ): đợt hay dự án xong thì đóng REQ, project.md ([`crate::wrapup`]).
    /// Trả câu thêm vào thông báo (rỗng nếu dự án chưa xong).
    fn close_project(&self, p: &mut Pending, o: &Office, t: &Task, status: TaskStatus) -> Result<String> {
        let edits = crate::wrapup::close_project(o, t, Some(status));
        for (rel, fields, msg) in &edits {
            self.edit(p, rel, fields, msg)?;
        }
        Ok(crate::wrapup::summary(&edits))
    }

    pub fn task_action(&self, id: &str, a: &TaskAction, note: &str) -> Result<Change> {
        let o = self.load();
        let t = find_task(&o, id)?;
        if locked(t) {
            bail!("{id} đang được agent làm (Đang làm). Tạm khoá để không ghi đè, chờ agent xong rồi thao tác.");
        }
        let n = one_line(note);
        let with_note = |s: &str| if n.is_empty() { s.to_string() } else { format!("{s}: {n}") };
        let mut p = Pending::default();
        let related = [id, t.project.as_str()];
        let st = t.status.as_str();

        match a {
            TaskAction::Unblock { reset } => {
                if t.status != TaskStatus::Blocked {
                    bail!("{id} không bị chặn (hiện: {st}). Tải lại trang.");
                }
                let what = if *reset { "Gỡ chặn, cho làm lại từ đầu (đặt lại số lần bị trả về 0)" } else { "Gỡ chặn, cho làm tiếp" };
                let dec = self.decide(&mut p, &format!("{what}: {id} · {}. Lý do bị chặn: {}", t.title, one_line(&t.blocked_reason)), note, &related)?;
                let mut f = vec![("status", "todo".to_string()), ("blocked_reason", "\"\"".to_string())];
                if *reset {
                    f.push(("attempts", "0".into()));
                }
                self.edit(&mut p, &t.path, &f, &with_note(&format!("{what} ({dec})")))?;
                self.commit(p, format!("ceo: gỡ chặn {id}"), format!("{dec}. {}", with_note(what)), format!("Đã gỡ chặn {id}, task quay về Cần làm. Ghi {dec}."))
            }
            TaskAction::Cancel => {
                if matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled) {
                    bail!("{id} đã đóng (hiện: {st}).");
                }
                if n.is_empty() {
                    bail!("Cần ghi lý do huỷ.");
                }
                let dec = self.decide(&mut p, &format!("Huỷ task {id} · {} (đang: {st}).", t.title), note, &related)?;
                self.edit(&mut p, &t.path, &[("status", "cancelled".into())], &with_note(&format!("Huỷ task ({dec})")))?;
                let waiting: Vec<&str> = o
                    .tasks
                    .iter()
                    .filter(|x| x.depends_on.iter().any(|d| d == id) && !matches!(x.status, TaskStatus::Done | TaskStatus::Cancelled))
                    .map(|x| x.id.as_str())
                    .collect();
                let warn = if waiting.is_empty() { String::new() } else { format!(" Lưu ý: {} đang chờ task này.", waiting.join(", ")) };
                let closed = self.close_project(&mut p, &o, t, TaskStatus::Cancelled)?;
                self.commit(p, format!("ceo: huỷ {id}"), format!("{dec}. {n}"), format!("Đã huỷ {id}. Ghi {dec}.{warn}{closed}"))
            }
            TaskAction::Accept => {
                if t.status != TaskStatus::Review {
                    bail!("Chỉ nghiệm thu được task đang Chờ review (hiện: {st}).");
                }
                let dec = self.decide(&mut p, &format!("CEO nghiệm thu {id} · {} (đạt {}/{} tiêu chí), chuyển done.", t.title, t.criteria_done, t.criteria_total), note, &related)?;
                self.edit(&mut p, &t.path, &[("status", "done".into())], &with_note(&format!("Nghiệm thu, chuyển done ({dec})")))?;
                let closed = self.close_project(&mut p, &o, t, TaskStatus::Done)?;
                self.commit(p, format!("ceo: nghiệm thu {id}"), format!("{dec}. {n}"), format!("Đã nghiệm thu {id}. Ghi {dec}.{closed}"))
            }
            TaskAction::ApproveCode | TaskAction::KeepBranch => {
                if t.status != TaskStatus::Done {
                    bail!("Chỉ duyệt code của task đã xong (hiện: {st}).");
                }
                if t.repo.is_empty() {
                    bail!("{id} không sửa repo nào (không có `repo`).");
                }
                if !t.pr.is_empty() {
                    bail!("{id} đã có PR: {}", t.pr);
                }
                if !t.merged.is_empty() {
                    bail!("{id} đã duyệt code: {}", if t.merged == "branch" { "giữ nhánh cho CEO tự merge".to_string() } else { format!("merge commit {}", t.merged) });
                }
                let cfg = o.config.as_ref().context("vo.toml lỗi, xem trang Cần duyệt")?;
                let rc = crate::repo::of_task(cfg, t)?.context("task không ghi `repo`")?;
                let br = crate::repo::branch(id);
                let mode = if *a == TaskAction::KeepBranch { crate::repo::Approve::Branch } else { crate::repo::approve_mode(&self.root, rc) };
                match mode {
                    crate::repo::Approve::Pr => {
                        let url = crate::repo::open_pr(&self.root, cfg, t)?;
                        let dec = self.decide(&mut p, &format!("Duyệt code {id} · {}: đẩy nhánh `{br}` của repo `{}`, tạo PR draft {url} (không merge).", t.title, t.repo), note, &related)?;
                        self.edit(&mut p, &t.path, &[("pr", yaml_str(&url))], &with_note(&format!("Tạo PR draft {url} từ nhánh {br} ({dec})")))?;
                        self.commit(p, format!("ceo: PR draft {id}"), format!("{dec}. {url}"), format!("Đã đẩy nhánh {br} và tạo PR draft: {url}. Ghi {dec}."))
                    }
                    crate::repo::Approve::Merge => {
                        let hash = crate::repo::merge_local(&self.root, cfg, t)?;
                        let dec = self.decide(&mut p, &format!("Duyệt code {id} · {}: merge nhánh `{br}` vào `{}` của repo `{}` trên máy (commit {hash}).", t.title, rc.base, t.repo), note, &related)?;
                        self.edit(&mut p, &t.path, &[("merged", yaml_str(&hash))], &with_note(&format!("Merge {br} vào {} (commit {hash}), xoá nhánh ({dec})", rc.base)))?;
                        self.commit(p, format!("ceo: merge {id} vào {}", rc.base), format!("{dec}. Commit {hash}"), format!("Đã merge {br} vào {} của repo {} (commit {hash}). Ghi {dec}.", rc.base, t.repo))
                    }
                    crate::repo::Approve::Branch => {
                        crate::repo::keep_branch(&self.root, cfg, t)?;
                        let dec = self.decide(&mut p, &format!("Duyệt code {id} · {}: giữ nhánh `{br}` của repo `{}`, CEO tự merge vào `{}`.", t.title, t.repo, rc.base), note, &related)?;
                        self.edit(&mut p, &t.path, &[("merged", "branch".into())], &with_note(&format!("Giữ nhánh {br} cho CEO tự merge ({dec})")))?;
                        self.commit(p, format!("ceo: giữ nhánh {id}"), format!("{dec}. Nhánh {br}"), format!("Đã gỡ worktree, giữ nhánh {br}: tự merge bằng `git merge --no-ff {br}` trong repo {}. Ghi {dec}.", t.repo))
                    }
                }
            }
            TaskAction::Update { priority, deadline } => {
                if matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled) {
                    bail!("{id} đã đóng, không sửa được.");
                }
                let Some(pr) = Priority::parse(priority) else { bail!("Ưu tiên không hợp lệ: {priority}") };
                let dl = deadline.trim();
                if !dl.is_empty() && NaiveDate::parse_from_str(dl, "%Y-%m-%d").is_err() {
                    bail!("Hạn phải có dạng YYYY-MM-DD.");
                }
                let mut f = vec![];
                let mut what = vec![];
                if pr != t.priority {
                    f.push(("priority", pr.as_str().to_string()));
                    what.push(format!("ưu tiên {} → {}", t.priority.as_str(), pr.as_str()));
                }
                if dl != t.deadline {
                    f.push(("deadline", if dl.is_empty() { "\"\"".into() } else { dl.to_string() }));
                    let show = |s: &str| if s.is_empty() { "không đặt".to_string() } else { s.to_string() };
                    what.push(format!("hạn {} → {}", show(&t.deadline), show(dl)));
                }
                if f.is_empty() {
                    bail!("Không có gì thay đổi.");
                }
                let what = what.join("; ");
                self.edit(&mut p, &t.path, &f, &with_note(&format!("Đổi {what}")))?;
                self.commit(p, format!("ceo: {id} đổi {what}"), n.clone(), format!("Đã cập nhật {id}: {what}."))
            }
        }
    }
}

// ---------- Phòng dự án (G9.5) ----------

impl Ceo {
    /// CEO nhắn trong phòng dự án: kiểm tra như agent (trừ trần, `seen`, `fallback`), ghi `room/ceo-<tháng>.jsonl`.
    /// Tin của CEO trả lời thay mọi câu hỏi trước đó trong chủ đề: task đang chờ hết chủ đề chặn thì về `todo` ngay.
    pub fn room_post(&self, input: &crate::room::PostInput) -> Result<Change> {
        let o = self.load();
        let cfg = o.config.as_ref().map(|c| c.room.clone()).unwrap_or_default();
        let me = crate::room::Poster::ceo(self.now);
        let m = crate::room::check_post(&o, &cfg, &me, input, self.now).map_err(|e| anyhow::anyhow!(e))?;
        let rel = me.journal(self.now);
        crate::room::append(&self.root, &rel, &m).with_context(|| format!("không ghi được {rel}"))?;
        let mut files = vec![rel];
        let released = crate::runner::release_waiting(&self.root, "", self.now)?;
        let ids: Vec<String> = released.iter().filter_map(|p| p.rsplit('/').next()).map(|f| f.trim_end_matches(".md").to_string()).collect();
        files.extend(released);
        let mut flash = format!("Đã nhắn vào {}.", m.thread);
        if !ids.is_empty() {
            flash.push_str(&format!(" {} hết chờ, Dispatcher sẽ giao lại.", ids.join(", ")));
        }
        Ok(Change { files, subject: format!("ceo: nhắn {}", m.thread), body: one_line(&m.text).chars().take(200).collect(), flash })
    }

    /// Nút "Bỏ qua, làm theo phương án mặc định" của task `waiting`: CEO chốt (`quyet_dinh`) từng chủ đề đang chặn task,
    /// người hỏi làm theo `fallback` của mình. Không còn chủ đề nào chặn thì chỉ trả task về `todo`.
    pub fn skip_wait(&self, id: &str, note: &str) -> Result<Change> {
        let o = self.load();
        let t = find_task(&o, id)?;
        if t.status != TaskStatus::Waiting {
            bail!("{id} không ở trạng thái Chờ đồng nghiệp.");
        }
        let all = crate::room::threads(&o);
        let blocking: Vec<String> = crate::room::blocking(&all, id).iter().map(|t| t.id.clone()).collect();
        let me = crate::room::Poster::ceo(self.now);
        let rel = me.journal(self.now);
        let n = one_line(note);
        let mut files = vec![];
        for th in &blocking {
            let text = if n.is_empty() { format!("CEO: bỏ qua, {id} làm theo phương án mặc định (fallback).") } else { format!("CEO: bỏ qua, {id} làm theo phương án mặc định (fallback). {n}") };
            let input = crate::room::PostInput { thread: th.clone(), kind: "quyet_dinh".into(), to: vec![id.to_string()], text, ..Default::default() };
            let cur = self.load();
            let cfg = cur.config.as_ref().map(|c| c.room.clone()).unwrap_or_default();
            let m = crate::room::check_post(&cur, &cfg, &me, &input, self.now).map_err(|e| anyhow::anyhow!(e))?;
            crate::room::append(&self.root, &rel, &m).with_context(|| format!("không ghi được {rel}"))?;
            if !files.contains(&rel) {
                files.push(rel.clone());
            }
        }
        let mut released = crate::runner::release_waiting(&self.root, "", self.now)?;
        if !released.contains(&t.path) {
            // Không còn câu hỏi nào (cảnh báo `waiting` lẻ): trả thẳng về `todo`
            let mut p = Pending::default();
            self.edit(&mut p, &t.path, &[("status", "todo".into())], &format!("Bỏ qua chờ trả lời, trả về Cần làm{}", if n.is_empty() { String::new() } else { format!(": {n}") }))?;
            released.extend(self.commit(p, String::new(), String::new(), String::new())?.files);
        }
        files.extend(released);
        let what = if blocking.is_empty() { String::new() } else { format!(" (chốt {})", blocking.join(", ")) };
        Ok(Change {
            files,
            subject: format!("ceo: bỏ qua chờ trả lời {id}{what}"),
            body: n.clone(),
            flash: format!("{id} làm theo phương án mặc định, Dispatcher sẽ giao lại{what}."),
        })
    }
}

// ---------- G17: giao việc bằng trò chuyện ----------

impl Ceo {
    fn intake_cfg(&self) -> crate::config::IntakeCfg {
        self.load().config.map(|c| c.intake).unwrap_or_default()
    }

    fn chat_text(&self, text: &str) -> Result<String> {
        let t = text.replace("\r\n", "\n").trim().to_string();
        let max = self.intake_cfg().max_text as usize;
        if t.is_empty() {
            bail!("Tin nhắn trống.");
        }
        if t.chars().count() > max {
            bail!("Tin nhắn dài {} ký tự, tối đa {max}.", t.chars().count());
        }
        Ok(t)
    }

    fn chat_open(&self, id: &str) -> Result<crate::chat::Chat> {
        let c = crate::chat::load(&self.root, id)?;
        match c.state() {
            crate::chat::State::Open => Ok(c),
            crate::chat::State::Assigned(r) => bail!("{id} đã giao thành {r}."),
            crate::chat::State::Closed => bail!("{id} đã đóng."),
        }
    }

    /// Mở hội thoại mới với tin đầu của CEO. Trả mã `CHAT-xxxx`.
    pub fn chat_start(&self, text: &str) -> Result<(String, Change)> {
        let t = self.chat_text(text)?;
        let id = crate::chat::next_id(&self.root);
        let c = crate::chat::Chat { id: id.clone(), messages: vec![] };
        if self.root.join(c.rel()).exists() {
            bail!("{} đã tồn tại, thử lại", c.rel());
        }
        let m = c.message("ceo", "tin", &t, self.now);
        let mut p = Pending::default();
        p.put(&c.rel(), c.with(&m)?);
        let ch = self.commit(p, format!("ceo: trò chuyện {id} · {}", one_line(&t).chars().take(60).collect::<String>()), String::new(), String::new())?;
        Ok((id, ch))
    }

    /// CEO gửi thêm 1 tin. Từ chối khi hội thoại đã giao/đóng hoặc PM đã hết lượt.
    pub fn chat_send(&self, id: &str, text: &str) -> Result<Change> {
        let t = self.chat_text(text)?;
        let c = self.chat_open(id)?;
        let max = self.intake_cfg().max_turns;
        if c.pm_turns() >= max {
            bail!("PM đã trả lời đủ {max} lượt trong {id}. Bấm Giao việc trên bản nháp, hoặc dùng form Giao việc.");
        }
        let m = c.message("ceo", "tin", &t, self.now);
        let mut p = Pending::default();
        p.put(&c.rel(), c.with(&m)?);
        self.commit(p, format!("ceo: trò chuyện {id}"), String::new(), String::new())
    }

    /// CEO bấm Giao việc trên bản nháp `msg` (CEO có thể đã sửa các ô): tạo REQ như form, ghi tin `giao`, khoá hội thoại.
    pub fn chat_assign(&self, id: &str, msg: &str, r: &NewRequest) -> Result<(String, Change)> {
        let c = self.chat_open(id)?;
        if c.last_draft().map(|m| m.id.as_str()) != Some(msg) {
            bail!("Bản nháp này đã cũ: PM đã gửi tin mới hơn. Dùng bản nháp mới nhất.");
        }
        let errs = r.check(&self.today());
        if !errs.is_empty() {
            bail!("{}", errs.join(" "));
        }
        let req = self.next_request_id();
        let req_rel = format!("inbox/{req}.md");
        if self.root.join(&req_rel).exists() {
            bail!("{req_rel} đã tồn tại, thử lại");
        }
        let mut r = r.clone();
        let link = format!("Hội thoại: {}", c.rel());
        r.notes = if r.notes.trim().is_empty() { link } else { format!("{}\n\n{link}", r.notes.trim_end()) };
        let mut g = c.message("system", "giao", &format!("Đã tạo {req} · {}", one_line(&r.title)), self.now);
        g.req = req.clone();
        let mut p = Pending::default();
        p.put(&req_rel, self.render_request_by(&req, &r, "ceo", &format!("Giao việc qua trò chuyện {id}")));
        p.put(&c.rel(), c.with(&g)?);
        let title = one_line(&r.title);
        let ch = self.commit(
            p,
            format!("ceo: giao việc {req} qua trò chuyện {id} · {title}"),
            format!("Ưu tiên: {}. Duyệt kế hoạch: {}.", r.priority, if r.needs_plan_approval { "có" } else { "không" }),
            format!("Đã tạo {req}. PM sẽ lập kế hoạch cho yêu cầu này."),
        )?;
        Ok((req, ch))
    }

    /// CEO đóng hội thoại, không tạo REQ.
    pub fn chat_close(&self, id: &str) -> Result<Change> {
        let c = self.chat_open(id)?;
        let m = c.message("ceo", "dong", "Đóng hội thoại, không giao việc.", self.now);
        let mut p = Pending::default();
        p.put(&c.rel(), c.with(&m)?);
        self.commit(p, format!("ceo: đóng trò chuyện {id}"), String::new(), format!("Đã đóng {id}."))
    }
}

// ---------- Đề xuất của nhân viên (B2.5) ----------

impl Ceo {
    fn find_proposal(&self, o: &Office, id: &str) -> Result<crate::model::Proposal> {
        let p = o.proposals.iter().find(|p| p.id == id).cloned().with_context(|| format!("không có đề xuất {id}"))?;
        if p.status != crate::model::ProposalStatus::New {
            bail!("{id} đã {}, không đổi được nữa.", if p.status == crate::model::ProposalStatus::Approved { "được duyệt" } else { "bị từ chối" });
        }
        Ok(p)
    }

    /// Duyệt đề xuất: tạo REQ (như Giao việc), đề xuất → `approved`, `request: REQ-…`.
    pub fn approve_proposal(&self, id: &str, priority: &str, needs_plan_approval: bool) -> Result<Change> {
        let o = self.load();
        let x = self.find_proposal(&o, id)?;
        match x.kind {
            ProposalKind::SuaPrompt | ProposalKind::DoiModel => return self.approve_edit(&o, &x),
            ProposalKind::LuatMay => return self.approve_rule(&x),
            ProposalKind::NoiBo | ProposalKind::CanDuyet => {}
        }
        let r = NewRequest {
            title: x.title.clone(),
            priority: priority.to_string(),
            needs_plan_approval,
            outcome: x.outcome.clone(),
            notes: crate::proposal::request_notes(&x),
            ..Default::default()
        };
        let errs = r.check(&self.today());
        if !errs.is_empty() {
            bail!("{}", errs.join(" "));
        }
        let req = self.next_request_id();
        let rel = format!("inbox/{req}.md");
        if self.root.join(&rel).exists() {
            bail!("{rel} đã tồn tại, thử lại");
        }
        let mut p = Pending::default();
        p.put(&rel, self.render_request_by(&req, &r, "ceo", &format!("Giao việc từ đề xuất {id}")));
        self.edit(&mut p, &x.path, &[("status", "approved".into()), ("request", req.clone())], &format!("Duyệt → {req}"))?;
        self.commit(
            p,
            format!("ceo: duyệt đề xuất {id} → {req} · {}", one_line(&x.title)),
            format!("Đề xuất của {} (task {}). Ưu tiên: {priority}. Duyệt kế hoạch: {}.", x.from, x.source, if needs_plan_approval { "có" } else { "không" }),
            format!("Đã duyệt {id}, tạo {req}. PM sẽ lập kế hoạch."),
        )
    }

    /// G15 bước C: duyệt `sua_prompt` / `doi_model` = Rust áp bản sửa ngay (thay đúng 1 chỗ), ghi DEC, bắt đầu đo
    /// [`crate::proposal::MEASURE_N`] việc. Bài học `LES-…` nhắc trong Lý do được đánh dấu `Đã chuyển`.
    fn approve_edit(&self, o: &Office, x: &Proposal) -> Result<Change> {
        use crate::proposal::{MEASURING, Target, apply_edit, pass_rate, prompt_file_ok};
        let ok_file = match x.kind {
            ProposalKind::DoiModel => x.file == "vo.toml" && !x.role.is_empty() && x.role != "reviewer",
            _ => prompt_file_ok(&x.file),
        };
        if !ok_file {
            bail!("{} sửa `{}`: file này không được sửa qua đề xuất.", x.id, x.file);
        }
        let target = Target::of(x).with_context(|| format!("{} không rõ vai trò / phòng để đo", x.id))?;
        let mut p = Pending::default();
        let cur = self.read(&p, &x.file)?;
        let new = apply_edit(x, &cur, false)?;
        if x.kind == ProposalKind::DoiModel {
            crate::config::Config::parse(&new).map_err(|e| anyhow::anyhow!("vo.toml sau khi sửa không hợp lệ: {e}"))?;
        }
        p.put(&x.file, new);
        let (a, b) = pass_rate(o, &target, self.now);
        let ts = self.now.format("%Y-%m-%d %H:%M").to_string();
        let what = match x.kind {
            ProposalKind::DoiModel => format!("đổi `{}` → `{}` cho `{}` trong vo.toml", x.find, x.replace, x.role),
            _ => format!("sửa `{}` (thay 1 đoạn)", x.file),
        };
        let dec = self.decide(
            &mut p,
            &format!("Duyệt {} ({}): {what}. Đo {} việc xong tiếp theo của {}.", x.id, x.kind, crate::proposal::MEASURE_N, target.label()),
            &x.reason,
            &[&x.id, &x.source, &x.file],
        )?;
        self.edit(
            &mut p,
            &x.path,
            &[("status", "approved".into()), ("measure", MEASURING.into()), ("baseline", yaml_str(&format!("{a}/{b}"))), ("applied", yaml_str(&ts))],
            &format!("Duyệt, đã áp vào {} ({dec}). Lúc duyệt đạt ngay lần đầu {a}/{b} (28 ngày), bắt đầu đo", x.file),
        )?;
        let les = crate::lessons::cited(&x.reason);
        let mut moved = vec![];
        if !les.is_empty() && self.root.join(crate::lessons::FILE).exists() {
            let (t, done) = crate::lessons::mark_moved(&self.read(&p, crate::lessons::FILE)?, &les, &x.id);
            if !done.is_empty() {
                p.put(crate::lessons::FILE, t);
                moved = done;
            }
        }
        let moved_note = if moved.is_empty() { String::new() } else { format!(" Bài học {} đánh dấu đã chuyển.", moved.join(", ")) };
        self.commit(
            p,
            format!("ceo: duyệt {} {} · {}", x.kind, x.id, one_line(&x.title)),
            format!("{what}. {dec}. Lúc duyệt: {a}/{b}.{moved_note}"),
            format!("Đã duyệt {}: {what}. Hệ thống đo {} việc tiếp theo.{moved_note}", x.id, crate::proposal::MEASURE_N),
        )
    }

    /// `luat_may`: CEO duyệt ý, luật do CEO / Claude Code thêm vào `agents/kiem-tra.toml` (agent không ghi được file này).
    fn approve_rule(&self, x: &Proposal) -> Result<Change> {
        let mut p = Pending::default();
        let dec = self.decide(&mut p, &format!("Duyệt luật máy {}: {}", x.id, one_line(&x.title)), &x.reason, &[&x.id, &x.source])?;
        self.edit(
            &mut p,
            &x.path,
            &[("status", "approved".into())],
            &format!("Duyệt ({dec}). Việc còn lại: CEO hoặc Claude Code thêm luật vào {}", crate::checks::FILE),
        )?;
        self.commit(
            p,
            format!("ceo: duyệt luật máy {} · {}", x.id, one_line(&x.title)),
            dec.clone(),
            format!("Đã duyệt {}. Thêm luật vào {} (nhân viên AI không sửa được file này).", x.id, crate::checks::FILE),
        )
    }

    /// Hoàn tác bản sửa đã áp (`sua_prompt` / `doi_model`): đổi ngược đúng 1 chỗ, ghi DEC, `measure: hoan_tac`.
    pub fn undo_proposal(&self, id: &str, note: &str) -> Result<Change> {
        use crate::proposal::{UNDONE, apply_edit, edits_file};
        let o = self.load();
        let x = o.proposals.iter().find(|p| p.id == id).cloned().with_context(|| format!("không có đề xuất {id}"))?;
        if !edits_file(x.kind) || x.status != ProposalStatus::Approved || x.measure.is_empty() || x.measure == UNDONE {
            bail!("{id} không có bản sửa đang áp để hoàn tác.");
        }
        let mut p = Pending::default();
        let cur = self.read(&p, &x.file)?;
        let new = apply_edit(&x, &cur, true)?;
        if x.kind == ProposalKind::DoiModel {
            crate::config::Config::parse(&new).map_err(|e| anyhow::anyhow!("vo.toml sau khi hoàn tác không hợp lệ: {e}"))?;
        }
        p.put(&x.file, new);
        let note = one_line(note);
        let dec = self.decide(
            &mut p,
            &format!("Hoàn tác {} ({}): trả `{}` về như trước khi duyệt.", x.id, x.kind, x.file),
            if note.is_empty() { "Kết quả đo sau khi áp không như mong muốn." } else { &note },
            &[&x.id, &x.file],
        )?;
        self.edit(&mut p, &x.path, &[("measure", UNDONE.into())], &format!("Hoàn tác ({dec}){}", if note.is_empty() { String::new() } else { format!(": {note}") }))?;
        self.commit(p, format!("ceo: hoàn tác {id} · {}", one_line(&x.title)), dec, format!("Đã hoàn tác {id}, {} như trước khi duyệt.", x.file))
    }

    /// Từ chối đề xuất: bắt buộc lý do (agent đọc lại để đề xuất lần sau đúng ý hơn).
    pub fn reject_proposal(&self, id: &str, reason: &str) -> Result<Change> {
        let reason = one_line(reason);
        if reason.is_empty() {
            bail!("Cần ghi lý do từ chối: nhân viên đọc lý do này để đề xuất lần sau đúng ý hơn.");
        }
        let o = self.load();
        let x = self.find_proposal(&o, id)?;
        let mut p = Pending::default();
        self.edit(&mut p, &x.path, &[("status", "rejected".into())], &format!("Từ chối: {reason}"))?;
        self.commit(p, format!("ceo: từ chối đề xuất {id} · {}", one_line(&x.title)), reason.clone(), format!("Đã từ chối {id}."))
    }
}

// ---------- Cài đặt (G16) ----------

impl Ceo {
    /// Ghi `vo.toml` mới từ trang Cài đặt. `base` = [`crate::settings::hash`] của file lúc CEO mở trang: file đã khác
    /// (sửa tay, tab khác vừa lưu) thì từ chối, không ghi đè. Kiểm tra lại dưới khoá ghi của `AppState::apply`.
    pub fn save_config(&self, base: &str, text: &str, subject: String, body: String, flash: String) -> Result<Change> {
        self.save_files(&[(crate::settings::FILE, base, Some(text))], subject, body, flash)
    }

    /// G16 Đợt 2: ghi (`Some`) hoặc xoá (`None`) nhiều file trong 1 commit. Mỗi file kèm mã băm lúc CEO mở trang
    /// ([`crate::settings::hash`] của nội dung, `hash("")` = file chưa có): file nào đã khác thì từ chối cả lượt.
    /// `vo.toml` mới phải đọc được.
    pub fn save_files(&self, files: &[(&str, &str, Option<&str>)], subject: String, body: String, flash: String) -> Result<Change> {
        for (rel, base, text) in files {
            let cur = fs::read_to_string(self.root.join(rel)).map(|t| normalize(&t)).unwrap_or_default();
            if crate::settings::hash(&cur) != *base {
                bail!("{rel} vừa đổi (sửa tay hoặc tab khác vừa lưu). Tải lại trang rồi sửa lại.");
            }
            if *rel == crate::settings::FILE {
                let t = text.ok_or_else(|| anyhow::anyhow!("không xoá vo.toml được"))?;
                crate::config::Config::parse(t).map_err(|e| anyhow::anyhow!("vo.toml mới không đọc được: {e}"))?;
            }
        }
        let mut p = Pending::default();
        for (rel, _, text) in files {
            if let Some(t) = text {
                p.put(rel, t.to_string());
            }
        }
        let mut ch = self.commit(p, subject, body, flash)?;
        for (rel, _, text) in files {
            if text.is_none() {
                let path = self.root.join(rel);
                if path.exists() {
                    fs::remove_file(&path).with_context(|| format!("không xoá được {rel}"))?;
                }
                ch.files.push(rel.to_string());
            }
        }
        Ok(ch)
    }
}
