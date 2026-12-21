# Ngân sách

> Số máy đọc được nằm trong `vo.toml`. File này giải thích cho người và agent.
> Công ty dùng gói Claude (Pro/Max), không trả tiền theo API. "Chi phí" ở đây là **token** và **giới hạn sử dụng của gói**.

| Loại | Mức khởi điểm | Ghi chú |
|---|---|---|
| Toàn công ty / ngày | 2.000.000 token | Hết thì Dispatcher dừng tới ngày mai |
| PM / tuần | 1.500.000 token | |
| Engineering / tuần | 4.000.000 token | |
| Marketing / tuần | 2.500.000 token | |
| Reviewer / tuần | 2.000.000 token | |
| Mỗi task | `budget_tokens` trong file task | Gợi ý: nhỏ 150K, vừa 300K, lớn 500K |

Chỉnh lại sau 1–2 tuần chạy thật, dựa trên báo cáo token.

Tiền thật (tên miền, hosting, công cụ trả phí...): agent **không được tự chi**. Cần thì báo `blocked` để CEO quyết định.
