//! Interactive line editor for `storml play` with:
//! - Context-aware Tab completion (`/`, `/jump <node>`, `/push <node>`, `/set <state>`, `/game <ctx>`)
//! - Live dimmed inline ghost suggestion as you type
//! - Command history (`↑` / `↓`) and UTF-8 cursor navigation (`←`/`→`/`Home`/`End`/`Ctrl+U`)
//! - Automatic fallback to plain `stdin().read_line()` when stdin is piped (non-TTY).

use std::io::{self, IsTerminal, Write};

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use storml_vm::Session;

const COMMANDS: &[&str] = &[
    "/help", "/state", "/set ", "/game ", "/push ", "/roll ", "/back", "/jump ", "/lang ", "/nodes", "/reload", "/quit",
];

pub fn read_line_interactive(prompt: &str, session: &Session, history: &mut Vec<String>) -> io::Result<Option<String>> {
    if !io::stdin().is_terminal() {
        print!("{prompt}");
        let _ = io::stdout().flush();
        let mut buf = String::new();
        if io::stdin().read_line(&mut buf)? == 0 {
            return Ok(None);
        }
        return Ok(Some(buf.trim_end_matches(&['\r', '\n'][..]).to_string()));
    }

    enable_raw_mode()?;
    let res = read_tty(prompt, session, history);
    let _ = disable_raw_mode();
    println!();
    if let Ok(Some(ref line)) = res {
        let t = line.trim();
        if !t.is_empty() && history.last().map(String::as_str) != Some(t) {
            history.push(t.to_string());
            if history.len() > 100 {
                history.remove(0);
            }
        }
    }
    res
}

fn read_tty(prompt: &str, session: &Session, history: &[String]) -> io::Result<Option<String>> {
    let mut buf = String::new();
    let mut cursor = 0usize; // char index
    let mut hist_idx: Option<usize> = None;
    let mut draft = String::new();

    redraw(prompt, &buf, cursor, session)?;

    loop {
        let Event::Key(key) = event::read()? else { continue };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match (key.code, key.modifiers) {
            (KeyCode::Char('c'), KeyModifiers::CONTROL) | (KeyCode::Char('d'), KeyModifiers::CONTROL) => {
                return Ok(None);
            }
            (KeyCode::Enter, _) => return Ok(Some(buf)),
            (KeyCode::Tab, _) => {
                let matches = complete(&buf, session);
                if matches.len() == 1 {
                    buf = matches[0].clone();
                    cursor = buf.chars().count();
                } else if matches.len() > 1 {
                    let lcp = longest_common_prefix(&matches);
                    if lcp.len() > buf.len() {
                        buf = lcp;
                        cursor = buf.chars().count();
                    } else {
                        // Print all matching candidates neatly below prompt
                        let _ = disable_raw_mode();
                        println!("\n  \x1b[2m{}\x1b[0m", matches.iter().take(12).cloned().collect::<Vec<_>>().join("   "));
                        let _ = enable_raw_mode();
                    }
                }
            }
            (KeyCode::Right, _) => {
                if cursor < buf.chars().count() {
                    cursor += 1;
                } else if let Some(first) = complete(&buf, session).first() {
                    // Right arrow at end accepts ghost suggestion (like fish / zsh-autosuggestions)
                    buf = first.clone();
                    cursor = buf.chars().count();
                }
            }
            (KeyCode::Left, _) => cursor = cursor.saturating_sub(1),
            (KeyCode::Home, _) | (KeyCode::Char('a'), KeyModifiers::CONTROL) => cursor = 0,
            (KeyCode::End, _) | (KeyCode::Char('e'), KeyModifiers::CONTROL) => cursor = buf.chars().count(),
            (KeyCode::Char('u'), KeyModifiers::CONTROL) => {
                buf.clear();
                cursor = 0;
            }
            (KeyCode::Backspace, _) => {
                if cursor > 0 {
                    let end = byte_idx(&buf, cursor);
                    let start = byte_idx(&buf, cursor - 1);
                    buf.replace_range(start..end, "");
                    cursor -= 1;
                }
            }
            (KeyCode::Delete, _) => {
                if cursor < buf.chars().count() {
                    let start = byte_idx(&buf, cursor);
                    let end = byte_idx(&buf, cursor + 1);
                    buf.replace_range(start..end, "");
                }
            }
            (KeyCode::Up, _) if !history.is_empty() => {
                let next = match hist_idx {
                    None => {
                        draft = buf.clone();
                        history.len() - 1
                    }
                    Some(i) => i.saturating_sub(1),
                };
                hist_idx = Some(next);
                buf = history[next].clone();
                cursor = buf.chars().count();
            }
            (KeyCode::Down, _) => {
                if let Some(i) = hist_idx {
                    if i + 1 < history.len() {
                        hist_idx = Some(i + 1);
                        buf = history[i + 1].clone();
                    } else {
                        hist_idx = None;
                        buf = draft.clone();
                    }
                    cursor = buf.chars().count();
                }
            }
            (KeyCode::Char(c), m) if !m.contains(KeyModifiers::CONTROL) && !m.contains(KeyModifiers::ALT) => {
                let idx = byte_idx(&buf, cursor);
                buf.insert(idx, c);
                cursor += 1;
                hist_idx = None;
            }
            _ => {}
        }
        redraw(prompt, &buf, cursor, session)?;
    }
}

fn redraw(prompt: &str, buf: &str, cursor: usize, session: &Session) -> io::Result<()> {
    let mut out = io::stdout();
    let ghost = if buf.starts_with('/') && cursor == buf.chars().count() {
        complete(buf, session)
            .first()
            .and_then(|m| m.strip_prefix(buf))
            .unwrap_or("")
            .to_string()
    } else {
        String::new()
    };
    // Clear current line, print prompt + buffer + dimmed ghost suggestion, then place cursor.
    write!(out, "\r\x1b[2K{prompt}{buf}\x1b[2m{ghost}\x1b[0m")?;
    let tail_chars = buf.chars().count().saturating_sub(cursor) + ghost.chars().count();
    if tail_chars > 0 {
        write!(out, "\x1b[{tail_chars}D")?;
    }
    out.flush()
}

/// Computes full-line completion candidates for `/...` commands in `storml play`.
pub fn complete(input: &str, session: &Session) -> Vec<String> {
    if !input.starts_with('/') {
        return Vec::new();
    }
    // 1. Completing the command name itself (`/j` -> `/jump `)
    if !input.contains(' ') {
        return COMMANDS
            .iter()
            .filter(|c| c.starts_with(input))
            .map(|c| (*c).to_string())
            .collect();
    }
    let (cmd, rest) = input.split_once(' ').unwrap();
    let arg = rest.trim_start();
    match cmd {
        "/jump" => session
            .story
            .nodes
            .keys()
            .filter(|id| id.starts_with(arg))
            .map(|id| format!("/jump {id}"))
            .collect(),
        "/push" => {
            let mut push_nodes: Vec<String> = session
                .story
                .nodes
                .values()
                .filter(|n| n.push.is_some() && n.id.starts_with(arg))
                .map(|n| format!("/push {}", n.id))
                .collect();
            if push_nodes.is_empty() {
                push_nodes = session
                    .story
                    .nodes
                    .keys()
                    .filter(|id| id.starts_with(arg))
                    .map(|id| format!("/push {id}"))
                    .collect();
            }
            push_nodes
        }
        "/set" if !arg.contains('=') => session
            .state
            .keys()
            .filter(|k| k.starts_with(arg))
            .map(|k| format!("/set {k} = "))
            .collect(),
        "/game" if !arg.contains('=') => session
            .game
            .keys()
            .filter(|k| k.starts_with(arg))
            .map(|k| format!("/game {k} = "))
            .collect(),
        "/lang" => std::iter::once("default".to_string())
            .chain(session.story.locales.keys().cloned())
            .filter(|k| k.starts_with(arg))
            .map(|k| format!("/lang {k}"))
            .collect(),
        _ => Vec::new(),
    }
}

fn byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices().nth(char_idx).map_or(s.len(), |(b, _)| b)
}

fn longest_common_prefix(items: &[String]) -> String {
    let Some(first) = items.first() else { return String::new() };
    let mut prefix = first.clone();
    for item in &items[1..] {
        let common = prefix
            .chars()
            .zip(item.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a)
            .collect::<String>();
        prefix = common;
        if prefix.is_empty() {
            break;
        }
    }
    prefix
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use storml_ir::compile;
    use storml_world::Project;
    use super::*;

    #[test]
    fn cli_slash_completions_match_commands_nodes_and_vars() {
        let proj = Project::load(Path::new("../../examples/muc-nom")).unwrap();
        let sess = Session::new(compile(&proj), 1);

        assert_eq!(complete("/ju", &sess), vec!["/jump "]);
        assert!(complete("/jump ban", &sess).iter().any(|c| c == "/jump bandit_encounter"));
        assert!(complete("/push ban", &sess).iter().any(|c| c == "/push bandit_soul_shock"));
        assert!(complete("/set flags.m", &sess).iter().any(|c| c == "/set flags.met_moi = "));
        assert!(complete("/game w", &sess).iter().any(|c| c == "/game water_level = "));
    }
}
