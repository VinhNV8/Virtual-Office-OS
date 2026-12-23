//! Test vận hành dài hạn (G7): khôi phục khi khởi động, báo cáo, sao lưu, thêm phòng ban. Dùng fake-claude.

use chrono::{NaiveDate, NaiveDateTime};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use vo::model::Level;
use vo::report::{self, Kind};
use vo::runner::{self, Options, RECOVER_LOG};
use vo::rules;
use vo::store::Office;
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

fn task(id: &str, status: &str, owner: &str, fake: &str, log: &str) -> String {
    format!(
        "---\nid: {id}\nproject: P-002\ntitle: Viết {id}\nowner: {owner}\nstatus: {status}\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nViết bài.\nfake: {fake}\n\n## Acceptance Criteria\n- [ ] 600 từ\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n{log}"
    )
}

fn git(root: &Path, a: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(root).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap();
    assert!(o.status.success(), "git {a:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).to_string()
}

/// Office mẫu (trong `<tmp>/office`) + dự án P-002 đang chạy, có git.
fn setup(tasks: &[(&str, String)]) -> (tempfile::TempDir, PathBuf, AppState) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("office");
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
    for (id, text) in tasks {
        w(&root, &format!("{P2}/tasks/{id}.md"), text);
    }
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "khởi tạo"]);
    let s = AppState::new(root.clone());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    (tmp, root, s)
}

fn errors(root: &Path) -> Vec<String> {
    rules::validate(&Office::load(root)).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).collect()
}

fn status(root: &Path, rel: &str) -> String {
    read(root, rel).lines().find_map(|l| l.strip_prefix("status: ")).unwrap_or("").to_string()
}

fn at(s: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
}

fn json_rel(run: &str) -> String {
    format!("runs/{}-{}/{run}.json", &run[4..8], &run[8..10])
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

/// Giả lập app tắt đột ngột: Runner đã giao việc + đã ghi 1 phần stream, nhưng chưa có `RUN-*.json`.
fn crash_mid_run(root: &Path, target: &str) -> String {
    let opts = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    let spec = runner::prepare(root, &opts, target, at("2026-12-03 10:00"), &[]).unwrap();
    let msg = r#"{"type":"assistant","message":{"id":"msg_1","content":[{"type":"text","text":"Đang viết"}],"usage":{"input_tokens":10,"cache_creation_input_tokens":2000,"cache_read_input_tokens":5000,"output_tokens":300}}}"#;
    let init = r#"{"type":"system","subtype":"init","model":"claude-sonnet-test","tools":["Read"]}"#;
    w(root, &spec.log_rel(), &format!("{init}\n{msg}\n"));
    spec.run_id
}

#[tokio::test(flavor = "multi_thread")]
async fn crash_mid_run_is_recovered_and_runs_again() {
    let tf = format!("{P2}/tasks/T-0002.md");
    let (_t, root, _) = setup(&[("T-0002", task("T-0002", "todo", "marketing", "ok", ""))]);
    let run = crash_mid_run(&root, "T-0002");
    assert_eq!(status(&root, &tf), "doing");

    // Mở lại app
    let s = AppState::new(root.clone());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    let notes = s.recover().unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(status(&root, &tf), "todo");
    assert!(read(&root, &tf).contains(&format!("{RECOVER_LOG} ({run})")));
    let j: serde_json::Value = serde_json::from_str(&read(&root, &json_rel(&run))).unwrap();
    assert_eq!(j["exit"], "error");
    assert_eq!(j["task"], "T-0002");
    assert_eq!(j["agent"], "marketing");
    assert_eq!(j["output_tokens"], 300, "token của phần đã chạy vẫn được tính");
    assert_eq!(j["model"], "claude-sonnet-test", "G11 1.6: model lấy từ dòng system/init của .log");
    assert!(git(&root, &["log", "-1", "--format=%s"]).contains("khôi phục"));
    assert_eq!(errors(&root), Vec::<String>::new());
    assert!(s.recover().unwrap().is_empty(), "chạy lại lần 2 không làm gì");

    // Dispatcher giao lại ngay (không coi là "không tiến triển")
    let r2 = s.tick().expect("giao lại sau khôi phục");
    wait(&s, &r2).await;
    assert_eq!(status(&root, &tf), "review");
}

#[test]
fn interrupted_review_and_plan_are_retried() {
    let tf = format!("{P2}/tasks/T-0002.md");
    let (_t, root, s) = setup(&[("T-0002", task("T-0002", "review", "marketing", "ok", ""))]);
    w(&root, "inbox/REQ-0003.md", "---\nid: REQ-0003\ntitle: Mới\nstatus: new\npriority: medium\nneeds_plan_approval: true\ncreated: 2026-12-03\ndeadline: \"\"\nproject: \"\"\n---\n## Kết quả mong muốn\nCó.\n");
    let r1 = crash_mid_run(&root, "T-0002");
    assert!(read(&root, &tf).contains("Giao Reviewer"));
    let notes = s.recover().unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(status(&root, &tf), "review", "task review không đổi trạng thái");
    let j: serde_json::Value = serde_json::from_str(&read(&root, &json_rel(&r1))).unwrap();
    assert_eq!(j["agent"], "reviewer");

    let r2 = crash_mid_run(&root, "REQ-0003");
    assert_eq!(s.recover().unwrap().len(), 1);
    let j: serde_json::Value = serde_json::from_str(&read(&root, &json_rel(&r2))).unwrap();
    assert_eq!(j["agent"], "pm");
    s.refresh().unwrap();
    assert!(s.queue().iter().all(|i| i.ready()), "{:?}", s.queue().iter().map(|i| &i.wait).collect::<Vec<_>>());
}

#[test]
fn finished_and_old_runs_are_not_touched() {
    // Task xong có dòng giao việc kiểu G1 (chỉ có .log, không có .json): không đụng tới
    let old = "- 2026-12-03 10:00 [dispatcher] Giao cho marketing (RUN-20261203-100000)\n- 2026-12-03 10:05 [reviewer] Duyệt\n";
    let (_t, root, s) = setup(&[("T-0002", task("T-0002", "done", "marketing", "ok", old)), ("T-0003", task("T-0003", "todo", "marketing", "ok", ""))]);
    let before = git(&root, &["rev-parse", "HEAD"]);
    assert!(s.recover().unwrap().is_empty());
    assert_eq!(git(&root, &["rev-parse", "HEAD"]), before);
    assert_eq!(git(&root, &["status", "--porcelain"]), "");
}

#[test]
fn interrupted_commit_is_finished() {
    // App tắt sau `git add`, trước `git commit`
    let (_t, root, s) = setup(&[("T-0002", task("T-0002", "todo", "marketing", "ok", ""))]);
    w(&root, "runs/2026-12/RUN-20261203-100000.json", r#"{"id":"RUN-20261203-100000","task":"T-0002","agent":"marketing","started":"2026-12-03T10:00:00","exit":"ok"}"#);
    git(&root, &["add", "runs"]);
    let notes = s.recover().unwrap();
    assert!(notes.iter().any(|n| n.contains("Commit nốt 1 file")), "{notes:?}");
    assert_eq!(git(&root, &["status", "--porcelain"]), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn killed_run_still_counts_tokens() {
    let (_t, root, s) = setup(&[("T-0002", task("T-0002", "todo", "marketing", "budget", ""))]);
    let run = s.tick().unwrap();
    wait(&s, &run).await;
    let j: serde_json::Value = serde_json::from_str(&read(&root, &json_rel(&run))).unwrap();
    assert_eq!(j["exit"], "killed");
    assert!(j["output_tokens"].as_u64().unwrap() >= 300_000, "{j}");
}

#[tokio::test(flavor = "multi_thread")]
async fn daily_and_weekly_reports_from_files() {
    let (_t, root, s) = setup(&[("T-0002", task("T-0002", "todo", "marketing", "ok", ""))]);
    // Chạy tới xong: /work rồi /review
    for _ in 0..2 {
        let r = s.tick().unwrap();
        wait(&s, &r).await;
    }
    assert_eq!(status(&root, &format!("{P2}/tasks/T-0002.md")), "done");
    w(&root, "memory/lessons.md", &format!("# Bài học\n\n## LES-0007 · {} · [marketing]\n- Bối cảnh: T-0002\n- Bài học: Đếm từ bằng wc -w trước khi nộp.\n", runner::now().format("%Y-%m-%d")));

    let o = Office::load(&root);
    let cfg = o.config.clone().unwrap();
    let now = runner::now();
    let d = report::daily(&o, &cfg, now.date(), now);
    assert!(d.contains("T-0002 · Viết T-0002 · marketing"), "{d}");
    assert!(d.contains("| marketing |") && d.contains("| reviewer |"), "{d}");
    assert!(!d.contains("| P-002 · Blog |"), "task cuối đã duyệt: hệ thống đóng dự án, không còn trong Dự án đang mở. {d}");
    assert!(d.contains("LES-0007 [marketing]: Đếm từ"), "{d}");
    let wk = report::weekly(&o, &cfg, now.date(), now);
    assert!(wk.contains("## So với tuần trước") && wk.contains("| Task xong |"), "{wk}");
    assert!(wk.contains("T-0002 · Viết T-0002"), "{wk}");
    assert!(wk.contains("Token trung bình mỗi task xong"), "{wk}");
    // G11 1.6: 2 lần chạy fake, mỗi lần đọc cache 5.000 và báo $0,01
    assert!(wk.contains("| Token mới |"), "{wk}");
    assert!(wk.contains("| Đọc cache | 10.000 | 0 | +10.000 |"), "{wk}");
    assert!(wk.contains("| Chi phí quy đổi (USD) | 0,02 | 0,00 | +0,02 |"), "{wk}");
    assert!(wk.contains("`[budget] count_cache_reads = false`") && wk.contains("cost_usd_equivalent"), "{wk}");

    // Nút "Viết báo cáo hôm nay": ghi file + commit
    let p = s.write_report(Kind::Daily).unwrap();
    assert_eq!(p, report::path(Kind::Daily, now.date()));
    assert!(git(&root, &["log", "-1", "--format=%s"]).starts_with("report:"));
}

#[test]
fn reports_are_due_on_schedule() {
    let (_t, root, _s) = setup(&[]);
    let o = Office::load(&root);
    let cfg = o.config.clone().unwrap();
    let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
    // Thứ Năm 03/12 trước 18:00: chưa có gì (hôm qua không hoạt động, thứ Sáu tuần trước cũng không)
    assert_eq!(report::due(&o, &cfg, at("2026-12-03 10:00")), vec![]);
    assert_eq!(report::due(&o, &cfg, at("2026-12-03 18:00")), vec![(Kind::Daily, d(2026, 12, 3))]);
    // Thứ Sáu 04/12 9:00 (máy tắt tối qua): viết bù báo cáo hôm qua (có hoạt động)
    assert_eq!(report::due(&o, &cfg, at("2026-12-04 09:00")), vec![(Kind::Daily, d(2026, 12, 3))]);
    assert_eq!(
        report::due(&o, &cfg, at("2026-12-04 18:30")),
        vec![(Kind::Daily, d(2026, 12, 3)), (Kind::Daily, d(2026, 12, 4)), (Kind::Weekly, d(2026, 12, 4))]
    );
    // Thứ Hai 07/12: báo cáo tuần trước còn thiếu thì viết bù
    assert!(report::due(&o, &cfg, at("2026-12-07 09:00")).contains(&(Kind::Weekly, d(2026, 12, 4))));
    // Đã có file (ví dụ CEO chạy /report) thì không ghi đè
    w(&root, "reports/daily/2026-12-03.md", "# tay\n");
    assert_eq!(report::due(&o, &cfg, at("2026-12-03 19:00")), vec![]);
}

#[test]
fn chores_write_report_then_backup_once_a_day() {
    let (tmp, root, s) = setup(&[]);
    let now = at("2026-12-03 18:05");
    let notes = s.chores(now);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[0].contains("reports/daily/2026-12-03.md"), "{notes:?}");
    assert!(notes[1].starts_with("Đã sao lưu"), "{notes:?}");
    assert!(read(&root, "reports/daily/2026-12-03.md").starts_with("# Báo cáo ngày 2026-12-03"));
    assert_eq!(git(&root, &["status", "--porcelain"]), "", "báo cáo đã commit");

    let backups: Vec<PathBuf> = fs::read_dir(tmp.path().join("backups")).unwrap().flatten().map(|e| e.path()).collect();
    assert_eq!(backups.len(), 1);
    // Bản sao lưu khôi phục được bằng git clone, có cả commit báo cáo
    let back = tmp.path().join("khoi-phuc");
    let o = Command::new("git").arg("clone").arg("-q").arg(&backups[0]).arg(&back).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(back.join("reports/daily/2026-12-03.md").is_file());

    assert!(s.chores(at("2026-12-03 18:35")).is_empty(), "không viết/sao lưu lại trong ngày");
}

#[test]
fn backup_keeps_newest_and_needs_commits() {
    let (tmp, root, _s) = setup(&[]);
    let mut cfg = Office::load(&root).config.unwrap();
    cfg.backup.keep = 2;
    for m in ["10:00", "11:00", "12:00"] {
        vo::backup::run(&root, &cfg, at(&format!("2026-12-03 {m}"))).unwrap();
    }
    let mut names: Vec<String> = fs::read_dir(tmp.path().join("backups")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    names.sort();
    assert_eq!(names, vec!["office-20261203-1100.bundle", "office-20261203-1200.bundle"]);

    let empty = tmp.path().join("trong");
    fs::create_dir_all(&empty).unwrap();
    git(&empty, &["init", "-q"]);
    let e = vo::backup::run(&empty, &cfg, at("2026-12-03 10:00")).unwrap_err();
    assert!(e.to_string().contains("chưa có commit"), "{e}");
}

#[test]
fn backup_works_without_git_on_path() {
    // G11 1.2: PATH không có git. `[git] bin` chỉ đường thì `vo backup` vẫn chạy
    let (tmp, root, _s) = setup(&[]);
    let real = vo::git::find_bin("").expect("máy test cần có git");
    let toml = format!("{}\n[git]\nbin = '{}'\n", read(&root, "vo.toml"), real.display());
    w(&root, "vo.toml", &toml);
    git(&root, &["commit", "-q", "-am", "git bin"]);
    let sys = std::env::var("SystemRoot").map(|r| format!(r"{r}\System32")).unwrap_or_else(|_| "/usr/bin/nonexistent".into());
    let o = Command::new(env!("CARGO_BIN_EXE_vo")).arg("--office").arg(&root).arg("backup").env("PATH", &sys).output().unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert_eq!(fs::read_dir(tmp.path().join("backups")).unwrap().count(), 1);
}

/// `vo serve` chạy nền; chờ tới khi in dòng "đang chạy" (đã giữ khoá và mở cổng).
fn start_serve(root: &Path, port: u16) -> std::process::Child {
    use std::io::{BufRead, BufReader};
    let mut c = Command::new(env!("CARGO_BIN_EXE_vo"))
        .arg("--office")
        .arg(root)
        .args(["serve", "--port", &port.to_string()])
        .env("VO_CLAUDE_BIN", FAKE)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(c.stdout.take().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert!(out.read_line(&mut line).unwrap() > 0, "vo serve thoát sớm");
        if line.contains("đang chạy: http://") {
            break;
        }
    }
    // Đọc tiếp cho khỏi đầy ống
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
    c
}

#[test]
fn second_serve_on_same_office_is_refused() {
    // G11 1.1: bản 2 trên cùng office/ bị từ chối, nêu PID và cổng bản 1; bản 1 chết đột ngột thì bản sau chiếm được khoá
    let (_tmp, root, _s) = setup(&[]);
    w(&root, ".vo/dispatcher-paused", "");
    let port = || std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let p1: u16 = port();
    let mut first = start_serve(&root, p1);
    let o = Command::new(env!("CARGO_BIN_EXE_vo")).arg("--office").arg(&root).args(["serve", "--port", &port().to_string()]).output().unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{err}");
    assert!(err.contains(&format!("PID {}", first.id())) && err.contains(&format!("cổng {p1}")), "{err}");
    assert_eq!(vo::lock::held(&root).flatten().map(|h| h.pid), Some(first.id()));
    // G11 1.8: `vo doctor` thấy server đang chạy
    let d = Command::new(env!("CARGO_BIN_EXE_vo")).arg("--office").arg(&root).arg("doctor").output().unwrap();
    let out = String::from_utf8_lossy(&d.stdout);
    assert!(out.contains(&format!("`vo serve` đang chạy: PID {}, http://127.0.0.1:{p1}", first.id())), "{out}");

    first.kill().unwrap(); // tắt đột ngột, không dọn gì
    first.wait().unwrap();
    assert!(root.join(".vo/server.lock").exists(), "file khoá cũ còn đó");
    assert_eq!(vo::lock::held(&root), None, "khoá tự nhả khi tiến trình chết");
    let mut second = start_serve(&root, port());
    assert_eq!(vo::lock::held(&root).flatten().map(|h| h.pid), Some(second.id()));
    second.kill().unwrap();
    second.wait().unwrap();
}

#[test]
fn doctor_reports_and_exit_code() {
    // G11 1.8: office mẫu đủ file: không có LỖI về dữ liệu/git; claude giả qua VO_CLAUDE_BIN
    let (_tmp, root, _s) = setup(&[]);
    let d = Command::new(env!("CARGO_BIN_EXE_vo")).arg("--office").arg(&root).arg("doctor").env("VO_CLAUDE_BIN", FAKE).output().unwrap();
    let out = String::from_utf8_lossy(&d.stdout);
    for s in ["OK        Dữ liệu office/ hợp lệ", "OK        Claude CLI: ", "OK        git: ", "OK        Mọi file trong office/ đã commit", "Chưa có bản sao lưu nào", "Không có `vo serve` nào", "Tổng: "] {
        assert!(out.contains(s), "thiếu {s:?}:\n{out}");
    }
    assert_eq!(d.status.code(), Some(0), "{out}");

    // Thiếu gần hết: vẫn in đủ, mã thoát 1
    w(&root, "vo.toml", "[office\nhỏng");
    fs::remove_dir_all(root.join(".git")).unwrap();
    let d = Command::new(env!("CARGO_BIN_EXE_vo")).arg("--office").arg(&root).arg("doctor").env("VO_CLAUDE_BIN", root.join("khong-co.exe")).output().unwrap();
    let out = String::from_utf8_lossy(&d.stdout);
    assert_eq!(d.status.code(), Some(1), "{out}");
    assert!(out.contains("vo.toml lỗi") && out.contains("chưa là git repo") && out.contains("Tổng: "), "{out}");
}

#[tokio::test(flavor = "multi_thread")]
async fn new_department_needs_only_files() {
    // G7.5: thêm vai trò Finance = thêm agents/roles/finance.md + [agents.finance] trong vo.toml. Không sửa code.
    let log = "- 2026-12-03 09:31 [finance] Đọc yêu cầu\n";
    let (_t, root, _) = setup(&[("T-0002", task("T-0002", "todo", "finance", "ok", log))]);
    w(&root, "agents/roles/finance.md", "# Finance\n");
    let toml = read(&root, "vo.toml")
        + "\n[agents.finance]\nenabled = true\nweekly_tokens = 1_000_000\nallowed_tools = [\"Read\", \"Write\", \"Edit\"]\nwrite = [\"projects/**/outputs/**\", \"<task>\"]\n";
    w(&root, "vo.toml", &toml);
    let issues = rules::validate(&Office::load(&root));
    assert!(issues.is_empty(), "{:?}", issues.iter().map(|i| i.to_string()).collect::<Vec<_>>());

    let s = AppState::new(root.clone());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    let r = s.tick().unwrap();
    assert_eq!(s.run_handle(&r).unwrap().spec.agent, "finance");
    wait(&s, &r).await;
    assert_eq!(status(&root, &format!("{P2}/tasks/T-0002.md")), "review");
}

#[tokio::test(flavor = "multi_thread")]
async fn role_and_dept_profile_is_injected() {
    // Vai trò × phòng ban: Rust ghép agents/roles/<owner>.md + agents/depts/<dept>.md vào --append-system-prompt-file
    let mut t = task("T-0002", "todo", "marketing", "ok", "");
    t = t.replace("owner: marketing\n", "owner: marketing\ndept: sales\n");
    let (_t, root, s) = setup(&[("T-0002", t)]);
    w(&root, "agents/depts/sales.md", "# Phòng Sales\n\nGIỌNG-VĂN-SALES\n");
    let toml = read(&root, "vo.toml").replace("[agents.marketing]\n", "[agents.marketing]\nmodel = \"haiku\"\n")
        + "\n[depts.sales]\nenabled = true\nweekly_tokens = 0\n";
    w(&root, "vo.toml", &toml);
    assert_eq!(errors(&root), Vec::<String>::new());

    s.refresh().unwrap();
    let r = s.tick().unwrap();
    let spec = s.run_handle(&r).unwrap().spec.clone();
    assert_eq!((spec.agent.as_str(), spec.dept.as_str()), ("marketing", "sales"));
    let i = spec.args.iter().position(|a| a == "--append-system-prompt-file").expect("thiếu --append-system-prompt-file");
    let profile = fs::read_to_string(&spec.args[i + 1]).unwrap();
    assert!(profile.contains("agents/roles/marketing.md") && profile.contains("GIỌNG-VĂN-SALES"), "{profile}");
    let m = spec.args.iter().position(|a| a == "--model").expect("thiếu --model");
    assert_eq!(spec.args[m + 1], "haiku");
    wait(&s, &r).await;
    let j: serde_json::Value = serde_json::from_str(&read(&root, &json_rel(&r))).unwrap();
    assert_eq!(j["dept"], "sales");
    assert!(root.join(json_rel(&r).replace(".json", ".profile.md")).exists());

    // Reviewer được nạp thêm vai trò của người làm (để lấy Tiêu chí duyệt) và phòng ban
    let p = runner::profile(&root, "reviewer", "sales", Some("marketing"), None).unwrap();
    assert!(p.contains("agents/roles/reviewer.md") && p.contains("agents/roles/marketing.md") && p.contains("GIỌNG-VĂN-SALES"));
}

#[test]
fn dept_rules() {
    // Phòng ban lạ trong task = lỗi; phòng ban tắt = không giao việc mới
    let mut t = task("T-0002", "todo", "marketing", "ok", "");
    t = t.replace("owner: marketing\n", "owner: marketing\ndept: sales\n");
    let (_t, root, _s) = setup(&[("T-0002", t)]);
    assert!(errors(&root).iter().any(|e| e.contains("`dept: sales` không phải phòng ban")), "{:?}", errors(&root));

    w(&root, "agents/depts/sales.md", "# Sales\n");
    w(&root, "vo.toml", &(read(&root, "vo.toml") + "\n[depts.sales]\nenabled = false\n"));
    assert_eq!(errors(&root), Vec::<String>::new());
    let opts = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    let e = runner::prepare(&root, &opts, "T-0002", at("2026-12-03 10:00"), &[]).unwrap_err();
    assert!(e.to_string().contains("Phòng ban sales đang tắt"), "{e}");
}
