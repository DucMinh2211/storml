//! The typed AST of a `.storml` / `.storml.md` document (docs/design.md §3).

use serde::{Deserialize, Serialize};

use crate::diag::Span;
use crate::expr::{Arg, Expr};

/// A piece of display text: literal text or an interpolated `{expr}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seg {
    Text(String),
    Expr(Expr),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Document {
    pub file: u32,
    pub nodes: Vec<Node>,
}

/// A `# node` or `## sub_node`. Sub-nodes are named `parent.sub`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub name: String,
    pub parent: Option<String>,
    pub full_name: String,
    pub decorators: Vec<Decorator>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

impl Node {
    /// The `#` node whose `##` children `.name` refers to.
    pub fn scope(&self) -> &str {
        self.parent.as_deref().unwrap_or(&self.name)
    }

    pub fn decorator(&self, name: &str) -> Option<&Decorator> {
        self.decorators.iter().find(|d| d.name == name)
    }

    pub fn has(&self, name: &str) -> bool {
        self.decorator(name).is_some()
    }

    /// Non-blocking dialogue (`@bubble` / `@push`).
    pub fn is_push(&self) -> bool {
        self.has("bubble") || self.has("push")
    }
}

/// `@entry`, `@bubble(priority: 10)`
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Decorator {
    pub name: String,
    pub args: Vec<Arg>,
    pub span: Span,
}

impl Decorator {
    pub fn arg(&self, name: &str) -> Option<&Expr> {
        self.args.iter().find(|a| a.name.as_deref() == Some(name)).map(|a| &a.value)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stmt {
    Line(Line),
    Choice(Choice),
    Divert(Divert),
    If(If),
    Set(Set),
    Emit(Emit),
    Roll(Roll),
    Passive(Passive),
    Interject(Interject),
    Select(Select),
}

/// `speaker [k: v]: text`, `> narration`, or plain text.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Line {
    pub speaker: Option<String>,
    pub attrs: Vec<(String, String)>,
    pub text: Vec<Seg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub span: Span,
}

/// `* [text] #if cond #require(cond, reason: "...") @fallback -> target`
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Choice {
    /// `*` sticky, `+` once-only.
    pub sticky: bool,
    pub text: Vec<Seg>,
    pub cond: Option<Expr>,
    pub require: Option<Expr>,
    pub reason: Option<String>,
    pub fallback: bool,
    pub divert: Option<Divert>,
    /// Indented lines under the choice.
    pub body: Vec<Stmt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub span: Span,
}

/// `-> target` (jump) or `=> target` (call, comes back on `-> RETURN`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Divert {
    pub call: bool,
    pub target: Target,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    End,
    Return,
    /// As written: `node`, `.sub` or `node.sub`.
    Node(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct If {
    pub branches: Vec<(Expr, Vec<Stmt>)>,
    pub otherwise: Option<Vec<Stmt>>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetOp {
    Assign,
    Add,
    Sub,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Set {
    pub path: String,
    pub op: SetOp,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Emit {
    pub name: String,
    pub args: Vec<Arg>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    CritSuccess,
    Success,
    Failure,
    CritFailure,
}

impl Outcome {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "crit_success" => Outcome::CritSuccess,
            "success" => Outcome::Success,
            "failure" => Outcome::Failure,
            "crit_failure" => Outcome::CritFailure,
            _ => return None,
        })
    }
    pub fn is_success(self) -> bool {
        matches!(self, Outcome::CritSuccess | Outcome::Success)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RollBranch {
    pub outcome: Outcome,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// `#roll skill: persuasion, dc: 15, advantage_if: ..., bonus: ...` + `#on <outcome>` branches.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Roll {
    pub skill: String,
    pub dc: Expr,
    pub advantage: Option<Expr>,
    pub disadvantage: Option<Expr>,
    pub bonus: Option<Expr>,
    pub branches: Vec<RollBranch>,
    pub span: Span,
}

/// `#passive skill: insight, dc: 12` (success body) [`#on failure` body] `#end`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Passive {
    pub skill: String,
    pub dc: Expr,
    pub bonus: Option<Expr>,
    pub success: Vec<Stmt>,
    pub failure: Vec<Stmt>,
    pub span: Span,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct When {
    pub cond: Expr,
    pub priority: i64,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// `#interject` + `#when cond, priority: n` cases: the highest-priority true case speaks.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Interject {
    pub cases: Vec<When>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectMode {
    Priority,
    Sequence,
    Cycle,
    Shuffle,
    Random,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Case {
    pub cond: Option<Expr>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// `#select mode` + `#case [cond]` ... `#default` ... `#end`
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Select {
    pub mode: SelectMode,
    pub cases: Vec<Case>,
    pub default: Option<Vec<Stmt>>,
    pub span: Span,
}

/// Resolves a divert target as written inside `node` to a full node name:
/// `.sub` is a child of the current `#` node; `name` is a `#` node, or else a sibling `##`.
pub fn resolve_target(raw: &str, node: &Node, exists: impl Fn(&str) -> bool) -> Option<String> {
    if let Some(sub) = raw.strip_prefix('.') {
        let full = format!("{}.{}", node.scope(), sub);
        return exists(&full).then_some(full);
    }
    if exists(raw) {
        return Some(raw.to_string());
    }
    let local = format!("{}.{}", node.scope(), raw);
    exists(&local).then_some(local)
}
