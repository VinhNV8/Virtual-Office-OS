Thiết kế MVP AI Sales Agent cho startup dưới 500 triệu

Tôi đề xuất xây dựng AI Sales Agent v1.0 dành cho trung tâm tiếng Anh, đúng với thị trường ngách chúng ta đã chọn. Mục tiêu không phải tạo một chatbot trả lời tự động, mà là một nhân viên tư vấn tuyển sinh AI có thể tiếp nhận khách hàng, tư vấn, thu thập thông tin và chuyển cơ hội bán hàng cho nhân viên thật.

Mục tiêu MVP: Có bản demo trong 14 ngày, triển khai thử nghiệm trong 30 ngày và hướng tới 2 khách hàng trả phí đầu tiên.

1. Sản phẩm sẽ trông như thế nào?

Tên tạm thời: SalesPilot AI

Hệ thống gồm ba phần:

AI Chat Widget: Giao diện trò chuyện cho học viên trên website trung tâm.
AI Sales Engine: Bộ xử lý hội thoại, tìm kiếm thông tin khóa học và quản lý khách hàng tiềm năng.
Sales Dashboard: Nơi nhân viên quản lý hội thoại, khách hàng và lịch học thử.
Luồng hoạt động

Khách truy cập website → AI tư vấn → Thu thập nhu cầu → Đề xuất khóa học → Xin thông tin liên hệ → Tạo lead → Nhân viên tư vấn tiếp nhận.

Ví dụ hội thoại:

Khách hàng: Tôi muốn học IELTS, mục tiêu 6.5.

AI: Bạn đã từng thi IELTS hoặc làm bài kiểm tra trình độ chưa?

Khách hàng: Tôi đang khoảng 4.5.

AI: Trung tâm có thể tư vấn lộ trình phù hợp sau khi đánh giá trình độ. Bạn muốn đăng ký kiểm tra đầu vào không?

Khách hàng: Có.

AI: Bạn có thể để lại tên và số điện thoại để tư vấn viên liên hệ sắp xếp lịch nhé.

AI không tự cam kết điểm số, học phí hay lịch học nếu chưa có dữ liệu xác thực.

2. Sáu tính năng bắt buộc của MVP
Tính năng	Mô tả	Ưu tiên
AI Chat	Tư vấn bằng tiếng Việt	P0
Knowledge Base	Đọc thông tin khóa học, học phí, FAQ	P0
Lead Capture	Thu thập tên, SĐT, nhu cầu	P0
Lead Dashboard	Quản lý khách hàng tiềm năng	P0
Human Handoff	Chuyển hội thoại cho nhân viên	P0
Analytics	Thống kê hội thoại và lead	P1

Không xây dựng ở phiên bản đầu:

Voice AI.
AI tự gọi điện.
Hệ thống đa Agent phức tạp.
CRM đầy đủ.
Tự động chạy quảng cáo.
Marketplace.
Tự động gửi tin nhắn hàng loạt.

Những chức năng này làm tăng chi phí và thời gian trước khi chứng minh được khách hàng sẵn sàng trả tiền.

3. Kiến trúc kỹ thuật đề xuất

Tôi chọn kiến trúc modular monolith, tức là một backend được chia thành các module rõ ràng. Cách này giúp MVP dễ phát triển, vận hành và sửa lỗi.

Thành phần	Công nghệ đề xuất
Frontend Dashboard	Next.js
Chat Widget	React
Backend API	FastAPI (Python)
Database	PostgreSQL
Vector Search	pgvector
AI Model	API mô hình ngôn ngữ
Automation	n8n, nếu cần
Hosting	Cloud VPS hoặc dịch vụ managed
Monitoring	Logs và error tracking

Đây là lựa chọn thiết kế, chưa phải yêu cầu bắt buộc. Đội ngũ có kinh nghiệm TypeScript có thể dùng Next.js cùng backend Node.js để giảm số công nghệ cần duy trì.

Các module backend

A. Conversation Service

Tạo phiên chat.
Lưu tin nhắn.
Quản lý trạng thái hội thoại.
Chuyển tiếp cho nhân viên.

B. AI Orchestrator

Nhận câu hỏi.
Xác định ý định khách hàng.
Truy xuất thông tin khóa học.
Tạo câu trả lời.
Gọi các công cụ nội bộ được cho phép.

C. Knowledge Service

Quản lý tài liệu.
Phân đoạn nội dung.
Tìm kiếm thông tin liên quan.
Theo dõi phiên bản dữ liệu.

D. Lead Service

Tạo và cập nhật lead.
Phát hiện lead trùng.
Phân loại nhu cầu.
Giao lead cho tư vấn viên.

E. Analytics Service

Tổng số hội thoại.
Số lead hợp lệ.
Tỷ lệ chuyển đổi từ chat sang lead.
Số lượt chuyển nhân viên.
4. Thiết kế cơ sở dữ liệu

MVP có thể bắt đầu với bảy bảng:

Bảng	Dữ liệu chính
tenants	Trung tâm sử dụng hệ thống
users	Tài khoản nhân viên
knowledge_items	Thông tin khóa học và FAQ
conversations	Phiên hội thoại
messages	Nội dung tin nhắn
leads	Khách hàng tiềm năng
agent_events	Lịch sử hành động AI
Bảng leads
CREATE TABLE leads (
    id UUID PRIMARY KEY,
    tenant_id UUID NOT NULL,
    conversation_id UUID,
    full_name VARCHAR(150),
    phone VARCHAR(30),
    course_interest VARCHAR(150),
    current_level VARCHAR(50),
    target_level VARCHAR(50),
    preferred_time VARCHAR(100),
    status VARCHAR(30) DEFAULT 'new',
    consent_to_contact BOOLEAN DEFAULT FALSE,
    created_at TIMESTAMPTZ DEFAULT NOW()
);


Trong triển khai thực tế, cần bổ sung khóa ngoại, chỉ mục, kiểm tra quyền truy cập theo tenant_id và chính sách lưu giữ dữ liệu.

5. Thiết kế AI Agent

Tôi đề xuất sử dụng một Agent với các công cụ được kiểm soát, thay vì hệ thống nhiều Agent ngay từ đầu.

Công cụ của Agent
Tool	Chức năng
search_courses	Tìm khóa học
get_course_details	Lấy học phí, lịch học
create_lead	Tạo khách hàng tiềm năng
update_lead	Cập nhật thông tin
request_handoff	Yêu cầu nhân viên tiếp nhận

AI không được tự thực thi các hành động ngoài danh sách cho phép.

Quy tắc hoạt động
Chỉ tư vấn dựa trên dữ liệu đã được trung tâm phê duyệt.
Không tự tạo học phí, khuyến mãi hoặc cam kết đầu ra.
Không hỏi quá nhiều thông tin trong một lượt.
Chỉ lưu thông tin liên hệ sau khi khách đồng ý.
Chuyển nhân viên khi khách yêu cầu hoặc AI không đủ thông tin.
Không để dữ liệu của trung tâm này xuất hiện trong hội thoại của trung tâm khác.
Ghi nhật ký các hành động quan trọng.
6. Giao diện Dashboard

Dashboard dành cho nhân viên tư vấn sẽ có bốn màn hình chính.

Màn hình 1: Tổng quan

Các chỉ số:

Tổng hội thoại.
Lead mới.
Lead cần xử lý.
Tỷ lệ chuyển đổi.
Hội thoại đang chờ nhân viên.
Màn hình 2: Inbox

Bố cục ba cột:

Bên trái: Danh sách hội thoại.
Ở giữa: Nội dung chat.
Bên phải: Thông tin khách hàng và nút tiếp nhận.
Màn hình 3: Leads

Danh sách khách hàng với các trạng thái:

New → Contacted → Qualified → Trial Booked → Enrolled

Màn hình 4: Knowledge Base

Quản trị viên có thể:

Thêm khóa học.
Cập nhật học phí.
Sửa FAQ.
Tạm ngừng thông tin hết hiệu lực.
7. Kế hoạch phát triển 30 ngày
Thời gian	Công việc	Kết quả
Ngày 1–3	Chốt yêu cầu, dữ liệu mẫu, thiết kế DB	Đặc tả MVP
Ngày 4–7	Backend chat, AI, knowledge base	AI trả lời được
Ngày 8–11	Chat widget, lead capture	Demo tư vấn
Ngày 12–14	Dashboard, human handoff	Bản demo hoàn chỉnh
Ngày 15–20	Kiểm thử, phân quyền, sửa lỗi	Bản pilot
Ngày 21–30	Triển khai tại trung tâm thử nghiệm	Dữ liệu sử dụng thực tế

Lộ trình 14 ngày cho demo khả thi hơn nếu có lập trình viên kinh nghiệm và giới hạn tích hợp ở website. Nếu phải tích hợp nhiều kênh nhắn tin, thời gian có thể tăng đáng kể.

8. Ngân sách MVP

Tôi đề xuất đặt trần ngân sách phát triển và thử nghiệm ở mức 80 triệu đồng.

Hạng mục	Dự toán
Backend và AI Agent	25 triệu
Frontend và Dashboard	20 triệu
Thiết kế UI/UX	5 triệu
Hạ tầng, API, công cụ	5 triệu
Kiểm thử và bảo mật cơ bản	10 triệu
Dự phòng	15 triệu
Tổng	80 triệu

Đây là dự toán để lập kế hoạch thuê ngoài hoặc sử dụng cộng tác viên, chưa phải báo giá nhà cung cấp.

Nếu founder trực tiếp lập trình, chi phí tiền mặt có thể giảm.

9. Tiêu chí đánh giá MVP

Sau 30 ngày pilot, tôi sẽ đánh giá theo các mục tiêu sau:

Chỉ số	Mục tiêu thử nghiệm
Câu trả lời đúng theo Knowledge Base	≥ 90%
Lead hợp lệ	≥ 80% lead được tạo
Thời gian phản hồi thông thường	< 5 giây
Hội thoại được lưu đầy đủ	≥ 99%
Khách hàng doanh nghiệp trả phí	≥ 2
Sự cố lộ dữ liệu giữa các tenant	0

Các ngưỡng này là mục tiêu thiết kế, không phải hiệu suất đã được chứng minh. Cần kiểm thử với bộ câu hỏi chuẩn và dữ liệu pilot.

10. Chiến lược bán MVP

Tôi sẽ bán sản phẩm dưới thông điệp:

SalesPilot AI: Trợ lý tư vấn tuyển sinh 24/7, giúp trung tâm không bỏ sót khách hàng và giảm công việc lặp lại cho đội ngũ tư vấn.

Gói pilot đề xuất
Phí triển khai: 3 triệu đồng.
Phí sử dụng: 2 triệu đồng/tháng.
Thời gian pilot: 30 ngày.
Giới hạn sử dụng rõ ràng.
Có nhân viên giám sát chất lượng.

Không nên cam kết tăng doanh thu khi chưa có dữ liệu thực tế.

Khuyến nghị cuối cùng

Phiên bản 1.0 chỉ cần làm thật tốt ba việc:

Tư vấn chính xác thông tin khóa học.
Thu thập và quản lý lead có sự đồng ý của khách.
Chuyển lead cho nhân viên đúng thời điểm.

Nếu ba chức năng này tạo ra giá trị, chúng ta mới mở rộng sang tự động đặt lịch, chăm sóc lại và tích hợp đa kênh.

Bước tiếp theo tôi đề xuất: Thiết kế bộ wireframe cho 4 màn hình Dashboard và Chat Widget, đủ chi tiết để lập trình viên bắt đầu xây dựng MVP.