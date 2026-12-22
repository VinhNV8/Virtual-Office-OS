//! Test bộ não khác Claude bằng fake-claude, không gọi CLI thật: Codex (G12.2, chế độ `exec`) và Antigravity (G12.3).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use vo::model::Level;
use vo::runner::Options;
use vo::store::Office;
use vo::web::AppState;
use vo::{git, rules};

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

fn task(id: &str, status: &str, fake: &str) -> String {
    task_of(id, "marketing", status, fake)
}

fn task_of(id: &str, owner: &str, status: &str, fake: &str) -> String {
    format!(
        "---\nid: {id}\nproject: P-002\ntitle: Viết {id}\nowner: {owner}\nstatus: {status}\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nViết bài.\nfake: {fake}\n\n## Acceptance Criteria\n- [ ] 600 từ\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n"
    )
}

/// Office mẫu, vai trò `marketing` dùng bộ não `brain`, phòng dự án bật. `tasks`: (mã, trạng thái, kịch bản fake).
fn setup_with(brain: &str, tasks: &[(&str, &str, &str)]) -> (tempfile::TempDir, PathBuf, AppState) {
    let tasks: Vec<String> = tasks.iter().map(|(id, st, fake)| task(id, st, fake)).collect();
    let brain = brain.to_string();
    setup_custom(&move |t| t.replace("[agents.marketing]\n", &format!("[agents.marketing]\nbrain = \"{brain}\"\nmodel = \"sonnet\"\n")), &tasks)
}

/// Office mẫu + dự án P-002 đang chạy, có git. `toml`: sửa vo.toml (phòng dự án luôn bật). `tasks`: nội dung các file task.
fn setup_custom(toml: &dyn Fn(String) -> String, tasks: &[String]) -> (tempfile::TempDir, PathBuf, AppState) {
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
    let toml = toml(read(&root, "vo.toml")) + "\n[room]\nenabled = true\n";
    w(&root, "vo.toml", &toml);
    w(&root, "inbox/REQ-0002.md", "---\nid: REQ-0002\ntitle: Blog\nstatus: approved\npriority: medium\nneeds_plan_approval: true\ncreated: 2026-12-03\ndeadline: \"\"\nproject: P-002\n---\n## Kết quả mong muốn\nBlog.\n");
    w(&root, &format!("{P2}/project.md"), "---\nid: P-002\ntitle: Blog\nstatus: active\ngoal: \"Blog\"\ndeadline: \"\"\nbudget_tokens: 900000\nrequest: REQ-0002\n---\n## Phạm vi\n- x\n\n## Kế hoạch\n- x\n\n## Rủi ro\n- x\n\n## Log\n- 2026-12-03 09:30 [pm] Lập kế hoạch\n");
    for t in tasks {
        let id = t.lines().find_map(|l| l.strip_prefix("id: ")).unwrap();
        w(&root, &format!("{P2}/tasks/{id}.md"), t);
    }
    let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap().status.success());
    g(&["init", "-q", "-b", "main"]);
    g(&["add", "-A"]);
    g(&["commit", "-q", "-m", "khởi tạo"]);
    let s = AppState::new(root.clone());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    assert_eq!(errors(&root), Vec::<String>::new());
    (tmp, root, s)
}

fn errors(root: &Path) -> Vec<String> {
    rules::validate(&Office::load(root)).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).collect()
}

async fn wait(s: &AppState, run: &str) {
    for _ in 0..600 {
        if s.run_handle(run).unwrap().done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{run} không kết thúc");
}

fn run_json(root: &Path, run: &str) -> serde_json::Value {
    let p = walkdir::WalkDir::new(root.join("runs")).into_iter().flatten().find(|e| e.file_name().to_string_lossy() == format!("{run}.json")).expect("có RUN json");
    serde_json::from_str(&fs::read_to_string(p.path()).unwrap()).unwrap()
}

fn status(root: &Path, id: &str) -> String {
    read(root, &format!("{P2}/tasks/{id}.md")).lines().find_map(|l| l.strip_prefix("status: ")).unwrap_or("").to_string()
}

fn first_line(root: &Path, run: &str) -> serde_json::Value {
    let log = read(root, &format!("runs/{}-{}/{run}.log", &run[4..8], &run[8..10]));
    serde_json::from_str(log.lines().next().unwrap()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_work_ok_moves_task_to_review_and_commits() {
    let (_t, root, s) = setup_with("codex", &[("T-0002", "todo", "ok")]);
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;

    assert_eq!(status(&root, "T-0002"), "review");
    assert!(root.join(format!("{P2}/outputs/T-0002.md")).exists());
    let j = run_json(&root, &run);
    assert_eq!((j["exit"].as_str(), j["brain"].as_str(), j["agent"].as_str()), (Some("ok"), Some("codex"), Some("marketing")));
    assert_eq!(j["summary"], "Đã xong T-0002.");
    assert_eq!(j["session_id"], "fake-thread");
    // input_tokens của Codex gồm cả phần đọc cache: tách ra như Claude
    assert_eq!((j["input_tokens"].as_u64(), j["cache_read_tokens"].as_u64(), j["output_tokens"].as_u64()), (Some(1010), Some(5000), Some(200)));
    assert!(j["duration_ms"].as_u64().unwrap() > 0, "Codex không báo thời gian: lấy thời gian đo được");

    // Tham số DEC-0038: sandbox, không hỏi duyệt, prompt qua stdin, không truyền model của Claude, không gắn phòng
    let init = first_line(&root, &run);
    let args: Vec<&str> = init["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    assert_eq!(args[..5], ["exec", "--json", "--sandbox", "workspace-write", "--skip-git-repo-check"]);
    assert!(args.contains(&"approval_policy=\"never\""), "{args:?}");
    assert_eq!(args.last(), Some(&"-"));
    assert!(!args.iter().any(|a| a.starts_with("model=") || a.contains("mcp")), "{args:?}");
    assert!(j.get("model").is_none(), "G11 1.6: Codex không báo model, vai trò chỉ có model của Claude: bỏ trường {j}");
    // Prompt mang theo luật chung (CLAUDE.md) và hồ sơ nhân viên
    assert!(init["prompt_head"].as_str().unwrap().starts_with("# Quy ước của công ty (CLAUDE.md)\n\n# Virtual Office"), "{init}");
    assert!(fs::canonicalize(init["cwd"].as_str().unwrap()).unwrap() == fs::canonicalize(&root).unwrap());
    assert!(!walkdir::WalkDir::new(root.join("runs")).into_iter().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".mcp.json")), "Codex chưa gắn phòng dự án");
    let profile = walkdir::WalkDir::new(root.join("runs")).into_iter().flatten().find(|e| e.file_name().to_string_lossy() == format!("{run}.profile.md")).unwrap();
    assert!(!fs::read_to_string(profile.path()).unwrap().contains("room_post"), "hồ sơ không dặn dùng phòng");

    let ev = s.run_handle(&run).unwrap().events.lock().unwrap().clone();
    assert!(ev.iter().any(|e| e.kind == "tool" && e.text.starts_with("Sửa file update ")), "{ev:?}");
    assert!(ev.iter().any(|e| e.kind == "text" && e.text == "Đã xong T-0002."), "{ev:?}");
    assert!(ev.iter().any(|e| e.kind == "result" && e.text == "Kết thúc: ok · 6010 token vào · 200 token ra"), "{ev:?}");
    let head = git::log_oneline(&root, 1).unwrap()[0].clone();
    assert!(head.starts_with(&format!("{run} T-0002 marketing: Đã xong T-0002")), "{head}");
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_writing_outside_scope_is_reverted_and_blocked() {
    // Codex không có --allowedTools: guard.rs là chốt chặn (DEC-0038)
    let (_t, root, s) = setup_with("codex", &[("T-0002", "todo", "outside")]);
    let charter = read(&root, "company/charter.md");
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;
    assert_eq!(read(&root, "company/charter.md"), charter, "file ngoài phạm vi được hoàn tác");
    assert_eq!(status(&root, "T-0002"), "blocked");
    let j = run_json(&root, &run);
    assert!(j["violations"][0].as_str().unwrap().contains("company/charter.md"), "{j}");
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_ratelimit_crash_budget() {
    let (_t, root, s) = setup_with("codex", &[("T-0002", "todo", "ratelimit"), ("T-0003", "todo", "crash"), ("T-0004", "todo", "budget")]);
    let mut out = vec![];
    for id in ["T-0002", "T-0003", "T-0004"] {
        let run = s.start_run(id).unwrap();
        wait(&s, &run).await;
        let j = run_json(&root, &run);
        out.push((id, j["exit"].as_str().unwrap().to_string(), status(&root, id), j["output_tokens"].as_u64().unwrap()));
    }
    assert_eq!(
        out,
        [("T-0002", "rate_limited".into(), "todo".into(), 0), ("T-0003", "error".into(), "blocked".into(), 0), ("T-0004", "killed".into(), "blocked".into(), 400_000)]
    );
    let t2 = read(&root, &format!("{P2}/tasks/T-0002.md"));
    assert!(t2.contains("Hết lượt gói Codex, trả về Cần làm: You've hit your usage limit"), "{t2}");
    assert!(read(&root, &format!("{P2}/tasks/T-0004.md")).contains("ngân sách"));
    assert_eq!(errors(&root), Vec::<String>::new());
}

// ---------- Antigravity (G12.3) ----------

#[tokio::test(flavor = "multi_thread")]
async fn antigravity_work_ok_moves_task_to_review_and_commits() {
    let (_t, root, s) = setup_with("antigravity", &[("T-0002", "todo", "ok")]);
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;

    assert_eq!(status(&root, "T-0002"), "review", "{}", read(&root, &format!("{P2}/tasks/T-0002.md")));
    assert!(root.join(format!("{P2}/outputs/T-0002.md")).exists());
    let j = run_json(&root, &run);
    assert_eq!((j["exit"].as_str(), j["brain"].as_str(), j["agent"].as_str()), (Some("ok"), Some("antigravity"), Some("marketing")));
    assert_eq!((j["summary"].as_str(), j["session_id"].as_str(), j["num_turns"].as_u64(), j["duration_ms"].as_u64()), (Some("Đã xong T-0002."), Some("fake-conv"), Some(4), Some(1200)));
    // total_tokens = vào + ra + suy nghĩ: token vào đã gồm cache, tách ra; suy nghĩ tính vào token ra
    assert_eq!((j["input_tokens"].as_u64(), j["cache_read_tokens"].as_u64(), j["output_tokens"].as_u64()), (Some(1010), Some(5000), Some(200)));
    // Lệnh bị bỏ qua chỉ báo ở stderr: vẫn ghi vào RUN json để CEO thấy
    let denied = j["denied_tools"].as_array().unwrap();
    assert!(denied.iter().any(|d| d.as_str().unwrap().contains("command(date)")), "{j}");

    // Tham số DEC-0042: prompt qua stdin dạng JSON, accept-edits, không truyền model của Claude, không bỏ qua quyền, không gắn phòng
    let init = first_line(&root, &run);
    let args: Vec<&str> = init["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    for a in ["-p", "--input-format", "stream-json", "--output-format", "--mode", "accept-edits"] {
        assert!(args.contains(&a), "thiếu {a}: {args:?}");
    }
    assert!(!args.iter().any(|a| *a == "--model" || a.contains("skip-permissions") || a.contains("mcp")), "{args:?}");
    assert_eq!(init["stdin_is_json"], true);
    assert!(init["prompt_head"].as_str().unwrap().starts_with("# Quy ước của công ty (CLAUDE.md)\n\n# Virtual Office"), "{init}");
    assert!(!walkdir::WalkDir::new(root.join("runs")).into_iter().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".mcp.json")));

    let ev = s.run_handle(&run).unwrap().events.lock().unwrap().clone();
    assert!(ev.iter().any(|e| e.kind == "info" && e.text.starts_with("Khởi động · antigravity")), "{ev:?}");
    assert!(ev.iter().any(|e| e.kind == "tool" && e.text == format!("write_to_file {P2}/outputs/T-0002.md")), "{ev:?}");
    assert!(ev.iter().any(|e| e.kind == "text" && e.text == "Đang làm T-0002 (ok)"), "{ev:?}");
    assert!(ev.iter().any(|e| e.kind == "result" && e.text.starts_with("Kết thúc: ok · 4 lượt")), "{ev:?}");
    let head = git::log_oneline(&root, 1).unwrap()[0].clone();
    assert!(head.starts_with(&format!("{run} T-0002 marketing: Đã xong T-0002")), "{head}");
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn antigravity_writing_outside_scope_is_reverted_and_blocked() {
    let (_t, root, s) = setup_with("antigravity", &[("T-0002", "todo", "outside")]);
    let charter = read(&root, "company/charter.md");
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;
    assert_eq!(read(&root, "company/charter.md"), charter, "file ngoài phạm vi được hoàn tác");
    assert_eq!(status(&root, "T-0002"), "blocked");
    assert!(run_json(&root, &run)["violations"][0].as_str().unwrap().contains("company/charter.md"));
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn antigravity_ratelimit_crash_budget() {
    let (_t, root, s) = setup_with("antigravity", &[("T-0002", "todo", "ratelimit"), ("T-0003", "todo", "crash"), ("T-0004", "todo", "budget")]);
    let mut out = vec![];
    for id in ["T-0002", "T-0003", "T-0004"] {
        let run = s.start_run(id).unwrap();
        wait(&s, &run).await;
        let j = run_json(&root, &run);
        out.push((id, j["exit"].as_str().unwrap().to_string(), status(&root, id), j["output_tokens"].as_u64().unwrap()));
    }
    assert_eq!(
        out,
        [("T-0002", "rate_limited".into(), "todo".into(), 0), ("T-0003", "error".into(), "blocked".into(), 0), ("T-0004", "killed".into(), "blocked".into(), 400_020)]
    );
    let t2 = read(&root, &format!("{P2}/tasks/T-0002.md"));
    assert!(t2.contains("Hết lượt gói Antigravity, trả về Cần làm: RESOURCE_EXHAUSTED"), "{t2}");
    assert!(read(&root, &format!("{P2}/tasks/T-0004.md")).contains("ngân sách"));
    assert_eq!(errors(&root), Vec::<String>::new());
}

// ---------- Giới hạn gói theo từng bộ não, bộ não dự phòng (G12.4) ----------

/// Trang web (G12.4 UI)
async fn page(s: &AppState, uri: &str) -> String {
    use tower::ServiceExt;
    let res = vo::web::router(s.clone()).oneshot(axum::http::Request::get(uri).body(axum::body::Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), axum::http::StatusCode::OK, "{uri}");
    String::from_utf8_lossy(&axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap()).into_owned()
}

fn limited(s: &AppState, b: vo::brain::Brain) -> bool {
    s.0.auto.lock().unwrap().limits.get(&b).is_some_and(|l| l.active(vo::runner::now()))
}

#[tokio::test(flavor = "multi_thread")]
async fn limited_claude_falls_back_to_codex() {
    let toml = |t: String| t.replace("[agents.marketing]\n", "[agents.marketing]\nbrain = \"claude\"\nfallback = \"codex\"\nmodel = \"sonnet\"\n");
    let (_t, root, s) = setup_custom(&toml, &[task("T-0002", "todo", "ratelimit-claude")]);
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;
    assert_eq!((run_json(&root, &run)["exit"].as_str(), status(&root, "T-0002").as_str()), (Some("rate_limited"), "todo"));
    {
        let a = s.0.auto.lock().unwrap();
        assert!(a.until.is_none(), "còn bộ não dự phòng: Dispatcher không dừng cả: {a:?}");
        assert!(a.last.starts_with("Bị giới hạn gói Claude: việc dùng Claude chờ 30 phút"), "{}", a.last);
    }
    assert!(limited(&s, vo::brain::Brain::Claude) && !limited(&s, vo::brain::Brain::Codex));

    // Trang web: Nhân viên hiện bộ não và bộ não dự phòng, hàng đợi nói việc sẽ chạy bằng Codex
    let ag = page(&s, "/agents?name=marketing").await;
    assert!(ag.contains("<dt>Bộ não</dt><dd>Claude · hết lượt gói tới ") && ag.contains("<dt>Bộ não dự phòng</dt><dd>Codex\n"), "{ag}");
    let dash = page(&s, "/").await;
    assert!(dash.contains("chạy bằng Codex (dự phòng)") && !dash.contains("Chờ: Claude hết lượt gói"), "{dash}");

    // Dispatcher giao lại T-0002, lần này bằng Codex, không dùng model của Claude
    let ids = s.tick_all();
    assert_eq!(ids.len(), 1, "{}", s.0.auto.lock().unwrap().last);
    wait(&s, &ids[0]).await;
    let j = run_json(&root, &ids[0]);
    assert_eq!((j["brain"].as_str(), j["exit"].as_str()), (Some("codex"), Some("ok")), "{j}");
    assert_eq!(status(&root, "T-0002"), "review");
    let args = first_line(&root, &ids[0])["args"].to_string();
    assert!(args.contains("\"exec\"") && !args.contains("model="), "{args}");
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn limited_brain_waits_while_other_brains_keep_running() {
    // marketing chỉ dùng Claude, engineering dùng Codex
    let toml = |t: String| t.replace("[agents.engineering]\n", "[agents.engineering]\nbrain = \"codex\"\n");
    let (_t, root, s) = setup_custom(&toml, &[task("T-0002", "todo", "ratelimit"), task_of("T-0003", "engineering", "todo", "ok")]);
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;
    assert!(s.0.auto.lock().unwrap().until.is_none(), "engineering vẫn chạy được bằng Codex");

    let ids = s.tick_all();
    assert_eq!(ids.len(), 1, "{}", s.0.auto.lock().unwrap().last);
    wait(&s, &ids[0]).await;
    let j = run_json(&root, &ids[0]);
    assert_eq!((j["task"].as_str(), j["brain"].as_str(), j["exit"].as_str()), (Some("T-0003"), Some("codex"), Some("ok")));
    assert_eq!(status(&root, "T-0002"), "todo", "việc dùng Claude vẫn chờ");

    // Còn lại toàn việc dùng Claude (T-0002, Reviewer duyệt T-0003): không giao, nói rõ lý do
    assert!(s.tick_all().is_empty());
    let last = s.0.auto.lock().unwrap().last.clone();
    assert!(last.contains("Chờ hết giới hạn gói: ") && last.contains("T-0002 (Claude hết lượt gói tới "), "{last}");
    // Trang web: hàng đợi ghi lý do chờ từng việc; vai trò không có dự phòng thì nói rõ; Codex không lọc công cụ
    let dash = page(&s, "/").await;
    assert!(dash.contains("Chờ: Claude hết lượt gói tới "), "{dash}");
    let ag = page(&s, "/agents?name=marketing").await;
    assert!(ag.contains("<dd>Không có: bộ não chính hết lượt gói thì việc chờ"), "{ag}");
    let eng = page(&s, "/agents?name=engineering").await;
    assert!(eng.contains("<dt>Bộ não</dt><dd>Codex</dd>") && eng.contains("Codex không lọc theo danh sách này"), "{eng}");
    let office = page(&s, "/office").await;
    assert!(office.contains("Claude hết lượt gói tới "), "Văn phòng cũng thấy lý do: {office}");

    // CEO bấm Chạy tiếp: bỏ mọi giới hạn
    s.set_paused(false).unwrap();
    assert!(!limited(&s, vo::brain::Brain::Claude));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_claude_pauses_whole_dispatcher_like_before() {
    let (_t, _root, s) = setup_custom(&|t| t, &[task("T-0002", "todo", "ratelimit"), task("T-0003", "todo", "ok")]);
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;
    let a = s.0.auto.lock().unwrap().clone();
    assert!(a.until.is_some() && a.last.starts_with("Bị giới hạn gói Claude: tạm dừng 30 phút, tự chạy lại lúc "), "{a:?}");
    assert!(s.tick_all().is_empty());
}

#[test]
fn pick_brain_rules() {
    use vo::brain::Brain;
    use vo::runner::Cmd;
    use vo::web::{Limit, pick_brain};
    let now = vo::runner::now();
    let cfg = vo::config::Config::parse(&fs::read_to_string(format!("{SAMPLE}/vo.toml")).unwrap()).unwrap();
    let base = "enabled = true\nweekly_tokens = 1\nallowed_tools = []\nwrite = []\n";
    let role = |extra: &str| -> vo::config::AgentCfg { toml::from_str(&format!("{base}{extra}")).unwrap() };
    let mut limits = std::collections::BTreeMap::new();
    assert_eq!(pick_brain(&cfg, &limits, &role("fallback = \"codex\"\n"), Cmd::Work, now), Ok(Brain::Claude));
    limits.insert(Brain::Claude, Limit { until: Some(now + chrono::Duration::minutes(30)), strikes: 1, limited_at: Some(now) });
    assert_eq!(pick_brain(&cfg, &limits, &role("fallback = \"codex\"\n"), Cmd::Work, now), Ok(Brain::Codex));
    assert!(pick_brain(&cfg, &limits, &role(""), Cmd::Work, now).is_err_and(|e| e.starts_with("Claude hết lượt gói tới ")));
    // Lượt trả lời trong phòng dự án: Codex chưa làm được
    assert!(pick_brain(&cfg, &limits, &role("fallback = \"codex\"\n"), Cmd::Reply, now).is_err_and(|e| e.contains("chưa trả lời được trong phòng dự án")));
    // Giới hạn đã hết giờ: dùng lại bộ não chính
    limits.insert(Brain::Claude, Limit { until: Some(now - chrono::Duration::minutes(1)), strikes: 1, limited_at: None });
    assert_eq!(pick_brain(&cfg, &limits, &role("fallback = \"codex\"\n"), Cmd::Work, now), Ok(Brain::Claude));
}
