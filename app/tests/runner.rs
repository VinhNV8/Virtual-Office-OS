//! Test Runner (G5) hoàn toàn bằng fake-claude: không gọi Claude thật, không tốn quota.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tower::ServiceExt;
use vo::model::Level;
use vo::runner::Options;
use vo::store::Office;
use vo::web::{AppState, router};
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

fn task(id: &str, status: &str, deps: &str, fake: &str) -> String {
    format!(
        "---\nid: {id}\nproject: P-002\ntitle: Viết {id}\nowner: marketing\nstatus: {status}\npriority: medium\ndepends_on: {deps}\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nViết bài.\nfake: {fake}\n\n## Acceptance Criteria\n- [ ] 600 từ\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n"
    )
}

/// Office mẫu + dự án P-002 đang chạy, có git. `tasks`: (mã, trạng thái, depends_on, kịch bản fake).
fn setup(tasks: &[(&str, &str, &str, &str)], project_status: &str) -> (tempfile::TempDir, PathBuf, AppState) {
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
    w(&root, &format!("{P2}/project.md"), &format!("---\nid: P-002\ntitle: Blog\nstatus: {project_status}\ngoal: \"Blog\"\ndeadline: \"\"\nbudget_tokens: 900000\nrequest: REQ-0002\n---\n## Phạm vi\n- x\n\n## Kế hoạch\n- x\n\n## Rủi ro\n- x\n\n## Log\n- 2026-12-03 09:30 [pm] Lập kế hoạch\n"));
    for (id, st, deps, fake) in tasks {
        w(&root, &format!("{P2}/tasks/{id}.md"), &task(id, st, deps, fake));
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

#[tokio::test(flavor = "multi_thread")]
async fn work_ok_moves_task_to_review_and_commits() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "[]", "ok")], "active");
    let run = s.start_run("T-0002").unwrap();
    assert!(s.start_run("T-0002").is_err(), "mỗi lúc 1 lần chạy");
    wait(&s, &run).await;

    assert_eq!(status(&root, "T-0002"), "review");
    let t = read(&root, &format!("{P2}/tasks/T-0002.md"));
    assert!(t.contains(&format!("[dispatcher] Giao cho marketing ({run})")), "{t}");
    assert!(t.contains(&format!("[marketing] Xong, chờ review ({run})")));
    assert!(root.join(format!("{P2}/outputs/T-0002.md")).exists());

    let j = run_json(&root, &run);
    assert_eq!((j["exit"].as_str(), j["task"].as_str(), j["agent"].as_str()), (Some("ok"), Some("T-0002"), Some("marketing")));
    assert_eq!(j["cache_creation_tokens"], 1000);
    assert_eq!(j["model"], "fake", "G11 1.6: model lấy từ dòng system/init");
    assert_eq!(j["violations"].as_array().unwrap().len(), 0);

    // Tham số đúng DEC-0015, prompt đi qua stdin, cwd = office/
    let log = read(&root, &format!("runs/{}/{run}.log", &format!("{}-{}", &run[4..8], &run[8..10])));
    let init: serde_json::Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
    let args: Vec<&str> = init["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    for a in ["-p", "stream-json", "--verbose", "--strict-mcp-config", "dontAsk", "Read,Glob,Grep,Write,Edit,Bash", "--max-turns"] {
        assert!(args.contains(&a), "thiếu {a}: {args:?}");
    }
    assert!(args.iter().any(|a| a.contains("Bash(date:*)")));
    assert!(init["prompt_len"].as_u64().unwrap() > 100);
    assert!(fs::canonicalize(init["cwd"].as_str().unwrap()).unwrap() == fs::canonicalize(&root).unwrap());

    let ev = s.run_handle(&run).unwrap().events.lock().unwrap().clone();
    assert!(ev.iter().any(|e| e.kind == "tool" && e.text.starts_with("Write ")), "{ev:?}");
    let head = git::log_oneline(&root, 1).unwrap()[0].clone();
    assert!(head.starts_with(&format!("{run} T-0002 marketing: Đã xong T-0002")), "{head}");
    let st = Command::new("git").arg("-C").arg(&root).args(["status", "--porcelain"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&st.stdout), "", "mọi file của lần chạy đã được commit");
    // G11 1.7: commit có task, output, RUN json; log thô (.log, .profile.md) chỉ nằm trên đĩa
    let show = Command::new("git").arg("-C").arg(&root).args(["show", "--name-only", "--format=", "HEAD"]).output().unwrap();
    let files = String::from_utf8_lossy(&show.stdout).to_string();
    assert!(files.contains(&format!("{run}.json")) && files.contains("tasks/T-0002.md") && files.contains("outputs/T-0002.md"), "{files}");
    assert!(!files.contains(".log") && !files.contains(".profile.md") && !files.contains(".stderr"), "{files}");
    assert!(!log.is_empty());
    assert_eq!(errors(&root), Vec::<String>::new());
    assert!(s.active_runs().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn raw_logs_committed_when_enabled() {
    // G11 1.7: [backup] include_raw_logs = true và .gitignore không bỏ qua thì commit .log như trước
    let (_t, root, s) = setup(&[("T-0002", "todo", "[]", "ok")], "active");
    let toml = format!("{}\n[backup]\ninclude_raw_logs = true\n", read(&root, "vo.toml"));
    w(&root, "vo.toml", &toml);
    w(&root, ".gitignore", ".vo/\n");
    let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap().status.success());
    g(&["commit", "-q", "-am", "bật log thô"]);
    s.refresh().unwrap();
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;
    let show = Command::new("git").arg("-C").arg(&root).args(["show", "--name-only", "--format=", "HEAD"]).output().unwrap();
    let files = String::from_utf8_lossy(&show.stdout).to_string();
    assert!(files.contains(&format!("{run}.log")) && files.contains(&format!("{run}.json")), "{files}");

    // Bật include_raw_logs mà .gitignore vẫn bỏ qua .log: không lỗi `git add`, chỉ bỏ file bị ignore
    w(&root, ".gitignore", ".vo/\nruns/**/RUN-*.log\n");
    g(&["commit", "-q", "-am", "ignore log"]);
    w(&root, &format!("{P2}/tasks/T-0003.md"), &task("T-0003", "todo", "[]", "ok"));
    g(&["add", "-A"]);
    g(&["commit", "-q", "-m", "T-0003"]);
    s.refresh().unwrap();
    let run = s.start_run("T-0003").unwrap();
    wait(&s, &run).await;
    let head = git::log_oneline(&root, 1).unwrap()[0].clone();
    let note = format!("{:?}", s.run_handle(&run).unwrap().outcome.lock().unwrap().as_ref().map(|r| r.as_ref().map(|o| o.note.clone())));
    assert!(head.starts_with(&format!("{run} T-0003")), "vẫn commit được: {head} {note}");
    let st = Command::new("git").arg("-C").arg(&root).args(["status", "--porcelain"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&st.stdout), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn writing_outside_scope_is_reverted_and_blocked() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "[]", "outside")], "active");
    let charter = read(&root, "company/charter.md");
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;
    assert_eq!(read(&root, "company/charter.md"), charter, "file ngoài phạm vi được hoàn tác");
    assert!(!root.join(format!("{P2}/outputs/T-0002.md")).exists(), "mọi thay đổi của lần chạy bị hoàn tác");
    assert_eq!(status(&root, "T-0002"), "blocked");
    let t = read(&root, &format!("{P2}/tasks/T-0002.md"));
    assert!(t.contains("Agent vi phạm quy trình") && t.contains("ghi ngoài phạm vi: sửa company/charter.md"), "{t}");
    let j = run_json(&root, &run);
    assert!(j["violations"][0].as_str().unwrap().contains("company/charter.md"));
    let kept = walkdir::WalkDir::new(root.join("runs")).into_iter().flatten().any(|e| e.path().to_string_lossy().replace('\\', "/").ends_with(".reverted/company/charter.md"));
    assert!(kept, "giữ bản của agent để CEO xem");
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_status_change_is_reverted() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "[]", "badstatus")], "active");
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;
    assert_eq!(status(&root, "T-0002"), "blocked");
    assert!(read(&root, &format!("{P2}/tasks/T-0002.md")).contains("`doing` → `done` không đúng luật"));
}

fn alive(pid: u64) -> bool {
    if cfg!(windows) {
        let o = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).contains(&pid.to_string())
    } else {
        Command::new("kill").args(["-0", &pid.to_string()]).status().map(|s| s.success()).unwrap_or(false)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_kills_whole_process_tree() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "[]", "hang")], "active");
    let run = s.start_run("T-0002").unwrap();
    let month = format!("runs/{}-{}", &run[4..8], &run[8..10]);
    let mut pids = None;
    for _ in 0..200 {
        let log = read(&root, &format!("{month}/{run}.log"));
        if let Some(l) = log.lines().find(|l| l.contains("child_pid")) {
            let v: serde_json::Value = serde_json::from_str(l).unwrap();
            pids = Some((v["pid"].as_u64().unwrap(), v["child_pid"].as_u64().unwrap()));
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (pid, child) = pids.expect("fake-claude đã sinh tiến trình con");
    assert!(alive(pid) && alive(child));
    assert!(s.stop_run(&run));
    wait(&s, &run).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!alive(pid), "tiến trình claude đã chết");
    assert!(!alive(child), "tiến trình con cũng chết");
    assert_eq!(run_json(&root, &run)["exit"], "killed");
    assert_eq!(status(&root, "T-0002"), "blocked");
    assert!(read(&root, &format!("{P2}/tasks/T-0002.md")).contains("CEO dừng lần chạy"));
}

#[tokio::test(flavor = "multi_thread")]
async fn timeout_ratelimit_crash_leave() {
    let (_t, root, s) = setup(
        &[("T-0002", "todo", "[]", "hang"), ("T-0003", "todo", "[]", "ratelimit"), ("T-0004", "todo", "[]", "crash"), ("T-0005", "todo", "[]", "leave")],
        "active",
    );
    s.0.run_opts.lock().unwrap().timeout = Some(Duration::from_secs(2));
    let mut out = vec![];
    for id in ["T-0002", "T-0003", "T-0004", "T-0005"] {
        let run = s.start_run(id).unwrap();
        wait(&s, &run).await;
        out.push((id, run_json(&root, &run)["exit"].as_str().unwrap().to_string(), status(&root, id)));
    }
    assert_eq!(
        out,
        [
            ("T-0002", "timeout".into(), "blocked".into()),
            ("T-0003", "rate_limited".into(), "todo".into()),
            ("T-0004", "error".into(), "blocked".into()),
            ("T-0005", "ok".into(), "blocked".into()),
        ]
    );
    assert!(read(&root, &format!("{P2}/tasks/T-0005.md")).contains("không chuyển task sang review"));
    assert!(read(&root, &format!("{P2}/tasks/T-0003.md")).contains("Hết lượt gói"));
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn review_and_plan_runs() {
    let (_t, root, s) = setup(&[("T-0002", "review", "[]", "ok")], "active");
    let run = s.start_run("T-0002").unwrap();
    wait(&s, &run).await;
    assert_eq!(status(&root, "T-0002"), "done");
    assert_eq!(run_json(&root, &run)["agent"], "reviewer");

    w(&root, "inbox/REQ-0003.md", "---\nid: REQ-0003\ntitle: FAQ\nstatus: new\npriority: low\nneeds_plan_approval: true\ncreated: 2026-12-03\ndeadline: \"\"\nproject: \"\"\n---\n## Kết quả mong muốn\nFAQ.\n");
    let run = s.start_run("REQ-0003").unwrap();
    wait(&s, &run).await;
    assert!(read(&root, "inbox/REQ-0003.md").contains("status: awaiting_approval"));
    assert_eq!(run_json(&root, &run)["agent"], "pm");
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_when_not_ready() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "[]", "ok"), ("T-0003", "todo", "[T-0002]", "ok"), ("T-0004", "done", "[]", "ok")], "proposed");
    let e = |id: &str| s.start_run(id).unwrap_err().to_string();
    assert!(e("T-0002").contains("chưa ở trạng thái Đang chạy"));
    assert!(e("T-0003").contains("còn chờ T-0002"));
    assert!(e("T-0004").contains("không có gì để chạy"));
    assert!(e("REQ-0002").contains("PM chỉ lập kế hoạch"));
    assert_eq!(status(&root, "T-0002"), "todo", "từ chối thì không ghi gì");

    // Hết ngân sách task: 1 lần chạy cũ đã dùng hết
    let p = root.join(format!("{P2}/project.md"));
    fs::write(&p, fs::read_to_string(&p).unwrap().replace("status: proposed", "status: active")).unwrap();
    w(&root, "runs/2026-12/RUN-20261203-100000.json", r#"{"id":"RUN-20261203-100000","task":"T-0002","agent":"marketing","started":"2026-12-03T10:00:00","input_tokens":100000,"cache_creation_tokens":150000,"cache_read_tokens":9000000,"output_tokens":60000,"exit":"ok","summary":""}"#);
    assert!(e("T-0002").contains("đã dùng 310000 / 300000"), "cache đọc không tính: {}", e("T-0002"));
}

#[tokio::test(flavor = "multi_thread")]
async fn web_run_button_live_page_and_stop() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "[]", "hang")], "active");
    let app = || router(s.clone());
    let (_, body) = get(app(), "/tasks/T-0002").await;
    assert!(body.contains("action=\"/tasks/T-0002/run\"") && body.contains("Giao Marketing làm"));

    let res = app()
        .oneshot(Request::post("/tasks/T-0002/run").header(header::ORIGIN, "http://evil.example").header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // G11 1.4: thiếu Origin → từ chối; form của chính trang thì có Origin
    let res = app().oneshot(Request::post("/tasks/T-0002/run").header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = app()
        .oneshot(Request::post("/tasks/T-0002/run").header(header::ORIGIN, "http://127.0.0.1:7878").header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let loc = res.headers()[header::LOCATION].to_str().unwrap().to_string();
    let run = loc.trim_start_matches("/runs/").to_string();
    let (st, body) = get(app(), &loc).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("data-live=") && body.contains("/stop"), "màn live có nút Dừng");
    let (_, body) = get(app(), "/").await;
    assert!(body.contains(&run) && body.contains("Đang chạy"), "sidebar báo đang chạy");
    let (_, body) = get(app(), "/tasks/T-0002").await;
    assert!(body.contains("Nhân viên AI đang làm việc này"));

    tokio::time::sleep(Duration::from_millis(500)).await;
    let (_, api) = get(app(), &format!("/api/runs/{run}?after=0")).await;
    let v: serde_json::Value = serde_json::from_str(&api).unwrap();
    assert_eq!(v["done"], false);
    assert!(v["events"].as_array().unwrap().iter().any(|e| e["text"].as_str().unwrap().starts_with("Bắt đầu /work T-0002")));

    let res = app().oneshot(Request::post(format!("/runs/{run}/stop")).header(header::ORIGIN, "http://localhost:7878").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    wait(&s, &run).await;
    let (_, body) = get(app(), &loc).await;
    assert!(!body.contains("data-live=") && body.contains("Bị dừng"), "xong thì hiện kết quả");
    let (_, body) = get(app(), "/runs").await;
    assert!(body.contains(&format!("href=\"/runs/{run}\"")));
    assert_eq!(status(&root, "T-0002"), "blocked");
}

async fn get(app: axum::Router, uri: &str) -> (StatusCode, String) {
    let res = app.oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
    let st = res.status();
    let b = axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap();
    (st, String::from_utf8_lossy(&b).into_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn work_profile_has_handoffs_of_dependencies() {
    // G9.1: hồ sơ /work có Bàn giao của các task trong depends_on; task cũ chưa có Bàn giao thì có dòng Log cuối của người làm
    let (_t, root, s) = setup(&[("T-0010", "done", "[]", "ok"), ("T-0011", "done", "[]", "ok"), ("T-0012", "todo", "[T-0010, T-0011]", "ok")], "active");
    let p10 = format!("{P2}/tasks/T-0010.md");
    let t10 = read(&root, &p10).replace(
        "## Log\n",
        "## Bàn giao\n- Kết quả: outputs/T-0010.md\n- Lưu ý cho người làm tiếp: LƯU-Ý-BÀN-GIAO\n\n## Review\n### Lần 1 · 2026-12-03 10:41\n- [Đạt] a\n- [Không đạt] b\n### Lần 2 · 2026-12-04 09:00\n- [Đạt] a\n- [Đạt] b\n\n## Log\n",
    );
    w(&root, &p10, &t10);
    let p11 = format!("{P2}/tasks/T-0011.md");
    w(&root, &p11, &(read(&root, &p11) + "- 2026-12-03 11:00 [marketing] Xong T-0011, chờ review\n"));
    s.refresh().unwrap();
    assert_eq!(errors(&root), Vec::<String>::new());

    let o = Office::load(&root);
    let t = |id: &str| o.tasks.iter().find(|t| t.id == id).unwrap().clone();
    assert!(vo::runner::handoffs(&o, &t("T-0010")).is_none(), "không có depends_on thì không có phần Bàn giao");

    let run = s.start_run("T-0012").unwrap();
    let spec = s.run_handle(&run).unwrap().spec.clone();
    let i = spec.args.iter().position(|a| a == "--append-system-prompt-file").unwrap();
    let profile = fs::read_to_string(&spec.args[i + 1]).unwrap();
    for want in [
        "## Bàn giao từ các task trước",
        "### T-0010 · Viết T-0010 · marketing · done",
        "Output: outputs/T-0010.md",
        "LƯU-Ý-BÀN-GIAO",
        "Review gần nhất: Lần 2 · 2026-12-04 09:00: Đạt 2, Không đạt 0",
        "### T-0011 · Viết T-0011 · marketing · done",
        "(Chưa có mục Bàn giao. Đọc file Output.)",
        "Log cuối của marketing: 2026-12-03 11:00 Xong T-0011, chờ review",
    ] {
        assert!(profile.contains(want), "thiếu `{want}` trong hồ sơ:\n{profile}");
    }
    // Phần Bàn giao chỉ có trong hồ sơ của /work, nằm sau hồ sơ vai trò
    assert!(profile.find("## Vai trò của bạn").unwrap() < profile.find("## Bàn giao từ các task trước").unwrap());
    wait(&s, &run).await;
    assert_eq!(status(&root, "T-0012"), "review");
}

#[test]
fn long_handoff_is_clipped_at_line_boundary() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for e in walkdir::WalkDir::new(SAMPLE).into_iter().flatten() {
        let dst = root.join(e.path().strip_prefix(SAMPLE).unwrap());
        if e.file_type().is_dir() {
            fs::create_dir_all(&dst).unwrap();
        } else {
            fs::copy(e.path(), &dst).unwrap();
        }
    }
    w(root, "inbox/REQ-0002.md", "---\nid: REQ-0002\ntitle: Blog\nstatus: approved\npriority: medium\nneeds_plan_approval: true\ncreated: 2026-12-03\ndeadline: \"\"\nproject: P-002\n---\n## Kết quả mong muốn\nBlog.\n");
    w(root, &format!("{P2}/project.md"), "---\nid: P-002\ntitle: Blog\nstatus: active\ngoal: \"Blog\"\ndeadline: \"\"\nbudget_tokens: 900000\nrequest: REQ-0002\n---\n## Log\n- 2026-12-03 09:30 [pm] Lập kế hoạch\n");
    let long: String = (1..=200).map(|i| format!("- dòng bàn giao số {i:03}\n")).collect();
    w(root, &format!("{P2}/tasks/T-0010.md"), &task("T-0010", "done", "[]", "ok").replace("## Log\n", &format!("## Bàn giao\n{long}\n## Log\n")));
    w(root, &format!("{P2}/tasks/T-0012.md"), &task("T-0012", "todo", "[T-0010]", "ok"));
    let o = Office::load(root);
    let t = o.tasks.iter().find(|t| t.id == "T-0012").unwrap();
    let h = vo::runner::handoffs(&o, t).unwrap();
    let body = h.split("### T-0010").nth(1).unwrap();
    assert!(body.contains("- dòng bàn giao số 001\n") && !body.contains("số 200"), "{body}");
    assert!(body.trim_end().ends_with("…(đã cắt)"), "{body}");
    // Phần đã cắt không vượt giới hạn, và không cắt giữa dòng
    let kept = body.split_once('\n').unwrap().1.split("…(đã cắt)").next().unwrap();
    let kept = kept.strip_prefix("Output: outputs/T-0010.md\n").expect("dòng Output đứng trước Bàn giao");
    assert!(kept.chars().count() <= vo::runner::HANDOFF_MAX_CHARS, "{}", kept.chars().count());
    assert!(kept.chars().count() > vo::runner::HANDOFF_MAX_CHARS - 40, "giữ gần đủ giới hạn: {}", kept.chars().count());
    assert!(kept.lines().all(|l| l.starts_with("- dòng bàn giao số ") && l.len() == "- dòng bàn giao số 001".len()), "không cắt giữa dòng:\n{kept}");
}

#[test]
fn missing_handoff_warns_only_for_new_tasks() {
    // G9.1: task tạo từ HANDOFF_SINCE, đã review/done mà thiếu `## Bàn giao` → cảnh báo (không phải lỗi). Task cũ không bị
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for e in walkdir::WalkDir::new(SAMPLE).into_iter().flatten() {
        let dst = root.join(e.path().strip_prefix(SAMPLE).unwrap());
        if e.file_type().is_dir() {
            fs::create_dir_all(&dst).unwrap();
        } else {
            fs::copy(e.path(), &dst).unwrap();
        }
    }
    w(root, &format!("{P2}/project.md"), "---\nid: P-002\ntitle: Blog\nstatus: active\ngoal: \"Blog\"\ndeadline: \"\"\nbudget_tokens: 900000\nrequest: \"\"\n---\n## Log\n- 2026-12-03 09:30 [pm] Lập kế hoạch\n");
    let new = |id: &str, st: &str| task(id, st, "[]", "ok").replace("created: 2026-12-03", &format!("created: {}", vo::rules::HANDOFF_SINCE));
    w(root, &format!("{P2}/tasks/T-0020.md"), &new("T-0020", "review"));
    w(root, &format!("{P2}/tasks/T-0021.md"), &new("T-0021", "review").replace("## Log\n", "## Bàn giao\n- Kết quả: x\n\n## Log\n"));
    w(root, &format!("{P2}/tasks/T-0024.md"), &new("T-0024", "done").replace("## Log\n", "## Bàn giao\n\n## Log\n"));
    w(root, &format!("{P2}/tasks/T-0022.md"), &new("T-0022", "todo"));
    w(root, &format!("{P2}/tasks/T-0023.md"), &task("T-0023", "review", "[]", "ok"));
    let issues = rules::validate(&Office::load(root));
    let warned: Vec<&str> = issues.iter().filter(|i| i.message.contains("Bàn giao")).map(|i| i.path.as_str()).collect();
    assert_eq!(warned, vec![format!("{P2}/tasks/T-0020.md").as_str(), format!("{P2}/tasks/T-0024.md").as_str()], "{issues:?}");
    assert!(issues.iter().filter(|i| i.message.contains("Bàn giao")).all(|i| i.level == Level::Warning));
}
