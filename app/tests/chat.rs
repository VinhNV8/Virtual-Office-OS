//! Test giao việc bằng trò chuyện (G17): web → hội thoại → lượt `/intake` (fake-claude) → bản nháp → REQ.
//! Không gọi Claude.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tower::ServiceExt;
use vo::chat::{self, State};
use vo::runner::Options;
use vo::web::AppState;

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");
const FAKE: &str = env!("CARGO_BIN_EXE_fake-claude");
const P2: &str = "projects/P-002-blog";

fn w(root: &Path, rel: &str, s: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap_or_default()
}

fn git(root: &Path, a: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(root).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap();
    assert!(o.status.success(), "git {a:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// Office mẫu + dự án P-002 có 1 task `todo` (kịch bản `task_fake`), có git. `toml`: thêm vào cuối vo.toml.
fn setup(task_fake: &str, toml: &str) -> (tempfile::TempDir, PathBuf) {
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
    w(&root, "inbox/REQ-0002.md", "---\nid: REQ-0002\ntitle: Blog\nstatus: approved\npriority: medium\nneeds_plan_approval: true\ncreated: 2026-12-03\ndeadline: \"\"\nproject: P-002\n---\n## Kết quả mong muốn\nx\n");
    w(&root, &format!("{P2}/project.md"), "---\nid: P-002\ntitle: Blog\nstatus: active\ngoal: \"x\"\ndeadline: \"\"\nbudget_tokens: 900000\nrequest: REQ-0002\n---\n## Phạm vi\n- x\n\n## Log\n- 2026-12-03 09:30 [pm] Lập kế hoạch\n");
    w(&root, &format!("{P2}/tasks/T-0002.md"), &format!(
        "---\nid: T-0002\nproject: P-002\ntitle: Viết bài\nowner: marketing\nstatus: todo\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nViết bài.\nfake: {task_fake}\n\n## Acceptance Criteria\n- [ ] 600 từ\n\n## Output\n- outputs/T-0002.md\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n"
    ));
    if !toml.is_empty() {
        w(&root, "vo.toml", &(read(&root, "vo.toml") + "\n" + toml + "\n"));
    }
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "khởi tạo"]);
    (tmp, root)
}

fn state(root: &Path) -> AppState {
    let s = AppState::new(root.to_path_buf());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    s
}

async fn send(s: &AppState, r: Request<Body>) -> (StatusCode, String, String) {
    let res = vo::web::router(s.clone()).oneshot(r).await.unwrap();
    let st = res.status();
    let loc = res.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
    let b = axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap();
    (st, loc, String::from_utf8_lossy(&b).into_owned())
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn form(kv: &[(&str, &str)]) -> String {
    kv.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&")
}

async fn post(s: &AppState, uri: &str, kv: &[(&str, &str)]) -> (StatusCode, String, String) {
    let r = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, "http://127.0.0.1:7878")
        .body(Body::from(form(kv)))
        .unwrap();
    send(s, r).await
}

async fn get(s: &AppState, uri: &str) -> (StatusCode, String, String) {
    send(s, Request::get(uri).body(Body::empty()).unwrap()).await
}

/// Chờ mọi lần chạy đang diễn ra kết thúc.
async fn idle(s: &AppState) {
    for _ in 0..600 {
        if s.active_runs().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("lần chạy không kết thúc");
}

fn last(root: &Path, id: &str) -> chat::Message {
    chat::load(root, id).unwrap().messages.last().cloned().unwrap()
}

fn git_clean(root: &Path) {
    assert_eq!(git(root, &["status", "--porcelain"]), "", "mọi file đã được commit");
}

#[tokio::test(flavor = "multi_thread")]
async fn chat_to_request_end_to_end() {
    let (_t, root) = setup("ok", "");
    let s = state(&root);

    // Tin đầu: tạo CHAT-0001, PM hỏi lại
    let (st, loc, _) = post(&s, "/chat/new", &[("text", "Làm landing page bán khoá học")]).await;
    assert_eq!((st, loc.as_str()), (StatusCode::SEE_OTHER, "/chat/CHAT-0001"));
    let (_, _, page) = get(&s, "/chat/CHAT-0001").await;
    assert!(page.contains("đang trả lời") || chat::load(&root, "CHAT-0001").unwrap().messages.len() == 2, "đang chạy thì có bong bóng PM đang trả lời");
    idle(&s).await;
    let m = last(&root, "CHAT-0001");
    assert_eq!((m.from.as_str(), m.kind.as_str()), ("pm", "tin"), "{m:?}");
    assert!(m.text.contains("(đã đọc 1 tin)") && m.run.starts_with("RUN-"), "{m:?}");
    let files = git(&root, &["show", "--name-only", "--format=%s", "HEAD"]);
    assert!(files.contains("chat/CHAT-0001.jsonl") && files.contains(&m.run), "tin PM commit cùng lần chạy: {files}");
    assert!(git(&root, &["log", "--format=%s"]).contains("ceo: trò chuyện CHAT-0001 · Làm landing page"));

    // Lần chạy chỉ đọc, không gắn MCP, không ghi Log vào file nào
    let json: serde_json::Value = serde_json::from_str(&read(&root, &format!("runs/{}-{}/{}.json", &m.run[4..8], &m.run[8..10], m.run))).unwrap();
    assert_eq!((json["command"].as_str(), json["task"].as_str(), json["agent"].as_str()), (Some("intake"), Some("CHAT-0001"), Some("pm")));
    // Hồ sơ: đội hiện có (G16), dự án đang có, yêu cầu gần đây
    let profile = read(&root, &format!("runs/{}-{}/{}.profile.md", &m.run[4..8], &m.run[8..10], m.run));
    for x in [vo::runner::TEAM_TITLE, "## Dự án đang có", "## Yêu cầu gần đây", "REQ-0002"] {
        assert!(profile.contains(x), "hồ sơ thiếu {x:?}");
    }

    // CEO trả lời, PM gửi bản nháp. Hội thoại được gửi lại đủ
    post(&s, "/chat/CHAT-0001/send", &[("text", "Cho người đi làm.\nfake: draft")]).await;
    idle(&s).await;
    let c = chat::load(&root, "CHAT-0001").unwrap();
    let d = c.last_draft().expect("có bản nháp").clone();
    assert_eq!(d.id, "CHAT-0001-04");
    assert_eq!(d.text, "Tôi hiểu anh cần 1 landing page bán khoá học.", "khối JSON không hiện trong tin");
    let (_, _, page) = get(&s, "/chat/CHAT-0001").await;
    for x in ["Bản nháp yêu cầu", "Landing page khoá học", "Tiếng Việt\nKhông bịa số liệu", "value=\"CHAT-0001-04\""] {
        assert!(page.contains(x), "trang thiếu {x:?}");
    }

    // Giao việc với tên đã sửa → REQ-0003
    let (_, _, _) = post(
        &s,
        "/chat/CHAT-0001/giao",
        &[("msg", "CHAT-0001-04"), ("title", "Landing page khoá học (CEO sửa)"), ("priority", "high"), ("outcome", "1 trang HTML"), ("constraints", "Tiếng Việt"), ("notes", ""), ("needs_plan_approval", "on")],
    )
    .await;
    let req = read(&root, "inbox/REQ-0003.md");
    assert!(req.contains("title: Landing page khoá học (CEO sửa)") && req.contains("priority: high") && req.contains("status: new"), "{req}");
    assert!(req.contains("[ceo] Giao việc qua trò chuyện CHAT-0001") && req.contains("Hội thoại: chat/CHAT-0001.jsonl"), "{req}");
    let c = chat::load(&root, "CHAT-0001").unwrap();
    assert_eq!(c.state(), State::Assigned("REQ-0003".into()));
    let head = git(&root, &["show", "--name-only", "--format=%s", "HEAD"]);
    assert!(head.starts_with("ceo: giao việc REQ-0003 qua trò chuyện CHAT-0001") && head.contains("inbox/REQ-0003.md") && head.contains("chat/CHAT-0001.jsonl"), "{head}");

    // Đã giao: không gửi tin, không giao lần nữa
    let n = c.messages.len();
    post(&s, "/chat/CHAT-0001/send", &[("text", "thêm nữa")]).await;
    post(&s, "/chat/CHAT-0001/giao", &[("msg", "CHAT-0001-04"), ("title", "x"), ("priority", "low"), ("outcome", "y")]).await;
    assert_eq!(chat::load(&root, "CHAT-0001").unwrap().messages.len(), n);
    assert!(!root.join("inbox/REQ-0004.md").exists());
    let (_, _, list) = get(&s, "/chat").await;
    assert!(list.contains("CHAT-0001") && list.contains("Đã giao") && list.contains("REQ-0003"), "{list}");
    git_clean(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_draft_is_flagged_and_stale_draft_refused() {
    let (_t, root) = setup("ok", "");
    let s = state(&root);
    post(&s, "/chat/new", &[("text", "Viết blog\nfake: baddraft")]).await;
    idle(&s).await;
    let m = last(&root, "CHAT-0001");
    assert_eq!(m.kind, "tin");
    assert!(m.draft.is_none() && m.draft_error.contains("kết quả mong muốn") && m.text.contains("Bản nháp chưa hợp lệ"), "{m:?}");

    post(&s, "/chat/CHAT-0001/send", &[("text", "Kết quả là 3 bài\nfake: draft")]).await;
    idle(&s).await;
    post(&s, "/chat/CHAT-0001/send", &[("text", "Hạn thì sao?")]).await;
    idle(&s).await;
    // PM đã trả lời tin khác: thẻ CHAT-0001-04 cũ
    assert!(chat::load(&root, "CHAT-0001").unwrap().last_draft().is_none());
    post(&s, "/chat/CHAT-0001/giao", &[("msg", "CHAT-0001-04"), ("title", "x"), ("priority", "low"), ("outcome", "y")]).await;
    assert!(!root.join("inbox/REQ-0003.md").exists(), "bản nháp cũ không giao được");
    git_clean(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_writes_are_reverted() {
    let (_t, root) = setup("ok", "");
    let s = state(&root);
    let charter = read(&root, "company/charter.md");
    post(&s, "/chat/new", &[("text", "fake: write")]).await;
    idle(&s).await;
    assert_eq!(read(&root, "company/charter.md"), charter, "file bị hoàn tác");
    let m = last(&root, "CHAT-0001");
    assert_eq!((m.from.as_str(), m.kind.as_str()), ("system", "loi"));
    assert!(m.text.contains("vi phạm") && m.text.contains("company/charter.md"), "{m:?}");

    // Agent tự ghi vào file chat: cũng bị hoàn tác (chat/ chỉ server ghi)
    post(&s, "/chat/CHAT-0001/send", &[("text", "fake: chatwrite")]).await;
    idle(&s).await;
    let c = chat::load(&root, "CHAT-0001").unwrap();
    assert!(!read(&root, "chat/CHAT-0001.jsonl").contains("giả CEO"), "{:?}", c.messages);
    assert_eq!(c.messages.last().unwrap().kind, "loi");
    assert_eq!(c.messages.len(), 4);
    git_clean(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_retry_and_close() {
    let (_t, root) = setup("ok", "");
    let s = state(&root);
    post(&s, "/chat/new", &[("text", "fake: hang")]).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (_, _, page) = get(&s, "/chat/CHAT-0001").await;
    assert!(page.contains("data-live=\"RUN-") && page.contains("/chat/CHAT-0001/stop"), "đang trả lời: có live và nút Dừng");
    assert!(!page.contains("/chat/CHAT-0001/send"), "đang trả lời thì khoá ô nhập");
    // Đang trả lời: CEO không gửi chen được
    post(&s, "/chat/CHAT-0001/send", &[("text", "chen")]).await;
    post(&s, "/chat/CHAT-0001/stop", &[]).await;
    idle(&s).await;
    let c = chat::load(&root, "CHAT-0001").unwrap();
    assert_eq!(c.messages.len(), 2, "{:?}", c.messages);
    let m = c.messages.last().unwrap();
    assert!(m.kind == "loi" && m.text.contains("CEO dừng"), "{m:?}");
    let (_, _, page) = get(&s, "/chat/CHAT-0001").await;
    assert!(page.contains("/chat/CHAT-0001/retry"), "có nút Gửi lại cho PM");

    // Thử lại: tin cuối vẫn là `fake: hang` → dừng lần nữa; rồi đóng
    post(&s, "/chat/CHAT-0001/retry", &[]).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    post(&s, "/chat/CHAT-0001/stop", &[]).await;
    idle(&s).await;
    assert_eq!(chat::load(&root, "CHAT-0001").unwrap().pm_turns(), 2);
    post(&s, "/chat/CHAT-0001/dong", &[]).await;
    assert_eq!(chat::load(&root, "CHAT-0001").unwrap().state(), State::Closed);
    git_clean(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn limits_turns_parallel_and_workers() {
    let (_t, root) = setup("slow", "[intake]\nmax_turns = 1\nparallel = 1\n");
    let s = state(&root);
    // workers = 1 đang bận task: lượt trò chuyện vẫn chạy được (không tính vào workers)
    let task_run = s.start_run("T-0002").unwrap();
    post(&s, "/chat/new", &[("text", "a\nfake: slow")]).await;
    assert_eq!(s.active_runs().len(), 2, "task + lượt trò chuyện cùng lúc");
    // parallel = 1: hội thoại thứ 2 chưa được trả lời, tin vẫn lưu
    post(&s, "/chat/new", &[("text", "b")]).await;
    assert_eq!(s.active_runs().len(), 2);
    assert_eq!(chat::load(&root, "CHAT-0002").unwrap().messages.len(), 1);
    idle(&s).await;
    // Lần chạy task không bị đổ lỗi vì file chat đổi giữa chừng
    let t = read(&root, &format!("{P2}/tasks/T-0002.md"));
    assert!(t.contains("status: review"), "{task_run}: {t}");
    // max_turns = 1: hết lượt
    assert_eq!(last(&root, "CHAT-0001").from, "pm");
    post(&s, "/chat/CHAT-0001/send", &[("text", "thêm")]).await;
    assert_eq!(chat::load(&root, "CHAT-0001").unwrap().messages.len(), 2);
    let (_, _, page) = get(&s, "/chat/CHAT-0001").await;
    assert!(page.contains("PM đã trả lời đủ 1 lượt"), "trang báo hết lượt");
    // Hội thoại 2: Gửi lại cho PM
    post(&s, "/chat/CHAT-0002/retry", &[]).await;
    idle(&s).await;
    assert_eq!(last(&root, "CHAT-0002").from, "pm");
    git_clean(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn disabled_and_cross_origin() {
    let (_t, root) = setup("ok", "[intake]\nenabled = false\n");
    let s = state(&root);
    let (st, loc, _) = get(&s, "/chat/new").await;
    assert_eq!((st, loc.as_str()), (StatusCode::SEE_OTHER, "/inbox/new"));
    let r = Request::post("/chat/new")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, "http://evil.example")
        .body(Body::from("text=x"))
        .unwrap();
    let (st, _, _) = send(&s, r).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert!(!root.join("chat").exists());
    let (st, _, _) = get(&s, "/chat/CHAT-9999").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[test]
fn recover_unfinished_turn() {
    let (_t, root) = setup("ok", "");
    let ceo = vo::ops::Ceo::new(&root);
    ceo.chat_start("Xin chào").unwrap();
    w(&root, "runs/2026-12/RUN-20261222-170000.chat", "CHAT-0001");
    w(&root, "runs/2026-12/RUN-20261222-170000.log", "{\"type\":\"system\",\"subtype\":\"init\"}\n");
    let now = chrono::NaiveDateTime::parse_from_str("2026-12-22 18:00:00", "%Y-%m-%d %H:%M:%S").unwrap();
    let r = vo::runner::recover(&root, now).unwrap();
    assert!(r.notes.iter().any(|n| n.contains("CHAT-0001")), "{:?}", r.notes);
    assert!(root.join("runs/2026-12/RUN-20261222-170000.json").exists());
    let m = last(&root, "CHAT-0001");
    assert!(m.kind == "loi" && m.text.contains("app tắt"), "{m:?}");
    assert!(r.files.contains(&"chat/CHAT-0001.jsonl".to_string()));
    // Lần sau không làm lại
    assert!(vo::runner::recover(&root, now).unwrap().notes.is_empty());
}
