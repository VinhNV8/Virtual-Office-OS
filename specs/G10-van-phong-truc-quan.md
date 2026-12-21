# G10 · Văn phòng trực quan: nhìn là biết chỗ tắc

> Trạng thái: **Đã triển khai** (21/12/2026). CEO cho làm ngay, đồng ý mọi đề xuất Q1–Q7 ở mục 11. Kết quả và chỗ khác với bản nháp ở mục 12.
> Nguồn: [idea_Virtual_Office_OS_v02.md](idea_Virtual_Office_OS_v02.md) mục 3, dòng "Chế độ Văn phòng trực quan (2D/3D nhẹ, tùy chọn)".
> Nối tiếp [PLAN.md](../PLAN.md) (G0–G8) và [G9](G9-trao-doi-giua-nhan-vien.md). Không phụ thuộc G9, nhưng dùng thêm trạng thái của G9 nếu G9 đã có (mục 4.3).

---

## 1. Vấn đề

Hiện đã có đủ dữ liệu để biết công ty đang tắc ở đâu, nhưng nó **nằm rải rác ở 5 chỗ**:

| Thông tin | Đang nằm ở |
|---|---|
| Ai đang chạy, đang gọi công cụ gì | Thanh bên (1 lần chạy), trang Live run |
| Việc nào phải chờ, vì sao (hết chỗ, trùng vùng ghi, hết ngân sách, chờ phụ thuộc) | Trang task, từng task một (`run_button`, `dispatcher::queue`) |
| Task bị chặn, cần CEO | Tổng quan, Cần duyệt |
| Đang bị giới hạn gói, Dispatcher tạm dừng | Thanh bên |
| Token tuần của từng vai trò, từng phòng | Nhân viên AI, Runs & Token |

Muốn trả lời "**hôm nay kẹt ở đâu?**" phải mở 3–4 trang rồi tự ghép lại. Bảng công việc (Kanban) cho biết task ở cột nào, không cho biết **vì sao nó đứng yên**.

## 2. Mục tiêu và ranh giới

**Mục tiêu:** 1 màn hình, mở ra trong 5 giây là trả lời được 3 câu:
1. Phòng nào đang làm, phòng nào đứng?
2. Chỗ đứng đó **vì sao** (lý do thật, lấy từ Dispatcher), và **ai gỡ được** (CEO, Reviewer, hay tự hết sau X phút)?
3. Bấm vào đâu để gỡ?

**Nguyên tắc (theo ý tưởng gốc: "tránh làm 3D nặng gây tốn công bảo trì"):**
- **Chỉ 2D.** Mặt bằng văn phòng vẽ bằng HTML + CSS grid, biểu tượng SVG nội tuyến như các trang hiện có. Không 3D, không canvas/WebGL, không game engine, không sprite, không file ảnh.
- **Không thêm thư viện** (Rust lẫn JS). Dùng askama + `app.js` sẵn có.
- **0 token.** Mọi trạng thái do Rust tính từ dữ liệu đang có. Không gọi agent nào.
- **Không thêm dữ liệu mới trong `office/`.** Không file mới, không trường frontmatter mới. Chỉ là 1 cách **xem** khác.
- **Tuỳ chọn.** Trang mặc định vẫn là Tổng quan và Bảng công việc (ý tưởng gốc: "Chế độ mặc định: Action Board"). Tắt bằng cấu hình thì app chạy y như trước.
- **Trạng thái thật, không trang trí.** Không nhân vật đi lại, không hoạt hình ngoài 1 chấm nhấp nháy khi đang chạy (đã có `.pulse`). Mọi thứ trên màn hình phải ứng với 1 dữ liệu kiểm tra được.

**Không làm ở G10:** 3D, kéo thả bàn ghế, tuỳ biến mặt bằng bằng tay, avatar động, âm thanh, thông báo ra ngoài máy, trạng thái của hệ thống ngoài (render video, PR trên GitHub, API Facebook/YouTube: xem mục 10).

## 3. Ánh xạ ý tưởng → hệ thống hiện tại

Ý tưởng gốc nói "Phòng Dev, Phòng Media, Phòng Studio" và trạng thái "đang render, chờ duyệt PR, kẹt API". Hệ thống hiện tại chưa có các thứ này dưới đúng tên đó, nên G10 dùng cái **đang có thật**:

| Ý tưởng | Hệ thống hiện tại | G10 hiển thị |
|---|---|---|
| Phòng Dev / Media / Studio | Phòng ban trong `vo.toml` (`[depts.*]`): engineering, marketing, sales, finance | **Mỗi phòng ban 1 phòng**, tự sinh từ `vo.toml`. Thêm phòng ban "studio" sau này thì tự có phòng mới, không sửa code |
| (không có) | Vai trò không gắn phòng: PM, Reviewer | 2 phòng chung: **Phòng Kế hoạch** (PM), **Phòng Kiểm duyệt** (Reviewer) |
| Bạn là CEO/Reviewer cuối | Cần duyệt, task `blocked`, kế hoạch chờ duyệt | **Bàn CEO** ở lối vào |
| (không có) | Dispatcher: số chỗ chạy, giới hạn gói, tạm dừng, ngân sách ngày | **Phòng máy** |
| "Đang render" | Task `doing` có lần chạy, sự kiện công cụ mới nhất trong stream | Bàn sáng + dòng "Đang Write outputs/T-0012/kich-ban.md · 4 phút" |
| "Chờ duyệt PR" | Task `review` chờ Reviewer; task chờ CEO | Bàn vàng ở Phòng Kiểm duyệt / Bàn CEO, kèm thời gian đã chờ |
| "Kẹt API" | Lần chạy `rate_limited`, `timeout`, `error`; Dispatcher nghỉ vì giới hạn gói; hết ngân sách | Bàn đỏ + lý do + còn bao lâu tự hết |

## 4. Màn hình `/office`

### 4.1 Bố cục

```
┌─ Văn phòng ───────────────────────────────────── 09:42 · tự cập nhật ─┐
│ ⚠ Chỗ tắc lớn nhất: 3 task chờ review, cũ nhất 5 giờ (T-0011).  [Xem] │
├──────────────┬───────────────────────────────────────────────────────┤
│  BÀN CEO     │  PHÒNG KẾ HOẠCH (PM)      PHÒNG KIỂM DUYỆT (Reviewer) │
│  2 cần duyệt │  ○ Rảnh                   ● T-0011 chờ 5 giờ  ▲ tắc   │
│  1 bị chặn   │                           ● T-0014 chờ 2 giờ          │
│  [Mở]        │                           ● T-0015 chờ 40 phút        │
├──────────────┼───────────────────────────────────────────────────────┤
│  PHÒNG MÁY   │  ENGINEERING              MARKETING                   │
│  Chỗ 2/3     │  ◉ coder · T-0012         ◉ writer · T-0013           │
│  Gói: ổn     │    Edit app.rs · 6 phút     Write kich-ban.md · 2 phút│
│  Ngày 41%    │  ◌ coder · T-0016         ○ analyst · rảnh            │
│  ▶ Đang chạy │    chờ T-0012 (trùng vùng)                            │
│              │  SALES · trống            FINANCE · tắt               │
└──────────────┴───────────────────────────────────────────────────────┘
  Chú giải: ◉ đang chạy  ● chờ người khác  ◌ chờ hệ thống  ▲ tắc  ○ rảnh
```

- **Phòng** = 1 thẻ. Viền và nền nhạt theo **trạng thái xấu nhất** bên trong (mục 5). Tiêu đề phòng ghi số việc mỗi loại.
- **Bàn** = 1 việc (task hoặc REQ) có trong hàng đợi hoặc đang chạy, đặt ở phòng của `dept` của task (`pm`, `reviewer` vào phòng chung của mình). Mỗi bàn: biểu tượng + chữ trạng thái, vai trò, mã task, 1 dòng lý do, thời gian ở trạng thái đó. Bấm bàn → trang task (hoặc Live run nếu đang chạy).
- Mỗi phòng tối đa **5 bàn**, còn lại gộp "và 7 việc khác →" (link sang Bảng công việc lọc theo phòng). Không cuộn trong phòng.
- Phòng không có việc: "Trống". Phòng ban `enabled = false`: mờ, ghi "Tắt".
- **Dải "Chỗ tắc lớn nhất"** trên cùng: đúng 1 dòng, là tắc nghẽn mức cao nhất (mục 5.2), có nút đi tới chỗ gỡ. Không có tắc: "Không có chỗ tắc. N việc đang chạy, M việc trong hàng đợi."

### 4.2 Trạng thái của 1 bàn

5 trạng thái, mỗi trạng thái có **biểu tượng + chữ + màu** (không dựa riêng vào màu):

| Trạng thái | Khi nào (nguồn dữ liệu) | Ví dụ dòng lý do |
|---|---|---|
| ◉ **Đang chạy** | Có trong `active_runs()` | `Edit app/src/x.rs · 6 phút` (sự kiện `tool` mới nhất của `live.rs`) |
| ● **Chờ người** | `review` chờ Reviewer; `blocked`; REQ chờ duyệt kế hoạch; (G9) `waiting` | `Chờ Reviewer · 2 giờ`, `Chờ CEO: thiếu số liệu giá` |
| ◌ **Chờ hệ thống** | Có trong `queue()` với `wait` tự hết: hết chỗ chạy, trùng vùng ghi, chờ `depends_on`, ngân sách đang giữ trước | `Chờ T-0012 xong (trùng vùng ghi)` |
| ▲ **Tắc** | Vượt ngưỡng ở mục 5.1 | `Chờ review 5 giờ (ngưỡng 4 giờ)` |
| ○ **Rảnh** | Vai trò bật, không có việc | Chỉ hiện trong dòng nhân viên của phòng, không chiếm bàn |

Dòng lý do **dùng lại đúng chữ** mà Dispatcher/`run_button` đang sinh, không viết lại logic. Cần thì tách hàm chung (mục 7).

### 4.3 Khi đã có G9

Nếu G9 đã chạy (`[room] enabled = true`): task `waiting` là "Chờ người", lý do lấy từ chủ đề mở (`Chờ @pm trả lời · TH-0004 · 30 phút`). Bàn CEO đếm thêm "Cần CEO trả lời". Chưa có G9 thì bỏ qua, không lỗi.

### 4.4 Phòng máy và Bàn CEO

- **Phòng máy:** chỗ đang dùng / số chỗ (`workers_label()`), Dispatcher chạy / tạm dừng (`.vo/dispatcher-paused`), giới hạn gói (đang nghỉ, còn X phút), token ngày đã dùng / ngân sách, báo cáo đang chờ viết. Nút Tạm dừng / Tiếp tục dùng lại form POST hiện có.
- **Bàn CEO:** số việc cần duyệt, bị chặn, kế hoạch chờ duyệt, lỗi dữ liệu (`nav.errors`). Bấm → `/decisions`. Đây là chỗ duy nhất trên màn hình có nút hành động ngoài Phòng máy: G10 **không** thêm nút Duyệt/Trả lại trực tiếp trên bàn (tránh bấm nhầm trên màn hình tổng quan; duyệt vẫn ở trang task như G4).

## 5. Phát hiện chỗ tắc (Rust, 0 token)

### 5.1 Luật

Chạy mỗi lần dựng dữ liệu màn hình. Ngưỡng nằm trong `vo.toml` (mục 6), số dưới đây là mặc định.

| # | Chỗ tắc | Điều kiện | Ai gỡ | Mức |
|---|---|---|---|---|
| T1 | **Dispatcher tạm dừng** | Có `.vo/dispatcher-paused` và hàng đợi có việc sẵn sàng | CEO | Cao |
| T2 | **Giới hạn gói** | Đang nghỉ vì `rate_limited` | Tự hết sau X phút | Cao |
| T3 | **Hết ngân sách** | Việc sẵn sàng bị chặn vì ngân sách ngày / tuần vai trò / tuần phòng (không tính "đang giữ trước") | CEO (nâng ngân sách) hoặc chờ sang ngày/tuần | Cao |
| T4 | **Chờ CEO lâu** | Task `blocked` hoặc kế hoạch chờ duyệt quá `ceo_hours` (8 giờ) | CEO | Cao |
| T5 | **Dồn review** | ≥ `review_pile` (3) task `review`, hoặc task `review` cũ nhất quá `review_hours` (4 giờ) | Reviewer (Dispatcher), hoặc CEO xem vì sao Reviewer không chạy | Trung bình |
| T6 | **Chạy quá lâu / im lặng** | Lần chạy đã quá 70% `timeout_minutes`, hoặc không có sự kiện mới trong `silent_minutes` (5 phút) | Tự hết khi quá giờ; CEO bấm Dừng | Trung bình |
| T7 | **Lần chạy trước không có kết quả** | `dispatcher::stalled()` trả lý do | CEO | Trung bình |
| T8 | **Bị trả lại nhiều** | `attempts ≥ 1` và đang `todo` lại | Tự chạy lại; CEO xem nếu lặp | Thấp |
| T9 | **Nút thắt phụ thuộc** | 1 task chưa xong mà ≥ 2 task khác đang chờ nó qua `depends_on` | Không ai, chỉ để biết; ưu tiên task đó | Thấp |
| T10 | **Kẹt chỗ chạy** | Có việc sẵn sàng chờ vì hết chỗ quá `slot_wait_minutes` (30 phút) | Tự hết; CEO nâng `max_workers` nếu lặp | Thấp |

Chờ vì trùng vùng ghi, chờ `depends_on` dưới ngưỡng, chờ chỗ dưới ngưỡng là **bình thường**: hiện "Chờ hệ thống", không phải tắc.

### 5.2 Xếp hạng

Dải "Chỗ tắc lớn nhất" lấy mục có mức cao nhất. Cùng mức thì việc ưu tiên cao hơn (`priority`), rồi chờ lâu hơn. Phòng lấy mức cao nhất trong các bàn của nó. T1–T3 ảnh hưởng cả công ty: tô Phòng máy và hiện ở dải trên cùng, không tô từng bàn.

### 5.3 "Thời gian ở trạng thái"

Lấy từ dòng Log cuối đổi trạng thái của task (bảng `events` trong `index.db`). Đang chạy thì tính từ lúc bắt đầu RUN. Không có dòng Log phù hợp: không hiện thời gian (không đoán).

## 6. Cấu hình

```toml
[office_view]
enabled = true            # G10: hiện mục "Văn phòng" trên thanh bên. false = ẩn trang, app như trước
ceo_hours = 8             # T4
review_pile = 3           # T5
review_hours = 4          # T5
silent_minutes = 5        # T6
slot_wait_minutes = 30    # T10
```

Thiếu mục `[office_view]` = dùng mặc định, `enabled = true`. Agent không đọc mục này.

## 7. Kỹ thuật

| Phần | Làm |
|---|---|
| `src/office_view.rs` (mới) | Hàm thuần `build(office, cfg, queue, active_runs, now) -> OfficeView`: gom phòng, bàn, luật T1–T10. Không đọc đĩa, không có trạng thái riêng → dễ unit test |
| Tái dùng | `dispatcher::queue()` (lý do chờ), `dispatcher::stalled()`, `run_button` (tách phần lý do ra hàm dùng chung cho cả trang task và `/office`), `agent_line()` (Rảnh/Đang làm), `live.rs` (sự kiện cuối của lần chạy) |
| Route | `GET /office` (trang, askama `office.html`) và `GET /api/office` (JSON cùng dữ liệu) |
| Tự cập nhật | `app.js`: trang `/office` hỏi `/api/office` mỗi 2 giây và thay nội dung từng phòng, **không tải lại cả trang** (thời gian "6 phút" phải chạy, không nhấp nháy). Các trang khác giữ cơ chế `/api/version` như cũ |
| CSS | Thêm vào `app.css`: lưới phòng (`grid-template-columns: repeat(auto-fill, minmax(280px, 1fr))`), 5 lớp trạng thái dùng lại biến màu `dot-*`, `st-*` hiện có. Màn hẹp: 1 cột, Bàn CEO và Phòng máy lên đầu |
| Thanh bên | Mục "Văn phòng" ngay dưới "Tổng quan", có huy hiệu đỏ khi có chỗ tắc mức Cao |
| Truy cập | Mỗi phòng là `<section aria-labelledby>`, mỗi bàn là `<a>` có chữ trạng thái đầy đủ. Khu cập nhật có `aria-live="polite"` chỉ cho dải "Chỗ tắc lớn nhất" (không đọc lại cả màn mỗi 2 giây) |

Ước lượng: **2–3 ngày**. Phần lớn là `office_view.rs` + test; giao diện là 1 template.

## 8. Test

Unit test cho `office_view::build` với dữ liệu dựng tay (không cần fake-claude):

1. Mỗi phòng ban trong `vo.toml` có 1 phòng; thêm `[depts.studio]` → có phòng Studio; phòng tắt hiện "Tắt".
2. Task `review` 5 giờ → T5, mức Trung bình; 3 task `review` mới → T5 theo số lượng.
3. Dispatcher tạm dừng + có việc sẵn sàng → T1 lên dải trên cùng, hơn mọi T5.
4. Giới hạn gói → T2, có "còn X phút"; không tô bàn.
5. Chờ trùng vùng ghi 2 phút → "Chờ hệ thống", **không** tắc. Chờ chỗ 31 phút → T10.
6. Lý do chờ trên `/office` giống hệt chữ trên trang task cùng task.
7. Không có dòng Log đổi trạng thái → không hiện thời gian, không panic.
8. Phòng có 8 việc → 5 bàn + "và 3 việc khác".
9. G9 chưa có → không lỗi; G9 có, task `waiting` → "Chờ người" với mã chủ đề.

Test tích hợp (`tests/web.rs`):

10. `GET /office` và `/api/office` trả 200 với `tests/fixtures/office-sample/`.
11. Chạy 1 task bằng fake-claude kịch bản `slow` → `/api/office` có bàn "Đang chạy" với sự kiện công cụ mới nhất; xong thì bàn biến mất.
12. `[office_view] enabled = false` → `/office` trả 404, thanh bên không có mục.
13. `cargo clippy` sạch, toàn bộ test cũ vẫn chạy.

## 9. Tiêu chí xong (DoD)

- [ ] Mọi test ở mục 8 qua.
- [ ] Chạy thật 1 ngày với `workers = "auto"`: CEO mở `/office` và tự nói được chỗ tắc (nếu có) mà không mở trang khác.
- [ ] So sánh: mỗi chỗ tắc trên `/office` đều kiểm tra lại được ở trang task / Runs tương ứng (không có cảnh báo "ma").
- [ ] Không thêm crate, không thêm file JS/CSS mới, không thêm file trong `office/`.
- [x] PLAN.md có mục G10; `memory/decisions.md` có các DEC của mục 11.

## 10. Để sau

- **Nguồn trạng thái ngoài:** khi có pipeline thật (dựng video, PR trên Git, lịch đăng Facebook/YouTube), mỗi nguồn ghi 1 dòng trạng thái vào `runs/` hoặc 1 file `.vo/external/*.json`, rồi `/office` hiện thêm bàn "Đang render 62%", "PR #12 chờ duyệt", "API YouTube lỗi 403". Đây đúng là 3 ví dụ của ý tưởng gốc; G10 chỉ chừa chỗ, chưa làm vì chưa có pipeline nào.
- Lịch sử tắc nghẽn: "tuần này tắc ở đâu nhiều nhất" trong báo cáo tuần (G7).
- Thông báo ra ngoài khi có tắc mức Cao (gộp với việc thông báo `@ceo` ở G9 mục 16).
- Bản 2.5D nhìn nghiêng (isometric bằng CSS transform) **chỉ khi** CEO thấy bản 2D khó đọc. Không làm 3D thật.

## 11. Quyết định cần CEO chốt

| # | Câu hỏi | Đề xuất | Lý do |
|---|---|---|---|
| Q1 | 2D hay 3D | **Chỉ 2D**, HTML + CSS, không thư viện | Đúng tinh thần ý tưởng gốc: rẻ bảo trì, đọc nhanh |
| Q2 | Phòng chia theo gì | Theo **phòng ban** trong `vo.toml` + 2 phòng chung (Kế hoạch, Kiểm duyệt) + Bàn CEO + Phòng máy | Tự sinh, thêm phòng ban không sửa code. "Dev/Media/Studio" = đặt tên phòng ban cho khớp |
| Q3 | Đổi tên phòng ban cho khớp ý tưởng (engineering → Dev, marketing → Media, thêm studio cho YouTube)? | **Chưa đổi ở G10.** Nếu muốn, làm thành việc riêng: thêm `label` hiển thị trong `[depts.*]`, không đổi mã | Đổi mã phòng ban đụng mọi task cũ và prompt |
| Q4 | Trang mặc định | Giữ **Tổng quan**. `/office` là mục riêng | Ý tưởng gốc: Action Board là mặc định |
| Q5 | Có nút Duyệt/Trả lại ngay trên bàn không | **Không** ở G10, chỉ đi tới trang task | Tránh bấm nhầm trên màn tổng quan |
| Q6 | Ngưỡng tắc | Như mục 6 | Chỉnh sau 1–2 tuần dùng thật |
| Q7 | Đánh số | Gọi việc này là **G10**; các mục "Để sau (G10)" của G9 mục 16 đổi thành G11 | G9 mới chỉ chừa tên G10, chưa có nội dung |

---

## 12. Kết quả triển khai (21/12/2026)

**Code:**
- `app/src/office_view.rs` (mới): hàm thuần `build(&Input) -> View`, gồm phòng, bàn, luật T1–T10 và xếp hạng. `wait_kind()` phân loại lý do chờ nguyên văn của Dispatcher, không viết lại luật chạy.
- `app/src/config.rs`: mục `[office_view]` (mục 6). Thiếu mục = bật, ngưỡng mặc định.
- `app/src/web/pages.rs`: `office_input()` gom dữ liệu từ index, hàng đợi, lần chạy đang diễn ra. Thanh bên có mục **Văn phòng**, kèm huy hiệu đỏ khi có chỗ tắc mức Cao.
- `app/src/web/data.rs`: `last_event_at()`, giờ dòng Log cuối của mỗi task/REQ.
- Route: `GET /office` (trang), `GET /office/live` (phần thân, trang hỏi lại mỗi 2 giây rồi thay vào), `GET /api/office` (JSON). Tắt thì cả 3 trả 404.
- `app/templates/office.html`, `office_body.html`; CSS thêm vào `app.css`; `app.js` thêm vòng hỏi `/office/live` (không tải lại cả trang, không thay khi đang dùng bàn phím trong vùng đó).
- Không thêm crate, không thêm file JS/CSS, không thêm file nào trong `office/`.

**Khác với bản nháp:**
- **Phòng ban không có dòng nhân viên "rảnh".** Vai trò không gắn với phòng ban nên không biết ai "thuộc" phòng nào. Chỉ Phòng Kế hoạch (PM) và Phòng Kiểm duyệt (Reviewer) có dòng trạng thái người.
- **"Thời gian ở trạng thái" = từ dòng Log cuối của task** (mục 5.3), không lọc riêng dòng đổi trạng thái. Task chưa có dòng Log đọc được thì không hiện thời gian.
- **T3 (hết ngân sách) tô ở bàn bị chặn và lên dải trên cùng**, không tô Phòng máy. Lý do: ngân sách tuần của 1 vai trò hay 1 phòng ban chỉ chặn việc của vai trò đó, không chặn cả công ty. Phòng máy vẫn hiện % token ngày.
- **Bàn đang chạy bị T6 vẫn hiện ▲ Tắc** (thay cho ◉), bấm vào mở Live run.
- Thêm khối **"Mọi chỗ tắc"** dưới lưới phòng khi có từ 2 chỗ tắc trở lên.

**Test:** 11 unit test trong `office_view.rs`, 4 test tích hợp trong `app/tests/office_view.rs` (trang, phần thân, JSON, tắt bằng cấu hình, bàn đang chạy theo lần chạy thật bằng fake-claude kịch bản `hang`, lý do chờ trùng chữ với hàng đợi trên Tổng quan). Toàn bộ test cũ vẫn chạy. **Chưa chạy được `cargo clippy`**: máy chưa cài component clippy.

**Thử trên dữ liệu thật** (bản sao `office/`, Dispatcher tạm dừng): 0 lỗi dữ liệu, các phòng ban `software`, `facebook`, `youtube` của B1 tự có phòng. Giả lập 3 task chờ review và 1 task bị chặn thì T1 (Dispatcher tạm dừng, Cao) đứng trước T5 (dồn review, Trung bình), Phòng Kiểm duyệt tô vàng, thanh bên có huy hiệu 1.

**Còn lại:**
- [x] DEC-0035, DEC-0036 trong `office/memory/decisions.md`, mục `[office_view]` trong `office/vo.toml` (commit `03eb8a5` của `office/`, ghi lúc Dispatcher tạm dừng, không có lần chạy nào).
- [x] `bin/vo.exe` mới (build từ HEAD + riêng thay đổi G10, không lẫn G9.2 đang làm dở), đã mở lại `vo serve` cổng 7878. Bản cũ giữ ở `bin/vo.exe.truoc-G10`.
- [ ] Chạy thật 1 ngày, chỉnh ngưỡng (Q6).
- [x] G9 mục 16 không còn nhắc G10 (đã đổi thành "Để sau (sau G9, chưa xếp giai đoạn)").
- Màn hẹp (< 700px): lưới phòng xuống 1 cột, nhưng thanh bên 240px của cả app chưa thu gọn được (có từ trước, mọi trang đều vậy).
