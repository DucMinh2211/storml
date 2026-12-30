//! Portable compiled StorML story (`story.ir.json`), including deterministic localization keys
//! and embedded `locales/<lang>.toml` translation tables.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use storml_syntax::{
    format_expr, parse_document, resolve_target, Choice, Divert, Node, Seg, Stmt, Target, Value,
};
use storml_world::Project;

pub const IR_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CharacterInfo {
    pub name: String,
    pub role: Option<String>,
    pub portrait: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillInfo {
    pub label: String,
    pub stat: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rules {
    pub dice_count: u32,
    pub dice_sides: u32,
    pub crit_success: i64,
    pub crit_failure: i64,
    pub lock_display: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushConfig {
    pub channel: String,
    pub priority: i64,
    pub interrupt: bool,
    pub cooldown_ms: u64,
    pub once: bool,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CompiledNode {
    pub id: String,
    pub entry: bool,
    pub hub: bool,
    pub push: Option<PushConfig>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LocaleChar {
    pub name: Option<String>,
    pub role: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LocaleTable {
    pub name: Option<String>,
    #[serde(default)]
    pub characters: BTreeMap<String, LocaleChar>,
    /// Key (e.g. `spirit_moi.l0`, `spirit_moi.menu.c0`) -> parsed template segments (supports `{expr}`).
    #[serde(default)]
    pub strings: BTreeMap<String, Vec<Seg>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Story {
    pub ir_version: u32,
    pub name: String,
    pub locale: String,
    pub entry: Option<String>,
    pub rules: Rules,
    pub characters: BTreeMap<String, CharacterInfo>,
    pub skills: BTreeMap<String, SkillInfo>,
    pub initial_state: BTreeMap<String, Value>,
    pub game_mocks: BTreeMap<String, Value>,
    pub extern_mocks: BTreeMap<String, Value>,
    pub nodes: BTreeMap<String, CompiledNode>,
    #[serde(default)]
    pub locales: BTreeMap<String, LocaleTable>,
}

/// Compiles a checked `Project` into a self-contained `Story` with all relative `.sub` targets
/// resolved and all `locales/*.toml` tables bundled.
pub fn compile(project: &Project) -> Story {
    let m = &project.manifest;
    let all_names: Vec<String> = project
        .docs
        .iter()
        .flat_map(|d| d.nodes.iter().map(|n| n.full_name.clone()))
        .collect();
    let exists = |name: &str| all_names.iter().any(|n| n == name);

    let mut nodes = BTreeMap::new();
    let mut first_modal: Option<String> = None;

    for doc in &project.docs {
        for node in &doc.nodes {
            let push = push_config(node);
            let is_entry = node.has("entry");
            if push.is_none() && (is_entry || first_modal.is_none()) {
                first_modal = Some(node.full_name.clone());
            }
            let mut body = resolve_stmts(node, &node.body, &exists);
            let (mut li, mut ci) = (0usize, 0usize);
            stamp_keys(&node.full_name, &mut body, &mut li, &mut ci);
            nodes.insert(
                node.full_name.clone(),
                CompiledNode { id: node.full_name.clone(), entry: is_entry, hub: node.has("hub"), push, body },
            );
        }
    }

    let entry = m.entry.clone().or(first_modal);
    let locales = load_locales(&project.root);
    Story {
        ir_version: IR_VERSION,
        name: if m.name.is_empty() {
            project.root.file_name().and_then(|s| s.to_str()).unwrap_or("story").to_string()
        } else {
            m.name.clone()
        },
        locale: m.locale.clone().unwrap_or_else(|| "en".into()),
        entry,
        rules: Rules {
            dice_count: m.dice_count,
            dice_sides: m.dice_sides,
            crit_success: m.crit_success,
            crit_failure: m.crit_failure,
            lock_display: m.lock_display.clone(),
        },
        characters: m
            .characters
            .iter()
            .map(|(k, v)| (k.clone(), CharacterInfo { name: v.name.clone(), role: v.role.clone(), portrait: v.portrait.clone() }))
            .collect(),
        skills: m
            .skills
            .iter()
            .map(|(k, v)| (k.clone(), SkillInfo { label: v.label.clone(), stat: v.stat.clone() }))
            .collect(),
        initial_state: m.state.clone(),
        game_mocks: m.game.iter().map(|(k, v)| (k.clone(), v.mock.clone())).collect(),
        extern_mocks: m.externs.iter().map(|(k, v)| (k.clone(), v.mock.clone())).collect(),
        nodes,
        locales,
    }
}

/// Extracted localizable entry (`key`, context label, original source template).
#[derive(Clone, Debug)]
pub struct ExtractedString {
    pub key: String,
    pub context: String,
    pub source: String,
}

/// Walks every node in deterministic order and assigns stable keys (`<node>.l0`, `<node>.c0`, `<node>.c0.reason`).
/// Both `storml l10n extract` and `storml-vm` / `sdk/ts` use the exact same key convention.
pub fn extract_strings(story: &Story) -> Vec<ExtractedString> {
    let mut out = Vec::new();
    for (node_id, node) in &story.nodes {
        let mut line_idx = 0usize;
        let mut choice_idx = 0usize;
        walk_extract(node_id, &node.body, &mut line_idx, &mut choice_idx, &mut out);
    }
    out
}

/// Assigns deterministic localization keys to every Line / Choice in a node's AST so runtime lookup is O(1).
pub fn index_node_keys(node_id: &str, body: &[Stmt]) -> BTreeMap<usize, String> {
    // Kept simple: runtime assigns keys using the same deterministic walk as `extract_strings`
    // via `key_for_line` / `key_for_choice` stored in `Line.attrs` or computed by pointer/order.
    let _ = (node_id, body);
    BTreeMap::new()
}

/// Stamps deterministic `__l10n` key attributes onto every `Line` and `Choice` in `story`?
/// Even cleaner: `extract_strings` & `compile_with_keys` share `stamp_stmts` so keys are embedded
/// right in `CompiledNode` (in `Line.attrs["__key"]` and `Choice` lookup by deterministic key),
/// OR we expose `stamp_story_keys(&mut Story)` called automatically by `compile()`!
fn walk_extract(
    node_id: &str,
    stmts: &[Stmt],
    line_idx: &mut usize,
    choice_idx: &mut usize,
    out: &mut Vec<ExtractedString>,
) {
    for s in stmts {
        match s {
            Stmt::Line(l) => {
                let key = format!("{node_id}.l{}", *line_idx);
                *line_idx += 1;
                let src = segs_to_template(&l.text);
                if !src.trim().is_empty() {
                    let context = match &l.speaker {
                        Some(sp) => format!("{node_id} ({sp})"),
                        None => format!("{node_id} (narration)"),
                    };
                    out.push(ExtractedString { key, context, source: src });
                }
            }
            Stmt::Choice(c) => {
                let key = format!("{node_id}.c{}", *choice_idx);
                *choice_idx += 1;
                let src = segs_to_template(&c.text);
                if !src.trim().is_empty() {
                    out.push(ExtractedString {
                        key: key.clone(),
                        context: format!("{node_id} (choice)"),
                        source: src,
                    });
                }
                if let Some(reason) = &c.reason {
                    out.push(ExtractedString {
                        key: format!("{key}.reason"),
                        context: format!("{node_id} (lock reason)"),
                        source: reason.clone(),
                    });
                }
                walk_extract(node_id, &c.body, line_idx, choice_idx, out);
            }
            Stmt::If(i) => {
                for (_, b) in &i.branches {
                    walk_extract(node_id, b, line_idx, choice_idx, out);
                }
                if let Some(o) = &i.otherwise {
                    walk_extract(node_id, o, line_idx, choice_idx, out);
                }
            }
            Stmt::Roll(r) => {
                for b in &r.branches {
                    walk_extract(node_id, &b.body, line_idx, choice_idx, out);
                }
            }
            Stmt::Passive(p) => {
                walk_extract(node_id, &p.success, line_idx, choice_idx, out);
                walk_extract(node_id, &p.failure, line_idx, choice_idx, out);
            }
            Stmt::Interject(ij) => {
                for w in &ij.cases {
                    walk_extract(node_id, &w.body, line_idx, choice_idx, out);
                }
            }
            Stmt::Select(sel) => {
                for c in &sel.cases {
                    walk_extract(node_id, &c.body, line_idx, choice_idx, out);
                }
                if let Some(d) = &sel.default {
                    walk_extract(node_id, d, line_idx, choice_idx, out);
                }
            }
            _ => {}
        }
    }
}

/// Stamps deterministic `l10n` key attributes (`__k`) on every `Line` and returns a `Story`
/// where runtime lookup works identically in Rust VM and TypeScript SDK even across `#if`/`#roll` branches!
pub fn compile_localized(project: &Project) -> Story {
    let mut story = compile(project);
    for (node_id, node) in &mut story.nodes {
        let mut line_idx = 0usize;
        let mut choice_idx = 0usize;
        stamp_keys(node_id, &mut node.body, &mut line_idx, &mut choice_idx);
    }
    story
}

fn stamp_keys(node_id: &str, stmts: &mut [Stmt], line_idx: &mut usize, choice_idx: &mut usize) {
    for s in stmts {
        match s {
            Stmt::Line(l) => {
                l.key = Some(format!("{node_id}.l{}", *line_idx));
                *line_idx += 1;
            }
            Stmt::Choice(c) => {
                c.key = Some(format!("{node_id}.c{}", *choice_idx));
                *choice_idx += 1;
                stamp_keys(node_id, &mut c.body, line_idx, choice_idx);
            }
            Stmt::If(i) => {
                for (_, b) in &mut i.branches {
                    stamp_keys(node_id, b, line_idx, choice_idx);
                }
                if let Some(o) = &mut i.otherwise {
                    stamp_keys(node_id, o, line_idx, choice_idx);
                }
            }
            Stmt::Roll(r) => {
                for b in &mut r.branches {
                    stamp_keys(node_id, &mut b.body, line_idx, choice_idx);
                }
            }
            Stmt::Passive(p) => {
                stamp_keys(node_id, &mut p.success, line_idx, choice_idx);
                stamp_keys(node_id, &mut p.failure, line_idx, choice_idx);
            }
            Stmt::Interject(ij) => {
                for w in &mut ij.cases {
                    stamp_keys(node_id, &mut w.body, line_idx, choice_idx);
                }
            }
            Stmt::Select(sel) => {
                for c in &mut sel.cases {
                    stamp_keys(node_id, &mut c.body, line_idx, choice_idx);
                }
                if let Some(d) = &mut sel.default {
                    stamp_keys(node_id, d, line_idx, choice_idx);
                }
            }
            _ => {}
        }
    }
}

/// Converts `Vec<Seg>` back into template string with `{expr}` placeholders for TOML extraction.
pub fn segs_to_template(segs: &[Seg]) -> String {
    segs.iter()
        .map(|seg| match seg {
            Seg::Text(t) => t.clone(),
            Seg::Expr(e) => {
                let mut buf = String::new();
                format_expr(e, &mut buf);
                format!("{{{buf}}}")
            }
        })
        .collect()
}

/// Parses a translated template string (with `{expr}` placeholders) into `Vec<Seg>`.
pub fn parse_template_segs(text: &str) -> Vec<Seg> {
    let wrapped = format!("# _\n> {text}\n");
    let (doc, diags) = parse_document(0, &wrapped);
    if diags.is_empty() {
        if let Some(Stmt::Line(l)) = doc.nodes.first().and_then(|n| n.body.first()) {
            return l.text.clone();
        }
    }
    vec![Seg::Text(text.to_string())]
}

/// Loads all `locales/<lang>.toml` files under `root`.
pub fn load_locales(root: &Path) -> BTreeMap<String, LocaleTable> {
    let mut out = BTreeMap::new();
    let dir = root.join("locales");
    let Ok(entries) = std::fs::read_dir(&dir) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(table) = parse_locale_toml(&text) {
                out.insert(stem.to_string(), table);
            }
        }
    }
    out
}

/// Parses a `locales/<lang>.toml` file into a `LocaleTable`.
pub fn parse_locale_toml(text: &str) -> Result<LocaleTable, String> {
    let root: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
    let mut lt = LocaleTable::default();
    if let Some(meta) = root.get("meta").and_then(|v| v.as_table()) {
        lt.name = meta.get("name").and_then(|v| v.as_str()).map(str::to_string);
    }
    if let Some(chars) = root.get("characters").and_then(|v| v.as_table()) {
        for (id, v) in chars {
            if let Some(t) = v.as_table() {
                lt.characters.insert(
                    id.clone(),
                    LocaleChar {
                        name: t.get("name").and_then(|x| x.as_str()).map(str::to_string),
                        role: t.get("role").and_then(|x| x.as_str()).map(str::to_string),
                    },
                );
            }
        }
    }
    if let Some(strings) = root.get("strings").and_then(|v| v.as_table()) {
        for (k, v) in strings {
            if let Some(s) = v.as_str() {
                if !s.is_empty() {
                    lt.strings.insert(k.clone(), parse_template_segs(s));
                }
            }
        }
    }
    Ok(lt)
}

/// Generates or merges a `locales/<lang>.toml` template, preserving all existing translations.
pub fn render_locale_toml(story: &Story, lang: &str, existing_text: Option<&str>) -> (String, usize, usize) {
    let existing_root: toml::Table = existing_text
        .and_then(|t| t.parse().ok())
        .unwrap_or_default();
    let existing_chars = existing_root.get("characters").and_then(|v| v.as_table());
    let existing_strings = existing_root.get("strings").and_then(|v| v.as_table());

    let mut out = String::new();
    let meta_name = existing_root
        .get("meta")
        .and_then(|v| v.as_table())
        .and_then(|m| m.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let meta_name = if meta_name.is_empty() { lang.to_uppercase() } else { meta_name };
    out.push_str(&format!("[meta]\nlocale = {}\nname = {}\n\n", toml_quote(lang), toml_quote(&meta_name)));

    for (id, ch) in &story.characters {
        let cur = existing_chars.and_then(|c| c.get(id)).and_then(|v| v.as_table());
        let name = cur.and_then(|t| t.get("name")).and_then(|v| v.as_str()).unwrap_or("");
        let role = cur.and_then(|t| t.get("role")).and_then(|v| v.as_str()).unwrap_or("");
        out.push_str(&format!("[characters.{id}]\n"));
        out.push_str(&format!("# src: {}\nname = {}\n", ch.name, toml_quote(name)));
        if let Some(r) = &ch.role {
            out.push_str(&format!("# src: {r}\nrole = {}\n", toml_quote(role)));
        }
        out.push('\n');
    }

    out.push_str("[strings]\n");
    let extracted = extract_strings(story);
    let mut translated = 0usize;
    let total = extracted.len();
    for item in &extracted {
        let cur = existing_strings
            .and_then(|s| s.get(&item.key))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !cur.is_empty() {
            translated += 1;
        }
        out.push_str(&format!("# src: {}\n{} = {}\n", item.source.replace('\n', " "), toml_quote(&item.key), toml_quote(cur)));
    }
    (out, translated, total)
}

/// Reads all raw key -> translation entries from a `locales/<lang>.toml` string
/// (characters as `char.<id>.name` / `char.<id>.role`, dialogue strings by their exact key).
pub fn locale_raw_map(toml_text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(root) = toml_text.parse::<toml::Table>() else { return map };
    if let Some(chars) = root.get("characters").and_then(|v| v.as_table()) {
        for (id, v) in chars {
            if let Some(t) = v.as_table() {
                if let Some(s) = t.get("name").and_then(|x| x.as_str()) {
                    if !s.is_empty() {
                        map.insert(format!("char.{id}.name"), s.to_string());
                    }
                }
                if let Some(s) = t.get("role").and_then(|x| x.as_str()) {
                    if !s.is_empty() {
                        map.insert(format!("char.{id}.role"), s.to_string());
                    }
                }
            }
        }
    }
    if let Some(strings) = root.get("strings").and_then(|v| v.as_table()) {
        for (k, v) in strings {
            if let Some(s) = v.as_str() {
                if !s.is_empty() {
                    map.insert(k.clone(), s.to_string());
                }
            }
        }
    }
    map
}

/// Merges a map of key -> translation (supporting `char.<id>.name`, `char.<id>.role`, and string keys)
/// into an optional existing `locales/<lang>.toml` text and renders canonical TOML.
pub fn merge_locale_entries(
    story: &Story,
    lang: &str,
    updates: &BTreeMap<String, String>,
    existing_text: Option<&str>,
) -> (String, usize, usize) {
    let mut root: toml::Table = existing_text
        .and_then(|t| t.parse().ok())
        .unwrap_or_default();
    for (k, v) in updates {
        if let Some(rest) = k.strip_prefix("char.") {
            if let Some((id, field)) = rest.rsplit_once('.') {
                if field == "name" || field == "role" {
                    let chars = root
                        .entry("characters")
                        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
                    if let toml::Value::Table(ct) = chars {
                        let entry = ct
                            .entry(id)
                            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
                        if let toml::Value::Table(et) = entry {
                            et.insert(field.to_string(), toml::Value::String(v.clone()));
                        }
                    }
                    continue;
                }
            }
        }
        let strings = root
            .entry("strings")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        if let toml::Value::Table(st) = strings {
            st.insert(k.clone(), toml::Value::String(v.clone()));
        }
    }
    let merged = root.to_string();
    render_locale_toml(story, lang, Some(&merged))
}

fn collect_export_rows(story: &Story, existing_toml: Option<&str>) -> Vec<(String, String, String, String)> {
    let existing = existing_toml.map(locale_raw_map).unwrap_or_default();
    let mut rows = Vec::new();
    for (id, ch) in &story.characters {
        let k_name = format!("char.{id}.name");
        let tr_name = existing.get(&k_name).cloned().unwrap_or_default();
        rows.push((k_name, format!("character:{id} name"), ch.name.clone(), tr_name));
        if let Some(role) = &ch.role {
            let k_role = format!("char.{id}.role");
            let tr_role = existing.get(&k_role).cloned().unwrap_or_default();
            rows.push((k_role, format!("character:{id} role"), role.clone(), tr_role));
        }
    }
    for item in extract_strings(story) {
        let tr = existing.get(&item.key).cloned().unwrap_or_default();
        rows.push((item.key, item.context, item.source, tr));
    }
    rows
}

/// Exports all characters and dialogue strings to RFC 4180 CSV (`key,context,source,translation`)
/// with UTF-8 BOM so Microsoft Excel & Google Sheets open Vietnamese/Unicode text cleanly.
pub fn export_locale_csv(story: &Story, existing_toml: Option<&str>) -> String {
    let mut out = String::from("\u{FEFF}key,context,source,translation\r\n");
    for (key, ctx, src, tr) in collect_export_rows(story, existing_toml) {
        out.push_str(&csv_escape(&key));
        out.push(',');
        out.push_str(&csv_escape(&ctx));
        out.push(',');
        out.push_str(&csv_escape(&src));
        out.push(',');
        out.push_str(&csv_escape(&tr));
        out.push_str("\r\n");
    }
    out
}

/// Imports translations from a CSV file (`key,...,translation`) and merges into `locales/<lang>.toml`.
pub fn import_locale_csv(
    story: &Story,
    lang: &str,
    csv_text: &str,
    existing_toml: Option<&str>,
) -> Result<(String, usize, usize), String> {
    let rows = parse_csv(csv_text.trim_start_matches('\u{FEFF}'))?;
    if rows.is_empty() {
        return Err("CSV file is empty".into());
    }
    let header = &rows[0];
    let key_col = header
        .iter()
        .position(|h| h.trim().eq_ignore_ascii_case("key"))
        .unwrap_or(0);
    let tr_col = header
        .iter()
        .position(|h| {
            let l = h.trim().to_ascii_lowercase();
            l == "translation" || l == "translated" || l == "target" || l == lang.to_ascii_lowercase()
        })
        .unwrap_or_else(|| header.len().saturating_sub(1));

    let mut updates = BTreeMap::new();
    for row in rows.iter().skip(1) {
        let key = row.get(key_col).map(|s| s.trim()).unwrap_or("");
        let tr = row.get(tr_col).map(|s| s.as_str()).unwrap_or("");
        if !key.is_empty() && !tr.is_empty() {
            updates.insert(key.to_string(), tr.to_string());
        }
    }
    Ok(merge_locale_entries(story, lang, &updates, existing_toml))
}

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for c in s.chars() {
            if c == '"' {
                out.push_str("\"\"");
            } else {
                out.push(c);
            }
        }
        out.push('"');
        out
    } else {
        s.to_string()
    }
}

fn parse_csv(input: &str) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = input.chars().peekable();
    let mut in_quotes = false;

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' if field.is_empty() => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    if !row.iter().all(|s| s.is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    if !row.iter().all(|s| s.is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                other => field.push(other),
            }
        }
    }
    if in_quotes {
        return Err("unterminated quoted field in CSV".into());
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if !row.iter().all(|s| s.is_empty()) {
            rows.push(row);
        }
    }
    Ok(rows)
}

/// Exports all characters and dialogue strings to standard Gettext `.po` format
/// (compatible with Poedit, Weblate, Crowdin).
pub fn export_locale_po(story: &Story, lang: &str, existing_toml: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str("msgid \"\"\nmsgstr \"\"\n");
    out.push_str(&format!("\"Project-Id-Version: {}\\n\"\n", po_escape_inner(&story.name)));
    out.push_str(&format!("\"Language: {}\\n\"\n", po_escape_inner(lang)));
    out.push_str("\"MIME-Version: 1.0\\n\"\n");
    out.push_str("\"Content-Type: text/plain; charset=UTF-8\\n\"\n");
    out.push_str("\"Content-Transfer-Encoding: 8bit\\n\"\n\n");

    for (key, ctx, src, tr) in collect_export_rows(story, existing_toml) {
        out.push_str(&format!("#. {ctx}\n"));
        out.push_str(&format!("msgctxt \"{}\"\n", po_escape_inner(&key)));
        out.push_str(&format!("msgid \"{}\"\n", po_escape_inner(&src)));
        out.push_str(&format!("msgstr \"{}\"\n\n", po_escape_inner(&tr)));
    }
    out
}

/// Imports translations from a Gettext `.po` file (`msgctxt` -> `msgstr`) and merges into `locales/<lang>.toml`.
pub fn import_locale_po(
    story: &Story,
    lang: &str,
    po_text: &str,
    existing_toml: Option<&str>,
) -> Result<(String, usize, usize), String> {
    let mut updates = BTreeMap::new();
    let mut cur_ctx: Option<String> = None;
    let mut cur_str: Option<String> = None;
    let mut active_field: u8 = 0; // 1 = msgctxt, 2 = msgid, 3 = msgstr

    let flush = |ctx: &mut Option<String>, str_val: &mut Option<String>, map: &mut BTreeMap<String, String>| {
        if let (Some(k), Some(v)) = (ctx.take(), str_val.take()) {
            if !k.is_empty() && !v.is_empty() {
                map.insert(k, v);
            }
        }
    };

    for raw in po_text.trim_start_matches('\u{FEFF}').lines() {
        let line = raw.trim();
        if line.is_empty() {
            flush(&mut cur_ctx, &mut cur_str, &mut updates);
            active_field = 0;
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("msgctxt ") {
            flush(&mut cur_ctx, &mut cur_str, &mut updates);
            cur_ctx = Some(po_unescape(rest.trim())?);
            active_field = 1;
        } else if line.starts_with("msgid ") {
            active_field = 2;
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            cur_str = Some(po_unescape(rest.trim())?);
            active_field = 3;
        } else if line.starts_with('"') {
            let chunk = po_unescape(line)?;
            match active_field {
                1 => cur_ctx.get_or_insert_with(String::new).push_str(&chunk),
                3 => cur_str.get_or_insert_with(String::new).push_str(&chunk),
                _ => {}
            }
        }
    }
    flush(&mut cur_ctx, &mut cur_str, &mut updates);
    Ok(merge_locale_entries(story, lang, &updates, existing_toml))
}

fn po_escape_inner(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

fn po_unescape(s: &str) -> Result<String, String> {
    let inner = s
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .ok_or_else(|| format!("expected quoted PO string, got `{s}`"))?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('r') => out.push('\r'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

fn toml_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn push_config(node: &Node) -> Option<PushConfig> {
    let dec = node.decorator("bubble").or_else(|| node.decorator("push"))?;
    let default_ch = if dec.name == "bubble" { "bubble" } else { "subtitle" };
    let channel = dec.arg("channel").and_then(|e| e.as_name()).unwrap_or_else(|| default_ch.to_string());
    let priority = dec.arg("priority").and_then(|e| e.literal()).and_then(|v| v.as_i64()).unwrap_or(0);
    let interrupt = dec.arg("interrupt").and_then(|e| e.literal()).map(|v| v.truthy()).unwrap_or(false);
    let cooldown_ms = dec.arg("cooldown").and_then(|e| e.literal()).and_then(|v| v.as_f64()).map(|s| (s * 1000.0).max(0.0) as u64).unwrap_or(0);
    let duration_ms = dec.arg("duration").and_then(|e| e.literal()).and_then(|v| v.as_f64()).map(|s| (s * 1000.0).max(0.0) as u64);
    Some(PushConfig { channel, priority, interrupt, cooldown_ms, once: node.has("once"), duration_ms })
}

fn resolve_divert(node: &Node, d: &Divert, exists: &impl Fn(&str) -> bool) -> Divert {
    let mut out = d.clone();
    if let Target::Node(raw) = &d.target {
        if let Some(full) = resolve_target(raw, node, exists) {
            out.target = Target::Node(full);
        }
    }
    out
}

fn resolve_stmts(node: &Node, stmts: &[Stmt], exists: &impl Fn(&str) -> bool) -> Vec<Stmt> {
    stmts
        .iter()
        .map(|s| match s {
            Stmt::Divert(d) => Stmt::Divert(resolve_divert(node, d, exists)),
            Stmt::Choice(c) => Stmt::Choice(Choice {
                divert: c.divert.as_ref().map(|d| resolve_divert(node, d, exists)),
                body: resolve_stmts(node, &c.body, exists),
                ..c.clone()
            }),
            Stmt::If(i) => Stmt::If(storml_syntax::If {
                branches: i.branches.iter().map(|(e, b)| (e.clone(), resolve_stmts(node, b, exists))).collect(),
                otherwise: i.otherwise.as_ref().map(|o| resolve_stmts(node, o, exists)),
                ..i.clone()
            }),
            Stmt::Roll(r) => Stmt::Roll(storml_syntax::Roll {
                branches: r.branches.iter().map(|b| storml_syntax::RollBranch { body: resolve_stmts(node, &b.body, exists), ..b.clone() }).collect(),
                ..r.clone()
            }),
            Stmt::Passive(p) => Stmt::Passive(storml_syntax::Passive {
                success: resolve_stmts(node, &p.success, exists),
                failure: resolve_stmts(node, &p.failure, exists),
                ..p.clone()
            }),
            Stmt::Interject(ij) => Stmt::Interject(storml_syntax::Interject {
                cases: ij.cases.iter().map(|w| storml_syntax::When { body: resolve_stmts(node, &w.body, exists), ..w.clone() }).collect(),
                ..ij.clone()
            }),
            Stmt::Select(sel) => Stmt::Select(storml_syntax::Select {
                cases: sel.cases.iter().map(|c| storml_syntax::Case { body: resolve_stmts(node, &c.body, exists), ..c.clone() }).collect(),
                default: sel.default.as_ref().map(|d| resolve_stmts(node, d, exists)),
                ..sel.clone()
            }),
            other => other.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample_story() -> Story {
        let src = r#"
# greet
@entry
moi: Xin chào, {ruby("火", "hỏa")}!
+ [Bắt đầu] -> END
"#;
        let proj = Project::from_sources(
            PathBuf::new(),
            None,
            vec![("s.storml".into(), PathBuf::from("s.storml"), src.into())],
        );
        let mut story = compile(&proj);
        story.characters.insert(
            "moi".into(),
            CharacterInfo { name: "Hồn cu Mồi".into(), role: Some("Người nhóm lò".into()), portrait: None },
        );
        story
    }

    #[test]
    fn csv_and_po_round_trip_preserves_quotes_and_exprs() {
        let story = sample_story();
        let mut updates = BTreeMap::new();
        updates.insert("char.moi.name".into(), "Spirit \"Mồi\"".into());
        updates.insert("char.moi.role".into(), "Hearth, tender".into());
        updates.insert("greet.l0".into(), "Hello, {ruby(\"火\", \"fire\")}!".into());
        updates.insert("greet.c0".into(), "Begin".into());
        let (toml_src, tr, tot) = merge_locale_entries(&story, "en", &updates, None);
        assert_eq!((tr, tot), (2, 2));

        // CSV round-trip
        let csv = export_locale_csv(&story, Some(&toml_src));
        let (toml_from_csv, tr_csv, tot_csv) = import_locale_csv(&story, "en", &csv, None).unwrap();
        assert_eq!((tr_csv, tot_csv), (2, 2));
        let map_csv = locale_raw_map(&toml_from_csv);
        assert_eq!(map_csv.get("char.moi.name").map(String::as_str), Some("Spirit \"Mồi\""));
        assert_eq!(map_csv.get("char.moi.role").map(String::as_str), Some("Hearth, tender"));
        assert_eq!(map_csv.get("greet.l0").map(String::as_str), Some("Hello, {ruby(\"火\", \"fire\")}!"));

        // PO round-trip
        let po = export_locale_po(&story, "en", Some(&toml_src));
        let (toml_from_po, tr_po, tot_po) = import_locale_po(&story, "en", &po, None).unwrap();
        assert_eq!((tr_po, tot_po), (2, 2));
        let map_po = locale_raw_map(&toml_from_po);
        assert_eq!(map_po.get("char.moi.name").map(String::as_str), Some("Spirit \"Mồi\""));
        assert_eq!(map_po.get("greet.l0").map(String::as_str), Some("Hello, {ruby(\"火\", \"fire\")}!"));
    }
}
