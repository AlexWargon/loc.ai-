//! How the text mode looks: colour themes, the three layouts and the tabs,
//! and the user's choice of them, kept in `tui.json` next to the chats.

use crate::i18n::tr;
use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The colours of one theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Palette {
    pub bg: Color,
    /// Bars, popups and the selected tab.
    pub panel: Color,
    pub fg: Color,
    pub muted: Color,
    /// Rules and box borders.
    pub line: Color,
    pub accent: Color,
    pub orange: Color,
    pub green: Color,
    pub aqua: Color,
    pub red: Color,
    pub select: Color,
}

/// `a` with `share` of `b` in it; the terminal's own colours do not mix.
fn mix(a: Color, b: Color, share: f32) -> Color {
    let (Color::Rgb(r, g, b_), Color::Rgb(r2, g2, b2)) = (a, b) else { return Color::Reset };
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * share).round() as u8;
    Color::Rgb(m(r, r2), m(g, g2), m(b_, b2))
}

impl Palette {
    /// The band under code: between the background and the bars.
    pub fn code_bg(&self) -> Color {
        mix(self.bg, self.panel, 0.55)
    }
    /// The band under a diff's added or removed line.
    pub fn tint(&self, color: Color) -> Color {
        mix(self.bg, color, 0.14)
    }
    /// `base` lit up towards the text's colour by `share`.
    pub fn glow(&self, base: Color, share: f32) -> Color {
        match (base, self.fg) {
            (Color::Rgb(..), Color::Rgb(..)) => mix(base, self.fg, share.clamp(0.0, 1.0)),
            _ if share > 0.5 => self.fg,
            _ => base,
        }
    }
    /// Text on a filled button or badge.
    pub fn ink(&self) -> Color {
        if self.bg == Color::Reset { Color::Black } else { self.bg }
    }

    /// A window theme's colours in the terminal: its raised surface for the
    /// bars, its link colour for code, between its accent and danger
    /// colours for warnings.
    pub fn from_window(theme: crate::theme::Theme) -> Palette {
        let w = theme.palette();
        let c = |c: eframe::egui::Color32| Color::Rgb(c.r(), c.g(), c.b());
        let mid = |a: eframe::egui::Color32, b: eframe::egui::Color32| Color::Rgb(((a.r() as u16 + b.r() as u16) / 2) as u8, ((a.g() as u16 + b.g() as u16) / 2) as u8, ((a.b() as u16 + b.b() as u16) / 2) as u8);
        Palette {
            bg: c(w.bg),
            panel: c(w.surface),
            fg: c(w.text),
            muted: c(w.muted),
            line: c(w.line),
            accent: c(w.accent),
            orange: mid(w.accent, w.danger),
            green: c(w.green),
            aqua: c(w.link),
            red: c(w.danger),
            select: c(w.selection),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum Theme {
    #[default]
    Gruvbox,
    /// The theme chosen in the window's settings, whichever it is.
    Window,
    // The window's own themes, with its colours.
    Strata,
    GraphiteGold,
    Gruber,
    Graphite,
    Midnight,
    Nebula,
    Terra,
    Abyss,
    Nord,
    Catppuccin,
    TokyoNight,
    Dracula,
    Everforest,
    Monokai,
    Solarized,
    /// The one light theme.
    GruvboxLight,
    /// The terminal's own colours, for consoles without 24-bit colour.
    Terminal,
}

impl Theme {
    pub const ALL: [Theme; 19] = [
        Theme::Gruvbox,
        Theme::Nord,
        Theme::Window,
        Theme::Strata,
        Theme::GraphiteGold,
        Theme::Gruber,
        Theme::Graphite,
        Theme::Midnight,
        Theme::Nebula,
        Theme::Terra,
        Theme::Abyss,
        Theme::Catppuccin,
        Theme::TokyoNight,
        Theme::Dracula,
        Theme::Everforest,
        Theme::Monokai,
        Theme::Solarized,
        Theme::GruvboxLight,
        Theme::Terminal,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Theme::Gruvbox => "Gruvbox",
            Theme::Window => tr("As in the window"),
            Theme::Nord => "Nord",
            Theme::Catppuccin => "Catppuccin",
            Theme::TokyoNight => "Tokyo Night",
            Theme::Dracula => "Dracula",
            Theme::Everforest => "Everforest",
            Theme::Monokai => "Monokai",
            Theme::Solarized => "Solarized",
            Theme::GruvboxLight => "Gruvbox Light",
            Theme::Terminal => tr("Terminal colours"),
            other => other.window().map(crate::theme::Theme::label).unwrap_or("?"),
        }
    }
    /// The window's theme this one is.
    pub fn window(self) -> Option<crate::theme::Theme> {
        use crate::theme::Theme as W;
        Some(match self {
            Theme::Strata => W::Strata,
            Theme::GraphiteGold => W::Bench,
            Theme::Gruber => W::Gruber,
            Theme::Graphite => W::Graphite,
            Theme::Midnight => W::Midnight,
            Theme::Nebula => W::Nebula,
            Theme::Terra => W::Terra,
            Theme::Abyss => W::Abyss,
            _ => return None,
        })
    }

    pub fn palette(self) -> Palette {
        let rgb = |r, g, b| Color::Rgb(r, g, b);
        // bg, panel, fg, muted, line, accent, orange, green, aqua, red, select
        let make = |c: [(u8, u8, u8); 11]| {
            let [bg, panel, fg, muted, line, accent, orange, green, aqua, red, select] = c.map(|(r, g, b)| rgb(r, g, b));
            Palette { bg, panel, fg, muted, line, accent, orange, green, aqua, red, select }
        };
        match self {
            Theme::Catppuccin => make([(30, 30, 46), (49, 50, 68), (205, 214, 244), (127, 132, 156), (88, 91, 112), (203, 166, 247), (250, 179, 135), (166, 227, 161), (148, 226, 213), (243, 139, 168), (69, 71, 90)]),
            Theme::TokyoNight => make([(26, 27, 38), (36, 40, 59), (192, 202, 245), (106, 115, 160), (59, 66, 97), (122, 162, 247), (255, 158, 100), (158, 206, 106), (125, 207, 255), (247, 118, 142), (51, 70, 124)]),
            Theme::Dracula => make([(40, 42, 54), (52, 55, 70), (248, 248, 242), (118, 134, 184), (68, 71, 90), (189, 147, 249), (255, 184, 108), (80, 250, 123), (139, 233, 253), (255, 85, 85), (68, 71, 90)]),
            Theme::Everforest => make([(45, 53, 59), (52, 63, 68), (211, 198, 170), (133, 146, 137), (79, 88, 94), (219, 188, 127), (230, 152, 117), (167, 192, 128), (131, 192, 146), (230, 126, 128), (71, 82, 88)]),
            Theme::Monokai => make([(39, 40, 34), (62, 61, 50), (248, 248, 242), (127, 123, 104), (73, 72, 62), (230, 219, 116), (253, 151, 31), (166, 226, 46), (102, 217, 239), (249, 38, 114), (73, 72, 62)]),
            Theme::Solarized => make([(0, 43, 54), (7, 54, 66), (175, 186, 186), (101, 123, 131), (40, 75, 85), (181, 137, 0), (203, 75, 22), (133, 153, 0), (42, 161, 152), (220, 50, 47), (12, 70, 85)]),
            Theme::GruvboxLight => make([(251, 241, 199), (235, 219, 178), (60, 56, 54), (124, 111, 100), (189, 174, 147), (181, 118, 20), (175, 58, 3), (121, 116, 14), (66, 123, 88), (157, 0, 6), (213, 196, 161)]),
            Theme::Gruvbox => Palette {
                bg: rgb(29, 32, 33),
                panel: rgb(50, 48, 47),
                fg: rgb(235, 219, 178),
                muted: rgb(146, 131, 116),
                line: rgb(102, 92, 84),
                accent: rgb(250, 189, 47),
                orange: rgb(254, 128, 25),
                green: rgb(184, 187, 38),
                aqua: rgb(142, 192, 124),
                red: rgb(251, 73, 52),
                select: rgb(80, 73, 69),
            },
            Theme::Nord => Palette {
                bg: rgb(46, 52, 64),
                panel: rgb(59, 66, 82),
                fg: rgb(216, 222, 233),
                muted: rgb(127, 140, 160),
                line: rgb(76, 86, 106),
                accent: rgb(235, 203, 139),
                orange: rgb(208, 135, 112),
                green: rgb(163, 190, 140),
                aqua: rgb(136, 192, 208),
                red: rgb(191, 97, 106),
                select: rgb(67, 76, 94),
            },
            Theme::Terminal => Palette {
                bg: Color::Reset,
                panel: Color::Reset,
                fg: Color::Reset,
                muted: Color::DarkGray,
                line: Color::DarkGray,
                accent: Color::Yellow,
                orange: Color::LightRed,
                green: Color::Green,
                aqua: Color::Cyan,
                red: Color::Red,
                select: Color::DarkGray,
            },
            // The window's themes; "as in the window" here without the
            // window's settings (`TuiApp::palette` has them).
            _ => Palette::from_window(self.window().unwrap_or_default()),
        }
    }
}

/// The three layouts of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum Mode {
    /// The chat over the whole width, nothing else.
    Focus,
    /// The chat with a side panel: agents, changed files, resources, model.
    #[default]
    Workspace,
    /// The agent's trace in detail, resources and context, and the log.
    Developer,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Focus, Mode::Workspace, Mode::Developer];
    pub fn label(self) -> &'static str {
        tr(match self {
            Mode::Focus => "Focus",
            Mode::Workspace => "Workspace",
            Mode::Developer => "Developer",
        })
    }
    pub fn next(self) -> Mode {
        Self::ALL[(Self::ALL.iter().position(|m| *m == self).unwrap_or(0) + 1) % Self::ALL.len()]
    }
}

/// What the main area shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Tab {
    #[default]
    Session,
    Changes,
    Agents,
    System,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Session, Tab::Changes, Tab::Agents, Tab::System];
    pub fn label(self) -> &'static str {
        tr(match self {
            Tab::Session => "Session",
            Tab::Changes => "Changes",
            Tab::Agents => "Agents",
            Tab::System => "System",
        })
    }
    pub fn next(self) -> Tab {
        Self::ALL[(Self::ALL.iter().position(|t| *t == self).unwrap_or(0) + 1) % Self::ALL.len()]
    }
}

/// The font of loc.ai's own console window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum Font {
    /// Has the braille spinner; Windows' usual Consolas does not.
    #[default]
    Cascadia,
    /// The one the console opens with.
    Console,
}

impl Font {
    pub const CASCADIA: &'static str = "Cascadia Mono";
    pub fn label(self) -> &'static str {
        match self {
            Font::Cascadia => Font::CASCADIA,
            Font::Console => tr("the console's own"),
        }
    }
    pub fn other(self) -> Font {
        if self == Font::Cascadia { Font::Console } else { Font::Cascadia }
    }
}

/// The text mode's own settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Prefs {
    pub mode: Mode,
    pub theme: Theme,
    /// Clicks and the wheel go to loc.ai; off, the terminal selects text.
    pub mouse: bool,
    pub font: Font,
    /// The console window rect [x, y, width, height] at the last close;
    /// an old tui.json without the key loads as None.
    #[serde(default)]
    pub rect: Option<[i32; 4]>,
    /// Text scale (Ctrl + wheel); an old tui.json without the key loads
    /// as the default.
    #[serde(default = "default_scale")]
    pub scale: f32,
    /// The console font height at scale 1.0, measured once on an unscaled
    /// console; 0 until then. The scale is applied to this, never to the
    /// font the console happens to start with, so it cannot compound.
    #[serde(default)]
    pub font_base: i32,
}

fn default_scale() -> f32 {
    1.0
}

impl Default for Prefs {
    fn default() -> Self {
        Self { mode: Mode::Workspace, theme: Theme::Gruvbox, mouse: true, font: Font::default(), rect: None, scale: 1.0, font_base: 0 }
    }
}

impl Prefs {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self, path: &Path) {
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text, its dim parts and the accent must stand out from the
    /// background in every theme, the light one included.
    #[test]
    fn every_theme_keeps_its_text_readable() {
        fn luminance(c: Color) -> f64 {
            let Color::Rgb(r, g, b) = c else { return 0.5 };
            let lin = |v: u8| {
                let v = v as f64 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
        }
        let contrast = |a: Color, b: Color| {
            let (x, y) = (luminance(a), luminance(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        };
        let window = crate::theme::Theme::ALL.map(Palette::from_window);
        let ours = Theme::ALL.into_iter().filter(|t| *t != Theme::Terminal).map(|t| (format!("{t:?}"), t.palette()));
        for (theme, p) in ours.chain(window.into_iter().enumerate().map(|(n, p)| (format!("window theme {n}"), p))) {
            assert!(contrast(p.fg, p.bg) >= 7.0, "{theme:?}: text");
            assert!(contrast(p.fg, p.select) >= 4.5, "{theme:?}: selected rows");
            assert!(contrast(p.muted, p.bg) >= 3.0, "{theme:?}: dim text");
            assert!(contrast(p.accent, p.bg) >= 3.0, "{theme:?}: accent");
            assert!(contrast(p.fg, p.panel) >= 4.5, "{theme:?}: bars");
            assert!(contrast(p.fg, p.code_bg()) >= 4.5, "{theme:?}: code");
            assert!(contrast(p.green, p.tint(p.green)) >= 2.5 && contrast(p.red, p.tint(p.red)) >= 2.5, "{theme:?}: diffs");
        }
    }

    #[test]
    fn prefs_round_trip_and_a_broken_file_gives_the_defaults() {
        let dir = std::env::temp_dir().join(format!("locai-tui-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tui.json");
        let prefs = Prefs { mode: Mode::Developer, theme: Theme::Nord, mouse: false, font: Font::Console, rect: Some([10, 20, 120, 40]), scale: 1.2, font_base: 16 };
        prefs.save(&path);
        assert_eq!(Prefs::load(&path), prefs);
        assert_eq!(Prefs::load(&path).rect, Some([10, 20, 120, 40]), "the window rect survives a save/load round-trip");
        std::fs::write(&path, "{ broken").unwrap();
        assert_eq!(Prefs::load(&path), Prefs::default());
        assert_eq!(Prefs::default().rect, None);
        std::fs::write(&path, r#"{"theme":"Terminal","mouse":false}"#).unwrap();
        assert_eq!(Prefs::load(&path).rect, None, "an old file without the rect key loads as None");
        std::fs::write(&path, r#"{"theme":"Terminal"}"#).unwrap();
        assert_eq!(Prefs::load(&path).theme, Theme::Terminal, "missing fields keep their defaults");
        assert_eq!(Mode::Developer.next(), Mode::Focus);
        // Every window theme is here, under its own name.
        for w in crate::theme::Theme::ALL {
            assert!(Theme::ALL.iter().any(|t| t.window() == Some(w) || t.label() == w.label() || (w.label().starts_with(t.label()) && t.label().len() > 3)), "{}", w.label());
        }
        for name in ["TokyoNight", "GruvboxLight", "Catppuccin"] {
            std::fs::write(&path, format!(r#"{{"theme":"{name}"}}"#)).unwrap();
            assert_ne!(Prefs::load(&path).theme, Theme::Gruvbox, "{name}");
        }
        assert_eq!(Tab::System.next(), Tab::Session);
    }

    /// The scale (Ctrl + wheel) is kept in tui.json like the rest.
    #[test]
    fn tui_scale_survives_a_save_and_an_old_file_gets_the_default() {
        let dir = std::env::temp_dir().join(format!("locai-tui-scale-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tui.json");
        let prefs = Prefs { scale: 1.35, ..Prefs::default() };
        prefs.save(&path);
        assert_eq!(Prefs::load(&path).scale, 1.35, "a non-default scale survives a save/load round-trip");
        std::fs::write(&path, r#"{"theme":"Terminal","mouse":false}"#).unwrap();
        assert_eq!(Prefs::load(&path).scale, 1.0, "an old file without the scale key loads the default");
        std::fs::remove_file(&path).ok();
        std::fs::remove_dir(&dir).ok();
    }
}
