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

/// Tên và màu hiển thị (`web::fmt`, G16 Đợt 2) là bảng chung của cả tiến trình, dựng lại mỗi lần `refresh`. Khi chạy thật
/// mỗi tiến trình chỉ có 1 văn phòng; trong test nhiều văn phòng chạy song song sẽ ghi đè nhau, nên các test ở đây chạy lần lượt.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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
    let _serial = SERIAL.lock().await;
    let (_t, _root, s) = setup();
    for (uri, needle) in [("/settings", "dispatcher.workers"), ("/settings?tab=mo-dun", "room.enabled"), ("/settings?tab=lich-su", "khởi tạo"), ("/", "/settings")] {
        let (st, body) = send(&s, get(uri)).await;
        assert_eq!(st, StatusCode::OK, "{uri}");
        assert!(body.contains(needle), "{uri} thiếu {needle}");
    }
}

#[tokio::test]
async fn save_edits_file_commits_and_reloads() {
    let _serial = SERIAL.lock().await;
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
    let _serial = SERIAL.lock().await;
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
    let _serial = SERIAL.lock().await;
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
    let _serial = SERIAL.lock().await;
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

// ---------- Đợt 2: vai trò, phòng ban ----------

use vo::settings::Group;

/// Form của 1 vai trò với giá trị như hiện tại, cộng `extra`.
fn role_form(s: &AppState, root: &Path, name: &str, extra: &[(&str, &str)]) -> String {
    let cfg = s.config().unwrap();
    let a = &cfg.agents[name];
    let mut m: HashMap<String, String> = settings::ROLE_ITEMS.iter().filter(|i| !(i.kind == Kind::Bool && (i.get)(a) == "false")).map(|i| (i.key.to_string(), (i.get)(a))).collect();
    let rel = Group::Roles.prompt_file(name);
    let prompt = fs::read_to_string(root.join(&rel)).map(|t| vo::frontmatter::normalize(&t)).unwrap_or_default();
    m.insert("prompt".into(), prompt.clone());
    m.insert("prompt_base".into(), settings::hash(&prompt));
    m.insert("base".into(), base(root));
    for (k, v) in extra {
        m.insert(k.to_string(), v.to_string());
    }
    m.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

#[tokio::test]
async fn roles_and_depts_tabs_render() {
    let _serial = SERIAL.lock().await;
    let (_t, _root, s) = setup();
    let (st, body) = send(&s, get("/settings?tab=vai-tro")).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("agents/roles/pm.md") && body.contains("+ Thêm vai trò") && body.contains("name=\"allowed_tools\""), "mục đầu = pm");
    assert!(body.contains("vai trò quy trình cần"), "pm không có nút xoá");
    let (_, body) = send(&s, get("/settings?tab=vai-tro&name=marketing&thu=inbox/REQ-0001.md")).await;
    assert!(body.contains("agents/roles/marketing.md") && body.contains("Thử đường dẫn"));
    let (_, body) = send(&s, get("/settings?tab=vai-tro&name=pm&thu=inbox/REQ-0009.md")).await;
    assert!(body.contains("khớp: được ghi"), "thử đường dẫn");
    let (st, body) = send(&s, get("/settings?tab=phong-ban")).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("Chưa có phòng ban nào"));
}

#[tokio::test]
async fn save_role_writes_toml_and_prompt_in_one_commit() {
    let _serial = SERIAL.lock().await;
    let (_t, root, s) = setup();
    let rel = "agents/roles/marketing.md";
    let prompt = format!("{}\n## Thêm\n- Dòng mới của CEO\n", vo::frontmatter::normalize(&fs::read_to_string(root.join(rel)).unwrap()).trim_end());
    let n = git_out(&root, &["rev-list", "--count", "HEAD"]);
    let (st, _) = send(&s, post("/settings/vai-tro/marketing", role_form(&s, &root, "marketing", &[("label", "Tiếp thị"), ("color", "#123abc"), ("prompt", &prompt.replace('\n', "\r\n"))]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(git_out(&root, &["rev-list", "--count", "HEAD"]).parse::<u32>().unwrap(), n.parse::<u32>().unwrap() + 1, "1 commit");
    assert_eq!(last_subject(&root), "CEO sửa vai trò marketing: label, color, prompt");
    let files = git_out(&root, &["show", "--name-only", "--format=", "HEAD"]);
    assert!(files.contains("vo.toml") && files.contains(rel), "{files}");
    assert_eq!(fs::read_to_string(root.join(rel)).unwrap(), prompt, "CRLF của trình duyệt thành LF");
    let a = &s.config().unwrap().agents["marketing"];
    assert_eq!((a.label.as_str(), a.color.as_str()), ("Tiếp thị", "#123ABC"));
    let (_, board) = send(&s, get("/board")).await;
    assert!(board.contains("Tiếp thị") && board.contains("#123ABC"), "tên và màu mới hiện trên trang khác");

    // Prompt base cũ (file vừa đổi) → từ chối
    let stale = role_form(&s, &root, "marketing", &[("prompt", "x"), ("prompt_base", &settings::hash("cũ"))]);
    let (st, page) = send(&s, post("/settings/vai-tro/marketing", stale, true)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("vừa đổi"), "báo xung đột prompt");
    assert_eq!(fs::read_to_string(root.join(rel)).unwrap(), prompt);
}

#[tokio::test]
async fn add_and_delete_entries() {
    let _serial = SERIAL.lock().await;
    let (_t, root, s) = setup();
    let form = |kv: &[(&str, &str)]| kv.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&");
    // Thêm vai trò sao chép từ marketing
    let (st, _) = send(&s, post("/settings/vai-tro", form(&[("new_name", "data"), ("new_label", "Dữ liệu"), ("copy", "marketing")]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    let cfg = s.config().unwrap();
    assert!(!cfg.agents["data"].enabled, "mục mới tắt");
    assert_eq!(cfg.agents["data"].allowed_tools, cfg.agents["marketing"].allowed_tools);
    assert_eq!(fs::read_to_string(root.join("agents/roles/data.md")).unwrap(), fs::read_to_string(root.join("agents/roles/marketing.md")).unwrap().replace("\r\n", "\n"));
    assert_eq!(last_subject(&root), "CEO thêm vai trò data (sao chép từ marketing)");
    // Tên trùng → báo lỗi, không ghi
    let (st, page) = send(&s, post("/settings/vai-tro", form(&[("new_name", "data")]), true)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("đã có vai trò"));
    // Thêm phòng ban từ mẫu
    send(&s, post("/settings/phong-ban", form(&[("new_name", "hr"), ("new_label", "Nhân sự")]), true)).await;
    assert!(s.config().unwrap().depts.contains_key("hr"));
    assert!(fs::read_to_string(root.join("agents/depts/hr.md")).unwrap().starts_with("# Phòng Nhân sự"));

    // Mục Đội hiện có của PM: vai trò tắt không có; bật + mô tả thì có
    let team = vo::runner::team_context(&s.config().unwrap());
    assert!(!team.contains("`data`") && team.contains("`marketing`") && !team.contains("`pm`") && !team.contains("`reviewer`"), "{team}");
    send(&s, post("/settings/vai-tro/data", role_form(&s, &root, "data", &[("enabled", "true"), ("description", "Phân tích số liệu bán hàng")]), true)).await;
    let team = vo::runner::team_context(&s.config().unwrap());
    assert!(team.contains("| `data` | Dữ liệu | Phân tích số liệu bán hàng |"), "{team}");

    // Xoá: pm bị chặn; vai trò còn việc chưa xong bị chặn; data xoá được
    let (st, _) = send(&s, post("/settings/vai-tro/pm/xoa", form(&[("base", &base(&root))]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert!(s.config().unwrap().agents.contains_key("pm"));
    let t1 = "projects/P-001-gioi-thieu-cong-ty/tasks/T-0001.md";
    fs::write(root.join(t1), fs::read_to_string(root.join(t1)).unwrap().replace("status: done", "status: todo")).unwrap();
    s.refresh().unwrap();
    let (_, page) = send(&s, get("/settings?tab=vai-tro&name=marketing")).await;
    assert!(page.contains("còn 1 việc chưa xong: T-0001"), "hiện lý do không xoá được");
    send(&s, post("/settings/vai-tro/marketing/xoa", form(&[("base", &base(&root))]), true)).await;
    assert!(s.config().unwrap().agents.contains_key("marketing"), "còn việc thì không xoá");
    let (st, _) = send(&s, post("/settings/vai-tro/data/xoa", form(&[("base", &base(&root))]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert!(!s.config().unwrap().agents.contains_key("data"));
    assert!(!root.join("agents/roles/data.md").exists());
    assert_eq!(last_subject(&root), "CEO xoá vai trò data");
    assert_eq!(git_out(&root, &["status", "--porcelain", "--", "agents/roles/data.md", "vo.toml"]), "", "xoá đã commit");
}
