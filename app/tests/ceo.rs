//! Test G4: thao tác của CEO chỉ ghi file, mỗi quyết định có DEC, mỗi thao tác là 1 commit `ceo: ...`.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use chrono::NaiveDate;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tower::ServiceExt;
use vo::model::Level;
use vo::ops::{Ceo, NewRequest, Plan, TaskAction};
use vo::store::Office;
use vo::web::{AppState, router};
use vo::{git, rules};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");
const P2: &str = "projects/P-002-blog-san-pham";

fn sh(root: &Path, args: &[&str]) {
    let ok = Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
    assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
}

/// Bản sao office mẫu + 1 kế hoạch chờ duyệt (REQ-0002 → P-002, T-0002 todo, T-0003 bị chặn), có git.
fn setup() -> (tempfile::TempDir, PathBuf) {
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
    let w = |rel: &str, s: &str| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    };
    w("inbox/REQ-0002.md", "---\nid: REQ-0002\ntitle: Viết blog sản phẩm\nstatus: awaiting_approval\npriority: medium\nneeds_plan_approval: true\ncreated: 2026-12-03\ndeadline: \"\"\nproject: P-002\n---\n## Kết quả mong muốn\n3 bài blog.\n\n## Log\n- 2026-12-03 09:00 [ceo] Giao việc\n- 2026-12-03 09:30 [pm] Lập kế hoạch P-002, chờ CEO duyệt\n");
    w(&format!("{P2}/project.md"), "---\nid: P-002\ntitle: Blog sản phẩm\nstatus: proposed\ngoal: \"3 bài blog\"\ndeadline: \"\"\nbudget_tokens: 900000\nrequest: REQ-0002\n---\n## Phạm vi\n- Làm: 3 bài\n\n## Kế hoạch\n| Task | Việc |\n|---|---|\n\n## Rủi ro\n- Không\n\n## Log\n- 2026-12-03 09:30 [pm] Lập kế hoạch từ REQ-0002\n");
    let task = |id: &str, status: &str, reason: &str, attempts: u32| {
        format!("---\nid: {id}\nproject: P-002\ntitle: Viết bài {id}\nowner: marketing\nstatus: {status}\npriority: medium\ndepends_on: []\nattempts: {attempts}\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: {reason}\n---\n## Mô tả\nViết bài.\n\n## Acceptance Criteria\n- [ ] 600 từ\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n")
    };
    w(&format!("{P2}/tasks/T-0002.md"), &task("T-0002", "todo", "\"\"", 0));
    w(&format!("{P2}/tasks/T-0003.md"), &task("T-0003", "blocked", "\"Thiếu bảng giá: dùng giá nào?\"", 2));
    sh(&root, &["init", "-q", "-b", "main"]);
    sh(&root, &["-c", "user.name=test", "-c", "user.email=t@t", "add", "-A"]);
    sh(&root, &["-c", "user.name=test", "-c", "user.email=t@t", "commit", "-q", "-m", "khởi tạo"]);
    assert_eq!(errors(&root), Vec::<String>::new(), "dữ liệu mẫu phải sạch");
    (tmp, root)
}

fn ceo(root: &Path) -> Ceo {
    Ceo::at(root, NaiveDate::from_ymd_opt(2026, 12, 3).unwrap().and_hms_opt(15, 30, 0).unwrap())
}

fn errors(root: &Path) -> Vec<String> {
    rules::validate(&Office::load(root)).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).collect()
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap()
}

/// Áp thao tác giống web: ghi file rồi commit.
fn commit(root: &Path, ch: &vo::ops::Change) -> String {
    git::commit(root, &ch.files, &ch.commit_message(), "CEO", "ceo@virtual-office.local").unwrap()
}

#[test]
fn create_request_writes_valid_file_and_commit() {
    let (_t, root) = setup();
    let c = ceo(&root);
    let r = NewRequest {
        title: "Làm landing page: bản 1".into(),
        priority: "high".into(),
        needs_plan_approval: true,
        deadline: "2026-12-20".into(),
        outcome: "Có trang HTML tĩnh.\nMở được trên điện thoại.".into(),
        constraints: "Tiếng Việt\n- Không dùng framework".into(),
        notes: String::new(),
    };
    assert_eq!(c.next_request_id(), "REQ-0003");
    let preview = c.render_request("REQ-0003", &r);
    let (id, ch) = c.create_request(&r).unwrap();
    assert_eq!(id, "REQ-0003");
    assert_eq!(read(&root, "inbox/REQ-0003.md"), preview, "xem trước đúng bằng file thật");
    assert!(preview.contains("title: \"Làm landing page: bản 1\""), "tiêu đề có `:` phải được đặt trong ngoặc kép");
    assert!(preview.contains("## Ràng buộc\n- Tiếng Việt\n- Không dùng framework\n"));
    assert!(preview.contains("- 2026-12-03 15:30 [ceo] Giao việc"));
    assert_eq!(errors(&root), Vec::<String>::new());
    commit(&root, &ch);
    assert_eq!(git::log_oneline(&root, 1).unwrap(), ["ceo: giao việc REQ-0003 · Làm landing page: bản 1"]);
    assert_eq!(c.next_request_id(), "REQ-0004");

    let bad = NewRequest { title: " ".into(), priority: "gấp".into(), deadline: "2026-01-01".into(), ..Default::default() };
    assert_eq!(bad.check("2026-12-03").len(), 4);
    assert!(c.create_request(&bad).is_err());
}

#[test]
fn approve_plan_updates_req_project_and_decisions() {
    let (_t, root) = setup();
    let ch = ceo(&root).decide_plan("REQ-0002", Plan::Approve, "Ok, làm luôn").unwrap();
    let req = read(&root, "inbox/REQ-0002.md");
    let proj = read(&root, &format!("{P2}/project.md"));
    let dec = read(&root, "memory/decisions.md");
    assert!(req.contains("\nstatus: approved\n") && req.contains("[ceo] Duyệt kế hoạch (DEC-0018): Ok, làm luôn"), "{req}");
    assert!(proj.contains("\nstatus: active\n") && proj.contains("[ceo] Duyệt kế hoạch (DEC-0018), bắt đầu dự án"));
    assert!(dec.contains("## DEC-0018 · 2026-12-03\n- **Quyết định:** Duyệt kế hoạch P-002 (REQ-0002 · Viết blog sản phẩm): 2 task, ngân sách 900000 token.\n- **Lý do:** Ok, làm luôn\n"), "{dec}");
    assert!(dec.contains("## DEC-0017"), "mục cũ giữ nguyên (chỉ ghi nối)");
    assert_eq!(ch.files.len(), 3);
    assert_eq!(errors(&root), Vec::<String>::new());
    commit(&root, &ch);
    assert_eq!(git::log_oneline(&root, 1).unwrap(), ["ceo: duyệt kế hoạch P-002 (REQ-0002)"]);
    // Bấm lần 2 (tab cũ) bị từ chối, không ghi gì
    assert!(ceo(&root).decide_plan("REQ-0002", Plan::Approve, "").is_err());
    assert_eq!(read(&root, "memory/decisions.md"), dec);
}

#[test]
fn revise_needs_note_and_reject_cancels_tasks() {
    let (_t, root) = setup();
    let before = read(&root, "inbox/REQ-0002.md");
    assert!(ceo(&root).decide_plan("REQ-0002", Plan::Revise, "  ").is_err());
    assert_eq!(read(&root, "inbox/REQ-0002.md"), before, "lỗi thì không ghi gì");

    ceo(&root).decide_plan("REQ-0002", Plan::Revise, "Gộp 2 task").unwrap();
    assert!(read(&root, "inbox/REQ-0002.md").contains("\nstatus: planning\n"));
    assert!(read(&root, &format!("{P2}/project.md")).contains("\nstatus: proposed\n"));

    fs::write(root.join("inbox/REQ-0002.md"), read(&root, "inbox/REQ-0002.md").replace("status: planning", "status: awaiting_approval")).unwrap();
    ceo(&root).decide_plan("REQ-0002", Plan::Reject, "Không cần nữa").unwrap();
    assert!(read(&root, "inbox/REQ-0002.md").contains("\nstatus: rejected\n"));
    assert!(read(&root, &format!("{P2}/project.md")).contains("\nstatus: cancelled\n"));
    for t in ["T-0002", "T-0003"] {
        assert!(read(&root, &format!("{P2}/tasks/{t}.md")).contains("\nstatus: cancelled\n"), "{t}");
    }
    let dec = read(&root, "memory/decisions.md");
    assert!(dec.contains("## DEC-0018") && dec.contains("## DEC-0019") && dec.contains("Từ chối REQ-0002"));
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[test]
fn unblock_cancel_accept_update() {
    let (_t, root) = setup();
    let t3 = format!("{P2}/tasks/T-0003.md");
    let ch = ceo(&root).task_action("T-0003", &TaskAction::Unblock { reset: true }, "Dùng giá trong knowledge/products.md").unwrap();
    let t = read(&root, &t3);
    assert!(t.contains("\nstatus: todo\n") && t.contains("\nattempts: 0\n") && t.contains("\nblocked_reason: \"\"\n"), "{t}");
    assert!(t.contains("[ceo] Gỡ chặn, cho làm lại từ đầu (đặt lại số lần bị trả về 0) (DEC-0018): Dùng giá trong knowledge/products.md"));
    assert!(read(&root, "memory/decisions.md").contains("Lý do bị chặn: Thiếu bảng giá: dùng giá nào?"));
    commit(&root, &ch);
    assert_eq!(git::log_oneline(&root, 1).unwrap(), ["ceo: gỡ chặn T-0003"]);
    assert!(ceo(&root).task_action("T-0003", &TaskAction::Unblock { reset: false }, "").is_err(), "đã gỡ rồi");

    let up = TaskAction::Update { priority: "urgent".into(), deadline: "2026-12-10".into() };
    let ch = ceo(&root).task_action("T-0002", &up, "").unwrap();
    let t = read(&root, &format!("{P2}/tasks/T-0002.md"));
    assert!(t.contains("\npriority: urgent\n") && t.contains("\ndeadline: 2026-12-10\n"));
    assert!(t.contains("[ceo] Đổi ưu tiên medium → urgent; hạn không đặt → 2026-12-10"));
    assert_eq!(ch.files, [format!("{P2}/tasks/T-0002.md")], "sửa nhanh không ghi DEC");
    assert!(ceo(&root).task_action("T-0002", &up, "").is_err(), "không có gì đổi");

    assert!(ceo(&root).task_action("T-0002", &TaskAction::Cancel, "").is_err(), "huỷ cần lý do");
    assert!(ceo(&root).task_action("T-0002", &TaskAction::Accept, "").is_err(), "chỉ nghiệm thu task đang review");
    ceo(&root).task_action("T-0002", &TaskAction::Cancel, "Trùng việc").unwrap();
    assert!(read(&root, &format!("{P2}/tasks/T-0002.md")).contains("\nstatus: cancelled\n"));
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[test]
fn doing_task_is_locked() {
    let (_t, root) = setup();
    let p = root.join(format!("{P2}/tasks/T-0002.md"));
    fs::write(&p, fs::read_to_string(&p).unwrap().replace("status: todo", "status: doing")).unwrap();
    let before = fs::read_to_string(&p).unwrap();
    for a in [TaskAction::Cancel, TaskAction::Update { priority: "high".into(), deadline: String::new() }] {
        let e = ceo(&root).task_action("T-0002", &a, "x").unwrap_err().to_string();
        assert!(e.contains("đang được agent làm"), "{e}");
    }
    assert_eq!(fs::read_to_string(&p).unwrap(), before);
}

// ---------- Qua web ----------

async fn send(s: &AppState, req: Request<Body>) -> (StatusCode, String, String) {
    let res = router(s.clone()).oneshot(req).await.unwrap();
    let st = res.status();
    let loc = res.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
    let body = axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap();
    (st, loc, String::from_utf8_lossy(&body).into_owned())
}

fn post(uri: &str, form: &str, origin: Option<&str>) -> Request<Body> {
    // G11 1.4: POST phải có Origin khớp Host. `None` = form của chính trang (như trình duyệt gửi)
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, origin.unwrap_or("http://127.0.0.1:7878"))
        .body(Body::from(form.to_string()))
        .unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn web_actions_write_files_commit_and_show_flash() {
    let (_t, root) = setup();
    let s = AppState::new(root.clone());
    s.refresh().unwrap();

    let (st, _, body) = send(&s, get("/decisions")).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("action=\"/requests/REQ-0002/plan\"") && body.contains("action=\"/tasks/T-0003/action\""));
    assert!(body.contains("Thiếu bảng giá"));

    // Trang khác gửi form tới → từ chối
    let (st, _, _) = send(&s, post("/requests/REQ-0002/plan", "decision=approve", Some("http://evil.example"))).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let mut r = post("/requests/REQ-0002/plan", "decision=approve", None);
    r.headers_mut().insert(header::HOST, "evil.example:7878".parse().unwrap());
    assert_eq!(send(&s, r).await.0, StatusCode::FORBIDDEN, "DNS rebinding");
    // G11 1.4: thiếu Origin và Referer → từ chối; Origin sai cổng / null → từ chối
    let mut r = post("/requests/REQ-0002/plan", "decision=approve", None);
    r.headers_mut().remove(header::ORIGIN);
    assert_eq!(send(&s, r).await.0, StatusCode::FORBIDDEN, "thiếu Origin");
    for o in ["http://127.0.0.1:9999", "null", "https://127.0.0.1:7878"] {
        assert_eq!(send(&s, post("/requests/REQ-0002/plan", "decision=approve", Some(o))).await.0, StatusCode::FORBIDDEN, "{o}");
    }
    let mut r = post("/requests/REQ-0002/plan", "decision=approve", None);
    r.headers_mut().remove(header::ORIGIN);
    r.headers_mut().insert(header::REFERER, "http://evil.example/decisions".parse().unwrap());
    assert_eq!(send(&s, r).await.0, StatusCode::FORBIDDEN, "Referer lạ");
    assert!(read(&root, "inbox/REQ-0002.md").contains("awaiting_approval"));

    let (st, loc, _) = send(&s, post("/requests/REQ-0002/plan", "decision=approve&note=OK&back=%2Fdecisions", Some("http://127.0.0.1:7878"))).await;
    assert_eq!((st, loc.as_str()), (StatusCode::SEE_OTHER, "/decisions"));
    assert!(read(&root, "inbox/REQ-0002.md").contains("status: approved"));
    assert_eq!(git::log_oneline(&root, 1).unwrap(), ["ceo: duyệt kế hoạch P-002 (REQ-0002)"]);
    let (_, _, body) = send(&s, get("/decisions")).await;
    assert!(body.contains("class=\"flash\"") && body.contains("Đã duyệt kế hoạch P-002"), "thông báo hiện 1 lần");
    assert!(!body.contains("action=\"/requests/REQ-0002/plan\""), "index đã dựng lại");
    let (_, _, body) = send(&s, get("/decisions")).await;
    assert!(!body.contains("class=\"flash"));

    // Lỗi (thiếu lý do) → quay lại kèm thông báo đỏ, không ghi gì
    // Không có Origin nhưng Referer đúng trang (trình duyệt cũ): nhận
    let mut r = post("/tasks/T-0002/action", "action=cancel&note=", None);
    r.headers_mut().remove(header::ORIGIN);
    r.headers_mut().insert(header::REFERER, "http://127.0.0.1:7878/tasks/T-0002".parse().unwrap());
    let (st, loc, _) = send(&s, r).await;
    assert_eq!((st, loc.as_str()), (StatusCode::SEE_OTHER, "/tasks/T-0002"));
    let (_, _, body) = send(&s, get("/tasks/T-0002")).await;
    assert!(body.contains("flash err") && body.contains("Cần ghi lý do huỷ"));

    // Đường dẫn quay về lạ → về trang mặc định
    let (_, loc, _) = send(&s, post("/tasks/T-0003/action", "action=unblock&reset=0&back=%2F%2Fevil.example", None)).await;
    assert_eq!(loc, "/tasks/T-0003");
    assert!(read(&root, &format!("{P2}/tasks/T-0003.md")).contains("status: todo"));
    assert_eq!(git::log_oneline(&root, 5).unwrap().len(), 3);
}

#[tokio::test]
async fn web_new_request_preview_then_create() {
    let (_t, root) = setup();
    let s = AppState::new(root.clone());
    s.refresh().unwrap();
    assert_eq!(send(&s, get("/inbox/new")).await.0, StatusCode::OK);

    let form = "title=Vi%E1%BA%BFt+FAQ&priority=low&outcome=10+c%C3%A2u+h%E1%BB%8Fi&constraints=&notes=&needs_plan_approval=on";
    let (st, _, body) = send(&s, post("/inbox/new", &format!("{form}&action=preview"), None)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("inbox/REQ-0003.md") && body.contains("title: Viết FAQ"));
    assert!(!root.join("inbox/REQ-0003.md").exists(), "xem trước không ghi file");

    let (st, _, body) = send(&s, post("/inbox/new", "title=&priority=low&outcome=&action=create", None)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("Cần nhập tên yêu cầu"));

    let (st, loc, _) = send(&s, post("/inbox/new", &format!("{form}&action=create"), None)).await;
    assert_eq!((st, loc.as_str()), (StatusCode::SEE_OTHER, "/inbox"));
    assert!(read(&root, "inbox/REQ-0003.md").contains("needs_plan_approval: true"));
    let (_, _, body) = send(&s, get("/inbox")).await;
    assert!(body.contains("Đã tạo REQ-0003") && body.contains("Viết FAQ"));
}

#[tokio::test]
async fn task_page_shows_lock_and_controls() {
    let (_t, root) = setup();
    let p = root.join(format!("{P2}/tasks/T-0002.md"));
    fs::write(&p, fs::read_to_string(&p).unwrap().replace("status: todo", "status: doing")).unwrap();
    let s = AppState::new(root.clone());
    s.refresh().unwrap();
    let (_, _, body) = send(&s, get("/tasks/T-0002")).await;
    assert!(body.contains("tạm khoá sửa") && body.contains("Chạy lại") && !body.contains("value=\"update\""));
    let (_, _, body) = send(&s, get("/tasks/T-0003")).await;
    assert!(body.contains("value=\"unblock\"") && body.contains("value=\"update\"") && body.contains("Huỷ việc"));
}

#[test]
fn own_write_does_not_bump_version_twice() {
    let (_t, root) = setup();
    let s = AppState::new(root);
    s.refresh().unwrap();
    let v = s.version();
    s.refresh().unwrap();
    assert_eq!(s.version(), v, "file không đổi thì trang không tự tải lại");
}

#[test]
fn closing_the_last_task_closes_project_and_request() {
    let (_t, root) = setup();
    let edit = |rel: &str, from: &str, to: &str| {
        let p = root.join(rel);
        let t = fs::read_to_string(&p).unwrap();
        assert!(t.contains(from), "{rel}: {from}");
        fs::write(&p, t.replacen(from, to, 1)).unwrap();
    };
    edit(&format!("{P2}/project.md"), "status: proposed", "status: active");
    edit("inbox/REQ-0002.md", "status: awaiting_approval", "status: approved");
    edit(&format!("{P2}/tasks/T-0002.md"), "status: todo", "status: review");
    let ch = ceo(&root).task_action("T-0002", &TaskAction::Accept, "").unwrap();
    assert!(!read(&root, &format!("{P2}/project.md")).contains("status: done"), "T-0003 còn bị chặn: dự án chưa xong");
    assert!(!ch.flash.contains("Dự án"));
    let ch = ceo(&root).task_action("T-0003", &TaskAction::Cancel, "Bỏ bài này").unwrap();
    let p = read(&root, &format!("{P2}/project.md"));
    assert!(p.contains("\nstatus: done\n") && p.contains("[ceo] Dự án P-002 xong: 1/2 task done, còn lại đã huỷ"), "{p}");
    let r = read(&root, "inbox/REQ-0002.md");
    assert!(r.contains("\nstatus: done\n") && r.contains("[ceo] Đợt xong: 1/2 task của REQ-0002 done, còn lại đã huỷ"), "{r}");
    assert!(ch.files.contains(&format!("{P2}/project.md")) && ch.files.contains(&"inbox/REQ-0002.md".to_string()), "{:?}", ch.files);
    assert!(ch.flash.contains("Dự án P-002 xong"), "{}", ch.flash);
    assert_eq!(errors(&root), Vec::<String>::new());
}
