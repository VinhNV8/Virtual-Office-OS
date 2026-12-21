#!/usr/bin/env bash
# G0.3 + G0.4: ghi lại output THẬT của `claude -p` để viết parser (không đoán format).
# Chạy trong Git Bash, sau khi đã cài Claude Code CLI và đăng nhập:
#   app/scripts/capture-claude-output.sh
# Tốn rất ít quota (vài lệnh ngắn). Chạy trong thư mục tạm, không đụng tới office/.

set -u
export MSYS_NO_PATHCONV=1

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$HERE/../tests/fixtures/claude-output"
CLAUDE="${VO_CLAUDE_BIN:-claude}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"

WORK="$(mktemp -d)"
cd "$WORK"
printf 'dong 1\ndong 2\ndong 3\n' > note.txt

echo "== Phiên bản"
"$CLAUDE" --version | tee "$OUT/version.txt"

echo "== Kiểm tra flag (G0.4)"
"$CLAUDE" --help > "$OUT/help.txt" 2>&1
for flag in --print --output-format --verbose --append-system-prompt --allowedTools --disallowedTools \
            --max-turns --permission-mode --model --resume; do
  if grep -q -- "$flag" "$OUT/help.txt"; then echo "  OK    $flag"; else echo "  THIẾU $flag"; fi
done | tee "$OUT/flags.txt"

run() { # run <tên file> <args...>
  local name="$1"; shift
  echo "== $name"
  "$CLAUDE" "$@" > "$OUT/$name" 2> "$OUT/$name.stderr"
  echo "exit=$?" | tee "$OUT/$name.exit"
}

# 1. JSON đơn giản: xem cấu trúc kết quả cuối (usage, total_cost_usd, session_id, num_turns...)
run 01-json-simple.json -p "Trả lời đúng 1 chữ: OK" --output-format json

# 2. Stream có dùng tool đọc file
run 02-stream-read.jsonl -p "Đọc note.txt và cho biết có mấy dòng. Trả lời 1 câu." \
  --output-format stream-json --verbose --allowedTools "Read" --max-turns 5

# 3. Stream có ghi file
run 03-stream-write.jsonl -p "Tạo file hello.txt với nội dung: xin chào" \
  --output-format stream-json --verbose --allowedTools "Write" --max-turns 5

# 4. Tool không được phép: xem output khi bị từ chối quyền
run 04-stream-denied.jsonl -p "Dùng Bash chạy lệnh: ls" \
  --output-format stream-json --verbose --allowedTools "Read" --max-turns 3

# 5. Hết số lượt: xem output khi chạm --max-turns
run 05-stream-maxturns.jsonl -p "Đọc note.txt, sau đó tạo 5 file a1.txt đến a5.txt, mỗi file 1 lần gọi tool." \
  --output-format stream-json --verbose --allowedTools "Read,Write" --max-turns 1

echo
echo "Xong. File mẫu ở: $OUT"
echo "Thư mục tạm (có thể xoá): $WORK"
