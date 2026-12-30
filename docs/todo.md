# Việc cần làm — StorML

Danh sách theo dõi tiến độ dự án **StorML** (kiến trúc chi tiết xem ở [design.md](design.md)). Đánh `[x]` khi xong.

---

## Đã hoàn thành · Prototype CLI & Neovim LSP (`v0.1`)

- [x] **Tài liệu thiết kế ([design.md](design.md)):** chốt ngôn ngữ Rust học theo Typst, cú pháp `.storml` / `.storml.md` 2 cấp (`#` và `##` với `.sub`), điều hướng thống nhất `->` / `=>`, cơ chế BG3 (`#roll`, `#passive`, `#interject`, `#select`, `#require`), `@bubble` / `@push`, và 3 tầng dữ liệu Engine (`state.*`, `game.*` read-only, `extern fn`).
- [x] **`storml-syntax`:** Lexer, Pratt expression parser, line-based document parser, AST & fuzzy suggestion (`levenshtein`).
- [x] **`storml-world`:** Đọc Story Base Folder & `storml.toml`, hỗ trợ in-memory overlay cho buffer chưa lưu.
- [x] **`storml-check`:** Static Checker kiểm tra `E001`–`E008`, `W001`–`W004` + dựng bảng symbol & references dùng chung.
- [x] **`storml-ir`:** Biên dịch cốt truyện đã phân giải đích nhảy sang JSON IR (`story.ir.json`).
- [x] **`storml-vm`:** Runtime đầy đủ cho modal dialogue, xúc xắc auto/manual, advantage/disadvantage, crit, passive check, interject, select, undo/rewind và kênh `trigger_push` độc lập cho `@bubble` / `@push`.
- [x] **`storml-lsp` + Neovim ([editors/neovim/](../editors/neovim/)):** LSP `stdio` JSON-RPC 2.0 với live diagnostics, completion, go-to-definition, find references, document symbols, **hover documentation chi tiết**, và **syntax highlighting đầy đủ** (`textDocument/semanticTokens/full` chuẩn UTF-16 + `syntax/storml.vim`, nạp trực tiếp qua `lazy.nvim`).
- [x] **`storml-cli` & Truyện mẫu Mực Nôm ([examples/muc-nom/](../examples/muc-nom/)):** `storml check`, `build`, `play` (kèm lệnh debug `/state`, `/set`, `/game`, `/roll`, `/push`, `/back`, `/jump`, `/reload`), `lsp`, `init`.

---

## Đã hoàn thành · Engine API & Hệ sinh thái (`v0.2`)

- [x] **`storml-api` (HTTP REST + `stdio` JSON-RPC Server):** lệnh `storml serve <path> --port 7878` (HTTP + CORS) và `--stdio` (JSON-RPC 2.0) kèm hot-reload `project.reload` giữ nguyên session state.
- [x] **TypeScript Engine Client ([sdk/ts/storml-client.ts](../sdk/ts/storml-client.ts)):** client zero-dep cho **Mực Nôm** (Vite / GitHub Pages) với cả `StormlHttpClient` (dev) và `StormlBundleClient` (chạy offline 100% từ `story.ir.json` + callback `registerQuery`).
- [x] **Round-trip AST Formatter (`storml fmt`) & `AstBuilder` API ([fmt.rs](../crates/storml-syntax/src/fmt.rs)):** `DocumentBuilder` / `NodeBuilder`, `format_document`, và lệnh `storml fmt <path> [--check]` chuẩn bị sẵn nền cho TUI/GUI.
- [x] **VS Code & Obsidian ([editors/vscode/](../editors/vscode/package.json), [editors/obsidian/README.md](../editors/obsidian/README.md)):** TextMate grammar + VS Code manifest cho `*.storml` / `*.storml.md` và hướng dẫn Obsidian Vault + CM6 LSP bridge.
- [x] **Static Checker Polish (`W004` & `E004`):** định vị chính xác số dòng trong `storml.toml` cho `W004` và kiểm tra kiểu `#set` (`=`, `+=`, `-=`) chặt hơn ở `E004`.

---

## Để sau (`v0.3+`)

- [x] **TUI Editor (`storml tui` với `ratatui` — [storml-tui](../crates/storml-tui/src/lib.rs)):** duyệt cây node, thêm lời thoại / lựa chọn / `#roll` bằng form không cần nhớ syntax, xem diagnostics trực tiếp, lưu qua `format_document` và chạy thử playtest ngay trong TUI.
- [x] **Localization (`storml l10n` + `locales/*.toml`):** tự động gắn key xác định (`<node>.l0`, `<node>.c0`, `<node>.c0.reason`), lệnh `storml l10n extract` (merge không ghi đè bản dịch cũ) và `storml l10n status`, nhúng `locales/*.toml` vào `story.ir.json`, đổi ngôn ngữ lúc chạy qua `storml play --lang` / `/lang`, `storml-vm`, `storml-api` và `sdk/ts/storml-client.ts`.
- [x] **Tích hợp chính thức vào `muc-nom`:** chuyển toàn bộ lời thoại Đền Thiết Tượng sang Story Base StorML (kèm song ngữ `vi` / `en`).
- [x] **GUI Node Graph Editor (`storml studio` + [studio/](../studio/)):** Node Graph (React Flow + auto-layout lưu tách vào `.storml/layout.json`), kéo nối cạnh `->`, Inspector sửa thoại, Live Playtest drawer, bảng **Locale** dạng spreadsheet (export/import CSV & `.po`), kèm vỏ desktop **Tauri v2** và GitHub Actions CI/CD (`.github/workflows/ci.yml`, `release.yml`).
