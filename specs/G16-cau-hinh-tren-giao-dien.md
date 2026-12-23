# G16 · Cấu hình trên giao diện

> Trạng thái: **CEO đã duyệt hướng làm** (22/12/2026, trong phiên Claude Code). **Đợt 1 đang chạy** (main aba6546). **Đợt 2 đang chạy** (main ac560c7). **Đợt 3 đang chạy** (main aefa40c). CEO đồng ý Đợt 2 ngày 22/12/2026, tức là bỏ dòng "Sửa prompt trực tiếp trên UI" khỏi danh sách ngoài phạm vi của PLAN.md mục 9.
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

## 4b. Đợt 2 (chi tiết): vai trò, phòng ban

### 4b.1 Khoá mới trong `vo.toml` (đều tuỳ chọn, thiếu = như trước)

| Khoá | Ở | Dùng cho |
|---|---|---|
| `label` | `[agents.*]`, `[depts.*]` | Tên hiển thị trên web. Thiếu = bảng cũ trong `fmt.rs`, rồi tới tên viết hoa chữ đầu |
| `color` | `[agents.*]`, `[depts.*]` | Màu `#RRGGBB`. Thiếu = bảng cũ, rồi tới xám |
| `order` | `[agents.*]`, `[depts.*]` | Thứ tự hiện, số nhỏ đứng trước. Thiếu = thứ tự cũ (`ROLE_ORDER`: pm 10, product 20, …; phòng ban: software 10, …), vai trò lạ xếp cuối theo tên |
| `description` | `[agents.*]`, `[depts.*]` | 1 câu "làm việc gì". PM đọc ở mục Đội hiện có (4b.3) |

- `fmt::agent`, `fmt::dept_label` đọc 1 bảng hiển thị dựng lại mỗi lần `AppState::refresh`. Bảng cứng cũ vẫn giữ làm mặc định, nên `vo.toml` cũ hiện y như trước.
- `ROLE_ORDER` và thứ tự phòng ban cứng trong `pages.rs` thay bằng `Config::role_rank` / `Config::dept_rank`. Các chỗ dùng: trang web, họp đứng (`standup.rs`), số đo (`metrics.rs`).

### 4b.2 Tab Vai trò và tab Phòng ban

- Cột trái: danh sách theo `order`, có chấm màu, dòng tắt thì mờ. Cột phải: form của mục đang chọn.
- **Form vai trò:** bật/tắt, tên hiển thị, mô tả, màu, thứ tự, model (gợi ý haiku/sonnet/opus, ghi được mã đầy đủ), bộ não (`claude`/`codex`/`antigravity`), bộ não dự phòng (trống = không có), ngân sách tuần, `allowed_tools`, `write`, và nội dung `agents/roles/<tên>.md`.
- **Form phòng ban:** bật/tắt, tên hiển thị, mô tả, màu, thứ tự, ngân sách tuần, và nội dung `agents/depts/<tên>.md`.
- **Thử đường dẫn:** ô nhập 1 đường dẫn (tính từ office/), trang báo glob nào trong `write` khớp. `<task>` và `<outputs>` chỉ biết được lúc chạy, nên trang giải thích chúng thay vì thử.
- **Thêm:** tên mới (`[a-z][a-z0-9_-]`, tối đa 31 ký tự, chưa có trong `vo.toml` lẫn thư mục prompt, không trùng `ceo`, `system`, `dispatcher`, `all`). Chọn "sao chép từ" 1 mục có sẵn (lấy cấu hình và prompt của mục đó) hoặc để trống (prompt mẫu theo khung có sẵn). Mục mới luôn **tắt**: CEO đọc lại, bật sau.
- **Xoá:** chặn `pm` và `reviewer` (quy trình cần, mục 2.3). Chặn khi còn task chưa xong (`owner` hoặc `dept` là mục đó). Xoá cả bảng trong `vo.toml` lẫn file prompt, trong 1 commit, khôi phục được ở tab Lịch sử hoặc bằng git.
- **Cảnh báo:** sửa `reviewer.md` thì báo "đổi cách chấm của cả công ty". Vai trò đang có đề xuất sửa prompt chờ đo (G15 bước C, `measure: dang_do`) thì báo: sửa tay lúc này làm số đo lẫn lộn.
- Lưu 1 mục = 1 commit gồm `vo.toml` và file prompt (nếu đổi). Mỗi file có mã băm `base` riêng, file nào vừa đổi thì từ chối như 4.2.

### 4b.3 PM biết đội hiện có

`pm.md` đang ghi cứng danh sách `owner` được phép. Vai trò thêm trên web mà PM không biết thì không bao giờ được giao việc. Vì vậy hồ sơ của PM (lượt lập kế hoạch và lượt trả lời `/reply`) có thêm mục **"Đội hiện có (hệ thống nạp sẵn từ vo.toml)"**: bảng các vai trò thực thi đang bật (trừ `pm`, `reviewer`) và các phòng ban đang bật, kèm tên hiển thị và `description`. Sau khi triển khai, sửa dòng `owner chỉ được là …` trong `office/agents/roles/pm.md` thành "theo mục Đội hiện có" (sửa qua chính trang Vai trò, lúc không có lần chạy nào). Đã làm ngày 23/12/2026 (mục 7).

### 4b.4 Test

- Đơn vị (`settings.rs`): sửa 1 khoá của `[agents.x]` giữ ghi chú; ô tuỳ chọn để trống thì xoá khoá; thêm mục sao chép từ mục khác (luôn tắt, nằm ngay sau các mục cùng loại); xoá mục; tên sai hoặc trùng bị từ chối.
- Web (`tests/settings.rs`): mở 2 tab; lưu vai trò đổi cả `vo.toml` lẫn prompt trong 1 commit; thêm, xoá; xoá `pm` hay vai trò còn việc bị chặn; tên và màu mới hiện trên trang khác; thử đường dẫn.
- Runner: hồ sơ PM có mục Đội hiện có, không có vai trò đang tắt.

## 4c. Đợt 3 (chi tiết): repo, luật máy, tài liệu

CEO đồng ý làm ngày 23/12/2026.

### 4c.1 Tab Repo (`?tab=repo`)

- Dùng chung khung với tab Vai trò: danh sách `[repos.*]` bên trái, form bên phải, thêm, xoá. Repo không có file prompt.
- Các ô: `path` (bắt buộc), `base` (bắt buộc), `test`, `test_timeout_minutes` (1–1440), `allowed_tools`, `remote`, `approve` (`merge`, `pr`, `branch`, trống = tự chọn).
- **Thêm:** nhập tên, `path` và có thể sao chép từ repo khác. Repo không có `enabled`, nên repo mới dùng được ngay khi có task ghi `repo: <tên>`.
- **Xoá:** bị chặn khi còn task chưa xong có `repo: <tên>`.
- **Nút Kiểm tra:** chạy các bước repo của `vo doctor` cho repo đó:
  - `path` là git repo;
  - có nhánh `base`;
  - có lệnh `test`;
  - Duyệt code sẽ làm gì;
  - có `gh` không, khi repo duyệt bằng PR.

  Nút này không chạy lệnh test.

### 4c.2 Tab Luật & tài liệu (`?tab=tai-lieu`)

- **Danh sách:** `agents/kiem-tra.toml`, `company/*.md`, `knowledge/*.md`, gồm các file đang có, xếp theo tên.
- **Chọn file:** chỉ nhận đúng 1 file trong danh sách (`?file=knowledge/brand.md`). Đường dẫn khác bị từ chối, nên không ghi ra ngoài 3 chỗ này được.
- **Trình sửa:**
  - Gồm 1 ô văn bản, ô ghi chú và 5 commit gần nhất của file.
  - Lưu bằng `Ceo::save_files`, có kiểm tra base hash, thành 1 commit "CEO sửa <file>".
  - Sửa lúc agent đang chạy vẫn an toàn.
- **Kiểm tra trước khi ghi:** có lỗi thì không ghi gì và liệt kê lỗi.
  - `kiem-tra.toml` phải qua đúng các kiểm tra của `checks::load`: đọc được TOML, `ma` đúng dạng và không trùng, `loai` đúng, `co_file` có `duong_dan`. Ngoài ra `vai_tro` và `phong` phải có trong `vo.toml`. Bình thường luật lỗi chỉ bị bỏ qua mà không ai biết; ở đây thì bị từ chối.
  - File `.md` không được trống và không quá 256 KB.
- **Cảnh báo:** khi có đề xuất G15 đang đo kết quả sửa file đó, như tab Vai trò.
- **Thêm file:** thêm 1 file `.md` mới vào `company/` hoặc `knowledge/`. Tên theo dạng `[a-z0-9-]`, tối đa 40 ký tự, nội dung ban đầu là `# <tên>`.
- **Không xoá trên web:** prompt và tài liệu khác nhắc tới các file này theo tên. Muốn xoá thì dùng git.

### 4c.3 Test

- **Đơn vị:**
  - Form repo đọc được `vo.toml` mẫu, lưu không đổi gì thì ra 0 thay đổi.
  - Thêm repo đặt `path` và không ghi `enabled`.
  - Kiểm tra `kiem-tra.toml` từ văn bản báo đúng lỗi.
  - Tên file mới sai thì bị từ chối.
- **Web:**
  - Mở tab Repo và tab Tài liệu.
  - Lưu repo.
  - Thêm repo, xoá repo, và xoá bị chặn khi còn task.
  - Nút Kiểm tra hiện kết quả.
  - Lưu 1 file `.md` thành 1 commit.
  - `kiem-tra.toml` sai thì không ghi.
  - Tạo file mới.
  - Đường dẫn ngoài danh sách (`../vo.toml`, `agents/roles/pm.md`) bị từ chối.

## 5. Đợt 3–4 (phác)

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
- 22/12/2026: **Đợt 2 xong**, merge vào main ac560c7, đóng gói `bin/vo.exe` (bản cũ ở `bin/vo.exe.truoc-G16-dot2`), server chạy bản mới từ khoảng 17:15. Gồm:
  - `config.rs`: `label`, `color`, `order`, `description` cho `[agents.*]` và `[depts.*]`; `DEPT_ORDER`; `Config::role_rank`, `dept_rank`, `roles_sorted`, `depts_sorted` thay cho `ROLE_ORDER` ở `metrics.rs`, `standup.rs` và thứ tự cứng trong `pages.rs`.
  - `web/fmt.rs`: bảng tên/màu dựng lại mỗi lần `refresh` (`set_display`), bảng cứng cũ làm mặc định.
  - `runner.rs`: `team_context`, mục "Đội hiện có" trong hồ sơ PM (lượt `/plan` và `/reply`).
  - `settings.rs`: `ROLE_ITEMS`, `DEPT_ITEMS`, `edit_entry`, `add_entry` (chèn ngay sau mục cùng loại), `remove_entry`, `check_name`, `delete_blockers`, prompt mẫu. `Ceo::save_files` ghi và xoá nhiều file trong 1 commit.
  - Tab Vai trò và Phòng ban trên `/settings`.
- Test: 11 test đơn vị trong `settings.rs`, 8 test web trong `tests/settings.rs`; cả bộ test qua. Các test trong `tests/settings.rs` chạy lần lượt vì bảng tên/màu là bảng chung của tiến trình. Trên bản sao `office/` thật (server tạm cổng 7879, Điều phối tạm dừng): mở được 11 trang vai trò và 6 trang phòng ban; mở form rồi lưu không đổi gì thì ra 0 thay đổi; thêm rồi xoá 1 vai trò tạo 2 commit đúng, bảng mới nằm ngay sau vai trò cuối cùng.
- 23/12/2026: **đã làm các việc sau triển khai Đợt 2**, qua chính tab Vai trò và Phòng ban trên server đang chạy (không có lần chạy nào), office 62f3cc2..2b26375, 17 commit:
  - Dòng `owner chỉ được là …` trong `agents/roles/pm.md` (mục 4b.3) giờ trỏ sang bảng "Đội hiện có", không còn liệt kê vai trò.
  - Cả 11 vai trò và 6 phòng ban đã có `description` (1 câu, tóm từ mục "Kỹ năng" / "Phục vụ việc gì" của file prompt).
  - Chưa xem lượt lập kế hoạch thật nào của PM có cột "Làm gì".
- 23/12/2026: **Đợt 3 code xong** trên nhánh `g16-dot3` (worktree `vo-g16`), chưa merge. Gồm:
  - `settings.rs`: `Group::Repos`, `REPO_ITEMS`, `add_entry` nhận các khoá ban đầu (`label` hoặc `path`), `doc_files`, `check_doc`, `new_doc`.
  - `checks.rs`: `check_text` (lỗi của `load`, cộng `vai_tro` / `phong` không có trong `vo.toml`).
  - `doctor.rs`: `check_one_repo` (tách từ phần repo của `vo doctor`).
  - Tab Repo và tab Luật & tài liệu trên `/settings`.
  - Form sửa vai trò, phòng ban, repo đổi ô ẩn `base` (mã băm `vo.toml`) thành `toml_base`, vì repo có khoá `base` (nhánh gốc) trùng tên.
- Test: 15 test đơn vị trong `settings.rs`, 10 test web trong `tests/settings.rs`; cả bộ test qua.
- Thử trên bản sao `office/` thật (server tạm cổng 7879, Điều phối tạm dừng):
  - Mở form rồi lưu không đổi gì thì ra 0 commit, ở repo `sandbox`, 15 tài liệu, vai trò `pm`, `coder` và phòng `software`.
  - `kiem-tra.toml` thật qua bước kiểm tra mới.
  - Nút Kiểm tra báo `sandbox` OK.
  - Chưa xem giao diện trên trình duyệt.
- 23/12/2026: **Đợt 3 đã merge** vào main aefa40c và đóng gói `bin/vo.exe` (bản cũ ở `bin/vo.exe.truoc-G16-dot3`). Server chạy bản mới từ 10:04; lúc dừng bản cũ không có lần chạy nào. Đã mở được tab Repo, nút Kiểm tra (`sandbox` OK), tab Luật & tài liệu và các trang cũ.
