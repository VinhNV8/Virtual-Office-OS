//! Đổi từng dòng stream-json của `claude -p` thành dòng dễ đọc cho màn Live run (G5.2).

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LiveEvent {
    /// Giây kể từ lúc bắt đầu chạy.
    pub t: u64,
    /// `tool` · `text` · `error` · `result` · `info` · `delta` (mẩu chữ đang viết, G17 Đợt 2)
    pub kind: &'static str,
    pub text: String,
}

fn short(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n).collect::<String>()) }
}

/// Bỏ phần đường dẫn tuyệt đối tới office/ cho dễ đọc.
fn rel(p: &str, root: &str) -> String {
    let p = p.replace('\\', "/");
    let r = root.replace('\\', "/");
    let r = r.trim_end_matches('/');
    match p.strip_prefix(r) {
        Some(x) => x.trim_start_matches('/').to_string(),
        None => p,
    }
}

fn tool_line(name: &str, input: &Value, root: &str) -> String {
    let s = |k: &str| input[k].as_str().unwrap_or("");
    let arg = match name {
        "Read" | "Write" | "Edit" | "NotebookEdit" => rel(s("file_path"), root),
        "Glob" => s("pattern").to_string(),
        "Grep" => format!("\"{}\" {}", s("pattern"), rel(s("path"), root)),
        "Bash" | "PowerShell" => s("command").to_string(),
        _ => short(&input.to_string(), 120),
    };
    format!("{name} {}", short(&arg, 200)).trim().to_string()
}

/// Các dòng hiển thị từ 1 dòng stream. Dòng không quan tâm thì trả rỗng.
pub fn describe(line: &str, t: u64, root: &str) -> Vec<LiveEvent> {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
        return if line.trim().is_empty() { vec![] } else { vec![LiveEvent { t, kind: "info", text: short(line, 300) }] };
    };
    let ev = |kind, text: String| LiveEvent { t, kind, text };
    match v["type"].as_str().unwrap_or("") {
        "system" if v["subtype"] == "init" => {
            vec![ev("info", format!("Khởi động · model {} · {} tool", v["model"].as_str().unwrap_or("?"), v["tools"].as_array().map_or(0, Vec::len)))]
        }
        "assistant" => v["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| match c["type"].as_str()? {
                "text" => Some(ev("text", short(c["text"].as_str()?, 2000))),
                "tool_use" => Some(ev("tool", tool_line(c["name"].as_str()?, &c["input"], root))),
                _ => None,
            })
            .collect(),
        "user" => v["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["type"] == "tool_result" && c["is_error"].as_bool() == Some(true))
            .map(|c| {
                let txt = c["content"].as_str().map(String::from).unwrap_or_else(|| c["content"].to_string());
                ev("error", format!("Tool lỗi: {}", short(&txt, 300)))
            })
            .collect(),
        "result" => {
            let r = crate::claude_output::parse_result(&v);
            vec![ev(
                "result",
                format!(
                    "Kết thúc: {} · {} lượt · {:.0} giây · {}",
                    r.exit.as_str(),
                    r.num_turns,
                    r.duration_ms as f64 / 1000.0,
                    short(&r.summary, 600)
                ),
            )]
        }
        // G17 Đợt 2 (`--include-partial-messages`): mẩu chữ mới của đoạn đang viết. Đoạn đủ vẫn đến sau bằng dòng `assistant`
        "stream_event" => match (v["event"]["type"].as_str(), v["event"]["delta"]["type"].as_str(), v["event"]["delta"]["text"].as_str()) {
            (Some("content_block_delta"), Some("text_delta"), Some(s)) if !s.is_empty() => vec![ev("delta", s.to_string())],
            _ => vec![],
        },
        "rate_limit_event" if !v["rate_limit_info"]["status"].as_str().unwrap_or("allowed").starts_with("allowed") => {
            vec![ev("error", "Bị giới hạn gói (rate limit)".into())]
        }
        _ => vec![],
    }
}

/// Token của 1 tin nhắn assistant: (mã tin nhắn, [vào, ghi cache, đọc cache, ra]). Dùng để dừng khi vượt ngân sách.
pub fn usage(line: &str) -> Option<(String, [u64; 4])> {
    if !line.contains("\"assistant\"") || !line.contains("\"usage\"") {
        return None;
    }
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    if v["type"] != "assistant" {
        return None;
    }
    let m = &v["message"];
    let u = &m["usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    let id = m["id"].as_str().map(String::from).unwrap_or_else(|| line.len().to_string());
    Some((id, [n("input_tokens"), n("cache_creation_input_tokens"), n("cache_read_input_tokens"), n("output_tokens")]))
}

/// Tổng token theo từng tin nhắn của cả stream: [vào, ghi cache, đọc cache, ra].
/// Dùng khi lần chạy không có dòng `result` (bị dừng, quá giờ, app tắt đột ngột).
pub fn usage_total(stream: &str) -> [u64; 4] {
    let mut m: std::collections::HashMap<String, [u64; 4]> = Default::default();
    for (id, u) in stream.lines().filter_map(usage) {
        let e = m.entry(id).or_default();
        for i in 0..4 {
            e[i] = e[i].max(u[i]);
        }
    }
    m.values().fold([0; 4], |mut a, u| {
        for i in 0..4 {
            a[i] += u[i];
        }
        a
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_per_message() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/claude-output/03-stream-write.jsonl")).unwrap();
        let u: Vec<_> = text.lines().filter_map(usage).collect();
        assert!(!u.is_empty());
        assert!(u[0].0.starts_with("msg_"));
        assert!(u.iter().any(|(_, x)| x[1] > 0));
    }

    #[test]
    fn real_stream_is_readable() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/claude-output/03-stream-write.jsonl")).unwrap();
        let root = r"C:\Users\ADMIN\AppData\Local\Temp\tmp.qvcaUJ3HC2";
        let ev: Vec<LiveEvent> = text.lines().flat_map(|l| describe(l, 0, root)).collect();
        assert!(ev[0].text.starts_with("Khởi động"), "{ev:?}");
        assert!(ev.iter().any(|e| e.kind == "tool" && e.text == "Write hello.txt"), "{ev:?}");
        assert!(ev.iter().any(|e| e.kind == "text"));
        assert_eq!(ev.last().unwrap().kind, "result");
    }

    /// G17 Đợt 2: mẫu thật của `claude -p --include-partial-messages` (haiku, 23/12/2026).
    #[test]
    fn partial_messages_stream() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/claude-output/08-stream-partial.jsonl")).unwrap();
        let ev: Vec<LiveEvent> = text.lines().flat_map(|l| describe(l, 0, "")).collect();
        let deltas: String = ev.iter().filter(|e| e.kind == "delta").map(|e| e.text.as_str()).collect();
        let full: Vec<&LiveEvent> = ev.iter().filter(|e| e.kind == "text").collect();
        assert_eq!(full.len(), 1, "{ev:?}");
        assert_eq!(deltas, full[0].text, "nối các delta = đoạn đủ");
        let first_delta = ev.iter().position(|e| e.kind == "delta").unwrap();
        let text_at = ev.iter().position(|e| e.kind == "text").unwrap();
        assert!(first_delta < text_at, "delta đến trước đoạn đủ");
        assert!(ev.iter().any(|e| e.kind == "tool" && e.text.starts_with("Read")));
        assert_eq!(ev.iter().filter(|e| e.kind == "tool").count(), 1, "input_json_delta không thành dòng tool");
        assert_eq!(ev.last().unwrap().kind, "result");
        // Không đếm token 2 lần: bỏ hết dòng stream_event thì tổng vẫn vậy
        let plain: String = text.lines().filter(|l| !l.contains("\"type\":\"stream_event\"")).map(|l| format!("{l}\n")).collect();
        assert!(text.lines().count() > plain.lines().count() + 10);
        assert_eq!(usage_total(&text), usage_total(&plain));
        assert!(usage_total(&text).iter().sum::<u64>() > 0);
    }

    #[test]
    fn denied_tool_shows_as_error() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/claude-output/06-stream-locked.jsonl")).unwrap();
        let ev: Vec<LiveEvent> = text.lines().flat_map(|l| describe(l, 0, "")).collect();
        assert!(ev.iter().any(|e| e.kind == "error"), "{ev:?}");
    }
}
