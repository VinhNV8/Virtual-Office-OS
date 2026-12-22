//! Test giao diện web (G3): mọi trang trả 200, hiện đúng dữ liệu thật của G1, chặn đường dẫn ra ngoài office/.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use std::fs;
use std::path::PathBuf;
use tower::ServiceExt;
use vo::web::{AppState, router};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");

fn setup() -> (tempfile::TempDir, AppState) {
    let tmp = tempfile::tempdir().unwrap();
    let root: PathBuf = tmp.path().join("office có dấu cách");
    for e in walkdir::WalkDir::new(SAMPLE).into_iter().flatten() {
        let dst = root.join(e.path().strip_prefix(SAMPLE).unwrap());
        if e.file_type().is_dir() {
            fs::create_dir_all(&dst).unwrap();
        } else {
            fs::copy(e.path(), &dst).unwrap();
        }
    }
    let s = AppState::new(root);
    // Dữ liệu mẫu là của ngày 2026-12-03: cố định "hôm nay" để trang /runs (7 ngày gần nhất) không phụ thuộc ngày chạy test
    *s.0.today.lock().unwrap() = chrono::NaiveDate::from_ymd_opt(2026, 12, 4);
    s.refresh().unwrap();
    (tmp, s)
}

async fn get(s: &AppState, uri: &str) -> (StatusCode, String) {
    let res = router(s.clone()).oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn every_page_renders_real_data() {
    let (_t, s) = setup();
    let pages = [
        ("/", "Tổng quan"),
        ("/board", "T-0001"),
        ("/board?project=P-001&owner=marketing", "Viết trang giới thiệu công ty"),
        ("/tasks/T-0001", "Tiêu chí nghiệm thu"),
        ("/tasks/T-0001?tab=log", "RUN-20261203-141613"),
        ("/tasks/T-0001?tab=raw", "blocked_reason"),
        ("/projects", "Trang giới thiệu công ty"),
        ("/projects?id=P-001", "Mục tiêu"),
        ("/agents", "agents/roles/pm.md"),
        ("/agents?name=marketing", "Bash(wc:*)"),
        ("/runs", "RUN-20261203-141613"),
        ("/runs?days=30", "Token mới"),
        ("/inbox", "REQ-0001"),
        ("/decisions", "Mọi file hợp lệ"),
        ("/reports", "Viết báo cáo hôm nay"),
        ("/file?path=projects/P-001-gioi-thieu-cong-ty/outputs/gioi-thieu-cong-ty.md", "<h2>"),
        ("/file?path=inbox/REQ-0001.md&raw=1", "needs_plan_approval"),
        ("/static/app.css", "--brand"),
    ];
    for (uri, needle) in pages {
        let (st, body) = get(&s, uri).await;
        assert_eq!(st, StatusCode::OK, "{uri}");
        assert!(body.contains(needle), "{uri} thiếu `{needle}`");
    }
}

#[tokio::test]
async fn agent_page_shows_first_pass_quality() {
    // G15 bước A: ô "Đạt ngay lần đầu (28 ngày)". Cửa sổ tính theo giờ máy, nên task xong ghi giờ hiện tại.
    let (_t, s) = setup();
    let root = s.0.root.clone();
    let p = "projects/P-001-gioi-thieu-cong-ty/tasks";
    let t1 = fs::read_to_string(root.join(p).join("T-0001.md")).unwrap();
    let now = vo::runner::now().format("%Y-%m-%d %H:%M");
    let head = t1.split("\n## Log\n").next().unwrap().replacen("id: T-0001", "id: T-0002", 1).replacen("owner: marketing", "owner: engineering", 1);
    fs::write(root.join(p).join("T-0002.md"), format!("{head}\n## Log\n- {now} [reviewer] Duyệt: đạt 5/5. Chuyển done\n")).unwrap();
    let (st, body) = get(&s, "/agents?name=engineering").await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("Đạt ngay lần đầu (28 ngày)"), "{body}");
    assert!(body.contains("<b>1/1</b>"), "1 task xong, chưa bị trả lại");
    assert!(body.contains("100% · ") && body.contains("ít dữ liệu"), "dòng phụ: %, ít dữ liệu");
    let (_, pm) = get(&s, "/agents?name=pm").await;
    assert!(pm.contains("Chưa có việc xong trong 28 ngày"), "vai trò chưa có việc xong");
}

#[tokio::test]
async fn run_log_matched_to_task_and_agent() {
    let (_t, s) = setup();
    let (_, body) = get(&s, "/runs").await;
    // RUN-...141613 (file .log của G1) được ghép với T-0001 và Marketing nhờ dòng Log có mã RUN
    let row = body.split("RUN-20261203-141613</code>").nth(1).unwrap();
    let row = row.split("</tr>").next().unwrap();
    assert!(row.contains("T-0001") && row.contains("Marketing"), "{row}");
}

#[tokio::test]
async fn blocks_paths_outside_office() {
    let (_t, s) = setup();
    for uri in ["/file?path=../Cargo.toml", "/file?path=.vo/index.db", "/file?path=C:/Windows/win.ini", "/file?path=%2E%2E/x", "/tasks/T-9999", "/file?path=khong-co.md"] {
        assert_eq!(get(&s, uri).await.0, StatusCode::NOT_FOUND, "{uri}");
    }
}

#[tokio::test]
async fn agent_html_is_escaped() {
    let (_t, s) = setup();
    let p = s.0.root.join("projects/P-001-gioi-thieu-cong-ty/outputs/gioi-thieu-cong-ty.md");
    fs::write(&p, "# Bài\n<script>alert(1)</script>\n<img src=x onerror=alert(1)>\n").unwrap();
    let (_, body) = get(&s, "/file?path=projects/P-001-gioi-thieu-cong-ty/outputs/gioi-thieu-cong-ty.md").await;
    assert!(!body.contains("<script>alert"), "script lọt qua");
    assert!(!body.contains("<img src=x"), "html lọt qua");
}

#[tokio::test]
async fn refresh_picks_up_file_changes() {
    let (_t, s) = setup();
    let v1 = get(&s, "/api/version").await.1;
    let f = s.0.root.join("projects/P-001-gioi-thieu-cong-ty/tasks/T-0001.md");
    let text = fs::read_to_string(&f).unwrap().replacen("status: done", "status: blocked", 1).replacen("blocked_reason: \"\"", "blocked_reason: \"Chọn hosting nào?\"", 1);
    fs::write(&f, text).unwrap();
    s.refresh().unwrap();
    assert_ne!(get(&s, "/api/version").await.1, v1);
    let (_, body) = get(&s, "/").await;
    assert!(body.contains("Cần bạn quyết định (1)"));
    assert!(body.contains("Chọn hosting nào?"));
}

#[test]
fn watcher_ignores_index_and_temp_files() {
    let root = std::path::Path::new("/o");
    assert!(!vo::watch::relevant(root, &root.join(".vo/index.db-wal")));
    assert!(!vo::watch::relevant(root, &root.join("projects/x/.T-0001.md.tmp-123")));
    assert!(vo::watch::relevant(root, &root.join("projects/x/tasks/T-0001.md")));
}

#[tokio::test]
async fn board_and_task_show_dept() {
    let (_t, s) = setup();
    let root = s.0.root.clone();
    let f = root.join("projects/P-001-gioi-thieu-cong-ty/tasks/T-0001.md");
    let text = fs::read_to_string(&f).unwrap().replacen("owner: marketing\n", "owner: marketing\ndept: sales\n", 1);
    fs::write(&f, text).unwrap();
    fs::create_dir_all(root.join("agents/depts")).unwrap();
    fs::write(root.join("agents/depts/sales.md"), "# Sales\n").unwrap();
    fs::write(root.join("agents/depts/finance.md"), "# Finance\n").unwrap();
    let toml = fs::read_to_string(root.join("vo.toml")).unwrap() + "\n[depts.sales]\nenabled = true\n\n[depts.finance]\nenabled = true\n";
    fs::write(root.join("vo.toml"), toml).unwrap();
    s.refresh().unwrap();

    // Thẻ trên Board hiện phòng ban; có bộ lọc phòng ban
    let (_, body) = get(&s, "/board").await;
    assert!(body.contains("<span class=\"dept\">Kinh doanh</span>"), "{body}");
    assert!(body.contains("name=\"dept\"") && body.contains("Tài chính"), "thiếu bộ lọc phòng ban");
    let (_, body) = get(&s, "/board?dept=sales").await;
    assert!(body.contains("T-0001"));
    let (_, body) = get(&s, "/board?dept=finance").await;
    assert!(!body.contains("/tasks/T-0001"), "lọc phòng ban sai");

    // Trang task có dòng Phòng ban, bấm vào thì lọc Board
    let (_, body) = get(&s, "/tasks/T-0001").await;
    assert!(body.contains("<dt>Phòng ban</dt>") && body.contains("href=\"/board?dept=sales\""), "{body}");
}
