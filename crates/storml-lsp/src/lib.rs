//! Standard stdio JSON-RPC 2.0 LSP server for StorML (Neovim, VS Code, Helix, Obsidian).
//! Provides: live diagnostics, context-aware completions, hover, go-to-definition,
//! find references, and document symbols.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use storml_check::{check_project, CheckResult};
use storml_syntax::{resolve_target, Severity, DIRECTIVES};
use storml_world::{find_root, Project};

mod semantic;

const DECORATORS: &[(&str, &str)] = &[
    ("entry", "Mark node as a story entry point"),
    ("hub", "Recurring conversation hub (checked for exit safety)"),
    ("once", "Trigger this push/bubble node at most once"),
    ("bubble", "Non-blocking overhead bubble (`@bubble(priority: 5, cooldown: 5)`)"),
    ("push", "Non-blocking push dialogue / banter (`@push(channel: \"subtitle\")`)"),
    ("fallback", "Default / exit choice"),
    ("external", "Node invoked directly by the game engine"),
];

pub struct LspServer {
    overlays: BTreeMap<PathBuf, String>,
    /// Cached project root -> (Project, CheckResult)
    cache: BTreeMap<PathBuf, (Project, CheckResult)>,
    /// Explicit language override (`en` or `vi`) from `--lang` or LSP `initializationOptions.locale`.
    lang: Option<String>,
    shutdown: bool,
}

impl LspServer {
    pub fn new() -> Self {
        Self::with_lang(None)
    }

    pub fn with_lang(lang: Option<String>) -> Self {
        Self { overlays: BTreeMap::new(), cache: BTreeMap::new(), lang, shutdown: false }
    }

    pub fn run_stdio(&mut self) -> io::Result<()> {
        let stdin = io::stdin();
        let stdout = io::stdout();
        let mut reader = BufReader::new(stdin.lock());
        let mut writer = stdout.lock();
        self.serve(&mut reader, &mut writer)
    }

    pub fn serve<R: BufRead, W: Write>(&mut self, reader: &mut R, writer: &mut W) -> io::Result<()> {
        while let Some(msg) = read_message(reader)? {
            let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
            let id = msg.get("id").cloned();
            let params = msg.get("params").cloned().unwrap_or(Value::Null);

            if method == "exit" {
                break;
            }
            let (resp, notifs) = self.handle(method, id, params);
            for n in notifs {
                write_message(writer, &n)?;
            }
            if let Some(r) = resp {
                write_message(writer, &r)?;
            }
            writer.flush()?;
        }
        Ok(())
    }

    fn handle(&mut self, method: &str, id: Option<Value>, params: Value) -> (Option<Value>, Vec<Value>) {
        let mut notifs = Vec::new();
        let result = match method {
            "initialize" => {
                if self.lang.is_none() {
                    if let Some(loc) = params
                        .pointer("/initializationOptions/locale")
                        .or_else(|| params.pointer("/initializationOptions/lang"))
                        .and_then(Value::as_str)
                    {
                        self.lang = Some(loc.to_string());
                    }
                }
                Ok(json!({
                "capabilities": {
                    "textDocumentSync": 1,
                    "completionProvider": {
                        "triggerCharacters": [">", "#", "@", ".", ":", "{"]
                    },
                    "hoverProvider": true,
                    "definitionProvider": true,
                    "referencesProvider": true,
                    "documentSymbolProvider": true,
                    "semanticTokensProvider": {
                        "legend": semantic::legend_json(),
                        "full": true
                    }
                },
                "serverInfo": { "name": "storml-lsp", "version": env!("CARGO_PKG_VERSION") }
            }))
            },
            "initialized" => return (None, notifs),
            "shutdown" => {
                self.shutdown = true;
                Ok(Value::Null)
            }
            "textDocument/didOpen" => {
                if let Some((path, text)) = params.get("textDocument").and_then(|d| {
                    Some((uri_to_path(d.get("uri")?.as_str()?)?, d.get("text")?.as_str()?.to_string()))
                }) {
                    self.overlays.insert(path.clone(), text);
                    notifs.extend(self.analyze_and_publish(&path));
                }
                return (None, notifs);
            }
            "textDocument/didChange" => {
                if let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) {
                    if let (Some(path), Some(text)) = (
                        uri_to_path(uri),
                        params.pointer("/contentChanges/0/text").and_then(Value::as_str),
                    ) {
                        self.overlays.insert(path.clone(), text.to_string());
                        notifs.extend(self.analyze_and_publish(&path));
                    }
                }
                return (None, notifs);
            }
            "textDocument/didSave" => {
                if let Some(path) = params.pointer("/textDocument/uri").and_then(Value::as_str).and_then(uri_to_path) {
                    notifs.extend(self.analyze_and_publish(&path));
                }
                return (None, notifs);
            }
            "textDocument/didClose" => {
                if let Some(path) = params.pointer("/textDocument/uri").and_then(Value::as_str).and_then(uri_to_path) {
                    self.overlays.remove(&path);
                    notifs.extend(self.analyze_and_publish(&path));
                }
                return (None, notifs);
            }
            "textDocument/completion" => Ok(self.completion(&params)),
            "textDocument/hover" => Ok(self.hover(&params)),
            "textDocument/definition" => Ok(self.definition(&params)),
            "textDocument/references" => Ok(self.references(&params)),
            "textDocument/documentSymbol" => Ok(self.document_symbols(&params)),
            "textDocument/semanticTokens/full" => Ok(self.semantic_tokens(&params)),
            _ => {
                if id.is_some() {
                    Err((-32601, format!("method not found: {method}")))
                } else {
                    return (None, notifs);
                }
            }
        };

        let resp = id.map(|id| match result {
            Ok(v) => json!({ "jsonrpc": "2.0", "id": id, "result": v }),
            Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
        });
        (resp, notifs)
    }

    fn load_for(&mut self, path: &Path) -> Option<&(Project, CheckResult)> {
        let root = find_root(path);
        if !self.cache.contains_key(&root) {
            let proj = Project::load_with_overlays(path, &self.overlays).ok()?;
            let res = check_project(&proj);
            self.cache.insert(root.clone(), (proj, res));
        }
        self.cache.get(&root)
    }

    fn analyze_and_publish(&mut self, path: &Path) -> Vec<Value> {
        let root = find_root(path);
        let Ok(proj) = Project::load_with_overlays(path, &self.overlays) else {
            return Vec::new();
        };
        let res = check_project(&proj);
        let mut by_file: BTreeMap<u32, Vec<Value>> = BTreeMap::new();
        for f in &proj.files {
            by_file.insert(f.id, Vec::new());
        }
        for d in &res.diagnostics {
            if let Some(list) = by_file.get_mut(&d.span.file) {
                let line = d.span.line.saturating_sub(1);
                let col = d.span.col.saturating_sub(1);
                let end = col + d.span.len.max(1);
                let mut msg = d.message.clone();
                if let Some(h) = &d.help {
                    msg.push_str("\nhelp: ");
                    msg.push_str(h);
                }
                list.push(json!({
                    "range": {
                        "start": { "line": line, "character": col },
                        "end": { "line": line, "character": end }
                    },
                    "severity": match d.severity {
                        Severity::Error => 1,
                        Severity::Warning => 2,
                        Severity::Info => 3,
                    },
                    "code": d.code,
                    "source": "storml",
                    "message": msg
                }));
            }
        }
        let notifs = proj
            .files
            .iter()
            .map(|f| {
                json!({
                    "jsonrpc": "2.0",
                    "method": "textDocument/publishDiagnostics",
                    "params": {
                        "uri": path_to_uri(&f.path),
                        "diagnostics": by_file.remove(&f.id).unwrap_or_default()
                    }
                })
            })
            .collect();
        self.cache.insert(root, (proj, res));
        notifs
    }

    fn completion(&mut self, params: &Value) -> Value {
        let Some((path, line, col)) = extract_pos(params) else { return json!([]) };
        let Some((proj, res)) = self.load_for(&path) else { return json!([]) };
        let Some(fid) = proj.file_id_of(&path) else { return json!([]) };
        let line_text = proj.line_text(fid, line + 1).unwrap_or("");
        let prefix: String = line_text.chars().take(col as usize).collect();
        let trimmed = prefix.trim_end();
        let mut items = Vec::new();

        let cur_scope = current_node_at(proj, fid, line + 1).map(|n| n.scope().to_string());

        // 1. After `->` or `=>`: complete node targets, local `.sub`, END, RETURN.
        if trimmed.ends_with("->") || trimmed.ends_with("=>") || after_arrow(&prefix) {
            items.push(comp_item("END", 14, "End dialogue"));
            items.push(comp_item("RETURN", 14, "Return to caller (`=>`)"));
            for sym in res.nodes.values() {
                if let Some(scope) = &cur_scope {
                    if sym.parent.as_deref() == Some(scope.as_str()) {
                        items.push(comp_item(&format!(".{}", sym.name), 9, &sym.preview));
                    }
                }
                items.push(comp_item(&sym.full_name, 9, &sym.preview));
            }
            return json!(items);
        }

        // 2. After `@`: decorators.
        if prefix.trim_start().starts_with('@') || trimmed.ends_with('@') {
            for (name, detail) in DECORATORS {
                items.push(comp_item(name, 14, detail));
            }
            return json!(items);
        }

        // 3. After `#` (no space): directives.
        if let Some(after_hash) = prefix.trim_start().strip_prefix('#') {
            if !after_hash.contains(char::is_whitespace) {
                for kw in DIRECTIVES {
                    items.push(comp_item(kw, 14, "StorML directive"));
                }
                return json!(items);
            }
        }

        // 4. After `skill:` : skills from storml.toml.
        if trimmed.ends_with("skill:") || prefix.contains("skill:") && !prefix.contains("dc:") {
            for (id, sk) in &proj.manifest.skills {
                items.push(comp_item(id, 12, &sk.label));
            }
            return json!(items);
        }

        // 5. After `game.`: read-only engine context vars.
        if trimmed.ends_with("game.") {
            for (id, gv) in &proj.manifest.game {
                items.push(comp_item(id, 6, &format!("game.{id}: {} (mock: {})", gv.ty, gv.mock)));
            }
            return json!(items);
        }

        // 6. General: speakers, state vars, game.* vars, extern functions, builtins.
        for (id, ch) in &proj.manifest.characters {
            let detail = ch.role.as_deref().unwrap_or(&ch.name);
            items.push(comp_item(&format!("{id}: "), 7, &format!("{} — {detail}", ch.name)));
        }
        for (k, v) in &proj.manifest.state {
            items.push(comp_item(k, 6, &format!("state ({}) = {v}", v.type_name())));
        }
        for (k, gv) in &proj.manifest.game {
            items.push(comp_item(&format!("game.{k}"), 6, &format!("engine ({}, read-only)", gv.ty)));
        }
        for (k, ef) in &proj.manifest.externs {
            items.push(comp_item(&format!("{k}()"), 3, &format!("extern fn -> {}", ef.ret)));
        }
        json!(items)
    }

    fn hover(&mut self, params: &Value) -> Value {
        let Some((path, line, col)) = extract_pos(params) else { return Value::Null };
        let explicit_lang = self.lang.clone();
        let Some((proj, res)) = self.load_for(&path) else { return Value::Null };
        let Some(fid) = proj.file_id_of(&path) else { return Value::Null };
        let line_text = proj.line_text(fid, line + 1).unwrap_or("");
        let Some(word) = word_at(line_text, col as usize) else { return Value::Null };
        let vi = is_vi(explicit_lang.as_deref().or(proj.manifest.locale.as_deref()));

        // 1. Decorators (`@bubble`, `@hub`, ...) & Directives (`#roll`, `#passive`, ...)
        if let Some(doc) = builtin_hover(&word, vi) {
            return hover_md(doc);
        }
        // 2. Node target hover
        if let Some(cur) = current_node_at(proj, fid, line + 1) {
            if let Some(full) = resolve_target(&word, cur, |k| res.nodes.contains_key(k)) {
                if let Some(sym) = res.nodes.get(&full) {
                    return hover_md(&format!("**Node `{}`**\n\n{}", sym.full_name, sym.preview));
                }
            }
        }
        // 3. Character hover
        if let Some(ch) = proj.manifest.characters.get(&word) {
            let role = ch.role.as_deref().map(|r| format!(" — *{r}*")).unwrap_or_default();
            return hover_md(&format!("**{}**{role} (`{word}`)", ch.name));
        }
        // 4. State variable hover
        if let Some(v) = proj.manifest.state.get(&word) {
            return hover_md(&format!("`{word}`: **{}** (default: `{v}`)", v.type_name()));
        }
        // 5. Read-only engine context (`game.*`) hover
        if let Some(g) = word.strip_prefix("game.") {
            if let Some(gv) = proj.manifest.game.get(g) {
                return hover_md(&format!(
                    "`game.{g}`: **{}** *(read-only engine context, CLI mock: `{}`)*",
                    gv.ty, gv.mock
                ));
            }
        }
        // 6. Skill hover
        if let Some(sk) = proj.manifest.skills.get(&word) {
            let stat = sk.stat.as_deref().unwrap_or("none");
            return hover_md(&format!("Skill **{}** (`{word}`, base stat: `{stat}`)", sk.label));
        }
        // 7. Extern function hover
        if let Some(ef) = proj.manifest.externs.get(&word) {
            let desc = if vi {
                "Hàm truy vấn nóng vào Game Engine"
            } else {
                "External query function resolved by the game engine"
            };
            return hover_md(&format!(
                "**Extern Function** `{word}({}) -> {}`\n\n{desc} (CLI mock: `{}`).",
                ef.args.join(", "),
                ef.ret,
                ef.mock
            ));
        }
        // 8. Event hover
        if let Some(ev) = proj.manifest.events.get(&word) {
            let sig: Vec<String> = ev.iter().map(|(k, v)| format!("{k}: {v}")).collect();
            let desc = if vi {
                "Phát sự kiện ra hàng đợi của Game Engine."
            } else {
                "Emits a structured event to the game engine queue."
            };
            return hover_md(&format!("**Engine Event** `#emit {word}({})`\n\n{desc}", sig.join(", ")));
        }
        Value::Null
    }

    fn definition(&mut self, params: &Value) -> Value {
        let Some((path, line, col)) = extract_pos(params) else { return Value::Null };
        let Some((proj, res)) = self.load_for(&path) else { return Value::Null };
        let Some(fid) = proj.file_id_of(&path) else { return Value::Null };
        let line_text = proj.line_text(fid, line + 1).unwrap_or("");
        let Some(word) = word_at(line_text, col as usize) else { return Value::Null };
        let cur = current_node_at(proj, fid, line + 1);
        let full = cur
            .and_then(|n| resolve_target(&word, n, |k| res.nodes.contains_key(k)))
            .or_else(|| res.nodes.contains_key(&word).then_some(word));
        let Some(sym) = full.and_then(|f| res.nodes.get(&f)) else { return Value::Null };
        let Some(file) = proj.files.get(sym.span.file as usize) else { return Value::Null };
        let l = sym.span.line.saturating_sub(1);
        json!({
            "uri": path_to_uri(&file.path),
            "range": {
                "start": { "line": l, "character": 0 },
                "end": { "line": l, "character": sym.span.len }
            }
        })
    }

    fn references(&mut self, params: &Value) -> Value {
        let Some((path, line, col)) = extract_pos(params) else { return json!([]) };
        let Some((proj, res)) = self.load_for(&path) else { return json!([]) };
        let Some(fid) = proj.file_id_of(&path) else { return json!([]) };
        let line_text = proj.line_text(fid, line + 1).unwrap_or("");
        let Some(word) = word_at(line_text, col as usize) else { return json!([]) };
        let cur = current_node_at(proj, fid, line + 1);
        let full = cur
            .and_then(|n| resolve_target(&word, n, |k| res.nodes.contains_key(k)))
            .or_else(|| res.nodes.contains_key(&word).then_some(word));
        let Some(full) = full else { return json!([]) };
        let mut locs = Vec::new();
        if let Some(spans) = res.references.get(&full) {
            for sp in spans {
                if let Some(f) = proj.files.get(sp.file as usize) {
                    let l = sp.line.saturating_sub(1);
                    let c = sp.col.saturating_sub(1);
                    locs.push(json!({
                        "uri": path_to_uri(&f.path),
                        "range": {
                            "start": { "line": l, "character": c },
                            "end": { "line": l, "character": c + sp.len.max(1) }
                        }
                    }));
                }
            }
        }
        json!(locs)
    }

    fn document_symbols(&mut self, params: &Value) -> Value {
        let Some(path) = params.pointer("/textDocument/uri").and_then(Value::as_str).and_then(uri_to_path) else {
            return json!([]);
        };
        let Some((proj, _)) = self.load_for(&path) else { return json!([]) };
        let Some(fid) = proj.file_id_of(&path) else { return json!([]) };
        let Some(doc) = proj.docs.get(fid as usize) else { return json!([]) };
        let syms: Vec<Value> = doc
            .nodes
            .iter()
            .map(|n| {
                let l = n.span.line.saturating_sub(1);
                json!({
                    "name": n.full_name,
                    "kind": if n.parent.is_some() { 12 } else { 2 },
                    "range": { "start": { "line": l, "character": 0 }, "end": { "line": l, "character": n.span.len } },
                    "selectionRange": { "start": { "line": l, "character": 0 }, "end": { "line": l, "character": n.span.len } }
                })
            })
            .collect();
        json!(syms)
    }

    fn semantic_tokens(&mut self, params: &Value) -> Value {
        let Some(path) = params.pointer("/textDocument/uri").and_then(Value::as_str).and_then(uri_to_path) else {
            return json!({ "data": [] });
        };
        let text = self
            .overlays
            .get(&path)
            .cloned()
            .or_else(|| std::fs::read_to_string(&path).ok())
            .unwrap_or_default();
        json!({ "data": semantic::compute_tokens(&text) })
    }
}

fn comp_item(label: &str, kind: u32, detail: &str) -> Value {
    json!({ "label": label, "kind": kind, "detail": detail })
}

fn after_arrow(prefix: &str) -> bool {
    let idx = prefix.rfind("->").or_else(|| prefix.rfind("=>"));
    match idx {
        Some(i) => !prefix[i + 2..].trim_start().contains(char::is_whitespace),
        None => false,
    }
}

fn current_node_at<'a>(proj: &'a Project, fid: u32, line: u32) -> Option<&'a storml_syntax::Node> {
    let doc = proj.docs.get(fid as usize)?;
    doc.nodes.iter().rfind(|n| n.span.line <= line)
}

fn hover_md(md: &str) -> Value {
    json!({ "contents": { "kind": "markdown", "value": md } })
}

fn is_vi(lang: Option<&str>) -> bool {
    lang.is_some_and(|l| l.eq_ignore_ascii_case("vi") || l.to_ascii_lowercase().starts_with("vi-"))
}

fn builtin_hover(tok: &str, vi: bool) -> Option<&'static str> {
    if vi {
        builtin_hover_vi(tok)
    } else {
        builtin_hover_en(tok)
    }
}

fn builtin_hover_en(tok: &str) -> Option<&'static str> {
    Some(match tok {
        "@entry" => "**`@entry`** *(Node Decorator)*\n\nMarks a node as a story entry point (exempt from `W002 unreachable`).\n\n```storml\n# intro\n@entry\n```",
        "@hub" => "**`@hub`** *(Node Decorator)*\n\nMarks a recurring hub conversation. The static checker (`W003`) verifies it has a sticky `*` or `@fallback` exit so players cannot get trapped.\n\n```storml\n# moi_stele\n@hub\n* [Ask more] -> .ask\n* [Leave] @fallback -> END\n```",
        "@once" => "**`@once`** *(Node Decorator)*\n\nAllows a `@bubble` / `@push` node to trigger at most **once** per session.\n\n```storml\n# banter_cave\n@push(channel: \"subtitle\")\n@once\n```",
        "@bubble" => "**`@bubble`** *(Non-blocking Overhead Bubble)*\n\nNon-blocking overhead speech bubble executed on a separate push channel (`trigger_push`). Cannot contain blocking choices (`*`/`+`) or active `#roll`.\n\n**Args:** `priority`, `interrupt`, `cooldown` (seconds), `duration` (seconds), `channel`.\n\n```storml\n# bandit_soul_shock\n@bubble(priority: 10, interrupt: true, cooldown: 5)\nbandit: Put that talisman away!\n```",
        "@push" => "**`@push`** *(Non-blocking Push / Party Banter)*\n\nAuto-advancing non-blocking dialogue sequence (subtitles / party banter). Automatically estimates `duration_ms` when `[wait: 2.5]` is omitted.\n\n**Args:** `channel`, `priority`, `interrupt`, `cooldown`, `duration`.\n\n```storml\n# moi_bark\n@push(channel: \"subtitle\")\nmoi [wait: 2.5]: Burn bright!\n```",
        "@fallback" => "**`@fallback`** *(Choice Decorator)*\n\nMarks a default/exit choice (recommended in `@hub` nodes to prevent soft-locks when once-only `+` choices run out).\n\n```storml\n* [Thank you] @fallback -> END\n```",
        "@external" | "@bark" => "**`@external` / `@bark`** *(Node Decorator)*\n\nMarks a node invoked directly by the game engine so the static checker does not report `W002 unreachable`.",

        "#if" | "#elif" | "#else" => "**`#if` / `#elif` / `#else` ... `#end`** *(Conditional)*\n\nBranches on state or engine expressions (`state.*`, `game.*`, `in`, `&&`, `||`, `!`). Also usable inline on choice lines to hide choices.\n\n```storml\n#if !flags.met_moi\n  moi: A stranger!\n#else\n  moi: Welcome back!\n#end\n```",
        "#end" => "**`#end`** *(Block Terminator)*\n\nCloses a block opened by `#if`, `#roll`, `#passive`, `#interject`, or `#select`.",
        "#set" => "**`#set`** *(State Mutation)*\n\nMutates `state.*` variables (`=`, `+=`, `-=`). Supports `bool`, `int`, `float`, `str`, and `set` add/remove. Mutating `game.*` is forbidden (`E008`).\n\n```storml\n#set flags.met_moi = true\n#set components += \"fire:0\"\n#set approval.bandit += 2\n```",
        "#emit" => "**`#emit`** *(Game Engine Event)*\n\nPushes a structured event to the game engine queue (SFX, combat trigger, quest update, achievement).\n\n```storml\n#emit learn_component(glyph: \"fire\", index: 0)\n#emit combat_start(enemy: \"bandit\", enemy_ambush: true)\n```",
        "#roll" => "**`#roll`** *(Active Skill Check — BG3 style)*\n\nRolls dice (default `1d20` from `storml.toml`) against `dc`. Requires `#on success` and `#on failure`; `#on crit_success` and `#on crit_failure` are optional.\n\n**Args:** `skill`, `dc`, `advantage_if`, `disadvantage_if`, `bonus`.\n\n```storml\n#roll skill: persuasion, dc: 14, advantage_if: flags.clue, bonus: stats.charisma_mod\n#on success\n  bandit: Fair enough.\n#on failure\n  bandit: Not a chance!\n#end\n```",
        "#on" => "**`#on <outcome>`** *(Roll Outcome Branch)*\n\nUsed inside `#roll` (`crit_success`, `success`, `failure`, `crit_failure`) or as an optional `#on failure` branch in `#passive`.",
        "#passive" => "**`#passive`** *(Passive Background Check — BG3 style)*\n\nRolls silently mid-dialogue without interrupting flow (e.g. Perception / Insight). Body runs on success; `#on failure` is optional.\n\n```storml\n#passive skill: insight, dc: 12\n  > [Insight — Success] You recognize the blacksmith calluses on his hand.\n  #set clues += \"bandit_is_ca\"\n#end\n```",
        "#interject" | "#when" => "**`#interject` + `#when`** *(Companion / Spirit Interjection)*\n\nExecutes the single highest-priority `#when` branch whose condition is true.\n\n```storml\n#interject\n#when \"ca\" in active_spirits, priority: 20\n  ca: ... Don't look at me.\n#when \"soi\" in active_spirits, priority: 10\n  soi: That blade isn't enemy steel.\n#end\n```",
        "#select" | "#case" | "#default" => "**`#select <mode>`** *(Dynamic Line / Bark Selector)*\n\nPicks one eligible `#case` using mode `priority`, `sequence`, `cycle`, `shuffle`, or `random`. Falls back to `#default` if none match.\n\n```storml\n#select shuffle\n#case\n  moi: Burn bright!\n#case\n  moi: Keep your hands warm!\n#end\n```",
        "#require" => "**`#require(cond, reason: \"...\")`** *(Locked Choice Requirement)*\n\nAttached to a choice line: when `cond` is false, shows the choice as **disabled** with `reason` (or hides it if `lock_display = \"hidden\"`).\n\n```storml\n+ [Unlock door] #require(\"fake_seal\" in inventory, reason: \"Requires Bronze Seal\") -> .open\n```",

        "END" => "**`END`** *(End Target)*\n\nEnds the current dialogue session (`-> END`).",
        "RETURN" => "**`RETURN`** *(Return Target)*\n\nReturns execution to the caller of `=> sub_node` (`-> RETURN`).",
        "crit_success" => "**`crit_success`** — Critical success branch in `#roll` (default natural `20` on `1d20`). Falls back to `success` if omitted.",
        "crit_failure" => "**`crit_failure`** — Critical failure branch in `#roll` (default natural `1` on `1d20`). Falls back to `failure` if omitted.",
        "priority" => "**`priority`** *(Select mode)* — Runs the first `#case` whose condition is true.",
        "sequence" => "**`sequence`** *(Select mode)* — Advances through `#case` arms in order, staying on the last one.",
        "cycle" => "**`cycle`** *(Select mode)* — Loops through `#case` arms in order.",
        "shuffle" | "random" => "**`shuffle` / `random`** *(Select mode)* — Picks randomly among eligible `#case` arms (ideal for ambient barks).",

        "ruby" => "**`ruby(base, gloss)`** *(Built-in Function)*\n\nFormats a base glyph with its reading/gloss (e.g. `{ruby(\"火\", \"hỏa\")}` → `火 (hỏa)`).",
        "len" => "**`len(x)`** *(Built-in Function)*\n\nReturns the number of elements in a `set` or characters in a `str`.",
        "has" => "**`has(set, item)`** *(Built-in Function)*\n\nReturns `true` if `item` is in `set` (equivalent to `item in set`).",
        "min" => "**`min(a, b)`** *(Built-in Function)* — Returns the smaller of two numbers.",
        "max" => "**`max(a, b)`** *(Built-in Function)* — Returns the larger of two numbers.",
        _ => return None,
    })
}

fn builtin_hover_vi(tok: &str) -> Option<&'static str> {
    Some(match tok {
        // Decorators
        "@entry" => "**`@entry`** *(Node Decorator)*\n\nĐánh dấu node là điểm khởi đầu của câu chuyện (không bị cảnh báo `W002 unreachable`).\n\n```storml\n# intro\n@entry\n```",
        "@hub" => "**`@hub`** *(Node Decorator)*\n\nĐánh dấu hội thoại dạng vòng lặp hỏi-đáp. Static Checker kiểm tra `W003` để đảm bảo hub luôn có lựa chọn `*` hoặc `@fallback` thoát ra.\n\n```storml\n# moi_stele\n@hub\n* [Hỏi tiếp] -> .ask\n* [Rời đi] @fallback -> END\n```",
        "@once" => "**`@once`** *(Node Decorator)*\n\nChỉ kích hoạt node `@bubble` / `@push` tối đa **1 lần** trong suốt phiên chơi.\n\n```storml\n# banter_cave\n@push(channel: \"subtitle\")\n@once\n```",
        "@bubble" => "**`@bubble`** *(Non-blocking Overhead Bubble)*\n\nThoại bong bóng trên đầu NPC, **không chặn điều khiển** và chạy trên kênh riêng (`trigger_push`). Không được chứa lựa chọn `*`/`+` hay `#roll`.\n\n**Tham số:** `priority`, `interrupt`, `cooldown` (giây), `duration` (giây), `channel`.\n\n```storml\n# bandit_soul_shock\n@bubble(priority: 10, interrupt: true, cooldown: 5)\nbandit: Cất ngay chữ ấy đi!\n```",
        "@push" => "**`@push`** *(Non-blocking Push / Party Banter)*\n\nChuỗi thoại đẩy tự trôi theo thời gian (subtitle / party banter) khi người chơi đang di chuyển. Tự ước lượng `duration_ms` nếu không ghi `[wait: 2.5]`.\n\n**Tham số:** `channel`, `priority`, `interrupt`, `cooldown`, `duration`.\n\n```storml\n# moi_bark\n@push(channel: \"subtitle\")\nmoi [wait: 2.5]: Cháy lên nào!\n```",
        "@fallback" => "**`@fallback`** *(Choice Decorator)*\n\nĐánh dấu lựa chọn thoát / dự phòng (thường dùng trong `@hub` để tránh kẹt hội thoại khi các lựa chọn `+` đã cạn).\n\n```storml\n* [Cảm ơn em] @fallback -> END\n```",
        "@external" | "@bark" => "**`@external` / `@bark`** *(Node Decorator)*\n\nĐánh dấu node được Game Engine gọi trực tiếp từ bên ngoài nên Static Checker sẽ không báo `W002 unreachable`.",

        // Directives
        "#if" | "#elif" | "#else" => "**`#if` / `#elif` / `#else` ... `#end`** *(Điều kiện)*\n\nRẽ nhánh theo biểu thức trạng thái (`state.*`, `game.*`, `in`, `&&`, `||`, `!`). Cũng dùng inline sau lựa chọn để ẩn lựa chọn khi sai.\n\n```storml\n#if !flags.met_moi\n  moi: Khách lạ!\n#else\n  moi: Lại gặp ngươi rồi!\n#end\n```",
        "#end" => "**`#end`** *(Kết thúc khối)*\n\nĐóng các khối mở bởi `#if`, `#roll`, `#passive`, `#interject`, hoặc `#select`.",
        "#set" => "**`#set`** *(Gán trạng thái)*\n\nThay đổi biến `state.*` (`=`, `+=`, `-=`). Hỗ trợ `bool`, `int`, `float`, `str`, và `set` (thêm/xóa phần tử). Cấm ghi vào `game.*` (`E008`).\n\n```storml\n#set flags.met_moi = true\n#set components += \"fire:0\"\n#set approval.bandit += 2\n```",
        "#emit" => "**`#emit`** *(Sự kiện Game Engine)*\n\nĐẩy sự kiện có cấu trúc ra hàng đợi trả về cho Engine xử lý (âm thanh, học chữ, vào combat, thành tựu).\n\n```storml\n#emit learn_component(glyph: \"fire\", index: 0)\n#emit combat_start(enemy: \"bandit\", enemy_ambush: true)\n```",
        "#roll" => "**`#roll`** *(Active Skill Check — kiểu BG3)*\n\nGieo xúc xắc (mặc định `1d20` từ `storml.toml`) so với `dc`. Bắt buộc có `#on success` và `#on failure`; `#on crit_success` và `#on crit_failure` là tùy chọn.\n\n**Tham số:** `skill`, `dc`, `advantage_if`, `disadvantage_if`, `bonus`.\n\n```storml\n#roll skill: persuasion, dc: 14, advantage_if: flags.clue, bonus: stats.charisma_mod\n#on success\n  bandit: Được thôi.\n#on failure\n  bandit: Không đời nào!\n#end\n```",
        "#on" => "**`#on <outcome>`** *(Nhánh kết quả xúc xắc)*\n\nDùng trong `#roll` (`crit_success`, `success`, `failure`, `crit_failure`) hoặc nhánh thất bại tùy chọn `#on failure` trong `#passive`.",
        "#passive" => "**`#passive`** *(Passive Background Check — kiểu BG3)*\n\nKiểm tra kỹ năng ngầm giữa dòng thoại không cắt mạch đọc (như Perception / Insight). Phần thân chạy khi thành công; `#on failure` là tùy chọn.\n\n```storml\n#passive skill: insight, dc: 12\n  > [Thấu cảm — Thành công] Bạn nhận ra vết chai trên tay hắn.\n  #set clues += \"bandit_is_ca\"\n#end\n```",
        "#interject" | "#when" => "**`#interject` + `#when`** *(Đồng đội / Hồn chen lời)*\n\nChọn đúng **1 nhánh** thỏa điều kiện có `priority` cao nhất để chen lời giữa hội thoại.\n\n```storml\n#interject\n#when \"ca\" in active_spirits, priority: 20\n  ca: ... Ngươi đừng nhìn ta.\n#when \"soi\" in active_spirits, priority: 10\n  soi: Mũi đao hắn rất lạ.\n#end\n```",
        "#select" | "#case" | "#default" => "**`#select <mode>`** *(Chọn câu thoại động / Barks)*\n\nChọn một `#case` thỏa điều kiện theo chế độ: `priority`, `sequence`, `cycle`, `shuffle`, hoặc `random`. Nếu không case nào thỏa thì chạy `#default`.\n\n```storml\n#select shuffle\n#case\n  moi: Cháy lên nào!\n#case\n  moi: Giữ cho ấm tay!\n#end\n```",
        "#require" => "**`#require(cond, reason: \"...\")`** *(Điều kiện khóa lựa chọn)*\n\nGắn trên dòng lựa chọn: khi `cond` sai, lựa chọn vẫn hiện ở trạng thái **bị khóa (disabled)** kèm `reason` (hoặc ẩn nếu `lock_display = \"hidden\"`).\n\n```storml\n+ [Mở cửa] #require(\"fake_seal\" in inventory, reason: \"Cần Ấn Đồng\") -> .open\n```",

        // Special targets & enum values
        "END" => "**`END`** *(Điểm kết thúc)*\n\nKết thúc phiên hội thoại hiện tại (`-> END`).",
        "RETURN" => "**`RETURN`** *(Quay về nơi gọi)*\n\nTrả luồng thực thi về đúng dòng sau lệnh gọi thoại con `=> node` (`-> RETURN`).",
        "crit_success" => "**`crit_success`** — Nhánh thành công chí mạng trong `#roll` (mặc định ra `20` trên `1d20`). Nếu không viết, tự gộp vào `success`.",
        "crit_failure" => "**`crit_failure`** — Nhánh thất bại chí mạng trong `#roll` (mặc định ra `1` trên `1d20`). Nếu không viết, tự gộp vào `failure`.",
        "priority" => "**`priority`** *(Select mode)* — Chạy `#case` đầu tiên thỏa điều kiện.",
        "sequence" => "**`sequence`** *(Select mode)* — Chạy lần lượt từng `#case` qua mỗi lần gọi và dừng ở case cuối.",
        "cycle" => "**`cycle`** *(Select mode)* — Xoay vòng lần lượt từng `#case`, hết thì quay lại đầu.",
        "shuffle" | "random" => "**`shuffle` / `random`** *(Select mode)* — Chọn ngẫu nhiên trong các `#case` hợp lệ (rất hợp cho tiếng vọng bùa / barks).",

        // Built-in functions
        "ruby" => "**`ruby(base, gloss)`** *(Built-in Function)*\n\nHiển thị chú âm / nghĩa cho chữ Hán-Nôm (ví dụ `{ruby(\"火\", \"hỏa\")}` → `火 (hỏa)`).",
        "len" => "**`len(x)`** *(Built-in Function)*\n\nTrả về số phần tử của `set` hoặc số ký tự của chuỗi `str`.",
        "has" => "**`has(set, item)`** *(Built-in Function)*\n\nKiểm tra `item` có nằm trong tập `set` hay không (tương đương `item in set`).",
        "min" => "**`min(a, b)`** *(Built-in Function)* — Trả về giá trị nhỏ hơn giữa hai số.",
        "max" => "**`max(a, b)`** *(Built-in Function)* — Trả về giá trị lớn hơn giữa hai số.",
        _ => return None,
    })
}

fn word_at(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = col.min(chars.len().saturating_sub(1));
    let ok = |c: char| c == '_' || c == '.' || c.is_alphanumeric();
    let prefix = |c: char| c == '@' || c == '#';
    if !ok(chars[idx]) && !prefix(chars[idx]) {
        return None;
    }
    let mut s = idx;
    while s > 0 && ok(chars[s - 1]) {
        s -= 1;
    }
    if s > 0 && prefix(chars[s - 1]) {
        s -= 1;
    }
    let mut e = idx + 1;
    while e < chars.len() && ok(chars[e]) {
        e += 1;
    }
    let word: String = chars[s..e].iter().collect();
    if word == "#" || word == "@" { None } else { Some(word) }
}

fn extract_pos(params: &Value) -> Option<(PathBuf, u32, u32)> {
    let uri = params.pointer("/textDocument/uri")?.as_str()?;
    let line = params.pointer("/position/line")?.as_u64()? as u32;
    let col = params.pointer("/position/character")?.as_u64()? as u32;
    Some((uri_to_path(uri)?, line, col))
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://")?;
    let decoded = percent_decode(raw);
    // Windows URIs look like `file:///C:/Users/...` -> strip leading `/` before drive letter.
    let clean = if decoded.len() >= 3 && decoded.starts_with('/') && decoded.as_bytes()[2] == b':' {
        &decoded[1..]
    } else {
        &decoded
    };
    Some(PathBuf::from(clean))
}

pub fn path_to_uri(path: &Path) -> String {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy().replace('\\', "/");
    // Strip Windows extended-length prefix `//?/`.
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    let prefix = if s.starts_with('/') { "file://" } else { "file:///" };
    format!("{prefix}{}", s.replace(' ', "%20"))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn read_message<R: BufRead>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut len: Option<usize> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(v) = trimmed.strip_prefix("Content-Length:").or_else(|| trimmed.strip_prefix("content-length:")) {
            len = v.trim().parse().ok();
        }
    }
    let Some(len) = len else { return Ok(None) };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    serde_json::from_slice(&buf)
        .map(Some)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn write_message<W: Write>(writer: &mut W, val: &Value) -> io::Result<()> {
    let body = serde_json::to_string(val).unwrap();
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(v: Value) -> Vec<u8> {
        let s = serde_json::to_string(&v).unwrap();
        format!("Content-Length: {}\r\n\r\n{s}", s.len()).into_bytes()
    }

    #[test]
    fn lsp_initialize_diagnostics_and_completion() {
        let mut input = Vec::new();
        input.extend(frame(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})));
        input.extend(frame(json!({
            "jsonrpc":"2.0",
            "method":"textDocument/didOpen",
            "params":{
                "textDocument":{
                    "uri":"file:///tmp/test.storml",
                    "languageId":"storml",
                    "version":1,
                    "text":"# intro\n@entry\nmoi: hello\n-> missing_node\n"
                }
            }
        })));
        input.extend(frame(json!({
            "jsonrpc":"2.0",
            "id":2,
            "method":"textDocument/completion",
            "params":{
                "textDocument":{"uri":"file:///tmp/test.storml"},
                "position":{"line":3,"character":3}
            }
        })));
        input.extend(frame(json!({"jsonrpc":"2.0","id":3,"method":"shutdown"})));
        input.extend(frame(json!({"jsonrpc":"2.0","method":"exit"})));

        let mut out = Vec::new();
        let mut srv = LspServer::new();
        srv.serve(&mut &input[..], &mut out).unwrap();
        let s = String::from_utf8(out).unwrap();
        assert!(s.contains("\"completionProvider\""), "missing init capabilities: {s}");
        assert!(s.contains("E003"), "missing E003 diagnostic: {s}");
        assert!(s.contains("\"END\""), "missing arrow completion: {s}");
    }

    #[test]
    fn lsp_hover_docs_for_tags_and_directives() {
        let mut input = Vec::new();
        input.extend(frame(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})));
        input.extend(frame(json!({
            "jsonrpc":"2.0",
            "method":"textDocument/didOpen",
            "params":{
                "textDocument":{
                    "uri":"file:///tmp/hover.storml",
                    "languageId":"storml",
                    "version":1,
                    "text":"# bark\n@bubble(priority: 5)\nmoi: {ruby(\"火\", \"hỏa\")}\n"
                }
            }
        })));
        // Hover over `@bubble`
        input.extend(frame(json!({
            "jsonrpc":"2.0","id":2,"method":"textDocument/hover",
            "params":{"textDocument":{"uri":"file:///tmp/hover.storml"},"position":{"line":1,"character":2}}
        })));
        // Hover over `ruby`
        input.extend(frame(json!({
            "jsonrpc":"2.0","id":3,"method":"textDocument/hover",
            "params":{"textDocument":{"uri":"file:///tmp/hover.storml"},"position":{"line":2,"character":7}}
        })));
        input.extend(frame(json!({"jsonrpc":"2.0","id":4,"method":"shutdown"})));
        input.extend(frame(json!({"jsonrpc":"2.0","method":"exit"})));

        let mut out = Vec::new();
        let mut srv = LspServer::new();
        srv.serve(&mut &input[..], &mut out).unwrap();
        let s = String::from_utf8(out).unwrap();
        // Default language is English (`en`).
        assert!(s.contains("Non-blocking Overhead Bubble"), "missing @bubble hover: {s}");
        assert!(s.contains("Formats a base glyph"), "missing en ruby hover: {s}");

        // Explicit Vietnamese (`vi`) via LspServer::with_lang.
        let mut out_vi = Vec::new();
        let mut srv_vi = LspServer::with_lang(Some("vi".into()));
        srv_vi.serve(&mut &input[..], &mut out_vi).unwrap();
        let s_vi = String::from_utf8(out_vi).unwrap();
        assert!(s_vi.contains("Hiển thị chú âm"), "missing vi ruby hover: {s_vi}");
    }
}
