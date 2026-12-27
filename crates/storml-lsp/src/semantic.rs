//! LSP Semantic Tokens (`textDocument/semanticTokens/full`) for StorML.
//! Uses UTF-16 code-unit offsets so Vietnamese and rare Hán-Nôm (UTF-16 surrogate pair) lines align cleanly.

use serde_json::{json, Value};

pub const TOKEN_TYPES: &[&str] = &[
    "namespace",  // 0: # node, ## sub_node headings
    "decorator",  // 1: @entry, @hub, @bubble, @push, @fallback
    "keyword",    // 2: #if, #roll, #set, #require, END, RETURN, in, and, or, not
    "function",   // 3: -> target, built-in/extern fn, #emit event
    "class",      // 4: speaker id (`moi`, `bandit`)
    "variable",   // 5: state variables (`flags.met_moi`, `components`)
    "property",   // 6: game.* vars, named arg keys (`skill:`, `dc:`, `mood:`)
    "string",     // 7: "quoted strings"
    "number",     // 8: integers & floats
    "operator",   // 9: ->, =>, ==, !=, +=, -=, *, +
    "comment",    // 10: // comments & > narration
    "enumMember", // 11: true, false, crit_success, success, failure, shuffle, ...
];

pub const TOKEN_MODIFIERS: &[&str] = &[
    "declaration", // bit 0
    "readonly",    // bit 1
];

const TT_NAMESPACE: u32 = 0;
const TT_DECORATOR: u32 = 1;
const TT_KEYWORD: u32 = 2;
const TT_FUNCTION: u32 = 3;
const TT_CLASS: u32 = 4;
const TT_VARIABLE: u32 = 5;
const TT_PROPERTY: u32 = 6;
const TT_STRING: u32 = 7;
const TT_NUMBER: u32 = 8;
const TT_OPERATOR: u32 = 9;
const TT_COMMENT: u32 = 10;
const TT_ENUM: u32 = 11;

const MOD_DECLARATION: u32 = 1 << 0;
const MOD_READONLY: u32 = 1 << 1;

const ENUM_WORDS: &[&str] = &[
    "true", "false", "crit_success", "success", "failure", "crit_failure",
    "priority", "sequence", "cycle", "shuffle", "random",
];

const EXPR_KEYWORDS: &[&str] = &["in", "and", "or", "not"];

struct TokSpan {
    line: u32,
    start_u16: u32,
    len_u16: u32,
    ty: u32,
    mods: u32,
}

pub fn legend_json() -> Value {
    json!({
        "tokenTypes": TOKEN_TYPES,
        "tokenModifiers": TOKEN_MODIFIERS
    })
}

pub fn compute_tokens(text: &str) -> Vec<u32> {
    let mut raw: Vec<TokSpan> = Vec::new();
    let mut in_frontmatter = false;
    let mut started = false;

    for (line_idx, line) in text.lines().enumerate() {
        let line_no = line_idx as u32;
        let trimmed = line.trim_start();
        let lead_bytes = line.len() - trimmed.len();
        let lead_u16 = u16_len(&line[..lead_bytes]);

        if trimmed.is_empty() {
            continue;
        }
        if !started && trimmed == "---" {
            started = true;
            in_frontmatter = true;
            push(&mut raw, line_no, lead_u16, 3, TT_COMMENT, 0);
            continue;
        }
        if in_frontmatter {
            push(&mut raw, line_no, lead_u16, u16_len(trimmed), TT_COMMENT, 0);
            if trimmed == "---" {
                in_frontmatter = false;
            }
            continue;
        }
        started = true;

        // 1. Comments (`// ...`)
        if trimmed.starts_with("//") {
            push(&mut raw, line_no, lead_u16, u16_len(trimmed), TT_COMMENT, 0);
            continue;
        }

        // 2. Headings (`# node` / `## sub_node`)
        if trimmed.starts_with('#') {
            let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
            let after = &trimmed[hashes..];
            if after.is_empty() || after.starts_with([' ', '\t']) {
                push(&mut raw, line_no, lead_u16, u16_len(trimmed), TT_NAMESPACE, MOD_DECLARATION);
                continue;
            }
            // Directive (`#if`, `#roll`, `#set`, `#emit`, ...)
            let kw_end = trimmed[1..]
                .find(|c: char| !(c == '_' || c.is_alphanumeric()))
                .map(|i| i + 1)
                .unwrap_or(trimmed.len());
            let kw = &trimmed[1..kw_end];
            push(&mut raw, line_no, lead_u16, u16_len(&trimmed[..kw_end]), TT_KEYWORD, 0);
            let rest = &trimmed[kw_end..];
            let rest_u16 = lead_u16 + u16_len(&trimmed[..kw_end]);
            scan_code(&mut raw, line_no, rest, rest_u16, kw == "emit");
            continue;
        }

        // 3. Node decorators (`@entry`, `@bubble(...)`)
        if trimmed.starts_with('@') {
            scan_code(&mut raw, line_no, trimmed, lead_u16, false);
            continue;
        }

        // 4. Standalone divert (`-> target` / `=> target`)
        if trimmed.starts_with("->") || trimmed.starts_with("=>") {
            scan_divert(&mut raw, line_no, trimmed, lead_u16);
            continue;
        }

        // 5. Narration (`> text`)
        if let Some(rest) = trimmed.strip_prefix('>') {
            push(&mut raw, line_no, lead_u16, 1, TT_OPERATOR, 0);
            scan_interp_only(&mut raw, line_no, rest, lead_u16 + 1);
            continue;
        }

        // 6. Choice (`* [text] ...` or `+ [text] ...`)
        if trimmed.starts_with(['*', '+']) && trimmed[1..].trim_start().starts_with('[') {
            push(&mut raw, line_no, lead_u16, 1, TT_OPERATOR, 0);
            if let Some((open_b, close_b)) = find_choice_brackets(trimmed) {
                let inner = &trimmed[open_b + 1..close_b];
                let inner_u16 = lead_u16 + u16_len(&trimmed[..open_b + 1]);
                scan_interp_only(&mut raw, line_no, inner, inner_u16);
                let tail = &trimmed[close_b + 1..];
                let tail_u16 = lead_u16 + u16_len(&trimmed[..close_b + 1]);
                scan_code(&mut raw, line_no, tail, tail_u16, false);
            }
            continue;
        }

        // 7. Dialogue line (`speaker [attrs]: text`)
        if let Some((sp_end, attr_range, colon_idx)) = split_dialogue_offsets(trimmed) {
            push(&mut raw, line_no, lead_u16, u16_len(&trimmed[..sp_end]), TT_CLASS, 0);
            if let Some((a0, a1)) = attr_range {
                let attr_str = &trimmed[a0 + 1..a1];
                let attr_u16 = lead_u16 + u16_len(&trimmed[..a0 + 1]);
                scan_code(&mut raw, line_no, attr_str, attr_u16, false);
            }
            let text_part = &trimmed[colon_idx + 1..];
            let text_u16 = lead_u16 + u16_len(&trimmed[..colon_idx + 1]);
            scan_interp_only(&mut raw, line_no, text_part, text_u16);
            continue;
        }

        // 8. Plain prose with optional `{expr}` interpolation
        scan_interp_only(&mut raw, line_no, trimmed, lead_u16);
    }

    encode_delta(&mut raw)
}

fn scan_divert(out: &mut Vec<TokSpan>, line: u32, s: &str, base_u16: u32) {
    push(out, line, base_u16, 2, TT_OPERATOR, 0);
    let rest = &s[2..];
    let ws = rest.len() - rest.trim_start().len();
    let target = rest[ws..].trim_end();
    if !target.is_empty() {
        let t_u16 = base_u16 + 2 + u16_len(&rest[..ws]);
        let (ty, mods) = if target == "END" || target == "RETURN" {
            (TT_KEYWORD, MOD_READONLY)
        } else {
            (TT_FUNCTION, 0)
        };
        push(out, line, t_u16, u16_len(target), ty, mods);
    }
}

fn scan_interp_only(out: &mut Vec<TokSpan>, line: u32, s: &str, base_u16: u32) {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'{' {
            if let Some(rel_end) = s[i + 1..].find('}') {
                let inner = &s[i + 1..i + 1 + rel_end];
                let inner_u16 = base_u16 + u16_len(&s[..i + 1]);
                scan_code(out, line, inner, inner_u16, false);
                i = i + 2 + rel_end;
                continue;
            }
        }
        i += 1;
    }
}

fn scan_code(out: &mut Vec<TokSpan>, line: u32, s: &str, base_u16: u32, first_is_event: bool) {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut idx = 0;
    let mut expect_target = false;
    let mut event_pending = first_is_event;

    while idx < chars.len() {
        let (b0, c) = chars[idx];
        let u0 = base_u16 + u16_len(&s[..b0]);
        if c.is_whitespace() {
            idx += 1;
            continue;
        }
        // String literal
        if c == '"' {
            let mut j = idx + 1;
            while j < chars.len() {
                if chars[j].1 == '\\' {
                    j += 2;
                    continue;
                }
                if chars[j].1 == '"' {
                    j += 1;
                    break;
                }
                j += 1;
            }
            let b1 = chars.get(j).map_or(s.len(), |x| x.0);
            push(out, line, u0, u16_len(&s[b0..b1]), TT_STRING, 0);
            idx = j;
            continue;
        }
        // Arrow `->` or `=>`
        if (c == '-' || c == '=') && chars.get(idx + 1).is_some_and(|x| x.1 == '>') {
            push(out, line, u0, 2, TT_OPERATOR, 0);
            expect_target = true;
            idx += 2;
            continue;
        }
        // Inline `#directive` or `@decorator`
        if (c == '#' || c == '@') && chars.get(idx + 1).is_some_and(|x| x.1 == '_' || x.1.is_alphabetic()) {
            let mut j = idx + 1;
            while j < chars.len() && (chars[j].1 == '_' || chars[j].1.is_alphanumeric()) {
                j += 1;
            }
            let b1 = chars.get(j).map_or(s.len(), |x| x.0);
            let ty = if c == '@' { TT_DECORATOR } else { TT_KEYWORD };
            push(out, line, u0, u16_len(&s[b0..b1]), ty, 0);
            idx = j;
            continue;
        }
        // Number literal
        if c.is_ascii_digit() {
            let mut j = idx + 1;
            while j < chars.len() && (chars[j].1.is_ascii_digit() || chars[j].1 == '.') {
                j += 1;
            }
            let b1 = chars.get(j).map_or(s.len(), |x| x.0);
            push(out, line, u0, u16_len(&s[b0..b1]), TT_NUMBER, 0);
            idx = j;
            continue;
        }
        // Identifier / path (`flags.met_moi`, `game.book_key`, `.life_1`)
        if c == '_' || c.is_alphabetic() || (c == '.' && expect_target) {
            let mut j = idx + 1;
            while j < chars.len() && (chars[j].1 == '_' || chars[j].1 == '.' || chars[j].1.is_alphanumeric()) {
                j += 1;
            }
            let b1 = chars.get(j).map_or(s.len(), |x| x.0);
            let word = &s[b0..b1];
            let next_non_ws = chars[j..].iter().find(|x| !x.1.is_whitespace()).map(|x| x.1);
            let (ty, mods) = if expect_target {
                expect_target = false;
                if word == "END" || word == "RETURN" {
                    (TT_KEYWORD, MOD_READONLY)
                } else {
                    (TT_FUNCTION, 0)
                }
            } else if event_pending {
                event_pending = false;
                (TT_FUNCTION, 0)
            } else if next_non_ws == Some(':') {
                (TT_PROPERTY, 0)
            } else if next_non_ws == Some('(') {
                (TT_FUNCTION, 0)
            } else if word == "END" || word == "RETURN" {
                (TT_KEYWORD, MOD_READONLY)
            } else if EXPR_KEYWORDS.contains(&word) {
                (TT_KEYWORD, 0)
            } else if ENUM_WORDS.contains(&word) {
                (TT_ENUM, 0)
            } else if word.starts_with("game.") {
                (TT_PROPERTY, MOD_READONLY)
            } else {
                (TT_VARIABLE, 0)
            };
            push(out, line, u0, u16_len(word), ty, mods);
            idx = j;
            continue;
        }
        // Multi-char operators
        if matches!(
            (c, chars.get(idx + 1).map(|x| x.1)),
            ('=', Some('='))
                | ('!', Some('='))
                | ('<', Some('='))
                | ('>', Some('='))
                | ('&', Some('&'))
                | ('|', Some('|'))
                | ('+', Some('='))
                | ('-', Some('='))
        ) {
            push(out, line, u0, 2, TT_OPERATOR, 0);
            idx += 2;
            continue;
        }
        if matches!(c, '!' | '=' | '+' | '-' | '<' | '>' | '*' | '/' | '%') {
            push(out, line, u0, 1, TT_OPERATOR, 0);
        }
        idx += 1;
    }
}

fn find_choice_brackets(t: &str) -> Option<(usize, usize)> {
    let open = t.find('[')?;
    let mut depth = 0usize;
    for (i, c) in t[open..].char_indices() {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open, open + i));
                }
            }
            _ => {}
        }
    }
    None
}

fn split_dialogue_offsets(t: &str) -> Option<(usize, Option<(usize, usize)>, usize)> {
    if !t.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        return None;
    }
    let sp_end = t.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(t.len());
    let mut i = sp_end;
    while i < t.len() && t.as_bytes()[i].is_ascii_whitespace() {
        i += 1;
    }
    let mut attr_range = None;
    if t[i..].starts_with('[') {
        let rel = t[i..].find(']')?;
        attr_range = Some((i, i + rel));
        i += rel + 1;
        while i < t.len() && t.as_bytes()[i].is_ascii_whitespace() {
            i += 1;
        }
    }
    if !t[i..].starts_with(':') {
        return None;
    }
    let after = &t[i + 1..];
    if !(after.is_empty() || after.starts_with([' ', '\t'])) {
        return None;
    }
    Some((sp_end, attr_range, i))
}

fn u16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

fn push(out: &mut Vec<TokSpan>, line: u32, start_u16: u32, len_u16: u32, ty: u32, mods: u32) {
    if len_u16 > 0 {
        out.push(TokSpan { line, start_u16, len_u16, ty, mods });
    }
}

fn encode_delta(tokens: &mut [TokSpan]) -> Vec<u32> {
    tokens.sort_by_key(|t| (t.line, t.start_u16));
    let mut data = Vec::with_capacity(tokens.len() * 5);
    let (mut prev_line, mut prev_start) = (0u32, 0u32);
    for t in tokens.iter() {
        let dl = t.line - prev_line;
        let ds = if dl == 0 {
            if t.start_u16 < prev_start {
                continue;
            }
            t.start_u16 - prev_start
        } else {
            t.start_u16
        };
        data.extend_from_slice(&[dl, ds, t.len_u16, t.ty, t.mods]);
        prev_line = t.line;
        prev_start = t.start_u16;
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_semantic_tokens_for_storml_lines() {
        let src = "# moi_stele\n@hub\nmoi [mood: cheerful]: Xin chào {game.book_key}!\n* [Đi] #if flags.ok -> END\n";
        let data = compute_tokens(src);
        assert!(data.len() >= 5 * 8 && data.len() % 5 == 0);
        // Line 0: `# moi_stele` -> namespace + declaration
        assert_eq!(&data[0..5], &[0, 0, 11, TT_NAMESPACE, MOD_DECLARATION]);
        // Line 1: `@hub` -> decorator
        assert_eq!(&data[5..10], &[1, 0, 4, TT_DECORATOR, 0]);
    }
}
