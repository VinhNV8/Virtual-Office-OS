# G17 · Giao việc bằng trò chuyện

> Trạng thái: **CEO đã chốt mục 7** (22/12/2026, trong phiên Claude Code). **Đợt 1 đang chạy** từ 23/12/2026 09:38 (main 73068c3, office 9da91c3). Chờ CEO thử thật và nghiệm thu. **Đợt 2 (A + B + D): CEO duyệt spec 23/12/2026, đã code xong và qua toàn bộ test** trên nhánh `g17-dot2` (mục 5), chưa merge. CEO chọn hướng "Cách 1": mỗi lượt gửi lại toàn bộ lịch sử chat, không dùng `--resume`.
> Lý do: form Giao việc (`/inbox/new`) bắt CEO tự tách yêu cầu thành tên, kết quả, ràng buộc. Yêu cầu mơ hồ thì PM phải đoán, hoặc hỏi lại trong phòng dự án sau khi đã lập kế hoạch, nên mất thêm 1 vòng.
> Chưa có DEC. Ghi DEC khi CEO nghiệm thu Đợt 1.

---

## 1. Ý chính

- **CEO nói, PM hỏi lại, rồi PM đưa bản nháp.** CEO gõ tự nhiên. PM hỏi những gì còn thiếu, mỗi lần 1–3 câu. Đủ thông tin thì PM đưa **thẻ Bản nháp yêu cầu**, có đúng các ô của form hiện nay.
- **Chỉ CEO tạo được REQ.** Agent không ghi file nào. CEO bấm **Giao việc** trên thẻ thì server mới tạo `inbox/REQ-xxxx.md`, bằng đúng `Ceo::create_request` như form. Từ đó trở đi, luồng Plan và duyệt kế hoạch chạy như cũ.
- **Nhật ký là gốc.** Hội thoại là 1 file JSONL ở `office/chat/`, chỉ ghi thêm, giống nhật ký phòng dự án (DEC-0031). Không có cơ sở dữ liệu mới.
- **Không giữ phiên CLI (Cách 1).** Mỗi lượt là 1 lần chạy mới, prompt chứa lại cả hội thoại. Chạy được với cả 3 bộ não (Claude, Codex, Antigravity), và không cần MCP.
- **Form cũ vẫn còn.** Trang chat có link "Điền form" sang `/inbox/new`.

## 2. Hiện trạng (22/12/2026)

| Có sẵn | Ở đâu | G17 dùng để |
|---|---|---|
| Tạo REQ, kiểm tra ô | `ops.rs` `NewRequest::check`, `Ceo::create_request`, `render_request_by` | Tạo REQ khi bấm Giao việc |
| Bắt đầu lần chạy, guard, commit | `web/mod.rs` `start_run_as`, `finish_run` | Mỗi lượt PM trả lời |
| Sự kiện trực tiếp của lần chạy | `live.rs`, `/api/runs/{id}`, `data-live` trong `run.html` + `app.js` | Hiện chữ PM đang viết |
| Bối cảnh đội và dự án | `runner.rs` `plan_context`, `profile` (`team_context` từ G16 Đợt 2) | Nạp cho PM trong lượt trò chuyện |
| Thao tác CEO an toàn khi agent đang chạy | `AppState::apply` (đánh dấu file vào `external`) | Ghi tin của CEO |
| Lệnh có sẵn | `.claude/commands/{plan,work,review,reply}.md` | Thêm `intake.md` |

Chưa có: trang chat, lệnh `Cmd::Intake`, thư mục `office/chat/`.

## 3. Luồng của CEO

1. Ở `/inbox`, nút **Giao việc mới** mở `/chat/new`, thay cho form. Bên cạnh có link nhỏ "Điền form".
2. CEO gõ tin đầu tiên rồi bấm Gửi (Enter để gửi, Shift+Enter để xuống dòng). Server tạo `CHAT-xxxx`, ghi tin của CEO, rồi bắt đầu lượt trả lời của PM.
3. Khung chat hiện ngay dòng "PM đang trả lời…", sau đó chữ PM hiện dần. Trong lúc PM trả lời, ô nhập bị khoá và có nút **Dừng**.
4. PM hỏi lại, CEO trả lời. Cứ thế cho tới khi PM thấy đủ thông tin.
5. PM gửi thẻ **Bản nháp yêu cầu**: tên, ưu tiên, hạn, kết quả mong muốn, ràng buộc, ghi chú, ô "Duyệt kế hoạch trước khi làm". Mọi ô sửa được ngay trên thẻ.
6. CEO có 3 lựa chọn:
   - Bấm **Giao việc**: server tạo REQ. Chat hiện dòng "Đã tạo REQ-0042" kèm link, và hội thoại khoá lại.
   - Gõ tiếp để PM sửa: PM gửi thẻ mới, thẻ cũ mờ đi.
   - Bấm **Đóng** để bỏ hội thoại. Không tạo REQ nào.

## 4. Đợt 1 (chi tiết)

### 4.1 File hội thoại

`office/chat/CHAT-0001.jsonl`. Mã tiếp theo là số lớn nhất hiện có + 1 (như `next_request_id`). Mỗi dòng là 1 tin:

```json
{"id":"CHAT-0001-03","ts":"2026-12-22T17:05:12","from":"pm","kind":"nhap","text":"…","run":"RUN-20261222-170458",
 "draft":{"title":"…","priority":"medium","deadline":"","outcome":"…","constraints":["…"],"notes":"…","needs_plan_approval":true}}
```

- `from`: `ceo`, `pm` hoặc `system`.
- `kind`:
  - `tin`: tin thường.
  - `nhap`: tin có bản nháp hợp lệ.
  - `loi`: lần chạy lỗi, hết giờ hoặc chạm giới hạn.
  - `giao`: đã tạo REQ, có thêm trường `req`.
  - `dong`: CEO đóng hội thoại.
- Trạng thái hội thoại tính từ các tin, không lưu riêng: `mo`, `dang_tra_loi` (có lần chạy intake đang diễn ra), `da_giao`, `da_dong`.
- Giới hạn: mỗi tin tối đa `[intake] max_text` ký tự; mỗi hội thoại tối đa `[intake] max_turns` lượt của PM. Hết lượt thì PM gửi bản nháp tốt nhất có thể, kèm câu "đã hết lượt hỏi".

### 4.2 Ghi file và commit

- **Tin của CEO** (gửi, sửa và giao, đóng) đi qua `AppState::apply`. Mỗi thao tác là 1 commit `ceo: trò chuyện CHAT-xxxx`. Vì đi qua `apply()`, các lần chạy khác đang diễn ra không bị guard đổ lỗi.
- **Tin của PM** do server ghi, không phải agent. Trong `finish_run`, **sau bước guard**, server thêm tin PM vào file chat và thêm file đó vào danh sách file của commit lần chạy. Guard của chính lần chạy intake không thấy file này, vì nó được ghi sau khi guard đã kiểm.
- **Giao việc** gộp 3 thứ vào 1 commit: tạo REQ, thêm tin `giao` vào chat, và ghi vào REQ:
  - Dòng Log đầu: `[ceo] Giao việc qua trò chuyện CHAT-xxxx` (dùng `render_request_by`).
  - Mục Ghi chú thêm: dòng `Hội thoại: chat/CHAT-xxxx.jsonl`, để PM đọc lại khi lập kế hoạch.

### 4.3 Lượt trả lời (`Cmd::Intake`)

- Đích là `CHAT-xxxx`; nhãn là "Trò chuyện giao việc". Lần chạy hiện trên `/runs` như các lần chạy khác.
- **Vai trò:** `pm`, dùng hồ sơ `agents/roles/pm.md` để PM hiểu đội và quy trình. Model lấy theo `[intake] model`; để trống thì dùng model của `pm`. Token tính vào `weekly_tokens` của `pm`. Hết ngân sách thì ghi tin `loi` và gợi ý dùng form.
- **Công cụ:** chỉ `Read`, `Glob`, `Grep`. Lượt này bỏ qua `allowed_tools` của `pm`. Không gắn MCP. Phạm vi ghi để rỗng, nên agent ghi gì guard cũng hoàn tác và báo lỗi như mọi lần chạy khác.
- **Song song:** lượt intake không chiếm chỗ `workers` và không khoá vùng ghi nào (agent chỉ đọc), nên không phải chờ PM làm xong Plan. Tối đa 1 lượt cho mỗi hội thoại, và `[intake] parallel` lượt cho cả hệ thống. Vượt giới hạn thì báo "PM đang trả lời hội thoại khác, thử lại sau ít giây"; tin của CEO vẫn được lưu.
- **Prompt** gồm, theo thứ tự:
  1. Nội dung `.claude/commands/intake.md` (mục 4.4).
  2. Bối cảnh đội: `team_context` (G16 Đợt 2, đội đang có trong vo.toml).
  3. Dự án đang mở: mã, tên, trạng thái.
  4. 10 REQ gần nhất: mã, tên, trạng thái.
  5. Hội thoại: mọi tin theo thứ tự, mỗi tin ghi `[ceo]`/`[pm]` và giờ. Dài quá `[intake] history_chars` thì giữ tin đầu và các tin cuối, ở giữa ghi `…(đã lược N tin)`.
  6. Nếu bản nháp lượt trước bị lỗi: thêm dòng "Bản nháp trước chưa hợp lệ: <lỗi>. Sửa lại."
- **Hết giờ:** `[intake] timeout_secs`. Hết giờ, lỗi, chạm giới hạn của nhà cung cấp, hay CEO bấm Dừng đều ghi tin `loi` (`from: system`) kèm nút **Thử lại**. Nút Thử lại chạy lại lượt đó, không ghi thêm tin của CEO.
- **Bộ não dự phòng:** theo `start_run_as` như hiện nay. Lượt này không dùng MCP, nên Codex và Antigravity cũng chạy được.

### 4.4 Lệnh `intake.md` (ý chính, viết đầy đủ khi làm)

- Bạn là PM, đang nhận việc từ CEO. Mục tiêu là hiểu đủ để lập kế hoạch, không phải lập kế hoạch ngay.
- Hỏi khi thiếu: kết quả cụ thể là gì và đo bằng gì; cho ai dùng; hạn; ràng buộc (ngôn ngữ, độ dài, công cụ, thứ không được làm); có thuộc dự án đang mở không.
- Mỗi lượt hỏi tối đa 3 câu, ngắn, đánh số. Câu nào CEO bỏ qua được thì đề xuất sẵn mặc định ("Nếu không nói gì, tôi để hạn là không có").
- Được đọc file trong office để hỏi cho đúng (ví dụ xem dự án cũ). Không sửa file nào.
- Đủ thông tin, hoặc CEO bảo "cứ làm đi", thì kết thúc tin bằng đúng 1 khối:

  ````
  ```yeu-cau
  {"title": "...", "priority": "low|medium|high|urgent", "deadline": "YYYY-MM-DD hoặc rỗng",
   "outcome": "...", "constraints": ["..."], "notes": "...", "needs_plan_approval": true}
  ```
  ````

  Phía trên khối là 1–2 câu tóm tắt cách PM hiểu yêu cầu.
- Không bịa thông tin CEO chưa nói. Chỗ nào PM tự giả định thì ghi vào `notes` ("Giả định: …").

Mức ưu tiên đúng như `Priority` trong `model.rs`: `urgent`, `high`, `medium`, `low`.

### 4.5 Đọc kết quả của lượt

1. Văn bản cuối của lần chạy (`RunResult.summary`) chính là tin của PM.
2. Tìm khối ```` ```yeu-cau ```` cuối cùng:
   - Không có khối: tin `tin`.
   - Có khối, đọc được JSON, và qua `NewRequest::check` (nối `constraints` thành từng dòng): tin `nhap`. Khối JSON được bỏ khỏi `text` và lưu vào `draft`.
   - Có khối nhưng hỏng hoặc không qua kiểm tra: tin `tin`, kèm dòng "Bản nháp chưa hợp lệ: …". Lỗi này được đưa vào prompt lượt sau (mục 4.3, bước 6).
3. Kiểm tra hạn dùng ngày hôm nay của máy. Hạn đã qua thì coi như bản nháp lỗi.

### 4.6 Giao diện

| Đường dẫn | Việc |
|---|---|
| `GET /chat` | Danh sách hội thoại: mã, tin đầu (cắt ngắn), trạng thái, REQ (nếu đã giao). Mới nhất ở trên |
| `GET /chat/new` | Khung chat trống, ô nhập có câu gợi ý |
| `POST /chat/new` | Tạo `CHAT-xxxx`, ghi tin đầu, bắt đầu lượt PM, chuyển tới `/chat/{id}` |
| `GET /chat/{id}` | Trang hội thoại |
| `POST /chat/{id}/send` | Ghi tin CEO, bắt đầu lượt PM |
| `POST /chat/{id}/retry` | Chạy lại lượt PM sau tin `loi` |
| `POST /chat/{id}/giao` | Đọc các ô của thẻ nháp mới nhất (CEO đã sửa), tạo REQ (mục 4.2) |
| `POST /chat/{id}/dong` | Đóng hội thoại |

- Mọi POST kiểm `same_origin` như các form khác.
- Thanh bên: mục **Giao việc** trỏ tới `/chat/new`. `/inbox` có thêm đường dẫn tới `/chat`.
- Tin CEO nằm bên phải, tin PM bên trái. Tin PM hiện Markdown đơn giản (đoạn, danh sách, in đậm, code), qua cùng bộ lọc an toàn của trang `/file`.
- **Chữ hiện dần:** trang dùng lại cơ chế `data-live` của `run.html`: hỏi `/api/runs/{id}` và nối các sự kiện `text` vào bong bóng PM. Sự kiện `tool` hiện thành 1 dòng mờ ("Đang đọc projects/P-014/project.md"). Lần chạy xong thì tải lại phần tin từ file chat.
  - Đợt 1 hiện theo từng khối text mà stream-json trả về, chưa theo từng chữ. Muốn hiện từng chữ thì xem cờ `--include-partial-messages` của `claude -p`, để Đợt 2.
- **Thẻ nháp:** là 1 form có các ô như `/inbox/new` (dùng lại phần HTML), điền sẵn từ `draft`, kèm 2 nút **Giao việc** và **Đóng**. Chỉ thẻ mới nhất bấm được; thẻ cũ mờ đi.
- Không có JavaScript thì trang vẫn dùng được: gửi tin bằng form thường, trang tự tải lại khi lượt PM xong (`<meta refresh>` lúc `dang_tra_loi`).

### 4.7 Cấu hình (`[intake]` trong `vo.toml`, đều tuỳ chọn)

```toml
[intake]
enabled = true           # false = nút Giao việc mở form cũ như trước G17
model = ""               # "" = model của [agents.pm]
max_turns = 8            # lượt trả lời của PM mỗi hội thoại
max_text = 4000          # ký tự mỗi tin của CEO
history_chars = 12000    # độ dài hội thoại tối đa đưa vào prompt
timeout_secs = 180
parallel = 2             # lượt intake chạy cùng lúc trên cả hệ thống
```

Thêm vào bảng `FIELDS` của G16, tab **Mô-đun**, để sửa được trên trang Cài đặt.

### 4.8 An toàn

- Agent chỉ đọc. REQ chỉ được tạo từ nút của CEO, sau khi đi qua `NewRequest::check`.
- Agent không viết thẳng vào file chat. Server ghi tin PM sau guard, và thêm vào cuối file (không sửa tin cũ).
- `chat/` nằm ngoài phạm vi ghi của mọi vai trò. Thêm `chat/**` vào `guard::NEVER`.
- Lượt PM không làm thay đổi task, REQ hay dự án nào, nên không ảnh hưởng tới Dispatcher.

### 4.9 Test

- **Đơn vị:**
  - Đọc và ghi JSONL chat; tính trạng thái hội thoại.
  - Cắt lịch sử (giữ tin đầu và các tin cuối).
  - Tách khối `yeu-cau`: không có khối, JSON hỏng, hạn đã qua, thiếu kết quả, nhiều khối (lấy khối cuối).
  - Dựng prompt.
  - Nối `constraints` thành từng dòng.
- **Tích hợp, dùng fake-claude như các test runner hiện có:**
  - CEO gửi tin → lượt intake chạy → tin PM được ghi vào chat → commit có cả file chat.
  - Fake agent cố ghi 1 file → guard hoàn tác → ghi tin `loi`.
  - Giao việc → REQ có Log và Ghi chú đúng (mục 4.2) → chat khoá lại.
  - Trong lúc có 1 lần chạy `work` khác đang diễn ra, CEO gửi tin: lần chạy kia không bị đổ lỗi vì file chat.
  - Vượt `parallel`, vượt `max_turns`, bấm Dừng, bấm Thử lại.
- **Web:** POST khác nguồn bị từ chối. Thẻ cũ không bấm Giao việc được (server kiểm tin `nhap` là tin mới nhất).

## 5. Đợt 2 (chi tiết): hội thoại đi cùng yêu cầu tới khi xong

> CEO chọn ngày 23/12/2026: làm **A + B + D**. Phần C (hỏi tiến độ PM, tốn token) để sau, xem mục 5.6.

Đợt 1 khoá hội thoại ngay khi giao. Sau đó, diễn biến của yêu cầu nằm rải ở trang Cần duyệt, Bảng công việc và Phòng dự án. Đợt 2 giữ hội thoại làm **nơi theo dõi 1 yêu cầu từ lúc giao tới lúc xong**, mà không tốn thêm token.

| Phần | Làm gì | Token |
|---|---|---|
| A | Dòng mốc xen giữa các tin, và thẻ tiến độ ở cuối hội thoại | 0 |
| B | Thẻ duyệt kế hoạch ngay trong chat | 0 |
| D | Chữ của PM hiện dần (Claude) | 0 thêm |

### 5.1 Nguyên tắc

- **Không ghi gì thêm vào file chat.** Mốc và thẻ được **tính lúc mở trang**, từ index SQLite (bảng `events`, `requests`, `projects`, `tasks`). File `chat/CHAT-xxxx.jsonl` vẫn chỉ chứa tin của CEO, PM và hệ thống như Đợt 1. Nhờ vậy không phát sinh commit, và guard không có gì phải canh.
- **Hội thoại gắn với REQ qua tin `giao`** (trường `req`), đã có từ Đợt 1. Hội thoại chưa giao thì không có A và B.
- **Mọi nút dùng lại thao tác có sẵn.** Không thêm luật mới vào `ops.rs`.

### 5.2 A1 · Dòng mốc

Sau tin `giao`, các mốc của yêu cầu hiện xen giữa các tin theo giờ. Mỗi mốc 1 dòng nhỏ, ở giữa, màu nhạt, có link tới task hoặc trang liên quan.

**Nguồn:** bảng `events`, lấy các dòng có `ref_id` là REQ đó, dự án của REQ, hoặc task của đợt (`wave_tasks`, G14), và có `ts` từ lúc giao trở đi.

**Lấy dòng nào.** Log thật (22/12/2026) có tới 86 dòng `[dispatcher]`, và Log của REQ rất thưa (PM lập kế hoạch xong không ghi dòng nào vào REQ). Vì vậy chỉ lấy các dòng sau:

| Mốc | Lấy từ | Hiện thành |
|---|---|---|
| PM bắt đầu lập kế hoạch | REQ, `[dispatcher] Giao PM lập kế hoạch` | "PM đang lập kế hoạch" |
| Kế hoạch xong | Các dòng `[pm] Tạo task` của task trong đợt, gộp theo phút | "PM lập kế hoạch: P-014, 5 việc" |
| CEO quyết | REQ, mọi dòng `[ceo]` (trừ dòng "Giao việc" đầu tiên) | Nguyên văn |
| Việc bắt đầu | Task, `[dispatcher] Giao cho <vai trò>` lần đầu | "T-0031 bắt đầu · writer" |
| Duyệt, trả lại | Task, mọi dòng `[reviewer]` | "T-0031 · Reviewer: Duyệt…" (cắt 120 ký tự) |
| Bị chặn | Task, dòng `[dispatcher]` có "Chặn task"; dòng `[system]` có `checks::BLOCK_LOG` | "T-0031 bị chặn: <lý do>" + link Gỡ chặn |
| Lỗi quy trình | REQ và task, dòng `[dispatcher]` có "Hoàn tác" | Nguyên văn |
| Xong | REQ chuyển `done` (giờ = dòng Log cuối của task cuối cùng xong) | "Yêu cầu đã xong" |

- Dòng của người làm (`[writer]`, `[coder]`…) và các dòng `[dispatcher]` khác **không hiện**. Xem đủ thì vào trang task.
- Nhiều hơn 30 mốc: chỉ hiện 30 mốc cuối, kèm dòng "Xem tất cả N mốc" để mở ra (`<details>`).
- Mẫu nhận diện mốc nằm trong 1 hàm thuần `chat::milestones(events, req, tasks) -> Vec<Milestone>`, có test đơn vị dựa trên Log thật của REQ-0010 và T-0025.

### 5.3 A2 · Thẻ tiến độ

Cuối hội thoại đã giao (chỗ ô nhập ở Đợt 1) là 1 thẻ luôn đúng với trạng thái hiện tại:

- Dòng đầu: trạng thái REQ (`fmt::status`), dự án (link), số việc xong/tổng, thanh tiến độ.
- Bảng việc của đợt: mã, tên, người làm, trạng thái, dòng Log cuối (cắt 80 ký tự) và giờ của nó.
- Việc `blocked`: lý do + nút **Gỡ chặn**, dùng lại phần `blocked_card` của trang Cần duyệt, quay về `/chat/{id}`.
- Chủ đề phòng dự án đang chờ CEO trả lời, thuộc task của đợt: link tới `/room/TH-…`.
- REQ `done`: thẻ hiện "Đã xong" và link tới các Output.

Trang vẫn tự tải lại khi file trong office đổi (`app.js`, như mọi trang khác), nên thẻ và mốc tự cập nhật.

### 5.4 B · Thẻ duyệt kế hoạch

- REQ của hội thoại đang `awaiting_approval` thì chèn **thẻ duyệt kế hoạch** ngay dưới mốc "Kế hoạch xong".
- **Dùng chung với trang Cần duyệt.** Tách phần thân vòng lặp của `decisions.html` ra `plan_card.html`. Dựng `PlanCard` bằng 1 hàm dùng chung `pages::plan_card(c, req)`, thay đoạn đang viết trong `pages::decisions`. Hai trang hiện đúng cùng 1 thẻ, chỉ khác ô `back`.
- Form vẫn gửi tới `/requests/{id}/plan` → `Ceo::decide_plan` như cũ, với `back = /chat/{id}`. Cả hai trang cùng tác động 1 file REQ. `decide_plan` đã kiểm tra trạng thái, nên bấm ở trang này rồi bấm ở trang kia thì lần sau bị từ chối kèm lời báo.
- **Yêu cầu sửa và Từ chối giữ như trang Cần duyệt:** bấm nút, kèm ô ghi chú bắt buộc. Lý do: Đợt 2 chưa có ô chat sau khi giao (phần C), và cách này khó gửi nhầm hơn.
- Sau khi CEO quyết, mốc "CEO quyết" hiện ở vị trí của thẻ. PM sửa kế hoạch xong (REQ lại `awaiting_approval`) thì thẻ mới hiện ở cuối.
- REQ giao với `needs_plan_approval: false` thì không có thẻ, chỉ có mốc.

### 5.5 D · Chữ hiện dần

- **Chỉ lượt `/intake` chạy bằng Claude**, khi `[intake] typing = true` (mặc định `true`). Runner thêm `--include-partial-messages` vào tham số. Cờ này có trong claude 2.1.354 trên máy (đã xem `claude --help` ngày 23/12/2026). Codex và Antigravity giữ như Đợt 1.
- **Trước khi code: ghi 1 mẫu stream thật** vào `tests/fixtures/claude-output/08-stream-partial.jsonl`, bằng 1 lần chạy rất nhỏ (vài trăm token) với `--include-partial-messages`. Viết phần đọc stream dựa trên mẫu này, không đoán định dạng.
- **`live.rs`:** dòng `stream_event` có đoạn chữ mới thì ra sự kiện `kind: "delta"`. Các sự kiện cũ (`text`, `tool`, `result`) giữ nguyên.
- **Không đếm token 2 lần.** `brain.usage`/`usage_total` bỏ qua dòng `stream_event`. Test bằng mẫu: tổng token như khi không có cờ.
- **`app.js`:** trong bong bóng "PM đang trả lời", `delta` nối chữ vào đoạn đang viết. Gặp `text` (đoạn đã đủ) thì thay đoạn đang viết bằng đoạn đủ, để không lặp chữ. `tool` vẫn là dòng mờ. Xong lượt thì tải lại như Đợt 1.
- Mỗi lần hỏi `/api/runs/{id}` có thể trả hàng trăm `delta`. Vẫn hỏi mỗi giây như cũ. Nếu thấy giật thì hạ xuống 300 ms, chỉ cho trang chat.
- File `.log` của lượt dài hơn nhiều. Nó là log thô, mặc định không commit (`drop_raw_logs`), nên không làm phình git.

### 5.6 Làm sau (không thuộc Đợt 2)

- **C · Hỏi tiến độ:** sau khi giao, CEO vẫn nhắn được, PM trả lời từ trạng thái REQ/task (1 lượt `/intake`, tốn token), có trần lượt riêng (gợi ý `followup_turns = 5`). Làm khi đã thấy A chưa trả lời đủ.
- **Đợt 3:** đính kèm file hoặc ảnh; gợi ý từ REQ cũ ("lần trước bạn đặt ràng buộc X, giữ không?"); chọn dự án đang mở ngay trên thẻ (REQ có `project`).

### 5.7 Thêm nhỏ

- **Thanh bên:** mục **Yêu cầu** có thêm số hội thoại đang chờ CEO, tức hội thoại mở mà tin cuối là của PM. Tính từ file chat (ít, nhỏ) lúc dựng `Nav`.
- **`/inbox`:** REQ tạo từ chat có link "Hội thoại" tới `/chat/{id}`. Tìm bằng dòng `Hội thoại: chat/CHAT-…` trong Ghi chú, đã có từ Đợt 1.
- `[intake] typing` thêm vào tab Mô-đun của trang Cài đặt.

### 5.8 Test

- **Đơn vị:**
  - `chat::milestones` với Log thật: lấy đúng mốc, bỏ dòng người làm và dòng dispatcher khác, gộp `Tạo task` theo phút, cắt 30 mốc.
  - Đọc `08-stream-partial.jsonl`: có `delta`, token bằng tổng thật, sự kiện `text` vẫn còn.
  - Tham số Claude của lượt `/intake` có `--include-partial-messages` khi `typing = true`, không có khi `false`. Codex không bao giờ có.
- **Tích hợp (fake-claude):**
  - Giao từ chat → fake PM lập kế hoạch (REQ `awaiting_approval`) → `/chat/{id}` có thẻ duyệt và mốc → bấm Duyệt với `back=/chat/…` → quay về chat, có mốc "CEO quyết", REQ `approved`, trang Cần duyệt hết thẻ.
  - Yêu cầu sửa không có ghi chú → báo lỗi, không đổi gì.
  - Task bị chặn → thẻ tiến độ có lý do và nút Gỡ chặn.
  - Hội thoại chưa giao → không có mốc, không có thẻ.
  - Thanh bên đếm đúng số hội thoại chờ CEO.
  - fake-claude có thêm kịch bản `typing`: in vài dòng `stream_event` như mẫu thật.
- **Hồi quy:** trang Cần duyệt hiện thẻ y như trước khi tách template (so chuỗi HTML chính).

## 6. Không làm

- Giữ phiên CLI (`--resume`) và gọi thẳng Anthropic API: CEO đã chọn Cách 1.
- Sửa REQ đã tạo qua chat. REQ đã tạo đi theo luồng hiện có.
- Chat với nhân viên khác ngoài PM. Trao đổi giữa các nhân viên vẫn dùng phòng dự án (G9).

## 7. CEO đã chốt (22/12/2026)

1. **Commit mỗi tin của CEO** (gửi, giao, đóng), như mục 4.2. Mất điện không mất tin.
2. **Model:** giữ `sonnet`. `[intake] model = ""` nghĩa là dùng model của `[agents.pm]`.
3. **Token:** tính vào `weekly_tokens` của `pm`. Không có ngân sách riêng cho trò chuyện.

## 8. Tiến độ

- [x] CEO chốt mục 7 (22/12/2026)
- [x] 4.1–4.2 file chat, ghi và commit (`chat.rs`, `ops.rs` `chat_*`)
- [x] 4.3–4.5 `Cmd::Intake`, `intake.md` (office mẫu của test), đọc bản nháp
- [x] 4.6 giao diện (`web/chat.rs`, `chat.html`, `chat_list.html`)
- [x] 4.7 cấu hình và tab Mô-đun
- [x] 4.9 test: 10 test đơn vị (`chat.rs`), 7 test tích hợp (`tests/chat.rs`), toàn bộ test cũ vẫn qua
- [x] Thêm `office/.claude/commands/intake.md` vào office thật (office 9da91c3)
- [x] Merge vào main (99f0506, 23/12/2026)
- [x] Đóng gói `vo.exe`, khởi động lại (23/12/2026 09:38, server PID 20928)
- [ ] CEO thử 1 hội thoại thật, nghiệm thu, ghi DEC

### 8.0 Đợt 2

- [x] CEO chọn phạm vi A + B + D (23/12/2026)
- [x] CEO duyệt spec Đợt 2 (mục 5, 23/12/2026)
- [x] Ghi mẫu stream thật `08-stream-partial.jsonl` (haiku, khoảng $0,001)
- [x] A1 dòng mốc (`chat::milestones`), A2 thẻ tiến độ (`pages::chat_follow`)
- [x] B thẻ duyệt kế hoạch (`plan_card.html` dùng chung với Cần duyệt, `pages::plan_card`)
- [x] D chữ hiện dần (`Brain::partial_flag`, `delta` trong `live.rs`, `app.js`, `[intake] typing`)
- [x] 5.7 thanh bên (💬 số hội thoại chờ CEO), link "Hội thoại" ở `/inbox`
- [x] 5.8 test: thêm 2 test đơn vị cho mốc, 1 cho mẫu stream, 1 cho cờ của từng bộ não, 2 test tích hợp (`follow_up_milestones_plan_card_and_progress`, `typing_streams_deltas_only_when_on`). Toàn bộ test cũ vẫn qua
- [ ] Merge, đóng gói, triển khai, CEO nghiệm thu

### 8.1 Làm khác bản nháp

- **Dấu lần chạy `runs/<tháng>/RUN-….chat`** (chứa mã hội thoại): file chat là JSONL, không có mục Log để ghi dòng giao việc như task/REQ. Khi app tắt giữa lượt, `recover` dùng dấu này để ghi RUN json và thêm tin `loi` vào hội thoại.
- **`Peer::owns` tính cả đúng đường dẫn trong vùng khoá**: vì `chat/` nằm ngoài mọi phạm vi ghi, `guard::allowed` luôn `false` với file chat. Không có sửa này thì lần chạy khác đang diễn ra sẽ bị đổ lỗi khi tin PM được ghi.
- **Số lượt của PM tính cả lượt lỗi** (tin có mã lần chạy), vì mỗi lượt đều tốn token.
- **Đang trả lời thì không gửi chen được**: `apply(CHAT-…)` từ chối khi có lần chạy trên hội thoại đó.

**Đợt 2:**

- **Mốc "Kế hoạch xong" ghi số việc và mã dự án**, không liệt kê từng task. Mốc link tới dự án.
- **Bỏ mã ` (RUN-…)` khỏi mốc** cho dễ đọc. Mã lần chạy vẫn xem được trong trang task.
- **Mốc "Lỗi quy trình" của dự án** (dòng `Hoàn tác` trong Log dự án) cũng hiện. Dòng `Hoàn tác` dài bị cắt ở 200 ký tự.
- **Link "Hội thoại" ở `/inbox` tìm bằng file chat** (tin `giao` có `req`), không đọc mục Ghi chú của từng REQ. Kết quả như nhau, đỡ phải mở mọi file REQ.
- **REQ `done` không liệt kê từng file Output trên thẻ.** Thẻ báo "Đã xong" và chỉ tới mục Output của từng việc (link trong bảng việc) và trang dự án.
- **Trang lần chạy (`/runs/RUN-…`) không hiện các mẩu `delta`**, chỉ hiện đoạn đủ. `data-next` vẫn đếm cả mẩu, để màn Live hỏi tiếp đúng chỗ.
- **Hồi quy trang Cần duyệt** kiểm bằng các test cũ (`ceo`, `waves`, `web`) và bằng các chuỗi chính trong test mới (`id="REQ-…"`, `back=/decisions`, nút Duyệt), không so cả trang HTML.
