//! Test B2.5 (spec doi-nhan-su-ai-3-mang.md mục 13): lấy đề xuất từ task đã xong, bỏ đúng lý do, tự duyệt bậc 2,
//! giao ban tuần, CEO duyệt / từ chối (cả qua web), `[autonomy]` tắt thì như trước.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use chrono::{NaiveDate, NaiveDateTime};
use std::fs;
use std::path::{Path, PathBuf};
use tower::ServiceExt;
use vo::model::{Level, ProposalStatus};
use vo::ops::Ceo;
use vo::proposal;
use vo::rules;
use vo::store::Office;
use vo::web::{AppState, router};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");
const P2: &str = "projects/P-002-blog";

const AUTONOMY: &str = "\n[agents.analyst]\nenabled = true\nweekly_tokens = 1_000_000\nallowed_tools = [\"Read\"]\nwrite = [\"<outputs>\", \"<task>\"]\n\n\
[autonomy]\nenabled = true\nper_task = 2\nper_meeting = 3\nmax_open = 10\nauto_max_tokens = 300_000\nauto_per_week = 1\nmeeting_on = \"Mon\"\nmeeting_at = \"08:00\"\nmeeting_tokens = 300_000\n";

/// 2026-12-21 là thứ Hai, tuần ISO 2026-W52.
fn at(d: u32, h: u32, m: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, m, 0).unwrap()
}

fn w(root: &Path, rel: &str, s: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap()
}

/// Bản sao office mẫu + REQ-0002 → P-002 (active). `autonomy` = thêm `[autonomy]` vào vo.toml.
fn setup(autonomy: bool) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("office");
    for e in walkdir::WalkDir::new(SAMPLE).into_iter().flatten() {
        let dst = root.join(e.path().strip_prefix(SAMPLE).unwrap());
        if e.file_type().is_dir() {
            fs::create_dir_all(&dst).unwrap();
        } else {
            fs::copy(e.path(), &dst).unwrap();
        }
    }
    if autonomy {
        let t = read(&root, "vo.toml");
        w(&root, "vo.toml", &format!("{t}{AUTONOMY}"));
    }
    w(&root, "inbox/REQ-0002.md", "---\nid: REQ-0002\ntitle: Viết blog\nstatus: approved\npriority: medium\nneeds_plan_approval: false\ncreated: 2026-12-20\ndeadline: \"\"\nproject: P-002\n---\n## Kết quả mong muốn\n2 bài.\n\n## Log\n- 2026-12-20 09:00 [ceo] Giao việc\n");
    w(&root, &format!("{P2}/project.md"), "---\nid: P-002\ntitle: Blog\nstatus: active\ngoal: \"2 bài\"\ndeadline: \"\"\nbudget_tokens: 600000\nrequest: REQ-0002\n---\n## Phạm vi\n- Làm: 2 bài\n\n## Log\n- 2026-12-20 09:30 [pm] Lập kế hoạch từ REQ-0002\n");
    assert_eq!(errors(&root), Vec::<String>::new(), "dữ liệu mẫu phải sạch");
    (tmp, root)
}

/// Task `done` của P-002 (hoặc dự án khác) với mục `## Đề xuất` cho trước.
fn task(root: &Path, dir: &str, project: &str, id: &str, ideas: &str) {
    w(
        root,
        &format!("{dir}/tasks/{id}.md"),
        &format!(
            "---\nid: {id}\nproject: {project}\ntitle: Viết bài {id}\nowner: marketing\nstatus: done\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-20\ndeadline: \"\"\nblocked_reason: \"\"\n---\n\
             ## Mô tả\nViết bài.\n\n## Acceptance Criteria\n- [x] 600 từ\n\n## Output\n- outputs/{id}.md\n\n## Bàn giao\n- Kết quả: xong\n\n## Đề xuất\n{ideas}\n\n## Log\n- 2026-12-20 09:30 [pm] Tạo task\n- 2026-12-20 11:00 [reviewer] Duyệt\n"
        ),
    );
}

fn idea(title: &str, kind: &str, tokens: &str) -> String {
    format!("### {title}\n- Loại: {kind}\n- Token: {tokens}\n- Lý do: bài T-0002 có 2 câu hỏi của người đọc (outputs/T-0002.md)\n- Kết quả mong muốn: 3 bài nháp 150–200 từ\n- KPI: share/bài\n")
}

fn errors(root: &Path) -> Vec<String> {
    rules::validate(&Office::load(root)).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).collect()
}

fn system_log(root: &Path, rel: &str) -> Vec<String> {
    read(root, rel).lines().filter(|l| l.contains("[system] Đề xuất:")).map(String::from).collect()
}

#[test]
fn harvest_takes_valid_skips_with_reasons_and_runs_once() {
    let (_t, root) = setup(true);
    let ideas = format!(
        "{}\n### Thiếu kết quả\n- Token: 100k\n- Lý do: x\n\n{}\n{}",
        idea("Viết loạt bài lỗi hay gặp", "cần duyệt", "500k"),
        idea("Viết loạt bài LỖI hay gặp!", "cần duyệt", "200k"),
        idea("Đề xuất thứ tư", "cần duyệt", "100k"),
    );
    task(&root, P2, "P-002", "T-0002", &ideas);
    let c = proposal::harvest(&root, at(22, 10, 0)).unwrap();
    assert_eq!(c.files, vec!["proposals/DX-0001.md".to_string(), format!("{P2}/tasks/T-0002.md")]);

    let o = Office::load(&root);
    assert_eq!(o.proposals.len(), 1);
    let p = &o.proposals[0];
    assert_eq!((p.id.as_str(), p.status, p.from.as_str(), p.source.as_str(), p.tokens, p.auto), ("DX-0001", ProposalStatus::New, "marketing", "T-0002", 500_000, false));
    assert_eq!(p.outcome, "3 bài nháp 150–200 từ");
    let log = system_log(&root, &format!("{P2}/tasks/T-0002.md"));
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(log[0].contains("đã lấy DX-0001"), "{}", log[0]);
    assert!(log[0].contains("\"Thiếu kết quả\" thiếu Kết quả mong muốn"), "{}", log[0]);
    assert!(log[0].contains("vượt 2 đề xuất mỗi task"), "mục 3 và 4 vượt số: {}", log[0]);
    assert_eq!(errors(&root), Vec::<String>::new());

    // Chạy lại: không tạo trùng, không thêm dòng Log
    assert_eq!(proposal::harvest(&root, at(22, 11, 0)).unwrap(), proposal::Chores::default());
    assert_eq!(system_log(&root, &format!("{P2}/tasks/T-0002.md")).len(), 1);
}

#[test]
fn duplicate_full_box_and_none() {
    let (_t, root) = setup(true);
    let t = read(&root, "vo.toml").replace("max_open = 10", "max_open = 1");
    w(&root, "vo.toml", &t);
    task(&root, P2, "P-002", "T-0002", &idea("Làm video giới thiệu", "cần duyệt", "1M"));
    task(&root, P2, "P-002", "T-0003", &format!("{}\n{}", idea("làm video  giới thiệu", "cần duyệt", "1M"), idea("Bài khác", "cần duyệt", "1M")));
    task(&root, P2, "P-002", "T-0004", "Không có.");
    proposal::harvest(&root, at(22, 10, 0)).unwrap();
    let l3 = system_log(&root, &format!("{P2}/tasks/T-0003.md")).join("");
    assert!(l3.contains("trùng đề xuất đang chờ"), "{l3}");
    assert!(l3.contains("hộp đề xuất đầy (1 đang chờ CEO)"), "{l3}");
    let l4 = system_log(&root, &format!("{P2}/tasks/T-0004.md")).join("");
    assert!(l4.ends_with("[system] Đề xuất: không có"), "{l4}");
    assert_eq!(Office::load(&root).proposals.len(), 1);
}

#[test]
fn auto_approve_needs_all_four_conditions() {
    let (_t, root) = setup(true);
    // T-0002: nội bộ 200k → tự duyệt (hạn mức 1/tuần). Nội bộ 400k → vượt trần token. Cần duyệt → không tự duyệt.
    task(&root, P2, "P-002", "T-0002", &format!("{}\n{}", idea("Nghiên cứu đối thủ", "nội bộ", "200k"), idea("Nghiên cứu sâu", "nội bộ", "400k")));
    task(&root, P2, "P-002", "T-0003", &idea("Viết kịch bản", "cần duyệt", "100k"));
    proposal::harvest(&root, at(22, 10, 0)).unwrap();
    let o = Office::load(&root);
    let by = |id: &str| o.proposals.iter().find(|p| p.id == id).unwrap().clone();
    let (a, b, c) = (by("DX-0001"), by("DX-0002"), by("DX-0003"));
    assert!(a.auto && a.status == ProposalStatus::Approved && a.request == "REQ-0003", "{a:?}");
    assert!(!b.auto && b.status == ProposalStatus::New, "400k > auto_max_tokens");
    assert!(!c.auto && c.status == ProposalStatus::New, "cần duyệt");
    let req = read(&root, "inbox/REQ-0003.md");
    assert!(req.contains("priority: low\nneeds_plan_approval: false\n"), "{req}");
    assert!(req.contains("[system] Tạo từ DX-0001 (tự duyệt bậc 2)"), "{req}");
    assert!(req.contains("Từ đề xuất DX-0001 của `marketing` (task T-0002)"), "{req}");
    assert_eq!(errors(&root), Vec::<String>::new());

    // Hạn mức tuần đã dùng hết
    task(&root, P2, "P-002", "T-0004", &idea("Nghiên cứu thêm", "nội bộ", "100k"));
    proposal::harvest(&root, at(23, 10, 0)).unwrap();
    assert!(!Office::load(&root).proposals.iter().find(|p| p.source == "T-0004").unwrap().auto, "hết 1/1 tuần này");

    // Tuần sau còn hạn mức, nhưng task nằm trong REQ do đề xuất tự duyệt tạo ra → chặn chuỗi
    w(&root, "projects/P-003-nghien-cuu/project.md", "---\nid: P-003\ntitle: NC\nstatus: active\ngoal: \"x\"\ndeadline: \"\"\nbudget_tokens: 200000\nrequest: REQ-0003\n---\n## Log\n- 2026-12-28 09:00 [pm] Lập kế hoạch từ REQ-0003\n");
    task(&root, "projects/P-003-nghien-cuu", "P-003", "T-0005", &idea("Nghiên cứu tiếp", "nội bộ", "100k"));
    task(&root, P2, "P-002", "T-0006", &idea("Việc nhỏ khác", "nội bộ", "100k"));
    proposal::harvest(&root, at(28, 10, 0)).unwrap();
    let o = Office::load(&root);
    assert!(!o.proposals.iter().find(|p| p.source == "T-0005").unwrap().auto, "chuỗi tự duyệt");
    assert!(o.proposals.iter().find(|p| p.source == "T-0006").unwrap().auto, "tuần mới, ngoài chuỗi: tự duyệt");
}

#[test]
fn meeting_once_per_week_late_start_no_backfill() {
    let (_t, root) = setup(true);
    assert!(proposal::meeting(&root, at(21, 7, 59)).unwrap().files.is_empty(), "thứ Hai trước 08:00");
    let c = proposal::meeting(&root, at(23, 9, 0)).unwrap();
    assert_eq!(c.files, vec!["projects/P-003-giao-ban-2026-w52/project.md".to_string(), "projects/P-003-giao-ban-2026-w52/tasks/T-0002.md".to_string()], "mở máy thứ Tư vẫn tạo");
    assert!(proposal::meeting(&root, at(24, 9, 0)).unwrap().files.is_empty(), "đúng 1 lần/tuần");
    let o = Office::load(&root);
    let t = o.tasks.iter().find(|t| t.id == "T-0002").unwrap();
    assert_eq!((t.owner.as_str(), t.dept.as_str(), t.budget_tokens), ("analyst", "", 300_000));
    assert!(proposal::is_meeting(&o, t));
    assert_eq!(errors(&root), Vec::<String>::new());
    // Tuần sau: thứ Hai trước giờ chưa tạo (không bù), sau giờ thì tạo tuần mới
    assert!(proposal::meeting(&root, at(28, 7, 0)).unwrap().files.is_empty());
    assert_eq!(proposal::meeting(&root, at(28, 8, 0)).unwrap().files[0], "projects/P-004-giao-ban-2026-w53/project.md");

    // Task giao ban được 3 đề xuất, task thường 2
    let mut t = read(&root, "projects/P-003-giao-ban-2026-w52/tasks/T-0002.md").replace("status: todo", "status: done");
    t = t.replace("## Log", &format!("## Đề xuất\n{}\n{}\n{}\n## Log", idea("A", "cần duyệt", "1M"), idea("B", "cần duyệt", "1M"), idea("C", "cần duyệt", "1M")));
    w(&root, "projects/P-003-giao-ban-2026-w52/tasks/T-0002.md", &t);
    proposal::harvest(&root, at(28, 9, 0)).unwrap();
    assert_eq!(Office::load(&root).proposals.len(), 3);
}

#[test]
fn disabled_changes_nothing() {
    let (_t, root) = setup(false);
    task(&root, P2, "P-002", "T-0002", &idea("Một việc", "nội bộ", "100k"));
    assert_eq!(proposal::chores(&root, at(28, 9, 0)).unwrap(), proposal::Chores::default());
    assert!(!root.join("proposals").exists());
    let o = Office::load(&root);
    let cfg = o.config.as_ref().unwrap();
    assert!(proposal::profile_part(&o, cfg, &o.tasks[0]).is_none());
}

#[test]
fn profile_part_has_rules_and_limit() {
    let (_t, root) = setup(true);
    w(&root, proposal::RULES_FILE, "# Đề xuất\n\nLuật mẫu.\n");
    task(&root, P2, "P-002", "T-0002", "Không có.");
    let o = Office::load(&root);
    let s = proposal::profile_part(&o, o.config.as_ref().unwrap(), o.tasks.iter().find(|t| t.id == "T-0002").unwrap()).unwrap();
    assert!(s.contains("Luật mẫu.") && s.contains("tối đa **2** đề xuất"), "{s}");
}

#[test]
fn ceo_approve_and_reject() {
    let (_t, root) = setup(true);
    task(&root, P2, "P-002", "T-0002", &format!("{}\n{}", idea("Việc A", "cần duyệt", "1M"), idea("Việc B", "cần duyệt", "1M")));
    proposal::harvest(&root, at(22, 10, 0)).unwrap();
    let ceo = Ceo::at(&root, at(22, 11, 0));
    let ch = ceo.approve_proposal("DX-0001", "high", true).unwrap();
    assert_eq!(ch.files, vec!["inbox/REQ-0003.md".to_string(), "proposals/DX-0001.md".to_string()]);
    let req = read(&root, "inbox/REQ-0003.md");
    assert!(req.contains("title: Việc A\nstatus: new\npriority: high\nneeds_plan_approval: true"), "{req}");
    assert!(req.contains("## Kết quả mong muốn\n3 bài nháp 150–200 từ"), "{req}");
    assert!(req.contains("[ceo] Giao việc từ đề xuất DX-0001"), "{req}");
    let dx = read(&root, "proposals/DX-0001.md");
    assert!(dx.contains("status: approved") && dx.contains("request: REQ-0003") && dx.contains("[ceo] Duyệt → REQ-0003"), "{dx}");
    assert!(ceo.approve_proposal("DX-0001", "high", true).unwrap_err().to_string().contains("đã được duyệt"));

    assert!(ceo.reject_proposal("DX-0002", "  ").unwrap_err().to_string().contains("Cần ghi lý do"));
    ceo.reject_proposal("DX-0002", "Chưa cần,\n quý sau").unwrap();
    let dx = read(&root, "proposals/DX-0002.md");
    assert!(dx.contains("status: rejected") && dx.contains("[ceo] Từ chối: Chưa cần, quý sau"), "{dx}");
    assert_eq!(errors(&root), Vec::<String>::new());
}

async fn send(s: &AppState, req: Request<Body>) -> (StatusCode, String, String) {
    let res = router(s.clone()).oneshot(req).await.unwrap();
    let st = res.status();
    let loc = res.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
    let body = axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap();
    (st, loc, String::from_utf8_lossy(&body).into_owned())
}

fn post(uri: &str, form: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, "http://127.0.0.1:7878")
        .body(Body::from(form.to_string()))
        .unwrap()
}

#[tokio::test]
async fn web_page_and_buttons() {
    let (_t, root) = setup(true);
    task(&root, P2, "P-002", "T-0002", &format!("{}\n{}", idea("Việc A", "cần duyệt", "1M"), idea("Việc B", "cần duyệt", "1M")));
    proposal::harvest(&root, at(22, 10, 0)).unwrap();
    let s = AppState::new(root.clone());
    s.refresh().unwrap();
    let (st, _, body) = send(&s, Request::get("/proposals").body(Body::empty()).unwrap()).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("DX-0001") && body.contains("Việc A") && body.contains("/proposals/DX-0001/approve"), "{body}");
    assert!(body.contains("title=\"2 đề xuất chờ CEO duyệt\""), "số trên thanh bên");

    let (st, loc, _) = send(&s, post("/proposals/DX-0001/approve", "priority=low")).await;
    assert_eq!((st, loc.as_str()), (StatusCode::SEE_OTHER, "/proposals"));
    let req = read(&root, "inbox/REQ-0003.md");
    assert!(req.contains("priority: low\nneeds_plan_approval: false"), "bỏ ô plan = không chờ CEO duyệt kế hoạch: {req}");
    let (st, _, _) = send(&s, post("/proposals/DX-0002/reject", "reason=Kh%C3%B4ng+c%E1%BA%A7n")).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert!(read(&root, "proposals/DX-0002.md").contains("[ceo] Từ chối: Không cần"));
    let (_, _, body) = send(&s, Request::get("/proposals").body(Body::empty()).unwrap()).await;
    assert!(body.contains("30 ngày gần đây") && body.contains("Đã duyệt") && body.contains("Từ chối"), "{body}");
}
