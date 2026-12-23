//! Bộ não (G12): CLI headless mà Runner gọi để chạy 1 lần làm việc của agent.
//! Mọi chỗ phụ thuộc vào 1 CLI cụ thể (tham số, cách đọc kết quả, dòng Live, token) đi qua [`Brain`].
//! Claude (`claude -p`, G12.1), Codex (`codex exec`, G12.2), Antigravity (`agy -p`, G12.3).

use crate::claude_output::RunResult;
use crate::config::{AgentCfg, Config};
use crate::live::LiveEvent;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

/// Bộ não của 1 vai trò: `[agents.<vai trò>] brain = "claude"` trong `vo.toml`. Thiếu = Claude.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Brain {
    #[default]
    Claude,
    Codex,
    Antigravity,
}

/// Đầu vào để dựng tham số dòng lệnh của 1 lần chạy.
pub struct Invocation<'a> {
    pub cfg: &'a Config,
    pub agent: &'a AgentCfg,
    /// Hồ sơ nhân viên (đường dẫn tuyệt đối), nạp làm system prompt bổ sung
    pub profile: &'a Path,
}

/// Tên model của Claude (vai trò chuyển sang bộ não khác mà chưa sửa `model`).
fn claude_model(m: &str) -> bool {
    matches!(m, "haiku" | "sonnet" | "opus") || m.starts_with("claude")
}

/// Công cụ ghi của Claude: vai trò không có công cụ nào trong số này thì Codex chạy `read-only`.
const WRITE_TOOLS: [&str; 4] = ["Write", "Edit", "NotebookEdit", "Bash"];

/// Câu lỗi là hết lượt gói / bị giới hạn tốc độ (Codex, Antigravity: tài liệu chưa nêu nguyên văn, đoán theo từ khoá).
pub fn is_limit(msg: &str) -> bool {
    let m = msg.to_lowercase();
    ["usage limit", "rate limit", "rate_limit", "hit your limit", "too many requests", "429", "quota", "resource_exhausted"].iter().any(|k| m.contains(k))
}

impl Brain {
    pub fn name(self) -> &'static str {
        match self {
            Brain::Claude => "claude",
            Brain::Codex => "codex",
            Brain::Antigravity => "antigravity",
        }
    }

    /// Tên hiển thị (câu báo hết lượt gói, trang lần chạy).
    pub fn label(self) -> &'static str {
        match self {
            Brain::Claude => "Claude",
            Brain::Codex => "Codex",
            Brain::Antigravity => "Antigravity",
        }
    }

    /// Tên bộ não ghi trong RUN json. Rỗng (bản ghi trước G12) = Claude.
    pub fn from_record(s: &str) -> Brain {
        serde_json::from_value(serde_json::Value::String(s.into())).unwrap_or_default()
    }

    /// Gắn được phòng dự án (MCP `vo mcp`). Codex: khi bật `[codex] room` (G12.5). Antigravity: chưa (agy không có cách
    /// gắn MCP riêng cho từng lần chạy, chỉ có file cấu hình chung của workspace hoặc của máy: PLAN.md G12.5).
    pub fn supports_room(self, cfg: &Config) -> bool {
        match self {
            Brain::Claude => true,
            Brain::Codex => cfg.codex.room,
            Brain::Antigravity => false,
        }
    }

    /// Câu giải thích khi bộ não không nhận lượt `/reply` ([`Brain::supports_room`] = false).
    pub fn no_room_hint(self) -> &'static str {
        match self {
            Brain::Codex => "bật `[codex] room = true` trong vo.toml sau khi đã thử với codex thật",
            _ => "chưa hỗ trợ (G12.5)",
        }
    }

    /// Biến môi trường ghi đè file chạy (test dùng bản giả).
    pub fn bin_env(self) -> &'static str {
        match self {
            Brain::Claude => "VO_CLAUDE_BIN",
            Brain::Codex => "VO_CODEX_BIN",
            Brain::Antigravity => "VO_AGY_BIN",
        }
    }

    /// File chạy theo `vo.toml`.
    pub fn bin(self, cfg: &Config) -> &str {
        match self {
            Brain::Claude => &cfg.claude.bin,
            Brain::Codex => &cfg.codex.bin,
            Brain::Antigravity => &cfg.antigravity.bin,
        }
    }

    /// Gợi ý khi không tìm thấy file chạy.
    pub fn install_hint(self) -> &'static str {
        match self {
            Brain::Claude => "Cài Claude Code (bản native) hoặc sửa [claude] bin trong vo.toml",
            Brain::Codex => "Cài Codex CLI (`npm i -g @openai/codex`) rồi chạy `codex login` 1 lần, hoặc sửa [codex] bin trong vo.toml",
            Brain::Antigravity => "Cài Antigravity CLI (PowerShell: `irm https://antigravity.google/cli/install.ps1 | iex`) rồi chạy `agy` 1 lần để đăng nhập, hoặc sửa [antigravity] bin trong vo.toml",
        }
    }

    pub fn timeout(self, cfg: &Config) -> Duration {
        let m = match self {
            Brain::Claude => cfg.claude.timeout_minutes,
            Brain::Codex => cfg.codex.timeout_minutes,
            Brain::Antigravity => cfg.antigravity.timeout_minutes,
        };
        Duration::from_secs(m as u64 * 60)
    }

    /// Nội dung gửi qua stdin. Claude nạp hồ sơ bằng `--append-system-prompt-file` và tự đọc `CLAUDE.md` của office/.
    /// Codex, Antigravity không có cờ system prompt và chỉ tự đọc `AGENTS.md`/`GEMINI.md`: ghép `CLAUDE.md` + hồ sơ
    /// vào đầu prompt. Antigravity đọc stdin dạng `--input-format stream-json`: 1 dòng `{"event":"user",…}`.
    pub fn full_prompt(self, root: &Path, prompt: String, profile: &str) -> String {
        if self == Brain::Claude {
            return prompt;
        }
        let rules = std::fs::read_to_string(root.join("CLAUDE.md")).unwrap_or_default();
        let rules = rules.trim_start_matches('\u{feff}').trim();
        let mut s = String::new();
        if !rules.is_empty() {
            s += &format!("# Quy ước của công ty (CLAUDE.md)\n\n{rules}\n\n---\n\n");
        }
        s += &format!("# Hồ sơ nhân viên của lần chạy này\n\n{}\n\n---\n\n# Việc cần làm\n\n{prompt}", profile.trim());
        match self {
            Brain::Antigravity => serde_json::json!({"event": "user", "message": {"content": s}}).to_string() + "\n",
            _ => s,
        }
    }

    /// Model truyền cho CLI theo `model` của vai trò (`None` = model mặc định của CLI).
    /// Codex, Antigravity bỏ qua tên model của Claude (vai trò đổi bộ não mà chưa sửa `model`).
    pub fn cli_model(self, a: &AgentCfg) -> Option<String> {
        (!a.model.is_empty() && (self == Brain::Claude || !claude_model(&a.model))).then(|| a.model.clone())
    }

    /// G11 1.6: model CLI báo đã dùng, đọc từ dòng khởi động của stream (Claude `system/init`, Antigravity `init`).
    /// Codex không báo model trong stream: `None`.
    pub fn stream_model(self, stream: &str) -> Option<String> {
        let mut lines = stream.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok());
        let m = match self {
            Brain::Claude => lines.find(|v| v["type"] == "system" && v["subtype"] == "init").and_then(|v| v["model"].as_str().map(String::from)),
            Brain::Antigravity => lines.find(|v| v["event"] == "init").and_then(|v| v["init"]["model"].as_str().map(String::from)),
            Brain::Codex => None,
        };
        m.filter(|m| !m.trim().is_empty())
    }

    /// Tham số dòng lệnh (prompt đi qua stdin). Claude: DEC-0015. Codex: DEC-0038. Antigravity: DEC-0042.
    /// G17 Đợt 2: cờ để CLI in chữ ra dần (dòng `stream_event`). Chỉ Claude có; Codex và Antigravity không.
    pub fn partial_flag(self) -> Option<&'static str> {
        matches!(self, Brain::Claude).then_some("--include-partial-messages")
    }

    pub fn args(self, inv: &Invocation) -> Vec<String> {
        let a = inv.agent;
        let model = self.cli_model(a);
        match self {
            Brain::Claude => {
                let mut v: Vec<String> = vec![
                    "-p".into(),
                    "--output-format".into(),
                    "stream-json".into(),
                    "--verbose".into(),
                    "--max-turns".into(),
                    inv.cfg.claude.max_turns.to_string(),
                    "--tools".into(),
                    inv.cfg.claude.tools.join(","),
                    "--allowedTools".into(),
                    a.allowed_tools.join(","),
                    "--permission-mode".into(),
                    "dontAsk".into(),
                    "--strict-mcp-config".into(),
                    "--append-system-prompt-file".into(),
                    inv.profile.to_string_lossy().into_owned(),
                ];
                if let Some(m) = model {
                    v.extend(["--model".to_string(), m]);
                }
                v
            }
            Brain::Codex => {
                // Không có danh sách công cụ như --allowedTools: chỉ chọn mức sandbox. Phạm vi ghi do guard.rs kiểm sau lần chạy
                let writes = a.allowed_tools.iter().any(|t| WRITE_TOOLS.iter().any(|w| t == w || t.starts_with(&format!("{w}("))));
                let sandbox = if writes { inv.cfg.codex.sandbox.clone() } else { "read-only".into() };
                let mut v: Vec<String> = ["exec", "--json", "--sandbox", &sandbox, "--skip-git-repo-check", "-c", "approval_policy=\"never\""].iter().map(|s| s.to_string()).collect();
                if let Some(m) = model {
                    v.extend(["-c".to_string(), format!("model={m:?}")]);
                }
                v.push("-".into()); // prompt từ stdin
                v
            }
            Brain::Antigravity => {
                // Prompt qua stdin (stream-json). Prompt ở cờ -p bị bỏ qua trong chế độ này: chỉ để vào chế độ headless.
                // Không có --allowedTools: `--mode` (mặc định accept-edits) cho sửa file; lệnh cần duyệt bị bỏ qua (stderr)
                let mut v: Vec<String> = ["-p", "(prompt qua stdin)", "--input-format", "stream-json", "--output-format", "stream-json", "--mode", &inv.cfg.antigravity.mode]
                    .iter()
                    .map(|s| s.to_string())
                    .collect();
                if let Some(m) = model {
                    v.extend(["--model".to_string(), m]);
                }
                v
            }
        }
    }

    /// Gắn MCP server của lần chạy và cho phép thêm các công cụ `tools` của nó (tên đầy đủ `mcp__vo__…`). DEC-0033.
    /// `config`: file `.mcp.json` đã ghi; `server`: nội dung của file đó ([`crate::mcp::config_json`]).
    /// Chỉ gọi khi [`Brain::supports_room`].
    pub fn attach_mcp(self, args: &mut Vec<String>, config: &Path, server: &serde_json::Value, tools: &[String]) {
        match self {
            Brain::Claude => {
                if let Some(i) = args.iter().position(|x| x == "--allowedTools").map(|i| i + 1) {
                    let mut all: Vec<&str> = args[i].split(',').filter(|s| !s.is_empty()).collect();
                    all.extend(tools.iter().map(String::as_str));
                    args[i] = all.join(",");
                }
                args.extend(["--mcp-config".to_string(), config.to_string_lossy().into_owned()]);
            }
            Brain::Codex => {
                // G12.5, DEC-0041: ghi đè cấu hình cho riêng lần chạy (`-c key=value`, giá trị là TOML; chuỗi JSON cũng là
                // chuỗi TOML hợp lệ). `required`: vo mcp không khởi động được thì codex dừng ngay, không làm thiếu phòng
                let s = &server["mcpServers"]["vo"];
                let q = |v: &serde_json::Value| serde_json::to_string(v).unwrap_or_default();
                let names: Vec<serde_json::Value> = tools.iter().map(|t| t.strip_prefix(crate::mcp::TOOL_PREFIX).unwrap_or(t).into()).collect();
                let stdin = args.pop(); // `-` (prompt từ stdin) phải ở cuối
                for kv in [
                    format!("mcp_servers.vo.command={}", q(&s["command"])),
                    format!("mcp_servers.vo.args={}", q(&s["args"])),
                    "mcp_servers.vo.required=true".to_string(),
                    format!("mcp_servers.vo.enabled_tools={}", q(&serde_json::Value::Array(names))),
                ] {
                    args.extend(["-c".to_string(), kv]);
                }
                args.extend(stdin);
            }
            Brain::Antigravity => {}
        }
    }

    /// Stream có dòng kết quả cuối (lần chạy kết thúc bình thường, không bị dừng giữa chừng).
    pub fn has_result(self, stream: &str) -> bool {
        match self {
            Brain::Claude => stream.lines().any(|l| l.contains("\"type\":\"result\"")),
            Brain::Codex => crate::codex_output::has_result(stream),
            Brain::Antigravity => crate::antigravity_output::has_result(stream),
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
            Brain::Codex => crate::codex_output::parse_stream(stream),
            Brain::Antigravity => crate::antigravity_output::parse_stream(stream),
        }
    }

    /// Công cụ bị từ chối mà chỉ báo ở stderr (Antigravity). Claude, Codex: đã có trong stream.
    pub fn denied(self, stderr: &str) -> Vec<String> {
        match self {
            Brain::Antigravity => crate::antigravity_output::denied(stderr),
            _ => vec![],
        }
    }

    /// Các dòng hiển thị trên màn Live từ 1 dòng stream.
    pub fn describe(self, line: &str, t: u64, root: &str) -> Vec<LiveEvent> {
        match self {
            Brain::Claude => crate::live::describe(line, t, root),
            Brain::Codex => crate::codex_output::describe(line, t, root),
            Brain::Antigravity => crate::antigravity_output::describe(line, t, root),
        }
    }

    /// Token đến giờ: (khoá, [vào, ghi cache, đọc cache, ra]). Claude: mỗi tin nhắn. Codex: mỗi lượt.
    /// Antigravity: chỉ có ở dòng `result` cuối (cộng dồn), nên không chặn vượt ngân sách giữa chừng được.
    pub fn usage(self, line: &str) -> Option<(String, [u64; 4])> {
        match self {
            Brain::Claude => crate::live::usage(line),
            Brain::Codex => crate::codex_output::usage(line),
            Brain::Antigravity => crate::antigravity_output::usage(line),
        }
    }

    pub fn usage_total(self, stream: &str) -> [u64; 4] {
        match self {
            Brain::Claude => crate::live::usage_total(stream),
            Brain::Codex => crate::codex_output::usage_total(stream),
            Brain::Antigravity => crate::antigravity_output::usage_total(stream),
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
        assert_eq!(Brain::from_record("codex"), Brain::Codex);
        assert_eq!(serde_json::to_value(Brain::Codex).unwrap(), "codex");
    }

    #[test]
    fn agent_brain_from_toml() {
        let base = "enabled = true\nweekly_tokens = 1\nallowed_tools = []\nwrite = []\n";
        let a: AgentCfg = toml::from_str(base).unwrap();
        assert_eq!(a.brain, Brain::Claude);
        let a: AgentCfg = toml::from_str(&format!("{base}brain = \"codex\"\n")).unwrap();
        assert_eq!(a.brain, Brain::Codex);
        assert!(toml::from_str::<AgentCfg>(&format!("{base}brain = \"gpt\"\n")).is_err());
    }

    fn cfg_with(agent_toml: &str) -> (Config, AgentCfg) {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/office-sample/vo.toml")).unwrap();
        (Config::parse(&text).unwrap(), toml::from_str(agent_toml).unwrap())
    }

    #[test]
    fn model_from_stream_or_config() {
        let claude = "{\"type\":\"system\",\"subtype\":\"init\",\"model\":\"claude-sonnet-4-6\"}\n{\"type\":\"result\"}\n";
        assert_eq!(Brain::Claude.stream_model(claude).as_deref(), Some("claude-sonnet-4-6"));
        assert_eq!(Brain::Claude.stream_model("{\"type\":\"result\"}\nhỏng\n"), None);
        let agy = "{\"event\":\"init\",\"init\":{\"model\":\"gemini-3.1-pro-high\"}}\n";
        assert_eq!(Brain::Antigravity.stream_model(agy).as_deref(), Some("gemini-3.1-pro-high"));
        assert_eq!(Brain::Antigravity.stream_model("{\"event\":\"init\",\"init\":{}}\n"), None);
        assert_eq!(Brain::Codex.stream_model("{\"type\":\"thread.started\",\"thread_id\":\"x\"}\n"), None);

        let base = "enabled = true\nweekly_tokens = 1\nallowed_tools = []\nwrite = []\n";
        let a: AgentCfg = toml::from_str(&format!("{base}model = \"opus\"\n")).unwrap();
        assert_eq!((Brain::Claude.cli_model(&a).as_deref(), Brain::Codex.cli_model(&a)), (Some("opus"), None));
        let a: AgentCfg = toml::from_str(&format!("{base}model = \"gpt-5-codex\"\n")).unwrap();
        assert_eq!(Brain::Codex.cli_model(&a).as_deref(), Some("gpt-5-codex"));
        let a: AgentCfg = toml::from_str(base).unwrap();
        assert_eq!(Brain::Claude.cli_model(&a), None);
    }

    #[test]
    fn partial_flag_only_claude() {
        assert_eq!(Brain::Claude.partial_flag(), Some("--include-partial-messages"));
        assert_eq!(Brain::Codex.partial_flag(), None);
        assert_eq!(Brain::Antigravity.partial_flag(), None);
    }

    #[test]
    fn codex_args() {
        let (cfg, a) = cfg_with("enabled = true\nweekly_tokens = 1\nallowed_tools = [\"Read\", \"Edit\"]\nwrite = []\nmodel = \"gpt-5-codex\"\nbrain = \"codex\"\n");
        let v = Brain::Codex.args(&Invocation { cfg: &cfg, agent: &a, profile: Path::new("p.md") });
        assert_eq!(v[..5], ["exec", "--json", "--sandbox", "workspace-write", "--skip-git-repo-check"]);
        assert!(v.windows(2).any(|w| w == ["-c", "approval_policy=\"never\""]), "{v:?}");
        assert!(v.windows(2).any(|w| w == ["-c", "model=\"gpt-5-codex\""]), "{v:?}");
        assert_eq!(v.last().unwrap(), "-");

        // Chỉ đọc + model của Claude: sandbox read-only, không truyền model
        let (cfg, a) = cfg_with("enabled = true\nweekly_tokens = 1\nallowed_tools = [\"Read\", \"Grep\"]\nwrite = []\nmodel = \"opus\"\nbrain = \"codex\"\n");
        let v = Brain::Codex.args(&Invocation { cfg: &cfg, agent: &a, profile: Path::new("p.md") });
        assert_eq!(v[3], "read-only");
        assert!(!v.iter().any(|x| x.starts_with("model=")), "{v:?}");
    }

    #[test]
    fn codex_attach_mcp_overrides_are_toml() {
        let mut v: Vec<String> = ["exec", "--json", "-"].iter().map(|s| s.to_string()).collect();
        let server = serde_json::json!({"mcpServers": {"vo": {"command": r"C:\Program Files\vo\vo.exe", "args": ["--office", r"D:\office có dấu", "mcp", "--run", "RUN-1"]}}});
        Brain::Codex.attach_mcp(&mut v, Path::new("m.json"), &server, &["mcp__vo__room_read".into(), "mcp__vo__room_post".into()]);
        assert_eq!(v.last().unwrap(), "-", "prompt từ stdin vẫn ở cuối: {v:?}");
        let kv: Vec<&str> = v.windows(2).filter(|w| w[0] == "-c").map(|w| w[1].as_str()).collect();
        assert_eq!(kv.len(), 4, "{v:?}");
        // Mỗi giá trị đọc được bằng TOML như codex đọc
        let doc: toml::Table = kv.iter().map(|s| s.replacen('=', " = ", 1)).collect::<Vec<_>>().join("\n").parse().expect("TOML hợp lệ");
        let vo = &doc["mcp_servers"]["vo"];
        assert_eq!(vo["command"].as_str(), Some(r"C:\Program Files\vo\vo.exe"));
        assert_eq!(vo["args"].as_array().unwrap()[1].as_str(), Some(r"D:\office có dấu"));
        assert_eq!(vo["required"].as_bool(), Some(true));
        assert_eq!(vo["enabled_tools"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect::<Vec<_>>(), ["room_read", "room_post"]);
    }

    #[test]
    fn codex_prompt_carries_rules_and_profile() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("CLAUDE.md"), "\u{feff}# Luật\nĐánh mã T-xxxx.\n").unwrap();
        let p = Brain::Codex.full_prompt(dir.path(), "/work T-0001".into(), "Bạn là coder.");
        assert!(p.starts_with("# Quy ước của công ty (CLAUDE.md)\n\n# Luật"), "{p}");
        let (i, j, k) = (p.find("Đánh mã").unwrap(), p.find("Bạn là coder.").unwrap(), p.find("/work T-0001").unwrap());
        assert!(i < j && j < k);
        assert_eq!(Brain::Claude.full_prompt(dir.path(), "x".into(), "y"), "x");
    }

    #[test]
    fn antigravity_args_and_stdin() {
        let (cfg, a) = cfg_with("enabled = true\nweekly_tokens = 1\nallowed_tools = [\"Read\"]\nwrite = []\nmodel = \"gemini-3.1-pro-high\"\nbrain = \"antigravity\"\n");
        let v = Brain::Antigravity.args(&Invocation { cfg: &cfg, agent: &a, profile: Path::new("p.md") });
        assert_eq!(v[2..8], ["--input-format", "stream-json", "--output-format", "stream-json", "--mode", "accept-edits"]);
        assert_eq!(v[0], "-p");
        assert_eq!(&v[v.len() - 2..], ["--model", "gemini-3.1-pro-high"]);
        assert!(!v.iter().any(|x| x.contains("skip-permissions")), "không bao giờ bỏ qua quyền: {v:?}");

        let dir = tempfile::tempdir().unwrap();
        let s = Brain::Antigravity.full_prompt(dir.path(), "/work T-0001\n\"x\"".into(), "Bạn là coder.");
        assert!(s.ends_with('\n') && s.lines().count() == 1, "đúng 1 dòng JSON: {s}");
        let j: serde_json::Value = serde_json::from_str(s.trim()).unwrap();
        assert_eq!(j["event"], "user");
        assert!(j["message"]["content"].as_str().unwrap().ends_with("# Việc cần làm\n\n/work T-0001\n\"x\""), "{j}");
        assert!(is_limit("RESOURCE_EXHAUSTED: quota") && !is_limit("invalid model selection"));
    }

    #[test]
    fn attach_mcp_extends_allowed_tools() {
        let mut a: Vec<String> = ["-p", "--allowedTools", "Read,Write", "--model", "x"].iter().map(|s| s.to_string()).collect();
        Brain::Claude.attach_mcp(&mut a, Path::new("m.json"), &serde_json::Value::Null, &["mcp__vo__room_read".into()]);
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
