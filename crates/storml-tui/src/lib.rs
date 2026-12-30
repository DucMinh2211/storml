//! Interactive Terminal UI (`storml tui <path>`) structured with The Elm Architecture (TEA):
//! - `theme`: semantic color palette & style tokens
//! - `input`: UTF-8 safe single-line text input with cursor navigation
//! - `state`: pure application model (`App`, `Overlay`, `NodeFilter`, `Pane`)
//! - `update`: pure key handling & state mutations (safe quit, vim nav, forms, playtest)
//! - `view`: adaptive Ratatui renderer (breadcrumb bar, colored cards, `?` help modal)

mod input;
mod state;
mod theme;
mod update;
mod view;

use std::io;
use std::path::Path;
use std::time::Duration;

use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

pub use crate::theme::ThemeKind;

use crate::state::App;

/// RAII guard that guarantees raw mode and alternate screen are restored even on early return or panic.
struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
}

impl TerminalGuard {
    fn enter() -> Result<Self, String> {
        enable_raw_mode().map_err(|e| e.to_string())?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen).map_err(|e| e.to_string())?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend).map_err(|e| e.to_string())?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}

pub fn run(path: &Path, initial_theme: ThemeKind) -> Result<(), String> {
    let mut app = App::open(path)?;
    app.theme = initial_theme;
    let mut guard = TerminalGuard::enter()?;

    while !app.should_quit {
        guard.terminal.draw(|f| view::draw(f, &app)).map_err(|e| e.to_string())?;
        if event::poll(Duration::from_millis(120)).map_err(|e| e.to_string())? {
            if let Event::Key(key) = event::read().map_err(|e| e.to_string())? {
                if key.kind == KeyEventKind::Press {
                    update::handle_key(&mut app, key);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::path::Path;

    use crate::state::{summarize_stmt, App, FormKind, NodeFilter, Overlay};
    use crate::update;
    use crate::view::wrap_text;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn tui_tea_lifecycle_search_filter_edit_and_safe_quit() {
        let mut app = App::open(Path::new("../../examples/muc-nom")).unwrap();
        let total = app.all_nodes.len();
        assert!(total >= 5);

        // Filter to bubble/push nodes
        app.filter = NodeFilter::Push;
        app.apply_filter();
        assert!(app.visible.len() >= 2 && app.visible.len() < total);

        // Reset filter & search by dialogue/skill text
        app.filter = NodeFilter::All;
        app.search.value = "persuasion".into();
        app.apply_filter();
        assert_eq!(app.visible.len(), 1);

        // Add a line via the unified `a` Add Menu chord (`a` -> `l`)
        let before = app.current_node().unwrap().body.len();
        update::handle_key(&mut app, key(KeyCode::Char('a')));
        assert!(matches!(app.overlay, Overlay::AddMenu { .. }));
        update::handle_key(&mut app, key(KeyCode::Char('l')));
        if let Overlay::Form(mut form) = std::mem::replace(&mut app.overlay, Overlay::None) {
            form.fields[2].input = crate::input::TextInput::new("Câu thoại thêm từ TUI!");
            update::submit_form(&mut app, form);
        }
        assert_eq!(app.current_node().unwrap().body.len(), before + 1);
        assert!(app.dirty);

        // Edit the newly added line in-place
        update::open_edit_current(&mut app);
        if let Overlay::Form(mut form) = std::mem::replace(&mut app.overlay, Overlay::None) {
            form.fields[2].input = crate::input::TextInput::new("Câu thoại đã sửa!");
            update::submit_form(&mut app, form);
        }
        assert!(summarize_stmt(&app.current_node().unwrap().body[app.stmt_sel]).contains("Câu thoại đã sửa!"));

        // Drill into `#roll` inside `bandit_encounter.persuade_blade` and add a line inside `#on crit_success`!
        app.stmt_sel = 0;
        update::enter_or_edit(&mut app); // enter #roll branch picker
        assert!(app.in_branch_picker());
        assert!(app.current_branch_labels().len() >= 2);
        update::enter_or_edit(&mut app); // enter branch 0 (`#on crit_success`)
        assert!(!app.in_branch_picker());
        let nested_before = app.current_stmts().unwrap().len();
        update::open_form(&mut app, FormKind::AddLine);
        if let Overlay::Form(mut form) = std::mem::replace(&mut app.overlay, Overlay::None) {
            form.fields[2].input = crate::input::TextInput::new("Nested line inside #roll!");
            update::submit_form(&mut app, form);
        }
        assert_eq!(app.current_stmts().unwrap().len(), nested_before + 1);
        update::step_out(&mut app); // back to branch picker
        assert!(app.in_branch_picker());
        update::step_out(&mut app); // back to node body
        assert!(app.scope.is_empty());

        // Pressing `q` while dirty opens ConfirmQuit instead of discarding changes
        update::handle_key(&mut app, key(KeyCode::Char('q')));
        assert!(!app.should_quit);
        assert!(matches!(app.overlay, Overlay::ConfirmQuit));

        // Cancelling ConfirmQuit and opening `?` help overlay
        update::handle_key(&mut app, key(KeyCode::Esc));
        assert!(matches!(app.overlay, Overlay::None));
        update::handle_key(&mut app, key(KeyCode::Char('?')));
        assert!(matches!(app.overlay, Overlay::Help));

        // Word wrap splits long Vietnamese lines cleanly
        let wrapped = wrap_text("Một câu thoại tiếng Việt rất dài cần phải xuống dòng tự động trong TUI", 24);
        assert!(wrapped.len() >= 3 && wrapped[1].starts_with("  "));

        // Manage storml.toml Config (`C` -> Characters tab -> `a` add; switch to Skills tab `2` -> `a` add)
        app.overlay = Overlay::None;
        update::handle_key(&mut app, key(KeyCode::Char('C')));
        assert!(matches!(app.overlay, Overlay::Config { .. }));
        update::handle_key(&mut app, key(KeyCode::Char('a')));
        if let Overlay::Form(mut form) = std::mem::replace(&mut app.overlay, Overlay::None) {
            form.fields[0].input = crate::input::TextInput::new("king");
            form.fields[1].input = crate::input::TextInput::new("Nhà Vua");
            form.fields[2].input = crate::input::TextInput::new("Người gửi thư ấn son");
            update::submit_form(&mut app, form);
        }
        assert_eq!(app.project.manifest.characters["king"].name, "Nhà Vua");
        assert!(app.manifest_dirty);
        // Switch to tab 2 (Skills) and add a skill
        update::handle_key(&mut app, key(KeyCode::Char('2')));
        update::handle_key(&mut app, key(KeyCode::Char('a')));
        if let Overlay::Form(mut form) = std::mem::replace(&mut app.overlay, Overlay::None) {
            form.fields[0].input = crate::input::TextInput::new("stealth");
            form.fields[1].input = crate::input::TextInput::new("Ẩn thân");
            form.fields[2].input = crate::input::TextInput::new("dexterity");
            update::submit_form(&mut app, form);
        }
        assert_eq!(app.project.manifest.skills["stealth"].label, "Ẩn thân");
        app.overlay = Overlay::None;

        // Verify context-aware form suggestions (`SuggestKind::Speaker`, `Target`, `Skill`, `StateVar`)
        let sp_sugs = app.suggestions_for(crate::state::SuggestKind::Speaker, "mo");
        assert!(sp_sugs.iter().any(|(id, _)| id == "moi"));
        let sk_sugs = app.suggestions_for(crate::state::SuggestKind::Skill, "per");
        assert!(sk_sugs.iter().any(|(id, _)| id == "persuasion"));

        // Creating a node in a brand-new file registers that file in the project
        app.overlay = Overlay::None;
        app.search.clear();
        app.apply_filter();
        let files_before = app.project.files.len();
        update::open_form(&mut app, FormKind::AddNode);
        if let Overlay::Form(mut form) = std::mem::replace(&mut app.overlay, Overlay::None) {
            form.fields[0].input = crate::input::TextInput::new("stories/chapter2");
            form.fields[1].input = crate::input::TextInput::new("ch2_intro");
            update::submit_form(&mut app, form);
        }
        assert_eq!(app.project.files.len(), files_before + 1);
        assert_eq!(app.project.files.last().unwrap().rel, "stories/chapter2.storml.md");

        // Inline L10n panel (`L` in Editor mode) loads `en` locale and resolves selected statement key
        update::handle_key(&mut app, key(KeyCode::Char('L')));
        assert!(app.l10n_open);
        assert!(app.l10n_locales.iter().any(|l| l == "en"));
        assert_eq!(app.active_l10n_lang(), Some("en"));
        // Select `soi_about_bandit` (or first node with a top-level Line/Choice) and verify key lookup
        let found = (0..app.visible.len()).find_map(|ni| {
            app.node_sel = ni;
            app.scope.clear();
            let count = app.center_item_count();
            (0..count).find_map(|si| {
                app.stmt_sel = si;
                app.selected_stmt_l10n()
            })
        });
        let sel = found.expect("at least one statement should have l10n key");
        assert!(app.l10n_translation(&sel.key).is_some(), "missing translation for {}", sel.key);
        // Toggle off with `L`
        update::handle_key(&mut app, key(KeyCode::Char('L')));
        assert!(!app.l10n_open);
    }
}
