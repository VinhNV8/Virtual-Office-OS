//! Test B6 (repo code thật cho coder) bằng fake-claude và repo git tạm: worktree, commit, test xanh/đỏ, Reviewer đọc diff,
//! PR draft (gh giả), chặn ghi vào worktree của task khác. Không gọi Claude thật, không đẩy lên mạng.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use vo::model::Level;
use vo::ops::{Ceo, TaskAction};
use vo::runner::Options;
use vo::store::Office;
use vo::web::AppState;
use vo::{dispatcher, rules};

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

fn git(dir: &Path, a: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap();
    assert!(o.status.success(), "git {a:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn task(id: &str, owner: &str, repo: &str, fake: &str) -> String {
    let repo = if repo.is_empty() { String::new() } else { format!("repo: {repo}\n") };
    format!(
        "---\nid: {id}\nproject: P-002\ntitle: Code {id}\nowner: {owner}\n{repo}status: todo\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nSửa code.\nfake: {fake}\n\n## Acceptance Criteria\n- [ ] Chạy được\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n"
    )
}

/// Office mẫu (có git) + repo code `code/` (nhánh main, 1 commit, remote `origin` là repo trần `remote.git`).
/// `test`: lệnh test của repo. `tasks`: (mã, owner, repo, kịch bản fake).
struct Env {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    code: PathBuf,
    remote: PathBuf,
    s: AppState,
}

fn setup(test: &str, tasks: &[(&str, &str, &str, &str)]) -> Env {
    setup_with(test, tasks, true)
}

/// `remote = false`: repo không có remote (như repo trên máy, không GitHub): Duyệt code = merge trên máy.
fn setup_with(test: &str, tasks: &[(&str, &str, &str, &str)], with_remote: bool) -> Env {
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
    let code = tmp.path().join("code");
    fs::create_dir_all(&code).unwrap();
    git(&code, &["init", "-q", "-b", "main"]);
    w(&code, "README.md", "# Code\n");
    w(&code, ".gitignore", "target/\n");
    git(&code, &["add", "-A"]);
    git(&code, &["commit", "-q", "-m", "đầu tiên"]);
    let remote = tmp.path().join("remote.git");
    git(tmp.path(), &["init", "-q", "--bare", "remote.git"]);
    if with_remote {
        git(&code, &["remote", "add", "origin", &remote.to_string_lossy()]);
    }

    let cfg = read(&root, "vo.toml");
    // Đường dẫn repo tương đối từ office/ (như cấu hình thật `../app`)
    let repos = format!(
        "\n[repos.app]\npath = \"../code\"\nbase = \"main\"\ntest = {test:?}\ntest_timeout_minutes = 1\nallowed_tools = [\"Bash(cargo test:*)\"]\n"
    );
    w(&root, "vo.toml", &format!("{cfg}{repos}"));
    w(&root, ".gitignore", ".vo/\n");
    w(&root, "inbox/REQ-0002.md", "---\nid: REQ-0002\ntitle: Blog\nstatus: approved\npriority: medium\nneeds_plan_approval: true\ncreated: 2026-12-03\ndeadline: \"\"\nproject: P-002\n---\n## Kết quả mong muốn\nBlog.\n");
    w(&root, &format!("{P2}/project.md"), "---\nid: P-002\ntitle: Blog\nstatus: active\ngoal: \"Blog\"\ndeadline: \"\"\nbudget_tokens: 900000\nrequest: REQ-0002\n---\n## Phạm vi\n- x\n\n## Kế hoạch\n- x\n\n## Rủi ro\n- x\n\n## Log\n- 2026-12-03 09:30 [pm] Lập kế hoạch\n");
    for (id, owner, repo, fake) in tasks {
        w(&root, &format!("{P2}/tasks/{id}.md"), &task(id, owner, repo, fake));
    }
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "khởi tạo"]);
    let s = AppState::new(root.clone());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    let errs: Vec<String> = rules::validate(&Office::load(&root)).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).filter(|m| !m.contains("`repo: khac`")).collect();
    assert_eq!(errs, Vec::<String>::new());
    Env { _tmp: tmp, root, code, remote, s }
}

async fn run(s: &AppState, target: &str) -> String {
    let id = s.start_run(target).unwrap();
    for _ in 0..600 {
        if s.run_handle(&id).unwrap().done() {
            return id;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{id} không kết thúc");
}

fn run_dir(run: &str) -> String {
    format!("runs/{}-{}", &run[4..8], &run[8..10])
}

fn run_json(root: &Path, run: &str) -> serde_json::Value {
    serde_json::from_str(&read(root, &format!("{}/{run}.json", run_dir(run)))).expect("có RUN json")
}

fn field(root: &Path, id: &str, k: &str) -> String {
    read(root, &format!("{P2}/tasks/{id}.md")).lines().find_map(|l| l.strip_prefix(&format!("{k}: "))).unwrap_or("").to_string()
}

fn init_line(root: &Path, run: &str) -> serde_json::Value {
    serde_json::from_str(read(root, &format!("{}/{run}.log", run_dir(run))).lines().next().unwrap()).unwrap()
}

fn same(a: &Path, b: &Path) -> bool {
    fs::canonicalize(a).unwrap() == fs::canonicalize(b).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn coder_works_in_worktree_commits_and_green_test_goes_to_reviewer() {
    let e = setup("git ls-files --error-unmatch T-0002.txt", &[("T-0002", "engineering", "app", "ok")]);
    let r = run(&e.s, "T-0002").await;
    let root = &e.root;
    assert_eq!(field(root, "T-0002", "status"), "review");
    let wt = root.join(".vo/worktrees/T-0002");
    assert!(wt.join("T-0002.txt").is_file(), "agent sửa code trong worktree");

    // Chạy trong worktree, office/ ở --add-dir, thêm công cụ của repo
    let init = init_line(root, &r);
    assert!(same(Path::new(init["cwd"].as_str().unwrap()), &wt));
    let args: Vec<String> = init["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect();
    let i = args.iter().position(|a| a == "--add-dir").expect("có --add-dir");
    assert!(same(Path::new(&args[i + 1]), root));
    let allowed = &args[args.iter().position(|a| a == "--allowedTools").unwrap() + 1];
    assert!(allowed.contains("Bash(cargo test:*)") && allowed.contains("Bash(date:*)"), "{allowed}");
    let profile = read(root, &format!("{}/{r}.profile.md", run_dir(&r)));
    assert!(profile.contains("## Repo code thật") && profile.contains("vo/T-0002"), "{profile}");

    // Rust commit lên nhánh vo/T-0002 của repo, main không đổi
    assert_eq!(git(&e.code, &["rev-list", "--count", "main..vo/T-0002"]), "1");
    assert!(git(&e.code, &["log", "-1", "--format=%s", "vo/T-0002"]).starts_with("T-0002 engineering:"));
    assert_eq!(git(&e.code, &["ls-tree", "--name-only", "main"]).lines().count(), 2);

    let j = run_json(root, &r);
    assert_eq!(j["test"]["passed"], true, "{j}");
    assert_eq!(j["repo"]["branch"], "vo/T-0002");
    assert!(j["repo"]["commit"].as_str().is_some_and(|c| !c.is_empty()));
    assert!(read(root, &j["test"]["log"].as_str().unwrap().to_string()).contains("T-0002.txt"));
    let t = read(root, &format!("{P2}/tasks/T-0002.md"));
    assert!(t.contains("Test xanh (`git ls-files --error-unmatch T-0002.txt`"), "{t}");
    // Không có gì của worktree lọt vào git của office/
    assert!(!git(root, &["ls-files"]).contains(".vo/"));
    let st = git(root, &["status", "--porcelain", "--untracked-files=all"]);
    assert!(st.lines().all(|l| vo::backup::is_raw_log(l[3..].trim_matches('"'))), "office/ đã commit hết (trừ log thô): {st}");

    // Reviewer: chạy trong office/, đọc được worktree, hồ sơ có diff và kết quả test
    let r2 = run(&e.s, "T-0002").await;
    let init = init_line(root, &r2);
    assert!(same(Path::new(init["cwd"].as_str().unwrap()), root));
    let args: Vec<String> = init["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect();
    let i = args.iter().position(|a| a == "--add-dir").expect("Reviewer có --add-dir worktree");
    assert!(same(Path::new(&args[i + 1]), &wt));
    assert!(!args[args.iter().position(|a| a == "--allowedTools").unwrap() + 1].contains("cargo"), "Reviewer không có công cụ của repo");
    let profile = read(root, &format!("{}/{r2}.profile.md", run_dir(&r2)));
    assert!(profile.contains("### Diff") && profile.contains("+code của T-0002"), "{profile}");
    assert!(profile.contains("**xanh**"), "{profile}");
    assert_eq!(field(root, "T-0002", "status"), "done");

    // Trang task có khung repo + nút tạo PR
    e.s.refresh().unwrap();
    let res = tower::ServiceExt::oneshot(vo::web::router(e.s.clone()), axum::http::Request::get("/tasks/T-0002").body(axum::body::Body::empty()).unwrap()).await.unwrap();
    let html = String::from_utf8_lossy(&axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap()).into_owned();
    assert!(html.contains("Repo code thật") && html.contains("approve_code") && html.contains("keep_branch"), "{html}");

    // CEO duyệt code: đẩy nhánh, PR draft (gh giả), ghi `pr`, gỡ worktree, không merge
    unsafe { std::env::set_var("VO_GH_BIN", FAKE) };
    let ch = Ceo::new(root).task_action("T-0002", &TaskAction::ApproveCode, "ổn").unwrap();
    assert!(ch.flash.contains("https://github.com/fake/repo/pull/7"), "{}", ch.flash);
    assert!(read(root, &format!("{P2}/tasks/T-0002.md")).contains("pr: \"https://github.com/fake/repo/pull/7\""));
    assert!(read(root, "memory/decisions.md").contains("PR draft"));
    assert_eq!(git(&e.remote, &["rev-list", "--count", "vo/T-0002"]), "2", "remote có nhánh");
    let gh = read(&e.code, "gh-args.txt");
    for a in ["create", "--draft", "--base\nmain", "--head\nvo/T-0002"] {
        assert!(gh.contains(a), "thiếu {a}: {gh}");
    }
    assert!(!wt.exists(), "gỡ worktree sau khi tạo PR");
    assert_eq!(git(&e.code, &["rev-list", "--count", "main"]), "1", "không merge vào main");
    assert!(Ceo::new(root).task_action("T-0002", &TaskAction::ApproveCode, "").unwrap_err().to_string().contains("đã có PR"));
}

#[tokio::test(flavor = "multi_thread")]
async fn red_test_returns_task_to_coder_then_blocks() {
    let e = setup("git ls-files --error-unmatch khong-co.txt", &[("T-0002", "engineering", "app", "ok")]);
    let root = &e.root;
    let r = run(&e.s, "T-0002").await;
    assert_eq!(field(root, "T-0002", "status"), "todo", "test đỏ: trả lại ngay, không qua Reviewer");
    assert_eq!(field(root, "T-0002", "attempts"), "1");
    let t = read(root, &format!("{P2}/tasks/T-0002.md"));
    assert!(t.contains("Test đỏ (`git ls-files --error-unmatch khong-co.txt`, mã thoát 1): trả lại engineering (lần 1/2)"), "{t}");
    let j = run_json(root, &r);
    assert_eq!(j["test"]["passed"], false);
    assert_eq!(j["test"]["code"], 1);
    // Dispatcher tự giao lại (dòng Test đỏ không tính là "không tiến triển")
    let o = Office::load(root);
    let q = dispatcher::queue(&o, o.config.as_ref().unwrap(), vo::runner::now(), &[]);
    assert!(q.iter().any(|i| i.target == "T-0002" && i.ready()), "{q:?}");

    // Lần 2: hồ sơ có kết quả test đỏ lần trước, làm tiếp trên cùng nhánh; đỏ nữa thì chặn
    let r2 = run(&e.s, "T-0002").await;
    let profile = read(root, &format!("{}/{r2}.profile.md", run_dir(&r2)));
    assert!(profile.contains(&format!("### Test đỏ ở lần trước ({r})")) && profile.contains("khong-co.txt"), "{profile}");
    assert!(profile.contains("Nhánh đã có 1 commit"), "{profile}");
    assert_eq!(field(root, "T-0002", "status"), "blocked");
    assert_eq!(field(root, "T-0002", "attempts"), "2");
    assert!(field(root, "T-0002", "blocked_reason").contains("Test đỏ"));
}

#[tokio::test(flavor = "multi_thread")]
async fn writing_into_another_tasks_worktree_is_blocked() {
    let e = setup("", &[("T-0002", "engineering", "app", "leave"), ("T-0003", "marketing", "", "wt-intrude T-0002")]);
    let root = &e.root;
    run(&e.s, "T-0002").await;
    assert!(root.join(".vo/worktrees/T-0002/.git").exists());
    let r = run(&e.s, "T-0003").await;
    assert_eq!(field(root, "T-0003", "status"), "blocked");
    let j = run_json(root, &r);
    assert!(j["violations"].to_string().contains("ghi vào worktree không phải của lần chạy này: .vo/worktrees/T-0002/chen.txt"), "{j}");
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_repo_and_missing_repo_dir_are_reported() {
    let e = setup("", &[("T-0002", "engineering", "khac", "ok")]);
    let errs: Vec<String> = rules::validate(&Office::load(&e.root)).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).collect();
    assert!(errs.iter().any(|x| x.contains("`repo: khac` không có trong vo.toml. Chọn: app")), "{errs:?}");
    assert!(e.s.start_run("T-0002").unwrap_err().to_string().contains("không có trong vo.toml"));

    // Repo khai báo nhưng thư mục không phải git repo: không chạy, báo rõ
    let t = read(&e.root, &format!("{P2}/tasks/T-0002.md")).replace("repo: khac", "repo: app");
    w(&e.root, &format!("{P2}/tasks/T-0002.md"), &t);
    fs::remove_dir_all(e.code.join(".git")).unwrap();
    e.s.refresh().unwrap();
    let err = format!("{:#}", e.s.start_run("T-0002").unwrap_err());
    assert!(err.contains("không phải git repo"), "{err}");
    assert_eq!(field(&e.root, "T-0002", "status"), "todo", "không giao việc khi repo hỏng");
}

/// Chạy T-0002 tới `done` (coder rồi Reviewer, test xanh), repo không có remote.
async fn done_without_remote() -> Env {
    let e = setup_with("git ls-files --error-unmatch T-0002.txt", &[("T-0002", "engineering", "app", "ok")], false);
    run(&e.s, "T-0002").await;
    run(&e.s, "T-0002").await;
    assert_eq!(field(&e.root, "T-0002", "status"), "done");
    e
}

fn approve(e: &Env, a: TaskAction) -> Result<vo::ops::Change, String> {
    Ceo::new(&e.root).task_action("T-0002", &a, "").map_err(|x| format!("{x:#}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn no_remote_approve_merges_locally() {
    let e = done_without_remote().await;
    let root = &e.root;
    let o = Office::load(root);
    let rc = &o.config.as_ref().unwrap().repos["app"];
    assert_eq!(vo::repo::approve_mode(root, rc), vo::repo::Approve::Merge, "không có remote = merge trên máy");
    let html = vo::web::repo_panel(&e.s, "T-0002");
    assert!(html.contains("Duyệt code: merge vào main") && html.contains("Giữ nhánh, tôi tự merge"), "{html}");

    let ch = approve(&e, TaskAction::ApproveCode).unwrap();
    let merged = field(root, "T-0002", "merged");
    assert!(!merged.is_empty() && ch.flash.contains(&merged), "{} / {merged}", ch.flash);
    assert_eq!(git(&e.code, &["rev-parse", "--short", "main"]), merged);
    assert!(git(&e.code, &["log", "-1", "--format=%s", "main"]).starts_with("Merge vo/T-0002: Code T-0002 (T-0002, CEO duyệt)"));
    assert_eq!(read(&e.code, "T-0002.txt").trim_end().lines().next().unwrap().split(' ').take(3).collect::<Vec<_>>().join(" "), "code của T-0002", "code đã vào main, working tree cập nhật");
    assert_eq!(git(&e.code, &["branch", "--list", "vo/T-0002"]), "", "xoá nhánh");
    assert!(!root.join(".vo/worktrees/T-0002").exists(), "gỡ worktree");
    assert!(read(root, "memory/decisions.md").contains("merge nhánh `vo/T-0002` vào `main`"));
    assert!(approve(&e, TaskAction::ApproveCode).unwrap_err().contains("đã duyệt code"));
    let html = vo::web::repo_panel(&e.s, "T-0002");
    assert!(html.contains(&format!("git revert -m 1 {merged}")), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn dirty_repo_is_not_merged_and_keep_branch_works() {
    let e = done_without_remote().await;
    let head = git(&e.code, &["rev-parse", "main"]);
    w(&e.code, "README.md", "# Code\nđang sửa dở\n");
    let err = approve(&e, TaskAction::ApproveCode).unwrap_err();
    assert!(err.contains("file đang sửa dở chưa commit (README.md)") && err.contains("Giữ nhánh"), "{err}");
    assert_eq!(git(&e.code, &["rev-parse", "main"]), head, "không merge");
    assert!(read(&e.code, "README.md").contains("đang sửa dở"), "không đụng việc đang dở");
    assert_eq!(field(&e.root, "T-0002", "merged"), "");

    // Nhánh khác đang checkout: cũng không merge
    git(&e.code, &["stash", "-q"]);
    git(&e.code, &["checkout", "-q", "-b", "khac"]);
    assert!(approve(&e, TaskAction::ApproveCode).unwrap_err().contains("đang ở nhánh `khac`"));
    git(&e.code, &["checkout", "-q", "main"]);

    let ch = approve(&e, TaskAction::KeepBranch).unwrap();
    assert!(ch.flash.contains("git merge --no-ff vo/T-0002"), "{}", ch.flash);
    assert_eq!(field(&e.root, "T-0002", "merged"), "branch");
    assert_eq!(git(&e.code, &["rev-list", "--count", "main..vo/T-0002"]), "1", "giữ nhánh");
    assert_eq!(git(&e.code, &["rev-parse", "main"]), head);
    assert!(!e.root.join(".vo/worktrees/T-0002").exists());
    assert!(vo::web::repo_panel(&e.s, "T-0002").contains("giữ nhánh"));
}

#[tokio::test(flavor = "multi_thread")]
async fn conflict_aborts_merge_and_leaves_repo_clean() {
    let e = done_without_remote().await;
    w(&e.code, "T-0002.txt", "bản khác trên main\n");
    git(&e.code, &["add", "-A"]);
    git(&e.code, &["commit", "-q", "-m", "sửa cùng file trên main"]);
    let head = git(&e.code, &["rev-parse", "main"]);
    let err = approve(&e, TaskAction::ApproveCode).unwrap_err();
    assert!(err.contains("Xung đột khi merge `vo/T-0002` vào `main` (T-0002.txt)"), "{err}");
    assert_eq!(git(&e.code, &["rev-parse", "main"]), head);
    assert_eq!(git(&e.code, &["status", "--porcelain"]), "", "đã huỷ merge");
    assert_eq!(field(&e.root, "T-0002", "merged"), "");
    assert!(git(&e.code, &["branch", "--list", "vo/T-0002"]).contains("vo/T-0002"), "nhánh còn để tự merge");
}

#[tokio::test(flavor = "multi_thread")]
async fn red_test_after_merge_on_moved_base_is_undone() {
    let e = done_without_remote().await;
    w(&e.code, "khac.txt", "commit mới trên main\n");
    git(&e.code, &["add", "-A"]);
    git(&e.code, &["commit", "-q", "-m", "main đi tiếp"]);
    let head = git(&e.code, &["rev-parse", "main"]);
    let cfg = read(&e.root, "vo.toml").replace("test = \"git ls-files --error-unmatch T-0002.txt\"", "test = \"git ls-files --error-unmatch khong-co.txt\"");
    w(&e.root, "vo.toml", &cfg);
    let err = approve(&e, TaskAction::ApproveCode).unwrap_err();
    assert!(err.contains("test `git ls-files --error-unmatch khong-co.txt` trên kết quả merge bị đỏ") && err.contains("Đã hoàn tác merge"), "{err}");
    assert_eq!(git(&e.code, &["rev-parse", "main"]), head);
    assert_eq!(git(&e.code, &["status", "--porcelain"]), "");
    assert!(!e.code.join("T-0002.txt").exists());
}
