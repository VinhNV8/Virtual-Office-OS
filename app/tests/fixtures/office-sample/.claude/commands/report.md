---
description: Viết báo cáo ngày vào reports/daily/
argument-hint: (để trống = hôm nay)
---
Viết báo cáo ngày cho CEO. Ngày báo cáo: **$ARGUMENTS** (để trống thì dùng hôm nay, lấy bằng `date "+%Y-%m-%d"`).

1. Đọc `CLAUDE.md`. Chỉ đọc file, **chỉ được ghi đúng 1 file** `reports/daily/<ngày>.md` (đã có thì ghi đè).
2. Thu thập từ frontmatter và Log của mọi `projects/*/project.md`, `projects/*/tasks/T-*.md`, `inbox/REQ-*.md`, `runs/` (nếu có).
3. Viết theo đúng khung dưới đây. **Chỉ dùng số đếm được từ file, không ước đoán.** Mục nào không có dữ liệu thì ghi "Không có".

```
# Báo cáo ngày <ngày>

## Cần CEO xử lý
- (REQ awaiting_approval, task blocked kèm blocked_reason)

## Hôm nay
- Task xong: N (liệt kê ID · tên · người làm)
- Task bị trả lại: N
- Task mới tạo: N

## Dự án
| Dự án | Trạng thái | Xong/Tổng | Ghi chú |

## Hàng đợi
- Đang làm (doing): ...
- Chờ duyệt (review): ...
- Sắp làm (todo, đủ điều kiện): ...

## Token
- (Tổng từ runs/ của ngày. Chưa có runs/ thì ghi "Chưa đo: G1 chạy tay")
```
4. Trả lời cuối: đường dẫn file báo cáo + 1 câu nổi bật nhất.
