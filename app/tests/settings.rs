//! Test G16 Đợt 1–3: trang Cài đặt sửa `vo.toml` qua web (giữ ghi chú, commit git, nạp lại ngay), chặn ghi đè khi file vừa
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
    let rel = Group::Roles.prompt_file(name).unwrap();
    let prompt = fs::read_to_string(root.join(&rel)).map(|t| vo::frontmatter::normalize(&t)).unwrap_or_default();
    m.insert("prompt".into(), prompt.clone());
    m.insert("prompt_base".into(), settings::hash(&prompt));
    m.insert("toml_base".into(), base(root));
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

// ---------- Đợt 3: repo, luật máy, tài liệu ----------

fn kv(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

/// Form của 1 repo với giá trị như hiện tại, cộng `extra`.
fn repo_form(s: &AppState, root: &Path, name: &str, extra: &[(&str, &str)]) -> String {
    let cfg = s.config().unwrap();
    let r = &cfg.repos[name];
    let mut m: HashMap<String, String> = settings::REPO_ITEMS.iter().map(|i| (i.key.to_string(), (i.get)(r))).collect();
    m.insert("toml_base".into(), base(root));
    for (k, v) in extra {
        m.insert(k.to_string(), v.to_string());
    }
    m.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

#[tokio::test]
async fn repo_tab_add_check_save_delete() {
    let _serial = SERIAL.lock().await;
    let (t, root, s) = setup();
    let (st, body) = send(&s, get("/settings?tab=repo")).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("Chưa có repo nào") && body.contains("name=\"new_path\""), "tab Repo rỗng");

    // Repo thật: git init + 1 commit trên main
    let repo = t.path().join("san pham");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("a.txt"), "a").unwrap();
    git_out(&repo, &["init", "-q", "-b", "main"]);
    git_out(&repo, &["-c", "user.name=t", "-c", "user.email=t@t", "add", "-A"]);
    git_out(&repo, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "a"]);
    let path = repo.to_string_lossy().replace('\\', "/");

    // Thiếu path → lỗi, không ghi
    let before = fs::read_to_string(root.join("vo.toml")).unwrap();
    let (st, page) = send(&s, post("/settings/repo", kv(&[("new_name", "web"), ("new_path", "")]), true)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("cần `path`"), "báo thiếu path");
    assert_eq!(fs::read_to_string(root.join("vo.toml")).unwrap(), before);

    let (st, _) = send(&s, post("/settings/repo", kv(&[("new_name", "web"), ("new_path", &path)]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(last_subject(&root), "CEO thêm repo web");
    let files = git_out(&root, &["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files, "vo.toml", "repo không có file prompt");
    assert_eq!(s.config().unwrap().repos["web"].path, path);

    // Kiểm tra: chưa có lệnh test = cảnh báo
    let (_, page) = send(&s, get("/settings?tab=repo&name=web&kiem=1")).await;
    assert!(page.contains("CẢNH BÁO") && page.contains("chưa có lệnh test"), "kết quả Kiểm tra");
    let (_, page) = send(&s, get("/settings?tab=repo&name=web")).await;
    assert!(!page.contains("CẢNH BÁO"), "chỉ kiểm tra khi bấm");
    assert!(!page.contains("name=\"prompt\""), "repo không có ô prompt");

    // Lưu: thêm lệnh test, chọn cách duyệt
    let (st, _) = send(&s, post("/settings/repo/web", repo_form(&s, &root, "web", &[("test", "node --test"), ("approve", "merge")]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(last_subject(&root), "CEO sửa repo web: test, approve");
    let (_, page) = send(&s, get("/settings?tab=repo&name=web&kiem=1")).await;
    assert!(page.contains("test `node --test`, duyệt code: merge trên máy"), "Kiểm tra sau khi lưu");

    // Nhánh gốc không có → LỖI
    send(&s, post("/settings/repo/web", repo_form(&s, &root, "web", &[("base", "develop")]), true)).await;
    let (_, page) = send(&s, get("/settings?tab=repo&name=web&kiem=1")).await;
    assert!(page.contains("LỖI") && page.contains("develop"), "báo thiếu nhánh");

    // Xoá: còn task ghi repo này thì chặn
    let t1 = "projects/P-001-gioi-thieu-cong-ty/tasks/T-0001.md";
    fs::write(root.join(t1), fs::read_to_string(root.join(t1)).unwrap().replace("status: done", "status: todo\nrepo: web")).unwrap();
    s.refresh().unwrap();
    send(&s, post("/settings/repo/web/xoa", kv(&[("base", &base(&root))]), true)).await;
    assert!(s.config().unwrap().repos.contains_key("web"), "còn việc thì không xoá");
    fs::write(root.join(t1), fs::read_to_string(root.join(t1)).unwrap().replace("status: todo", "status: done")).unwrap();
    s.refresh().unwrap();
    let (st, _) = send(&s, post("/settings/repo/web/xoa", kv(&[("base", &base(&root))]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert!(!s.config().unwrap().repos.contains_key("web"));
    assert_eq!(last_subject(&root), "CEO xoá repo web");
    assert!(repo.join("a.txt").exists(), "thư mục repo không bị xoá");
}

#[tokio::test]
async fn docs_tab_saves_checks_and_refuses_other_paths() {
    let _serial = SERIAL.lock().await;
    let (_t, root, s) = setup();
    let (st, body) = send(&s, get("/settings?tab=tai-lieu")).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("agents/kiem-tra.toml") && body.contains("company/goals.md") && body.contains("+ Thêm tài liệu"));

    // Sửa 1 file .md: 1 commit, CRLF thành LF
    let rel = "company/goals.md";
    let cur = vo::frontmatter::normalize(&fs::read_to_string(root.join(rel)).unwrap());
    let new = format!("{}\n- Mục tiêu mới\n", cur.trim_end());
    let (st, _) = send(&s, post("/settings/tai-lieu", kv(&[("file", rel), ("base", &settings::hash(&cur)), ("text", &new.replace('\n', "\r\n")), ("note", "thêm mục tiêu")]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(fs::read_to_string(root.join(rel)).unwrap(), new);
    assert_eq!(last_subject(&root), format!("CEO sửa {rel}"));
    assert_eq!(git_out(&root, &["show", "--name-only", "--format=", "HEAD"]), rel);
    let (_, page) = send(&s, get(&format!("/settings?tab=tai-lieu&file={rel}"))).await;
    assert!(page.contains("Mục tiêu mới") && page.contains(&format!("CEO sửa {rel}")), "hiện nội dung và lần sửa gần nhất");
    // Base cũ → xung đột, không ghi
    let (st, page) = send(&s, post("/settings/tai-lieu", kv(&[("file", rel), ("base", &settings::hash(&cur)), ("text", "# khác\n")]), true)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("vừa đổi"));
    assert_eq!(fs::read_to_string(root.join(rel)).unwrap(), new);

    // Luật máy: sai thì không ghi, đúng thì tạo file
    let k = "agents/kiem-tra.toml";
    assert!(!root.join(k).exists());
    let bad = "[[luat]]\nma = \"K-001\"\nvai_tro = [\"nguoi-la\"]\nloai = \"so_tu\"\n";
    let (st, page) = send(&s, post("/settings/tai-lieu", kv(&[("file", k), ("base", &settings::hash("")), ("text", bad)]), true)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("Chưa lưu được") && page.contains("nguoi-la"), "báo luật sai");
    assert!(!root.join(k).exists(), "không ghi");
    let good = "[[luat]]\nma = \"K-001\"\nvai_tro = [\"marketing\"]\nloai = \"so_tu\"\nthong_bao = \"Sai số từ\"\n";
    let (st, _) = send(&s, post("/settings/tai-lieu", kv(&[("file", k), ("base", &settings::hash("")), ("text", good)]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(vo::checks::load(&root).rules.len(), 1);

    // Thêm tài liệu mới vào knowledge/ (chưa có thư mục)
    let (st, _) = send(&s, post("/settings/tai-lieu", kv(&[("new_dir", "knowledge"), ("new_name", "bang-gia")]), true)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(fs::read_to_string(root.join("knowledge/bang-gia.md")).unwrap(), "# bang-gia\n");
    assert_eq!(last_subject(&root), "CEO thêm knowledge/bang-gia.md");
    let (st, page) = send(&s, post("/settings/tai-lieu", kv(&[("new_dir", "knowledge"), ("new_name", "bang-gia")]), true)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("đã có file"));

    // Đường dẫn ngoài danh sách: từ chối, không ghi
    let vo_before = fs::read_to_string(root.join("vo.toml")).unwrap();
    let pm_before = fs::read_to_string(root.join("agents/roles/pm.md")).unwrap();
    for f in ["vo.toml", "../vo.toml", "company/../vo.toml", "agents/roles/pm.md", "knowledge/../agents/roles/pm.md"] {
        let cur = fs::read_to_string(root.join(f)).map(|t| vo::frontmatter::normalize(&t)).unwrap_or_default();
        let (st, _) = send(&s, post("/settings/tai-lieu", kv(&[("file", f), ("base", &settings::hash(&cur)), ("text", "x\n")]), true)).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{f}");
    }
    assert_eq!(fs::read_to_string(root.join("vo.toml")).unwrap(), vo_before);
    assert_eq!(fs::read_to_string(root.join("agents/roles/pm.md")).unwrap(), pm_before);
    let (_, page) = send(&s, get("/settings?tab=tai-lieu&file=vo.toml")).await;
    assert!(page.contains("name=\"file\" value=\"agents/kiem-tra.toml\""), "file lạ trên URL = mở file đầu danh sách");
    // Trang khác gửi tới: chặn
    let (st, _) = send(&s, post("/settings/tai-lieu", kv(&[("file", rel), ("base", &settings::hash(&new)), ("text", "# x\n")]), false)).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
}
