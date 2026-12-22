//! G15 bước A: số đo chất lượng theo vai trò (`metrics::role_quality`) và bảng trong báo cáo tuần.
//! Dữ liệu: office mẫu G1 (T-0001 của marketing, bị Reviewer trả lại 1 lần rồi đạt), thêm task và lần chạy giả.

use chrono::NaiveDate;
use std::fs;
use std::path::{Path, PathBuf};
use vo::metrics::{self, RoleQuality};
use vo::store::Office;

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");
const TASKS: &str = "projects/P-001-gioi-thieu-cong-ty/tasks";

fn copy_sample() -> (tempfile::TempDir, PathBuf) {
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
    (tmp, root)
}

/// Task mới chép từ T-0001, thay owner/status và toàn bộ mục `## Log`.
fn add_task(root: &Path, id: &str, owner: &str, status: &str, log: &[&str]) {
    let text = fs::read_to_string(root.join(TASKS).join("T-0001.md")).unwrap();
    let head = text.split("\n## Log\n").next().unwrap();
    let head = head.replacen("id: T-0001", &format!("id: {id}"), 1).replacen("owner: marketing", &format!("owner: {owner}"), 1).replacen("status: done", &format!("status: {status}"), 1);
    let body: Vec<String> = log.iter().map(|l| format!("- {l}")).collect();
    fs::write(root.join(TASKS).join(format!("{id}.md")), format!("{head}\n## Log\n{}\n", body.join("\n"))).unwrap();
}

fn add_run(root: &Path, id: &str, task: &str, agent: &str, exit: &str, tokens: u64, cost: f64, extra: &str) {
    let started = format!("2026-12-03T{}:{}:{}", &id[13..15], &id[15..17], &id[17..19]);
    let json = format!(
        r#"{{"id":"{id}","task":"{task}","agent":"{agent}","started":"{started}","exit":"{exit}","input_tokens":{tokens},"output_tokens":0,"cost_usd_equivalent":{cost}{extra}}}"#
    );
    fs::write(root.join(format!("runs/2026-12/{id}.json")), json).unwrap();
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

fn get<'a>(v: &'a [(String, RoleQuality)], role: &str) -> &'a RoleQuality {
    &v.iter().find(|(r, _)| r == role).unwrap_or_else(|| panic!("không có vai trò {role}: {v:?}")).1
}

fn office() -> (tempfile::TempDir, PathBuf) {
    let (tmp, root) = copy_sample();
    // T-0002: marketing xong ngay lần đầu
    add_task(&root, "T-0002", "marketing", "done", &[
        "2026-12-03 15:00 [dispatcher] Giao cho marketing (RUN-20261203-150000)",
        "2026-12-03 15:05 [reviewer] Duyệt: đạt 5/5. Chuyển done",
    ]);
    // T-0003: engineering chưa xong, test đỏ 2 lần (lần 2 chặn task)
    add_task(&root, "T-0003", "engineering", "blocked", &[
        "2026-12-03 16:00 [dispatcher] Test đỏ (`node --test`, mã 1): trả lại engineering (lần 1/2). Cuối kết quả: … (RUN-20261203-160000)",
        "2026-12-03 16:10 [dispatcher] Test đỏ (`node --test`, mã 1), lần 2/2: chặn task. Cuối kết quả: … (RUN-20261203-161000)",
    ]);
    add_run(&root, "RUN-20261203-150000", "T-0002", "marketing", "ok", 1000, 0.5, r#","reverted":["knowledge/products.md"]"#);
    add_run(&root, "RUN-20261203-150500", "T-0002", "reviewer", "ok", 500, 0.25, r#","denied_tools":["Bash"]"#);
    add_run(&root, "RUN-20261203-160000", "T-0003", "engineering", "error", 700, 0.1, "");
    (tmp, root)
}

#[test]
fn first_pass_returns_tokens_and_runs() {
    let (_t, root) = office();
    let o = Office::load(&root);
    let cfg = o.config.clone().unwrap();
    let v = metrics::role_quality(&o, &cfg, day(1), day(3));

    let m = get(&v, "marketing");
    assert_eq!(m.done, vec!["T-0001".to_string(), "T-0002".into()]);
    assert_eq!(m.first_pass, 1, "T-0001 bị trả lại 1 lần nên không tính đạt ngay lần đầu");
    assert_eq!(m.first_pass_pct(), Some(50));
    assert!(m.few_data());
    assert_eq!(m.returns.get("Reviewer"), Some(&(1, vec!["T-0001".to_string()])));
    // Token của task xong gồm cả lượt Reviewer; lần chạy G1 chỉ có .log (không có `task`) không làm lệch
    assert_eq!((m.tokens, m.tokens_per_done()), (1500, Some(750)));
    assert!((m.cost_usd - 0.75).abs() < 1e-9);
    // Lần chạy của chính marketing: RUN-141613 (.log G1, ghép vai trò qua Log) + RUN-150000 (bị hoàn tác)
    assert_eq!((m.runs, m.runs_bad, m.runs_reverted, m.runs_denied), (2, 0, 1, 0), "{m:?}");

    let e = get(&v, "engineering");
    assert!(e.done.is_empty(), "task bị chặn không tính là xong");
    assert_eq!(e.first_pass_pct(), None);
    assert_eq!(e.returns.get("Test đỏ"), Some(&(2, vec!["T-0003".to_string()])), "2 lần đỏ của cùng 1 task: đếm 2, mã task 1 lần");
    assert_eq!((e.runs, e.runs_bad), (1, 1));

    let r = get(&v, "reviewer");
    assert_eq!(r.runs_denied, 1);

    let order: Vec<&str> = v.iter().map(|(r, _)| r.as_str()).collect();
    assert_eq!(order, ["reviewer", "engineering", "marketing"], "reviewer có trong ROLE_ORDER; vai trò ngoài ROLE_ORDER xếp sau theo tên");
}

#[test]
fn outside_window_is_empty() {
    let (_t, root) = office();
    let o = Office::load(&root);
    let cfg = o.config.clone().unwrap();
    assert!(metrics::role_quality(&o, &cfg, day(10), day(20)).is_empty());
}

#[test]
fn weekly_report_has_quality_table() {
    let (_t, root) = office();
    let o = Office::load(&root);
    let cfg = o.config.clone().unwrap();
    let now = day(3).and_hms_opt(19, 0, 0).unwrap();
    let text = vo::report::weekly(&o, &cfg, day(3), now);
    assert!(text.contains("## Chất lượng theo vai trò (28 ngày: 06/11 → 03/12/2026)"), "{text}");
    assert!(text.contains("| marketing | 2 | 1/2 (50%) (ít dữ liệu) | Reviewer 1 (T-0001) | 750 | 0,38 | 2 (1 bị hoàn tác) |"), "{text}");
    assert!(text.contains("| engineering | 0 | — | Test đỏ 2 (T-0003) | — | — | 1 (1 lỗi) |"), "{text}");
}
