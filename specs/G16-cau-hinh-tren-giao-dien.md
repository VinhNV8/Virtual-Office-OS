# G16 · Cấu hình trên giao diện

> Trạng thái: **CEO đã duyệt hướng làm** (22/12/2026, trong phiên Claude Code). **Đợt 1 đang làm** trên nhánh `g16-cau-hinh-ui`, chưa merge, chưa đóng gói.
> Lý do: mọi thiết lập phải sửa tay trong `office/vo.toml`. Sửa tay lúc có agent đang chạy thì bộ kiểm tra phạm vi ghi (`guard.rs`) đổ lỗi cho agent và hoàn tác cả lần chạy. Việc này đã xảy ra ngày 22/12/2026 (RUN-20261222-122704, office 260315d).
> Chưa có DEC. Ghi DEC khi CEO nghiệm thu Đợt 1.

---

## 1. Ý chính

- **`vo.toml` vẫn là nơi lưu duy nhất.** Trang Cài đặt chỉ là công cụ sửa file này. Không thêm cơ sở dữ liệu, không thêm file cấu hình thứ hai. Git vẫn giữ lịch sử, xem khác biệt và quay lại được.
- **Sửa trên web an toàn cả khi agent đang chạy.** Mọi lần lưu đi qua `AppState::apply()`, như các nút khác của CEO. Hàm này báo cho các lần chạy đang diễn ra rằng file do CEO sửa, nên guard không đổ lỗi cho agent.
- **Giữ nguyên ghi chú trong `vo.toml`.** Ghi bằng `toml_edit` và chỉ thay đúng các khoá đã đổi. Các dòng ghi chú tiếng Việt, thứ tự khoá và cách viết số (`2_000_000`) của khoá không đổi vẫn như cũ.
- **Sai thì không ghi.** Kiểm tra từng ô, rồi đọc thử cả file mới bằng `Config::parse`. Có lỗi thì không ghi gì và báo đúng ô bị lỗi.
- **Agent không thấy trang này.** Server chỉ nghe 127.0.0.1, agent không có công cụ HTTP. `vo.toml` vẫn nằm ngoài mọi phạm vi ghi của agent.

## 2. Hiện trạng (đếm ngày 22/12/2026)

### 2.1 Mức A: đã có trong `vo.toml`, chưa sửa được trên web

Khoảng 60 khoá ở 13 mục, 11 vai trò `[agents.*]`, 6 phòng ban `[depts.*]`, 1 repo `[repos.*]`. Server đã tự đọc lại file khi file đổi (`watch` → `AppState::refresh`), nên không phải khởi động lại. Trang Nhân viên (`/agents`) chỉ hiển thị.

### 2.2 Mức B: hằng số trong code, nên chuyển ra cấu hình

| Ở đâu | Cái gì |
|---|---|
| `web/fmt.rs` `agent()`, `dept_label()` | Tên hiển thị và màu của khoảng 20 vai trò/phòng ban. Vai trò mới ra màu xám, tên tự đoán |
| `config.rs` `ROLE_ORDER` | Thứ tự hiện vai trò trên web và trong họp đứng |
| `brain.rs` `is_claude_model` | Danh sách model `haiku\|sonnet\|opus` |
| `dispatcher.rs` `AUTO_START`, `AUTO_GROW_AFTER` | Cách tự tăng giảm số việc chạy cùng lúc |
| `metrics.rs` `WINDOW_DAYS`, `FEW` | Số ngày tính số đo (28), ngưỡng "ít dữ liệu" (3) |
| `office_view.rs` `MAX_DESKS` | Số bàn tối đa mỗi phòng (5) |
| `runner.rs` `HANDOFF_MAX_CHARS`, `DECISIONS_IN_PROFILE`, `TRANSIENT_PATTERNS` | Độ dài bàn giao, số quyết định nạp cho agent, mẫu nhận diện lỗi tạm thời |
| `room.rs` `MAX_TEXT`, `MAX_TITLE` | Giới hạn độ dài tin nhắn trong phòng dự án |
| `repo.rs` `TEST_TAIL_*`, `DIFF_MAX_CHARS` | Độ dài đoạn log test và diff đưa cho agent |

### 2.3 Mức C: vai trò gắn cứng vào quy trình

Quy trình luôn lấy `pm` để lập kế hoạch và `reviewer` để chấm bài: `dispatcher.rs` (dòng 117, 181), `runner.rs` (517, 557, 566, 660, 1150, 1805), `room.rs` (76, 320, 375, 440, 462), `standup.rs`, `report.rs`, `metrics.rs`, `office_view.rs`. Không đổi tên hay thay hai vai trò này được.

### 2.4 Giữ cứng (cố ý)

- Trạng thái task, REQ, dự án, đề xuất (`model.rs` `str_enum!`): đây là định dạng dữ liệu của file, đổi là đọc sai file cũ.
- `guard::NEVER` (file agent không bao giờ được ghi), `model::LOG_ACTORS`, tên công cụ MCP, đường dẫn thư mục.
- `[office] timezone` và `[reports] ai_comment`: hiện chưa được dùng ở đâu (app dùng giờ của máy, báo cáo do Rust viết). Không đưa lên web cho tới khi có tác dụng.

## 3. Trang Cài đặt (`/settings`)

Mục mới trên thanh bên, nhóm **Hệ thống** → **Cài đặt**. Các tab:

| Tab | Nội dung | Đợt |
|---|---|---|
| Chung | `[office]`, `[claude]`, `[budget]`, `[dispatcher]`, `[reports]`, `[backup]`, `[git]` | 1 |
| Mô-đun | `[room]`, `[autonomy]`, `[office_view]`, `[checks]`, `[codex]`, `[antigravity]` | 1 |
| Lịch sử | Các lần sửa `vo.toml` (git), xem khác biệt, khôi phục | 1 |
| Vai trò | Thêm/sửa/xoá `[agents.*]`, sửa `agents/roles/*.md`, tên hiển thị, màu, thứ tự | 2 |
| Phòng ban | Thêm/sửa/xoá `[depts.*]`, sửa `agents/depts/*.md` | 2 |
| Repo | Thêm/sửa/xoá `[repos.*]`, nút Kiểm tra (các bước của `vo doctor`) | 3 |
| Luật & tài liệu | `agents/kiem-tra.toml`, `company/*.md`, `knowledge/*.md` | 3 |

## 4. Đợt 1 (chi tiết)

### 4.1 Bảng mô tả khoá (`src/settings.rs`)

Mỗi khoá trên web có 1 dòng trong `const FIELDS: &[Field]`:

- `section`, `key`: vị trí trong `vo.toml`.
- `label`, `help`: chữ hiện trên form (tiếng Việt).
- `kind`: `Bool`, `Int { min, max }`, `Text { empty_ok }`, `Time { empty_ok }` (`HH:MM`), `Weekday` (`Mon`…`Sun`), `Choice(&[..])`, `StrList` (cách nhau dấu phẩy), `IntList { min, max }`, `Workers` (`auto` hoặc 1–64).
- `get: fn(&Config) -> String`: giá trị đang có hiệu lực (kể cả khi khoá không có trong file mà lấy mặc định).
- `restart`: khoá chỉ được đọc lúc khởi động. Đợt 1 chỉ có `[backup] include_raw_logs` (quyết định `.gitignore` lúc `vo serve` mở, `main.rs` `ignore_raw_logs`).

Form chỉ có ô cho khoá trong bảng. Khoá không có trong bảng (vai trò, phòng ban, repo, khoá lạ) giữ nguyên.

### 4.2 Lưu

1. Form gửi kèm `base` = mã băm nội dung `vo.toml` lúc mở trang. Lúc lưu mà file đã khác (sửa tay, tab khác vừa lưu) thì từ chối: "vo.toml vừa đổi. Tải lại trang rồi sửa lại." Không ghi đè thay đổi của người khác.
2. Kiểm tra từng ô theo `kind`. Ô checkbox không gửi lên = `false`.
3. So với giá trị đang có hiệu lực (`get`). Không đổi gì thì báo "Không có gì thay đổi", không commit.
4. Sửa văn bản bằng `toml_edit::DocumentMut`. Khoá đã có: thay giá trị, giữ ghi chú cuối dòng. Khoá chưa có: thêm vào cuối mục. Mục chưa có: thêm mục mới ở cuối file.
5. Đọc thử cả file mới bằng `Config::parse`. Lỗi thì không ghi.
6. Ghi qua `AppState::apply("", …)` → `Ceo::save_config`: ghi file, commit git `office/` với dòng đầu `CEO sửa cài đặt: <khoá>, …` và thân là từng dòng `<mục>.<khoá>: <cũ> → <mới>`, dựng lại index, đánh thức Dispatcher.
7. Báo: "Đã lưu N thay đổi. Lần chạy đang diễn ra vẫn dùng cài đặt cũ, lần sau dùng cài đặt mới." Có khoá `restart` thì thêm "Cần mở lại `vo serve` để áp dụng: …".

Không ghi DEC cho mỗi lần sửa: commit git đã là bản ghi. Ô **Ghi chú** (tuỳ chọn) được thêm vào thân commit.

### 4.3 Lịch sử và khôi phục

- `git log -n 30 -- vo.toml`: mã, giờ, người, dòng đầu commit. Bấm 1 dòng thì hiện khác biệt (`git show <mã> -- vo.toml`).
- Nút **Khôi phục bản này**: lấy `vo.toml` ở commit đó (`git show <mã>:vo.toml`), đọc thử, rồi lưu như 4.2 bước 6 với dòng đầu `CEO khôi phục cài đặt về bản <mã>`. Là commit mới, không viết lại lịch sử, nên khôi phục nhầm thì khôi phục lại được.
- Mã commit chỉ nhận chữ số hex (4–40 ký tự).
- `office/` không phải git repo thì tab Lịch sử báo "chưa có lịch sử".

### 4.4 Test

- `settings.rs` (đơn vị): đổi 1 khoá giữ nguyên ghi chú các dòng khác; khoá có ghi chú cuối dòng vẫn giữ ghi chú; thêm mục thiếu; ô sai (`workers = 0`, `daily_at = 25:00`, số âm) báo đúng ô và không đổi văn bản; không đổi gì thì không có thay đổi.
- `tests/settings.rs` (web): trang `/settings` mở được cả 3 tab; lưu 1 khoá → file đổi, có commit, cấu hình đã nạp lại; `base` cũ → từ chối; POST không có `Origin` → 403; khôi phục về bản trước → nội dung file như bản đó.

## 5. Đợt 2–4 (phác)

- **Đợt 2. Vai trò, phòng ban.** Form cho `[agents.<tên>]` (model, `brain`, `fallback`, ngân sách tuần, công cụ dạng tích chọn, phạm vi ghi kèm ô thử đường dẫn) và sửa file prompt. Thêm `[agents.<tên>] label`, `color`, `order` (và tương tự cho `[depts.*]`), thay bảng cứng ở `fmt.rs` và `ROLE_ORDER`. Xoá vai trò còn task chưa xong thì chặn. Sửa prompt đi cùng quy trình đề xuất sửa prompt của G15 bước C: CEO sửa trực tiếp được, agent thì vẫn qua hộp Đề xuất.
- **Đợt 3. Repo, luật máy, tài liệu.** Form `[repos.*]` với nút Kiểm tra. Trình sửa văn bản cho `agents/kiem-tra.toml`, `company/*.md`, `knowledge/*.md`, kiểm tra cú pháp trước khi ghi.
- **Đợt 4. Hằng số và quy trình.** Đưa các hằng số mục 2.2 ra `[limits]`, mặc định bằng đúng số hiện tại. Thêm `[workflow] planner = "pm"`, `reviewer = "reviewer"` cho mục 2.3. Đây là phần động vào nhiều chỗ và nhiều test nhất.

## 6. Không làm

- Không thêm đăng nhập, phân quyền. Server chỉ nghe 127.0.0.1 và đã chặn yêu cầu từ trang khác (`same_origin`).
- Không cho agent đề xuất sửa `vo.toml` qua trang này. Thay đổi do agent đề xuất vẫn đi qua hộp Đề xuất.
- Không sửa trạng thái, tên trường frontmatter (mục 2.4).

## 7. Tiến độ

- 22/12/2026: viết spec, bắt đầu Đợt 1 trên nhánh `g16-cau-hinh-ui`.
- 22/12/2026: **Đợt 1 xong**, merge vào main aba6546, đóng gói `bin/vo.exe` lúc 16:29 (bản cũ giữ ở `bin/vo.exe.truoc-G16`). Server đang chạy vẫn là bản cũ cho tới khi mở lại. Gồm `src/settings.rs` (bảng 53 khoá, kiểm tra ô, sửa bằng `toml_edit`), `Ceo::save_config`, `git::file_log`/`show_file`/`show_diff`, `src/web/settings.rs`, `templates/settings.html`, mục **Hệ thống → Cài đặt** trên thanh bên. Test: 7 test đơn vị trong `settings.rs`, 5 test web trong `tests/settings.rs`; cả bộ test qua. Đã thử bảng khoá với `office/vo.toml` thật: mở form rồi lưu không đổi gì = 0 thay đổi. Chưa xem giao diện trên trình duyệt.
- Mâu thuẫn cần CEO chốt: PLAN.md mục 9 ghi "Sửa prompt trực tiếp trên UI" là ngoài phạm vi. Đợt 2 làm việc này.
