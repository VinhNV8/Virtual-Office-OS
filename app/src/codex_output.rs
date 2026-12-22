//! Đọc output `codex exec --json` (G12.2): mỗi dòng 1 sự kiện JSON.
//! Theo tài liệu Codex (tra 22/12/2026): `thread.started` (`thread_id`), `turn.started`, `turn.completed` (`usage`),
//! `turn.failed`, `item.started|updated|completed` (`item.type`: `agent_message`, `command_execution`, `file_change`,
//! `mcp_tool_call`, `reasoning`, `web_search`, ...), `error`.
//! Tài liệu chưa nêu trường chi tiết của `file_change`, `mcp_tool_call`, câu báo hết lượt và mã thoát: đọc dễ dãi,
//! thiếu trường thì bỏ qua. Kiểm lại với `codex` thật (PLAN.md G12.2).

use crate::claude_output::RunResult;
use crate::live::LiveEvent;
use crate::model::RunExit;
use serde_json::Value;

fn events(stream: &str) -> impl Iterator<Item = Value> + '_ {
    stream.lines().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
}

fn message(v: &Value) -> String {
    let m = |x: &Value| x.as_str().map(String::from);
    m(&v["message"]).or_else(|| m(&v["error"]["message"])).or_else(|| m(&v["error"])).unwrap_or_else(|| v.to_string())
}

/// Câu lỗi là hết lượt gói / bị giới hạn tốc độ.
pub fn is_limit(msg: &str) -> bool {
    let m = msg.to_lowercase();
    ["usage limit", "rate limit", "rate_limit", "hit your limit", "too many requests", "429", "quota"].iter().any(|k| m.contains(k))
}

/// Có sự kiện kết thúc lượt (`turn.completed` hoặc `turn.failed`).
pub fn has_result(stream: &str) -> bool {
    stream.lines().any(|l| l.contains("\"turn.completed\"") || l.contains("\"turn.failed\""))
}

/// Token của 1 lượt: (khoá, [vào, ghi cache, đọc cache, ra]). Codex chỉ báo token khi hết lượt (`turn.completed`).
/// `input_tokens` của Codex đã gồm phần đọc cache (`cached_input_tokens`), nên tách ra để khớp cách đếm của Claude.
pub fn usage(line: &str) -> Option<(String, [u64; 4])> {
    if !line.contains("\"turn.completed\"") {
        return None;
    }
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    if v["type"] != "turn.completed" {
        return None;
    }
    let u = &v["usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    let cached = n("cached_input_tokens");
    Some((line.trim().to_string(), [n("input_tokens").saturating_sub(cached), 0, cached, n("output_tokens")]))
}

pub fn usage_total(stream: &str) -> [u64; 4] {
    stream.lines().filter_map(usage).fold([0; 4], |mut a, (_, u)| {
        for i in 0..4 {
            a[i] += u[i];
        }
        a
    })
}

pub fn parse_stream(stream: &str) -> RunResult {
    let mut r = RunResult::default();
    let (mut last_turn, mut last_error): (Option<Value>, Option<String>) = (None, None);
    for v in events(stream) {
        match v["type"].as_str().unwrap_or("") {
            "thread.started" => r.session_id = v["thread_id"].as_str().unwrap_or("").to_string(),
            "turn.completed" | "turn.failed" => last_turn = Some(v),
            "error" => last_error = Some(message(&v)),
            "item.completed" => {
                let it = &v["item"];
                match it["type"].as_str().unwrap_or("") {
                    "agent_message" => r.summary = it["text"].as_str().unwrap_or("").to_string(),
                    "reasoning" => continue,
                    _ => {}
                }
                r.num_turns += 1;
            }
            _ => {}
        }
    }
    [r.input_tokens, r.cache_creation_tokens, r.cache_read_tokens, r.output_tokens] = usage_total(stream);
    r.exit = match &last_turn {
        Some(v) if v["type"] == "turn.completed" => RunExit::Ok,
        Some(v) => {
            r.summary = message(v);
            if is_limit(&r.summary) { RunExit::RateLimited } else { RunExit::Error }
        }
        None => {
            r.summary = last_error.clone().unwrap_or_else(|| "không có dòng `turn.completed` trong output".into());
            if last_error.as_deref().is_some_and(is_limit) { RunExit::RateLimited } else { RunExit::Error }
        }
    };
    r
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

/// Các dòng hiển thị trên màn Live từ 1 dòng stream.
pub fn describe(line: &str, t: u64, root: &str) -> Vec<LiveEvent> {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
        return if line.trim().is_empty() { vec![] } else { vec![LiveEvent { t, kind: "info", text: short(line, 300) }] };
    };
    let ev = |kind, text: String| vec![LiveEvent { t, kind, text }];
    let it = &v["item"];
    let s = |x: &Value| x.as_str().unwrap_or("").to_string();
    match (v["type"].as_str().unwrap_or(""), it["type"].as_str().unwrap_or("")) {
        ("thread.started", _) => ev("info", format!("Khởi động · codex · phiên {}", s(&v["thread_id"]))),
        ("item.started", "command_execution") => ev("tool", format!("Lệnh {}", short(&s(&it["command"]), 200))),
        ("item.completed", "command_execution") if it["exit_code"].as_i64().is_some_and(|c| c != 0) => {
            ev("error", format!("Lệnh lỗi (mã {}): {}", it["exit_code"], short(&s(&it["aggregated_output"]), 300)))
        }
        ("item.completed", "agent_message") => ev("text", short(&s(&it["text"]), 2000)),
        ("item.completed", "file_change") => {
            let files: Vec<String> = it["changes"].as_array().into_iter().flatten().map(|c| format!("{} {}", s(&c["kind"]), rel(&s(&c["path"]), root)).trim().to_string()).collect();
            ev("tool", format!("Sửa file {}", short(&files.join(", "), 200)))
        }
        ("item.completed", "mcp_tool_call") => ev("tool", format!("MCP {}.{}", s(&it["server"]), s(&it["tool"]))),
        ("item.completed", "web_search") => ev("tool", format!("Tìm web \"{}\"", short(&s(&it["query"]), 200))),
        ("turn.completed", _) => {
            let u = usage(line).map(|(_, u)| u).unwrap_or_default();
            ev("result", format!("Kết thúc: ok · {} token vào · {} token ra", u[0] + u[2], u[3]))
        }
        ("turn.failed", _) => ev("error", format!("Kết thúc lỗi: {}", short(&message(&v), 600))),
        ("error", _) if is_limit(&message(&v)) => ev("error", "Bị giới hạn gói (rate limit)".into()),
        ("error", _) => ev("error", short(&message(&v), 300)),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mẫu nguyên văn trong tài liệu `codex exec --json`.
    const DOC: &str = r#"{"type":"thread.started","thread_id":"0199a213-81c0-7800-8aa1-bbab2a035a53"}
{"type":"turn.started"}
{"type":"item.started","item":{"id":"item_1","type":"command_execution","command":"bash -lc ls","status":"in_progress"}}
{"type":"item.completed","item":{"id":"item_3","type":"agent_message","text":"Repo contains docs, sdk, and examples directories."}}
{"type":"turn.completed","usage":{"input_tokens":24763,"cached_input_tokens":24448,"output_tokens":122,"reasoning_output_tokens":0}}
"#;

    #[test]
    fn doc_sample() {
        assert!(has_result(DOC));
        let r = parse_stream(DOC);
        assert_eq!(r.exit, RunExit::Ok);
        assert_eq!(r.summary, "Repo contains docs, sdk, and examples directories.");
        assert_eq!(r.session_id, "0199a213-81c0-7800-8aa1-bbab2a035a53");
        assert_eq!((r.input_tokens, r.cache_creation_tokens, r.cache_read_tokens, r.output_tokens), (315, 0, 24448, 122));
        assert_eq!(r.num_turns, 1);
        let ev: Vec<LiveEvent> = DOC.lines().flat_map(|l| describe(l, 0, "")).collect();
        let kinds: Vec<&str> = ev.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, ["info", "tool", "text", "result"], "{ev:?}");
        assert_eq!(ev[1].text, "Lệnh bash -lc ls");
    }

    #[test]
    fn failures() {
        let lim = "{\"type\":\"error\",\"message\":\"You've hit your usage limit. Try again at 5pm.\"}\n{\"type\":\"turn.failed\",\"error\":{\"message\":\"You've hit your usage limit. Try again at 5pm.\"}}\n";
        let r = parse_stream(lim);
        assert_eq!(r.exit, RunExit::RateLimited);
        assert!(r.summary.contains("5pm"));
        let bad = "{\"type\":\"turn.failed\",\"error\":{\"message\":\"stream disconnected\"}}\n";
        assert_eq!(parse_stream(bad).exit, RunExit::Error);
        let none = "{\"type\":\"thread.started\",\"thread_id\":\"x\"}\nrác\n";
        assert!(!has_result(none));
        assert_eq!(parse_stream(none).exit, RunExit::Error);
        let only_err = "{\"type\":\"error\",\"message\":\"429 Too Many Requests\"}\n";
        assert_eq!(parse_stream(only_err).exit, RunExit::RateLimited);
    }

    #[test]
    fn file_change_and_failed_command() {
        let l = r#"{"type":"item.completed","item":{"type":"file_change","changes":[{"path":"C:\\o\\outputs\\a.md","kind":"add"}],"status":"completed"}}"#;
        assert_eq!(describe(l, 0, r"C:\o")[0].text, "Sửa file add outputs/a.md");
        let c = r#"{"type":"item.completed","item":{"type":"command_execution","command":"x","exit_code":2,"aggregated_output":"no"}}"#;
        assert_eq!(describe(c, 0, "")[0].kind, "error");
    }
}
