//! Test màn Văn phòng trực quan (G10): `/office`, `/office/live`, `/api/office`, tắt bằng `[office_view]`,
//! bàn "Đang chạy" theo lần chạy thật (fake-claude, không tốn quota), lý do chờ đúng chữ của Dispatcher.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tower::ServiceExt;
use vo::runner::Options;
use vo::web::{AppState, router};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");
const FAKE: &str = env!("CARGO_BIN_EXE_fake-claude");
const P2: &str = "projects/P-002-blog";

fn w(root: &Path, rel: &str, s: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

fn task(id: &str, status: &str, deps: &str, fake: &str) -> String {
    format!(
        "---\nid: {id}\nproject: P-002\ntitle: Viết {id}\nowner: marketing\nstatus: {status}\npriority: medium\ndepends_on: {deps}\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nViết bài.\nfake: {fake}\n\n## Acceptance Criteria\n- [ ] 600 từ\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n"
    )
}

/// Office mẫu + dự án P-002 đang chạy, có git. `extra_toml` nối vào cuối vo.toml.
fn setup(tasks: &[(&str, &str, &str, &str)], extra_toml: &str) -> (tempfile::TempDir, PathBuf, AppState) {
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
    w(&root, "inbox/REQ-0002.md", "---\nid: REQ-0002\ntitle: Blog\nstatus: approved\npriority: medium\nneeds_plan_approval: true\ncreated: 2026-12-03\ndeadline: \"\"\nproject: P-002\n---\n## Kết quả mong muốn\nBlog.\n");
    w(&root, &format!("{P2}/project.md"), "---\nid: P-002\ntitle: Blog\nstatus: active\ngoal: \"Blog\"\ndeadline: \"\"\nbudget_tokens: 900000\nrequest: REQ-0002\n---\n## Phạm vi\n- x\n\n## Kế hoạch\n- x\n\n## Rủi ro\n- x\n\n## Log\n- 2026-12-03 09:30 [pm] Lập kế hoạch\n");
    for (id, st, deps, fake) in tasks {
        w(&root, &format!("{P2}/tasks/{id}.md"), &task(id, st, deps, fake));
    }
    if !extra_toml.is_empty() {
        let t = fs::read_to_string(root.join("vo.toml")).unwrap() + extra_toml;
        fs::write(root.join("vo.toml"), t).unwrap();
    }
    let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap().status.success());
    g(&["init", "-q", "-b", "main"]);
    g(&["add", "-A"]);
    g(&["commit", "-q", "-m", "khởi tạo"]);
    let s = AppState::new(root.clone());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    (tmp, root, s)
}

async fn get(s: &AppState, uri: &str) -> (StatusCode, String) {
    let res = router(s.clone()).oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
    let st = res.status();
    let b = axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap();
    (st, String::from_utf8_lossy(&b).into_owned())
}

async fn api(s: &AppState) -> serde_json::Value {
    let (st, body) = get(s, "/api/office").await;
    assert_eq!(st, StatusCode::OK, "{body}");
    serde_json::from_str(&body).unwrap()
}

fn desk<'a>(v: &'a serde_json::Value, target: &str) -> Option<&'a serde_json::Value> {
    v["rooms"].as_array().unwrap().iter().flat_map(|r| r["desks"].as_array().unwrap()).find(|d| d["target"] == target)
}

#[tokio::test]
async fn office_pages_render() {
    let (_t, _root, s) = setup(&[("T-0002", "todo", "[]", "ok")], "");
    let (st, body) = get(&s, "/office").await;
    assert_eq!(st, StatusCode::OK);
    for needle in ["<h1>Văn phòng</h1>", "Bàn CEO", "Phòng máy", "Phòng Kế hoạch", "Phòng Kiểm duyệt", "data-office", "aria-live=\"polite\"", "T-0002"] {
        assert!(body.contains(needle), "/office thiếu `{needle}`");
    }
    let (st, live) = get(&s, "/office/live").await;
    assert_eq!(st, StatusCode::OK);
    assert!(!live.contains("<html") && live.contains("Bàn CEO"), "chỉ phần thân, không cả trang");
    let v = api(&s).await;
    let keys: Vec<&str> = v["rooms"].as_array().unwrap().iter().map(|r| r["key"].as_str().unwrap()).collect();
    assert_eq!(&keys[..2], ["plan", "review"]);
    assert!(desk(&v, "T-0002").is_some(), "{v}");
    let (_, home) = get(&s, "/").await;
    assert!(home.contains("href=\"/office\""), "thanh bên có mục Văn phòng");
}

#[tokio::test]
async fn disabled_hides_page_and_menu() {
    let (_t, _root, s) = setup(&[], "\n[office_view]\nenabled = false\n");
    assert_eq!(get(&s, "/office").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&s, "/office/live").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&s, "/api/office").await.0, StatusCode::NOT_FOUND);
    let (st, home) = get(&s, "/").await;
    assert_eq!(st, StatusCode::OK);
    assert!(!home.contains("href=\"/office\""), "tắt thì không có mục trên thanh bên");
}

#[tokio::test]
async fn wait_reason_is_the_dispatcher_text() {
    // T-0011 chờ T-0010: lý do trên bàn đúng nguyên văn hàng đợi Dispatcher (Tổng quan)
    let (_t, _root, s) = setup(&[("T-0010", "todo", "[]", "ok"), ("T-0011", "todo", "[T-0010]", "ok")], "");
    let v = api(&s).await;
    let d = desk(&v, "T-0011").unwrap();
    let reason = d["reason"].as_str().unwrap();
    assert_eq!(d["state"], "system", "{d}");
    assert!(reason.contains("T-0010"), "{reason}");
    let (_, home) = get(&s, "/").await;
    assert!(home.contains(reason), "Tổng quan không có `{reason}`");
}

#[tokio::test(flavor = "multi_thread")]
async fn running_desk_follows_real_run() {
    let (_t, _root, s) = setup(&[("T-0002", "todo", "[]", "hang")], "");
    let run = s.start_run("T-0002").unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let v = api(&s).await;
    let d = desk(&v, "T-0002").expect("có bàn T-0002");
    assert_eq!(d["state"], "running", "{d}");
    assert_eq!(d["href"], format!("/runs/{run}"));
    assert_eq!(v["machine"]["running"], 1);
    let (_, body) = get(&s, "/office").await;
    assert!(body.contains("◉") && body.contains(&format!("/runs/{run}")));

    assert!(s.stop_run(&run));
    for _ in 0..600 {
        if s.run_handle(&run).unwrap().done() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    s.refresh().unwrap();
    let v = api(&s).await;
    let d = desk(&v, "T-0002").expect("bị dừng thì task blocked, vẫn có bàn chờ CEO");
    assert_eq!(d["state"], "person", "{d}");
    assert!(d["reason"].as_str().unwrap().starts_with("Chờ CEO"), "{d}");
    assert_eq!(v["machine"]["running"], 0);
    assert_eq!(v["ceo"]["blocked"], 1);
}
