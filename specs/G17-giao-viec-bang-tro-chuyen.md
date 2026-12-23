# G17 · Giao việc bằng trò chuyện

> Trạng thái: **CEO đã chốt mục 7** (22/12/2026, trong phiên Claude Code). **Đợt 1 đã merge** vào main 99f0506 (23/12/2026), chưa triển khai. CEO chọn hướng "Cách 1": mỗi lượt gửi lại toàn bộ lịch sử chat, không dùng `--resume`.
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
| Bối cảnh đội và dự án | `runner.rs` `plan_context`, `profile` (`team_context` chỉ có từ G16 Đợt 2) | Nạp cho PM trong lượt trò chuyện |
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
  2. Bối cảnh đội: hồ sơ PM (`agents/roles/pm.md`). `team_context` của G16 Đợt 2 chưa có trên main: thêm vào khi G16 Đợt 2 merge.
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

## 5. Đợt 2–3 (phác)

- **Đợt 2:** sau khi giao, hội thoại vẫn tiếp tục.
  - CEO hỏi tiến độ, PM trả lời từ trạng thái REQ và các task.
  - Kế hoạch PM chờ duyệt hiện thành thẻ có nút Duyệt/Sửa ngay trong chat.
  - Hiện chữ theo từng chữ (`--include-partial-messages`).
- **Đợt 3:** đính kèm file hoặc ảnh; gợi ý từ REQ cũ ("lần trước bạn đặt ràng buộc X, giữ không?"); chọn dự án đang mở ngay trên thẻ (REQ có `project`).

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
- [ ] Thêm `office/.claude/commands/intake.md` vào office thật (chép từ `app/tests/fixtures/office-sample/.claude/commands/intake.md`), khi không có lần chạy nào
- [x] Merge vào main (99f0506, 23/12/2026)
- [ ] Đóng gói `vo.exe`, khởi động lại, CEO thử 1 hội thoại thật, nghiệm thu, ghi DEC

### 8.1 Làm khác bản nháp

- **Dấu lần chạy `runs/<tháng>/RUN-….chat`** (chứa mã hội thoại): file chat là JSONL, không có mục Log để ghi dòng giao việc như task/REQ. Khi app tắt giữa lượt, `recover` dùng dấu này để ghi RUN json và thêm tin `loi` vào hội thoại.
- **`Peer::owns` tính cả đúng đường dẫn trong vùng khoá**: vì `chat/` nằm ngoài mọi phạm vi ghi, `guard::allowed` luôn `false` với file chat. Không có sửa này thì lần chạy khác đang diễn ra sẽ bị đổ lỗi khi tin PM được ghi.
- **Số lượt của PM tính cả lượt lỗi** (tin có mã lần chạy), vì mỗi lượt đều tốn token.
- **Đang trả lời thì không gửi chen được**: `apply(CHAT-…)` từ chối khi có lần chạy trên hội thoại đó.
