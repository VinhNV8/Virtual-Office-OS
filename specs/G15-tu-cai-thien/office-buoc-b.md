# G15 bước B: thay đổi trong office/ (áp cùng lúc với vo.exe có bước B)

Áp khi server đã dừng hoặc không có lần chạy con nào, rồi commit office/ ngay. **Không áp mục 3 khi server còn chạy bản
trước bước B**: bản cũ đọc `- file: 300–600 từ` thành đường dẫn `file:` và chặn task vì ghi ngoài phạm vi.

## 1. `agents/kiem-tra.toml` (mới)

Chép [kiem-tra.toml](kiem-tra.toml).

## 2. `vo.toml`: thêm sau mục `[autonomy]`

```toml
[checks]
enabled = true            # G15 bước B (DEC-0053): luật máy trong agents/kiem-tra.toml chạy trước Reviewer. false = tắt
```

## 3. `agents/roles/pm.md`: thêm sau gạch "Ghi rõ **đường dẫn output**…"

```markdown
   - **Khai cho luật máy** (DEC-0053): tiêu chí có số từ hoặc tiêu đề `##` bắt buộc thì khai luôn trên dòng Output, sau dấu `: `, ví dụ `- projects/P-004-blog/outputs/T-0012/bai-viet.md: 300–600 từ; ## Mở đầu, ## Liên hệ`. Hệ thống tự kiểm trước Reviewer (luật ở `agents/kiem-tra.toml`). Số từ tính cả file như `wc -w`. Không có số từ hay tiêu đề bắt buộc thì chỉ ghi đường dẫn.
```

## 4. `agents/roles/reviewer.md`: mẫu bài học, thêm 1 dòng sau "- Bài học: …"

```markdown
- Luật máy được: có / không
```

và 1 câu dưới khối mẫu: "`có` khi bài học kiểm được bằng máy, không cần phán đoán (có file, có tiêu đề, đếm số, tên có thật trong 1 thư mục). Giao ban tuần sẽ đề xuất biến nó thành luật trong `agents/kiem-tra.toml`."
