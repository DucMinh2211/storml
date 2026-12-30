//! Semantic color palettes (`Dark` and `Light`) for `storml-tui`.

use ratatui::style::{Color, Modifier, Style};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeKind {
    Dark,
    Light,
}

impl ThemeKind {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    pub fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("light") {
            Self::Light
        } else {
            Self::Dark
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub accent: Color,
    pub accent_play: Color,
    pub accent_alt: Color,
    pub muted: Color,
    pub text: Color,
    pub subtle: Color,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
    pub surface: Color,
    pub bar_bg: Color,
    pub sel_bg: Color,
    pub sel_fg: Color,
    pub sel_unfocused_bg: Color,
    pub brand_fg: Color,
}

pub fn palette(kind: ThemeKind) -> Palette {
    match kind {
        ThemeKind::Dark => Palette {
            accent: Color::Cyan,
            accent_play: Color::Magenta,
            accent_alt: Color::LightBlue,
            muted: Color::DarkGray,
            text: Color::White,
            subtle: Color::Gray,
            ok: Color::Green,
            warn: Color::Yellow,
            err: Color::Red,
            surface: Color::Reset,
            bar_bg: Color::Rgb(28, 32, 40),
            sel_bg: Color::Rgb(42, 58, 82),
            sel_fg: Color::White,
            sel_unfocused_bg: Color::Rgb(34, 38, 46),
            brand_fg: Color::Black,
        },
        ThemeKind::Light => Palette {
            accent: Color::Rgb(0, 95, 175),
            accent_play: Color::Rgb(142, 36, 170),
            accent_alt: Color::Rgb(25, 118, 210),
            muted: Color::Rgb(130, 138, 150),
            text: Color::Rgb(24, 28, 36),
            subtle: Color::Rgb(82, 90, 102),
            ok: Color::Rgb(18, 128, 64),
            warn: Color::Rgb(176, 98, 0),
            err: Color::Rgb(190, 32, 32),
            surface: Color::Rgb(248, 249, 251),
            bar_bg: Color::Rgb(228, 233, 240),
            sel_bg: Color::Rgb(196, 218, 246),
            sel_fg: Color::Rgb(16, 24, 40),
            sel_unfocused_bg: Color::Rgb(234, 238, 244),
            brand_fg: Color::White,
        },
    }
}

impl Palette {
    pub fn canvas(&self) -> Style {
        Style::default().bg(self.surface).fg(self.text)
    }

    pub fn bar(&self) -> Style {
        Style::default().bg(self.bar_bg).fg(self.text)
    }

    pub fn bar_fg(&self, fg: Color) -> Style {
        Style::default().bg(self.bar_bg).fg(fg)
    }

    pub fn brand_badge(&self) -> Style {
        Style::default().bg(self.accent).fg(self.brand_fg).add_modifier(Modifier::BOLD)
    }

    pub fn mode_badge(&self, playtest: bool) -> Style {
        let bg = if playtest { self.accent_play } else { self.accent_alt };
        Style::default().bg(bg).fg(Color::White).add_modifier(Modifier::BOLD)
    }

    pub fn border(&self, focused: bool, accent: Color) -> Style {
        if focused {
            Style::default().fg(accent)
        } else {
            Style::default().fg(self.muted)
        }
    }

    pub fn selected(&self, focused: bool) -> Style {
        if focused {
            Style::default().bg(self.sel_bg).fg(self.sel_fg).add_modifier(Modifier::BOLD)
        } else {
            Style::default().bg(self.sel_unfocused_bg).fg(self.subtle)
        }
    }

    pub fn keycap(&self) -> Style {
        Style::default().bg(self.bar_bg).fg(self.accent).add_modifier(Modifier::BOLD)
    }

    pub fn hint_text(&self) -> Style {
        Style::default().bg(self.bar_bg).fg(self.subtle)
    }

    pub fn badge(&self, color: Color) -> Style {
        Style::default().fg(color).add_modifier(Modifier::BOLD)
    }
}
