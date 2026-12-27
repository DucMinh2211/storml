# Sử dụng StorML trong Obsidian

## 1. Mở & chỉnh sửa ngay (Không cần plugin)
Đặt tên file truyện với đuôi **`.storml.md`** (ví dụ `stories/den_thiet_tuong.storml.md`):
- Obsidian nhận diện ngay là Markdown hợp lệ trong Vault: `# node` và `## sub_node` hiển thị thành Outline, `* [Choice]` thành danh sách, `> mô tả` thành blockquote, và tìm kiếm toàn Vault bình thường.
- Chạy `storml check .` hoặc `storml play .` ngay trong thư mục Vault để kiểm lỗi và chơi thử.

## 2. Gắn `storml lsp` trên Obsidian Desktop (Kiến trúc Plugin)
Obsidian Desktop chạy trên Electron + CodeMirror 6 nên một plugin mỏng có thể spawn trực tiếp binary `storml lsp`:
1. Dùng `child_process.spawn("storml", ["lsp", "--lang", "en"])` (chỉ chạy khi `!Platform.isMobile`).
2. Nối `stdin`/`stdout` JSON-RPC 2.0 với `@codemirror/lsp-client` (hoặc `codemirror-languageserver`) cho các file khớp `*.storml.md`.
3. Nhận trọn bộ Diagnostics, Autocomplete (`->`, `#`, `@`, `game.`), Hover (EN/VI) và Semantic Tokens ngay trong trình soạn thảo của Obsidian.
