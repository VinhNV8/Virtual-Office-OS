//! `vo mcp` (G9.2): MCP server qua stdio cho 1 lần chạy agent, chỉ có công cụ phòng dự án. Spec G9 mục 6, kết quả G9.0 (mục 18).
//!
//! - Runner ghi `runs/<tháng>/RUN-….mcp.json` rồi truyền `--mcp-config` cho claude; claude tự chạy `vo mcp` làm tiến trình con.
//! - **Danh tính** (vai trò, task, lệnh, mã lần chạy) lấy từ tham số tiến trình, đọc 1 lần lúc khởi động. Agent không đổi được
//!   (DEC-0033). Tham số `from` trong nội dung agent gửi bị bỏ qua.
//! - Chỉ liệt kê đúng công cụ của lần chạy: `--tools` của claude không lọc công cụ MCP (G9.0 #3).
//! - JSON-RPC theo dòng. Method lạ có `id` (vd `server/discover` claude gửi trước `initialize`) → lỗi `-32601`. Thông báo
//!   (không có `id`) → bỏ qua.

use crate::room::{self, Poster, PostInput, ReadInput};
use crate::store::Office;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// Tiền tố tên công cụ khi claude gọi (`mcp__<tên server>__<công cụ>`).
pub const TOOL_PREFIX: &str = "mcp__vo__";
pub const READ: &str = "room_read";
pub const POST: &str = "room_post";

/// Danh tính lần chạy (Runner truyền qua tham số).
#[derive(Debug, Clone, Default)]
pub struct Ident {
    pub run: String,
    pub agent: String,
    pub task: String,
    /// `work`, `review`, `reply`
    pub cmd: String,
    /// Lượt `/reply` (G9.3): chủ đề đang trả lời. Rỗng với lệnh khác
    pub thread: String,
}

impl Ident {
    fn poster(&self) -> Poster {
        Poster::agent(&self.agent, &self.task, &self.run)
    }
    /// Công cụ của lần chạy: ai cũng đọc được; `plan` (chưa có dự án) không gửi được.
    pub fn tools(&self) -> Vec<&'static str> {
        if self.cmd == "plan" { vec![READ] } else { vec![READ, POST] }
    }
}

/// Tên đầy đủ cho `--allowedTools`.
pub fn allowed(ident: &Ident) -> Vec<String> {
    ident.tools().iter().map(|t| format!("{TOOL_PREFIX}{t}")).collect()
}

/// Nội dung file `--mcp-config` cho lần chạy.
pub fn config_json(vo_exe: &Path, office: &Path, ident: &Ident) -> Value {
    let mut args: Vec<String> = ["--office", &office.to_string_lossy(), "mcp", "--run", &ident.run, "--agent", &ident.agent, "--task", &ident.task, "--cmd", &ident.cmd]
        .iter()
        .map(|s| s.to_string())
        .collect();
    if !ident.thread.is_empty() {
        args.extend(["--thread".to_string(), ident.thread.clone()]);
    }
    json!({"mcpServers": {"vo": {"command": vo_exe.to_string_lossy(), "args": args}}})
}

/// Đường dẫn `vo.exe` để claude chạy `vo mcp`: biến `VO_BIN`, chương trình đang chạy (nếu là `vo`),
/// hoặc `vo(.exe)` cạnh file `claude` Runner dùng (`near`; khi test, fake-claude và vo nằm cùng `target/<profile>/`).
pub fn vo_exe(near: &Path) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VO_BIN") {
        return Some(PathBuf::from(p));
    }
    let me = std::env::current_exe().ok()?;
    let name = if cfg!(windows) { "vo.exe" } else { "vo" };
    if me.file_name().is_some_and(|n| n == name) {
        return Some(me);
    }
    near.parent().map(|d| d.join(name)).filter(|p| p.is_file())
}

fn tool_defs(ident: &Ident) -> Vec<Value> {
    let kinds: Vec<&str> = room::KINDS.to_vec();
    let mut v = vec![json!({
        "name": READ,
        // G12.5: chỉ đọc. Codex chỉ luôn đòi duyệt công cụ MCP có đánh dấu phá huỷ (`destructiveHint`)
        "annotations": {"readOnlyHint": true, "destructiveHint": false, "openWorldHint": false},
        "description": "Đọc phòng dự án (chỉ dự án của bạn). Không có `thread`: danh sách chủ đề (mặc định chỉ chủ đề đang mở). \
                        Có `thread`: toàn bộ chủ đề đó. Đọc ở đầu lần chạy để biết đồng nghiệp đã hỏi, đã chốt gì.",
        "inputSchema": {"type": "object", "properties": {
            "thread": {"type": "string", "description": "Mã chủ đề, vd TH-20261221-153012-1"},
            "task": {"type": "string", "description": "Chỉ chủ đề của task này"},
            "open_only": {"type": "boolean", "description": "Chỉ chủ đề đang mở (mặc định true)"},
            "limit": {"type": "integer", "description": "Số tin cuối của mỗi chủ đề (mặc định 30)"}
        }}
    })];
    if ident.tools().contains(&POST) {
        v.push(json!({
            "name": POST,
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false},
            "description": "Gửi 1 tin vào phòng dự án. Bỏ trống `thread` để mở chủ đề mới (khi đó cần `title`). \
                            `to`: `pm`, `ceo`, `all`, hoặc mã task cùng dự án (gọi người làm task đó). \
                            `kind`: hoi (cần `seen` và `fallback`), tra_loi, de_xuat_task (gửi pm), quyet_dinh (chỉ PM), thong_bao. \
                            Tin bị từ chối thì đọc lý do, sửa rồi gửi lại.",
            "inputSchema": {"type": "object", "properties": {
                "thread": {"type": "string", "description": "Mã chủ đề có sẵn. Bỏ trống = chủ đề mới"},
                "title": {"type": "string", "description": "Tiêu đề chủ đề mới, 1 dòng ngắn"},
                "to": {"type": "array", "items": {"type": "string"}, "description": "Người nhận: pm, ceo, all, T-xxxx"},
                "kind": {"type": "string", "enum": kinds},
                "text": {"type": "string", "description": "Nội dung, tối đa 1500 ký tự. Chi tiết để trong file"},
                "task": {"type": "string", "description": "Task liên quan (mặc định: task của bạn)"},
                "seen": {"type": "array", "items": {"type": "string"}, "description": "hoi: các file bạn đã tự xem"},
                "fallback": {"type": "string", "description": "hoi: nếu không ai trả lời thì bạn sẽ làm gì"},
                "new_tasks": {"type": "array", "items": {"type": "string"}, "description": "quyet_dinh của PM: các task vừa tạo"}
            }, "required": ["kind", "text"]}
        }));
    }
    v
}

fn ok(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn text_result(text: String, is_error: bool) -> Value {
    if is_error { json!({"content": [{"type": "text", "text": text}], "isError": true}) } else { json!({"content": [{"type": "text", "text": text}]}) }
}

/// Gọi 1 công cụ. `Err` = lỗi agent cần sửa (trả về với `isError`).
pub fn call(root: &Path, ident: &Ident, name: &str, args: &Value, now: chrono::NaiveDateTime) -> Result<String, String> {
    let name = name.strip_prefix(TOOL_PREFIX).unwrap_or(name);
    if !ident.tools().contains(&name) {
        return Err(format!("Không có công cụ `{name}` cho lần chạy này."));
    }
    let args = if args.is_null() { json!({}) } else { args.clone() };
    let o = Office::load(root);
    let me = ident.poster();
    match name {
        READ => {
            let input: ReadInput = serde_json::from_value(args).map_err(|e| format!("Tham số sai: {e}"))?;
            room::read(&o, &me, &input)
        }
        POST => {
            let mut input: PostInput = serde_json::from_value(args).map_err(|e| format!("Tham số sai: {e}"))?;
            // Lượt trả lời: chỉ nhắn trong chủ đề được giao (bỏ trống `thread` = chủ đề đó)
            if !ident.thread.is_empty() {
                match input.thread.trim() {
                    "" if !input.title.trim().is_empty() => {
                        return Err(format!("Lượt này chỉ trả lời chủ đề {}, không mở chủ đề mới. Bỏ `title`.", ident.thread));
                    }
                    "" => input.thread = ident.thread.clone(),
                    t if t == ident.thread => {}
                    t => return Err(format!("Lượt này chỉ trả lời chủ đề {}, không nhắn được vào `{t}` hay mở chủ đề mới.", ident.thread)),
                }
            }
            let cfg = o.config.as_ref().map(|c| c.room.clone()).unwrap_or_default();
            let m = room::check_post(&o, &cfg, &me, &input, now)?;
            room::append(root, &me.journal(now), &m).map_err(|e| format!("Không ghi được tin nhắn: {e}"))?;
            let mut s = format!("Đã gửi tin {} vào chủ đề {}.", m.id, m.thread);
            if m.kind == "hoi" || m.kind == "de_xuat_task" {
                s += " Người được gắn tên sẽ trả lời ở lượt của họ, không phải ngay bây giờ. Còn làm được phần khác thì làm tiếp. \
                      Không làm tiếp được thì kết thúc lần chạy và để task ở `doing`: hệ thống tự chuyển sang chờ trả lời.";
            }
            Ok(s)
        }
        _ => Err(format!("Không có công cụ `{name}`.")),
    }
}

/// Xử lý 1 tin JSON-RPC. `None` = không trả lời (thông báo).
pub fn handle(root: &Path, ident: &Ident, msg: &Value, now: chrono::NaiveDateTime) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let method = msg["method"].as_str().unwrap_or("");
    Some(match method {
        "initialize" => {
            let v = msg["params"]["protocolVersion"].as_str().unwrap_or("2025-11-25");
            ok(&id, json!({"protocolVersion": v, "capabilities": {"tools": {}}, "serverInfo": {"name": "vo", "version": env!("CARGO_PKG_VERSION")}}))
        }
        "ping" => ok(&id, json!({})),
        "tools/list" => ok(&id, json!({"tools": tool_defs(ident)})),
        "tools/call" => {
            let name = msg["params"]["name"].as_str().unwrap_or("");
            match call(root, ident, name, &msg["params"]["arguments"], now) {
                Ok(t) => ok(&id, text_result(t, false)),
                Err(e) => ok(&id, text_result(e, true)),
            }
        }
        _ => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("method not found: {method}")}}),
    })
}

/// Chạy server tới khi stdin đóng (claude kết thúc hoặc bị kill).
pub fn serve(root: &Path, ident: &Ident) -> anyhow::Result<()> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(line) {
            Ok(m) => handle(root, ident, &m, crate::runner::now()),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {e}")}})),
        };
        if let Some(r) = reply {
            writeln!(out, "{r}")?;
            out.flush()?;
        }
    }
    Ok(())
}
