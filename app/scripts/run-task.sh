#!/usr/bin/env bash
# G1.5: chạy 1 lệnh của công ty bằng `claude -p`, đúng như Runner (Rust) sẽ làm ở G5.
# Dùng trong Git Bash, từ bất kỳ đâu:
#   app/scripts/run-task.sh plan   REQ-0001
#   app/scripts/run-task.sh work   T-0002
#   app/scripts/run-task.sh review T-0002
# Prompt lấy từ office/.claude/commands/<lệnh>.md (DEC-0013).
# Biến môi trường VO_CLAUDE_BIN: đường dẫn tới claude (hoặc fake-claude khi test).

set -u
export MSYS_NO_PATHCONV=1

if [ $# -ne 2 ]; then
  echo "Cách dùng: $0 <plan|work|review> <ID>"; exit 2
fi
CMD="$1"; ARG="$2"
CLAUDE="${VO_CLAUDE_BIN:-claude}"
OFFICE="$(cd "$(dirname "$0")/../../office" && pwd)"
CMD_FILE="$OFFICE/.claude/commands/$CMD.md"
[ -f "$CMD_FILE" ] || { echo "Không có lệnh: $CMD_FILE"; exit 2; }

# Bỏ frontmatter (giữa 2 dòng --- đầu tiên), thay $ARGUMENTS
PROMPT="$(awk 'n<2 && /^---\r?$/ {n++; next} n>=2 {print}' "$CMD_FILE")"
PROMPT="${PROMPT//\$ARGUMENTS/$ARG}"
RUN_ID="RUN-$(date +%Y%m%d-%H%M%S)"
PROMPT="$PROMPT

Mã lần chạy: $RUN_ID"

MONTH_DIR="$OFFICE/runs/$(date +%Y-%m)"
mkdir -p "$MONTH_DIR"
LOG="$MONTH_DIR/$RUN_ID.log"

echo "▶ $RUN_ID · /$CMD $ARG"
cd "$OFFICE"
START=$(date +%s)
"$CLAUDE" -p "$PROMPT" \
  --output-format stream-json --verbose \
  --max-turns 30 \
  --tools "Read,Glob,Grep,Write,Edit,Bash" \
  --allowedTools "Read,Glob,Grep,Write,Edit,Bash(date:*),Bash(wc:*),Bash(grep:*)" \
  --permission-mode dontAsk \
  --strict-mcp-config \
  < /dev/null > "$LOG"
CODE=$?
echo "■ exit=$CODE · $(( $(date +%s) - START ))s · log: ${LOG#$OFFICE/}"

# Tóm tắt dòng kết quả cuối cùng (type=result), nếu có
grep '"type":"result"' "$LOG" | tail -n 1 | node -e '
let s="";process.stdin.on("data",d=>s+=d).on("end",()=>{
  if(!s.trim()){console.log("(không thấy dòng result trong log)");return;}
  const r=JSON.parse(s), u=r.usage||{};
  console.log("  lượt:", r.num_turns, "· input:", u.input_tokens, "· cache đọc:", u.cache_read_input_tokens,
              "· cache ghi:", u.cache_creation_input_tokens, "· output:", u.output_tokens,
              "· $ quy đổi:", r.total_cost_usd);
  console.log("  tóm tắt:", (r.result||"").slice(0,300));
});'
echo
echo "Kiểm tra agent đã sửa gì:  cd office && git status && git diff"
