# G15 bước C · Bản nháp sửa `office/` lúc triển khai

Áp **sau khi** server đã chạy bản có bước C (main sau merge nhánh `g15-c-sua-prompt`), kiểm server không có lần chạy agent con, rồi commit office 1 lần: `ceo: G15 bước C, sửa prompt có kiểm soát (de-xuat.md, lessons.md; DEC-0054)`.

## 1. `agents/de-xuat.md`: thêm mục trước `## Không được`

~~~~markdown
## Sửa prompt và luật máy (chỉ task giao ban)
Thấy **≥ 2 task bị trả lại cùng 1 nguyên nhân** của 1 vai trò (dòng `[reviewer] Trả lại`, `[dispatcher] Test đỏ`, `[system] Kiểm tra máy: trả lại`) thì được đề xuất sửa hồ sơ vai trò đó, hoặc đề xuất 1 luật máy.

````markdown
### Thêm bước kiểm tiêu đề vào Cách làm của writer
- Loại: sửa prompt
- File: agents/roles/writer.md
- Lý do: T-00xx và T-00yy cùng bị trả lại vì thiếu mục bắt buộc (LES-0002)
- Kết quả mong muốn: writer không còn bị trả lại vì thiếu mục
- KPI: đạt ngay lần đầu của writer, 5 việc tiếp theo

#### Tìm
```text
<đoạn nguyên văn đang có trong file, xuất hiện đúng 1 lần>
```

#### Thay bằng
```text
<đoạn mới>
```
````

- **File**: chỉ `agents/roles/<vai trò>.md` hoặc `agents/depts/<phòng>.md`. Không bao giờ `reviewer.md`, file này, `agents/kiem-tra.toml`, `CLAUDE.md`, `AGENTS.md`, `vo.toml`.
- **Tìm**: chép nguyên văn từ file (đúng từng dấu cách, xuống dòng). Ngắn nhất có thể mà vẫn chỉ có 1 chỗ trong file.
- **Lý do**: dẫn ít nhất 2 mã task đã bị trả lại, và mã bài học `LES-…` nếu có (bài học đó được đánh dấu đã chuyển khi CEO duyệt).
- `Loại: luật máy`: không cần File / Tìm / Thay bằng. Lý do ghi luật kiểm cái gì (có file, có tiêu đề, số từ) và dẫn ≥ 2 task bị trả lại. CEO thêm luật vào `agents/kiem-tra.toml`.
- Không cần `Token`: hệ thống áp bản sửa, không tốn lượt chạy.
- Mỗi file chỉ 1 bản sửa đang chờ hoặc đang đo. CEO duyệt thì hệ thống áp ngay, rồi đo 5 việc xong tiếp theo của vai trò đó.
~~~~

## 2. `memory/lessons.md`: đánh dấu 3 bài học đã thành luật máy (bước B)

Thêm 1 dòng vào cuối từng mục (file vẫn chỉ ghi thêm, không sửa dòng cũ):

| Mục | Dòng thêm |
|---|---|
| `## LES-0001` | `- Đã chuyển: K-003` |
| `## LES-0002` | `- Đã chuyển: K-002` |
| `## LES-0007` | `- Đã chuyển: K-001` |

Hệ quả: mục "Bài học còn hiệu lực" trong hồ sơ `/work` không nhắc lại 3 bài này (luật máy đã kiểm). LES-0001 gắn `[tất cả]`, nên trước khi đánh dấu, mọi vai trò đều nhận bài này.

## 3. Không sửa lúc này

- Dòng "10 mục cuối của `memory/lessons.md`…" trong `agents/roles/*.md`: giữ. Mục "Bài học còn hiệu lực" là phần thêm, agent vẫn đọc được cả file. Đổi dòng này là 1 đề xuất `sửa prompt` tốt để thử cơ chế mới, nhưng chỉ sau khi có ≥ 2 task bị trả lại vì bỏ sót bài học.
- `vo.toml`: không cần mục mới. Gợi ý đổi model dùng `[autonomy]` (giờ giao ban) và `model` sẵn có của từng vai trò.
