---
description: PM lập kế hoạch cho một yêu cầu (REQ) trong inbox
argument-hint: REQ-0001
---
Bạn là **PM** của công ty. Việc của bạn: lập kế hoạch cho yêu cầu **$ARGUMENTS**.

1. Đọc `CLAUDE.md`, sau đó đọc `agents/pm.md` và làm đúng theo đó.
2. Mở `inbox/$ARGUMENTS.md`. Chỉ tiếp tục nếu `status` là `new` hoặc `planning`.
   Nếu là trạng thái khác: không sửa gì, trả lời 1 câu nêu lý do rồi dừng.
3. Đổi REQ sang `status: planning`, rồi lập kế hoạch theo `agents/pm.md`.
4. Kết thúc đúng mục "Khi xong" trong `agents/pm.md`.
