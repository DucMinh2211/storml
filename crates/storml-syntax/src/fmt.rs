//! Canonical pretty-printer (`Document -> String`) and fluent `AstBuilder` API
//! for future TUI / GUI editors (`Text ⇄ AST ⇄ UI`, docs/design.md §1, §8).

use crate::ast::*;
use crate::diag::Span;
use crate::expr::{Arg, BinOp, Expr, UnOp};
use crate::value::Value;

pub fn format_document(doc: &Document) -> String {
    let mut out = String::new();
    for (i, node) in doc.nodes.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        format_node(node, &mut out);
    }
    out
}

fn format_node(node: &Node, out: &mut String) {
    if node.parent.is_some() {
        out.push_str("## ");
    } else {
        out.push_str("# ");
    }
    out.push_str(&node.name);
    out.push('\n');
    for d in &node.decorators {
        out.push('@');
        out.push_str(&d.name);
        if !d.args.is_empty() {
            out.push('(');
            format_args(&d.args, out);
            out.push(')');
        }
        out.push('\n');
    }
    format_stmts(&node.body, 0, out);
}

fn format_stmts(stmts: &[Stmt], indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent);
    for s in stmts {
        match s {
            Stmt::Line(l) => {
                out.push_str(&pad);
                if let Some(sp) = &l.speaker {
                    out.push_str(sp);
                    if !l.attrs.is_empty() {
                        out.push_str(" [");
                        for (i, (k, v)) in l.attrs.iter().enumerate() {
                            if i > 0 {
                                out.push_str(", ");
                            }
                            out.push_str(k);
                            out.push_str(": ");
                            if v.contains([' ', ',']) {
                                out.push('"');
                                out.push_str(v);
                                out.push('"');
                            } else {
                                out.push_str(v);
                            }
                        }
                        out.push(']');
                    }
                    out.push_str(": ");
                    format_segs(&l.text, out);
                } else if l.attrs.iter().any(|(k, v)| k == "style" && v == "narration") {
                    out.push_str("> ");
                    format_segs(&l.text, out);
                } else {
                    format_segs(&l.text, out);
                }
                out.push('\n');
            }
            Stmt::Choice(c) => {
                out.push_str(&pad);
                out.push(if c.sticky { '*' } else { '+' });
                out.push_str(" [");
                format_segs(&c.text, out);
                out.push(']');
                if let Some(cond) = &c.cond {
                    out.push_str(" #if ");
                    format_expr(cond, out);
                }
                if let Some(req) = &c.require {
                    out.push_str(" #require(");
                    format_expr(req, out);
                    if let Some(r) = &c.reason {
                        out.push_str(", reason: ");
                        format_str(r, out);
                    }
                    out.push(')');
                }
                if c.fallback {
                    out.push_str(" @fallback");
                }
                if let Some(d) = &c.divert {
                    out.push(' ');
                    format_divert(d, out);
                }
                out.push('\n');
                if !c.body.is_empty() {
                    format_stmts(&c.body, indent + 1, out);
                }
            }
            Stmt::Divert(d) => {
                out.push_str(&pad);
                format_divert(d, out);
                out.push('\n');
            }
            Stmt::If(i) => {
                for (idx, (cond, body)) in i.branches.iter().enumerate() {
                    out.push_str(&pad);
                    out.push_str(if idx == 0 { "#if " } else { "#elif " });
                    format_expr(cond, out);
                    out.push('\n');
                    format_stmts(body, indent + 1, out);
                }
                if let Some(o) = &i.otherwise {
                    out.push_str(&pad);
                    out.push_str("#else\n");
                    format_stmts(o, indent + 1, out);
                }
                out.push_str(&pad);
                out.push_str("#end\n");
            }
            Stmt::Set(set) => {
                out.push_str(&pad);
                out.push_str("#set ");
                out.push_str(&set.path);
                out.push_str(match set.op {
                    SetOp::Assign => " = ",
                    SetOp::Add => " += ",
                    SetOp::Sub => " -= ",
                });
                format_expr(&set.value, out);
                out.push('\n');
            }
            Stmt::Emit(em) => {
                out.push_str(&pad);
                out.push_str("#emit ");
                out.push_str(&em.name);
                if !em.args.is_empty() {
                    out.push('(');
                    format_args(&em.args, out);
                    out.push(')');
                }
                out.push('\n');
            }
            Stmt::Roll(r) => {
                out.push_str(&pad);
                out.push_str("#roll skill: ");
                out.push_str(&r.skill);
                out.push_str(", dc: ");
                format_expr(&r.dc, out);
                if let Some(e) = &r.advantage {
                    out.push_str(", advantage_if: ");
                    format_expr(e, out);
                }
                if let Some(e) = &r.disadvantage {
                    out.push_str(", disadvantage_if: ");
                    format_expr(e, out);
                }
                if let Some(e) = &r.bonus {
                    out.push_str(", bonus: ");
                    format_expr(e, out);
                }
                out.push('\n');
                for b in &r.branches {
                    out.push_str(&pad);
                    out.push_str("#on ");
                    out.push_str(match b.outcome {
                        Outcome::CritSuccess => "crit_success",
                        Outcome::Success => "success",
                        Outcome::Failure => "failure",
                        Outcome::CritFailure => "crit_failure",
                    });
                    out.push('\n');
                    format_stmts(&b.body, indent + 1, out);
                }
                out.push_str(&pad);
                out.push_str("#end\n");
            }
            Stmt::Passive(p) => {
                out.push_str(&pad);
                out.push_str("#passive skill: ");
                out.push_str(&p.skill);
                out.push_str(", dc: ");
                format_expr(&p.dc, out);
                if let Some(e) = &p.bonus {
                    out.push_str(", bonus: ");
                    format_expr(e, out);
                }
                out.push('\n');
                format_stmts(&p.success, indent + 1, out);
                if !p.failure.is_empty() {
                    out.push_str(&pad);
                    out.push_str("#on failure\n");
                    format_stmts(&p.failure, indent + 1, out);
                }
                out.push_str(&pad);
                out.push_str("#end\n");
            }
            Stmt::Interject(ij) => {
                out.push_str(&pad);
                out.push_str("#interject\n");
                for w in &ij.cases {
                    out.push_str(&pad);
                    out.push_str("#when ");
                    format_expr(&w.cond, out);
                    if w.priority != 0 {
                        out.push_str(&format!(", priority: {}", w.priority));
                    }
                    out.push('\n');
                    format_stmts(&w.body, indent + 1, out);
                }
                out.push_str(&pad);
                out.push_str("#end\n");
            }
            Stmt::Select(sel) => {
                out.push_str(&pad);
                out.push_str("#select ");
                out.push_str(match sel.mode {
                    SelectMode::Priority => "priority",
                    SelectMode::Sequence => "sequence",
                    SelectMode::Cycle => "cycle",
                    SelectMode::Shuffle => "shuffle",
                    SelectMode::Random => "random",
                });
                out.push('\n');
                for c in &sel.cases {
                    out.push_str(&pad);
                    out.push_str("#case");
                    if let Some(cond) = &c.cond {
                        out.push(' ');
                        format_expr(cond, out);
                    }
                    out.push('\n');
                    format_stmts(&c.body, indent + 1, out);
                }
                if let Some(d) = &sel.default {
                    out.push_str(&pad);
                    out.push_str("#default\n");
                    format_stmts(d, indent + 1, out);
                }
                out.push_str(&pad);
                out.push_str("#end\n");
            }
        }
    }
}

fn format_divert(d: &Divert, out: &mut String) {
    out.push_str(if d.call { "=> " } else { "-> " });
    match &d.target {
        Target::End => out.push_str("END"),
        Target::Return => out.push_str("RETURN"),
        Target::Node(n) => out.push_str(n),
    }
}

fn format_segs(segs: &[Seg], out: &mut String) {
    for seg in segs {
        match seg {
            Seg::Text(t) => out.push_str(t),
            Seg::Expr(e) => {
                out.push('{');
                format_expr(e, out);
                out.push('}');
            }
        }
    }
}

fn format_args(args: &[Arg], out: &mut String) {
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        if let Some(n) = &a.name {
            out.push_str(n);
            out.push_str(": ");
        }
        format_expr(&a.value, out);
    }
}

fn format_str(s: &str, out: &mut String) {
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
}

pub fn format_expr(expr: &Expr, out: &mut String) {
    match expr {
        Expr::Lit { value } => match value {
            Value::Null => out.push_str("false"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Int(n) => out.push_str(&n.to_string()),
            Value::Float(x) => out.push_str(&x.to_string()),
            Value::Str(s) => format_str(s, out),
            Value::Set(set) => {
                out.push('[');
                for (i, item) in set.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    format_str(item, out);
                }
                out.push(']');
            }
        },
        Expr::Path { name, .. } => out.push_str(name),
        Expr::Unary { op, expr } => {
            out.push_str(match op {
                UnOp::Not => "!",
                UnOp::Neg => "-",
            });
            format_expr(expr, out);
        }
        Expr::Binary { op, lhs, rhs } => {
            format_expr(lhs, out);
            out.push_str(match op {
                BinOp::Or => " || ",
                BinOp::And => " && ",
                BinOp::Eq => " == ",
                BinOp::Ne => " != ",
                BinOp::Lt => " < ",
                BinOp::Le => " <= ",
                BinOp::Gt => " > ",
                BinOp::Ge => " >= ",
                BinOp::In => " in ",
                BinOp::Add => " + ",
                BinOp::Sub => " - ",
                BinOp::Mul => " * ",
                BinOp::Div => " / ",
                BinOp::Rem => " % ",
            });
            format_expr(rhs, out);
        }
        Expr::Call { name, args, .. } => {
            out.push_str(name);
            out.push('(');
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                format_expr(a, out);
            }
            out.push(')');
        }
        Expr::List { items } => {
            out.push('[');
            for (i, a) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                format_expr(a, out);
            }
            out.push(']');
        }
    }
}

/// Fluent builder for constructing StorML documents without typing syntax (TUI / GUI editors).
pub struct DocumentBuilder {
    doc: Document,
}

impl DocumentBuilder {
    pub fn new() -> Self {
        Self { doc: Document { file: 0, nodes: Vec::new() } }
    }

    pub fn node(mut self, name: &str, build: impl FnOnce(NodeBuilder) -> NodeBuilder) -> Self {
        let nb = build(NodeBuilder::new(name, None));
        self.doc.nodes.push(nb.finish());
        self
    }

    pub fn sub_node(mut self, parent: &str, name: &str, build: impl FnOnce(NodeBuilder) -> NodeBuilder) -> Self {
        let nb = build(NodeBuilder::new(name, Some(parent.to_string())));
        self.doc.nodes.push(nb.finish());
        self
    }

    pub fn build(self) -> Document {
        self.doc
    }

    pub fn to_source(self) -> String {
        format_document(&self.doc)
    }
}

pub struct NodeBuilder {
    node: Node,
}

impl NodeBuilder {
    fn new(name: &str, parent: Option<String>) -> Self {
        let full_name = match &parent {
            Some(p) => format!("{p}.{name}"),
            None => name.to_string(),
        };
        Self {
            node: Node {
                name: name.to_string(),
                parent,
                full_name,
                decorators: Vec::new(),
                body: Vec::new(),
                span: Span::default(),
            },
        }
    }

    pub fn decorator(mut self, name: &str) -> Self {
        self.node.decorators.push(Decorator { name: name.to_string(), args: Vec::new(), span: Span::default() });
        self
    }

    pub fn say(mut self, speaker: &str, text: &str) -> Self {
        self.node.body.push(Stmt::Line(Line {
            speaker: Some(speaker.to_string()),
            attrs: Vec::new(),
            text: vec![Seg::Text(text.to_string())],
            key: None,
            span: Span::default(),
        }));
        self
    }

    pub fn narrate(mut self, text: &str) -> Self {
        self.node.body.push(Stmt::Line(Line {
            speaker: None,
            attrs: vec![("style".into(), "narration".into())],
            text: vec![Seg::Text(text.to_string())],
            key: None,
            span: Span::default(),
        }));
        self
    }

    pub fn choice(mut self, sticky: bool, text: &str, target: Target) -> Self {
        self.node.body.push(Stmt::Choice(Choice {
            sticky,
            text: vec![Seg::Text(text.to_string())],
            cond: None,
            require: None,
            reason: None,
            fallback: false,
            divert: Some(Divert { call: false, target, span: Span::default() }),
            body: Vec::new(),
            key: None,
            span: Span::default(),
        }));
        self
    }

    pub fn divert(mut self, target: Target) -> Self {
        self.node.body.push(Stmt::Divert(Divert { call: false, target, span: Span::default() }));
        self
    }

    fn finish(self) -> Node {
        self.node
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_document;

    #[test]
    fn round_trip_format_and_builder() {
        let src = DocumentBuilder::new()
            .node("intro", |n| {
                n.decorator("entry")
                    .decorator("hub")
                    .say("moi", "Xin chào!")
                    .narrate("Lửa bập bùng.")
                    .choice(true, "Hỏi thêm", Target::Node(".ask".into()))
                    .choice(false, "Đi thôi", Target::End)
            })
            .sub_node("intro", "ask", |n| n.say("moi", "Có chuyện này.").divert(Target::Node("intro".into())))
            .to_source();

        let (doc1, d1) = parse_document(0, &src);
        assert!(d1.is_empty(), "{d1:?}\n{src}");
        let formatted = format_document(&doc1);
        let (doc2, d2) = parse_document(0, &formatted);
        assert!(d2.is_empty(), "{d2:?}");
        assert_eq!(formatted, format_document(&doc2));
        assert_eq!(doc1.nodes.len(), 2);
    }
}
