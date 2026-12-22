# Đội ngũ theo chuỗi: thêm CTO, Tester và chuỗi bàn giao kiểu ChatDev

> Trạng thái: **CEO đã duyệt** (22/12/2026): G13, đồng ý mọi đề xuất Q1–Q8 (DEC-0043, DEC-0044, DEC-0045). **A1, A2, A3 xong** (mục 10). A3: chuỗi chạy đúng, coder qua ngay lần đầu, chi phí phần chuỗi vượt ước tính 75%.
> Nguồn ý tưởng: hình "Agentic Design Patterns: Multi-Agent Collaboration" (ChatDev, Qian và cộng sự, 2023).
> Nối tiếp [doi-nhan-su-ai-3-mang.md](doi-nhan-su-ai-3-mang.md) (vai trò × phòng ban, DEC-0021) và [G9](G9-trao-doi-giua-nhan-vien.md) (phòng dự án).
> Bản nháp 2 vai trò mới: [G13-doi-ngu/cto.md](G13-doi-ngu/cto.md), [G13-doi-ngu/tester.md](G13-doi-ngu/tester.md). Đã chép vào `office/agents/roles/` ở A1: từ đây sửa bản trong `office/`, bản trong `specs/` chỉ để lưu lại.
> Khi duyệt: ghi các quyết định ở mục 9 vào `office/memory/decisions.md` (số DEC tiếp theo: DEC-0043), thêm mục vào PLAN.md.

---

## 1. Ý chính

ChatDev chia việc làm phần mềm thành **4 bước** (Thiết kế → Code → Kiểm thử → Tài liệu). Mỗi bước gồm vài **cặp**: 1 người chỉ đạo, 1 người làm. Mỗi cặp nhận 1 thứ, trả ra 1 thứ cho cặp sau (`{task}` → `{modality}` → `{language}` → `{code}` → … → `{manual}`).

Văn phòng hiện tại **đã có phần lớn**. Thiếu đúng 3 thứ:

| # | ChatDev có | Văn phòng hiện tại | Đề xuất |
|---|---|---|---|
| 1 | **CTO** chọn ngôn ngữ, cấu trúc, chỉ đạo người code | Không ai quyết kỹ thuật. `product` không được chọn giải pháp, `coder` tự quyết khi đang code | **+1 vai trò `cto`**: viết thiết kế kỹ thuật giữa spec và code |
| 2 | **Tester** tách riêng với Reviewer | `reviewer` (Opus) làm cả soát code lẫn QA | **+1 vai trò `tester`**: viết ca kiểm thử từ spec, **trước khi** code |
| 3 | **Cặp trao đổi nhiều lượt** tới khi chốt | Mỗi task 1 lần chạy. Hỏi qua phòng dự án (G9) được, nhưng không có vòng "chỉ đạo → sửa → chốt" trước khi tới Reviewer | **Để sau** (bước C): đo kết quả của #1 và #2 trước |

**Không làm:** nhân vật pixel như trong hình. G10 đã chốt "không sprite, không avatar động" (G10 mục 1). 2 vai trò mới chỉ cần nhãn và màu như các vai trò khác.

**Không thêm CEO, CPO AI:** CEO là anh. CPO là `product` đang có. Thêm 2 vai trò này chỉ tăng số prompt phải bảo trì, không thêm kỹ năng.

## 2. Bản đồ: hình ChatDev → văn phòng

| Bước ChatDev | Cặp trong hình (chỉ đạo ↔ làm) | Thứ trả ra | Trong văn phòng | Trạng thái |
|---|---|---|---|---|
| Thiết kế | CEO ↔ CPO | `{modality}`: làm sản phẩm dạng gì | CEO viết REQ → `pm` lập kế hoạch → `product × software` viết spec → ⛳ CEO duyệt | ✅ có |
| Thiết kế | CEO ↔ CTO | `{language}`: ngôn ngữ, cấu trúc | `cto × software`: thiết kế kỹ thuật | 🆕 |
| Code | CTO ↔ Programmer | `{code}` | `coder × software`. Hỏi CTO qua phòng dự án: `@T-<task cto>` (G9 đã có) | ✅ có |
| Code | Programmer ↔ Designer | `{code}` (giao diện) | `designer × software`: mẫu giao diện HTML/CSS. Phòng `software` cho bối cảnh, không cần vai trò mới | ✅ có, cần thêm 1 dòng trong hồ sơ `designer` |
| Kiểm thử | Programmer ↔ Reviewer | `{code}` | `reviewer` chấm task `coder`, trả lại tối đa 2 lần (`max_attempts = 2`) | ✅ có |
| Kiểm thử | Programmer ↔ Tester | `{code}` | `tester × software`: ca kiểm thử viết trước. Coder phải qua hết. Chạy test thật khi có B6 | 🆕 |
| Tài liệu | CTO ↔ Programmer | `{spec}` | Thiết kế của `cto` + `README.md` của `coder` | 🆕 (qua `cto`) |
| Tài liệu | CEO ↔ CPO | `{manual}` | `writer × software`: release notes + bài giới thiệu | ✅ có |

## 3. Chuỗi khối Phần mềm sau khi đổi

Thay mục "Phần mềm" trong `office/knowledge/playbooks.md`:

```
REQ (CEO)
 └─ pm: lập kế hoạch
     └─ 1. product × software: spec (US-xx, edge case, câu hỏi mở)
         └─ ⛳ CEO duyệt spec
             └─ 2. cto × software: thiết kế kỹ thuật (stack, file, dữ liệu, chia việc theo US)
                 ├─ 3a. tester × software: ca kiểm thử TC-xx cho từng US-xx      (song song)
                 ├─ 3b. designer × software: mẫu giao diện (chỉ khi có màn hình) (song song)
                 └─ 4. coder × software: code, depends_on [2, 3a, 3b]
                     └─ reviewer: chấm theo AC + TC-xx của tester + Tiêu chí duyệt phòng software
                         └─ ⛳ CEO chép sang repo, merge
                             └─ 5. writer × software: release notes, bài giới thiệu
```

**Tính năng nhỏ** (1–2 user story, không đổi cấu trúc): bỏ bước 2 và 3a, đi như cũ `product → coder`. PM quyết theo số story, ghi lý do trong `project.md` (Q5).

**Vì sao Tester viết test trước khi code, không phải sau:**
- Hiện chưa ai chạy được code: `Bash` chỉ có `date`, `wc`, `grep`. Không gian repo thật là B6 (G11 mục 3.5), chưa làm. Tester đứng sau coder lúc này chỉ đọc code và đoán: trùng việc Reviewer.
- Đứng trước, tester đọc spec và thiết kế, viết ca kiểm thử **độc lập với người code**. Coder biết trước "thế nào là xong". Reviewer chấm theo danh sách TC-xx có sẵn, không tự nghĩ ra.
- Khi có B6: chính các ca kiểm thử này chạy được thật (bước B).

## 4. Hai vai trò mới

Bản đầy đủ ở thư mục [G13-doi-ngu/](G13-doi-ngu/). Tóm tắt:

| | `cto` | `tester` |
|---|---|---|
| Làm ra | `thiet-ke.md`: stack lấy từ `knowledge/repos.md`, danh sách file, định dạng dữ liệu, hàm/điểm nối chính, chia việc theo US-xx, rủi ro kỹ thuật | `kiem-thu.md`: ca TC-xx cho từng US-xx (bước, dữ liệu vào, kết quả mong đợi), có thể kèm `tests.html` tự chạy kiểm tra trong trình duyệt |
| Không được | Viết code sản phẩm (chỉ ví dụ ngắn), thêm thư viện/dịch vụ ngoài mà spec không cần, sửa spec | Viết code sản phẩm, sửa spec hay thiết kế, thêm yêu cầu mới ngoài spec |
| Gặp chỗ mơ hồ | Hỏi `@pm` hoặc `@ceo` trong phòng dự án | Hỏi `@T-<task cto>` hoặc `@pm` |
| Model | `sonnet` (Q3) | `sonnet` |
| Ghi | `<outputs>`, `<task>` (như vai trò thực thi khác) | `<outputs>`, `<task>` |
| Ngân sách tuần gợi ý | 800K | 1M |
| Ngân sách 1 task gợi ý | 300K | 300K |

Thêm vào hồ sơ có sẵn:
- `coder.md`, mục "Cách làm": có task `cto` trong `depends_on` thì theo thiết kế. Có task `tester` thì đi qua từng TC-xx, ghi kết quả từng TC trong Bàn giao. Muốn lệch thiết kế thì hỏi `@T-<task cto>` trước, không tự đổi.
- `reviewer.md`, mục "Đọc trước khi làm": task `coder` có task `tester` trong `depends_on` thì đọc `kiem-thu.md`, chấm thêm "mọi TC-xx có kết quả ghi trong Bàn giao". Không tự thêm ca kiểm thử mới để trả lại.
- `designer.md`: thêm dòng "Với phòng `software`: mẫu giao diện HTML/CSS tĩnh cho từng màn hình trong spec, không có logic".
- `pm.md`: thêm `cto`, `tester` vào danh sách `owner` hợp lệ và bảng "Chọn `owner`".

## 5. Chi phí (ước tính, cần đo)

Theo số liệu nền G11 (48 lần chạy, 22/12/2026): 1 lần chạy `sonnet` khoảng 25–30K token mới, quy đổi khoảng \$0,15–0,20. 1 lần chạy `reviewer` (Opus) khoảng \$0,30 và đang chiếm **58,5%** tổng chi phí.

| | Trước | Sau (tính năng lớn) |
|---|---|---|
| Số lần chạy tối thiểu | 7: pm, product, coder, writer + 3 lần reviewer chấm 3 task đó | 11: thêm cto, tester + 2 lần reviewer chấm 2 task đó |
| Chi phí thêm mỗi tính năng | — | khoảng **+\$1,0** (2 sonnet + 2 Opus) |
| Ngân sách gợi ý 1 tính năng | 1,0–1,5M token | 1,5–2,0M token |

Chi phí này chỉ đáng nếu **coder bị trả lại ít hơn**. Một lần trả lại = thêm 1 coder + 1 Opus ≈ \$0,5. Cách đo ở mục 7, bước A3. [CẦN ĐO: tỉ lệ task `coder` bị trả lại hiện nay. Mới có 5 lần chạy `coder`, chưa đủ để kết luận.]

Giảm chi phí chấm (Q6): task `cto` và `tester` cho Reviewer chạy `sonnet` thay vì Opus. Cần Rust cho phép chọn model reviewer theo `owner` của task. Nếu G11 đã có cấu hình tương tự thì dùng lại.

## 6. Việc cần sửa để bật vai trò

| Chỗ | Sửa gì |
|---|---|
| `office/agents/roles/cto.md`, `tester.md` | Chép từ bản nháp |
| `office/vo.toml` | Thêm `[agents.cto]`, `[agents.tester]` (mẫu ở mục 6.1) |
| `office/CLAUDE.md` dòng 58 | Thêm `cto`, `tester` vào danh sách vai trò |
| `office/agents/roles/pm.md`, `coder.md`, `reviewer.md`, `designer.md` | Như mục 4 |
| `office/knowledge/playbooks.md` | Chuỗi Phần mềm mới (mục 3) |
| `app/src/web/fmt.rs` (`fn agent`) | Nhãn, màu: `cto` → "CTO", `tester` → "Tester" |
| `app/src/standup.rs:103`, `app/src/web/pages.rs:110` | Thêm vào mảng thứ tự vai trò. `grep` thêm mọi chỗ liệt kê cứng tên vai trò (`office_view.rs`, `report.rs`) |
| `app/tests/fixtures/office-sample/` | Không bắt buộc. Thêm 1 vai trò mẫu nếu test cần |

### 6.1 Mẫu `vo.toml`

```toml
# --- Đội theo chuỗi (DEC-00xx): 2 vai trò mới ---
[agents.cto]              # thiết kế kỹ thuật giữa spec và code
enabled = true
model = "sonnet"
weekly_tokens = 800_000
allowed_tools = ["Read", "Glob", "Grep", "Write", "Edit", "Bash(date:*)", "Bash(wc:*)", "Bash(grep:*)"]
write = ["<outputs>", "<task>"]

[agents.tester]           # ca kiểm thử viết trước khi code. Chạy test thật: khi có B6
enabled = true
model = "sonnet"
weekly_tokens = 1_000_000
allowed_tools = ["Read", "Glob", "Grep", "Write", "Edit", "Bash(date:*)", "Bash(wc:*)", "Bash(grep:*)"]
write = ["<outputs>", "<task>"]
```

## 7. Các bước

| Bước | Việc | Cần Rust | Xong khi |
|---|---|---|---|
| **A0** | Spec này + bản nháp 2 vai trò | Không | ✅ 22/12/2026 |
| **A1** | Bật vai trò: mục 6 | Ít (nhãn, màu, thứ tự) | ✅ 22/12/2026. `cargo test` xanh, `vo validate` trên `office/` thật không lỗi mới, trang Nhân viên hiện 2 vai trò mới |
| **A2** | Sửa playbook và 4 hồ sơ vai trò (mục 3, 4) | Không | ✅ phần sửa file 22/12/2026. Kiểm PM lập kế hoạch ra đúng chuỗi, đúng `depends_on`: gộp vào A3 (cần 1 lần chạy PM thật) |
| **A3** | Chạy thật 1 tính năng ≥ 3 user story | Không | Có số: token, số lần coder bị trả lại, số TC-xx coder đánh trượt rồi tự sửa. CEO đánh giá thiết kế `cto` có dùng được không |
| **B** | Sau B6: tester chạy test thật, vòng tester → coder | Có (B6) | Tester ghi kết quả chạy thật cho từng TC-xx |
| **C** | Tuỳ kết quả A3: cặp nhiều lượt (mục 8) | Có | Spec riêng |

## 8. Bước C (phác thảo, chưa làm): cặp chỉ đạo ↔ làm nhiều lượt

Đúng nghĩa "Chat Chain" trong hình. Chỉ làm nếu A3 cho thấy coder vẫn hay bị Reviewer trả lại vì **lệch thiết kế** (không phải vì lỗi nhỏ).

- Task có thêm trường `pair: cto`.
- Coder chuyển `review` → Dispatcher **chưa gọi Reviewer**, mà xếp 1 lượt cho `cto` (sonnet). CTO ghi mục `## Chỉ đạo` rồi chọn: `chốt` (đi tiếp tới Reviewer) hoặc `sửa` (về `todo`, **không** tăng `attempts`).
- Tối đa `pair_rounds = 2` lượt `sửa`, rồi bắt buộc tới Reviewer.
- Tốn thêm 1–2 lần chạy sonnet mỗi task, đổi lấy ít lần chạy Opus hơn.
- Khác G9 "họp có chủ trì" (G9 mục 16): đây là 2 người, gắn với 1 task, trả ra sản phẩm sửa. Họp là nhiều người, trả ra quyết định.

## 9. Câu hỏi CEO cần chốt

| # | Câu hỏi | Đề xuất |
|---|---|---|
| Q1 | Tên vai trò | `cto` và `tester` (giống hình, dễ nhớ). Phương án khác: `architect`, `qa` |
| Q2 | Tester viết test trước hay sau khi code | **Trước**, cho tới khi có B6. Có B6 thì thêm lượt chạy test sau code (bước B) |
| Q3 | Model của `cto` | `sonnet`. Chỉ lên `opus` nếu A3 cho thấy thiết kế hay sai |
| Q4 | Làm bước C (cặp nhiều lượt) không | Để sau A3 |
| Q5 | Chuỗi đầy đủ áp dụng khi nào | Tính năng ≥ 3 user story hoặc có đổi cấu trúc dữ liệu. Nhỏ hơn đi như cũ |
| Q6 | Reviewer chấm task `cto`, `tester` bằng model nào | `sonnet` nếu làm được rẻ. Không thì vẫn Opus trong A3, đo rồi tính |
| Q7 | Ngân sách tuần | `cto` 800K, `tester` 1M. Cộng vào ngân sách phòng `software` |
| Q8 | Có thêm vai trò CEO/CPO AI không | Không. CEO là anh, CPO là `product` |

---

## 10. Kết quả

### 10.1 A1–A2 (22/12/2026)
Xem PLAN.md mục G13. Commit repo gốc 4488dd5, `office/` 85ff933 (DEC-0043..0045). `cargo test` 196 đạt, `vo validate` 0 lỗi.

### 10.2 A3: chạy thật "Máy tính chi phí nhân viên AI" (22/12/2026, 12:26–12:45)
2 REQ, theo đúng điểm ⛳ của playbook:
- **REQ-0010 → P-011:** 1 task `product` (T-0025, spec 3 US, 12 edge case).
- **REQ-0011 → P-012:** T-0026 `cto` → T-0027 `tester` ∥ T-0028 `designer` → T-0029 `coder`.

**PM lập kế hoạch đúng cả 2 lần.** Dừng ở ⛳, có mục "Lý do chọn chuỗi", `depends_on` đúng, `tester` và `designer` chạy cùng lúc (cùng 12:35).

| Task | Vai trò | Lần làm | Kết quả |
|---|---|---|---|
| T-0025 | product | 1 | Duyệt ngay |
| T-0026 | cto | 1 | Duyệt ngay |
| T-0027 | tester | 1 | Duyệt ngay. 27 ca TC (17 tự động, 18 kiểm tay, có ca vừa tự động vừa tay) |
| T-0028 | designer | 2 | Bị trả lại 1 lần: thiếu `README.md` (Tiêu chí duyệt chung của `designer`) |
| T-0029 | coder | 1 | **Duyệt ngay, 0 lần trả lại** |

**Kiểm thử thật:** coder và Reviewer đều không chạy được trình duyệt, nên trong Bàn giao cả 27 ca đều ghi "chưa kiểm được". Sau đó mở `tests.html` bằng Edge chế độ không giao diện: **đạt 17/17 ca tự động**. Kết quả mong đợi trong `tests.html` (coder chép) khớp `kiem-thu.md` (tester viết), đã đối chiếu các con số chính (849.000 / 2.916.000 / 3.833.000 / 3.676.170 / 41.500). 18 ca kiểm tay chưa ai thử.

**Token và chi phí** (từ `runs/2026-12/RUN-*.json`, 14 lần chạy):

| Nhóm | Lần chạy | Token mới | Chi phí quy đổi |
|---|---:|---:|---:|
| PM (2 lần lập kế hoạch + 1 lần bị hoàn tác nhầm do CEO sửa file) | 3 | 103.807 | \$0,56 |
| product + cto + tester + designer + coder | 6 | 350.761 | \$2,12 |
| Reviewer (Opus) | 6 | 284.552 | **\$3,04 (55%)** |
| **Tổng** | 14 | **699.114** | **\$5,50** |

- **Phần chuỗi mới thêm vào** (`cto`, `tester` và 2 lần Reviewer chấm 2 task đó): \$1,75. Ước tính ở mục 5 là khoảng \$1,0, tức **vượt 75%**. Lần chạy `tester` tốn nhất (188 giây, 32K token đầu ra, \$0,64), gần bằng `coder` (\$0,68).
- Lần trả lại `designer`: \$0,38. Lần chạy PM bị hoàn tác nhầm: \$0,12. Cả 2 không phải chi phí của chuỗi.
- Token mới của P-012 là 555K, dưới ngân sách dự án 1,4M. Cả tính năng 699K, dưới ngân sách gợi ý 1,5–2,0M của playbook.
- Thời gian chờ thực tế: spec 4 phút; giai đoạn 2 khoảng 14 phút từ lúc giao tới lúc Reviewer duyệt coder.

### 10.3 Nhận xét
1. **Chuỗi chạy được, không cần sửa Rust.** Cả 5 task code đi đúng thứ tự, coder qua ngay lần đầu, tests đạt hết khi chạy thật.
2. **Chưa chứng minh được chuỗi làm giảm số lần trả lại coder:** không có lần chạy đối chứng (cùng tính năng, không có `cto`/`tester`). Ở lần chạy này, Reviewer dùng thẳng `thiet-ke.md` và danh sách TC để chấm, đối chiếu từng tên hàm và từng con số. Bản chấm cụ thể hơn các lần chấm coder trước đây.
3. **Điểm yếu lớn nhất: không ai trong văn phòng chạy được test.** Giá trị của `tester` chỉ thành thật khi có người chạy `tests.html`. Đề xuất: đưa việc chạy `tests.html` bằng trình duyệt không giao diện vào bước B, có thể làm trước B6 vì không cần repo thật.
4. **Chỗ hở ở A2 (lỗi của bản sửa hồ sơ `designer`):** mẫu giao diện cho phòng `software` vẫn bị chấm theo Tiêu chí duyệt viết cho ảnh mạng xã hội, gồm cả bắt buộc `README.md`, mà PM không ghi `README.md` vào Output. Sửa: ghi rõ trong `designer.md` là phòng `software` vẫn cần `README.md`, và PM thêm `README.md` vào Output task `designer`.
5. **`tests.html` nằm trong Output của coder**, vì tester không được ghi vào thư mục của coder. Lần này coder chép đúng, nhưng Reviewer chỉ đếm số ca, không đối chiếu kết quả mong đợi. Sửa: thêm vào `reviewer.md` mục 7 câu "đối chiếu kết quả mong đợi trong `tests.html` với `kiem-thu.md`".
6. **PM phải chia task coder trước khi `cto` viết "Chia việc".** Lần này không sao, vì REQ ghi sẵn 1 task coder. Tính năng lớn hơn sẽ vướng. Hướng sửa: `cto` gửi `de_xuat_task` cho `@pm` khi cần tách thêm task coder.
7. Reviewer của T-0029 tìm thấy 2 lỗi nhỏ: câu báo "đã cắt tên" bị câu "Đã lưu" ghi đè; `weeksPerMonth` đọc từ localStorage không bị giới hạn ≤ 5. Nên giao task sửa trước khi đưa trang cho người dùng thử.
8. **Chi phí:** Reviewer vẫn chiếm 55% (số liệu nền G11: 58,5%). Nếu cho Reviewer chấm `cto`/`tester` bằng `sonnet` (Q6), ước tính bớt khoảng \$0,6 mỗi tính năng: [CẦN ĐO].
