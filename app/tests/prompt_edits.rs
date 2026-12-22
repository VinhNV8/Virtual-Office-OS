//! G15 bước C (spec `G15-tu-cai-thien.md` mục 5–6, DEC-0054): sửa prompt có kiểm soát và gợi ý đổi model.
//! Lấy đề xuất `sửa prompt` chỉ từ giao ban, đúng file, đúng 1 chỗ, dẫn ≥ 2 task bị trả lại; CEO duyệt = Rust áp ngay;
//! đo 5 việc sau; Hoàn tác đổi ngược; gợi ý `doi_model` tối đa 1/tuần, chỉ sửa `model` trong đúng bảng của vo.toml.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use chrono::{NaiveDate, NaiveDateTime};
use std::fs;
use std::path::{Path, PathBuf};
use tower::ServiceExt;
use vo::model::{Level, ProposalKind, ProposalStatus};
use vo::ops::Ceo;
use vo::proposal;
use vo::rules;
use vo::store::Office;
use vo::web::{AppState, router};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");
const P2: &str = "projects/P-002-blog";
const MEET: &str = "projects/P-003-giao-ban-2026-w52";
const ROLE: &str = "agents/roles/marketing.md";
const FIND: &str = "3. Mỗi file output bắt đầu bằng 3 dòng: **Mục đích**, **Người đọc**, **Kênh đăng**.";
const REPLACE: &str = "3. Mỗi file output bắt đầu bằng 3 dòng: **Mục đích**, **Người đọc**, **Kênh đăng**.\n   Trước khi chuyển review: `grep -n \"^## \" <file>` và so với tiêu đề bắt buộc.";

const AUTONOMY: &str = "\n[agents.analyst]\nenabled = true\nweekly_tokens = 1_000_000\nallowed_tools = [\"Read\"]\nwrite = [\"<outputs>\", \"<task>\"]\n\n\
[autonomy]\nenabled = true\nper_task = 2\nper_meeting = 4\nmax_open = 10\nauto_max_tokens = 300_000\nauto_per_week = 1\nmeeting_on = \"Mon\"\nmeeting_at = \"08:00\"\nmeeting_tokens = 300_000\n";

/// 2026-12-21 là thứ Hai, tuần ISO 2026-W52.
fn at(d: u32, h: u32, m: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, m, 0).unwrap()
}

fn w(root: &Path, rel: &str, s: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap().replace("\r\n", "\n")
}

fn errors(root: &Path) -> Vec<String> {
    rules::validate(&Office::load(root)).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).collect()
}

fn field(text: &str, key: &str) -> String {
    text.lines().find_map(|l| l.strip_prefix(&format!("{key}: "))).unwrap_or("").trim().trim_matches('"').to_string()
}

/// Task `done` của `owner` trong P-002, xong lúc `done` (`YYYY-MM-DD HH:MM`). `returned` = có 1 lần Reviewer trả lại.
fn done_task(root: &Path, id: &str, owner: &str, returned: bool, done: &str) {
    let back = if returned { "- 2026-12-20 10:00 [reviewer] Trả lại: thiếu mục ## Liên hệ\n" } else { "" };
    w(
        root,
        &format!("{P2}/tasks/{id}.md"),
        &format!(
            "---\nid: {id}\nproject: P-002\ntitle: Việc {id}\nowner: {owner}\nstatus: done\npriority: medium\ndepends_on: []\nattempts: {}\nbudget_tokens: 300000\ncreated: 2026-12-20\ndeadline: \"\"\nblocked_reason: \"\"\n---\n\
             ## Mô tả\nViết bài.\n\n## Acceptance Criteria\n- [x] 600 từ\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-20 09:30 [pm] Tạo task\n{back}- {done} [reviewer] Duyệt\n",
            u8::from(returned)
        ),
    );
}

/// Office mẫu + `[autonomy]` + REQ-0002 → P-002, 2 task marketing bị trả lại (T-0010, T-0011), 1 task đạt ngay (T-0012).
fn setup() -> (tempfile::TempDir, PathBuf) {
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
    let t = read(&root, "vo.toml");
    w(&root, "vo.toml", &format!("{t}{AUTONOMY}"));
    w(&root, "inbox/REQ-0002.md", "---\nid: REQ-0002\ntitle: Viết blog\nstatus: approved\npriority: medium\nneeds_plan_approval: false\ncreated: 2026-12-20\ndeadline: \"\"\nproject: P-002\n---\n## Kết quả mong muốn\n2 bài.\n\n## Log\n- 2026-12-20 09:00 [ceo] Giao việc\n");
    w(&root, &format!("{P2}/project.md"), "---\nid: P-002\ntitle: Blog\nstatus: active\ngoal: \"2 bài\"\ndeadline: \"\"\nbudget_tokens: 600000\nrequest: REQ-0002\n---\n## Phạm vi\n- Làm: 2 bài\n\n## Log\n- 2026-12-20 09:30 [pm] Lập kế hoạch từ REQ-0002\n");
    done_task(&root, "T-0010", "marketing", true, "2026-12-20 11:00");
    done_task(&root, "T-0011", "marketing", true, "2026-12-20 11:10");
    done_task(&root, "T-0012", "marketing", false, "2026-12-20 11:20");
    assert_eq!(errors(&root), Vec::<String>::new(), "dữ liệu mẫu phải sạch");
    (tmp, root)
}

/// Dự án + task giao ban W52 (`T-0030`, analyst, done) với mục `## Đề xuất` cho trước.
fn meeting_task(root: &Path, ideas: &str) {
    w(root, &format!("{MEET}/project.md"), "---\nid: P-003\ntitle: Giao ban tuần 2026-W52\nstatus: active\ngoal: \"Nhìn lại\"\ndeadline: \"\"\nbudget_tokens: 300000\nrequests: []\n---\n## Phạm vi\n- x\n\n## Log\n- 2026-12-21 08:00 [system] Tạo giao ban tuần\n");
    w(
        root,
        &format!("{MEET}/tasks/T-0030.md"),
        &format!(
            "---\nid: T-0030\nproject: P-003\ntitle: \"Giao ban tuần 2026-W52: nhìn lại và đề xuất việc mới\"\nowner: analyst\ndept: \"\"\nstatus: done\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-21\ndeadline: \"\"\nblocked_reason: \"\"\n---\n\
             ## Mô tả\nGiao ban.\n\n## Acceptance Criteria\n- [x] Có đề xuất\n\n## Output\n- {MEET}/outputs/T-0030/giao-ban.md\n\n## Đề xuất\n{ideas}\n\n## Log\n- 2026-12-21 08:00 [system] Tạo task giao ban tuần 2026-W52\n- 2026-12-21 09:00 [reviewer] Duyệt\n"
        ),
    );
}

fn sua(title: &str, file: &str, reason: &str, find: &str, replace: &str) -> String {
    format!("### {title}\n- Loại: sửa prompt\n- File: `{file}`\n- Lý do: {reason}\n- Kết quả mong muốn: hết lỗi thiếu mục\n- KPI: đạt ngay lần đầu\n\n#### Tìm\n```text\n{find}\n```\n\n#### Thay bằng\n```text\n{replace}\n```\n")
}

const WHY: &str = "T-0010 và T-0011 cùng bị trả lại vì thiếu mục (LES-0002)";

fn marks(root: &Path, rel: &str) -> String {
    read(root, rel).lines().filter(|l| l.contains("[system] Đề xuất:")).collect::<Vec<_>>().join("\n")
}

#[test]
fn harvest_checks_sua_prompt() {
    let (_t, root) = setup();
    meeting_task(
        &root,
        &[
            sua("Thêm bước kiểm tiêu đề", ROLE, WHY, FIND, REPLACE),
            sua("Sửa Reviewer", "agents/roles/reviewer.md", WHY, "## Vai trò", "## Vai trò mới"),
            sua("Đoạn không có", "agents/roles/pm.md", WHY, "không có dòng này", "x"),
            sua("Dẫn 1 task", "agents/roles/engineering.md", "T-0010 bị trả lại", "## Vai trò", "## Vai trò mới"),
        ]
        .join("\n"),
    );
    // Task thường (không phải giao ban) đề xuất sửa prompt thì bỏ
    let normal = read(&root, &format!("{P2}/tasks/T-0012.md")).replace("## Log", &format!("## Đề xuất\n{}\n## Log", sua("Từ task thường", ROLE, WHY, FIND, REPLACE)));
    w(&root, &format!("{P2}/tasks/T-0012.md"), &normal);

    let c = proposal::harvest(&root, at(21, 10, 0)).unwrap();
    assert!(c.files.contains(&"proposals/DX-0001.md".to_string()) && !root.join("proposals/DX-0002.md").exists(), "{c:?}");
    let m = marks(&root, &format!("{MEET}/tasks/T-0030.md"));
    assert!(m.contains("đã lấy DX-0001"), "{m}");
    assert!(m.contains("\"Sửa Reviewer\": không được sửa `agents/roles/reviewer.md`"), "{m}");
    assert!(m.contains("\"Đoạn không có\": đoạn Tìm không có trong `agents/roles/pm.md`"), "{m}");
    assert!(m.contains("\"Dẫn 1 task\": Lý do phải dẫn ít nhất 2 task đã bị trả lại (thấy 1)"), "{m}");
    let m = marks(&root, &format!("{P2}/tasks/T-0012.md"));
    assert!(m.contains("chỉ được đề xuất từ task giao ban"), "{m}");

    let dx = read(&root, "proposals/DX-0001.md");
    assert!(dx.contains("kind: sua_prompt") && dx.contains("file: agents/roles/marketing.md") && dx.contains("auto: false"), "{dx}");
    assert!(dx.find("## Log").unwrap() < dx.find("## Tìm").unwrap(), "Tìm / Thay bằng nằm sau Log: {dx}");
    let o = Office::load(&root);
    let p = o.proposals.iter().find(|p| p.id == "DX-0001").unwrap();
    assert_eq!((p.kind, p.status), (ProposalKind::SuaPrompt, ProposalStatus::New));
    assert_eq!(p.find, FIND);
    assert_eq!(p.replace, REPLACE);
    assert_eq!(errors(&root), Vec::<String>::new());

    // Lần giao ban sau: cùng file đang chờ duyệt thì bỏ
    let again = read(&root, &format!("{MEET}/tasks/T-0030.md"));
    let again = again.replace("id: T-0030", "id: T-0031").replace("2026-W52: nhìn lại", "2026-W52 (2): nhìn lại");
    let again: String = again.lines().filter(|l| !l.contains("[system] Đề xuất:")).collect::<Vec<_>>().join("\n");
    let again = again.replace("### Sửa Reviewer", "### Khác").replace("### Thêm bước kiểm tiêu đề", "### Thêm bước lần 2");
    w(&root, &format!("{MEET}/tasks/T-0031.md"), &again);
    proposal::harvest(&root, at(21, 11, 0)).unwrap();
    let m = marks(&root, &format!("{MEET}/tasks/T-0031.md"));
    assert!(m.contains("\"Thêm bước lần 2\": `agents/roles/marketing.md` đang có đề xuất sửa prompt chờ duyệt"), "{m}");
}

#[test]
fn approve_measure_undo() {
    let (_t, root) = setup();
    meeting_task(&root, &sua("Thêm bước kiểm tiêu đề", ROLE, WHY, FIND, REPLACE));
    proposal::harvest(&root, at(21, 10, 0)).unwrap();
    let before = read(&root, ROLE);

    let ceo = Ceo::at(&root, at(21, 11, 0));
    let ch = ceo.approve_proposal("DX-0001", "medium", false).unwrap();
    for f in [ROLE, "memory/decisions.md", "proposals/DX-0001.md", "memory/lessons.md"] {
        assert!(ch.files.contains(&f.to_string()), "{f}: {:?}", ch.files);
    }
    assert!(!root.join("inbox/REQ-0003.md").exists(), "sửa prompt không tạo REQ");
    let role = read(&root, ROLE);
    assert_eq!(role, before.replacen(FIND, REPLACE, 1));
    let dx = read(&root, "proposals/DX-0001.md");
    assert_eq!(field(&dx, "status"), "approved");
    assert_eq!(field(&dx, "measure"), "dang_do");
    assert_eq!(field(&dx, "baseline"), "1/4", "T-0012 đạt ngay; T-0001 (mẫu), T-0010, T-0011 bị trả lại");
    assert_eq!(field(&dx, "applied"), "2026-12-21 11:00");
    let dec = read(&root, "memory/decisions.md");
    assert!(dec.contains("Duyệt DX-0001 (sua_prompt): sửa `agents/roles/marketing.md`"), "{dec}");
    let les = read(&root, "memory/lessons.md");
    assert!(les.contains("- Đã chuyển: DX-0001"), "{les}");
    assert!(!vo::lessons::active(&root, "marketing", "").iter().any(|l| l.id == "LES-0002"), "LES-0002 đã chuyển");
    assert_eq!(errors(&root), Vec::<String>::new());

    // 4 việc xong sau khi áp: chưa chốt
    for (n, id) in ["T-0040", "T-0041", "T-0042", "T-0043"].iter().enumerate() {
        done_task(&root, id, "marketing", true, &format!("2026-12-22 0{n}:00"));
    }
    done_task(&root, "T-0044", "engineering", false, "2026-12-22 05:00");
    assert!(proposal::measure(&root, at(22, 9, 0)).unwrap().files.is_empty());
    // việc thứ 5: 1/5 < 1/4 → kém hơn
    done_task(&root, "T-0045", "marketing", false, "2026-12-22 06:00");
    let c = proposal::measure(&root, at(22, 9, 0)).unwrap();
    assert_eq!(c.files, vec!["proposals/DX-0001.md".to_string()]);
    let dx = read(&root, "proposals/DX-0001.md");
    assert_eq!(field(&dx, "measure"), "kem_hon");
    assert!(dx.contains("[system] Sau 5 việc (T-0040, T-0041, T-0042, T-0043, T-0045): đạt ngay lần đầu 1/5 (lúc duyệt: 1/4), kém hơn"), "{dx}");
    assert!(proposal::measure(&root, at(22, 10, 0)).unwrap().files.is_empty(), "chốt 1 lần");
    assert_eq!(proposal::worse_edits(&root), vec![("DX-0001".to_string(), "Thêm bước kiểm tiêu đề".to_string())]);

    let ch = ceo.undo_proposal("DX-0001", "kém hơn").unwrap();
    assert!(ch.files.contains(&ROLE.to_string()));
    assert_eq!(read(&root, ROLE), before.replace("\r\n", "\n"));
    let dx = read(&root, "proposals/DX-0001.md");
    assert_eq!(field(&dx, "measure"), "hoan_tac");
    assert!(read(&root, "memory/decisions.md").contains("Hoàn tác DX-0001 (sua_prompt)"));
    assert!(ceo.undo_proposal("DX-0001", "").unwrap_err().to_string().contains("không có bản sửa đang áp"));
    assert!(proposal::worse_edits(&root).is_empty());
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[test]
fn approve_fails_when_file_changed() {
    let (_t, root) = setup();
    meeting_task(&root, &sua("Thêm bước kiểm tiêu đề", ROLE, WHY, FIND, REPLACE));
    proposal::harvest(&root, at(21, 10, 0)).unwrap();
    let t = read(&root, ROLE);
    w(&root, ROLE, &t.replace(FIND, "3. Đã sửa tay."));
    let e = Ceo::at(&root, at(21, 11, 0)).approve_proposal("DX-0001", "medium", false).unwrap_err().to_string();
    assert!(e.contains("đoạn Tìm không còn"), "{e}");
    assert_eq!(field(&read(&root, "proposals/DX-0001.md"), "status"), "new", "lỗi thì không ghi gì");
}

#[test]
fn model_hint_once_a_week_and_edits_only_its_table() {
    let (_t, root) = setup();
    let toml = read(&root, "vo.toml").replace(
        "[agents.marketing]\nenabled = true\n",
        "[agents.marketing]\nenabled = true\nmodel = \"sonnet\"     # đủ tốt\n",
    );
    let toml = toml.replace("[agents.engineering]\nenabled = true\n", "[agents.engineering]\nenabled = true\nmodel = \"sonnet\"\n");
    w(&root, "vo.toml", &toml);
    // 10 việc marketing đạt ngay; cùng T-0001 (mẫu), T-0010..T-0012: đạt 11/14 = 78% < 90%
    for n in 0..10 {
        done_task(&root, &format!("T-00{}", 50 + n), "marketing", false, &format!("2026-12-19 1{n}:00"));
    }
    meeting_task(&root, "Không có.");
    assert!(proposal::model_hint(&root, at(21, 10, 0)).unwrap().files.is_empty(), "78% chưa đủ");
    // thêm 20 việc đạt ngay: 31/34 = 91%
    for n in 0..20 {
        done_task(&root, &format!("T-00{}", 60 + n), "marketing", false, &format!("2026-12-18 10:{n:02}"));
    }
    assert!(proposal::model_hint(&root, at(21, 7, 0)).unwrap().files.is_empty(), "trước giờ giao ban");
    let c = proposal::model_hint(&root, at(21, 10, 0)).unwrap();
    assert_eq!(c.files, vec!["proposals/DX-0001.md".to_string()], "{c:?}");
    assert!(proposal::model_hint(&root, at(22, 10, 0)).unwrap().files.is_empty(), "tối đa 1 gợi ý mỗi tuần");
    let o = Office::load(&root);
    let p = o.proposals.iter().find(|p| p.id == "DX-0001").unwrap();
    assert_eq!((p.kind, p.from.as_str(), p.role.as_str(), p.source.as_str()), (ProposalKind::DoiModel, "system", "marketing", "T-0030"));
    assert_eq!((p.find.as_str(), p.replace.as_str()), ("model = \"sonnet\"", "model = \"haiku\""));
    assert_eq!(errors(&root), Vec::<String>::new());

    let ceo = Ceo::at(&root, at(21, 11, 0));
    ceo.approve_proposal("DX-0001", "medium", false).unwrap();
    let after = read(&root, "vo.toml");
    assert!(after.contains("[agents.marketing]\nenabled = true\nmodel = \"haiku\"     # đủ tốt\n"), "{after}");
    assert!(after.contains("[agents.engineering]\nenabled = true\nmodel = \"sonnet\"\n"), "bảng khác giữ nguyên");
    assert_eq!(Office::load(&root).config.unwrap().agents["marketing"].model, "haiku");
    ceo.undo_proposal("DX-0001", "").unwrap();
    assert_eq!(read(&root, "vo.toml"), toml);
    assert_eq!(errors(&root), Vec::<String>::new());
}

async fn send(s: &AppState, req: Request<Body>) -> (StatusCode, String) {
    let res = router(s.clone()).oneshot(req).await.unwrap();
    let st = res.status();
    let body = axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap();
    (st, String::from_utf8_lossy(&body).into_owned())
}

fn post(uri: &str, form: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, "http://127.0.0.1:7878")
        .body(Body::from(form.to_string()))
        .unwrap()
}

#[tokio::test]
async fn web_diff_approve_and_undo() {
    let (_t, root) = setup();
    meeting_task(&root, &sua("Thêm bước kiểm tiêu đề", ROLE, WHY, FIND, REPLACE));
    proposal::harvest(&root, at(21, 10, 0)).unwrap();
    let s = AppState::new(root.clone());
    s.refresh().unwrap();
    let (st, body) = send(&s, Request::get("/proposals").body(Body::empty()).unwrap()).await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("Sửa prompt") && body.contains("Duyệt → áp bản sửa ngay") && body.contains("Thay bằng"), "{body}");
    assert!(body.contains("Trước khi chuyển review"), "hiện đoạn thay");
    let (st, _) = send(&s, post("/proposals/DX-0001/approve", "priority=medium")).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert!(read(&root, ROLE).contains("Trước khi chuyển review"));
    let (_, body) = send(&s, Request::get("/proposals").body(Body::empty()).unwrap()).await;
    assert!(body.contains("Bản sửa đang áp") && body.contains("Đang đo") && body.contains("/proposals/DX-0001/undo"), "{body}");
    let (st, _) = send(&s, post("/proposals/DX-0001/undo", "note=th%E1%BB%AD")).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert!(!read(&root, ROLE).contains("Trước khi chuyển review"));
    assert_eq!(field(&read(&root, "proposals/DX-0001.md"), "measure"), "hoan_tac");
}
