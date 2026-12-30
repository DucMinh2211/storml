# StorML

**StorML** (*Story Markup Language*) is a standalone, engine-agnostic dialogue & branching-narrative toolchain written in **Rust** (inspired by **Typst**).

Write plain prose with zero config, or scale up to **Baldur's Gate 3**-depth CRPG conversations — complete with active & passive skill checks, companion interjections, non-blocking overhead bubbles/banter, live engine data bindings, static graph checking, an interactive CLI player, and a built-in LSP server for Neovim, VS Code, and Obsidian.

---

## Highlights

- **Prose-first, progressive disclosure:** Start with `speaker: line` and `* [Choice] -> target`. Add `storml.toml` only when you want strict schema checking, characters, skills, and dice rules.
- **Dual extensions (`.storml` & `.storml.md`):** Open `.storml.md` natively in **Obsidian** Vaults while getting full LSP + highlighting in **Neovim** and **VS Code**.
- **CRPG-grade primitives built into the language:**
  - Sticky (`*`), once-only (`+`), conditional (`#if`), locked-with-reason (`#require`), and `@fallback` choices.
  - Active dice checks (`#roll` with DC, Advantage/Disadvantage, bonuses, crits, auto or manual 3D-die mode).
  - Passive background checks (`#passive`), priority companion interjections (`#interject`), and dynamic bark selectors (`#select priority|sequence|cycle|shuffle|random`).
  - First-class non-blocking **overhead bubbles & party banter** (`@bubble`, `@push`) on a separate push channel with cooldowns, `@once`, and auto-estimated reading duration.
  - Clear 3-tier engine data model: two-way `state.*` (returning `state_diff`), read-only live engine context `game.*` (with CLI mocks), and `extern fn` queries + `#emit` events.
- **Static Graph & Type Checker (`storml check`):** Catches syntax errors (`E001`), duplicate nodes (`E002`), broken links with typo suggestions (`E003`), type mismatches (`E004`), undeclared symbols (`E005`), incomplete rolls (`E006`), blocking choices in `@bubble`/`@push` (`E007`), writes to read-only `game.*` (`E008`), dead-end nodes (`W001`), unreachable nodes (`W002`), exhaustible hubs (`W003`), and unused state variables (`W004`).
- **Built-in LSP (`storml lsp`):** Real-time diagnostics (even on unsaved buffers), context-aware autocomplete, configurable **English / Vietnamese** hover documentation (`--lang en|vi`), go-to-definition, find references, document symbols, and UTF-16 semantic tokens.
- **Engine Integration (`storml serve` & `sdk/ts`):** HTTP/1.1 REST (+ CORS) and `stdio` JSON-RPC 2.0 server with hot-reload, plus a zero-dependency TypeScript client (`StormlHttpClient` + offline `StormlBundleClient` for static web builds).

---

## Quick Example

```markdown
# bandit_encounter
> Below the drained channel, a masked figure kneels beside a broken blade.

#interject
#when "soi" in active_spirits, priority: 10
  soi: Look at that blade. That is not enemy steel.
#end

bandit: The temple seal is on me. Step down if you want it.

+ [[Persuasion] Mention the carved name on the blade] #if ("blade" in secrets) -> .persuade
+ [[Shortcut] Present the Cast Bronze Seal] #require("fake_seal" in inventory, reason: "Requires Bronze Seal") -> END
* [Draw talisman] -> .fight

## persuade
#roll skill: persuasion, dc: 14, advantage_if: flags.heard_sword_story, bonus: stats.charisma_mod
#on crit_success
  bandit [mood: shaken]: How do you know about that sword?! Take the seal and go!
  #set flags.bandit_spared = true
  #emit achievement(id: "peaceful_seal")
  -> END
#on success
  bandit: Sharp eyes. Take the seal — just this once.
  -> END
#on failure
  bandit: Do not speak of that blade!
  -> .fight
#end
```

See the full playable example ported from *Mực Nôm* in [examples/muc-nom/](examples/muc-nom/).

---

## Installation & CLI Usage

Requires Rust 1.80+ (`cargo`):

```sh
git clone https://github.com/DucMinh2211/storml.git
cd storml
cargo install --path crates/storml-cli
```

Common commands:

```sh
storml init my-story                            # Scaffold a new project
storml check examples/muc-nom                   # Parse & static-check a story folder
storml build examples/muc-nom -o story.ir.json  # Compile to portable JSON IR
storml fmt examples/muc-nom [--check]           # Canonical round-trip formatter
storml play examples/muc-nom [--lang en]        # Interactive terminal player (with optional locale)
storml tui examples/muc-nom [--theme dark|light]# Interactive TUI editor (`L` toggles bottom Locale panel)
storml locale extract examples/muc-nom --lang en# Extract/merge locale strings into locales/<lang>.toml
storml locale export examples/muc-nom --lang en --format csv|po -o en.csv
                                                # Export to CSV (Google Sheets/Excel) or Gettext .po
storml locale import examples/muc-nom --lang en en.csv
                                                # Import translated CSV or .po back into locales/<lang>.toml
storml locale status examples/muc-nom           # Show translation coverage per locale
storml lsp [--lang en|vi]                       # Start LSP server (stdio)
storml serve examples/muc-nom --port 7878       # Start HTTP REST Engine API (+ CORS)
storml serve examples/muc-nom --stdio           # Start JSON-RPC 2.0 Engine API over stdio
```

Inside `storml play`, debug commands are available anytime:
`/state`, `/set key = val`, `/game key = val`, `/roll 20`, `/push <node>`, `/back`, `/jump <node>`, `/nodes`, `/reload`, `/quit`.

---

## Editor Setup

### Neovim (`lazy.nvim`)

```lua
return {
  {
    dir = "/path/to/storml/editors/neovim",
    name = "storml.nvim",
    init = function()
      vim.g.storml_lang = "en" -- or "vi"
    end,
  },
}
```

Provides filetype detection (`*.storml`, `*.storml.md`), instant Vim syntax highlighting, LSP Semantic Tokens, live diagnostics, autocomplete, hover docs, and go-to-definition.

### VS Code & Obsidian
- **VS Code:** TextMate grammar and manifest in [editors/vscode/](editors/vscode/).
- **Obsidian:** Open `*.storml.md` directly in your Vault; see [editors/obsidian/README.md](editors/obsidian/README.md).

---

## Workspace Architecture

| Crate / Path | Responsibility |
| :--- | :--- |
| `crates/storml-syntax` | Lexer, Pratt expression parser, document parser, AST, `AstBuilder`, round-trip formatter |
| `crates/storml-world` | Story base folder VFS, `storml.toml` manifest, unsaved buffer overlays |
| `crates/storml-check` | Graph & type static analyzer (`E001`–`E008`, `W001`–`W004`) + symbol index |
| `crates/storml-ir` | Portable compiled JSON IR (`story.ir.json`) |
| `crates/storml-vm` | Modal & non-blocking push dialogue runtime, dice roller, undo history |
| `crates/storml-lsp` | LSP server (`stdio` JSON-RPC 2.0) + UTF-16 semantic tokens |
| `crates/storml-api` | Native Rust `StoryHost`, HTTP REST (+ CORS) & `stdio` JSON-RPC server |
| `crates/storml-cli` | Standalone `storml` binary |
| `sdk/ts/storml-client.ts` | Zero-dep TypeScript client (`StormlHttpClient` & offline `StormlBundleClient`) |

Detailed design specification: [docs/design.md](docs/design.md) · Roadmap: [docs/todo.md](docs/todo.md).

---

## License

- **StorML Toolchain (`crates/*`, `editors/*`):** Licensed under the **GNU Affero General Public License v3.0 ([LICENSE](LICENSE))**.
  - You are free to **use** `storml` to build and sell **commercial or non-commercial games** — your story files and compiled `story.ir.json` remain 100% yours.
  - You are welcome to **fork and contribute** via Pull Requests.
  - You **cannot** copy or host a modified version of the StorML tool/server as a closed-source commercial product without releasing the full source under AGPL-3.0.
- **Engine Client SDK (`sdk/ts/`):** Licensed under the **MIT License ([sdk/ts/LICENSE](sdk/ts/LICENSE))** so you can freely embed it in any commercial or closed-source game without copyleft obligations.
