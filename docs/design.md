# StorML — Thiết kế Ngôn ngữ & Kiến trúc Hệ thống (`v0.1`)

> **StorML** (*Story Markup Language*) là ngôn ngữ đánh dấu và bộ công cụ độc lập viết bằng **Rust** (lấy cảm hứng kiến trúc và triết lý thiết kế từ **Typst**), phục vụ viết thoại phân nhánh và kịch bản tương tác từ mức đơn giản nhất (thoại tuyến tính / hub như bản demo **Mực Nôm**) cho tới độ sâu cơ chế nhập vai ngang **Baldur's Gate 3** (active/passive skill checks, xúc xắc, độ thiện cảm, companion interjection, state machine phức tạp).

---

## 1. Triết lý thiết kế (Học từ Typst)

**Typst** là hệ thống soạn thảo tài liệu hiện đại viết bằng Rust thay thế LaTeX. StorML học trực tiếp 4 trụ cột thành công nhất của Typst:

1. **Prose-first, Code-on-demand (Tiết lộ lũy tiến — Progressive Disclosure):**
   - Trong Typst, gõ chữ thường là ra văn bản, chỉ khi cần logic mới gọi `#let`, `#set`, `#if`.
   - Trong StorML, người viết có thể bắt đầu chỉ với `nhân_vật: Lời thoại` và `* [Lựa chọn] -> nút_tiếp` mà **không cần bất kỳ file cấu hình nào**. Khi dự án lớn lên tới tầm CRPG như *Baldur's Gate 3*, người viết mới bật dần `storml.toml`, kiểm tra kỹ năng (`#roll`), kiểm tra ngầm (`#passive`), cướp lời đồng đội (`#interject`), và sự kiện engine (`#emit`).
2. **Cây cú pháp bảo toàn hai chiều (`Text ⇄ CST/AST ⇄ TUI/GUI`):**
   - Tương tự `typst-syntax`, `storml-syntax` tách riêng **Lossless CST / Typed AST** kèm bộ **AST Builder & Pretty-Printer (`storml fmt`)**.
   - Nhờ đó, các công cụ **TUI** (`ratatui`) hoặc **GUI kéo-thả node** (Tauri / `egui`) về sau chỉ cần gọi API thao tác AST (`add_node`, `add_choice`, `attach_roll`...) rồi xuất ngược ra file `.storml` / `.storml.md` sạch đẹp cho Git mà **người dùng không cần nhớ syntax**.
   - Tọa độ bố cục node trên canvas GUI được tách sang file phụ `.storml/layout.json` để không làm bẩn nội dung truyện.
3. **Mô hình `World` trừu tượng hóa môi trường:**
   - Học từ `trait World` của Typst, `storml-world` gom việc đọc file dự án (`storml.toml` + các file truyện) qua một lớp Virtual File System (VFS). Nhờ đó **CLI**, **Static Checker**, **LSP Server** (đọc buffer chưa lưu trên RAM từ Neovim/VS Code/Obsidian) và **Engine Server** dùng chung 100% pipeline biên dịch.
4. **Chẩn đoán lỗi thân thiện với con người (Human-centric Diagnostics):**
   - Mọi lỗi cú pháp và lỗi logic đồ thị đều gắn `Span` chính xác tới từng byte/dòng/cột, in gạch chân trực quan và gợi ý sửa lỗi gần nhất (fuzzy match tên node/biến bị gõ sai).

---

## 2. Định dạng File & Tương thích Hệ sinh thái Editor

StorML hỗ trợ song song **hai đuôi file với cùng một cú pháp**:

| Đuôi file | Môi trường mục tiêu | Đặc điểm kết nối |
| :--- | :--- | :--- |
| **`.storml`** | Neovim, VS Code, Zed, Helix, CLI | Filetype riêng biệt, không xung đột với Markdown linter/formatter; kết nối trực tiếp `storml lsp` qua `stdio`. |
| **`.storml.md`** | **Obsidian**, GitHub Preview, cộng tác viên biên kịch | Mở, tìm kiếm, xem preview ngay trong Obsidian Vault như Markdown chuẩn (`# node` là Heading, `* [Choice]` là List, `> mô tả` là Blockquote). Trên Obsidian Desktop có thể gắn plugin CodeMirror 6 gọi `storml lsp`. |
| **`storml.toml`** | Thư mục gốc của Story Base (`optional`) | Khai báo metadata dự án, danh sách nhân vật, schema biến trạng thái, luật xúc xắc/kỹ năng và chữ ký sự kiện Engine để Static Checker & LSP kiểm tra chặt. |

---

## 3. Đặc tả Cú pháp StorML (Từ cơ bản đến chiều sâu BG3)

### 3.1. Phân tách rạch ròi giữa Heading (Node) và Directive (`#keyword`)

Để vừa hợp lệ trong Markdown/Obsidian vừa mang phong cách Typst không nhập nhằng (LL(1) unambiguous):
- `# tên_node` (có khoảng trắng sau `#`) → **Node cấp 1** (Knot / Scene).
- `## tên_nhánh` (có khoảng trắng sau `##`) → **Sub-node cấp 2** (Stitch, định danh đầy đủ là `tên_node.tên_nhánh`, gọi nội bộ bằng `.tên_nhánh`).
- `#từ_khóa` (không có khoảng trắng sau `#`: `#if`, `#set`, `#let`, `#roll`, `#passive`, `#interject`, `#select`, `#emit`, `#end`) → **Chỉ thị logic & cơ chế RPG (Typst-style Directive)**.
- `-> đích` và `=> đích` → **Toán tử điều hướng đồ thị (Divert / Call)**: dùng thống nhất ở cả cuối dòng lựa chọn lẫn đứng độc lập trên một dòng (`-> ten_node`, `-> .nhanh_con`, `-> END`, `-> RETURN`; còn `=> ten_node` là nhảy vào thoại con rồi quay lại khi gặp `-> RETURN`).
- `@thuộc_tính(...)` → **Decorator / Metadata** gắn cho node hoặc dòng đứng ngay trước/trên nó (`@entry`, `@hub`, `@once`, `@bubble`, `@push`, `@priority(10)`, `@tags(...)`).
- Lưu ý phân cấp Heading: StorML cố định tối đa **2 cấp node** (`# node_cha` và `## nhanh_con`) để toán tử `.nhanh_con` luôn có nghĩa duy nhất là nhánh con thuộc `# node_cha` hiện tại và giữ đồ thị phẳng cho GUI/TUI.
- `// ghi chú` → Comment một dòng (bỏ qua khi biên dịch, nhưng được CST giữ lại khi `storml fmt`).

### 3.2. Cấp độ 0 — Viết thoại thuần (Zero-config)

Không cần `storml.toml`, chỉ cần 1 file `intro.storml.md`:

```markdown
# moi_greeting
@hub

moi: Ơ, ai đấy? Người của vua à?
moi [mood: cheerful]: Thầy đang bận lắm, nhưng em rảnh! Lửa trong đền là lửa của em đấy nhé.

> Ngọn lửa trong lò bập bùng hắt sáng nét khắc chữ 火 trên mặt bia đá.

* [Hỏi cách qua chỗ này] -> .ask_puzzle
+ [Hỏi chuyện đời] -> .life_1
* [Cảm ơn em] @fallback -> END

## ask_puzzle
moi: Đồng đủ rồi mà lò nguội ngắt thế này. Lò nào cũng chỉ cần một mồi lửa!
-> moi_greeting

## life_1
moi: Em là con nhà nghèo dưới làng. Năm đói, mẹ dắt em lên đền xin ăn.
moi: Thầy không nói gì, chỉ đưa em cái que cời than. Từ hôm ấy em giữ lửa.
-> moi_greeting
```

**Ý nghĩa ký hiệu lựa chọn & điều hướng:**
- `* [Nội dung]` — **Sticky choice**: lựa chọn lặp lại được nhiều lần (rất hợp với hội thoại `@hub` hỏi gợi ý giải đố trong *Mực Nôm*).
- `+ [Nội dung]` — **Once-only choice**: tự động ẩn sau khi người chơi đã chọn 1 lần (không cần tự tạo biến flag thủ công `told_moi_1`!).
- `@fallback` — Lựa chọn mặc định/thoát hoặc tự kích hoạt khi mọi nhánh khác đã cạn.
- `-> đích` — Toán tử chuyển nhánh duy nhất (dùng sau choice hoặc đứng riêng 1 dòng): nhảy tới `moi_greeting`, `.life_1`, `END` (kết thúc hội thoại), hoặc `RETURN` (quay về nơi đã gọi bằng `=> node_con`).

### 3.3. Cấp độ 1 — Biến trạng thái, Tập hợp, Điều kiện & Nội suy chuỗi

Hỗ trợ kiểu dữ liệu: `bool`, `int`, `float`, `str`, và `set<str>` (cực tiện cho túi đồ, mảnh chữ Nôm `fire:0`, bí mật đã mở).

```markdown
# stele_fire
#if !flags.met_moi
  moi: Khách lạ! Lần đầu tới gian lửa hả?
  #set flags.met_moi = true
#else
  moi: Lại gặp ngươi rồi, người mang thư của vua!
#end

#set components += "fire:0"
#set visits.moi += 1

moi: Bên trái là chữ {ruby("火", "hỏa")}, nghĩa là lửa. Ngươi đã thu thập được {len(components)} phần chữ.

* [Ghép thử chữ Lửa] #if ("fire:0" in components && "fire:1" in components) -> .compose_fire
+ [Đưa ấn đồng giả] #require( "fake_seal" in inventory, reason: "Cần đúc Ấn Đồng ở lò sảnh" ) -> .unlock_hall
* [Rời đi] -> END
```

- `#if <expr>` ẩn hẳn lựa chọn nếu sai.
- `#require(<expr>, reason: "...")` (phong cách CRPG): lựa chọn **vẫn hiển thị dạng khóa (disabled)** kèm lý do cho UI game hiển thị tooltip, hoặc ẩn tùy cấu hình engine.
- Hàm dựng sẵn trong biểu thức & nội suy: `len(set)`, `has(set, item)` (hoặc `x in set`), `min(a, b)`, `max(a, b)`, `ruby("漢字", "chú âm")` (phục vụ biển hiệu chữ Hán – Quốc ngữ của *Mực Nôm*).

### 3.4. Cấp độ 2 — Cơ chế chiều sâu Baldur's Gate 3 (Active Rolls, Passive Checks, Interjections, Selectors)

#### A. Active Skill / Ability Check (`#roll`)
Hỗ trợ kiểm tra kỹ năng với **DC (Difficulty Class)**, **Advantage / Disadvantage** theo điều kiện thế giới, **Bonus động**, và 4 mức kết quả (`crit_success`, `success`, `failure`, `crit_failure` — trong đó 2 nhánh `crit_*` là tùy chọn; nếu lược bỏ sẽ tự gom về `success`/`failure`).

```markdown
# bandit_encounter
bandit [role: "Áo giáp giặc, mặt bịt khăn"]: Ấn cửa chính điện ở trong người ta đây. Muốn lấy thì bước xuống.

+ [[Thuyết phục] Nhắc tới thanh kiếm gãy dưới đáy lạch] #if ("blade" in secrets) -> .persuade_blade
+ [[Uy hiếp] Giơ bùa lửa sát mặt hắn] #if ("fire" in written_glyphs) -> .intimidate_fire
* [Rút bùa nghênh chiến] -> .start_fight

## persuade_blade
#roll skill: persuasion, dc: 15, advantage_if: flags.heard_nhuoc_sword_story, bonus: stats.charisma_mod
#on crit_success
  bandit [mood: stunned]: Sao ngươi biết chuyện thanh kiếm thầy rèn riêng?! ... Cầm lấy ấn rồi biến đi trước khi ta đổi ý!
  #set flags.bandit_spared = true
  #set inventory += "temple_seal"
  #emit achievement("peaceful_seal")
  -> END
#on success
  bandit: Ngươi tinh mắt đấy... Nhưng biết nhiều quá chỉ tổ thiệt thân. Nghe ta hỏi một câu đã.
  #set approval.bandit += 2
  -> .bandit_question
#on failure
  bandit: Đừng nhắc tới thanh kiếm đó trước mặt ta!
  -> .start_fight
#on crit_failure
  bandit: Dám khơi chuyện cũ! Đỡ nhát đao này!
  #emit combat_start(enemy: "bandit", enemy_ambush: true)
  -> END
#end
```

> **Hai chế độ đổ xúc xắc cho Engine:**
> 1. **Auto-roll (Seeded PRNG):** VM tự gieo xúc xắc (mặc định `1d20`, cấu hình được thành `2d6`, `1d100` trong `storml.toml`) và trả về chi tiết `{ raw_die, modifier, advantage_state, total, dc, outcome }` để UI diễn hoạt.
> 2. **Interactive Roll (Chuẩn BG3 D20 Screen):** Engine đặt `roll_mode = Manual`. Khi gặp `#roll`, VM tạm dừng ở trạng thái `WaitingForRoll(RollRequest)`. Game hiện màn hình lăn xúc xắc 3D, cho phép người chơi dùng bùa trợ lực / reroll (Inspiration), rồi gửi kết quả thật vào `provide_roll(raw_values)` để VM rẽ nhánh tiếp!

#### B. Passive Background Check (`#passive`)
Kiểm tra ngầm giữa dòng thoại (như `[Perception: Thành công]` / `[Insight: Thành công]` trên đầu nhân vật trong BG3) mà không cắt đứt mạch đọc:

```markdown
# soi_about_bandit
soi: Bịt mặt, mặc giáp giặc. Người lạ thì cần gì bịt mặt?
soi: Ngươi có nhìn tay hắn không? Tay cầm búa lâu năm thì chai khác tay cầm đao.

#passive skill: insight, dc: 12
  narrator [tag: "passive_check"]: [Thấu cảm — Thành công] Vết chai ở hổ khẩu hắn giống hệt bàn tay người đứng búa tạ bên đe sắt: anh Cả.
  #set clues += "bandit_is_ca"
#on failure
  // Nhánh failure của #passive là tùy chọn (mặc định im lặng nếu trượt)
#end
```

#### C. Companion / Spirit Interjection (`#interject`)
Trong BG3, đồng đội đi cùng sẽ tự chen lời tùy ai đang có mặt trong nhóm và ai có độ ưu tiên cao hơn:

```markdown
# forge_broken_stele
> Mặt bia sắt còn lại nửa chữ 火. Phần bên phải đã bị chém văng, dưới chân bia máu đã khô.

#interject
#when "ca" in active_spirits, priority: 20
  ca [mood: grim]: ... Ngươi đừng nhìn ta. Đi tiếp đi.
#when "soi" in active_spirits, priority: 10
  soi: Vết chém ngọt thế này, cả vùng núi chỉ có thanh kiếm năm xưa thầy tự tay rèn mới cắt nổi bia sắt.
#when "moi" in active_spirits, priority: 5
  moi [mood: scared]: Ai... ai dám chém bia của thầy vậy?!
#end
```

#### D. Bộ chọn câu thoại động & Barks (`#select`)
Giải quyết trọn vẹn bài toán **câu chào thay đổi theo tiến độ thế giới** và **bộ câu vọng (barks/echoes) khi ném bùa trong Mực Nôm** (6–10 câu thường xoay vòng, 1–3 câu hiếm theo tình huống):

```markdown
# moi_talisman_bark
// mode: priority | cycle | sequence | shuffle | random
#select priority
#case env.target == "wet_mold" && !flags.bark_wet_mold_said
  #set flags.bark_wet_mold_said = true
  moi [rarity: rare]: Khuôn còn ướt kìa, hơ lửa từ từ thôi kẻo nổ đồng!
#case env.target == "dry_roots"
  moi [rarity: rare]: Rễ khô gặp lửa của em là cháy rụi ngay!
#default
  #select shuffle
  #case
    moi: Cháy lên nào!
  #case
    moi: Lửa của em chưa tắt đêm nào đâu nhé!
  #case
    moi: Giữ cho ấm tay!
  #end
#end
```

#### E. Push Dialogue, Overhead Bubble & Party Banter (`@bubble` / `@push`)
Phục vụ các câu thoại **không chặn điều khiển** (bong bóng trên đầu NPC khi đi ngang, tiếng Tên Cướp quát giữa combat, tiếng vọng bùa chú trong *Mực Nôm*, hoặc chuỗi *party banter* đồng đội vừa đi vừa trò chuyện trong BG3):

```markdown
# bandit_soul_shock
@bubble(priority: 10, interrupt: true, cooldown: 5)
bandit [mood: angry]: Cất ngay chữ ấy đi! Đừng gọi ai của cái lò này xuống đây!

# banter_cave_entry
@push(channel: "subtitle")
@once
moi [wait: 2.5]: Dưới hang tối thế, thắp bùa sáng lên đi!
soi [wait: 3.0]: Khoan đã. Có khói đuốc phía bờ đông, dưới này có người.
```

- Không cần `-> END` ở cuối (tự kết thúc khi chạy hết câu).
- Nếu không khai báo `duration` hoặc `wait`, Runtime tự tính `duration_ms` khuyến nghị dựa trên độ dài văn bản (mặc định ~60ms/ký tự, tối thiểu 1800ms) để Engine căn thời gian hiển thị bong bóng.
- Chạy trên kênh Push riêng (`trigger_push`), tự kiểm tra `@once` và `cooldown`, vẫn dùng chung biến thế giới (`#if`, `#set`, `#passive`, `#interject`, `#select`) nhưng không làm gián đoạn `ModalSession`.

#### F. Liên kết Dữ liệu Sống với Game Engine (`game.*`, `state.*`, `extern fn`) & `#emit`

StorML phân tách rõ **3 tầng dữ liệu** để vừa lấy được data thực tế từ Game Engine, vừa giữ nguyên khả năng chạy độc lập 100% trên CLI:

1. **`state.*` (Biến cốt truyện 2 chiều — Read/Write):** Cờ nhiệm vụ, độ thiện cảm, mảnh chữ đã học. Thoại được phép `#set`, và mỗi `StepResult` trả về `state_diff` để Engine đồng bộ ngược vào Save Game.
2. **`game.*` (Engine Live Context — Read-Only từ phía thoại):** Dữ liệu gameplay tức thời do Engine truyền kèm trong mỗi lệnh `start` / `choose` / `push` (ví dụ trong *Mực Nôm*: `game.book_key` đổi theo tay cầm/bàn phím, `game.water_level`, `game.carried`, `game.forge_step`; trong *BG3*: `game.player_gold`, `game.hp_percent`).
   - Static Checker **cấm `#set game.*`** (`E008`) để giữ luồng dữ liệu một chiều sạch sẽ; muốn tác động ngược vào thế giới vật lý của game, thoại phải phát sự kiện `#emit`.
3. **`extern fn` (Hàm truy vấn Engine có tham số):** Cho các phép kiểm tra động như `#if distance_to("broken_blade") < 2.5` hoặc `#if has_line_of_sight("bandit")`.
   - Khi nhúng SDK (Rust / TS): gọi thẳng callback đã đăng ký.
   - Khi chạy qua HTTP / JSON-RPC: hỗ trợ trạng thái `awaiting_query` để Engine trả kết quả truy vấn, hoặc truyền sẵn qua bảng cache.
   - **Chạy độc lập trên CLI (`storml play`):** Tự động lấy giá trị giả lập `mock` khai báo trong `storml.toml` (và cho phép đổi nóng bằng `/game water_level = "high"` ngay trong terminal).

```markdown
king_letter: Vào tới đền, việc đầu tiên: mở sổ tay {game.book_key}, viết chữ hồn lên bùa.

#if game.water_level == "low" && distance_to("broken_blade") < 3.0
  bandit: Tránh xa thanh kiếm dưới bùn đó ra!
  #emit camera_focus(target: "broken_blade", duration: 1.5)
#end
```

- `=> tên_node` đẩy vị trí hiện tại vào call-stack và nhảy tới một đoạn thoại dùng chung; khi đoạn đó gặp `-> RETURN` sẽ tự quay lại đúng dòng tiếp theo.

---

## 4. Cấu hình Dự án `storml.toml` (Tùy chọn nhưng mạnh mẽ)

Khi thư mục Story Base có `storml.toml`, **Static Checker** và **LSP** tự động nâng lên chế độ kiểm tra kiểu và gợi ý tự động toàn cục:

```toml
[project]
name = "muc-nom-temple"
version = "0.1.0"
entry = "moi_greeting"
include = ["stories/**/*.storml", "stories/**/*.storml.md"]
locale = "vi"

[rules]
dice = "1d20"
crit_success = 20
crit_failure = 1
lock_display = "disabled" # "disabled" | "hidden"

[skills]
insight = { label = "Thấu cảm", base_stat = "wisdom" }
persuasion = { label = "Thuyết phục", base_stat = "charisma" }
intimidation = { label = "Uy hiếp", base_stat = "strength" }
nom_lore = { label = "Hán Nôm học", base_stat = "intelligence" }

[characters.moi]
name = "Hồn cu Mồi"
role = "Người nhóm lò"
portrait = "portraits/moi.png"

[characters.soi]
name = "Hồn chị Soi"
role = "Người canh màu thép"
portrait = "portraits/soi.png"

[characters.bandit]
name = "Tên cướp"
role = "Áo giáp giặc, mặt bịt khăn"

[state.flags]
met_moi = false
bandit_spared = false
heard_nhuoc_sword_story = false
bark_wet_mold_said = false

[state.numbers]
"stats.charisma_mod" = 2
"stats.wisdom_mod" = 3
"approval.bandit" = 0
"visits.moi" = 0

[state.strings]
"env.target" = ""

[state.sets]
components = ["spirit:0", "spirit:1"]
written_glyphs = ["spirit"]
inventory = ["royal_letter"]
secrets = []
clues = []
active_spirits = []

# Dữ liệu sống từ Game Engine (Read-Only đối với thoại, kèm giá trị mock khi test trên CLI)
[game]
water_level = { type = "str", mock = "low" }
book_key = { type = "str", mock = "J" }
carried = { type = "str", mock = "" }
forge_step = { type = "str", mock = "cast-cold" }

# Hàm truy vấn nóng vào Game Engine (kèm giá trị mock khi chạy độc lập trên CLI)
[extern.functions]
distance_to = { args = ["str"], return = "float", mock = 2.0 }

[events.learn_component]
glyph = "str"
index = "int"

[events.combat_start]
enemy = "str"
enemy_ambush = "bool?"
```

---

## 5. Kiến trúc Codebase (Rust Cargo Workspace)

Tổ chức theo phong cách modular workspace của **Typst** — mỗi crate đảm nhận đúng một trách nhiệm rõ ràng, không phụ thuộc vòng, dễ gắn thêm `storml-tui` và `storml-gui` về sau:

```text
storml/
├── Cargo.toml                  # Cấu hình Cargo Workspace & dependencies dùng chung
├── docs/
│   └── design.md               # Tài liệu thiết kế chuẩn (file này)
├── crates/
│   ├── storml-syntax/          # Lexer, Span/FileId, Parser, AST, AST Builder API, Pretty-Printer (AST -> Text)
│   ├── storml-world/           # Đọc storml.toml, VFS quản lý Story Base Folder & in-memory overlay cho LSP
│   ├── storml-check/           # Static Checker: kiểm tra kiểu, biến/nhân vật/skill chưa khai báo, dead-link,
│   │                           #   unreachable node, dead-end không lối thoát, gợi ý sửa lỗi gần đúng (Levenshtein)
│   ├── storml-ir/              # Biên dịch AST đã check sang Portable JSON IR (`story.ir.json`) + JSON Schema
│   ├── storml-vm/              # Runtime State Machine: chạy thoại, đánh giá biểu thức, dice roller (auto & manual),
│   │                           #   passive check, once-choice tracking, snapshot save/load & undo/rewind từng bước
│   ├── storml-lsp/             # Language Server Protocol (stdio JSON-RPC 2.0):
│   │                           #   - Diagnostics thời gian thực khi gõ
│   │                           #   - Autocomplete: tên node sau `->`, nhân vật, biến, `#directive`, skill, event
│   │                           #   - Hover: xem nhanh nội dung node đích, thông tin nhân vật, kiểu & giá trị mặc định biến
│   │                           #   - Go-to-Definition & Find References & Document Symbols
│   ├── storml-api/             # Engine Integration API:
│   │                           #   - Rust Native API (`StoryHost`) trực tiếp trên Story Base Folder
│   │                           #   - HTTP REST + JSON-RPC (`stdio` / HTTP) Server kèm reload nhanh từ Story Base Folder
│   └── storml-cli/             # Binary độc lập `storml`:
│                               #   `init`, `check`, `build`, `fmt`, `play` (CLI runner), `lsp`, `serve`
├── sdk/
│   └── ts/                     # Client TypeScript siêu nhẹ cho Web Engine (như Mực Nôm):
│                               #   vừa gọi được `storml serve` lúc dev, vừa chạy offline trực tiếp từ `story.ir.json`
├── editors/
│   ├── neovim/                 # Cấu hình filetype + `vim.lsp.start` cho `.storml` & `.storml.md`
│   ├── vscode/                 # Extension manifest + TextMate grammar + LSP client mẫu
│   └── obsidian/               # Hướng dẫn dùng `.storml.md` trong Vault & kiến trúc cầu nối CM6 LSP
└── examples/
    └── muc-nom/                # Dự án mẫu port cốt truyện Đền Thiết Tượng của Mực Nôm (kèm mở rộng kiểu BG3)
```

```mermaid
flowchart LR
    Files["Story Base Folder<br/>(storml.toml + *.storml / *.storml.md)"] --> World["storml-world<br/>(VFS & Manifest)"]
    World --> Syntax["storml-syntax<br/>(Parser ⇄ Formatter)"]
    Syntax --> Check["storml-check<br/>(Static Graph & Type Checker)"]
    Check --> IR["storml-ir<br/>(story.ir.json)"]
    IR --> VM["storml-vm<br/>(Dialogue & RPG Runtime)"]

    Syntax <-->|"Round-trip AST API"| FutureUI["TUI / GUI Editor<br/>(tương lai)"]
    Check --> LSP["storml-lsp<br/>(Neovim / VS Code / Obsidian)"]
    VM --> CLI["storml play<br/>(Interactive CLI Runner)"]
    VM --> API["storml-api<br/>(HTTP / JSON-RPC / Rust Host)"]
    IR --> WebSDK["sdk/ts<br/>(Mực Nôm / Web / Godot / Unity)"]
    API --> WebSDK
```

---

## 6. Bộ quy tắc Static Checker (`storml-check`)

Static Checker quét toàn bộ Story Base Folder và phát hiện sớm các lỗi biên kịch thường gặp nhất trong game nhiều nhánh rẽ:

| Mã | Mức độ | Kiểm tra |
| :--- | :--- | :--- |
| `E001` | Error | Lỗi cú pháp (thiếu `#end`, biểu thức hỏng, directive không hợp lệ). |
| `E002` | Error | Trùng ID của Node hoặc Sub-node trong toàn bộ Story Base. |
| `E003` | Error | Điều hướng (`->` / `=>`) tới Node không tồn tại (kèm gợi ý `"Ý bạn là '...'?"`). |
| `E004` | Error | Lệch kiểu dữ liệu trong biểu thức hoặc phép gán `#set` (vd: cộng chuỗi với số, `in` trên kiểu `bool`). |
| `E005` | Error | Dùng biến / nhân vật / kỹ năng (`skill`) / sự kiện (`#emit`) chưa khai báo khi dự án bật `storml.toml` strict schema. |
| `E006` | Error | Khối `#roll` thiếu một trong hai nhánh bắt buộc (`#on success` hoặc `#on failure`). |
| `E007` | Error | Đặt lựa chọn chặn (`*` / `+`) hoặc dùng Heading cấp 3 trở lên (`###`) sai quy ước (node `@bubble` / `@push` không được chứa choice chặn). |
| `E008` | Error | Cố tình `#set` ghi đè lên biến `game.*` (dữ liệu Read-Only thuộc quyền sở hữu của Game Engine). |
| `W001` | Warning | **Dead-end Node**: Node modal kết thúc mà không có lựa chọn khả dĩ và không có điều hướng `-> ...` (`-> node`, `-> END`, `-> RETURN`). |
| `W002` | Warning | **Unreachable Node**: Node không phải `@entry` / `@bubble` / `@push` / `@external` và không có bất kỳ đường dẫn nào trỏ tới. |
| `W003` | Warning | **Exhaustible Hub**: Node `@hub` chỉ toàn lựa chọn `+` (once-only) mà không có lựa chọn `*` hoặc `@fallback`, có nguy cơ khóa cứng người chơi ở lần quay lại thứ hai. |
| `W004` | Warning | Biến khai báo trong `storml.toml` hoặc được `#set` nhưng không bao giờ được đọc. |

---

## 7. Giao thức Engine API & CLI Story Runner

### 7.1. Mô hình tương tác với Game Engine (`storml-api`)

Engine không cần biết cách parse file chữ hay tự tính toán rẽ nhánh. Engine giao tiếp với StorML qua **3 con đường đồng nhất về dữ liệu**:
1. **Live Server (`storml serve --dir ./story --port 7878`)** hoặc **Subprocess JSON-RPC (`storml serve --stdio`)**: Engine chỉ trỏ vào Story Base Folder, gọi API tạo session; khi biên kịch sửa file `.storml.md`, server tự re-check và hot-reload!
2. **Compiled Bundle (`storml build --dir ./story -o dist/story.ir.json`)**: Xuất toàn bộ cốt truyện đã qua static-check thành 1 file IR gọn nhẹ cho bản build phát hành (ví dụ **Mực Nôm** deploy tĩnh lên GitHub Pages đi kèm `sdk/ts`).
3. **Rust Crate nhúng trực tiếp** cho các engine viết bằng Rust (Bevy, Fyrox, Macroquad, Tauri).

** Chu kỳ bước chạy chuẩn (`StepResult`) trả về cho Engine:**

```json
{
  "status": "awaiting_choice",
  "node": "moi_greeting",
  "lines": [
    {
      "speaker_id": "moi",
      "speaker_name": "Hồn cu Mồi",
      "speaker_role": "Người nhóm lò",
      "text": "Ơ, ai đấy? Người của vua à?",
      "annotations": { "mood": "cheerful" },
      "rubies": []
    }
  ],
  "passive_checks": [
    { "skill": "insight", "dc": 12, "rolled": 16, "total": 19, "passed": true }
  ],
  "events": [
    { "name": "learn_component", "args": { "glyph": "fire", "index": 0 } }
  ],
  "state_diff": {
    "met_moi": true,
    "components": ["spirit:0", "spirit:1", "fire:0"]
  },
  "choices": [
    { "index": 0, "text": "Hỏi cách qua chỗ này", "enabled": true, "once": false, "tags": [] },
    { "index": 1, "text": "Đưa ấn đồng giả", "enabled": false, "lock_reason": "Cần đúc Ấn Đồng ở lò sảnh", "once": true, "tags": [] },
    { "index": 2, "text": "Cảm ơn em", "enabled": true, "once": false, "is_fallback": true, "tags": [] }
  ]
}
```

Các endpoint / method chính:
- `POST /api/v1/project/info` (hoặc RPC `project.info`) — Danh sách node `@entry` / `@bark` / nhân vật / schema biến.
- `POST /api/v1/session/start` (`session.start`) — Bắt đầu hội thoại từ `entry_node` (kèm patch `initial_state` từ save game của người chơi, ví dụ `progress.flags` của *Mực Nôm*).
- `POST /api/v1/session/choose` (`session.choose`) — Gửi `choice_index` người chơi chọn, nhận `StepResult` tiếp theo.
- `POST /api/v1/session/push` (`session.push`) — Kích hoạt một node `@bubble` / `@push` không chặn màn hình; trả về `{ triggered, channel, priority, interrupt, frames: [{ speaker, text, duration_ms, annotations }], events }` (tự lọc theo `@once` và `cooldown`).
- `POST /api/v1/session/roll` (`session.roll`) — Gửi kết quả xúc xắc từ UI 3D của game (khi chạy chế độ `manual_roll`).
- `POST /api/v1/session/query` (`session.query`) — Trả kết quả cho lời gọi `extern fn` từ Engine (khi chạy chế độ RPC `awaiting_query`; với SDK nhúng thì gọi callback đồng bộ).
- `POST /api/v1/session/state` (`session.get_state` / `session.patch_state`) — Đọc hoặc đồng bộ biến thế giới (`state.*` và `game.*` context) theo thời gian thực.
- `POST /api/v1/session/snapshot` & `restore` / `undo` — Lưu/nạp hoặc tua lùi lịch sử hội thoại.

### 7.2. Trình chạy thử ngay trên CLI (`storml play`)

Biên kịch có thể test toàn bộ nhánh truyện ngay trong terminal không cần mở game engine:
- `storml play examples/muc-nom` (hoặc `storml play path/to/file.storml.md --entry bandit_encounter`)
- Hiển thị màu sắc phân biệt người nói, vai trò, cảm xúc, kết quả `[Passive Check]`, đổ xúc xắc D20 trực tiếp (hoặc cho phép ép kết quả thắng/thua `/roll 20`, `/roll 1` để test nhánh hiếm!).
- Các lệnh debug trực tiếp trong lúc chơi CLI:
  - `/state` — Xem toàn bộ biến, cờ, túi đồ hiện tại.
  - `/set <key> = <val>` — Sửa nóng biến ngay giữa cuộc thoại để thử nhánh bị khóa.
  - `/back` — Tua lùi (`undo`) về lựa chọn trước đó mà không phải chơi lại từ đầu!
  - `/jump <node>` — Nhảy thẳng tới bất kỳ cảnh nào.
  - `/reload` — Tải lại file truyện vừa sửa trên editor mà vẫn giữ nguyên trạng thái nhân vật đang chơi.

---

## 8. Lộ trình mở rộng TUI & GUI (Đã chuẩn bị sẵn nền tảng trong `v0.1`)

Nhờ `storml-syntax` trong `v0.1` cung cấp sẵn:
1. **`DocumentAst` có cấu trúc đầy đủ** + **`AstBuilder`** (thêm/xóa/sửa node, lời thoại, choice, điều kiện, `#roll`).
2. **`format_document(&DocumentAst) -> String`** (xuất ngược AST ra cú pháp `.storml` / `.storml.md` chuẩn tắc).

Khi làm tiếp giai đoạn sau:
- **TUI (`storml tui` với `ratatui`):** Mở bảng cây hội thoại bên trái, form điền lời thoại/dropdown chọn nhân vật/skill check bên phải, lưu thẳng qua `format_document()`.
- **GUI (`storml studio` với Tauri / Web hoặc `egui`):** Kéo-thả node graph như BG3 Dialogue Editor, lưu nội dung vào `*.storml.md` và lưu vị trí `(x, y)` vào `.storml/layout.json`.
