//! StorML syntax layer: spans and diagnostics, the expression lexer/parser, the line-based
//! document parser and the AST shared by every other crate (docs/design.md §3, §5).

pub mod ast;
pub mod diag;
pub mod expr;
pub mod fmt;
pub mod lexer;
pub mod parser;
pub mod value;

pub use ast::*;
pub use diag::{levenshtein, suggest, Diagnostic, Severity, Span};
pub use expr::{Arg, BinOp, Expr, ExprParser, UnOp};
pub use fmt::{format_document, format_expr, DocumentBuilder, NodeBuilder};
pub use parser::{parse_document, DIRECTIVES};
pub use value::Value;
