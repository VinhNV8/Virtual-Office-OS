//! G15 bước B: luật máy chạy trước Reviewer (`agents/kiem-tra.toml`). Chạy bằng fake-claude, không tốn quota.
//! Kịch bản `ok` của fake-claude ghi `outputs/<task>.md` = "# Kết quả <task>" (4 từ) rồi chuyển task sang `review`.

use chrono::NaiveDate;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use vo::model::Level;
use vo::runner::Options;
use vo::store::Office;
use vo::web::AppState;
use vo::{checks, metrics, rules};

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

/// Task `marketing` của P-002, mục Output là `output` (nguyên văn).
fn task(id: &str, output: &str) -> String {
    format!(
        "---\nid: {id}\nproject: P-002\ntitle: Viết {id}\nowner: marketing\nstatus: todo\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nViết bài.\nfake: ok\n\n## Acceptance Criteria\n- [ ] 600 từ\n\n## Output\n{output}\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n"
    )
}

/// Office mẫu + P-002 + 1 task + file luật, có git.
fn setup(output: &str, rules_toml: &str) -> (tempfile::TempDir, PathBuf, AppState) {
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
    w(&root, &format!("{P2}/tasks/T-0002.md"), &task("T-0002", output));
    if !rules_toml.is_empty() {
        w(&root, checks::FILE, rules_toml);
    }
    let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap().status.success());
    g(&["init", "-q", "-b", "main"]);
    g(&["add", "-A"]);
    g(&["commit", "-q", "-m", "khởi tạo"]);
    let s = AppState::new(root.clone());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    (tmp, root, s)
}

async fn run(s: &AppState) -> String {
    let run = s.start_run("T-0002").unwrap();
    for _ in 0..600 {
        if s.run_handle(&run).unwrap().done() {
            return run;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{run} không kết thúc");
}

fn field(root: &Path, key: &str) -> String {
    let t = read(root, &format!("{P2}/tasks/T-0002.md"));
    t.lines().find_map(|l| l.strip_prefix(&format!("{key}: "))).unwrap_or("").trim().to_string()
}

fn log_lines(root: &Path) -> Vec<String> {
    read(root, &format!("{P2}/tasks/T-0002.md")).lines().filter(|l| l.contains("[system] Kiểm tra máy")).map(String::from).collect()
}

const RULES: &str = r#"
[[luat]]
ma = "K-001"
tu = "LES-0007"
vai_tro = ["marketing"]
loai = "co_file"
duong_dan = "outputs/{task}/README.md"
thong_bao = "Thiếu README.md"

[[luat]]
ma = "K-002"
tu = "LES-0002"
loai = "co_tieu_de"
thong_bao = "File output thiếu tiêu đề bắt buộc"

[[luat]]
ma = "K-003"
tu = "LES-0001"
loai = "so_tu"
thong_bao = "Số từ ngoài khoảng yêu cầu"

[[luat]]
ma = "K-004"
vai_tro = ["reviewer"]
loai = "co_file"
duong_dan = "khong-ap-cho-marketing.md"
"#;

#[tokio::test(flavor = "multi_thread")]
async fn failed_rules_return_to_maker_then_block_without_reviewer() {
    let (_t, root, s) = setup("- outputs/T-0002.md: 300–600 từ; ## Mở đầu, ## Kết", RULES);
    let r1 = run(&s).await;
    assert_eq!((field(&root, "status"), field(&root, "attempts")), ("todo".into(), "1".into()), "trượt lần 1: về Cần làm");
    let l = log_lines(&root);
    assert_eq!(l.len(), 1, "{l:?}");
    assert!(l[0].contains("[system] Kiểm tra máy: trả lại marketing (lần 1/2), không qua Reviewer: K-001 Thiếu README.md: không có `projects/P-002-blog/outputs/T-0002/README.md`"), "{}", l[0]);
    assert!(l[0].contains("K-002 File output thiếu tiêu đề bắt buộc: `projects/P-002-blog/outputs/T-0002.md` thiếu \"## Mở đầu\", \"## Kết\""), "{}", l[0]);
    assert!(l[0].contains("K-003 Số từ ngoài khoảng yêu cầu: `projects/P-002-blog/outputs/T-0002.md` có 4 từ (đếm như `wc -w`), cần 300–600"), "{}", l[0]);
    assert!(!l[0].contains("K-004"), "luật của vai trò khác không áp");
    assert!(l[0].ends_with(&format!("({r1})")));
    assert!(!read(&root, &format!("{P2}/tasks/T-0002.md")).contains("[reviewer]"), "không qua Reviewer");

    // Lần 2: hồ sơ có luật và lần trượt trước; trượt nữa thì chặn (max_attempts = 2)
    let r2 = run(&s).await;
    let profile = walkdir::WalkDir::new(root.join("runs")).into_iter().flatten().find(|e| e.file_name().to_string_lossy() == format!("{r2}.profile.md")).unwrap();
    let profile = fs::read_to_string(profile.path()).unwrap();
    assert!(profile.contains("## Kiểm tra máy") && profile.contains("- K-001: có file `outputs/T-0002/README.md`") && !profile.contains("K-004"), "{profile}");
    assert!(profile.contains("### Kiểm tra máy trượt ở lần trước") && profile.contains("K-003"), "{profile}");
    assert_eq!((field(&root, "status"), field(&root, "attempts")), ("blocked".into(), "2".into()));
    assert!(field(&root, "blocked_reason").contains("Kiểm tra máy lần 2/2"), "{}", field(&root, "blocked_reason"));
    assert!(log_lines(&root)[1].contains("[system] Kiểm tra máy: chặn task (lần 2/2): K-001"));

    // Mọi thay đổi đã commit, dữ liệu hợp lệ
    let st = Command::new("git").arg("-C").arg(&root).args(["status", "--porcelain"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&st.stdout), "");
    let errs: Vec<String> = rules::validate(&Office::load(&root)).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).collect();
    assert_eq!(errs, Vec::<String>::new());

    // Số đo bước A: 2 lần trượt, tách theo mã luật
    let o = Office::load(&root);
    let today = chrono::Local::now().date_naive();
    let q = metrics::role_quality(&o, o.config.as_ref().unwrap(), today - chrono::Duration::days(1), today);
    let m = &q.iter().find(|(r, _)| r == "marketing").unwrap().1;
    assert_eq!(m.returns.get("Kiểm tra máy K-001"), Some(&(2, vec!["T-0002".to_string()])), "{:?}", m.returns);
    assert_eq!(m.returns.get("Kiểm tra máy K-003").map(|x| x.0), Some(2));
}

#[tokio::test(flavor = "multi_thread")]
async fn passing_rules_keep_review_for_reviewer() {
    let rules = "[[luat]]\nma = \"K-001\"\nloai = \"co_file\"\nduong_dan = \"outputs/{task}.md\"\n\n[[luat]]\nma = \"K-002\"\nloai = \"co_tieu_de\"\n";
    // File có `# Kết quả T-0002` (cấp 1). Khai `## Kết quả T-0002` (cấp 2) thì không khớp: so cả dòng, kể cả số dấu #
    let (_t, root, s) = setup("- outputs/T-0002.md: ## Kết quả T-0002", rules);
    run(&s).await;
    assert_eq!(field(&root, "status"), "todo", "## khác # nên K-002 trượt");

    let (_t2, root2, s2) = setup("- outputs/T-0002.md: 1–10 từ", &format!("{rules}\n[[luat]]\nma = \"K-003\"\nloai = \"so_tu\"\n"));
    run(&s2).await;
    assert_eq!(field(&root2, "status"), "review", "cả 2 luật áp được đều đạt (co_tieu_de không có khai báo: bỏ qua)");
    let l = log_lines(&root2);
    assert_eq!(l.len(), 1);
    assert!(l[0].contains("[system] Kiểm tra máy: đạt 2 luật, chờ Reviewer"), "{}", l[0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_rules_file_or_disabled_changes_nothing() {
    let (_t, root, s) = setup("- outputs/T-0002.md", "");
    run(&s).await;
    assert_eq!(field(&root, "status"), "review");
    assert!(log_lines(&root).is_empty());

    let (_t2, root2, s2) = setup("- outputs/T-0002.md", RULES);
    let toml = read(&root2, "vo.toml") + "\n[checks]\nenabled = false\n";
    w(&root2, "vo.toml", &toml);
    Command::new("git").arg("-C").arg(&root2).args(["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qam", "tắt luật máy"]).output().unwrap();
    s2.refresh().unwrap();
    run(&s2).await;
    assert_eq!(field(&root2, "status"), "review", "[checks] enabled = false: không kiểm");
    assert!(log_lines(&root2).is_empty());
}

#[test]
fn broken_rules_are_reported_and_skipped() {
    let (_t, root, _s) = setup("- outputs/T-0002.md", "[[luat]]\nma = \"K-1\"\nloai = \"co_file\"\nduong_dan = \"a\"\n\n[[luat]]\nma = \"K-002\"\nloai = \"la\"\n\n[[luat]]\nma = \"K-003\"\nloai = \"co_file\"\n\n[[luat]]\nma = \"K-004\"\nvai_tro = [\"khong-co\"]\nloai = \"so_tu\"\n");
    let l = checks::load(&root);
    assert_eq!(l.rules.iter().map(|r| r.ma.as_str()).collect::<Vec<_>>(), ["K-004"]);
    assert_eq!(l.problems.len(), 3, "{:?}", l.problems);
    let issues = rules::validate(&Office::load(&root));
    let on: Vec<_> = issues.iter().filter(|i| i.to_string().contains("kiem-tra.toml")).collect();
    assert_eq!(on.iter().filter(|i| i.level == Level::Error).count(), 3, "{on:?}");
    assert!(on.iter().any(|i| i.level == Level::Warning && i.to_string().contains("khong-co")), "{on:?}");

    w(&root, checks::FILE, "[[luat]\nma = ");
    assert!(checks::load(&root).problems[0].starts_with("không đọc được TOML"));
}

#[test]
fn agent_can_never_write_rules_file() {
    // Kể cả khi vo.toml cho ghi cả agents/** (cấu hình nhầm)
    let scope = vec!["agents/**".to_string(), "projects/P/tasks/T-0001.md".into()];
    assert!(!vo::guard::allowed(&scope, checks::FILE));
    assert!(vo::guard::allowed(&scope, "agents/roles/pm.md"));
}

#[test]
fn proposal_with_unknown_dept_is_dropped() {
    let (_t, root, _s) = setup("- outputs/T-0002.md", "");
    let toml = read(&root, "vo.toml") + "\n[autonomy]\nenabled = true\n\n[depts.facebook]\nenabled = true\n";
    w(&root, "vo.toml", &toml);
    w(&root, "agents/depts/facebook.md", "# Facebook\n");
    let t = read(&root, &format!("{P2}/tasks/T-0002.md"))
        .replace("status: todo", "status: done")
        .replace("## Log\n", "## Đề xuất\n### Viết bài A\n- Phòng ban: engineering\n- Token: 100000\n- Lý do: x `knowledge/products.md`\n- Kết quả mong muốn: y\n\n### Viết bài B\n- Phòng ban: facebook\n- Token: 100000\n- Lý do: x `knowledge/products.md`\n- Kết quả mong muốn: y\n\n## Log\n")
        + "- 2026-12-03 10:00 [reviewer] Duyệt\n";
    w(&root, &format!("{P2}/tasks/T-0002.md"), &t);
    let now = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap().and_hms_opt(11, 0, 0).unwrap();
    vo::proposal::harvest(&root, now).unwrap();
    let t = read(&root, &format!("{P2}/tasks/T-0002.md"));
    let line = t.lines().find(|l| l.contains("[system] Đề xuất:")).unwrap_or_else(|| panic!("{t}"));
    assert!(line.contains("\"Viết bài A\": phòng ban `engineering` không có trong agents/depts/"), "{line}");
    let o = Office::load(&root);
    assert_eq!(o.proposals.iter().map(|p| (p.title.as_str(), p.dept.as_str())).collect::<Vec<_>>(), [("Viết bài B", "facebook")]);
}
