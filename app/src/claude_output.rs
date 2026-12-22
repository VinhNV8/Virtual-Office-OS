//! Đọc output `claude -p --output-format stream-json` (DEC-0016).
//! Kết quả lần chạy lấy từ dòng `"type":"result"`, KHÔNG dựa vào mã thoát.
//! Dùng ở G5 (Runner); viết sẵn ở G2 để test với mẫu thật trong `tests/fixtures/claude-output/`.

use crate::model::RunExit;
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunResult {
    pub exit: RunExit,
    pub num_turns: u32,
    pub duration_ms: u64,
    pub input_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    pub session_id: String,
    /// Câu trả lời cuối của agent, hoặc thông báo lỗi (ví dụ giờ mở lại khi bị giới hạn gói).
    pub summary: String,
    /// Tên tool bị từ chối quyền.
    pub denied_tools: Vec<String>,
}

/// Đọc toàn bộ stream (nhiều dòng JSON). Dòng hỏng hoặc loại lạ thì bỏ qua.
pub fn parse_stream(text: &str) -> RunResult {
    let result = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
        .rfind(|v| v["type"] == "result");
    match result {
        Some(v) => parse_result(&v),
        None => RunResult {
            exit: RunExit::Error,
            summary: "không có dòng `result` trong output".into(),
            ..Default::default()
        },
    }
}

pub fn parse_result(v: &Value) -> RunResult {
    let u = |val: &Value| val.as_u64().unwrap_or(0);
    let is_error = v["is_error"].as_bool().unwrap_or(true);
    let exit = if v["api_error_status"].as_u64() == Some(429) {
        RunExit::RateLimited
    } else if is_error && (v["api_error"] == "connection_failed" || v["api_error_status"].as_u64().is_some_and(|s| [500, 502, 503, 504, 529].contains(&s))) {
        // G11 1.5: lỗi mạng/API thoáng qua
        RunExit::Transient
    } else if v["subtype"] == "error_max_turns" {
        RunExit::MaxTurns
    } else if is_error {
        RunExit::Error
    } else {
        RunExit::Ok
    };

    // Token: cộng `modelUsage` của mọi model (gồm cả model phụ). Không có thì lấy `usage`.
    let (mut input, mut cache_w, mut cache_r, mut output) = (0, 0, 0, 0);
    match v["modelUsage"].as_object().filter(|m| !m.is_empty()) {
        Some(models) => {
            for m in models.values() {
                input += u(&m["inputTokens"]);
                cache_w += u(&m["cacheCreationInputTokens"]);
                cache_r += u(&m["cacheReadInputTokens"]);
                output += u(&m["outputTokens"]);
            }
        }
        None => {
            let us = &v["usage"];
            input = u(&us["input_tokens"]);
            cache_w = u(&us["cache_creation_input_tokens"]);
            cache_r = u(&us["cache_read_input_tokens"]);
            output = u(&us["output_tokens"]);
        }
    }

    let summary = match v["result"].as_str() {
        Some(s) => s.to_string(),
        None => v["errors"]
            .as_array()
            .map(|e| e.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("; "))
            .unwrap_or_default(),
    };

    RunResult {
        exit,
        num_turns: u(&v["num_turns"]) as u32,
        duration_ms: u(&v["duration_ms"]),
        input_tokens: input,
        cache_creation_tokens: cache_w,
        cache_read_tokens: cache_r,
        output_tokens: output,
        cost_usd: v["total_cost_usd"].as_f64().unwrap_or(0.0),
        session_id: v["session_id"].as_str().unwrap_or("").to_string(),
        summary,
        denied_tools: v["permission_denials"]
            .as_array()
            .map(|a| a.iter().filter_map(|d| d["tool_name"].as_str().map(String::from)).collect())
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{}/tests/fixtures/claude-output/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn rate_limited_exit_zero() {
        let r = parse_stream(&fixture("00-rate-limited.json"));
        assert_eq!(r.exit, RunExit::RateLimited);
        assert!(r.summary.contains("resets"));
    }

    #[test]
    fn transient_network_and_overload() {
        // Dạng thật của RUN-20261221-151124 (rút gọn)
        let net = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":null,"api_error":"connection_failed","num_turns":12,"result":"API Error: Can't reach the API server — check your internet or DNS (ENOTFOUND)"}"#;
        assert_eq!(parse_stream(net).exit, RunExit::Transient);
        let busy = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":529,"result":"Overloaded"}"#;
        assert_eq!(parse_stream(busy).exit, RunExit::Transient);
        let bad = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":400,"result":"bad request"}"#;
        assert_eq!(parse_stream(bad).exit, RunExit::Error);
    }

    #[test]
    fn max_turns() {
        let r = parse_stream(&fixture("05-stream-maxturns.jsonl"));
        assert_eq!(r.exit, RunExit::MaxTurns);
        assert!(r.summary.contains("maximum number of turns"));
    }

    #[test]
    fn locked_with_denials() {
        let r = parse_stream(&fixture("06-stream-locked.jsonl"));
        assert_eq!(r.exit, RunExit::Ok);
        assert_eq!(r.denied_tools, vec!["Write", "Bash"]);
        assert_eq!(r.input_tokens, 6 + 1249);
        assert_eq!(r.cache_read_tokens, 23666);
        assert!(r.session_id.len() > 10);
    }

    #[test]
    fn mcp_stream_g9() {
        // G9.0: stream thật có công cụ MCP; công cụ ngoài --allowedTools nằm trong denied_tools
        let r = parse_stream(&fixture("07-stream-mcp.jsonl"));
        assert_eq!(r.exit, RunExit::Ok);
        assert_eq!(r.denied_tools, vec!["mcp__vo__room_secret"]);
        assert_eq!(r.num_turns, 5);
    }

    #[test]
    fn all_stream_fixtures_have_result() {
        for f in ["02-stream-read.jsonl", "03-stream-write.jsonl", "04-stream-denied.jsonl"] {
            let r = parse_stream(&fixture(f));
            assert_eq!(r.exit, RunExit::Ok, "{f}");
            assert!(r.num_turns > 0, "{f}");
        }
    }

    #[test]
    fn real_run_log() {
        let text = std::fs::read_to_string(format!(
            "{}/tests/fixtures/office-sample/runs/2026-12/RUN-20261203-141613.log",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let r = parse_stream(&text);
        assert_eq!(r.exit, RunExit::Ok);
        assert_eq!(r.num_turns, 19);
    }

    #[test]
    fn no_result_line() {
        assert_eq!(parse_stream("{\"type\":\"system\"}\nrác\n").exit, RunExit::Error);
    }
}
