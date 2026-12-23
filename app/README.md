# app/: code Rust của Virtual Office OS

Đã xong **G2** (lõi: đọc, kiểm tra, index), **G3** (web xem), **G4** (CEO điều hành trên web) **G5** (Runner: bấm nút cho agent chạy bằng Claude, xem log trực tiếp, Dừng) **G6** (Dispatcher tự giao việc theo hàng đợi, tạm dừng khi bị giới hạn gói, nút Tạm dừng / Tiếp tục) **G7** (báo cáo ngày/tuần tự động, khôi phục khi app tắt đột ngột, sao lưu, đóng gói) và **G9** (phòng dự án: nhân viên AI hỏi, trả lời, đề xuất việc qua MCP; CEO nhắn trên web; họp đứng tự động). Xem [../PLAN.md](../PLAN.md).

```bash
cargo build --release              # ra target/release/vo.exe (hoặc ../dong-goi.cmd → ../bin/vo.exe, rồi ../start.bat)
vo serve                           # mở http://127.0.0.1:7878 (tự cập nhật khi sửa file)
vo validate                        # kiểm tra toàn bộ office/, có lỗi thì mã thoát 1
vo reindex                         # dựng lại office/.vo/index.db
vo list tasks --status todo        # cũng có: projects, requests; lọc --owner, --project
vo report daily [--date 2026-12-03] # viết reports/daily/<ngày>.md (weekly: reports/weekly/<năm>-W<tuần>.md)
vo standup                         # xem trước tin họp đứng hôm nay (G9.6), không ghi gì
vo backup                          # git bundle toàn bộ lịch sử office/ vào [backup] dir (mặc định ../backups)
vo doctor                          # kiểm tra môi trường: claude, git, tin cậy thư mục, sao lưu, bản đóng gói (G11 1.8), có LỖI thì mã thoát 1
cargo test                         # test nhanh
cargo test --release --test office -- --ignored   # đo 500 file
```

| File | Việc |
|---|---|
| `src/frontmatter.rs` | Tách YAML frontmatter (chịu BOM, CRLF) |
| `src/model.rs` | Kiểu dữ liệu, đọc trường kèm số dòng, đọc Log và tiêu chí |
| `src/config.rs` | Đọc `vo.toml` |
| `src/store.rs` | Quét `office/`, ghi file an toàn (file tạm + đổi tên) |
| `src/rules.rs` | Kiểm tra ID, tham chiếu, vòng phụ thuộc, trạng thái |
| `src/index.rs` | Index SQLite |
| `src/web/` | Web UI: `mod.rs` (route), `pages.rs` (dữ liệu từng trang), `data.rs` (đọc SQLite), `fmt.rs` (định dạng, Markdown) |
| `src/ops.rs` | Thao tác của CEO: chỉ ghi file `.md`, thêm mục DEC (G4) |
| `src/edit.rs` | Đổi 1 trường frontmatter, thêm 1 dòng Log, giữ nguyên phần còn lại của file |
| `src/git.rs` | Mỗi thao tác CEO là 1 commit `ceo: ...` trong `office/` |
| `src/runner.rs` | Runner: kiểm tra điều kiện + giao việc, gọi `claude -p`, Dừng/timeout (kill cả cây), ghi RUN (G5) |
| `src/dispatcher.rs` | Hàng đợi Dispatcher: thứ tự chạy, lý do chờ, chống chạy lại việc không tiến triển (G6). Vòng lặp nằm ở `web/mod.rs` (`tick`, `spawn_dispatcher`) |
| `src/guard.rs` | Chụp file trước/sau lần chạy, kiểm tra phạm vi ghi, hoàn tác |
| `src/live.rs` | Đổi stream-json thành dòng dễ đọc cho màn Live |
| `src/report.rs` | Báo cáo ngày/tuần từ file (không dùng AI), lịch tự viết và viết bù (G7) |
| `src/backup.rs` | Sao lưu `git bundle`, giữ N bản mới nhất, tuỳ chọn đẩy remote (G7) |
| `src/lock.rs` | Khoá đơn phiên `.vo/server.lock`: mỗi `office/` chỉ 1 `vo serve` (G11 1.1) |
| `src/doctor.rs` | `vo doctor`: kiểm tra môi trường, in OK / CẢNH BÁO / LỖI kèm cách sửa (G11 1.8) |
| `src/room.rs` | Phòng dự án (G9): đọc/ghi nhật ký `.jsonl`, luật gửi tin, trạng thái chủ đề (ai đang được chờ) |
| `src/mcp.rs` | MCP server stdio `vo mcp` cho 1 lần chạy agent: công cụ `room_read`, `room_post` |
| `src/standup.rs` | Họp đứng tự động mỗi ngày (G9.6), 0 token |
| `src/web/room.rs` | Trang `/room`, `/room/TH-…`, CEO nhắn, nút Bỏ qua, phần phòng ở trang task/lần chạy |
| `src/bin/fake-claude.rs` | Claude giả cho test (chọn kịch bản bằng dòng `fake: …` trong task). Kịch bản phòng dự án gọi `vo mcp` bằng JSON-RPC thật |
| `src/watch.rs` | Theo dõi `office/`, file đổi thì dựng lại index |
| `templates/`, `static/` | HTML (askama, kiểm tra lúc biên dịch), CSS, JS. Nhúng vào `vo.exe` |
| `src/claude_output.rs` | Đọc kết quả `claude -p` (DEC-0016), dùng ở G5 |
| `tests/office.rs` | Test với dữ liệu thật G1, cố tình làm hỏng từng chỗ |
| `tests/web.rs` | Test mọi trang web, chặn đường dẫn, chống chèn HTML |
| `tests/dispatcher.rs` | Test Dispatcher bằng fake-claude: thứ tự hàng đợi, 1 REQ tự chạy tới xong, cổng duyệt, giới hạn gói, vượt ngân sách, không chạy lại việc kẹt, Tạm dừng |
| `tests/operations.rs` | Test vận hành (G7): khôi phục sau khi tắt đột ngột, commit dở, báo cáo, lịch báo cáo, sao lưu, thêm phòng ban chỉ bằng file |
| `tests/runner.rs` | Test Runner bằng fake-claude: làm đúng, sai phạm vi, sai trạng thái, Dừng, timeout, rate limit, lỗi |
| `tests/ceo.rs` | Test thao tác CEO: file, DEC, commit git, khoá task `doing`, chặn form từ trang lạ |
| `tests/room.rs` | Test phòng dự án (G9): luật gửi, nhật ký + index, MCP, hỏi → chờ → trả lời → chạy tiếp, việc phát sinh, web của CEO, họp đứng |

| Đường dẫn | Dùng ở | Nội dung |
|---|---|---|
| `scripts/capture-claude-output.sh` | G0.3, G0.4 | Ghi output thật của `claude -p` vào `tests/fixtures/claude-output/`, kiểm tra flag |
| `scripts/run-task.sh` | G1.5 | Chạy `/plan`, `/work`, `/review` bằng `claude -p`, giống Runner sẽ làm |
| `tests/fixtures/claude-output/` | G2, G5 | Output mẫu thật để viết parser |
| `tests/fixtures/office-sample/` | G2 | Bản sao dữ liệu công ty sau G1 để test |

Crate đọc YAML: `serde-saphyr` (DEC-0014).
