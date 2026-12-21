# Virtual Office OS: Đề xuất giải pháp

> Một công ty AI vận hành bằng Claude Code, cho doanh nghiệp 1 người.
> Không dùng API trả phí. Chỉ dùng **Claude Code (gói Pro/Max)** + **Rust** + **SQLite** + **file Markdown**.
> Viết theo KISS: làm cái đơn giản nhất chạy được trước, rồi mới mở rộng.

---

## 0. Tóm tắt 30 giây

```
BẠN (CEO)  ──giao việc / duyệt──►  Web UI (Rust)
                                     │
                                     ▼
                              File Markdown  ◄── nguồn sự thật duy nhất
                                     │
                     Rust Dispatcher gọi:  claude -p "..."   (CLI, dùng gói Pro/Max)
                                     │
                     PM agent chia việc → Department agents làm → Reviewer duyệt
                                     │
                              Kết quả + log + token ghi ra file
                                     │
                              SQLite = chỉ để index, tìm kiếm, vẽ biểu đồ
```

**3 ý chính:**

1. **Không cần API**: Rust gọi lệnh `claude -p` (chế độ headless của Claude Code). Lệnh này chạy bằng tài khoản Claude Code bạn đã đăng nhập, không tính tiền theo API.
2. **File là nguồn sự thật**: mỗi task, project, lần chạy là **1 file**. SQLite chỉ là bản sao để UI chạy nhanh, xoá đi là dựng lại được từ file.
3. **Orchestrator là code, không phải AI**: việc điều phối (chọn task nào chạy tiếp, ai làm) do Rust làm. Như vậy không tốn token cho việc điều phối.

---

## 1. Đánh giá workspace hiện tại

### 1.1 Đã có gì

| Thư mục | Nội dung | Đánh giá |
|---|---|---|
| `docs/readme.md`, `SYSTEM.md`, `COMPANY.md` | Vision, nguyên tắc, chu trình | ✅ Ý tưởng tốt, rõ ràng |
| `docs/office/*.md` | CEO, PM, 5 phòng ban | ✅ Vai trò rõ |
| `docs/agents/*/identity.md` | Orchestrator, Planner, Executor, Reviewer, Memory Manager, Archivist | ⚠️ Trùng chức năng với `office/` |
| `docs/prompts/*.md` | 12 prompt | ⚠️ Quá ngắn, chưa nói agent **đọc file nào, ghi file nào** |
| `docs/tasks/*.md` | backlog / active / review / completed / task-board | ⚠️ 1 task nằm ở 5 nơi, dễ lệch nhau |
| `docs/memory`, `reports`, `knowledge`, `bus`... | Template trống | ⚠️ Chưa có dữ liệu thật |

**Kết luận:** mới có **khung ý tưởng (skeleton)**: toàn template trống, chưa có code, chưa có git.

### 1.2 Vấn đề cần sửa trước khi code

| # | Vấn đề | Vì sao là vấn đề | Đề xuất |
|---|---|---|---|
| 1 | **2 hệ thống vai trò chồng nhau**: `agents/` (Orchestrator → Planner → Executor...) và `office/` (CEO → PM → Departments) | Không biết ai thật sự làm việc. Mỗi bước thêm = tốn thêm 1 lần gọi Claude | Giữ **CEO → PM → Departments → Reviewer**. Orchestrator = code Rust. Planner gộp vào PM. Memory/Archivist = 1 bước cuối task + script |
| 2 | **File trùng**: `decisions.md` ↔ `decision-log.md`, `lessons.md` ↔ `lessons-learned.md`, `daily.md` ↔ `daily-report.md`, `company-brain.md` ↔ `company-memory.md` | Agent không biết ghi vào đâu, thông tin bị chia đôi | Mỗi loại giữ 1 file |
| 3 | **Task bị chia theo trạng thái ra nhiều file** (backlog/active/review/completed) | Chuyển trạng thái = cắt dán giữa các file, dễ mất hoặc lệch. Rust khó parse | **1 task = 1 file**, trạng thái nằm trong header (`status: doing`) |
| 4 | `CLAUDE.md` nằm trong `docs/` | Claude Code chỉ tự đọc `CLAUDE.md` ở thư mục gốc nơi nó chạy | Đưa `CLAUDE.md` ra **thư mục gốc** |
| 5 | `CLAUDE.md` bảo đọc `priorities.md`, `dashboard.md` nhưng không ghi đường dẫn | Agent phải đi tìm, tốn token | Ghi đường dẫn đầy đủ |
| 6 | `bus/event-bus.md`: các agent nhắn nhau qua 1 file | Nhiều agent cùng ghi 1 file thì ghi đè nhau | Bỏ. Agent "nói chuyện" qua **file task** (comment, output) + bảng `events` trong SQLite do Rust ghi |
| 7 | Chưa có git | Agent lỡ tay sửa sai thì không quay lại được | `git init` ngay. Mỗi lần agent chạy xong thì auto commit |

---

## 2. Kiến trúc tổng thể (KISS)

```
┌──────────────────────────── Web UI (trình duyệt) ────────────────────────────┐
│ Dashboard │ Inbox (giao việc) │ Board │ Projects │ Agents │ Runs & Token │ Review │
└──────────────────────────────────┬───────────────────────────────────────────┘
                                   │ HTTP + SSE (log realtime)
┌──────────────────────────────────▼───────────────────────────────────────────┐
│                         Rust server (1 file .exe duy nhất)                       │
│  ┌────────────┐  ┌───────────────┐  ┌──────────────┐  ┌────────────────────┐ │
│  │ Web (axum) │  │ File Indexer  │  │  Dispatcher  │  │ Scheduler (cron)   │ │
│  │ đọc/ghi    │  │ theo dõi file │  │ hàng đợi task│  │ daily report,      │ │
│  │ file .md   │  │ → SQLite      │  │ gọi claude -p│  │ weekly review      │ │
│  └────────────┘  └───────────────┘  └──────┬───────┘  └────────────────────┘ │
└──────────────────────────────────────────────┼─────────────────────────────────┘
                                             │ spawn process
                                ┌────────────▼────────────┐
                                │  claude -p (Claude Code) │  ← gói Pro/Max của bạn
                                │  + prompt của agent      │
                                │  đọc/ghi file trong repo │
                                └─────────────────────────┘
```

### Ai làm gì

| Thành phần | Là gì | Tốn token? |
|---|---|---|
| **CEO** | **Bạn**. Chỉ giao mục tiêu, duyệt, quyết định trên UI | Không |
| **Dispatcher** | Code Rust: chọn task, gọi agent, ghi log, đổi trạng thái | Không |
| **PM agent** | Claude: nhận yêu cầu, chia thành task nhỏ, gán phòng ban | Có (ít) |
| **Department agents** | Claude: Engineering, Marketing, Sales, Finance... làm task | Có (nhiều nhất) |
| **Reviewer agent** | Claude: kiểm tra output theo Acceptance Criteria | Có (ít) |
| **SQLite** | Bản index để UI lọc, đếm, vẽ biểu đồ | Không |

> **Nguyên tắc "CEO không làm việc"** được thực hiện bằng cách: CEO là người thật, chỉ có 3 nút trên UI: **Giao việc**, **Duyệt / Từ chối**, **Quyết định**.
> Có thể thêm "CEO agent" ở giai đoạn sau để *đề xuất* chiến lược, nhưng quyết định cuối vẫn là bạn.

---

## 3. Cách chạy Claude Code mà không cần API

Claude Code có chế độ **headless**: chạy 1 lệnh, làm xong thì thoát, trả kết quả ra JSON.

```bash
claude -p "Thực hiện task projects/P-001/tasks/T-0003.md" \
  --append-system-prompt "<nội dung file agents/engineering.md>" \
  --output-format json \
  --max-turns 30 \
  --allowedTools "Read,Write,Edit,Glob,Grep,Bash(cargo:*)"
```

Kết quả JSON trả về có sẵn: `result` (câu trả lời), `session_id`, `num_turns`, `duration_ms`, `usage` (input/output tokens) và `total_cost_usd`.

→ Rust chỉ cần `tokio::process::Command` để chạy lệnh rồi đọc JSON. **Không cần API key.**

> ⚠️ **Lưu ý quan trọng:**
> - Với gói Pro/Max, `total_cost_usd` là **chi phí quy đổi** (nếu bạn dùng API thì sẽ tốn chừng đó), **không phải tiền bị trừ**. Vẫn nên lưu lại để biết task nào "đắt".
> - Gói Pro/Max có **giới hạn sử dụng** (theo cửa sổ vài giờ và theo tuần). Dispatcher phải: chạy **1 task một lúc**, có **ngân sách token/ngày**, và khi gặp lỗi rate limit thì **tạm dừng rồi thử lại sau**.
> - Dùng cho công ty của chính bạn thì OK. Đừng biến nó thành dịch vụ bán cho người khác dùng chung tài khoản.
> - Tên các flag có thể thay đổi theo phiên bản. Kiểm tra bằng `claude --help` trước khi code.

---

## 4. Cấu trúc thư mục đề xuất

```
virtual-office/
├── CLAUDE.md                  ← luật chung cho MỌI agent (ở gốc!)
├── company/
│   ├── charter.md             ← vision, giá trị (gộp COMPANY + SYSTEM)
│   ├── goals.md               ← mục tiêu quý/năm (CEO viết)
│   └── priorities.md          ← top 5 ưu tiên hiện tại (CEO viết)
├── agents/                    ← "hồ sơ nhân viên" = prompt
│   ├── pm.md
│   ├── engineering.md
│   ├── marketing.md
│   ├── sales.md
│   ├── finance.md
│   └── reviewer.md
├── inbox/                     ← CEO giao việc ở đây
│   └── REQ-0001.md
├── projects/
│   └── P-001-landing-page/
│       ├── project.md         ← mục tiêu, KPI, milestone
│       ├── tasks/
│       │   ├── T-0001.md      ← 1 task = 1 file
│       │   └── T-0002.md
│       └── outputs/           ← sản phẩm agent làm ra
├── memory/
│   ├── decisions.md           ← mọi quyết định (append-only)
│   └── lessons.md             ← bài học (append-only)
├── knowledge/                 ← products, playbooks, processes (giữ như cũ)
├── reports/
│   ├── daily/2026-12-03.md
│   └── weekly/2026-W49.md
├── runs/                      ← nhật ký MỖI lần gọi Claude
│   └── 2026-12/RUN-20261203-0007.json
├── app/                       ← code Rust
└── office.db                  ← SQLite (gitignore, dựng lại được từ file)
```

**Quy tắc đặt tên:** `REQ-xxxx` (yêu cầu), `P-xxx` (project), `T-xxxx` (task), `RUN-yyyymmdd-xxxx` (lần chạy). ID giúp Rust và agent tham chiếu nhau dễ dàng.

---

## 5. Định dạng file (để cả người, agent và Rust đều đọc được)

Dùng **Markdown + YAML frontmatter** (phần đầu file nằm giữa 2 dòng `---`). Rust đọc phần frontmatter để lấy dữ liệu, người đọc phần nội dung.

### 5.1 Yêu cầu từ CEO: `inbox/REQ-0001.md`

```markdown
---
id: REQ-0001
title: Làm landing page cho sản phẩm X
status: new            # new | planned | rejected
priority: high
created: 2026-12-03
---
## Mục tiêu
Có landing page thu email khách quan tâm trước 15/12.

## Ràng buộc
- Tiếng Việt, 1 trang, HTML tĩnh
```

### 5.2 Task: `projects/P-001-landing-page/tasks/T-0003.md`

```markdown
---
id: T-0003
project: P-001
title: Viết nội dung landing page
owner: marketing          # agent phụ trách
status: todo              # todo | doing | review | done | blocked
priority: high
depends_on: [T-0001]
attempts: 0               # số lần bị reviewer trả lại
budget_tokens: 200000
created: 2026-12-03
---
## Mô tả
Viết headline, 3 lợi ích, CTA.

## Acceptance Criteria
- [ ] Headline ≤ 12 từ
- [ ] Có CTA thu email
- [ ] File output: outputs/landing-copy.md

## Log
- 2026-12-03 10:00 [pm] Tạo task
- 2026-12-03 10:30 [marketing] Bắt đầu, RUN-20261203-0007
- 2026-12-03 10:41 [reviewer] Trả lại: headline 15 từ
```

> Mục **Log** chính là "chat" giữa các agent, nhưng nằm trong file → đúng nguyên tắc **"không có thông tin chỉ nằm trong chat"**.

### 5.3 Lần chạy: `runs/2026-12/RUN-20261203-0007.json`

```json
{
  "id": "RUN-20261203-0007",
  "task": "T-0003",
  "agent": "marketing",
  "started": "2026-12-03T10:30:00",
  "duration_ms": 412000,
  "num_turns": 14,
  "input_tokens": 85000,
  "output_tokens": 6200,
  "cost_usd_equivalent": 0.41,
  "session_id": "abc-123",
  "exit": "ok",
  "summary": "Đã viết outputs/landing-copy.md"
}
```

---

## 6. Vòng đời công việc

```
CEO viết REQ (UI)
     │
     ▼
[PM agent] đọc REQ ──► tạo project.md + các T-xxxx.md (status: todo)
     │                  (CEO có thể bật "cần duyệt kế hoạch")
     ▼
[Dispatcher] chọn task: status=todo, phụ thuộc đã done, ưu tiên cao nhất
     │
     ▼
status: doing ──► [Department agent] làm, ghi output + log
     │
     ▼
status: review ──► [Reviewer agent] so với Acceptance Criteria
     │
     ├── Đạt ──► status: done ──► ghi bài học (nếu có) vào memory/lessons.md
     │
     └── Không đạt ──► attempts+1, status: todo (kèm góp ý)
                        │
                        └── attempts ≥ 2 ──► status: blocked ──► CEO xử lý
```

**Cổng duyệt của CEO (chỉ những việc này mới cần bạn):**
1. Duyệt kế hoạch project mới (tuỳ chọn)
2. Task bị `blocked`
3. Quyết định ghi vào `memory/decisions.md`
4. Vượt ngân sách token ngày/tuần

---

## 7. Agent: mỗi file prompt cần có 5 phần

Prompt hiện tại trong `docs/prompts/` quá ngắn. Mỗi agent cần biết **đọc gì, ghi gì, khi nào dừng**:

```markdown
# Marketing Agent

## Vai trò
Viết nội dung, lên kế hoạch marketing.

## Đọc trước khi làm
- CLAUDE.md, company/priorities.md
- File task được giao + project.md của task đó
- knowledge/products.md, knowledge/playbooks.md

## Được phép ghi
- projects/<P>/outputs/**
- Mục "## Log" và trường status của task được giao

## KHÔNG được
- Sửa task của người khác, sửa company/, sửa agents/
- Tự đổi status sang done (chỉ Reviewer làm)

## Khi xong
1. Ghi output vào outputs/
2. Thêm 1 dòng vào Log
3. Đổi status: review
4. Trả lời cuối cùng: 1-3 câu tóm tắt
```

**Danh sách agent đề xuất (bắt đầu nhỏ):**

| Giai đoạn | Agent |
|---|---|
| MVP | `pm`, `engineering`, `reviewer` |
| Sau đó | `marketing`, `sales`, `finance` |
| Bỏ / gộp | Orchestrator (→ Rust), Planner (→ PM), Executor (→ các phòng ban), Memory Manager (→ bước cuối của Reviewer), Archivist (→ script Rust), HR (chưa cần) |

---

## 8. SQLite: chỉ 4 bảng

SQLite là **bản index**. Rust đọc file rồi ghi vào DB. Xoá DB đi thì chạy `office reindex` là có lại.

```sql
CREATE TABLE projects (id TEXT PRIMARY KEY, title TEXT, status TEXT, path TEXT, updated TEXT);

CREATE TABLE tasks (
  id TEXT PRIMARY KEY, project_id TEXT, title TEXT, owner TEXT,
  status TEXT, priority TEXT, attempts INT, path TEXT, updated TEXT
);

CREATE TABLE runs (
  id TEXT PRIMARY KEY, task_id TEXT, agent TEXT, started TEXT,
  duration_ms INT, input_tokens INT, output_tokens INT,
  cost_usd REAL, exit TEXT, path TEXT
);

CREATE TABLE events (            -- dòng thời gian cho dashboard
  id INTEGER PRIMARY KEY, ts TEXT, actor TEXT, kind TEXT, ref_id TEXT, message TEXT
);
```

Với 4 bảng này đã trả lời được: *nhân viên nào đang làm gì? project tiến độ bao nhiêu %? tuần này tốn bao nhiêu token? task nào bị kẹt?*

---

## 9. Web UI: 7 màn hình

| Màn hình | Hiển thị | Hành động |
|---|---|---|
| **Dashboard** | Task theo trạng thái, project %, token hôm nay/tuần, task blocked, hoạt động gần đây | — |
| **Inbox** | Danh sách REQ | ➕ Giao việc mới |
| **Board** | Kanban: Todo / Doing / Review / Done / Blocked | Kéo thả, đổi ưu tiên |
| **Projects** | Danh sách + chi tiết, task con, output | Duyệt kế hoạch |
| **Agents** (nhân viên) | Mỗi agent: đang làm gì, đã xong bao nhiêu, tỉ lệ bị trả lại, token đã dùng | Bật/tắt agent |
| **Runs & Token** | Từng lần chạy, log realtime, biểu đồ token theo ngày/agent/project | Dừng run đang chạy |
| **Review / Decisions** | Task blocked, việc cần CEO quyết | ✅ Duyệt / ❌ Từ chối + ghi lý do |

**Mọi thao tác trên UI = ghi vào file .md**, sau đó indexer cập nhật SQLite. UI không bao giờ chỉ ghi vào DB.

---

## 10. Tech stack (KISS)

| Phần | Chọn | Lý do |
|---|---|---|
| Web server | `axum` + `tokio` | Phổ biến, đơn giản |
| SQLite | `rusqlite` (feature `bundled`) | Không cần cài SQLite riêng |
| Đọc frontmatter | `serde_yaml` + tách chuỗi `---` | Tự viết khoảng 20 dòng |
| Theo dõi file | `notify` | Sửa file bằng tay thì UI tự cập nhật |
| Gọi Claude | `tokio::process::Command` | Chỉ là chạy 1 lệnh |
| Lịch chạy | `tokio-cron-scheduler` | Báo cáo daily/weekly |
| Giao diện | HTML render từ server (`askama`) + **htmx** + 1 file CSS | **Không cần Node/npm/React**. Build ra 1 file exe |
| Realtime log | Server-Sent Events (SSE) | Đơn giản hơn WebSocket |
| Biểu đồ | Chart.js từ CDN (hoặc copy file vào) | Đủ dùng |
| An toàn | `git` auto-commit sau mỗi run | Lỡ sai thì quay lại được |

Gợi ý cấu trúc code `app/src/`: `main.rs`, `web.rs`, `indexer.rs`, `dispatcher.rs`, `claude.rs`, `model.rs`, `db.rs`. Khoảng 7 file, không cần nhiều hơn ở MVP.

---

## 11. Lộ trình: làm từng bước, bước nào cũng dùng được ngay

### Giai đoạn 0: Dọn dẹp + chạy tay (1-2 ngày, chưa code)
- [ ] `git init`
- [ ] Sắp lại thư mục theo mục 4, bỏ các file trùng (mục 1.2)
- [ ] Viết `CLAUDE.md` ở gốc + 3 prompt: `pm`, `engineering`, `reviewer` (theo mẫu mục 7)
- [ ] Tạo slash command trong `.claude/commands/` (hoặc skill trong `.claude/skills/`): `/plan REQ-0001`, `/work T-0003`, `/review T-0003`
- [ ] **Tự chạy tay 1 project nhỏ thật** để kiểm tra quy trình file có hợp lý không

> Đây là bước quan trọng nhất. Nếu chạy tay không ổn thì tự động hoá cũng không cứu được.

### Giai đoạn 1: Dashboard chỉ đọc (3-5 ngày)
- [ ] Rust: indexer đọc file → SQLite
- [ ] UI: Dashboard, Board, Projects (chỉ xem)

### Giai đoạn 2: Giao việc từ UI (3-5 ngày)
- [ ] UI tạo REQ, sửa task, Duyệt/Từ chối → ghi file
- [ ] Nút "Chạy task này": gọi `claude -p` 1 lần, lưu RUN, xem log realtime

### Giai đoạn 3: Tự động (1 tuần)
- [ ] Dispatcher tự chọn task và chạy liên tục (1 task một lúc)
- [ ] Vòng Reviewer → trả lại / done / blocked
- [ ] Ngân sách token/ngày, xử lý rate limit
- [ ] Trang Runs & Token + biểu đồ

### Giai đoạn 4: Công ty tự vận hành
- [ ] Scheduler: daily report 18h, weekly review thứ 6 (agent viết vào `reports/`)
- [ ] Thêm agent Marketing, Sales, Finance
- [ ] (Tuỳ chọn) CEO agent đề xuất ưu tiên tuần, bạn duyệt

---

## 12. Rủi ro và cách xử lý

| Rủi ro | Cách xử lý |
|---|---|
| Hết quota Pro/Max | 1 worker, ngân sách/ngày, `--max-turns`, tự dừng khi gặp rate limit |
| Agent sửa nhầm file | `--allowedTools` giới hạn công cụ, prompt ghi rõ vùng được ghi, git auto-commit để rollback |
| Agent ghi sai frontmatter | Rust kiểm tra lại sau mỗi run. Sai thì đánh dấu `blocked` + báo CEO |
| 2 agent ghi cùng file | Chỉ chạy 1 task một lúc. Mỗi task chỉ ghi vào thư mục của nó |
| Agent làm vòng vòng không xong | `attempts ≥ 2` → blocked, `--max-turns`, timeout process |
| Context quá dài, tốn token | Agent chỉ đọc file liên quan (ghi rõ trong prompt), không đọc cả repo |
| File và DB lệch nhau | File luôn đúng. DB lệch thì chạy `reindex` |

---

## 13. Việc nên làm ngay hôm nay

1. `git init` thư mục này.
2. Quyết định: **đồng ý dùng "1 task = 1 file + frontmatter"** thay cho backlog/active/review/completed.
3. Gộp `agents/` và `office/` thành 1 danh sách: **PM, Engineering, Reviewer** (MVP).
4. Viết lại `CLAUDE.md` ở gốc theo mẫu mục 7.
5. Chọn 1 việc thật nhỏ (ví dụ: "viết trang giới thiệu công ty") và chạy tay toàn bộ vòng đời ở mục 6.

Khi bước 5 chạy trơn tru thì mới bắt đầu viết Rust.
