//! Test G16 Đợt 1: trang Cài đặt sửa `vo.toml` qua web (giữ ghi chú, commit git, nạp lại ngay), chặn ghi đè khi file vừa
//! đổi, chặn yêu cầu từ trang khác, lịch sử và khôi phục.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tower::ServiceExt;
use vo::config::Workers;
use vo::settings::{self, Kind, Tab};
use vo::web::{AppState, router};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");

fn git_out(root: &Path, args: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn setup() -> (tempfile::TempDir, PathBuf, AppState) {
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
    git_out(&root, &["init", "-q", "-b", "main"]);
    git_out(&root, &["-c", "user.name=test", "-c", "user.email=t@t", "add", "-A"]);
    git_out(&root, &["-c", "user.name=test", "-c", "user.email=t@t", "commit", "-q", "-m", "khởi tạo"]);
    let s = AppState::new(root.clone());
    s.refresh().unwrap();
    (tmp, root, s)
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Form của 1 tab với giá trị như hiện tại (checkbox tắt thì không gửi), cộng `extra` (giá trị rỗng = bỏ ô).
fn form(s: &AppState, tab: Tab, base: &str, extra: &[(&str, &str)]) -> String {
    let cfg = s.config().unwrap();
    let mut m: HashMap<String, String> = settings::fields(tab).filter(|f| !(f.kind == Kind::Bool && (f.get)(&cfg) == "false")).map(|f| (f.name(), (f.get)(&cfg))).collect();
    m.insert("base".into(), base.into());
    for (k, v) in extra {
        if v.is_empty() && k.ends_with("enabled") {
            m.remove(*k);
        } else {
            m.insert(k.to_string(), v.to_string());
        }
    }
    m.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

fn base(root: &Path) -> String {
    settings::hash(&vo::frontmatter::normalize(&fs::read_to_string(root.join("vo.toml")).unwrap()))
}

async fn send(s: &AppState, r: Request<Body>) -> (StatusCode, String) {
    let res = router(s.clone()).oneshot(r).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn post(uri: &str, body: String, origin: bool) -> Request<Body> {
    let mut r = Request::post(uri).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").header(header::HOST, "127.0.0.1:7878");
    if origin {
        r = r.header(header::ORIGIN, "http://127.0.0.1:7878");
    }
    r.body(Body::from(body)).unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

fn last_subject(root: &Path) -> String {
    git_out(root, &["log", "-1", "--format=%s"])
}

#[tokio::test]
async fn pages_render() {
    let (_t, _root, s) = setup();
    for (uri, needle) in [("/settings", "dispatcher.workers"), ("/settings?tab=mo-dun", "room.enabled"), ("/settings?tab=lich-su", "khởi tạo"), ("/", "/settings")] {
        let (st, body) = send(&s, get(uri)).await;
        assert_eq!(st, StatusCode::OK, "{uri}");
        assert!(body.contains(needle), "{uri} thiếu {needle}");
    }
}

#[tokio::test]
async fn save_edits_file_commits_and_reloads() {
    let (_t, root, s) = setup();
    let before = fs::read_to_string(root.join("vo.toml")).unwrap();
    let b = base(&root);
    let (st, _) = send(&s, post("/settings/chung", form(&s, Tab::General, &b, &[("dispatcher.workers", "3"), ("note", "thử G16")]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    let after = fs::read_to_string(root.join("vo.toml")).unwrap();
    assert!(after.contains("workers = 3 "), "{after}");
    assert_eq!(before.lines().count(), after.lines().count(), "chỉ thay 1 dòng, giữ mọi dòng ghi chú");
    assert_eq!(s.config().unwrap().dispatcher.workers, Workers::Fixed(3), "nạp lại ngay");
    assert_eq!(last_subject(&root), "CEO sửa cài đặt: dispatcher.workers");
    let body = git_out(&root, &["log", "-1", "--format=%b"]);
    assert!(body.contains("- dispatcher.workers: 1 → 3") && body.contains("thử G16"), "{body}");

    // Base cũ: file đã đổi → từ chối, không ghi
    let (st, page) = send(&s, post("/settings/chung", form(&s, Tab::General, &b, &[("dispatcher.workers", "2")]), true)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("vo.toml vừa đổi"), "báo xung đột");
    assert_eq!(fs::read_to_string(root.join("vo.toml")).unwrap(), after);

    // Không đổi gì: không commit
    let n = git_out(&root, &["rev-list", "--count", "HEAD"]);
    let (st, _) = send(&s, post("/settings/chung", form(&s, Tab::General, &base(&root), &[]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(git_out(&root, &["rev-list", "--count", "HEAD"]), n);
}

#[tokio::test]
async fn modules_tab_toggles_and_adds_section() {
    let (_t, root, s) = setup();
    assert!(!s.config().unwrap().room.enabled);
    let (st, _) = send(&s, post("/settings/mo-dun", form(&s, Tab::Modules, &base(&root), &[("room.enabled", "true"), ("checks.enabled", "")]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    let c = s.config().unwrap();
    assert!(c.room.enabled);
    assert!(!c.checks.enabled, "checkbox bỏ tích = false");
}

#[tokio::test]
async fn bad_input_and_foreign_origin_write_nothing() {
    let (_t, root, s) = setup();
    let before = fs::read_to_string(root.join("vo.toml")).unwrap();
    let (st, page) = send(&s, post("/settings/chung", form(&s, Tab::General, &base(&root), &[("reports.daily_at", "25:00"), ("dispatcher.workers", "0")]), true)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("2 ô chưa đúng") && page.contains("cần giờ dạng HH:MM"), "báo lỗi đúng ô");
    assert!(page.contains("value=\"25:00\""), "giữ lại giá trị CEO vừa nhập");
    let (st, _) = send(&s, post("/settings/chung", form(&s, Tab::General, &base(&root), &[("dispatcher.workers", "3")]), false)).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(fs::read_to_string(root.join("vo.toml")).unwrap(), before);
}

#[tokio::test]
async fn history_and_restore() {
    let (_t, root, s) = setup();
    let first = git_out(&root, &["rev-parse", "--short", "HEAD"]);
    let original = fs::read_to_string(root.join("vo.toml")).unwrap();
    send(&s, post("/settings/chung", form(&s, Tab::General, &base(&root), &[("budget.daily_tokens", "3000000")]), true)).await;
    let changed = git_out(&root, &["rev-parse", "--short", "HEAD"]);
    let (_, page) = send(&s, get(&format!("/settings?tab=lich-su&commit={changed}"))).await;
    assert!(page.contains("CEO sửa cài đặt: budget.daily_tokens") && page.contains("class=\"add\">+daily_tokens = 3000000"), "lịch sử và khác biệt");

    let (st, _) = send(&s, post("/settings/restore", format!("hash={first}&base={}", base(&root)), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(fs::read_to_string(root.join("vo.toml")).unwrap(), original);
    assert_eq!(last_subject(&root), format!("CEO khôi phục cài đặt về bản {first}"));
    assert_eq!(s.config().unwrap().budget.daily_tokens, 2_000_000);

    // Mã lạ: không chạy git, không ghi
    let (st, _) = send(&s, post("/settings/restore", format!("hash=HEAD;rm&base={}", base(&root)), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(fs::read_to_string(root.join("vo.toml")).unwrap(), original);
}
