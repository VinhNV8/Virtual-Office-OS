//! Đọc output `agy -p --output-format stream-json` (Antigravity CLI, G12.3): mỗi dòng 1 sự kiện có khoá `event`.
//! Theo tài liệu chính thức (tra 22/12/2026, antigravity.google/docs/cli/headless):
//! - `init` (`conversation_id`, `init.cwd`, `init.tools`, `init.permission_mode`, `init.model`)
//! - `step_update` (`step_update.state` = `ACTIVE`|`DONE`, `step_type` = `agent_response`|`tool`|…, `tool_name`,
//!   `text_delta`, `tool_info.parameters`, `tool_info.error.message`)
//! - `result` (như phong bì `--output-format json`: `status`, `response`, `error`, `duration_seconds`, `num_turns`,
//!   `usage` = `input_tokens`, `output_tokens`, `thinking_tokens`, `cache_read_tokens`, `total_tokens`)
//!
//! Lỗi chỉ báo bằng `result` có `status` khác `SUCCESS`. Hành động cần duyệt bị bỏ qua và chỉ ghi ra stderr
//! ([`denied`]). Tài liệu chưa nêu câu báo hết lượt: đọc dễ dãi, kiểm lại với `agy` thật (PLAN.md G12.3).

use crate::brain::is_limit;
use crate::claude_output::RunResult;
use crate::live::LiveEvent;
use crate::model::RunExit;
use serde_json::Value;

fn parse(line: &str) -> Option<Value> {
    serde_json::from_str::<Value>(line.trim()).ok().filter(|v| v["event"].is_string())
}

pub fn has_result(stream: &str) -> bool {
    stream.lines().any(|l| l.contains("\"event\":\"result\""))
}

/// [vào, ghi cache, đọc cache, ra] từ `usage` của dòng `result`.
/// Token suy nghĩ (`thinking_tokens`) tính vào token ra. `input_tokens` có thể đã gồm phần đọc cache (như API Gemini):
/// nếu `total_tokens` = vào + ra + suy nghĩ (không cộng thêm cache) thì tách phần cache ra khỏi token vào.
fn tokens(u: &Value) -> [u64; 4] {
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    let (input, cache, out) = (n("input_tokens"), n("cache_read_tokens"), n("output_tokens") + n("thinking_tokens"));
    let total = n("total_tokens");
    let input = if cache > 0 && cache <= input && total == input + out { input - cache } else { input };
    [input, 0, cache, out]
}

/// Token đến giờ. `usage` của `result` cộng dồn cả phiên, nên dùng 1 khoá cố định (Runner lấy giá trị lớn nhất).
pub fn usage(line: &str) -> Option<(String, [u64; 4])> {
    if !line.contains("\"result\"") {
        return None;
    }
    let v = parse(line)?;
    (v["event"] == "result").then(|| ("result".to_string(), tokens(&v["result"]["usage"])))
}

pub fn usage_total(stream: &str) -> [u64; 4] {
    stream.lines().filter_map(usage).map(|(_, u)| u).last().unwrap_or_default()
}

pub fn parse_stream(stream: &str) -> RunResult {
    let mut r = RunResult::default();
    let mut last = None;
    for v in stream.lines().filter_map(parse) {
        match v["event"].as_str().unwrap_or("") {
            "init" => r.session_id = v["conversation_id"].as_str().unwrap_or("").to_string(),
            "result" => last = Some(v["result"].clone()),
            _ => {}
        }
    }
    let Some(res) = last else {
        r.exit = RunExit::Error;
        r.summary = "không có dòng `result` trong output".into();
        return r;
    };
    if r.session_id.is_empty() {
        r.session_id = res["conversation_id"].as_str().unwrap_or("").to_string();
    }
    r.num_turns = res["num_turns"].as_u64().unwrap_or(0) as u32;
    r.duration_ms = (res["duration_seconds"].as_f64().unwrap_or(0.0) * 1000.0) as u64;
    [r.input_tokens, r.cache_creation_tokens, r.cache_read_tokens, r.output_tokens] = tokens(&res["usage"]);
    let status = res["status"].as_str().unwrap_or("");
    let error = res["error"].as_str().unwrap_or("").to_string();
    r.summary = match res["response"].as_str().filter(|s| !s.trim().is_empty()) {
        Some(s) if status == "SUCCESS" => s.to_string(),
        _ if !error.is_empty() => error.clone(),
        Some(s) => s.to_string(),
        None => format!("kết thúc với trạng thái {status}"),
    };
    r.exit = match status {
        "SUCCESS" => RunExit::Ok,
        _ if is_limit(&error) => RunExit::RateLimited,
        _ => RunExit::Error,
    };
    r
}

/// Hành động bị bỏ qua vì cần duyệt (headless không hỏi được): CLI vẫn thoát mã 0, chỉ ghi 1 dòng ra stderr.
/// Tài liệu chưa nêu nguyên văn: lấy các dòng stderr có chữ "denied" hoặc "permission".
pub fn denied(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .map(str::trim)
        .filter(|l| {
            let l = l.to_lowercase();
            l.contains("denied") || l.contains("permission")
        })
        .map(|l| l.chars().take(200).collect())
        .collect()
}

fn short(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n).collect::<String>()) }
}

fn rel(p: &str, root: &str) -> String {
    let p = p.replace('\\', "/");
    let r = root.replace('\\', "/");
    p.strip_prefix(r.trim_end_matches('/')).map(|x| x.trim_start_matches('/').to_string()).unwrap_or(p)
}

/// Tham số chính của 1 bước tool: đường dẫn file hoặc dòng lệnh, không thì JSON rút gọn.
fn tool_arg(p: &Value, root: &str) -> String {
    for k in ["CommandLine", "command", "AbsolutePath", "TargetFile", "path", "file_path", "Url", "url", "query"] {
        if let Some(s) = p[k].as_str() {
            return rel(s, root);
        }
    }
    if p.is_null() { String::new() } else { p.to_string() }
}

/// Các dòng hiển thị trên màn Live. Bước `ACTIVE` (văn bản từng mẩu) bỏ qua, chỉ hiện bước `DONE`.
pub fn describe(line: &str, t: u64, root: &str) -> Vec<LiveEvent> {
    let Some(v) = parse(line) else {
        return if line.trim().is_empty() { vec![] } else { vec![LiveEvent { t, kind: "info", text: short(line, 300) }] };
    };
    let ev = |kind, text: String| vec![LiveEvent { t, kind, text }];
    match v["event"].as_str().unwrap_or("") {
        "init" => {
            let i = &v["init"];
            let model = i["model"].as_str().unwrap_or("mặc định");
            ev("info", format!("Khởi động · antigravity · model {model} · {} tool · quyền {}", i["tools"].as_array().map_or(0, Vec::len), i["permission_mode"].as_str().unwrap_or("?")))
        }
        "step_update" => {
            let s = &v["step_update"];
            if s["state"] != "DONE" {
                return vec![];
            }
            let info = &s["tool_info"];
            if let Some(e) = info["error"]["message"].as_str() {
                return ev("error", format!("Tool lỗi: {}", short(e, 300)));
            }
            match s["step_type"].as_str().unwrap_or("") {
                "agent_response" => match s["text_delta"].as_str().filter(|x| !x.trim().is_empty()) {
                    Some(x) => ev("text", short(x, 2000)),
                    None => vec![],
                },
                "tool" => {
                    let name = s["tool_name"].as_str().or_else(|| info["name"].as_str()).unwrap_or("tool");
                    ev("tool", format!("{name} {}", short(&tool_arg(&info["parameters"], root), 200)).trim().to_string())
                }
                _ => vec![],
            }
        }
        "result" => {
            let r = parse_stream(line);
            ev(
                if r.exit == RunExit::Ok { "result" } else { "error" },
                format!("Kết thúc: {} · {} lượt · {:.0} giây · {}", r.exit.as_str(), r.num_turns, r.duration_ms as f64 / 1000.0, short(&r.summary, 600)),
            )
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = r#"{"event":"init","conversation_id":"c-1","init":{"cwd":"C:\\o","tools":["run_command","write_file"],"permission_mode":"request-review"}}
{"event":"step_update","step_update":{"conversation_id":"c-1","step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"Đang"}}
{"event":"step_update","step_update":{"conversation_id":"c-1","step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"Đang làm."}}
{"event":"step_update","step_update":{"conversation_id":"c-1","step_index":2,"state":"DONE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"echo hello_headless_demo"},"output":"hello_headless_demo"}}}
{"event":"result","result":{"conversation_id":"c-1","status":"SUCCESS","response":"Xong.","duration_seconds":2.5,"num_turns":3,"usage":{"input_tokens":1200,"output_tokens":80,"thinking_tokens":20,"cache_read_tokens":1000,"total_tokens":1300}}}
"#;

    #[test]
    fn success() {
        assert!(has_result(OK));
        let r = parse_stream(OK);
        assert_eq!((r.exit, r.summary.as_str(), r.session_id.as_str(), r.num_turns, r.duration_ms), (RunExit::Ok, "Xong.", "c-1", 3, 2500));
        // total = vào + ra + suy nghĩ: token vào đã gồm cache, tách ra
        assert_eq!((r.input_tokens, r.cache_read_tokens, r.output_tokens), (200, 1000, 100));
        let ev: Vec<LiveEvent> = OK.lines().flat_map(|l| describe(l, 0, r"C:\o")).collect();
        let k: Vec<&str> = ev.iter().map(|e| e.kind).collect();
        assert_eq!(k, ["info", "text", "tool", "result"], "{ev:?}");
        assert_eq!(ev[2].text, "run_command echo hello_headless_demo");
    }

    #[test]
    fn tokens_without_overlap() {
        // total cộng cả cache: token vào chưa gồm cache, giữ nguyên
        let u = serde_json::json!({"input_tokens":200,"output_tokens":80,"thinking_tokens":20,"cache_read_tokens":1000,"total_tokens":1300});
        assert_eq!(tokens(&u), [200, 0, 1000, 100]);
    }

    #[test]
    fn errors_and_limits() {
        let lim = r#"{"event":"result","result":{"status":"ERROR","error":"RESOURCE_EXHAUSTED: quota exceeded, resets 17:00","usage":{"input_tokens":5,"output_tokens":0}}}"#;
        assert_eq!(parse_stream(lim).exit, RunExit::RateLimited);
        let bad = r#"{"event":"result","result":{"status":"ERROR","error":"invalid model selection: x"}}"#;
        let r = parse_stream(bad);
        assert_eq!((r.exit, r.summary.as_str()), (RunExit::Error, "invalid model selection: x"));
        assert_eq!(parse_stream(r#"{"event":"result","result":{"status":"CANCELED"}}"#).exit, RunExit::Error);
        assert_eq!(parse_stream("{\"event\":\"init\",\"init\":{}}\n").exit, RunExit::Error);
        assert_eq!(describe(bad, 0, "")[0].kind, "error");
    }

    #[test]
    fn denied_from_stderr() {
        let e = "warning: loaded settings\nSoft-denied command(date): permission required. Allow with \"command(date)\" in permissions.allow\n";
        assert_eq!(denied(e).len(), 1);
        assert!(denied("all good\n").is_empty());
    }
}
