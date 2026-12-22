//! Test phòng dự án (G9.2): luật gửi, trạng thái chủ đề, nhật ký + index, MCP server `vo mcp`, Runner gắn MCP.
//! Dùng fake-claude và `vo mcp` thật, không gọi Claude.

use chrono::NaiveDateTime;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use vo::config::RoomCfg;
use vo::model::Level;
use vo::room::{self, PostInput, Poster};
use vo::runner::Options;
use vo::store::Office;
use vo::web::AppState;
use vo::{index, rules};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample");
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/claude-output");
const FAKE: &str = env!("CARGO_BIN_EXE_fake-claude");
const VO: &str = env!("CARGO_BIN_EXE_vo");
const P2: &str = "projects/P-002-blog";
const P3: &str = "projects/P-003-khac";
const RUN: &str = "RUN-20261221-153012";

fn w(root: &Path, rel: &str, s: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap_or_default()
}

fn task(id: &str, project: &str, status: &str, fake: &str) -> String {
    format!(
        "---\nid: {id}\nproject: {project}\ntitle: Viết {id}\nowner: marketing\nstatus: {status}\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: 300000\ncreated: 2026-12-03\ndeadline: \"\"\nblocked_reason: \"\"\n---\n## Mô tả\nViết bài.\nfake: {fake}\n\n## Acceptance Criteria\n- [ ] 600 từ\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-03 09:30 [pm] Tạo task\n"
    )
}

fn project(id: &str, req: &str) -> String {
    format!("---\nid: {id}\ntitle: Dự án {id}\nstatus: active\ngoal: \"x\"\ndeadline: \"\"\nbudget_tokens: 900000\nrequest: {req}\n---\n## Phạm vi\n- x\n\n## Log\n- 2026-12-03 09:30 [pm] Lập kế hoạch\n")
}

/// Office mẫu + P-002 (T-0002, T-0003, T-0004) + P-003 (T-0009), có git. `room`: bật `[room]`.
fn setup(fake: &str, room: bool) -> (tempfile::TempDir, PathBuf) {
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
    for (r, p) in [("REQ-0002", "P-002"), ("REQ-0003", "P-003")] {
        w(&root, &format!("inbox/{r}.md"), &format!("---\nid: {r}\ntitle: Yêu cầu {r}\nstatus: approved\npriority: medium\nneeds_plan_approval: true\ncreated: 2026-12-03\ndeadline: \"\"\nproject: {p}\n---\n## Kết quả mong muốn\nx\n"));
    }
    w(&root, &format!("{P2}/project.md"), &project("P-002", "REQ-0002"));
    w(&root, &format!("{P3}/project.md"), &project("P-003", "REQ-0003"));
    w(&root, &format!("{P2}/tasks/T-0002.md"), &task("T-0002", "P-002", "todo", fake));
    w(&root, &format!("{P2}/tasks/T-0003.md"), &task("T-0003", "P-002", "done", "ok"));
    w(&root, &format!("{P2}/tasks/T-0004.md"), &task("T-0004", "P-002", "todo", "ok"));
    w(&root, &format!("{P3}/tasks/T-0009.md"), &task("T-0009", "P-003", "todo", "ok"));
    if room {
        w(&root, "vo.toml", &(read(&root, "vo.toml") + "\n[room]\nenabled = true\n"));
    }
    let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).output().unwrap().status.success());
    g(&["init", "-q", "-b", "main"]);
    g(&["add", "-A"]);
    g(&["commit", "-q", "-m", "khởi tạo"]);
    assert_eq!(errors(&root), Vec::<String>::new());
    (tmp, root)
}

fn errors(root: &Path) -> Vec<String> {
    rules::validate(&Office::load(root)).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).collect()
}

fn now() -> NaiveDateTime {
    NaiveDateTime::parse_from_str("2026-12-21 15:30:40", "%Y-%m-%d %H:%M:%S").unwrap()
}

fn input(v: Value) -> PostInput {
    serde_json::from_value(v).unwrap()
}

/// Gửi qua luật thật rồi ghi vào nhật ký (như `vo mcp`). Trả mã chủ đề.
fn post(root: &Path, me: &Poster, v: Value) -> Result<String, String> {
    let o = Office::load(root);
    let m = room::check_post(&o, &RoomCfg::default(), me, &input(v), now())?;
    room::append(root, &me.journal(now()), &m).unwrap();
    Ok(m.thread)
}

fn hoi(to: &str) -> Value {
    json!({"title":"Hỏi độ dài","to":[to],"kind":"hoi","text":"Bao nhiêu từ?","seen":["inbox/REQ-0002.md"],"fallback":"Viết 600 từ"})
}

#[test]
fn post_rules_reject_with_reasons() {
    let (_t, root) = setup("ok", true);
    let writer = Poster::agent("marketing", "T-0002", RUN);
    let o = Office::load(&root);
    let cfg = RoomCfg::default();
    let check = |me: &Poster, v: Value| room::check_post(&o, &cfg, me, &input(v), now());
    let err = |me: &Poster, v: Value, want: &str| {
        let e = check(me, v).expect_err("phải bị từ chối");
        assert!(e.contains(want), "lý do `{e}` không chứa `{want}`");
    };
    err(&writer, json!({"title":"x","to":["pm"],"kind":"hoi","text":"?","fallback":"y"}), "`seen`");
    err(&writer, json!({"title":"x","to":["pm"],"kind":"hoi","text":"?","seen":["inbox/REQ-0002.md"]}), "`fallback`");
    err(&writer, json!({"title":"x","to":["pm"],"kind":"hoi","text":"?","seen":["projects/.../tasks/T-0002.md"],"fallback":"b"}), "không có");
    err(&writer, json!({"title":"x","to":["pm"],"kind":"hoi","text":"?","seen":["khong-co.md"],"fallback":"b"}), "đường dẫn thật");
    err(&writer, json!({"title":"x","to":["pm"],"kind":"hoi","text":"?","seen":["../ngoai.md"],"fallback":"b"}), "đường dẫn thật");
    err(&writer, hoi("reviewer"), "reviewer");
    err(&writer, hoi("T-0009"), "dự án khác");
    err(&writer, hoi("T-0002"), "Không tự gắn tên");
    err(&writer, hoi("sếp"), "không hợp lệ");
    err(&writer, json!({"title":"x","to":["all"],"kind":"hoi","text":"?","seen":["inbox/REQ-0002.md"],"fallback":"b"}), "phải gắn tên");
    err(&writer, json!({"title":"x","kind":"quyet_dinh","text":"chốt"}), "Chỉ PM hoặc CEO");
    err(&writer, json!({"to":["pm"],"kind":"tra_loi","text":"ok"}), "`thread`");
    err(&writer, json!({"to":["pm"],"kind":"hoi","text":"?","seen":["inbox/REQ-0002.md"],"fallback":"b"}), "`title`");
    err(&writer, json!({"title":"x","to":["all"],"kind":"tam_su","text":"?"}), "không hợp lệ");
    err(&writer, json!({"title":"x","to":["ceo"],"kind":"de_xuat_task","text":"?"}), "`pm`");
    err(&writer, json!({"title":"x","to":["all"],"kind":"thong_bao","text":"a".repeat(1501)}), "tối đa 1500");
    err(&writer, json!({"thread":"TH-khong-co","to":["pm"],"kind":"tra_loi","text":"?"}), "Không có chủ đề");
    err(&Poster::agent("reviewer", "T-0002", RUN), hoi("pm"), "Reviewer chỉ gửi");
    err(&Poster::agent("pm", "T-0002", RUN), json!({"title":"x","kind":"quyet_dinh","text":"chốt","new_tasks":["T-0777"]}), "chưa có file task");

    // Đúng luật: hỏi pm và người làm T-0003, người nhận viết kiểu @, chữ hoa
    let m = check(&writer, json!({"title":"Hỏi","to":["@PM","t-0003"],"kind":"hoi","text":"?","seen":"inbox/REQ-0002.md","fallback":"b","from":"pm"})).unwrap();
    assert_eq!(m.to, vec!["pm", "T-0003"]);
    assert_eq!((m.from.as_str(), m.as_task.as_str(), m.project.as_str(), m.run.as_str()), ("marketing", "T-0002", "P-002", RUN), "danh tính lấy từ lần chạy, không lấy `from` agent gửi");
    assert_eq!((m.id.as_str(), m.thread.as_str()), ("RUN-20261221-153012-m1", "TH-20261221-153012-1"));
}

#[test]
fn threads_track_who_is_awaited_and_caps() {
    let (_t, root) = setup("ok", true);
    let writer = Poster::agent("marketing", "T-0002", RUN);
    let th = post(&root, &writer, json!({"title":"Hỏi","to":["pm","T-0003"],"kind":"hoi","text":"?","seen":["inbox/REQ-0002.md"],"fallback":"b"})).unwrap();
    let state = |root: &Path| room::threads(&Office::load(root)).into_iter().find(|t| t.id == th).unwrap();
    assert_eq!(state(&root).waiting_on, vec!["pm", "T-0003"]);

    // PM trả lời → chỉ còn chờ người làm T-0003
    let pm = Poster::agent("pm", "T-0002", "RUN-20261221-160000");
    post(&root, &pm, json!({"thread":th,"to":["T-0002"],"kind":"tra_loi","text":"600 từ"})).unwrap();
    assert_eq!(state(&root).waiting_on, vec!["T-0003"]);
    // Người làm T-0003 (task đã xong) trả lời → không còn chờ ai. Chủ đề vẫn mở (T-0002 chưa xong)
    let dep = Poster::agent("marketing", "T-0003", "RUN-20261221-161000");
    post(&root, &dep, json!({"thread":th,"to":["T-0002"],"kind":"tra_loi","text":"Số liệu ở outputs/T-0003.md"})).unwrap();
    let t = state(&root);
    assert!(t.waiting_on.is_empty() && t.is_open(), "{t:?}");
    assert_eq!(t.agent_messages, 3);

    // Trần: 3 tin mỗi lần chạy (đã gửi 1 ở RUN) → thêm 2 được, tin thứ 4 bị từ chối
    post(&root, &writer, json!({"thread":th,"to":["all"],"kind":"thong_bao","text":"2"})).unwrap();
    let th2 = post(&root, &writer, json!({"title":"Chủ đề 2","to":["all"],"kind":"thong_bao","text":"3"})).unwrap();
    assert_eq!(th2, "TH-20261221-153012-2");
    let e = post(&root, &writer, json!({"thread":th,"to":["all"],"kind":"thong_bao","text":"4"})).unwrap_err();
    assert!(e.contains("tối đa 3 tin"), "{e}");
    // Trần: 2 chủ đề mới mỗi task (lần chạy khác của cùng task)
    let again = Poster::agent("marketing", "T-0002", "RUN-20261221-170000");
    let e = post(&root, &again, json!({"title":"Chủ đề 3","to":["all"],"kind":"thong_bao","text":"x"})).unwrap_err();
    assert!(e.contains("đã mở 2 chủ đề"), "{e}");
    // Trần: 6 tin của agent mỗi chủ đề (đang có 4: hỏi, 2 trả lời, 1 thông báo). CEO không bị trần
    post(&root, &again, json!({"thread":th,"to":["all"],"kind":"thong_bao","text":"5"})).unwrap();
    post(&root, &again, json!({"thread":th,"to":["all"],"kind":"thong_bao","text":"6"})).unwrap();
    let e = post(&root, &Poster::agent("pm", "T-0002", "RUN-20261221-180000"), json!({"thread":th,"to":["all"],"kind":"thong_bao","text":"7"})).unwrap_err();
    assert!(e.contains("đã đủ 6 tin"), "{e}");
    let ceo = Poster::ceo(now());
    post(&root, &ceo, json!({"thread":th,"to":["all"],"kind":"quyet_dinh","text":"Chốt 600 từ"})).unwrap();
    assert!(read(&root, "room/ceo-2026-12.jsonl").contains("Chốt 600 từ"));
    // Có quyết định → chủ đề đóng, không nhắn thêm được
    assert!(state(&root).closed);
    let e = post(&root, &Poster::agent("pm", "T-0002", "RUN-20261221-190000"), json!({"thread":th,"to":["all"],"kind":"thong_bao","text":"8"})).unwrap_err();
    assert!(e.contains("đã đóng"), "{e}");
    assert_eq!(errors(&root), Vec::<String>::new());

    // Chủ đề của task đã xong cũng đóng
    let t3 = Poster::agent("marketing", "T-0003", "RUN-20261221-200000");
    let th3 = post(&root, &t3, json!({"title":"Ghi chú","to":["all"],"kind":"thong_bao","text":"x"})).unwrap();
    assert!(room::threads(&Office::load(&root)).iter().find(|t| t.id == th3).unwrap().closed);

    // room_read: chỉ dự án của người đọc
    let o = Office::load(&root);
    let list = room::read(&o, &writer, &room::ReadInput { open_only: false, ..Default::default() }).unwrap();
    assert!(list.contains(&th) && list.contains("Phòng dự án P-002"), "{list}");
    let other = room::read(&o, &Poster::agent("marketing", "T-0009", "RUN-20261221-210000"), &room::ReadInput::default()).unwrap();
    assert!(other.contains("0 chủ đề"), "{other}");
    assert!(room::read(&o, &Poster::agent("marketing", "T-0009", "RUN-x"), &room::ReadInput { thread: th.clone(), ..Default::default() }).is_err());
    let one = room::read(&o, &writer, &room::ReadInput { thread: th.clone(), ..Default::default() }).unwrap();
    assert!(one.contains("Đã xem: inbox/REQ-0002.md") && one.contains("Nếu không có trả lời: b") && one.contains("đã đóng"), "{one}");
}

#[test]
fn journal_is_source_index_rebuilds_and_validate_reports_bad_lines() {
    let (_t, root) = setup("ok", true);
    let writer = Poster::agent("marketing", "T-0002", RUN);
    let th = post(&root, &writer, hoi("pm")).unwrap();
    post(&root, &Poster::agent("pm", "T-0002", "RUN-20261221-160000"), json!({"thread":th,"to":["T-0002"],"kind":"tra_loi","text":"600"})).unwrap();

    let dump = |root: &Path| -> Vec<String> {
        let c = index::open(&index::db_path(root)).unwrap();
        let mut st = c.prepare("SELECT id || '|' || thread_id || '|' || sender || '|' || recipients FROM messages ORDER BY ts, id").unwrap();
        let mut v: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        let mut st = c.prepare("SELECT id || '|' || waiting_on || '|' || closed || '|' || messages FROM threads").unwrap();
        v.extend(st.query_map([], |r| r.get::<_, String>(0)).unwrap().map(|r| r.unwrap()));
        v
    };
    let reindex = |root: &Path| {
        let mut c = index::open(&index::db_path(root)).unwrap();
        index::reindex(&mut c, &Office::load(root)).unwrap()
    };
    assert_eq!(reindex(&root).messages, 2);
    let first = dump(&root);
    assert_eq!(first.len(), 3, "{first:?}");
    assert!(first[0].contains("|marketing|[\"pm\"]") && first[2].contains("|[]|0|2"), "{first:?}");
    // Xoá DB rồi dựng lại: y hệt
    fs::remove_file(index::db_path(&root)).unwrap();
    reindex(&root);
    assert_eq!(dump(&root), first);

    // Dòng hỏng, chủ đề không có tin mở đầu, người nhận lạ → vo validate báo đúng file, dòng
    let j = room::run_journal("RUN-20261221-220000");
    w(&root, &j, "{\"id\":\"x\n{\"id\":\"RUN-20261221-220000-m2\",\"ts\":\"2026-12-21T22:00:00\",\"thread\":\"TH-mo-coi\",\"project\":\"P-002\",\"task\":\"T-0002\",\"from\":\"marketing\",\"to\":[\"sếp\"],\"kind\":\"hoi\",\"text\":\"?\"}\n");
    let e = errors(&root);
    assert!(e.iter().any(|x| x.starts_with(&format!("{j}:1:")) && x.contains("JSON")), "{e:?}");
    assert!(e.iter().any(|x| x.starts_with(&format!("{j}:2:")) && x.contains("chưa có tin mở đầu")), "{e:?}");
    assert!(e.iter().any(|x| x.starts_with(&format!("{j}:2:")) && x.contains("`sếp`")), "{e:?}");
}

/// Chạy `vo mcp`, gửi từng dòng, nhận trả lời (bỏ qua thông báo không có `id`).
struct Server {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    out: BufReader<std::process::ChildStdout>,
}

impl Server {
    fn start(root: &Path, agent: &str, task: &str, cmd: &str) -> Server {
        let mut child = Command::new(VO)
            .arg("--office")
            .arg(root)
            .args(["mcp", "--run", RUN, "--agent", agent, "--task", task, "--cmd", cmd])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Server { child, stdin, out }
    }
    fn send(&mut self, line: &str) -> Option<Value> {
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
        let v: Value = serde_json::from_str(line).unwrap();
        v.get("id")?;
        let mut s = String::new();
        self.out.read_line(&mut s).unwrap();
        Some(serde_json::from_str(s.trim()).unwrap())
    }
    fn call(&mut self, name: &str, args: Value) -> (String, bool) {
        let r = self.send(&json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":name,"arguments":args}}).to_string()).unwrap();
        (r["result"]["content"][0]["text"].as_str().unwrap().to_string(), r["result"]["isError"].as_bool().unwrap_or(false))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn mcp_server_speaks_like_claude_expects() {
    // Đúng những gì Claude Code 2.1.353 gửi ở G9.0 (07-mcp-server-in.jsonl)
    let (_t, root) = setup("ok", true);
    let mut s = Server::start(&root, "marketing", "T-0002", "work");
    let lines: Vec<String> = fs::read_to_string(format!("{FIXTURES}/07-mcp-server-in.jsonl")).unwrap().lines().map(String::from).collect();
    let probe = s.send(&lines[0]).unwrap();
    assert_eq!((probe["id"].as_str(), probe["error"]["code"].as_i64()), (Some("server-discover-probe-1"), Some(-32601)), "{probe}");
    let init = s.send(&lines[1]).unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-11-25", "trả lại đúng phiên bản claude gửi: {init}");
    assert_eq!(init["result"]["serverInfo"]["name"], "vo");
    assert!(s.send(&lines[2]).is_none(), "thông báo không có id: không trả lời");
    let list = s.send(&lines[3]).unwrap();
    let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["room_read", "room_post"], "chỉ đúng công cụ của lần chạy");

    // Gửi: danh tính lấy từ tham số tiến trình, `from` trong nội dung bị bỏ qua
    let (r, e) = s.call("room_post", json!({"from":"pm","title":"Hỏi","to":["pm"],"kind":"hoi","text":"?","seen":["inbox/REQ-0002.md"],"fallback":"b"}));
    assert!(!e && r.contains("TH-20261221-153012-1") && r.contains("để task ở `doing`"), "{r}");
    let j = read(&root, &room::run_journal(RUN));
    let m: Value = serde_json::from_str(j.lines().next().unwrap()).unwrap();
    assert_eq!((m["from"].as_str(), m["as_task"].as_str(), m["run"].as_str()), (Some("marketing"), Some("T-0002"), Some(RUN)));
    // Sai luật: isError + lý do, không ghi gì
    let (r, e) = s.call("mcp__vo__room_post", json!({"title":"x","to":["reviewer"],"kind":"hoi","text":"?","seen":["inbox/REQ-0002.md"],"fallback":"b"}));
    assert!(e && r.contains("reviewer"), "{r}");
    let (r, e) = s.call("room_secret", json!({}));
    assert!(e && r.contains("Không có công cụ"), "{r}");
    let (r, e) = s.call("room_post", json!({"to":5}));
    assert!(e && r.contains("Tham số sai"), "{r}");
    assert_eq!(read(&root, &room::run_journal(RUN)).lines().count(), 1);
    let (r, e) = s.call("room_read", json!({}));
    assert!(!e && r.contains("Phòng dự án P-002: 1 chủ đề đang mở") && r.contains("đang chờ @pm"), "{r}");
    let ping = s.send(r#"{"jsonrpc":"2.0","id":"p","method":"ping"}"#).unwrap();
    assert_eq!(ping["result"], json!({}));

    // Lệnh plan (chưa có dự án) chỉ được đọc
    let mut p = Server::start(&root, "pm", "REQ-0002", "plan");
    let list = p.send(&lines[3]).unwrap();
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 1);
}

async fn run_once(root: &Path, target: &str) -> (String, serde_json::Value) {
    let s = AppState::new(root.to_path_buf());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    let run = s.start_run(target).unwrap_or_else(|e| panic!("start_run: {e:#}"));
    for _ in 0..600 {
        if s.run_handle(&run).unwrap().done() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(s.run_handle(&run).unwrap().done(), "{run} không kết thúc");
    let dir = format!("runs/{}-{}", &run[4..8], &run[8..10]);
    let init: Value = serde_json::from_str(read(root, &format!("{dir}/{run}.log")).lines().next().unwrap()).unwrap();
    (run, init)
}

fn arg_after(init: &Value, flag: &str) -> Option<String> {
    let a: Vec<&str> = init["args"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    a.iter().position(|x| *x == flag).map(|i| a[i + 1].to_string())
}

fn status(root: &Path, id: &str) -> String {
    read(root, &format!("{P2}/tasks/{id}.md")).lines().find_map(|l| l.strip_prefix("status: ")).unwrap_or("").to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_attaches_room_and_commits_messages() {
    let (_t, root) = setup("room", true);
    let (run, init) = run_once(&root, "T-0002").await;
    let allowed = arg_after(&init, "--allowedTools").unwrap();
    assert!(allowed.contains("Bash(date:*)") && allowed.ends_with("mcp__vo__room_read,mcp__vo__room_post"), "{allowed}");
    assert!(init["args"].as_array().unwrap().iter().any(|a| a == "--strict-mcp-config"));
    let cfg_path = arg_after(&init, "--mcp-config").expect("có --mcp-config");
    let cfg: Value = serde_json::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
    let sargs: Vec<&str> = cfg["mcpServers"]["vo"]["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    assert!(sargs.windows(2).any(|w| w == ["--agent", "marketing"]) && sargs.windows(2).any(|w| w == ["--run", run.as_str()]), "{sargs:?}");

    // Tin nhắn agent gửi: thông báo + câu hỏi pm (câu hỏi reviewer bị từ chối, mạo danh pm bị bỏ qua)
    let msgs: Vec<Value> = read(&root, &room::run_journal(&run)).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let kinds: Vec<(&str, &str)> = msgs.iter().map(|m| (m["kind"].as_str().unwrap(), m["from"].as_str().unwrap())).collect();
    assert_eq!(kinds, vec![("thong_bao", "marketing"), ("hoi", "marketing")], "{msgs:?}");
    assert_eq!(msgs[1]["to"], json!(["pm"]));
    let log = read(&root, &format!("runs/{}-{}/{run}.log", &run[4..8], &run[8..10]));
    assert!(log.contains("Không gắn tên `reviewer`"), "lý do từ chối tới được agent");
    assert_eq!(status(&root, "T-0002"), "review");

    // Nhật ký và cấu hình MCP được commit cùng lần chạy, không bị coi là agent ghi ngoài phạm vi
    let j = run_json(&root, &run);
    assert_eq!(j["violations"].as_array().unwrap().len(), 0, "{j}");
    let st = Command::new("git").arg("-C").arg(&root).args(["status", "--porcelain"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&st.stdout), "", "mọi file của lần chạy đã được commit");
    let files = Command::new("git").arg("-C").arg(&root).args(["show", "--name-only", "--format=", "HEAD"]).output().unwrap();
    let files = String::from_utf8_lossy(&files.stdout);
    assert!(files.contains(&format!("{run}.room.jsonl")) && files.contains(&format!("{run}.mcp.json")), "{files}");
    assert_eq!(errors(&root), Vec::<String>::new());
}

fn run_json(root: &Path, run: &str) -> Value {
    serde_json::from_str(&read(root, &format!("runs/{}-{}/{run}.json", &run[4..8], &run[8..10]))).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn room_caps_apply_inside_a_real_run() {
    let (_t, root) = setup("room-spam", true);
    let (run, _) = run_once(&root, "T-0002").await;
    assert_eq!(read(&root, &room::run_journal(&run)).lines().count(), 3, "tin thứ 4 bị từ chối");
    let log = read(&root, &format!("runs/{}-{}/{run}.log", &run[4..8], &run[8..10]));
    assert!(log.contains("tối đa 3 tin"), "agent nhận được lý do");
    assert_eq!(status(&root, "T-0002"), "review");
}

#[tokio::test(flavor = "multi_thread")]
async fn room_disabled_runs_like_before_g9() {
    let (_t, root) = setup("room", false);
    let (run, init) = run_once(&root, "T-0002").await;
    assert!(arg_after(&init, "--mcp-config").is_none());
    assert!(!arg_after(&init, "--allowedTools").unwrap().contains("mcp__"));
    assert!(!root.join(vo::runner::mcp_rel(&run, now())).exists());
    assert_eq!(read(&root, &room::run_journal(&run)), "");
    assert_eq!(status(&root, "T-0002"), "review");
}

// ---------- G9.3: trả lời theo lượt ----------

fn log_of(root: &Path, id: &str) -> String {
    read(root, &format!("{P2}/tasks/{id}.md"))
}

fn threads(root: &Path) -> Vec<room::Thread> {
    room::threads(&Office::load(root))
}

fn queue(root: &Path) -> Vec<vo::dispatcher::Item> {
    let o = Office::load(root);
    let cfg = o.config.clone().unwrap();
    vo::dispatcher::queue(&o, &cfg, vo::runner::now(), &[])
}

fn git_clean(root: &Path) {
    let st = Command::new("git").arg("-C").arg(root).args(["status", "--porcelain"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&st.stdout), "", "mọi file của lần chạy đã được commit");
}

fn profile_of(root: &Path, run: &str) -> String {
    read(root, &format!("runs/{}-{}/{run}.profile.md", &run[4..8], &run[8..10]))
}

#[tokio::test(flavor = "multi_thread")]
async fn ask_pm_waits_then_reply_resumes_the_task() {
    let (_t, root) = setup("ask-pm", true);
    let (run1, _) = run_once(&root, "T-0002").await;
    assert_eq!(status(&root, "T-0002"), "waiting", "{}", log_of(&root, "T-0002"));
    let th = threads(&root).into_iter().next().unwrap();
    assert_eq!(th.waiting_on, vec!["pm".to_string()]);
    assert!(log_of(&root, "T-0002").contains(&format!("[dispatcher] Chờ @pm trả lời {} ({run1})", th.id)));
    git_clean(&root);

    // Dispatcher: lượt trả lời đứng trước task todo; task đang chờ không vào hàng đợi
    let q = queue(&root);
    assert_eq!((q[0].target.as_str(), q[0].cmd, q[0].agent.as_str(), q[0].task.as_str()), (th.id.as_str(), vo::runner::Cmd::Reply, "pm", "T-0002"), "{q:?}");
    assert!(q[0].ready(), "{q:?}");
    assert!(q.iter().any(|i| i.target == "T-0004") && !q.iter().any(|i| i.target == "T-0002"), "{q:?}");
    assert_eq!(q[0].href(), "/tasks/T-0002");

    let (run2, init) = run_once(&root, &th.id).await;
    // Lượt trả lời: chỉ được nhắn trong chủ đề, MCP biết chủ đề, không ghi file
    let cfg: Value = serde_json::from_str(&fs::read_to_string(arg_after(&init, "--mcp-config").unwrap()).unwrap()).unwrap();
    let sargs: Vec<&str> = cfg["mcpServers"]["vo"]["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    assert!(sargs.windows(2).any(|w| w == ["--thread", th.id.as_str()]) && sargs.windows(2).any(|w| w == ["--cmd", "reply"]), "{sargs:?}");
    let j = run_json(&root, &run2);
    assert_eq!((j["task"].as_str(), j["agent"].as_str(), j["command"].as_str()), (Some("T-0002"), Some("pm"), Some("reply")), "token trừ vào task người hỏi: {j}");
    assert_eq!((j["thread"].as_str(), j["reply_for"].as_str()), (Some(th.id.as_str()), Some("pm")));
    assert_eq!(j["violations"].as_array().unwrap().len(), 0, "{j}");
    let p = profile_of(&root, &run2);
    assert!(p.contains("Lượt trả lời trong phòng dự án") && p.contains("Bài 600 hay 800 từ?") && p.contains("tư cách `@pm`"), "{p}");
    let msgs: Vec<Value> = read(&root, &room::run_journal(&run2)).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(msgs.len(), 1, "chủ đề khác bị từ chối: {msgs:?}");
    assert_eq!((msgs[0]["kind"].as_str(), msgs[0]["from"].as_str(), msgs[0]["thread"].as_str()), (Some("tra_loi"), Some("pm"), Some(th.id.as_str())));
    assert_eq!(status(&root, "T-0002"), "todo", "{}", log_of(&root, "T-0002"));
    assert!(log_of(&root, "T-0002").contains(&format!("Giao pm trả lời {} ({run2})", th.id)));
    assert!(threads(&root)[0].waiting_on.is_empty());
    git_clean(&root);

    // Task chạy tiếp (không bị coi là "không tiến triển"), hồ sơ có câu trả lời
    let q = queue(&root);
    assert!(q.iter().find(|i| i.target == "T-0002").is_some_and(|i| i.ready()), "{q:?}");
    let (run3, _) = run_once(&root, "T-0002").await;
    assert_eq!(status(&root, "T-0002"), "review");
    let p = profile_of(&root, &run3);
    assert!(p.contains("## Phòng dự án (hệ thống nạp sẵn)") && p.contains("Viết 600 từ, theo inbox/REQ-0002.md"), "{p}");
    assert_eq!(errors(&root), Vec::<String>::new());
    assert!(rules::validate(&Office::load(&root)).iter().all(|i| !i.message.contains("waiting")));
}

#[tokio::test(flavor = "multi_thread")]
async fn reply_waits_when_answerer_uses_codex() {
    // G12.2: Codex chưa gắn được phòng dự án: lượt `/reply` không chạy, hàng đợi nói rõ lý do
    let (_t, root) = setup("ask-pm", true);
    run_once(&root, "T-0002").await;
    assert_eq!(status(&root, "T-0002"), "waiting");
    let toml = read(&root, "vo.toml").replace("[agents.pm]\n", "[agents.pm]\nbrain = \"codex\"\n");
    w(&root, "vo.toml", &toml);
    let th = threads(&root).into_iter().next().unwrap();
    let q = queue(&root);
    let it = q.iter().find(|i| i.target == th.id).expect("lượt trả lời vẫn trong hàng đợi");
    assert!(it.wait.as_deref().is_some_and(|w| w.contains("pm dùng Codex, chưa trả lời được trong phòng dự án") && w.contains("[codex] room = true")), "{it:?}");
}

/// G12.5: Codex có phòng dự án khi bật `[codex] room = true`
fn codex_room(root: &Path, roles: &[&str]) {
    let mut toml = read(root, "vo.toml");
    for r in roles {
        toml = toml.replace(&format!("[agents.{r}]\n"), &format!("[agents.{r}]\nbrain = \"codex\"\n"));
    }
    w(root, "vo.toml", &format!("{toml}\n[codex]\nroom = true\n"));
    for a in [&["add", "vo.toml"][..], &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "codex room"]] {
        assert!(Command::new("git").arg("-C").arg(root).args(a).status().unwrap().success());
    }
}

fn codex_mcp_args(init: &Value) -> Vec<String> {
    let a: Vec<&str> = init["args"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    a.windows(2).filter(|w| w[0] == "-c" && w[1].starts_with("mcp_servers.vo.")).map(|w| w[1].to_string()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_answers_reply_turn_when_room_enabled() {
    let (_t, root) = setup("ask-pm", true);
    run_once(&root, "T-0002").await;
    assert_eq!(status(&root, "T-0002"), "waiting");
    codex_room(&root, &["pm"]);
    let th = threads(&root).into_iter().next().unwrap();
    let q = queue(&root);
    assert!(q.iter().find(|i| i.target == th.id).is_some_and(|i| i.ready()), "{q:?}");

    let (run, init) = run_once(&root, &th.id).await;
    assert_eq!(init["type"], "thread.started", "chạy qua Codex: {init}");
    let mcp = codex_mcp_args(&init);
    assert!(mcp.iter().any(|a| a == "mcp_servers.vo.required=true"), "{mcp:?}");
    assert!(mcp.iter().any(|a| a.starts_with("mcp_servers.vo.args=") && a.contains(&th.id) && a.contains("\"reply\"")), "{mcp:?}");
    assert!(mcp.iter().any(|a| a.starts_with("mcp_servers.vo.enabled_tools=") && a.contains("room_post") && !a.contains("mcp__")), "{mcp:?}");
    assert!(arg_after(&init, "--mcp-config").is_none() && arg_after(&init, "--allowedTools").is_none());
    let j = run_json(&root, &run);
    assert_eq!((j["brain"].as_str(), j["command"].as_str(), j["reply_for"].as_str()), (Some("codex"), Some("reply"), Some("pm")), "{j}");
    let msgs: Vec<Value> = read(&root, &room::run_journal(&run)).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert_eq!((msgs[0]["kind"].as_str(), msgs[0]["from"].as_str()), (Some("tra_loi"), Some("pm")));
    assert_eq!(status(&root, "T-0002"), "todo", "{}", log_of(&root, "T-0002"));
    assert!(threads(&root)[0].waiting_on.is_empty());
    git_clean(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_worker_posts_to_room_when_enabled() {
    let (_t, root) = setup("ask-pm", true);
    let owner = read(&root, &format!("{P2}/tasks/T-0002.md")).lines().find_map(|l| l.strip_prefix("owner: ")).unwrap().trim().to_string();
    codex_room(&root, &[owner.as_str()]);
    let (run, init) = run_once(&root, "T-0002").await;
    assert_eq!(init["type"], "thread.started", "{init}");
    assert!(codex_mcp_args(&init).iter().any(|a| a.starts_with("mcp_servers.vo.command=")), "{init}");
    assert_eq!(status(&root, "T-0002"), "waiting", "{}", log_of(&root, "T-0002"));
    assert_eq!(threads(&root)[0].waiting_on, vec!["pm".to_string()]);
    let log = read(&root, &format!("runs/{}-{}/{run}.log", &run[4..8], &run[8..10]));
    assert!(log.contains("room_post"), "Live thấy lệnh MCP của Codex: {log}");
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_without_room_flag_gets_no_mcp() {
    let (_t, root) = setup("room", true);
    let owner = read(&root, &format!("{P2}/tasks/T-0002.md")).lines().find_map(|l| l.strip_prefix("owner: ")).unwrap().trim().to_string();
    let toml = read(&root, "vo.toml").replace(&format!("[agents.{owner}]\n"), &format!("[agents.{owner}]\nbrain = \"codex\"\n"));
    w(&root, "vo.toml", &toml);
    let (run, init) = run_once(&root, "T-0002").await;
    assert_eq!(init["type"], "thread.started");
    assert!(codex_mcp_args(&init).is_empty(), "{init}");
    assert!(!root.join(vo::runner::mcp_rel(&run, now())).exists());
    assert_eq!(read(&root, &room::run_journal(&run)), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn ask_dep_is_answered_by_owner_of_that_task() {
    let (_t, root) = setup("ask-dep", true);
    let f = format!("{P2}/tasks/T-0002.md");
    w(&root, &f, &read(&root, &f).replace("depends_on: []", "depends_on: [T-0003]"));
    let f3 = format!("{P2}/tasks/T-0003.md");
    w(&root, &f3, &read(&root, &f3).replace("\n## Log", "\n## Bàn giao\n- Số liệu lấy từ báo cáo quý 3.\n\n## Log"));
    run_once(&root, "T-0002").await;
    assert_eq!(status(&root, "T-0002"), "waiting");
    let th = threads(&root).into_iter().next().unwrap();
    assert_eq!(th.waiting_on, vec!["T-0003".to_string()]);
    let q = queue(&root);
    assert_eq!((q[0].cmd, q[0].agent.as_str()), (vo::runner::Cmd::Reply, "marketing"), "{q:?}");

    let (run, _) = run_once(&root, &th.id).await;
    let msgs: Vec<Value> = read(&root, &room::run_journal(&run)).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!((msgs[0]["from"].as_str(), msgs[0]["as_task"].as_str()), (Some("marketing"), Some("T-0003")), "trả lời với tư cách người làm T-0003");
    assert_eq!(run_json(&root, &run)["reply_for"], "T-0003");
    let p = profile_of(&root, &run);
    assert!(p.contains("người làm `T-0003`") && p.contains("Số liệu lấy từ báo cáo quý 3."), "hồ sơ có Bàn giao của T-0003: {p}");
    assert!(log_of(&root, "T-0002").contains("thay @T-0003"));
    assert_eq!(status(&root, "T-0002"), "todo");
}

#[tokio::test(flavor = "multi_thread")]
async fn asking_then_finishing_does_not_block() {
    let (_t, root) = setup("ask-and-finish", true);
    run_once(&root, "T-0002").await;
    assert_eq!(status(&root, "T-0002"), "review");
    assert_eq!(threads(&root)[0].waiting_on, vec!["pm".to_string()], "câu hỏi vẫn mở");
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_reply_tells_ceo_and_task_keeps_waiting() {
    let (_t, root) = setup("reply-silent", true);
    run_once(&root, "T-0002").await;
    let th = threads(&root)[0].id.clone();
    let (run, _) = run_once(&root, &th).await;
    assert_eq!(status(&root, "T-0002"), "waiting");
    let t = threads(&root).into_iter().next().unwrap();
    assert_eq!(t.waiting_on, vec!["pm".to_string(), "ceo".to_string()], "hệ thống chuyển CEO");
    let o = Office::load(&root);
    let sys = o.messages.iter().find(|m| m.from == "system").expect("có tin hệ thống");
    assert!(sys.path.starts_with("room/system-") && sys.text.contains(&run) && sys.to == ["ceo"], "{sys:?}");
    assert!(log_of(&root, "T-0002").contains("không có kết quả"));
    // Không xếp lượt lại cho PM: chờ CEO
    assert!(!queue(&root).iter().any(|i| i.target == th), "{:?}", queue(&root));
    git_clean(&root);
    assert_eq!(errors(&root), Vec::<String>::new());

    // CEO trả lời → task chạy tiếp
    // (giờ thật: tin phải đứng sau câu hỏi)
    let t = vo::runner::now();
    let o = Office::load(&root);
    let ceo = Poster::ceo(t);
    let m = room::check_post(&o, &RoomCfg::default(), &ceo, &input(json!({"thread": th, "kind":"tra_loi","text":"Viết 700 từ."})), t).unwrap();
    room::append(&root, &ceo.journal(t), &m).unwrap();
    let files = vo::runner::release_waiting(&root, "", vo::runner::now()).unwrap();
    assert_eq!(files, vec![format!("{P2}/tasks/T-0002.md")]);
    assert_eq!(status(&root, "T-0002"), "todo");
}

#[tokio::test(flavor = "multi_thread")]
async fn reply_writing_files_is_reverted_but_message_kept() {
    let (_t, root) = setup("reply-overreach", true);
    run_once(&root, "T-0002").await;
    let th = threads(&root)[0].id.clone();
    let (run, _) = run_once(&root, &th).await;
    let j = run_json(&root, &run);
    assert!(j["violations"][0].as_str().unwrap().contains("ngoài phạm vi"), "{j}");
    assert!(!root.join(format!("{P2}/outputs/T-0002/tra-loi.md")).exists(), "đã hoàn tác");
    let o = Office::load(&root);
    assert!(o.messages.iter().any(|m| m.run == run && m.kind == "tra_loi"), "giữ tin nhắn");
    assert!(o.messages.iter().any(|m| m.from == "system" && m.kind == "thong_bao" && m.text.contains("ngoài phạm vi")));
    assert_eq!(status(&root, "T-0002"), "todo", "đã có trả lời: task người hỏi không bị chặn");
    git_clean(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_cannot_set_waiting_itself() {
    let (_t, root) = setup("self-waiting", true);
    let (run, _) = run_once(&root, "T-0002").await;
    assert_eq!(status(&root, "T-0002"), "blocked");
    assert!(run_json(&root, &run)["violations"][0].as_str().unwrap().contains("`doing` → `waiting`"));
}

#[tokio::test(flavor = "multi_thread")]
async fn recover_requeues_an_interrupted_reply() {
    let (_t, root) = setup("ask-pm", true);
    run_once(&root, "T-0002").await;
    let th = threads(&root)[0].id.clone();
    // App tắt giữa lượt trả lời: có dòng giao việc, không có RUN json
    let rid = format!("RUN-{}", vo::runner::now().format("%Y%m%d-%H%M%S"));
    let f = format!("{P2}/tasks/T-0002.md");
    w(&root, &f, &format!("{}- 2026-12-21 16:00 [dispatcher] Giao pm trả lời {th} ({rid})\n", read(&root, &f)));
    let r = vo::runner::recover(&root, vo::runner::now()).unwrap();
    assert!(r.notes.iter().any(|n| n.contains(&rid)), "{:?}", r.notes);
    let j = run_json(&root, &rid);
    assert_eq!((j["exit"].as_str(), j["task"].as_str(), j["thread"].as_str(), j["reply_for"].as_str()), (Some("error"), Some("T-0002"), Some(th.as_str()), Some("pm")), "{j}");
    assert_eq!(status(&root, "T-0002"), "waiting");
    let q = queue(&root);
    assert!(q.iter().find(|i| i.target == th).is_some_and(|i| i.ready()), "xếp lượt lại: {q:?}");
}

#[test]
fn waiting_without_open_question_warns() {
    let (_t, root) = setup("ok", true);
    let f = format!("{P2}/tasks/T-0002.md");
    w(&root, &f, &read(&root, &f).replace("status: todo", "status: waiting"));
    let o = Office::load(&root);
    assert!(rules::validate(&o).iter().any(|i| i.level == Level::Warning && i.path == f && i.message.contains("waiting")));
    // Có câu hỏi đang chờ thì không cảnh báo
    post(&root, &Poster::agent("marketing", "T-0002", RUN), hoi("pm")).unwrap();
    assert!(!rules::validate(&Office::load(&root)).iter().any(|i| i.message.contains("`waiting`")));
}

#[tokio::test(flavor = "multi_thread")]
async fn dispatcher_runs_question_answer_and_finish_without_ceo() {
    let (_t, root) = setup("ask-pm", true);
    let s = AppState::new(root.to_path_buf());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    let mut runs: Vec<(vo::runner::Cmd, String)> = vec![];
    for _ in 0..20 {
        let Some(run) = s.tick() else { break };
        let h = s.run_handle(&run).unwrap();
        for _ in 0..600 {
            if h.done() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        runs.push((h.spec.cmd, h.spec.target.clone()));
    }
    use vo::runner::Cmd::*;
    let i = runs.iter().position(|(c, t)| *c == Work && t == "T-0002").unwrap();
    assert_eq!(runs[i + 1].0, Reply, "có câu hỏi thì lượt trả lời chạy ngay sau: {runs:?}");
    assert!(runs[i + 1].1.starts_with("TH-"));
    assert_eq!(runs.iter().filter(|(c, t)| *c == Work && t == "T-0002").count(), 2, "{runs:?}");
    for id in ["T-0002", "T-0004"] {
        assert_eq!(status(&root, id), "done", "{runs:?}");
    }
    assert_eq!(errors(&root), Vec::<String>::new());
    git_clean(&root);
}

/// Thử thật (tốn token, dùng haiku): `VO_REAL_CLAUDE=1 cargo test --test room real_claude -- --ignored --nocapture --test-threads 1`.
/// Chép office/ thật ra thư mục tạm, T-0017 gửi tin `q` cho @pm, cho Claude thật (PM dùng haiku) trả lời qua Runner.
async fn real_reply(q: Value) -> (tempfile::TempDir, PathBuf, vo::runner::Outcome, vo::runner::Spec) {
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/../office");
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("office có dấu cách");
    for e in walkdir::WalkDir::new(src).into_iter().flatten() {
        let rel = e.path().strip_prefix(src).unwrap();
        if rel.starts_with(".git") || rel.starts_with(".vo") {
            continue;
        }
        let dst = root.join(rel);
        if e.file_type().is_dir() {
            fs::create_dir_all(&dst).unwrap();
        } else {
            fs::copy(e.path(), &dst).unwrap();
        }
    }
    let p5 = "projects/P-005-huong-dan-nguoi-moi";
    w(&root, &format!("{p5}/project.md"), &read(&root, &format!("{p5}/project.md")).replacen("status: done", "status: active", 1));
    let t = format!("{p5}/tasks/T-0017.md");
    w(&root, &t, &read(&root, &t).replacen("status: done", "status: waiting", 1));
    let cfg = read(&root, "vo.toml").replace("\r\n", "\n").replacen("[room]\nenabled = false", "[room]\nenabled = true", 1);
    let cfg = cfg.replacen("[agents.pm]\nenabled = true\nmodel = \"sonnet\"", "[agents.pm]\nenabled = true\nmodel = \"haiku\"", 1);
    w(&root, "vo.toml", &cfg);
    let c = Office::load(&root).config.unwrap();
    assert!(c.room.enabled && c.agents["pm"].model == "haiku", "đã bật [room], PM dùng haiku trong bản sao");
    let t0 = vo::runner::now();
    let me = Poster::agent("writer", "T-0017", "RUN-20261221-090000");
    let o = Office::load(&root);
    let m = room::check_post(&o, &RoomCfg::default(), &me, &input(q), t0).unwrap();
    room::append(&root, &me.journal(t0), &m).unwrap();
    // SAFETY: test thử thật chạy lần lượt (--test-threads 1)
    unsafe { std::env::set_var("VO_BIN", VO) };
    let spec = vo::runner::prepare(&root, &Options::default(), &m.thread, vo::runner::now(), &[]).unwrap();
    let before = vo::guard::Snapshot::take(&root);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let ex = vo::runner::execute(&root, &spec, &Default::default(), rx).await;
    let out = vo::runner::finalize(&root, &spec, &before, &ex, &Default::default(), &[], vo::runner::now()).unwrap();
    println!("note: {}\nsummary: {}\nviolations: {:?}", out.note, out.summary, out.violations);
    println!("journal:\n{}", read(&root, &room::run_journal(&spec.run_id)));
    println!("T-0017:\n{}", read(&root, &t).lines().filter(|l| l.starts_with("status:") || l.starts_with("depends_on:") || l.contains("[dispatcher]")).collect::<Vec<_>>().join("\n"));
    (tmp, root, out, spec)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn real_claude_answers_a_question() {
    if std::env::var("VO_REAL_CLAUDE").is_err() {
        return;
    }
    let t = "projects/P-005-huong-dan-nguoi-moi/tasks/T-0017.md";
    let (_tmp, root, out, spec) =
        real_reply(json!({"title":"Độ dài phần hướng dẫn","to":["pm"],"kind":"hoi","text":"Tiêu chí ghi 'ngắn gọn': nên dưới 500 hay 800 từ?","seen":[t],"fallback":"Viết dưới 500 từ"})).await;
    assert!(out.violations.is_empty(), "{:?}", out.violations);
    assert!(!read(&root, &room::run_journal(&spec.run_id)).is_empty(), "Claude thật đã trả lời trong phòng");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn real_claude_pm_spawns_a_task() {
    if std::env::var("VO_REAL_CLAUDE").is_err() {
        return;
    }
    let (_tmp, root, out, spec) = real_reply(json!({"title":"Cần ảnh minh hoạ cho bài hướng dẫn","to":["pm"],"kind":"de_xuat_task",
        "text":"Bài hướng dẫn người mới (T-0017) cần 1 ảnh minh hoạ các bước. Đề xuất: designer làm 1 ảnh, phòng marketing, khoảng 100000 token. T-0017 chờ ảnh này để chèn vào bài."})).await;
    assert!(out.violations.is_empty(), "{:?}", out.violations);
    let o = Office::load(&root);
    let d = o.messages.iter().find(|m| m.run == spec.run_id && m.kind == "quyet_dinh").expect("PM gửi quyết định");
    println!("new_tasks: {:?}", d.new_tasks);
    for n in &d.new_tasks {
        let t = o.tasks.iter().find(|t| &t.id == n).unwrap();
        println!("{} · {} · {}/{} · {} · {} token", t.id, t.title, t.owner, t.dept, t.status, t.budget_tokens);
    }
    let errs: Vec<String> = rules::validate(&o).into_iter().filter(|i| i.level == Level::Error).map(|i| i.to_string()).collect();
    assert!(errs.is_empty(), "{errs:?}");
}

// ---------- G9.4: việc phát sinh ----------

/// `/work` T-0002 gửi `de_xuat_task` @pm (→ waiting), rồi lượt `/reply` của PM. Trả (mã chủ đề, RUN json của lượt PM).
async fn propose(root: &Path) -> (String, Value) {
    run_once(root, "T-0002").await;
    assert_eq!(status(root, "T-0002"), "waiting", "{}", log_of(root, "T-0002"));
    let th = threads(root).into_iter().next().unwrap();
    assert_eq!(th.pending.iter().map(|(a, w, _)| (a.as_str(), w.as_str())).collect::<Vec<_>>(), vec![("T-0002", "pm")]);
    let q = queue(root);
    assert_eq!((q[0].cmd, q[0].agent.as_str()), (vo::runner::Cmd::Reply, "pm"), "{q:?}");
    let (run, _) = run_once(root, &th.id).await;
    (th.id, run_json(root, &run))
}

fn deps(root: &Path, id: &str) -> String {
    read(root, &format!("{P2}/tasks/{id}.md")).lines().find_map(|l| l.strip_prefix("depends_on: ")).unwrap_or("").to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn pm_spawns_a_task_and_proposer_waits_for_it() {
    let (_t, root) = setup("propose-task", true);
    let (th, j) = propose(&root).await;
    assert_eq!(j["violations"].as_array().unwrap().len(), 0, "{j}");
    assert_eq!(status(&root, "T-0010"), "todo");
    assert_eq!(deps(&root, "T-0002"), "[T-0010]", "Rust nối depends_on, không phải PM");
    assert_eq!(status(&root, "T-0002"), "todo");
    assert!(log_of(&root, "T-0002").contains(&format!("thêm depends_on T-0010 (task phát sinh từ {th})")));
    let p = profile_of(&root, j["id"].as_str().unwrap());
    assert!(p.contains("### Task phát sinh") && p.contains("còn **2** task") && p.contains(&format!("`{P2}/tasks/T-*.md`")), "{p}");
    // T-0002 đợi task mới xong; task mới được giao
    let q = queue(&root);
    assert!(q.iter().find(|i| i.target == "T-0002").and_then(|i| i.wait.clone()).is_some_and(|w| w.contains("T-0010")), "{q:?}");
    assert!(q.iter().find(|i| i.target == "T-0010").is_some_and(|i| i.ready()), "{q:?}");
    assert!(threads(&root)[0].closed, "quyết định đóng chủ đề");
    assert_eq!(errors(&root), Vec::<String>::new());
    git_clean(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn spawn_over_limit_must_wait_for_ceo() {
    let (_t, root) = setup("propose-blocked", true);
    let (_, j) = propose(&root).await;
    assert_eq!(j["violations"].as_array().unwrap().len(), 0, "2 todo + 1 blocked là đúng luật: {j}");
    assert_eq!((status(&root, "T-0010"), status(&root, "T-0011"), status(&root, "T-0012")), ("todo".into(), "todo".into(), "blocked".into()));
    assert_eq!(deps(&root, "T-0002"), "[T-0010, T-0011, T-0012]");
    let o = Office::load(&root);
    assert!(o.messages.iter().any(|m| m.from == "system" && m.to == ["ceo"] && m.text.contains("T-0012")), "báo CEO duyệt");
    assert_eq!(errors(&root), Vec::<String>::new());
    git_clean(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn spawn_breaking_rules_is_reverted() {
    for (fake, why) in [
        ("propose-over-limit", "chỉ còn 2 chỗ"),
        ("propose-budget", "vượt"),
        ("propose-modify", "chỉ được tạo task mới"),
    ] {
        let (_t, root) = setup(fake, true);
        let (_, j) = propose(&root).await;
        let v: Vec<&str> = j["violations"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        assert!(v.iter().any(|x| x.contains(why)), "{fake}: {v:?}");
        assert!(!root.join(format!("{P2}/tasks/T-0010.md")).exists(), "{fake}: task mới bị hoàn tác");
        assert_eq!(deps(&root, "T-0002"), "[]", "{fake}");
        let o = Office::load(&root);
        assert!(o.messages.iter().any(|m| m.from == "system" && m.text.contains("vi phạm")), "{fake}: báo CEO");
        // Tin quyết định còn trong nhật ký: chỉ cảnh báo, không làm hỏng office
        assert_eq!(errors(&root), Vec::<String>::new(), "{fake}");
        git_clean(&root);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pm_can_reject_a_proposal() {
    let (_t, root) = setup("propose-reject", true);
    let (_, j) = propose(&root).await;
    assert_eq!(j["violations"].as_array().unwrap().len(), 0, "{j}");
    assert_eq!((status(&root, "T-0002"), deps(&root, "T-0002")), ("todo".into(), "[]".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn dispatcher_runs_spawned_task_before_the_proposer() {
    let (_t, root) = setup("propose-task", true);
    let s = AppState::new(root.to_path_buf());
    *s.0.run_opts.lock().unwrap() = Options { bin: Some(PathBuf::from(FAKE)), timeout: None };
    s.refresh().unwrap();
    let mut runs: Vec<(vo::runner::Cmd, String)> = vec![];
    for _ in 0..30 {
        let Some(run) = s.tick() else { break };
        let h = s.run_handle(&run).unwrap();
        for _ in 0..600 {
            if h.done() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        runs.push((h.spec.cmd, h.spec.target.clone()));
    }
    use vo::runner::Cmd::*;
    let pos = |c: vo::runner::Cmd, t: &str, n: usize| runs.iter().enumerate().filter(|(_, (x, y))| *x == c && y == t).nth(n).map(|(i, _)| i).unwrap_or_else(|| panic!("thiếu {c:?} {t}: {runs:?}"));
    assert!(pos(Review, "T-0010", 0) < pos(Work, "T-0002", 1), "task phát sinh xong trước khi T-0002 làm tiếp: {runs:?}");
    for id in ["T-0002", "T-0010"] {
        assert_eq!(status(&root, id), "done", "{runs:?}");
    }
    assert_eq!(errors(&root), Vec::<String>::new());
    git_clean(&root);
}

// ---------- G9.5: web + CEO ----------

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

async fn send(s: &AppState, r: Request<Body>) -> (StatusCode, String, String) {
    let res = vo::web::router(s.clone()).oneshot(r).await.unwrap();
    let st = res.status();
    let loc = res.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
    let b = axum::body::to_bytes(res.into_body(), 10_000_000).await.unwrap();
    (st, loc, String::from_utf8_lossy(&b).into_owned())
}

fn web_post(uri: &str, form: &str, origin: Option<&str>) -> Request<Body> {
    // G11 1.4: POST phải có Origin khớp Host. `None` = form của chính trang (như trình duyệt gửi)
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, origin.unwrap_or("http://127.0.0.1:7878"))
        .body(Body::from(form.to_string()))
        .unwrap()
}

fn web_get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

fn last_commit(root: &Path) -> String {
    let o = Command::new("git").arg("-C").arg(root).args(["log", "-1", "--format=%s"]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn web(root: &Path) -> AppState {
    let s = AppState::new(root.to_path_buf());
    s.refresh().unwrap();
    s
}

/// Task T-0002 hỏi @pm rồi chuyển `waiting`. Trả (mã lần chạy, mã chủ đề).
async fn waiting_on_pm(root: &Path) -> (String, String) {
    let (run, _) = run_once(root, "T-0002").await;
    assert_eq!(status(root, "T-0002"), "waiting");
    (run, threads(root)[0].id.clone())
}

#[tokio::test(flavor = "multi_thread")]
async fn ceo_reads_the_room_on_every_page() {
    let (_t, root) = setup("ask-pm", true);
    let (run, th) = waiting_on_pm(&root).await;
    let s = web(&root);
    let pages = [
        ("/room".to_string(), vec![th.clone(), "Phòng dự án".into(), "Chờ @pm".into(), "CEO mở chủ đề mới".into()]),
        ("/room?state=closed".into(), vec!["Chưa có chủ đề nào khớp bộ lọc".into()]),
        ("/room?project=P-002&state=open".into(), vec![th.clone()]),
        (format!("/room/{th}"), vec!["Bài 600 hay 800 từ?".into(), "Nếu không có trả lời".into(), "CEO nhắn".into(), "to_T-0002\" checked".into(), "/tasks/T-0002/skip".into()]),
        ("/tasks/T-0002".into(), vec!["Chờ đồng nghiệp:".into(), format!("đang chờ @pm ở <a href=\"/room/{th}\">"), "Bỏ qua, làm theo phương án mặc định".into()]),
        (format!("/runs/{run}"), vec!["Tin nhắn trong phòng dự án (1)".into(), format!("/room/{th}")]),
        ("/".into(), vec!["1 việc chờ đồng nghiệp".into(), "href=\"/room\"".into()]),
        ("/projects?id=P-002".into(), vec!["/room?project=P-002".into()]),
    ];
    for (uri, needles) in pages {
        let (st, _, body) = send(&s, web_get(&uri)).await;
        assert_eq!(st, StatusCode::OK, "{uri}");
        for n in needles {
            assert!(body.contains(&n), "{uri} thiếu `{n}`");
        }
    }
    let (st, _, _) = send(&s, web_get("/room/TH-khong-co")).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // Task không dính chủ đề nào: không có phần Phòng
    let (_, _, body) = send(&s, web_get("/tasks/T-0004")).await;
    assert!(!body.contains("Chờ đồng nghiệp:") && !body.contains("<h2>Phòng dự án</h2>"));
}

#[tokio::test(flavor = "multi_thread")]
async fn ceo_answer_releases_the_waiting_task() {
    let (_t, root) = setup("ask-pm", true);
    let (_, th) = waiting_on_pm(&root).await;
    let s = web(&root);
    let form = "kind=tra_loi&to_T-0002=on&text=Vi%E1%BA%BFt+800+t%E1%BB%AB";
    // Form từ trang lạ: chặn, không ghi gì
    for o in ["http://evil.example", "http://localhost.evil.example"] {
        let (st, _, _) = send(&s, web_post(&format!("/room/{th}/post"), form, Some(o))).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
    }
    let mut r = web_post(&format!("/room/{th}/post"), form, None);
    r.headers_mut().insert("sec-fetch-site", "cross-site".parse().unwrap());
    assert_eq!(send(&s, r).await.0, StatusCode::FORBIDDEN);
    assert_eq!(status(&root, "T-0002"), "waiting");

    let (st, loc, _) = send(&s, web_post(&format!("/room/{th}/post"), &format!("{form}&back=%2Froom%2F{th}"), Some("http://127.0.0.1:7878"))).await;
    assert_eq!((st, loc.as_str()), (StatusCode::SEE_OTHER, format!("/room/{th}").as_str()));
    assert_eq!(status(&root, "T-0002"), "todo", "{}", log_of(&root, "T-0002"));
    assert_eq!(last_commit(&root), format!("ceo: nhắn {th}"));
    git_clean(&root);
    let ceo_files: Vec<String> = room::journal_files(&root).into_iter().filter(|f| f.starts_with("room/ceo-")).collect();
    assert_eq!(ceo_files.len(), 1, "{ceo_files:?}");
    let t = threads(&root).into_iter().find(|t| t.id == th).unwrap();
    assert!(t.waiting_on.is_empty() && !t.closed, "{t:?}");
    let (_, _, body) = send(&s, web_get(&format!("/room/{th}"))).await;
    assert!(body.contains("msg msg-ceo") && body.contains("Viết 800 từ") && body.contains("hết chờ"), "trang có tin CEO và thông báo");

    // Tin sai luật: báo lỗi, không ghi
    let (st, _, _) = send(&s, web_post(&format!("/room/{th}/post"), "kind=tra_loi&text=", None)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(last_commit(&root), format!("ceo: nhắn {th}"));
    let (_, _, body) = send(&s, web_get(&format!("/room/{th}"))).await;
    assert!(body.contains("flash err"), "lỗi hiện ra cho CEO");

    // Quyết định: đóng chủ đề, hết ô nhắn
    let (st, _, _) = send(&s, web_post(&format!("/room/{th}/post"), "kind=quyet_dinh&to_all=on&text=Ch%E1%BB%91t+800+t%E1%BB%AB", None)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert!(threads(&root).iter().find(|t| t.id == th).unwrap().closed);
    let (_, _, body) = send(&s, web_get(&format!("/room/{th}"))).await;
    assert!(body.contains("Chủ đề đã đóng") && !body.contains("/post\""));
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn ceo_skips_the_wait_and_opens_threads() {
    let (_t, root) = setup("ask-pm", true);
    let (_, th) = waiting_on_pm(&root).await;
    let s = web(&root);
    assert_eq!(send(&s, web_post("/tasks/T-0002/skip", "note=", Some("http://evil.example"))).await.0, StatusCode::FORBIDDEN);
    let (st, loc, _) = send(&s, web_post("/tasks/T-0002/skip", "note=Vi%E1%BA%BFt+600", None)).await;
    assert_eq!((st, loc.as_str()), (StatusCode::SEE_OTHER, "/tasks/T-0002"));
    assert_eq!(status(&root, "T-0002"), "todo", "{}", log_of(&root, "T-0002"));
    assert_eq!(last_commit(&root), format!("ceo: bỏ qua chờ trả lời T-0002 (chốt {th})"));
    let t = threads(&root).into_iter().find(|t| t.id == th).unwrap();
    assert!(t.closed, "Bỏ qua = CEO chốt chủ đề");
    let o = Office::load(&root);
    let last = o.messages.last().unwrap();
    assert_eq!((last.from.as_str(), last.kind.as_str()), ("ceo", "quyet_dinh"));
    assert!(last.text.contains("phương án mặc định") && last.text.contains("Viết 600"), "{}", last.text);
    git_clean(&root);
    // Task không ở `waiting`: từ chối
    let (st, _, _) = send(&s, web_post("/tasks/T-0004/skip", "", None)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(status(&root, "T-0004"), "todo");
    assert_eq!(last_commit(&root), format!("ceo: bỏ qua chờ trả lời T-0002 (chốt {th})"));

    // CEO mở chủ đề mới về T-0004, hỏi @pm
    let (st, loc, _) = send(&s, web_post("/room/new/post", "task=T-0004&title=H%E1%BA%A1n+giao&kind=hoi&to_pm=on&text=Khi+n%C3%A0o+xong%3F", None)).await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    let ts = threads(&root);
    let n = ts.iter().find(|t| t.task == "T-0004").expect("chủ đề mới");
    assert_eq!(loc, format!("/room/{}", n.id));
    assert_eq!((n.opened_by.as_str(), n.waiting_on.clone()), ("ceo", vec!["pm".to_string()]));
    assert_eq!(last_commit(&root), format!("ceo: nhắn {}", n.id));
    // Thiếu tiêu đề: không mở
    let (_, loc, _) = send(&s, web_post("/room/new/post", "task=T-0004&title=&kind=hoi&to_pm=on&text=x", None)).await;
    assert_eq!(loc, "/room");
    assert_eq!(threads(&root).len(), ts.len());
    git_clean(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn report_has_a_room_line() {
    let (_t, root) = setup("ask-pm", true);
    waiting_on_pm(&root).await;
    let o = Office::load(&root);
    let d = vo::runner::now().date();
    assert_eq!(vo::report::room_line(&o, d, d), "Phòng: 1 tin, 1 chủ đề mới, 0 chờ CEO, 0 task phát sinh");
    let cfg = o.config.clone().unwrap();
    assert!(vo::report::daily(&o, &cfg, d, vo::runner::now()).contains("- Phòng: 1 tin"));
    assert!(vo::report::weekly(&o, &cfg, d, vo::runner::now()).contains("Phòng: 1 tin"));
    let y = d - chrono::Duration::days(1);
    assert!(vo::report::room_line(&o, y, y).starts_with("Phòng: 0 tin, 0 chủ đề mới"));
}

// ---------- G9.6: họp đứng ----------

fn at(d: chrono::NaiveDate, hm: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(&format!("{d} {hm}:00"), "%Y-%m-%d %H:%M:%S").unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn standup_summarises_yesterday_today_and_blockers() {
    let (_t, root) = setup("ask-pm", true);
    let (_, th) = waiting_on_pm(&root).await;
    w(&root, &format!("{P2}/tasks/T-0005.md"), &task("T-0005", "P-002", "blocked", "ok").replace("blocked_reason: \"\"", "blocked_reason: \"Chọn hosting nào?\""));
    let o = Office::load(&root);
    let tomorrow = at(vo::runner::now().date() + chrono::Duration::days(1), "09:00");
    let t = vo::standup::text(&o, "P-002", tomorrow).unwrap();
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines[0], format!("Họp đứng {} · P-002", tomorrow.format("%d/%m")), "{t}");
    assert!(lines.contains(&format!("- pm: hôm qua không chạy. Hôm nay: trả lời {th}. Vướng: không").as_str()), "{t}");
    assert!(lines.contains(&"- marketing: hôm qua T-0002 (→ waiting). Hôm nay: T-0004. Vướng: T-0002 chờ @pm, T-0005 bị chặn"), "{t}");
    assert!(lines.iter().any(|l| l.starts_with(&format!("- Đang chờ: {th} chờ @pm (từ ")) && l.ends_with("hôm qua)")), "{t}");
    assert!(lines.contains(&"- Chờ CEO: T-0005 bị chặn: \"Chọn hosting nào?\""), "{t}");
    // Việc hôm nay chưa chạy được: ghi lý do chờ của Dispatcher, giữ nguyên mã task
    w(&root, &format!("{P2}/tasks/T-0004.md"), &task("T-0004", "P-002", "todo", "ok").replace("depends_on: []", "depends_on: [T-0002]"));
    let t = vo::standup::text(&Office::load(&root), "P-002", tomorrow).unwrap();
    let l = t.lines().find(|l| l.starts_with("- marketing:")).unwrap();
    assert!(l.contains("Hôm nay: T-0004 còn chờ T-0002 xong. Vướng:"), "{l}");
    // Dự án không có gì để báo
    w(&root, &format!("{P3}/tasks/T-0009.md"), &task("T-0009", "P-003", "done", "ok"));
    assert_eq!(vo::standup::text(&Office::load(&root), "P-003", tomorrow), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn standup_posts_once_a_day_after_its_time() {
    let (_t, root) = setup("ok", true);
    let d = vo::runner::now().date();
    let o = Office::load(&root);
    assert_eq!(vo::standup::due(&o, at(d, "08:29")), Vec::<String>::new(), "chưa tới 08:30");
    let active: Vec<String> = o.projects.iter().filter(|p| p.status == vo::model::ProjectStatus::Active).map(|p| p.id.clone()).collect();
    assert_eq!(vo::standup::due(&o, at(d, "10:00")), active, "mở máy muộn vẫn gửi");

    let s = web(&root);
    let notes = s.chores(at(d, "10:00"));
    assert!(notes.iter().any(|n| n.contains("họp đứng: P-002")), "{notes:?}");
    let log = Command::new("git").arg("-C").arg(&root).args(["log", "--format=%s"]).output().unwrap();
    assert!(String::from_utf8_lossy(&log.stdout).lines().any(|l| l.starts_with("room: họp đứng ") && l.contains("P-002")), "có commit họp đứng");
    git_clean(&root);
    let ts = threads(&root);
    let ch = ts.iter().find(|t| t.id == "TH-hop-dung-P-002").expect("kênh họp đứng");
    assert_eq!((ch.title.as_str(), ch.opened_by.as_str(), ch.messages.len()), ("Họp đứng hằng ngày · P-002", "system", 1));
    assert!(ch.waiting_on.is_empty() && !ch.closed);
    assert_eq!(errors(&root), Vec::<String>::new());

    // Cùng ngày: không gửi lần 2. Hôm sau: thêm 1 tin vào đúng kênh, không mở chủ đề mới
    assert_eq!(vo::standup::post_due(&root, at(d, "17:00")).unwrap().1, Vec::<String>::new());
    let (files, sent) = vo::standup::post_due(&root, at(d + chrono::Duration::days(1), "08:30")).unwrap();
    assert!(sent.contains(&"P-002".to_string()) && files.len() == 1, "{sent:?} {files:?}");
    let ts2 = threads(&root);
    assert_eq!(ts2.len(), ts.len());
    assert_eq!(ts2.iter().find(|t| t.id == "TH-hop-dung-P-002").unwrap().messages.len(), 2);
    assert_eq!(errors(&root), Vec::<String>::new());
    // Agent đang làm task không bị nạp kênh họp đứng vào hồ sơ (không dính task nào)
    let o = Office::load(&root);
    assert!(!room::linked(&o, ts2.iter().find(|t| t.id == "TH-hop-dung-P-002").unwrap(), "T-0002"));
}

#[test]
fn standup_off_when_room_off_or_time_empty() {
    let (_t, root) = setup("ok", false);
    let d = vo::runner::now().date();
    assert_eq!(vo::standup::due(&Office::load(&root), at(d, "12:00")), Vec::<String>::new(), "phòng tắt");
    let (_t2, root2) = setup("ok", true);
    w(&root2, "vo.toml", &(read(&root2, "vo.toml") + "standup_at = \"\"\n"));
    assert_eq!(vo::standup::due(&Office::load(&root2), at(d, "12:00")), Vec::<String>::new(), "standup_at rỗng");
}

// ---------- Sửa sau lần chạy thật 22/12 ----------

#[test]
fn message_to_ceo_keeps_thread_open_after_task_is_done() {
    let (_t, root) = setup("ok", true);
    let me = Poster::agent("marketing", "T-0002", RUN);
    let th = post(&root, &me, hoi("pm")).unwrap();
    let pm = Poster::agent("pm", "", "RUN-20261221-153100");
    post(&root, &pm, json!({"thread":th,"to":["T-0002","ceo"],"kind":"tra_loi","text":"Giọng văn là quyết định của CEO. Tạm viết theo brand.md."})).unwrap();
    let t = threads(&root).into_iter().find(|t| t.id == th).unwrap();
    assert_eq!((t.waiting_on.clone(), t.closed), (vec!["ceo".to_string()], false), "tin gửi @ceo chưa đọc = chờ CEO");
    // Task xong: chủ đề vẫn mở cho CEO, chỉ còn chờ CEO
    w(&root, &format!("{P2}/tasks/T-0002.md"), &task("T-0002", "P-002", "done", "ok"));
    let t = threads(&root).into_iter().find(|t| t.id == th).unwrap();
    assert_eq!((t.waiting_on.clone(), t.closed), (vec!["ceo".to_string()], false));
    assert!(room::blocking(&threads(&root), "T-0002").is_empty());
    let o = Office::load(&root);
    let cfg = o.config.clone().unwrap();
    assert!(vo::dispatcher::queue(&o, &cfg, now(), &[]).iter().all(|i| i.target != th), "không xếp lượt trả lời cho chủ đề chỉ chờ CEO");
    // CEO nhắn: chủ đề đóng
    let ceo = Poster::ceo(now() + chrono::Duration::seconds(5));
    let m = room::check_post(&o, &RoomCfg::default(), &ceo, &input(json!({"thread":th,"to":["all"],"kind":"thong_bao","text":"OK, giữ giọng này."})), now() + chrono::Duration::seconds(5)).unwrap();
    room::append(&root, &ceo.journal(now()), &m).unwrap();
    let t = threads(&root).into_iter().find(|t| t.id == th).unwrap();
    assert_eq!((t.waiting_on.clone(), t.closed), (Vec::<String>::new(), true));
    // Không gửi @ceo: task xong là đóng như trước
    let th2 = post(&root, &Poster::agent("marketing", "T-0004", RUN), json!({"title":"Hỏi","to":["pm"],"kind":"hoi","text":"?","seen":["inbox/REQ-0002.md"],"fallback":"x"})).unwrap();
    w(&root, &format!("{P2}/tasks/T-0004.md"), &task("T-0004", "P-002", "done", "ok"));
    assert!(threads(&root).into_iter().find(|t| t.id == th2).unwrap().closed);
    assert_eq!(errors(&root), Vec::<String>::new());
}

#[test]
fn agent_log_times_are_clamped_to_the_run() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let rel = "projects/P-1/tasks/T-0001.md";
    let old = "---\nid: T-0001\n---\n## Log\n- 2026-12-01 09:00 [pm] Tạo task\n- 2026-12-22 10:15 [ceo] Dòng cũ giờ lạ vẫn giữ\n";
    w(root, rel, old);
    let before = vo::guard::Snapshot::take(root);
    let added = "- 2026-12-22 10:13 [writer] Bắt đầu (RUN-20261222-101202)\n- 2026-12-22 09:00 [writer] Giờ quá sớm\n- 2026-12-22 10:12 [writer] Đúng giờ\n- 2026-12-22 10:15 [ceo] Dòng cũ giờ lạ vẫn giữ\nVăn bản - 2026-12-22 23:59 không phải Log\n";
    w(root, rel, &format!("{old}{added}"));
    let ch = [vo::guard::Changed { path: rel.into(), kind: vo::guard::Kind::Modified }];
    let started = NaiveDateTime::parse_from_str("2026-12-22 10:12:02", "%Y-%m-%d %H:%M:%S").unwrap();
    let end = NaiveDateTime::parse_from_str("2026-12-22 10:12:14", "%Y-%m-%d %H:%M:%S").unwrap();
    // Dòng "10:15 [ceo]" thứ 2 là dòng mới (file cũ chỉ có 1): cũng bị kéo về
    assert_eq!(vo::runner::fix_log_times(root, &before, &ch, started, end).unwrap(), 3);
    let got = read(root, rel);
    assert_eq!(
        got,
        format!("{old}- 2026-12-22 10:12 [writer] Bắt đầu (RUN-20261222-101202)\n- 2026-12-22 10:12 [writer] Giờ quá sớm\n- 2026-12-22 10:12 [writer] Đúng giờ\n- 2026-12-22 10:12 [ceo] Dòng cũ giờ lạ vẫn giữ\nVăn bản - 2026-12-22 23:59 không phải Log\n")
    );
    // Chạy lại: không còn gì để sửa
    assert_eq!(vo::runner::fix_log_times(root, &vo::guard::Snapshot::take(root), &ch, started, end).unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn standup_skips_a_project_planned_today() {
    let (_t, root) = setup("ok", true);
    let today = vo::runner::now().date();
    let p4 = "projects/P-004-moi";
    w(&root, "inbox/REQ-0004.md", "---\nid: REQ-0004\ntitle: Yêu cầu REQ-0004\nstatus: approved\npriority: medium\nneeds_plan_approval: false\ncreated: 2026-12-03\ndeadline: \"\"\nproject: P-004\n---\n## Kết quả mong muốn\nx\n");
    w(&root, &format!("{p4}/project.md"), &project("P-004", "REQ-0004").replace("2026-12-03 09:30", &format!("{today} 09:30")));
    w(&root, &format!("{p4}/tasks/T-0010.md"), &task("T-0010", "P-004", "todo", "ok"));
    let o = Office::load(&root);
    let due = vo::standup::due(&o, at(today, "10:00"));
    assert!(due.contains(&"P-002".to_string()) && !due.contains(&"P-004".to_string()), "{due:?}");
    assert!(vo::standup::due(&o, at(today + chrono::Duration::days(1), "10:00")).contains(&"P-004".to_string()), "hôm sau thì có");
}
