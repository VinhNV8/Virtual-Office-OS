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
    format!(
        "---\nid: {id}\nproject: P-002\ntitle: Viết {id}\nowner: marketing\nstatus: {status}\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nViết bài.\nfake: {fake}\n\n## Acceptance Criteria\n- [ ] 600 từ\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n"
    )
}

/// Office mẫu, vai trò `marketing` dùng bộ não `brain`, phòng dự án bật. `tasks`: (mã, trạng thái, kịch bản fake).
fn setup_with(brain: &str, tasks: &[(&str, &str, &str)]) -> (tempfile::TempDir, PathBuf, AppState) {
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
    let toml = read(&root, "vo.toml").replace("[agents.marketing]\n", &format!("[agents.marketing]\nbrain = \"{brain}\"\nmodel = \"sonnet\"\n")) + "\n[room]\nenabled = true\n";
    assert!(toml.contains(&format!("brain = \"{brain}\"")));
    w(&root, "vo.toml", &toml);
    w(&root, "inbox/REQ-0002.md", "---\nid: REQ-0002\ntitle: Blog\nstatus: approved\npriority: medium\nneeds_plan_approval: true\ncreated: 2026-12-03\ndeadline: \"\"\nproject: P-002\n---\n## Kết quả mong muốn\nBlog.\n");
    w(&root, &format!("{P2}/project.md"), "---\nid: P-002\ntitle: Blog\nstatus: active\ngoal: \"Blog\"\ndeadline: \"\"\nbudget_tokens: 900000\nrequest: REQ-0002\n---\n## Phạm vi\n- x\n\n## Kế hoạch\n- x\n\n## Rủi ro\n- x\n\n## Log\n- 2026-12-03 09:30 [pm] Lập kế hoạch\n");
    for (id, st, fake) in tasks {
        w(&root, &format!("{P2}/tasks/{id}.md"), &task(id, st, fake));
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

    // Tham số DEC-0039: prompt qua stdin dạng JSON, accept-edits, không truyền model của Claude, không bỏ qua quyền, không gắn phòng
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
