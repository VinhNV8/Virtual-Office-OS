//! Test G14: dự án sống lâu, mỗi yêu cầu là 1 đợt. Duyệt/từ chối theo đợt, chặn việc của đợt chưa duyệt,
//! PM mở lại dự án đã xong, dự án thường trực (Reviewer không đóng, giao ban vào đây).

use chrono::{NaiveDate, NaiveDateTime};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use vo::guard::Snapshot;
use vo::model::{Level, ProjectStatus, RequestStatus, TaskStatus};
use vo::ops::{Ceo, Plan};
use vo::runner::{self, Options};
use vo::store::Office;
use vo::{proposal, rules};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");
const P1: &str = "projects/P-001-gioi-thieu-cong-ty";

fn w(root: &Path, rel: &str, s: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap()
}

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 22).unwrap().and_hms_opt(10, 0, 0).unwrap()
}

fn req(id: &str, status: &str, project: &str) -> String {
    format!("---\nid: {id}\ntitle: Đợt sau của {project}\nstatus: {status}\npriority: medium\nneeds_plan_approval: true\ncreated: 2026-12-22\ndeadline: \"\"\nproject: {project}\n---\n## Kết quả mong muốn\nLàm tiếp.\n\n## Log\n- 2026-12-22 09:00 [ceo] Giao việc\n")
}

fn task(id: &str, project: &str, status: &str, request: &str) -> String {
    let r = if request.is_empty() { String::new() } else { format!("request: {request}\n") };
    format!(
        "---\nid: {id}\nproject: {project}\n{r}title: Việc {id}\nowner: marketing\nstatus: {status}\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: 100000\ncreated: 2026-12-22\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nLàm.\n\n## Acceptance Criteria\n- [ ] Xong\n\n## Output\n- projects/{project}/outputs/{id}/a.md\n\n## Log\n- 2026-12-22 09:30 [pm] Tạo task\n"
    )
}

/// P-001 (REQ-0001, đã xong) có thêm đợt REQ-0002 với `req_status`; T-0002 thuộc đợt đó.
fn setup(req_status: &str) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("office có dấu cách");
    for e in walkdir::WalkDir::new(SAMPLE).into_iter().flatten() {
        let dst = root.join(e.path().strip_prefix(SAMPLE).unwrap());
        if e.file_type().is_dir() {
            fs::create_dir_all(&dst).unwrap();
        } else {
            fs::copy(e.path(), &dst).unwrap();
        }
    }
    w(&root, "inbox/REQ-0002.md", &req("REQ-0002", req_status, "P-001"));
    let p = read(&root, &format!("{P1}/project.md")).replace("status: done", "status: active").replace("request: REQ-0001", "requests: [REQ-0001, REQ-0002]");
    w(&root, &format!("{P1}/project.md"), &p);
    w(&root, &format!("{P1}/tasks/T-0002.md"), &task("T-0002", "P-001", "todo", "REQ-0002"));
    let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap().status.success());
    g(&["init", "-q", "-b", "main"]);
    g(&["add", "-A"]);
    g(&["commit", "-q", "-m", "khởi tạo"]);
    assert_eq!(errors(&root), Vec::<String>::new(), "dữ liệu mẫu phải sạch");
    (tmp, root)
}

fn errors(root: &Path) -> Vec<String> {
    rules::validate(&Office::load(root)).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).collect()
}

fn ceo(root: &Path) -> Ceo {
    Ceo::at(root, now())
}

fn check_err(root: &Path, id: &str) -> Option<String> {
    let o = Office::load(root);
    runner::check(&o, o.config.as_ref().unwrap(), id, now(), &[]).err().map(|e| e.to_string())
}

#[test]
fn legacy_request_field_still_reads_as_one_wave() {
    let (_t, root) = setup("awaiting_approval");
    let o = Office::load(&root);
    let p = o.projects.iter().find(|p| p.id == "P-001").unwrap();
    assert_eq!(p.requests, vec!["REQ-0001", "REQ-0002"]);
    assert!(!p.ongoing);
    // Dạng cũ `request: X`
    let old = read(&root, &format!("{P1}/project.md")).replace("requests: [REQ-0001, REQ-0002]", "request: REQ-0001");
    w(&root, &format!("{P1}/project.md"), &old);
    let o = Office::load(&root);
    assert_eq!(o.projects[0].requests, vec!["REQ-0001"]);
}

#[test]
fn wave_task_waits_for_its_request_then_runs_after_approval() {
    let (_t, root) = setup("awaiting_approval");
    let why = check_err(&root, "T-0002").expect("đợt chưa duyệt thì chưa chạy");
    assert!(why.contains("Đợt REQ-0002 chưa được duyệt"), "{why}");

    let ch = ceo(&root).decide_plan("REQ-0002", Plan::Approve, "").unwrap();
    assert!(ch.flash.contains("đợt REQ-0002"), "{}", ch.flash);
    let o = Office::load(&root);
    assert_eq!(o.requests.iter().find(|r| r.id == "REQ-0002").unwrap().status, RequestStatus::Approved);
    assert_eq!(o.projects[0].status, ProjectStatus::Active);
    assert!(read(&root, &format!("{P1}/project.md")).contains("Duyệt đợt REQ-0002"));
    assert_eq!(check_err(&root, "T-0002"), None, "đợt đã duyệt: chạy được");
}

#[test]
fn approve_reopens_done_project_if_pm_forgot() {
    let (_t, root) = setup("awaiting_approval");
    let p = read(&root, &format!("{P1}/project.md")).replace("status: active", "status: done");
    w(&root, &format!("{P1}/project.md"), &p);
    ceo(&root).decide_plan("REQ-0002", Plan::Approve, "").unwrap();
    assert_eq!(Office::load(&root).projects[0].status, ProjectStatus::Active);
}

#[test]
fn reject_wave_cancels_only_its_tasks_and_closes_reopened_project() {
    let (_t, root) = setup("awaiting_approval");
    let ch = ceo(&root).decide_plan("REQ-0002", Plan::Reject, "Chưa cần").unwrap();
    assert!(!ch.files.iter().any(|f| f.ends_with("T-0001.md")), "không đụng việc cũ: {:?}", ch.files);
    let o = Office::load(&root);
    let st = |id: &str| o.tasks.iter().find(|t| t.id == id).unwrap().status;
    assert_eq!(st("T-0002"), TaskStatus::Cancelled);
    assert_eq!(st("T-0001"), TaskStatus::Done);
    assert_eq!(o.projects[0].status, ProjectStatus::Done, "dự án mở lại cho đợt bị từ chối: về done, không bị huỷ");
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[test]
fn reject_first_wave_still_cancels_new_project() {
    let (_t, root) = setup("awaiting_approval");
    // Dự án mới chỉ có REQ-0002
    w(&root, "inbox/REQ-0002.md", &req("REQ-0002", "awaiting_approval", "P-002"));
    w(&root, "projects/P-002-moi/project.md", "---\nid: P-002\ntitle: Mới\nstatus: proposed\ngoal: \"x\"\ndeadline: \"\"\nbudget_tokens: 100000\nrequests: [REQ-0002]\n---\n## Log\n- 2026-12-22 09:30 [pm] Lập kế hoạch\n");
    fs::remove_file(root.join(format!("{P1}/tasks/T-0002.md"))).unwrap();
    let p = read(&root, &format!("{P1}/project.md")).replace("requests: [REQ-0001, REQ-0002]", "requests: [REQ-0001]").replace("status: active", "status: done");
    w(&root, &format!("{P1}/project.md"), &p);
    w(&root, "projects/P-002-moi/tasks/T-0002.md", &task("T-0002", "P-002", "todo", "REQ-0002"));
    assert_eq!(errors(&root), Vec::<String>::new());
    ceo(&root).decide_plan("REQ-0002", Plan::Reject, "Không làm").unwrap();
    let o = Office::load(&root);
    assert_eq!(o.projects.iter().find(|p| p.id == "P-002").unwrap().status, ProjectStatus::Cancelled);
}

#[test]
fn rules_catch_broken_wave_links() {
    let (_t, root) = setup("approved");
    // Task ghi đợt không thuộc dự án
    w(&root, "inbox/REQ-0003.md", &req("REQ-0003", "new", ""));
    w(&root, &format!("{P1}/tasks/T-0003.md"), &task("T-0003", "P-001", "todo", "REQ-0003"));
    let e = errors(&root);
    assert!(e.iter().any(|x| x.contains("T-0003") && x.contains("không có trong `requests`")), "{e:?}");
    fs::remove_file(root.join(format!("{P1}/tasks/T-0003.md"))).unwrap();

    // REQ trỏ tới dự án nhưng dự án không liệt kê REQ
    w(&root, "inbox/REQ-0003.md", &req("REQ-0003", "planning", "P-001"));
    let e = errors(&root);
    assert!(e.iter().any(|x| x.contains("REQ-0003.md") && x.contains("chưa có REQ-0003")), "{e:?}");

    // 1 yêu cầu thuộc 2 dự án
    w(&root, "inbox/REQ-0003.md", &req("REQ-0003", "new", ""));
    w(&root, "projects/P-002-x/project.md", "---\nid: P-002\ntitle: X\nstatus: active\ngoal: \"x\"\ndeadline: \"\"\nbudget_tokens: 1\nrequests: [REQ-0002]\n---\n## Log\n- 2026-12-22 09:30 [pm] x\n");
    let e = errors(&root);
    assert!(e.iter().any(|x| x.contains("đã thuộc dự án P-001")), "{e:?}");
}

/// Mô phỏng 1 lượt `/plan` của PM: `edit` sửa file, trả về các vi phạm guard tìm thấy.
fn plan_violations(root: &Path, edit: impl FnOnce(&Path)) -> Vec<String> {
    let spec = runner::prepare(root, &Options::default(), "REQ-0003", now(), &[]).unwrap();
    let before = Snapshot::take(root);
    edit(root);
    let after = Snapshot::take(root);
    let changes = Snapshot::diff(&before, &after);
    runner::violations(root, &spec, &before, &after, &changes)
}

fn wave3_setup() -> (tempfile::TempDir, PathBuf) {
    let (t, root) = setup("approved");
    // REQ-0002 xong, dự án đóng; REQ-0003 mới cần PM lập kế hoạch
    w(&root, "inbox/REQ-0002.md", &req("REQ-0002", "done", "P-001"));
    w(&root, &format!("{P1}/tasks/T-0002.md"), &task("T-0002", "P-001", "done", "REQ-0002"));
    let p = read(&root, &format!("{P1}/project.md")).replace("status: active", "status: done");
    w(&root, &format!("{P1}/project.md"), &p);
    w(&root, "inbox/REQ-0003.md", &req("REQ-0003", "new", ""));
    (t, root)
}

fn add_wave3(root: &Path, task_request: &str) {
    w(root, "inbox/REQ-0003.md", &req("REQ-0003", "awaiting_approval", "P-001"));
    let p = read(root, &format!("{P1}/project.md")).replace("status: done", "status: active").replace("requests: [REQ-0001, REQ-0002]", "requests: [REQ-0001, REQ-0002, REQ-0003]");
    w(root, &format!("{P1}/project.md"), &p);
    w(root, &format!("{P1}/tasks/T-0003.md"), &task("T-0003", "P-001", "todo", task_request));
}

#[test]
fn pm_may_reopen_done_project_to_add_a_wave() {
    let (_t, root) = wave3_setup();
    let v = plan_violations(&root, |r| add_wave3(r, "REQ-0003"));
    assert_eq!(v, Vec::<String>::new());
}

#[test]
fn pm_wave_task_must_name_its_request() {
    let (_t, root) = wave3_setup();
    let v = plan_violations(&root, |r| add_wave3(r, ""));
    assert!(v.iter().any(|x| x.contains("thiếu `request: REQ-0003`")), "{v:?}");
    let (_t, root) = wave3_setup();
    let v = plan_violations(&root, |r| add_wave3(r, "REQ-0002"));
    assert!(v.iter().any(|x| x.contains("phải ghi `request: REQ-0003`")), "{v:?}");
}

#[test]
fn pm_may_not_close_or_cancel_other_projects() {
    let (_t, root) = wave3_setup();
    let v = plan_violations(&root, |r| {
        add_wave3(r, "REQ-0003");
        let p = read(r, &format!("{P1}/project.md")).replace("status: active", "status: cancelled");
        w(r, &format!("{P1}/project.md"), &p);
    });
    assert!(v.iter().any(|x| x.contains("`done` → `cancelled`")), "{v:?}");
}

#[test]
fn plan_profile_lists_existing_projects() {
    let (_t, root) = wave3_setup();
    let s = runner::plan_context(&Office::load(&root)).unwrap();
    assert!(s.contains("| P-001 |") && s.contains("REQ-0001, REQ-0002") && s.contains("2/2"), "{s}");
}

const OPS: &str = "projects/P-000-van-hanh";

fn with_ongoing(root: &Path) {
    w(root, &format!("{OPS}/project.md"), "---\nid: P-000\ntitle: Vận hành văn phòng\nstatus: active\nongoing: true\ngoal: \"Việc vận hành\"\ndeadline: \"\"\nbudget_tokens: 0\nrequests: []\n---\n## Phạm vi\n- x\n\n## Log\n- 2026-12-22 09:00 [ceo] Mở dự án thường trực\n");
}

#[test]
fn reviewer_may_not_close_ongoing_project() {
    let (_t, root) = setup("approved");
    with_ongoing(&root);
    w(&root, &format!("{OPS}/tasks/T-0003.md"), &task("T-0003", "P-000", "review", ""));
    assert_eq!(errors(&root), Vec::<String>::new());
    let spec = runner::prepare(&root, &Options::default(), "T-0003", now(), &[]).unwrap();
    let before = Snapshot::take(&root);
    w(&root, &format!("{OPS}/tasks/T-0003.md"), &task("T-0003", "P-000", "done", ""));
    let p = read(&root, &format!("{OPS}/project.md")).replace("status: active", "status: done");
    w(&root, &format!("{OPS}/project.md"), &p);
    let after = Snapshot::take(&root);
    let v = runner::violations(&root, &spec, &before, &after, &Snapshot::diff(&before, &after));
    // Reviewer chỉ ghi file task: sửa project.md nào cũng là ghi ngoài phạm vi
    assert!(v.iter().any(|x| x.contains("ngoài phạm vi") && x.contains("P-000-van-hanh/project.md")), "{v:?}");
}

#[test]
fn weekly_meeting_goes_into_ongoing_project() {
    let (_t, root) = setup("approved");
    with_ongoing(&root);
    let toml = read(&root, "vo.toml") + "\n[autonomy]\nenabled = true\nper_task = 2\nper_meeting = 3\nmax_open = 10\nauto_max_tokens = 300_000\nauto_per_week = 1\nmeeting_on = \"Mon\"\nmeeting_at = \"08:00\"\nmeeting_tokens = 300_000\n";
    w(&root, "vo.toml", &toml);
    let c = proposal::meeting(&root, now()).unwrap();
    assert_eq!(c.files, vec![format!("{OPS}/project.md"), format!("{OPS}/tasks/T-0003.md")]);
    assert!(read(&root, &format!("{OPS}/project.md")).contains("Thêm task giao ban tuần 2026-W52: T-0003"));
    let o = Office::load(&root);
    let t = o.tasks.iter().find(|t| t.id == "T-0003").unwrap();
    assert!(proposal::is_meeting(&o, t));
    assert!(proposal::meeting(&root, now()).unwrap().files.is_empty(), "1 lần/tuần");
    assert_eq!(o.projects.len(), 2, "không mở dự án mới");
    // Office mẫu không có vai trò analyst: bỏ qua lỗi đó
    let e: Vec<String> = errors(&root).into_iter().filter(|x| !x.contains("owner: analyst")).collect();
    assert_eq!(e, Vec::<String>::new());
}

async fn get(s: &vo::web::AppState, uri: &str) -> String {
    use tower::ServiceExt;
    let res = vo::web::router(s.clone()).oneshot(axum::http::Request::get(uri).body(axum::body::Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), axum::http::StatusCode::OK, "{uri}");
    String::from_utf8_lossy(&axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap()).into_owned()
}

#[tokio::test]
async fn pages_show_waves_and_wave_approval() {
    let (_t, root) = setup("awaiting_approval");
    with_ongoing(&root);
    let s = vo::web::AppState::new(root.clone());
    s.refresh().unwrap();

    let body = get(&s, "/projects?id=P-001").await;
    assert!(body.contains("Các đợt") && body.contains("2 đợt"), "danh sách và chi tiết có đợt");
    let (i2, i1) = (body.find(">REQ-0002<").expect("đợt REQ-0002"), body.find(">REQ-0001<").expect("đợt REQ-0001"));
    assert!(i2 < i1, "đợt mới nhất ở trên");
    assert!(body.contains("Thường trực") && body.contains("Đang mở"), "nhóm danh sách");

    let body = get(&s, "/decisions").await;
    assert!(body.contains("Thêm đợt") && body.contains("T-0002") && !body.contains("/tasks/T-0001\""), "chỉ việc của đợt mới");

    let body = get(&s, "/tasks/T-0002").await;
    assert!(body.contains("Đợt REQ-0002 chưa được duyệt"), "nút chạy báo chờ duyệt đợt");
}

/// Hệ thống (thay Reviewer) đóng theo đợt: đợt xong thì đóng REQ của đợt; dự án chỉ đóng khi không còn đợt nào mở.
#[test]
fn last_task_of_a_wave_closes_its_request_then_the_project() {
    let (_t, root) = setup("approved");
    w(&root, &format!("{P1}/tasks/T-0002.md"), &task("T-0002", "P-001", "review", "REQ-0002"));
    w(&root, "inbox/REQ-0003.md", &req("REQ-0003", "awaiting_approval", "P-001"));
    let p = read(&root, &format!("{P1}/project.md")).replace("requests: [REQ-0001, REQ-0002]", "requests: [REQ-0001, REQ-0002, REQ-0003]");
    w(&root, &format!("{P1}/project.md"), &p);
    let ch = ceo(&root).task_action("T-0002", &vo::ops::TaskAction::Accept, "").unwrap();
    let r = read(&root, "inbox/REQ-0002.md");
    assert!(r.contains("\nstatus: done\n") && r.contains("[ceo] Đợt xong: cả 1 task của REQ-0002 đã done"), "{r}");
    assert!(read(&root, &format!("{P1}/project.md")).contains("\nstatus: active\n"), "REQ-0003 còn mở: dự án chưa xong");
    assert!(ch.flash.contains("Đợt xong") && !ch.flash.contains("Dự án P-001 xong"), "{}", ch.flash);

    // Không còn đợt nào mở: đóng cả dự án
    w(&root, "inbox/REQ-0003.md", &req("REQ-0003", "rejected", "P-001"));
    w(&root, "inbox/REQ-0002.md", &req("REQ-0002", "approved", "P-001"));
    w(&root, &format!("{P1}/tasks/T-0002.md"), &task("T-0002", "P-001", "review", "REQ-0002"));
    let ch = ceo(&root).task_action("T-0002", &vo::ops::TaskAction::Accept, "").unwrap();
    assert!(read(&root, &format!("{P1}/project.md")).contains("[ceo] Dự án P-001 xong: cả 2 task đã done"));
    assert!(read(&root, "inbox/REQ-0002.md").contains("\nstatus: done\n"));
    assert!(ch.flash.contains("Dự án P-001 xong"), "{}", ch.flash);
}

#[test]
fn ongoing_project_only_closes_the_wave() {
    let (_t, root) = setup("approved");
    with_ongoing(&root);
    let p = read(&root, &format!("{OPS}/project.md")).replace("requests: []", "requests: [REQ-0009]");
    w(&root, &format!("{OPS}/project.md"), &p);
    w(&root, "inbox/REQ-0009.md", &req("REQ-0009", "approved", "P-000"));
    w(&root, &format!("{OPS}/tasks/T-0003.md"), &task("T-0003", "P-000", "review", "REQ-0009"));
    ceo(&root).task_action("T-0003", &vo::ops::TaskAction::Accept, "").unwrap();
    assert!(read(&root, "inbox/REQ-0009.md").contains("\nstatus: done\n"));
    assert!(read(&root, &format!("{OPS}/project.md")).contains("\nstatus: active\n"), "dự án thường trực không đóng");
}
