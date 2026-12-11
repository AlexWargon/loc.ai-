//! Small, cheap interface animations.
//!
//! Everything here is time-based and requests repaints only while something
//! actually moves, so an idle window stays idle. All motion can be turned off
//! in Settings → «Анимации интерфейса»; then every helper draws its final state.
use eframe::egui::{self, Color32, Id};

const ENABLED: &str = "motion-enabled";

pub fn set_enabled(ctx: &egui::Context, enabled: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::new(ENABLED), enabled));
    ctx.style_mut(|s| s.animation_time = if enabled { 0.16 } else { 0.0 });
}
pub fn enabled(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(Id::new(ENABLED))).unwrap_or(true)
}
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}
/// Smoothly follows `target` (0…1) over `seconds`; 1.0 instantly when motion is off.
pub fn toggle(ctx: &egui::Context, id: Id, target: bool, seconds: f32) -> f32 {
    if enabled(ctx) {
        ctx.animate_bool_with_time(id, target, seconds)
    } else {
        ctx.animate_bool_with_time(id, target, 0.0)
    }
}

/// Remembers when each message of a chat first appeared *during this
/// session*. Messages that already existed when a chat was opened do not
/// animate; ones added afterwards (sent, reply started) fade in.
pub fn track_messages(ctx: &egui::Context, chat: u64, count: usize) {
    let tracker = Id::new(("motion-message-count", chat));
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        if let Some(previous) = d.get_temp::<usize>(tracker) {
            for n in previous..count {
                d.insert_temp(Id::new(("motion-born", chat, n)), now);
            }
        }
        d.insert_temp(tracker, count);
    });
}
/// Appearance progress of message `n`: 0 = just added, 1 = settled.
pub fn message_progress(ctx: &egui::Context, chat: u64, n: usize) -> f32 {
    if !enabled(ctx) {
        return 1.0;
    }
    let Some(born) = ctx.data(|d| d.get_temp::<f64>(Id::new(("motion-born", chat, n)))) else {
        return 1.0;
    };
    let t = ((ctx.input(|i| i.time) - born) / 0.32) as f32;
    if t < 1.0 {
        ctx.request_repaint();
    }
    ease_out(t)
}

/// Three dots rising one after another: "the model is working".
pub fn dots(ui: &mut egui::Ui, color: Color32, size: f32) -> egui::Response {
    let radius = size * 0.16;
    let gap = size * 0.42;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(gap * 2.0 + radius * 4.0, size), egui::Sense::hover());
    let animate = enabled(ui.ctx());
    let time = ui.input(|i| i.time) as f32;
    for k in 0..3 {
        let phase = if animate {
            ((time * 5.0 - k as f32 * 0.9).sin() * 0.5 + 0.5).powf(1.6)
        } else {
            0.5
        };
        let center = egui::pos2(
            rect.left() + radius * 2.0 + gap * k as f32,
            rect.center().y + (0.5 - phase) * size * 0.28,
        );
        ui.painter()
            .circle_filled(center, radius, color.gamma_multiply(0.35 + 0.65 * phase));
    }
    if animate {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    response
}

/// A short highlight that slides along the top edge of `rect` (an
/// indeterminate progress line), drawn between the rounded corners.
pub fn progress_line(painter: &egui::Painter, rect: egui::Rect, inset: f32, color: Color32) {
    let ctx = painter.ctx();
    let left = rect.left() + inset;
    let right = rect.right() - inset;
    let width = right - left;
    if width <= 20.0 {
        return;
    }
    let y = rect.top() + 0.6;
    if !enabled(ctx) {
        painter.line_segment(
            [egui::pos2(left, y), egui::pos2(right, y)],
            egui::Stroke::new(1.6, color.gamma_multiply(0.6)),
        );
        return;
    }
    let segment = (width * 0.28).clamp(60.0, 260.0);
    let phase = (ctx.input(|i| i.time) as f32 * 0.55).fract();
    let start = left - segment + ease_in_out(phase) * (width + segment);
    // Fade the segment's ends so it reads as a soft glow, not a bar.
    let steps = 14;
    for s in 0..steps {
        let a = start + segment * s as f32 / steps as f32;
        let b = start + segment * (s + 1) as f32 / steps as f32;
        let (a, b) = (a.max(left), b.min(right));
        if b <= a {
            continue;
        }
        let middle = (s as f32 + 0.5) / steps as f32;
        let alpha = (std::f32::consts::PI * middle).sin();
        painter.line_segment(
            [egui::pos2(a, y), egui::pos2(b, y)],
            egui::Stroke::new(2.0, color.gamma_multiply(alpha)),
        );
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(16));
}
fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}
/// Soft "breathing" 0…1, for a border that shows the app is busy.
pub fn pulse(ctx: &egui::Context, speed: f32) -> f32 {
    if !enabled(ctx) {
        return 1.0;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
    ((ctx.input(|i| i.time) as f32 * speed).sin() * 0.5 + 0.5).powf(1.4)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_messages_added_after_opening_a_chat_animate() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            track_messages(ctx, 7, 3);
            assert_eq!(message_progress(ctx, 7, 0), 1.0);
            assert_eq!(message_progress(ctx, 7, 2), 1.0);
            track_messages(ctx, 7, 5);
            assert!(message_progress(ctx, 7, 3) < 0.05);
            assert!(message_progress(ctx, 7, 4) < 0.05);
            assert_eq!(message_progress(ctx, 7, 2), 1.0);
            set_enabled(ctx, false);
            assert_eq!(message_progress(ctx, 7, 4), 1.0);
            assert_eq!(ctx.style().animation_time, 0.0);
            set_enabled(ctx, true);
        });
    }
    #[test]
    fn easing_is_monotonic_and_bounded() {
        let mut last = 0.0;
        for k in 0..=20 {
            let v = ease_out(k as f32 / 20.0);
            assert!(v >= last && (0.0..=1.0).contains(&v));
            last = v;
        }
        assert_eq!(ease_out(2.0), 1.0);
        assert_eq!(ease_in_out(0.5), 0.5);
    }
}
