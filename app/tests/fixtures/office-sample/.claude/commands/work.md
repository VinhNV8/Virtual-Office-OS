---
description: Nhân viên phụ trách thực hiện một task
argument-hint: T-0001
---
Việc cần làm: task **$ARGUMENTS**.

1. Đọc `CLAUDE.md`. Tìm file task bằng Glob `projects/*/tasks/$ARGUMENTS.md`.
2. Xem trạng thái task:
   - `doing`: hệ thống đã giao việc cho bạn, làm tiếp bước 3.
   - `todo`: đóng vai **dispatcher** trước. Kiểm tra (a) mọi task trong `depends_on` đã `done`, (b) `project.md` của dự án có `status: active`.
     Đạt cả hai thì đổi sang `status: doing` và thêm Log `[dispatcher] Giao cho <owner>`. Không đạt thì không sửa gì, trả lời lý do rồi dừng.
   - Trạng thái khác: không sửa gì, trả lời 1 câu nêu lý do rồi dừng.
3. Bạn là nhân viên có vai trò bằng trường `owner` của task. Đọc `agents/<owner>.md` và làm đúng theo đó.
4. Thêm Log `[<owner>] Bắt đầu` rồi thực hiện task.
5. Kết thúc đúng mục "Khi xong" trong `agents/<owner>.md`.
