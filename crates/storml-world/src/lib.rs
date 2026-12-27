//! The story base folder (docs/design.md §4): `storml.toml` plus every `*.storml` / `*.storml.md`
//! under the root. Like Typst's `World`, CLI, checker, VM and LSP all read sources through `Project`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use storml_syntax::{parse_document, Diagnostic, Document, Span, Value};

pub const MANIFEST: &str = "storml.toml";
/// File id used in spans that point into `storml.toml`.
pub const MANIFEST_FILE: u32 = u32::MAX;

#[derive(Clone, Debug)]
pub struct SourceFile {
    pub id: u32,
    pub path: PathBuf,
    /// Path relative to the project root, with `/` separators.
    pub rel: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Skill {
    pub label: String,
    /// Base ability; its modifier is read from the `stats.<stat>_mod` variable.
    pub stat: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Character {
    pub name: String,
    pub role: Option<String>,
    pub portrait: Option<String>,
}

/// A read-only value the engine provides, with the mock used when playing in the CLI.
#[derive(Clone, Debug)]
pub struct GameVar {
    pub ty: String,
    pub mock: Value,
}

#[derive(Clone, Debug)]
pub struct ExternFn {
    pub args: Vec<String>,
    pub ret: String,
    pub mock: Value,
}

#[derive(Clone, Debug)]
pub struct Manifest {
    /// Whether a `storml.toml` exists. Without one, the project is zero-config.
    pub present: bool,
    pub name: String,
    pub entry: Option<String>,
    pub locale: Option<String>,
    /// Undeclared variables are errors rather than warnings.
    pub strict: bool,
    pub dice_count: u32,
    pub dice_sides: u32,
    pub crit_success: i64,
    pub crit_failure: i64,
    /// `disabled` (show locked choices greyed out) or `hidden`.
    pub lock_display: String,
    pub skills: BTreeMap<String, Skill>,
    pub characters: BTreeMap<String, Character>,
    /// Initial story state, flattened: `[state.flags] met = false` is `flags.met`.
    pub state: BTreeMap<String, Value>,
    /// 1-based line number of each declared state key in `storml.toml` (for precise `W004` spans).
    pub state_lines: BTreeMap<String, u32>,
    pub game: BTreeMap<String, GameVar>,
    pub externs: BTreeMap<String, ExternFn>,
    /// Event name -> argument name -> type (`str`, `int?`, ...).
    pub events: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            present: false,
            name: String::new(),
            entry: None,
            locale: None,
            strict: false,
            dice_count: 1,
            dice_sides: 20,
            crit_success: 20,
            crit_failure: 1,
            lock_display: "disabled".into(),
            skills: BTreeMap::new(),
            characters: BTreeMap::new(),
            state: BTreeMap::new(),
            state_lines: BTreeMap::new(),
            game: BTreeMap::new(),
            externs: BTreeMap::new(),
            events: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Project {
    pub root: PathBuf,
    pub manifest: Manifest,
    pub manifest_text: Option<String>,
    pub files: Vec<SourceFile>,
    pub docs: Vec<Document>,
    /// Manifest and parse diagnostics.
    pub diagnostics: Vec<Diagnostic>,
}

pub fn is_story_file(name: &str) -> bool {
    name.ends_with(".storml") || name.ends_with(".storml.md")
}

/// Finds the project root for a file by walking up for `storml.toml`, or falling back to its directory.
pub fn find_root(path: &Path) -> PathBuf {
    let start = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    let mut cur = Some(start);
    while let Some(dir) = cur {
        if dir.join(MANIFEST).is_file() {
            return dir.to_path_buf();
        }
        cur = dir.parent();
    }
    start.to_path_buf()
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        if path.is_dir() {
            if !name.starts_with('.') && name != "target" && name != "node_modules" {
                collect(&path, out);
            }
        } else if is_story_file(&name) {
            out.push(path);
        }
    }
}

impl Project {
    /// Loads a story base folder, or a single story file (with `storml.toml` beside it, if any).
    pub fn load(path: &Path) -> Result<Project, String> {
        Self::load_with_overlays(path, &BTreeMap::new())
    }

    /// Loads a folder or file, overriding any path present in `overlays` (used by LSP for unsaved buffers).
    pub fn load_with_overlays(path: &Path, overlays: &BTreeMap<PathBuf, String>) -> Result<Project, String> {
        let is_dir = match std::fs::metadata(path) {
            Ok(meta) => meta.is_dir(),
            Err(_) if overlays.keys().any(|k| same_path(k, path)) => false,
            Err(e) => return Err(format!("cannot open {}: {e}", path.display())),
        };
        let (root, mut paths) = if is_dir {
            let mut v = Vec::new();
            collect(path, &mut v);
            v.sort();
            (path.to_path_buf(), v)
        } else {
            let root = find_root(path);
            let mut v = Vec::new();
            if root.join(MANIFEST).is_file() {
                collect(&root, &mut v);
                if !v.iter().any(|p| p == path) {
                    v.push(path.to_path_buf());
                }
                v.sort();
            } else {
                v.push(path.to_path_buf());
            }
            (root, v)
        };
        for p in overlays.keys() {
            if p.starts_with(&root)
                && p.file_name().and_then(|n| n.to_str()).is_some_and(is_story_file)
                && !paths.iter().any(|existing| same_path(existing, p))
            {
                paths.push(p.clone());
            }
        }
        paths.sort();

        let manifest_path = root.join(MANIFEST);
        let manifest_text = overlays
            .iter()
            .find(|(k, _)| same_path(k, &manifest_path))
            .map(|(_, v)| v.clone())
            .or_else(|| std::fs::read_to_string(&manifest_path).ok());

        let mut sources = Vec::new();
        for p in paths {
            let text = match overlays.iter().find(|(k, _)| same_path(k, &p)) {
                Some((_, v)) => v.clone(),
                None => std::fs::read_to_string(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?,
            };
            let rel = p.strip_prefix(&root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            sources.push((rel, p, text));
        }
        Ok(Self::from_sources(root, manifest_text, sources))
    }

    /// Builds a project from in-memory sources (tests, editors with unsaved buffers).
    pub fn from_sources(root: PathBuf, manifest_text: Option<String>, sources: Vec<(String, PathBuf, String)>) -> Project {
        let mut diagnostics = Vec::new();
        let manifest = match &manifest_text {
            None => Manifest::default(),
            Some(text) => parse_manifest(text).unwrap_or_else(|(line, msg)| {
                diagnostics.push(Diagnostic::error("E009", Span::new(MANIFEST_FILE, line, 1, 1), msg));
                Manifest { present: true, ..Manifest::default() }
            }),
        };
        let mut files = Vec::new();
        let mut docs = Vec::new();
        for (i, (rel, path, text)) in sources.into_iter().enumerate() {
            let (doc, d) = parse_document(i as u32, &text);
            diagnostics.extend(d);
            docs.push(doc);
            files.push(SourceFile { id: i as u32, path, rel, text });
        }
        Project { root, manifest, manifest_text, files, docs, diagnostics }
    }

    pub fn file_id_of(&self, path: &Path) -> Option<u32> {
        self.files.iter().find(|f| same_path(&f.path, path)).map(|f| f.id)
    }

    pub fn file_name(&self, id: u32) -> &str {
        if id == MANIFEST_FILE {
            MANIFEST
        } else {
            self.files.get(id as usize).map_or("?", |f| f.rel.as_str())
        }
    }

    pub fn line_text(&self, id: u32, line: u32) -> Option<&str> {
        let text = if id == MANIFEST_FILE { self.manifest_text.as_deref()? } else { &self.files.get(id as usize)?.text };
        text.lines().nth(line.checked_sub(1)? as usize)
    }

    pub fn node_count(&self) -> usize {
        self.docs.iter().map(|d| d.nodes.len()).sum()
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()),
    }
}

fn to_value(v: &toml::Value) -> Value {
    match v {
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Integer(n) => Value::Int(*n),
        toml::Value::Float(x) => Value::Float(*x),
        toml::Value::String(s) => Value::Str(s.clone()),
        toml::Value::Array(items) => Value::Set(
            items
                .iter()
                .map(|i| match i {
                    toml::Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect(),
        ),
        toml::Value::Datetime(d) => Value::Str(d.to_string()),
        toml::Value::Table(_) => Value::Null,
    }
}

fn flatten(prefix: &str, table: &toml::Table, out: &mut BTreeMap<String, Value>) {
    for (k, v) in table {
        let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
        match v {
            toml::Value::Table(t) => flatten(&key, t, out),
            other => {
                out.insert(key, to_value(other));
            }
        }
    }
}

fn get_str(t: &toml::Table, key: &str) -> Option<String> {
    t.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

/// Parses `storml.toml`. Errors carry the 1-based line they occur on.
pub fn parse_manifest(text: &str) -> Result<Manifest, (u32, String)> {
    let root: toml::Table = text.parse().map_err(|e: toml::de::Error| {
        let line = e.span().map_or(1, |r| text[..r.start].matches('\n').count() as u32 + 1);
        (line, format!("invalid storml.toml: {}", e.message()))
    })?;
    let line_of = |needle: &str| text.lines().position(|l| l.contains(needle)).map_or(1, |i| i as u32 + 1);
    let mut m = Manifest { present: true, ..Manifest::default() };

    if let Some(p) = root.get("project").and_then(|v| v.as_table()) {
        m.name = get_str(p, "name").unwrap_or_default();
        m.entry = get_str(p, "entry");
        m.locale = get_str(p, "locale");
        m.strict = p.get("strict").and_then(|v| v.as_bool()).unwrap_or(false);
    }
    if let Some(r) = root.get("rules").and_then(|v| v.as_table()) {
        if let Some(dice) = get_str(r, "dice") {
            let parsed = dice
                .split_once('d')
                .and_then(|(c, s)| Some((if c.is_empty() { 1 } else { c.parse().ok()? }, s.parse().ok()?)));
            match parsed {
                Some((c, s)) if c > 0 && s > 1 => (m.dice_count, m.dice_sides) = (c, s),
                _ => return Err((line_of("dice"), format!("invalid dice `{dice}`; expected e.g. `1d20` or `2d6`"))),
            }
            m.crit_success = i64::from(m.dice_count * m.dice_sides);
            m.crit_failure = i64::from(m.dice_count);
        }
        if let Some(n) = r.get("crit_success").and_then(|v| v.as_integer()) {
            m.crit_success = n;
        }
        if let Some(n) = r.get("crit_failure").and_then(|v| v.as_integer()) {
            m.crit_failure = n;
        }
        if let Some(l) = get_str(r, "lock_display") {
            if l != "disabled" && l != "hidden" {
                return Err((line_of("lock_display"), format!("lock_display must be `disabled` or `hidden`, not `{l}`")));
            }
            m.lock_display = l;
        }
    }
    if let Some(t) = root.get("skills").and_then(|v| v.as_table()) {
        for (id, v) in t {
            let skill = match v {
                toml::Value::String(label) => Skill { label: label.clone(), stat: None },
                toml::Value::Table(s) => Skill {
                    label: get_str(s, "label").unwrap_or_else(|| id.clone()),
                    stat: get_str(s, "base_stat").or_else(|| get_str(s, "stat")),
                },
                _ => return Err((line_of(id), format!("skill `{id}` must be a label or a table"))),
            };
            m.skills.insert(id.clone(), skill);
        }
    }
    if let Some(t) = root.get("characters").and_then(|v| v.as_table()) {
        for (id, v) in t {
            let c = match v {
                toml::Value::String(name) => Character { name: name.clone(), ..Character::default() },
                toml::Value::Table(c) => Character {
                    name: get_str(c, "name").unwrap_or_else(|| id.clone()),
                    role: get_str(c, "role"),
                    portrait: get_str(c, "portrait"),
                },
                _ => return Err((line_of(id), format!("character `{id}` must be a name or a table"))),
            };
            m.characters.insert(id.clone(), c);
        }
    }
    if let Some(t) = root.get("state").and_then(|v| v.as_table()) {
        flatten("", t, &mut m.state);
        for key in m.state.keys() {
            let leaf = key.rsplit('.').next().unwrap_or(key);
            if let Some(idx) = text.lines().position(|l| {
                let tr = l.trim_start();
                tr.starts_with(leaf) && tr[leaf.len()..].trim_start().starts_with('=')
            }) {
                m.state_lines.insert(key.clone(), idx as u32 + 1);
            }
        }
    }
    if let Some(t) = root.get("game").and_then(|v| v.as_table()) {
        for (id, v) in t {
            let var = match v {
                toml::Value::Table(g) => {
                    let mock = g.get("mock").map(to_value).unwrap_or_default();
                    let ty = get_str(g, "type").unwrap_or_else(|| mock.type_name().to_string());
                    GameVar { ty, mock }
                }
                other => {
                    let mock = to_value(other);
                    GameVar { ty: mock.type_name().to_string(), mock }
                }
            };
            m.game.insert(id.clone(), var);
        }
    }
    if let Some(t) = root.get("extern").and_then(|v| v.get("functions")).and_then(|v| v.as_table()) {
        for (id, v) in t {
            let Some(f) = v.as_table() else {
                return Err((line_of(id), format!("extern function `{id}` must be a table")));
            };
            let args = f
                .get("args")
                .and_then(|a| a.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            m.externs.insert(
                id.clone(),
                ExternFn {
                    args,
                    ret: get_str(f, "return").unwrap_or_else(|| "any".into()),
                    mock: f.get("mock").map(to_value).unwrap_or_default(),
                },
            );
        }
    }
    if let Some(t) = root.get("events").and_then(|v| v.as_table()) {
        for (id, v) in t {
            let fields = v
                .as_table()
                .map(|f| f.iter().map(|(k, ty)| (k.clone(), ty.as_str().unwrap_or("any").to_string())).collect())
                .unwrap_or_default();
            m.events.insert(id.clone(), fields);
        }
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_flattens_state() {
        let m = parse_manifest(
            "[rules]\ndice = \"2d6\"\n[state]\ninv = [\"a\"]\n[state.flags]\nmet = false\n[game]\nwater = { type = \"str\", mock = \"low\" }\n",
        )
        .unwrap();
        assert_eq!((m.dice_count, m.dice_sides, m.crit_success), (2, 6, 12));
        assert_eq!(m.state.get("flags.met"), Some(&Value::Bool(false)));
        assert!(matches!(m.state.get("inv"), Some(Value::Set(_))));
        assert_eq!(m.game["water"].mock, Value::Str("low".into()));
    }
}
