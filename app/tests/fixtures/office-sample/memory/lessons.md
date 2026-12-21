# Bài học

> Chỉ ghi thêm ở cuối file. Không sửa hay xoá mục cũ. Reviewer ghi khi trả lại task hoặc thấy điều đáng nhớ.
> Agent đọc 10 mục cuối, ưu tiên mục gắn đúng phòng ban của mình.
>
> Mẫu:
> ```
> ## LES-0001 · 2026-12-03 · [marketing]
> - Bối cảnh: T-0003, ...
> - Bài học: ...
> ```

## LES-0001 · 2026-12-03 · [marketing] [tất cả]
- Bối cảnh: T-0001 (RUN-20261203-141310). Lệnh đếm từ bị chặn (dùng `cd` + `|`), agent ước lượng "khoảng 450 từ" nhưng vẫn đánh [x] tiêu chí 300–600 từ.
- Bài học: Tiêu chí chưa kiểm chứng được bằng công cụ thì không đánh [x]. Đếm từ bằng `wc -w <file>`, 1 lệnh đơn, không `cd`/`|`/`&&`. (Đã thêm vào CLAUDE.md mục 7, cho phép `wc`, `grep`.)

## LES-0002 · 2026-12-03 · [marketing]
- Bối cảnh: T-0001 (RUN-20261203-141455). Dàn ý có 4 mục nhưng thân bài thiếu mục "## Liên hệ"; Log vẫn ghi "đủ 4 mục `##`" và đánh [x].
- Bài học: Trước khi chuyển review, chạy `grep -n "^## " <file>` và so từng tiêu đề bắt buộc với kết quả. Không đánh [x] dựa theo dàn ý, chỉ dựa theo thân bài thật.
