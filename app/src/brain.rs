//! Bộ não (G12): CLI headless mà Runner gọi để chạy 1 lần làm việc của agent.
//! Mọi chỗ phụ thuộc vào 1 CLI cụ thể (tham số, cách đọc kết quả, dòng Live, token) đi qua [`Brain`].
//! G12.1 chỉ có Claude (`claude -p`). Codex (`codex exec`) và Antigravity (`agy -p`) thêm ở G12.2, G12.3.

use crate::claude_output::RunResult;
use crate::config::{AgentCfg, Config};
use crate::live::LiveEvent;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

/// Bộ não của 1 vai trò: `[agents.<vai trò>] brain = "claude"` trong `vo.toml`. Thiếu = Claude.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Brain {
    #[default]
    Claude,
}

/// Đầu vào để dựng tham số dòng lệnh của 1 lần chạy.
pub struct Invocation<'a> {
    pub cfg: &'a Config,
    pub agent: &'a AgentCfg,
    /// Hồ sơ nhân viên (đường dẫn tuyệt đối), nạp làm system prompt bổ sung
    pub profile: &'a Path,
}

impl Brain {
    pub fn name(self) -> &'static str {
        match self {
            Brain::Claude => "claude",
        }
    }

    /// Tên bộ não ghi trong RUN json. Rỗng (bản ghi trước G12) = Claude.
    pub fn from_record(s: &str) -> Brain {
        serde_json::from_value(serde_json::Value::String(s.into())).unwrap_or_default()
    }

    /// Biến môi trường ghi đè file chạy (test dùng bản giả).
    pub fn bin_env(self) -> &'static str {
        match self {
            Brain::Claude => "VO_CLAUDE_BIN",
        }
    }

    /// File chạy theo `vo.toml`.
    pub fn bin(self, cfg: &Config) -> &str {
        match self {
            Brain::Claude => &cfg.claude.bin,
        }
    }

    /// Gợi ý khi không tìm thấy file chạy.
    pub fn install_hint(self) -> &'static str {
        match self {
            Brain::Claude => "Cài Claude Code (bản native) hoặc sửa [claude] bin trong vo.toml",
        }
    }

    pub fn timeout(self, cfg: &Config) -> Duration {
        match self {
            Brain::Claude => Duration::from_secs(cfg.claude.timeout_minutes as u64 * 60),
        }
    }

    /// Tham số dòng lệnh (prompt đi qua stdin). DEC-0015.
    pub fn args(self, inv: &Invocation) -> Vec<String> {
        match self {
            Brain::Claude => {
                let mut a: Vec<String> = vec![
                    "-p".into(),
                    "--output-format".into(),
                    "stream-json".into(),
                    "--verbose".into(),
                    "--max-turns".into(),
                    inv.cfg.claude.max_turns.to_string(),
                    "--tools".into(),
                    inv.cfg.claude.tools.join(","),
                    "--allowedTools".into(),
                    inv.agent.allowed_tools.join(","),
                    "--permission-mode".into(),
                    "dontAsk".into(),
                    "--strict-mcp-config".into(),
                    "--append-system-prompt-file".into(),
                    inv.profile.to_string_lossy().into_owned(),
                ];
                if !inv.agent.model.is_empty() {
                    a.extend(["--model".to_string(), inv.agent.model.clone()]);
                }
                a
            }
        }
    }

    /// Gắn MCP server của lần chạy (`config`: file `.mcp.json`) và cho phép thêm các công cụ `tools` của nó. DEC-0033.
    pub fn attach_mcp(self, args: &mut Vec<String>, config: &Path, tools: &[String]) {
        match self {
            Brain::Claude => {
                if let Some(i) = args.iter().position(|x| x == "--allowedTools").map(|i| i + 1) {
                    let mut all: Vec<&str> = args[i].split(',').filter(|s| !s.is_empty()).collect();
                    all.extend(tools.iter().map(String::as_str));
                    args[i] = all.join(",");
                }
                args.extend(["--mcp-config".to_string(), config.to_string_lossy().into_owned()]);
            }
        }
    }

    /// Stream có dòng kết quả cuối (lần chạy kết thúc bình thường, không bị dừng giữa chừng).
    pub fn has_result(self, stream: &str) -> bool {
        match self {
            Brain::Claude => stream.lines().any(|l| l.contains("\"type\":\"result\"")),
        }
    }

    /// Kết quả lần chạy từ toàn bộ stream. Không có dòng kết quả: token cộng từ từng tin nhắn, để ngân sách vẫn bị trừ.
    pub fn parse_stream(self, stream: &str) -> RunResult {
        match self {
            Brain::Claude => {
                let mut r = crate::claude_output::parse_stream(stream);
                if !self.has_result(stream) {
                    let u = self.usage_total(stream);
                    (r.input_tokens, r.cache_creation_tokens, r.cache_read_tokens, r.output_tokens) = (u[0], u[1], u[2], u[3]);
                }
                r
            }
        }
    }

    /// Các dòng hiển thị trên màn Live từ 1 dòng stream.
    pub fn describe(self, line: &str, t: u64, root: &str) -> Vec<LiveEvent> {
        match self {
            Brain::Claude => crate::live::describe(line, t, root),
        }
    }

    /// Token của 1 tin nhắn: (mã tin nhắn, [vào, ghi cache, đọc cache, ra]).
    pub fn usage(self, line: &str) -> Option<(String, [u64; 4])> {
        match self {
            Brain::Claude => crate::live::usage(line),
        }
    }

    pub fn usage_total(self, stream: &str) -> [u64; 4] {
        match self {
            Brain::Claude => crate::live::usage_total(stream),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_record() {
        assert_eq!(Brain::default(), Brain::Claude);
        assert_eq!(Brain::from_record(""), Brain::Claude);
        assert_eq!(Brain::from_record("claude"), Brain::Claude);
        assert_eq!(serde_json::to_value(Brain::Claude).unwrap(), "claude");
    }

    #[test]
    fn agent_brain_from_toml() {
        let base = "enabled = true\nweekly_tokens = 1\nallowed_tools = []\nwrite = []\n";
        let a: AgentCfg = toml::from_str(base).unwrap();
        assert_eq!(a.brain, Brain::Claude);
        let a: AgentCfg = toml::from_str(&format!("{base}brain = \"claude\"\n")).unwrap();
        assert_eq!(a.brain, Brain::Claude);
        assert!(toml::from_str::<AgentCfg>(&format!("{base}brain = \"gpt\"\n")).is_err());
    }

    #[test]
    fn attach_mcp_extends_allowed_tools() {
        let mut a: Vec<String> = ["-p", "--allowedTools", "Read,Write", "--model", "x"].iter().map(|s| s.to_string()).collect();
        Brain::Claude.attach_mcp(&mut a, Path::new("m.json"), &["mcp__vo__room_read".into()]);
        assert_eq!(a[2], "Read,Write,mcp__vo__room_read");
        assert_eq!(&a[a.len() - 2..], ["--mcp-config", "m.json"]);
    }

    #[test]
    fn partial_stream_counts_tokens() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/claude-output/03-stream-write.jsonl")).unwrap();
        let cut: String = text.lines().filter(|l| !l.contains("\"type\":\"result\"")).map(|l| format!("{l}\n")).collect();
        assert!(!Brain::Claude.has_result(&cut));
        let r = Brain::Claude.parse_stream(&cut);
        assert!(r.output_tokens > 0 || r.cache_creation_tokens > 0, "{r:?}");
    }
}
