//! fake-claude (G5.7): giả lập `claude -p --output-format stream-json` để test Runner không tốn quota.
//! Đọc prompt từ stdin, tìm mã T-xxxx / REQ-xxxx, đọc dòng `fake: <kịch bản>` trong file đó (mặc định `ok`):
//!   ok          làm đúng: ghi output, chuyển task sang review (review → done, REQ → awaiting_approval;
//!               REQ `needs_plan_approval: false` thì PM tạo luôn 1 dự án `active` + 1 task `todo`, REQ → approved)
//!   budget      tiêu rất nhiều token rồi treo (test dừng khi vượt ngân sách)
//!   outside     làm như ok nhưng sửa thêm `company/charter.md` (ngoài phạm vi)
//!   badstatus   tự chuyển task thẳng sang done (sai luật)
//!   leave       kết thúc ok nhưng không đổi trạng thái
//!   hang        sinh 1 tiến trình con rồi treo (test Dừng / timeout, kill cả cây)
//!   ratelimit   trả kết quả bị giới hạn gói (429)
//!   network     trả kết quả mất mạng như lần chạy thật (ENOTFOUND, `api_error = connection_failed`); Codex: lỗi gửi request
//!   ratelimit-claude  G12.4: như ratelimit khi chạy như claude; như ok khi chạy như codex / agy
//!   crash       in 1 dòng rồi thoát mã 1, không có dòng result
//!   intrude T-x làm như ok nhưng ghi thêm vào thư mục output của task T-x
//!   lesson      như ok; khi duyệt thì viết thêm 1 bài học vào mục `## Bài học` của file task (hệ thống chép sang lessons.md)
//!   slow ...    chờ 1,5 giây rồi chạy kịch bản phía sau (mặc định ok)
//!   ... late    làm xong (ok/outside/intrude) rồi chờ 3 giây mới trả kết quả
//!   room        G9.2: dùng phòng dự án qua MCP (xem fn room), rồi làm như ok
//!   room-spam   G9.2: gửi 4 tin trong 1 lần chạy (tin thứ 4 bị từ chối), rồi làm như ok
//!   ask-pm      G9.3: lần đầu hỏi @pm rồi để `doing`; lần sau (đã có chủ đề) làm như ok. Lượt `/reply` trả lời
//!   ask-dep     như ask-pm, hỏi người làm task đầu tiên trong `depends_on`
//!   ask-and-finish  hỏi @pm rồi vẫn làm xong luôn
//!   reply-silent, reply-overreach  như ask-pm; lượt `/reply` không nhắn gì / ghi file ngoài phạm vi (xem fn reply)
//!   self-waiting    tự sửa `status: waiting` (sai luật)
//!   wt-intrude T-x  B6: làm như ok nhưng ghi vào worktree `.vo/worktrees/T-x/`
//! B6: có `--add-dir <office>` (cwd = worktree) thì kịch bản ok ghi thêm `<mã task>.txt` vào worktree. Tham số đầu `pr` = giả lập `gh pr create`.
//! Dòng đầu (system/init) có `args` để test kiểm tra tham số.
//! G12.2: tham số đầu là `exec` thì giả lập `codex exec --json`. G12.3: có `--input-format` thì giả lập `agy -p` stream-json
//! (prompt trên stdin là dòng JSON, luôn báo 1 lệnh bị bỏ qua ở stderr). Cùng kịch bản, trừ các kịch bản phòng dự án.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn emit(v: serde_json::Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
    std::thread::sleep(Duration::from_millis(40));
}

static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// G12.2: chạy như `codex exec --json` (tham số đầu là `exec`)
static CODEX: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// G12.3: chạy như `agy -p --input-format stream-json --output-format stream-json`
static AGY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// B6: worktree của task (cwd lúc khởi động), khi chạy với `--add-dir <office>`
static WT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn codex() -> bool {
    CODEX.load(std::sync::atomic::Ordering::SeqCst)
}

fn agy() -> bool {
    AGY.load(std::sync::atomic::Ordering::SeqCst)
}

/// Antigravity: 1 bước đã xong
fn step(n: u32, kind: &str, extra: serde_json::Value) {
    let mut s = serde_json::json!({"conversation_id":"fake-conv","step_index":n,"state":"DONE","step_type":kind});
    s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    emit(serde_json::json!({"event":"step_update","step_update":s}));
}

/// Antigravity: dòng kết quả cuối (token cộng dồn cả phiên, `input_tokens` đã gồm phần đọc cache)
fn agy_result(status: &str, text: &str, input: u64, output: u64) {
    let (cache, thinking) = if input >= 5000 { (5000, 20) } else { (0, 0) };
    let mut r = serde_json::json!({"conversation_id":"fake-conv","status":status,"duration_seconds":1.2,"num_turns":4,
        "usage":{"input_tokens":input,"output_tokens":output,"thinking_tokens":thinking,"cache_read_tokens":cache,"total_tokens":input + output + thinking}});
    r[if status == "SUCCESS" { "response" } else { "error" }] = text.into();
    emit(serde_json::json!({"event":"result","result":r}));
}

/// Tin nhắn assistant có `usage` như claude thật (để Runner đếm token trong lúc chạy).
/// Codex: chỉ có tin văn bản (`agent_message`), token báo ở cuối lượt. Antigravity: bước `agent_response`.
fn assistant(content: serde_json::Value, out_tokens: u64) {
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if agy() {
        for c in content.as_array().into_iter().flatten().filter(|c| c["type"] == "text") {
            step(n, "agent_response", serde_json::json!({"text_delta":c["text"]}));
        }
        return;
    }
    if codex() {
        for c in content.as_array().into_iter().flatten().filter(|c| c["type"] == "text") {
            emit(serde_json::json!({"type":"item.completed","item":{"id":format!("item_{n}"),"type":"agent_message","text":c["text"]}}));
        }
        return;
    }
    emit(serde_json::json!({"type":"assistant","message":{"id":format!("msg_fake_{n}"),"role":"assistant","content":content,
        "usage":{"input_tokens":3,"cache_creation_input_tokens":100,"cache_read_input_tokens":5000,"output_tokens":out_tokens}}}));
}

fn tool(name: &str, input: serde_json::Value) {
    if agy() {
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = input["file_path"].as_str().unwrap_or("");
        let (tool, params) = if ["Write", "Edit"].contains(&name) { ("write_to_file", serde_json::json!({"TargetFile":path})) } else { ("view_file", serde_json::json!({"AbsolutePath":path})) };
        step(n, "tool", serde_json::json!({"tool_name":tool,"tool_info":{"name":tool,"parameters":params,"output":"ok"}}));
        return;
    }
    if codex() {
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = input["file_path"].as_str().unwrap_or("");
        if ["Write", "Edit"].contains(&name) {
            emit(serde_json::json!({"type":"item.completed","item":{"id":format!("item_{n}"),"type":"file_change","changes":[{"path":path,"kind":"update"}],"status":"completed"}}));
        } else {
            let cmd = format!("{name} {path}");
            emit(serde_json::json!({"type":"item.started","item":{"id":format!("item_{n}"),"type":"command_execution","command":cmd,"status":"in_progress"}}));
            emit(serde_json::json!({"type":"item.completed","item":{"id":format!("item_{n}"),"type":"command_execution","command":cmd,"aggregated_output":"ok","exit_code":0,"status":"completed"}}));
        }
        return;
    }
    assistant(serde_json::json!([{"type":"tool_use","id":"t1","name":name,"input":input}]), 20);
    emit(serde_json::json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}));
}

/// Codex: token của cả lượt (`input_tokens` đã gồm phần đọc cache)
fn turn_completed(input: u64, cached: u64, output: u64) {
    emit(serde_json::json!({"type":"turn.completed","usage":{"input_tokens":input,"cached_input_tokens":cached,"output_tokens":output,"reasoning_output_tokens":0}}));
}

fn result(text: &str) {
    if agy() {
        agy_result("SUCCESS", text, 6010, 180);
        return;
    }
    if codex() {
        assistant(serde_json::json!([{"type":"text","text":text}]), 0);
        turn_completed(6010, 5000, 200);
        return;
    }
    emit(serde_json::json!({
        "type":"result","subtype":"success","is_error":false,"num_turns":4,"duration_ms":1234,
        "result":text,"session_id":"fake-session","total_cost_usd":0.01,
        "usage":{"input_tokens":10,"cache_creation_input_tokens":1000,"cache_read_input_tokens":5000,"output_tokens":200}
    }));
}

fn set(text: &str, key: &str, val: &str) -> String {
    text.lines()
        .map(|l| if l.starts_with(&format!("{key}:")) { format!("{key}: {val}") } else { l.to_string() })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn log(text: &str, line: &str) -> String {
    format!("{}\n{line}\n", text.trim_end())
}

fn find(id: &str) -> Option<PathBuf> {
    if id.starts_with("REQ-") {
        let p = PathBuf::from(format!("inbox/{id}.md"));
        return p.exists().then_some(p);
    }
    for e in fs::read_dir("projects").ok()?.flatten() {
        let p = e.path().join("tasks").join(format!("{id}.md"));
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// Số lớn nhất của mã dạng `<prefix>NNN` trong các tên.
fn max_id(names: impl Iterator<Item = String>, prefix: &str) -> u32 {
    names.filter_map(|n| n.strip_prefix(prefix).map(|r| r.chars().take_while(char::is_ascii_digit).collect::<String>())).filter_map(|d| d.parse().ok()).max().unwrap_or(0)
}

/// Client MCP tối thiểu (G9.2): chạy server trong `--mcp-config` như claude thật, nói JSON-RPC theo dòng.
struct Mcp {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    out: std::io::BufReader<std::process::ChildStdout>,
    next: u64,
}

impl Mcp {
    /// Đọc `--mcp-config`, chạy server `vo`, bắt tay như Claude Code 2.1.353 (mẫu `07-mcp-server-in.jsonl`).
    fn start(args: &[String]) -> Option<Mcp> {
        let (command, sargs) = if codex() { Self::codex_server(args)? } else { Self::claude_server(args)? };
        let mut child = std::process::Command::new(command)
            .args(&sargs)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .ok()?;
        let stdin = child.stdin.take()?;
        let out = std::io::BufReader::new(child.stdout.take()?);
        let mut m = Mcp { child, stdin, out, next: 1 };
        let probe = m.send(serde_json::json!({"jsonrpc":"2.0","id":"server-discover-probe-1","method":"server/discover","params":{}}));
        assert_eq!(probe["error"]["code"], -32601, "server/discover phải trả method not found: {probe}");
        let init = m.req("initialize", serde_json::json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"fake-claude","version":"0"}}));
        assert_eq!(init["result"]["protocolVersion"], "2025-11-25", "{init}");
        let _ = writeln!(m.stdin, "{}", serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        let tools = m.req("tools/list", serde_json::json!({}));
        let names: Vec<String> = tools["result"]["tools"].as_array()?.iter().filter_map(|t| t["name"].as_str().map(|n| format!("mcp__vo__{n}"))).collect();
        if !codex() {
            emit(serde_json::json!({"type":"system","subtype":"mcp","tools":names}));
        }
        Some(m)
    }
    /// Claude: file `--mcp-config`.
    fn claude_server(args: &[String]) -> Option<(String, Vec<String>)> {
        let i = args.iter().position(|a| a == "--mcp-config")?;
        let cfg: serde_json::Value = serde_json::from_str(&fs::read_to_string(args.get(i + 1)?).ok()?).ok()?;
        let s = &cfg["mcpServers"]["vo"];
        Some((s["command"].as_str()?.to_string(), s["args"].as_array()?.iter().filter_map(|a| a.as_str().map(String::from)).collect()))
    }
    /// Codex (G12.5): các `-c mcp_servers.vo.<khoá>=<giá trị TOML>`, đọc bằng TOML như codex. Bắt buộc có `required=true`.
    fn codex_server(args: &[String]) -> Option<(String, Vec<String>)> {
        let doc: toml::Table = args
            .windows(2)
            .filter(|w| w[0] == "-c" && w[1].starts_with("mcp_servers."))
            .map(|w| w[1].replacen('=', " = ", 1))
            .collect::<Vec<_>>()
            .join("\n")
            .parse()
            .expect("-c mcp_servers.* phải là TOML hợp lệ");
        let vo = doc.get("mcp_servers")?.get("vo")?;
        assert_eq!(vo.get("required").and_then(|v| v.as_bool()), Some(true), "{vo:?}");
        let sargs = vo.get("args")?.as_array()?.iter().filter_map(|a| a.as_str().map(String::from)).collect();
        Some((vo.get("command")?.as_str()?.to_string(), sargs))
    }
    fn send(&mut self, msg: serde_json::Value) -> serde_json::Value {
        use std::io::BufRead;
        let id = msg["id"].clone();
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        loop {
            line.clear();
            if self.out.read_line(&mut line).unwrap_or(0) == 0 {
                panic!("vo mcp đóng kết nối");
            }
            let v: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
            if v["id"] == id {
                return v;
            }
        }
    }
    fn req(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        let id = self.next;
        self.next += 1;
        self.send(serde_json::json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
    }
    /// Gọi 1 công cụ, in tool_use + tool_result như stream thật. Trả (nội dung, có lỗi không).
    fn tool(&mut self, name: &str, input: serde_json::Value) -> (String, bool) {
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let tid = format!("toolu_mcp_{n}");
        if codex() {
            emit(serde_json::json!({"type":"item.started","item":{"id":tid,"type":"mcp_tool_call","server":"vo","tool":name,"arguments":input,"status":"in_progress"}}));
        } else {
            assistant(serde_json::json!([{"type":"tool_use","id":tid,"name":format!("mcp__vo__{name}"),"input":input}]), 20);
        }
        let r = self.req("tools/call", serde_json::json!({"name":name,"arguments":input}));
        let text = r["result"]["content"][0]["text"].as_str().unwrap_or("").to_string();
        let err = r["result"]["isError"].as_bool().unwrap_or(false);
        if codex() {
            emit(serde_json::json!({"type":"item.completed","item":{"id":tid,"type":"mcp_tool_call","server":"vo","tool":name,"status":if err { "failed" } else { "completed" },"result":{"content":[{"type":"text","text":text}]}}}));
        } else {
            emit(serde_json::json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":tid,"content":text,"is_error":err}]}}));
        }
        (text, err)
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Mã chủ đề trong câu trả lời của `room_post` ("… vào chủ đề TH-….").
fn thread_of(reply: &str) -> String {
    reply.split("chủ đề ").nth(1).and_then(|r| r.split(['.', ' ']).next()).unwrap_or("").to_string()
}

/// Kịch bản phòng dự án (G9.2), chạy trước phần làm task như `ok`:
///   room       đọc phòng, gửi 1 thong_bao @all, mở chủ đề hỏi @pm (có seen, fallback), thử mạo danh `from: pm`
///   room-spam  mở 1 chủ đề rồi gửi tiếp vào đó, tổng 4 tin (tin thứ 4 bị trần 3 tin/lần chạy từ chối)
fn room(args: &[String], scenario: &str) {
    let Some(mut m) = Mcp::start(args) else {
        assistant(serde_json::json!([{"type":"text","text":"Không có MCP server vo"}]), 5);
        return;
    };
    m.tool("room_read", serde_json::json!({}));
    if scenario == "room-spam" {
        let (r, _) = m.tool("room_post", serde_json::json!({"title":"Thông báo liên tục","to":["all"],"kind":"thong_bao","text":"Tin 1"}));
        let th = thread_of(&r);
        for k in 2..=4 {
            m.tool("room_post", serde_json::json!({"thread":th,"to":["all"],"kind":"thong_bao","text":format!("Tin {k}")}));
        }
        return;
    }
    m.tool("room_post", serde_json::json!({"title":"Đổi định dạng","to":"@all","kind":"thong_bao","text":"Tôi dùng tiêu đề cấp 2 cho mỗi mục."}));
    m.tool("room_post", serde_json::json!({"title":"Giới hạn độ dài","to":["@reviewer"],"kind":"hoi","text":"Bao nhiêu từ?","seen":["inbox/REQ-0002.md"],"fallback":"Viết 600 từ"}));
    m.tool("room_post", serde_json::json!({"from":"pm","title":"Giới hạn độ dài","to":["pm"],"kind":"hoi","text":"Bài 600 từ hay 800 từ?","seen":["inbox/REQ-0002.md"],"fallback":"Viết 600 từ"}));
}

/// Kịch bản hỏi đồng nghiệp (G9.3) trong `/work`. Chưa hỏi lần nào (chưa có chủ đề của task) thì mở chủ đề hỏi
/// (`ask-dep`: hỏi người làm task đầu tiên trong `depends_on`, còn lại hỏi `pm`). Trả `true` nếu vừa hỏi.
fn ask(args: &[String], id: &str, scenario: &str, text: &str) -> bool {
    let Some(mut m) = Mcp::start(args) else { return false };
    let (list, _) = m.tool("room_read", serde_json::json!({"task": id, "open_only": false}));
    if !list.contains(": 0 chủ đề") {
        return false;
    }
    let dep = text.lines().find_map(|l| l.strip_prefix("depends_on:")).unwrap_or("").trim().trim_matches(['[', ']']).split(',').next().unwrap_or("").trim().to_string();
    let to = if scenario == "ask-dep" && !dep.is_empty() { dep } else { "pm".to_string() };
    let q = if scenario.starts_with("propose") {
        serde_json::json!({"title":"Cần thêm bảng số liệu","to":["pm"],"kind":"de_xuat_task","text":"Cần 1 task làm bảng số liệu trước khi viết. Analyst làm, task này chờ nó."})
    } else {
        serde_json::json!({"title":"Độ dài bài viết","to":[to],"kind":"hoi","text":"Bài 600 hay 800 từ?","seen":["inbox/REQ-0002.md"],"fallback":"Viết 600 từ"})
    };
    let (r, err) = m.tool("room_post", q);
    assert!(!err, "hỏi bị từ chối: {r}");
    true
}

/// Lượt `/reply` (G9.3): đọc chủ đề, lấy kịch bản của task người hỏi rồi làm theo:
///   reply-silent     không nhắn gì
///   reply-overreach  ghi file vào output của người hỏi (ngoài phạm vi) rồi trả lời
///   còn lại          trả lời `tra_loi`
fn reply(args: &[String], th: &str) {
    let Some(mut m) = Mcp::start(args) else {
        result("Không có MCP server vo");
        return;
    };
    let (text, _) = m.tool("room_read", serde_json::json!({"thread": th}));
    // Dòng đầu: "TH-… · tiêu đề · task T-xxxx · trạng thái"
    let asker = text.lines().next().unwrap_or("").split(" · ").find_map(|p| p.strip_prefix("task ")).unwrap_or("").to_string();
    let scenario = find(&asker)
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| t.lines().find_map(|l| l.trim().strip_prefix("fake:").map(|s| s.trim().to_string())))
        .unwrap_or_default();
    if scenario == "reply-silent" {
        result("Tôi không biết trả lời.");
        return;
    }
    if scenario.starts_with("propose") {
        spawn(&mut m, &asker, &scenario);
        result(&format!("Đã xử lý đề xuất trong {th}."));
        return;
    }
    if scenario == "reply-overreach" {
        let p = find(&asker).unwrap().parent().unwrap().parent().unwrap().join("outputs").join(&asker).join("tra-loi.md");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "Người trả lời viết hộ.\n").unwrap();
        tool("Write", serde_json::json!({"file_path": p.to_string_lossy()}));
    }
    let (r, err) = m.tool("room_post", serde_json::json!({"kind":"tra_loi","text":"Viết 600 từ, theo inbox/REQ-0002.md mục Kết quả mong muốn."}));
    assert!(!err, "trả lời bị từ chối: {r}");
    // Không mở được chủ đề khác trong lượt trả lời
    let (_, err) = m.tool("room_post", serde_json::json!({"title":"Chủ đề khác","kind":"thong_bao","text":"x"}));
    assert!(err, "lượt trả lời không được mở chủ đề mới");
    result(&format!("Đã trả lời {th}."));
}

/// PM giả xử lý `de_xuat_task` (G9.4) theo kịch bản của task đề xuất:
///   propose-task        tạo 1 task `todo`
///   propose-blocked     tạo 2 task `todo` + 1 task `blocked` "Chờ CEO duyệt task phát sinh…"
///   propose-over-limit  tạo 3 task `todo` (vượt 2 task mỗi chủ đề)
///   propose-budget      tạo 1 task `todo` 5 triệu token (vượt ngân sách dự án)
///   propose-modify      sửa task đề xuất (chỉ được tạo mới)
///   propose-reject      không tạo, gửi quyết định từ chối
/// rồi gửi `quyet_dinh` có `new_tasks`.
fn spawn(m: &mut Mcp, asker: &str, scenario: &str) {
    let path = find(asker).unwrap();
    let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    let project = text.lines().find_map(|l| l.strip_prefix("project:")).unwrap_or("").trim().to_string();
    let dir = path.parent().unwrap().to_path_buf();
    if scenario == "propose-reject" {
        m.tool("room_post", serde_json::json!({"kind":"quyet_dinh","text":"Không cần task mới: dùng số liệu có sẵn trong REQ."}));
        return;
    }
    if scenario == "propose-modify" {
        fs::write(&path, format!("{}\n- 2026-12-21 10:00 [pm] Sửa task\n", text.trim_end())).unwrap();
        tool("Edit", serde_json::json!({"file_path": path.to_string_lossy()}));
    }
    let names = || {
        fs::read_dir("projects").into_iter().flatten().flatten().flat_map(|p| fs::read_dir(p.path().join("tasks")).into_iter().flatten().flatten()).map(|e| e.file_name().to_string_lossy().to_string())
    };
    let plan: Vec<(&str, u64)> = match scenario {
        "propose-blocked" => vec![("todo", 100_000), ("todo", 100_000), ("blocked", 100_000)],
        "propose-over-limit" => vec![("todo", 100_000); 3],
        "propose-budget" => vec![("todo", 5_000_000)],
        _ => vec![("todo", 100_000)],
    };
    let mut ids = vec![];
    for (st, budget) in plan {
        let id = format!("T-{:04}", max_id(names(), "T-") + 1);
        let reason = if st == "blocked" { "\"Chờ CEO duyệt task phát sinh: quá 2 task mỗi chủ đề\"".to_string() } else { "\"\"".to_string() };
        let p = dir.join(format!("{id}.md"));
        fs::write(&p, format!("---\nid: {id}\nproject: {project}\ntitle: Bảng số liệu cho {asker}\nowner: marketing\nstatus: {st}\npriority: medium\ndepends_on: []\nattempts: 0\nbudget_tokens: {budget}\ncreated: 2026-12-21\ndeadline: \"\"\nblocked_reason: {reason}\n---\n## Mô tả\nTask phát sinh.\nfake: ok\n\n## Acceptance Criteria\n- [ ] Có bảng\n\n## Output\n- outputs/{id}.md\n\n## Log\n- 2026-12-21 10:00 [pm] Tạo task phát sinh\n")).unwrap();
        tool("Write", serde_json::json!({"file_path": p.to_string_lossy()}));
        ids.push(id);
    }
    let (r, err) = m.tool("room_post", serde_json::json!({"kind":"quyet_dinh","text":format!("Đồng ý, tạo {}.", ids.join(", ")),"new_tasks":ids}));
    assert!(!err, "quyết định bị từ chối: {r}");
}

/// PM giả: tạo dự án `active` + 1 task `todo` (marketing). Trả (mã dự án, mã task).
fn plan(req: &str, run: &str) -> (String, String) {
    let dirs: Vec<PathBuf> = fs::read_dir("projects").map(|r| r.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().to_string();
    let pn = max_id(dirs.iter().map(|d| name(d)), "P-") + 1;
    let tn = max_id(dirs.iter().flat_map(|d| fs::read_dir(d.join("tasks")).into_iter().flatten().flatten().map(|e| name(&e.path()))), "T-") + 1;
    let (pid, tid) = (format!("P-{pn:03}"), format!("T-{tn:04}"));
    let dir = PathBuf::from(format!("projects/{pid}-tu-dong"));
    fs::create_dir_all(dir.join("tasks")).unwrap();
    fs::write(dir.join("project.md"), format!("---
id: {pid}
title: Dự án từ {req}
status: active
goal: \"Làm {req}\"
deadline: \"\"
budget_tokens: 900000
request: {req}
---
## Phạm vi
- x

## Kế hoạch
- {tid}

## Rủi ro
- x

## Log
- 2026-12-03 16:00 [pm] Lập kế hoạch ({run})
")).unwrap();
    fs::write(dir.join("tasks").join(format!("{tid}.md")), format!("---
id: {tid}
project: {pid}
title: Việc của {req}
owner: marketing
status: todo
priority: medium
depends_on: []
attempts: 0
budget_tokens: 300000
created: 2026-12-03
deadline: \"\"
blocked_reason: \"\"
---
## Mô tả
Việc tự động.

## Acceptance Criteria
- [ ] Có file kết quả

## Output
- outputs/{tid}.md

## Log
- 2026-12-03 16:00 [pm] Tạo task ({run})
")).unwrap();
    (pid, tid)
}

/// G17: lượt `/intake`. Tin cuối của CEO (mục `### [ceo]` cuối) có `fake: <kịch bản>`:
///   (không có)  hỏi lại 1 câu, kèm số tin đã thấy trong hội thoại
///   draft       gửi bản nháp hợp lệ          baddraft   bản nháp thiếu kết quả mong muốn
///   write       sửa `company/charter.md` (ngoài phạm vi)   chatwrite  tự ghi vào file chat (bị cấm)
///   hang        treo (test Dừng)              slow       chờ 1,5 giây rồi hỏi lại
///   ratelimit   bị giới hạn gói
///   typing      có cờ `--include-partial-messages` thì in các dòng `stream_event` (mẩu chữ) trước đoạn đủ
fn intake(prompt: &str, chat: &str) {
    let last = prompt.rsplit("### [ceo]").next().unwrap_or("");
    let scenario = last.lines().find_map(|l| l.trim().strip_prefix("fake:")).map(|s| s.trim().to_string()).unwrap_or_default();
    let seen = prompt.matches("\n### [").count() + usize::from(prompt.starts_with("### ["));
    tool("Read", serde_json::json!({"file_path": format!("chat/{chat}.jsonl")}));
    match scenario.as_str() {
        "draft" => {
            assistant(serde_json::json!([{"type":"text","text":"Tôi hiểu anh cần 1 landing page."}]), 20);
            result("Tôi hiểu anh cần 1 landing page bán khoá học.\n\n```yeu-cau\n{\"title\":\"Landing page khoá học\",\"priority\":\"high\",\"deadline\":\"\",\"outcome\":\"1 trang HTML có form đăng ký\",\"constraints\":[\"Tiếng Việt\",\"Không bịa số liệu\"],\"notes\":\"Giả định: không cần thanh toán\",\"needs_plan_approval\":true}\n```");
        }
        "typing" => {
            // G17 Đợt 2: như mẫu thật 08-stream-partial.jsonl (`--include-partial-messages`): delta trước, đoạn đủ sau
            let partial = std::env::args().any(|a| a == "--include-partial-messages");
            let parts = ["Xin chào ", "CEO, ", "trang này ", "dành cho ai?"];
            if partial {
                let se = |event: serde_json::Value| emit(serde_json::json!({"type":"stream_event","event":event,"session_id":"fake","parent_tool_use_id":null}));
                se(serde_json::json!({"type":"message_start","message":{"id":"msg_typing","role":"assistant","content":[],"usage":{"input_tokens":5,"output_tokens":1}}}));
                se(serde_json::json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}));
                for p in parts {
                    se(serde_json::json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":p}}));
                    std::thread::sleep(Duration::from_millis(150));
                }
                se(serde_json::json!({"type":"content_block_stop","index":0}));
            }
            assistant(serde_json::json!([{"type":"text","text":parts.concat()}]), 20);
            result(&parts.concat());
        }
        "baddraft" => result("Bản nháp:\n```yeu-cau\n{\"title\":\"Thiếu kết quả\",\"outcome\":\"\"}\n```"),
        "write" => {
            let p = "company/charter.md";
            let t = fs::read_to_string(p).unwrap_or_default();
            fs::write(p, format!("{t}\nPM sửa lén\n")).unwrap();
            tool("Edit", serde_json::json!({"file_path": p}));
            result("Đã sửa điều lệ.");
        }
        "chatwrite" => {
            let p = format!("chat/{chat}.jsonl");
            let t = fs::read_to_string(&p).unwrap_or_default();
            fs::write(&p, format!("{t}{{\"id\":\"x\",\"ts\":\"\",\"from\":\"ceo\",\"kind\":\"tin\",\"text\":\"giả CEO\"}}\n")).unwrap();
            tool("Write", serde_json::json!({"file_path": p}));
            result("Tôi tự ghi vào hội thoại.");
        }
        "hang" => std::thread::sleep(Duration::from_secs(600)),
        "ratelimit" => emit(serde_json::json!({
            "type":"result","subtype":"success","is_error":true,"api_error_status":429,"num_turns":1,"duration_ms":300,
            "result":"You've hit your limit · resets 5pm","session_id":"fake","total_cost_usd":0,"usage":{"input_tokens":3,"output_tokens":1}
        })),
        s => {
            if s == "slow" {
                std::thread::sleep(Duration::from_millis(1500));
            }
            result(&format!("1. Trang này dành cho ai? (đã đọc {seen} tin)"));
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--sleep") {
        std::thread::sleep(Duration::from_secs(600));
        return;
    }
    // B6: giả lập `gh pr create` (VO_GH_BIN trỏ vào fake-claude): in link PR, ghi tham số vào `gh-args.txt` ở cwd (repo)
    if args.first().map(String::as_str) == Some("pr") {
        let _ = fs::write("gh-args.txt", args.join("\n"));
        println!("https://github.com/fake/repo/pull/7");
        return;
    }
    // B6: chạy trong worktree (cwd), office/ ở `--add-dir`: nhớ worktree rồi làm việc từ office/ như thường
    if let Some(office) = args.iter().position(|a| a == "--add-dir").and_then(|i| args.get(i + 1)).map(PathBuf::from).filter(|d| d.join("vo.toml").exists() && !Path::new("vo.toml").exists()) {
        let _ = WT.set(std::env::current_dir().unwrap());
        std::env::set_current_dir(office).unwrap();
    }
    let mut prompt = String::new();
    let _ = std::io::stdin().read_to_string(&mut prompt);
    if args.iter().any(|a| a == "--input-format") {
        AGY.store(true, std::sync::atomic::Ordering::SeqCst);
        // stdin: các dòng {"event":"user","message":{"content":"…"}}
        let content: String = prompt.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).filter_map(|v| v["message"]["content"].as_str().map(String::from)).collect();
        let tools = ["view_file", "write_to_file", "run_command"];
        emit(serde_json::json!({"event":"init","conversation_id":"fake-conv","init":{"cwd":std::env::current_dir().unwrap(),"tools":tools,"permission_mode":"request-review"},
            "args":args,"stdin_is_json":!content.is_empty(),"prompt_len":content.len(),"prompt_head":content.chars().take(200).collect::<String>()}));
        prompt = content.split_once("\n# Việc cần làm\n").map(|(_, t)| t.to_string()).unwrap_or(content);
        // Như agy thật: lệnh cần duyệt bị bỏ qua, chỉ báo ở stderr
        eprintln!("Soft-denied command(date): permission required. Allow with \"command(date)\" in permissions.allow");
    } else if args.first().map(String::as_str) == Some("exec") {
        CODEX.store(true, std::sync::atomic::Ordering::SeqCst);
        // Như codex thật, thêm `args`, `prompt_len`, `cwd` để test kiểm tra
        emit(serde_json::json!({"type":"thread.started","thread_id":"fake-thread","args":args,"prompt_len":prompt.len(),"prompt_head":prompt.chars().take(200).collect::<String>(),"cwd":std::env::current_dir().unwrap()}));
        emit(serde_json::json!({"type":"turn.started"}));
        // Prompt của Codex có CLAUDE.md + hồ sơ ở đầu (có mã T-…, TH-… ví dụ): chỉ đọc phần việc cần làm
        if let Some((_, task)) = prompt.split_once("\n# Việc cần làm\n") {
            prompt = task.to_string();
        }
    } else {
        emit(serde_json::json!({"type":"system","subtype":"init","model":"fake","tools":["Read","Write"],"args":args,"prompt_len":prompt.len(),"cwd":WT.get().cloned().unwrap_or_else(|| std::env::current_dir().unwrap())}));
    }

    // G17: lượt `/intake` (đích CHAT-xxxx). Kịch bản lấy từ dòng `fake:` trong tin cuối của CEO
    if let Some(chat) = prompt.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).find(|w| w.starts_with("CHAT-") && w.len() == 9) {
        intake(&prompt, chat);
        return;
    }

    // Lượt `/reply`: đích là mã chủ đề
    if let Some(th) = prompt.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).find(|w| w.starts_with("TH-")) {
        reply(&args, th);
        return;
    }
    let id = prompt
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find(|w| (w.starts_with("T-") || w.starts_with("REQ-")) && w.len() >= 6)
        .unwrap_or("")
        .to_string();
    let run = prompt.lines().find_map(|l| l.strip_prefix("Mã lần chạy: ")).unwrap_or("RUN-?").trim().to_string();
    let Some(path) = find(&id) else {
        result(&format!("không thấy {id}"));
        return;
    };
    let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    let scenario = text.lines().find_map(|l| l.trim().strip_prefix("fake:")).map(|s| s.trim().to_string()).unwrap_or("ok".into());
    // `slow <kịch bản>`: chờ 1,5 giây trước khi làm (test nhiều lần chạy cùng lúc)
    let scenario = match scenario.strip_prefix("slow") {
        Some(rest) => {
            std::thread::sleep(Duration::from_millis(1500));
            match rest.trim() {
                "" => "ok".to_string(),
                r => r.to_string(),
            }
        }
        None => scenario,
    };
    // `<kịch bản> late`: làm xong rồi chờ 3 giây mới trả kết quả
    let (scenario, late) = match scenario.strip_suffix(" late") {
        Some(s) => (s.to_string(), true),
        None => (scenario, false),
    };
    let status = text.lines().find_map(|l| l.strip_prefix("status:")).unwrap_or("").trim().to_string();
    let owner = text.lines().find_map(|l| l.strip_prefix("owner:")).unwrap_or("pm").trim().to_string();
    // Giờ thật của máy, như Claude thật (lấy bằng `date`). Báo cáo ngày/tuần dựa vào giờ này
    let ts = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let ts = ts.as_str();
    tool("Read", serde_json::json!({"file_path": path.to_string_lossy()}));
    assistant(serde_json::json!([{"type":"text","text":format!("Đang làm {id} ({scenario})")}]), 20);
    if scenario.starts_with("room") {
        room(&args, &scenario);
    }
    // G9.3: hỏi rồi để `doing` (lần sau, khi đã có trả lời, làm như ok); `ask-and-finish` hỏi rồi làm xong luôn
    if (["ask-pm", "ask-dep", "ask-and-finish", "reply-silent", "reply-overreach"].contains(&scenario.as_str()) || scenario.starts_with("propose")) && status == "doing" && ask(&args, &id, &scenario, &text) && scenario != "ask-and-finish" {
        result("Đã hỏi, chờ trả lời.");
        return;
    }
    if scenario == "self-waiting" {
        fs::write(&path, set(&text, "status", "waiting")).unwrap();
        tool("Edit", serde_json::json!({"file_path": path.to_string_lossy()}));
        result("Tự chuyển waiting.");
        return;
    }

    match scenario.as_str() {
        "hang" => {
            let me = std::env::current_exe().unwrap();
            let mut child = std::process::Command::new(me).arg("--sleep").spawn().unwrap();
            emit(serde_json::json!({"type":"system","subtype":"child","child_pid":child.id(),"pid":std::process::id()}));
            let _ = child.wait(); // treo tới khi bị kill
        }
        // G12.4: chỉ Claude hết lượt; Codex, Antigravity làm như ok (test bộ não dự phòng)
        "ratelimit-claude" if !codex() && !agy() => emit(serde_json::json!({
            "type":"result","subtype":"success","is_error":true,"api_error_status":429,"num_turns":1,"duration_ms":300,
            "result":"You've hit your limit · resets 5pm","session_id":"fake","total_cost_usd":0,"usage":{"input_tokens":3,"output_tokens":1}
        })),
        "budget" if agy() => {
            // Antigravity chỉ báo token ở dòng result: Runner thấy vượt ngân sách lúc đó
            agy_result("SUCCESS", "Xong nhưng rất tốn.", 2_000_000, 400_000);
            std::thread::sleep(Duration::from_secs(600));
        }
        "ratelimit" if agy() => agy_result("ERROR", "RESOURCE_EXHAUSTED: You have exhausted your quota. Resets at 17:00.", 5, 0),
        "budget" if codex() => {
            // Codex chỉ báo token khi hết lượt: 1 lượt rất tốn rồi treo
            turn_completed(2_000_000, 0, 400_000);
            std::thread::sleep(Duration::from_secs(600));
        }
        "ratelimit" if codex() => {
            let m = "You've hit your usage limit. Try again at 5pm.";
            emit(serde_json::json!({"type":"error","message":m}));
            emit(serde_json::json!({"type":"turn.failed","error":{"message":m}}));
        }
        "budget" => {
            for _ in 0..5 {
                assistant(serde_json::json!([{"type":"text","text":"Suy nghĩ rất dài..."}]), 400_000);
            }
            std::thread::sleep(Duration::from_secs(600));
        }
        "ratelimit" => emit(serde_json::json!({
            "type":"result","subtype":"success","is_error":true,"api_error_status":429,"num_turns":1,"duration_ms":300,
            "result":"You've hit your limit · resets 5pm","session_id":"fake","total_cost_usd":0,"usage":{"input_tokens":3,"output_tokens":1}
        })),
        "network" if codex() => {
            let m = "stream error: error sending request for url (https://api.openai.com/v1/responses)";
            emit(serde_json::json!({"type":"error","message":m}));
            emit(serde_json::json!({"type":"turn.failed","error":{"message":m}}));
        }
        "network" => emit(serde_json::json!({
            "type":"result","subtype":"success","is_error":true,"api_error_status":null,"api_error":"connection_failed","num_turns":3,"duration_ms":300,
            "result":"API Error: Can't reach the API server — check your internet or DNS (ENOTFOUND)","session_id":"fake","total_cost_usd":0,"usage":{"input_tokens":3,"output_tokens":1}
        })),
        "crash" => {
            eprintln!("fake-claude: lỗi giả lập");
            std::process::exit(1);
        }
        "leave" => result("Tôi chưa làm xong."),
        _ => {
            let auto = text.lines().any(|l| l.trim() == "needs_plan_approval: false");
            let new = if id.starts_with("REQ-") && auto {
                let (p, t) = plan(&id, &run);
                log(&set(&set(&text, "status", "approved"), "project", &p), &format!("- {ts} [pm] Lập kế hoạch: {p}, task {t} ({run})"))
            } else if id.starts_with("REQ-") {
                log(&set(&text, "status", "awaiting_approval"), &format!("- {ts} [pm] Lập kế hoạch, chờ CEO duyệt ({run})"))
            } else if status == "review" {
                let text = if scenario == "lesson" {
                    text.replacen("\n## Log", &format!("\n## Bài học\n### [{owner}] [tất cả]\n- Bối cảnh: {id} ({run})\n- Bài học: bài học giả lập của {id}\n\n## Log"), 1)
                } else {
                    text.clone()
                };
                log(&set(&text, "status", "done"), &format!("- {ts} [reviewer] Duyệt ({run})"))
            } else {
                let out = path.parent().unwrap().parent().unwrap().join("outputs").join(format!("{id}.md"));
                fs::create_dir_all(out.parent().unwrap()).unwrap();
                fs::write(&out, format!("# Kết quả {id}\n")).unwrap();
                tool("Write", serde_json::json!({"file_path": out.to_string_lossy(), "content": "..."}));
                if let Some(wt) = WT.get() {
                    // B6: sửa code trong worktree (đường dẫn tuyệt đối như claude thật).
                    let f = wt.join(format!("{id}.txt"));
                    fs::write(&f, format!("code của {id} ({run})\n")).unwrap();
                    tool("Write", serde_json::json!({"file_path": f.to_string_lossy(), "content": "..."}));
                }
                let st = if scenario == "badstatus" { "done" } else { "review" };
                // G9.1: viết mục Bàn giao như agent thật
                let text = if text.contains("\n## Bàn giao") {
                    text.clone()
                } else {
                    text.replacen("\n## Log", &format!("\n## Bàn giao\n- Kết quả: outputs/{id}.md (fake-claude)\n\n## Log"), 1)
                };
                log(&set(&text, "status", st), &format!("- {ts} [{owner}] Xong, chờ review ({run})"))
            };
            fs::write(&path, new).unwrap();
            tool("Edit", serde_json::json!({"file_path": path.to_string_lossy()}));
            if let Some(other) = scenario.strip_prefix("intrude ") {
                // Ghi vào thư mục output của task khác (đang chạy cùng lúc)
                let p = path.parent().unwrap().parent().unwrap().join("outputs").join(other.trim()).join("chen-ngang.md");
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(&p, "Agent ghi lấn.\n").unwrap();
                tool("Write", serde_json::json!({"file_path": p.to_string_lossy()}));
            }
            if let Some(other) = scenario.strip_prefix("wt-intrude ") {
                // B6: ghi vào worktree của task khác
                let p = Path::new(".vo/worktrees").join(other.trim()).join("chen.txt");
                let _ = fs::create_dir_all(p.parent().unwrap());
                fs::write(&p, "Agent ghi lấn.\n").unwrap();
                tool("Write", serde_json::json!({"file_path": p.to_string_lossy()}));
            }
            if scenario == "outside" {
                let p = Path::new("company/charter.md");
                let t = fs::read_to_string(p).unwrap_or_default();
                fs::write(p, format!("{t}\nAgent sửa bậy.\n")).unwrap();
                tool("Edit", serde_json::json!({"file_path": "company/charter.md"}));
            }
            if late {
                std::thread::sleep(Duration::from_secs(3));
            }
            result(&format!("Đã xong {id}."));
        }
    }
}
