//! Test Dispatcher tự động (G6) hoàn toàn bằng fake-claude: không tốn quota.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use vo::dispatcher;
use vo::model::Level;
use vo::runner::{self, Cmd, Options};
use vo::store::Office;
use vo::web::AppState;
use vo::rules;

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

/// (mã, trạng thái, ưu tiên, depends_on, kịch bản fake)
type T<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str);

fn task((id, status, prio, deps, fake): T) -> String {
    format!(
        "---\nid: {id}\nproject: P-002\ntitle: Viết {id}\nowner: marketing\nstatus: {status}\npriority: {prio}\ndepends_on: {deps}\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nViết bài.\nfake: {fake}\n\n## Acceptance Criteria\n- [ ] 600 từ\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n"
    )
}

fn request(id: &str, needs_approval: bool, prio: &str) -> String {
    format!("---\nid: {id}\ntitle: Yêu cầu {id}\nstatus: new\npriority: {prio}\nneeds_plan_approval: {needs_approval}\ncreated: 2026-12-03\ndeadline: \"\"\nproject: \"\"\n---\n## Kết quả mong muốn\nCó kết quả.\n")
}

/// Office mẫu + dự án P-002 đang chạy, có git.
fn setup(tasks: &[T], reqs: &[(&str, bool)]) -> (tempfile::TempDir, PathBuf, AppState) {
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
    for t in tasks {
        w(&root, &format!("{P2}/tasks/{}.md", t.0), &task(*t));
    }
    for (id, npa) in reqs {
        w(&root, &format!("inbox/{id}.md"), &request(id, *npa, "medium"));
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
        if s.run_handle(run).unwrap().done() && s.active_runs().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{run} không kết thúc");
}

fn status(root: &Path, rel: &str) -> String {
    read(root, rel).lines().find_map(|l| l.strip_prefix("status: ")).unwrap_or("").to_string()
}

fn doing_count(root: &Path) -> usize {
    Office::load(root).tasks.iter().filter(|t| t.status == vo::model::TaskStatus::Doing).count()
}

/// Gọi Dispatcher liên tục đến khi không còn việc nào tự chạy được. Trả các lần chạy (mã RUN, mã việc).
async fn run_until_idle(s: &AppState, root: &Path) -> Vec<(String, String)> {
    let mut runs = vec![];
    for _ in 0..20 {
        let Some(run) = s.tick() else { break };
        assert!(s.tick().is_none(), "đang chạy thì không giao thêm");
        assert!(doing_count(root) <= 1, "không bao giờ có 2 task doing");
        let target = s.run_handle(&run).unwrap().spec.target.clone();
        wait(s, &run).await;
        runs.push((run, target));
    }
    runs
}

#[test]
fn queue_order_and_waiting_reasons() {
    let (_t, root, _s) = setup(
        &[
            ("T-0002", "todo", "medium", "[]", "ok"),
            ("T-0003", "review", "low", "[]", "ok"),
            ("T-0004", "todo", "urgent", "[]", "ok"),
            ("T-0005", "todo", "high", "[T-0002]", "ok"),
            ("T-0006", "done", "urgent", "[]", "ok"),
        ],
        &[("REQ-0003", true)],
    );
    let o = Office::load(&root);
    let q = dispatcher::queue(&o, o.config.as_ref().unwrap(), runner::now(), &[]);
    let ids: Vec<&str> = q.iter().map(|i| i.target.as_str()).collect();
    assert_eq!(ids, ["REQ-0003", "T-0003", "T-0004", "T-0005", "T-0002"], "REQ → review → todo; trong nhóm theo ưu tiên");
    assert_eq!((q[0].cmd, q[1].cmd, q[2].cmd), (Cmd::Plan, Cmd::Review, Cmd::Work));
    assert_eq!(q[1].agent, "reviewer");
    assert!(q[3].wait.as_deref().unwrap().contains("T-0002"), "{:?}", q[3].wait);
    assert_eq!(dispatcher::next(&q).unwrap().target, "REQ-0003");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_request_runs_to_done_without_ceo() {
    // DoD 1: giao 1 REQ (không cần duyệt kế hoạch) rồi không chạm vào gì
    let (_t, root, s) = setup(&[], &[("REQ-0003", false)]);
    let runs = run_until_idle(&s, &root).await;
    let targets: Vec<&str> = runs.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(targets, ["REQ-0003", "T-0002", "T-0002"], "lập kế hoạch → làm → kiểm duyệt");
    let cmds: Vec<Cmd> = runs.iter().map(|(r, _)| s.run_handle(r).unwrap().spec.cmd).collect();
    assert_eq!(cmds, [Cmd::Plan, Cmd::Work, Cmd::Review]);
    assert_eq!(status(&root, "inbox/REQ-0003.md"), "done", "duyệt xong task cuối: hệ thống đóng dự án và REQ");
    assert_eq!(status(&root, "projects/P-003-tu-dong/project.md"), "done");
    assert_eq!(status(&root, "projects/P-003-tu-dong/tasks/T-0002.md"), "done");
    assert_eq!(errors(&root), Vec::<String>::new());
    assert!(s.tick().is_none(), "hết việc");
    let st = Command::new("git").arg("-C").arg(&root).args(["status", "--porcelain"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&st.stdout), "", "mỗi lần chạy đã commit");
}

#[tokio::test(flavor = "multi_thread")]
async fn plan_approval_gate_stops_and_waits_for_ceo() {
    let (_t, root, s) = setup(&[], &[("REQ-0003", true)]);
    let runs = run_until_idle(&s, &root).await;
    assert_eq!(runs.len(), 1);
    assert_eq!(status(&root, "inbox/REQ-0003.md"), "awaiting_approval");
    assert!(s.tick().is_none(), "chờ CEO duyệt");
}

/// Giả lập hết giờ chờ giới hạn gói: cả đợt tạm dừng chung lẫn giới hạn của từng bộ não (G12.4).
fn expire(s: &AppState) {
    let past = Some(runner::now() - chrono::Duration::seconds(1));
    let mut a = s.0.auto.lock().unwrap();
    a.until = past;
    for l in a.limits.values_mut() {
        l.until = past;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn rate_limit_pauses_then_resumes() {
    // DoD 3
    let (_t, root, s) = setup(&[("T-0002", "todo", "medium", "[]", "ratelimit")], &[]);
    let run = s.tick().unwrap();
    wait(&s, &run).await;
    let tf = format!("{P2}/tasks/T-0002.md");
    assert_eq!(status(&root, &tf), "todo", "bị giới hạn gói thì trả task về todo");
    let a = s.auto();
    let until = a.until.expect("Dispatcher tạm dừng");
    let mins = (until - runner::now()).num_minutes();
    assert!((28..=30).contains(&mins), "lần đầu chờ 30 phút: {mins}");
    assert!(a.last.contains("giới hạn gói"), "{}", a.last);
    assert!(s.tick().is_none(), "đang tạm dừng");

    // Lần 2 liên tiếp: chờ gấp đôi
    expire(&s);
    let run = s.tick().expect("hết giờ chờ thì tự chạy lại");
    wait(&s, &run).await;
    let mins = (s.auto().until.unwrap() - runner::now()).num_minutes();
    assert!((58..=60).contains(&mins), "lần 2 chờ 60 phút: {mins}");

    // Gói hồi lại: chạy tiếp, xong thì đặt lại bộ đếm
    w(&root, &tf, &read(&root, &tf).replace("fake: ratelimit", "fake: ok"));
    expire(&s);
    let run = s.tick().expect("tự chạy lại");
    wait(&s, &run).await;
    assert_eq!(status(&root, &tf), "review");
    assert_eq!(s.auto().strikes, 0);
}

/// Đẩy giờ của các dòng "Lỗi tạm thời" về quá khứ (giả lập hết thời gian chờ backoff).
fn age_transient(root: &Path, rel: &str) {
    let t: String = read(root, rel)
        .lines()
        .map(|l| if l.contains(runner::TRANSIENT_LOG) && l.starts_with("- 20") { format!("- 2000-01-01 00:00{}", &l[18..]) } else { l.to_string() })
        .map(|l| l + "\n")
        .collect();
    w(root, rel, &t);
}

#[tokio::test(flavor = "multi_thread")]
async fn transient_network_error_retries_with_backoff() {
    // G11 1.5: mất mạng → task về todo, không tăng attempts, chờ backoff rồi tự chạy lại
    let (_t, root, s) = setup(&[("T-0002", "todo", "medium", "[]", "network")], &[]);
    let tf = format!("{P2}/tasks/T-0002.md");
    let run = s.tick().unwrap();
    wait(&s, &run).await;
    assert_eq!(status(&root, &tf), "todo", "{}", read(&root, &tf));
    let t = read(&root, &tf);
    assert!(t.contains("attempts: 0") && !t.contains("blocked_reason: \"Lỗi"), "không tăng attempts, không chặn: {t}");
    assert!(t.contains(runner::TRANSIENT_LOG), "{t}");
    let j: serde_json::Value = serde_json::from_str(&read(&root, &format!("runs/{}-{}/{run}.json", &run[4..8], &run[8..10]))).unwrap();
    assert_eq!(j["exit"], "transient");
    assert!(s.auto().until.is_none(), "không tạm dừng cả Điều phối");
    s.refresh().unwrap();
    assert!(s.tick().is_none(), "chưa hết backoff");
    let q = s.queue();
    assert!(q[0].wait.as_deref().unwrap().contains("tự chạy lại lúc") && q[0].wait.as_deref().unwrap().contains("lần 1/3"), "{:?}", q[0].wait);

    // Hết backoff: tự chạy lại; mạng đã có lại thì làm xong
    w(&root, &tf, &read(&root, &tf).replace("fake: network", "fake: ok"));
    age_transient(&root, &tf);
    s.refresh().unwrap();
    let run = s.tick().expect("hết backoff thì tự chạy lại");
    wait(&s, &run).await;
    assert_eq!(status(&root, &tf), "review");
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn transient_review_keeps_status_then_waits_for_ceo() {
    // /review mất mạng: giữ `review`; quá 3 lần tự chạy lại thì dừng chờ CEO
    let (_t, root, s) = setup(&[("T-0002", "review", "medium", "[]", "network")], &[]);
    let tf = format!("{P2}/tasks/T-0002.md");
    for i in 1..=4 {
        let run = s.tick().unwrap_or_else(|| panic!("lần {i} phải tự chạy: {:?}", s.queue()[0].wait));
        wait(&s, &run).await;
        assert_eq!(status(&root, &tf), "review");
        age_transient(&root, &tf);
        s.refresh().unwrap();
    }
    assert!(s.tick().is_none(), "quá 3 lần thì không tự chạy nữa");
    let q = s.queue();
    assert!(q[0].wait.as_deref().unwrap().contains("4 lần liền") && q[0].wait.as_deref().unwrap().contains("CEO xem"), "{:?}", q[0].wait);
    assert!(s.start_run("T-0002").is_ok(), "CEO vẫn bấm ▶ tay được");
}

#[tokio::test(flavor = "multi_thread")]
async fn over_budget_is_killed_and_blocked() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "medium", "[]", "budget")], &[]);
    let run = s.tick().unwrap();
    assert_eq!(s.run_handle(&run).unwrap().spec.budget_left, Some(300_000));
    wait(&s, &run).await;
    let tf = format!("{P2}/tasks/T-0002.md");
    assert_eq!(status(&root, &tf), "blocked");
    let t = read(&root, &tf);
    assert!(t.contains("Hết ngân sách"), "{t}");
    let j: serde_json::Value = serde_json::from_str(&read(&root, &format!("runs/{}-{}/{run}.json", &run[4..8], &run[8..10]))).unwrap();
    assert_eq!(j["exit"], "killed");
    assert!(s.tick().is_none(), "task bị chặn: chờ CEO");
}

#[tokio::test(flavor = "multi_thread")]
async fn run_without_progress_is_not_retried() {
    // Reviewer chạy xong mà không đổi gì: không tự chạy lại (tránh đốt token), chờ CEO
    let (_t, root, s) = setup(&[("T-0002", "review", "medium", "[]", "leave")], &[]);
    let run = s.tick().unwrap();
    wait(&s, &run).await;
    assert_eq!(status(&root, &format!("{P2}/tasks/T-0002.md")), "review");
    assert!(s.tick().is_none());
    s.refresh().unwrap();
    let q = s.queue();
    assert!(q[0].wait.as_deref().unwrap().contains("Lần chạy trước chưa có kết quả"), "{:?}", q[0].wait);
    // CEO vẫn bấm ▶ tay được
    assert!(s.start_run("T-0002").is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_is_kept_across_restart() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "medium", "[]", "ok")], &[]);
    s.set_paused(true).unwrap();
    assert!(s.tick().is_none());
    let s2 = AppState::new(root.clone());
    assert!(s2.auto().paused, "mở lại vẫn tạm dừng");
    *s2.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s2.set_paused(false).unwrap();
    let run = s2.tick().expect("tiếp tục thì chạy");
    wait(&s2, &run).await;
    assert_eq!(status(&root, &format!("{P2}/tasks/T-0002.md")), "review");
}

// ---------- Nhiều việc cùng lúc (workers > 1) ----------

/// Cho chạy `n` việc cùng lúc.
fn workers(s: &AppState, root: &Path, n: u32) {
    let f = "vo.toml";
    let t = read(root, f);
    assert!(t.contains("workers = 1 "));
    w(root, f, &t.replacen("workers = 1 ", &format!("workers = {n} "), 1));
    let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(root).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap().status.success());
    g(&["commit", "-q", "-m", "workers", "--", f]);
    s.refresh().unwrap();
    assert_eq!(s.workers(), n as usize);
}

async fn wait_all(s: &AppState, runs: &[String]) {
    for _ in 0..600 {
        if runs.iter().all(|r| s.run_handle(r).unwrap().done()) && s.active_runs().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{runs:?} không kết thúc");
}

fn run_json(root: &Path, run: &str) -> serde_json::Value {
    serde_json::from_str(&read(root, &format!("runs/{}-{}/{run}.json", &run[4..8], &run[8..10]))).unwrap()
}

fn tf(id: &str) -> String {
    format!("{P2}/tasks/{id}.md")
}

#[tokio::test(flavor = "multi_thread")]
async fn independent_tasks_run_at_the_same_time() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "medium", "[]", "slow"), ("T-0003", "todo", "medium", "[]", "slow"), ("T-0004", "todo", "low", "[]", "ok")], &[]);
    workers(&s, &root, 2);
    let runs = s.tick_all();
    assert_eq!(runs.len(), 2, "2 chỗ trống, 2 task độc lập: giao cả 2");
    assert_ne!(runs[0], runs[1], "mã lần chạy không trùng dù bắt đầu cùng giây");
    assert_eq!(doing_count(&root), 2);
    assert!(s.tick_all().is_empty(), "đủ 2 việc thì không giao thêm");
    let e = s.start_run("T-0004").unwrap_err().to_string();
    assert!(e.contains("Đang chạy đủ 2 việc"), "{e}");
    s.refresh().unwrap();
    let q = s.queue();
    let running: Vec<&str> = q.iter().filter(|i| i.held).map(|i| i.target.as_str()).collect();
    assert_eq!(running, ["T-0002", "T-0003"], "hàng đợi hiện việc đang chạy");
    wait_all(&s, &runs).await;
    for (id, run) in [("T-0002", &runs[0]), ("T-0003", &runs[1])] {
        assert_eq!(status(&root, &tf(id)), "review", "{id}: {}", read(&root, &tf(id)));
        assert!(root.join(format!("{P2}/outputs/{id}.md")).exists());
        let j = run_json(&root, run);
        assert_eq!(j["violations"], serde_json::json!([]), "{id}: {j}");
        let changed: Vec<String> = j["changed"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        assert!(changed.iter().all(|c| c.contains(id)), "{id} chỉ tính file của mình: {changed:?}");
    }
    let st = Command::new("git").arg("-C").arg(&root).args(["status", "--porcelain"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&st.stdout), "", "mỗi lần chạy đã commit phần của mình");
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn same_output_file_runs_one_after_another() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "high", "[]", "slow"), ("T-0003", "todo", "medium", "[]", "ok")], &[]);
    // Cả 2 task cùng ghi 1 file
    for id in ["T-0002", "T-0003"] {
        w(&root, &tf(id), &read(&root, &tf(id)).replace(&format!("- outputs/{id}.md"), &format!("- outputs/{id}.md\n- outputs/chung.md")));
    }
    workers(&s, &root, 2);
    let runs = s.tick_all();
    assert_eq!(runs.len(), 1, "trùng vùng ghi: chỉ giao 1 việc");
    assert_eq!(s.run_handle(&runs[0]).unwrap().spec.target, "T-0002");
    s.refresh().unwrap();
    let it = s.queue().into_iter().find(|i| i.target == "T-0003").unwrap();
    assert!(it.held && it.wait.as_deref().unwrap().contains("cùng vùng ghi"), "{:?}", it.wait);
    assert!(it.wait.as_deref().unwrap().contains("outputs/chung.md"), "{:?}", it.wait);
    let e = s.start_run("T-0003").unwrap_err().to_string();
    assert!(e.contains("cùng vùng ghi"), "{e}");
    wait_all(&s, &runs).await;
    let runs = s.tick_all();
    let targets: Vec<String> = runs.iter().map(|r| s.run_handle(r).unwrap().spec.target.clone()).collect();
    assert_eq!(targets, ["T-0002", "T-0003"], "việc trước xong thì việc sau chạy được, cùng lúc với Reviewer duyệt việc trước");
    wait_all(&s, &runs).await;
    assert_eq!(status(&root, &tf("T-0002")), "done");
    assert_eq!(status(&root, &tf("T-0003")), "review");
}

#[tokio::test(flavor = "multi_thread")]
async fn planning_runs_alone_but_review_runs_beside_work() {
    let (_t, root, s) = setup(&[("T-0002", "review", "medium", "[]", "slow"), ("T-0003", "todo", "medium", "[]", "slow")], &[("REQ-0003", true)]);
    workers(&s, &root, 3);
    let runs = s.tick_all();
    let targets: Vec<String> = runs.iter().map(|r| s.run_handle(r).unwrap().spec.target.clone()).collect();
    assert_eq!(targets, ["REQ-0003"], "PM ghi được mọi task và REQ: chạy một mình");
    wait_all(&s, &runs).await;
    let runs = s.tick_all();
    let targets: Vec<String> = runs.iter().map(|r| s.run_handle(r).unwrap().spec.target.clone()).collect();
    assert_eq!(targets, ["T-0002", "T-0003"], "Reviewer và người làm task khác chạy cùng lúc");
    wait_all(&s, &runs).await;
    assert_eq!(status(&root, &tf("T-0002")), "done");
    assert_eq!(status(&root, &tf("T-0003")), "review");
    for r in &runs {
        assert_eq!(run_json(&root, r)["violations"], serde_json::json!([]));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn out_of_scope_write_is_blamed_on_the_run_that_made_it() {
    // T-0003 sửa company/charter.md rồi chạy tiếp; T-0002 kết thúc trước, lúc file đó đang bị sửa
    let (_t, root, s) = setup(&[("T-0002", "todo", "high", "[]", "slow"), ("T-0003", "todo", "medium", "[]", "outside late")], &[]);
    let charter = read(&root, "company/charter.md");
    workers(&s, &root, 2);
    let runs = s.tick_all();
    assert_eq!(runs.len(), 2);
    wait_all(&s, &runs).await;
    assert_eq!(status(&root, &tf("T-0002")), "review", "T-0002 không bị tính lỗi của T-0003: {}", read(&root, &tf("T-0002")));
    assert_eq!(run_json(&root, &runs[0])["violations"], serde_json::json!([]));
    assert_eq!(status(&root, &tf("T-0003")), "blocked");
    let v = run_json(&root, &runs[1])["violations"].to_string();
    assert!(v.contains("company/charter.md"), "{v}");
    assert_eq!(read(&root, "company/charter.md"), charter, "đã hoàn tác");
    assert!(root.join(format!("{P2}/outputs/T-0002.md")).exists(), "việc của T-0002 còn nguyên");
}

#[tokio::test(flavor = "multi_thread")]
async fn writing_into_another_running_task_is_a_violation() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "high", "[]", "slow"), ("T-0003", "todo", "medium", "[]", "intrude T-0002")], &[]);
    workers(&s, &root, 2);
    let runs = s.tick_all();
    assert_eq!(runs.len(), 2);
    wait_all(&s, &runs).await;
    assert_eq!(status(&root, &tf("T-0002")), "review");
    assert_eq!(status(&root, &tf("T-0003")), "blocked");
    let v = run_json(&root, &runs[1])["violations"].to_string();
    assert!(v.contains("ghi vào vùng của lần chạy") && v.contains("T-0002"), "{v}");
}

/// Sửa 1 dòng của vo.toml (có commit), rồi đọc lại.
fn set_cfg(s: &AppState, root: &Path, from: &str, to: &str) {
    let t = read(root, "vo.toml");
    assert!(t.contains(from), "vo.toml không có `{from}`");
    w(root, "vo.toml", &t.replacen(from, to, 1));
    let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(root).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap().status.success());
    g(&["commit", "-q", "-m", "cfg", "--", "vo.toml"]);
    s.refresh().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn running_tasks_hold_their_token_cap() {
    // Mỗi task có budget_tokens 300000: lần chạy đầu giữ 300000 của ngân sách ngày
    let (_t, root, s) = setup(&[("T-0002", "todo", "high", "[]", "slow"), ("T-0003", "todo", "medium", "[]", "slow"), ("T-0004", "todo", "low", "[]", "ok")], &[]);
    workers(&s, &root, 3);
    set_cfg(&s, &root, "daily_tokens = 2_000_000", "daily_tokens = 500_000");
    let runs = s.tick_all();
    let caps: Vec<(String, Option<u64>)> = runs.iter().map(|r| s.run_handle(r).unwrap().spec.clone()).map(|sp| (sp.target, sp.budget_left)).collect();
    assert_eq!(caps, [("T-0002".to_string(), Some(300_000)), ("T-0003".to_string(), Some(200_000))], "việc thứ 2 chỉ được phần ngày còn lại sau khi trừ phần giữ cho việc 1");
    s.refresh().unwrap();
    let it = s.queue().into_iter().find(|i| i.target == "T-0004").unwrap();
    let why = it.wait.clone().unwrap_or_default();
    assert!(it.held && why.contains(runner::RESERVED_LOG), "hết phần chưa giữ: chờ việc đang chạy xong: {why}");
    let e = s.start_run("T-0004").unwrap_err().to_string();
    assert!(e.contains(runner::RESERVED_LOG), "{e}");
    wait_all(&s, &runs).await;
    let r = s.tick().expect("việc xong thì nhả phần giữ trước");
    wait(&s, &r).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_rate_limit_wave_counts_once() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "medium", "[]", "slow ratelimit"), ("T-0003", "todo", "medium", "[]", "slow ratelimit")], &[]);
    workers(&s, &root, 2);
    let runs = s.tick_all();
    assert_eq!(runs.len(), 2);
    wait_all(&s, &runs).await;
    let a = s.auto();
    assert_eq!(a.strikes, 1, "2 việc cùng bị giới hạn trong 1 đợt: tính 1 lần");
    let mins = (a.until.unwrap() - runner::now()).num_minutes();
    assert!((28..=30).contains(&mins), "chờ 30 phút, không nhân đôi: {mins}");
    assert_eq!(status(&root, &tf("T-0002")), "todo");
    assert_eq!(status(&root, &tf("T-0003")), "todo");
    assert!(s.tick_all().is_empty(), "đang tạm dừng");
}

#[tokio::test(flavor = "multi_thread")]
async fn due_report_stops_new_work_until_written() {
    let (_t, root, s) = setup(&[("T-0002", "todo", "high", "[]", "slow"), ("T-0003", "todo", "medium", "[]", "ok")], &[]);
    workers(&s, &root, 2);
    // Sửa vo.toml trước khi giao việc: file sửa ngoài web trong lúc chạy bị tính cho agent
    set_cfg(&s, &root, "daily_at = \"18:00\"", "daily_at = \"00:00\"");
    let r1 = s.start_run("T-0002").unwrap();
    assert!(s.tick_all().is_empty(), "báo cáo ngày đến hạn: không giao việc mới khi còn việc đang chạy");
    assert!(s.auto().last.contains("Báo cáo đến hạn"), "{}", s.auto().last);
    assert!(s.chores(runner::now()).is_empty(), "chưa viết khi còn việc chạy");
    wait(&s, &r1).await;
    assert_eq!(status(&root, &tf("T-0002")), "review");
    let notes = s.chores(runner::now());
    assert!(notes.iter().any(|n| n.contains("báo cáo ngày")), "{notes:?}");
    let runs = s.tick_all();
    let targets: Vec<String> = runs.iter().map(|r| s.run_handle(r).unwrap().spec.target.clone()).collect();
    assert_eq!(targets, ["T-0002", "T-0003"], "viết xong thì giao tiếp: duyệt T-0002 và làm T-0003");
    wait_all(&s, &runs).await;
}

// ---------- workers = "auto" ----------

fn auto_workers(s: &AppState, root: &Path, max: u32) {
    set_cfg(s, root, "workers = 1 ", &format!("workers = \"auto\"\nmax_workers = {max} "));
}

#[tokio::test(flavor = "multi_thread")]
async fn auto_workers_grow_when_work_is_waiting() {
    let tasks: Vec<String> = (2..=7).map(|n| format!("T-{n:04}")).collect();
    let spec: Vec<T> = tasks.iter().map(|id| (id.as_str(), "todo", "medium", "[]", "ok")).collect();
    let (_t, root, s) = setup(&spec, &[]);
    auto_workers(&s, &root, 3);
    assert_eq!(s.workers(), 2, "bắt đầu từ 2");
    assert!(s.workers_label().contains("tự điều chỉnh, trần 3"), "{}", s.workers_label());
    let mut seen_max = 0;
    for _ in 0..20 {
        let runs = s.tick_all();
        if runs.is_empty() {
            break;
        }
        seen_max = seen_max.max(runs.len());
        assert!(runs.len() <= s.workers());
        wait_all(&s, &runs).await;
        s.refresh().unwrap();
    }
    assert_eq!(s.workers(), 3, "3 lần chạy ổn và còn việc chờ chỗ thì tăng lên 3 (trần)");
    assert_eq!(seen_max, 3, "đã thật sự chạy 3 việc cùng lúc");
    assert!(read(&root, ".vo/workers-auto").starts_with("3\n"), "lưu mức đã học");
    assert!(s.workers_label().contains("2 → 3"), "{}", s.workers_label());
    for id in &tasks {
        assert_eq!(status(&root, &tf(id)), "done", "{id}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn auto_workers_halve_on_rate_limit_and_remember() {
    let (_t, root, s) = setup(
        &[("T-0002", "todo", "medium", "[]", "slow ratelimit"), ("T-0003", "todo", "medium", "[]", "slow ratelimit"), ("T-0004", "todo", "medium", "[]", "slow ratelimit"), ("T-0005", "todo", "medium", "[]", "slow ratelimit")],
        &[],
    );
    auto_workers(&s, &root, 4);
    s.0.auto.lock().unwrap().adapt.limit = 4;
    assert_eq!(s.workers(), 4);
    let runs = s.tick_all();
    assert_eq!(runs.len(), 4);
    wait_all(&s, &runs).await;
    assert_eq!(s.workers(), 2, "4 việc cùng bị giới hạn trong 1 đợt: chỉ giảm 1 lần, 4 → 2");
    assert!(s.auto().last.contains("tối đa 2 việc"), "{}", s.auto().last);
    let s2 = AppState::new(root.clone());
    s2.refresh().unwrap();
    assert_eq!(s2.workers(), 2, "mở lại vẫn giữ mức đã học");
}

#[tokio::test(flavor = "multi_thread")]
async fn reviews_in_one_project_run_together_and_the_system_closes_it() {
    // Reviewer chỉ ghi file task: 2 lần duyệt cùng dự án chạy cùng lúc. Bài học do hệ thống chép, đánh số lần lượt;
    // duyệt xong task cuối thì hệ thống đóng dự án và REQ.
    let (_t, root, s) = setup(&[("T-0002", "review", "high", "[]", "slow lesson"), ("T-0003", "review", "medium", "[]", "slow lesson")], &[]);
    workers(&s, &root, 3);
    let runs = s.tick_all();
    let targets: Vec<String> = runs.iter().map(|r| s.run_handle(r).unwrap().spec.target.clone()).collect();
    assert_eq!(targets, ["T-0002", "T-0003"], "2 Reviewer cùng dự án chạy cùng lúc");
    wait_all(&s, &runs).await;
    for (r, id) in runs.iter().zip(["T-0002", "T-0003"]) {
        assert_eq!(run_json(&root, r)["violations"], serde_json::json!([]), "{r}");
        assert_eq!(status(&root, &tf(id)), "done");
    }
    let lessons = read(&root, "memory/lessons.md");
    assert!(lessons.contains("## LES-0003 · ") && lessons.contains("## LES-0004 · "), "{lessons}");
    assert_eq!(lessons.matches("bài học giả lập của T-000").count(), 2);
    let (a, b) = (read(&root, &tf("T-0002")), read(&root, &tf("T-0003")));
    assert!(a.contains("### LES-000") && b.contains("### LES-000") && !a.contains("### [marketing]"), "{a}\n{b}");
    assert_eq!(status(&root, &format!("{P2}/project.md")), "done", "{}", read(&root, &format!("{P2}/project.md")));
    assert!(read(&root, &format!("{P2}/project.md")).contains("[system] Dự án P-002 xong: cả 2 task đã done"));
    assert_eq!(status(&root, "inbox/REQ-0002.md"), "done");
    let st = Command::new("git").arg("-C").arg(&root).args(["status", "--porcelain"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&st.stdout), "", "bài học, dự án, REQ đều đã commit");
}

#[test]
fn reviewer_scope_is_only_the_task_file() {
    let (_t, root, _s) = setup(&[("T-0002", "review", "high", "[]", "ok")], &[]);
    let opts = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    let spec = runner::prepare(&root, &opts, "T-0002", runner::now(), &[]).unwrap();
    assert_eq!(spec.cmd, Cmd::Review);
    assert_eq!(spec.write, [tf("T-0002")], "không còn memory/lessons.md, project.md, REQ");
}
