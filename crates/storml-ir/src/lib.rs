//! Portable compiled StorML story (`story.ir.json`), ready for `storml-vm` or any game engine.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use storml_syntax::{resolve_target, Choice, Divert, Node, Stmt, Target, Value};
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Story {
    pub ir_version: u32,
    pub name: String,
    pub entry: Option<String>,
    pub rules: Rules,
    pub characters: BTreeMap<String, CharacterInfo>,
    pub skills: BTreeMap<String, SkillInfo>,
    pub initial_state: BTreeMap<String, Value>,
    pub game_mocks: BTreeMap<String, Value>,
    pub extern_mocks: BTreeMap<String, Value>,
    pub nodes: BTreeMap<String, CompiledNode>,
}

/// Compiles a checked `Project` into a self-contained `Story` with all relative `.sub` targets resolved.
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
                if is_entry || first_modal.is_none() {
                    first_modal = Some(node.full_name.clone());
                }
            }
            let body = resolve_stmts(node, &node.body, &exists);
            nodes.insert(
                node.full_name.clone(),
                CompiledNode { id: node.full_name.clone(), entry: is_entry, hub: node.has("hub"), push, body },
            );
        }
    }

    let entry = m.entry.clone().or(first_modal);
    Story {
        ir_version: IR_VERSION,
        name: if m.name.is_empty() {
            project.root.file_name().and_then(|s| s.to_str()).unwrap_or("story").to_string()
        } else {
            m.name.clone()
        },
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
    }
}

fn push_config(node: &Node) -> Option<PushConfig> {
    let dec = node.decorator("bubble").or_else(|| node.decorator("push"))?;
    let default_ch = if dec.name == "bubble" { "bubble" } else { "subtitle" };
    let channel = dec
        .arg("channel")
        .and_then(|e| e.as_name())
        .unwrap_or_else(|| default_ch.to_string());
    let priority = dec
        .arg("priority")
        .and_then(|e| e.literal())
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let interrupt = dec
        .arg("interrupt")
        .and_then(|e| e.literal())
        .map(|v| v.truthy())
        .unwrap_or(false);
    let cooldown_ms = dec
        .arg("cooldown")
        .and_then(|e| e.literal())
        .and_then(|v| v.as_f64())
        .map(|s| (s * 1000.0).max(0.0) as u64)
        .unwrap_or(0);
    let duration_ms = dec
        .arg("duration")
        .and_then(|e| e.literal())
        .and_then(|v| v.as_f64())
        .map(|s| (s * 1000.0).max(0.0) as u64);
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
                branches: r
                    .branches
                    .iter()
                    .map(|b| storml_syntax::RollBranch { body: resolve_stmts(node, &b.body, exists), ..b.clone() })
                    .collect(),
                ..r.clone()
            }),
            Stmt::Passive(p) => Stmt::Passive(storml_syntax::Passive {
                success: resolve_stmts(node, &p.success, exists),
                failure: resolve_stmts(node, &p.failure, exists),
                ..p.clone()
            }),
            Stmt::Interject(ij) => Stmt::Interject(storml_syntax::Interject {
                cases: ij
                    .cases
                    .iter()
                    .map(|w| storml_syntax::When { body: resolve_stmts(node, &w.body, exists), ..w.clone() })
                    .collect(),
                ..ij.clone()
            }),
            Stmt::Select(sel) => Stmt::Select(storml_syntax::Select {
                cases: sel
                    .cases
                    .iter()
                    .map(|c| storml_syntax::Case { body: resolve_stmts(node, &c.body, exists), ..c.clone() })
                    .collect(),
                default: sel.default.as_ref().map(|d| resolve_stmts(node, d, exists)),
                ..sel.clone()
            }),
            other => other.clone(),
        })
        .collect()
}
