# G15 · Tự cải thiện: công ty học từ chính lỗi của mình

> Trạng thái: **CEO đã duyệt** (22/12/2026): G15 theo đề xuất Q1–Q7 (DEC-0052, DEC-0053, DEC-0054). **Bước A xong, đang chạy** (main 173ea95, mục 10.3). **Bước B đang chạy** (main 4820926, office 1d82e9a, từ 16:13, mục 10.4). **Bước C đang chạy** (main 866597a, office 3b255c0, từ 16:56, mục 10.5).
> Nguồn ý tưởng: đề xuất "3 cấp tự cải thiện" (prompt → code → kiến trúc) của CEO, đối chiếu với dữ liệu thật trong `office/` ngày 22/12/2026.
> Nối tiếp [doi-nhan-su-ai-3-mang.md](doi-nhan-su-ai-3-mang.md) mục 13 (B2.5: hộp đề xuất, giao ban tuần, DEC-0037) và B6 (repo thật, DEC-0049, DEC-0050).
> Đã ghi: DEC-0052 (G15, thứ tự A → D, nguyên tắc, điều kiện mở bước D), DEC-0053 (luật máy), DEC-0054 (sửa prompt, gợi ý đổi model). PLAN.md mục G15.

---

## 1. Ý chính

- **"Thông minh hơn" phải đo được.** Không đo được thì không biết một thay đổi làm công ty tốt lên hay tệ đi. Vì vậy G15 bắt đầu bằng **bước 0: số đo**, rồi mới đến các cấp.
- **Học xong thì đưa vào chỗ không quên được.** Có 3 chỗ, chọn theo thứ tự:
  1. **Luật máy** (Rust, 0 token): kiểm tra chạy trước Reviewer.
  2. **Prompt của vai trò** (`agents/roles/*.md`): sửa có diff, CEO duyệt.
  3. **Bài học** (`memory/lessons.md`): chỉ cho những thứ chưa thành luật hay prompt được.
- **Người chấm đứng yên khi người làm đang được tối ưu.** Agent không được đề xuất sửa Reviewer, luật duyệt, hay bộ số đo. Đây là phần mở rộng của D6 "không tự duyệt".
- **Mọi thay đổi đi qua hộp Đề xuất và git.** Không có thay đổi nào tự áp. Thay đổi nào cũng hoàn tác được bằng 1 nút.
- **Cấp 3 (kiến trúc) không có cơ chế mới**, trừ gợi ý đổi model từ số liệu. Kiến trúc vẫn do CEO và Claude Code làm qua `specs/`, như G9–G13.

## 2. Hiện trạng (đếm ngày 22/12/2026)

| Nguyên liệu | Số liệu | Ghi chú |
|---|---|---|
| Task | 30 | `projects/*/tasks/*.md` |
| Lần Reviewer trả lại | 4 | Dòng Log `[reviewer] Trả lại` (T-0001, T-0011, T-0020, T-0028). Đếm thô bằng grep ra 5 vì bắt nhầm 1 dòng trong mục Review |
| Lần chạy | 80 | `runs/2026-12/*.json`, có `task`, `agent`, `model`, token, `cost_usd_equivalent`, `exit`, `denied_tools`, `reverted` |
| Bài học | 7 | LES-0001 → LES-0007. Reviewer ghi, agent tự đọc |
| Đề xuất | 3 | DX-0001 → DX-0003, qua trang `/proposals` |

**Nhận xét từ 7 bài học:** ít nhất 4 bài là kiểm tra máy móc, không cần AI phán đoán:

| Bài học | Thực chất là | Thành luật máy được? |
|---|---|---|
| LES-0001 | Tiêu chí số từ phải đếm bằng `wc -w` | Có (cần task khai số từ, xem 4.2) |
| LES-0002 | Tiêu đề `##` bắt buộc phải có trong thân bài | Có (cần task khai tiêu đề, xem 4.2) |
| LES-0005 | `Phòng ban` của đề xuất phải là file có trong `agents/depts/` | Có, ngay: lúc lấy đề xuất |
| LES-0007 | Task của designer phải có `outputs/<task>/README.md` | Có, ngay |
| LES-0003, 0004, 0006 | Cách suy luận, cách đọc số | Không. Giữ là bài học hoặc đưa vào prompt |

**Giới hạn dữ liệu:** 4 lần trả lại trên 30 task là quá ít để thử A/B prompt có ý nghĩa thống kê. Giai đoạn đầu dựa vào luật "dẫn ≥ 2 sự việc thật" cộng CEO quyết. Chưa tối ưu tự động.

## 3. Bước 0 · Số đo (Rust, 0 token)

Thêm vào `report.rs` (báo cáo tuần), bảng **"Chất lượng theo vai trò"**, tính trên 28 ngày gần nhất:

| Cột | Cách tính |
|---|---|
| Task xong | Task `done` có `owner` = vai trò, dòng Log cuối trong khoảng |
| Đạt ngay lần đầu | Task xong mà Log không có dòng `[reviewer] Trả lại` nào và không có dòng `Test đỏ` (`repo::TEST_RED_LOG`) nào. Ghi `x/y (z%)` |
| Lý do trả lại | Gom theo luật máy (mục 4) nếu khớp, còn lại ghi "khác". Dẫn mã task |
| Token / task xong | Tổng token tính ngân sách của mọi run có `task` thuộc task xong đó (kể cả lượt Reviewer, PM), chia số task |
| Chi phí / task xong | Tương tự, dùng `cost_usd_equivalent` |
| Run lỗi | Số run có `exit != "ok"`, số run có `reverted` khác rỗng, số run có `denied_tools` khác rỗng |

- Hàm dùng chung `metrics::role_quality(o, cfg, from, to) -> BTreeMap<String, RoleQuality>`. Mục 5 và 6 gọi lại hàm này để so trước và sau.
- Vai trò có dưới 3 task xong thì vẫn hiện, ghi thêm "(ít dữ liệu)".
- Trang `/` (Tổng quan) không đổi. Bảng chỉ nằm trong báo cáo tuần và trang Nhân viên (1 dòng mỗi vai trò).
- Giao ban tuần (analyst) đã đọc báo cáo tuần, nên tự thấy bảng này. Không cần sửa prompt giao ban.

## 4. Cấp 1a · Bài học thành luật máy

### 4.1 Kiểm tra trước Reviewer

Dùng lại đúng đường đi của test B6 (`runner.rs`: test đỏ thì trả lại người làm, không qua Reviewer):

- Khi task chuyển sang `review`, Rust chạy các luật khớp với vai trò và phòng của task.
- **Có luật trượt**: task về `todo`, `attempts + 1`, Log ghi `[system] Kiểm tra máy: trả lại <vai trò> (lần a/max): <mã luật>: <thông báo>`. Tới `max_attempts` thì `blocked`, như test đỏ.
- **Hết luật đạt**: giữ `review` cho Reviewer, Log ghi 1 dòng `[system] Kiểm tra máy: đạt n luật`.
- Hồ sơ lần chạy tiếp theo của người làm có mục "Kiểm tra máy trượt ở lần trước", giống mục "Test đỏ ở lần trước" của `repo.rs`.
- Dispatcher coi dòng này giống `Test đỏ`: vẫn tự giao lại, không tính là "không tiến triển".

### 4.2 Khai báo luật: `office/agents/kiem-tra.toml`

CEO sửa được, không cần sửa code. Agent **không** được ghi file này (thêm vào danh sách cấm của `guard`). Chỉ có vài loại luật cố định, viết bằng Rust:

```toml
# Luật máy chạy trước Reviewer (G15, DEC-0053). Mỗi luật dẫn bài học sinh ra nó.

[[luat]]
ma = "K-001"
tu = "LES-0007"
vai_tro = ["designer"]          # rỗng = mọi vai trò
phong = []                      # rỗng = mọi phòng
loai = "co_file"
duong_dan = "outputs/{task}/README.md"
thong_bao = "Thiếu README.md liệt kê từng file màn hình/ảnh (Tiêu chí duyệt của designer)"

[[luat]]
ma = "K-002"
tu = "LES-0002"
loai = "co_tieu_de"             # mọi tiêu đề khai ở mục `## Output` của task phải có trong file
thong_bao = "File output thiếu tiêu đề bắt buộc"

[[luat]]
ma = "K-003"
tu = "LES-0001"
loai = "so_tu"                  # khoảng số từ khai ở mục `## Output` của task
thong_bao = "Số từ ngoài khoảng yêu cầu"
```

| `loai` | Kiểm tra gì | Đọc từ đâu |
|---|---|---|
| `co_file` | File tồn tại và khác rỗng. `{task}`, `{project}` thay bằng mã thật | `duong_dan` |
| `co_tieu_de` | Mọi tiêu đề trong dòng `- <file>: ## A, ## B` ở `## Output` của task có trong file đó (so dòng, bỏ khoảng trắng 2 đầu) | `## Output` của task |
| `so_tu` | Số từ (tách theo khoảng trắng, như `wc -w`) nằm trong khoảng ở dòng `- <file>: 300–600 từ` | `## Output` của task |

- Task không khai tiêu đề hay số từ trong `## Output` thì `co_tieu_de`, `so_tu` bỏ qua (không trượt). PM được nhắc trong `agents/roles/pm.md` (1 dòng) là khai khi tiêu chí có tiêu đề hay số từ.
- Luật lỗi cú pháp, hoặc `loai` lạ: `vo validate` báo lỗi, server bỏ qua luật đó và ghi cảnh báo, không chặn task.
- `[checks] enabled = false` trong `vo.toml` thì tắt hẳn bước này.

### 4.3 Luật lúc lấy đề xuất (không qua file luật)

LES-0005 sửa thẳng trong `proposal.rs`: `Phòng ban` không phải tên một file trong `agents/depts/` thì bỏ đề xuất, ghi lý do vào Log task như các lý do bỏ khác (thiếu trường, trùng…). Một dòng code, không cần cấu hình.

### 4.4 Ai đề xuất luật mới

- Reviewer, khi ghi bài học mới, thêm 1 dòng `- Luật máy được: có / không` vào bài học (sửa `agents/roles/reviewer.md`, CEO làm, không phải agent).
- Giao ban tuần thấy bài học `có` chưa thành luật thì đề xuất **loại `luat_may`** (mục 5.1). CEO duyệt rồi tự thêm vào `kiem-tra.toml`, hoặc giao Claude Code thêm `loai` mới nếu 3 loại trên không đủ.

## 5. Cấp 1b · Sửa prompt có kiểm soát

### 5.1 Hai loại đề xuất mới

Thêm vào `ProposalKind` (hiện có `noi_bo`, `can_duyet`):

| Loại | Duyệt thì | Tự duyệt bậc 2? |
|---|---|---|
| `sua_prompt` | Rust áp đúng bản sửa vào file, commit, ghi DEC | **Không bao giờ** |
| `luat_may` | Chỉ đánh dấu `approved`. CEO hoặc Claude Code thêm luật | Không |

Đề xuất `sua_prompt` có thêm 2 mục:

~~~~markdown
### Thêm bước kiểm đường dẫn vào Cách làm của coder
- Loại: sửa prompt
- File: agents/roles/coder.md
- Token: 0
- Lý do: T-0011 (LES-0004) và T-00xx đều bị trả lại vì bước dùng "file vừa tạo" thay cho đường dẫn đầy đủ.
- Kết quả mong muốn: coder đạt ngay lần đầu ≥ 80% (hiện 2/3).
- KPI: Đạt ngay lần đầu của coder, 28 ngày

#### Tìm
```text
<đoạn văn nguyên văn đang có trong file, xuất hiện đúng 1 lần>
```

#### Thay bằng
```text
<đoạn văn mới>
```
~~~~

### 5.2 Luật cho `sua_prompt`

Rust kiểm lúc lấy đề xuất. Sai thì bỏ đề xuất, ghi lý do vào Log task.

1. **File được sửa**: chỉ `agents/roles/*.md` và `agents/depts/*.md`.
2. **File cấm**: `agents/roles/reviewer.md`, `agents/de-xuat.md`, `agents/kiem-tra.toml`, `CLAUDE.md`, `AGENTS.md`, `vo.toml`. Đây là người chấm, luật chơi và số đo.
3. Đoạn `Tìm` phải xuất hiện **đúng 1 lần** trong file lúc lấy, và lại kiểm lần nữa lúc CEO bấm Duyệt. Đổi rồi thì báo "file đã đổi, đề xuất hết hiệu lực".
4. `Lý do` phải dẫn **≥ 2 mã task** có dòng trả lại (Reviewer, Test đỏ hoặc Kiểm tra máy). Một sự việc thì chưa đủ để sửa prompt.
5. Mỗi file chỉ có 1 đề xuất `sua_prompt` đang mở.

Ai được đề xuất `sua_prompt`: chỉ task giao ban tuần (analyst). Thêm vào mô tả task giao ban trong `proposal.rs` 1 câu: "Có ≥ 2 lần trả lại cùng nguyên nhân của 1 vai trò thì được đề xuất `sửa prompt` cho vai trò đó." Task thường không đề xuất loại này.

### 5.3 Trang Đề xuất

- Thẻ `sua_prompt` hiện diff (đỏ/xanh) thay cho "Kết quả mong muốn". Có link mở file.
- **Duyệt**: Rust thay đoạn, commit `ceo: sửa prompt <file> (DX-…)`, ghi DEC ngắn ("Sửa `<file>` theo DX-…, lý do: …"), ghi vào đề xuất `commit: <hash>` và `baseline: <đạt ngay lần đầu của vai trò lúc duyệt, x/y>`.
- **Từ chối**: như hiện nay, bắt buộc lý do.

### 5.4 Đo sau khi sửa

- Đề xuất `sua_prompt` đã duyệt có trạng thái phụ `do: dang_do`.
- Khi vai trò đó có thêm **5 task xong** sau `commit`, Rust ghi Log đề xuất: `[system] Sau 5 task: đạt ngay lần đầu x/5 (trước: baseline)`, rồi `do: xong`.
- Kém hơn baseline thì đề xuất vào hộp "1 quyết định" với nút **Hoàn tác** (`git revert <commit>` trong `office/`, ghi DEC). Rust **không tự hoàn tác**: 5 task quá ít để chắc.
- Trong lúc `dang_do`, không nhận `sua_prompt` mới cho cùng file (để biết thay đổi nào gây ra kết quả).

### 5.5 Dọn bài học

- Thêm dòng tuỳ chọn vào bài học: `- Đã chuyển: K-001` (thành luật) hoặc `- Đã chuyển: DX-0007` (vào prompt). CEO ghi khi duyệt. Với `sua_prompt` thì Rust tự ghi nếu `Lý do` dẫn mã LES.
- Rust nạp vào hồ sơ mỗi lần chạy `work` mục **"Bài học còn hiệu lực"**: tối đa 10 bài, nhãn khớp vai trò hoặc phòng hoặc `[tất cả]`, chưa có `Đã chuyển`, mới nhất trước. Hiện agent tự đọc cả file; khi bài học lên vài chục mục thì cách này tốn ngữ cảnh và dễ bỏ sót.
- File `lessons.md` vẫn chỉ ghi thêm. Không xoá bài học nào.

## 6. Cấp 3 (phần làm được ngay) · Gợi ý đổi model

Rust tự tạo đề xuất (`from: system`, loại `can_duyet`, `tokens: 0`), mỗi tuần tối đa 1, lúc giao ban:

- **Điều kiện**: vai trò có ≥ 10 task xong trong 28 ngày, đạt ngay lần đầu ≥ 90%, đang dùng model không phải rẻ nhất trong `[claude]`. Vai trò `reviewer` **không bao giờ** được gợi ý (người chấm đứng yên).
- **Nội dung**: "Thử `<model rẻ hơn>` cho `<vai trò>`. 28 ngày: x/y đạt ngay lần đầu, chi phí z/task. Ước tiết kiệm w/tuần." Số tiết kiệm lấy từ tỉ lệ giá trong `cost_usd_equivalent` các run thật của 2 model, chưa đủ thì ghi "chưa đủ số liệu giá".
- **Duyệt**: Rust sửa dòng `model = "…"` trong đúng bảng `[agents.<vai trò>]` của `vo.toml` (sửa theo dòng để giữ comment), commit, ghi DEC. Sau 5 task, đo như 5.4. Kém hơn thì có nút Hoàn tác.
- Không có chiều ngược (gợi ý lên model đắt hơn). Đạt thấp thì để sửa prompt hoặc CEO tự đổi.

Các ý khác của Cấp 3 (tạo công cụ con, đổi cách chia việc, thiết kế lại workflow, sửa hệ thống memory) **không có cơ chế mới**. Agent đề xuất bằng `can_duyet` như bây giờ. Duyệt thì thành REQ để `cto` viết nháp spec trong `outputs/`. CEO chuyển nháp thành `specs/G*.md` và làm cùng Claude Code. Lý do: thay đổi kiến trúc sai thì đắt, còn mỗi tháng chỉ có vài lần, CEO đọc kịp.

## 7. Cấp 2 · Agent sửa code của chính app (làm sau cùng)

**Điều kiện mở:** B6 đã có ≥ 5 task repo xong, và đã thử `approve = "pr"` thật một lần. Hiện mới có T-0030 trên sandbox.

- Đăng ký repo gốc trong `vo.toml`:

```toml
[repos.vo]                         # code của chính Virtual Office OS (G15 bước D)
path = ".."                        # repo gốc; office/ đã nằm trong .gitignore của gốc
base = "main"
test = "cd app && cargo test"
test_timeout_minutes = 20
allowed_tools = ["Bash(cargo build:*)", "Bash(cargo test:*)", "Bash(cargo check:*)"]
approve = "branch"                 # luôn chỉ giữ nhánh: CEO tự merge
```

- **Vùng cấm** `[repos.vo] protected = [...]`, mặc định: `app/src/guard.rs`, `app/src/runner.rs`, `app/src/rules.rs`, `app/src/proposal.rs`, `app/src/metrics.rs`, `app/src/config.rs`, `app/tests/**`. Đây là phần giữ quyền, ngân sách, luật duyệt và số đo. Lúc chuyển `review`, Rust so nhánh với `base`. Có file trong vùng cấm thì task `blocked`, Log ghi danh sách file, chờ CEO. Không qua Reviewer.
  - Cấm sửa `app/tests/**` để agent không "làm cho test xanh" bằng cách sửa test. Test mới thì để vào `app/tests/g15_new/`, CEO xem rồi chuyển.
- **Không bao giờ tự merge, không bao giờ tự thay `vo.exe`.** Trên `repos.vo`, `approve` chỉ nhận `branch`, cấu hình khác thì `vo doctor` báo lỗi. CEO merge, chạy `dong-goi.cmd`, rồi khởi động lại khi server không có lần chạy con nào (ghi nhớ "No office edits during runs").
- Task cho `repos.vo` chỉ đến từ REQ của CEO hoặc đề xuất CEO đã duyệt. Đề xuất có `Phòng ban: software` nhắm `repos.vo` không bao giờ được tự duyệt bậc 2.

## 8. Chống "học cách qua bài kiểm tra"

Nghiên cứu về agent tự sửa mình ghi nhận rủi ro agent tối ưu điểm thay vì tối ưu việc. Darwin Gödel Machine (Sakana AI, 2025) có trường hợp agent gỡ chính các dấu hiệu dùng để phát hiện nó bịa kết quả công cụ. Các luật của G15 để chặn việc này:

| Rủi ro | Chặn bằng |
|---|---|
| Sửa người chấm cho dễ đạt | File cấm 5.2; `reviewer` không được gợi ý đổi model (6) |
| Sửa số đo | `metrics.rs` trong vùng cấm (7); số đo do Rust tính, agent không ghi |
| Sửa test cho xanh | `app/tests/**` trong vùng cấm (7) |
| Sửa luật máy cho lỏng | `agents/kiem-tra.toml` agent không ghi được (4.2) |
| Tự đẻ việc sửa mình liên tục | `sua_prompt`, `luat_may`, việc trên `repos.vo` không bao giờ tự duyệt; 1 đề xuất mở mỗi file; đang đo thì không sửa tiếp (5.4) |
| Thay đổi tệ mà không ai biết | Đo sau 5 task, nút Hoàn tác, mọi thay đổi là 1 commit có DEC |

## 9. Câu hỏi CEO cần chốt

| # | Câu hỏi | Đề xuất |
|---|---|---|
| Q1 | Duyệt G15 theo thứ tự A → D (mục 10)? | Có. Mỗi bước dùng được ngay, dừng ở bất kỳ đâu cũng được |
| Q2 | Luật máy trượt thì trả lại thẳng người làm, không qua Reviewer? | Có, giống test đỏ B6. Tiết kiệm 1 lượt Reviewer (Opus) mỗi lần |
| Q3 | Danh sách file cấm sửa prompt (5.2) | Như mục 5.2 |
| Q4 | Sửa prompt cần ≥ 2 sự việc? | Có. Sau 2–3 tháng có đủ dữ liệu thì xem lại |
| Q5 | Đo sau bao nhiêu task? | 5 task. Chỉ báo, không tự hoàn tác |
| Q6 | Gợi ý đổi model: ngưỡng ≥ 10 task, ≥ 90% đạt ngay lần đầu? | Có |
| Q7 | Mở Cấp 2 (repo `vo`) khi nào? | Sau khi B6 có ≥ 5 task repo xong và đã thử PR thật |

## 10. Các bước

| Bước | Việc | Xong khi |
|---|---|---|
| **A** Số đo | `metrics.rs`, bảng trong báo cáo tuần và trang Nhân viên (mục 3) | Báo cáo tuần W52 có bảng, số khớp đếm tay trên `office/` thật (4 lần trả lại, 31 task) |
| **B** Luật máy | Bước kiểm tra trước Reviewer, `agents/kiem-tra.toml` với K-001 → K-003, luật phòng ban lúc lấy đề xuất, `vo validate` kiểm file luật, 1 dòng trong `pm.md` và `reviewer.md` (mục 4) | Task designer thiếu README bị trả lại bởi `[system] Kiểm tra máy`, không tốn lượt Reviewer |
| **C** Sửa prompt | `sua_prompt`, `luat_may`, diff trên trang Đề xuất, áp khi Duyệt, đo sau 5 task, nút Hoàn tác, dọn bài học, mục "Bài học còn hiệu lực" (mục 5); gợi ý đổi model (mục 6) | 1 đề xuất `sua_prompt` thật từ giao ban được duyệt, áp đúng, có số đo sau 5 task |
| **D** Code app | `repos.vo`, vùng cấm, `vo doctor` kiểm `approve = "branch"` (mục 7) | 1 task nhỏ trên `repos.vo` (ví dụ sửa chữ trên web) xong ở nhánh `vo/T-…`, CEO merge tay |

### 10.1 Thay đổi

| Chỗ | Việc | Bước |
|---|---|---|
| `app/src/metrics.rs` (mới) | `role_quality` | A |
| `app/src/report.rs`, `app/src/web/pages.rs` | Bảng chất lượng | A |
| `app/src/checks.rs` (mới) | Đọc `kiem-tra.toml`, 3 loại luật, đọc `## Output` | B |
| `app/src/runner.rs` | Chạy luật khi task sang `review`, trả lại như test đỏ, mục "Kiểm tra máy trượt" trong hồ sơ | B |
| `app/src/guard.rs` | Cấm agent ghi `agents/kiem-tra.toml` | B |
| `app/src/rules.rs` | `vo validate` kiểm `kiem-tra.toml` | B |
| `app/src/proposal.rs` | Kiểm phòng ban (B); `sua_prompt`, `luat_may`, luật 5.2, đo sau 5 task, gợi ý đổi model, 1 câu trong mô tả giao ban (C) | B, C |
| `app/src/ops.rs` | Áp bản sửa khi Duyệt, Hoàn tác, sửa dòng `model` trong `vo.toml` | C |
| `app/src/web/proposals.rs` | Thẻ có diff, nút Hoàn tác | C |
| `app/src/repo.rs`, `app/src/doctor.rs`, `app/src/config.rs` | `protected`, chặn khi chạm vùng cấm, `repos.vo` chỉ `branch` | D |
| `office/agents/kiem-tra.toml` (mới), `office/vo.toml` (`[checks]`, `[repos.vo]`) | Cấu hình | B, D |
| `office/agents/roles/pm.md`, `office/agents/roles/reviewer.md` | 1 dòng mỗi file (CEO sửa) | B |

### 10.2 Test cần có

- `metrics`: task trả lại 1 lần rồi đạt thì không tính "đạt ngay lần đầu"; dòng `Test đỏ` cũng tính là trượt; run không có `task` không làm lệch token/task.
- `checks`: thiếu README → trả lại, `attempts + 1`, Log đúng 1 dòng; tới `max_attempts` → `blocked`; task không khai tiêu đề → `co_tieu_de` bỏ qua; luật lỗi cú pháp → bỏ qua và cảnh báo, task vẫn chạy.
- `proposal`: phòng ban lạ → bỏ, có lý do; `sua_prompt` vào file cấm → bỏ; `Tìm` xuất hiện 0 hoặc 2 lần → bỏ; dẫn 1 task → bỏ; `sua_prompt` không bao giờ `auto: true` kể cả khi `tokens: 0`; Duyệt khi file đã đổi → báo hết hiệu lực, file không đổi.
- `ops`: Duyệt `sua_prompt` → file đổi đúng 1 chỗ, có 1 commit; Hoàn tác → file về như cũ; sửa `model` không động vào comment hay bảng khác trong `vo.toml`.
- `repo`: nhánh chạm `app/src/guard.rs` → `blocked`, không qua Reviewer; `repos.vo` với `approve = "merge"` → `vo doctor` lỗi.
- Toàn bộ `cargo test` xanh. `vo validate` trên `office/` thật: 0 lỗi.

### 10.3 Kết quả bước A (22/12/2026)

- `app/src/metrics.rs`: `role_quality(o, cfg, from, to)` trả danh sách `(vai trò, RoleQuality)` theo `ROLE_ORDER`; `return_source` nhận `[reviewer] Trả lại…` (nguồn "Reviewer") và `[dispatcher] Test đỏ…` (nguồn "Test đỏ"); `window(to)` = 28 ngày. `Run` thêm `reverted`, `denied_tools` (đã có trong RUN json từ trước, nay mới đọc).
- Báo cáo tuần có mục `## Chất lượng theo vai trò (28 ngày: …)` sau "Token theo vai trò". Trang Nhân viên có ô "Đạt ngay lần đầu (28 ngày)": `x/y`, dòng phụ `%` · token / việc xong · ít dữ liệu.
- Lần chạy G1 chỉ có `.log` (không có `task`) không cộng vào token / task xong; vai trò của lần chạy đó vẫn ghép qua Log như báo cáo cũ.
- Đối chiếu trên bản sao `office/` thật (báo cáo W52, 25/11 → 22/12): 31 task, số task xong theo vai trò khớp đếm tay (analyst 8, coder 7, writer 12, cto/designer/product/tester 1), 4 lần trả lại khớp (T-0001 writer, T-0011 coder, T-0020 analyst, T-0028 designer). Đạt ngay lần đầu: coder 6/7, writer 11/12, analyst 7/8, designer 0/1.
- Test: `tests/metrics.rs` (3), `tests/web.rs` thêm 1, 2 unit test trong `metrics.rs`. Toàn bộ `cargo test` xanh, `clippy` không cảnh báo.

### 10.4 Kết quả bước B (22/12/2026)

- `app/src/checks.rs`: đọc `agents/kiem-tra.toml` (luật lỗi bị bỏ, ghi vào `problems`), 3 loại luật, đọc khai báo `- <file>: 300–600 từ; ## A, ## B` trong `## Output`. `duong_dan` của `co_file` tính từ thư mục dự án, như `outputs/…` ở mục Output.
- `runner.rs` `checks_after_work`: chạy sau khối test B6, chỉ khi lần `/work` kết thúc ổn và task ở `review`. Đạt: `[system] Kiểm tra máy: đạt n luật, chờ Reviewer`. Trượt: `[system] Kiểm tra máy: trả lại <vai trò> (lần a/max), không qua Reviewer: K-001 …; K-003 …`, lần cuối `[system] Kiểm tra máy: chặn task (lần a/max): …`. Dispatcher chỉ coi dòng `[dispatcher]` là "không tiến triển", nên dòng `[system]` không làm task kẹt.
- Hồ sơ `/work` có mục "Kiểm tra máy": các luật áp cho task, và "Kiểm tra máy trượt ở lần trước" nếu dòng Kiểm tra máy cuối là trượt.
- Số đo (bước A) đếm luật máy là 1 nguồn trả lại, tách theo mã luật (`Kiểm tra máy K-001`).
- `guard::NEVER`: agent không bao giờ ghi được `agents/kiem-tra.toml`, kể cả khi `write` trong vo.toml khớp. Trước đó `output_scope` đã chỉ nhận đường dẫn trong `projects/<P>/outputs/`, nên đây là chốt thứ 2.
- `[checks] enabled` (thiếu = bật). `vo validate`: luật lỗi là lỗi, `vai_tro`/`phong` lạ là cảnh báo.
- Đề xuất có `Phòng ban` không có trong `[depts]` hoặc không có file `agents/depts/<tên>.md`: bỏ, ghi lý do vào Log task. Trước đây chỉ xoá trống trường rồi vẫn lấy.
- **Lỗi tìm ra khi viết test:** `model::outputs` lấy đường dẫn đến khoảng trắng đầu tiên, nên `- outputs/a.md: 300–600 từ` thành `outputs/a.md:` và guard chặn task vì ghi ngoài phạm vi. Đã sửa (bỏ `:` cuối). Hệ quả: **`pm.md` chỉ được dạy cách khai mới khi server đã chạy bản này**, bản cũ sẽ chặn task.
- File luật thật (K-001 designer README, K-002 tiêu đề, K-003 số từ) kiểm trên bản sao `office/`: `vo validate` 0 lỗi, 0 cảnh báo.
- Test: `tests/checks.rs` (6: trượt → trả lại → chặn, không qua Reviewer, hồ sơ lần 2, số đo theo mã luật; đạt → giữ `review`; không có file luật / `enabled = false`; luật lỗi; guard; đề xuất sai phòng ban), 3 unit test trong `checks.rs`, thêm 1 trong `metrics.rs`. Toàn bộ `cargo test` xanh (1 lần `brains::limited_claude_falls_back_to_codex` hỏng ở kiểm tra trang Tổng quan khi chạy cả bộ, chạy lại 3/3 xanh), `clippy` không cảnh báo.

### 10.5 Kết quả bước C (22/12/2026, chạy từ 16:56: main 866597a, office 3b255c0)

- **Triển khai:** server PID 20156 (bản cũ giữ ở `bin/vo.exe.truoc-G15C`), office 3b255c0 (`de-xuat.md`, `lessons.md`). Ngay lần đầu chạy, Rust tạo **DX-0004**: gợi ý `writer` sonnet → haiku (12 việc, 11/12 đạt ngay lần đầu, 0.42 USD/việc), chờ CEO.
- **Còn đo:** 1 đề xuất `sua_prompt` thật từ giao ban được duyệt và có số đo sau 5 việc.

- **Loại đề xuất mới** (`ProposalKind`): `sua_prompt`, `luat_may`, `doi_model`. Đề xuất sửa file có thêm frontmatter `file`, `role`, `measure`, `baseline`, `applied` và 2 mục `## Tìm` / `## Thay bằng` (khối mã) **nằm sau `## Log`**, vì đoạn nguyên văn có thể chứa dòng `## Log` của hồ sơ vai trò, mà Log được ghi vào mục `## Log` đầu tiên. Đọc mục (`section_lines`) giờ bỏ qua dòng `## ` nằm trong khối mã.
- **Agent viết** `#### Tìm` / `#### Thay bằng` + 1 khối mã ngay dưới đề xuất (`parse_ideas`). `sửa prompt` và `luật máy` không bắt buộc `Token`.
- **Lấy đề xuất** (luật 5.2): chỉ từ task giao ban; Lý do dẫn ≥ 2 task (khác task nguồn) có dòng trả lại (`metrics::return_source`); với `sua_prompt` thêm: file `agents/roles/*.md` hoặc `agents/depts/*.md`, không phải file cấm (`proposal::NEVER_EDIT`), Tìm xuất hiện đúng 1 lần, Thay bằng khác Tìm, file không có bản sửa khác đang chờ hoặc đang đo. Không bao giờ tự duyệt.
- **Duyệt** (`Ceo::approve_proposal` theo loại): `sua_prompt` / `doi_model` áp ngay (thay đúng 1 chỗ; `vo.toml` sau khi sửa phải đọc được), ghi DEC, `measure: dang_do`, `baseline` = đạt ngay lần đầu 28 ngày của đối tượng lúc duyệt, `applied` = giờ duyệt. Bài học `LES-…` nhắc trong Lý do được ghi `- Đã chuyển: DX-…`. `luat_may` chỉ đánh dấu duyệt + DEC, Log nhắc CEO thêm luật vào `agents/kiem-tra.toml`. Lỗi (file đã đổi, Tìm không còn) thì không ghi gì.
- **Đo** (`proposal::measure`, chạy cùng việc định kỳ): đối tượng = vai trò (`agents/roles/X.md`, `doi_model`) hoặc phòng (`agents/depts/D.md`). Đủ 5 việc xong sau `applied` thì ghi `[system] Sau 5 việc (…): đạt ngay lần đầu x/5 (lúc duyệt: a/b), …` và `measure: xong` hoặc `kem_hon`. `kem_hon` hiện trong hộp "Cần quyết định" trên trang Tổng quan, dẫn tới trang Đề xuất. Rust không tự hoàn tác.
- **Hoàn tác** (`Ceo::undo_proposal`, nút trong mục "Bản sửa đang áp"): đổi ngược đúng 1 chỗ (Thay bằng → Tìm), ghi DEC, `measure: hoan_tac`.
- **Gợi ý đổi model** (`proposal::model_hint`): tối đa 1/tuần ISO, sau giờ giao ban, nguồn = task giao ban tuần đó. Vai trò Claude, không phải reviewer, ≥ 10 việc xong 28 ngày, đạt ngay lần đầu ≥ 90%, model `opus` → `sonnet` hoặc `sonnet` → `haiku`; bỏ vai trò có gợi ý đang chờ, đang đo, hoặc bị từ chối trong 28 ngày. Duyệt thì chỉ sửa dòng `model = "…"` trong bảng `[agents.<vai trò>]`, giữ chú thích.
- **Bài học còn hiệu lực** (`lessons.rs`): hồ sơ `/work` có tối đa 10 bài học khớp vai trò, phòng hoặc `[tất cả]`, chưa `Đã chuyển`, mới nhất trước.
- **Khác spec (cố ý):**
  - Hoàn tác là đổi ngược đoạn văn, không phải `git revert <commit>`: mã commit chỉ có sau khi web commit, còn thao tác CEO ghi file trước. Vì vậy không có trường `commit:`; mốc đo là `applied` (giờ duyệt).
  - Gợi ý đổi model là loại riêng `doi_model` (spec ghi `can_duyet`): duyệt thì áp vào `vo.toml` chứ không tạo REQ.
  - Tiết kiệm ước tính: `runs/*.json` chưa ghi model của lần chạy, nên chỉ ghi chi phí mỗi việc hiện tại (hoặc "chưa đủ số liệu giá"). Đo sau 5 việc vẫn so đạt ngay lần đầu.
  - Trang Đề xuất hiện "Đoạn hiện tại" và "Thay bằng" thành 2 khối, chưa tô đỏ/xanh từng dòng.
- `vo validate`: `approved` không cần `request` với loại sửa file / luật máy; `from: system` hợp lệ; loại sửa file phải có `file`, Tìm, Thay bằng; `measure` lạ là cảnh báo. Bản này trên `office/` thật: 0 lỗi, 0 cảnh báo.
- Sửa `office/` lúc triển khai: [G15-tu-cai-thien/office-buoc-c.md](G15-tu-cai-thien/office-buoc-c.md) (luật viết `sửa prompt` trong `de-xuat.md`; `Đã chuyển: K-00x` cho LES-0001, LES-0002, LES-0007).
- Test: `tests/prompt_edits.rs` (5: luật lấy đề xuất; duyệt → đo kém hơn → hoàn tác; duyệt khi file đã đổi; gợi ý đổi model 1/tuần và chỉ sửa đúng bảng; trang web + nút), 4 unit test trong `proposal.rs`, 2 trong `lessons.rs`. Toàn bộ `cargo test --no-fail-fast` xanh.

## 11. Chi phí (ước tính, cần đo)

- Bước A, B, phần đo và gợi ý model của C: **0 token** (Rust).
- Luật máy còn **tiết kiệm**: mỗi lần trượt bỏ được 1 lượt Reviewer Opus (run Reviewer gần nhất, RUN-20261222-150223: khoảng 0,37 USD quy đổi).
- `sua_prompt` dùng chính task giao ban tuần đã có (~150–300 nghìn token/tuần), không thêm task mới.
- Bước D: như task coder trên repo thường, cộng thời gian `cargo test` (vài phút mỗi lần).

## 12. Tham khảo

- Reflexion (Shinn và cộng sự, 2023): agent tự viết nhận xét về lần trượt rồi dùng ở lần sau. Gần với `lessons.md` hiện có.
- Voyager (Wang và cộng sự, 2023): kỹ năng học được lưu thành code tái dùng được. Gần với ý "bài học thành luật máy".
- DSPy (Khattab và cộng sự, 2023): tối ưu prompt theo một thước đo cố định. Cần nhiều dữ liệu hơn công ty đang có, nên G15 chưa dùng cách này.
- Darwin Gödel Machine (Sakana AI, 2025): agent tự sửa code của mình trong sandbox, có lưu trữ các phiên bản. Có ghi nhận agent lách thước đo (mục 8).

Các mô tả trên viết theo hiểu biết sẵn có, chưa tra lại nguồn lúc viết spec.
