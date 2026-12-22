# G9 · Phòng dự án: nhân viên AI trao đổi như một team

> Trạng thái: **CEO đã duyệt** (21/12/2026): cách B, đồng ý mọi đề xuất Q2–Q8 ở mục 15. **G9.0 xong** (mục 18). **G9.1 xong** (mục 19). **G9.2 xong** (mục 20). **G9.3 xong** (mục 21). **G9.4 xong** (mục 22). **G9.5 xong** (mục 23). **G9.6 xong** (mục 24): G9 hoàn tất, đã thêm vào PLAN.md và app/README.md.
> Nối tiếp [PLAN.md](../PLAN.md) (G0–G8). Khi duyệt xong: thêm mục G9 vào PLAN.md, ghi các quyết định ở mục 10 vào `office/memory/decisions.md`.
>
> Lần 1 → lần 2: bỏ cách "hỏi đáp ghi trong file task". Thay bằng **phòng dự án**: agent nhắn qua **công cụ** (MCP server của `vo`), tin nhắn lưu ở **nhật ký ghi thêm + SQLite** (CEO chọn cách B). Thêm việc phát sinh, họp đứng tự động.

---

## 1. Vấn đề

Các nhân viên AI không trao đổi được với nhau. Đây là do thiết kế, không phải lỗi:

| # | Hiện trạng | Hệ quả |
|---|---|---|
| 1 | Mỗi lần chạy là 1 lần `claude -p` độc lập, không MCP (`--strict-mcp-config`), Bash chỉ có `date`/`wc`/`grep` | Agent không nhớ gì, không có công cụ để gọi ai |
| 2 | Phạm vi ghi chỉ gồm file task của mình và `outputs/<mã task>/` | Ghi vào chỗ của người khác thì bị hoàn tác |
| 3 | Chỉ có 1 cách hỏi: chuyển `blocked`, hỏi **CEO** (`office/CLAUDE.md` mục 1.2, 6) | Câu nào cũng dồn về CEO |
| 4 | Thông tin chảy 1 chiều: PM → task → người làm → Reviewer | Người làm sau phải đoán ý người làm trước. Thấy cần thêm việc cũng không báo được ai |

## 2. Hình mẫu: một team dự án thật

| Team thật | Virtual Office sau G9 |
|---|---|
| Mỗi dự án có **1 kênh chat**, ai trong dự án cũng đọc | **Phòng dự án** trên web. Agent đọc và nhắn qua công cụ `room_read`, `room_post` |
| Mỗi vấn đề là **1 chủ đề (thread)** | Chủ đề `TH-…`, có tiêu đề, gắn với task |
| **Gắn tên (@)** để gọi đúng người, người đó trả lời khi rảnh | `@pm`, `@T-0006` (người làm T-0006), `@ceo`. Gắn tên = Dispatcher xếp lượt cho người đó trả lời |
| **Thông báo chung**, không cần ai trả lời | Tin `thong_bao` hoặc `@all`: không tốn lần chạy nào |
| Hỏi xong thì **chờ**, hoặc làm tiếp phần khác | Kết thúc lần chạy mà task chưa xong và còn câu hỏi đang mở → task `waiting`. Đã làm xong thì câu hỏi không chặn việc |
| **Bàn giao** khi chuyển việc | Mục `## Bàn giao` trong task, Rust nạp cho người làm sau (Lớp 1) |
| **PM giữ backlog**, ai thấy việc mới thì báo PM | Tin `de_xuat_task` gửi `@pm`. PM tạo task, nối `depends_on`. Vượt giới hạn thì CEO duyệt |
| **Chốt quyết định** để người sau biết | Tin `quyet_dinh` của PM đóng chủ đề. Agent sau được nạp sẵn các quyết định của dự án |
| **Báo lên sếp** khi vượt quyền | `@ceo`. Web có hộp "Cần CEO trả lời" |
| **Họp đứng hằng ngày** | Rust tự viết vào kênh mỗi sáng từ dữ liệu các lần chạy: **0 token** |
| **Họp khởi động, họp rút kinh nghiệm** | Để sau (mục 16) |

**Khác với người thật:** agent không có mặt liên tục. Mỗi lượt nhắn của agent nằm trong 1 lần chạy (vài chục nghìn token). Phòng dự án giống kênh chat mà đồng nghiệp trả lời khi đến lượt, không phải nói chuyện cùng lúc. Vì vậy có trần (mục 6.4).

## 3. Phạm vi

**Làm:** Lớp 1 Bàn giao. Phòng dự án (nhật ký, SQLite, MCP server, web). Trả lời theo lượt. Việc phát sinh. Họp đứng tự động.

**Không làm ở G9:**
- Họp nhiều vòng có chủ trì, chat thời gian thực, Agent Teams/subagent của Claude Code.
- `@reviewer`: Reviewer chạy Opus, tốn, và hỏi trước khi nộp dễ thành "xin duyệt trước". Tiêu chí mơ hồ thì hỏi PM (người viết tiêu chí). Reviewer vẫn **đọc** được phòng và gửi `thong_bao`.
- Kênh chung toàn công ty, nhắn sang dự án khác.
- Người được hỏi sửa output cũ của mình: cần sửa thì đề xuất task sửa (mục 7).

---

## 4. Lớp 1: Bàn giao

### 4.1 Mục `## Bàn giao` trong task

Khi chuyển `doing → review`, người làm viết (hoặc viết lại) mục `## Bàn giao`, đặt trên `## Review` nếu có, nếu không thì trên `## Log`:

```
## Bàn giao
- Kết quả: outputs/T-0006/bang-y-tuong.md, 11 ý tưởng YT-01..YT-11, chấm theo 3 cột
- Giả định: "chi phí" tính theo token ước lượng, chưa có số thật
- Chưa làm / hạn chế: YT-09 chưa có nguồn, đã ghi [CẦN XÁC NHẬN]
- Lưu ý cho người làm tiếp: xếp hạng theo cột "Tổng"
```

2–5 gạch đầu dòng, khoảng ≤ 120 từ, không chép lại output. Bàn giao là tài liệu của task nên vẫn nằm trong file task, không đưa vào phòng. Mẫu task **không** có sẵn mục trống: người làm tự thêm khi xong (để cảnh báo ở 4.3 bắt được trường hợp quên).

### 4.2 Rust nạp phần bàn giao

`runner::profile()` thêm phần "Bàn giao từ các task trước" cho mỗi task trong `depends_on` (chỉ 1 tầng): mã, tên, `owner`/`dept`, trạng thái, danh sách Output, mục Bàn giao (cắt khoảng 1.500 ký tự ở ranh giới dòng), kết quả Review gần nhất. Task cũ chưa có Bàn giao: ghi "(Chưa có mục Bàn giao. Đọc file Output.)" kèm dòng Log cuối của người làm.

### 4.3 Kiểm tra

- `rules.rs`: task `review`/`done` tạo từ ngày `HANDOFF_SINCE` (2026-12-22) mà mục `## Bàn giao` chưa có hoặc để trống → **cảnh báo**, không phải lỗi.
- Reviewer: thiếu Bàn giao chỉ ghi "Gợi ý", không trả lại.

---

## 5. Lưu trữ (cách B)

### 5.1 Nguyên tắc

- **Nhật ký là gốc.** Mỗi tin là 1 dòng JSON trong file `.jsonl`, chỉ ghi thêm, không sửa, không xoá.
- **SQLite là index** (`office/.vo/index.db`, bảng mới `messages`, `threads`), dựng lại từ nhật ký bằng `vo reindex` như mọi bảng khác. D3 giữ nguyên.
- **Agent không bao giờ ghi trực tiếp** vào nhật ký hay DB: chỉ qua công cụ (mục 6). Rust ghi.

### 5.2 File nhật ký: mỗi người ghi file riêng, nên không có ghi đè khi chạy song song

| Ai gửi | File |
|---|---|
| Agent trong 1 lần chạy | `runs/YYYY-MM/RUN-….room.jsonl` (cạnh `.log`, `.json` của lần chạy đó; Runner đã coi `runs/<tháng>/RUN-….*` là của Runner) |
| CEO (web) | `room/ceo-YYYY-MM.jsonl` |
| Hệ thống (Dispatcher, họp đứng) | `room/system-YYYY-MM.jsonl` |

- Tin của agent được commit cùng commit của lần chạy (thêm file vào danh sách `files` của `finalize`). Tin của CEO commit cùng thao tác CEO (`ceo: nhắn …`). Sao lưu `git bundle` có sẵn, không cần làm thêm.
- `watch.rs` thấy file `.jsonl` đổi → dựng lại index (khoảng 1,5 giây) → web tự cập nhật như hiện nay.
- Bản ghi bị hoàn tác (lần chạy vi phạm) **vẫn giữ tin nhắn**: trao đổi đã diễn ra, chỉ file công việc bị hoàn tác.

### 5.3 Một tin nhắn

```json
{"id":"RUN-20261221-153012-m1","ts":"2026-12-21T15:30:40",
 "thread":"TH-20261221-153012-1","title":"Giới hạn độ dài bài ngắn",
 "project":"P-005","task":"T-0014",
 "from":"writer","as_task":"T-0014","run":"RUN-20261221-153012",
 "to":["pm"],"kind":"hoi",
 "text":"REQ-0005 nói \"bài ngắn\": giới hạn 200 hay 300 từ?",
 "seen":["inbox/REQ-0005.md","projects/P-005-huong-dan/project.md"],
 "fallback":"Viết 200 từ",
 "new_tasks":[]}
```

| Trường | Ý nghĩa |
|---|---|
| `id` | `<RUN>-m<n>` (agent), `CEO-<yyyyMMdd-HHmmss>-<n>`, `SYS-…`. Không trùng vì gắn với mã lần chạy |
| `thread` | `TH-<giờ lần chạy>-<n>` khi mở chủ đề mới, hoặc mã chủ đề có sẵn |
| `project`, `task` | Dự án của kênh, task liên quan (mặc định: task của lần chạy) |
| `from`, `as_task` | Vai trò người gửi, và "với tư cách người làm task nào". **Rust điền**, agent không tự khai |
| `to` | `pm`, `T-xxxx`, `all`, `ceo` (1 hoặc nhiều) |
| `kind` | Mục 5.4 |
| `seen`, `fallback` | Bắt buộc với `hoi`: đã tự xem gì, không ai trả lời thì sẽ làm gì |
| `new_tasks` | Chỉ với `quyet_dinh` của PM: các task vừa tạo (mục 7) |

### 5.4 Loại tin

| `kind` | Ai gửi | Cần trả lời? |
|---|---|---|
| `hoi` | Người làm task, CEO | Có: Dispatcher xếp lượt cho người được gắn tên |
| `tra_loi` | Người được hỏi, CEO | Không |
| `de_xuat_task` | Người làm task (gửi `pm`) | Có: PM xử lý |
| `quyet_dinh` | PM, CEO | Không. **Đóng chủ đề** |
| `thong_bao` | Mọi người | Không |

### 5.5 Trạng thái chủ đề (Rust tính từ tin nhắn, không lưu riêng)

- **Đang chờ X**: có tin `hoi`/`de_xuat_task` gửi X mà X chưa có tin nào sau đó trong chủ đề.
- **Đã trả lời**: mọi người được gắn tên đều đã nhắn lại.
- **Đã đóng**: có `quyet_dinh`, hoặc task của chủ đề đã `done`/`cancelled`.

---

## 6. Công cụ nhắn tin cho agent (MCP server của `vo`)

### 6.1 Cách gắn vào lần chạy

- `vo.exe` có lệnh ẩn `vo mcp --run <RUN-…>`: MCP server qua stdio, viết tay bằng `serde_json` (chỉ cần `initialize`, `tools/list`, `tools/call`). Không thêm crate.
- `runner::prepare` ghi `runs/YYYY-MM/RUN-….mcp.json`:
  ```json
  {"mcpServers":{"vo":{"command":"<đường dẫn vo.exe>","args":["mcp","--office","<office/>","--run","RUN-…",
    "--agent","writer","--task","T-0014","--cmd","work"]}}}
  ```
  rồi thêm `--mcp-config <file>` vào tham số, **giữ** `--strict-mcp-config` (chỉ server này), và thêm `mcp__vo__room_read`, `mcp__vo__room_post` vào `--allowedTools`.
- **Danh tính nằm trong tham số tiến trình** (vai trò, task, lệnh; dự án và phòng ban `vo mcp` tự suy ra từ task). `vo mcp` đọc tham số 1 lần lúc khởi động, không đọc lại file `.mcp.json`. Agent sửa được file trong lúc chạy (có công cụ Write) nhưng không đổi được tham số của tiến trình đang chạy, nên không mạo danh được. Sửa file `runs/…` vẫn là vi phạm và bị hoàn tác như hiện nay.
- Tiến trình `vo mcp` là con của `claude`, nên `kill_tree` khi Dừng/quá giờ dọn luôn.

### 6.2 `room_read`

Đầu vào: `thread?` (mã chủ đề), `task?`, `open_only?` (mặc định `true`), `limit?` (mặc định 30 tin).
Trả về: văn bản dễ đọc, **chỉ trong dự án của lần chạy**. Không có `thread` thì liệt kê chủ đề (mã, tiêu đề, đang chờ ai, tin cuối).

### 6.3 `room_post`

Đầu vào: `thread?` (bỏ trống = mở chủ đề mới, khi đó bắt buộc `title`), `to`, `kind`, `text`, `task?`, `seen?`, `fallback?`, `new_tasks?`.

Rust kiểm tra **ngay lúc gửi**. Sai thì trả lỗi rõ ràng để agent tự sửa (không ghi gì):

- `to` hợp lệ: `pm`; `T-xxxx` cùng dự án và khác task của chính mình; `all`; `ceo`. Không gắn tên chính mình (cùng vai trò và cùng task).
- `kind` đúng người gửi (bảng 5.4). `hoi` phải có `seen` và `fallback`. `quyet_dinh` chỉ PM.
- `thread` có thật, cùng dự án, chưa đóng.
- `text` ≤ 1.500 ký tự.
- Trần ở mục 6.4.

Thành công thì ghi 1 dòng vào `RUN-….room.jsonl` và trả về mã tin, mã chủ đề.

### 6.4 Trần (chống đốt token và vòng lặp)

| Trần | Mặc định | Vượt thì |
|---|---|---|
| Chủ đề mới mỗi task | 2 | `room_post` từ chối: "tự quyết theo `fallback` hoặc báo CEO" |
| Tin của agent mỗi chủ đề | 6 | Hệ thống tự nhắn `@ceo` "chủ đề quá dài, CEO chốt giúp", không xếp lượt cho agent nữa |
| Tin mỗi lần chạy | 3 | `room_post` từ chối |
| Lượt trả lời mỗi người trong 1 chủ đề | 2 | Không xếp lượt nữa, chuyển `@ceo` |

Cấu hình trong `vo.toml` (mục 9).

### 6.5 Luật mới trong `office/CLAUDE.md`

- Mục 1.1 sửa thành: *Kết quả công việc phải nằm trong file. Trao đổi với đồng nghiệp dùng `room_post`. Câu trả lời chat cuối lần chạy vẫn không ai đọc.*
- Mục 1.2 sửa thành: *Không hỏi trong chat. Hỏi đồng nghiệp qua phòng dự án trước. Chỉ chuyển `blocked` cho CEO khi đúng các trường hợp ở mục 6.*
- Mục mới "Phòng dự án":
  - **Đầu mỗi lần chạy:** `room_read` để xem chủ đề đang mở của dự án (hệ thống cũng nạp sẵn các chủ đề liên quan đến task).
  - **Hỏi ai:**
    - `@pm`: ý REQ, phạm vi, cách hiểu tiêu chí, nên đọc output nào.
    - `@T-xxxx`: output của task đó làm thế nào, số liệu từ đâu, giả định gì. Chỉ hỏi khi Bàn giao và file output không trả lời được.
    - `@ceo`: quyết định kinh doanh, thông tin chỉ CEO biết.
  - **Thông báo:** đổi định dạng hay giả định mà task khác đang dùng thì gửi `thong_bao` `@all`.
  - **Thấy cần thêm việc:** `de_xuat_task` `@pm`. Không tự làm ngoài phạm vi task.
  - **Hỏi xong:**
    - Còn làm được phần khác thì làm tiếp.
    - Không làm tiếp được thì kết thúc lần chạy và **để task ở `doing`**: hệ thống tự chuyển `waiting`.
    - Đã làm xong thì chuyển `review` như thường. Câu hỏi vẫn mở, không chặn việc.

---

## 7. Việc phát sinh

1. Chỉ **PM** tạo task. Người khác gửi `de_xuat_task` (nêu: cần làm gì, vì sao, ai làm, task nào đang chờ nó).
2. Lượt PM xử lý đề xuất (mục 8.3) được tạo file task mới trong **cùng dự án**, rồi gửi `quyet_dinh` kèm `new_tasks: [T-0020]`. PM có thể từ chối (`quyet_dinh` không có `new_tasks`, ghi lý do).
3. **Rust** (không phải PM) thêm `new_tasks` vào `depends_on` của task đang chờ, rồi chuyển nó `waiting → todo`. Dispatcher có sẵn luật "chỉ giao khi mọi `depends_on` đã `done`", nên task đó tự đợi task mới xong.
4. Output của task đã `done` bị sai: **không mở lại** task cũ. PM tạo task sửa (`owner` = người làm cũ, output ở thư mục của task mới).
5. **Giới hạn tự duyệt:**
   - Tối đa **2 task mỗi chủ đề**, và tổng `budget_tokens` của chúng không vượt phần còn lại của `budget_tokens` dự án. Trong giới hạn → task mới `todo`.
   - Vượt giới hạn, hoặc việc nằm ngoài "Phạm vi" của `project.md` → PM tạo task với `status: blocked`, `blocked_reason: "Chờ CEO duyệt task phát sinh từ TH-…: <lý do>"`, và nhắn `@ceo`. CEO duyệt bằng nút **Gỡ chặn** có sẵn.
6. Rust kiểm tra trong `violations()`: chỉ được **tạo mới** `projects/<dự án của chủ đề>/tasks/T-*.md`, không sửa file có sẵn. Trạng thái tạo mới là `todo` (trong giới hạn) hoặc `blocked` với lý do bắt đầu bằng "Chờ CEO duyệt task phát sinh". Mã task trong `new_tasks` phải đúng là các file vừa tạo.

---

## 8. Runner và Dispatcher

### 8.1 Trạng thái mới `waiting` ("Chờ đồng nghiệp")

| Chuyển | Ai | Khi nào |
|---|---|---|
| `doing → waiting` | **Runner** (agent không tự đổi) | `/work` kết thúc `ok`, task vẫn `doing`, và có chủ đề **đang chờ người khác** do task này mở. Log: `[dispatcher] Chờ @pm trả lời TH-… (RUN-…)` |
| `waiting → todo` | Runner | Mọi chủ đề đang chặn task đã được trả lời hoặc đóng |
| `waiting → todo` | CEO | Trả lời trong phòng, hoặc nút "Bỏ qua, làm theo phương án mặc định" |
| `waiting → cancelled` | CEO | Như các trạng thái khác |

Agent tự sửa `status: waiting` trong file → vi phạm như hiện nay. Không có câu hỏi đang mở mà vẫn để `doing` → `blocked` như hiện nay ("Agent kết thúc nhưng không chuyển task sang review").

`rules.rs`: task `waiting` phải có ít nhất 1 chủ đề đang chờ, nếu không thì cảnh báo. CEO bấm "Bỏ qua" để gỡ.

Không thêm trường frontmatter nào: "đang chờ ai" lấy từ phòng.

### 8.2 Lệnh mới `/reply`

`Cmd::Reply` (nhãn "Trả lời trong phòng"). File `office/.claude/commands/reply.md`. **Đích** của lần chạy là mã chủ đề `TH-…` (Runner nhận thêm loại mã này bên cạnh `T-`, `REQ-`).

Ai chạy:
- `@pm` → vai trò `pm`.
- `@T-xxxx` → `owner` của T-xxxx, phòng ban `dept` của T-xxxx (T-xxxx có thể đang `doing`, `review`, `done`).

Hồ sơ nạp sẵn:
- vai trò và phòng ban của người trả lời;
- Bàn giao của T-xxxx (nếu hỏi người làm task), để họ nhớ mình đã làm gì;
- toàn bộ chủ đề;
- các `quyet_dinh` gần đây của dự án.

Prompt chính:
1. Đọc chủ đề và các file trong `seen`.
2. Trả lời ngắn, cụ thể, dẫn nguồn (file, dòng). Không làm thay việc của người hỏi.
3. Không trả lời được: `tra_loi` nêu lý do và gắn thêm `@ceo`.
4. PM xử lý `de_xuat_task` theo mục 7.

**Phạm vi ghi:**
- Mọi vai trò trừ PM: **rỗng**. Chỉ được nhắn, không ghi file nào.
- PM: chỉ tạo mới task (mục 7.6).

Khoá chỉ gồm vùng đó, nên `/reply` chạy song song được với mọi việc khác, trừ PM đang lập kế hoạch.

**Ngân sách:** RUN json có thêm `thread`, và `task` = task của người hỏi, nên token trừ vào `budget_tokens` của task đó. Cộng ngân sách tuần của vai trò và phòng ban người trả lời, và ngân sách ngày.

### 8.3 Kết thúc `/reply` (`finalize`)

| Kết quả | Xử lý |
|---|---|
| Đã nhắn trong chủ đề | Tính lại trạng thái chủ đề. Áp dụng `new_tasks` (mục 7.3). Task chờ hết chủ đề chặn → `todo` |
| `ok` nhưng không nhắn gì | Hệ thống nhắn `@ceo`: "<vai trò> không trả lời được TH-…". Task vẫn `waiting` (chờ CEO) |
| Hết lượt gói | Ghi `RATE_LIMIT_LOG`, chạy lại sau |
| Dừng, quá giờ, hết ngân sách, lỗi | Hệ thống nhắn `@ceo` kèm lý do. Không tự chạy lại |
| Vi phạm (ghi file ngoài phạm vi) | Hoàn tác file như hiện nay. **Giữ** tin nhắn. Nhắn `@ceo` |

**Khôi phục** (`recover`): lượt `/reply` dở (có `[dispatcher] Giao <agent> trả lời TH-… (RUN-…)` mà chưa có `.json`) → ghi RUN json `error`, xếp lượt lại.

Dòng Log giao việc ghi vào **task của người hỏi** (để `stalled()` và `recover()` dùng như cũ).

### 8.4 `/work` và `/review` sau G9

- Hồ sơ `/work` nạp thêm: Bàn giao các task trước (4.2), **các chủ đề gắn với task này** (đủ nội dung), danh sách chủ đề đang mở của dự án (chỉ tiêu đề), các `quyet_dinh` gần đây của dự án.
- Hồ sơ `/review` nạp thêm các chủ đề gắn với task. **`quyet_dinh` của PM về cách hiểu tiêu chí có hiệu lực khi chấm.** PM không được đổi nội dung tiêu chí: muốn đổi thì nhắn `@ceo`.
- `office/.claude/commands/work.md` thêm bước: *Có chủ đề vừa được trả lời: đọc trước khi làm tiếp.*

### 8.5 Dispatcher

Thứ tự hàng đợi mới:
- **(0)** REQ → PM lập kế hoạch
- **(1)** chủ đề đang chờ một agent → `/reply`
- **(2)** task `review` → Reviewer
- **(3)** task `todo` → người làm

Lượt trả lời đứng trước vì ngắn, rẻ, và đang có việc treo chờ nó. Trong mỗi nhóm vẫn xếp theo ưu tiên của task người hỏi, hạn, ngày tạo, mã. Chủ đề chỉ chờ `@ceo` không vào hàng đợi.

---

## 9. Cấu hình (`vo.toml`)

```toml
[room]
enabled = true            # G9. false = không gắn MCP server, agent làm như trước G9
threads_per_task = 2      # chủ đề mới mỗi task
messages_per_thread = 6   # tin của agent mỗi chủ đề
messages_per_run = 3
replies_per_agent = 2     # lượt trả lời của 1 người trong 1 chủ đề
spawn_tasks_per_thread = 2 # task phát sinh tự duyệt mỗi chủ đề (mục 7.5)
standup_at = "08:30"      # họp đứng tự động. "" = tắt
```

## 10. Họp đứng tự động (0 token)

Khi đang mở `vo serve`, sau `standup_at` mỗi ngày làm việc (viết bù nếu mở máy muộn, cùng cách với `report.rs`), hệ thống gửi 1 `thong_bao` vào kênh của mỗi dự án `active`:

```
Họp đứng 22/12 · P-005
- writer: hôm qua xong T-0014 (→ review), T-0015 (→ review). Hôm nay: T-0017. Vướng: không
- analyst: hôm qua không chạy. Hôm nay: chờ T-0016 xong
- Đang chờ: TH-…-1 chờ @pm (từ 15:30 hôm qua)
- Chờ CEO: T-0018 bị chặn: "Chọn hosting…?"
```

Lấy từ RUN json, Log task, hàng đợi Dispatcher, phòng. Không gọi Claude.

## 11. Web UI

| Trang | Nội dung |
|---|---|
| **Phòng** `/room` (mới, sidebar) | Danh sách chủ đề mọi dự án: lọc dự án, task, người, trạng thái. Số đếm "Chờ CEO" trên sidebar |
| **Chủ đề** `/room/TH-…` | Dòng tin theo thời gian (người gửi, gắn tên, loại tin, task, lần chạy). Ô nhắn của CEO: chọn `to`, `kind` (`tra_loi`, `hoi`, `quyet_dinh`, `thong_bao`) |
| **Dự án** | Tab "Phòng" của dự án |
| **Task** | Các chủ đề gắn với task, mục Bàn giao. Task `waiting`: "đang chờ @pm ở TH-…", nút **Bỏ qua, làm theo phương án mặc định** |
| **Bảng** | Cột "Chờ đồng nghiệp" giữa "Đang làm" và "Chờ duyệt" |
| **Tổng quan, Hàng đợi** | Đếm `waiting`, chủ đề chờ CEO. Hàng đợi hiện lượt "Trả lời TH-…" |
| **Lần chạy** | Tin nhắn agent gửi trong lần chạy (đọc từ `.room.jsonl`) |

CEO nhắn qua `ops.rs` (hàm mới `room_post`): ghi `room/ceo-YYYY-MM.jsonl`, commit `ceo: nhắn TH-…`. CEO trả lời có thể làm task chờ chuyển `todo` ngay (mục 8.1). Chặn form từ trang lạ như các form khác.

**Báo cáo** (`report.rs`): thêm dòng "Phòng: N tin, M chủ đề mới, K chờ CEO, X task phát sinh".

---

## 12. Kế hoạch làm (mỗi bước xong là dùng được)

| Bước | Việc | Xong khi | Ngày |
|---|---|---|---|
| **G9.0** Thử thật | Chạy `claude -p` thật với `--mcp-config` + `--strict-mcp-config` + `--allowedTools mcp__vo__room_post`, chế độ `dontAsk`, đường dẫn có dấu cách. Lưu stream mẫu vào `tests/fixtures/claude-output/07-stream-mcp.jsonl`. Kiểm tra Dừng có kill tiến trình `vo mcp` | Biết chắc tham số và tên tool trong stream, **không đoán** (như G0.3) | 0,5 |
| **G9.1** Bàn giao | Mục 4 | Hồ sơ `/work` có Bàn giao của task trước | 0,5 |
| **G9.2** Phòng: dữ liệu | Nhật ký, bảng `messages`/`threads`, `vo reindex`, `vo validate` (dòng JSON hỏng, chủ đề không tồn tại, gắn tên sai), `vo mcp` + 2 công cụ, trần | Agent nhắn được, tin hiện trong DB | 1,5 |
| **G9.3** Trả lời theo lượt | `waiting`, `Cmd::Reply`, Dispatcher, `finalize`, `recover`, ngân sách | 1 câu hỏi `@pm` tự được trả lời, task tự chạy tiếp | 1,5 |
| **G9.4** Việc phát sinh | Mục 7 | PM tạo task, task chờ tự nối `depends_on` | 0,5 |
| **G9.5** Web + CEO | Mục 11 | CEO đọc mọi chủ đề, trả lời, Bỏ qua | 1 |
| **G9.6** Họp đứng, báo cáo | Mục 10, báo cáo | Mỗi sáng có tin họp đứng | 0,5 |
| | **Tổng** | | **khoảng 6** |

## 13. Danh sách sửa

| File | Việc |
|---|---|
| `office/CLAUDE.md`, `office/AGENTS.md` | Mục 6.5, bảng trạng thái có `waiting`, bản đồ thư mục có `room/` |
| `office/agents/roles/{coder,writer,analyst}.md` | Bàn giao, khi nào hỏi, hỏi xong làm gì |
| `office/agents/roles/pm.md` | Mục mới "Trả lời trong phòng" và "Xử lý đề xuất task" (mục 7) |
| `office/agents/roles/reviewer.md` | Đọc chủ đề của task. `quyet_dinh` của PM có hiệu lực khi chấm. Thiếu Bàn giao chỉ là Gợi ý |
| `office/.claude/commands/reply.md` (mới), `work.md`, `review.md` | Mục 8.2, 8.4 |
| `office/vo.toml` | `[room]` |
| `app/src/model.rs` | `TaskStatus::Waiting`, kiểu `Message`, đọc mục Bàn giao |
| `app/src/room.rs` (mới) | Đọc/ghi nhật ký, kiểm tra tin, tính trạng thái chủ đề, trần |
| `app/src/mcp.rs` (mới) | MCP server stdio (`vo mcp`) |
| `app/src/main.rs` | Lệnh `mcp` (ẩn) |
| `app/src/config.rs` | `[room]` |
| `app/src/index.rs` | Bảng `messages`, `threads` |
| `app/src/rules.rs` | Kiểm tra nhật ký, `waiting`, cảnh báo thiếu Bàn giao |
| `app/src/runner.rs` | `Cmd::Reply`, đích `TH-…`, `--mcp-config`, `profile`, `violations` (task phát sinh), `finalize` (`waiting`, `new_tasks`), `recover` |
| `app/src/dispatcher.rs` | Nhóm (1) `/reply` |
| `app/src/watch.rs` | Theo dõi `.jsonl` |
| `app/src/ops.rs` | CEO nhắn, Bỏ qua |
| `app/src/report.rs` | Họp đứng, dòng Phòng trong báo cáo |
| `app/src/web/*`, `templates/room*.html`, `static/app.css` | Mục 11 |
| `app/src/bin/fake-claude.rs` | Đọc `--mcp-config`, tự chạy `vo mcp` và gọi công cụ bằng JSON-RPC thật (test cả giao thức) |
| `app/tests/room.rs` (mới), `tests/*` | Mục 14 |
| `app/tests/fixtures/office-sample/` | CLAUDE.md, template, vo.toml cho khớp |
| `PLAN.md`, `app/README.md` | Thêm G9 |

## 14. Test

Kịch bản fake-claude mới (chọn bằng dòng `fake: …` trong task như hiện nay):

| Kịch bản | Fake-claude làm |
|---|---|
| `ask-pm` | `/work` hỏi `@pm`, để `doing` → `waiting`. `/reply` PM trả lời → `todo`. `/work` lần 2 xong → `review` |
| `ask-dep` | Như trên, hỏi `@T-xxxx` |
| `ask-and-finish` | Hỏi rồi vẫn làm xong → `review`, chủ đề vẫn mở, không chặn |
| `propose-task` | `/work` gửi `de_xuat_task`. PM tạo T mới + `quyet_dinh` → task chờ có thêm `depends_on`, `todo`, đợi T mới |
| `propose-over-limit` | PM tạo 3 task, hoặc vượt ngân sách dự án → phải `blocked` "Chờ CEO duyệt…", tạo `todo` là vi phạm |
| `room-spam` | Gửi 4 tin trong 1 lần chạy, mở 3 chủ đề → công cụ từ chối đúng trần |
| `reply-overreach` | `/reply` của writer ghi file output → hoàn tác, tin nhắn vẫn còn, `@ceo` |
| `reply-silent` | `/reply` không nhắn gì → `@ceo`, task vẫn `waiting` |
| `self-waiting` | `/work` tự sửa `status: waiting` → vi phạm |

Test cần có:
1. **Bàn giao:** hồ sơ chứa đúng Bàn giao, cắt đúng, task cũ vẫn chạy.
2. **Luồng đủ** (`tests/dispatcher.rs`): 1 REQ, 2 task nối nhau, task 2 hỏi task 1, đề xuất 1 task phát sinh, tất cả tới `done`, REQ `done`, CEO không bấm gì.
3. **Công cụ:** mọi luật ở 6.3, 6.4. Không mạo danh được (tham số `from` bị bỏ qua). Không đọc được phòng của dự án khác.
4. **Nhật ký:** xoá `.vo/index.db` rồi `vo reindex` → phòng y hệt. Dòng JSON hỏng → `vo validate` báo đúng file, dòng.
5. **Song song:** 2 lần chạy cùng nhắn vào 1 chủ đề → 2 file `.room.jsonl` riêng, không mất tin. `/reply` chờ khi PM đang lập kế hoạch.
6. **Ngân sách:** token của `/reply` trừ vào task người hỏi và ngân sách tuần người trả lời.
7. **Khôi phục:** tắt app giữa `/reply` → mở lại, có RUN json, xếp lượt lại.
8. **Dừng:** bấm Dừng → không còn tiến trình `vo mcp`.
9. **CEO:** nhắn, trả lời làm task chờ về `todo`, Bỏ qua, có commit, chặn form trang lạ.
10. **Họp đứng:** đúng nội dung, viết bù, không gửi 2 lần trong 1 ngày.
11. **Tương thích:** `[room] enabled = false` → chạy y như trước G9. Dữ liệu `office/` hiện tại qua `vo validate` không lỗi mới.
12. `cargo clippy` sạch, toàn bộ test cũ vẫn chạy.

## 15. Quyết định cần CEO chốt

| # | Câu hỏi | Đề xuất | Lý do |
|---|---|---|---|
| Q1 | Lưu trao đổi ở đâu | **Đã chốt: cách B.** Nhật ký `.jsonl` là gốc, SQLite là index, agent nhắn qua công cụ | Giữ D3, có git và sao lưu, chạy song song không ghi đè |
| Q2 | Được gắn tên ai | `@pm`, `@T-xxxx` cùng dự án, `@all`, `@ceo`. Không `@reviewer` | Reviewer tốn và dễ thành duyệt trước |
| Q3 | Hỏi xong có bắt buộc chờ không | Không. Chỉ chờ (`waiting`) khi kết thúc lần chạy mà chưa xong việc | Như người thật: hỏi rồi làm tiếp phần khác |
| Q4 | Trần | Như mục 9 | Chặn vòng lặp, có thể chỉnh sau 1–2 tuần |
| Q5 | Task phát sinh tự duyệt | Tối đa 2 mỗi chủ đề, trong ngân sách dự án. Vượt thì `blocked` chờ CEO | Không phình dự án mà CEO không biết |
| Q6 | Token lượt trả lời tính vào đâu | Task của người hỏi (+ ngân sách tuần người trả lời) | Ai cần thì người đó trả |
| Q7 | `quyet_dinh` của PM có ràng buộc Reviewer không | Có, với **cách hiểu** tiêu chí. Đổi tiêu chí thì phải CEO | Tránh người làm theo PM mà vẫn bị trả lại |
| Q8 | Họp đứng | Có, 08:30, 0 token | Rẻ, giúp CEO nắm tình hình mỗi sáng |

## 16. Để sau (sau G9, chưa xếp giai đoạn)

- **Họp có chủ trì:** PM mời 2–3 người, tối đa 2 vòng, chốt `quyet_dinh` và việc phát sinh. Dùng cho họp khởi động dự án và rút kinh nghiệm (ghi vào `lessons.md`).
- Người được hỏi sửa output cũ của mình trong lượt trả lời.
- Kênh chung toàn công ty (CEO thông báo cho mọi dự án).
- Thông báo ra ngoài (máy tính, điện thoại) khi có tin `@ceo`.

## 17. Tiêu chí xong (DoD)

- [ ] Mọi test ở mục 14 chạy qua, `cargo clippy` sạch.
- [ ] G9.0 có stream mẫu thật của lần chạy dùng công cụ `room_post`.
- [ ] Chạy thật 1 REQ: có Bàn giao trong hồ sơ, ít nhất 1 câu hỏi `@pm`, 1 câu hỏi `@T-xxxx`, 1 task phát sinh, tất cả tới `done` mà CEO không phải bấm gì.
- [ ] CEO xem được mọi chủ đề trên web, trả lời được, thấy hộp "Chờ CEO".
- [ ] Xoá `.vo/index.db` → `vo reindex` → phòng không mất tin.
- [ ] `vo validate` trên `office/` thật không có lỗi mới.
- [ ] PLAN.md có mục G9, `memory/decisions.md` có các DEC của mục 15.

---

## 18. Kết quả G9.0 (21/12/2026)

Thử với Claude Code **2.1.353** (cài qua npm: `claude.cmd` → `node_modules/@anthropic-ai/claude-code/bin/claude.exe`), MCP server giả bằng Node, file cấu hình và server đặt trong thư mục có dấu cách, model `haiku`, đúng bộ tham số của Runner (DEC-0015) cộng `--mcp-config`. Tốn khoảng 2 lần chạy ngắn.

Mẫu đã lưu:
- `app/tests/fixtures/claude-output/07-stream-mcp.jsonl` (+ `.exit`, `.stderr`): stream thật, gồm gọi được, bị `claude` chặn, bị server từ chối.
- `app/tests/fixtures/claude-output/07-mcp-server-in.jsonl`: các tin `claude` gửi cho server (bắt tay, `tools/list`, `tools/call`). Dùng để viết `vo mcp` và test.

| # | Kết quả | Ảnh hưởng tới thiết kế |
|---|---|---|
| 1 | `--mcp-config <file có dấu cách>` + `--strict-mcp-config` chạy được. `system/init` báo `mcp_servers: [{"name":"vo","status":"connected"}]` | Như mục 6.1 |
| 2 | Tên công cụ trong stream: `mcp__vo__room_post`, `mcp__vo__room_read` | `--allowedTools` ghi đúng tên này |
| 3 | **`--tools` không lọc công cụ MCP.** Công cụ không có trong `--allowedTools` vẫn hiện trong `init`, chỉ bị chặn khi gọi (`permission_denied`, có trong `permission_denials` của `result`) | `vo mcp` **chỉ liệt kê** công cụ dành cho lần chạy đó. Không dựa vào `--tools` |
| 4 | Server trả `isError: true` + nội dung → model nhận được lý do và trả lời đúng theo đó (bị từ chối `@reviewer` thì chuyển sang hỏi `@pm`) | Cách báo lỗi của `room_post` ở mục 6.3 dùng được |
| 5 | Trước `initialize`, claude gửi `server/discover` (có `id`). Trả lỗi `-32601` (method not found) thì claude chuyển sang `initialize` bình thường | `vo mcp` phải trả `-32601` cho mọi method lạ có `id`, và bỏ qua thông báo (không có `id`) |
| 6 | `initialize` gửi `protocolVersion: "2025-11-25"`. Trả lại đúng phiên bản claude gửi là được | `vo mcp` trả lại phiên bản nhận được |
| 7 | Tham số tiến trình (`--run`, `--agent`, `--task`) tới server nguyên vẹn. `cwd` của server = `cwd` của claude (office/) | Danh tính qua tham số như mục 6.1 |
| 8 | `taskkill /F /T` trên tiến trình `claude.cmd` dọn hết: `cmd.exe`, `claude.exe`, tiến trình MCP server và con của nó | `kill_tree` hiện có là đủ, không cần sửa |
| 9 | Stream có thêm loại tin `system/thinking_tokens`, `system/permission_denied`, `rate_limit_event` | Kiểm tra `live.rs`, `claude_output.rs` bỏ qua đúng (test bằng mẫu 07 ở G9.2) |

**Phát hiện thêm (ngoài G9):** `system/init` của lần chạy liệt kê cả plugin và skill cài trong tài khoản Claude của CEO. Agent của công ty có thể thấy chúng. Nên xem lại ở một việc riêng (ví dụ thêm `--setting-sources` hoặc tắt plugin cho lần chạy agent).

**Sửa DEC-0015** (ghi DEC mới khi ghi các DEC của mục 15): bộ tham số thêm `--mcp-config runs/<tháng>/RUN-….mcp.json` (chỉ server `vo`) khi `[room] enabled = true`. Vẫn giữ `--strict-mcp-config`.

## 19. Kết quả G9.1 (21/12/2026)

| Phần | Đã làm |
|---|---|
| `app/src/model.rs`, `store.rs` | `Task.handoff` (nội dung `## Bàn giao`), `Task.review_last` (lần chấm cuối: `Lần N · …: Đạt a, Không đạt b`). Hàm `section_text`, `review_last` |
| `app/src/runner.rs` | `handoffs()` dựng phần "Bàn giao từ các task trước", `clip()` cắt ở ranh giới dòng (`HANDOFF_MAX_CHARS = 1500`). `profile()` có thêm tham số `extra`. `prepare()` nạp phần này cho `/work` |
| `app/src/rules.rs` | `HANDOFF_SINCE = "2026-12-22"`, cảnh báo task mới tới `review`/`done` mà Bàn giao rỗng |
| `app/src/bin/fake-claude.rs` | Kịch bản `ok` viết mục Bàn giao như agent thật |
| `office/agents/roles/{writer,coder,analyst}.md` | Đọc Bàn giao trước. "Khi xong" bước 1: viết Bàn giao theo mẫu |
| `office/agents/roles/reviewer.md` | Không trả lại vì thiếu Bàn giao, chỉ ghi Gợi ý |
| `office/CLAUDE.md`, `AGENTS.md` | Mục "Bàn giao" trong phần 4 |
| Test | `model::handoff_and_review_last`, `runner::work_profile_has_handoffs_of_dependencies`, `long_handoff_is_clipped_at_line_boundary`, `missing_handoff_warns_only_for_new_tasks` |

Kết quả: `cargo test` 102 test qua (98 cũ + 4 mới). `vo validate` trên `office/` thật: 0 lỗi, 0 cảnh báo.
Chưa chạy được `cargo clippy`: toolchain `stable-x86_64-pc-windows-msvc` chưa cài thành phần clippy (`rustup component add clippy`).
Chưa commit. `office/` có thay đổi ở 6 file luật (agent dùng ngay ở lần chạy sau), `app/` cần build lại `bin/vo.exe` (`dong-goi.cmd`) thì `vo serve` mới nạp Bàn giao.

## 20. Kết quả G9.2 (21/12/2026)

| Phần | Đã làm |
|---|---|
| `app/src/room.rs` (mới) | `Message`, đọc nhật ký (`runs/<tháng>/RUN-….room.jsonl`, `room/ceo-…`, `room/system-…`), `threads()` (đang chờ ai, đóng, số tin agent), `check_post()` (luật 6.3 + trần 6.4), `append()`, `read()` / `render_*` cho agent |
| `app/src/mcp.rs` (mới) | `vo mcp`: `initialize` (trả lại phiên bản claude gửi), `ping`, `tools/list`, `tools/call`; method lạ → `-32601`; thông báo → bỏ qua. `config_json()`, `allowed()`, `vo_exe()` |
| `app/src/main.rs` | Lệnh ẩn `vo mcp --run --agent --task --cmd`. `vo reindex` in thêm số tin nhắn |
| `app/src/config.rs` | `[room]` (`RoomCfg`), thiếu mục = **tắt** |
| `app/src/store.rs` | `Office.messages`. Bỏ qua `RUN-….mcp.json` khi đọc bản ghi lần chạy |
| `app/src/index.rs` | Bảng `messages`, `threads` (dựng lại từ nhật ký) |
| `app/src/rules.rs` | `check_room`: mã tin trùng, chủ đề không có tin mở đầu, khác dự án, task / người nhận / loại tin không hợp lệ |
| `app/src/runner.rs` | `/work`, `/review` khi `[room] enabled`: ghi `RUN-….mcp.json`, thêm `--mcp-config`, thêm `mcp__vo__room_read,mcp__vo__room_post` vào `--allowedTools`. `finalize` commit `.mcp.json` và `.room.jsonl` cùng lần chạy |
| `app/src/bin/fake-claude.rs` | Client MCP thật (đọc `--mcp-config`, chạy `vo mcp`, bắt tay như claude 2.1.353). Kịch bản `room`, `room-spam` |
| `office/vo.toml` | Mục `[room]`, **`enabled = false`** tới khi xong G9.3 |
| Test | `tests/room.rs` (7 test), `room::tests::targets_and_journals`, `claude_output::tests::mcp_stream_g9` |

**Khác hoặc thêm so với spec:**
- **`seen` phải là file có thật** trong office/ (không `..`, không `...`). Chạy thử với claude thật, agent ghi `projects/.../tasks/T-0014.md` mà vẫn được nhận: `seen` là bằng chứng đã tự tìm, nên phải kiểm.
- **Tin mở chủ đề là tin có `title`**, không phải tin đầu tiên theo giờ: tin cùng giây ở 2 file khác nhau có thể đứng trước tin mở (gặp khi test CEO trả lời cùng giây).
- **`vo_exe()`**: `VO_BIN` → chương trình đang chạy nếu là `vo` → `vo(.exe)` cạnh file `claude` Runner dùng. Cargo mới đặt file test ở `target/<profile>/build/vo/<hash>/out/`, nên không đoán theo thư mục cha được; khi test, fake-claude và vo nằm cùng thư mục.
- Luật phòng dự án cho agent (mục 6.5) **chưa** ghi vào `office/CLAUDE.md`: ghi ở G9.3 cùng lúc bật `[room]`, để agent không được dặn dùng công cụ chưa có.

**Chạy thử với claude thật** (Claude Code 2.1.353, haiku, bản sao office/ trong thư mục tạm, `vo mcp` thật): agent gọi `room_read` → `room_post` (hỏi `@pm`, có `seen`, `fallback`) → `room_read` chủ đề vừa mở; câu trả lời của `room_post` dẫn agent đúng ("PM chưa trả lời, task đang chờ"). Nhật ký có đúng 1 tin, `from: writer`, `as_task: T-0014` do Rust điền; `vo validate` không lỗi.

## 21. Kết quả G9.3 (21/12/2026)

| Phần | Đã làm |
|---|---|
| `app/src/model.rs` | `TaskStatus::Waiting` (`waiting`). `Run.thread`, `Run.reply_for` |
| `app/src/room.rs` | `Thread.pending` (người hỏi, người được hỏi, lúc hỏi). Tin của **CEO** sau câu hỏi = đã trả lời thay mọi người. `blocking()`, `linked()`, `replies()`, `decisions()`, `system_post()` (ghi `room/system-<tháng>.jsonl`) |
| `app/src/mcp.rs`, `main.rs` | `Ident.thread`, tham số `--thread` (chỉ khi có). Lượt `/reply` chỉ nhắn được vào chủ đề của nó: bỏ trống `thread` = chủ đề đó, có `title` hoặc chủ đề khác → từ chối |
| `app/src/runner.rs` | `Cmd::Reply` ("Trả lời trong phòng"), đích `TH-…`. `check()`: `reply_due` chọn người cần trả lời. `Spec.task` (task tính ngân sách, ghi vào RUN json), `Spec.reply_for`. Hồ sơ: `room_context` cho `/work` (chủ đề dính tới task, chủ đề khác đang mở, 5 quyết định gần nhất) và `/review` (chủ đề dính tới task); `reply_context` cho `/reply`. `finalize`: `doing → waiting`, `reply_done`, `release_waiting` cuối mỗi lần chạy. `recover`: lượt `/reply` dở |
| `app/src/dispatcher.rs` | Nhóm (1) `/reply`; REQ (0), review (2), todo (3). `Item.task` (task của người hỏi, để mở đúng trang). Dòng Log `REPLIED_LOG` không bị coi là "không tiến triển" |
| `app/src/rules.rs` | Cảnh báo task `waiting` không còn câu hỏi nào đang chờ |
| `app/src/web/` | Nhãn "Chờ đồng nghiệp"; cột này trên Kanban chỉ hiện khi có task; trang task giải thích vì sao không có nút ▶ |
| `office/` | `.claude/commands/reply.md` (mới), `work.md`, `review.md`; `CLAUDE.md` + `AGENTS.md` (nguyên tắc 1–2, `room/`, `waiting`, mục 9 "Phòng dự án"); `pm.md` (Trả lời trong phòng), `reviewer.md` (quyết định của PM có hiệu lực khi chấm) |
| Test | `tests/room.rs` thêm 9 test: hỏi @pm → `waiting` → `/reply` → `todo` → làm xong; hỏi @T-xxxx; hỏi rồi làm xong luôn; `/reply` im lặng → @ceo, CEO trả lời → `todo`; `/reply` ghi file → hoàn tác, giữ tin; agent tự ghi `waiting` → vi phạm; khôi phục `/reply` dở; cảnh báo `waiting`; **Dispatcher tự chạy cả vòng** (hỏi → trả lời → làm → duyệt, CEO không bấm gì). Kịch bản fake-claude `ask-pm`, `ask-dep`, `ask-and-finish`, `reply-silent`, `reply-overreach`, `self-waiting` |

**Người được hỏi trả lời thế nào** (`reply_due`, theo thứ tự được hỏi, bỏ qua `@ceo`):
- Đã gửi đủ `replies_per_agent` tin trong chủ đề → không xếp lượt, chờ CEO.
- Đã có 1 lượt `/reply` sau câu hỏi mà không ra câu trả lời (im lặng, lỗi, dừng, hết ngân sách) → không xếp lượt lại, chờ CEO. Ngoại lệ: bị giới hạn gói, hoặc app tắt giữa chừng (`RECOVER_LOG`): xếp lại.
- Chủ đề đã đủ `messages_per_thread` tin của nhân viên → chờ CEO.
- Lượt trả lời viết thay người làm `T-xxxx` thì MCP nhận `--task T-xxxx`, nên tin có `as_task: T-xxxx` và chủ đề tính là T-xxxx đã trả lời.

**Khác hoặc thêm so với spec:**
- **Đưa task chờ về `todo` ở cuối mọi lần chạy** (`release_waiting`), không chỉ sau `/reply`: người làm T-xxxx trả lời ngay trong lần `/work` của họ, hoặc PM chốt bằng `quyet_dinh`, cũng gỡ được.
- **Lượt không có kết quả**: hệ thống gửi `hoi` tới `@ceo` (để chủ đề hiện "đang chờ @ceo"). Lượt vi phạm: hệ thống gửi `thong_bao` tới `@ceo`, câu trả lời vẫn tính (người hỏi được chạy tiếp).
- Chủ đề quá dài: chưa có tin tự động "CEO chốt giúp". Dispatcher chỉ không xếp lượt nữa, lý do hiện trong hàng đợi. Làm cùng trang CEO ở G9.5.
- PM chưa được tạo task trong lượt `/reply` (phạm vi ghi rỗng cho mọi người): G9.4.
- **Sửa lỗi có từ trước:** agent tạo file mới rồi bị hoàn tác thì file không còn, `git add` lỗi làm hỏng cả commit của lần chạy. Nay chỉ commit file còn tồn tại hoặc đã có trước lần chạy.
- `[room]` trong `office/vo.toml` **vẫn `false`**: `bin/vo.exe` đang chạy là bản trước G9.3 (đọc lại vo.toml mỗi lần chạy, nên bật bây giờ thì câu hỏi của agent không có ai trả lời). Đóng gói lại bản có G9.3 rồi đổi `enabled = true`.

**Chạy thử với claude thật** (Claude Code 2.1.353, PM dùng haiku, bản sao office/, test `real_claude_answers_a_question` chạy bằng `VO_REAL_CLAUDE=1 … -- --ignored`): dựng sẵn câu hỏi của T-0017 cho `@pm` ("dưới 500 hay 800 từ?"). PM đọc file task, trả lời `tra_loi` dẫn nguồn và chỉ ra câu hỏi sai tiền đề (tiêu chí thật là 120–200 từ, bài đang 186 từ). Không vi phạm, T-0017 tự `waiting → todo`.

## 22. Kết quả G9.4 (21/12/2026)

| Phần | Đã làm |
|---|---|
| `app/src/runner.rs` | Lượt `/reply` của PM có phạm vi ghi `projects/<dự án>/tasks/T-*.md` (`spawn_scope`). `violations`: lượt `/reply` chỉ được **tạo mới**; task mới `todo`, hoặc `blocked` với lý do bắt đầu `SPAWN_BLOCKED` ("Chờ CEO duyệt task phát sinh"). `spawn_violations`: `new_tasks` của `quyet_dinh` phải đúng là các task vừa tạo; task `todo` không quá số chỗ còn lại của chủ đề (`spawn_tasks_per_thread`) và tổng `budget_tokens` không quá token còn lại của dự án. `apply_spawn`: thêm task mới vào `depends_on` của task đề xuất (bỏ qua nếu thành vòng), task chờ duyệt thì báo `@ceo`. Hồ sơ `/reply` của PM có mục "Task phát sinh" ghi giới hạn còn lại |
| `app/src/rules.rs` | `new_tasks` trỏ tới task không còn (bị hoàn tác) → **cảnh báo**, không phải lỗi: nhật ký chỉ ghi thêm, tin quyết định vẫn còn |
| `office/` | `pm.md`: mục "Xử lý đề xuất task"; `reply.md`: PM được tạo task mới |
| Test | `tests/room.rs` thêm 5 test: PM tạo 1 task, task đề xuất đợi nó; 2 `todo` + 1 `blocked` đúng luật, báo CEO; vượt số chỗ / vượt ngân sách / sửa task có sẵn → hoàn tác, office vẫn hợp lệ; PM từ chối; **Dispatcher chạy task phát sinh xong rồi mới làm tiếp task đề xuất**. Kịch bản fake-claude `propose-task`, `propose-blocked`, `propose-over-limit`, `propose-budget`, `propose-modify`, `propose-reject` |

**Cách hiểu đã chọn:**
- "Phần còn lại của `budget_tokens` dự án" = `budget_tokens` của dự án trừ token **đã dùng** (mọi lần chạy của các task trong dự án), không trừ ngân sách đã chia cho task. Trừ theo phần đã chia thì gần như dự án nào cũng hết, mọi task phát sinh đều phải chờ CEO. Dự án `budget_tokens: 0` = không giới hạn.
- Số chỗ mỗi chủ đề tính mọi task đã ghi trong `new_tasks` của chủ đề (cả task chờ CEO duyệt).
- Task được nối `depends_on`: người gửi `de_xuat_task` trong chủ đề (mặc định task của chủ đề), chỉ khi task đó đang `waiting` hoặc `todo`. Task đã `review`/`done` không bị nối.
- Lượt PM vi phạm: file bị hoàn tác nhưng `quyet_dinh` vẫn đóng chủ đề, nên task đề xuất chạy tiếp theo `fallback`; hệ thống báo `@ceo`.
- Dispatcher không cần sửa: luật "chỉ giao khi mọi `depends_on` đã `done`" có sẵn làm task đề xuất tự đợi.
- Lượt `/reply` của PM khoá cả thư mục task của dự án, nên chờ các lần `/work` cùng dự án đang chạy (ngắn, chấp nhận được).

**Chạy thử với claude thật** (PM dùng haiku, bản sao office/, `real_claude_pm_spawns_a_task`): T-0017 đề xuất làm ảnh minh hoạ. PM thấy ảnh nằm ngoài "Phạm vi" của P-005, tự tạo T-0018 (`designer`/`marketing`, 100000 token) ở trạng thái `blocked` "Chờ CEO duyệt…", gửi `quyet_dinh` có `new_tasks: [T-0018]` cho T-0017 và `@ceo`. Không vi phạm; Rust nối `depends_on: [T-0018]` cho T-0017; office không lỗi.

## 23. Kết quả G9.5 (21/12/2026)

| Phần | Đã làm |
|---|---|
| `app/src/ops.rs` | `room_post`: CEO nhắn (luật chung `check_post`, người gửi `ceo`), ghi `room/ceo-YYYY-MM.jsonl`, rồi `release_waiting`; commit `ceo: nhắn TH-…`. `skip_wait`: nút **Bỏ qua** của task `waiting`: CEO gửi `quyet_dinh` vào từng chủ đề đang chặn task ("làm theo phương án mặc định (fallback)" + ghi chú), chủ đề đóng, task về `todo`. Không còn chủ đề nào chặn thì chỉ đổi `todo`. Commit `ceo: bỏ qua chờ trả lời T-… (chốt TH-…)` |
| `app/src/web/room.rs` (mới) | `/room`: danh sách chủ đề, lọc dự án / trạng thái (chờ CEO, đang mở, đã đóng) / task (`?task=`), form "CEO mở chủ đề mới". `/room/TH-…`: dòng tin (người gửi, gắn tên, loại tin, giờ, lần chạy, `seen`, `fallback`, task phát sinh), ô CEO nhắn (`tra_loi`, `quyet_dinh`, `hoi`, `thong_bao`, chọn sẵn người hỏi), nút Bỏ qua cho task đang chờ. Chủ đề đã đủ `messages_per_thread` tin: nhắc CEO chốt bằng Quyết định. `POST /room/{id}/post`, `/room/new/post`, `/tasks/{id}/skip`: chặn form từ trang lạ như mọi form khác |
| Trang khác | Thanh bên: mục **Phòng dự án**, huy hiệu đỏ = số chủ đề chờ CEO. Task: phần "Phòng dự án" (chủ đề dính tới task; task `waiting` hiện "đang chờ @pm ở TH-…" + nút Bỏ qua). Lần chạy: tin agent gửi trong lần chạy. Tổng quan: dòng "N chủ đề chờ CEO · M việc chờ đồng nghiệp". Dự án: liên kết "Phòng dự án" (lọc theo dự án). Hàng đợi đã hiện lượt "Trả lời trong phòng TH-…" từ G9.3 |
| `app/src/report.rs` | `room_line`: "Phòng: N tin, M chủ đề mới, K chờ CEO, X task phát sinh" trong báo cáo ngày và tuần (K tính lúc viết báo cáo) |
| Test | `tests/room.rs` thêm 4 test: mọi trang hiện đúng phòng (danh sách, lọc, chủ đề, task, lần chạy, tổng quan, dự án, 404); CEO trả lời → task `todo`, commit đúng, form trang lạ / `sec-fetch-site: cross-site` bị 403, tin sai luật báo lỗi không ghi, `quyet_dinh` đóng chủ đề; Bỏ qua → chủ đề đóng, task `todo`, task không chờ bị từ chối; CEO mở chủ đề mới (thiếu tiêu đề bị từ chối); dòng báo cáo |

**Cách hiểu đã chọn:**
- "Tab Phòng của dự án": trang Dự án không có tab, nên làm thành liên kết sang `/room?project=P-…` (cùng 1 danh sách, có lọc), không làm trang thứ hai.
- Bỏ qua = CEO **chốt** (`quyet_dinh`) chủ đề, không chỉ đổi trạng thái task: nếu chỉ đổi `todo` thì câu hỏi còn mở, Dispatcher vẫn xếp lượt trả lời và lần sau task lại chờ.
- CEO nhắn vào chủ đề nào cũng tính là trả lời mọi câu hỏi trước đó (như G9.3), nên một tin `tra_loi` đủ để giao lại task đang chờ.
- Chưa có tin tự động "CEO chốt giúp" khi chủ đề quá dài: trang chủ đề hiện lời nhắc, CEO chốt bằng tay.

## 24. Kết quả G9.6 (22/12/2026)

| Phần | Đã làm |
|---|---|
| `app/src/standup.rs` (mới) | `due`: dự án `active` chưa có tin họp đứng hôm nay, đã qua `standup_at` (phòng tắt hoặc `standup_at = ""` thì không gửi). `text`: nội dung theo mẫu mục 10. `post_due`: ghi `thong_bao` gửi `@all` vào `room/system-<tháng>.jsonl`, chủ đề `TH-hop-dung-<dự án>` (tin đầu tiên mở chủ đề "Họp đứng hằng ngày · P-…") |
| `app/src/web/mod.rs` | Việc định kỳ của `vo serve` (`chores`, cùng chỗ viết báo cáo) gửi họp đứng, commit `room: họp đứng dd/mm (P-…)`, ghi chú ở thanh bên |
| `app/src/main.rs` | `vo standup`: in trước tin họp đứng hôm nay của mọi dự án đang chạy, không ghi gì |
| `PLAN.md`, `app/README.md` | Thêm G9 |
| Test | `tests/room.rs` thêm 3 test: nội dung (hôm qua / hôm nay / vướng / đang chờ / chờ CEO, lý do chờ của Dispatcher, dự án không có gì thì không gửi); gửi sau giờ kể cả mở máy muộn, mỗi ngày 1 lần, hôm sau ghi tiếp vào cùng kênh, có commit, office hợp lệ; tắt khi phòng tắt hoặc `standup_at` rỗng |

Mẫu (từ test):

```
Họp đứng 23/12 · P-002
- pm: hôm qua không chạy. Hôm nay: trả lời TH-20261222-094738-1. Vướng: không
- marketing: hôm qua T-0002 (→ waiting). Hôm nay: T-0004. Vướng: T-0002 chờ @pm, T-0005 bị chặn
- Đang chờ: TH-20261222-094738-1 chờ @pm (từ 09:47 hôm qua)
- Chờ CEO: T-0005 bị chặn: "Chọn hosting nào?"
```

**Cách hiểu đã chọn:**
- "Kênh của dự án" = 1 chủ đề cố định mỗi dự án (`TH-hop-dung-P-…`), không mở chủ đề mới mỗi ngày: danh sách `/room` gọn, cả lịch sử họp đứng nằm 1 chỗ. Kênh không dính task nào nên **không** được nạp vào hồ sơ agent (không tốn token).
- "Ngày làm việc" = mọi ngày (nhân viên AI làm cả cuối tuần). Dự án không có gì để báo (không ai chạy hôm qua, không còn việc, không chờ ai) thì không gửi.
- "Viết bù": mở máy sau giờ họp thì gửi ngay. Không gửi bù cho ngày đã qua: họp đứng của hôm qua đã cũ, báo cáo ngày đã có số liệu đó.
- "Hôm qua" = các lần chạy **bắt đầu** trong ngày hôm qua của task trong dự án. Trạng thái sau mũi tên là trạng thái hiện tại của task.
- Office thật lúc làm G9.6 không có dự án `active` (P-001 đến P-005 đã xong), nên `vo standup` in "Không có dự án nào đang chạy".

## 25. Chạy thật lần đầu và 3 chỗ sửa (22/12/2026)

REQ-0006 ("Thử phòng dự án: 2 bài ngắn nối nhau", Claude thật, khoảng 3 phút, 7 lần chạy, khoảng 32 nghìn token mới):
- PM lập P-006: T-0018 (bài A) và T-0019 (bài B, phụ thuộc T-0018).
- Writer hỏi @pm về giọng văn, task chuyển `waiting`.
- PM trả lời ở lượt `/reply`: giọng văn là quyết định của CEO, tạm viết theo `brand.md`, gửi T-0018 và @ceo. Task về `todo`.
- Writer viết bài A, ghi giọng văn và thuật ngữ vào Bàn giao. Bài B dùng Bàn giao đó, không cần hỏi thêm. Reviewer duyệt cả 2 bài.
- CEO không bấm gì. Office hợp lệ, mọi thay đổi đã commit.

| Thấy khi chạy thật | Sửa |
|---|---|
| Chủ đề đóng khi task xong, dù PM vừa nhờ CEO chốt: CEO mất ô nhắn | `room::threads`: tin gửi `@ceo` (mọi loại, cả tin của hệ thống) mà CEO chưa nhắn gì sau đó thì chủ đề **chờ CEO** (huy hiệu đỏ). Task xong thì chủ đề chưa đóng, chỉ còn chờ CEO. Dispatcher không xếp lượt cho chủ đề chỉ chờ CEO. CEO nhắn bất kỳ tin nào, hoặc có `quyet_dinh`, thì chủ đề đóng |
| Họp đứng gửi ngay khi PM vừa lập dự án, gần như trống | `standup::due` bỏ dự án lập hôm nay (ngày sớm nhất trong Log `project.md`, không có thì ngày `created` sớm nhất của task) |
| Writer ghi Log "10:13" (lệnh `date` trả 10:12), đứng trước dòng 10:12 của Dispatcher | `runner::fix_log_times` (trong `finalize`, lần chạy không vi phạm): dòng Log agent **mới thêm** mà giờ ngoài khoảng chạy thì kéo về giờ bắt đầu hoặc giờ kết thúc. Dòng đã có từ trước giữ nguyên |

Test: `tests/room.rs` thêm 3 test (chủ đề mở cho CEO sau khi task xong; giờ Log; họp đứng bỏ dự án mới lập).
