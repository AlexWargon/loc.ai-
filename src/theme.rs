use eframe::egui::{self, Color32};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Strata,
    Gruber,
    Graphite,
    Midnight,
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
}
const fn rgb(n: u32) -> Color32 {
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
impl Theme {
    pub const ALL: [Self; 4] = [Self::Strata, Self::Gruber, Self::Graphite, Self::Midnight];
    pub fn label(self) -> &'static str {
        match self {
            Self::Strata => "Strata",
            Self::Gruber => "Gruber",
            Self::Graphite => "Graphite",
            Self::Midnight => "Midnight",
        }
    }
    pub fn palette(self) -> Palette {
        match self {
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
        v.error_fg_color = rgb(0xff7079);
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
            assert!(p.bg.r() < 50 && p.bg.g() < 50 && p.bg.b() < 50);
        }
        let p = Theme::Gruber.palette();
        assert_eq!(p.bg, rgb(0x181818));
        assert_eq!(p.accent, rgb(0xffdd33));
        assert_eq!(p.text, rgb(0xe4e4ef));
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
