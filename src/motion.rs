//! Small, cheap interface animations.
//!
//! Everything here is time-based and requests repaints only while something
//! actually moves, so an idle window stays idle. All motion can be turned off
//! in Settings → «Анимации интерфейса»; then every helper draws its final state.
use eframe::egui::{self, Color32, Id};
use std::time::Duration;

/// Sleeping between *automatic* frames leaves input, approval and completion
/// events free to repaint immediately. Tokens keep arriving in the channel.
pub fn foreground(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.focused && i.viewport().minimized != Some(true))
}

pub fn schedule(ctx: &egui::Context, interval_ms: u64) {
    let (interval, predicted) = ctx.input(|i| {
        let ms = if i.viewport().minimized == Some(true) {
            interval_ms.max(500)
        } else if !i.focused {
            interval_ms.max(200)
        } else {
            interval_ms
        };
        (Duration::from_millis(ms), i.predicted_dt)
    });
    // egui 0.33 subtracts predicted_dt before scheduling the next wakeup.
    // Without this compensation a 16 ms request can turn into a busy loop.
    ctx.request_repaint_after(interval + Duration::try_from_secs_f32(predicted).unwrap_or_default());
}

pub fn next_frame(ctx: &egui::Context) {
    schedule(ctx, 42); // ~24 Hz for continuous effects and streamed text.
}

const ENABLED: &str = "motion-enabled";

pub fn set_enabled(ctx: &egui::Context, enabled: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::new(ENABLED), enabled));
    ctx.style_mut(|s| s.animation_time = if enabled { 0.19 } else { 0.0 });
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

/// Three dots rising one after another: "the model is working".
pub fn dots(ui: &mut egui::Ui, color: Color32, size: f32) -> egui::Response {
    let radius = size * 0.16;
    let gap = size * 0.42;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(gap * 2.0 + radius * 4.0, size), egui::Sense::hover());
    if !ui.is_rect_visible(rect) { return response; }
    let animate = enabled(ui.ctx()) && foreground(ui.ctx());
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
        next_frame(ui.ctx());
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
    if width <= 20.0 || !painter.clip_rect().intersects(rect) {
        return;
    }
    let y = rect.top() + 0.6;
    if !enabled(ctx) || !foreground(ctx) {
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
    next_frame(ctx);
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
    if !enabled(ctx) || !foreground(ctx) {
        return 1.0;
    }
    next_frame(ctx);
    ((ctx.input(|i| i.time) as f32 * speed).sin() * 0.5 + 0.5).powf(1.4)
}

#[cfg(test)]
mod tests {
    use super::*;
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
