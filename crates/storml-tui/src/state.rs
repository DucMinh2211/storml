//! Pure application state (Model in TEA) for `storml-tui` with recursive nested block editing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use storml_check::{check_project, CheckResult};
use storml_syntax::{format_expr, Node, Outcome, Seg, Stmt, Target};
use storml_vm::{Session, StepResult};
use storml_world::Project;

use crate::input::TextInput;
use crate::theme::ThemeKind;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Editor,
    Playtest,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pane {
    Nodes,
    Stmts,
    Side,
}

impl Pane {
    pub fn next(self) -> Self {
        match self {
            Self::Nodes => Self::Stmts,
            Self::Stmts => Self::Side,
            Self::Side => Self::Nodes,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Nodes => Self::Side,
            Self::Stmts => Self::Nodes,
            Self::Side => Self::Stmts,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeFilter {
    All,
    Entry,
    Hub,
    Push,
    Issues,
}

impl NodeFilter {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Entry,
            Self::Entry => Self::Hub,
            Self::Hub => Self::Push,
            Self::Push => Self::Issues,
            Self::Issues => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Entry => "entry",
            Self::Hub => "hub",
            Self::Push => "bubble/push",
            Self::Issues => "issues",
        }
    }
}

/// One level of drill-in inside a nested block (`#if`, `#roll`, `#passive`, `#interject`, `#select`).
/// `branch: None` means viewing the list of branches; `branch: Some(i)` means editing statements inside branch `i`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeStep {
    If { stmt_idx: usize, branch: Option<usize> },
    Roll { stmt_idx: usize, branch: Option<usize> },
    Passive { stmt_idx: usize, branch: Option<usize> },
    Interject { stmt_idx: usize, branch: Option<usize> },
    Select { stmt_idx: usize, branch: Option<usize> },
}

impl ScopeStep {
    pub fn stmt_idx(&self) -> usize {
        match *self {
            Self::If { stmt_idx, .. }
            | Self::Roll { stmt_idx, .. }
            | Self::Passive { stmt_idx, .. }
            | Self::Interject { stmt_idx, .. }
            | Self::Select { stmt_idx, .. } => stmt_idx,
        }
    }

    pub fn branch(&self) -> Option<usize> {
        match *self {
            Self::If { branch, .. }
            | Self::Roll { branch, .. }
            | Self::Passive { branch, .. }
            | Self::Interject { branch, .. }
            | Self::Select { branch, .. } => branch,
        }
    }

    pub fn set_branch(&mut self, b: Option<usize>) {
        match self {
            Self::If { branch, .. }
            | Self::Roll { branch, .. }
            | Self::Passive { branch, .. }
            | Self::Interject { branch, .. }
            | Self::Select { branch, .. } => *branch = b,
        }
    }
}

#[derive(Clone, Debug)]
pub enum FormKind {
    AddLine,
    AddChoice,
    AddDivert,
    AddSet,
    AddEmit,
    AddIf,
    AddRoll,
    AddPassive,
    AddNode,
    EditNode,
    EditLine(usize),
    EditChoice(usize),
    EditDivert(usize),
    EditSet(usize),
    EditRoll(usize),
    EditPassive(usize),
    EditEmit(usize),
    EditIfCond(usize),
    AddCharacter,
    EditCharacter(String),
    AddSkill,
    EditSkill(String),
    AddStateVar,
    EditStateVar(String),
    AddGameVar,
    EditGameVar(String),
    AddEvent,
    EditEvent(String),
    EditProjectSettings,
    PlaytestSetVar,
    EditLocaleText { key: String, reason_key: Option<String> },
    AddLocale,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConfigTab {
    Characters,
    Skills,
    State,
    Game,
    Events,
    Project,
}

impl ConfigTab {
    pub const ALL: [Self; 6] = [
        Self::Characters,
        Self::Skills,
        Self::State,
        Self::Game,
        Self::Events,
        Self::Project,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Characters => "Characters",
            Self::Skills => "Skills",
            Self::State => "State",
            Self::Game => "Game",
            Self::Events => "Events",
            Self::Project => "Project",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let i = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[if i == 0 { Self::ALL.len() - 1 } else { i - 1 }]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SuggestKind {
    None,
    Speaker,
    Target,
    Skill,
    StateVar,
    ExprVar,
    Event,
    File,
    ParentNode,
    Decorator,
}

#[derive(Clone, Debug)]
pub struct FormField {
    pub label: String,
    pub input: TextInput,
    pub suggest: SuggestKind,
}

impl FormField {
    pub fn new(label: impl Into<String>, value: impl Into<String>, suggest: SuggestKind) -> Self {
        Self { label: label.into(), input: TextInput::new(value), suggest }
    }
}

#[derive(Clone, Debug)]
pub struct FormModal {
    pub title: String,
    pub kind: FormKind,
    pub fields: Vec<FormField>,
    pub active: usize,
    pub suggest_sel: usize,
}

#[derive(Clone, Debug)]
pub enum Overlay {
    None,
    AddMenu { selected: usize },
    Config { tab: ConfigTab, selected: usize },
    Form(FormModal),
    Help,
    ConfirmQuit,
}

pub const ADD_MENU_ITEMS: &[(char, &str, &str, FormKind)] = &[
    ('l', "Dialogue Line", "Speaker dialogue or narration (`{expr}` supported)", FormKind::AddLine),
    ('c', "Choice", "Sticky `*` or once-only `+` player choice with optional `#if`", FormKind::AddChoice),
    ('d', "Divert", "Jump `->` or subroutine call `=>` to node / `.sub` / `END`", FormKind::AddDivert),
    ('s', "Set Variable", "Mutate story state (`#set flags.x = true`, `+=`, `-=`)", FormKind::AddSet),
    ('e', "Emit Event", "Send structured event to game engine (`#emit name(...)`)", FormKind::AddEmit),
    ('i', "If / Else Block", "Conditional branch (`#if` / `#else`)", FormKind::AddIf),
    ('r', "BG3 Skill Roll", "Active dice check (`#roll skill, dc` with success/failure)", FormKind::AddRoll),
    ('p', "BG3 Passive Check", "Background check mid-dialogue (`#passive skill, dc`)", FormKind::AddPassive),
    ('n', "New Node / File", "Create `# node` or `## sub_node` in existing or new `.storml.md`", FormKind::AddNode),
];

pub struct NodeRef {
    pub doc_idx: usize,
    pub node_idx: usize,
    pub full_name: String,
    pub is_sub: bool,
    pub tag: String,
    pub is_entry: bool,
    pub is_hub: bool,
    pub is_push: bool,
    pub has_issue: bool,
    pub search_blob: String,
}

pub struct App {
    pub root: PathBuf,
    pub project: Project,
    pub check: CheckResult,
    pub all_nodes: Vec<NodeRef>,
    pub visible: Vec<usize>,
    pub node_sel: usize,
    pub stmt_sel: usize,
    /// Drill-in stack into nested `#if` / `#roll` / `#passive` / `#interject` / `#select` blocks.
    pub scope: Vec<ScopeStep>,
    pub side_scroll: u16,
    pub pane: Pane,
    pub mode: Mode,
    pub filter: NodeFilter,
    pub search: TextInput,
    pub searching: bool,
    pub word_wrap: bool,
    pub theme: ThemeKind,
    pub dirty: bool,
    pub manifest_dirty: bool,
    pub should_quit: bool,
    pub status_msg: String,
    pub overlay: Overlay,
    // Inline L10n panel (Editor mode only, toggled via `L`)
    pub l10n_open: bool,
    pub l10n_locales: Vec<String>,
    pub l10n_lang_idx: usize,
    pub l10n_cache: BTreeMap<String, BTreeMap<String, String>>,
    // Playtest state
    pub session: Option<Session>,
    pub last_step: Option<StepResult>,
    pub play_log: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SelectedL10n {
    pub key: String,
    pub source: String,
    pub reason_key: Option<String>,
    pub reason_source: Option<String>,
}

impl App {
    pub fn open(path: &Path) -> Result<Self, String> {
        let project = Project::load(path)?;
        let check = check_project(&project);
        let mut app = Self {
            root: path.to_path_buf(),
            project,
            check,
            all_nodes: Vec::new(),
            visible: Vec::new(),
            node_sel: 0,
            stmt_sel: 0,
            scope: Vec::new(),
            side_scroll: 0,
            pane: Pane::Nodes,
            mode: Mode::Editor,
            filter: NodeFilter::All,
            search: TextInput::default(),
            searching: false,
            word_wrap: true,
            theme: ThemeKind::Dark,
            dirty: false,
            manifest_dirty: false,
            should_quit: false,
            status_msg: "Ready. Press `?` for full keymap; `Enter` drills into #if/#roll/#passive blocks.".into(),
            overlay: Overlay::None,
            l10n_open: false,
            l10n_locales: Vec::new(),
            l10n_lang_idx: 0,
            l10n_cache: BTreeMap::new(),
            session: None,
            last_step: None,
            play_log: Vec::new(),
        };
        app.rebuild_node_index();
        app.reload_locales();
        Ok(app)
    }

    /// Scans `locales/*.toml` under `self.root` and caches raw key -> translation maps.
    pub fn reload_locales(&mut self) {
        let prev = self.active_l10n_lang().map(str::to_string);
        self.l10n_locales.clear();
        self.l10n_cache.clear();
        let dir = self.root.join("locales");
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) != Some("toml") {
                    continue;
                }
                let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else { continue };
                if let Ok(raw) = std::fs::read_to_string(&p) {
                    self.l10n_locales.push(stem.to_string());
                    self.l10n_cache.insert(stem.to_string(), storml_ir::locale_raw_map(&raw));
                }
            }
        }
        self.l10n_locales.sort();
        self.l10n_lang_idx = prev
            .and_then(|code| self.l10n_locales.iter().position(|l| l == &code))
            .unwrap_or(0);
    }

    pub fn active_l10n_lang(&self) -> Option<&str> {
        self.l10n_locales.get(self.l10n_lang_idx).map(String::as_str)
    }

    pub fn l10n_translation(&self, key: &str) -> Option<&str> {
        let lang = self.active_l10n_lang()?;
        self.l10n_cache.get(lang)?.get(key).map(String::as_str)
    }

    /// Returns the deterministic localization key and source template for the currently selected
    /// statement (Line or Choice) in `Mode::Editor`, including inside nested blocks.
    pub fn selected_stmt_l10n(&self) -> Option<SelectedL10n> {
        if self.in_branch_picker() {
            return None;
        }
        let target_stmt = self.current_stmts()?.get(self.stmt_sel)?;
        let target_ptr = target_stmt as *const Stmt;
        let node = self.current_node()?;
        let mut line_idx = 0usize;
        let mut choice_idx = 0usize;
        find_stmt_l10n(&node.full_name, &node.body, target_ptr, &mut line_idx, &mut choice_idx)
    }

    pub fn rebuild_node_index(&mut self) {
        self.all_nodes.clear();
        for (di, doc) in self.project.docs.iter().enumerate() {
            for (ni, n) in doc.nodes.iter().enumerate() {
                let is_push = n.is_push();
                let is_entry = n.has("entry");
                let is_hub = n.has("hub");
                let tag = if is_push {
                    "bubble/push"
                } else if is_entry {
                    "entry"
                } else if is_hub {
                    "hub"
                } else {
                    ""
                };
                let next_line = doc.nodes.get(ni + 1).map_or(u32::MAX, |nx| nx.span.line);
                let has_issue = self.check.diagnostics.iter().any(|d| {
                    d.span.file == doc.file && d.span.line >= n.span.line && d.span.line < next_line
                });
                let mut blob = format!("{} {tag}", n.full_name);
                for s in &n.body {
                    blob.push(' ');
                    blob.push_str(&summarize_stmt(s));
                }
                self.all_nodes.push(NodeRef {
                    doc_idx: di,
                    node_idx: ni,
                    full_name: n.full_name.clone(),
                    is_sub: n.parent.is_some(),
                    tag: tag.to_string(),
                    is_entry,
                    is_hub,
                    is_push,
                    has_issue,
                    search_blob: blob.to_lowercase(),
                });
            }
        }
        self.apply_filter();
    }

    pub fn apply_filter(&mut self) {
        let q = self.search.value.trim().to_lowercase();
        self.visible.clear();
        for (idx, n) in self.all_nodes.iter().enumerate() {
            let filter_ok = match self.filter {
                NodeFilter::All => true,
                NodeFilter::Entry => n.is_entry,
                NodeFilter::Hub => n.is_hub,
                NodeFilter::Push => n.is_push,
                NodeFilter::Issues => n.has_issue,
            };
            let search_ok = q.is_empty() || n.search_blob.contains(&q);
            if filter_ok && search_ok {
                self.visible.push(idx);
            }
        }
        if self.visible.is_empty() {
            self.node_sel = 0;
            self.stmt_sel = 0;
            self.scope.clear();
        } else {
            if self.node_sel >= self.visible.len() {
                self.node_sel = self.visible.len() - 1;
                self.scope.clear();
            }
            let len = self.center_item_count();
            if len == 0 {
                self.stmt_sel = 0;
            } else if self.stmt_sel >= len {
                self.stmt_sel = len - 1;
            }
        }
    }

    pub fn recheck(&mut self) {
        self.check = check_project(&self.project);
        self.rebuild_node_index();
    }

    pub fn selected_ref(&self) -> Option<&NodeRef> {
        let idx = *self.visible.get(self.node_sel)?;
        self.all_nodes.get(idx)
    }

    pub fn current_file_rel(&self) -> Option<&str> {
        let r = self.selected_ref()?;
        self.project.files.get(r.doc_idx).map(|f| f.rel.as_str())
    }

    pub fn current_node(&self) -> Option<&Node> {
        let r = self.selected_ref()?;
        self.project.docs.get(r.doc_idx)?.nodes.get(r.node_idx)
    }

    pub fn current_node_mut(&mut self) -> Option<&mut Node> {
        let r = self.selected_ref()?;
        let (di, ni) = (r.doc_idx, r.node_idx);
        self.project.docs.get_mut(di)?.nodes.get_mut(ni)
    }

    /// True if the center pane is currently showing a branch picker (e.g. `#on success` / `#on failure`).
    pub fn in_branch_picker(&self) -> bool {
        self.scope.last().is_some_and(|s| s.branch().is_none())
    }

    /// Returns the statement slice currently being edited (at any nesting depth), or `None` if in branch picker.
    pub fn current_stmts(&self) -> Option<&[Stmt]> {
        if self.in_branch_picker() {
            return None;
        }
        let mut stmts: &[Stmt] = &self.current_node()?.body;
        for step in &self.scope {
            let b = step.branch()?;
            stmts = branch_slice(stmts.get(step.stmt_idx())?, *step, b)?;
        }
        Some(stmts)
    }

    /// Returns the mutable statement Vec currently being edited (at any nesting depth).
    pub fn current_stmts_mut(&mut self) -> Option<&mut Vec<Stmt>> {
        if self.in_branch_picker() {
            return None;
        }
        let scope = self.scope.clone();
        let mut stmts: &mut Vec<Stmt> = &mut self.current_node_mut()?.body;
        for step in &scope {
            let b = step.branch()?;
            stmts = branch_vec_mut(stmts.get_mut(step.stmt_idx())?, *step, b)?;
        }
        Some(stmts)
    }

    /// When in a branch picker (`scope.last()` has `branch == None`), returns `(label, stmt_count)` for each branch.
    pub fn current_branch_labels(&self) -> Vec<(String, usize)> {
        let Some(last) = self.scope.last().copied() else { return Vec::new() };
        if last.branch().is_some() {
            return Vec::new();
        }
        let mut stmts: &[Stmt] = match self.current_node() {
            Some(n) => &n.body,
            None => return Vec::new(),
        };
        for step in &self.scope[..self.scope.len() - 1] {
            let Some(b) = step.branch() else { return Vec::new() };
            match stmts.get(step.stmt_idx()).and_then(|s| branch_slice(s, *step, b)) {
                Some(next) => stmts = next,
                None => return Vec::new(),
            }
        }
        let Some(stmt) = stmts.get(last.stmt_idx()) else { return Vec::new() };
        match stmt {
            Stmt::If(i) => {
                let mut out: Vec<(String, usize)> = i
                    .branches
                    .iter()
                    .enumerate()
                    .map(|(idx, (cond, body))| {
                        let mut c = String::new();
                        format_expr(cond, &mut c);
                        let kw = if idx == 0 { "#if" } else { "#elif" };
                        (format!("{kw} {c}"), body.len())
                    })
                    .collect();
                if let Some(o) = &i.otherwise {
                    out.push(("#else".into(), o.len()));
                }
                out
            }
            Stmt::Roll(r) => r
                .branches
                .iter()
                .map(|b| (format!("#on {}", outcome_name(b.outcome)), b.body.len()))
                .collect(),
            Stmt::Passive(p) => vec![
                ("#on success".into(), p.success.len()),
                ("#on failure".into(), p.failure.len()),
            ],
            Stmt::Interject(ij) => ij
                .cases
                .iter()
                .map(|w| {
                    let mut c = String::new();
                    format_expr(&w.cond, &mut c);
                    (format!("#when {c} (priority: {})", w.priority), w.body.len())
                })
                .collect(),
            Stmt::Select(sel) => {
                let mut out: Vec<(String, usize)> = sel
                    .cases
                    .iter()
                    .enumerate()
                    .map(|(idx, c)| {
                        let lbl = match &c.cond {
                            Some(e) => {
                                let mut s = String::new();
                                format_expr(e, &mut s);
                                format!("#case {s}")
                            }
                            None => format!("#case #{}", idx + 1),
                        };
                        (lbl, c.body.len())
                    })
                    .collect();
                if let Some(d) = &sel.default {
                    out.push(("#default".into(), d.len()));
                }
                out
            }
            _ => Vec::new(),
        }
    }

    pub fn center_item_count(&self) -> usize {
        if self.in_branch_picker() {
            self.current_branch_labels().len()
        } else {
            self.current_stmts().map_or(0, |s| s.len())
        }
    }

    /// Human-readable breadcrumb path of the current drill-in scope (e.g. `spirit_moi › #if › #else`).
    pub fn scope_breadcrumb(&self) -> String {
        let mut parts = Vec::new();
        if let Some(n) = self.current_node() {
            parts.push(n.full_name.clone());
        }
        for step in &self.scope {
            let blk = match step {
                ScopeStep::If { .. } => "#if",
                ScopeStep::Roll { .. } => "#roll",
                ScopeStep::Passive { .. } => "#passive",
                ScopeStep::Interject { .. } => "#interject",
                ScopeStep::Select { .. } => "#select",
            };
            match step.branch() {
                None => parts.push(format!("{blk} [branches]")),
                Some(b) => parts.push(format!("{blk}[{b}]")),
            }
        }
        parts.join(" › ")
    }

    /// Context-aware suggestions for the currently active form field (same symbol sources as `storml-lsp`).
    pub fn suggestions_for(&self, kind: SuggestKind, input: &str) -> Vec<(String, String)> {
        if kind == SuggestKind::None {
            return Vec::new();
        }
        let token = last_ident_token(input).to_lowercase();
        let mut items: Vec<(String, String)> = Vec::new();
        match kind {
            SuggestKind::Speaker => {
                for (id, ch) in &self.project.manifest.characters {
                    let role = ch.role.as_deref().unwrap_or("");
                    items.push((id.clone(), format!("{} {}", ch.name, role).trim().to_string()));
                }
            }
            SuggestKind::Target => {
                items.push(("END".into(), "End dialogue".into()));
                items.push(("RETURN".into(), "Return to caller".into()));
                let cur_scope = self.current_node().map(|n| n.scope().to_string());
                for n in &self.all_nodes {
                    if let Some(scope) = &cur_scope {
                        if let Some(sub) = n.full_name.strip_prefix(&format!("{scope}.")) {
                            items.push((format!(".{sub}"), "local sub-node".into()));
                        }
                    }
                    items.push((n.full_name.clone(), n.tag.clone()));
                }
            }
            SuggestKind::Skill => {
                for (id, sk) in &self.project.manifest.skills {
                    items.push((id.clone(), sk.label.clone()));
                }
            }
            SuggestKind::StateVar => {
                for (k, v) in &self.project.manifest.state {
                    items.push((k.clone(), format!("{} = {v}", v.type_name())));
                }
            }
            SuggestKind::ExprVar => {
                for (k, v) in &self.project.manifest.state {
                    items.push((k.clone(), format!("state ({})", v.type_name())));
                }
                for (k, gv) in &self.project.manifest.game {
                    items.push((format!("game.{k}"), format!("engine ({})", gv.ty)));
                }
                for (k, ef) in &self.project.manifest.externs {
                    items.push((format!("{k}()"), format!("extern -> {}", ef.ret)));
                }
            }
            SuggestKind::Event => {
                for (k, fields) in &self.project.manifest.events {
                    let sig: Vec<String> = fields.iter().map(|(a, t)| format!("{a}: {t}")).collect();
                    items.push((k.clone(), sig.join(", ")));
                }
            }
            SuggestKind::File => {
                for f in &self.project.files {
                    items.push((f.rel.clone(), "existing file".into()));
                }
            }
            SuggestKind::ParentNode => {
                for n in &self.all_nodes {
                    if !n.is_sub {
                        items.push((n.full_name.clone(), n.tag.clone()));
                    }
                }
            }
            SuggestKind::Decorator => {
                for (d, desc) in [
                    ("entry", "Story entry point"),
                    ("hub", "Recurring hub"),
                    ("bubble", "Non-blocking overhead bubble"),
                    ("push", "Non-blocking subtitle/banter"),
                    ("once", "Trigger push at most once"),
                    ("external", "Called by game engine"),
                ] {
                    items.push((d.into(), desc.into()));
                }
            }
            SuggestKind::None => {}
        }
        items
            .into_iter()
            .filter(|(label, _)| token.is_empty() || label.to_lowercase().contains(&token))
            .take(8)
            .collect()
    }
}

pub fn last_ident_token(s: &str) -> &str {
    let start = s
        .rfind(|c: char| !(c == '_' || c == '.' || c.is_alphanumeric()))
        .map_or(0, |i| i + 1);
    &s[start..]
}

fn branch_slice(stmt: &Stmt, step: ScopeStep, b: usize) -> Option<&[Stmt]> {
    match (stmt, step) {
        (Stmt::If(i), ScopeStep::If { .. }) => {
            if b < i.branches.len() {
                Some(&i.branches[b].1)
            } else {
                i.otherwise.as_deref()
            }
        }
        (Stmt::Roll(r), ScopeStep::Roll { .. }) => r.branches.get(b).map(|rb| rb.body.as_slice()),
        (Stmt::Passive(p), ScopeStep::Passive { .. }) => match b {
            0 => Some(&p.success),
            1 => Some(&p.failure),
            _ => None,
        },
        (Stmt::Interject(ij), ScopeStep::Interject { .. }) => ij.cases.get(b).map(|w| w.body.as_slice()),
        (Stmt::Select(sel), ScopeStep::Select { .. }) => {
            if b < sel.cases.len() {
                Some(&sel.cases[b].body)
            } else {
                sel.default.as_deref()
            }
        }
        _ => None,
    }
}

fn branch_vec_mut(stmt: &mut Stmt, step: ScopeStep, b: usize) -> Option<&mut Vec<Stmt>> {
    match (stmt, step) {
        (Stmt::If(i), ScopeStep::If { .. }) => {
            if b < i.branches.len() {
                Some(&mut i.branches[b].1)
            } else {
                i.otherwise.as_mut()
            }
        }
        (Stmt::Roll(r), ScopeStep::Roll { .. }) => r.branches.get_mut(b).map(|rb| &mut rb.body),
        (Stmt::Passive(p), ScopeStep::Passive { .. }) => match b {
            0 => Some(&mut p.success),
            1 => Some(&mut p.failure),
            _ => None,
        },
        (Stmt::Interject(ij), ScopeStep::Interject { .. }) => ij.cases.get_mut(b).map(|w| &mut w.body),
        (Stmt::Select(sel), ScopeStep::Select { .. }) => {
            if b < sel.cases.len() {
                Some(&mut sel.cases[b].body)
            } else {
                sel.default.as_mut()
            }
        }
        _ => None,
    }
}

pub fn outcome_name(o: Outcome) -> &'static str {
    match o {
        Outcome::CritSuccess => "crit_success",
        Outcome::Success => "success",
        Outcome::Failure => "failure",
        Outcome::CritFailure => "crit_failure",
    }
}

pub fn segs_to_text(segs: &[Seg]) -> String {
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

pub fn target_to_str(t: &Target) -> String {
    match t {
        Target::End => "END".into(),
        Target::Return => "RETURN".into(),
        Target::Node(n) => n.clone(),
    }
}

pub fn str_to_target(s: &str) -> Target {
    match s {
        "" | "END" => Target::End,
        "RETURN" => Target::Return,
        other => Target::Node(other.to_string()),
    }
}

pub fn summarize_stmt(s: &Stmt) -> String {
    match s {
        Stmt::Line(l) => {
            let txt = segs_to_text(&l.text);
            match &l.speaker {
                Some(sp) => format!("[LINE] {sp}: {txt}"),
                None => format!("[NARR] {txt}"),
            }
        }
        Stmt::Choice(c) => {
            let mk = if c.sticky { "*" } else { "+" };
            let txt = segs_to_text(&c.text);
            let dst = c.divert.as_ref().map(|d| format!(" -> {}", target_to_str(&d.target))).unwrap_or_default();
            format!("[CHOICE {mk}] {txt}{dst}")
        }
        Stmt::Divert(d) => format!("[DIVERT] {} {}", if d.call { "=>" } else { "->" }, target_to_str(&d.target)),
        Stmt::If(i) => format!("[IF] {} branch(es) [Enter to drill in]", i.branches.len() + usize::from(i.otherwise.is_some())),
        Stmt::Set(set) => {
            let mut val = String::new();
            format_expr(&set.value, &mut val);
            format!("[SET] {} = {val}", set.path)
        }
        Stmt::Emit(em) => format!("[EMIT] {}(...)", em.name),
        Stmt::Roll(r) => format!("[ROLL] {} ({} outcomes) [Enter to drill in]", r.skill, r.branches.len()),
        Stmt::Passive(p) => format!("[PASSIVE] {} [Enter to drill in]", p.skill),
        Stmt::Interject(ij) => format!("[INTERJECT] {} cases [Enter to drill in]", ij.cases.len()),
        Stmt::Select(sel) => format!("[SELECT {:?}] {} cases [Enter to drill in]", sel.mode, sel.cases.len()),
    }
}

fn find_stmt_l10n(
    node_id: &str,
    stmts: &[Stmt],
    target_ptr: *const Stmt,
    line_idx: &mut usize,
    choice_idx: &mut usize,
) -> Option<SelectedL10n> {
    for s in stmts {
        let matched = std::ptr::eq(s as *const Stmt, target_ptr);
        match s {
            Stmt::Line(l) => {
                let key = format!("{node_id}.l{}", *line_idx);
                *line_idx += 1;
                if matched {
                    return Some(SelectedL10n {
                        key,
                        source: segs_to_text(&l.text),
                        reason_key: None,
                        reason_source: None,
                    });
                }
            }
            Stmt::Choice(c) => {
                let key = format!("{node_id}.c{}", *choice_idx);
                *choice_idx += 1;
                if matched {
                    let (reason_key, reason_source) = match &c.reason {
                        Some(r) => (Some(format!("{key}.reason")), Some(r.clone())),
                        None => (None, None),
                    };
                    return Some(SelectedL10n {
                        key,
                        source: segs_to_text(&c.text),
                        reason_key,
                        reason_source,
                    });
                }
                if let Some(found) = find_stmt_l10n(node_id, &c.body, target_ptr, line_idx, choice_idx) {
                    return Some(found);
                }
            }
            Stmt::If(i) => {
                for (_, b) in &i.branches {
                    if let Some(found) = find_stmt_l10n(node_id, b, target_ptr, line_idx, choice_idx) {
                        return Some(found);
                    }
                }
                if let Some(o) = &i.otherwise {
                    if let Some(found) = find_stmt_l10n(node_id, o, target_ptr, line_idx, choice_idx) {
                        return Some(found);
                    }
                }
            }
            Stmt::Roll(r) => {
                for b in &r.branches {
                    if let Some(found) = find_stmt_l10n(node_id, &b.body, target_ptr, line_idx, choice_idx) {
                        return Some(found);
                    }
                }
            }
            Stmt::Passive(p) => {
                if let Some(found) = find_stmt_l10n(node_id, &p.success, target_ptr, line_idx, choice_idx) {
                    return Some(found);
                }
                if let Some(found) = find_stmt_l10n(node_id, &p.failure, target_ptr, line_idx, choice_idx) {
                    return Some(found);
                }
            }
            Stmt::Interject(ij) => {
                for w in &ij.cases {
                    if let Some(found) = find_stmt_l10n(node_id, &w.body, target_ptr, line_idx, choice_idx) {
                        return Some(found);
                    }
                }
            }
            Stmt::Select(sel) => {
                for c in &sel.cases {
                    if let Some(found) = find_stmt_l10n(node_id, &c.body, target_ptr, line_idx, choice_idx) {
                        return Some(found);
                    }
                }
                if let Some(d) = &sel.default {
                    if let Some(found) = find_stmt_l10n(node_id, d, target_ptr, line_idx, choice_idx) {
                        return Some(found);
                    }
                }
            }
            _ => {}
        }
    }
    None
}
