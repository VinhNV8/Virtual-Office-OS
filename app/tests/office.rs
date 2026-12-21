//! Test với dữ liệu thật từ G1 (`tests/fixtures/office-sample/`).
//! Mỗi test chép mẫu ra thư mục tạm (tên có dấu cách), sửa hỏng 1 chỗ, rồi kiểm tra báo đúng file và dòng.

use std::fs;
use std::path::{Path, PathBuf};
use vo::model::{Issue, Level, TaskStatus};
use vo::store::Office;
use vo::{index, rules};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");
const TASK: &str = "projects/P-001-gioi-thieu-cong-ty/tasks/T-0001.md";
const PROJECT: &str = "projects/P-001-gioi-thieu-cong-ty/project.md";

fn copy_sample() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("office có dấu cách");
    for e in walkdir::WalkDir::new(SAMPLE).into_iter().flatten() {
        let rel = e.path().strip_prefix(SAMPLE).unwrap();
        let dst = root.join(rel);
        if e.file_type().is_dir() {
            fs::create_dir_all(&dst).unwrap();
        } else {
            fs::copy(e.path(), &dst).unwrap();
        }
    }
    (tmp, root)
}

fn edit(root: &Path, rel: &str, from: &str, to: &str) {
    let p = root.join(rel);
    let s = fs::read_to_string(&p).unwrap();
    assert!(s.contains(from), "không thấy `{from}` trong {rel}");
    fs::write(&p, s.replacen(from, to, 1)).unwrap();
}

fn errors(root: &Path) -> Vec<Issue> {
    rules::validate(&Office::load(root)).into_iter().filter(|i| i.level == Level::Error).collect()
}

fn add_task(root: &Path, id: &str, status: &str, depends: &str) {
    let text = fs::read_to_string(root.join(TASK))
        .unwrap()
        .replacen("id: T-0001", &format!("id: {id}"), 1)
        .replacen("status: done", &format!("status: {status}"), 1)
        .replacen("depends_on: []", &format!("depends_on: {depends}"), 1);
    fs::write(root.join(format!("projects/P-001-gioi-thieu-cong-ty/tasks/{id}.md")), text).unwrap();
}

#[test]
fn sample_is_clean() {
    let o = Office::load(Path::new(SAMPLE));
    let issues = rules::validate(&o);
    assert!(issues.is_empty(), "{issues:#?}");
    assert_eq!((o.requests.len(), o.projects.len(), o.tasks.len()), (1, 1, 1));
    let t = &o.tasks[0];
    assert_eq!(t.status, TaskStatus::Done);
    assert_eq!(t.attempts, 1);
    assert_eq!((t.criteria_done, t.criteria_total), (5, 5));
    assert!(t.log.len() >= 8);
}

#[test]
fn bad_status_points_to_line() {
    let (_t, root) = copy_sample();
    edit(&root, TASK, "status: done", "status: xong");
    let e = errors(&root);
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].path, TASK);
    assert_eq!(e[0].line, 6);
    assert!(e[0].message.contains("xong"));
    assert!(e[0].to_string().starts_with(&format!("{TASK}:6: lỗi:")));
}

#[test]
fn crlf_and_bom_still_valid() {
    let (_t, root) = copy_sample();
    let p = root.join(TASK);
    let s = fs::read_to_string(&p).unwrap().replace('\n', "\r\n");
    fs::write(&p, format!("\u{feff}{s}")).unwrap();
    assert!(errors(&root).is_empty());
    assert_eq!(Office::load(&root).tasks[0].title, "Viết trang giới thiệu công ty");
}

#[test]
fn missing_field_and_bad_yaml() {
    let (_t, root) = copy_sample();
    edit(&root, TASK, "owner: marketing\n", "");
    edit(&root, PROJECT, "budget_tokens: 150000", "budget_tokens: [nhiều");
    let e = errors(&root);
    assert!(e.iter().any(|i| i.path == TASK && i.message.contains("`owner`")), "{e:#?}");
    assert!(e.iter().any(|i| i.path == PROJECT && i.message.starts_with("YAML lỗi")), "{e:#?}");
}

#[test]
fn id_mismatch_and_duplicate() {
    let (_t, root) = copy_sample();
    add_task(&root, "T-0002", "todo", "[]");
    edit(&root, "projects/P-001-gioi-thieu-cong-ty/tasks/T-0002.md", "id: T-0002", "id: T-0001");
    let e = errors(&root);
    assert!(e.iter().any(|i| i.message.contains("không khớp tên file")), "{e:#?}");
    assert!(e.iter().any(|i| i.message.contains("trùng")), "{e:#?}");
}

#[test]
fn missing_dependency_and_cycle() {
    let (_t, root) = copy_sample();
    add_task(&root, "T-0002", "todo", "[T-0003]");
    add_task(&root, "T-0003", "todo", "[T-0002]");
    add_task(&root, "T-0004", "todo", "[T-0099]");
    let e = errors(&root);
    assert!(e.iter().any(|i| i.message.contains("vòng phụ thuộc: T-0002 → T-0003 → T-0002")), "{e:#?}");
    assert!(e.iter().any(|i| i.path.ends_with("T-0004.md") && i.message.contains("T-0099") && i.line == 8), "{e:#?}");
}

#[test]
fn blocked_needs_reason_and_owner_must_exist() {
    let (_t, root) = copy_sample();
    edit(&root, TASK, "status: done", "status: blocked");
    edit(&root, TASK, "owner: marketing", "owner: sales");
    let e = errors(&root);
    assert!(e.iter().any(|i| i.message.contains("blocked_reason") && i.line == 13), "{e:#?}");
    assert!(e.iter().any(|i| i.message.contains("sales") && i.line == 5), "{e:#?}");
}

#[test]
fn broken_references() {
    let (_t, root) = copy_sample();
    edit(&root, PROJECT, "request: REQ-0001", "request: REQ-0009");
    edit(&root, "inbox/REQ-0001.md", "project: P-001", "project: P-002");
    edit(&root, TASK, "project: P-001", "project: P-007");
    let e = errors(&root);
    for needle in ["REQ-0009", "P-002", "P-007"] {
        assert!(e.iter().any(|i| i.message.contains(needle)), "thiếu lỗi {needle}: {e:#?}");
    }
}

#[test]
fn bad_log_line_is_warning() {
    let (_t, root) = copy_sample();
    let p = root.join(TASK);
    fs::write(&p, fs::read_to_string(&p).unwrap() + "- hôm nay [marketing] quên giờ\n").unwrap();
    let all = rules::validate(&Office::load(&root));
    assert!(all.iter().all(|i| i.level == Level::Warning));
    assert!(all.iter().any(|i| i.message.starts_with("Log sai format")), "{all:#?}");
}

#[test]
fn reindex_is_rebuildable() {
    let (_t, root) = copy_sample();
    let db = index::db_path(&root);
    let o = Office::load(&root);
    let mut c = index::open(&db).unwrap();
    let first = index::reindex(&mut c, &o).unwrap();
    let again = index::reindex(&mut c, &o).unwrap();
    assert_eq!(first, again);
    assert_eq!((first.tasks, first.projects, first.requests), (1, 1, 1));
    let status: String = c.query_row("SELECT status FROM tasks WHERE id='T-0001'", [], |r| r.get(0)).unwrap();
    assert_eq!(status, "done");
    let n: i64 = c.query_row("SELECT COUNT(*) FROM events WHERE ref_id='T-0001'", [], |r| r.get(0)).unwrap();
    assert!(n >= 8);
}

#[test]
fn runs_json_indexed() {
    let (_t, root) = copy_sample();
    fs::write(
        root.join("runs/2026-12/RUN-20261203-141613.json"),
        r#"{"id":"RUN-20261203-141613","task":"T-0001","agent":"marketing","started":"2026-12-03T14:16:13+07:00",
           "ended":"2026-12-03T14:16:52+07:00","duration_ms":39000,"num_turns":19,"input_tokens":20,
           "cache_creation_tokens":21000,"cache_read_tokens":142000,"output_tokens":600,
           "cost_usd_equivalent":0.25,"session_id":"x","exit":"ok","summary":"Sửa xong"}"#,
    )
    .unwrap();
    fs::write(root.join("runs/2026-12/RUN-20261203-150000.json"), r#"{"id":"RUN-x","task":"T-0001","agent":"pm","started":"","exit":"tốt"}"#).unwrap();
    let o = Office::load(&root);
    assert_eq!(o.runs.len(), 2);
    let e = errors(&root);
    assert!(e.len() == 1 && e[0].message.contains("tốt"), "{e:#?}");
    let mut c = index::open(&index::db_path(&root)).unwrap();
    assert_eq!(index::reindex(&mut c, &o).unwrap().runs, 2);
}

/// DoD G2: reindex < 1 giây với 500 file. Chạy bản release:
/// `cargo test --release --test office -- --ignored`
#[test]
#[ignore]
fn reindex_500_files_under_1s() {
    let (_t, root) = copy_sample();
    for i in 2..=500 {
        add_task(&root, &format!("T-{i:04}"), "todo", "[T-0001]");
    }
    let t = std::time::Instant::now();
    let o = Office::load(&root);
    let issues = rules::validate(&o);
    let mut c = index::open(&index::db_path(&root)).unwrap();
    let n = index::reindex(&mut c, &o).unwrap();
    let ms = t.elapsed().as_millis();
    println!("500 task: đọc + kiểm tra + reindex = {ms} ms");
    assert_eq!(n.tasks, 500);
    assert!(issues.iter().all(|i| i.level == Level::Warning));
    assert!(ms < 1000, "{ms} ms");
}
