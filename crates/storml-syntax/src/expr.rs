//! Expressions (`flags.met_moi && "fire:0" in components`) and a Pratt parser over lexer tokens.

use serde::{Deserialize, Serialize};

use crate::diag::Span;
use crate::lexer::{Tok, Token};
use crate::value::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnOp {
    Not,
    Neg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    In,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Expr {
    Lit { value: Value },
    Path { name: String, span: Span },
    Unary { op: UnOp, expr: Box<Expr> },
    Binary { op: BinOp, lhs: Box<Expr>, rhs: Box<Expr> },
    Call { name: String, args: Vec<Expr>, span: Span },
    List { items: Vec<Expr> },
}

impl Expr {
    /// Calls `f` on this expression and every sub-expression.
    pub fn walk(&self, f: &mut impl FnMut(&Expr)) {
        f(self);
        match self {
            Expr::Unary { expr, .. } => expr.walk(f),
            Expr::Binary { lhs, rhs, .. } => {
                lhs.walk(f);
                rhs.walk(f);
            }
            Expr::Call { args, .. } => args.iter().for_each(|a| a.walk(f)),
            Expr::List { items } => items.iter().for_each(|a| a.walk(f)),
            _ => {}
        }
    }

    /// The literal value, if this expression is a constant (`5`, `-2`, `"x"`, `true`).
    pub fn literal(&self) -> Option<Value> {
        match self {
            Expr::Lit { value } => Some(value.clone()),
            Expr::Unary { op: UnOp::Neg, expr } => match expr.literal()? {
                Value::Int(n) => Some(Value::Int(-n)),
                Value::Float(x) => Some(Value::Float(-x)),
                _ => None,
            },
            _ => None,
        }
    }

    /// A bare name (`persuasion`) or string (`"persuasion"`) used as an identifier argument.
    pub fn as_name(&self) -> Option<String> {
        match self {
            Expr::Path { name, .. } => Some(name.clone()),
            Expr::Lit { value: Value::Str(s) } => Some(s.clone()),
            _ => None,
        }
    }
}

/// A directive or decorator argument: `dc: 15`, or positional `"fire" in written`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Arg {
    pub name: Option<String>,
    pub value: Expr,
    pub span: Span,
}

pub type PResult<T> = Result<T, (Span, String)>;

pub struct ExprParser<'a> {
    pub toks: &'a [Token],
    pub pos: usize,
    pub file: u32,
    pub line: u32,
    /// Column just past the end of the line, for "found end of line" errors.
    pub eol: u32,
}

impl<'a> ExprParser<'a> {
    pub fn new(toks: &'a [Token], file: u32, line: u32, eol: u32) -> Self {
        Self { toks, pos: 0, file, line, eol }
    }

    pub fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|t| &t.tok)
    }

    pub fn peek_at(&self, n: usize) -> Option<&Tok> {
        self.toks.get(self.pos + n).map(|t| &t.tok)
    }

    pub fn at_end(&self) -> bool {
        self.pos >= self.toks.len()
    }

    pub fn span(&self) -> Span {
        match self.toks.get(self.pos) {
            Some(t) => Span::new(self.file, self.line, t.col, t.len),
            None => Span::new(self.file, self.line, self.eol, 1),
        }
    }

    /// From `start` to the end of the last consumed token.
    pub fn span_from(&self, start: Span) -> Span {
        match self.pos.checked_sub(1).and_then(|i| self.toks.get(i)) {
            Some(t) if t.col >= start.col => Span { len: t.col + t.len - start.col, ..start },
            _ => start,
        }
    }

    pub fn bump(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos)?.tok.clone();
        self.pos += 1;
        Some(t)
    }

    pub fn eat(&mut self, tok: &Tok) -> bool {
        if self.peek() == Some(tok) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    pub fn expect(&mut self, tok: Tok, what: &str) -> PResult<()> {
        if self.eat(&tok) {
            Ok(())
        } else {
            Err(self.unexpected(what))
        }
    }

    pub fn unexpected(&self, what: &str) -> (Span, String) {
        match self.peek() {
            Some(t) => (self.span(), format!("expected {what}, found {}", t.describe())),
            None => (self.span(), format!("expected {what}, found end of line")),
        }
    }

    pub fn expect_end(&self) -> PResult<()> {
        if self.at_end() {
            Ok(())
        } else {
            Err(self.unexpected("end of line"))
        }
    }

    pub fn ident(&mut self, what: &str) -> PResult<String> {
        match self.peek() {
            Some(Tok::Ident(s)) => {
                let s = s.clone();
                self.pos += 1;
                Ok(s)
            }
            _ => Err(self.unexpected(what)),
        }
    }

    /// `a`, `a.b.c`
    pub fn path(&mut self, what: &str) -> PResult<(String, Span)> {
        let start = self.span();
        let mut name = self.ident(what)?;
        while self.peek() == Some(&Tok::Dot) && matches!(self.peek_at(1), Some(Tok::Ident(_))) {
            self.pos += 1;
            name.push('.');
            name.push_str(&self.ident(what)?);
        }
        Ok((name, self.span_from(start)))
    }

    pub fn expr(&mut self) -> PResult<Expr> {
        self.binary(1)
    }

    /// `name: value, value, ...` until the end of the tokens or a `)`.
    pub fn args(&mut self) -> PResult<Vec<Arg>> {
        let mut out = Vec::new();
        if self.at_end() || self.peek() == Some(&Tok::RParen) {
            return Ok(out);
        }
        loop {
            let start = self.span();
            let name = match (self.peek(), self.peek_at(1)) {
                (Some(Tok::Ident(n)), Some(Tok::Colon)) => {
                    let n = n.clone();
                    self.pos += 2;
                    Some(n)
                }
                _ => None,
            };
            let value = self.expr()?;
            out.push(Arg { name, value, span: self.span_from(start) });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        Ok(out)
    }

    fn binop(&self) -> Option<(BinOp, u8)> {
        Some(match self.peek()? {
            Tok::OrOr => (BinOp::Or, 1),
            Tok::Ident(s) if s == "or" => (BinOp::Or, 1),
            Tok::AndAnd => (BinOp::And, 2),
            Tok::Ident(s) if s == "and" => (BinOp::And, 2),
            Tok::EqEq => (BinOp::Eq, 3),
            Tok::NotEq => (BinOp::Ne, 3),
            Tok::Lt => (BinOp::Lt, 4),
            Tok::Le => (BinOp::Le, 4),
            Tok::Gt => (BinOp::Gt, 4),
            Tok::Ge => (BinOp::Ge, 4),
            Tok::Ident(s) if s == "in" => (BinOp::In, 4),
            Tok::Plus => (BinOp::Add, 5),
            Tok::Minus => (BinOp::Sub, 5),
            Tok::Star => (BinOp::Mul, 6),
            Tok::Slash => (BinOp::Div, 6),
            Tok::Percent => (BinOp::Rem, 6),
            _ => return None,
        })
    }

    fn is_cmp(op: BinOp) -> bool {
        matches!(
            op,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::In
        )
    }

    fn binary(&mut self, min: u8) -> PResult<Expr> {
        let mut lhs = self.unary()?;
        while let Some((op, prec)) = self.binop() {
            if prec < min {
                break;
            }
            if Self::is_cmp(op) {
                self.pos += 1;
                let mut prev_rhs = self.binary(prec + 1)?;
                let mut acc = Expr::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(prev_rhs.clone()),
                };
                while let Some((next_op, next_prec)) = self.binop() {
                    if !Self::is_cmp(next_op) {
                        break;
                    }
                    self.pos += 1;
                    let next_rhs = self.binary(next_prec + 1)?;
                    let link = Expr::Binary {
                        op: next_op,
                        lhs: Box::new(prev_rhs),
                        rhs: Box::new(next_rhs.clone()),
                    };
                    acc = Expr::Binary {
                        op: BinOp::And,
                        lhs: Box::new(acc),
                        rhs: Box::new(link),
                    };
                    prev_rhs = next_rhs;
                }
                lhs = acc;
                continue;
            }
            self.pos += 1;
            let rhs = self.binary(prec + 1)?;
            lhs = Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) };
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> PResult<Expr> {
        match self.peek() {
            Some(Tok::Not) => {
                self.pos += 1;
                Ok(Expr::Unary { op: UnOp::Not, expr: Box::new(self.unary()?) })
            }
            Some(Tok::Ident(s)) if s == "not" => {
                self.pos += 1;
                Ok(Expr::Unary { op: UnOp::Not, expr: Box::new(self.unary()?) })
            }
            Some(Tok::Minus) => {
                self.pos += 1;
                Ok(Expr::Unary { op: UnOp::Neg, expr: Box::new(self.unary()?) })
            }
            _ => self.primary(),
        }
    }

    fn primary(&mut self) -> PResult<Expr> {
        match self.peek().cloned() {
            Some(Tok::Int(n)) => {
                self.pos += 1;
                Ok(Expr::Lit { value: Value::Int(n) })
            }
            Some(Tok::Float(x)) => {
                self.pos += 1;
                Ok(Expr::Lit { value: Value::Float(x) })
            }
            Some(Tok::Str(s)) => {
                self.pos += 1;
                Ok(Expr::Lit { value: Value::Str(s) })
            }
            Some(Tok::Ident(s)) if s == "true" || s == "false" => {
                self.pos += 1;
                Ok(Expr::Lit { value: Value::Bool(s == "true") })
            }
            Some(Tok::Ident(_)) => {
                let (name, span) = self.path("a name")?;
                if self.peek() == Some(&Tok::LParen) && !name.contains('.') {
                    self.pos += 1;
                    let mut args = Vec::new();
                    if !self.eat(&Tok::RParen) {
                        loop {
                            args.push(self.expr()?);
                            if self.eat(&Tok::Comma) {
                                continue;
                            }
                            self.expect(Tok::RParen, "`)` or `,`")?;
                            break;
                        }
                    }
                    Ok(Expr::Call { name, args, span })
                } else {
                    Ok(Expr::Path { name, span })
                }
            }
            Some(Tok::LParen) => {
                self.pos += 1;
                let e = self.expr()?;
                self.expect(Tok::RParen, "`)`")?;
                Ok(e)
            }
            Some(Tok::LBrack) => {
                self.pos += 1;
                let mut items = Vec::new();
                if !self.eat(&Tok::RBrack) {
                    loop {
                        items.push(self.expr()?);
                        if self.eat(&Tok::Comma) {
                            continue;
                        }
                        self.expect(Tok::RBrack, "`]` or `,`")?;
                        break;
                    }
                }
                Ok(Expr::List { items })
            }
            _ => Err(self.unexpected("an expression")),
        }
    }
}
