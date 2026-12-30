//! Studio backend endpoints: graph snapshot, node authoring, layout persistence, and locale editor.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value as Json};
use storml_check::check_project;
use storml_ir::{
    compile, export_locale_csv, export_locale_po, extract_strings, import_locale_csv, import_locale_po,
    locale_raw_map, merge_locale_entries,
};
use storml_syntax::{
    format_document, format_expr, parse_document, resolve_target, Divert, Document, Expr, Node, Outcome,
    Seg, SetOp, Severity, Span, Stmt, Target,
};
use storml_world::Project;

pub fn project_snapshot(root: &Path) -> Result<Json, String> {
    let proj = Project::load(root)?;
    let check = check_project(&proj);
    let story = compile(&proj);

    let exists = |id: &str| story.nodes.contains_key(id);
    let mut nodes_json = Vec::new();
    let mut edges_json = Vec::new();
    let mut edge_seq = 0usize;

    for (di, doc) in proj.docs.iter().enumerate() {
        let file_rel = proj.files.get(di).map(|f| f.rel.as_str()).unwrap_or("");
        for (ni, node) in doc.nodes.iter().enumerate() {
            let next_line = doc.nodes.get(ni + 1).map_or(u32::MAX, |nx| nx.span.line);
            let has_issue = check.diagnostics.iter().any(|d| {
                d.span.file == doc.file && d.span.line >= node.span.line && d.span.line < next_line
            });
            let single_doc = Document { file: doc.file, nodes: vec![node.clone()] };
            let source = format_document(&single_doc);
            let mut preview = Vec::new();
            collect_preview(&node.body, &mut preview, 3);
            collect_edges(node, &node.body, &exists, &mut edges_json, &mut edge_seq);

            nodes_json.push(json!({
                "full_name": node.full_name,
                "name": node.name,
                "parent": node.parent,
                "file": file_rel,
                "is_entry": node.has("entry"),
                "is_hub": node.has("hub"),
                "is_push": node.is_push(),
                "has_issue": has_issue,
                "decorators": node.decorators.iter().map(|d| d.name.clone()).collect::<Vec<_>>(),
                "preview": preview,
                "stmts": stmts_to_visual(&node.body),
                "source": source,
            }));
        }
    }

    let diagnostics: Vec<Json> = check
        .diagnostics
        .iter()
        .map(|d| {
            let node_name = proj.docs.iter().find(|doc| doc.file == d.span.file).and_then(|doc| {
                doc.nodes
                    .iter()
                    .enumerate()
                    .find(|(ni, n)| {
                        let next_line = doc.nodes.get(ni + 1).map_or(u32::MAX, |nx| nx.span.line);
                        d.span.line >= n.span.line && d.span.line < next_line
                    })
                    .map(|(_, n)| n.full_name.clone())
            });
            json!({
                "code": d.code,
                "severity": match d.severity {
                    Severity::Error => "error",
                    Severity::Warning => "warning",
                    Severity::Info => "info",
                },
                "file": proj.file_name(d.span.file),
                "line": d.span.line,
                "col": d.span.col,
                "node": node_name,
                "message": d.message,
                "help": d.help,
            })
        })
        .collect();

    let layout_path = root.join(".storml").join("layout.json");
    let layout: Json = std::fs::read_to_string(&layout_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    let mut langs = Vec::new();
    let mut locale_entries: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let locales_dir = root.join("locales");
    if let Ok(entries) = std::fs::read_dir(&locales_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("toml") {
                if let (Some(stem), Ok(raw)) = (p.file_stem().and_then(|s| s.to_str()), std::fs::read_to_string(&p)) {
                    langs.push(stem.to_string());
                    locale_entries.insert(stem.to_string(), locale_raw_map(&raw));
                }
            }
        }
    }
    langs.sort();

    let mut rows = Vec::new();
    for (id, ch) in &story.characters {
        rows.push(json!({
            "key": format!("char.{id}.name"),
            "context": format!("character:{id} name"),
            "source": ch.name,
        }));
        if let Some(role) = &ch.role {
            rows.push(json!({
                "key": format!("char.{id}.role"),
                "context": format!("character:{id} role"),
                "source": role,
            }));
        }
    }
    for item in extract_strings(&story) {
        rows.push(json!({
            "key": item.key,
            "context": item.context,
            "source": item.source,
        }));
    }

    Ok(json!({
        "name": story.name,
        "root": root.display().to_string(),
        "entry": story.entry,
        "locale": story.locale,
        "files": proj.files.iter().map(|f| f.rel.clone()).collect::<Vec<_>>(),
        "manifest": {
            "strict": proj.manifest.strict,
            "characters": story.characters,
            "skills": story.skills,
            "state": story.initial_state,
            "game": story.game_mocks,
            "events": proj.manifest.events,
            "rules": story.rules,
        },
        "nodes": nodes_json,
        "edges": edges_json,
        "diagnostics": diagnostics,
        "layout": layout,
        "locales": {
            "langs": langs,
            "entries": locale_entries,
            "rows": rows,
        },
    }))
}

pub fn save_layout(root: &Path, params: &Json) -> Result<Json, String> {
    let dir = root.join(".storml");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create .storml: {e}"))?;
    let path = dir.join("layout.json");
    let positions = params.get("layout").unwrap_or(params);
    let text = serde_json::to_string_pretty(positions).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("cannot write layout.json: {e}"))?;
    Ok(json!({ "saved": true }))
}

pub fn save_node(root: &Path, params: &Json) -> Result<Json, String> {
    let file_rel = params.get("file").and_then(Json::as_str).ok_or("missing `file`")?;
    let source = params.get("source").and_then(Json::as_str).ok_or("missing `source`")?;
    let old_full = params.get("full_name").and_then(Json::as_str);
    let parent = params.get("parent").and_then(Json::as_str).filter(|s| !s.is_empty());
    let create = params.get("create").and_then(Json::as_bool).unwrap_or(false);

    let new_node = if let Some(par) = parent {
        // Standalone `## sub` needs a `# parent` header above it for parsing.
        let wrapped = format!("# {par}\n{source}\n");
        let (parsed, diags) = parse_document(0, &wrapped);
        if let Some(err) = diags.iter().find(|d| d.is_error()) {
            return Err(format!("syntax error on line {}: {}", err.span.line.saturating_sub(1), err.message));
        }
        parsed
            .nodes
            .into_iter()
            .nth(1)
            .ok_or("sub-node source must start with `## <name>`")?
    } else {
        let (parsed, diags) = parse_document(0, source);
        if let Some(err) = diags.iter().find(|d| d.is_error()) {
            return Err(format!("syntax error on line {}: {}", err.span.line, err.message));
        }
        parsed.nodes.into_iter().next().ok_or("source must contain a `# node` heading")?
    };

    let proj = Project::load(root)?;
    if let Some((idx, file)) = proj.files.iter().enumerate().find(|(_, f)| f.rel == file_rel) {
        let mut doc = proj.docs[idx].clone();
        if create {
            if let Some(par) = parent {
                // Insert right after the parent `# node` and any of its existing `##` sub-nodes.
                let insert_at = doc
                    .nodes
                    .iter()
                    .rposition(|n| n.full_name == par || n.parent.as_deref() == Some(par))
                    .map(|p| p + 1)
                    .unwrap_or(doc.nodes.len());
                doc.nodes.insert(insert_at, new_node);
            } else {
                doc.nodes.push(new_node);
            }
        } else if let Some(target_name) = old_full {
            if let Some(pos) = doc.nodes.iter().position(|n| n.full_name == target_name) {
                doc.nodes[pos] = new_node;
            } else {
                doc.nodes.push(new_node);
            }
        } else {
            doc.nodes.push(new_node);
        }
        let formatted = format_document(&doc);
        std::fs::write(&file.path, formatted).map_err(|e| format!("cannot write {}: {e}", file.rel))?;
    } else {
        let target_path = root.join(file_rel);
        if let Some(parent_dir) = target_path.parent() {
            let _ = std::fs::create_dir_all(parent_dir);
        }
        let doc = Document { file: 0, nodes: vec![new_node] };
        std::fs::write(&target_path, format_document(&doc))
            .map_err(|e| format!("cannot write {file_rel}: {e}"))?;
    }
    project_snapshot(root)
}

pub fn connect_nodes(root: &Path, params: &Json) -> Result<Json, String> {
    let from = params.get("from").and_then(Json::as_str).ok_or("missing `from`")?;
    let to = params.get("to").and_then(Json::as_str).ok_or("missing `to`")?;
    let call = params.get("call").and_then(Json::as_bool).unwrap_or(false);

    let proj = Project::load(root)?;
    for (idx, doc) in proj.docs.iter().enumerate() {
        if let Some(pos) = doc.nodes.iter().position(|n| n.full_name == from) {
            let mut next_doc = doc.clone();
            next_doc.nodes[pos].body.push(Stmt::Divert(Divert {
                call,
                target: Target::Node(to.to_string()),
                span: Span::default(),
            }));
            std::fs::write(&proj.files[idx].path, format_document(&next_doc))
                .map_err(|e| format!("cannot write {}: {e}", proj.files[idx].rel))?;
            return project_snapshot(root);
        }
    }
    Err(format!("node `{from}` not found"))
}

pub fn delete_node(root: &Path, params: &Json) -> Result<Json, String> {
    let full_name = params.get("full_name").and_then(Json::as_str).ok_or("missing `full_name`")?;
    let proj = Project::load(root)?;
    for (idx, doc) in proj.docs.iter().enumerate() {
        if let Some(pos) = doc.nodes.iter().position(|n| n.full_name == full_name) {
            let mut next_doc = doc.clone();
            next_doc.nodes.remove(pos);
            std::fs::write(&proj.files[idx].path, format_document(&next_doc))
                .map_err(|e| format!("cannot write {}: {e}", proj.files[idx].rel))?;
            return project_snapshot(root);
        }
    }
    Err(format!("node `{full_name}` not found"))
}

pub fn save_locale(root: &Path, params: &Json) -> Result<Json, String> {
    let lang = params
        .get("lang")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("missing `lang`")?;
    let mut updates = BTreeMap::new();
    if let Some(obj) = params.get("updates").and_then(Json::as_object) {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                updates.insert(k.clone(), s.to_string());
            }
        }
    }
    let proj = Project::load(root)?;
    let story = compile(&proj);
    let target = root.join("locales").join(format!("{lang}.toml"));
    let existing = std::fs::read_to_string(&target).ok();
    let (rendered, _, _) = merge_locale_entries(&story, lang, &updates, existing.as_deref());
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&target, rendered).map_err(|e| format!("cannot write {}: {e}", target.display()))?;
    project_snapshot(root)
}

pub fn export_locale(root: &Path, params: &Json) -> Result<Json, String> {
    let lang = params.get("lang").and_then(Json::as_str).unwrap_or("en");
    let format = params.get("format").and_then(Json::as_str).unwrap_or("csv");
    let proj = Project::load(root)?;
    let story = compile(&proj);
    let toml_path = root.join("locales").join(format!("{lang}.toml"));
    let existing = std::fs::read_to_string(&toml_path).ok();
    let (content, ext) = match format {
        "po" | "pot" => (export_locale_po(&story, lang, existing.as_deref()), "po"),
        _ => (export_locale_csv(&story, existing.as_deref()), "csv"),
    };
    Ok(json!({ "filename": format!("{lang}.{ext}"), "content": content }))
}

pub fn import_locale(root: &Path, params: &Json) -> Result<Json, String> {
    let lang = params.get("lang").and_then(Json::as_str).unwrap_or("en");
    let format = params.get("format").and_then(Json::as_str).unwrap_or("csv");
    let content = params.get("content").and_then(Json::as_str).ok_or("missing `content`")?;
    let proj = Project::load(root)?;
    let story = compile(&proj);
    let toml_path = root.join("locales").join(format!("{lang}.toml"));
    let existing = std::fs::read_to_string(&toml_path).ok();
    let (rendered, _, _) = match format {
        "po" | "pot" => import_locale_po(&story, lang, content, existing.as_deref())?,
        _ => import_locale_csv(&story, lang, content, existing.as_deref())?,
    };
    if let Some(parent) = toml_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&toml_path, rendered).map_err(|e| format!("cannot write {}: {e}", toml_path.display()))?;
    project_snapshot(root)
}

pub fn save_manifest(root: &Path, params: &Json) -> Result<Json, String> {
    let toml_path = root.join("storml.toml");
    let mut doc: toml::Table = std::fs::read_to_string(&toml_path)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_default();

    // [project]
    if let Some(proj) = params.get("project").and_then(Json::as_object) {
        let tbl = ensure_table(&mut doc, "project");
        if let Some(v) = proj.get("name").and_then(Json::as_str) {
            tbl.insert("name".into(), toml::Value::String(v.to_string()));
        }
        if let Some(v) = proj.get("entry").and_then(Json::as_str) {
            if v.trim().is_empty() {
                tbl.remove("entry");
            } else {
                tbl.insert("entry".into(), toml::Value::String(v.trim().to_string()));
            }
        }
        if let Some(v) = proj.get("locale").and_then(Json::as_str) {
            if v.trim().is_empty() {
                tbl.remove("locale");
            } else {
                tbl.insert("locale".into(), toml::Value::String(v.trim().to_string()));
            }
        }
        if let Some(v) = proj.get("strict").and_then(Json::as_bool) {
            tbl.insert("strict".into(), toml::Value::Boolean(v));
        }
    }

    // [rules]
    if let Some(rules) = params.get("rules").and_then(Json::as_object) {
        let tbl = ensure_table(&mut doc, "rules");
        if let (Some(c), Some(s)) = (
            rules.get("dice_count").and_then(Json::as_u64),
            rules.get("dice_sides").and_then(Json::as_u64),
        ) {
            tbl.insert("dice".into(), toml::Value::String(format!("{c}d{s}")));
        }
        if let Some(v) = rules.get("crit_success").and_then(Json::as_i64) {
            tbl.insert("crit_success".into(), toml::Value::Integer(v));
        }
        if let Some(v) = rules.get("crit_failure").and_then(Json::as_i64) {
            tbl.insert("crit_failure".into(), toml::Value::Integer(v));
        }
        if let Some(v) = rules.get("lock_display").and_then(Json::as_str) {
            tbl.insert("lock_display".into(), toml::Value::String(v.to_string()));
        }
    }

    // [characters]
    if let Some(chars) = params.get("characters").and_then(Json::as_object) {
        let mut ct = toml::Table::new();
        for (id, v) in chars {
            let mut entry = toml::Table::new();
            if let Some(name) = v.get("name").and_then(Json::as_str) {
                entry.insert("name".into(), toml::Value::String(name.to_string()));
            }
            if let Some(role) = v.get("role").and_then(Json::as_str) {
                if !role.trim().is_empty() {
                    entry.insert("role".into(), toml::Value::String(role.to_string()));
                }
            }
            if let Some(portrait) = v.get("portrait").and_then(Json::as_str) {
                if !portrait.trim().is_empty() {
                    entry.insert("portrait".into(), toml::Value::String(portrait.to_string()));
                }
            }
            ct.insert(id.clone(), toml::Value::Table(entry));
        }
        doc.insert("characters".into(), toml::Value::Table(ct));
    }

    // [skills]
    if let Some(skills) = params.get("skills").and_then(Json::as_object) {
        let mut st = toml::Table::new();
        for (id, v) in skills {
            let mut entry = toml::Table::new();
            if let Some(label) = v.get("label").and_then(Json::as_str) {
                entry.insert("label".into(), toml::Value::String(label.to_string()));
            }
            if let Some(stat) = v.get("stat").and_then(Json::as_str) {
                if !stat.trim().is_empty() {
                    entry.insert("base_stat".into(), toml::Value::String(stat.to_string()));
                }
            }
            st.insert(id.clone(), toml::Value::Table(entry));
        }
        doc.insert("skills".into(), toml::Value::Table(st));
    }

    // [state] (unflatten dotted keys like `flags.met_moi` back into `[state.flags]`)
    if let Some(state) = params.get("state").and_then(Json::as_object) {
        let mut root_st = toml::Table::new();
        for (path, v) in state {
            if let Some(tv) = json_to_toml(v) {
                insert_dotted(&mut root_st, path, tv);
            }
        }
        doc.insert("state".into(), toml::Value::Table(root_st));
    }

    // [game]
    if let Some(game) = params.get("game").and_then(Json::as_object) {
        let mut gt = toml::Table::new();
        for (id, v) in game {
            if let Some(tv) = json_to_toml(v) {
                let ty = match &tv {
                    toml::Value::Boolean(_) => "bool",
                    toml::Value::Integer(_) => "int",
                    toml::Value::Float(_) => "float",
                    toml::Value::Array(_) => "list",
                    _ => "str",
                };
                let mut entry = toml::Table::new();
                entry.insert("type".into(), toml::Value::String(ty.into()));
                entry.insert("mock".into(), tv);
                gt.insert(id.clone(), toml::Value::Table(entry));
            }
        }
        doc.insert("game".into(), toml::Value::Table(gt));
    }

    // [events]
    if let Some(events) = params.get("events").and_then(Json::as_object) {
        let mut et = toml::Table::new();
        for (name, fields) in events {
            let mut ft = toml::Table::new();
            if let Some(obj) = fields.as_object() {
                for (k, ty) in obj {
                    if let Some(s) = ty.as_str() {
                        ft.insert(k.clone(), toml::Value::String(s.to_string()));
                    }
                }
            }
            et.insert(name.clone(), toml::Value::Table(ft));
        }
        doc.insert("events".into(), toml::Value::Table(et));
    }

    let rendered = toml::to_string_pretty(&doc).map_err(|e| format!("cannot serialize storml.toml: {e}"))?;
    std::fs::write(&toml_path, rendered).map_err(|e| format!("cannot write storml.toml: {e}"))?;
    project_snapshot(root)
}

fn ensure_table<'a>(root: &'a mut toml::Table, key: &str) -> &'a mut toml::Table {
    if !matches!(root.get(key), Some(toml::Value::Table(_))) {
        root.insert(key.to_string(), toml::Value::Table(toml::Table::new()));
    }
    match root.get_mut(key) {
        Some(toml::Value::Table(t)) => t,
        _ => unreachable!(),
    }
}

fn insert_dotted(tbl: &mut toml::Table, dotted: &str, val: toml::Value) {
    if let Some((head, tail)) = dotted.split_once('.') {
        let sub = ensure_table(tbl, head);
        insert_dotted(sub, tail, val);
    } else {
        tbl.insert(dotted.to_string(), val);
    }
}

fn json_to_toml(v: &Json) -> Option<toml::Value> {
    match v {
        Json::Bool(b) => Some(toml::Value::Boolean(*b)),
        Json::Number(n) => n
            .as_i64()
            .map(toml::Value::Integer)
            .or_else(|| n.as_f64().map(toml::Value::Float)),
        Json::String(s) => Some(toml::Value::String(s.clone())),
        Json::Array(arr) => Some(toml::Value::Array(arr.iter().filter_map(json_to_toml).collect())),
        _ => None,
    }
}

pub fn build_story_ir(root: &Path, params: &Json) -> Result<Json, String> {
    let proj = Project::load(root)?;
    let check = check_project(&proj);
    if check.has_errors() {
        return Err("cannot build: project has errors".into());
    }
    let story = compile(&proj);
    let out_rel = params.get("out").and_then(Json::as_str).unwrap_or("story.ir.json");
    let out_path = root.join(out_rel);
    let json_text = serde_json::to_string_pretty(&story).map_err(|e| e.to_string())?;
    std::fs::write(&out_path, json_text).map_err(|e| format!("cannot write {}: {e}", out_path.display()))?;
    Ok(json!({ "ok": true, "path": out_path.display().to_string(), "nodes": story.nodes.len() }))
}

fn collect_preview(stmts: &[Stmt], out: &mut Vec<String>, limit: usize) {
    for s in stmts {
        if out.len() >= limit {
            return;
        }
        match s {
            Stmt::Line(l) => {
                let txt = segs_plain(&l.text);
                let line = match &l.speaker {
                    Some(sp) => format!("{sp}: {txt}"),
                    None => txt,
                };
                out.push(truncate(&line, 64));
            }
            Stmt::Choice(c) => {
                out.push(truncate(&format!("{} {}", if c.sticky { "*" } else { "+" }, segs_plain(&c.text)), 64));
            }
            Stmt::If(i) => {
                if let Some((_, b)) = i.branches.first() {
                    collect_preview(b, out, limit);
                }
            }
            Stmt::Roll(r) => {
                out.push(format!("#roll {}", r.skill));
            }
            _ => {}
        }
    }
}

fn collect_edges(
    node: &Node,
    stmts: &[Stmt],
    exists: &impl Fn(&str) -> bool,
    out: &mut Vec<Json>,
    seq: &mut usize,
) {
    for s in stmts {
        match s {
            Stmt::Divert(d) => push_edge(node, d, None, exists, out, seq),
            Stmt::Choice(c) => {
                if let Some(d) = &c.divert {
                    let lbl = truncate(&segs_plain(&c.text), 28);
                    push_edge(node, d, Some(lbl), exists, out, seq);
                }
                collect_edges(node, &c.body, exists, out, seq);
            }
            Stmt::If(i) => {
                for (_, b) in &i.branches {
                    collect_edges(node, b, exists, out, seq);
                }
                if let Some(o) = &i.otherwise {
                    collect_edges(node, o, exists, out, seq);
                }
            }
            Stmt::Roll(r) => {
                for b in &r.branches {
                    collect_edges(node, &b.body, exists, out, seq);
                }
            }
            Stmt::Passive(p) => {
                collect_edges(node, &p.success, exists, out, seq);
                collect_edges(node, &p.failure, exists, out, seq);
            }
            Stmt::Interject(ij) => {
                for w in &ij.cases {
                    collect_edges(node, &w.body, exists, out, seq);
                }
            }
            Stmt::Select(sel) => {
                for c in &sel.cases {
                    collect_edges(node, &c.body, exists, out, seq);
                }
                if let Some(d) = &sel.default {
                    collect_edges(node, d, exists, out, seq);
                }
            }
            _ => {}
        }
    }
}

fn push_edge(
    node: &Node,
    d: &Divert,
    label: Option<String>,
    exists: &impl Fn(&str) -> bool,
    out: &mut Vec<Json>,
    seq: &mut usize,
) {
    if let Target::Node(raw) = &d.target {
        let target = resolve_target(raw, node, exists).unwrap_or_else(|| raw.clone());
        let id = format!("e{}_{}_{}", *seq, node.full_name, target);
        *seq += 1;
        out.push(json!({
            "id": id,
            "source": node.full_name,
            "target": target,
            "label": label.unwrap_or_default(),
            "call": d.call,
        }));
    }
}

fn segs_plain(segs: &[Seg]) -> String {
    segs.iter()
        .map(|s| match s {
            Seg::Text(t) => t.clone(),
            Seg::Expr(_) => "{…}".to_string(),
        })
        .collect()
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn expr_to_string(e: &Expr) -> String {
    let mut buf = String::new();
    format_expr(e, &mut buf);
    buf
}

fn segs_to_template_str(segs: &[Seg]) -> String {
    segs.iter()
        .map(|s| match s {
            Seg::Text(t) => t.clone(),
            Seg::Expr(e) => format!("{{{}}}", expr_to_string(e)),
        })
        .collect()
}

fn target_to_str(t: &Target) -> String {
    match t {
        Target::End => "END".into(),
        Target::Return => "RETURN".into(),
        Target::Node(n) => n.clone(),
    }
}

fn outcome_to_str(o: Outcome) -> &'static str {
    match o {
        Outcome::CritSuccess => "crit_success",
        Outcome::Success => "success",
        Outcome::Failure => "failure",
        Outcome::CritFailure => "crit_failure",
    }
}

fn stmts_to_visual(stmts: &[Stmt]) -> Vec<Json> {
    stmts.iter().map(stmt_to_visual).collect()
}

fn stmt_to_visual(s: &Stmt) -> Json {
    match s {
        Stmt::Line(l) => {
            let mood = l
                .attrs
                .iter()
                .find(|(k, _)| k == "mood")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            json!({
                "kind": "line",
                "speaker": l.speaker,
                "text": segs_to_template_str(&l.text),
                "mood": mood,
            })
        }
        Stmt::Choice(c) => json!({
            "kind": "choice",
            "sticky": c.sticky,
            "text": segs_to_template_str(&c.text),
            "cond": c.cond.as_ref().map(expr_to_string).unwrap_or_default(),
            "require": c.require.as_ref().map(expr_to_string).unwrap_or_default(),
            "reason": c.reason.clone().unwrap_or_default(),
            "fallback": c.fallback,
            "target": c.divert.as_ref().map(|d| target_to_str(&d.target)).unwrap_or_default(),
            "call": c.divert.as_ref().is_some_and(|d| d.call),
            "body": stmts_to_visual(&c.body),
        }),
        Stmt::Divert(d) => json!({
            "kind": "divert",
            "target": target_to_str(&d.target),
            "call": d.call,
        }),
        Stmt::Set(set) => json!({
            "kind": "set",
            "path": set.path,
            "op": match set.op {
                SetOp::Assign => "=",
                SetOp::Add => "+=",
                SetOp::Sub => "-=",
            },
            "value": expr_to_string(&set.value),
        }),
        Stmt::Emit(em) => {
            let args = em
                .args
                .iter()
                .map(|a| match &a.name {
                    Some(k) => format!("{k}: {}", expr_to_string(&a.value)),
                    None => expr_to_string(&a.value),
                })
                .collect::<Vec<_>>()
                .join(", ");
            json!({
                "kind": "emit",
                "name": em.name,
                "args": args,
            })
        }
        Stmt::If(i) => json!({
            "kind": "if",
            "branches": i.branches.iter().map(|(c, b)| json!({
                "cond": expr_to_string(c),
                "body": stmts_to_visual(b),
            })).collect::<Vec<_>>(),
            "otherwise": i.otherwise.as_ref().map(|o| stmts_to_visual(o)),
        }),
        Stmt::Roll(r) => json!({
            "kind": "roll",
            "skill": r.skill,
            "dc": expr_to_string(&r.dc),
            "advantage": r.advantage.as_ref().map(expr_to_string).unwrap_or_default(),
            "disadvantage": r.disadvantage.as_ref().map(expr_to_string).unwrap_or_default(),
            "bonus": r.bonus.as_ref().map(expr_to_string).unwrap_or_default(),
            "branches": r.branches.iter().map(|b| json!({
                "outcome": outcome_to_str(b.outcome),
                "body": stmts_to_visual(&b.body),
            })).collect::<Vec<_>>(),
        }),
        Stmt::Passive(p) => json!({
            "kind": "passive",
            "skill": p.skill,
            "dc": expr_to_string(&p.dc),
            "bonus": p.bonus.as_ref().map(expr_to_string).unwrap_or_default(),
            "success": stmts_to_visual(&p.success),
            "failure": stmts_to_visual(&p.failure),
        }),
        other => {
            let tmp = Document {
                file: 0,
                nodes: vec![Node {
                    name: "_".into(),
                    parent: None,
                    full_name: "_".into(),
                    decorators: Vec::new(),
                    body: vec![other.clone()],
                    span: Span::default(),
                }],
            };
            let formatted = format_document(&tmp);
            let raw = formatted.strip_prefix("# _\n").unwrap_or(&formatted).trim_end().to_string();
            json!({ "kind": "raw", "source": raw })
        }
    }
}
