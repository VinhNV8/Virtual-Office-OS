# Virtual Office OS: Kế hoạch phát triển chi tiết

> Tài liệu này nối tiếp [PROPOSAL.md](PROPOSAL.md) (kiến trúc) và prototype Web UI đã duyệt.
> Mục đích: biết **làm gì, theo thứ tự nào, xong thế nào là xong** trước khi viết dòng code đầu tiên.
> Nguyên tắc: KISS. Mỗi giai đoạn xong là **dùng được ngay**, không chờ đến cuối.

---

## 0. Tóm tắt 1 trang

| Giai đoạn | Kết quả bạn dùng được | Ước tính* |
|---|---|---|
| **G0** Chuẩn bị | Máy có đủ công cụ, repo sạch, quy ước file đã chốt | 1 ngày |
| **G1** Công ty chạy tay | Bạn gõ `/plan`, `/work`, `/review` trong Claude Code, công ty đã chạy được bằng file | 2–3 ngày |
| **G2** Lõi Rust | Lệnh `vo validate`, `vo reindex`, `vo list`: đọc và kiểm tra toàn bộ file | 3–4 ngày |
| **G3** Web UI chỉ đọc | Mở trình duyệt xem Tổng quan, Bảng, Task, Dự án, Nhân viên | 4–5 ngày |
| **G4** Web UI ghi | Giao việc, Duyệt/Quyết định, sửa task ngay trên UI | 3–4 ngày |
| **G5** Runner | Bấm "Chạy task này" trên UI, xem live log, dừng được | 3–4 ngày |
| **G6** Dispatcher tự động | Công ty tự chạy: chọn task → làm → review → trả lại / xong | 4–5 ngày |
| **G7** Vận hành dài hạn | Báo cáo tự động, ngân sách, bộ nhớ công ty, sao lưu | 3–4 ngày |

\* Ngày làm việc, khi bạn dùng Claude Code để viết code. **Tổng khoảng 4–6 tuần** nếu làm bán thời gian.

**Mốc quan trọng:**
- **Hết G1:** biết quy trình file có hợp lý không. Chưa ổn thì sửa, **chưa viết Rust**.
- **Hết G3:** có dashboard thật.
- **Hết G6:** đạt vision "công ty AI vận hành bằng Claude Code".

---

## 1. Hiện trạng và điều kiện tiên quyết

Kiểm tra trên máy ngày 03/12/2026:

| Công cụ | Trạng thái | Cần làm |
|---|---|---|
| Git | ✅ 2.54 | — |
| Node.js | ✅ v24 | Chỉ dùng để cài Claude Code CLI (app không cần Node) |
| **Rust (cargo, rustc)** | ❌ Chưa có | Cài qua `rustup` (bản stable, toolchain MSVC) + Visual Studio Build Tools |
| **Claude Code CLI (`claude`)** | ❌ Chưa có trên PATH | Hiện bạn dùng Claude Code trong VS Code. Rust cần gọi được lệnh `claude` từ terminal: cài CLI rồi chạy `claude` một lần để đăng nhập bằng tài khoản Pro/Max |
| Thư mục dự án | Chỉ có `docs/` (template trống), chưa có git | Sắp xếp lại ở G0 |

> ⚠️ Đường dẫn hiện tại có dấu cách (`AI Project`). Code Rust phải luôn truyền path đúng cách (không ghép chuỗi lệnh shell). Đây là một tiêu chí test.

---

## 2. Các quyết định cần chốt trước khi bắt đầu

Tôi đã đề xuất sẵn. Bạn chỉ cần **đồng ý hoặc sửa**.

| # | Câu hỏi | Đề xuất | Lý do |
|---|---|---|---|
| D1 | Code app và dữ liệu công ty để chung hay riêng? | **Riêng:** `app/` (code Rust) và `office/` (dữ liệu công ty, git riêng) | Agent chạy trong `office/` không bao giờ sửa được code app. Lịch sử git của công ty sạch |
| D2 | Định dạng file | **Markdown + YAML frontmatter** | Người đọc được, Claude viết chuẩn, VS Code hiển thị đẹp |
| D3 | Nguồn sự thật | **File**. SQLite chỉ là index, xoá được | Đúng nguyên tắc "mọi thứ phải ghi file" |
| D4 | Số worker chạy song song | **`"auto"`, trần 4** (đổi từ 1 ở G8) | Task độc lập chạy cùng lúc. Không ghi đè nhau nhờ khoá theo vùng ghi; không vượt quota nhờ giữ trước token. Số chỗ tự học theo giới hạn gói thật của CEO, CEO chỉ đặt trần (xem G8) |
| D5 | Giao diện web | **HTML render từ server (askama) + htmx**, không Node/React | 1 file `.exe`, không có bước build frontend |
| D6 | Ai được đổi `status` thành `done`? | **Chỉ Reviewer** (agent) hoặc **CEO** (UI) | Nguyên tắc "không tự duyệt" |
| D7 | Trả lại tối đa bao nhiêu lần? | **2 lần** rồi chuyển `blocked` → CEO | Tránh vòng lặp đốt token |
| D8 | Ngân sách token mặc định | Công ty 2,0M/ngày. Mỗi agent có ngân sách/tuần. Mỗi task có `budget_tokens` | Số khởi điểm, chỉnh sau 1–2 tuần chạy thật |
| D9 | Báo cáo ngày do ai viết? | **Rust tự tổng hợp số liệu** (không tốn token). AI chỉ viết phần nhận xét nếu bạn bật | Tiết kiệm quota |
| D10 | Truy cập UI | Chỉ `127.0.0.1` (máy của bạn), không đăng nhập | KISS. Không mở ra mạng ngoài |
| D11 | Phòng ban ở MVP | **PM, Engineering, Marketing, Reviewer** (Finance, Sales thêm ở G7) | Bắt đầu nhỏ |

---

## 3. Cấu trúc thư mục cuối cùng

```
22.Virtual Office OS/
├── PROPOSAL.md, PLAN.md         ← tài liệu thiết kế (giữ ở gốc)
├── docs/                        ← giữ làm tham khảo, sẽ chuyển dần sang office/
│
├── office/                      ← ★ DỮ LIỆU CÔNG TY (git repo riêng, agent làm việc ở đây)
│   ├── CLAUDE.md                ← luật chung cho mọi agent
│   ├── vo.toml                  ← cấu hình: ngân sách, lịch, đường dẫn claude
│   ├── company/   charter.md, goals.md, priorities.md, budget.md
│   ├── agents/    pm.md, engineering.md, marketing.md, reviewer.md
│   ├── inbox/     REQ-0001.md …
│   ├── projects/  P-001-slug/{project.md, tasks/T-0001.md, outputs/}
│   ├── memory/    decisions.md, lessons.md
│   ├── knowledge/ products.md, playbooks.md, processes.md, competitors.md
│   ├── reports/   daily/2026-12-03.md, weekly/2026-W49.md
│   ├── runs/      2026-12/RUN-20261203-0001.json (+ .log)
│   ├── .claude/commands/   plan.md, work.md, review.md, report.md   (dùng ở G1)
│   └── .vo/       office.db (SQLite, gitignore)
│
└── app/                         ← ★ CODE RUST
    ├── Cargo.toml
    ├── src/
    │   ├── main.rs          CLI: serve | reindex | validate | list | run
    │   ├── config.rs        đọc vo.toml
    │   ├── model.rs         struct Task, Project, Request, Run + enum Status
    │   ├── frontmatter.rs   tách/ghép --- yaml --- với body
    │   ├── store.rs         đọc/ghi file an toàn, sinh ID
    │   ├── rules.rs         máy trạng thái, kiểm tra hợp lệ
    │   ├── index.rs         SQLite: tạo bảng, upsert, truy vấn
    │   ├── watch.rs         theo dõi file thay đổi → reindex
    │   ├── runner.rs        gọi claude -p, đọc stream-json, ghi RUN
    │   ├── dispatcher.rs    chọn task, vòng review, ngân sách
    │   ├── scheduler.rs     báo cáo ngày/tuần
    │   ├── git.rs           auto commit, kiểm tra file bị sửa
    │   └── web/             routes + SSE
    ├── templates/           *.html (askama), theo prototype
    ├── static/              htmx.min.js, app.css (copy file, không dùng CDN)
    └── tests/
        ├── fixtures/office-sample/   bộ dữ liệu mẫu để test
        └── fake-claude/              script giả lập claude (test không tốn quota)
```

---

## 4. Hợp đồng dữ liệu (data contract)

Đây là phần **quan trọng nhất**: Rust, agent và bạn cùng tuân theo. Chốt ở G0, dùng thật ở G1, code theo ở G2.

### 4.1 Task: `projects/P-001-x/tasks/T-0004.md`

```yaml
---
id: T-0004                 # bắt buộc, duy nhất, khớp tên file
project: P-001             # bắt buộc
title: Dựng HTML landing page
owner: engineering         # tên file trong agents/
status: todo               # todo | doing | review | done | blocked | cancelled
priority: high             # urgent | high | medium | low
depends_on: [T-0001]       # có thể rỗng []
attempts: 0                # số lần bị Reviewer trả lại
budget_tokens: 300000
created: 2026-12-02
deadline: 2026-12-10       # tuỳ chọn
blocked_reason: ""         # bắt buộc có nội dung khi status = blocked
---
## Mô tả
## Acceptance Criteria
- [ ] ...
## Output
- outputs/site/index.html
## Log
- 2026-12-02 09:10 [pm] Tạo task
```

### 4.2 Các loại file khác

| File | Trường bắt buộc |
|---|---|
| `inbox/REQ-xxxx.md` | `id, title, status (new/planning/awaiting_approval/approved/rejected/done), priority, needs_plan_approval, created, project` |
| `projects/*/project.md` | `id, title, status (proposed/active/done/cancelled), goal, deadline, budget_tokens, request` |
| `runs/YYYY-MM/RUN-*.json` | `id, task, agent, started, ended, duration_ms, num_turns, input_tokens, cache_creation_tokens, cache_read_tokens, output_tokens, cost_usd_equivalent, session_id, exit (ok/error/timeout/killed/rate_limited/max_turns), summary`. Token tách 4 loại để chốt cách tính `budget_tokens` ở G5 |
| `memory/decisions.md` | Mỗi quyết định là một mục `## DEC-0012 · 2026-12-03`, ghi nối thêm (append-only) |
| `memory/lessons.md` | Mỗi bài học là một mục `## LES-0004 · 2026-12-03`, ghi nối thêm |

### 4.3 Máy trạng thái của task (ai được chuyển gì)

```
             Dispatcher                Agent phòng ban
   todo ───────────────► doing ───────────────────────► review
    ▲                      │                               │
    │                      │ Agent / Dispatcher            │ Reviewer
    │                      ▼ (lỗi, hết ngân sách, cần CEO)  ├──► done
    │                   blocked ◄──────────────────────────┤ (attempts ≥ 2)
    │   CEO (UI)           │                               │
    └──────────────────────┘◄──────────────────────────────┘ trả lại: attempts+1
```

| Chuyển | Ai được làm |
|---|---|
| todo → doing | Chỉ Dispatcher |
| doing → review | Agent được giao |
| doing → blocked | Agent (kèm `blocked_reason`) hoặc Dispatcher |
| review → done | Chỉ Reviewer hoặc CEO |
| review → todo | Reviewer (attempts + 1) |
| blocked → todo / cancelled | Chỉ CEO |
| bất kỳ → cancelled | Chỉ CEO |

Sau mỗi run, Rust **so sánh trạng thái trước và sau**. Chuyển sai luật thì hoàn tác (revert) và đặt task sang `blocked`, ghi lý do "agent vi phạm quy trình".

### 4.4 Sinh ID

- ~~Agent ghi `id: NEW`, Rust đổi thành số thật.~~ **Đã đổi (DEC-0012):** agent tự lấy số lớn nhất đang có rồi cộng 1. An toàn vì chỉ có 1 worker. `vo validate` bắt ID trùng.
- ID không bao giờ tái sử dụng, kể cả khi task bị xoá.
- Mẫu chuẩn của REQ, project, task nằm trong `office/templates/`.

---

## 5. Kế hoạch từng giai đoạn

Mỗi giai đoạn có: **Mục tiêu → Việc cần làm → Tiêu chí xong (DoD)**.

---

### G0 · Chuẩn bị (1 ngày)

**Mục tiêu:** máy và repo sẵn sàng, quy ước đã chốt.

| # | Việc | Chi tiết |
|---|---|---|
| 0.1 | Cài Rust | `rustup` + VS Build Tools. Kiểm tra `cargo --version` |
| 0.2 | Cài Claude Code CLI | Cài CLI, chạy `claude` để đăng nhập Pro/Max. Kiểm tra `claude -p "say hi" --output-format json` trả JSON |
| 0.3 | **Ghi lại format output thật** | Chạy thử `--output-format stream-json --verbose`, lưu vài file mẫu vào `app/tests/fixtures/claude-output/`. Đây là dữ liệu để viết parser, **không đoán** |
| 0.4 | Kiểm tra các flag | `claude --help`: xác nhận `--append-system-prompt`, `--allowedTools`, `--max-turns`, `--permission-mode`, `--output-format` có trong phiên bản bạn cài |
| 0.5 | Tạo `office/` | Theo mục 3. Chuyển nội dung hữu ích từ `docs/` sang, **bỏ file trùng** (xem PROPOSAL mục 1.2) |
| 0.6 | `git init` | Cho cả thư mục gốc và `office/` (repo riêng). Viết `.gitignore` (`.vo/`, `target/`) |
| 0.7 | Chốt mục 2 và mục 4 | Ghi vào `office/memory/decisions.md` như **DEC-0001 … DEC-0011** |

**DoD:**
- [x] `cargo`, `claude`, `git` chạy được từ terminal
- [x] Có ít nhất 3 file mẫu output thật của `claude -p` (chạy `app/scripts/capture-claude-output.sh`)
- [x] `office/` có đủ khung thư mục, `git init` xong (còn chờ commit lần đầu: cần đặt `git config user.name/email`)
- [x] DEC-0001 … DEC-0014 trong `office/memory/decisions.md`

> **Lưu ý 0.2:** trên Windows nên cài Claude Code bằng **trình cài native** (ra `claude.exe`), không cài qua npm (ra `claude.cmd`). Rust từ chối truyền tham số có ký tự đặc biệt vào file `.cmd` (bản vá bảo mật "BatBadBut"), nên Runner ở G5 sẽ lỗi.

**Tiến độ 03/12/2026:** đã xong 0.5, 0.6, 0.7 và phần viết file của G1 (1.1–1.3: `CLAUDE.md`, 4 agent, 4 slash command, `REQ-0001` chạy thử). Còn 0.1–0.4 (cần bạn cài đặt).
**0.1 xong (03/12/2026):** Rust 1.100.1 (stable, MSVC) qua rustup. Dùng VS Build Tools 2022 có sẵn (MSVC 14.44, Windows SDK 10.0.26100). Đã thử build `rusqlite` bundled: OK.
**0.2–0.4 xong (03/12/2026):** Claude Code 2.1.334 native (`%USERPROFILE%\.local\bin\claude.exe`, đã thêm vào PATH user, đăng nhập dùng chung với VS Code). 7 mẫu output thật trong `app/tests/fixtures/claude-output/` (gồm cả bị giới hạn gói, hết lượt, bị từ chối quyền). Phát hiện: `--max-turns` vẫn chạy nhưng ẩn khỏi `--help`; `--allowedTools` không giới hạn tool → dùng bộ flag DEC-0015; kết quả lần chạy đọc theo DEC-0016.

---

### G1 · Công ty chạy tay bằng Claude Code (2–3 ngày)

**Mục tiêu:** chứng minh quy trình file đúng **trước khi** tự động hoá. Không viết Rust.

| # | Việc | Chi tiết |
|---|---|---|
| 1.1 | Viết `office/CLAUDE.md` | Luật chung: đọc gì trước, chỉ ghi trong phạm vi, cách ghi Log, cách đổi status, khi nào báo `blocked`, không bịa số liệu |
| 1.2 | Viết 4 prompt agent | `pm`, `engineering`, `marketing`, `reviewer` theo mẫu 5 phần (PROPOSAL mục 7) |
| 1.3 | Viết 4 slash command | `/plan REQ-xxxx` (PM chia việc), `/work T-xxxx` (agent làm), `/review T-xxxx` (Reviewer), `/report` (báo cáo ngày) |
| 1.4 | Chạy thật 1 dự án nhỏ | Ví dụ: "Viết trang giới thiệu công ty (1 file .md)". Đi hết vòng: REQ → kế hoạch → 3–4 task → làm → review (cố tình để bị trả lại 1 lần) → done |
| 1.5 | Thử bằng `claude -p` | Chạy 1 task bằng lệnh `claude -p` ngoài terminal (đúng như Rust sẽ làm), xem agent có tự đổi status, ghi Log đúng không |
| 1.6 | Ghi nhận và sửa | Ghi mọi chỗ agent làm sai vào `memory/lessons.md` rồi sửa prompt/CLAUDE.md. Lặp lại đến khi trơn tru |

**DoD:**
- [x] 1 dự án đi hết vòng đời, **toàn bộ dấu vết nằm trong file**
- [x] Agent đổi status và ghi Log đúng format ở ≥ 90% lần chạy
- [x] Biết số token trung bình 1 task (để đặt ngân sách)
- [x] Bạn hài lòng với quy trình. **Nếu chưa: sửa G1, chưa sang G2** (CEO cho tiếp tục, 03/12/2026)

**Kết quả chạy thật 03/12/2026** (P-001 "Trang giới thiệu công ty", chạy bằng `claude -p` qua `app/scripts/run-task.sh`, đúng cách Runner sẽ chạy):

| Lần chạy | Lệnh | Kết quả | Thời gian | Lượt | Token (không tính cache đọc) | Cache đọc | $ quy đổi |
|---|---|---|---|---|---|---|---|
| RUN-…141101 | `/plan REQ-0001` | REQ → `awaiting_approval`, P-001 `proposed`, 1 task | 38s | 20 | 23,5K | 113K | 0,26 |
| — | CEO duyệt | REQ `approved`, P-001 `active`, DEC-0017 | | | | | |
| RUN-…141310 | `/work T-0001` | `todo → doing → review` | 64s | 20 | 24,1K | 151K | 0,31 |
| RUN-…141455 | `/review T-0001` | Trả lại (CEO cố tình xoá 1 mục), `attempts: 1`, LES-0002 | 66s | 19 | 27,5K | 164K | 0,33 |
| RUN-…141613 | `/work T-0001` | Sửa đúng góp ý → `review` | 39s | 19 | 21,6K | 142K | 0,25 |
| RUN-…141656 | `/review T-0001` | `done`, tự đóng P-001 và REQ-0001 | 49s | 23 | 29,1K | 140K | 0,33 |
| RUN-…141750 | `/report` | `reports/daily/2026-12-03.md` | 45s | 17 | 123K | 655K | 1,17 |

- 6/6 lần chạy chuyển trạng thái đúng luật, Log đúng format, có mã lần chạy. 0 lần ghi ngoài phạm vi.
- 1 lỗi: lần `/work` đầu đánh `[x]` tiêu chí đếm từ dựa trên ước lượng (lệnh đếm bị chặn). Đã sửa: cho phép `wc`, `grep` + luật mới trong `CLAUDE.md` mục 7 (LES-0001). Lần sau agent tự kiểm bằng công cụ.
- **1 lần chạy agent ≈ 20–30K token mới + 110–165K token đọc từ cache, ≈ 40–65 giây, ≈ $0,25–0,33 quy đổi.** Mỗi lần gọi tốn cố định ~16K token cho system prompt của Claude Code.
- `/report` bằng AI tốn gấp 4 lần một task (phải đọc log JSON) → xác nhận D9: báo cáo do Rust tổng hợp.
- Dữ liệu thật đã chép vào `app/tests/fixtures/office-sample/` cho G2.

---

### G2 · Lõi Rust: đọc, kiểm tra, index (3–4 ngày)

**Mục tiêu:** Rust hiểu được công ty. Chưa có web.

| # | Việc | Chi tiết |
|---|---|---|
| 2.1 | Tạo `app/` | `cargo new`, thêm thư viện (mục 7) |
| 2.2 | `model.rs` + `frontmatter.rs` | Struct + enum cho Task/Project/Request/Run. Tách frontmatter, **chịu được CRLF của Windows, UTF-8 tiếng Việt, BOM** |
| 2.3 | `store.rs` | Quét `office/`, đọc mọi file. Ghi file **an toàn**: ghi ra file tạm rồi đổi tên (tránh file bị cắt nửa chừng) |
| 2.4 | `rules.rs` | Kiểm tra: trường bắt buộc, ID trùng, `depends_on` trỏ tới task không tồn tại, vòng phụ thuộc, `blocked` mà thiếu lý do |
| 2.5 | `index.rs` | SQLite theo schema PROPOSAL mục 8 + bảng `requests`. `reindex` = xoá sạch, dựng lại |
| 2.6 | CLI | `vo validate` (báo lỗi theo file:dòng), `vo reindex`, `vo list tasks --status todo` |
| 2.7 | Test | Unit test parser + rules với `tests/fixtures/office-sample/` (lấy từ dự án thật ở G1) |

**DoD:**
- [x] `vo validate` chạy trên `office/` thật: 0 lỗi, hoặc chỉ ra đúng lỗi
- [x] `vo reindex` < 1 giây với 500 file (đo: 239 ms cho đọc + kiểm tra + reindex 500 task, bản release)
- [x] Sửa tay 1 file sai format → `vo validate` chỉ đúng file và lý do
- [x] `cargo test` xanh
 (26 test, `cargo clippy` sạch)

**Kết quả 03/12/2026:**
- Code trong `app/src/`: `frontmatter.rs`, `model.rs`, `config.rs`, `store.rs`, `rules.rs`, `index.rs`, `main.rs` (CLI). Thêm `claude_output.rs`: đọc dòng `result` theo DEC-0016, test với các mẫu thật, dùng ở G5.
- Ví dụ lỗi: `projects/P-001-gioi-thieu-cong-ty/tasks/T-0001.md:7: lỗi: priority: gấp không hợp lệ. Chọn: urgent, high, medium, low`. Có lỗi thì mã thoát 1.
- Mức **lỗi**: thiếu/sai trường, sai ngày, ID trùng hoặc không khớp tên file, tham chiếu hỏng (REQ ↔ project ↔ task, `depends_on`, `owner`), vòng phụ thuộc, `blocked` thiếu lý do. Mức **cảnh báo**: trường lạ, dòng Log sai format, thiếu mục `##`, `done` mà chưa đạt hết tiêu chí, dự án `done` còn task mở.
- Index: `office/.vo/index.db`, bảng `requests, projects, tasks, runs, events, meta`. `events` lấy từ mọi dòng Log (dòng thời gian cho dashboard G3). Bảng `runs` đọc `RUN-*.json` (G5 mới sinh, file `.log` của G1 chưa vào index).
- Lệnh: `vo validate [-q]`, `vo reindex`, `vo list tasks|projects|requests [--status] [--owner] [--project]`. Tự tìm `office/` qua `--office`, biến `VO_OFFICE`, hoặc `./office`, `../office`.

---

### G3 · Web UI chỉ đọc (4–5 ngày)

**Mục tiêu:** mở `http://127.0.0.1:7878` thấy công ty, giống prototype.

| # | Việc | Màn hình prototype |
|---|---|---|
| 3.1 | Server axum + layout chung (sidebar) + CSS từ prototype | Sidebar |
| 3.2 | Tổng quan | 01 |
| 3.3 | Bảng công việc (lọc theo agent, dự án) | 04 |
| 3.4 | Chi tiết task: Tổng quan, Nhật ký, File gốc (chưa có Live run) | 05 |
| 3.5 | Dự án | 06 |
| 3.6 | Nhân viên AI (thống kê từ bảng runs, xem prompt) | 07 |
| 3.7 | Runs & Token (biểu đồ cột vẽ bằng CSS/SVG từ server) | 08 |
| 3.8 | `watch.rs`: sửa file bằng VS Code thì UI tự cập nhật (htmx poll 5s hoặc SSE) | — |

**DoD:**
- [x] Mọi màn hình chỉ đọc hiển thị đúng dữ liệu `office/` thật
- [x] Sửa tay 1 task trong VS Code → UI cập nhật trong ≤ 5 giây
- [x] Xoá `office.db` rồi khởi động lại → mọi thứ như cũ
- [x] Chạy bằng 1 file `vo.exe serve`

**Kết quả 03/12/2026:**
- `vo serve [--port 7878]`: 1 file `vo.exe` (6,7 MB, CSS/JS nhúng sẵn, không tải gì từ Internet), chỉ nghe `127.0.0.1`. Khởi động là đọc lại toàn bộ `office/` và dựng lại index.
- 8 màn hình chỉ đọc: Tổng quan, Cần duyệt (kèm kết quả `vo validate`), Yêu cầu, Bảng công việc (lọc theo dự án, nhân viên), Chi tiết task (Tổng quan, Nhật ký, File gốc), Dự án, Nhân viên AI (cấu hình, thống kê, prompt), Runs & Token (biểu đồ SVG dựng ở server). Thêm trang xem file `/file?path=` (chặn đường dẫn ra ngoài `office/`).
- Tự cập nhật: `watch.rs` (notify, gộp thay đổi 500 ms) dựng lại index; trình duyệt hỏi `/api/version` mỗi 2 giây rồi tải lại trang. Đo: sửa task → index mới sau ~1,5 giây.
- Xoá `.vo/` rồi khởi động lại: trang hiển thị giống hệt (đã so sánh HTML).
- Runs: đọc cả file `.log` của G1 (chưa có `.json`). Task và agent của mỗi run lấy từ dòng Log có mã `RUN-…`. Token chia 2 loại: **token mới** (vào + ghi cache + ra) và **đọc từ cache**.
- HTML trong file do agent viết bị hiện ra dạng chữ, không chạy được (chống chèn mã).
- Test: 35 test (thêm 6 test web), `cargo clippy` sạch.

---

### G4 · Web UI ghi: CEO điều hành (3–4 ngày)

**Mục tiêu:** bạn không cần mở VS Code để điều hành.

| # | Việc | Ghi vào file nào |
|---|---|---|
| 4.1 | Giao việc (form + xem trước file) | `inbox/REQ-xxxx.md` |
| 4.2 | Cần duyệt: duyệt kế hoạch PM | `REQ.status`, `project.status`, `memory/decisions.md` |
| 4.3 | Cần duyệt: gỡ task bị chặn (chọn phương án + ghi chú) | task: `status` → todo, thêm Log; `decisions.md` |
| 4.4 | Sửa nhanh task: ưu tiên, hạn, huỷ | frontmatter task + Log `[ceo]` |
| 4.5 | `git.rs`: mỗi thao tác CEO là 1 commit `ceo: ...` | git `office/` |
| 4.6 | Khoá chỉnh sửa | Task đang `doing` thì UI không cho sửa (tránh ghi đè agent) |

**DoD:**
- [x] Mọi nút trên UI chỉ **ghi file** rồi reindex, không ghi thẳng vào DB
- [x] Mỗi quyết định có mục DEC tương ứng trong `decisions.md`
- [x] `git log` trong `office/` đọc như nhật ký điều hành

**Kết quả 03/12/2026:**
- `ops.rs` là nơi duy nhất CEO ghi file. Mỗi thao tác kiểm tra đủ điều kiện trước, rồi mới ghi tất cả file (ghi an toàn qua file tạm). Lỗi thì không ghi gì. `edit.rs` chỉ đổi đúng trường frontmatter và thêm dòng Log, phần còn lại của file giữ nguyên.
- 4.1 Giao việc: form `/inbox/new` có nút **Xem trước file** (hiện đúng nội dung sẽ ghi) và **Giao việc** (tạo `inbox/REQ-xxxx.md`, số tiếp theo).
- 4.2 Duyệt kế hoạch (trang Cần duyệt): **Duyệt** (REQ `approved`, dự án `active`), **Yêu cầu PM sửa** (REQ về `planning`, bắt buộc ghi chú), **Từ chối** (REQ `rejected`, dự án và task chưa xong bị `cancelled`).
- 4.3 Gỡ chặn: *Cho làm tiếp* hoặc *Cho làm lại từ đầu* (đặt `attempts` về 0), kèm chỉ dẫn cho agent ghi vào Log.
- 4.4 Trang task có khối **Điều hành**: sửa ưu tiên và hạn, **Nghiệm thu** (review → done, nhắc khi còn tiêu chí chưa đạt), **Huỷ task** (bắt buộc ghi lý do).
- Quy ước: duyệt, sửa, từ chối kế hoạch, gỡ chặn, huỷ, nghiệm thu là **quyết định**, có mục `DEC-xxxx` (ghi nối) và dòng Log `[ceo] ... (DEC-xxxx)`. Giao việc và sửa ưu tiên/hạn chỉ ghi Log, vì file REQ/task đã là bản ghi.
- 4.5 `git.rs`: mỗi thao tác là 1 commit `ceo: ...` gồm đúng các file đã đổi. Repo chưa đặt tên người commit thì dùng `[git]` trong `vo.toml` (mặc định `CEO <ceo@virtual-office.local>`). `office/` chưa phải git repo thì bỏ qua bước này.
- 4.6 Task `doing` bị khoá: UI ẩn nút, server cũng từ chối (kiểm tra lại từ file lúc ghi). Bấm lần 2 trên tab cũ cũng bị từ chối, vì trạng thái đã đổi.
- An toàn: chỉ nhận form gửi từ chính trang (kiểm tra `Origin`, `Host`, `Sec-Fetch-Site`), chặn CSRF và DNS rebinding. Trang đang có form nhập dở thì không tự tải lại, chỉ hiện nút "Tải lại".
- Trang chỉ tự tải lại khi file thật sự đổi (so dấu vân tay file), nên 1 thao tác chỉ làm trang tải lại 1 lần.
- Test: 49 test (thêm 9 test G4 trong `tests/ceo.rs`, 5 test `edit.rs`), `cargo clippy` sạch. Chạy thử trên server thật: 5 commit `ceo: ...`, DEC-0018 đến DEC-0020, form gửi từ trang lạ bị trả 403.

---

### G5 · Runner: chạy 1 task từ UI (3–4 ngày)

**Mục tiêu:** nút "Chạy task này" hoạt động, có live log và nút dừng.

| # | Việc | Chi tiết |
|---|---|---|
| 5.1 | `runner.rs` gọi claude | `tokio::process::Command`, cwd = `office/`, truyền tham số dạng mảng (an toàn với dấu cách). Tham số theo DEC-0013 và DEC-0015: prompt lấy từ `.claude/commands/*.md`, `--tools`, `--allowedTools` theo agent, `--permission-mode dontAsk`, `--strict-mcp-config`, `--max-turns`, `--output-format stream-json --verbose` |
| 5.2 | Đọc stream | Mỗi dòng JSON: tool dùng, file đọc/ghi, tin nhắn → đẩy ra SSE cho màn Live run. Dòng cuối (`result`) lấy usage, thời gian, số lượt |
| 5.3 | Ghi RUN | `runs/YYYY-MM/RUN-*.json` + `.log` (toàn bộ stream) |
| 5.4 | Dừng / timeout | Nút Dừng và timeout (mặc định 20 phút): **kill cả cây tiến trình trên Windows** |
| 5.5 | Kiểm tra sau run | (a) frontmatter hợp lệ, (b) chuyển trạng thái đúng luật (mục 4.3), (c) `git status`: agent chỉ sửa file trong phạm vi được phép. Sai thì revert và đặt `blocked` |
| 5.6 | Auto commit | `RUN-20261203-0012 T-0004 engineering: <tóm tắt>` |
| 5.7 | `fake-claude` | Script giả in ra stream-json mẫu (lấy từ G0.3). Biến môi trường `VO_CLAUDE_BIN` trỏ tới script này khi test. **Test không tốn quota** |

**DoD:**
- [x] Chạy 1 task thật từ UI, thấy log realtime, task chuyển sang `review`
- [x] Bấm Dừng → tiến trình chết hẳn (kiểm tra Task Manager), RUN ghi `killed`
- [x] Cố tình cho agent ghi ra ngoài phạm vi → bị phát hiện, revert, `blocked`
- [x] Test runner chạy hoàn toàn bằng fake-claude

**Kết quả 03/12/2026:**
- **Nút chạy:** trang task có nút **▶ Giao <nhân viên> làm** (task `todo`), **▶ Giao Reviewer kiểm duyệt** (`review`) và **▶ Chạy lại** (task kẹt ở `doing`). Trang Yêu cầu có nút **▶ PM lập kế hoạch** (REQ `new`/`planning`). Mỗi lúc chỉ chạy 1 việc (`workers = 1`). Từ G8: tối đa `workers` việc có vùng ghi không trùng nhau.
- **Runner làm Dispatcher (`runner::prepare`):** trước khi gọi claude, kiểm tra phụ thuộc đã `done`, dự án `active`, chưa quá `max_attempts`, agent đang bật, còn ngân sách (task, ngày, tuần của agent). Đạt thì chuyển `todo → doing` và ghi Log `[dispatcher] Giao cho <owner> (RUN-…)`. Không đạt thì không ghi gì và báo lý do.
- **5.1 Gọi claude:** đúng bộ tham số DEC-0015. Prompt lấy từ `.claude/commands/*.md` (DEC-0013) và **truyền qua stdin**, nên không có vấn đề prompt nhiều dòng trên Windows. Tìm `claude.exe` trong PATH và `~/.local/bin`. `VO_CLAUDE_BIN` ghi đè đường dẫn.
- **5.2 Live:** trang `/runs/RUN-…` hiện từng bước (tool, file đọc/ghi, lệnh Bash, tin nhắn, kết quả), cập nhật mỗi giây. Dùng hỏi định kỳ thay cho SSE, cho gọn. Sidebar báo đang chạy.
- **5.3 Ghi RUN:** `RUN-*.log` (toàn bộ stream, ghi dần) + `RUN-*.json`. File json có 4 loại token, danh sách file agent đổi, vi phạm, tool bị từ chối.
- **5.4 Dừng / timeout:** `taskkill /F /T` kill cả cây tiến trình. Test bằng fake-claude có tiến trình con: cả hai chết. Thử với `claude.exe` thật: tiến trình chết hẳn, RUN ghi `killed`.
- **5.5 Kiểm tra sau run (`guard.rs`):** chụp nội dung mọi file trước khi chạy, so sánh sau khi chạy (không phụ thuộc git). Có 3 lỗi bị bắt:
  - ghi ngoài `write` của agent (`<task>` = đúng file task được giao);
  - chuyển trạng thái sai luật mục 4.3;
  - file agent sửa không hợp lệ (`vo validate`).

  Có lỗi thì hoàn tác **mọi** thay đổi của lần chạy, lưu bản của agent vào `RUN-….reverted/` để CEO xem, rồi đặt task `blocked` với lý do. File CEO sửa qua web trong lúc chạy không bị tính là của agent.
- **Kết thúc không trọn vẹn:** agent dừng mà task vẫn `doing` thì Runner đặt `blocked` kèm lý do (Dừng, quá giờ, hết lượt, lỗi, hoặc không chuyển sang review). Bị giới hạn gói (429) thì trả task về `todo`.
- **5.6 Auto commit:** `RUN-20261203-152754 T-0002 marketing: <tóm tắt>`. Commit gồm file của agent, file RUN và các dòng Log của Runner.
- **5.7 fake-claude:** `src/bin/fake-claude.rs`, có 7 kịch bản: ok, outside, badstatus, leave, hang, ratelimit, crash. Kịch bản chọn bằng dòng `fake: …` trong file task. 8 test Runner không tốn quota.
- **Ngân sách:** chỉ tính **token mới** (vào + ghi cache + ra), không tính token đọc từ cache. Đổi được bằng `[budget] count_cache_reads` trong `vo.toml`.
- **Chạy thật:** task "viết lời chào 3 dòng" tốn 41 giây, 23 lượt, **22K token mới** + 149K đọc từ cache (≈ $0,24 quy đổi). Agent chỉ thấy 6 tool, kết quả `review`, kiểm tra sau run đạt.
- **Test:** 61 test (thêm 8 test Runner, 2 test guard, 2 test live), `cargo clippy` sạch.

---

### G6 · Dispatcher tự động (4–5 ngày)

**Mục tiêu:** công ty tự vận hành. Bạn chỉ giao việc và duyệt.

| # | Việc | Chi tiết |
|---|---|---|
| 6.1 | Vòng lặp chọn việc | Mỗi 30 giây, nếu worker rảnh thì chọn theo thứ tự: **(1)** REQ `new` → PM lập kế hoạch, **(2)** task `review` → Reviewer, **(3)** task `todo` → agent phụ trách |
| 6.2 | Điều kiện chạy task `todo` | Mọi `depends_on` đã `done`, agent đang bật, agent còn ngân sách tuần, công ty còn ngân sách ngày |
| 6.3 | Thứ tự ưu tiên | `urgent > high > medium > low` → hạn gần hơn → tạo trước |
| 6.4 | Vòng Reviewer | Reviewer đọc task + output, chấm từng tiêu chí. Đạt thì `done`, không đạt thì `todo` + attempts+1. Attempts ≥ 2 thì `blocked` |
| 6.5 | Cổng CEO | REQ có `needs_plan_approval` → `awaiting_approval`, dừng chờ màn Cần duyệt |
| 6.6 | Ngân sách | Kiểm tra trước khi chạy. Trong lúc chạy, nếu token vượt `budget_tokens` thì kill → `blocked` ("hết ngân sách") |
| 6.7 | Giới hạn gói | Phát hiện lỗi rate limit trong output → RUN `rate_limited`, **tạm dừng Dispatcher** (mặc định 30 phút, tăng dần), hiện cảnh báo trên sidebar |
| 6.8 | Nút Tạm dừng / Tiếp tục | Trên sidebar, như prototype |
| 6.9 | Hàng đợi trên UI | Màn Tổng quan hiện đúng thứ tự Dispatcher sẽ chạy |

**DoD:**
- [x] Giao 1 REQ rồi không chạm vào gì: hệ thống tự chạy đến khi xong hoặc cần bạn duyệt
- [x] Không bao giờ có 2 task `doing` cùng lúc
- [x] Giả lập rate limit (fake-claude) → Dispatcher tự dừng rồi tự chạy lại
- [ ] Chạy liên tục 1 ngày không crash, không task nào "kẹt" ở `doing` (mới chạy thử 20 REQ / 60 lần chạy bằng fake-claude: đạt. Còn cần 1 ngày chạy thật)

**Kết quả 03/12/2026:**
- **`dispatcher.rs`:** dựng hàng đợi theo đúng thứ tự 6.1 và 6.3: REQ `new`/`planning` → task `review` → task `todo`. Trong mỗi nhóm xếp theo ưu tiên → hạn gần (không có hạn xếp sau) → ngày tạo → mã. Điều kiện chạy (6.2) dùng chung với nút ▶: `runner::check` kiểm tra phụ thuộc, dự án `active`, `max_attempts`, agent bật, ngân sách task/ngày/tuần. Việc chưa chạy được vẫn hiện trong hàng đợi kèm lý do.
- **Chống lặp đốt token:** nếu lần chạy trước trên cùng mã không có tiến triển (dòng Log cuối là của `[dispatcher]`, ví dụ Reviewer chạy xong mà không đổi gì, hoặc lần chạy bị dừng/lỗi), Dispatcher **không tự chạy lại**, chờ CEO xem. CEO vẫn bấm ▶ tay được. Riêng bị giới hạn gói thì chạy lại sau.
- **Vòng lặp (6.1):** chỉ chạy khi mở `vo serve`, mỗi `poll_seconds` (30 giây) và **ngay lập tức** khi 1 lần chạy xong, CEO thao tác, hoặc bấm Tiếp tục. Mỗi lúc chỉ 1 lần chạy, dùng chung khoá với nút ▶. Từ G8: mỗi vòng giao đủ số chỗ trống.
- **6.4–6.5:** Reviewer và cổng duyệt kế hoạch giữ như G1/G5. REQ có `needs_plan_approval` thì dừng ở Chờ duyệt.
- **6.6 Ngân sách trong lúc chạy:** Runner cộng token của từng tin nhắn trong stream (cùng cách tính với ngân sách). Vượt mức còn lại (nhỏ nhất của task, ngày, tuần agent) thì kill, RUN ghi `killed`, task `blocked` với lý do "Hết ngân sách: lần chạy dùng X token, chỉ còn Y".
- **6.7 Giới hạn gói:** RUN `rate_limited` thì Dispatcher tạm dừng 30 phút, các lần liên tiếp sau đó tăng lên 60, 120 rồi 240 phút (tối đa). Hết giờ thì tự chạy lại. Lần chạy ổn thì đặt lại bộ đếm. Sidebar báo vàng "Giới hạn gói" kèm giờ chạy lại.
- **6.8 Tạm dừng / Tiếp tục:** nút trên sidebar. Trạng thái tạm dừng lưu ở `office/.vo/dispatcher-paused`, nên khi mở lại server vẫn giữ. Bấm Tạm dừng không dừng lần chạy đang dở.
- **6.9 Hàng đợi:** Tổng quan có khung **Hàng đợi Dispatcher** đúng thứ tự sẽ chạy. Sidebar hiện việc **Tiếp theo**.
- **Thử thật (fake-claude, server thật):** tạo REQ không cần duyệt trên web, khoảng 2 giây sau đã đi hết `/plan → /work → /review → done`, mỗi bước 1 commit. Chạy 20 REQ liên tiếp: 60 lần chạy, không bao giờ có 2 task `doing`, `vo validate` 0 lỗi, git sạch.
- **Test:** 70 test (thêm 7 test Dispatcher trong `tests/dispatcher.rs`, 1 test `dispatcher.rs`, 1 test `live.rs`). `cargo clippy` sạch. fake-claude thêm: PM tự tạo dự án và task khi REQ không cần duyệt, kịch bản `budget` (tiêu nhiều token), tin nhắn có `usage` như claude thật.
- **Đã làm ở G7.4:** server tắt đột ngột giữa lần chạy thì lần mở sau tự đưa task về `todo`.

---

### G7 · Vận hành dài hạn (3–4 ngày)

| # | Việc | Chi tiết |
|---|---|---|
| 7.1 | Báo cáo ngày (18:00) | Rust tổng hợp số liệu → `reports/daily/<ngày>.md`. Tuỳ chọn: PM viết 3 dòng nhận xét |
| 7.2 | Báo cáo tuần (thứ Sáu) | Tương tự + so sánh tuần trước |
| 7.3 | Bộ nhớ công ty | Reviewer ghi `lessons.md`. CLAUDE.md nhắc agent đọc 10 bài học gần nhất của phòng mình |
| 7.4 | Khôi phục khi khởi động | App tắt đột ngột: task đang `doing` không có tiến trình → về `todo` + Log |
| 7.5 | Thêm Finance, Sales | Chỉ cần thêm file `agents/*.md` + cấu hình. Không sửa code |
| 7.6 | Sao lưu | `office/` là git repo: thêm remote riêng tư (tuỳ chọn) |
| 7.7 | Đóng gói | `cargo build --release` → `vo.exe`. Script `start.bat`. Tuỳ chọn: tự chạy khi mở máy |

**DoD:**
- [ ] 1 tuần vận hành thật với ≥ 2 dự án, có báo cáo ngày/tuần đầy đủ (cần chạy thật)
- [x] Rút điện giữa chừng → mở lại không mất dữ liệu, không task kẹt (giả lập: tắt cứng `vo.exe` rồi `claude` giả giữa lần chạy, trên server thật)

**Kết quả 03/12/2026:**
- **7.1, 7.2 Báo cáo (`report.rs`):** Rust tổng hợp từ file, **không dùng AI, không tốn token**.
  - Báo cáo ngày `reports/daily/<ngày>.md` có các mục: Cần CEO xử lý, Trong ngày (task xong, bị trả lại, task/REQ mới, lần chạy và lần không ổn), Dự án đang mở, Hàng đợi, Token theo vai trò so với ngân sách tuần, Bài học mới.
  - Báo cáo tuần `reports/weekly/<năm>-W<tuần>.md` thêm bảng so với tuần trước và token trung bình mỗi task xong.
  - Khi đang mở `vo serve`: tự viết sau `daily_at`, báo cáo tuần vào `weekly_on`. Máy tắt lúc 18:00 thì lần mở sau viết bù báo cáo hôm qua và tuần trước (nếu có hoạt động).
  - Đã có file (ví dụ CEO chạy `/report`) thì không ghi đè.
  - Cách viết tay: trang **Báo cáo** trên web, hoặc `vo report daily|weekly [--date]`.
  - `ai_comment` (PM viết nhận xét) chưa làm.
- **7.3 Bộ nhớ:** đã có từ G1: Reviewer ghi `memory/lessons.md`, prompt từng phòng đọc 10 bài học gần nhất. G7 thêm mục "Bài học mới" vào báo cáo.
- **7.4 Khôi phục khi khởi động:** chạy trước khi bật Dispatcher.
  - Task `doing` → `todo`, kèm Log `[dispatcher] Khôi phục: app tắt đột ngột…`.
  - Việc review/lập kế hoạch có lần chạy dở thì ghi Log để Dispatcher chạy lại. Dòng Log khôi phục không bị coi là "không tiến triển".
  - Lần chạy dở được ghi `RUN-*.json` (`exit: error`), token cộng từ stream nên ngân sách vẫn bị trừ.
  - Commit bị ngắt sau `git add` thì commit nốt.
  - Mọi thay đổi khôi phục là 1 commit `system: khôi phục…`.
- **Sửa lỗi G6:** lần chạy bị dừng giữa chừng (vượt ngân sách, Dừng, quá giờ) trước đây ghi 0 token vì không có dòng `result`. Giờ cộng token từ từng tin nhắn.
- **7.5 Finance, Sales:** thêm `agents/finance.md`, `agents/sales.md`, 2 mục `[agents.*]` trong `vo.toml`, ngân sách trong `company/budget.md`.
  - Code không còn danh sách phòng ban cố định: vai trò trong Log được kiểm tra theo các file trong `agents/`.
  - Có test chứng minh thêm 1 phòng chỉ cần thêm file.
- **7.6 Sao lưu (`backup.rs`):** `git bundle` toàn bộ lịch sử `office/` thành 1 file trong `[backup] dir` (mặc định `../backups`, ngoài `office/`).
  - Giữ 14 bản. Khôi phục bằng `git clone <file>`.
  - Tự sao lưu 1 lần/ngày sau báo cáo ngày. Cách làm tay: nút **Sao lưu ngay** hoặc `vo backup`.
  - Tuỳ chọn: `[backup] remote` để đẩy thêm lên remote riêng tư.
  - Chỉ sao lưu phần đã commit, và báo số file chưa commit. `office/` thật chưa có commit nào, nên phải tạo commit đầu tiên trước khi sao lưu được.
- **7.7 Đóng gói:**
  - `dong-goi.cmd`: build release rồi chép thành `bin/vo.exe`.
  - `start.bat`: mở với `office/` ở cổng 7878. Tham số `/an` thì không mở trình duyệt.
  - Tự chạy khi mở máy: `cai-tu-chay.cmd` thêm lối tắt vào Startup, `go-tu-chay.cmd` gỡ ra.
- **Thử thật (server thật, fake-claude):**
  - Dispatcher đang chạy 1 task treo thì tắt cứng `vo.exe`, rồi tắt `claude` giả. Mở lại: task tự về Cần làm, được giao lại và đi tới `done`. Git sạch, `vo validate` 0 lỗi.
  - Nút viết báo cáo tuần và Sao lưu ngay trên web chạy đúng.
- **Test:** 81 test (thêm 10 test trong `tests/operations.rs`, 1 test `report.rs`, 1 trang web). `cargo clippy` sạch.
- **Chưa làm:** chưa có khoá chống mở 2 `vo serve` trên cùng `office/`. Nếu mở 2 server ở 2 cổng khác nhau, server sau sẽ coi task đang chạy của server trước là bị kẹt. Hiện chỉ dặn: mỗi `office/` chỉ mở 1 server.

### G8 · Chạy nhiều việc cùng lúc

**Vì sao:** task không phụ thuộc nhau vẫn phải xếp hàng vì chỉ có 1 worker (D4). Không tăng số worker ngay được: Runner so ảnh chụp toàn bộ `office/` trước và sau khi chạy, nên 2 agent chạy cùng lúc sẽ bị tính file của nhau là "ghi ngoài phạm vi" và bị hoàn tác.

**Kết quả 21/12/2026:**
- **Mỗi task có thư mục kết quả riêng:** ký hiệu `<outputs>` trong `write` của `vo.toml` = `projects/<P>/outputs/<mã task>/**` + các file ghi trong mục `## Output` của task (task cũ khai báo `outputs/landing/index.html` vẫn chạy được). coder, writer, analyst dùng `["<outputs>", "<task>"]`. PM và Reviewer dùng `projects/*/...` thay cho `projects/**/...`. Hồ sơ vai trò, PM, mẫu task, `CLAUDE.md` theo quy ước mới. PM được dặn không nối `depends_on` cho task độc lập.
- **Khoá theo vùng ghi:** tối đa `workers` lần chạy. 2 việc chỉ chạy cùng lúc khi các glob của chúng không thể khớp cùng 1 file (`guard::globs_overlap`; không chắc thì coi là trùng). Kết quả: task khác nhau chạy song song; Reviewer chạy cạnh người làm task khác; PM chạy một mình; 2 Reviewer (cùng ghi `memory/lessons.md`) chạy lần lượt (bỏ sau, xem "Reviewer chỉ ghi file task"). Việc phải chờ hiện lý do trên hàng đợi và trang task.
- **Kiểm tra sau khi chạy (`runner::changes_of`):** bỏ qua file trong vùng của lần chạy diễn ra cùng lúc. File ngoài mọi vùng thì xem Write/Edit trong stream của từng lần chạy để chặn đúng lần đã ghi. Ghi lấn vào vùng của task khác là vi phạm, nhưng không hoàn tác file đó.
- **Giữ trước token:** trần token còn lại của các lần đang chạy được trừ vào ngân sách ngày và tuần (cùng vai trò, cùng phòng ban) khi xét việc mới, nên tổng không vượt giới hạn.
- **Giới hạn gói:** nhiều việc cùng bị giới hạn trong 1 đợt chỉ tính 1 lần; việc đang chạy được làm nốt.
- **Báo cáo:** đến hạn mà đang có việc chạy thì ngừng giao việc mới, chờ các việc xong, viết báo cáo rồi chạy tiếp.
- **Sửa lỗi:** 2 lần chạy bắt đầu cùng giây có thể trùng mã RUN.
- **Test:** 95 test (thêm 8 test chạy song song bằng fake-claude với kịch bản `slow`, `late`, `intrude`; 4 unit test cho guard).
- **Đổi D4:** `workers = 2` trong `office/vo.toml`.
- **`workers = "auto"` (thêm sau, cùng ngày):** số 2 chỉ là đoán, chưa có số liệu gói Claude chịu được bao nhiêu việc cùng lúc. Chế độ `auto` tự học:
  - CEO chỉ đặt trần `max_workers` (mặc định 4). Vẫn ghi được số cố định như cũ.
  - Bắt đầu từ 2. Sau 3 lần chạy ổn liên tiếp, nếu trong lúc đó có việc sẵn sàng phải chờ vì hết chỗ, thì tăng 1. Không có ai chờ thì không tăng.
  - Mỗi đợt bị giới hạn gói thì giảm một nửa (ít nhất 1). Nhiều việc cùng bị giới hạn trong 1 đợt chỉ tính 1 lần.
  - Mức đã học lưu ở `.vo/workers-auto`, mở lại vẫn giữ. Thanh bên hiện mức đang dùng và lần đổi gần nhất.
  - PM không quyết số chỗ: PM quyết task nào chạy song song được (qua `depends_on` và thư mục output); số chỗ liên quan tới quota và tiền nên do CEO đặt trần.
  - `office/vo.toml`: `workers = "auto"`, `max_workers = 4`. Test thêm: 1 unit test, 2 test tích hợp (tăng khi có việc chờ, giảm một nửa và nhớ sau khi mở lại).
- **Reviewer chỉ ghi file task (thêm sau, cùng ngày):** chạy thử REQ-0005 (4 bài độc lập) cho thấy duyệt là điểm nghẽn. Mọi Reviewer cùng ghi `memory/lessons.md` (và `project.md`, REQ), nên 2 lần duyệt bất kỳ phải chạy lần lượt, dù đã mở 4 chỗ.
  - Reviewer: `write = ["<task>"]`. Bài học viết vào mục `## Bài học` của file task (khối `### [vai trò] [phòng ban]`, không ghi số).
  - Hệ thống (`wrapup`, lúc kết thúc lần duyệt, đã giữ khoá ghi): đánh số LES tiếp theo, chép sang cuối `memory/lessons.md`, đổi tiêu đề khối thành `### LES-xxxx · …`. Hết lỗi trùng số LES.
  - Đóng theo đợt (G14, sửa khi merge 23/12/2026): mọi task cùng REQ đã `done`/`cancelled` thì hệ thống đổi REQ đó sang `done`; `project.md` chỉ sang `done` khi mọi task đã đóng, không còn REQ khác mở và dự án không thường trực (Log `[system]`). CEO nghiệm thu hoặc huỷ task cuối cũng đóng như vậy. Triển khai 23/12/2026.
  - File hệ thống ghi được báo cho các lần chạy khác đang diễn ra như thay đổi từ ngoài, để không bị tính cho chúng.
  - Test thêm: 3 unit test (`wrapup`), 3 test tích hợp (2 lần duyệt cùng dự án chạy cùng lúc rồi đóng dự án; vùng ghi Reviewer; CEO đóng task cuối).
- **Còn biết:** file sửa ngoài web (VS Code) trong lúc agent chạy vẫn bị tính cho agent, như trước G8. Test `web_run_button_live_page_and_stop` có thể lỗi khi máy rất bận: test đọc `/runs` trước khi index được dựng lại (có từ trước G8).

### G9 · Phòng dự án: nhân viên AI trao đổi như một team

**Vì sao:** mỗi nhân viên AI chỉ thấy file của task mình. Có câu hỏi thì chỉ có cách chuyển `blocked` chờ CEO, không hỏi được người làm task trước hay PM. Spec: [specs/G9-trao-doi-giua-nhan-vien.md](specs/G9-trao-doi-giua-nhan-vien.md).

**Kết quả 21–22/12/2026:**
- **Bàn giao (G9.1):** người làm viết mục `## Bàn giao` khi xong task. Hồ sơ của task phụ thuộc được nạp sẵn mục này.
- **Phòng dự án (G9.2):**
  - Tin nhắn lưu ở nhật ký ghi thêm `.jsonl` (gốc), gồm `runs/<tháng>/RUN-….room.jsonl` và `room/{ceo,system}-<tháng>.jsonl`. SQLite chỉ là index (bảng `messages`, `threads`).
  - Agent nhắn qua MCP server của `vo` (`vo mcp`, 2 công cụ `room_read`, `room_post`). Người gửi do Rust điền, có trần tin và trần chủ đề.
- **Trả lời theo lượt (G9.3):**
  - Hỏi xong mà không làm tiếp được thì task chuyển `waiting`.
  - Dispatcher xếp lượt `/reply` cho người được hỏi (PM, hoặc người làm `T-xxxx`). Có trả lời thì task tự về `todo`.
  - Token của lượt trả lời trừ vào task người hỏi.
- **Việc phát sinh (G9.4):**
  - Agent gửi `de_xuat_task`. PM tạo task mới trong lượt `/reply`, trong giới hạn số chỗ và ngân sách dự án; vượt giới hạn thì task `blocked` chờ CEO duyệt.
  - Rust nối task mới vào `depends_on` của task đề xuất.
- **Web + CEO (G9.5):**
  - Trang `/room` (danh sách chủ đề) và `/room/TH-…` (dòng tin, ô CEO nhắn).
  - Nút **Bỏ qua, làm theo phương án mặc định** cho task đang chờ.
  - Phần phòng ở trang task, lần chạy, tổng quan, dự án; huy hiệu "chờ CEO" trên thanh bên.
  - Báo cáo có dòng "Phòng: …".
- **Họp đứng (G9.6):**
  - Sau `standup_at` mỗi ngày, `vo serve` gửi 1 tin vào kênh `TH-hop-dung-<dự án>` của mỗi dự án đang chạy, 0 token. Nội dung: hôm qua mỗi vai trò làm gì, hôm nay việc gì, vướng gì, đang chờ ai, việc chờ CEO.
  - Mỗi ngày chỉ gửi 1 lần. `vo standup` xem trước, không ghi gì.
- **Test:** `tests/room.rs` 28 test (+2 test với claude thật, chạy tay). fake-claude gọi `vo mcp` bằng JSON-RPC thật.
- **Bật dùng:** đóng gói lại `bin/vo.exe` (`dong-goi.cmd`) rồi đặt `[room] enabled = true` trong `office/vo.toml`. Phòng tắt thì chạy y như trước G9.

### G10 · Văn phòng trực quan

**Vì sao:** thông tin "đang kẹt ở đâu" nằm rải ở 4–5 trang (hàng đợi, trang task, Cần duyệt, thanh bên). Spec: [specs/G10-van-phong-truc-quan.md](specs/G10-van-phong-truc-quan.md).

**Kết quả 21/12/2026:**
- Trang **Văn phòng** (`/office`): mỗi phòng ban trong `vo.toml` là 1 phòng (tự sinh), thêm Phòng Kế hoạch, Phòng Kiểm duyệt, Bàn CEO, Phòng máy. Mỗi việc là 1 bàn: ◉ đang chạy, ● chờ người, ◌ chờ hệ thống, ▲ tắc. Lý do chờ lấy nguyên văn từ Dispatcher.
- 10 luật chỗ tắc T1–T10 do Rust tính, 0 token. Dải "Chỗ tắc lớn nhất" trên cùng, huy hiệu đỏ trên thanh bên khi có tắc mức Cao.
- Chỉ 2D (HTML + CSS), không thêm crate hay thư viện JS. Tự cập nhật mỗi 2 giây mà không tải lại trang.
- `[office_view]` trong `vo.toml`: `enabled` và các ngưỡng. Thiếu mục = bật, ngưỡng mặc định.
- Test: 11 unit test (`office_view.rs`), 4 test tích hợp (`tests/office_view.rs`).

### G12 · Nhiều "bộ não": Claude, Codex, Antigravity

**Vì sao:** Runner chỉ gọi được `claude -p`. Khi hết lượt gói Claude thì cả công ty dừng. Mỗi model cũng có thế mạnh riêng (ví dụ Codex cho code, Gemini cho tài liệu dài). Mục tiêu: mỗi vai trò chọn 1 bộ não, đều chạy headless qua CLI, không gọi API trực tiếp.

**Hiện trạng (chỗ dính vào Claude):**
- Tham số: `-p --output-format stream-json --max-turns --tools --allowedTools --permission-mode dontAsk --strict-mcp-config --append-system-prompt-file --model` (`runner.rs`, `prepare`).
- Kết quả, token, lỗi 429: đọc dòng `"type":"result"` (`claude_output.rs`, DEC-0016).
- Màn Live và chặn vượt ngân sách giữa chừng: đọc từng dòng stream-json (`live.rs`).
- Phòng dự án: `--mcp-config` + tên công cụ `mcp__vo__room_*` trong `--allowedTools` (DEC-0033).

**CLI headless của 2 bộ não mới (tra 22/12/2026, cần kiểm lại bằng `--help` khi cài):**

| | Codex (`codex exec`) | Antigravity (`agy -p`) |
|---|---|---|
| Output | `--json`: stream sự kiện (tin nhắn, lệnh, sửa file, MCP) | `--output-format stream-json` |
| Prompt | stdin | stdin (bắt buộc khi dùng stream-json) |
| Quyền | chỉ mức sandbox: `read-only`, `workspace-write`, `danger-full-access`. Không lọc từng tool | theo policy. Hành động cần duyệt thì bị bỏ qua nhưng vẫn thoát mã 0 |
| System prompt | không có cờ append: ghép hồ sơ vào đầu prompt | chưa rõ |
| MCP | `-c mcp_servers.vo.command=…`. Có báo lỗi MCP bị huỷ trong `exec` khi stdin đóng | chưa rõ |
| Đăng nhập | `codex login` 1 lần | chạy `agy` tương tác 1 lần. Chưa đăng nhập thì lỗi ngay, không treo |

**Rủi ro:**
- **Quyền:** Codex và Antigravity không có `--allowedTools`. Phạm vi ghi của vai trò chỉ còn dựa vào `guard.rs` (kiểm và hoàn tác sau lần chạy). Cần DEC-0038 sửa DEC-0015 cho bộ não khác Claude.
- **Phòng dự án:** MCP của 2 CLI chưa chắc chạy được headless. Bước đầu, bộ não khác Claude chạy với phòng tắt.
- **Ngân sách và giới hạn gói:** mỗi bên báo token và lỗi hết lượt khác nhau. Câu "Hết lượt gói Claude" và việc tạm dừng sau giới hạn phải tính theo từng bộ não.

**Các bước:**

| Bước | Nội dung | Xong khi |
|---|---|---|
| 12.1 | Tách lớp `brain.rs`: mọi chỗ dựng tham số, đọc kết quả, đọc dòng Live, đếm token đi qua `Brain`. Chỉ có `Brain::Claude`. `[agents.<vai trò>] brain = "claude"` (mặc định). RUN json ghi thêm `brain` | Hành vi không đổi, toàn bộ test cũ qua |
| 12.2 | `Brain::Codex`: tham số, đọc `--json`, fake-codex cho test. DEC-0038 về quyền | Chạy 1 task `/work` bằng Codex thật, guard chặn được ghi ngoài phạm vi |
| 12.3 | `Brain::Antigravity`: như 12.2 | Như 12.2 với `agy` |
| 12.4 | Tạm dừng theo từng bộ não; tuỳ chọn `fallback` khi 1 bộ não hết lượt; trang Nhân viên hiện bộ não của từng vai trò | Hết lượt Claude mà việc vẫn chạy bằng bộ não dự phòng |
| 12.5 | Thử MCP (phòng dự án) với Codex và Antigravity | Bật được `[room]` cho vai trò dùng bộ não khác |

**Kết quả 12.1 (22/12/2026):**
- `app/src/brain.rs`: `enum Brain { Claude }` với `args`, `attach_mcp`, `has_result`, `parse_stream` (gồm cộng token khi không có dòng `result`), `describe`, `usage`, `bin`, `bin_env`, `timeout`.
- `runner.rs` (`prepare`, chạy, `finalize`, `recover`) và trang lần chạy chỉ gọi qua `Brain`. `with_partial_usage` chuyển vào `Brain::parse_stream`.
- `vo.toml`: `[agents.<vai trò>] brain = "claude"`, thiếu = claude, tên lạ thì `vo.toml` lỗi. RUN json ghi thêm `"brain"`, bản ghi cũ coi là claude.
- `store.rs` đọc log G1 (chỉ có Claude) giữ nguyên `claude_output`.
- Test: toàn bộ test cũ qua, thêm 4 unit test (`brain.rs`).

**Kết quả 12.2 (22/12/2026), DEC-0038:**
- `Brain::Codex` chạy `codex exec --json --sandbox workspace-write --skip-git-repo-check -c approval_policy="never" -`. Vai trò không có công cụ ghi thì `read-only`. `model` khác tên Claude thì thêm `-c model="…"`.
- Prompt = `CLAUDE.md` + hồ sơ nhân viên + lệnh (Codex không có cờ system prompt, chỉ tự đọc `AGENTS.md`). Hồ sơ vẫn ghi ra `RUN-….profile.md`.
- `codex_output.rs` đọc `--json`:
  - Kết quả lấy từ `turn.completed` / `turn.failed`, câu trả lời cuối từ `agent_message`.
  - Token: `input_tokens` trừ `cached_input_tokens` (Codex tính gộp) thành token vào + đọc cache như Claude.
  - Câu lỗi có "usage limit", "rate limit", "429"… thì coi là hết lượt.
  - Dòng Live: lệnh, sửa file, MCP, tin nhắn, lỗi.
- Codex chỉ báo token khi hết lượt, nên chặn vượt ngân sách giữa chừng chậm hơn Claude.
- `vo.toml`: mục `[codex]` tuỳ chọn (`bin`, `timeout_minutes`, `sandbox`). Biến `VO_CODEX_BIN` ghi đè `bin`.
- Câu báo hết lượt ghi đúng bộ não ("Hết lượt gói Codex …"). `RATE_LIMIT_LOG` đổi thành "Hết lượt gói", vẫn khớp dòng Log cũ.
- **Phòng dự án:** vai trò dùng Codex chạy như phòng tắt. Lượt `/reply` cho vai trò đó đứng chờ trong hàng đợi với lý do rõ ràng (CEO trả lời thay hoặc Bỏ qua).
- **Test:**
  - fake-claude có chế độ `exec` giả lập Codex, cùng kịch bản.
  - `tests/brains.rs`: 3 test (làm xong, ghi ngoài phạm vi bị hoàn tác, hết lượt / crash / vượt ngân sách).
  - `tests/room.rs`: thêm 1 test. `codex_output.rs`: 3 unit test, theo mẫu JSON trong tài liệu Codex.
- **Còn thiếu:** chạy 1 task `/work` bằng Codex thật (máy chưa cài `codex`). Lúc đó kiểm:
  - Trường của `file_change` và câu báo hết lượt.
  - Sandbox trên Windows.
  - `--skip-git-repo-check` có cần không.

**Kết quả 12.3 (22/12/2026), DEC-0042 (trước ghi trùng số DEC-0039):**
- `Brain::Antigravity` chạy `agy -p "(prompt qua stdin)" --input-format stream-json --output-format stream-json --mode accept-edits`, thêm `--model` nếu `model` không phải tên Claude.
- Prompt như Codex (`CLAUDE.md` + hồ sơ + lệnh), gửi qua stdin thành 1 dòng `{"event":"user","message":{"content":…}}`.
- `antigravity_output.rs` đọc stream-json (`init`, `step_update`, `result`):
  - Kết quả từ `result.status` (`SUCCESS` / khác). Lỗi có "quota", "RESOURCE_EXHAUSTED", "rate limit"… thì coi là hết lượt.
  - Token suy nghĩ tính vào token ra. Nếu `total_tokens` cho thấy `input_tokens` đã gồm phần đọc cache thì tách ra.
  - Dòng Live: chỉ hiện bước `DONE` (tool, câu trả lời, lỗi tool).
- Hành động bị bỏ qua (vẫn thoát mã 0) chỉ có ở stderr: ghi vào `denied_tools`.
- Antigravity chỉ báo token ở dòng `result` cuối: không dừng giữa chừng khi vượt ngân sách.
- `vo.toml`: mục `[antigravity]` tuỳ chọn (`bin`, `timeout_minutes`, `mode`). Biến `VO_AGY_BIN` ghi đè `bin`. Runner tìm thêm `agy` ở `%LOCALAPPDATA%\agy\bin` (chỗ trình cài đặt).
- Phòng dự án: như Codex (chạy như phòng tắt, lượt `/reply` chờ).
- **Test:** fake-claude có chế độ `agy` (nhận ra khi có `--input-format`). `tests/brains.rs` thêm 3 test (làm xong, ghi ngoài phạm vi, hết lượt / crash / vượt ngân sách). `antigravity_output.rs`: 4 unit test, theo mẫu trong tài liệu chính thức.
- **Còn thiếu:** chạy 1 task `/work` bằng `agy` thật (máy chưa cài). Lúc đó kiểm:
  - `-p` kèm `--input-format stream-json` có vào headless đúng không.
  - Bước `DONE` của `agent_response` có đủ văn bản không.
  - Nguyên văn dòng stderr khi bỏ qua hành động và câu báo hết lượt.
  - Repo office/ có cần "trust" khi chạy headless không.
  - Lệnh `date` mà agent hay dùng có bị bỏ qua không (nếu có thì thêm `command(date)` vào `permissions.allow` của agy).

**Kết quả 12.4 (22/12/2026), DEC-0040:**
- Giới hạn gói tính theo từng bộ não: `Auto.limits` (bộ nhớ, như đợt tạm dừng cũ), cùng thời gian chờ 30 → 60 → 120 → 240 phút. Nhiều việc cùng bị giới hạn trong 1 đợt chỉ tính 1 lần.
- `[agents.<vai trò>] fallback = "codex"` (hoặc `antigravity`, `claude`): bộ não chính bị giới hạn thì Dispatcher chạy bằng bộ não dự phòng (`runner::prepare_as`), không dùng `model` của vai trò.
- Vai trò không có bộ não dùng được thì việc chờ. Dòng trạng thái Dispatcher ghi lý do ("T-0002 (Claude hết lượt gói tới 14:30)").
- Chỉ khi không vai trò nào chạy được thì cả Dispatcher tạm dừng như trước (`until`). Công ty chỉ dùng Claude chạy y như cũ.
- Lượt `/reply` không chuyển sang bộ não chưa gắn được phòng dự án. CEO bấm Chạy tiếp thì bỏ mọi giới hạn. Chạy tay 1 việc thì vẫn dùng bộ não của vai trò.
- **Test:** `tests/brains.rs` thêm 4 test (chuyển sang dự phòng; vai trò khác vẫn chạy; chỉ Claude thì dừng cả; luật chọn bộ não). fake-claude thêm kịch bản `ratelimit-claude`. `tests/dispatcher.rs`: test cũ giả lập hết giờ chờ ở cả 2 nơi.
- **Phần web (làm sau, cùng ngày):**
  - Trang Nhân viên, mục Cấu hình chạy, có dòng "Bộ não" và "Bộ não dự phòng". Bộ não đang hết lượt thì ghi "· hết lượt gói tới 14:30". Vai trò dùng Codex/Antigravity có ghi chú: danh sách công cụ không được lọc, phạm vi ghi do guard kiểm.
  - Hàng đợi ở Tổng quan và màn Văn phòng: việc sẵn sàng mà bộ não hết lượt thì ghi "Chờ: Claude hết lượt gói tới …"; chạy bằng bộ não dự phòng thì ghi "chạy bằng Codex (dự phòng)". Cùng luật với Dispatcher (`AppState::brain_for` gọi `pick_brain`).
  - Test: `tests/brains.rs` kiểm 3 trang trong 2 test giới hạn gói.

**Kết quả 12.5 (22/12/2026), DEC-0041:**
- **Codex:** `[codex] room = true` (mặc định `false`) thì Runner gắn `vo mcp` bằng `-c mcp_servers.vo.command/args/required/enabled_tools` (`Brain::attach_mcp`), giá trị viết dạng TOML. Danh tính lần chạy nằm trong `args`, như Claude. `required=true`: server lỗi thì Codex dừng. Vai trò dùng Codex khi đó nhận lượt `/reply`; khi tắt thì hàng đợi chỉ cách bật.
- `mcp.rs`: `room_read` và `room_post` có annotation (`readOnlyHint`, `destructiveHint=false`, `openWorldHint=false`) để client tự duyệt dễ hơn.
- **Antigravity: chưa làm.** `agy` không có cờ MCP theo từng lần chạy, chỉ đọc file chung `office/.agents/mcp_config.json` hoặc `~/.gemini/config/mcp_config.json`, mà danh tính phải khác nhau mỗi lần chạy (chạy song song). Workspace chưa tin cậy thì MCP ở repo bị chặn, chưa rõ cách tin cậy khi headless. `mcp(*)` mặc định cần duyệt, nên bị bỏ qua khi headless. Làm lại khi agy có cờ cấu hình MCP theo lần chạy.
- **Test:** `tests/room.rs` thêm 3 test (Codex trả lời lượt `/reply`; Codex hỏi trong phòng thì task chờ; không bật thì không gắn MCP). fake-claude ở chế độ Codex đọc `-c mcp_servers.vo.*` bằng TOML, chạy `vo mcp` thật và in `mcp_tool_call`. Unit test kiểm các giá trị `-c` là TOML hợp lệ (đường dẫn Windows).
- **Cần thử với codex thật trước khi bật `room`:**
  - Cờ `-c mcp_servers.vo.*` có được nhận không (`codex mcp list` không thấy vì chỉ có trong lần chạy).
  - Lệnh MCP có bị tự huỷ trong `codex exec` không (báo lỗi đã biết), có cần `default_tools_approval_mode` không.
  - Tên sự kiện `mcp_tool_call` và trường `server`/`tool`.

### G13 · Đội ngũ theo chuỗi: CTO, Tester

**Vì sao:** khối Phần mềm không có ai quyết kỹ thuật (`product` không chọn giải pháp, `coder` tự quyết khi đang code), và Reviewer (Opus) làm cả soát code lẫn QA. Lấy ý từ mô hình ChatDev (thiết kế → code → kiểm thử → tài liệu, mỗi bước 1 cặp chỉ đạo ↔ làm). Spec: [specs/G13-doi-ngu-chat-chain.md](specs/G13-doi-ngu-chat-chain.md). DEC-0043, DEC-0044, DEC-0045.

**Kết quả A1–A2 (22/12/2026):**
- 2 vai trò mới `cto` (thiết kế kỹ thuật `thiet-ke.md`) và `tester` (ca kiểm thử `TC-xx` viết trước khi code), đều `sonnet`. File `office/agents/roles/cto.md`, `tester.md`, mục `[agents.cto]`, `[agents.tester]` trong `vo.toml`.
- Chuỗi Phần mềm mới trong `knowledge/playbooks.md`: `product → ⛳ → cto → (tester ∥ designer) → coder → reviewer → ⛳ → writer`. Chỉ cho tính năng ≥ 3 user story hoặc đổi cấu trúc dữ liệu.
- Sửa hồ sơ `pm` (owner hợp lệ, bảng chọn owner), `coder` (theo thiết kế, ghi kết quả từng TC), `reviewer` (chấm thêm theo TC và thiết kế), `designer` (mẫu giao diện cho phòng `software`), `office/CLAUDE.md` (danh sách vai trò).
- Rust: nhãn và màu cho `cto`, `tester` (`web/fmt.rs`). Gom 2 mảng thứ tự vai trò trùng nhau (`standup.rs`, `web/pages.rs`) thành `config::ROLE_ORDER`.

**Còn lại:**
- [x] A3 (22/12/2026): P-011, P-012 chạy hết chuỗi. Coder qua ngay lần đầu, `tests.html` đạt 17/17 khi chạy thật, cả tính năng $5,50, phần chuỗi thêm vào $1,75 (ước tính $1,0). Kết quả và 8 nhận xét: spec mục 10.2–10.3. Còn chờ CEO đánh giá thiết kế của `cto`
- [ ] B (sau B6): `tester` chạy test thật sau code
- [ ] C (tuỳ A3): cặp chỉ đạo ↔ làm nhiều lượt (`pair`, `pair_rounds`)

### B6 · Không gian repo thật cho `coder` (G11 mục 3.5)

**Vì sao:** `coder` chỉ ghi được `office/projects/*/outputs/` và không chạy được lệnh build/test, nên không sửa được code thật. Spec: G11 mục 3.5, `doi-nhan-su-ai-3-mang.md` 5.4. DEC-0049 (office 1243d9f).

**Đã làm (22/12/2026, nhánh `b6-repo`):**
- `[repos.<tên>]` trong `vo.toml`: `path`, `base`, `test`, `test_timeout_minutes`, `allowed_tools`, `remote`. Task thêm trường `repo` (agent ghi) và `pr` (Rust ghi). `rules.rs` báo lỗi khi `repo` không có trong vo.toml.
- `repo.rs`: lần `/work` đầu tạo `git worktree` ở `office/.vo/worktrees/<mã task>`, nhánh `vo/<mã task>` tách từ `base` (nhánh đã có thì gắn lại). Claude chạy với cwd = worktree, `--add-dir <office>`, thêm `allowed_tools` của repo. Hồ sơ có mục "Repo code thật": đường dẫn, lệnh được phép, commit đã có, kết quả test đỏ lần trước.
  - Thử thật (Claude Code 2.1.353, `-p`, `dontAsk`): `cd sub && git status` bị chặn kể cả khi cho phép `Bash(cd:*)`. cwd = thư mục con + `--add-dir` thư mục cha: chạy lệnh và ghi file ở thư mục cha đều được.
- Sau mỗi `/work`, Rust commit mọi thay đổi trong worktree. Task sang `review` thì Rust chạy `test` (`cmd /D /S /C`, quá giờ thì kill cả cây). Xanh: Log "Test xanh", chờ Reviewer. Đỏ: `todo`, `attempts` + 1 (tới `max_attempts` thì `blocked`), Log "Test đỏ". Dispatcher tự giao lại (không coi là kẹt). Kết quả đầy đủ ở `runs/…/RUN-*.test.log` (log thô). RUN json có `repo` và `test`. Commit và test chạy ở cuối `execute` (chưa giữ khoá ghi của office/, thao tác CEO không bị chờ), màn Live hiện "Chạy test", `finalize` chỉ áp kết quả.
- `/review`: chạy trong office/, `--add-dir <worktree>`, hồ sơ có `diff --stat`, diff (cắt 15000 ký tự) và kết quả test. Lần chạy nào ghi vào worktree không phải của mình (đọc từ stream) thì vi phạm, task bị chặn.
- Trang task: khung "Repo code thật" (repo, nhánh, worktree, lệnh test, test gần nhất, link PR). Task `done` có nút "Duyệt code: đẩy nhánh, tạo PR draft": commit nốt, `git push -u <remote> vo/T-…`, `gh pr create --draft --base <base>`, ghi `pr` + DEC, gỡ worktree (giữ nhánh). Không merge. Đã có PR thì `gh` báo lỗi kèm link, dùng link đó.
- `vo doctor`: mỗi repo (git repo, có nhánh `base`, có lệnh test) và `gh`.
- Chỉ chạy với bộ não Claude (Codex, Antigravity: báo lỗi rõ).
- Hồ sơ `coder`, `reviewer`, `pm`, `office/CLAUDE.md`: luật cho task có `repo`.
- **Test:** `tests/repo.rs` (4 test, repo git tạm + remote trần, `gh` giả = fake-claude): worktree, tham số, commit, test xanh → Reviewer đọc diff → PR draft; test đỏ 2 lần → `todo` rồi `blocked`; ghi lấn worktree; repo không khai báo / không phải git repo. 2 unit test trong `repo.rs`.

**Giới hạn đã biết:**
- `office/.claude/settings.json` (danh sách `deny`) không có hiệu lực khi cwd = worktree. Guard vẫn hoàn tác mọi file ghi ngoài phạm vi trong office/.
- Ghi vào worktree bằng lệnh Bash (không qua Write/Edit) thì không phát hiện được. Lệnh Bash chỉ có những lệnh khai báo trong `allowed_tools`.
- Huỷ task không tự gỡ worktree: chạy `git worktree remove` trong repo.

**Còn lại:**
- [x] Merge `b6-repo` vào main (a828f79), build lại `bin/vo.exe`, khởi động lại server (22/12/2026 14:50)
- [x] Chạy thật lần đầu (22/12/2026): repo thử `D:/Projects/AI Project/vo-sandbox` (`[repos.sandbox]`, test `node --test`). REQ-0012 → PM tạo T-0030 có `repo: sandbox` → coder (sonnet) sửa `lib/text.js`, `test/text.test.js` trong worktree, tự chạy `node --test` được, không công cụ nào bị từ chối → Rust commit 35f047c trên `vo/T-0030`, test xanh 1 giây → Reviewer (opus) đọc diff, đạt 5/5 → done. Token mới: PM 56K, coder 33K, Reviewer 41K. `main` của repo không đổi
- [x] Duyệt code khi repo không có GitHub (22/12/2026, DEC-0050): `[repos] approve = "merge" | "pr" | "branch"`, bỏ trống = có `remote` + `gh` thì PR, không thì **merge trên máy** (`git merge --no-ff`, chỉ khi repo đang ở `base` và không có file sửa dở; xung đột thì `merge --abort`; `base` đã đi tiếp thì chạy lại test trên kết quả merge, đỏ thì `reset --keep`). Ghi `merged: <commit>`, xoá nhánh, gỡ worktree. Luôn có nút "Giữ nhánh, tôi tự merge" (`merged: branch`). 4 test mới trong `tests/repo.rs`
- [ ] Cài `gh` + `gh auth login`, thêm remote cho 1 repo thật, thử nút tạo PR draft
- [ ] G13 bước B: `tester` chạy test thật sau code

### G15 · Tự cải thiện: công ty học từ chính lỗi của mình

**Vì sao:** bài học (`memory/lessons.md`) chỉ nằm trong file, chưa bao giờ tự vào prompt hay thành kiểm tra, và chưa có số đo nào cho biết một thay đổi làm công ty tốt lên hay tệ đi. Ít nhất 4/7 bài học là kiểm tra máy móc, làm được bằng Rust 0 token. Spec: [specs/G15-tu-cai-thien.md](specs/G15-tu-cai-thien.md). CEO duyệt theo đề xuất Q1–Q7 (22/12/2026): DEC-0052, DEC-0053, DEC-0054 (office 4eafe96).

**Nguyên tắc:** người chấm (`reviewer.md`), luật chơi (`de-xuat.md`, `kiem-tra.toml`, `CLAUDE.md`, `AGENTS.md`, `vo.toml`) và số đo (`metrics.rs`) không bao giờ do agent sửa. Mọi thay đổi đi qua hộp Đề xuất, CEO duyệt, là 1 commit hoàn tác được.

**Còn lại:**
- [x] A · Số đo (22/12/2026, nhánh `g15-a-so-do`): `metrics.rs` (`role_quality`), bảng "Chất lượng theo vai trò (28 ngày)" trong báo cáo tuần, ô "Đạt ngay lần đầu" trên trang Nhân viên. Khớp đếm tay trên bản sao `office/` thật (31 task, 4 lần trả lại). Kết quả: spec mục 10.3
- [x] B · Luật máy (22/12/2026, chạy từ 16:13: main 4820926, office 1d82e9a): `checks.rs`, chạy `agents/kiem-tra.toml` (K-001 → K-003) khi task sang `review`, trượt thì `[system] Kiểm tra máy: trả lại` như test đỏ B6. Đề xuất có phòng ban không có file trong `agents/depts/` bị bỏ. `vo validate` kiểm file luật. Kết quả: spec mục 10.4
- [x] C · Sửa prompt (22/12/2026, chạy từ 16:56: main 866597a, office 3b255c0): đề xuất `sua_prompt`, `luat_may` từ giao ban (không tự duyệt), Duyệt = Rust áp đúng 1 chỗ + DEC, đo 5 việc sau, `kem_hon` vào hộp Cần quyết định, nút Hoàn tác, dọn bài học (`Đã chuyển`), mục "Bài học còn hiệu lực" trong hồ sơ `/work`, gợi ý đổi model rẻ hơn (`doi_model`, tối đa 1/tuần). Kết quả: spec mục 10.5. Office đã sửa theo [specs/G15-tu-cai-thien/office-buoc-c.md](specs/G15-tu-cai-thien/office-buoc-c.md). Đề xuất thật đầu tiên: DX-0004 (`doi_model`, writer sonnet → haiku, CEO duyệt 17:02, DEC-0058, office ac48f64), đang đo 5 việc writer so với 11/12. Còn theo dõi: 1 đề xuất `sua_prompt` thật từ giao ban được duyệt và có số đo sau 5 việc
- [ ] D · Code app (khi B6 có ≥ 5 task repo xong và đã thử PR thật): `[repos.vo]` chỉ `approve = "branch"`, vùng cấm `protected`

### G16 · Cấu hình trên giao diện

**Vì sao:** mọi thiết lập phải sửa tay trong `vo.toml`; sửa tay lúc agent đang chạy thì guard đổ lỗi cho agent và hoàn tác cả lần chạy (22/12/2026). Một phần thiết lập (tên, màu vai trò, giới hạn) còn nằm cứng trong code. Spec: [specs/G16-cau-hinh-tren-giao-dien.md](specs/G16-cau-hinh-tren-giao-dien.md).

**Nguyên tắc:** `vo.toml` vẫn là nơi lưu duy nhất; trang Cài đặt ghi qua `AppState::apply` (khoá ghi, guard biết file do CEO sửa, commit git), giữ ghi chú bằng `toml_edit`, kiểm tra trước khi ghi.

**Còn lại:**
- [x] Đợt 1 · Trang `/settings`: tab Chung, Mô-đun, Lịch sử (khôi phục). main aba6546, vo.exe đóng gói 22/12/2026 16:29
- [x] Đợt 2 · Vai trò, phòng ban: form, sửa prompt, tên/màu/thứ tự thay `fmt.rs` và `ROLE_ORDER`. (CEO đồng ý 22/12/2026, đã bỏ dòng "Sửa prompt trực tiếp trên UI" ở mục 9). main ac560c7, đóng gói và chạy 22/12/2026
- [x] Đợt 3 · Repo (nút Kiểm tra), `agents/kiem-tra.toml`, `company/*.md`, `knowledge/*.md`. main aefa40c, đóng gói và chạy 23/12/2026 10:04
- [ ] Đợt 4 · Hằng số ra `[limits]`, `[workflow] planner`/`reviewer`

### G17 · Giao việc bằng trò chuyện

**Vì sao:** form Giao việc bắt CEO tự tách yêu cầu thành các ô; yêu cầu mơ hồ thì PM đoán, hoặc hỏi lại sau khi đã lập kế hoạch. Spec: [specs/G17-giao-viec-bang-tro-chuyen.md](specs/G17-giao-viec-bang-tro-chuyen.md). CEO chốt 22/12/2026: mỗi lượt gửi lại cả lịch sử (không `--resume`), commit mỗi tin, model của PM, token tính vào ngân sách PM.

**Nguyên tắc:** hội thoại là file JSONL `chat/CHAT-xxxx.jsonl` chỉ ghi thêm; lượt PM (`/intake`) chỉ đọc, tin PM do Runner ghi sau guard; chỉ CEO bấm Giao việc mới tạo REQ (`create_request` như form).

**Còn lại:**
- [ ] Đợt 1 · `/chat`, lệnh `/intake`, thẻ bản nháp, `[intake]` trên trang Cài đặt. Triển khai 23/12/2026 09:38 (main 73068c3, office 9da91c3, bản cũ `bin/vo.exe.truoc-G17`). Xong hẳn khi CEO giao 1 việc thật qua chat (cần thêm `office/.claude/commands/intake.md`)
- [ ] Đợt 2 · Dòng mốc + thẻ tiến độ, thẻ duyệt kế hoạch trong chat, chữ hiện dần (spec mục 5, CEO duyệt 23/12/2026, code xong trên `g17-dot2`, chưa merge). Hỏi tiến độ PM (C) để sau
- [ ] Đợt 3 · Đính kèm file, gợi ý từ REQ cũ, chọn dự án trên thẻ

---

## 6. Thư viện Rust dự kiến

| Việc | Crate | Ghi chú |
|---|---|---|
| Web | `axum`, `tokio`, `tower-http` (static files) | |
| Template | `askama` | HTML kiểm tra lúc biên dịch |
| SQLite | `rusqlite` (feature `bundled`) | Không cần cài SQLite |
| YAML | **Kiểm tra ở G0**: `serde_yaml` gốc đã ngừng bảo trì, chọn bản fork còn bảo trì | Chỉ dùng cho frontmatter |
| JSON | `serde`, `serde_json` | Đọc stream-json, ghi RUN |
| TOML | `toml` | `vo.toml` |
| Theo dõi file | `notify` + `notify-debouncer-mini` | Gộp nhiều thay đổi liên tiếp |
| CLI | `clap` | |
| Thời gian | `chrono` | |
| Lỗi, log | `anyhow`, `tracing`, `tracing-subscriber` | |
| Quét thư mục | `walkdir` | |
| Frontend | `htmx.min.js` (copy vào `static/`) | Không dùng CDN, chạy offline |

Không cần: ORM, framework frontend, Docker, message queue, Redis.

---

## 7. Chiến lược kiểm thử

| Tầng | Cách test | Tốn quota? |
|---|---|---|
| Parser, rules, ID | Unit test + fixtures | Không |
| Index, reindex | Test với `office-sample/` | Không |
| Runner, Dispatcher | **fake-claude**: script in ra stream-json mẫu, có các kịch bản: thành công, ghi sai phạm vi, rate limit, treo (timeout), lỗi | Không |
| Web | Test route trả 200 + vài kiểm tra nội dung HTML | Không |
| End-to-end thật | 1 dự án nhỏ cố định ("hello company"), chạy tay trước mỗi bản phát hành | Có, ít |

---

## 8. Rủi ro chính

| Rủi ro | Xác suất | Ảnh hưởng | Cách giảm |
|---|---|---|---|
| Format output của `claude -p` khác dự đoán, hoặc đổi theo phiên bản | Trung bình | Cao | G0.3 ghi mẫu thật. Parser bỏ qua trường lạ. Ghi lại phiên bản `claude` trong mỗi RUN |
| Hết quota gói giữa ngày | Cao | Trung bình | 1 worker, ngân sách, tự dừng khi rate limit, báo cáo token để chỉnh |
| Agent làm sai quy trình (sai status, ghi ngoài phạm vi) | Cao (giai đoạn đầu) | Trung bình | Kiểm tra sau run + revert bằng git + bài học. G1 sửa prompt trước |
| Agent vòng vòng không xong | Trung bình | Trung bình | `--max-turns`, timeout, attempts ≤ 2 |
| Điều khoản sử dụng gói Claude cho tự động hoá | Thấp | Cao | Chỉ dùng cho công việc của bạn, 1 tài khoản, không bán lại. Đọc lại điều khoản hiện hành trước G6 |
| Windows: path có dấu cách, CRLF, kill process | Trung bình | Thấp | Test riêng ở G2 và G5 |
| Làm quá nhiều tính năng, không xong | Trung bình | Cao | Bám DoD. Ý tưởng mới ghi vào `office/inbox/` để làm sau |

---

## 9. Việc ngoài phạm vi (KHÔNG làm ở phiên bản đầu)

- Nhiều người dùng, đăng nhập, phân quyền
- Kéo thả thẻ trên Kanban (dùng nút đổi trạng thái là đủ)
- Gọi API trả phí, MCP server riêng, tích hợp Slack/Email
- App mobile (UI web vẫn xem được trên điện thoại)

---

## 10. Thứ tự bắt đầu ngay

1. **Bạn duyệt** mục 2 (D1–D11) và mục 4 (data contract). Sửa chỗ nào thì ghi chú.
2. Tôi làm **G0**: tạo `office/`, chuyển `docs/` sang, `git init`, viết DEC-0001…0011. **Bạn** cài Rust và Claude Code CLI (cần bạn đăng nhập tài khoản).
3. Tôi làm **G1**: viết `CLAUDE.md`, 4 prompt, 4 slash command. Sau đó **cùng chạy thử** 1 dự án nhỏ.
4. Chỉ khi G1 ổn mới bắt đầu G2 (Rust).

> **Mẹo:** từ G4 trở đi, có thể đưa chính kế hoạch này vào `office/` thành dự án **P-001 · Virtual Office OS**, mỗi việc ở mục 5 là một task. Công ty dùng chính hệ thống của mình để theo dõi việc xây hệ thống đó.
