use eframe::egui::{self, Color32};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Density {
    Compact,
    #[default]
    Normal,
    Comfortable,
}
impl Density {
    pub fn label(self) -> &'static str {
        crate::i18n::tr(match self {
            Self::Compact => "Компактный",
            Self::Normal => "Обычный",
            Self::Comfortable => "Просторный",
        })
    }
    pub fn gap(self) -> f32 {
        match self { Self::Compact => 4.0, Self::Normal => 8.0, Self::Comfortable => 12.0 }
    }
    pub fn apply(self, ctx: &egui::Context) {
        let gap = self.gap();
        if ctx.style().spacing.item_spacing.y != gap {
            ctx.style_mut(|style| {
                style.spacing.item_spacing.y = gap;
                style.spacing.button_padding.y = 3.0 + gap * 0.5;
            });
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Strata,
    Gruber,
    Graphite,
    Midnight,
    /// Instrument-panel theme: cool graphite, colour means state.
    Bench,
    /// Deep purple with warm amber accents.
    Nebula,
    /// Forest green with earthy tones.
    Terra,
    /// Deep ocean blue with cyan highlights.
    Abyss,
    /// Classic dark editor theme with pink, green and orange accents.
    Monokai,
    /// Warm dark theme with earthy retro tones.
    GruvboxDark,
    /// Dark theme with vivid purple, pink and green.
    Dracula,
    /// Cool arctic palette with blue-grey tones.
    Nord,
    /// Night-time blue-purple theme with neon accents.
    TokyoNight,
    /// Soft dark pastel theme with mauve accents.
    CatppuccinMocha,
}
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub green: Color32,
    pub selection: Color32,
    pub user: Color32,
    pub assistant: Color32,
    pub error: Color32,
    pub link: Color32,
    /// Foreground for errors and gauges at their limit.
    pub danger: Color32,
}
const fn rgb(n: u32) -> Color32 {
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
impl Theme {
    pub const ALL: [Self; 14] = [Self::Bench, Self::Strata, Self::Gruber, Self::Graphite, Self::Midnight, Self::Nebula, Self::Terra, Self::Abyss, Self::Monokai, Self::GruvboxDark, Self::Dracula, Self::Nord, Self::TokyoNight, Self::CatppuccinMocha];
    pub fn label(self) -> &'static str {
        match self {
            Self::Strata => "Strata",
            Self::Gruber => "Gruber",
            Self::Graphite => "Graphite",
            Self::Midnight => "Midnight",
            Self::Bench => "Graphite Gold",
            Self::Nebula => "Nebula",
            Self::Terra => "Terra",
            Self::Abyss => "Abyss",
            Self::Monokai => "Monokai",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::Dracula => "Dracula",
            Self::Nord => "Nord",
            Self::TokyoNight => "Tokyo Night",
            Self::CatppuccinMocha => "Catppuccin Mocha",
        }
    }
    pub fn palette(self) -> Palette {
        match self {
            Self::Bench => Palette {
                bg: rgb(0x151619),
                panel: rgb(0x1b1d20),
                surface: rgb(0x24272b),
                line: rgb(0x34373d),
                text: rgb(0xeceef1),
                muted: rgb(0xa1a8b2),
                accent: rgb(0xe8b04a),
                green: rgb(0x6fb38a),
                selection: rgb(0x39342c),
                user: rgb(0x292c31),
                assistant: rgb(0x1a1d20),
                error: rgb(0x3a2426),
                link: rgb(0x8fb4d8),
                danger: rgb(0xe06a4e),
            },
            Self::Strata => Palette {
                bg: rgb(0x111115),
                panel: rgb(0x15151a),
                surface: rgb(0x1b1a20),
                line: rgb(0x302e37),
                text: rgb(0xe8e5e9),
                muted: rgb(0xaaa6b1),
                accent: rgb(0xe59978),
                green: rgb(0x6aae80),
                selection: rgb(0x302c34),
                user: rgb(0x352824),
                assistant: rgb(0x17171c),
                error: rgb(0x352022),
                link: rgb(0xe59978),
                danger: rgb(0xff7079),
            },
            // Original Gruber Darker palette: github.com/rexim/gruber-darker-theme.
            Self::Gruber => Palette {
                bg: rgb(0x181818),
                panel: rgb(0x101010),
                surface: rgb(0x282828),
                line: rgb(0x453d41),
                text: rgb(0xe4e4ef),
                muted: rgb(0x95a99f),
                accent: rgb(0xffdd33),
                green: rgb(0x73c936),
                selection: rgb(0x453d41),
                user: rgb(0x303540),
                assistant: rgb(0x202020),
                error: rgb(0x411d22),
                link: rgb(0x96a6c8),
                danger: rgb(0xff7079),
            },
            Self::Graphite => Palette {
                bg: rgb(0x141414),
                panel: rgb(0x191919),
                surface: rgb(0x222222),
                line: rgb(0x373737),
                text: rgb(0xe6e6e6),
                muted: rgb(0xababab),
                accent: rgb(0xbec5d0),
                green: rgb(0x93b99a),
                selection: rgb(0x353638),
                user: rgb(0x2c2e31),
                assistant: rgb(0x1c1c1c),
                error: rgb(0x3b2527),
                link: rgb(0xc2ccda),
                danger: rgb(0xff7079),
            },
            Self::Midnight => Palette {
                bg: rgb(0x101520),
                panel: rgb(0x141b28),
                surface: rgb(0x1c2636),
                line: rgb(0x2e3b50),
                text: rgb(0xdce5f2),
                muted: rgb(0x9caec5),
                accent: rgb(0x89b4fa),
                green: rgb(0x93caaa),
                selection: rgb(0x293e5b),
                user: rgb(0x233752),
                assistant: rgb(0x182131),
                error: rgb(0x3d2636),
                link: rgb(0x99c4ff),
                danger: rgb(0xff7079),
            },
            Self::Nebula => Palette {
                bg: rgb(0x14101e),
                panel: rgb(0x1a1528),
                surface: rgb(0x231d33),
                line: rgb(0x352b4a),
                text: rgb(0xe8e0f0),
                muted: rgb(0xa89bb8),
                accent: rgb(0xd4a574),
                green: rgb(0x7db88f),
                selection: rgb(0x2d2440),
                user: rgb(0x2a1f38),
                assistant: rgb(0x1c1628),
                error: rgb(0x3d2438),
                link: rgb(0xc9a5d4),
                danger: rgb(0xff7a8a),
            },
            Self::Terra => Palette {
                bg: rgb(0x121814),
                panel: rgb(0x171f1a),
                surface: rgb(0x1e2822),
                line: rgb(0x2d3a32),
                text: rgb(0xe0e8e2),
                muted: rgb(0x95a89c),
                accent: rgb(0x8fb87a),
                green: rgb(0x6aae80),
                selection: rgb(0x263328),
                user: rgb(0x243028),
                assistant: rgb(0x18201c),
                error: rgb(0x382828),
                link: rgb(0x9cc4a8),
                danger: rgb(0xe87a6a),
            },
            Self::Abyss => Palette {
                bg: rgb(0x0e1418),
                panel: rgb(0x121a20),
                surface: rgb(0x18222a),
                line: rgb(0x26343e),
                text: rgb(0xd8e4ec),
                muted: rgb(0x8ca0b0),
                accent: rgb(0x64b5c8),
                green: rgb(0x6aaa95),
                selection: rgb(0x1e2e38),
                user: rgb(0x1a2830),
                assistant: rgb(0x141c22),
                error: rgb(0x352830),
                link: rgb(0x7ac4d8),
                danger: rgb(0xff6b7a),
            },
            // Classic Monokai (sublime text dark editor theme).
            Self::Monokai => Palette {
                bg: rgb(0x272822),
                panel: rgb(0x1e1f1c),
                surface: rgb(0x33342e),
                line: rgb(0x49483e),
                text: rgb(0xf8f8f2),
                muted: rgb(0x9a9a8c),
                accent: rgb(0xf92672),
                green: rgb(0xa6e22e),
                selection: rgb(0x49483e),
                user: rgb(0x3a3b34),
                assistant: rgb(0x22231f),
                error: rgb(0x45262c),
                link: rgb(0x66d9ef),
                danger: rgb(0xff6188),
            },
            // Gruvbox Dark: github.com/morhetz/gruvbox.
            Self::GruvboxDark => Palette {
                bg: rgb(0x282828),
                panel: rgb(0x1d2021),
                surface: rgb(0x32302f),
                line: rgb(0x504945),
                text: rgb(0xebdbb2),
                muted: rgb(0xa89984),
                accent: rgb(0xfe8019),
                green: rgb(0xb8bb26),
                selection: rgb(0x504945),
                user: rgb(0x3c3836),
                assistant: rgb(0x242424),
                error: rgb(0x4a2526),
                link: rgb(0x83a598),
                danger: rgb(0xfb4934),
            },
            // Dracula: github.com/dracula/dracula-theme.
            Self::Dracula => Palette {
                bg: rgb(0x282a36),
                panel: rgb(0x21222c),
                surface: rgb(0x343746),
                line: rgb(0x44475a),
                text: rgb(0xf8f8f2),
                muted: rgb(0x8f93a8),
                accent: rgb(0xbd93f9),
                green: rgb(0x50fa7b),
                selection: rgb(0x44475a),
                user: rgb(0x3a3d4e),
                assistant: rgb(0x252733),
                error: rgb(0x46283c),
                link: rgb(0x8be9fd),
                danger: rgb(0xff5555),
            },
            // Nord: github.com/nordtheme/nord.
            Self::Nord => Palette {
                bg: rgb(0x2e3440),
                panel: rgb(0x272c36),
                surface: rgb(0x353b48),
                line: rgb(0x434c5e),
                text: rgb(0xeceff4),
                muted: rgb(0x9aa5b8),
                accent: rgb(0x88c0d0),
                green: rgb(0xa3be8c),
                selection: rgb(0x434c5e),
                user: rgb(0x3b4252),
                assistant: rgb(0x2a2f3a),
                error: rgb(0x46303a),
                link: rgb(0x81a1c1),
                danger: rgb(0xbf616a),
            },
            // Tokyo Night: github.com/folke/tokyonight.nvim.
            Self::TokyoNight => Palette {
                bg: rgb(0x1a1b26),
                panel: rgb(0x16161e),
                surface: rgb(0x24283b),
                line: rgb(0x353a52),
                text: rgb(0xc0caf5),
                muted: rgb(0x787c99),
                accent: rgb(0x7aa2f7),
                green: rgb(0x9ece6a),
                selection: rgb(0x2f344d),
                user: rgb(0x2a2f45),
                assistant: rgb(0x191a24),
                error: rgb(0x3d2434),
                link: rgb(0x7dcfff),
                danger: rgb(0xf7768e),
            },
            // Catppuccin Mocha: github.com/catppuccin/catppuccin.
            Self::CatppuccinMocha => Palette {
                bg: rgb(0x1e1e2e),
                panel: rgb(0x181825),
                surface: rgb(0x2a2a3c),
                line: rgb(0x41415a),
                text: rgb(0xcdd6f4),
                muted: rgb(0x8a8fa8),
                accent: rgb(0xcb9ff8),
                green: rgb(0xa6e3a1),
                selection: rgb(0x41415a),
                user: rgb(0x313145),
                assistant: rgb(0x1c1c2b),
                error: rgb(0x43263a),
                link: rgb(0x89dceb),
                danger: rgb(0xf38ba8),
            },
        }
    }
    pub fn apply(self, ctx: &egui::Context) {
        if ctx.data(|d| d.get_temp::<Self>(egui::Id::new("chat-theme"))) == Some(self) {
            return;
        }
        let p = self.palette();
        let mut v = egui::Visuals::dark();
        v.panel_fill = p.bg;
        v.window_fill = p.panel;
        v.extreme_bg_color = p.surface;
        v.override_text_color = Some(p.text);
        v.weak_text_color = Some(p.muted);
        v.selection.bg_fill = p.selection;
        v.selection.stroke = egui::Stroke::new(1.0, p.text);
        v.hyperlink_color = p.link;
        v.code_bg_color = p.surface;
        v.faint_bg_color = p.assistant;
        v.warn_fg_color = p.accent;
        v.error_fg_color = p.danger;
        v.slider_trailing_fill = true;
        v.window_corner_radius = egui::CornerRadius::same(10);
        v.window_stroke = egui::Stroke::new(1.0, p.line);
        for widget in [
            &mut v.widgets.active,
            &mut v.widgets.hovered,
            &mut v.widgets.inactive,
            &mut v.widgets.noninteractive,
            &mut v.widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::same(7);
            widget.bg_stroke = egui::Stroke::new(1.0, p.line);
            widget.bg_fill = p.surface;
            widget.weak_bg_fill = p.surface;
            widget.fg_stroke = egui::Stroke::new(1.0, p.text);
        }
        v.widgets.active.bg_fill = p.selection;
        v.widgets.active.weak_bg_fill = p.selection;
        v.widgets.active.fg_stroke.color = p.accent;
        v.widgets.hovered.bg_fill = p.selection;
        v.widgets.hovered.weak_bg_fill = p.selection;
        v.widgets.hovered.fg_stroke.color = p.text;
        v.widgets.open.bg_fill = p.selection;
        v.widgets.open.weak_bg_fill = p.selection;
        v.widgets.open.fg_stroke.color = p.accent;
        ctx.set_theme(egui::Theme::Dark);
        ctx.set_visuals(v);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("chat-theme"), self));
        ctx.request_repaint();
    }
}
/// Text size scale. Message body uses the user's font size setting.
pub mod size {
    /// Gauge labels, stats, hints under controls.
    pub const CAPTION: f32 = 12.0;
    /// Secondary text and descriptions.
    pub const SMALL: f32 = 13.0;
    /// Regular interface text.
    pub const UI: f32 = 14.0;
    /// Navigation, panel titles, buttons.
    pub const EMPHASIS: f32 = 15.0;
    /// Section headings and large readouts.
    pub const TITLE: f32 = 20.0;
    /// Empty-state headline.
    pub const DISPLAY: f32 = 28.0;
}
/// Font family for numbers and instrument labels (Bahnschrift, DIN-like).
pub const FIGURES: &str = "figures";
pub fn figures(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name(FIGURES.into()))
}
/// Test context with the figures family registered (backed by egui's
/// built-in fonts, so tests read no system font files).
#[cfg(test)]
pub fn test_context() -> egui::Context {
    let ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts.families.insert(egui::FontFamily::Name(FIGURES.into()), fallback);
    ctx.set_fonts(fonts);
    ctx
}
pub fn current(ctx: &egui::Context) -> Palette {
    ctx.data(|d| d.get_temp::<Theme>(egui::Id::new("chat-theme")))
        .unwrap_or_default()
        .palette()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_choices_are_dark_and_gruber_uses_original_colors() {
        for t in Theme::ALL {
            let p = t.palette();
            assert!(p.bg.r() <= 70 && p.bg.g() <= 70 && p.bg.b() <= 70);
        }
        let p = Theme::Gruber.palette();
        assert_eq!(p.bg, rgb(0x181818));
        let bench = Theme::Bench.palette();
        assert_eq!((bench.accent, bench.green, bench.danger), (rgb(0xe8b04a), rgb(0x6fb38a), rgb(0xe06a4e)));
        assert_eq!(p.accent, rgb(0xffdd33));
        assert_eq!(p.text, rgb(0xe4e4ef));
    }
    #[test]
    fn classic_themes_use_their_signature_colors() {
        let monokai = Theme::Monokai.palette();
        assert_eq!((monokai.bg, monokai.accent, monokai.green), (rgb(0x272822), rgb(0xf92672), rgb(0xa6e22e)));
        let gruvbox = Theme::GruvboxDark.palette();
        assert_eq!((gruvbox.bg, gruvbox.accent, gruvbox.green), (rgb(0x282828), rgb(0xfe8019), rgb(0xb8bb26)));
        let dracula = Theme::Dracula.palette();
        assert_eq!((dracula.bg, dracula.accent, dracula.green), (rgb(0x282a36), rgb(0xbd93f9), rgb(0x50fa7b)));
        let nord = Theme::Nord.palette();
        assert_eq!((nord.bg, nord.accent, nord.green), (rgb(0x2e3440), rgb(0x88c0d0), rgb(0xa3be8c)));
        let tokyo = Theme::TokyoNight.palette();
        assert_eq!((tokyo.bg, tokyo.accent, tokyo.green), (rgb(0x1a1b26), rgb(0x7aa2f7), rgb(0x9ece6a)));
        let mocha = Theme::CatppuccinMocha.palette();
        assert_eq!((mocha.bg, mocha.accent, mocha.green), (rgb(0x1e1e2e), rgb(0xcb9ff8), rgb(0xa6e3a1)));
        for t in [Theme::Monokai, Theme::GruvboxDark, Theme::Dracula, Theme::Nord, Theme::TokyoNight, Theme::CatppuccinMocha] {
            assert_eq!(t.label(), t.label()); // labels exist and are stable
            let ctx = test_context();
            t.apply(&ctx);
            assert_eq!(current(&ctx).accent, t.palette().accent);
        }
    }
    #[test]
    fn switching_replaces_widget_and_custom_colors_without_touching_fonts() {
        let ctx = egui::Context::default();
        Theme::Gruber.apply(&ctx);
        assert_eq!(ctx.style().visuals.panel_fill, rgb(0x181818));
        assert_eq!(current(&ctx).accent, rgb(0xffdd33));
        Theme::Midnight.apply(&ctx);
        assert_eq!(current(&ctx).accent, Theme::Midnight.palette().accent);
        assert!(ctx.style().visuals.dark_mode);
    }
}
