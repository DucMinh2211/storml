//! Static checker for StorML story graphs (docs/design.md §6).
//! Implements E002..E008 and W001..W004 and builds a symbol index reused by `storml-lsp`.

use std::collections::{BTreeMap, BTreeSet};

use storml_syntax::{
    resolve_target, suggest, Choice, Diagnostic, Divert, Expr, Node, Outcome, Seg, SetOp, Span, Stmt, Target,
};
use storml_world::{Manifest, Project, MANIFEST_FILE};

const BUILTIN_FNS: &[&str] = &["len", "has", "min", "max", "ruby"];

#[derive(Clone, Debug)]
pub struct NodeSymbol {
    pub full_name: String,
    pub name: String,
    pub parent: Option<String>,
    pub span: Span,
    pub is_push: bool,
    pub is_entry: bool,
    pub preview: String,
}

#[derive(Clone, Debug)]
pub struct CheckResult {
    pub diagnostics: Vec<Diagnostic>,
    pub nodes: BTreeMap<String, NodeSymbol>,
    /// Target node full_name -> spans that divert to it (for LSP Find References).
    pub references: BTreeMap<String, Vec<Span>>,
}

impl CheckResult {
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(|d| d.is_error())
    }
}

pub fn check_project(project: &Project) -> CheckResult {
    let mut diags = project.diagnostics.clone();
    let mut nodes: BTreeMap<String, NodeSymbol> = BTreeMap::new();
    let mut refs: BTreeMap<String, Vec<Span>> = BTreeMap::new();
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut reads: BTreeSet<String> = BTreeSet::new();
    let mut writes: BTreeSet<String> = BTreeSet::new();

    // Pass 1: collect node definitions and check E002 duplicates.
    for doc in &project.docs {
        for node in &doc.nodes {
            if let Some(prev) = nodes.get(&node.full_name) {
                diags.push(
                    Diagnostic::error("E002", node.span, format!("duplicate node `{}`", node.full_name))
                        .with_help(format!(
                            "first defined at {}:{}",
                            project.file_name(prev.span.file),
                            prev.span.line
                        )),
                );
                continue;
            }
            let preview = first_line_preview(&node.body);
            let is_entry = node.has("entry")
                || project.manifest.entry.as_deref() == Some(node.full_name.as_str())
                || (project.manifest.entry.is_none() && nodes.is_empty());
            nodes.insert(
                node.full_name.clone(),
                NodeSymbol {
                    full_name: node.full_name.clone(),
                    name: node.name.clone(),
                    parent: node.parent.clone(),
                    span: node.span,
                    is_push: node.is_push(),
                    is_entry,
                    preview,
                },
            );
        }
    }

    // Check manifest entry exists.
    if let Some(entry) = &project.manifest.entry {
        if !nodes.contains_key(entry) {
            let help = suggest(entry, nodes.keys().map(String::as_str)).map(|s| format!("did you mean `{s}`?"));
            diags.push(
                Diagnostic::error(
                    "E003",
                    Span::new(MANIFEST_FILE, 1, 1, 1),
                    format!("project entry node `{entry}` does not exist"),
                )
                .help_opt(help),
            );
        }
    }

    let mut ctx = Ctx {
        manifest: &project.manifest,
        nodes: &nodes,
        diags: &mut diags,
        refs: &mut refs,
        adj: &mut adj,
        reads: &mut reads,
        writes: &mut writes,
    };

    // Pass 2: check statements inside every node.
    for doc in &project.docs {
        for node in &doc.nodes {
            ctx.check_node(node);
        }
    }

    // Pass 3: W002 unreachable nodes.
    let mut reachable: BTreeSet<String> = BTreeSet::new();
    let mut queue: Vec<String> = Vec::new();
    for doc in &project.docs {
        for node in &doc.nodes {
            let root_entry = nodes.get(&node.full_name).is_some_and(|s| s.is_entry)
                || node.is_push()
                || node.has("external")
                || node.has("bark");
            if root_entry && reachable.insert(node.full_name.clone()) {
                queue.push(node.full_name.clone());
            }
        }
    }
    while let Some(cur) = queue.pop() {
        if let Some(nexts) = adj.get(&cur) {
            for n in nexts {
                if reachable.insert(n.clone()) {
                    queue.push(n.clone());
                }
            }
        }
    }
    for sym in nodes.values() {
        if !reachable.contains(&sym.full_name) {
            diags.push(
                Diagnostic::warning("W002", sym.span, format!("node `{}` is unreachable", sym.full_name))
                    .with_help("divert to it with `->`, or mark it `@entry` / `@bubble` / `@push` / `@external`"),
            );
        }
    }

    // Pass 4: W004 unused state variables (written or declared in storml.toml, never read).
    for key in project.manifest.state.keys() {
        if !reads.contains(key) && !key.starts_with("stats.") {
            let line = project.manifest.state_lines.get(key).copied().unwrap_or(1);
            diags.push(Diagnostic::warning(
                "W004",
                Span::new(MANIFEST_FILE, line, 1, key.rsplit('.').next().unwrap_or(key).len() as u32),
                format!("state variable `{key}` is never read"),
            ));
        }
    }

    diags.sort_by_key(|d| (d.span.file, d.span.line, d.span.col, d.severity));
    CheckResult { diagnostics: diags, nodes, references: refs }
}

fn first_line_preview(body: &[Stmt]) -> String {
    for s in body {
        if let Stmt::Line(l) = s {
            let text: String = l
                .text
                .iter()
                .map(|seg| match seg {
                    Seg::Text(t) => t.clone(),
                    Seg::Expr(_) => "{…}".into(),
                })
                .collect();
            return match &l.speaker {
                Some(sp) => format!("{sp}: {text}"),
                None => text,
            };
        }
    }
    String::new()
}

struct Ctx<'a> {
    manifest: &'a Manifest,
    nodes: &'a BTreeMap<String, NodeSymbol>,
    diags: &'a mut Vec<Diagnostic>,
    refs: &'a mut BTreeMap<String, Vec<Span>>,
    adj: &'a mut BTreeMap<String, Vec<String>>,
    reads: &'a mut BTreeSet<String>,
    writes: &'a mut BTreeSet<String>,
}

impl<'a> Ctx<'a> {
    fn check_node(&mut self, node: &Node) {
        self.check_stmts(node, &node.body);

        // W001: dead-end modal node (no choices and doesn't end with a divert).
        if !node.is_push() && !ends_with_flow(&node.body) {
            self.diags.push(
                Diagnostic::warning(
                    "W001",
                    node.span,
                    format!("modal node `{}` has no choice or `->` divert at its end", node.full_name),
                )
                .with_help("add `-> END`, `-> RETURN`, a `-> target`, or choices"),
            );
        }

        // W003: @hub with only once-only (+) choices and no sticky (*) or @fallback choice.
        if node.has("hub") {
            let mut choices = Vec::new();
            collect_choices(&node.body, &mut choices);
            if !choices.is_empty() && choices.iter().all(|c| !c.sticky && !c.fallback) {
                self.diags.push(
                    Diagnostic::warning(
                        "W003",
                        node.span,
                        format!("`@hub` node `{}` only has once-only (`+`) choices", node.full_name),
                    )
                    .with_help("add a sticky `*` choice or an `@fallback -> END` exit so the player cannot get stuck"),
                );
            }
        }
    }

    fn check_stmts(&mut self, node: &Node, stmts: &[Stmt]) {
        for s in stmts {
            match s {
                Stmt::Line(l) => {
                    if let Some(sp) = &l.speaker {
                        if self.manifest.present
                            && !self.manifest.characters.is_empty()
                            && sp != "narrator"
                            && !self.manifest.characters.contains_key(sp)
                        {
                            let help = suggest(sp, self.manifest.characters.keys().map(String::as_str))
                                .map(|s| format!("did you mean `{s}`?"));
                            let sev = if self.manifest.strict { storml_syntax::Severity::Error } else { storml_syntax::Severity::Warning };
                            self.diags.push(
                                Diagnostic::new(sev, "E005", l.span, format!("undeclared speaker `{sp}`")).help_opt(help),
                            );
                        }
                    }
                    for seg in &l.text {
                        if let Seg::Expr(e) = seg {
                            self.check_expr(e);
                        }
                    }
                }
                Stmt::Choice(c) => {
                    if node.is_push() {
                        self.diags.push(
                            Diagnostic::error(
                                "E007",
                                c.span,
                                "blocking choices (`*` / `+`) are not allowed inside `@bubble` / `@push` nodes",
                            )
                            .with_help("remove the choice or make this a modal node"),
                        );
                    }
                    for seg in &c.text {
                        if let Seg::Expr(e) = seg {
                            self.check_expr(e);
                        }
                    }
                    if let Some(e) = &c.cond {
                        self.check_expr(e);
                    }
                    if let Some(e) = &c.require {
                        self.check_expr(e);
                    }
                    if let Some(d) = &c.divert {
                        self.check_divert(node, d);
                    }
                    self.check_stmts(node, &c.body);
                }
                Stmt::Divert(d) => self.check_divert(node, d),
                Stmt::If(i) => {
                    for (cond, body) in &i.branches {
                        self.check_expr(cond);
                        self.check_stmts(node, body);
                    }
                    if let Some(o) = &i.otherwise {
                        self.check_stmts(node, o);
                    }
                }
                Stmt::Set(set) => {
                    if set.path.starts_with("game.") {
                        self.diags.push(
                            Diagnostic::error(
                                "E008",
                                set.span,
                                format!("cannot mutate read-only engine context `{}`", set.path),
                            )
                            .with_help("use `#emit` to ask the game engine to change world state"),
                        );
                    } else {
                        self.writes.insert(set.path.clone());
                        if self.manifest.present && self.manifest.strict && !self.manifest.state.contains_key(&set.path) {
                            let help = suggest(&set.path, self.manifest.state.keys().map(String::as_str))
                                .map(|s| format!("did you mean `{s}`?"));
                            self.diags.push(
                                Diagnostic::error("E005", set.span, format!("undeclared state variable `{}`", set.path))
                                    .help_opt(help),
                            );
                        }
                        // E004: type check for #set (`=`, `+=`, `-=`) against known manifest state types.
                        if let Some(declared) = self.manifest.state.get(&set.path) {
                            let rhs_ty = self.infer_expr_type(&set.value);
                            match set.op {
                                SetOp::Add | SetOp::Sub => match declared {
                                    storml_syntax::Value::Bool(_) => {
                                        self.diags.push(Diagnostic::error(
                                            "E004",
                                            set.span,
                                            format!("cannot use `+=` / `-=` on bool `{}`", set.path),
                                        ));
                                    }
                                    storml_syntax::Value::Set(_) if matches!(rhs_ty, Some("int" | "float" | "bool")) => {
                                        self.diags.push(Diagnostic::error(
                                            "E004",
                                            set.span,
                                            format!("set `{}` expects a string item, found {}", set.path, rhs_ty.unwrap()),
                                        ));
                                    }
                                    storml_syntax::Value::Int(_) | storml_syntax::Value::Float(_)
                                        if matches!(rhs_ty, Some("str" | "bool" | "set")) =>
                                    {
                                        self.diags.push(Diagnostic::error(
                                            "E004",
                                            set.span,
                                            format!("numeric `{}` cannot be modified with {}", set.path, rhs_ty.unwrap()),
                                        ));
                                    }
                                    _ => {}
                                },
                                SetOp::Assign => {
                                    if let Some(r) = rhs_ty {
                                        let l = declared.type_name();
                                        let compatible = l == r || (l == "float" && r == "int");
                                        if !compatible {
                                            self.diags.push(Diagnostic::error(
                                                "E004",
                                                set.span,
                                                format!("cannot assign {r} to `{}` (declared as {l})", set.path),
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    self.check_expr(&set.value);
                }
                Stmt::Emit(em) => {
                    if self.manifest.present
                        && !self.manifest.events.is_empty()
                        && !self.manifest.events.contains_key(&em.name)
                    {
                        let help = suggest(&em.name, self.manifest.events.keys().map(String::as_str))
                            .map(|s| format!("did you mean `{s}`?"));
                        let sev = if self.manifest.strict { storml_syntax::Severity::Error } else { storml_syntax::Severity::Warning };
                        self.diags.push(
                            Diagnostic::new(sev, "E005", em.span, format!("undeclared event `{}`", em.name))
                                .help_opt(help),
                        );
                    }
                    for a in &em.args {
                        self.check_expr(&a.value);
                    }
                }
                Stmt::Roll(r) => {
                    if node.is_push() {
                        self.diags.push(Diagnostic::error(
                            "E007",
                            r.span,
                            "active `#roll` is not allowed inside `@bubble` / `@push` nodes",
                        )
                        .with_help("use `#passive` for non-blocking background checks"));
                    }
                    self.check_skill(&r.skill, r.span);
                    self.check_expr(&r.dc);
                    if let Some(e) = &r.advantage {
                        self.check_expr(e);
                    }
                    if let Some(e) = &r.disadvantage {
                        self.check_expr(e);
                    }
                    if let Some(e) = &r.bonus {
                        self.check_expr(e);
                    }
                    let has_ok = r.branches.iter().any(|b| b.outcome == Outcome::Success);
                    let has_fail = r.branches.iter().any(|b| b.outcome == Outcome::Failure);
                    if !has_ok || !has_fail {
                        self.diags.push(
                            Diagnostic::error(
                                "E006",
                                r.span,
                                "`#roll` must define both `#on success` and `#on failure` branches",
                            ),
                        );
                    }
                    for b in &r.branches {
                        self.check_stmts(node, &b.body);
                    }
                }
                Stmt::Passive(p) => {
                    self.check_skill(&p.skill, p.span);
                    self.check_expr(&p.dc);
                    if let Some(e) = &p.bonus {
                        self.check_expr(e);
                    }
                    self.check_stmts(node, &p.success);
                    self.check_stmts(node, &p.failure);
                }
                Stmt::Interject(ij) => {
                    for w in &ij.cases {
                        self.check_expr(&w.cond);
                        self.check_stmts(node, &w.body);
                    }
                }
                Stmt::Select(sel) => {
                    for c in &sel.cases {
                        if let Some(e) = &c.cond {
                            self.check_expr(e);
                        }
                        self.check_stmts(node, &c.body);
                    }
                    if let Some(d) = &sel.default {
                        self.check_stmts(node, d);
                    }
                }
            }
        }
    }

    fn check_skill(&mut self, skill: &str, span: Span) {
        if self.manifest.present && !self.manifest.skills.is_empty() && !self.manifest.skills.contains_key(skill) {
            let help = suggest(skill, self.manifest.skills.keys().map(String::as_str))
                .map(|s| format!("did you mean `{s}`?"));
            let sev = if self.manifest.strict { storml_syntax::Severity::Error } else { storml_syntax::Severity::Warning };
            self.diags.push(Diagnostic::new(sev, "E005", span, format!("undeclared skill `{skill}`")).help_opt(help));
        }
    }

    fn check_divert(&mut self, node: &Node, d: &Divert) {
        if let Target::Node(raw) = &d.target {
            match resolve_target(raw, node, |k| self.nodes.contains_key(k)) {
                Some(full) => {
                    self.refs.entry(full.clone()).or_default().push(d.span);
                    self.adj.entry(node.full_name.clone()).or_default().push(full);
                }
                None => {
                    let candidates = self.nodes.keys().map(String::as_str).chain(
                        self.nodes
                            .values()
                            .filter(|s| s.parent.as_deref() == Some(node.scope()))
                            .map(|s| s.name.as_str()),
                    );
                    let query = raw.strip_prefix('.').unwrap_or(raw);
                    let help = suggest(query, candidates).map(|s| {
                        let dot = if raw.starts_with('.') { "." } else { "" };
                        format!("did you mean `{dot}{s}`?")
                    });
                    self.diags.push(
                        Diagnostic::error("E003", d.span, format!("unknown target node `{raw}`")).help_opt(help),
                    );
                }
            }
        }
    }

    fn infer_expr_type(&self, expr: &Expr) -> Option<&'static str> {
        match expr {
            Expr::Lit { value } => Some(value.type_name()),
            Expr::List { .. } => Some("set"),
            Expr::Path { name, .. } => {
                if let Some(g) = name.strip_prefix("game.") {
                    self.manifest.game.get(g).map(|v| match v.ty.as_str() {
                        "bool" => "bool",
                        "int" => "int",
                        "float" => "float",
                        "str" => "str",
                        "set" => "set",
                        _ => "any",
                    })
                } else {
                    self.manifest.state.get(name).map(|v| v.type_name())
                }
            }
            Expr::Unary { op: storml_syntax::UnOp::Not, .. } => Some("bool"),
            Expr::Unary { op: storml_syntax::UnOp::Neg, .. } => Some("int"),
            Expr::Binary { op, .. } => match op {
                storml_syntax::BinOp::And
                | storml_syntax::BinOp::Or
                | storml_syntax::BinOp::Eq
                | storml_syntax::BinOp::Ne
                | storml_syntax::BinOp::Lt
                | storml_syntax::BinOp::Le
                | storml_syntax::BinOp::Gt
                | storml_syntax::BinOp::Ge
                | storml_syntax::BinOp::In => Some("bool"),
                _ => None,
            },
            Expr::Call { name, .. } => match name.as_str() {
                "len" => Some("int"),
                "has" => Some("bool"),
                "ruby" => Some("str"),
                _ => None,
            },
        }
    }

    fn check_expr(&mut self, expr: &Expr) {
        expr.walk(&mut |e| match e {
            Expr::Path { name, span } => {
                if let Some(g) = name.strip_prefix("game.") {
                    if self.manifest.present && !self.manifest.game.is_empty() && !self.manifest.game.contains_key(g) {
                        let help = suggest(g, self.manifest.game.keys().map(String::as_str))
                            .map(|s| format!("did you mean `game.{s}`?"));
                        let sev = if self.manifest.strict {
                            storml_syntax::Severity::Error
                        } else {
                            storml_syntax::Severity::Warning
                        };
                        self.diags.push(
                            Diagnostic::new(sev, "E005", *span, format!("undeclared engine variable `{name}`"))
                                .help_opt(help),
                        );
                    }
                } else {
                    self.reads.insert(name.clone());
                    if self.manifest.present && self.manifest.strict && !self.manifest.state.contains_key(name) {
                        let help = suggest(name, self.manifest.state.keys().map(String::as_str))
                            .map(|s| format!("did you mean `{s}`?"));
                        self.diags.push(
                            Diagnostic::error("E005", *span, format!("undeclared state variable `{name}`"))
                                .help_opt(help),
                        );
                    }
                }
            }
            Expr::Call { name, args, span } => {
                if !BUILTIN_FNS.contains(&name.as_str()) {
                    if let Some(ext) = self.manifest.externs.get(name) {
                        if args.len() != ext.args.len() {
                            self.diags.push(Diagnostic::error(
                                "E004",
                                *span,
                                format!("`{name}` expects {} argument(s), found {}", ext.args.len(), args.len()),
                            ));
                        }
                    } else if self.manifest.present {
                        let all = BUILTIN_FNS.iter().copied().chain(self.manifest.externs.keys().map(String::as_str));
                        let help = suggest(name, all).map(|s| format!("did you mean `{s}`?"));
                        let sev = if self.manifest.strict {
                            storml_syntax::Severity::Error
                        } else {
                            storml_syntax::Severity::Warning
                        };
                        self.diags.push(
                            Diagnostic::new(sev, "E005", *span, format!("unknown function `{name}`")).help_opt(help),
                        );
                    }
                }
            }
            _ => {}
        });
    }
}

fn collect_choices<'a>(stmts: &'a [Stmt], out: &mut Vec<&'a Choice>) {
    for s in stmts {
        match s {
            Stmt::Choice(c) => out.push(c),
            Stmt::If(i) => {
                for (_, b) in &i.branches {
                    collect_choices(b, out);
                }
                if let Some(o) = &i.otherwise {
                    collect_choices(o, out);
                }
            }
            _ => {}
        }
    }
}

fn ends_with_flow(stmts: &[Stmt]) -> bool {
    for s in stmts.iter().rev() {
        match s {
            Stmt::Divert(_) | Stmt::Choice(_) => return true,
            Stmt::If(i) => {
                let all_branches = i.branches.iter().all(|(_, b)| ends_with_flow(b))
                    && i.otherwise.as_ref().is_some_and(|o| ends_with_flow(o));
                if all_branches {
                    return true;
                }
            }
            Stmt::Roll(r) => {
                if !r.branches.is_empty() && r.branches.iter().all(|b| ends_with_flow(&b.body)) {
                    return true;
                }
            }
            Stmt::Select(sel) => {
                if sel.default.as_ref().is_some_and(|d| ends_with_flow(d))
                    && sel.cases.iter().all(|c| ends_with_flow(&c.body))
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use super::*;

    #[test]
    fn catches_dead_link_and_game_mutation() {
        let proj = Project::from_sources(
            PathBuf::new(),
            None,
            vec![(
                "t.storml".into(),
                PathBuf::from("t.storml"),
                "# start\n@entry\n#set game.water = \"high\"\n-> startt\n".into(),
            )],
        );
        let res = check_project(&proj);
        let codes: Vec<_> = res.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"E008"), "{codes:?}");
        assert!(codes.contains(&"E003"), "{codes:?}");
        let e3 = res.diagnostics.iter().find(|d| d.code == "E003").unwrap();
        assert!(e3.help.as_deref().unwrap_or("").contains("start"));
    }

    #[test]
    fn catches_choice_in_bubble() {
        let proj = Project::from_sources(
            PathBuf::new(),
            None,
            vec![(
                "b.storml".into(),
                PathBuf::from("b.storml"),
                "# bark\n@bubble\nmoi: hi\n* [nope] -> END\n".into(),
            )],
        );
        let res = check_project(&proj);
        assert!(res.diagnostics.iter().any(|d| d.code == "E007"));
    }
}
