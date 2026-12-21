# Quyết định của CEO

> Chỉ ghi thêm ở cuối file. Không sửa hay xoá mục cũ. Đổi ý thì ghi quyết định mới, nói rõ thay cho DEC nào.
> Nguồn chi tiết: `../PLAN.md` mục 2 và mục 4.

## DEC-0001 · 2026-12-03
- **Quyết định:** Tách riêng `app/` (code Rust) và `office/` (dữ liệu công ty, git riêng).
- **Lý do:** Agent làm việc trong `office/` không bao giờ sửa được code app. Lịch sử git của công ty sạch.

## DEC-0002 · 2026-12-03
- **Quyết định:** Mọi file dữ liệu là Markdown + YAML frontmatter.
- **Lý do:** Người đọc được, Claude viết chuẩn, VS Code hiển thị tốt.

## DEC-0003 · 2026-12-03
- **Quyết định:** File là nguồn sự thật. SQLite chỉ là index, xoá được, dựng lại được.
- **Lý do:** Đúng nguyên tắc "mọi thứ phải ghi file".

## DEC-0004 · 2026-12-03
- **Quyết định:** Chỉ 1 worker chạy tại một thời điểm.
- **Lý do:** Tránh vượt giới hạn gói Claude, tránh 2 agent ghi đè nhau.

## DEC-0005 · 2026-12-03
- **Quyết định:** Web UI là HTML render từ server (askama) + htmx. Không Node/React.
- **Lý do:** 1 file `.exe`, không có bước build frontend.

## DEC-0006 · 2026-12-03
- **Quyết định:** Chỉ Reviewer (agent) hoặc CEO (UI) được đổi task sang `done`.
- **Lý do:** Nguyên tắc "không tự duyệt".

## DEC-0007 · 2026-12-03
- **Quyết định:** Task bị trả lại lần thứ 2 (`attempts` ≥ 2) thì chuyển `blocked`, chờ CEO.
- **Lý do:** Tránh vòng lặp đốt token.

## DEC-0008 · 2026-12-03
- **Quyết định:** Ngân sách khởi điểm: công ty 2.000.000 token/ngày, mỗi agent có ngân sách tuần, mỗi task có `budget_tokens`. Chi tiết trong `company/budget.md` và `vo.toml`.
- **Lý do:** Có giới hạn rõ ràng ngay từ đầu. Chỉnh sau 1–2 tuần chạy thật.

## DEC-0009 · 2026-12-03
- **Quyết định:** Báo cáo ngày/tuần do Rust tổng hợp số liệu. AI chỉ viết nhận xét khi bật `ai_comment`.
- **Lý do:** Tiết kiệm quota.

## DEC-0010 · 2026-12-03
- **Quyết định:** Web UI chỉ nghe ở `127.0.0.1`, không đăng nhập.
- **Lý do:** KISS. Không mở ra mạng ngoài.

## DEC-0011 · 2026-12-03
- **Quyết định:** Phòng ban ở MVP: PM, Engineering, Marketing, Reviewer. Finance, Sales thêm ở G7.
- **Lý do:** Bắt đầu nhỏ.

## DEC-0012 · 2026-12-03
- **Quyết định:** Áp dụng hợp đồng dữ liệu trong PLAN.md mục 4, với 2 điều chỉnh:
  1. **Sinh ID:** agent tự lấy số lớn nhất đang có rồi cộng 1 (thay cho cơ chế `id: NEW`). An toàn vì chỉ có 1 worker. `vo validate` sẽ bắt ID trùng.
  2. **REQ** có thêm trường `deadline` (tuỳ chọn). Task, project, REQ theo mẫu trong `templates/`.
- **Lý do:** Cơ chế `id: NEW` cần Rust để đổi tên file, nên không dùng được ở G1 (chạy tay). Cách mới đơn giản hơn và chạy được ngay.

## DEC-0013 · 2026-12-03
- **Quyết định:** Agent nhận vai trò bằng cách **đọc `agents/<vai-trò>.md` theo lời dặn trong prompt**, không truyền qua `--append-system-prompt`. Prompt của Runner (G5) lấy từ chính `.claude/commands/*.md`.
- **Lý do:** Prompt chạy thử ở G1 và prompt chạy tự động ở G5 là một, nên không có chuyện "chạy tay được, chạy tự động thì sai". Tránh truyền văn bản nhiều dòng qua tham số dòng lệnh trên Windows.

## DEC-0014 · 2026-12-03
- **Quyết định:** Đọc YAML frontmatter bằng crate `serde-saphyr`.
- **Lý do:** `serde_yaml` và `serde_yml` đã ngừng bảo trì. `serde_yaml_ng`, `serde_norway` không cập nhật từ 2024. `serde-saphyr` cập nhật thường xuyên (2.2.0, 12/2026), không panic khi gặp YAML lỗi.

## DEC-0015 · 2026-12-03
- **Quyết định:** Mọi lần gọi `claude -p` cho agent đều dùng: `--tools "Read,Glob,Grep,Write,Edit,Bash"` + `--allowedTools <theo agent>` + `--permission-mode dontAsk` + `--strict-mcp-config` + `--max-turns`.
- **Lý do:** Thử thật với Claude Code 2.1.334 (`app/tests/fixtures/claude-output/04`, `06`): chỉ dùng `--allowedTools` thì agent vẫn thấy 76 tool (WebSearch, đăng artifact, cron, MCP...). Bộ flag mới: agent chỉ thấy 6 tool, không có MCP, mọi thứ ngoài danh sách bị tự từ chối và ghi vào `permission_denials`. Lệnh Bash chỉ đọc (như `ls`) vẫn được phép.

## DEC-0016 · 2026-12-03
- **Quyết định:** Runner xác định kết quả lần chạy dựa vào dòng `result` của stream, **không dựa vào mã thoát**:
  - `is_error: true` + `api_error_status: 429` → `rate_limited` (giờ mở lại nằm trong `result`)
  - `subtype: error_max_turns` → `max_turns`
  - `is_error: false` → `ok`
  - Không có dòng `result` → `error`
- **Lý do:** Mẫu thật cho thấy bị giới hạn gói vẫn trả mã thoát 0 và `subtype: success`. Hết lượt thì mã thoát 1. Mỗi lần gọi tốn sẵn khoảng 16–37K token (system prompt của Claude Code), cần tính vào `budget_tokens`.

## DEC-0017 · 2026-12-03
- **Quyết định:** Duyệt kế hoạch P-001 (REQ-0001, trang giới thiệu công ty): 1 task T-0001 giao Marketing, ngân sách 150.000 token.
- **Lý do:** Dự án chạy thử G1. Phạm vi gọn, tiêu chí kiểm tra được.
