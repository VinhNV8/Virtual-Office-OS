# G11 · Ổn định, tối ưu chi phí và lộ trình mở rộng

> Trạng thái: **Bản nháp chờ duyệt** (22/12/2026). Tài liệu tổng hợp từ đợt rà soát mã nguồn `app/src/`, cấu hình `office/vo.toml`, giao diện `app/templates/` + `app/static/` và **48 lần chạy thật** trong `office/runs/2026-12/`.
> Nối tiếp [PLAN.md](../PLAN.md) (G0–G8), [G9](G9-trao-doi-giua-nhan-vien.md), [G10](G10-van-phong-truc-quan.md) và [doi-nhan-su-ai-3-mang.md](doi-nhan-su-ai-3-mang.md).
> Mục đích: làm **checklist sống** để triển khai dần từng đợt, mỗi đợt xong là dùng được ngay, không phá hành vi cũ.

---

## 1. Số liệu nền (baseline ngày 22/12/2026)

Tổng hợp từ 48 file `office/runs/2026-12/RUN-*.json` (không tính `*.mcp.json`):

| Vai trò | Model hiện tại | Số lần | Tổng token mới | TB token mới | TB cache đọc | TB lượt | TB giây | Chi phí quy đổi |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `reviewer` | `opus` | 21 | 607.295 | 28.919 | 180.928 | 18,5 | 61,2s | **\$6,34 (58,5%)** |
| `writer` | `sonnet` | 12 | 324.792 | 27.066 | 128.057 | 14,3 | 30,3s | \$1,67 |
| `analyst` | `sonnet` | 3 | 218.216 | **72.739** | **449.675** | **28,7** | **99,1s** | \$1,22 |
| `coder` | `sonnet` | 5 | 151.795 | 30.359 | 157.149 | 17,0 | 41,3s | \$0,84 |
| `pm` | `sonnet` | 7 | 173.510 | 24.787 | 82.735 | 10,4 | 33,8s | \$0,76 |
| **Tổng** | — | **48** | **1.475.608** | — | — | — | — | **\$10,83** |

Kết quả khác cần lưu ý:
- Trạng thái thoát: **44 `ok`**, **2 `killed`** (CEO dừng tay cả 2 lần ở PM: `RUN-20261221-114159`, `RUN-20261221-150850`), **2 `error`** (đều do mất mạng/DNS `ENOTFOUND`: `RUN-20261221-151124`, `RUN-20261221-151600`).
- **48/48 lần chạy** có file `.stderr` ghi cùng 1 cảnh báo: `Ignoring 8 permissions.allow entries from .claude/settings.json: this workspace has not been trusted`.
- Dung lượng backup `backups/office-20261221-2024.bundle` đã đạt **1,23 MB** chỉ sau ~18 task (do commit cả `RUN-*.log`, `*.stderr`, `*.profile.md`).
- Trong môi trường PowerShell kiểm tra ngày 22/12/2026, lệnh `git` không nằm trên `PATH` dù `C:\Program Files\Git\cmd\git.exe` có cài sẵn.

---

## 2. Nguyên tắc triển khai

1. **Giữ KISS và tương thích ngược:** File Markdown + JSONL vẫn là nguồn sự thật duy nhất. SQLite chỉ là index. Không thêm Node/npm/React.
2. **Đo trước, tối ưu sau:** Giữ bảng mục 1 làm mốc so sánh sau mỗi thay đổi (đặc biệt với chi phí Reviewer và số lượt `analyst`).
3. **Mặc định an toàn:** Tính năng mới có công tắc trong `vo.toml`; tắt đi thì app chạy như cũ.
4. **Không lặp lại việc đã xong:** Các mục `office/company/ho-so-cong-ty.md`, `knowledge/brand.md`, `facebook-policy.md`, `youtube-format.md`, `repos.md` đã tồn tại — chỉ mở rộng cách tool sử dụng chúng.

---

## 3. Đợt 1 · Ổn định, sửa nợ kỹ thuật & chẩn đoán (P0)

> Mục tiêu: hết lỗi vận hành lặt vặt, không mất/kẹt dữ liệu khi chạy lâu dài, không kẹt task vì mất mạng thoáng qua.

### 1.1 Khoá đơn phiên (`office/.vo/server.lock`)
- **Vấn đề:** `serve()` trong `app/src/main.rs` gọi `state.recover()?` ngay khi mở mà không kiểm tra có `vo serve` khác đang chạy trên cùng `office/` hay không. Mở nhầm 2 bản ở 2 cổng khác nhau sẽ làm bản sau reset task đang `doing` của bản trước về `todo`.
- **Thiết kế:**
  - Khi `vo serve` khởi động, tạo/khoá file `office/.vo/server.lock` chứa `pid`, `port`, `started_at`.
  - Dùng OS advisory file lock (hoặc kiểm tra PID còn sống trên Windows/Unix) trước khi gọi `recover()`.
  - Nếu đang bị khoá bởi tiến trình sống → thoát mã khác 0 kèm thông báo rõ PID và cổng đang chạy.
- **Xong khi:** mở `vo serve` lần 2 trên cùng `office/` bị từ chối rõ ràng; tắt đột ngột bản 1 thì bản 2 tự chiếm lock và khôi phục bình thường.
- **Kết quả (22/12/2026):** đạt. Module `lock.rs`; `serve()` giữ khoá `office/.vo/server.lock` (ghi `pid`, `port`, `started_at` dạng TOML) **trước** mọi bước đọc/ghi dữ liệu, kể cả `recover()`. Khoá do hệ điều hành giữ theo file đang mở nên tiến trình chết là tự nhả: trên Windows mở file với chế độ chia sẻ chỉ-đọc (không dùng `File::try_lock` vì khoá vùng của Windows chặn cả việc đọc, bản sau sẽ không đọc được PID/cổng); nơi khác dùng `File::try_lock`. Bản thứ 2 thoát mã 3 với lời báo "office/ này đang được 1 `vo serve` khác dùng (PID …, cổng …, mở lúc …)". Test: `lock::tests::second_lock_is_refused_until_released`, `tests/operations.rs` `second_serve_on_same_office_is_refused` (chạy 2 tiến trình `vo serve` thật, `kill` bản 1 rồi bản mới chiếm được khoá).

### 1.2 Fallback đường dẫn `git`
- **Vấn đề:** `app/src/git.rs` gọi trần `Command::new("git")`. Nếu mở `vo serve` từ shell/Startup không có `git` trong `PATH`, mọi commit và backup thất bại (chỉ hiện cảnh báo nhỏ trong flash).
- **Thiết kế:**
  - Thêm hàm `git::find_bin()` (tương tự `runner::find_bin`): thử `git` trong `PATH`, sau đó kiểm tra các đường dẫn chuẩn trên Windows (`C:\Program Files\Git\cmd\git.exe`, `C:\Program Files (x86)\Git\cmd\git.exe`, `%LOCALAPPDATA%\Programs\Git\cmd\git.exe`).
  - Cho phép ghi đè qua `[git] bin = "..."` trong `vo.toml`.
- **Xong khi:** commit và backup chạy được cả khi `git` không nằm trong `PATH`.
- **Kết quả (22/12/2026):** đạt. `git::find_bin(configured)`: `[git] bin` khác rỗng thì chỉ dùng đường dẫn đó (sai thì báo không thấy, không tự đoán); rỗng thì thử `PATH` rồi 3 nơi cài chuẩn ở trên. Mọi lệnh git của app đi qua `git::command(root)` (đọc riêng mục `[git]` trong `vo.toml`, nên vo.toml lỗi chỗ khác vẫn commit được); `backup.rs` và `web/mod.rs` vốn chỉ gọi qua `git.rs`. Không tìm thấy git thì lỗi ghi rõ cách sửa. Test: `git::tests::find_bin_config_and_fallback`, `tests/operations.rs` `backup_works_without_git_on_path` (chạy `vo backup` với `PATH` chỉ có `System32`).

### 1.3 Chống đụng tên file tạm trong `write_atomic()`
- **Vấn đề:** `app/src/store.rs` tạo file tạm dạng `.{name}.tmp-{pid}`, không có bộ đếm/nonce. Nếu 2 luồng trong cùng tiến trình ghi cùng file thì có nguy cơ ghi đè nhau.
- **Thiết kế:** thêm `AtomicU64` counter vào tên tạm: `.{name}.tmp-{pid}-{seq}`.
- **Xong khi:** unit test ghi đồng thời nhiều luồng vào cùng file không lỗi, không để lại file `.tmp-*`.
- **Kết quả (22/12/2026):** đạt. Tên tạm `.{name}.tmp-{pid}-{seq}`, `seq` là `AtomicU64` dùng chung cả tiến trình. Test `store::tests::atomic_write_concurrent_threads` (8 luồng × 40 lần ghi cùng 1 file): không lỗi, file đích trọn vẹn 1 bản, không sót `.tmp-*`. Với tên cũ (chỉ có `pid`), test này lỗi vì các luồng đụng cùng 1 file tạm.

### 1.4 Củng cố `same_origin()` cho route ghi
- **Vấn đề:** `app/src/web/mod.rs` trả `true` khi request POST thiếu header `Origin` (`(None, _) => true`).
- **Thiết kế:** giữ kiểm tra `Host` + `Sec-Fetch-Site`, đồng thời yêu cầu header `Origin`/`Referer` khớp host nội bộ (hoặc CSRF token theo phiên server cho mọi form POST). Đảm bảo tương thích với toàn bộ test trong `app/tests/ceo.rs` và `app/tests/room.rs`.
- **Xong khi:** POST thiếu/sai nguồn gốc bị trả `403`, thao tác web bình thường hoạt động như cũ.
- **Kết quả (22/12/2026):** đạt, chọn cách kiểm tra header (không dùng CSRF token): mọi trình duyệt hiện nay gửi `Origin` khi POST form (kể cả `form.submit()` trong `app.js`); `app.js` chỉ `fetch` GET nên không ảnh hưởng. `same_origin()` giữ kiểm tra `Sec-Fetch-Site` và `Host` nội bộ, rồi bắt buộc `Origin` (không có thì `Referer`) có dạng `http://<Host>` (thiếu `Host` thì phải là `127.0.0.1`/`localhost`/`[::1]`). Thiếu cả hai, `Origin: null`, https, sai cổng, hoặc `Origin` sai dù `Referer` đúng → `403`. Test: `web::tests::same_origin_needs_matching_origin_or_referer`, `tests/ceo.rs` `web_actions_write_files_commit_and_show_flash` (thiếu Origin, sai cổng, `null`, https, Referer lạ → 403; chỉ có Referer đúng → nhận), `tests/runner.rs` `web_run_button_live_page_and_stop` (thiếu Origin → 403). Hàm `post`/`web_post` trong `tests/ceo.rs`, `tests/room.rs` gửi `Origin` đúng khi không truyền nguồn.

### 1.5 Tự retry với backoff cho lỗi hạ tầng tạm thời
- **Vấn đề:** `RUN-20261221-151124` và `RUN-20261221-151600` bị `ENOTFOUND` (lỗi mạng/DNS tạm). Hiện `dispatcher::stalled()` coi mọi lỗi `exit: error` là "không tiến triển" → dừng chờ CEO bấm tay.
- **Thiết kế:**
  - Nhận diện lỗi tạm thời trong `summary`/`stderr`: `ENOTFOUND`, `ECONNRESET`, `ETIMEDOUT`, `Can't reach the API server`, HTTP `500`/`502`/`503`/`529`, `overloaded`.
  - Ghi nhận số lần retry liên tiếp (tối đa `transient_retries = 3` trong `[dispatcher]`) kèm backoff (1 phút → 5 phút → 15 phút), dùng mẫu dòng Log riêng (ví dụ `TRANSIENT_LOG`) giống cơ chế `RATE_LIMIT_LOG`.
  - Hết số lần retry mới dừng và báo CEO.
  - Không tăng `attempts` (vì lỗi không do agent).
- **Xong khi:** test bằng `fake-claude` kịch bản mất mạng giả lập → Dispatcher tự đưa về `todo`, chờ backoff, chạy lại và đi tới `done`.
- **Đặc tả chi tiết (CEO duyệt 22/12/2026, làm trước các mục khác của Đợt 1; nguồn: DX-0003 → T-0023):**
  1. **Kết quả chạy mới `transient`** (`RunExit::Transient`, nhãn web "Lỗi tạm (mạng)"). Chỉ đổi từ `error` sang `transient`, không đổi `killed`/`timeout`/`max_turns`/`rate_limited`. Nhận diện ở 2 chỗ:
     - Claude: dòng `result` có `api_error = "connection_failed"` hoặc `api_error_status` ∈ {500, 502, 503, 504, 529}.
     - Mọi bộ não (trong `finalize`): `summary` hoặc `stderr` chứa 1 trong các mẫu `ENOTFOUND`, `EAI_AGAIN`, `ECONNRESET`, `ECONNREFUSED`, `ETIMEDOUT`, `Can't reach the API server`, `connection_failed`, `overloaded`, `error sending request` (không phân biệt hoa thường).
     - Lỗi khởi động tiến trình (`spawn_error`, vd thiếu `claude`) **không** phải lỗi tạm.
  2. **Runner khi `transient`** ghi 1 dòng Log `[dispatcher]` có mẫu `TRANSIENT_LOG = "Lỗi tạm thời"`, không tăng `attempts`, không chặn task:
     - `/work` mà task còn `doing` → về `todo` (như hết lượt gói).
     - Các lệnh khác (`/review`, `/plan`, hoặc task đã đổi trạng thái) → giữ trạng thái.
     - `/reply` → ghi Log ở file đích như hết lượt gói.
  3. **Dispatcher** (`dispatcher::transient_wait`): đếm `k` = số dòng `TRANSIENT_LOG` trong chuỗi dòng `[dispatcher]` liên tiếp ở cuối Log (dòng của người khác, vd agent hay CEO, cắt chuỗi).
     - `k = 0`: như cũ.
     - `1 ≤ k ≤ transient_retries`: chờ `transient_backoff_minutes[k-1]` phút (danh sách ngắn hơn thì dùng phần tử cuối) tính từ giờ của dòng Log đó. Trong lúc chờ, hàng đợi hiện "Lỗi tạm thời (mạng/API): tự chạy lại lúc HH:MM (lần k/N)". Hết giờ thì chạy lại. `stalled()` không coi dòng này là "không tiến triển".
     - `k > transient_retries`: dừng, chờ CEO: "Lỗi tạm thời k lần liền… CEO xem rồi bấm ▶".
     - Lượt `/reply`: lần chạy `transient` không tính là "đã thử" khi số lần ≤ `transient_retries`, và cũng chờ backoff tính từ lúc lần chạy đó kết thúc.
  4. **Không tạm dừng cả Điều phối.** Mỗi việc tự chờ riêng; việc khác vẫn chạy. Lý do: lỗi mạng thường qua nhanh; số lần thử bị giới hạn nên tốn tối đa N lần chạy lỗi cho mỗi việc. Hết lượt gói vẫn tạm dừng cả Điều phối như cũ.
  5. **Cấu hình** `[dispatcher]`: `transient_retries = 3`, `transient_backoff_minutes = [1, 5, 15]` (mặc định khi thiếu). `transient_retries = 0` = tắt: hết số lần thử thì dừng chờ CEO ngay ở lần lỗi đầu (lần chạy vẫn ghi `transient`).
  6. **Báo cáo ngày/tuần** đếm `transient` riêng với `error` (đã tách theo giá trị `exit`, không cần sửa).
  - **DoD:** (a) test đơn vị nhận diện cho Claude và Codex; (b) test `transient_wait` (đếm chuỗi, backoff, quá số lần, dòng người khác cắt chuỗi); (c) test tích hợp `fake-claude` kịch bản `network`: `/work` → `todo`, `attempts` giữ nguyên, Dispatcher không chạy khi chưa hết backoff, hết backoff thì chạy lại và tới `review`; `/review` mất mạng giữ `review`; quá số lần thì dừng chờ CEO; (d) `cargo test` xanh, `vo validate` 0 lỗi.
  - **Kết quả (22/12/2026):** đạt (a)–(d). Test: `claude_output::transient_network_and_overload`, `dispatcher::transient_backoff_and_limit`, `tests/dispatcher.rs` `transient_network_error_retries_with_backoff` và `transient_review_keeps_status_then_waits_for_ceo`. `fake-claude` có kịch bản `network` cho Claude và Codex. Lượt `/reply` mất mạng chưa có test tích hợp riêng; luồng này dùng chung `reply_due` và `reply_done`. Nhãn web "Lỗi tạm (mạng)" sửa ở `web/fmt.rs`. `office/vo.toml` có `transient_retries = 3` và `transient_backoff_minutes = [1, 5, 15]`.

### 1.6 Ghi `model` thực tế vào `RUN-*.json` & hoàn thiện bảng báo cáo tuần
- **Vấn đề:**
  - `app/src/runner.rs` chưa lưu trường `model` vào `RUN-*.json`, nên khó so sánh hiệu quả giữa `sonnet` và `opus`.
  - `app/src/report.rs` bảng "So với tuần trước" chưa có dòng `Đọc cache` và `Chi phí quy đổi (USD)`.
- **Thiết kế:**
  - Thêm `"model"` vào JSON ghi ra từ `finalize()` và `recover()` (fallback đọc từ dòng `system/init` trong stream nếu có).
  - Thêm cột/dòng `Đọc cache` và `Chi phí quy đổi` vào `report::weekly()` và bổ sung ghi chú số lượng token chặn theo đúng `count_cache_reads`.
- **Xong khi:** `RUN-*.json` mới có trường `model`; báo cáo tuần hiển thị đầy đủ token mới, đọc cache và chi phí quy đổi.
- **Kết quả (22/12/2026):** đạt. `finalize()` và `recover()` ghi `"model"`: lấy từ dòng khởi động của stream (`Brain::stream_model`: Claude `system/init`, Antigravity `init.model`), không có thì lấy model cấu hình truyền cho CLI (`Brain::cli_model`, dùng chung với `args()`; Codex không báo model trong stream nên luôn dùng giá trị này), không biết thì bỏ trường. RUN json cũ không có `model` vẫn đọc bình thường (`Run` không thêm trường; trang `/runs/{id}` đọc `json["model"]`, có thì hiện dòng "Model"). Báo cáo tuần: dòng "Token mới" (hoặc "Token (gồm đọc cache)" khi `count_cache_reads = true`), thêm "Đọc cache", "Chi phí quy đổi (USD)" (cộng `cost_usd_equivalent`, Codex/Antigravity = 0) và ghi chú cách đếm token theo `count_cache_reads`. Test: `brain::model_from_stream_or_config`, `report::paths_and_numbers` (`fmt_usd`), `tests/runner.rs` (`model = "fake"`), `tests/operations.rs` `crash_mid_run_is_recovered_and_runs_again` và `daily_and_weekly_reports_from_files`, `tests/brains.rs` Codex không có model → bỏ trường.

### 1.7 Giảm phình git & backup từ `runs/`
- **Vấn đề:** `office/.gitignore` chưa loại trừ file log thô (`RUN-*.log`, `RUN-*.stderr`, `RUN-*.profile.md`, `RUN-*.reverted/`).
- **Thiết kế:**
  - Đưa các file thô vào `office/.gitignore` (hoặc cấu hình `[backup] include_raw_logs = false`), **giữ commit** cho `RUN-*.json`, `RUN-*.room.jsonl`, `RUN-*.mcp.json` (tùy chọn).
  - Cân nhắc dọn lịch sử/archive log cũ quá 90 ngày sang thư mục ngoài `office/` (`../archives/`).
  - **Lưu ý:** cập nhật `runner::finalize()` và `recover()` để chỉ `git add` các file không bị ignore (tránh lỗi `git add` trên path bị ignore).
- **Xong khi:** commit của 1 run mới chỉ gồm file task/output + `RUN-*.json` (+ `.room.jsonl` nếu có), không còn kéo theo `.log` 100 KB vào git bundle.
- **Kết quả (22/12/2026):** đạt (theo Q1: có). Mặc định `[backup] include_raw_logs = false`: `runner::finalize()` và `recover()` bỏ `RUN-*.log`, `.stderr`, `.profile.md`, `RUN-*.reverted/` khỏi danh sách commit (`backup::drop_raw_logs`); `RUN-*.json`, `.room.jsonl`, `.mcp.json` vẫn commit. `vo serve` khi mở tự thêm 4 mẫu `runs/**/RUN-*.log|.stderr|.profile.md|.reverted/` vào `office/.gitignore` nếu còn thiếu, rồi commit `.gitignore` (`backup::ignore_raw_logs`; `include_raw_logs = true` thì không thêm). `git::commit` lọc file bị ignore bằng `git check-ignore` trước `git add`, nên `.gitignore` bỏ qua file nào cũng không làm hỏng cả commit. Không viết lại lịch sử, không xoá file: log cũ đã commit vẫn nằm trong git, log thô vẫn trên đĩa. Chưa làm: dọn/archive log quá 90 ngày ra `../archives/`. Test: `backup::tests::raw_logs`, `tests/runner.rs` `work_ok_moves_task_to_review_and_commits` (commit không có `.log`/`.profile.md`, `git status` sạch) và `raw_logs_committed_when_enabled`.

### 1.8 Lệnh chẩn đoán `vo doctor`
- **Vấn đề:** người dùng gặp lỗi môi trường (đường dẫn `git`, `claude` bản `.ps1`/`.cmd` thay vì native `.exe`, cảnh báo workspace chưa trusted ở 48/48 lần chạy, `bin/vo.exe` cũ hơn source, file chưa commit) nhưng chưa có chỗ kiểm tra 1 lần.
- **Thiết kế:** thêm subcommand `vo doctor` (0 token) kiểm tra và in trạng thái `OK / CẢNH BÁO / LỖI` kèm hướng dẫn sửa cụ thể:
  1. `office/` và `vo.toml` hợp lệ (`vo validate` tóm tắt).
  2. `claude` CLI: tìm được file chạy hay không, là native `.exe` hay `.ps1`/`.cmd`, phiên bản `claude --version`.
  3. Trạng thái workspace trust trong `%USERPROFILE%\.claude.json` (báo rõ nếu sẽ gây cảnh báo `.stderr`).
  4. `git`: đường dẫn tìm thấy, repo có commit đầu chưa, số file chưa commit.
  5. Dung lượng `runs/`, `backups/`, `office/.git`, ngày bản backup gần nhất.
  6. Trạng thái khoá `.vo/server.lock` (có server đang chạy không).
  7. Gợi ý nếu `app/src/` mới hơn `bin/vo.exe` (chưa chạy `dong-goi.cmd`).
- **Xong khi:** `vo doctor` chạy trên `office/` thật chỉ ra đúng cảnh báo trust `.claude.json` và tình trạng `git`, mã thoát 0 nếu không có `LỖI`, mã thoát 1 nếu có `LỖI`.
- **Kết quả (22/12/2026):** đạt. Module `doctor.rs`, lệnh `vo doctor` (0 token) in đủ 7 mục, mỗi dòng `OK` / `CẢNH BÁO` / `LỖI` kèm "→ Cách sửa", cuối có dòng tổng; mã thoát 1 nếu có `LỖI`. Thêm: báo `office/.gitignore` thiếu mẫu bỏ log thô (mục 1.7). Thiếu file (`vo.toml` hỏng, không có `.git`, không có `~/.claude.json`, không có `bin/vo.exe`) vẫn chạy hết. Workspace trust chỉ tính đúng thư mục `office/` (thư mục cha được tin cậy không đủ, khớp với cảnh báo `.stderr` thật). Chạy trên `office/` thật: `CẢNH BÁO` chưa tin cậy `D:/Projects/AI Project/22.Virtual Office OS/office`, `CẢNH BÁO` claude là bản npm `claude.cmd` (2.1.353), `OK` git tại `C:\Program Files\Git\cmd\git.exe` (không có trong PATH, app tự tìm được), `CẢNH BÁO` số file chưa commit kèm 3 tên đầu (sửa luôn lỗi cũ `git::dirty` cắt mất chữ đầu tên file đầu tiên), `CẢNH BÁO` `.gitignore` thiếu mẫu log thô, `CẢNH BÁO` `app/src` mới hơn `bin/vo.exe`; mã thoát 0. Test: `doctor::tests::*` (trust, loại claude, bản sao lưu mới nhất, mã nguồn so với exe, thiếu hết file), `tests/operations.rs` `doctor_reports_and_exit_code` và `second_serve_on_same_office_is_refused` (doctor thấy PID/cổng server đang chạy).

---

## 4. Đợt 2 · Tối ưu token, hiệu năng & trải nghiệm CEO (P1)

> Mục tiêu: giảm 30–40% chi phí quy đổi ở Reviewer, tránh `analyst` chạm trần `max_turns`, giúp CEO không phải mở trình duyệt/VS Code liên tục.

### 2.1 Tiền kiểm tra xác định (0 token) trước khi gọi Reviewer
- **Vấn đề:** Nhiều lỗi cơ học (thiếu file output, sai khoảng từ, thiếu tiêu đề `##`, dính từ cấm, JSON/SRT hỏng) vẫn bị đẩy lên Reviewer (`opus`) để tốn ~29K token mới + ~181K cache đọc mỗi lần.
- **Thiết kế:**
  - Thêm module `app/src/preflight.rs` chạy bằng Rust ngay trước khi giao `/review` (công tắc `[reviewer] preflight = true`):
    - File khai báo trong `## Output` tồn tại và không rỗng.
    - Tiêu chí có mẫu `wc -w <file>` + khoảng `A–B từ` → kiểm tra tự động bằng đếm từ.
    - Tiêu chí có tiêu đề bắt buộc (`## ...`) → kiểm tra có xuất hiện trong file output.
    - Nếu task thuộc phòng có mục "Từ cấm" trong `knowledge/facebook-policy.md` / `knowledge/brand.md` → quét không phân biệt hoa thường (tái sử dụng cho B5).
    - Kiểm tra định dạng file đặc thù (`.json` parse được, `.srt` đúng timestamp cơ bản).
  - Nếu lỗi: ghi rõ file + lý do vào `## Review` / `## Log`, tăng `attempts` (hoặc cấu hình riêng `preflight_max_returns`) và trả về `todo` **không tốn token Reviewer**.
- **Xong khi:** unit test cho từng luật; task thiếu file output hoặc dính từ cấm bị chặn ngay ở Rust trước khi spawn `claude`.

### 2.2 Phân tầng model cho Reviewer (`review_model`)
- **Vấn đề:** `office/vo.toml` đang cố định `model = "opus"` cho mọi task, chiếm **58,5% tổng chi phí quy đổi (\$6,34 / \$10,83)**, kể cả các task viết ngắn 100 từ.
- **Thiết kế:**
  - Thêm cấu hình trong `[agents.reviewer]` hoặc `[dispatcher]`:
    - `model = "opus"` (như cũ) — giữ tương thích.
    - `escalate_model = "opus"` + `model = "sonnet"` (hoặc `review_strategy = "tiered"`):
      - Dùng `sonnet` cho lần review 1 của task `low`/`medium` (trừ vai trò `coder` hoặc `product` nếu cấu hình yêu cầu `opus`).
      - Tự nâng lên `opus` khi: task `high`/`urgent`, vai trò `coder`, **hoặc** `attempts >= 1` (lần review lại sau khi từng bị trả).
- **Xong khi:** `RUN-*.json` ghi đúng model theo từng điều kiện; sau 1–2 tuần chạy thật đo lại chi phí quy đổi trung bình/task và tỉ lệ duyệt đạt lần 1.

### 2.3 Tách `max_turns` theo vai trò & tối ưu `analyst`
- **Vấn đề:** `analyst` trung bình **28,7 lượt / 72,7K token mới / 449,7K cache đọc** — sát trần cứng `max_turns = 30` dùng chung cho mọi vai trò.
- **Thiết kế:**
  - Cho phép `max_turns` tuỳ chọn trong `[agents.<role>]` (0 hoặc thiếu = dùng `[claude] max_turns`).
  - Rà soát `agents/roles/analyst.md`: hướng dẫn đọc tóm tắt/index thay vì mở từng file `.log` thô.
  - Theo dõi cảnh báo trên trang `/agents` khi 1 vai trò có TB lượt > 80% `max_turns`.
- **Xong khi:** `vo.toml` đặt được `max_turns` riêng cho `analyst` (vd 40) và `pm` (vd 20).

### 2.4 Tối ưu hiệu năng `Snapshot::take()`, `Office::load()` và index SQLite
- **Vấn đề:**
  - `guard::Snapshot::take()` đọc toàn bộ byte mọi file vào RAM (trước và sau mỗi run, dưới `write_lock`).
  - `mcp.rs` gọi `Office::load(root)` mỗi lần agent gọi `room_read`/`room_post`.
  - `runner::finalize()` gọi `Office::load(root)` nhiều lần liên tiếp (`violations`, `spawn_violations`, `apply_spawn`, `release_waiting`).
  - `index::reindex()` xoá cả 8 bảng rồi nạp lại sau mỗi thay đổi file (kèm `location.reload()` ở `app.js`).
- **Thiết kế (làm dần từ nhỏ tới lớn):**
  1. **Bước a:** Tái sử dụng 1 bản `Office` trong `finalize()`; trong `guard.rs` bỏ qua `runs/` của các lần chạy khác (và file nhị phân lớn nếu không cần diff byte).
  2. **Bước b:** Trong `guard::Snapshot`, chỉ lưu `(len, mtime, hash)` để so sánh; chỉ đọc nội dung file backup vào bộ nhớ khi phát hiện thay đổi cần revert.
  3. **Bước c:** Cache `Office` theo `mtime`/version trong `vo mcp` hoặc chỉ quét thư mục liên quan; tối ưu `index.rs` sang cập nhật tăng dần (upsert theo file đổi) nếu số file > 1.000.
- **Xong khi:** đo benchmark 100 file log lớn (mỗi file 1 MB) + 500 task: `Snapshot::take()` và `refresh()` giữ thời gian < 300 ms và RAM ổn định.

### 2.5 Thông báo chủ động ngoài trình duyệt
- **Vấn đề:** CEO phải tự mở web mới biết có task `blocked`, kế hoạch chờ duyệt, câu hỏi `@ceo` hay rate limit.
- **Thiết kế:**
  - Thêm module `app/src/notify.rs` với mục `[notify]` trong `vo.toml` (mặc định tắt):
    - Kênh 1: **Windows Toast** (PowerShell native, không cần tài khoản ngoài).
    - Kênh 2: **Webhook** (Telegram Bot API / Discord webhook / Slack / HTTP POST JSON generic).
  - 5 sự kiện gửi thông báo (có chống spam / dedup theo mã + trạng thái):
    1. Task chuyển `blocked`.
    2. REQ chuyển `awaiting_approval` (hoặc task chuyển `approval` khi có B2).
    3. Tin nhắn phòng dự án gửi `@ceo`.
    4. Dispatcher tạm dừng vì `rate_limited`.
    5. Báo cáo ngày/tuần hoặc họp giao ban tuần vừa xong (tuỳ chọn).
  - Thêm nút **Gửi thử thông báo** trên web hoặc lệnh `vo notify test`.
- **Xong khi:** task bị chặn hoặc `@ceo` nhận được thông báo trong vòng ≤ 5 giây mà không gửi trùng khi reload/restart.

### 2.6 Nâng cấp trải nghiệm Web UI cho CEO
Các cải tiến nhỏ, độc lập, làm từng mục:
1. **Trang `Kiến thức & Bộ nhớ` (`/knowledge`):** thêm mục trên sidebar duyệt trực tiếp `company/*.md`, `knowledge/*.md`, `memory/decisions.md`, `memory/lessons.md`, `agents/` thay vì phải tự gõ URL `/file?path=...`.
2. **Xem diff & thư mục `RUN-*.reverted/` trên `/runs/{id}`:** hiển thị unified diff của commit tương ứng với lần chạy (lấy từ `git show --stat` / `git diff`) và liên kết trực tiếp tới file bị hoàn tác.
3. **Tìm kiếm toàn cục (`Ctrl+K`):** thêm bảng FTS5 trong SQLite (`index.rs`) tìm nhanh tasks, projects, requests, proposals, room messages, runs, `knowledge/` và `lessons.md`.
4. **Sửa `budget_tokens` ngay trên trang task:** tiện gỡ task bị chặn vì hết ngân sách mà không cần mở VS Code.
5. **Cập nhật trang mượt hơn:** giảm `location.reload()` cứng trong `app/static/app.js` (giữ scroll, không mất trạng thái `<details>`/`<select>`) bằng partial swap hoặc SSE tương tự `/office/live`.
6. **Chỉ số `First-Pass Yield` & cặp `vai trò × phòng ban` trên `/runs`:** hiển thị tỉ lệ duyệt đạt ngay lần 1, số lần bị trả lại, token/task xong và chi phí quy đổi USD theo từng vai trò và phòng ban.

---

## 5. Đợt 3 · Hoàn thiện 3 mảng & mở rộng dài hạn (P2)

> Phần 3.1–3.5 bám sát [doi-nhan-su-ai-3-mang.md](doi-nhan-su-ai-3-mang.md) (ghi lại ở đây để quản lý chung 1 chỗ). Phần 3.6–3.8 là mở rộng chiến lược dài hạn.

### 3.1 B2 · Cổng duyệt CEO (`ceo_gate` + trạng thái `approval`)
- Đã duyệt ở `DEC-0024`. Gộp task chờ CEO duyệt sản phẩm (sau Reviewer), task `blocked`, kế hoạch PM, đề xuất `proposals/` và câu hỏi `@ceo` thành **1 hộp "1 quyết định"** duy nhất.

### 3.2 B3 · Lịch định kỳ (`[[schedules]]`) & cảnh báo tắc nâng cao
- Tự tạo `inbox/REQ-xxxx.md` theo lịch (vd `fb-trend-weekly` mỗi thứ Hai 07:00), máy tắt thì tạo bù đúng 1 lần.
- Bổ sung cảnh báo tắc liên quan lịch đăng & ngân sách tháng vào `office_view.rs`, họp đứng và báo cáo ngày.

### 3.3 B4 · Đọc web có kiểm soát cho `researcher`
- Đã duyệt ở `DEC-0025`. Bước `.0` thử `--allowedTools WebSearch,WebFetch` trong chế độ `-p`; giới hạn tối đa `20` lần `WebFetch`/lần chạy; thêm quy tắc chống prompt injection.

### 3.4 B5 · Pipeline Media Facebook & YouTube
- Tận dụng `preflight.rs` (mục 2.1) để lọc từ cấm `knowledge/facebook-policy.md`.
- Render PNG carousel/thumbnail từ HTML/SVG bằng Edge headless (`msedge --headless --screenshot`).
- Trang Lịch đăng (`calendar/YYYY-MM.md`).
- Nhập CSV chỉ số từ Meta Business Suite / YouTube Studio (`metrics/inbox/`).
- Sổ chi phí ngoài (`company/expenses.md`) theo dõi tiền thật song song với quota token.

### 3.5 B6 · Không gian repo thật cho `coder`
- `[repos.<name>]` trong `vo.toml`, mỗi task 1 `git worktree` riêng trên nhánh `vo/T-xxxx`.
- Tự chạy lệnh `test` sau khi `coder` xong (đỏ thì trả lại ngay, không tốn lượt Reviewer).
- CEO bấm Duyệt → push nhánh + tạo PR draft (`gh pr create`), **không tự merge**.

### 3.6 Bộ đánh giá hồi quy (Eval suite) cho prompt
- Tạo bộ task mẫu nhỏ (`tests/evals/`) chạy tay khi sửa `CLAUDE.md`, `agents/roles/*.md` hoặc `agents/depts/*.md`.
- Xuất bảng so sánh giữa 2 lần chạy: tỉ lệ đạt lần 1, số lượt TB, token TB, số vi phạm quy trình.

### 3.7 Hỗ trợ đa provider / fallback runner (tuỳ chọn)
- Tách trait `RunnerBackend` thay vì gắn chặt vào `claude -p`.
- Cho phép cấu hình fallback CLI/API khác (ví dụ khi Claude Pro/Max chạm rate limit) cho các việc nhẹ hoặc lượt `/reply`.

### 3.8 Truy cập từ xa an toàn & đa workspace (tuỳ chọn)
- Chế độ `--bind` kèm đăng nhập/PIN nếu muốn duyệt trên điện thoại qua Tailscale/LAN.
- Đóng gói Template Pack & chuyển đổi giữa nhiều thư mục `office/` trên 1 `vo.exe`.

---

## 6. Phác thảo cấu hình mới trong `office/vo.toml`

Tất cả đều **tuỳ chọn**; thiếu thì dùng mặc định an toàn để không phá `vo.toml` cũ:

```toml
[git]
bin = ""                      # trống = tự tìm PATH + đường dẫn cài Git chuẩn trên Windows

[dispatcher]
transient_retries = 3         # mục 1.5: tự retry lỗi mạng/DNS trước khi dừng chờ CEO
transient_backoff_minutes = [1, 5, 15]

[reviewer]
preflight = true              # mục 2.1: kiểm tra cơ học bằng Rust (0 token) trước khi gọi Reviewer
strategy = "tiered"           # "fixed" | "tiered" (mục 2.2)
default_model = "sonnet"      # dùng khi strategy = "tiered"
escalate_model = "opus"       # nâng lên khi high/urgent, coder, hoặc attempts >= 1

[backup]
include_raw_logs = false      # mục 1.7: chỉ commit RUN-*.json (+ .room.jsonl, .mcp.json), bỏ qua .log/.stderr/.profile.md/.reverted/

[notify]
enabled = false               # mục 2.5
windows_toast = true
webhook_url = ""              # Telegram/Discord/generic webhook (ưu tiên đọc từ biến môi trường VO_WEBHOOK_URL)
events = ["blocked", "approval", "room_ceo", "rate_limited"]
```

---

## 7. Quyết định cần CEO chốt trước khi code từng đợt

| # | Câu hỏi | Đề xuất | Ảnh hưởng |
|---|---|---|---|
| Q1 | Có bỏ commit `RUN-*.log`, `*.stderr`, `*.profile.md` khỏi git `office/` không? | **Có** (giữ `RUN-*.json` và `.room.jsonl`; log thô giữ trên đĩa và dọn theo tháng nếu muốn) | Mục 1.7 |
| Q2 | Có chuyển Reviewer sang phân tầng `sonnet` → `opus` ngay không? | **Có**, sau khi bật ghi `model` vào `RUN-*.json` để đo lại sau 1–2 tuần | Mục 1.6, 2.2 |
| Q3 | Kênh thông báo ưu tiên khi có việc tắc? | **Windows Toast** trước (không cần tài khoản), thêm **Telegram** sau nếu CEO muốn duyệt từ xa | Mục 2.5 |
| Q4 | Lưu bí mật webhook URL ở đâu? | Biến môi trường (`VO_WEBHOOK_URL`) — không ghi vào `vo.toml` vì `office/` là git repo | Mục 2.5 |
| Q5 | Số lần retry lỗi mạng trước khi báo CEO? | **3 lần** (1 → 5 → 15 phút), không tính vào `attempts` | Mục 1.5 |
| Q6 | Có muốn xử lý luôn cảnh báo `workspace has not been trusted` bằng cách tin cậy thư mục `office/` trong Claude Code không? | **Có** — `vo doctor` sẽ hướng dẫn và kiểm tra lại | Mục 1.8 |
| Q7 | Thứ tự ưu tiên giữa Đợt 2 (tối ưu/UX) và Đợt 3.1 (B2 `ceo_gate`)? | Làm **Đợt 1** trước → **2.1 + 2.2** (giảm token) → **B2** (hộp 1 quyết định) | Lộ trình |

---

## 8. Checklist tiến độ (cập nhật dần khi làm)

### Đợt 1 · Ổn định & chẩn đoán
- [x] 1.1 File lock chống mở 2 `vo serve` (`.vo/server.lock`): xong 22/12/2026, `lock.rs`
- [x] 1.2 Fallback đường dẫn `git`: xong 22/12/2026, `git::find_bin()` + `[git] bin`
- [x] 1.3 Atomic counter cho tên file tạm `write_atomic()`: xong 22/12/2026, test `atomic_write_concurrent_threads`
- [x] 1.4 Củng cố `same_origin()` / CSRF token: xong 22/12/2026 (bắt buộc `Origin`/`Referer` khớp Host, không dùng token), test `same_origin_needs_matching_origin_or_referer`
- [x] 1.5 Auto-retry backoff cho lỗi mạng tạm thời (`ENOTFOUND`, 5xx…): xong 22/12/2026, test `transient_*`
- [x] 1.6 Ghi `model` vào `RUN-*.json` + bổ sung cache đọc & USD quy đổi vào báo cáo tuần: xong 22/12/2026, test `model_from_stream_or_config`, `daily_and_weekly_reports_from_files`
- [x] 1.7 Tách file log thô khỏi git `office/`: xong 22/12/2026, `[backup] include_raw_logs = false` + `.gitignore` tự thêm
- [x] 1.8 Lệnh `vo doctor`: xong 22/12/2026, `doctor.rs`

### Đợt 2 · Tối ưu token, hiệu năng & UX CEO
- [ ] 2.1 Tiền kiểm tra `preflight.rs` (0 token) trước Reviewer
- [ ] 2.2 Phân tầng model cho Reviewer (`sonnet` / `opus`)
- [ ] 2.3 `max_turns` theo vai trò + tối ưu hướng dẫn `analyst`
- [ ] 2.4 Tối ưu `Snapshot::take()`, tái sử dụng `Office` trong `finalize()` / `mcp.rs`, index tăng dần
- [ ] 2.5 Thông báo chủ động (Windows Toast / Webhook)
- [ ] 2.6 UX Web: trang `/knowledge`, diff + `reverted` trên `/runs/{id}`, tìm kiếm `Ctrl+K` (FTS5), sửa `budget_tokens` trên UI, giảm reload cứng, First-Pass Yield trên `/runs`

### Đợt 3 · 3 mảng & mở rộng dài hạn
- [ ] 3.1 B2: Cổng duyệt CEO (`ceo_gate` + `approval`)
- [ ] 3.2 B3: Lịch định kỳ (`[[schedules]]`) + cảnh báo tắc nâng cao
- [ ] 3.3 B4: Đọc web an toàn cho `researcher`
- [ ] 3.4 B5: Lọc từ cấm, render PNG Edge headless, lịch đăng, nhập CSV chỉ số, sổ chi phí ngoài
- [x] 3.5 B6: Git worktree repo thật + chạy test + mở PR draft (nhánh `b6-repo`, DEC-0049; xem PLAN.md mục B6)
- [ ] 3.6 Eval suite hồi quy cho prompt
- [ ] 3.7 Đa provider / fallback runner
- [ ] 3.8 Truy cập từ xa an toàn & đa workspace
