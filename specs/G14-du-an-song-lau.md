# G14 · Dự án sống lâu: mỗi yêu cầu là 1 đợt

## 1. Vấn đề (đo trên office ngày 22/12/2026)

| Chỉ số | Giá trị |
|---|---|
| Dự án | 13, tất cả `done` |
| Việc trung bình mỗi dự án | khoảng 2,4 |
| Dự án chỉ có 1 việc | 5/12 (P-001, P-007, P-009, P-010, P-011) |
| Yêu cầu so với dự án | luôn 1 yêu cầu ra 1 dự án |

Nguyên nhân:
- `pm.md` dặn "biến REQ thành **1 dự án**".
- Phần sau điểm ⛳ phải giao bằng REQ mới, và REQ mới đó lại thành dự án mới. Kết quả là P-003 → P-004 và P-011 → P-012 bị tách đôi.
- Việc vận hành (giao ban, điều tra lỗi, đo chi phí) cũng thành dự án riêng.

Hệ quả:
- Phòng dự án bị cắt theo từng giai đoạn, trao đổi cũ không đi theo.
- Trang Dự án chỉ là danh sách phiếu đã xong.
- Không đo được tổng token của một mục tiêu.
- Repo code (B6) không có dự án sống lâu để gắn.

## 2. Mô hình mới

**Dự án → Đợt (= 1 REQ) → Việc.**

| File | Trường | Ý nghĩa |
|---|---|---|
| `project.md` | `requests: [REQ-a, REQ-b]` | Các đợt, cũ trước mới sau. Dự án cũ ghi `request: REQ-a` vẫn đọc được (coi là 1 đợt). |
| `project.md` | `ongoing: true` (tuỳ chọn) | Dự án thường trực: luôn `active`, Reviewer không đóng. |
| task | `request: REQ-b` (tuỳ chọn, sau `project`) | Đợt sinh ra task. Task cũ không có trường này. |

Luật kiểm tra (`vo validate`, mức lỗi):
- Mỗi REQ trong `requests` phải tồn tại.
- Một REQ chỉ thuộc một dự án.
- REQ ghi `project: P`, thì `requests` của P phải có REQ đó (lỗi báo ở file REQ).
- `request` của task phải tồn tại và nằm trong `requests` của dự án của task.

Mức cảnh báo: dự án thường trực mà đang `done` hoặc `proposed`.

## 3. Hành vi

| Chỗ | Hành vi |
|---|---|
| Điều kiện chạy (`runner::check`, nút ▶, Điều phối) | Task có `request` mà REQ chưa `approved`/`done` thì chờ: "Đợt REQ-x chưa được duyệt kế hoạch". Dự án đang chạy vẫn nhận đợt mới mà không chạy nhầm việc chưa duyệt. |
| Duyệt kế hoạch | Dự án `proposed` hoặc `done` → `active`. Đợt thêm vào dự án cũ thì DEC ghi "Duyệt đợt REQ-x của P-y". |
| Từ chối | Dự án chỉ có đợt này (và không thường trực): huỷ dự án như cũ. Dự án có đợt khác: chỉ huỷ các việc của đợt; dự án mở lại cho đợt này mà không còn việc mở nào thì trả về `done`. |
| Guard lượt `/plan` | PM được đổi `project.md` khác `done → active` (mở lại dự án). Task PM tạo trong dự án đã có phải ghi `request: <REQ đang lập>`; ghi sai REQ là vi phạm. |
| Guard lượt `/review` | Reviewer không được đổi dự án `ongoing: true` sang `done`. |
| Hồ sơ lượt `/plan` | Rust nạp sẵn bảng "Dự án đang có" (tối đa 15 dự án: đang mở trước, mới trước, kèm đợt, tiến độ, mục tiêu). PM không phải tự Glob. |
| Giao ban tuần | Có dự án thường trực đang `active` thì giao ban là 1 task trong đó, kèm 1 dòng Log ở `project.md`. Không có thì mở dự án giao ban riêng như cũ. |
| Trang Dự án | Danh sách chia 3 nhóm (Thường trực, Đang mở, Đã xong), có số đợt. Chi tiết dự án nhóm việc theo đợt, mới nhất ở trên. Mỗi đợt có trạng thái REQ, tiến độ và token; đợt đã xong thì thu gọn. Task cũ không ghi đợt trong dự án có nhiều đợt nằm ở nhóm "Việc khác". |
| Cần duyệt, Tổng quan | Thẻ kế hoạch chỉ liệt kê việc của đợt. Có nhãn "Thêm đợt" và ngân sách của đợt khi kế hoạch thêm vào dự án đang có. |

Index: `projects.request_id` lưu `requests` nối bằng dấu phẩy, thêm cột `projects.ongoing` và `tasks.request_id`. DB được dựng lại mỗi lần reindex, nên không cần bước chuyển dữ liệu.

## 4. Phía office (nhánh `g14-du-an-song-lau` của repo `office/`)

- `agents/roles/pm.md`:
  - Mục mới "Chọn dự án: thêm đợt hay mở dự án mới", với 4 bước xét theo thứ tự.
  - Cách thêm đợt vào dự án đã có.
  - Quyền ghi `project.md` của dự án đã có.
  - Đặt tên dự án theo mục tiêu, không theo việc của đợt đầu.
  - Phần sau điểm ⛳ là đợt mới của cùng dự án.
- `agents/roles/reviewer.md`: đóng **đợt** (REQ) khi mọi việc cùng `request` đã xong. Đóng dự án khi mọi đợt đã xong, trừ dự án thường trực.
- `CLAUDE.md`, `AGENTS.md`: giải thích các trường `requests`, `request`, `ongoing`.
- `templates/project.md`, `templates/task.md`: thêm `requests`, `request`, cột Đợt.
- `projects/P-014-van-hanh/project.md`: dự án thường trực "Vận hành văn phòng".

Dự án cũ **không chuyển file**, vì mã P-/T- đã nằm trong Log, DEC, phòng dự án và RUN.

## 5. Triển khai (phải đi cùng nhau)

vo.exe cũ coi `project.md` thiếu `request` là lỗi. Nếu đưa quy tắc PM mới hoặc P-014 lên trước vo.exe mới, lượt `/plan` sẽ bị hoàn tác.

1. Chờ server không có lần chạy nào: không có tiến trình con của `vo.exe … serve`.
2. Dừng server. Giữ bản cũ thành `bin/vo.exe.truoc-G14`. Chạy `dong-goi.cmd` (build từ working tree).
3. Trong `office/`, chạy `git merge --no-ff g14-du-an-song-lau`.
4. Chạy `vo validate`: phải 0 lỗi.
5. Mở lại server bằng `start.bat`, với git trên PATH.

## 6. Đo sau khi chạy

Sau 5 yêu cầu mới, đo:
- Bao nhiêu yêu cầu được thêm đợt vào dự án cũ.
- Bao nhiêu yêu cầu mở dự án mới.
- Bao nhiêu yêu cầu vào P-014.
- PM có chọn sai dự án không (CEO ghi khi duyệt).

Nếu P-014 thành "thùng rác" (hơn một nửa số yêu cầu vào đó), siết bước 3 trong `pm.md`.

Test: `app/tests/waves.rs` (13 test).
