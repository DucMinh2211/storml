//! Pure rendering layer (View in TEA) for `storml-tui` with full Dark / Light theme support.

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line as TLine, Span as TSpan};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;
use storml_syntax::{format_expr, Severity, Stmt};
use storml_vm::Status;

use crate::state::{segs_to_text, target_to_str, App, ConfigTab, Mode, NodeFilter, Overlay, Pane, ADD_MENU_ITEMS};
use crate::theme::{self, Palette};

pub fn draw(f: &mut Frame, app: &App) {
    let p = theme::palette(app.theme);
    let area = f.area();
    // Paint full-screen surface so Light theme renders cleanly even on dark terminals.
    f.render_widget(Block::default().style(p.canvas()), area);

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(8), Constraint::Length(2)])
        .split(area);

    draw_topbar(f, app, &p, root[0]);
    draw_workspace(f, app, &p, root[1]);
    draw_footer(f, app, &p, root[2]);

    match &app.overlay {
        Overlay::None => {}
        Overlay::AddMenu { selected } => draw_add_menu(f, *selected, &p, area),
        Overlay::Config { tab, selected } => draw_config_modal(f, app, *tab, *selected, &p, area),
        Overlay::Help => draw_help_modal(f, &p, area),
        Overlay::ConfirmQuit => draw_confirm_quit(f, &p, area),
        Overlay::Form(form) => draw_form_modal(f, app, form, &p, area),
    }
}

fn draw_topbar(f: &mut Frame, app: &App, p: &Palette, area: Rect) {
    let errs = app.check.diagnostics.iter().filter(|d| d.severity == Severity::Error).count();
    let warns = app.check.diagnostics.iter().filter(|d| d.severity == Severity::Warning).count();
    let mode_lbl = if app.mode == Mode::Playtest { " PLAYTEST " } else { " EDITOR " };
    let breadcrumb = match app.current_file_rel() {
        Some(file) if !app.scope_breadcrumb().is_empty() => format!(" {file} › {} ", app.scope_breadcrumb()),
        _ => format!(" {} ", app.root.display()),
    };
    let diag_color = if errs > 0 { p.err } else if warns > 0 { p.warn } else { p.ok };
    let mut spans = vec![
        TSpan::styled(" StorML ", p.brand_badge()),
        TSpan::styled(mode_lbl, p.mode_badge(app.mode == Mode::Playtest)),
        TSpan::styled(breadcrumb, p.bar()),
        TSpan::styled(format!("│ {}/{} nodes ", app.visible.len(), app.all_nodes.len()), p.bar_fg(p.subtle)),
        TSpan::styled(format!("│ {errs}E {warns}W "), p.bar_fg(diag_color).add_modifier(Modifier::BOLD)),
        TSpan::styled(
            format!("│ {} │ {} ", if app.word_wrap { "wrap" } else { "nowrap" }, app.theme.label()),
            p.bar_fg(p.muted),
        ),
    ];
    if app.dirty {
        spans.push(TSpan::styled("● UNSAVED ", p.bar_fg(p.warn).add_modifier(Modifier::BOLD)));
    }
    f.render_widget(Paragraph::new(TLine::from(spans)).style(p.bar()), area);
}

fn draw_workspace(f: &mut Frame, app: &App, p: &Palette, area: Rect) {
    if area.width >= 100 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(26), Constraint::Percentage(48), Constraint::Percentage(26)])
            .split(area);
        draw_nodes_pane(f, app, p, cols[0]);
        draw_center_pane(f, app, p, cols[1]);
        draw_side_pane(f, app, p, cols[2]);
    } else {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(32), Constraint::Percentage(68)])
            .split(area);
        draw_nodes_pane(f, app, p, cols[0]);
        if app.pane == Pane::Side {
            draw_side_pane(f, app, p, cols[1]);
        } else {
            draw_center_pane(f, app, p, cols[1]);
        }
    }
}

fn draw_nodes_pane(f: &mut Frame, app: &App, p: &Palette, area: Rect) {
    let focused = app.mode == Mode::Editor && app.pane == Pane::Nodes;
    let items: Vec<ListItem> = app
        .visible
        .iter()
        .map(|&idx| {
            let n = &app.all_nodes[idx];
            let short = n.full_name.rsplit('.').next().unwrap_or(&n.full_name);
            let mut spans = vec![TSpan::styled(
                if n.is_sub { "  ## " } else { "# " },
                Style::default().fg(if n.is_sub { p.muted } else { p.accent }),
            )];
            spans.push(TSpan::styled(short, Style::default().fg(p.text)));
            if !n.tag.is_empty() {
                let c = if n.is_push {
                    p.accent_play
                } else if n.is_entry {
                    p.ok
                } else {
                    p.accent_alt
                };
                spans.push(TSpan::styled(format!(" [{}]", n.tag), Style::default().fg(c)));
            }
            if n.has_issue {
                spans.push(TSpan::styled(" !", p.badge(p.warn)));
            }
            ListItem::new(TLine::from(spans))
        })
        .collect();

    let pos = if app.visible.is_empty() {
        "0/0".to_string()
    } else {
        format!("{}/{}", app.node_sel + 1, app.visible.len())
    };
    let filter_tag = if app.filter == NodeFilter::All {
        String::new()
    } else {
        format!(" [{}]", app.filter.label())
    };
    let title = format!(" Nodes{filter_tag} ({pos}) ");
    let border_color = if app.searching { p.warn } else { p.accent };
    let mut state = ListState::default().with_selected((!items.is_empty()).then_some(app.node_sel));
    let list = List::new(items)
        .style(p.canvas())
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(p.border(focused || app.searching, border_color))
                .style(p.canvas()),
        )
        .highlight_style(p.selected(focused));
    f.render_stateful_widget(list, area, &mut state);
}

fn draw_center_pane(f: &mut Frame, app: &App, p: &Palette, area: Rect) {
    if app.mode == Mode::Playtest {
        draw_playtest_pane(f, app, p, area);
        return;
    }
    let (stmts_area, l10n_area) = if app.l10n_open && area.height >= 14 {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(6), Constraint::Length(8)])
            .split(area);
        (chunks[0], Some(chunks[1]))
    } else {
        (area, None)
    };
    let focused = app.pane == Pane::Stmts;
    let wrap_w = stmts_area.width.saturating_sub(4).max(16) as usize;
    let (title, items) = if app.in_branch_picker() {
        let branches = app.current_branch_labels();
        let items: Vec<ListItem> = branches
            .iter()
            .map(|(lbl, cnt)| {
                ListItem::new(TLine::from(vec![
                    TSpan::styled("▶ ", p.badge(p.accent_play)),
                    TSpan::styled(lbl.clone(), Style::default().fg(p.text).add_modifier(Modifier::BOLD)),
                    TSpan::styled(format!("  ({cnt} stmt{})", if *cnt == 1 { "" } else { "s" }), Style::default().fg(p.muted)),
                ]))
            })
            .collect();
        (format!(" {} (Enter: open, Backspace: up) ", app.scope_breadcrumb()), items)
    } else if let Some(stmts) = app.current_stmts() {
        let pos = if stmts.is_empty() {
            "empty".to_string()
        } else {
            format!("{}/{}", app.stmt_sel + 1, stmts.len())
        };
        let back_hint = if app.scope.is_empty() { "" } else { " · Backspace: up" };
        let title = format!(" {} ({pos}{back_hint}) ", app.scope_breadcrumb());
        let items: Vec<ListItem> = stmts
            .iter()
            .map(|s| render_stmt_item(s, p, app.word_wrap, wrap_w))
            .collect();
        (title, items)
    } else {
        (" Statements ".into(), Vec::new())
    };
    let mut state = ListState::default().with_selected((!items.is_empty()).then_some(app.stmt_sel));
    let list = List::new(items)
        .style(p.canvas())
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(p.border(focused, p.accent))
                .style(p.canvas()),
        )
        .highlight_style(p.selected(focused));
    f.render_stateful_widget(list, stmts_area, &mut state);

    if let Some(la) = l10n_area {
        draw_l10n_panel(f, app, p, la);
    }
}

fn draw_l10n_panel(f: &mut Frame, app: &App, p: &Palette, area: Rect) {
    let mut lines: Vec<TLine> = Vec::new();
    // Row 1: Language selector strip
    let mut lang_spans = vec![TSpan::styled(" Lang: ", Style::default().fg(p.subtle))];
    if app.l10n_locales.is_empty() {
        lang_spans.push(TSpan::styled("(none — press N to add)", Style::default().fg(p.warn)));
    } else {
        for (i, code) in app.l10n_locales.iter().enumerate() {
            let active = i == app.l10n_lang_idx;
            let st = if active {
                Style::default().bg(p.accent).fg(p.brand_fg).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(p.muted)
            };
            lang_spans.push(TSpan::styled(format!(" {code} "), st));
            lang_spans.push(TSpan::raw(" "));
        }
        lang_spans.push(TSpan::styled("  [/]: switch · N: +lang", Style::default().fg(p.muted)));
    }
    lines.push(TLine::from(lang_spans));

    // Row 2-4: Current statement's key, source, and translation
    if let Some(sel) = app.selected_stmt_l10n() {
        lines.push(TLine::from(vec![
            TSpan::styled(format!(" Key:  {}  ", sel.key), Style::default().fg(p.accent_alt)),
            TSpan::styled(format!("Src: {}", sel.source), Style::default().fg(p.subtle)),
        ]));
        let tr = app.l10n_translation(&sel.key);
        let (tr_text, tr_style) = match tr {
            Some(t) if !t.is_empty() => (t.to_string(), Style::default().fg(p.ok).add_modifier(Modifier::BOLD)),
            _ => ("(untranslated — press T to edit)".to_string(), Style::default().fg(p.warn)),
        };
        lines.push(TLine::from(vec![
            TSpan::styled(" Text: ", Style::default().fg(p.subtle)),
            TSpan::styled(tr_text, tr_style),
        ]));
        if let Some(rk) = &sel.reason_key {
            let r_tr = app.l10n_translation(rk).unwrap_or("(untranslated)");
            lines.push(TLine::from(vec![
                TSpan::styled(" Lock: ", Style::default().fg(p.subtle)),
                TSpan::styled(r_tr, Style::default().fg(p.text)),
            ]));
        }
    } else {
        lines.push(TLine::styled(
            " Select a Dialogue Line or Choice above to view/edit its locale text.",
            Style::default().fg(p.muted),
        ));
    }

    let lang_badge = app.active_l10n_lang().unwrap_or("none");
    let title = format!(" Locale [{lang_badge}] (T: edit · [/]: lang · N: +lang · L: hide) ");
    let widget = Paragraph::new(lines)
        .style(p.canvas())
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(p.accent_alt))
                .style(p.canvas()),
        );
    f.render_widget(widget, area);
}

fn draw_playtest_pane(f: &mut Frame, app: &App, p: &Palette, area: Rect) {
    let visible_lines = area.height.saturating_sub(4) as usize;
    let mut lines: Vec<TLine> = app
        .play_log
        .iter()
        .rev()
        .take(visible_lines.max(6))
        .rev()
        .map(|s| {
            if s.starts_with('[') {
                TLine::styled(s.as_str(), Style::default().fg(p.accent_play))
            } else if s.trim_start().starts_with('⚡') {
                TLine::styled(s.as_str(), Style::default().fg(p.warn))
            } else {
                TLine::styled(s.as_str(), Style::default().fg(p.text))
            }
        })
        .collect();

    if let Some(st) = &app.last_step {
        if !st.choices.is_empty() {
            lines.push(TLine::raw(""));
            for c in &st.choices {
                let style = if c.enabled {
                    Style::default().fg(p.warn).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(p.muted)
                };
                let lock = c.lock_reason.as_deref().map(|r| format!(" [LOCKED: {r}]")).unwrap_or_default();
                lines.push(TLine::styled(format!("  {}. {}{lock}", c.index + 1, c.text), style));
            }
        } else if st.status == Status::Ended {
            lines.push(TLine::raw(""));
            lines.push(TLine::styled(
                "  — Dialogue ended (R: restart · u: undo · Esc: editor) —",
                Style::default().fg(p.muted),
            ));
        }
    }
    let widget = Paragraph::new(lines)
        .style(p.canvas())
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(" Playtest ")
                .borders(Borders::ALL)
                .border_style(p.border(true, p.accent_play))
                .style(p.canvas()),
        );
    f.render_widget(widget, area);
}

fn draw_side_pane(f: &mut Frame, app: &App, p: &Palette, area: Rect) {
    let focused = app.mode == Mode::Editor && app.pane == Pane::Side;
    if app.mode == Mode::Playtest {
        let mut lines = Vec::new();
        if let Some(sess) = &app.session {
            for (k, v) in &sess.state {
                lines.push(TLine::from(vec![
                    TSpan::styled(format!("{k} "), Style::default().fg(p.subtle)),
                    TSpan::styled(format!("= {v}"), Style::default().fg(p.text)),
                ]));
            }
            for (k, v) in &sess.game {
                lines.push(TLine::from(vec![
                    TSpan::styled(format!("game.{k} "), Style::default().fg(p.accent)),
                    TSpan::styled(format!("= {v}"), Style::default().fg(p.text)),
                ]));
            }
        }
        let widget = Paragraph::new(lines)
            .style(p.canvas())
            .scroll((app.side_scroll, 0))
            .wrap(Wrap { trim: true })
            .block(
                Block::default()
                    .title(" Live State ")
                    .borders(Borders::ALL)
                    .border_style(p.border(false, p.accent))
                    .style(p.canvas()),
            );
        f.render_widget(widget, area);
        return;
    }

    let lines: Vec<TLine> = if app.check.diagnostics.is_empty() {
        vec![TLine::styled("✓ No issues found.", Style::default().fg(p.ok))]
    } else {
        app.check
            .diagnostics
            .iter()
            .map(|d| {
                let c = match d.severity {
                    Severity::Error => p.err,
                    Severity::Warning => p.warn,
                    Severity::Info => p.accent,
                };
                let file = app.project.file_name(d.span.file);
                TLine::from(vec![
                    TSpan::styled(format!("[{}] ", d.code), p.badge(c)),
                    TSpan::styled(format!("{file}:{} ", d.span.line), Style::default().fg(p.muted)),
                    TSpan::styled(d.message.as_str(), Style::default().fg(p.text)),
                ])
            })
            .collect()
    };
    let title = format!(" Diagnostics ({}) ", app.check.diagnostics.len());
    let widget = Paragraph::new(lines)
        .style(p.canvas())
        .scroll((app.side_scroll, 0))
        .wrap(Wrap { trim: true })
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(p.border(focused, p.accent))
                .style(p.canvas()),
        );
    f.render_widget(widget, area);
}

fn draw_footer(f: &mut Frame, app: &App, p: &Palette, area: Rect) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    if app.searching {
        let (before, cur, after) = app.search.split_at_cursor();
        let line = TLine::from(vec![
            TSpan::styled(" / ", Style::default().bg(p.warn).fg(p.brand_fg).add_modifier(Modifier::BOLD)),
            TSpan::raw(" "),
            TSpan::styled(before, Style::default().fg(p.text)),
            TSpan::styled(cur, Style::default().bg(p.text).fg(p.bar_bg)),
            TSpan::styled(after, Style::default().fg(p.text)),
            TSpan::styled(format!("   ({} matches)", app.visible.len()), Style::default().fg(p.muted)),
        ]);
        f.render_widget(Paragraph::new(line).style(p.canvas()), rows[0]);
    } else {
        let line = TLine::from(vec![
            TSpan::styled(" › ", Style::default().fg(p.accent).add_modifier(Modifier::BOLD)),
            TSpan::styled(app.status_msg.as_str(), Style::default().fg(p.subtle)),
        ]);
        f.render_widget(Paragraph::new(line).style(p.canvas()), rows[0]);
    }

    let pairs: &[(&str, &str)] = if app.searching {
        &[("Enter", "Apply"), ("Esc", "Clear"), ("←/→", "Cursor"), ("Ctrl+U", "Clear line")]
    } else if matches!(app.overlay, Overlay::AddMenu { .. }) {
        &[("j/k", "Select"), ("Enter / key", "Add"), ("Esc", "Cancel")]
    } else if matches!(app.overlay, Overlay::Config { .. }) {
        &[("Tab/h/l/1-6", "Section"), ("j/k", "Select"), ("a", "+Add"), ("e/Enter", "Edit"), ("d", "Del"), ("Esc", "Close")]
    } else if matches!(app.overlay, Overlay::Form(_)) {
        &[("Tab/↑↓", "Field"), ("Ctrl+N/P", "Suggest"), ("Ctrl+Y/Space", "Accept"), ("Enter", "Confirm"), ("Esc", "Cancel")]
    } else if app.mode == Mode::Playtest {
        &[("1-9", "Choose"), ("s", "Set var"), ("r", "Re-run"), ("R", "Reset"), ("u", "Undo"), ("f", "Roll 20"), ("Esc", "Editor")]
    } else if app.l10n_open {
        &[
            ("L", "Hide Locale"),
            ("[/]", "Lang"),
            ("T", "Edit Locale"),
            ("N", "+Lang"),
            ("j/k", "Move"),
            ("e", "Edit Src"),
            ("s", "Save"),
            ("p", "Play"),
            ("?", "Help"),
            ("q", "Quit"),
        ]
    } else {
        &[
            ("h/l", "Pane"),
            ("j/k", "Move"),
            ("a", "Add…"),
            ("e", "Edit"),
            ("L", "Locale"),
            ("C", "Config"),
            ("d", "Del"),
            ("/", "Search"),
            ("F", "Filter"),
            ("w", "Wrap"),
            ("t", "Theme"),
            ("s", "Save"),
            ("p", "Play"),
            ("?", "Help"),
            ("q", "Quit"),
        ]
    };
    let mut spans = vec![TSpan::styled(" ", p.bar())];
    for (k, desc) in pairs {
        spans.push(TSpan::styled(*k, p.keycap()));
        spans.push(TSpan::styled(format!(" {desc}  "), p.hint_text()));
    }
    f.render_widget(Paragraph::new(TLine::from(spans)).style(p.bar()), rows[1]);
}

fn draw_config_modal(f: &mut Frame, app: &App, tab: ConfigTab, selected: usize, p: &Palette, area: Rect) {
    let rect = centered_rect(76, 68, area);
    f.render_widget(Clear, rect);
    let inner = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(6)])
        .split(rect);

    // Tab strip (`[1] Characters  [2] Skills  [3] State  [4] Game  [5] Events  [6] Project`)
    let mut tab_spans = vec![TSpan::raw(" ")];
    for (i, t) in ConfigTab::ALL.iter().enumerate() {
        let active = *t == tab;
        let st = if active {
            Style::default().bg(p.accent).fg(p.brand_fg).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(p.subtle)
        };
        tab_spans.push(TSpan::styled(format!(" {} {} ", i + 1, t.label()), st));
        tab_spans.push(TSpan::raw(" "));
    }
    let header = Paragraph::new(TLine::from(tab_spans))
        .style(p.canvas())
        .block(
            Block::default()
                .title(" storml.toml Config Manager (Tab/h/l/1-6: switch · a: +Add · e: Edit · d: Del · Esc: Close) ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(p.accent))
                .style(p.canvas()),
        );
    f.render_widget(header, inner[0]);

    let m = &app.project.manifest;
    let items: Vec<ListItem> = match tab {
        ConfigTab::Characters => m
            .characters
            .iter()
            .map(|(id, ch)| {
                let role = ch.role.as_deref().map(|r| format!("  · {r}")).unwrap_or_default();
                ListItem::new(TLine::from(vec![
                    TSpan::styled(format!(" {id:<14}"), p.badge(p.accent)),
                    TSpan::styled(ch.name.clone(), Style::default().fg(p.text).add_modifier(Modifier::BOLD)),
                    TSpan::styled(role, Style::default().fg(p.subtle)),
                ]))
            })
            .collect(),
        ConfigTab::Skills => m
            .skills
            .iter()
            .map(|(id, sk)| {
                let st = sk.stat.as_deref().map(|s| format!("  (base_stat: {s})")).unwrap_or_default();
                ListItem::new(TLine::from(vec![
                    TSpan::styled(format!(" {id:<16}"), p.badge(p.accent)),
                    TSpan::styled(sk.label.clone(), Style::default().fg(p.text)),
                    TSpan::styled(st, Style::default().fg(p.subtle)),
                ]))
            })
            .collect(),
        ConfigTab::State => m
            .state
            .iter()
            .map(|(k, v)| {
                ListItem::new(TLine::from(vec![
                    TSpan::styled(format!(" {k:<26}"), p.badge(p.accent_alt)),
                    TSpan::styled(format!("= {v}"), Style::default().fg(p.text)),
                    TSpan::styled(format!("  ({})", v.type_name()), Style::default().fg(p.muted)),
                ]))
            })
            .collect(),
        ConfigTab::Game => m
            .game
            .iter()
            .map(|(k, gv)| {
                ListItem::new(TLine::from(vec![
                    TSpan::styled(format!(" game.{k:<20}"), p.badge(p.accent)),
                    TSpan::styled(format!(": {}  (mock: {})", gv.ty, gv.mock), Style::default().fg(p.text)),
                ]))
            })
            .collect(),
        ConfigTab::Events => m
            .events
            .iter()
            .map(|(k, fields)| {
                let sig = fields.iter().map(|(a, t)| format!("{a}: {t}")).collect::<Vec<_>>().join(", ");
                ListItem::new(TLine::from(vec![
                    TSpan::styled(format!(" {k:<20}"), p.badge(p.warn)),
                    TSpan::styled(format!("({sig})"), Style::default().fg(p.subtle)),
                ]))
            })
            .collect(),
        ConfigTab::Project => vec![ListItem::new(vec![
            TLine::from(vec![TSpan::styled(" Name:         ", p.badge(p.accent)), TSpan::styled(m.name.clone(), Style::default().fg(p.text))]),
            TLine::from(vec![TSpan::styled(" Entry Node:   ", p.badge(p.accent)), TSpan::styled(m.entry.clone().unwrap_or_else(|| "(first node)".into()), Style::default().fg(p.text))]),
            TLine::from(vec![TSpan::styled(" Locale:       ", p.badge(p.accent)), TSpan::styled(m.locale.clone().unwrap_or_else(|| "en".into()), Style::default().fg(p.text))]),
            TLine::from(vec![TSpan::styled(" Strict Mode:  ", p.badge(p.accent)), TSpan::styled(m.strict.to_string(), Style::default().fg(p.text))]),
            TLine::from(vec![TSpan::styled(" Dice Rule:    ", p.badge(p.accent)), TSpan::styled(format!("{}d{} (crit {} / {})", m.dice_count, m.dice_sides, m.crit_success, m.crit_failure), Style::default().fg(p.text))]),
            TLine::from(vec![TSpan::styled(" Lock Display: ", p.badge(p.accent)), TSpan::styled(m.lock_display.clone(), Style::default().fg(p.text))]),
            TLine::styled("   (Press `e` or `Enter` to edit Project & Rules)", Style::default().fg(p.muted)),
        ])],
    };

    let empty = items.is_empty();
    let display = if empty {
        vec![ListItem::new(TLine::styled("  (Empty — press `a` to add an entry)", Style::default().fg(p.muted)))]
    } else {
        items
    };
    let mut state = ListState::default().with_selected((!empty).then(|| selected.min(display.len() - 1)));
    let list = List::new(display)
        .style(p.canvas())
        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(p.accent)).style(p.canvas()))
        .highlight_style(p.selected(true));
    f.render_stateful_widget(list, inner[1], &mut state);
}

fn draw_add_menu(f: &mut Frame, selected: usize, p: &Palette, area: Rect) {
    let rect = centered_rect(64, 58, area);
    f.render_widget(Clear, rect);
    let items: Vec<ListItem> = ADD_MENU_ITEMS
        .iter()
        .map(|(key, name, desc, _)| {
            ListItem::new(TLine::from(vec![
                TSpan::styled(format!(" [{key}] "), p.badge(p.accent)),
                TSpan::styled(format!("{name:<19}"), Style::default().fg(p.text).add_modifier(Modifier::BOLD)),
                TSpan::styled(*desc, Style::default().fg(p.subtle)),
            ]))
        })
        .collect();
    let mut state = ListState::default().with_selected(Some(selected));
    let list = List::new(items)
        .style(p.canvas())
        .block(
            Block::default()
                .title(" Add… (press key or j/k + Enter, Esc to cancel) ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(p.accent))
                .style(p.canvas()),
        )
        .highlight_style(p.selected(true));
    f.render_stateful_widget(list, rect, &mut state);
}

fn draw_form_modal(f: &mut Frame, app: &App, form: &crate::state::FormModal, p: &Palette, area: Rect) {
    let rect = centered_rect(72, 68, area);
    f.render_widget(Clear, rect);
    let mut lines = Vec::new();
    for (i, field) in form.fields.iter().enumerate() {
        let active = i == form.active;
        let lbl_style = if active {
            Style::default().fg(p.warn).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(p.subtle)
        };
        lines.push(TLine::styled(format!(" {}:", field.label), lbl_style));
        if active {
            let (before, cur, after) = field.input.split_at_cursor();
            lines.push(TLine::from(vec![
                TSpan::raw("   "),
                TSpan::styled(before, Style::default().fg(p.text)),
                TSpan::styled(cur, Style::default().bg(p.warn).fg(p.brand_fg)),
                TSpan::styled(after, Style::default().fg(p.text)),
            ]));
        } else {
            lines.push(TLine::styled(format!("   {}", field.input.value), Style::default().fg(p.subtle)));
        }
        lines.push(TLine::raw(""));
    }

    // Context-aware suggestions (same symbol index as storml-lsp)
    let active_field = &form.fields[form.active];
    let sugs = app.suggestions_for(active_field.suggest, &active_field.input.value);
    if !sugs.is_empty() {
        lines.push(TLine::styled(
            " ── Suggestions (Ctrl+N/P select · Ctrl+Space / Ctrl+Y accept) ──",
            Style::default().fg(p.accent).add_modifier(Modifier::BOLD),
        ));
        let sel = form.suggest_sel.min(sugs.len() - 1);
        for (idx, (label, detail)) in sugs.iter().take(6).enumerate() {
            let is_sel = idx == sel;
            let row_style = if is_sel { p.selected(true) } else { Style::default().fg(p.text) };
            let marker = if is_sel { " ▸ " } else { "   " };
            let detail_txt = if detail.is_empty() { String::new() } else { format!("  — {detail}") };
            lines.push(TLine::from(vec![
                TSpan::styled(format!("{marker}{label}"), row_style),
                TSpan::styled(detail_txt, if is_sel { row_style } else { Style::default().fg(p.muted) }),
            ]));
        }
    }

    let popup = Paragraph::new(lines)
        .style(p.canvas())
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(format!(" {} ", form.title))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(p.warn))
                .style(p.canvas()),
        );
    f.render_widget(popup, rect);
}

fn draw_help_modal(f: &mut Frame, p: &Palette, area: Rect) {
    let rect = centered_rect(68, 74, area);
    f.render_widget(Clear, rect);
    let sections: &[(&str, &[(&str, &str)])] = &[
        (
            "Navigation",
            &[
                ("h / l  or  Tab / Shift+Tab", "Switch pane (Nodes ↔ Statements ↔ Diagnostics)"),
                ("j / k  or  ↑ / ↓", "Move selection / scroll side pane"),
                ("g / G  or  Home / End", "Jump to top / bottom"),
                ("Ctrl+d / Ctrl+u  or  PgDn / PgUp", "Half-page scroll"),
            ],
        ),
        (
            "Authoring (Full Editor — Zero Syntax)",
            &[
                ("a", "Open Add… menu (l: Line, c: Choice, d: Divert, s: #set, e: #emit, i: #if, r: #roll, p: #passive, n: Node)"),
                ("Enter / Backspace", "Drill into #if/#roll/#passive/#interject/#select / step up"),
                ("e  (or E on node)", "Edit statement (or condition) / Edit node ID & decorators"),
                ("C  (Shift+C)", "storml.toml Config Manager (Characters, Skills, State, Game, Events, Project)"),
                ("L  (Shift+L)", "Toggle bottom Locale panel (`[`/`]` lang, `T` edit translation, `N` +lang)"),
                ("d / D", "Delete statement / Delete current node"),
                ("J / K  (Shift)", "Move selected statement down / up"),
                ("s / B", "Save .storml files / Build story.ir.json"),
            ],
        ),
        (
            "Search, View & Playtest",
            &[
                ("/  and  F", "Live search across nodes & text / cycle node filter"),
                ("w  and  t", "Toggle word wrap / toggle Dark & Light theme"),
                ("p", "Playtest current node (1-9 choose, u undo, f roll 20, R restart)"),
                ("q  /  ?", "Quit (asks if unsaved) / toggle this help"),
            ],
        ),
    ];
    let mut lines = Vec::new();
    for (title, rows) in sections {
        lines.push(TLine::styled(format!(" {title}"), Style::default().fg(p.accent).add_modifier(Modifier::BOLD)));
        for (k, d) in *rows {
            lines.push(TLine::from(vec![
                TSpan::styled(format!("   {k:<32}"), Style::default().fg(p.warn)),
                TSpan::styled(*d, Style::default().fg(p.text)),
            ]));
        }
        lines.push(TLine::raw(""));
    }
    let popup = Paragraph::new(lines)
        .style(p.canvas())
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(" StorML TUI Keymap (Esc / ? to close) ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(p.accent))
                .style(p.canvas()),
        );
    f.render_widget(popup, rect);
}

fn draw_confirm_quit(f: &mut Frame, p: &Palette, area: Rect) {
    let rect = centered_rect(50, 26, area);
    f.render_widget(Clear, rect);
    let lines = vec![
        TLine::raw(""),
        TLine::styled("  You have unsaved changes.", Style::default().fg(p.warn).add_modifier(Modifier::BOLD)),
        TLine::raw(""),
        TLine::from(vec![
            TSpan::raw("  "),
            TSpan::styled("[s]", p.badge(p.accent)),
            TSpan::styled(" Save & Quit    ", Style::default().fg(p.text)),
            TSpan::styled("[d]", p.badge(p.err)),
            TSpan::styled(" Discard & Quit    ", Style::default().fg(p.text)),
            TSpan::styled("[Esc]", p.badge(p.accent)),
            TSpan::styled(" Cancel", Style::default().fg(p.text)),
        ]),
    ];
    let popup = Paragraph::new(lines).style(p.canvas()).block(
        Block::default()
            .title(" Unsaved Changes ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(p.warn))
            .style(p.canvas()),
    );
    f.render_widget(popup, rect);
}

fn render_stmt_item(s: &Stmt, p: &Palette, wrap: bool, width: usize) -> ListItem<'static> {
    let (tag, tag_color, body) = match s {
        Stmt::Line(l) => {
            let txt = segs_to_text(&l.text);
            match &l.speaker {
                Some(sp) => ("[LINE]".to_string(), p.accent, format!("{sp}: {txt}")),
                None => ("[NARR]".to_string(), p.subtle, txt),
            }
        }
        Stmt::Choice(c) => {
            let mk = if c.sticky { "*" } else { "+" };
            let txt = segs_to_text(&c.text);
            let dst = c.divert.as_ref().map(|d| format!(" -> {}", target_to_str(&d.target))).unwrap_or_default();
            (format!("[CHOICE {mk}]"), p.ok, format!("{txt}{dst}"))
        }
        Stmt::Divert(d) => (
            "[DIVERT]".into(),
            p.accent_play,
            format!("{} {}", if d.call { "=>" } else { "->" }, target_to_str(&d.target)),
        ),
        Stmt::If(i) => ("[IF]".into(), p.accent_alt, format!("{} branch(es)", i.branches.len())),
        Stmt::Set(set) => {
            let mut val = String::new();
            format_expr(&set.value, &mut val);
            ("[SET]".into(), p.accent_alt, format!("{} = {val}", set.path))
        }
        Stmt::Emit(em) => ("[EMIT]".into(), p.warn, format!("{}(...)", em.name)),
        Stmt::Roll(r) => ("[ROLL]".into(), p.err, format!("{} ({} outcomes)", r.skill, r.branches.len())),
        Stmt::Passive(p_stmt) => ("[PASSIVE]".into(), p.accent_play, p_stmt.skill.clone()),
        Stmt::Interject(ij) => ("[INTERJECT]".into(), p.accent_alt, format!("{} cases", ij.cases.len())),
        Stmt::Select(sel) => ("[SELECT]".into(), p.accent_alt, format!("{:?} ({} cases)", sel.mode, sel.cases.len())),
    };

    if !wrap {
        return ListItem::new(TLine::from(vec![
            TSpan::styled(format!("{tag} "), p.badge(tag_color)),
            TSpan::styled(body, Style::default().fg(p.text)),
        ]));
    }

    let first_w = width.saturating_sub(tag.chars().count() + 1).max(12);
    let wrapped = wrap_text(&body, first_w);
    let mut tlines = Vec::with_capacity(wrapped.len());
    for (i, seg) in wrapped.into_iter().enumerate() {
        if i == 0 {
            tlines.push(TLine::from(vec![
                TSpan::styled(format!("{tag} "), p.badge(tag_color)),
                TSpan::styled(seg, Style::default().fg(p.text)),
            ]));
        } else {
            tlines.push(TLine::styled(seg, Style::default().fg(p.text)));
        }
    }
    ListItem::new(tlines)
}

pub fn wrap_text(s: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(12);
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0usize;

    for word in s.split_whitespace() {
        let wlen = word.chars().count();
        let need = if cur.is_empty() { wlen } else { wlen + 1 };
        if !cur.is_empty() && cur_len + need > limit {
            lines.push(cur);
            cur = format!("  {word}");
            cur_len = 2 + wlen;
        } else {
            if !cur.is_empty() {
                cur.push(' ');
                cur_len += 1;
            }
            cur.push_str(word);
            cur_len += wlen;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

fn centered_rect(pct_x: u16, pct_y: u16, r: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - pct_y) / 2),
            Constraint::Percentage(pct_y),
            Constraint::Percentage((100 - pct_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - pct_x) / 2),
            Constraint::Percentage(pct_x),
            Constraint::Percentage((100 - pct_x) / 2),
        ])
        .split(vert[1])[1]
}
