//! Pure state transitions (Update in TEA) for `storml-tui` — full code-editor replacement.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use storml_ir::compile;
use storml_syntax::{
    format_document, format_expr, Arg, Choice, Decorator, Divert, Emit, Expr, If, Line, Node, Outcome,
    Passive, Roll, RollBranch, Seg, Set, SetOp, Span, Stmt, Target, Value,
};
use storml_vm::{Session, StepResult};

use crate::state::{
    last_ident_token, segs_to_text, str_to_target, target_to_str, App, ConfigTab, FormField, FormKind,
    FormModal, Mode, NodeFilter, Overlay, Pane, ScopeStep, SuggestKind, ADD_MENU_ITEMS,
};

pub fn handle_key(app: &mut App, key: KeyEvent) {
    let (code, mods) = (key.code, key.modifiers);

    if code == KeyCode::Char('c') && mods.contains(KeyModifiers::CONTROL) {
        app.should_quit = true;
        return;
    }

    match &app.overlay {
        Overlay::Help => {
            if matches!(code, KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter) {
                app.overlay = Overlay::None;
            }
            return;
        }
        Overlay::ConfirmQuit => {
            match code {
                KeyCode::Char('s') | KeyCode::Char('y') => {
                    save_all(app);
                    app.should_quit = true;
                }
                KeyCode::Char('d') | KeyCode::Char('q') => app.should_quit = true,
                KeyCode::Esc | KeyCode::Char('n') => {
                    app.overlay = Overlay::None;
                    app.status_msg = "Quit cancelled.".into();
                }
                _ => {}
            }
            return;
        }
        Overlay::AddMenu { selected } => {
            let mut sel = *selected;
            match code {
                KeyCode::Esc | KeyCode::Char('q') => {
                    app.overlay = Overlay::None;
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    sel = (sel + 1) % ADD_MENU_ITEMS.len();
                    app.overlay = Overlay::AddMenu { selected: sel };
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    sel = if sel == 0 { ADD_MENU_ITEMS.len() - 1 } else { sel - 1 };
                    app.overlay = Overlay::AddMenu { selected: sel };
                }
                KeyCode::Enter => {
                    let kind = ADD_MENU_ITEMS[sel].3.clone();
                    app.overlay = Overlay::None;
                    open_form(app, kind);
                }
                KeyCode::Char(ch) => {
                    if let Some((_, _, _, kind)) = ADD_MENU_ITEMS.iter().find(|(k, _, _, _)| *k == ch) {
                        app.overlay = Overlay::None;
                        open_form(app, kind.clone());
                    }
                }
                _ => {}
            }
            return;
        }
        Overlay::Config { tab, selected } => {
            handle_config_key(app, *tab, *selected, code);
            return;
        }
        Overlay::Form(_) => {
            handle_form_key(app, code, mods);
            return;
        }
        Overlay::None => {}
    }

    if app.searching {
        match code {
            KeyCode::Esc => {
                app.searching = false;
                app.search.clear();
                app.apply_filter();
                app.status_msg = "Search cleared.".into();
            }
            KeyCode::Enter => {
                app.searching = false;
                app.status_msg = format!(
                    "Search `{}`: {} match(es). Press `Esc` to clear.",
                    app.search.value,
                    app.visible.len()
                );
            }
            _ => {
                if app.search.handle_key(code, mods) {
                    app.apply_filter();
                }
            }
        }
        return;
    }

    if app.mode == Mode::Playtest {
        handle_playtest_key(app, code);
        return;
    }

    match (code, mods) {
        (KeyCode::Char('?'), _) => app.overlay = Overlay::Help,
        (KeyCode::Char('q'), _) => request_quit(app),
        (KeyCode::Tab, _) | (KeyCode::Char('l'), _) | (KeyCode::Right, _) => app.pane = app.pane.next(),
        (KeyCode::BackTab, _) | (KeyCode::Char('h'), _) | (KeyCode::Left, _) => app.pane = app.pane.prev(),
        (KeyCode::Char('/'), _) => {
            app.searching = true;
            app.pane = Pane::Nodes;
            app.status_msg = "Type to filter nodes & dialogue text...".into();
        }
        (KeyCode::Char('F'), _) => {
            app.filter = app.filter.next();
            app.apply_filter();
            app.status_msg = format!("Filter: {} ({}/{})", app.filter.label(), app.visible.len(), app.all_nodes.len());
        }
        (KeyCode::Char('w'), _) => {
            app.word_wrap = !app.word_wrap;
            app.status_msg = format!("Word wrap: {}", if app.word_wrap { "ON" } else { "OFF" });
        }
        (KeyCode::Char('t'), _) => {
            app.theme = app.theme.toggle();
            app.status_msg = format!("Theme: {}", app.theme.label());
        }
        (KeyCode::Backspace, _) if app.pane == Pane::Stmts && !app.scope.is_empty() => {
            step_out(app);
        }
        (KeyCode::Esc, _) => {
            if app.pane == Pane::Stmts && !app.scope.is_empty() {
                step_out(app);
            } else if !app.search.value.is_empty() || app.filter != NodeFilter::All {
                app.search.clear();
                app.filter = NodeFilter::All;
                app.apply_filter();
                app.status_msg = "Cleared search & filter.".into();
            } else if app.pane != Pane::Nodes {
                app.pane = Pane::Nodes;
            }
        }
        (KeyCode::Down, _) | (KeyCode::Char('j'), _) => move_selection(app, 1),
        (KeyCode::Up, _) | (KeyCode::Char('k'), _) => move_selection(app, -1),
        (KeyCode::PageDown, _) | (KeyCode::Char('d'), KeyModifiers::CONTROL) => move_selection(app, 8),
        (KeyCode::PageUp, _) | (KeyCode::Char('u'), KeyModifiers::CONTROL) => move_selection(app, -8),
        (KeyCode::Char('g'), _) | (KeyCode::Home, _) => jump_edge(app, true),
        (KeyCode::Char('G'), _) | (KeyCode::End, _) => jump_edge(app, false),
        (KeyCode::Enter, _) => match app.pane {
            Pane::Nodes => app.pane = Pane::Stmts,
            Pane::Stmts => enter_or_edit(app),
            Pane::Side => {}
        },
        (KeyCode::Char('e'), _) => {
            app.pane = Pane::Stmts;
            open_edit_current(app);
        }
        // Unified Add menu (`a` -> pick with j/k+Enter or instant chord: al, ac, ad, as, ae, ai, ar, ap, an)
        (KeyCode::Char('a'), _) => {
            let default_sel = if app.pane == Pane::Nodes { ADD_MENU_ITEMS.len() - 1 } else { 0 };
            app.overlay = Overlay::AddMenu { selected: default_sel };
        }
        // Node & storml.toml Config management
        (KeyCode::Char('C'), _) => app.overlay = Overlay::Config { tab: ConfigTab::Characters, selected: 0 },
        (KeyCode::Char('E'), _) => open_edit_node(app),
        (KeyCode::Char('D'), _) => delete_current_node(app),
        // Inline L10n panel (Editor mode only)
        (KeyCode::Char('L'), _) => {
            app.l10n_open = !app.l10n_open;
            if app.l10n_open {
                app.reload_locales();
                let info = match app.active_l10n_lang() {
                    Some(lang) => format!("Locale panel ON [{lang}] (`[`/`]` switch lang · `T` edit · `N` +lang)."),
                    None => "Locale panel ON (no locales yet — press `N` to create one, e.g. `en`).".into(),
                };
                app.status_msg = info;
            } else {
                app.status_msg = "Locale panel hidden.".into();
            }
        }
        (KeyCode::Char('['), _) if app.l10n_open && !app.l10n_locales.is_empty() => {
            app.l10n_lang_idx = if app.l10n_lang_idx == 0 {
                app.l10n_locales.len() - 1
            } else {
                app.l10n_lang_idx - 1
            };
            if let Some(lang) = app.active_l10n_lang() {
                app.status_msg = format!("Locale switched to `{lang}`.");
            }
        }
        (KeyCode::Char(']'), _) if app.l10n_open && !app.l10n_locales.is_empty() => {
            app.l10n_lang_idx = (app.l10n_lang_idx + 1) % app.l10n_locales.len();
            if let Some(lang) = app.active_l10n_lang() {
                app.status_msg = format!("Locale switched to `{lang}`.");
            }
        }
        (KeyCode::Char('T'), _) if app.l10n_open => open_edit_locale_text(app),
        (KeyCode::Char('N'), _) if app.l10n_open => {
            app.overlay = Overlay::Form(FormModal {
                title: "New Locale Language".into(),
                kind: FormKind::AddLocale,
                fields: vec![FormField::new("Language code (e.g. en, ja, fr)", "en", SuggestKind::None)],
                active: 0,
                suggest_sel: 0,
            });
        }
        // Statement delete & reorder
        (KeyCode::Char('d'), _) | (KeyCode::Delete, _) if app.pane == Pane::Stmts && !app.in_branch_picker() => {
            delete_stmt(app);
        }
        (KeyCode::Char('J'), _) if app.pane == Pane::Stmts && !app.in_branch_picker() => move_stmt(app, 1),
        (KeyCode::Char('K'), _) if app.pane == Pane::Stmts && !app.in_branch_picker() => move_stmt(app, -1),
        // Save, Build IR, Playtest
        (KeyCode::Char('s'), _) => save_all(app),
        (KeyCode::Char('B'), _) => build_ir(app),
        (KeyCode::Char('p'), _) => start_playtest(app),
        _ => {}
    }
}

pub fn enter_or_edit(app: &mut App) {
    if app.in_branch_picker() {
        let count = app.current_branch_labels().len();
        if app.stmt_sel < count {
            if let Some(last) = app.scope.last_mut() {
                last.set_branch(Some(app.stmt_sel));
                app.stmt_sel = 0;
                app.status_msg = format!("Inside {} (Backspace/Esc to go up).", app.scope_breadcrumb());
            }
        }
        return;
    }
    let idx = app.stmt_sel;
    let step = match app.current_stmts().and_then(|s| s.get(idx)) {
        Some(Stmt::If(_)) => Some(ScopeStep::If { stmt_idx: idx, branch: None }),
        Some(Stmt::Roll(_)) => Some(ScopeStep::Roll { stmt_idx: idx, branch: None }),
        Some(Stmt::Passive(_)) => Some(ScopeStep::Passive { stmt_idx: idx, branch: None }),
        Some(Stmt::Interject(_)) => Some(ScopeStep::Interject { stmt_idx: idx, branch: None }),
        Some(Stmt::Select(_)) => Some(ScopeStep::Select { stmt_idx: idx, branch: None }),
        _ => None,
    };
    if let Some(s) = step {
        app.scope.push(s);
        app.stmt_sel = 0;
        app.status_msg = "Select a branch (Enter to edit statements, `e` to edit condition, Backspace to go up).".into();
    } else {
        open_edit_current(app);
    }
}

pub fn step_out(app: &mut App) {
    let Some(mut last) = app.scope.pop() else { return };
    if let Some(b) = last.branch() {
        // Step from inside a branch back to the branch picker.
        last.set_branch(None);
        app.scope.push(last);
        app.stmt_sel = b;
    } else {
        // Step from branch picker back to parent statement list.
        app.stmt_sel = last.stmt_idx();
    }
    app.status_msg = format!("Scope: {}", app.scope_breadcrumb());
}

fn request_quit(app: &mut App) {
    if app.dirty {
        app.overlay = Overlay::ConfirmQuit;
    } else {
        app.should_quit = true;
    }
}

fn move_selection(app: &mut App, delta: isize) {
    match app.pane {
        Pane::Nodes => {
            let len = app.visible.len();
            if len == 0 {
                return;
            }
            let next = (app.node_sel as isize + delta).clamp(0, len as isize - 1) as usize;
            if next != app.node_sel {
                app.node_sel = next;
                app.stmt_sel = 0;
                app.scope.clear();
            }
        }
        Pane::Stmts => {
            let len = app.center_item_count();
            if len == 0 {
                return;
            }
            app.stmt_sel = (app.stmt_sel as isize + delta).clamp(0, len as isize - 1) as usize;
        }
        Pane::Side => {
            app.side_scroll = (app.side_scroll as isize + delta).max(0) as u16;
        }
    }
}

fn jump_edge(app: &mut App, top: bool) {
    match app.pane {
        Pane::Nodes => {
            if !app.visible.is_empty() {
                app.node_sel = if top { 0 } else { app.visible.len() - 1 };
                app.stmt_sel = 0;
                app.scope.clear();
            }
        }
        Pane::Stmts => {
            let len = app.center_item_count();
            if len > 0 {
                app.stmt_sel = if top { 0 } else { len - 1 };
            }
        }
        Pane::Side => {
            if top {
                app.side_scroll = 0;
            }
        }
    }
}

fn handle_playtest_key(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('?') => app.overlay = Overlay::Help,
        KeyCode::Char('q') => request_quit(app),
        KeyCode::Char('p') | KeyCode::Esc => {
            app.mode = Mode::Editor;
            app.status_msg = "Returned to editor.".into();
        }
        KeyCode::Char('R') => start_playtest(app),
        KeyCode::Char('r') => {
            let target = app.current_node().map(|n| n.full_name.clone());
            if let Some(s) = &mut app.session {
                match s.start(target.as_deref()) {
                    Ok(st) => {
                        app.play_log.push(format!("--- re-entered `{}` (kept live state) ---", st.node));
                        append_step_log(&mut app.play_log, &st);
                        app.last_step = Some(st);
                    }
                    Err(e) => app.play_log.push(format!("Re-run error: {e}")),
                }
            }
        }
        KeyCode::Char('s') => {
            app.overlay = Overlay::Form(FormModal {
                title: "Playtest: Set Live Variable (state.* or game.*)".into(),
                kind: FormKind::PlaytestSetVar,
                fields: vec![
                    FormField::new("Variable (e.g. flags.met_moi or game.hour)", "", SuggestKind::ExprVar),
                    FormField::new("Value (true / false / 12 / \"text\" / [\"a\"])", "true", SuggestKind::None),
                ],
                active: 0,
                suggest_sel: 0,
            });
        }
        KeyCode::Char('f') => {
            if let Some(s) = &mut app.session {
                s.forced_roll = Some(20);
                app.play_log.push("[Forced next die roll -> 20]".into());
            }
        }
        KeyCode::Char('u') => {
            if let Some(s) = &mut app.session {
                match s.undo() {
                    Ok(st) => {
                        app.play_log.push(format!("(rewound to `{}`)", st.node));
                        app.last_step = Some(st);
                    }
                    Err(e) => app.play_log.push(format!("Undo: {e}")),
                }
            }
        }
        KeyCode::Char('j') | KeyCode::Down => app.side_scroll = app.side_scroll.saturating_add(1),
        KeyCode::Char('k') | KeyCode::Up => app.side_scroll = app.side_scroll.saturating_sub(1),
        KeyCode::Char(c) if ('1'..='9').contains(&c) => {
            let idx = (c as u8 - b'1') as usize;
            if let Some(s) = &mut app.session {
                match s.choose(idx) {
                    Ok(st) => {
                        append_step_log(&mut app.play_log, &st);
                        app.last_step = Some(st);
                    }
                    Err(e) => app.play_log.push(format!("Choice: {e}")),
                }
            }
        }
        _ => {}
    }
}

fn handle_form_key(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    let (suggest_kind, cur_val, cur_sel) = match &app.overlay {
        Overlay::Form(f) => (f.fields[f.active].suggest, f.fields[f.active].input.value.clone(), f.suggest_sel),
        _ => return,
    };
    let sugs = app.suggestions_for(suggest_kind, &cur_val);

    let Overlay::Form(form) = &mut app.overlay else { return };
    match (code, mods) {
        (KeyCode::Esc, _) => {
            app.overlay = Overlay::None;
            app.status_msg = "Cancelled.".into();
        }
        (KeyCode::Tab, _) | (KeyCode::Down, _) => {
            form.active = (form.active + 1) % form.fields.len();
            form.suggest_sel = 0;
        }
        (KeyCode::BackTab, _) | (KeyCode::Up, _) => {
            form.active = if form.active == 0 { form.fields.len() - 1 } else { form.active - 1 };
            form.suggest_sel = 0;
        }
        // Cycle suggestions (`Ctrl+N` / `Ctrl+P`)
        (KeyCode::Char('n'), KeyModifiers::CONTROL) if !sugs.is_empty() => {
            form.suggest_sel = (cur_sel + 1) % sugs.len();
        }
        (KeyCode::Char('p'), KeyModifiers::CONTROL) if !sugs.is_empty() => {
            form.suggest_sel = if cur_sel == 0 { sugs.len() - 1 } else { cur_sel - 1 };
        }
        // Accept highlighted suggestion (`Ctrl+Space` or `Ctrl+Y`)
        (KeyCode::Char(' '), KeyModifiers::CONTROL) | (KeyCode::Char('y'), KeyModifiers::CONTROL)
            if !sugs.is_empty() =>
        {
            let pick = &sugs[cur_sel.min(sugs.len() - 1)].0;
            let field = &mut form.fields[form.active];
            match suggest_kind {
                SuggestKind::ExprVar | SuggestKind::Decorator => {
                    let tok_len = last_ident_token(&field.input.value).len();
                    let keep = field.input.value.len().saturating_sub(tok_len);
                    field.input.value.truncate(keep);
                    field.input.value.push_str(pick);
                    field.input.cursor = field.input.char_len();
                }
                _ => {
                    field.input = crate::input::TextInput::new(pick.clone());
                }
            }
            form.suggest_sel = 0;
        }
        (KeyCode::Enter, _) => {
            let finished = match std::mem::replace(&mut app.overlay, Overlay::None) {
                Overlay::Form(f) => f,
                _ => return,
            };
            submit_form(app, finished);
        }
        _ => {
            if form.fields[form.active].input.handle_key(code, mods) {
                form.suggest_sel = 0;
            }
        }
    }
}

pub fn save_all(app: &mut App) {
    let mut saved = 0usize;
    for (file, doc) in app.project.files.iter_mut().zip(&app.project.docs) {
        let text = format_document(doc);
        if text != file.text || !file.path.exists() {
            if let Some(parent) = file.path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = std::fs::write(&file.path, &text) {
                app.status_msg = format!("Save failed ({}): {e}", file.rel);
                return;
            }
            file.text = text;
            saved += 1;
        }
    }
    if app.manifest_dirty {
        if let Err(e) = save_manifest(app) {
            app.status_msg = format!("Save storml.toml failed: {e}");
            return;
        }
        app.manifest_dirty = false;
        saved += 1;
    }
    app.dirty = false;
    app.recheck();
    app.status_msg = if saved > 0 { format!("Saved {saved} file(s).") } else { "Already up to date.".into() };
}

fn handle_config_key(app: &mut App, tab: ConfigTab, selected: usize, code: KeyCode) {
    let keys: Vec<String> = match tab {
        ConfigTab::Characters => app.project.manifest.characters.keys().cloned().collect(),
        ConfigTab::Skills => app.project.manifest.skills.keys().cloned().collect(),
        ConfigTab::State => app.project.manifest.state.keys().cloned().collect(),
        ConfigTab::Game => app.project.manifest.game.keys().cloned().collect(),
        ConfigTab::Events => app.project.manifest.events.keys().cloned().collect(),
        ConfigTab::Project => vec!["project".into()],
    };
    let mut sel = if keys.is_empty() { 0 } else { selected.min(keys.len() - 1) };
    match code {
        KeyCode::Esc | KeyCode::Char('q') => app.overlay = Overlay::None,
        KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => {
            app.overlay = Overlay::Config { tab: tab.next(), selected: 0 };
        }
        KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => {
            app.overlay = Overlay::Config { tab: tab.prev(), selected: 0 };
        }
        KeyCode::Char(c) if ('1'..='6').contains(&c) => {
            let idx = (c as u8 - b'1') as usize;
            app.overlay = Overlay::Config { tab: ConfigTab::ALL[idx], selected: 0 };
        }
        KeyCode::Down | KeyCode::Char('j') if !keys.is_empty() => {
            sel = (sel + 1) % keys.len();
            app.overlay = Overlay::Config { tab, selected: sel };
        }
        KeyCode::Up | KeyCode::Char('k') if !keys.is_empty() => {
            sel = if sel == 0 { keys.len() - 1 } else { sel - 1 };
            app.overlay = Overlay::Config { tab, selected: sel };
        }
        KeyCode::Char('a') => match tab {
            ConfigTab::Characters => open_form(app, FormKind::AddCharacter),
            ConfigTab::Skills => open_form(app, FormKind::AddSkill),
            ConfigTab::State => open_form(app, FormKind::AddStateVar),
            ConfigTab::Game => open_form(app, FormKind::AddGameVar),
            ConfigTab::Events => open_form(app, FormKind::AddEvent),
            ConfigTab::Project => open_edit_project(app),
        },
        KeyCode::Enter | KeyCode::Char('e') => match tab {
            ConfigTab::Project => open_edit_project(app),
            _ => {
                if let Some(id) = keys.get(sel) {
                    open_edit_config_item(app, tab, id);
                }
            }
        },
        KeyCode::Char('d') | KeyCode::Delete if tab != ConfigTab::Project => {
            if let Some(id) = keys.get(sel) {
                match tab {
                    ConfigTab::Characters => { app.project.manifest.characters.remove(id); }
                    ConfigTab::Skills => { app.project.manifest.skills.remove(id); }
                    ConfigTab::State => { app.project.manifest.state.remove(id); }
                    ConfigTab::Game => { app.project.manifest.game.remove(id); }
                    ConfigTab::Events => { app.project.manifest.events.remove(id); }
                    ConfigTab::Project => {}
                }
                app.dirty = true;
                app.manifest_dirty = true;
                app.recheck();
                app.overlay = Overlay::Config { tab, selected: sel.saturating_sub(1) };
                app.status_msg = format!("Deleted `{id}` from storml.toml (press `s` to save).");
            }
        }
        _ => {}
    }
}

fn save_manifest(app: &mut App) -> Result<(), String> {
    let m = &app.project.manifest;
    let mut root: toml::Table = app.project.manifest_text.as_deref().unwrap_or("").parse().unwrap_or_default();

    // [project]
    let mut proj = toml::Table::new();
    proj.insert("name".into(), toml::Value::String(m.name.clone()));
    if let Some(e) = &m.entry { proj.insert("entry".into(), toml::Value::String(e.clone())); }
    if let Some(l) = &m.locale { proj.insert("locale".into(), toml::Value::String(l.clone())); }
    proj.insert("strict".into(), toml::Value::Boolean(m.strict));
    root.insert("project".into(), toml::Value::Table(proj));

    // [rules]
    let mut rules = toml::Table::new();
    rules.insert("dice".into(), toml::Value::String(format!("{}d{}", m.dice_count, m.dice_sides)));
    rules.insert("crit_success".into(), toml::Value::Integer(m.crit_success));
    rules.insert("crit_failure".into(), toml::Value::Integer(m.crit_failure));
    rules.insert("lock_display".into(), toml::Value::String(m.lock_display.clone()));
    root.insert("rules".into(), toml::Value::Table(rules));

    // [skills]
    let mut skills = toml::Table::new();
    for (id, sk) in &m.skills {
        let mut t = toml::Table::new();
        t.insert("label".into(), toml::Value::String(sk.label.clone()));
        if let Some(st) = &sk.stat { t.insert("base_stat".into(), toml::Value::String(st.clone())); }
        skills.insert(id.clone(), toml::Value::Table(t));
    }
    if !skills.is_empty() { root.insert("skills".into(), toml::Value::Table(skills)); } else { root.remove("skills"); }

    // [characters]
    let mut chars_tbl = toml::Table::new();
    for (id, ch) in &m.characters {
        let mut t = toml::Table::new();
        t.insert("name".into(), toml::Value::String(ch.name.clone()));
        if let Some(r) = &ch.role { if !r.is_empty() { t.insert("role".into(), toml::Value::String(r.clone())); } }
        if let Some(p) = &ch.portrait { if !p.is_empty() { t.insert("portrait".into(), toml::Value::String(p.clone())); } }
        chars_tbl.insert(id.clone(), toml::Value::Table(t));
    }
    if !chars_tbl.is_empty() { root.insert("characters".into(), toml::Value::Table(chars_tbl)); } else { root.remove("characters"); }

    // [state] (re-nest dotted keys like `flags.met_moi`)
    let mut state_tbl = toml::Table::new();
    for (k, v) in &m.state {
        insert_dotted(&mut state_tbl, k, value_to_toml(v));
    }
    if !state_tbl.is_empty() { root.insert("state".into(), toml::Value::Table(state_tbl)); } else { root.remove("state"); }

    // [game]
    let mut game_tbl = toml::Table::new();
    for (id, gv) in &m.game {
        let mut t = toml::Table::new();
        t.insert("type".into(), toml::Value::String(gv.ty.clone()));
        t.insert("mock".into(), value_to_toml(&gv.mock));
        game_tbl.insert(id.clone(), toml::Value::Table(t));
    }
    if !game_tbl.is_empty() { root.insert("game".into(), toml::Value::Table(game_tbl)); } else { root.remove("game"); }

    // [events]
    let mut ev_tbl = toml::Table::new();
    for (id, fields) in &m.events {
        let mut t = toml::Table::new();
        for (fk, ft) in fields {
            t.insert(fk.clone(), toml::Value::String(ft.clone()));
        }
        ev_tbl.insert(id.clone(), toml::Value::Table(t));
    }
    if !ev_tbl.is_empty() { root.insert("events".into(), toml::Value::Table(ev_tbl)); } else { root.remove("events"); }

    let rendered = toml::to_string_pretty(&root).map_err(|e| e.to_string())?;
    let path = app.project.root.join(storml_world::MANIFEST);
    std::fs::write(&path, &rendered).map_err(|e| e.to_string())?;
    app.project.manifest_text = Some(rendered);
    app.project.manifest.present = true;
    Ok(())
}

fn insert_dotted(tbl: &mut toml::Table, path: &str, val: toml::Value) {
    if let Some((head, tail)) = path.split_once('.') {
        let sub = tbl
            .entry(head.to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        if let toml::Value::Table(inner) = sub {
            insert_dotted(inner, tail, val);
        }
    } else {
        tbl.insert(path.to_string(), val);
    }
}

fn value_to_toml(v: &Value) -> toml::Value {
    match v {
        Value::Null => toml::Value::String(String::new()),
        Value::Bool(b) => toml::Value::Boolean(*b),
        Value::Int(n) => toml::Value::Integer(*n),
        Value::Float(x) => toml::Value::Float(*x),
        Value::Str(s) => toml::Value::String(s.clone()),
        Value::Set(set) => toml::Value::Array(set.iter().cloned().map(toml::Value::String).collect()),
    }
}

fn parse_toml_val(raw: &str) -> Value {
    let t = raw.trim();
    if t == "true" { return Value::Bool(true); }
    if t == "false" { return Value::Bool(false); }
    if let Ok(n) = t.parse::<i64>() { return Value::Int(n); }
    if let Ok(x) = t.parse::<f64>() { return Value::Float(x); }
    if t.starts_with('[') && t.ends_with(']') {
        let inner = &t[1..t.len() - 1];
        let set = inner
            .split(',')
            .map(|s| s.trim().trim_matches('"').to_string())
            .filter(|s| !s.is_empty())
            .collect();
        return Value::Set(set);
    }
    Value::Str(t.trim_matches('"').to_string())
}

fn format_val_edit(v: &Value) -> String {
    match v {
        Value::Set(s) => format!("[{}]", s.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(", ")),
        Value::Str(s) => s.clone(),
        other => other.to_string(),
    }
}

pub fn build_ir(app: &mut App) {
    if app.check.has_errors() {
        app.status_msg = "Cannot build: fix errors in Diagnostics first.".into();
        return;
    }
    let story = compile(&app.project);
    let out = app.project.root.join("story.ir.json");
    match serde_json::to_string_pretty(&story).map_err(|e| e.to_string()).and_then(|j| std::fs::write(&out, j).map_err(|e| e.to_string())) {
        Ok(()) => app.status_msg = format!("Built {} ({} nodes).", out.display(), story.nodes.len()),
        Err(e) => app.status_msg = format!("Build failed: {e}"),
    }
}

pub fn start_playtest(app: &mut App) {
    if app.check.has_errors() {
        app.status_msg = "Fix errors in Diagnostics before playtesting.".into();
        return;
    }
    let story = compile(&app.project);
    let target = app.current_node().map(|n| n.full_name.clone());
    let is_push = app.current_node().is_some_and(|n| n.is_push());
    let mut session = Session::new(story, 0xCAFE_BABE);
    app.play_log.clear();
    app.side_scroll = 0;

    if is_push {
        if let Some(id) = &target {
            match session.trigger_push(id, 10_000) {
                Ok(p) => {
                    app.play_log.push(format!("[{} `{}` priority={}]", p.channel, p.node, p.priority));
                    for f in &p.frames {
                        let sp = f.speaker_name.as_deref().unwrap_or("narrator");
                        app.play_log.push(format!("  {sp}: {} ({:.1}s)", f.text, f.duration_ms as f64 / 1000.0));
                    }
                    app.last_step = None;
                }
                Err(e) => app.play_log.push(format!("Error: {e}")),
            }
        }
    } else {
        match session.start(target.as_deref()) {
            Ok(step) => {
                append_step_log(&mut app.play_log, &step);
                app.last_step = Some(step);
            }
            Err(e) => {
                app.status_msg = format!("Playtest error: {e}");
                return;
            }
        }
    }
    app.session = Some(session);
    app.mode = Mode::Playtest;
    app.status_msg = format!("Playtesting `{}`.", target.as_deref().unwrap_or("entry"));
}

pub fn open_form(app: &mut App, kind: FormKind) {
    if app.in_branch_picker() && !matches!(kind, FormKind::AddNode) {
        app.status_msg = "Press Enter to open a branch first before adding statements.".into();
        return;
    }
    let form = match kind {
        FormKind::AddLine => {
            let default_sp = app.project.manifest.characters.keys().next().cloned().unwrap_or_default();
            FormModal {
                title: "Add Dialogue Line".into(),
                kind,
                fields: vec![
                    FormField::new("Speaker (empty = narration)", default_sp, SuggestKind::Speaker),
                    FormField::new("Mood / attr (optional)", "", SuggestKind::None),
                    FormField::new("Text (supports {expr})", "", SuggestKind::ExprVar),
                ],
                active: 2,
                suggest_sel: 0,
            }
        }
        FormKind::AddChoice => FormModal {
            title: "Add Choice".into(),
            kind,
            fields: vec![
                FormField::new("Kind (* sticky / + once)", "*", SuggestKind::None),
                FormField::new("Choice text", "", SuggestKind::None),
                FormField::new("Condition #if (optional)", "", SuggestKind::ExprVar),
                FormField::new("Target (node / .sub / END)", "END", SuggestKind::Target),
            ],
            active: 1,
            suggest_sel: 0,
        },
        FormKind::AddDivert => FormModal {
            title: "Add Divert (-> / =>)".into(),
            kind,
            fields: vec![
                FormField::new("Arrow (-> jump / => call)", "->", SuggestKind::None),
                FormField::new("Target (node / .sub / END / RETURN)", "END", SuggestKind::Target),
            ],
            active: 1,
            suggest_sel: 0,
        },
        FormKind::AddSet => FormModal {
            title: "Add #set State Mutation".into(),
            kind,
            fields: vec![
                FormField::new("Variable path (e.g. flags.met_moi)", "flags.", SuggestKind::StateVar),
                FormField::new("Operator (= / += / -=)", "=", SuggestKind::None),
                FormField::new("Value (e.g. true, 1, \"item\")", "true", SuggestKind::ExprVar),
            ],
            active: 0,
            suggest_sel: 0,
        },
        FormKind::AddEmit => FormModal {
            title: "Add #emit Engine Event".into(),
            kind,
            fields: vec![
                FormField::new("Event name (e.g. play_sfx)", "", SuggestKind::Event),
                FormField::new("Args (optional, e.g. id: \"fire\")", "", SuggestKind::None),
            ],
            active: 0,
            suggest_sel: 0,
        },
        FormKind::AddIf => FormModal {
            title: "Add #if / #else Block".into(),
            kind,
            fields: vec![
                FormField::new("Condition (e.g. !flags.met_moi)", "true", SuggestKind::ExprVar),
                FormField::new("Include #else branch? (y/n)", "y", SuggestKind::None),
            ],
            active: 0,
            suggest_sel: 0,
        },
        FormKind::AddRoll => {
            let default_skill = app.project.manifest.skills.keys().next().cloned().unwrap_or_else(|| "persuasion".into());
            FormModal {
                title: "Add BG3 Skill Roll (#roll)".into(),
                kind,
                fields: vec![
                    FormField::new("Skill", default_skill, SuggestKind::Skill),
                    FormField::new("DC", "14", SuggestKind::None),
                    FormField::new("On success line", "Success!", SuggestKind::None),
                    FormField::new("On failure line", "Failure!", SuggestKind::None),
                ],
                active: 0,
                suggest_sel: 0,
            }
        }
        FormKind::AddPassive => {
            let default_skill = app.project.manifest.skills.keys().next().cloned().unwrap_or_else(|| "insight".into());
            FormModal {
                title: "Add BG3 Passive Check (#passive)".into(),
                kind,
                fields: vec![
                    FormField::new("Skill", default_skill, SuggestKind::Skill),
                    FormField::new("DC", "12", SuggestKind::None),
                    FormField::new("On success narration", "[Insight] You notice a subtle clue.", SuggestKind::None),
                ],
                active: 0,
                suggest_sel: 0,
            }
        }
        FormKind::AddNode => {
            let default_file = app
                .current_file_rel()
                .or_else(|| app.project.files.first().map(|f| f.rel.as_str()))
                .unwrap_or("story.storml.md")
                .to_string();
            FormModal {
                title: "Add New Node".into(),
                kind,
                fields: vec![
                    FormField::new("Target file (existing or new .storml.md)", default_file, SuggestKind::File),
                    FormField::new("Node ID (e.g. new_scene)", "", SuggestKind::None),
                    FormField::new("Parent # node (empty = top-level)", "", SuggestKind::ParentNode),
                    FormField::new("Decorators (space-separated: entry hub bubble push once)", "", SuggestKind::Decorator),
                ],
                active: 1,
                suggest_sel: 0,
            }
        }
        FormKind::AddCharacter => FormModal {
            title: "Add Character (storml.toml)".into(),
            kind,
            fields: vec![
                FormField::new("Character ID (e.g. moi, bandit)", "", SuggestKind::None),
                FormField::new("Display Name (e.g. Hồn cu Mồi)", "", SuggestKind::None),
                FormField::new("Role (optional)", "", SuggestKind::None),
                FormField::new("Portrait path (optional)", "", SuggestKind::None),
            ],
            active: 0,
            suggest_sel: 0,
        },
        FormKind::AddSkill => FormModal {
            title: "Add Skill (storml.toml)".into(),
            kind,
            fields: vec![
                FormField::new("Skill ID (e.g. persuasion)", "", SuggestKind::None),
                FormField::new("Display Label (e.g. Thuyết phục)", "", SuggestKind::None),
                FormField::new("Base Stat (optional, e.g. charisma)", "", SuggestKind::None),
            ],
            active: 0,
            suggest_sel: 0,
        },
        FormKind::AddStateVar => FormModal {
            title: "Add State Variable (storml.toml)".into(),
            kind,
            fields: vec![
                FormField::new("Path (e.g. flags.met_king, stats.cha_mod, inventory)", "flags.", SuggestKind::None),
                FormField::new("Default Value (false / 0 / \"text\" / [\"a\", \"b\"])", "false", SuggestKind::None),
            ],
            active: 0,
            suggest_sel: 0,
        },
        FormKind::AddGameVar => FormModal {
            title: "Add Game Engine Context Var (storml.toml [game])".into(),
            kind,
            fields: vec![
                FormField::new("Key (used as game.<key>)", "", SuggestKind::None),
                FormField::new("Type (str / int / float / bool)", "str", SuggestKind::None),
                FormField::new("CLI Mock Value", "", SuggestKind::None),
            ],
            active: 0,
            suggest_sel: 0,
        },
        FormKind::AddEvent => FormModal {
            title: "Add Engine Event (storml.toml [events])".into(),
            kind,
            fields: vec![
                FormField::new("Event Name (e.g. play_sfx)", "", SuggestKind::None),
                FormField::new("Fields (e.g. id: str, volume: float?)", "", SuggestKind::None),
            ],
            active: 0,
            suggest_sel: 0,
        },
        _ => return,
    };
    app.overlay = Overlay::Form(form);
}

fn open_edit_project(app: &mut App) {
    let m = &app.project.manifest;
    app.overlay = Overlay::Form(FormModal {
        title: "Edit Project & Rules (storml.toml)".into(),
        kind: FormKind::EditProjectSettings,
        fields: vec![
            FormField::new("Project Name", m.name.clone(), SuggestKind::None),
            FormField::new("Entry Node", m.entry.clone().unwrap_or_default(), SuggestKind::ParentNode),
            FormField::new("Locale (en / vi)", m.locale.clone().unwrap_or_else(|| "en".into()), SuggestKind::None),
            FormField::new("Strict Schema (true / false)", m.strict.to_string(), SuggestKind::None),
            FormField::new("Dice Rule (e.g. 1d20, 2d6)", format!("{}d{}", m.dice_count, m.dice_sides), SuggestKind::None),
            FormField::new("Lock Display (disabled / hidden)", m.lock_display.clone(), SuggestKind::None),
        ],
        active: 0,
        suggest_sel: 0,
    });
}

fn open_edit_config_item(app: &mut App, tab: ConfigTab, id: &str) {
    let form = match tab {
        ConfigTab::Characters => {
            let Some(ch) = app.project.manifest.characters.get(id).cloned() else { return };
            FormModal {
                title: format!("Edit Character `{id}`"),
                kind: FormKind::EditCharacter(id.to_string()),
                fields: vec![
                    FormField::new("Character ID", id, SuggestKind::None),
                    FormField::new("Display Name", ch.name, SuggestKind::None),
                    FormField::new("Role (optional)", ch.role.unwrap_or_default(), SuggestKind::None),
                    FormField::new("Portrait path (optional)", ch.portrait.unwrap_or_default(), SuggestKind::None),
                ],
                active: 1,
                suggest_sel: 0,
            }
        }
        ConfigTab::Skills => {
            let Some(sk) = app.project.manifest.skills.get(id).cloned() else { return };
            FormModal {
                title: format!("Edit Skill `{id}`"),
                kind: FormKind::EditSkill(id.to_string()),
                fields: vec![
                    FormField::new("Skill ID", id, SuggestKind::None),
                    FormField::new("Display Label", sk.label, SuggestKind::None),
                    FormField::new("Base Stat (optional)", sk.stat.unwrap_or_default(), SuggestKind::None),
                ],
                active: 1,
                suggest_sel: 0,
            }
        }
        ConfigTab::State => {
            let Some(v) = app.project.manifest.state.get(id).cloned() else { return };
            FormModal {
                title: format!("Edit State `{id}`"),
                kind: FormKind::EditStateVar(id.to_string()),
                fields: vec![
                    FormField::new("Path", id, SuggestKind::None),
                    FormField::new("Default Value", format_val_edit(&v), SuggestKind::None),
                ],
                active: 1,
                suggest_sel: 0,
            }
        }
        ConfigTab::Game => {
            let Some(gv) = app.project.manifest.game.get(id).cloned() else { return };
            FormModal {
                title: format!("Edit Game Context `game.{id}`"),
                kind: FormKind::EditGameVar(id.to_string()),
                fields: vec![
                    FormField::new("Key", id, SuggestKind::None),
                    FormField::new("Type (str / int / float / bool)", gv.ty, SuggestKind::None),
                    FormField::new("CLI Mock Value", format_val_edit(&gv.mock), SuggestKind::None),
                ],
                active: 2,
                suggest_sel: 0,
            }
        }
        ConfigTab::Events => {
            let Some(fields) = app.project.manifest.events.get(id).cloned() else { return };
            let sig = fields.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(", ");
            FormModal {
                title: format!("Edit Event `{id}`"),
                kind: FormKind::EditEvent(id.to_string()),
                fields: vec![
                    FormField::new("Event Name", id, SuggestKind::None),
                    FormField::new("Fields (e.g. glyph: str, index: int)", sig, SuggestKind::None),
                ],
                active: 1,
                suggest_sel: 0,
            }
        }
        ConfigTab::Project => return,
    };
    app.overlay = Overlay::Form(form);
}

pub fn open_edit_node(app: &mut App) {
    let Some(node) = app.current_node().cloned() else { return };
    let decs = node.decorators.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(" ");
    app.overlay = Overlay::Form(FormModal {
        title: format!("Edit Node `{}`", node.full_name),
        kind: FormKind::EditNode,
        fields: vec![
            FormField::new("Node ID", node.name, SuggestKind::None),
            FormField::new("Decorators (entry hub bubble push once)", decs, SuggestKind::Decorator),
        ],
        active: 0,
        suggest_sel: 0,
    });
}

fn delete_current_node(app: &mut App) {
    let Some(r) = app.selected_ref() else { return };
    let (di, ni, name) = (r.doc_idx, r.node_idx, r.full_name.clone());
    if let Some(doc) = app.project.docs.get_mut(di) {
        if ni < doc.nodes.len() {
            doc.nodes.remove(ni);
            app.scope.clear();
            app.stmt_sel = 0;
            app.dirty = true;
            app.recheck();
            app.status_msg = format!("Deleted node `{name}` (press `s` to save).");
        }
    }
}

pub fn open_edit_current(app: &mut App) {
    // Editing an `#if` branch condition directly from the branch picker
    if app.in_branch_picker() {
        if let Some(ScopeStep::If { stmt_idx, .. }) = app.scope.last().copied() {
            let b = app.stmt_sel;
            // Temporarily step up to read the If statement
            let saved = app.scope.pop().unwrap();
            let cond_str = app.current_stmts().and_then(|s| s.get(stmt_idx)).and_then(|st| match st {
                Stmt::If(i) => i.branches.get(b).map(|(e, _)| {
                    let mut buf = String::new();
                    format_expr(e, &mut buf);
                    buf
                }),
                _ => None,
            });
            app.scope.push(saved);
            if let Some(c) = cond_str {
                app.overlay = Overlay::Form(FormModal {
                    title: "Edit #if Condition".into(),
                    kind: FormKind::EditIfCond(b),
                    fields: vec![FormField::new("Condition expression", c, SuggestKind::ExprVar)],
                    active: 0,
                    suggest_sel: 0,
                });
                return;
            }
        }
        app.status_msg = "Press Enter to open this branch and edit its statements.".into();
        return;
    }

    let idx = app.stmt_sel;
    let Some(stmt) = app.current_stmts().and_then(|s| s.get(idx)).cloned() else {
        app.status_msg = "No statement selected.".into();
        return;
    };
    let form = match stmt {
        Stmt::Line(l) => {
            let sp = l.speaker.unwrap_or_default();
            let mood = l
                .attrs
                .iter()
                .find(|(k, _)| k == "mood" || k == "topic" || k == "class")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            FormModal {
                title: "Edit Dialogue Line".into(),
                kind: FormKind::EditLine(idx),
                fields: vec![
                    FormField::new("Speaker (empty = narration)", sp, SuggestKind::Speaker),
                    FormField::new("Mood / attr (optional)", mood, SuggestKind::None),
                    FormField::new("Text", segs_to_text(&l.text), SuggestKind::ExprVar),
                ],
                active: 2,
                suggest_sel: 0,
            }
        }
        Stmt::Choice(c) => {
            let cond = c.cond.as_ref().map(|e| { let mut b = String::new(); format_expr(e, &mut b); b }).unwrap_or_default();
            let tgt = c.divert.as_ref().map(|d| target_to_str(&d.target)).unwrap_or_default();
            FormModal {
                title: "Edit Choice".into(),
                kind: FormKind::EditChoice(idx),
                fields: vec![
                    FormField::new("Kind (* sticky / + once)", if c.sticky { "*" } else { "+" }, SuggestKind::None),
                    FormField::new("Choice text", segs_to_text(&c.text), SuggestKind::None),
                    FormField::new("Condition #if (optional)", cond, SuggestKind::ExprVar),
                    FormField::new("Target (node / .sub / END)", tgt, SuggestKind::Target),
                ],
                active: 1,
                suggest_sel: 0,
            }
        }
        Stmt::Divert(d) => FormModal {
            title: "Edit Divert".into(),
            kind: FormKind::EditDivert(idx),
            fields: vec![
                FormField::new("Arrow (-> jump / => call)", if d.call { "=>" } else { "->" }, SuggestKind::None),
                FormField::new("Target (node / .sub / END / RETURN)", target_to_str(&d.target), SuggestKind::Target),
            ],
            active: 1,
            suggest_sel: 0,
        },
        Stmt::Set(set) => {
            let op = match set.op { SetOp::Assign => "=", SetOp::Add => "+=", SetOp::Sub => "-=" };
            let mut val = String::new();
            format_expr(&set.value, &mut val);
            FormModal {
                title: "Edit #set".into(),
                kind: FormKind::EditSet(idx),
                fields: vec![
                    FormField::new("Variable path", set.path, SuggestKind::StateVar),
                    FormField::new("Operator (= / += / -=)", op, SuggestKind::None),
                    FormField::new("Value", val, SuggestKind::ExprVar),
                ],
                active: 2,
                suggest_sel: 0,
            }
        }
        Stmt::Roll(r) => {
            let mut dc = String::new();
            format_expr(&r.dc, &mut dc);
            FormModal {
                title: "Edit #roll Header (press Enter on #roll to edit branches)".into(),
                kind: FormKind::EditRoll(idx),
                fields: vec![
                    FormField::new("Skill", r.skill, SuggestKind::Skill),
                    FormField::new("DC", dc, SuggestKind::None),
                ],
                active: 0,
                suggest_sel: 0,
            }
        }
        Stmt::Passive(p) => {
            let mut dc = String::new();
            format_expr(&p.dc, &mut dc);
            FormModal {
                title: "Edit #passive Header (press Enter on #passive to edit branches)".into(),
                kind: FormKind::EditPassive(idx),
                fields: vec![
                    FormField::new("Skill", p.skill, SuggestKind::Skill),
                    FormField::new("DC", dc, SuggestKind::None),
                ],
                active: 0,
                suggest_sel: 0,
            }
        }
        Stmt::Emit(em) => FormModal {
            title: "Edit #emit".into(),
            kind: FormKind::EditEmit(idx),
            fields: vec![FormField::new("Event name", em.name, SuggestKind::Event)],
            active: 0,
            suggest_sel: 0,
        },
        _ => {
            enter_or_edit(app);
            return;
        }
    };
    app.overlay = Overlay::Form(form);
}

pub fn submit_form(app: &mut App, form: FormModal) {
    let f = |i: usize| form.fields[i].input.value.trim().to_string();
    match form.kind {
        FormKind::AddLine => {
            let (sp, mood, text) = (f(0), f(1), f(2));
            if text.is_empty() { return; }
            let mut attrs = Vec::new();
            let speaker = if sp.is_empty() {
                attrs.push(("style".into(), "narration".into()));
                None
            } else {
                if !mood.is_empty() { attrs.push(("mood".into(), mood)); }
                Some(sp)
            };
            insert_stmt(app, Stmt::Line(Line { speaker, attrs, text: parse_inline_segs(&text), key: None, span: Span::default() }));
        }
        FormKind::AddChoice => {
            let (sticky, text, cond_raw, tgt) = (f(0) != "+", f(1), f(2), f(3));
            if text.is_empty() { return; }
            let cond = if cond_raw.is_empty() { None } else { parse_simple_expr(&cond_raw) };
            let divert = if tgt.is_empty() { None } else { Some(Divert { call: false, target: str_to_target(&tgt), span: Span::default() }) };
            insert_stmt(app, Stmt::Choice(Choice { sticky, text: parse_inline_segs(&text), cond, require: None, reason: None, fallback: false, divert, body: Vec::new(), key: None, span: Span::default() }));
        }
        FormKind::AddDivert => {
            let (call, tgt) = (f(0) == "=>", f(1));
            insert_stmt(app, Stmt::Divert(Divert { call, target: str_to_target(&tgt), span: Span::default() }));
        }
        FormKind::AddSet => {
            let (path, op_s, val_raw) = (f(0), f(1), f(2));
            let op = match op_s.as_str() { "+=" => SetOp::Add, "-=" => SetOp::Sub, _ => SetOp::Assign };
            if let Some(val) = parse_simple_expr(&val_raw) {
                insert_stmt(app, Stmt::Set(Set { path, op, value: val, span: Span::default() }));
            } else {
                app.status_msg = format!("Invalid expression `{val_raw}`.");
            }
        }
        FormKind::AddEmit => {
            let (name, args_raw) = (f(0), f(1));
            if name.is_empty() { return; }
            let args = parse_arg_list(&args_raw);
            insert_stmt(app, Stmt::Emit(Emit { name, args, span: Span::default() }));
        }
        FormKind::AddIf => {
            let (cond_raw, has_else) = (f(0), f(1).eq_ignore_ascii_case("y"));
            let cond = parse_simple_expr(&cond_raw).unwrap_or(Expr::Lit { value: Value::Bool(true) });
            insert_stmt(app, Stmt::If(If { branches: vec![(cond, Vec::new())], otherwise: has_else.then(Vec::new), span: Span::default() }));
        }
        FormKind::AddRoll => {
            let (skill, dc, ok_text, fail_text) = (f(0), f(1).parse::<i64>().unwrap_or(14), f(2), f(3));
            insert_stmt(app, Stmt::Roll(Roll {
                skill: if skill.is_empty() { "persuasion".into() } else { skill },
                dc: Expr::Lit { value: Value::Int(dc) },
                advantage: None, disadvantage: None, bonus: None,
                branches: vec![
                    RollBranch { outcome: Outcome::Success, body: vec![narration(&ok_text)], span: Span::default() },
                    RollBranch { outcome: Outcome::Failure, body: vec![narration(&fail_text)], span: Span::default() },
                ],
                span: Span::default(),
            }));
        }
        FormKind::AddPassive => {
            let (skill, dc, ok_text) = (f(0), f(1).parse::<i64>().unwrap_or(12), f(2));
            insert_stmt(app, Stmt::Passive(Passive {
                skill: if skill.is_empty() { "insight".into() } else { skill },
                dc: Expr::Lit { value: Value::Int(dc) },
                bonus: None,
                success: vec![narration(&ok_text)],
                failure: Vec::new(),
                span: Span::default(),
            }));
        }
        FormKind::AddNode => {
            let mut rel = f(0).replace('\\', "/");
            let (name, parent_raw, dec_raw) = (f(1), f(2), f(3));
            if name.is_empty() { return; }
            if rel.is_empty() { rel = "story.storml.md".into(); }
            else if !storml_world::is_story_file(&rel) { rel.push_str(".storml.md"); }
            let doc_idx = if let Some(idx) = app.project.files.iter().position(|file| file.rel == rel) {
                idx
            } else {
                let id = app.project.files.len() as u32;
                let full_path = app.project.root.join(&rel);
                app.project.files.push(storml_world::SourceFile { id, path: full_path, rel: rel.clone(), text: String::new() });
                app.project.docs.push(storml_syntax::Document { file: id, nodes: Vec::new() });
                id as usize
            };
            let parent = if parent_raw.is_empty() { None } else { Some(parent_raw) };
            let full_name = match &parent { Some(p) => format!("{p}.{name}"), None => name.clone() };
            let decorators = parse_decorators(&dec_raw);
            if let Some(doc) = app.project.docs.get_mut(doc_idx) {
                let is_push = decorators.iter().any(|d| d.name == "bubble" || d.name == "push");
                let body = if is_push { Vec::new() } else { vec![Stmt::Divert(Divert { call: false, target: Target::End, span: Span::default() })] };
                doc.nodes.push(Node { name, parent, full_name: full_name.clone(), decorators, body, span: Span::default() });
                app.dirty = true;
                app.scope.clear();
                app.recheck();
                if let Some(pos) = app.visible.iter().position(|&idx| app.all_nodes[idx].full_name == full_name) {
                    app.node_sel = pos;
                    app.stmt_sel = 0;
                }
                app.status_msg = format!("Added `{full_name}` in `{rel}` (press `s` to save).");
            }
        }
        FormKind::EditNode => {
            let (name, dec_raw) = (f(0), f(1));
            if name.is_empty() { return; }
            if let Some(node) = app.current_node_mut() {
                node.name = name.clone();
                node.full_name = match &node.parent { Some(p) => format!("{p}.{name}"), None => name };
                node.decorators = parse_decorators(&dec_raw);
                app.dirty = true;
                app.recheck();
                app.status_msg = "Updated node properties (press `s` to save).".into();
            }
        }
        FormKind::EditIfCond(branch_idx) => {
            let cond_raw = f(0);
            if let Some(expr) = parse_simple_expr(&cond_raw) {
                if let Some(saved) = app.scope.pop() {
                    if let Some(Stmt::If(i)) = app.current_stmts_mut().and_then(|s| s.get_mut(saved.stmt_idx())) {
                        if let Some((c, _)) = i.branches.get_mut(branch_idx) {
                            *c = expr;
                            app.dirty = true;
                        }
                    }
                    app.scope.push(saved);
                    app.recheck();
                    app.status_msg = "Updated #if condition.".into();
                }
            }
        }
        FormKind::EditLine(idx) => {
            let (sp, mood, text) = (f(0), f(1), f(2));
            if text.is_empty() { return; }
            if let Some(Stmt::Line(l)) = app.current_stmts_mut().and_then(|s| s.get_mut(idx)) {
                l.speaker = if sp.is_empty() { None } else { Some(sp) };
                l.attrs.retain(|(k, _)| k != "mood" && k != "style");
                if l.speaker.is_none() { l.attrs.push(("style".into(), "narration".into())); }
                else if !mood.is_empty() { l.attrs.push(("mood".into(), mood)); }
                l.text = parse_inline_segs(&text);
                app.dirty = true;
                app.recheck();
                app.status_msg = "Updated line.".into();
            }
        }
        FormKind::EditChoice(idx) => {
            let (sticky, text, cond_raw, tgt) = (f(0) != "+", f(1), f(2), f(3));
            if text.is_empty() { return; }
            let cond = if cond_raw.is_empty() { None } else { parse_simple_expr(&cond_raw) };
            if let Some(Stmt::Choice(c)) = app.current_stmts_mut().and_then(|s| s.get_mut(idx)) {
                c.sticky = sticky;
                c.text = parse_inline_segs(&text);
                c.cond = cond;
                c.divert = if tgt.is_empty() { None } else { Some(Divert { call: false, target: str_to_target(&tgt), span: Span::default() }) };
                app.dirty = true;
                app.recheck();
                app.status_msg = "Updated choice.".into();
            }
        }
        FormKind::EditDivert(idx) => {
            let (call, tgt) = (f(0) == "=>", f(1));
            if let Some(Stmt::Divert(d)) = app.current_stmts_mut().and_then(|s| s.get_mut(idx)) {
                d.call = call;
                d.target = str_to_target(&tgt);
                app.dirty = true;
                app.recheck();
                app.status_msg = "Updated divert.".into();
            }
        }
        FormKind::EditSet(idx) => {
            let (path, op_s, val_raw) = (f(0), f(1), f(2));
            let op = match op_s.as_str() { "+=" => SetOp::Add, "-=" => SetOp::Sub, _ => SetOp::Assign };
            if let Some(val) = parse_simple_expr(&val_raw) {
                if let Some(Stmt::Set(s)) = app.current_stmts_mut().and_then(|s| s.get_mut(idx)) {
                    s.path = path; s.op = op; s.value = val;
                    app.dirty = true;
                    app.recheck();
                    app.status_msg = "Updated #set.".into();
                }
            }
        }
        FormKind::EditRoll(idx) => {
            let (skill, dc_raw) = (f(0), f(1));
            if let Some(dc) = parse_simple_expr(&dc_raw) {
                if let Some(Stmt::Roll(r)) = app.current_stmts_mut().and_then(|s| s.get_mut(idx)) {
                    r.skill = skill; r.dc = dc;
                    app.dirty = true;
                    app.recheck();
                    app.status_msg = "Updated #roll.".into();
                }
            }
        }
        FormKind::EditPassive(idx) => {
            let (skill, dc_raw) = (f(0), f(1));
            if let Some(dc) = parse_simple_expr(&dc_raw) {
                if let Some(Stmt::Passive(p)) = app.current_stmts_mut().and_then(|s| s.get_mut(idx)) {
                    p.skill = skill; p.dc = dc;
                    app.dirty = true;
                    app.recheck();
                    app.status_msg = "Updated #passive.".into();
                }
            }
        }
        FormKind::EditEmit(idx) => {
            let name = f(0);
            if !name.is_empty() {
                if let Some(Stmt::Emit(em)) = app.current_stmts_mut().and_then(|s| s.get_mut(idx)) {
                    em.name = name;
                    app.dirty = true;
                    app.recheck();
                    app.status_msg = "Updated #emit.".into();
                }
            }
        }
        FormKind::AddCharacter => {
            let (id, name, role, portrait) = (f(0), f(1), f(2), f(3));
            if id.is_empty() { return; }
            app.project.manifest.characters.insert(
                id.clone(),
                storml_world::Character {
                    name: if name.is_empty() { id.clone() } else { name },
                    role: (!role.is_empty()).then_some(role),
                    portrait: (!portrait.is_empty()).then_some(portrait),
                },
            );
            app.dirty = true;
            app.manifest_dirty = true;
            app.recheck();
            let pos = app.project.manifest.characters.keys().position(|k| k == &id).unwrap_or(0);
            app.overlay = Overlay::Config { tab: ConfigTab::Characters, selected: pos };
            app.status_msg = format!("Added character `{id}` (press `s` to save storml.toml).");
        }
        FormKind::EditCharacter(old_id) => {
            let (new_id, name, role, portrait) = (f(0), f(1), f(2), f(3));
            let id = if new_id.is_empty() { old_id.clone() } else { new_id };
            if id != old_id {
                app.project.manifest.characters.remove(&old_id);
            }
            app.project.manifest.characters.insert(
                id.clone(),
                storml_world::Character {
                    name: if name.is_empty() { id.clone() } else { name },
                    role: (!role.is_empty()).then_some(role),
                    portrait: (!portrait.is_empty()).then_some(portrait),
                },
            );
            app.dirty = true;
            app.manifest_dirty = true;
            app.recheck();
            let pos = app.project.manifest.characters.keys().position(|k| k == &id).unwrap_or(0);
            app.overlay = Overlay::Config { tab: ConfigTab::Characters, selected: pos };
            app.status_msg = format!("Updated character `{id}` (press `s` to save storml.toml).");
        }
        FormKind::AddSkill | FormKind::EditSkill(_) => {
            let old = match &form.kind { FormKind::EditSkill(o) => Some(o.clone()), _ => None };
            let (id, label, stat) = (f(0), f(1), f(2));
            if id.is_empty() { return; }
            if let Some(o) = old { if o != id { app.project.manifest.skills.remove(&o); } }
            app.project.manifest.skills.insert(id.clone(), storml_world::Skill {
                label: if label.is_empty() { id.clone() } else { label },
                stat: (!stat.is_empty()).then_some(stat),
            });
            app.dirty = true; app.manifest_dirty = true; app.recheck();
            let pos = app.project.manifest.skills.keys().position(|k| k == &id).unwrap_or(0);
            app.overlay = Overlay::Config { tab: ConfigTab::Skills, selected: pos };
            app.status_msg = format!("Saved skill `{id}` in memory (press `s` to write storml.toml).");
        }
        FormKind::AddStateVar | FormKind::EditStateVar(_) => {
            let old = match &form.kind { FormKind::EditStateVar(o) => Some(o.clone()), _ => None };
            let (path, val_s) = (f(0), f(1));
            if path.is_empty() { return; }
            if let Some(o) = old { if o != path { app.project.manifest.state.remove(&o); } }
            app.project.manifest.state.insert(path.clone(), parse_toml_val(&val_s));
            app.dirty = true; app.manifest_dirty = true; app.recheck();
            let pos = app.project.manifest.state.keys().position(|k| k == &path).unwrap_or(0);
            app.overlay = Overlay::Config { tab: ConfigTab::State, selected: pos };
            app.status_msg = format!("Updated state `{path}` (press `s` to write storml.toml).");
        }
        FormKind::AddGameVar | FormKind::EditGameVar(_) => {
            let old = match &form.kind { FormKind::EditGameVar(o) => Some(o.clone()), _ => None };
            let (key, ty, mock_s) = (f(0), f(1), f(2));
            if key.is_empty() { return; }
            if let Some(o) = old { if o != key { app.project.manifest.game.remove(&o); } }
            let mock = parse_toml_val(&mock_s);
            let ty = if ty.is_empty() { mock.type_name().to_string() } else { ty };
            app.project.manifest.game.insert(key.clone(), storml_world::GameVar { ty, mock });
            app.dirty = true; app.manifest_dirty = true; app.recheck();
            let pos = app.project.manifest.game.keys().position(|k| k == &key).unwrap_or(0);
            app.overlay = Overlay::Config { tab: ConfigTab::Game, selected: pos };
            app.status_msg = format!("Updated `game.{key}` (press `s` to write storml.toml).");
        }
        FormKind::AddEvent | FormKind::EditEvent(_) => {
            let old = match &form.kind { FormKind::EditEvent(o) => Some(o.clone()), _ => None };
            let (name, fields_s) = (f(0), f(1));
            if name.is_empty() { return; }
            if let Some(o) = old { if o != name { app.project.manifest.events.remove(&o); } }
            let mut map = std::collections::BTreeMap::new();
            for pair in fields_s.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if let Some((k, v)) = pair.split_once(':') {
                    map.insert(k.trim().to_string(), v.trim().to_string());
                }
            }
            app.project.manifest.events.insert(name.clone(), map);
            app.dirty = true; app.manifest_dirty = true; app.recheck();
            let pos = app.project.manifest.events.keys().position(|k| k == &name).unwrap_or(0);
            app.overlay = Overlay::Config { tab: ConfigTab::Events, selected: pos };
            app.status_msg = format!("Updated event `{name}` (press `s` to write storml.toml).");
        }
        FormKind::EditProjectSettings => {
            let (name, entry, locale, strict_s, dice_s, lock_s) = (f(0), f(1), f(2), f(3), f(4), f(5));
            let m = &mut app.project.manifest;
            m.name = name;
            m.entry = (!entry.is_empty()).then_some(entry);
            m.locale = (!locale.is_empty()).then_some(locale);
            m.strict = strict_s.eq_ignore_ascii_case("true");
            if let Some((c, s)) = dice_s.split_once('d').and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?))) {
                if c > 0 && s > 1 {
                    m.dice_count = c;
                    m.dice_sides = s;
                    m.crit_success = i64::from(c * s);
                    m.crit_failure = i64::from(c);
                }
            }
            if lock_s == "disabled" || lock_s == "hidden" {
                m.lock_display = lock_s;
            }
            app.dirty = true; app.manifest_dirty = true; app.recheck();
            app.overlay = Overlay::Config { tab: ConfigTab::Project, selected: 0 };
            app.status_msg = "Updated project & rules (press `s` to write storml.toml).".into();
        }
        FormKind::PlaytestSetVar => {
            let (var, val_s) = (f(0), f(1));
            if var.is_empty() { return; }
            let val = parse_toml_val(&val_s);
            if let Some(sess) = &mut app.session {
                if let Some(g) = var.strip_prefix("game.") {
                    sess.game.insert(g.to_string(), val.clone());
                } else {
                    sess.state.insert(var.clone(), val.clone());
                }
                app.play_log.push(format!("[set {var} = {val}]"));
                app.status_msg = format!("Set `{var} = {val}` in live playtest (press `R` to restart node or choose).");
            }
        }
        FormKind::AddLocale => {
            let code = f(0).trim().to_ascii_lowercase();
            if code.is_empty() {
                app.status_msg = "Language code cannot be empty.".into();
                return;
            }
            let story = compile(&app.project);
            let target = app.root.join("locales").join(format!("{code}.toml"));
            let existing = std::fs::read_to_string(&target).ok();
            let (rendered, tr, tot) = storml_ir::render_locale_toml(&story, &code, existing.as_deref());
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::write(&target, rendered) {
                Ok(_) => {
                    app.reload_locales();
                    if let Some(pos) = app.l10n_locales.iter().position(|l| l == &code) {
                        app.l10n_lang_idx = pos;
                    }
                    app.status_msg = format!("Locale `{code}` ready ({tr}/{tot} translated) — saved locales/{code}.toml.");
                }
                Err(e) => app.status_msg = format!("Cannot write locales/{code}.toml: {e}"),
            }
        }
        FormKind::EditLocaleText { key, reason_key } => {
            let Some(lang) = app.active_l10n_lang().map(str::to_string) else {
                app.status_msg = "No active locale — press `N` to create one.".into();
                return;
            };
            let mut updates = std::collections::BTreeMap::new();
            updates.insert(key.clone(), f(0));
            if let Some(rk) = &reason_key {
                updates.insert(rk.clone(), f(1));
            }
            let story = compile(&app.project);
            let target = app.root.join("locales").join(format!("{lang}.toml"));
            let existing = std::fs::read_to_string(&target).ok();
            let (rendered, tr, tot) = storml_ir::merge_locale_entries(&story, &lang, &updates, existing.as_deref());
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::write(&target, rendered) {
                Ok(_) => {
                    app.reload_locales();
                    app.status_msg = format!("Saved [{lang}] `{key}` ({tr}/{tot} translated).");
                }
                Err(e) => app.status_msg = format!("Cannot write locales/{lang}.toml: {e}"),
            }
        }
    }
}

fn open_edit_locale_text(app: &mut App) {
    let Some(lang) = app.active_l10n_lang().map(str::to_string) else {
        app.status_msg = "No locale yet — press `N` to add one (e.g. `en`).".into();
        return;
    };
    let Some(sel) = app.selected_stmt_l10n() else {
        app.status_msg = "Select a Dialogue Line or Choice to edit its translation.".into();
        return;
    };
    let cur = app.l10n_translation(&sel.key).unwrap_or("").to_string();
    let mut fields = vec![FormField::new(
        format!("[{lang}] {}  (src: {})", sel.key, sel.source),
        cur,
        SuggestKind::None,
    )];
    if let (Some(rk), Some(rs)) = (&sel.reason_key, &sel.reason_source) {
        let cur_r = app.l10n_translation(rk).unwrap_or("").to_string();
        fields.push(FormField::new(
            format!("[{lang}] Lock reason  (src: {rs})"),
            cur_r,
            SuggestKind::None,
        ));
    }
    app.overlay = Overlay::Form(FormModal {
        title: format!("Edit Locale [{lang}] · {}", sel.key),
        kind: FormKind::EditLocaleText { key: sel.key, reason_key: sel.reason_key },
        fields,
        active: 0,
        suggest_sel: 0,
    });
}

fn insert_stmt(app: &mut App, stmt: Stmt) {
    let at = app.stmt_sel;
    if let Some(stmts) = app.current_stmts_mut() {
        let pos = if stmts.is_empty() { 0 } else { (at + 1).min(stmts.len()) };
        stmts.insert(pos, stmt);
        app.stmt_sel = pos;
        app.dirty = true;
        app.recheck();
        app.status_msg = "Added statement (press `s` to save).".into();
    }
}

fn delete_stmt(app: &mut App) {
    let idx = app.stmt_sel;
    let new_len = match app.current_stmts_mut() {
        Some(stmts) if idx < stmts.len() => {
            stmts.remove(idx);
            stmts.len()
        }
        _ => return,
    };
    if app.stmt_sel > 0 && app.stmt_sel >= new_len {
        app.stmt_sel = new_len - 1;
    }
    app.dirty = true;
    app.recheck();
    app.status_msg = "Deleted statement (press `s` to save).".into();
}

fn move_stmt(app: &mut App, delta: isize) {
    let idx = app.stmt_sel;
    if let Some(stmts) = app.current_stmts_mut() {
        let next = idx as isize + delta;
        if next >= 0 && (next as usize) < stmts.len() {
            stmts.swap(idx, next as usize);
            app.stmt_sel = next as usize;
            app.dirty = true;
        }
    }
}

fn narration(text: &str) -> Stmt {
    Stmt::Line(Line {
        speaker: None,
        attrs: vec![("style".into(), "narration".into())],
        text: parse_inline_segs(text),
        key: None,
        span: Span::default(),
    })
}

fn parse_decorators(raw: &str) -> Vec<Decorator> {
    raw.split_whitespace()
        .map(|s| s.trim_start_matches('@'))
        .filter(|s| !s.is_empty())
        .map(|name| Decorator { name: name.to_string(), args: Vec::new(), span: Span::default() })
        .collect()
}

fn parse_arg_list(raw: &str) -> Vec<Arg> {
    if raw.trim().is_empty() {
        return Vec::new();
    }
    let Ok(toks) = storml_syntax::lexer::lex(raw, 1) else { return Vec::new() };
    let mut p = storml_syntax::ExprParser::new(&toks, 0, 1, raw.chars().count() as u32 + 1);
    p.args().unwrap_or_default()
}

fn parse_inline_segs(text: &str) -> Vec<Seg> {
    let wrapped = format!("# _\n> {text}\n");
    let (doc, diags) = storml_syntax::parse_document(0, &wrapped);
    if diags.is_empty() {
        if let Some(Stmt::Line(l)) = doc.nodes.first().and_then(|n| n.body.first()) {
            return l.text.clone();
        }
    }
    vec![Seg::Text(text.to_string())]
}

fn parse_simple_expr(src: &str) -> Option<Expr> {
    let toks = storml_syntax::lexer::lex(src, 1).ok()?;
    let mut p = storml_syntax::ExprParser::new(&toks, 0, 1, src.chars().count() as u32 + 1);
    let e = p.expr().ok()?;
    p.expect_end().ok()?;
    Some(e)
}

fn append_step_log(log: &mut Vec<String>, step: &StepResult) {
    for r in &step.rolls {
        log.push(format!("[{} DC {}: {:?} + {} = {} -> {:?}]", r.skill_label, r.dc, r.rolls, r.bonus, r.total, r.outcome));
    }
    for l in &step.lines {
        match &l.speaker_name {
            Some(sp) => log.push(format!("{sp}: {}", l.text)),
            None => log.push(format!("  {}", l.text)),
        }
    }
    for ev in &step.events {
        log.push(format!("  ⚡ emit {}", ev.name));
    }
}
