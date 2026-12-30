//! Line-based document parser. Headings start nodes, `#keyword` lines are directives,
//! `* [..]` / `+ [..]` are choices, `-> x` / `=> x` divert, everything else is dialogue or narration.

use crate::ast::*;
use crate::diag::{suggest, Diagnostic, Span};
use crate::expr::{Arg, ExprParser, PResult};
use crate::expr::Expr;
use crate::lexer::{lex, Tok, Token};
use crate::value::Value;

pub const DIRECTIVES: &[&str] = &[
    "if", "elif", "else", "end", "set", "emit", "roll", "on", "passive", "interject", "when", "select", "case",
    "default",
];

#[derive(Clone, Debug)]
struct RawLine {
    no: u32,
    indent: usize,
    /// 1-based char column of the first non-blank char.
    col: u32,
    /// The line without leading or trailing blanks.
    text: String,
}

pub fn parse_document(file: u32, src: &str) -> (Document, Vec<Diagnostic>) {
    let mut p = Parser { lines: split_lines(src), pos: 0, file, diags: Vec::new() };
    let nodes = p.nodes();
    (Document { file, nodes }, p.diags)
}

/// Drops blank lines, `//` comments, front matter, fenced code, HTML comments and `---` rules.
fn split_lines(src: &str) -> Vec<RawLine> {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut out = Vec::new();
    let (mut started, mut front, mut fence) = (false, false, false);
    for (i, raw) in src.lines().enumerate() {
        let text = raw.trim_end();
        let trimmed = text.trim_start();
        if front {
            if trimmed == "---" {
                front = false;
            }
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if !started && trimmed == "---" {
            started = true;
            front = true;
            continue;
        }
        started = true;
        if trimmed.starts_with("```") {
            fence = !fence;
            continue;
        }
        let rule = trimmed.len() >= 3 && trimmed.chars().all(|c| c == '-');
        if fence || rule || trimmed.starts_with("//") || (trimmed.starts_with("<!--") && trimmed.ends_with("-->")) {
            continue;
        }
        let lead: Vec<char> = text.chars().take_while(|c| c.is_whitespace()).collect();
        let indent = lead.iter().map(|&c| if c == '\t' { 4 } else { 1 }).sum();
        out.push(RawLine { no: i as u32 + 1, indent, col: lead.len() as u32 + 1, text: trimmed.to_string() });
    }
    out
}

/// `# name` / `## name`: level and name. `#if` is not a heading.
fn heading(t: &str) -> Option<(usize, &str)> {
    let level = t.chars().take_while(|&c| c == '#').count();
    if level == 0 {
        return None;
    }
    let rest = &t[level..];
    (rest.is_empty() || rest.starts_with([' ', '\t'])).then(|| (level, rest.trim()))
}

/// `#if x` -> `if`.
fn directive_kw(t: &str) -> Option<&str> {
    let rest = t.strip_prefix('#')?;
    if !rest.chars().next()?.is_alphabetic() {
        return None;
    }
    let end = rest.find(|c: char| !(c == '_' || c.is_alphanumeric())).unwrap_or(rest.len());
    Some(&rest[..end])
}

fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c == '_' || c.is_alphabetic()) && chars.all(|c| c == '_' || c.is_alphanumeric())
}

/// 1-based column of `sub`, which must be a slice of `l.text`.
fn col_of(l: &RawLine, sub: &str) -> u32 {
    let off = (sub.as_ptr() as usize).saturating_sub(l.text.as_ptr() as usize).min(l.text.len());
    l.col + l.text[..off].chars().count() as u32
}

/// `[outer [inner] text] rest` -> (`outer [inner] text`, `rest`).
fn split_bracket(s: &str) -> Option<(&str, &str)> {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[1..i], &s[i + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

/// `speaker [k: v]: text` -> parts. The speaker id is ASCII so prose is never mistaken for it.
fn split_dialogue(t: &str) -> Option<(&str, Vec<(String, String)>, &str)> {
    if !t.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        return None;
    }
    let end = t.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(t.len());
    let speaker = &t[..end];
    let mut rest = t[end..].trim_start();
    let mut attrs = Vec::new();
    if let Some(r) = rest.strip_prefix('[') {
        let close = r.find(']')?;
        attrs = parse_attrs(&r[..close]);
        rest = r[close + 1..].trim_start();
    }
    let rest = rest.strip_prefix(':')?;
    if !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    Some((speaker, attrs, rest.trim_start()))
}

fn parse_attrs(s: &str) -> Vec<(String, String)> {
    s.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once(':') {
            Some((k, v)) => (k.trim().to_string(), v.trim().trim_matches('"').to_string()),
            None => ("tag".to_string(), p.trim_matches('"').to_string()),
        })
        .collect()
}

fn require_args(p: &mut ExprParser) -> PResult<(Expr, Option<String>)> {
    p.expect(Tok::LParen, "`(`")?;
    let cond = p.expr()?;
    let mut reason = None;
    if p.eat(&Tok::Comma) {
        let key = p.ident("`reason`")?;
        if key != "reason" {
            return Err((p.span(), format!("unknown `#require` argument `{key}`; expected `reason`")));
        }
        p.expect(Tok::Colon, "`:`")?;
        match p.bump() {
            Some(Tok::Str(s)) => reason = Some(s),
            _ => return Err((p.span(), "`reason` must be a string".into())),
        }
    }
    p.expect(Tok::RParen, "`)`")?;
    Ok((cond, reason))
}

fn set_args(p: &mut ExprParser) -> PResult<(String, SetOp, Expr)> {
    let (path, _) = p.path("a variable name")?;
    let at = p.span();
    let op = match p.bump() {
        Some(Tok::Assign) => SetOp::Assign,
        Some(Tok::PlusAssign) => SetOp::Add,
        Some(Tok::MinusAssign) => SetOp::Sub,
        _ => return Err((at, "expected `=`, `+=` or `-=`".into())),
    };
    let value = p.expr()?;
    p.expect_end()?;
    Ok((path, op, value))
}

fn emit_args(p: &mut ExprParser) -> PResult<(String, Vec<Arg>)> {
    let (name, _) = p.path("an event name")?;
    let mut args = Vec::new();
    if p.eat(&Tok::LParen) {
        args = p.args()?;
        p.expect(Tok::RParen, "`)`")?;
    }
    p.expect_end()?;
    Ok((name, args))
}

struct Parser {
    lines: Vec<RawLine>,
    pos: usize,
    file: u32,
    diags: Vec<Diagnostic>,
}

impl Parser {
    fn line_span(&self, l: &RawLine) -> Span {
        Span::new(self.file, l.no, l.col, l.text.chars().count() as u32)
    }

    fn err(&mut self, span: Span, msg: impl Into<String>) {
        self.diags.push(Diagnostic::error("E001", span, msg));
    }

    fn err_help(&mut self, span: Span, msg: impl Into<String>, help: impl Into<String>) {
        self.diags.push(Diagnostic::error("E001", span, msg).with_help(help));
    }

    fn lex_sub(&mut self, l: &RawLine, sub: &str) -> Option<Vec<Token>> {
        match lex(sub, col_of(l, sub)) {
            Ok(t) => Some(t),
            Err((col, msg)) => {
                self.err(Span::new(self.file, l.no, col, 1), msg);
                None
            }
        }
    }

    fn exprp<'t>(&self, toks: &'t [Token], l: &RawLine) -> ExprParser<'t> {
        ExprParser::new(toks, self.file, l.no, l.col + l.text.chars().count() as u32)
    }

    fn at_kw(&self) -> Option<String> {
        self.lines.get(self.pos).and_then(|l| directive_kw(&l.text)).map(str::to_string)
    }

    fn missing_end(&mut self, what: &str, span: Span) {
        self.err_help(span, format!("`#{what}` block is missing its `#end`"), "close the block with `#end`");
    }

    fn nodes(&mut self) -> Vec<Node> {
        let mut nodes = Vec::new();
        let mut parent: Option<String> = None;
        let mut orphan_reported = false;
        while let Some(l) = self.lines.get(self.pos).cloned() {
            let Some((level, name)) = heading(&l.text).map(|(lv, n)| (lv, n.to_string())) else {
                if !orphan_reported {
                    let span = self.line_span(&l);
                    self.err_help(span, "content outside of a node", "start a node with a heading such as `# intro`");
                    orphan_reported = true;
                }
                self.pos += 1;
                continue;
            };
            self.pos += 1;
            let span = self.line_span(&l);
            let mut level = level;
            if level > 2 {
                self.diags.push(
                    Diagnostic::error("E007", span, "StorML only has two node levels (`#` and `##`)")
                        .with_help("make this a `##` sibling node"),
                );
                level = 2;
            }
            if !is_ident(&name) {
                self.err_help(
                    span,
                    format!("invalid node name `{name}`"),
                    "node names use letters, digits and `_`, e.g. `moi_greeting`",
                );
            }
            let (full_name, par) = if level == 1 {
                parent = Some(name.clone());
                (name.clone(), None)
            } else if let Some(p) = &parent {
                (format!("{p}.{name}"), Some(p.clone()))
            } else {
                self.err(span, "a `##` sub-node must come after a `#` node");
                (name.clone(), None)
            };
            let decorators = self.decorators();
            let body = self.block(&[], None);
            nodes.push(Node { name, parent: par, full_name, decorators, body, span });
        }
        nodes
    }

    fn decorators(&mut self) -> Vec<Decorator> {
        let mut out = Vec::new();
        while let Some(l) = self.lines.get(self.pos).cloned() {
            if !l.text.starts_with('@') {
                break;
            }
            self.pos += 1;
            let Some(toks) = self.lex_sub(&l, &l.text) else { continue };
            let mut p = self.exprp(&toks, &l);
            while !p.at_end() {
                let span = p.span();
                let Some(Tok::At(name)) = p.bump() else {
                    self.err(span, "expected a decorator such as `@entry`");
                    break;
                };
                let mut args = Vec::new();
                if p.eat(&Tok::LParen) {
                    match p.args().and_then(|a| p.expect(Tok::RParen, "`)`").map(|_| a)) {
                        Ok(a) => args = a,
                        Err((s, m)) => {
                            self.err(s, m);
                            break;
                        }
                    }
                }
                out.push(Decorator { name, args, span });
            }
        }
        out
    }

    /// Statements until a heading, a terminating directive in `terms`, or a line indented at
    /// or below `min_indent` (the end of a choice body).
    fn block(&mut self, terms: &[&str], min_indent: Option<usize>) -> Vec<Stmt> {
        let mut out = Vec::new();
        while let Some(l) = self.lines.get(self.pos) {
            if heading(&l.text).is_some() || min_indent.is_some_and(|mi| l.indent <= mi) {
                break;
            }
            if directive_kw(&l.text).is_some_and(|k| terms.contains(&k)) {
                break;
            }
            if let Some(s) = self.stmt(terms) {
                out.push(s);
            }
        }
        out
    }

    fn stmt(&mut self, terms: &[&str]) -> Option<Stmt> {
        let l = self.lines[self.pos].clone();
        let t = l.text.as_str();
        let span = self.line_span(&l);
        if t.starts_with('@') {
            self.pos += 1;
            self.err_help(
                span,
                "decorators must come right after a node heading",
                "move it under the `#` line, or put `@fallback` at the end of a choice line",
            );
            return None;
        }
        if t.starts_with("->") || t.starts_with("=>") {
            self.pos += 1;
            let toks = self.lex_sub(&l, t)?;
            let mut p = self.exprp(&toks, &l);
            let call = p.bump() == Some(Tok::FatArrow);
            let d = self.target(&mut p, call)?;
            if let Err((s, m)) = p.expect_end() {
                self.err(s, m);
            }
            return Some(Stmt::Divert(d));
        }
        if t.starts_with(['*', '+']) && t[1..].trim_start().starts_with('[') {
            return self.choice(&l, terms);
        }
        if let Some(rest) = t.strip_prefix('>') {
            self.pos += 1;
            let text = self.text(rest.trim(), &l);
            let attrs = vec![("style".to_string(), "narration".to_string())];
            return Some(Stmt::Line(Line { speaker: None, attrs, text, key: None, span }));
        }
        if let Some(kw) = directive_kw(t).map(str::to_string) {
            return self.directive(&kw, &l);
        }
        self.pos += 1;
        Some(Stmt::Line(match split_dialogue(t) {
            Some((speaker, attrs, rest)) => {
                let text = self.text(rest, &l);
                Line { speaker: Some(speaker.to_string()), attrs, text, key: None, span }
            }
            None => Line { speaker: None, attrs: Vec::new(), text: self.text(t, &l), key: None, span },
        }))
    }

    /// Display text with `{expr}` interpolation; `\{` is a literal brace.
    fn text(&mut self, s: &str, l: &RawLine) -> Vec<Seg> {
        let base = col_of(l, s);
        let chars: Vec<char> = s.chars().collect();
        let (mut segs, mut buf, mut i) = (Vec::new(), String::new(), 0);
        while i < chars.len() {
            let c = chars[i];
            if c == '\\' && matches!(chars.get(i + 1), Some('{') | Some('}')) {
                buf.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c != '{' {
                buf.push(c);
                i += 1;
                continue;
            }
            let (mut depth, mut in_str, mut close, mut j) = (0, false, None, i);
            while j < chars.len() {
                match (in_str, chars[j]) {
                    (true, '\\') => j += 1,
                    (true, '"') => in_str = false,
                    (false, '"') => in_str = true,
                    (false, '{') => depth += 1,
                    (false, '}') => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(j);
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            let Some(close) = close else {
                self.err(Span::new(self.file, l.no, base + i as u32, 1), "unclosed `{` in text");
                buf.extend(&chars[i..]);
                break;
            };
            let inner: String = chars[i + 1..close].iter().collect();
            match lex(&inner, base + i as u32 + 1) {
                Ok(toks) => {
                    let mut p = ExprParser::new(&toks, self.file, l.no, base + close as u32);
                    match p.expr().and_then(|e| p.expect_end().map(|_| e)) {
                        Ok(e) => {
                            if !buf.is_empty() {
                                segs.push(Seg::Text(std::mem::take(&mut buf)));
                            }
                            segs.push(Seg::Expr(e));
                        }
                        Err((s, m)) => self.err(s, m),
                    }
                }
                Err((col, m)) => self.err(Span::new(self.file, l.no, col, 1), m),
            }
            i = close + 1;
        }
        if !buf.is_empty() {
            segs.push(Seg::Text(buf));
        }
        segs
    }

    /// The target after `->` / `=>`: `END`, `RETURN`, `.sub`, `node` or `node.sub`.
    fn target(&mut self, p: &mut ExprParser, call: bool) -> Option<Divert> {
        let start = p.span();
        let raw = if p.eat(&Tok::Dot) {
            p.ident("a sub-node name").map(|n| format!(".{n}"))
        } else {
            p.path("a node name, `END` or `RETURN`").map(|(n, _)| n)
        };
        let raw = match raw {
            Ok(r) => r,
            Err((s, m)) => {
                self.err(s, m);
                return None;
            }
        };
        let target = match raw.as_str() {
            "END" => Target::End,
            "RETURN" => Target::Return,
            _ => Target::Node(raw),
        };
        Some(Divert { call, target, span: p.span_from(start) })
    }

    fn choice(&mut self, l: &RawLine, terms: &[&str]) -> Option<Stmt> {
        self.pos += 1;
        let span = self.line_span(l);
        let t = l.text.as_str();
        let Some((inner, after)) = split_bracket(t[1..].trim_start()) else {
            self.err(span, "unclosed `[` in choice");
            return None;
        };
        let text = self.text(inner, l);
        let mut c = Choice {
            sticky: t.starts_with('*'),
            text,
            cond: None,
            require: None,
            reason: None,
            fallback: false,
            divert: None,
            body: Vec::new(),
            key: None,
            span,
        };
        if let Some(toks) = self.lex_sub(l, after) {
            let mut p = self.exprp(&toks, l);
            while !p.at_end() {
                let sp = p.span();
                match p.bump() {
                    Some(Tok::Hash(k)) if k == "if" => match p.expr() {
                        Ok(e) => c.cond = Some(e),
                        Err((s, m)) => {
                            self.err(s, m);
                            break;
                        }
                    },
                    Some(Tok::Hash(k)) if k == "require" => match require_args(&mut p) {
                        Ok((e, r)) => {
                            c.require = Some(e);
                            c.reason = r;
                        }
                        Err((s, m)) => {
                            self.err(s, m);
                            break;
                        }
                    },
                    Some(Tok::At(k)) if k == "fallback" => c.fallback = true,
                    Some(Tok::At(k)) => {
                        self.diags.push(Diagnostic::warning("W009", sp, format!("unknown choice decorator `@{k}`")))
                    }
                    Some(arrow @ (Tok::Arrow | Tok::FatArrow)) => {
                        c.divert = self.target(&mut p, arrow == Tok::FatArrow);
                        if let Err((s, m)) = p.expect_end() {
                            self.err(s, m);
                        }
                        break;
                    }
                    Some(other) => {
                        self.err_help(
                            sp,
                            format!("unexpected {} after the choice text", other.describe()),
                            "a choice line is `* [text] #if cond #require(cond, reason: \"..\") @fallback -> target`",
                        );
                        break;
                    }
                    None => break,
                }
            }
        }
        c.body = self.block(terms, Some(l.indent));
        Some(Stmt::Choice(c))
    }

    fn cond_expr(&mut self, l: &RawLine, src: &str) -> Option<Expr> {
        let toks = self.lex_sub(l, src)?;
        let mut p = self.exprp(&toks, l);
        match p.expr().and_then(|e| p.expect_end().map(|_| e)) {
            Ok(e) => Some(e),
            Err((s, m)) => {
                self.err(s, m);
                None
            }
        }
    }

    fn arg_list(&mut self, l: &RawLine, src: &str) -> Vec<Arg> {
        let Some(toks) = self.lex_sub(l, src) else { return Vec::new() };
        let mut p = self.exprp(&toks, l);
        match p.args().and_then(|a| p.expect_end().map(|_| a)) {
            Ok(a) => a,
            Err((s, m)) => {
                self.err(s, m);
                Vec::new()
            }
        }
    }

    fn directive(&mut self, kw: &str, l: &RawLine) -> Option<Stmt> {
        let span = self.line_span(l);
        let rest = &l.text[1 + kw.len()..];
        self.pos += 1;
        match kw {
            "if" => Some(self.if_stmt(l, rest, span)),
            "set" => {
                let toks = self.lex_sub(l, rest)?;
                let mut p = self.exprp(&toks, l);
                match set_args(&mut p) {
                    Ok((path, op, value)) => Some(Stmt::Set(Set { path, op, value, span })),
                    Err((s, m)) => {
                        self.err(s, m);
                        None
                    }
                }
            }
            "emit" => {
                let toks = self.lex_sub(l, rest)?;
                let mut p = self.exprp(&toks, l);
                match emit_args(&mut p) {
                    Ok((name, args)) => Some(Stmt::Emit(Emit { name, args, span })),
                    Err((s, m)) => {
                        self.err(s, m);
                        None
                    }
                }
            }
            "roll" => Some(self.roll(l, rest, span)),
            "passive" => Some(self.passive(l, rest, span)),
            "interject" => Some(self.interject(span)),
            "select" => Some(self.select(rest, span)),
            "end" | "else" | "elif" | "on" | "when" | "case" | "default" => {
                self.err(span, format!("unexpected `#{kw}`: there is no open block for it"));
                None
            }
            "goto" | "return" | "call" | "call_node" => {
                self.err_help(
                    span,
                    format!("`#{kw}` is not a StorML directive"),
                    "navigate with arrows: `-> node`, `-> END`, `-> RETURN`, or `=> node` to call and come back",
                );
                None
            }
            _ => {
                let help = suggest(kw, DIRECTIVES.iter().copied()).map(|s| format!("did you mean `#{s}`?"));
                self.diags.push(Diagnostic::error("E001", span, format!("unknown directive `#{kw}`")).help_opt(help));
                None
            }
        }
    }

    fn if_stmt(&mut self, l: &RawLine, rest: &str, span: Span) -> Stmt {
        let mut branches = Vec::new();
        let mut otherwise = None;
        let mut cond = self.cond_expr(l, rest);
        loop {
            let body = self.block(&["elif", "else", "end"], None);
            branches.push((cond.take().unwrap_or(Expr::Lit { value: Value::Bool(false) }), body));
            match self.at_kw().as_deref() {
                Some("elif") => {
                    let l2 = self.lines[self.pos].clone();
                    self.pos += 1;
                    cond = self.cond_expr(&l2, &l2.text[5..]);
                }
                Some("else") => {
                    self.pos += 1;
                    otherwise = Some(self.block(&["end"], None));
                    self.close("if", span);
                    break;
                }
                Some("end") => {
                    self.pos += 1;
                    break;
                }
                _ => {
                    self.missing_end("if", span);
                    break;
                }
            }
        }
        Stmt::If(If { branches, otherwise, span })
    }

    /// Consumes `#end`, or reports that it is missing.
    fn close(&mut self, what: &str, span: Span) {
        if self.at_kw().as_deref() == Some("end") {
            self.pos += 1;
        } else {
            self.missing_end(what, span);
        }
    }

    /// Statements between a block header and its first `#on` / `#when` / `#case` are not allowed.
    fn no_stray(&mut self, terms: &[&str], span: Span, help: &str) {
        if !self.block(terms, None).is_empty() {
            self.err_help(span, "lines here must be inside a branch of the block", help);
        }
    }

    fn check_args(&mut self, args: &[Arg], allowed: &[&str], what: &str) {
        for a in args {
            if let Some(n) = &a.name {
                if !allowed.contains(&n.as_str()) {
                    let help = suggest(n, allowed.iter().copied()).map(|s| format!("did you mean `{s}`?"));
                    self.diags.push(
                        Diagnostic::warning("W009", a.span, format!("unknown `#{what}` argument `{n}`")).help_opt(help),
                    );
                }
            }
        }
    }

    fn skill_dc(&mut self, args: &[Arg], span: Span, what: &str) -> (String, Expr) {
        let skill = args
            .iter()
            .find(|a| a.name.as_deref() == Some("skill") || a.name.is_none())
            .and_then(|a| a.value.as_name());
        let dc = args.iter().find(|a| a.name.as_deref() == Some("dc")).map(|a| a.value.clone());
        if skill.is_none() {
            self.err_help(span, format!("`#{what}` needs a skill"), format!("e.g. `#{what} skill: insight, dc: 12`"));
        }
        if dc.is_none() {
            self.err_help(span, format!("`#{what}` needs a difficulty class"), "add `dc: 12`");
        }
        (skill.unwrap_or_default(), dc.unwrap_or(Expr::Lit { value: Value::Int(10) }))
    }

    fn named(args: &[Arg], name: &str) -> Option<Expr> {
        args.iter().find(|a| a.name.as_deref() == Some(name)).map(|a| a.value.clone())
    }

    fn roll(&mut self, l: &RawLine, rest: &str, span: Span) -> Stmt {
        let args = self.arg_list(l, rest);
        self.check_args(
            &args,
            &["skill", "dc", "advantage_if", "disadvantage_if", "advantage", "disadvantage", "bonus"],
            "roll",
        );
        let (skill, dc) = self.skill_dc(&args, span, "roll");
        let advantage = Self::named(&args, "advantage_if").or_else(|| Self::named(&args, "advantage"));
        let disadvantage = Self::named(&args, "disadvantage_if").or_else(|| Self::named(&args, "disadvantage"));
        let bonus = Self::named(&args, "bonus");
        self.no_stray(&["on", "end"], span, "start each branch with `#on success` / `#on failure`");
        let mut branches = Vec::new();
        loop {
            match self.at_kw().as_deref() {
                Some("on") => {
                    let l2 = self.lines[self.pos].clone();
                    self.pos += 1;
                    let name = l2.text[3..].trim();
                    let outcome = Outcome::parse(name);
                    let bspan = self.line_span(&l2);
                    if outcome.is_none() {
                        let all = ["crit_success", "success", "failure", "crit_failure"];
                        let help = suggest(name, all).map(|s| format!("did you mean `{s}`?"));
                        self.diags.push(
                            Diagnostic::error("E001", bspan, format!("unknown roll outcome `{name}`"))
                                .help_opt(help.or(Some("outcomes: crit_success, success, failure, crit_failure".into()))),
                        );
                    }
                    let body = self.block(&["on", "end"], None);
                    if let Some(outcome) = outcome {
                        branches.push(RollBranch { outcome, body, span: bspan });
                    }
                }
                Some("end") => {
                    self.pos += 1;
                    break;
                }
                _ => {
                    self.missing_end("roll", span);
                    break;
                }
            }
        }
        Stmt::Roll(Roll { skill, dc, advantage, disadvantage, bonus, branches, span })
    }

    fn passive(&mut self, l: &RawLine, rest: &str, span: Span) -> Stmt {
        let args = self.arg_list(l, rest);
        self.check_args(&args, &["skill", "dc", "bonus"], "passive");
        let (skill, dc) = self.skill_dc(&args, span, "passive");
        let bonus = Self::named(&args, "bonus");
        let success = self.block(&["on", "end"], None);
        let mut failure = Vec::new();
        if self.at_kw().as_deref() == Some("on") {
            let l2 = self.lines[self.pos].clone();
            self.pos += 1;
            if l2.text[3..].trim() != "failure" {
                let s = self.line_span(&l2);
                self.err_help(s, "`#passive` only has an `#on failure` branch", "the lines right after `#passive` run on success");
            }
            failure = self.block(&["end"], None);
        }
        self.close("passive", span);
        Stmt::Passive(Passive { skill, dc, bonus, success, failure, span })
    }

    fn interject(&mut self, span: Span) -> Stmt {
        self.no_stray(&["when", "end"], span, "start each case with `#when cond, priority: n`");
        let mut cases = Vec::new();
        loop {
            match self.at_kw().as_deref() {
                Some("when") => {
                    let l2 = self.lines[self.pos].clone();
                    self.pos += 1;
                    let wspan = self.line_span(&l2);
                    let args = self.arg_list(&l2, &l2.text[5..]);
                    self.check_args(&args, &["priority"], "when");
                    let cond = args.iter().find(|a| a.name.is_none()).map(|a| a.value.clone());
                    if cond.is_none() {
                        self.err_help(wspan, "`#when` needs a condition", "e.g. `#when \"soi\" in party, priority: 10`");
                    }
                    let priority = Self::named(&args, "priority").and_then(|e| e.literal()).and_then(|v| v.as_i64());
                    let body = self.block(&["when", "end"], None);
                    cases.push(When {
                        cond: cond.unwrap_or(Expr::Lit { value: Value::Bool(false) }),
                        priority: priority.unwrap_or(0),
                        body,
                        span: wspan,
                    });
                }
                Some("end") => {
                    self.pos += 1;
                    break;
                }
                _ => {
                    self.missing_end("interject", span);
                    break;
                }
            }
        }
        Stmt::Interject(Interject { cases, span })
    }

    fn select(&mut self, rest: &str, span: Span) -> Stmt {
        let mode = match rest.trim() {
            "" | "priority" => SelectMode::Priority,
            "sequence" => SelectMode::Sequence,
            "cycle" => SelectMode::Cycle,
            "shuffle" => SelectMode::Shuffle,
            "random" => SelectMode::Random,
            other => {
                let modes = ["priority", "sequence", "cycle", "shuffle", "random"];
                let help = suggest(other, modes).map(|s| format!("did you mean `{s}`?"));
                self.diags.push(
                    Diagnostic::error("E001", span, format!("unknown select mode `{other}`"))
                        .help_opt(help.or(Some("modes: priority, sequence, cycle, shuffle, random".into()))),
                );
                SelectMode::Priority
            }
        };
        self.no_stray(&["case", "default", "end"], span, "start each case with `#case [cond]`");
        let (mut cases, mut default) = (Vec::new(), None);
        loop {
            match self.at_kw().as_deref() {
                Some("case") => {
                    let l2 = self.lines[self.pos].clone();
                    self.pos += 1;
                    let src = l2.text[5..].trim();
                    let cond = if src.is_empty() { None } else { self.cond_expr(&l2, src) };
                    let cspan = self.line_span(&l2);
                    let body = self.block(&["case", "default", "end"], None);
                    cases.push(Case { cond, body, span: cspan });
                }
                Some("default") => {
                    self.pos += 1;
                    default = Some(self.block(&["case", "default", "end"], None));
                }
                Some("end") => {
                    self.pos += 1;
                    break;
                }
                _ => {
                    self.missing_end("select", span);
                    break;
                }
            }
        }
        Stmt::Select(Select { mode, cases, default, span })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(src: &str) -> (Document, Vec<Diagnostic>) {
        parse_document(0, src)
    }

    #[test]
    fn nodes_choices_and_diverts() {
        let (doc, diags) = parse(
            "---\ntitle: x\n---\n# hub\n@entry\nmoi [mood: happy]: Xin chào {name}!\n> Lửa cháy.\n* [Hỏi [chuyện]] #if !flags.asked -> .ask\n+ [Đi] @fallback -> END\n\n## ask\nmoi: Ừ.\n-> hub\n",
        );
        assert!(diags.is_empty(), "{diags:?}");
        assert_eq!(doc.nodes.len(), 2);
        assert_eq!(doc.nodes[1].full_name, "hub.ask");
        assert!(doc.nodes[0].has("entry"));
        let Stmt::Choice(c) = &doc.nodes[0].body[2] else { panic!() };
        assert!(c.sticky && c.cond.is_some());
        assert_eq!(c.divert.as_ref().unwrap().target, Target::Node(".ask".into()));
        let Stmt::Line(line) = &doc.nodes[0].body[0] else { panic!() };
        assert_eq!(line.speaker.as_deref(), Some("moi"));
        assert_eq!(line.text.len(), 3);
    }

    #[test]
    fn blocks_nest() {
        let (doc, diags) = parse(
            "# a\n#roll skill: persuasion, dc: 15\n#on success\n  #if x\n    moi: a\n  #else\n    moi: b\n  #end\n#on failure\n  #select shuffle\n  #case\n    moi: c\n  #default\n    moi: d\n  #end\n#end\n-> END\n",
        );
        assert!(diags.is_empty(), "{diags:?}");
        let Stmt::Roll(r) = &doc.nodes[0].body[0] else { panic!() };
        assert_eq!(r.branches.len(), 2);
        assert_eq!(doc.nodes[0].body.len(), 2);
    }

    #[test]
    fn reports_errors() {
        let (_, diags) = parse("# a\n#goto b\n#if x\nmoi: hi\n### deep\n");
        let codes: Vec<_> = diags.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"E001") && codes.contains(&"E007"), "{codes:?}");
    }
}
