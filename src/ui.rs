use super::*;
use crate::i18n::tr;
use crate::icons::{interface_wheel_scale, model_icon, star};

fn transcript_width(available: f32, preferred: f32) -> f32 {
    if preferred <= 0.0 || !preferred.is_finite() {
        available
    } else {
        preferred.clamp(520.0, 1600.0).min(available)
    }
}
fn logo(ui: &mut egui::Ui) {
    let colors = theme::current(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 39.0), egui::Sense::hover());
    let c = rect.center();
    let p = [
        c + egui::vec2(0.0, -16.0),
        c + egui::vec2(14.0, -8.0),
        c + egui::vec2(14.0, 9.0),
        c + egui::vec2(0.0, 17.0),
        c + egui::vec2(-14.0, 9.0),
        c + egui::vec2(-14.0, -8.0),
    ];
    let stroke = egui::Stroke::new(1.8, colors.accent);
    for i in 0..6 {
        ui.painter().line_segment([p[i], p[(i + 1) % 6]], stroke);
    }
    for i in [1, 3, 5] {
        ui.painter().line_segment([c, p[i]], stroke);
    }
}
fn stats_line(s: &GenerationStats, elapsed: f64) -> String {
    let speed = s
        .tokens_per_s
        .map(|v| {
            format!(
                "{v:.1} t/s{}",
                if s.speed_source == "client" {
                    " (GUI)"
                } else {
                    ""
                }
            )
        })
        .unwrap_or_else(|| "— t/s".into());
    let output = s
        .output_tokens
        .map(|v| lformat!("{v} ток.", "{v} tokens"))
        .unwrap_or_else(|| tr("— ток.").into());
    let ttft = s
        .ttft_s
        .map(|v| lformat!(" · первый {v:.2} с", " · first token {v:.2} s"))
        .unwrap_or_default();
    let omitted = s
        .omitted_messages
        .filter(|n| *n > 0)
        .map(|n| {
            lformat!(
                " · ранних сообщений вне контекста: {n}",
                " · earlier messages left out of context: {n}"
            )
        })
        .unwrap_or_default();
    lformat!(
        "{speed} · {elapsed:.1} с · {output}{ttft}{omitted}",
        "{speed} · {elapsed:.1} s · {output}{ttft}{omitted}"
    )
}
/// Reply statistics as labelled fields: caption above, value below.
fn stats_fields(ui: &mut egui::Ui, s: &GenerationStats) {
    let colors = theme::current(ui.ctx());
    let mut fields: Vec<(&str, String)> = vec![];
    if let Some(v) = s.tokens_per_s {
        fields.push((tr("скорость"), lformat!("{v:.1} т/с", "{v:.1} t/s")));
    }
    if s.elapsed_s > 0.0 {
        fields.push((tr("время"), lformat!("{:.1} с", "{:.1} s", s.elapsed_s)));
    }
    if let Some(v) = s.output_tokens {
        fields.push((tr("токенов"), v.to_string()));
    }
    if let Some(v) = s.ttft_s {
        fields.push((tr("первый токен"), lformat!("{v:.2} с", "{v:.2} s")));
    }
    let response = ui
        .horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(22.0, 6.0);
            for (label, value) in &fields {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(*label).font(theme::figures(theme::size::CAPTION)).color(colors.muted));
                    ui.label(RichText::new(value).font(theme::figures(theme::size::UI)).color(colors.text));
                });
            }
        })
        .response;
    if s.speed_source == "client" {
        response.on_hover_text(tr("Скорость измерена программой: сервер её не сообщил."));
    }
    if let Some(n) = s.omitted_messages.filter(|n| *n > 0) {
        ui.label(
            RichText::new(lformat!(
                "Ранних сообщений вне контекста: {n}",
                "Earlier messages left out of context: {n}"
            ))
            .size(theme::size::CAPTION)
            .color(colors.accent),
        );
    }
}
fn section(ui: &mut egui::Ui, title: &str) {
    let colors = theme::current(ui.ctx());
    ui.add_space(17.0);
    ui.label(RichText::new(title).size(theme::size::UI).strong().color(colors.text));
    ui.add_space(5.0);
}
fn disclosure(ui: &mut egui::Ui, id: &str, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    let colors = theme::current(ui.ctx());
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.spacing_mut().button_padding.y = 4.0;
        egui::CollapsingHeader::new(RichText::new(title).size(theme::size::UI).color(colors.text))
            .id_salt(id)
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(6.0);
                body(ui);
                ui.add_space(8.0);
            });
    });
}
fn row(ui: &mut egui::Ui, label: &str, value: &str) -> egui::Response {
    metric_row(ui, label, value, false)
}
fn metric_row(ui: &mut egui::Ui, label: &str, value: &str, prominent: bool) -> egui::Response {
    let colors = theme::current(ui.ctx());
    let width = ui.available_width().max(1.0);
    let gap = 12.0_f32.min(width * 0.1);
    let font = theme::figures(if prominent { theme::size::TITLE } else { theme::size::UI });
    let natural = ui
        .painter()
        .layout_no_wrap(value.into(), font.clone(), colors.text);
    let value_width = natural.size().x.min((width - gap) * 0.48);
    let value = ui.painter().layout(
        value.into(),
        font,
        if prominent {
            colors.accent
        } else {
            colors.text
        },
        value_width.max(1.0),
    );
    let label = ui.painter().layout(
        label.into(),
        egui::FontId::proportional(theme::size::UI),
        colors.muted,
        (width - gap - value_width).max(1.0),
    );
    let height = label
        .size()
        .y
        .max(value.size().y)
        .max(if prominent { 30.0 } else { 22.0 });
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    ui.painter().galley(
        egui::pos2(rect.left(), rect.center().y - label.size().y * 0.5),
        label,
        colors.muted,
    );
    ui.painter().galley(
        egui::pos2(
            rect.right() - value.size().x,
            rect.center().y - value.size().y * 0.5,
        ),
        value,
        colors.text,
    );
    response
}
fn memory_meter(ui: &mut egui::Ui, used: Option<f64>, total: Option<f64>) {
    let (Some(used), Some(total)) = (used, total) else {
        return;
    };
    if !used.is_finite() || !total.is_finite() || total <= 0.0 {
        return;
    }
    let fraction = (used / total).clamp(0.0, 1.0) as f32;
    let colors = theme::current(ui.ctx());
    ui.add(
        egui::ProgressBar::new(fraction)
            .desired_width(ui.available_width())
            .desired_height(4.0)
            .fill(if fraction >= 0.9 {
                colors.accent
            } else {
                colors.green
            }),
    )
    .on_hover_text(format!("{:.1}%", fraction * 100.0));
    ui.add_space(6.0);
}
fn flat_button(ui: &mut egui::Ui, text: &str, selected: bool) -> egui::Response {
    let colors = theme::current(ui.ctx());
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 39.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, text)
    });
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.09);
    let opacity = if selected || response.is_pointer_button_down_on() {
        1.0
    } else {
        hover * 0.65
    };
    ui.painter()
        .rect_filled(rect, 8, colors.selection.gamma_multiply(opacity));
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            8,
            egui::Stroke::new(1.0, colors.accent),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        rect.left_center() + egui::vec2(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(theme::size::EMPHASIS),
        colors.text,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 7 → "0:07", 125 → "2:05", 3725 → "1:02:05".
fn clock_duration(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}
/// Strata fills the card on purpose; what matters is the free remainder.
/// Below 1 GiB free Windows may page GPU memory and decode slows down.
fn vram_color(used: f64, total: f64, colors: &theme::Palette, danger: Color32) -> Color32 {
    let free = total - used;
    if free < 0.5 {
        danger
    } else if free < 1.0 {
        colors.accent
    } else {
        colors.green
    }
}
const GAUGE_WIDTH: f32 = 92.0;
/// Narrowest a gauge gets before one is dropped: "11.6 / 32 ГиБ" still fits.
const GAUGE_MIN: f32 = 74.0;
const SPEED_WIDTH: f32 = 70.0;
const GAUGE_GAP: f32 = 16.0;
/// How many gauges (after speed) fit in `room`, and how wide each is:
/// they narrow first, and only then the leftmost is dropped.
fn gauge_fit(room: f32) -> Option<(usize, f32)> {
    if room < SPEED_WIDTH {
        return None;
    }
    (1..=3usize)
        .rev()
        .find_map(|n| {
            let width = ((room - SPEED_WIDTH) / n as f32 - GAUGE_GAP).min(GAUGE_WIDTH);
            (width >= GAUGE_MIN).then_some((n, width))
        })
        .or(Some((0, GAUGE_WIDTH)))
}
/// Width the header keeps for the instruments before the chat title.
const INSTRUMENTS_FULL: f32 = SPEED_WIDTH + 3.0 * (GAUGE_MIN + GAUGE_GAP);
/// Instrument: caption, thin rail, value. Static; repaints come from data updates.
fn gauge(
    ui: &mut egui::Ui,
    gauge_width: f32,
    label: &str,
    fraction: Option<f32>,
    color: Color32,
    value: &str,
    tip: &str,
) {
    let colors = theme::current(ui.ctx());
    let inner = ui.allocate_ui_with_layout(
        egui::vec2(gauge_width, 42.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_min_height(42.0);
            ui.set_width(gauge_width);
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(RichText::new(label).font(theme::figures(theme::size::CAPTION)).color(colors.muted));
            let (rail, _) = ui.allocate_exact_size(egui::vec2(gauge_width, 4.0), egui::Sense::hover());
            ui.painter().rect_filled(rail, 2, colors.line);
            if let Some(f) = fraction {
                let width = (rail.width() * f.clamp(0.0, 1.0)).max(3.0);
                ui.painter().rect_filled(egui::Rect::from_min_size(rail.min, egui::vec2(width, rail.height())), 2, color);
            }
            ui.label(RichText::new(value).font(theme::figures(theme::size::SMALL)).color(colors.text));
        },
    );
    let rect = inner.response.rect;
    let id = ui.id().with(("gauge", label));
    ui.interact(rect, id, egui::Sense::hover()).on_hover_text(tip);
}
const CONTEXT_SIZES: [u64; 9] = [4096, 8192, 16384, 24576, 32768, 49152, 65536, 98304, 131072];
/// Green while there is room, accent when filling up, red when nearly full.
fn usage_color(fraction: f32, colors: &theme::Palette, danger: Color32) -> Color32 {
    if fraction >= 0.9 {
        danger
    } else if fraction >= 0.7 {
        colors.accent
    } else {
        colors.green
    }
}
/// 697 → "697", 2697 → "2.7K", 32768 → "32.8K".
/// The parts of the context window, as (label, tokens, colour), in the
/// order they are drawn; "free" last.
fn context_parts(b: &crate::context::Breakdown, p: &theme::Palette) -> Vec<(String, u64, Color32)> {
    let mut parts = vec![];
    if b.instructions > 0 {
        parts.push((tr("Системная инструкция").to_string(), b.instructions, p.muted));
    }
    if b.agent > 0 {
        parts.push((tr("Агент и инструменты").to_string(), b.agent, p.link));
    }
    parts.push((lformat!("Сообщения ({})", "Messages ({})", b.sent_messages), b.messages, p.accent));
    if b.attachment_count > 0 {
        parts.push((lformat!("Вложения ({})", "Attachments ({})", b.attachment_count), b.attachments, p.green));
    }
    parts.push((tr("Резерв под ответ").to_string(), b.reply, p.accent.gamma_multiply(0.35)));
    parts.push((tr("Свободно").to_string(), b.free, p.line));
    parts
}
/// Claude-Code-style view of the context: one segmented bar, then a legend
/// with tokens and shares.
fn context_view(ui: &mut egui::Ui, b: &crate::context::Breakdown, server: u64) {
    let p = theme::current(ui.ctx());
    let parts = context_parts(b, &p);
    let total = b.context.max(1) as f32;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 3, p.line);
    let mut x = rect.left();
    for (_, tokens, color) in &parts[..parts.len() - 1] {
        let w = rect.width() * (*tokens as f32 / total);
        if w > 0.0 {
            let r = egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2((x + w.max(2.0)).min(rect.right()), rect.bottom()));
            ui.painter().rect_filled(r, 0, *color);
            x = r.right();
        }
    }
    ui.add_space(8.0);
    for (label, tokens, color) in &parts {
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), egui::Sense::hover());
            ui.painter().rect_filled(dot, 2, *color);
            let room = (ui.available_width() - 84.0).max(40.0);
            ui.scope(|ui| {
                ui.set_max_width(room);
                ui.add(egui::Label::new(RichText::new(label).size(theme::size::SMALL).color(p.text)).truncate());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{:>3.0}%", *tokens as f32 / total * 100.0)).font(egui::FontId::monospace(theme::size::CAPTION)).color(p.muted));
                ui.label(RichText::new(compact_tokens(*tokens)).font(egui::FontId::monospace(theme::size::SMALL)).color(p.text));
            });
        });
    }
    let note = |ui: &mut egui::Ui, text: String| {
        ui.add(egui::Label::new(RichText::new(text).size(theme::size::CAPTION).color(p.muted)).wrap());
    };
    ui.add_space(4.0);
    if b.omitted > 0 {
        note(ui, lformat!(
            "Не вошли: {} старых сообщений — модель их не видит.",
            "Left out: {} older messages; the model does not see them.",
            b.omitted
        ));
    }
    if server > 0 {
        note(ui, lformat!(
            "Последний запрос по данным сервера: {} токенов.",
            "Last request as reported by the server: {} tokens.",
            server
        ));
    }
    note(ui, tr("Оценка без токенизатора, подстроенная по ответам сервера.").to_string());
}
/// Plain-text version of the breakdown for the header gauge's tooltip.
fn context_summary(b: &crate::context::Breakdown, p: &theme::Palette) -> String {
    let total = b.context.max(1) as f32;
    let mut lines = vec![lformat!(
        "Контекст: ≈{} из {} токенов ({:.0}%)",
        "Context: ≈{} of {} tokens ({:.0}%)",
        compact_tokens(b.used()),
        compact_tokens(b.context),
        b.used() as f32 / total * 100.0
    )];
    for (label, tokens, _) in context_parts(b, p) {
        lines.push(format!("  {label}: {}", compact_tokens(tokens)));
    }
    if b.omitted > 0 {
        lines.push(lformat!("Не вошли: {} старых сообщений", "Left out: {} older messages", b.omitted));
    }
    lines.join("\n")
}
fn compact_tokens(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else if n < 100_000 {
        format!("{:.1}K", n as f64 / 1000.0)
    } else {
        format!("{}K", (n + 500) / 1000)
    }
}
#[derive(Clone, Copy)]
enum HeaderIcon {
    Search,
    Theme,
    Panels,
    Inspector(bool),
}
/// A compact painted icon button; `label` is its tooltip and accessible name.
fn header_icon(ui: &mut egui::Ui, icon: HeaderIcon, label: &str) -> egui::Response {
    let colors = theme::current(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 28.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let hover = crate::motion::toggle(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered() || response.has_focus(),
        0.1,
    );
    let pressed = response.is_pointer_button_down_on();
    ui.painter().rect_filled(
        rect,
        7,
        colors.selection.gamma_multiply(if pressed { 1.0 } else { hover * 0.8 }),
    );
    let color = colors.muted.lerp_to_gamma(colors.text, hover);
    let stroke = egui::Stroke::new(1.5, color);
    let c = rect.center();
    let painter = ui.painter();
    match icon {
        HeaderIcon::Search => {
            painter.circle_stroke(c + egui::vec2(-1.5, -1.5), 5.0, stroke);
            painter.line_segment([c + egui::vec2(2.2, 2.2), c + egui::vec2(6.0, 6.0)], egui::Stroke::new(1.9, color));
        }
        HeaderIcon::Theme => {
            painter.circle_stroke(c, 6.5, stroke);
            let half: Vec<egui::Pos2> = (0..=16)
                .map(|k| {
                    let a = std::f32::consts::PI * (0.5 + k as f32 / 16.0);
                    c + egui::vec2(a.cos(), a.sin()) * 6.5
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(half, color, egui::Stroke::NONE));
        }
        HeaderIcon::Panels => {
            let frame = egui::Rect::from_center_size(c, egui::vec2(16.0, 12.0));
            painter.rect_stroke(frame, 2, stroke, egui::StrokeKind::Middle);
            for x in [-2.7, 2.7] {
                painter.line_segment([egui::pos2(c.x + x, frame.top()), egui::pos2(c.x + x, frame.bottom())], stroke);
            }
        }
        HeaderIcon::Inspector(open) => {
            let frame = egui::Rect::from_center_size(c, egui::vec2(16.0, 12.0));
            let split = c.x + 3.0;
            if open {
                painter.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(split, frame.top()), frame.max),
                    egui::CornerRadius { nw: 0, sw: 0, ne: 2, se: 2 },
                    color.gamma_multiply(0.55),
                );
            }
            painter.rect_stroke(frame, 2, stroke, egui::StrokeKind::Middle);
            painter.line_segment([egui::pos2(split, frame.top()), egui::pos2(split, frame.bottom())], stroke);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label)
}

/// Thin themed slider: 4 px rail, accent fill, small handle that grows on
/// hover/drag. Click or drag to set, arrow keys step when focused.
fn num_slider<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    step: f64,
) -> egui::Response {
    let (min, max) = (range.start().to_f64(), range.end().to_f64());
    let mut current = value.to_f64();
    let response = slim_slider(ui, &mut current, min, max, step);
    if response.changed() {
        *value = T::from_f64(current);
    }
    response
}
fn slim_slider(ui: &mut egui::Ui, value: &mut f64, min: f64, max: f64, step: f64) -> egui::Response {
    let colors = theme::current(ui.ctx());
    let (rect, mut response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(60.0), 22.0),
        egui::Sense::click_and_drag(),
    );
    let enabled = ui.is_enabled();
    let shown = *value;
    response.widget_info(|| egui::WidgetInfo::slider(enabled, shown, ""));
    let rail = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width() - 16.0, 4.0));
    let snap = |v: f64| (min + ((v - min) / step).round() * step).clamp(min, max);
    let mut next = *value;
    if let Some(pointer) = response.interact_pointer_pos() {
        let t = ((pointer.x - rail.left()) / rail.width()).clamp(0.0, 1.0) as f64;
        next = snap(min + t * (max - min));
    }
    if response.has_focus() {
        let (up, down) = ui.input_mut(|i| {
            let up = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
            let down = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
            (up, down)
        });
        if up {
            next = snap(*value + step);
        } else if down {
            next = snap(*value - step);
        }
    }
    if (next - *value).abs() > step * 1e-6 {
        *value = next;
        response.mark_changed();
    }
    let t = if max > min { ((*value - min) / (max - min)).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let x = rail.left() + rail.width() * t;
    let active = response.hovered() || response.dragged() || response.has_focus();
    let grow = crate::motion::toggle(ui.ctx(), response.id.with("grow"), active, 0.12);
    let accent = if enabled { colors.accent } else { colors.muted };
    let painter = ui.painter();
    painter.rect_filled(rail, 2, colors.line);
    painter.rect_filled(egui::Rect::from_min_max(rail.min, egui::pos2(x, rail.max.y)), 2, accent);
    let center = egui::pos2(x, rail.center().y);
    if grow > 0.0 {
        painter.circle_filled(center, 6.0 + 5.0 * grow, accent.gamma_multiply(0.18 * grow));
    }
    painter.circle_filled(center, 6.0 + 1.0 * grow, accent);
    painter.circle_stroke(center, 6.0 + 1.0 * grow, egui::Stroke::new(2.0, colors.panel));
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}
#[derive(Clone, Copy)]
enum ComposerIcon {
    Attach,
    Emoji,
    Send,
    Stop,
}
/// Composer chip that turns the model's thinking on and off.
fn thinking_toggle(ui: &mut egui::Ui, on: bool, wide: bool) -> egui::Response {
    let colors = theme::current(ui.ctx());
    let label = if wide { tr("Размышления") } else { tr("Мысли") };
    let galley = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::proportional(theme::size::SMALL), colors.text);
    let width = galley.size().x + 34.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 38.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, label));
    let hover = crate::motion::toggle(ui.ctx(), response.id.with("hover"), response.hovered(), 0.1);
    let fill = if on { colors.accent.gamma_multiply(0.16) } else { colors.surface.lerp_to_gamma(colors.line, hover * 0.5) };
    let stroke = if on { colors.accent } else { colors.line };
    let painter = ui.painter();
    painter.rect(rect.shrink(1.0), 10.0, fill, egui::Stroke::new(1.0, stroke), egui::StrokeKind::Inside);
    // A small lamp: filled when thinking is on.
    let dot = egui::pos2(rect.left() + 15.0, rect.center().y);
    if on {
        painter.circle_filled(dot, 4.0, colors.accent);
    } else {
        painter.circle_stroke(dot, 4.0, egui::Stroke::new(1.2, colors.muted));
    }
    let text_color = if on { colors.text } else { colors.muted };
    painter.text(egui::pos2(rect.left() + 25.0, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(theme::size::SMALL), text_color);
    response
}
/// "23 слова" with the right Russian plural.
fn words(n: usize) -> String {
    let form = match (n % 10, n % 100) {
        (1, r) if r != 11 => "слово",
        (2..=4, r) if !(12..=14).contains(&r) => "слова",
        _ => "слов",
    };
    let unit = if crate::i18n::english() { if n == 1 { "word" } else { "words" } } else { form };
    format!("{n} {unit}")
}
/// Folded thinking of an answer: a quiet card that opens while the model
/// is still thinking and can be opened later.
fn reasoning_block(ui: &mut egui::Ui, id: egui::Id, text: &str, thinking_now: bool, font_size: f32) {
    let colors = theme::current(ui.ctx());
    let open_id = id.with("open");
    let mut open = thinking_now || ui.ctx().data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    egui::Frame::new()
        .fill(colors.panel.gamma_multiply(0.6))
        .stroke(egui::Stroke::new(1.0, colors.line))
        .corner_radius(10)
        .inner_margin(egui::Margin { left: 12, right: 12, top: 7, bottom: if open { 10 } else { 7 } })
        .show(ui, |ui| {
            ui.set_width(ui.available_width().min(760.0));
            let header = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
                let glow = if thinking_now { 0.45 + 0.55 * crate::motion::pulse(ui.ctx(), 1.6) } else { 1.0 };
                if thinking_now {
                    ui.painter().circle_filled(dot.center(), 4.0, colors.accent.gamma_multiply(glow));
                } else {
                    ui.painter().circle_stroke(dot.center(), 3.5, egui::Stroke::new(1.3, colors.accent));
                }
                ui.label(RichText::new(if thinking_now { tr("Размышляет…") } else { tr("Размышления") }).size(theme::size::SMALL).color(colors.text));
                ui.label(RichText::new(words(text.split_whitespace().count())).font(theme::figures(theme::size::SMALL)).color(colors.muted));
                if !open {
                    // First line as a preview of the folded text.
                    let preview: String = text.split_whitespace().take(14).collect::<Vec<_>>().join(" ");
                    // Leave room for the chevron on the right.
                    let room = (ui.available_width() - 28.0).max(0.0);
                    ui.allocate_ui_with_layout(egui::vec2(room, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(preview).size(theme::size::SMALL).color(colors.muted.gamma_multiply(0.75))).truncate());
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    let c = r.center();
                    let pts = if open {
                        vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(0.0, 2.0), c + egui::vec2(4.0, -2.0)]
                    } else {
                        vec![c + egui::vec2(-2.0, -4.0), c + egui::vec2(2.0, 0.0), c + egui::vec2(-2.0, 4.0)]
                    };
                    ui.painter().add(egui::Shape::line(pts, egui::Stroke::new(1.4, colors.muted)));
                });
            });
            let click = ui.interact(header.response.rect, id.with("header"), egui::Sense::click());
            if click.clicked() && !thinking_now {
                open = !open;
                ui.ctx().data_mut(|d| d.insert_temp(open_id, open));
            }
            if click.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if open {
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .id_salt(id.with("scroll"))
                    .max_height(320.0)
                    .stick_to_bottom(thinking_now)
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(text.trim()).size((font_size * 0.85).max(13.0)).color(colors.muted)).wrap().selectable(true));
                    });
            }
        });
    ui.add_space(8.0);
}
fn composer_button(
    ui: &mut egui::Ui,
    icon: ComposerIcon,
    label: Option<&str>,
    enabled: bool,
    primary: bool,
) -> egui::Response {
    let colors = theme::current(ui.ctx());
    let width = if label.is_some() {
        if matches!(icon, ComposerIcon::Attach) {
            116.0
        } else {
            138.0
        }
    } else {
        38.0
    };
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 38.0), egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                enabled,
                label.unwrap_or(match icon {
                    ComposerIcon::Attach => tr("Прикрепить"),
                    ComposerIcon::Emoji => tr("Смайлики"),
                    ComposerIcon::Send => tr("Отправить"),
                    ComposerIcon::Stop => tr("Остановить"),
                }),
            )
        });
        let hover = ui.ctx().animate_bool_with_time(
            response.id.with("hover"),
            enabled && response.hovered(),
            0.09,
        );
        let pressed = enabled && response.is_pointer_button_down_on();
        let background = if primary && enabled {
            colors
                .accent
                .lerp_to_gamma(colors.text, if pressed { 0.20 } else { hover * 0.10 })
        } else {
            colors
                .surface
                .lerp_to_gamma(colors.selection, if pressed { 1.0 } else { hover })
        };
        if enabled && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect_filled(rect, 10, background);
        ui.painter().rect_stroke(
            rect,
            10,
            egui::Stroke::new(
                1.0,
                if response.has_focus() {
                    colors.accent
                } else if primary && enabled {
                    colors.accent
                } else {
                    colors.line
                },
            ),
            egui::StrokeKind::Inside,
        );
        let color = if !enabled {
            colors.muted
        } else if primary {
            colors.bg
        } else {
            colors.text
        };
        let center = egui::pos2(
            if label.is_some() {
                rect.left() + 20.0
            } else {
                rect.center().x
            },
            rect.center().y,
        );
        let stroke = egui::Stroke::new(1.7, color);
        match icon {
            ComposerIcon::Emoji => {
                ui.painter().circle_stroke(center, 8.0, stroke);
                for dx in [-3.0, 3.0] {
                    ui.painter()
                        .circle_filled(center + egui::vec2(dx, -2.5), 1.0, color);
                }
                ui.painter().add(egui::Shape::line(
                    vec![
                        center + egui::vec2(-3.5, 2.0),
                        center + egui::vec2(-1.5, 4.0),
                        center + egui::vec2(1.5, 4.0),
                        center + egui::vec2(3.5, 2.0),
                    ],
                    stroke,
                ));
            }
            ComposerIcon::Attach => {
                ui.painter().line_segment(
                    [center - egui::vec2(6.0, 0.0), center + egui::vec2(6.0, 0.0)],
                    stroke,
                );
                ui.painter().line_segment(
                    [center - egui::vec2(0.0, 6.0), center + egui::vec2(0.0, 6.0)],
                    stroke,
                );
            }
            ComposerIcon::Send => {
                ui.painter().line_segment(
                    [center + egui::vec2(0.0, 6.0), center - egui::vec2(0.0, 6.0)],
                    stroke,
                );
                ui.painter().line_segment(
                    [
                        center + egui::vec2(-5.0, -1.0),
                        center - egui::vec2(0.0, 6.0),
                    ],
                    stroke,
                );
                ui.painter().line_segment(
                    [
                        center + egui::vec2(5.0, -1.0),
                        center - egui::vec2(0.0, 6.0),
                    ],
                    stroke,
                );
            }
            ComposerIcon::Stop => {
                ui.painter().rect_filled(
                    egui::Rect::from_center_size(center, egui::vec2(10.0, 10.0)),
                    2,
                    color,
                );
            }
        }
        if let Some(label) = label {
            ui.painter().text(
                egui::pos2(rect.left() + 35.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(theme::size::EMPHASIS),
                color,
            );
        }
        response
    })
    .inner
}

fn attachment_cards(
    ui: &mut egui::Ui,
    files: &[attachments::Attachment],
    textures: &mut std::collections::HashMap<u64, Option<egui::TextureHandle>>,
    viewer: &mut crate::image_viewer::ImageViewer,
    removable: bool,
) -> Option<usize> {
    use base64::Engine;
    use std::hash::{Hash, Hasher};
    let colors = theme::current(ui.ctx());
    let mut remove = None;
    let card_width = (ui.available_width() - 18.0).clamp(100.0, 230.0);
    ui.horizontal_wrapped(|ui| {
        for (index, file) in files.iter().enumerate() {
            ui.push_id(index, |ui| {
                egui::Frame::new()
                    .fill(colors.surface)
                    .corner_radius(8)
                    .inner_margin(9)
                    .show(ui, |ui| {
                        ui.set_max_width(card_width);
                        ui.vertical(|ui| {
                            if let Some(encoded) = &file.preview_png {
                                let mut hash = std::collections::hash_map::DefaultHasher::new();
                                encoded.hash(&mut hash);
                                let key = hash.finish();
                                let texture = textures.entry(key).or_insert_with(|| {
                                    let bytes = base64::engine::general_purpose::STANDARD
                                        .decode(encoded)
                                        .ok()?;
                                    let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
                                    let size = [image.width() as usize, image.height() as usize];
                                    Some(ui.ctx().load_texture(
                                        format!("attachment-{key}"),
                                        egui::ColorImage::from_rgba_unmultiplied(
                                            size,
                                            image.as_raw(),
                                        ),
                                        egui::TextureOptions::LINEAR,
                                    ))
                                });
                                if let Some(texture) = texture {
                                    if ui
                                        .add(
                                            egui::Image::new((texture.id(), texture.size_vec2()))
                                                .max_size(egui::vec2(card_width.min(160.0), 100.0))
                                                .sense(egui::Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::ZoomIn)
                                        .on_hover_text(tr("Открыть изображение"))
                                        .clicked()
                                    {
                                        viewer.open(file, ui.ctx());
                                    }
                                }
                            }
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [
                                        if removable {
                                            (card_width - 34.0).max(60.0)
                                        } else {
                                            card_width
                                        },
                                        22.0,
                                    ],
                                    egui::Label::new(
                                        RichText::new(&file.name).size(theme::size::UI).color(colors.text),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&file.name);
                                if removable
                                    && ui
                                        .add(egui::Button::new("×").frame(false))
                                        .on_hover_text(tr("Убрать вложение"))
                                        .clicked()
                                {
                                    remove = Some(index);
                                }
                            });
                            ui.label(RichText::new(file.summary()).size(theme::size::CAPTION).color(
                                if file.truncated {
                                    colors.accent
                                } else {
                                    colors.muted
                                },
                            ));
                            if !removable && !file.text.is_empty() {
                                ui.collapsing(tr("Посмотреть текст"), |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("file-preview")
                                        .max_height(180.0)
                                        .show(ui, |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&file.text).size(theme::size::SMALL),
                                                )
                                                .wrap()
                                                .selectable(true),
                                            );
                                        });
                                });
                            }
                        });
                    });
            });
        }
    });
    remove
}

fn message_text(
    ui: &mut egui::Ui,
    m: &Message,
    font_size: f32,
    cache: &mut CommonMarkCache,
    caret: bool,
) {
    let colors = theme::current(ui.ctx());
    if m.role == "user" {
        ui.add(
            egui::Label::new(RichText::new(&m.content).size(font_size).color(colors.text))
                .wrap()
                .selectable(true),
        );
    } else {
        let width = ui.available_width();
        egui::ScrollArea::horizontal()
            .id_salt("message-content")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(width);
                // Inline `code` a little smaller than the text, on the code background.
                ui.style_mut().text_styles.insert(
                    egui::TextStyle::Monospace,
                    egui::FontId::monospace((font_size * crate::INLINE_CODE).max(12.0)),
                );
                ui.visuals_mut().code_bg_color = crate::code::background(&colors);
                let parts = crate::code::split(&m.content);
                let last = parts.len().saturating_sub(1);
                for (n, part) in parts.into_iter().enumerate() {
                    match part {
                        crate::code::Segment::Markdown(text) => {
                            // A caret at the end of text that is still being written.
                            let text = if caret && n == last {
                                std::borrow::Cow::Owned(format!("{}▍", text.trim_end()))
                            } else {
                                std::borrow::Cow::Borrowed(text)
                            };
                            if text.trim().is_empty() {
                                continue;
                            }
                            CommonMarkViewer::new()
                                .max_image_width(Some(width as usize))
                                .show(ui, cache, &text);
                        }
                        crate::code::Segment::Code { lang, code, .. } => {
                            ui.add_space(4.0);
                            crate::code::block(ui, ui.id().with(("code", n)), &lang, &code, font_size);
                        }
                    }
                }
            });
    }
}
fn window_drag(response: &egui::Response, ctx: &egui::Context) {
    if response.double_clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(
            !ctx.input(|i| i.viewport().maximized.unwrap_or(false)),
        ));
    } else if response.drag_started() {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}
fn window_control(ui: &mut egui::Ui, icon: u8, maximized: bool) -> egui::Response {
    let colors = theme::current(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 27.0), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(
            rect,
            5,
            if icon == 2 {
                colors.error
            } else {
                colors.surface
            },
        );
    }
    let stroke = egui::Stroke::new(
        1.4,
        if response.hovered() {
            colors.text
        } else {
            colors.muted
        },
    );
    let r = egui::Rect::from_center_size(rect.center(), egui::vec2(12.0, 12.0));
    match icon {
        0 => {
            ui.painter().line_segment(
                [
                    egui::pos2(r.left(), r.center().y),
                    egui::pos2(r.right(), r.center().y),
                ],
                stroke,
            );
        }
        1 => {
            if maximized {
                let back =
                    egui::Rect::from_min_size(r.min + egui::vec2(3.0, 0.0), egui::vec2(9.0, 9.0));
                ui.painter()
                    .rect_stroke(back, 0, stroke, egui::StrokeKind::Inside);
                let front =
                    egui::Rect::from_min_size(r.min + egui::vec2(0.0, 3.0), egui::vec2(9.0, 9.0));
                ui.painter().rect_filled(front, 0, colors.panel);
                ui.painter()
                    .rect_stroke(front, 0, stroke, egui::StrokeKind::Inside);
            } else {
                ui.painter()
                    .rect_stroke(r, 0, stroke, egui::StrokeKind::Inside);
            }
        }
        _ => {
            ui.painter()
                .line_segment([r.left_top(), r.right_bottom()], stroke);
            ui.painter()
                .line_segment([r.right_top(), r.left_bottom()], stroke);
        }
    }
    response
}

impl App {
    fn window_chrome(&mut self, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        egui::TopBottomPanel::top("window-chrome")
            .exact_height(42.0)
            .frame(
                egui::Frame::new()
                    .fill(colors.panel)
                    .inner_margin(egui::Margin::symmetric(12, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let total = ui.available_width();
                    ui.allocate_ui_with_layout(
                        egui::vec2((total - 120.0).max(300.0), 29.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            let title = ui.add_sized(
                                [85.0, 27.0],
                                egui::Label::new(
                                    RichText::new("loc.ai").size(theme::size::SMALL).color(colors.muted),
                                )
                                .sense(egui::Sense::click_and_drag()),
                            );
                            window_drag(&title, ctx);
                            let color = if self.ready && !self.connecting {
                                colors.green
                            } else {
                                colors.accent
                            };
                            ui.label(RichText::new("●").size(11.0).color(color));
                            ui.label(
                                RichText::new(if self.unloading {
                                    tr("Выгрузка…")
                                } else if self.connecting {
                                    tr("Загрузка…")
                                } else if self.ready {
                                    tr("Модель запущена")
                                } else {
                                    tr("Модель выключена")
                                })
                                .size(theme::size::SMALL)
                                .color(colors.text),
                            );
                            let label = if self.ready {
                                self.active_model
                                    .as_ref()
                                    .map(|m| m.label.clone())
                                    .unwrap_or_else(|| self.model_label())
                            } else {
                                self.model_label()
                            };
                            let name_width = if total < 1050.0 { 120.0 } else { 220.0 };
                            let model = ui
                                .add_sized(
                                    [name_width, 27.0],
                                    egui::Label::new(
                                        RichText::new(&label).size(theme::size::SMALL).color(colors.muted),
                                    )
                                    .truncate()
                                    .sense(egui::Sense::click_and_drag()),
                                )
                                .on_hover_text(&label);
                            window_drag(&model, ctx);
                            self.model_power_button(ui, ctx, false);
                            self.update_button(ui, ctx);
                            let gap = ui.allocate_response(
                                egui::vec2(ui.available_width().max(0.0), 27.0),
                                egui::Sense::click_and_drag(),
                            );
                            window_drag(&gap, ctx);
                        },
                    );
                    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    for (icon, tip, command) in [
                        (0, tr("Свернуть"), egui::ViewportCommand::Minimized(true)),
                        (
                            1,
                            tr("Развернуть / восстановить"),
                            egui::ViewportCommand::Maximized(!maximized),
                        ),
                        (2, tr("Закрыть окно"), egui::ViewportCommand::Close),
                    ] {
                        if window_control(ui, icon, maximized)
                            .on_hover_text(tip)
                            .clicked()
                        {
                            ctx.send_viewport_cmd(command);
                        }
                    }
                });
            });
    }
    fn window_resize(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let Some(p) = ctx.pointer_hover_pos() else {
            return;
        };
        let rect = ctx.viewport_rect();
        let edge = 5.0;
        let west = p.x < rect.left() + edge;
        let east = p.x > rect.right() - edge;
        let north = p.y < rect.top() + edge;
        let south = p.y > rect.bottom() - edge;
        use egui::{CursorIcon as C, ResizeDirection as D};
        let (direction, cursor) = match (west, east, north, south) {
            (true, _, true, _) => (D::NorthWest, C::ResizeNwSe),
            (_, true, true, _) => (D::NorthEast, C::ResizeNeSw),
            (true, _, _, true) => (D::SouthWest, C::ResizeNeSw),
            (_, true, _, true) => (D::SouthEast, C::ResizeNwSe),
            (true, _, _, _) => (D::West, C::ResizeHorizontal),
            (_, true, _, _) => (D::East, C::ResizeHorizontal),
            (_, _, true, _) => (D::North, C::ResizeVertical),
            (_, _, _, true) => (D::South, C::ResizeVertical),
            _ => return,
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
    fn reset_layout(&mut self) {
        self.store.layout = layout::Layout::default();
        self.layout_epoch += 1;
        self.panel_drag = None;
        self.persist();
    }
    fn move_panel(&mut self, kind: layout::PanelKind, dock: layout::Dock, pos: Option<[f32; 2]>) {
        self.store.layout.dock(kind, dock, pos);
        self.layout_epoch += 1;
        self.persist();
    }
    fn panel_header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, kind: layout::PanelKind) {
        let colors = self.store.settings.theme.palette();
        let title = match kind {
            layout::PanelKind::Chats => tr("Разговоры"),
            layout::PanelKind::Inspector => tr("Параметры"),
        };
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 60.0).max(60.0);
            let drag = ui
                .add_sized(
                    [width, 28.0],
                    egui::Label::new(
                        RichText::new(format!("⠿  {title}"))
                            .size(theme::size::UI)
                            .color(colors.muted),
                    )
                    .truncate()
                    .sense(egui::Sense::drag()),
                )
                .on_hover_text(tr(
                    "Перетащите к левому или правому краю. В центре — плавающая панель.",
                ))
                .on_hover_cursor(egui::CursorIcon::Grab);
            if drag.drag_started() {
                self.panel_drag = Some(kind);
            }
            egui::containers::menu::MenuButton::from_button(
                egui::Button::new("⋯").frame_when_inactive(false),
            )
            .ui(ui, |ui| {
                for (label, dock) in [
                    (tr("Закрепить слева"), layout::Dock::Left),
                    (tr("Закрепить справа"), layout::Dock::Right),
                    (tr("Плавающая панель"), layout::Dock::Floating),
                ] {
                    if ui.button(label).clicked() {
                        self.move_panel(kind, dock, None);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button(tr("Скрыть панель")).clicked() {
                    self.store.layout.panel_mut(kind).visible = false;
                    self.dirty = true;
                    ui.close();
                }
            });
        });
        ui.separator();
        ui.add_space(8.0);
        if self.panel_drag == Some(kind) {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
    fn panel_container(
        &mut self,
        ctx: &egui::Context,
        kind: layout::PanelKind,
        content: fn(&mut Self, &mut egui::Ui, &egui::Context),
    ) {
        let colors = self.store.settings.theme.palette();
        let state = self.store.layout.panel(kind).clone();
        // Smooth show/hide: the panel fades and its width animates over ~0.18s.
        let t = crate::motion::toggle(
            ctx,
            egui::Id::new(("panel-open", kind)),
            state.visible,
            0.18,
        );
        let t = crate::motion::ease_out(t);
        if !state.visible && t <= 0.001 {
            return;
        }
        let min_width = if kind == layout::PanelKind::Chats {
            190.0
        } else {
            250.0
        };
        let max_width = ((ctx.viewport_rect().width() - 320.0) / 2.0).clamp(min_width, 550.0);
        let frame = egui::Frame::new()
            .fill(colors.panel)
            .inner_margin(egui::Margin::symmetric(
                if kind == layout::PanelKind::Inspector {
                    20
                } else {
                    14
                },
                10,
            ))
            .stroke(egui::Stroke::new(0.5, colors.line));
        let id = egui::Id::new(("movable-panel", kind, state.dock, self.layout_epoch));
        if state.dock == layout::Dock::Floating {
            let viewport = ctx.viewport_rect();
            let pos = egui::pos2(
                state.floating_pos[0].clamp(
                    viewport.left(),
                    (viewport.right() - min_width).max(viewport.left()),
                ),
                state.floating_pos[1].clamp(
                    viewport.top() + 42.0,
                    (viewport.bottom() - 100.0).max(viewport.top() + 42.0),
                ),
            );
            let result = egui::Window::new(if kind == layout::PanelKind::Chats {
                tr("Разговоры")
            } else {
                tr("Параметры")
            })
            .id(id)
            .title_bar(false)
            .movable(false)
            .resizable(true)
            .collapsible(false)
            .constrain(true)
            .default_pos(pos)
            .default_size(state.floating_size)
            .min_size([min_width, 300.0])
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_opacity(t);
                self.panel_header(ui, ctx, kind);
                content(self, ui, ctx);
                ui.min_rect().size()
            });
            if let Some(result) = result {
                if self.store.layout.panel(kind).dock == state.dock {
                    let panel = self.store.layout.panel_mut(kind);
                    let pos = [result.response.rect.min.x, result.response.rect.min.y];
                    if panel
                        .floating_pos
                        .iter()
                        .zip(pos)
                        .any(|(a, b)| (*a - b).abs() > 0.5)
                    {
                        panel.floating_pos = pos;
                        self.dirty = true;
                    }
                    if let Some(size) = result.inner {
                        let size = [size.x, size.y];
                        if panel
                            .floating_size
                            .iter()
                            .zip(size)
                            .any(|(a, b)| (*a - b).abs() > 0.5)
                        {
                            panel.floating_size = size;
                            self.dirty = true;
                        }
                    }
                }
            }
        } else {
            let side = if state.dock == layout::Dock::Left {
                egui::SidePanel::left(id)
            } else {
                egui::SidePanel::right(id)
            };
            let result = side
                .default_width(state.width.clamp(min_width, max_width))
                .width_range(min_width..=max_width)
                .resizable(true)
                .show_separator_line(true)
                .frame(frame)
                .show(ctx, |ui| {
                    ui.set_opacity(t);
                    self.panel_header(ui, ctx, kind);
                    content(self, ui, ctx);
                });
            let width = result.response.rect.width();
            if t >= 1.0 && self.store.layout.panel(kind).dock == state.dock && (width - state.width).abs() > 0.5
            {
                self.store.layout.panel_mut(kind).width = width;
                self.dirty = true;
            }
        }
    }
    fn panel_drop_overlay(&mut self, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        let Some(kind) = self.panel_drag else {
            return;
        };
        let Some(pos) = ctx.pointer_interact_pos() else {
            if ctx.input(|i| i.pointer.any_released()) {
                self.panel_drag = None;
            }
            return;
        };
        let viewport = ctx.viewport_rect();
        let target = layout::Layout::drop_target(pos.x, viewport.left(), viewport.right());
        let edge = (viewport.width() * 0.2).clamp(100.0, 240.0);
        let zones = [
            (
                layout::Dock::Left,
                egui::Rect::from_min_max(
                    viewport.min + egui::vec2(4.0, 48.0),
                    egui::pos2(viewport.left() + edge, viewport.bottom() - 4.0),
                ),
                tr("Закрепить слева"),
            ),
            (
                layout::Dock::Right,
                egui::Rect::from_min_max(
                    egui::pos2(viewport.right() - edge, viewport.top() + 48.0),
                    viewport.max - egui::vec2(4.0, 4.0),
                ),
                tr("Закрепить справа"),
            ),
            (
                layout::Dock::Floating,
                egui::Rect::from_center_size(viewport.center(), egui::vec2(260.0, 70.0)),
                tr("Плавающая панель"),
            ),
        ];
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("panel-drop-preview"),
        ));
        for (dock, rect, label) in zones {
            painter.rect_filled(
                rect,
                10,
                Color32::from_rgba_unmultiplied(
                    colors.accent.r(),
                    colors.accent.g(),
                    colors.accent.b(),
                    if target == dock { 55 } else { 15 },
                ),
            );
            painter.rect_stroke(
                rect,
                10,
                egui::Stroke::new(
                    if target == dock { 2.0 } else { 1.0 },
                    if target == dock {
                        colors.accent
                    } else {
                        colors.muted
                    },
                ),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(theme::size::EMPHASIS),
                colors.text,
            );
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        ctx.request_repaint();
        if ctx.input(|i| i.pointer.any_released()) {
            self.panel_drag = None;
            let float_pos = if target == layout::Dock::Floating {
                Some([pos.x - 130.0, pos.y - 15.0])
            } else {
                None
            };
            self.move_panel(kind, target, float_pos);
        }
    }
    fn sidebar_contents(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        enum ChatAction {
            Rename(u64, String),
            Pin(u64),
            Delete(u64),
        }
        let mut chat_action = None;
        egui::TopBottomPanel::bottom("model-footer")
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| {
                ui.add_space(8.0);
                if !self.store.trash.is_empty()
                    && ui
                        .add_enabled(
                            !self.busy,
                            egui::Button::new(
                                RichText::new(tr("Восстановить удалённый чат")).size(theme::size::CAPTION),
                            )
                            .frame(false),
                        )
                        .clicked()
                {
                    self.store.restore_chat();
                    self.sync_chat();
                    self.persist();
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.busy, egui::Button::new(tr("Импорт")).frame(false))
                        .clicked()
                    {
                        self.import();
                    }
                    if ui
                        .add(egui::Button::new(tr("Экспорт")).frame(false))
                        .clicked()
                    {
                        self.export();
                    }
                });
            });
        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
            logo(ui);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("loc.ai")
                        .font(theme::figures(theme::size::TITLE))
                        .strong()
                        .color(colors.text),
                );
            });
        });
        ui.add_space(23.0);
        if flat_button(ui, tr("Чат"), !self.settings_open).clicked() {
            self.settings_open = false;
        }
        if flat_button(ui, tr("Настройки"), self.settings_open).clicked() {
            self.settings_open = true;
            self.store.layout.inspector.visible = true;
            self.dirty = true;
        }
        ui.add_space(14.0);
        ui.separator();
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Разговоры"))
                    .size(theme::size::EMPHASIS)
                    .color(colors.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.busy,
                        egui::Button::new(RichText::new("+").size(24.0)).frame(false),
                    )
                    .on_hover_text(tr("Новый разговор · Ctrl+N"))
                    .clicked()
                {
                    self.new_chat();
                }
            });
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text(tr("Поиск по чатам и сообщениям"))
                .font(egui::FontId::proportional(theme::size::UI))
                .margin(egui::vec2(10.0, 8.0))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        let active = self.store.active;
        let mut chosen = None;
        egui::ScrollArea::vertical()
            .id_salt("recent")
            .auto_shrink([false, false])
            .max_height(ui.available_height().max(40.0))
            .show(ui, |ui| {
                let mut ordered: Vec<_> = self.store.chats.iter().collect();
                ordered
                    .sort_by_key(|c| (std::cmp::Reverse(c.pinned), std::cmp::Reverse(c.updated)));
                let row_width = ui.available_width();
                for c in ordered {
                    if !c.matches(&self.search) {
                        continue;
                    }
                    ui.push_id(c.id, |ui| {
                        ui.horizontal(|ui| {
                            let title = format!(
                                "{}{}",
                                if c.pinned {
                                    "◆  "
                                } else if c.id == active {
                                    "•  "
                                } else {
                                    ""
                                },
                                c.title
                            );
                            let button_width = (row_width - 52.0).max(55.0);
                            let r = ui
                                .add_enabled_ui(!self.busy, |ui| {
                                    ui.add_sized(
                                        [button_width, 37.0],
                                        egui::Button::new(
                                            RichText::new(title).size(theme::size::UI).color(colors.text),
                                        )
                                        .fill(if c.id == active {
                                            colors.selection
                                        } else {
                                            Color32::TRANSPARENT
                                        })
                                        .stroke(egui::Stroke::NONE)
                                        .corner_radius(7)
                                        .right_text("")
                                        .truncate(),
                                    )
                                })
                                .inner
                                .on_hover_text(&c.title);
                            if r.clicked() {
                                chosen = Some(c.id);
                            }
                            ui.add_enabled_ui(!self.busy, |ui| {
                                egui::containers::menu::MenuButton::from_button(
                                    egui::Button::new(
                                        RichText::new("⋯").size(19.0).color(colors.muted),
                                    )
                                    .frame_when_inactive(false)
                                    .min_size(egui::vec2(32.0, 37.0)),
                                )
                                .ui(ui, |ui| {
                                    if ui.button(tr("Переименовать")).clicked() {
                                        chat_action =
                                            Some(ChatAction::Rename(c.id, c.title.clone()));
                                        ui.close();
                                    }
                                    if ui
                                        .button(if c.pinned {
                                            tr("Открепить")
                                        } else {
                                            tr("Закрепить")
                                        })
                                        .clicked()
                                    {
                                        chat_action = Some(ChatAction::Pin(c.id));
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button(tr("Удалить чат…")).clicked() {
                                        chat_action = Some(ChatAction::Delete(c.id));
                                        ui.close();
                                    }
                                });
                            });
                        });
                    });
                }
            });
        if let Some(id) = chosen {
            self.store.active = id;
            self.sync_chat();
            self.persist();
        }
        match chat_action {
            Some(ChatAction::Rename(id, title)) => self.rename_chat = Some((id, title)),
            Some(ChatAction::Pin(id)) => {
                if let Some(c) = self.store.chats.iter_mut().find(|c| c.id == id) {
                    c.pinned = !c.pinned;
                }
                self.persist();
            }
            Some(ChatAction::Delete(id)) => self.delete_chat = Some(id),
            None => {}
        }
    }
    fn inspector_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        ui.horizontal(|ui| {
            for (title, selected) in [
                (tr("Контекст"), !self.settings_open),
                (tr("Настройки"), self.settings_open),
            ] {
                let r = ui.add(
                    egui::Button::new(RichText::new(title).size(theme::size::EMPHASIS).color(if selected {
                        colors.text
                    } else {
                        colors.muted
                    }))
                    .frame(false),
                );
                if selected {
                    ui.painter().line_segment(
                        [
                            r.rect.left_bottom() + egui::vec2(0.0, 7.0),
                            r.rect.right_bottom() + egui::vec2(0.0, 7.0),
                        ],
                        egui::Stroke::new(2.5, colors.accent),
                    );
                }
                if r.clicked() {
                    self.settings_open = title == tr("Настройки");
                }
            }
        });
        ui.add_space(17.0);
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(("inspector-scroll", self.settings_open))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 16 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                ui.spacing_mut().interact_size.y = 34.0;
                ui.spacing_mut().slider_width = ui.available_width().max(32.0);
                ui.style_mut().text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(theme::size::UI));
                ui.style_mut().text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(theme::size::UI));
                ui.visuals_mut().selection.bg_fill = colors.selection;
                ui.visuals_mut().selection.stroke = egui::Stroke::new(1.0, colors.bg);
                ui.visuals_mut().widgets.active.bg_stroke.color = colors.accent;
                ui.visuals_mut().widgets.hovered.bg_stroke.color = colors.accent;
                let mut changed = false;
                    if self.settings_open {
                        section(ui,tr("Язык интерфейса"));
                        let mut language=self.store.settings.language;
                        egui::ComboBox::from_id_salt("interface-language").selected_text(match language {i18n::Language::Russian=>"Русский",i18n::Language::English=>"English"}).width(ui.available_width()-8.0).show_ui(ui,|ui| {
                            ui.selectable_value(&mut language,i18n::Language::Russian,"Русский");
                            ui.selectable_value(&mut language,i18n::Language::English,"English");
                        });
                        if language!=self.store.settings.language {
                            self.store.settings.language=language;
                            language.activate();
                            self.cache=CommonMarkCache::default();
                            self.persist();
                            ctx.request_repaint();
                        }
                        ui.add_space(8.0);ui.separator();
                        section(ui,tr("Оформление"));
                        self.theme_picker(ui,ctx);
                        ui.add_space(8.0);ui.separator();
                    }
                if !self.settings_open {
                    section(ui,tr("Модель"));
                    self.model_picker(ui,ctx);
                    ui.add_space(15.0);row(ui,"Temperature",&format!("{:.2}",self.store.settings.temperature));
                    changed|=num_slider(ui,&mut self.store.settings.temperature,0.0..=1.5,0.01).changed();
                    ui.add_space(10.0);row(ui,tr("Максимальный ответ"),&format!("{}",self.store.settings.max_tokens));
                    changed|=num_slider(ui,&mut self.store.settings.max_tokens,256..=8192,64.0).changed();
                    ui.add_space(16.0);
                    disclosure(ui, "system-instruction", tr("Системная инструкция"), |ui| {
                    changed|=ui.add(egui::TextEdit::multiline(&mut self.store.settings.system_prompt).font(egui::FontId::proportional(theme::size::UI)).margin(egui::vec2(10.0,9.0)).hint_text(tr("Например: отвечай по-русски, кратко и по делу.")).desired_rows(4).desired_width(f32::INFINITY)).changed();
                    });
                    disclosure(ui, "advanced-generation", tr("Дополнительные параметры"), |ui| {
                    ui.add_space(10.0);row(ui,"Top-p",&format!("{:.2}",self.store.settings.top_p));
                    changed|=num_slider(ui,&mut self.store.settings.top_p,0.05..=1.0,0.01).changed();
                    ui.add_space(10.0);row(ui,"Presence penalty",&format!("{:.2}",self.store.settings.presence_penalty));
                    changed|=num_slider(ui,&mut self.store.settings.presence_penalty,0.0..=2.0,0.05).changed();
                    ui.add(egui::Label::new(RichText::new(tr("Штраф за повтор уже встречавшихся слов. Высокие значения у Qwen вызывают переход на другой язык (например, вставки на китайском); попробуйте 0.5–1.0.")).size(theme::size::SMALL).color(colors.muted)).wrap());
                    });
                    ui.add_space(8.0);
                    let i = self.index();
                    let tokens = self.store.chats[i].last_tokens.max(self.used);
                    let b = self.context_breakdown(ui.ctx());
                    section(ui, tr("Окно контекста"));
                    row(ui, tr("Занято"), &format!("≈{} / {} · {:.0}%", compact_tokens(b.used()), compact_tokens(b.context), b.used() as f32 / b.context.max(1) as f32 * 100.0));
                    ui.add_space(6.0);
                    context_view(ui, &b, tokens);
                    ui.add_space(10.0);
                    self.context_size_picker(ui,ctx);
                    ui.add_space(8.0);
                    disclosure(ui, "computer-memory", tr("Память компьютера"), |ui| self.memory_panel(ui));
                    disclosure(ui, "generation-statistics", tr("Статистика генерации"), |ui| self.generation_statistics(ui));
                }
                    if self.settings_open{
                        ui.add_space(10.0);section(ui,tr("Масштаб интерфейса"));
                        ui.add(egui::Label::new(RichText::new(tr("Левый Ctrl + колесо · шаг 5%")) .size(theme::size::SMALL).color(colors.muted)).wrap());
                        let mut scale=(self.store.settings.ui_scale*100.0).round() as i32;
                        ui.horizontal(|ui| {
                            if ui.add_enabled(scale>65,egui::Button::new("−")).clicked(){scale=(scale-5).max(65);}
                            egui::ComboBox::from_id_salt("ui-scale-presets").selected_text(format!("{scale}%")).width(100.0).show_ui(ui,|ui| {
                                for percent in [65,75,85,90,100,110,125,150] {ui.selectable_value(&mut scale,percent,format!("{percent}%"));}
                            });
                            if ui.add_enabled(scale<150,egui::Button::new("+")).clicked(){scale=(scale+5).min(150);}
                        });
                        if scale!=(self.store.settings.ui_scale*100.0).round() as i32 {
                            self.store.settings.ui_scale=scale as f32/100.0;ctx.set_zoom_factor(self.store.settings.ui_scale);changed=true;
                        }
                        ui.add_space(10.0);row(ui,tr("Размер текста"),&format!("{:.0}",self.store.settings.font_size));
                        changed|=num_slider(ui,&mut self.store.settings.font_size,14.0..=24.0,1.0).changed();
                        section(ui, tr("Ширина транскрипта"));
                        let mut width = self.store.settings.transcript_width;
                        egui::ComboBox::from_id_salt("transcript-width")
                            .selected_text(if width <= 0.0 { tr("По ширине окна").to_string() } else { format!("{width:.0} px") })
                            .width((ui.available_width() - 8.0).max(64.0))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut width, 0.0, tr("По ширине окна"));
                                for value in [520, 640, 800, 960, 1120, 1280, 1440, 1600] {
                                    ui.selectable_value(&mut width, value as f32, format!("{value} px"));
                                }
                            });
                        if width != self.store.settings.transcript_width { self.store.settings.transcript_width = width; changed = true; }
                        ui.add(egui::Label::new(RichText::new(tr("Сообщения располагаются по центру и подстраиваются под узкое окно.")).size(theme::size::SMALL).color(colors.muted)).wrap());
                        ui.add_space(10.0);
                        if ui.checkbox(&mut self.store.settings.animations,tr("Анимации интерфейса")).changed() {
                            crate::motion::set_enabled(ctx,self.store.settings.animations);
                            changed=true;
                        }
                        ui.add(egui::Label::new(RichText::new(tr("Плавное появление сообщений, индикатор ответа и подсветка поля ввода.")).size(theme::size::SMALL).color(colors.muted)).wrap());
                        section(ui, tr("Значок модели в чате"));
                        let before = self.store.settings.model_icon;
                        egui::ComboBox::from_id_salt("model-icon")
                            .selected_text(tr(before.label()))
                            .width((ui.available_width() - 8.0).max(64.0))
                            .show_ui(ui, |ui| {
                                for icon in crate::icons::ModelIcon::ALL {
                                    ui.selectable_value(&mut self.store.settings.model_icon, icon, tr(icon.label()));
                                }
                            });
                        changed |= self.store.settings.model_icon != before;
                        ui.add(egui::Label::new(RichText::new(tr("Маленький анимированный значок рядом с именем модели.")).size(theme::size::SMALL).color(colors.muted)).wrap());
                        ui.add_space(10.0);
                        row(ui,tr("Размер значка"),&format!("{:.0} px",self.store.settings.model_icon_size));
                        changed|=num_slider(ui,&mut self.store.settings.model_icon_size,14.0..=48.0,1.0).changed();
                        ui.add_space(16.0);
                        disclosure(ui, "idle-settings", tr("Память и автовыгрузка"), |ui| {
                        let mut idle=self.store.settings.idle_unload_minutes;
                        egui::ComboBox::from_id_salt("idle-unload").selected_text(if idle==0 {tr("Автовыгрузка выключена").into()} else {lformat!("После {idle} мин простоя","After {idle} min idle")}).width(ui.available_width()-8.0).show_ui(ui,|ui| {
                            for (minutes,label) in [(0,tr("Выключена")),(5,tr("Через 5 минут")),(10,tr("Через 10 минут")),(15,tr("Через 15 минут")),(30,tr("Через 30 минут")),(60,tr("Через час"))] {ui.selectable_value(&mut idle,minutes,label);}
                        });
                        if idle!=self.store.settings.idle_unload_minutes {self.store.settings.idle_unload_minutes=idle;self.last_activity=Instant::now();changed=true;}
                        changed|=ui.checkbox(&mut self.store.settings.unload_on_exit,tr("Выгружать при закрытии окна")).changed();
                        ui.label(RichText::new(tr("Автовыгрузка ждёт окончания ответа. Для продолжения нажмите «Загрузить модель».")).size(theme::size::SMALL).color(colors.muted));
                        });
                        ui.add_space(8.0);
                        disclosure(ui, "storage-settings", tr("Хранение и подключение"), |ui| {
                        ui.label(RichText::new(tr("История сохраняется на этом ПК автоматически.")).size(theme::size::SMALL).color(colors.muted));
                        if ui.button(tr("Открыть папку истории")).clicked(){let _=std::process::Command::new("explorer.exe").arg(self.root.join("runtime/native-gui")).spawn();}
                        if ui.add_enabled(!self.busy&&!self.connecting,egui::Button::new(tr("Переподключиться"))).clicked(){self.connect(ctx);}

                        ui.label(RichText::new(if self.store.settings.unload_on_exit {tr("При закрытии модель будет выгружена.")} else {tr("Закрытие окна оставляет модель в памяти.")}).size(theme::size::SMALL).color(colors.muted));
                        });
                    }
                if changed {
                    ctx.style_mut(|s| { s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(self.store.settings.font_size)); });
                    self.dirty = true;
                }
                });
            });
    }
    fn change_theme(&mut self, selected: theme::Theme, ctx: &egui::Context) {
        if self.store.settings.theme == selected {
            return;
        }
        self.store.settings.theme = selected;
        selected.apply(ctx);
        self.cache = CommonMarkCache::default();
        self.persist();
    }
    fn theme_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut selected = self.store.settings.theme;
        egui::ComboBox::from_id_salt("dark-theme-choice")
            .selected_text(selected.label())
            .width(ui.available_width() - 8.0)
            .show_ui(ui, |ui| {
                for t in theme::Theme::ALL {
                    ui.selectable_value(&mut selected, t, t.label());
                }
            });
        if selected != self.store.settings.theme {
            self.change_theme(selected, ctx);
        }
    }
    fn model_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        let mut key = self.store.settings.selected_model.clone();
        let label = self.model_label();
        ui.add_enabled_ui(!self.busy && !self.connecting, |ui| {
            ui.horizontal(|ui| {
                let selector_width = (ui.available_width() - 42.0).max(64.0);
                egui::ComboBox::from_id_salt("model-choice")
                    .selected_text(RichText::new(label).size(theme::size::UI))
                    .truncate()
                    .width(selector_width)
                    .show_ui(ui, |ui| {
                        ui.set_max_width(360.0);
                        for engine in ["Strata", "LM Studio"] {
                            ui.add_space(4.0);
                            ui.label(RichText::new(engine).size(theme::size::SMALL).color(colors.muted));
                            if engine == "LM Studio"
                                && !self
                                    .models
                                    .iter()
                                    .any(|m| m.backend == backends::Backend::LmStudio)
                            {
                                ui.label(
                                    RichText::new(tr("Список LM Studio загружается вручную"))
                                        .size(theme::size::SMALL)
                                        .color(colors.muted),
                                );
                            }
                            for m in self.models.iter().filter(|m| m.engine_name() == engine) {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(format!(
                                                "{}{}",
                                                m.label,
                                                if m.vision {
                                                    tr(" · изображения")
                                                } else {
                                                    ""
                                                }
                                            ))
                                            .size(theme::size::UI),
                                        )
                                        .selected(key == m.key)
                                        .frame(false)
                                        .right_text("")
                                        .wrap()
                                        .min_size(egui::vec2(ui.available_width(), 34.0)),
                                    )
                                    .on_hover_text(&m.label)
                                    .clicked()
                                {
                                    key = m.key.clone();
                                    ui.close();
                                }
                            }
                        }
                    });
                let menu = ui
                    .add_sized([30.0, 34.0], egui::Button::new("⋯").frame(false))
                    .on_hover_text(tr("Действия модели"));
                egui::Popup::menu(&menu).show(|ui| {
                    if ui
                        .add_enabled(
                            !self.busy && !self.connecting,
                            egui::Button::new(
                                RichText::new(tr("Обновить модели LM Studio"))
                                    .size(theme::size::SMALL)
                                    .color(colors.muted),
                            )
                            .frame(false),
                        )
                        .on_hover_text(tr(
                            "Обновляет каталог и при необходимости запускает службу LM Studio",
                        ))
                        .clicked()
                    {
                        ui.close();
                        backends::refresh_lm_studio(
                            self.root.clone(),
                            self.tx.clone(),
                            ctx.clone(),
                        );
                    }
                });
            });
        });
        if key != self.store.settings.selected_model {
            self.select_model(key);
        }
        self.model_power(ui, ctx);
        if self.ready && !self.selected_model_ready() {
            if let Some(active) = &self.active_model {
                ui.label(
                    RichText::new(lformat!(
                        "Сейчас загружена: {}",
                        "Currently loaded: {}",
                        active.label
                    ))
                    .size(theme::size::SMALL)
                    .color(colors.muted),
                );
            }
            if ui
                .add_enabled(
                    !self.busy && !self.connecting,
                    egui::Button::new(tr("Выгрузить текущую модель")).frame(false),
                )
                .clicked()
            {
                self.unload(ctx);
            }
        }
    }
    /// "Update" in the title bar when a newer build of loc.ai is ready:
    /// the agent can build the app it runs in, and this swaps it in.
    fn update_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if crate::TEST_BUILD.load(Ordering::Relaxed) {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now - self.update_checked > 5.0 {
            self.update_checked = now;
            let exe = std::env::current_exe().unwrap_or_default();
            self.new_build = crate::update::newer_build(&crate::update::build_path(&self.root), &exe);
            ctx.request_repaint_after(Duration::from_secs(5));
        }
        let Some(built) = self.new_build else {
            return;
        };
        let colors = theme::current(ctx);
        let minutes = built.elapsed().map(|d| d.as_secs() / 60).unwrap_or(0);
        let tip = if self.busy {
            tr("Дождитесь конца ответа, затем обновите.").to_string()
        } else {
            lformat!(
                "Есть новая сборка loc.ai (собрана {} мин назад). Приложение перезапустится, чаты и загруженная модель сохранятся. Текущая версия уйдёт в папку desktop\\versions: закоммиченные версии хранятся всегда, промежуточные — 30 последних.",
                "A new loc.ai build is ready (built {} min ago). The app restarts; chats and the loaded model are kept. The current version moves to desktop\\versions: committed versions are kept for good, work-in-progress ones the last 30.",
                minutes
            )
        };
        let button = egui::Button::new(RichText::new(tr("Обновить")).size(theme::size::SMALL).color(colors.bg))
            .fill(colors.accent)
            .min_size(egui::vec2(0.0, 27.0));
        if ui.add_enabled(!self.busy, button).on_hover_text(tip).on_disabled_hover_text(tr("Дождитесь конца ответа, затем обновите.")).clicked() {
            self.persist();
            let exe = std::env::current_exe().unwrap_or_default();
            match crate::update::install_and_restart(&exe, &crate::update::build_path(&self.root)) {
                Ok(()) => {
                    self.updating = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(error) => self.error = Some(error),
            }
        }
    }
    fn model_power(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.model_power_button(ui, ctx, true);
    }
    fn model_power_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, full_width: bool) {
        let label = if self.unloading {
            tr("Выгрузка…")
        } else if self.connecting {
            tr("Загрузка…")
        } else if self.selected_model_ready() {
            tr("Выгрузить модель")
        } else {
            tr("Загрузить модель")
        };
        if ui
            .add_enabled(
                !self.busy && !self.connecting,
                egui::Button::new(RichText::new(label).size(theme::size::SMALL)).min_size(if full_width {
                    egui::vec2(ui.available_width(), 34.0)
                } else {
                    egui::vec2(136.0, 27.0)
                }),
            )
            .on_hover_text(if self.selected_model_ready() {
                tr("Освободить ОЗУ и видеопамять. История чатов сохранится.").to_string()
            } else {
                lformat!("Загрузить модель: {}", "Load model: {}", self.model_label())
            })
            .clicked()
        {
            if self.selected_model_ready() {
                self.unload(ctx);
            } else {
                self.connect(ctx);
            }
        }
    }
    /// Context window size for the selected model. Strata keeps it in its
    /// launch config, LM Studio per model in the settings; a loaded model is
    /// reloaded with the new size on request.
    fn context_size_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        let key = self.store.settings.selected_model.clone();
        let Some(model) = self.models.iter().find(|m| m.key == key).cloned() else {
            return;
        };
        let strata = model.backend == crate::backends::Backend::Strata;
        let configured = if strata {
            model.context
        } else {
            self.store.settings.context_sizes.get(&key).copied().unwrap_or(model.context)
        };
        let sizes: Vec<u64> = CONTEXT_SIZES
            .iter()
            .copied()
            .filter(|&n| model.max_context == 0 || n <= model.max_context)
            .collect();
        let mut chosen = configured;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Размер окна")).size(theme::size::SMALL).color(colors.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!self.busy && !self.connecting, |ui| {
                    egui::ComboBox::from_id_salt("context-size")
                        .selected_text(lformat!("{}K токенов", "{}K tokens", configured / 1024))
                        .width(130.0)
                        .show_ui(ui, |ui| {
                            for n in &sizes {
                                ui.selectable_value(&mut chosen, *n, lformat!("{}K токенов", "{}K tokens", n / 1024));
                            }
                        });
                });
            });
        });
        if chosen != configured {
            let saved = if strata {
                crate::backends::set_strata_context(&self.root, chosen)
            } else {
                self.store.settings.context_sizes.insert(key.clone(), chosen);
                self.persist();
                Ok(())
            };
            match saved {
                Ok(()) => {
                    if let Some(entry) = self.models.iter_mut().find(|m| m.key == key) {
                        if strata {
                            entry.context = chosen;
                        }
                    }
                }
                Err(e) => self.error = Some(lformat!("Не удалось изменить размер контекста: {}", "Could not change the context size: {}", e)),
            }
        }
        let loaded = self.active_model.as_ref().filter(|a| a.key == key).map(|a| a.context);
        let wanted = if strata {
            self.models.iter().find(|m| m.key == key).map_or(configured, |m| m.context)
        } else {
            self.store.settings.context_sizes.get(&key).copied().unwrap_or(model.context)
        };
        if let Some(current) = loaded.filter(|&c| c != wanted) {
            ui.add(egui::Label::new(RichText::new(lformat!(
                "Модель работает с окном {}K. Новый размер применится после перезапуска модели.",
                "The model runs with a {}K window. The new size applies after the model restarts.",
                current / 1024
            )).size(theme::size::SMALL).color(colors.accent)).wrap());
            if ui.add_enabled(!self.busy && !self.connecting, egui::Button::new(tr("Перезапустить модель"))).clicked() {
                self.connect(ctx);
            }
        }
        if wanted > 32768 {
            ui.add(egui::Label::new(RichText::new(tr("Большое окно занимает больше видеопамяти: генерация может замедлиться, а длинный запрос дольше обрабатывается.")).size(theme::size::SMALL).color(colors.muted)).wrap());
        }
    }
    /// Instrument strip in the header: VRAM, RAM, context and speed,
    /// dropped right to left as the window gets narrower.
    /// The breakdown of the open chat's next request, cached until the chat,
    /// its window or the settings that shape it change.
    pub(crate) fn context_breakdown(&self, ctx: &egui::Context) -> crate::context::Breakdown {
        use std::hash::{Hash, Hasher};
        let chat = &self.store.chats[self.index()];
        let agent = chat.agent.enabled;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.store.active, chat.messages.len(), chat.window_start, self.context, self.store.settings.max_tokens).hash(&mut h);
        (self.store.settings.system_prompt.len(), agent, chat.agent.read_only, chat.token_scale.to_bits()).hash(&mut h);
        if let Some(m) = chat.messages.last() {
            (m.content.len(), m.agent_wire.len(), m.attachments.len()).hash(&mut h);
        }
        let id = egui::Id::new(("context-breakdown", h.finish()));
        if let Some(b) = ctx.data(|d| d.get_temp::<std::sync::Arc<crate::context::Breakdown>>(id)) {
            return (*b).clone();
        }
        let tools = agent.then(|| crate::agent_tools::definitions(chat.agent.read_only).to_string());
        let b = crate::context::breakdown(
            &self.store.settings.system_prompt,
            tools.as_deref(),
            &chat.messages,
            chat.window_start,
            self.context,
            self.store.settings.max_tokens,
            chat.token_scale,
        );
        ctx.data_mut(|d| d.insert_temp(id, std::sync::Arc::new(b.clone())));
        b
    }
    fn instruments(&self, ui: &mut egui::Ui) {
        let colors = self.store.settings.theme.palette();
        let danger = ui.visuals().error_fg_color;
        let Some((count, width)) = gauge_fit(ui.available_width() - 12.0) else {
            return;
        };
        ui.spacing_mut().item_spacing.x = GAUGE_GAP;
        // Speed: live while generating, otherwise the last reply's.
        let speed = self.stats.tokens_per_s.filter(|v| v.is_finite() && *v > 0.0);
        let inner = ui.allocate_ui_with_layout(
            egui::vec2(SPEED_WIDTH, 42.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(42.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(tr("Скорость")).font(theme::figures(theme::size::CAPTION)).color(colors.muted));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.label(
                        RichText::new(speed.map_or("—".to_string(), |v| format!("{v:.0}")))
                            .font(theme::figures(theme::size::TITLE))
                            .color(if self.busy { colors.accent } else { colors.text }),
                    );
                    ui.label(RichText::new(tr("т/с")).font(theme::figures(theme::size::CAPTION)).color(colors.muted));
                });
            },
        );
        ui.interact(inner.response.rect, ui.id().with("gauge-speed"), egui::Sense::hover())
            .on_hover_text(if self.busy {
                tr("Скорость генерации текущего ответа, токенов в секунду")
            } else {
                tr("Скорость генерации последнего ответа, токенов в секунду")
            });
        if count < 1 {
            return;
        }
        let tokens = self.store.chats[self.index()].last_tokens.max(self.used);
        let fraction = (self.context > 0).then(|| (tokens as f32 / self.context as f32).clamp(0.0, 1.0));
        gauge(
            ui,
            width,
            tr("Контекст"),
            fraction.filter(|_| tokens > 0),
            usage_color(fraction.unwrap_or(0.0), &colors, danger),
            &format!("{} / {}", compact_tokens(tokens), compact_tokens(self.context)),
            &format!(
                "{}\n\n{}",
                context_summary(&self.context_breakdown(ui.ctx()), &colors),
                lformat!(
                    "Последний запрос по данным сервера: {} из {} токенов ({:.0}%).",
                    "Last request as reported by the server: {} of {} tokens ({:.0}%).",
                    tokens,
                    self.context,
                    fraction.unwrap_or(0.0) * 100.0
                )
            ),
        );
        let memory = |used: Option<f64>, total: Option<f64>| match (used, total) {
            (Some(u), Some(t)) if t > 0.0 && u.is_finite() => Some((u, t)),
            _ => None,
        };
        if count < 2 {
            return;
        }
        let ram = memory(self.resources.ram_used, self.resources.ram_total);
        gauge(
            ui,
            width,
            tr("ОЗУ"),
            ram.map(|(u, t)| (u / t) as f32),
            usage_color(ram.map_or(0.0, |(u, t)| (u / t) as f32), &colors, danger),
            &ram.map_or("—".into(), |(u, t)| lformat!("{u:.1} / {t:.0} ГиБ", "{u:.1} / {t:.0} GiB")),
            tr("Общая загрузка оперативной памяти компьютера. Обновление раз в 3 с."),
        );
        if count < 3 {
            return;
        }
        let vram = memory(self.resources.vram_used, self.resources.vram_total);
        gauge(
            ui,
            width,
            "VRAM",
            vram.map(|(u, t)| (u / t) as f32),
            vram.map_or(colors.green, |(u, t)| vram_color(u, t, &colors, danger)),
            &vram.map_or("—".into(), |(u, t)| lformat!("{u:.1} / {t:.0} ГиБ", "{u:.1} / {t:.0} GiB")),
            tr("Загрузка видеопамяти. Strata намеренно занимает почти всю карту; если свободно меньше 1 ГиБ, Windows может начать выгружать видеопамять и генерация замедлится."),
        );
    }
    fn header(&mut self, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        egui::TopBottomPanel::top("breadcrumb")
            .frame(
                egui::Frame::new()
                    .fill(colors.bg)
                    .inner_margin(egui::Margin::symmetric(25, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(42.0);
                    ui.label(RichText::new("/").size(19.0).color(colors.muted));
                    ui.label(
                        RichText::new(tr("Разговоры"))
                            .size(theme::size::EMPHASIS)
                            .color(colors.muted),
                    );
                    ui.label(RichText::new("›").color(colors.muted));
                    let title: String = self.store.chats[self.index()]
                        .title
                        .chars()
                        .take(34)
                        .collect();
                    // The title gives way to the instruments: it is cut with
                    // "…" (full on hover) before any gauge is dropped.
                    let icons = 4.0 * 25.0 + 18.0;
                    let title_room = (ui.available_width() - icons - INSTRUMENTS_FULL - 24.0).max(90.0);
                    ui.scope(|ui| {
                        ui.set_max_width(title_room);
                        ui.add(egui::Label::new(RichText::new(&title).size(theme::size::EMPHASIS).color(colors.text)).truncate())
                            .on_hover_text(&title);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if header_icon(ui, HeaderIcon::Search, tr("Поиск в открытом чате · Ctrl+F")).clicked() {
                            self.find.open = true;
                            self.find.focus = true;
                        }
                        let themes = header_icon(ui, HeaderIcon::Theme, tr("Темы"));
                        egui::Popup::menu(&themes).show(|ui| {
                            let current = self.store.settings.theme;
                            for t in theme::Theme::ALL {
                                if ui.selectable_label(t == current, t.label()).clicked() {
                                    self.change_theme(t, ctx);
                                    ui.close();
                                }
                            }
                        });
                        let panels = header_icon(ui, HeaderIcon::Panels, tr("Панели"));
                        egui::Popup::menu(&panels).show(|ui| {
                            self.dirty |= ui
                                .checkbox(&mut self.store.layout.chats.visible, tr("Разговоры"))
                                .changed();
                            self.dirty |= ui
                                .checkbox(&mut self.store.layout.inspector.visible, tr("Параметры"))
                                .changed();
                            ui.separator();
                            if ui.button(tr("Сбросить раскладку")).clicked() {
                                self.reset_layout();
                                ui.close();
                            }
                        });
                        let open = self.store.layout.inspector.visible;
                        if header_icon(ui, HeaderIcon::Inspector(open), if open { tr("Скрыть панель") } else { tr("Параметры") }).clicked() {
                            self.store.layout.inspector.visible = !open;
                            self.dirty = true;
                        }
                        ui.add_space(18.0);
                        self.instruments(ui);
                        // Loading shows a ticking timer in the status line and an
                        // empty chat; generation has the composer's progress line.
                    });
                });
            });
    }
    fn find_bar(&mut self, ctx: &egui::Context) {
        if !self.find.open {
            return;
        }
        let colors = self.store.settings.theme.palette();
        let id = egui::Id::new("in-chat-find-query");
        if ctx.memory(|m| m.has_focus(id)) {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::Enter)) {
                self.find.step(true);
                self.find.focus = true;
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                self.find.step(false);
                self.find.focus = true;
            }
        }
        egui::TopBottomPanel::top("in-chat-find-bar")
            .frame(
                egui::Frame::new()
                    .fill(colors.panel)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 165.0).max(80.0);
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.find.query)
                            .id(id)
                            .hint_text(tr("Найти в этом чате…"))
                            .font(egui::FontId::proportional(theme::size::EMPHASIS))
                            .desired_width(width),
                    );
                    if self.find.focus {
                        response.request_focus();
                        self.find.focus = false;
                    }
                    if response.changed() {
                        self.find.changed();
                    }
                    let count = if self.find.count == 0 {
                        "0 / 0".into()
                    } else {
                        format!("{} / {}", self.find.selected + 1, self.find.count)
                    };
                    ui.add_sized(
                        [58.0, 30.0],
                        egui::Label::new(RichText::new(count).size(theme::size::SMALL).color(colors.muted))
                            .truncate(),
                    );
                    if ui
                        .add_enabled(self.find.count > 0, egui::Button::new("↑").frame(false))
                        .on_hover_text(tr("Предыдущее · Shift+Enter"))
                        .clicked()
                    {
                        self.find.step(true);
                    }
                    if ui
                        .add_enabled(self.find.count > 0, egui::Button::new("↓").frame(false))
                        .on_hover_text(tr("Следующее · Enter"))
                        .clicked()
                    {
                        self.find.step(false);
                    }
                    if ui
                        .add(egui::Button::new("×").frame(false))
                        .on_hover_text(tr("Закрыть поиск · Esc"))
                        .clicked()
                    {
                        self.find.open = false;
                    }
                });
            });
    }
    /// Messages waiting for the current reply to end, each removable.
    fn queued_messages(&mut self, ui: &mut egui::Ui, i: usize) {
        if self.store.chats[i].queued.is_empty() {
            return;
        }
        let colors = self.store.settings.theme.palette();
        let mut remove = None;
        for (n, message) in self.store.chats[i].queued.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("В очереди")).size(theme::size::CAPTION).color(colors.accent));
                let mut text: String = message.content.lines().next().unwrap_or("").chars().take(90).collect();
                if text.is_empty() {
                    text = message.attachments.first().map(|a| a.name.clone()).unwrap_or_default();
                } else if message.attachments.len() > 0 {
                    text.push_str(&lformat!(" · файлов: {}", " · files: {}", message.attachments.len()));
                }
                ui.label(RichText::new(text).size(theme::size::SMALL).color(colors.muted));
                if ui.small_button("✕").on_hover_text(tr("Убрать из очереди")).clicked() {
                    remove = Some(n);
                }
            });
        }
        if !self.busy && self.error.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("После ошибки очередь не отправляется сама.")).size(theme::size::CAPTION).color(colors.muted));
                if ui.small_button(tr("Отправить сейчас")).clicked() {
                    // The queue goes out on the next frame once the error is gone.
                    self.error = None;
                }
            });
        }
        if let Some(n) = remove {
            let message = self.store.chats[i].queued.remove(n);
            // Nothing typed is lost: a removed message returns to the draft if it is empty.
            if self.store.chats[i].draft.trim().is_empty() && self.store.chats[i].draft_attachments.is_empty() {
                self.store.chats[i].draft = message.content;
                self.store.chats[i].draft_attachments = message.attachments;
            }
            self.persist();
        }
        ui.add_space(6.0);
    }
    fn composer(&mut self, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        egui::TopBottomPanel::bottom("input-area")
            .frame(
                egui::Frame::new()
                    .fill(colors.bg)
                    .inner_margin(egui::Margin::symmetric(25, 16)),
            )
            .show(ctx, |ui| {
                if self.image_viewer.is_open() { ui.disable(); }
                let error_shown = crate::motion::toggle(ctx, egui::Id::new("error-banner"), self.error.is_some(), 0.2);
                if let Some(err) = self.error.clone() {
                    ui.multiply_opacity(crate::motion::ease_out(error_shown));
                    egui::Frame::new()
                        .fill(colors.error)
                        .inner_margin(10)
                        .corner_radius(8)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(tr("Не удалось завершить действие"))
                                        .color(colors.accent),
                                );
                                if ui.small_button(tr("Скрыть")).clicked() {
                                    self.error = None;
                                }
                            });
                            egui::ScrollArea::vertical()
                                .max_height(90.0)
                                .show(ui, |ui| {
                                    ui.add(egui::Label::new(crate::i18n::diagnostic(&err)).wrap().selectable(true));
                                });
                        });
                    ui.add_space(7.0);
                    ui.set_opacity(1.0);
                }
                let i = self.index();
                let id = egui::Id::new("composer");
                self.queued_messages(ui, i);
                self.agent_controls(ui);
                let enter = !self.image_viewer.is_open() && ui.memory(|m| m.has_focus(id))
                    && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                let focus = crate::motion::toggle(ctx, id.with("focus-glow"), ui.memory(|m| m.has_focus(id)), 0.18);
                let busy_glow = if self.busy { 0.35 + 0.45 * crate::motion::pulse(ctx, 2.4) } else { 0.0 };
                let border = colors.line.lerp_to_gamma(colors.accent, focus.max(busy_glow));
                let composer_frame = egui::Frame::new()
                    .fill(colors.surface)
                    .stroke(egui::Stroke::new(1.1 + 0.3 * focus, border))
                    .corner_radius(13)
                    .inner_margin(15)
                    .show(ui, |ui| {
                        if !self.store.chats[i].draft_attachments.is_empty() {
                            let mut remove=None;
                            egui::ScrollArea::vertical().id_salt("draft-attachments").max_height(180.0).show(ui,|ui| {
                                remove=attachment_cards(ui,&self.store.chats[i].draft_attachments,&mut self.attachment_textures,&mut self.image_viewer,true);
                            });
                            if let Some(index)=remove {self.store.chats[i].draft_attachments.remove(index);self.persist();}
                            if self.store.chats[i].draft_attachments.iter().any(|a|a.image_data.is_some()) && !self.models.iter().find(|m|m.key==self.store.settings.selected_model).is_some_and(|m|m.vision) {
                                ui.label(RichText::new(tr("Для отправки изображений выберите модель с поддержкой зрения.")).size(theme::size::CAPTION).color(colors.accent));
                            }
                            ui.add_space(8.0);
                        }
                        if self.attachments_loading>0 {ui.horizontal(|ui|{ui.spinner();ui.label(RichText::new(tr("Читаю файлы…")).size(theme::size::SMALL).color(colors.muted));});}
                        ui.horizontal_top(|ui| {
                            ui.label(
                                RichText::new(">")
                                    .monospace()
                                    .size(21.0)
                                    .color(colors.accent),
                            );
                            let input = ui.add(
                                egui::TextEdit::multiline(&mut self.store.chats[i].draft)
                                    .id(id)
                                    .font(egui::FontId::proportional(self.store.settings.font_size))
                                    .hint_text(tr("Напишите сообщение…"))
                                    .desired_rows(2)
                                    .desired_width(f32::INFINITY)
                                    .frame(false)
                                    .interactive(true),
                            );
                            if input.changed() {
                                self.dirty = true;
                            }
                            if self.focus_input {
                                input.request_focus();
                                self.focus_input = false;
                            }
                        });
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let wide=ui.available_width()>=420.0;
                            let attach=composer_button(ui,ComposerIcon::Attach,if wide {Some(tr("Файлы"))}else{None},true,false)
                                .on_hover_text(tr("Прикрепить файлы или вставить картинку из буфера · Ctrl+V"));
                            egui::Popup::menu(&attach).show(|ui| {
                                if ui.button(tr("Выбрать файлы…")).clicked(){ui.close();self.attach_dialog(ctx);}
                                if ui.button(tr("Вставить картинку · Ctrl+V")).clicked(){ui.close();self.paste_image(ctx,true);}
                            });
                            let emoji = composer_button(ui,ComposerIcon::Emoji,None,true,false).on_hover_text(tr("Смайлики"));
                            if thinking_toggle(ui,self.store.settings.thinking,wide).on_hover_text(tr("Размышления: модель сначала думает, потом отвечает. Медленнее, но лучше на сложных задачах. Размышления тратят токены из «Макс. токенов» ответа.")).clicked() {
                                self.store.settings.thinking=!self.store.settings.thinking;
                                self.persist();
                            }
                            egui::Popup::menu(&emoji).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                                if let Some(symbol)=crate::emoji::picker(ui) {
                                    crate::emoji::insert(ctx,&mut self.store.chats[i].draft,symbol);
                                    self.dirty=true;
                                    self.focus_input=true;
                                    ui.close();
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui| {
                                if self.busy {
                                    if composer_button(ui,ComposerIcon::Stop,if wide {Some(tr("Остановить"))}else{None},self.reply_state!=reply_state::ReplyState::Stopping,false).on_hover_text(tr("Остановить ответ")).clicked(){
                                        self.request_stop();
                                    }
                                    let has_draft=!self.store.chats[i].draft.trim().is_empty() || !self.store.chats[i].draft_attachments.is_empty();
                                    if has_draft && self.attachments_loading==0 {
                                        if composer_button(ui,ComposerIcon::Send,if wide {Some(tr("В очередь"))}else{None},true,false).on_hover_text(tr("Отправить, когда закончится текущий ответ · Enter")).clicked() || enter {self.send(ctx);}
                                    }
                                } else {
                                    let has_images=self.store.chats[i].draft_attachments.iter().any(|a|a.image_data.is_some());
                                    let vision=self.active_model.as_ref().is_some_and(|m|m.vision);
                                    let enabled=self.selected_model_ready() && !self.connecting && self.attachments_loading==0 && (!has_images || vision)
                                        && (!self.store.chats[i].agent.enabled || !self.store.chats[i].agent.project.is_empty())
                                        && (!self.store.chats[i].draft.trim().is_empty() || !self.store.chats[i].draft_attachments.is_empty());
                                    let tip=if !self.selected_model_ready() {tr("Сначала загрузите выбранную модель")}else if self.store.chats[i].agent.enabled && self.store.chats[i].agent.project.is_empty() {tr("Выберите проект для работы агента")}else if has_images && !vision {tr("Для картинки выберите модель с поддержкой изображений")}else if self.attachments_loading>0 {tr("Дождитесь чтения вложений")}else{tr("Отправить сообщение · Enter")};
                                    if composer_button(ui,ComposerIcon::Send,if wide {Some(tr("Отправить"))}else{None},enabled,true).on_hover_text(tip).clicked() || enter {self.send(ctx);}
                                }
                                let chat=&self.store.chats[i];
                                if !chat.draft.trim().is_empty() || !chat.draft_attachments.is_empty() {
                                    let context=self.models.iter().find(|m|m.key==self.store.settings.selected_model).map(|m|m.context).unwrap_or(self.context);
                                    let (_,budget)=crate::context::reply_budget(context,self.store.settings.max_tokens);
                                    let system=if self.store.settings.system_prompt.trim().is_empty() {0} else {crate::context::draft_tokens(&self.store.settings.system_prompt,&[])};
                                    let need=crate::context::scaled(crate::context::draft_tokens(&chat.draft,&chat.draft_attachments)+system,chat.token_scale);
                                    let danger=ui.visuals().error_fg_color;
                                    let color=if need>budget {danger} else if need*10>budget*7 {colors.accent} else {colors.muted};
                                    ui.label(RichText::new(lformat!("~{} ток.","~{} tokens",compact_tokens(need))).font(theme::figures(theme::size::SMALL)).color(color))
                                        .on_hover_text(if need>budget {
                                            lformat!("Сообщение не поместится в контекст модели: примерно {} из {} токенов. Сократите текст или вложения.","The message will not fit into the model context: about {} of {} tokens. Shorten the text or attachments.",need,budget)
                                        } else {
                                            lformat!("Примерная длина сообщения: {} из {} токенов, доступных для запроса.","Approximate message length: {} of {} tokens available for the request.",need,budget)
                                        });
                                }
                                if wide && ui.available_width()>155.0 {ui.label(RichText::new(tr("Shift+Enter — перенос")).size(theme::size::CAPTION).color(colors.muted));}
                            });
                        });
                    });
                if self.busy {
                    crate::motion::progress_line(ui.painter(), composer_frame.response.rect, 13.0, colors.accent);
                }
                ui.add_space(7.0);
                self.reply_status(ui);
            });
    }
    /// Seconds since the model load began; repaints once a second while
    /// loading so the readout ticks without continuous animation.
    fn loading_elapsed(&self, ctx: &egui::Context) -> Option<u64> {
        let started = self.connect_started.filter(|_| self.connecting)?;
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        Some(started.elapsed().as_secs())
    }
    /// Shown in an empty chat while the model loads. Static apart from the
    /// once-a-second timer; progress is visible on the RAM/VRAM gauges.
    fn loading_screen(&self, ui: &mut egui::Ui, seconds: u64) {
        let colors = self.store.settings.theme.palette();
        ui.add_space((ui.available_height() * 0.23).max(15.0));
        ui.vertical_centered(|ui| {
            ui.horizontal(|ui| { ui.add_space((ui.available_width() / 2.0 - 22.0).max(0.0)); star(ui, 44.0); });
            ui.add_space(20.0);
            ui.label(RichText::new(self.model_label()).size(theme::size::TITLE).color(colors.text));
            ui.add_space(6.0);
            ui.label(RichText::new(tr("Загружается в память")).size(theme::size::EMPHASIS).color(colors.muted));
            ui.add_space(14.0);
            ui.label(RichText::new(clock_duration(seconds)).font(theme::figures(theme::size::DISPLAY)).color(colors.accent));
            ui.add_space(18.0);
            ui.label(RichText::new(tr("Модель читается с диска в оперативную память и видеопамять. Это может занять несколько минут; ход загрузки видно по приборам ОЗУ и VRAM вверху.")).size(theme::size::SMALL).color(colors.muted));
        });
    }
    fn reply_status(&self, ui: &mut egui::Ui) {
        let colors = self.store.settings.theme.palette();
        let active = self.reply_state != reply_state::ReplyState::Idle;
        let loading = if active { None } else { self.loading_elapsed(ui.ctx()) };
        let status = if active {
            tr(self.reply_state.label()).to_string()
        } else {
            crate::i18n::diagnostic(&self.status)
        };
        ui.horizontal_wrapped(|ui| {
            if self.busy {
                crate::motion::dots(ui, colors.accent, 14.0);
            }
            if let Some(seconds) = loading {
                ui.label(RichText::new("●").size(11.0).color(colors.accent));
                ui.label(RichText::new(clock_duration(seconds)).font(theme::figures(theme::size::UI)).color(colors.text));
            }
            ui.label(RichText::new(status).size(theme::size::UI).color(if active {
                colors.text
            } else {
                colors.muted
            }));
            if active {
                let has_text = self.store.chats[self.index()]
                    .messages
                    .last()
                    .is_some_and(|m| m.role == "assistant" && !m.content.is_empty());
                let speed = if matches!(
                    self.reply_state,
                    reply_state::ReplyState::Processing
                        | reply_state::ReplyState::Working
                        | reply_state::ReplyState::Approval
                ) || !has_text
                {
                    None
                } else {
                    self.stats
                        .tokens_per_s
                        .filter(|v| v.is_finite() && *v >= 0.0)
                };
                ui.label(RichText::new("·").color(colors.muted));
                ui.label(
                    RichText::new(
                        speed
                            .map(|v| format!("{v:.1} t/s"))
                            .unwrap_or_else(|| "— t/s".into()),
                    )
                    .monospace()
                    .size(theme::size::UI)
                    .color(colors.accent),
                )
                .on_hover_text(if self.busy {
                    tr("Скорость генерации за последние 2 секунды")
                } else {
                    tr("Средняя скорость завершённого ответа")
                });
                let elapsed = if self.busy {
                    self.request_started
                        .map(|t| t.elapsed().as_secs_f64())
                        .unwrap_or(0.0)
                } else {
                    self.stats.elapsed_s
                };
                ui.label(RichText::new("·").color(colors.muted));
                ui.label(
                    RichText::new(lformat!("{elapsed:.1} с", "{elapsed:.1} s"))
                        .size(theme::size::UI)
                        .color(colors.muted),
                );
            }
        });
    }
    fn generation_statistics(&self, ui: &mut egui::Ui) {
        let colors = self.store.settings.theme.palette();
        let available = self.busy
            || self.stats.output_tokens.is_some()
            || self.stats.prompt_tokens.is_some()
            || self.stats.tokens_per_s.is_some()
            || self.stats.ttft_s.is_some();
        let state = if self.busy {
            tr(self.reply_state.label())
        } else if !available {
            tr("Пока нет данных ответа")
        } else if self.reply_state == reply_state::ReplyState::Stopped {
            tr("Последний ответ · остановлен")
        } else if self.reply_state == reply_state::ReplyState::Failed {
            tr("Последний ответ · ошибка")
        } else {
            tr("Последний ответ")
        };
        ui.add(
            egui::Label::new(RichText::new(state).size(theme::size::SMALL).color(if self.busy {
                colors.accent
            } else {
                colors.muted
            }))
            .wrap(),
        );
        let show_speed = !self.busy || self.reply_state == reply_state::ReplyState::Generating;
        let speed = self
            .stats
            .tokens_per_s
            .filter(|_| show_speed)
            .map(|v| {
                format!(
                    "{v:.1} t/s{}",
                    if self.stats.speed_source == "client" {
                        " (GUI)"
                    } else {
                        ""
                    }
                )
            })
            .unwrap_or_else(|| "—".into());
        metric_row(
            ui,
            if self.busy {
                tr("Текущая скорость")
            } else {
                tr("Средняя скорость")
            },
            &speed,
            true,
        );
        if !available {
            return;
        }
        if self.busy {
            if let Some(v) = self.stats.mean_tokens_per_s {
                row(ui, tr("Средняя за ответ"), &format!("{v:.1} t/s"));
            }
        }
        let elapsed = if self.busy {
            self.request_started
                .map(|t| t.elapsed().as_secs_f64())
                .unwrap_or(0.0)
        } else {
            self.stats.elapsed_s
        };
        row(
            ui,
            tr("Время ответа"),
            &lformat!("{elapsed:.1} с", "{elapsed:.1} s"),
        );
        row(
            ui,
            tr("До первого токена"),
            &self
                .stats
                .ttft_s
                .map(|v| lformat!("{v:.2} с", "{v:.2} s"))
                .unwrap_or_else(|| "—".into()),
        );
        row(
            ui,
            tr("Вход / выход"),
            &lformat!(
                "{} / {} ток.",
                "{} / {} tokens",
                self.stats
                    .prompt_tokens
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "—".into()),
                self.stats
                    .output_tokens
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "—".into())
            ),
        );
        if let Some(n) = self.stats.cached_tokens {
            row(ui, tr("Из кэша"), &lformat!("{n} ток.", "{n} tokens"));
        }
        if let Some(n) = self.stats.prompt_per_s {
            row(ui, tr("Обработка запроса"), &format!("{n:.0} t/s"));
        }
    }
    fn memory_panel(&self, ui: &mut egui::Ui) {
        let colors = self.store.settings.theme.palette();
        fn amount(used: Option<f64>, total: Option<f64>) -> String {
            match (used, total) {
                (Some(u), Some(t)) => lformat!("{u:.1} / {t:.1} ГиБ", "{u:.1} / {t:.1} GiB"),
                _ => "—".into(),
            }
        }
        row(
            ui,
            tr("ОЗУ"),
            &amount(self.resources.ram_used, self.resources.ram_total),
        );
        memory_meter(ui, self.resources.ram_used, self.resources.ram_total);
        row(
            ui,
            tr("Видеопамять"),
            &amount(self.resources.vram_used, self.resources.vram_total),
        );
        memory_meter(ui, self.resources.vram_used, self.resources.vram_total);
        if let Some(n) = self.resources.arena_mib {
            row(
                ui,
                tr("Эксперты в ОЗУ"),
                &lformat!("{:.2} ГиБ", "{:.2} GiB", n as f64 / 1024.0),
            );
            if n < 16640
                && self.ready
                && self
                    .active_model
                    .as_ref()
                    .is_some_and(|m| m.backend == backends::Backend::Strata)
            {
                ui.label(
                    RichText::new(tr(
                        "Частичный кеш экспертов: возможны чтения с диска и снижение скорости.",
                    ))
                    .size(theme::size::SMALL)
                    .color(colors.accent),
                );
            }
        }
        if let Some(n) = self.resources.gpu_cache_mib {
            row(
                ui,
                tr("Эксперты в VRAM"),
                &lformat!("{:.2} ГиБ", "{:.2} GiB", n as f64 / 1024.0),
            );
        }
        if let Some(n) = self.resources.commit_free {
            row(
                ui,
                tr("Доступно для выделения"),
                &lformat!("{n:.1} ГиБ", "{n:.1} GiB"),
            ).on_hover_text(tr("Оставшийся лимит выделения памяти Windows с учётом ОЗУ и файла подкачки. Это не свободная физическая ОЗУ."));
        }
        ui.label(
            RichText::new(tr(
                "ОЗУ и VRAM — общая загрузка системы. Обновление раз в 3 с.",
            ))
            .size(theme::size::SMALL)
            .color(colors.muted),
        );
    }
    fn chat_dialogs(&mut self, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        if let Some((id, mut title)) = self.rename_chat.clone() {
            let mut done = false;
            let mut cancel = false;
            egui::Window::new(tr("Переименовать чат"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.add(egui::TextEdit::singleline(&mut title).desired_width(300.0));
                    ui.horizontal(|ui| {
                        done = ui
                            .add_enabled(
                                !title.trim().is_empty(),
                                egui::Button::new(tr("Сохранить")),
                            )
                            .clicked();
                        cancel = ui.button(tr("Отмена")).clicked();
                    });
                });
            if done {
                if let Some(c) = self.store.chats.iter_mut().find(|c| c.id == id) {
                    c.title = title.trim().to_owned();
                }
                self.rename_chat = None;
                self.persist();
            } else if cancel {
                self.rename_chat = None;
            } else {
                self.rename_chat = Some((id, title));
            }
        }
        if let Some(id) = self.delete_chat {
            let mut yes = false;
            let mut no = false;
            let title = self
                .store
                .chats
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.title.as_str())
                .unwrap_or(tr("Чат"));
            egui::Window::new(tr("Удалить чат?"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_max_width(340.0);
                    ui.label(title);
                    ui.label(
                        RichText::new(tr(
                            "Чат можно будет восстановить кнопкой под списком разговоров.",
                        ))
                        .size(theme::size::SMALL)
                        .color(colors.muted),
                    );
                    ui.horizontal(|ui| {
                        yes = ui
                            .add_enabled(!self.busy, egui::Button::new(tr("Удалить")))
                            .clicked();
                        no = ui.button(tr("Отмена")).clicked();
                    });
                });
            if yes {
                self.store.delete_chat(id);
                self.delete_chat = None;
                self.sync_chat();
                self.persist();
            }
            if no {
                self.delete_chat = None;
            }
        }
    }
    fn conversation(&mut self, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        let can_reply = self.selected_model_ready();
        enum Action {
            UndoAgent(usize, usize),
            Edit(usize, String),
            SaveEdit(usize, String),
            CancelEdit,
            Retry(usize),
            Version(usize, usize),
            ExecutePlan,
            UndoAllAgent(usize),
        }
        // Discard only the old wheel momentum after an explicit jump. A new
        // wheel event or mouse press gives scrolling back to the user at once.
        if let Some(chat) = self.scroll_follow_request {
            let cancel = chat != self.store.active
                || ctx.input(|i| i.raw_scroll_delta.y != 0.0 || i.pointer.any_pressed());
            if cancel {
                self.scroll_follow_request = None;
            } else {
                let settling = ctx.input_mut(|i| {
                    let remaining = i.smooth_scroll_delta.y != 0.0;
                    i.smooth_scroll_delta.y = 0.0;
                    remaining
                });
                if !settling {
                    self.scroll_follow_request = None;
                }
            }
        }
        self.find.sync(self.store.active);
        let query = if self.find.open {
            self.find.query.clone()
        } else {
            String::new()
        };
        let searching = !query.is_empty();
        let selected = self.find.selected;
        let mut found = vec![];
        let mut action = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(colors.bg).inner_margin(egui::Margin::symmetric(26, 20)))
            .show(ctx, |ui| {
                let i = self.index();
                if self.store.chats[i].messages.is_empty() {
                    if let Some(seconds) = self.loading_elapsed(ctx) {
                        self.loading_screen(ui, seconds);
                        return;
                    }
                    ui.add_space((ui.available_height() * 0.23).max(15.0));
                    ui.vertical_centered(|ui| {
                        ui.horizontal(|ui| { ui.add_space((ui.available_width() / 2.0 - 22.0).max(0.0)); star(ui,44.0); });
                        ui.add_space(20.0);
                        ui.label(RichText::new(tr("Начнём разговор?")).size(theme::size::DISPLAY).color(colors.text));
                        ui.add_space(10.0);
                        ui.label(RichText::new(tr("Локальная модель. Ваше пространство.")).size(theme::size::EMPHASIS).color(colors.muted));
                        ui.add_space(20.0);
                        ui.label(RichText::new(tr("История сохраняется автоматически на этом компьютере.")).size(theme::size::SMALL).color(colors.muted));
                    });
                    return;
                }
                let scroll=egui::ScrollArea::vertical().id_salt(("thread",self.store.active))
                    .auto_shrink([false,false]).stick_to_bottom(!searching).show(ui, |ui| {
                    let available = ui.available_width();
                    let full = transcript_width(available, self.store.settings.transcript_width);
                    let column_rect = egui::Rect::from_min_size(ui.cursor().min + egui::vec2((available - full) * 0.5, 0.0), egui::vec2(full, ui.available_height()));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(column_rect).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
                    ui.set_width(full);
                    let geometry_id = egui::Id::new(("history-geometry", self.store.active));
                    let mut geometry = ctx.data_mut(|d| d.remove_temp::<crate::history_layout::HistoryLayout>(geometry_id)).unwrap_or_default();
                    geometry.prepare(full, self.store.settings.font_size, ctx.pixels_per_point(), i18n::english(), self.busy, can_reply, self.store.chats[i].messages.len());
                    let selecting_text = ctx.input(|i| i.pointer.any_down() && i.pointer.press_origin().is_some_and(|p| ui.clip_rect().contains(p)));
                    for (n,m) in self.store.chats[i].messages.iter().enumerate() {
                        let cacheable = !searching && self.editing.is_none() && !selecting_text
                            && !(self.busy && n+1 == self.store.chats[i].messages.len())
                            && m.attachments.is_empty() && m.agent_actions.is_empty() && !m.content.is_empty() && !m.content.contains("![")
                            // The reasoning card opens and closes, changing the height.
                            && m.reasoning.is_empty();
                        let signature = if cacheable {
                            use std::hash::{Hash, Hasher};
                            let mut hash = std::collections::hash_map::DefaultHasher::new();
                            (&m.role, &m.content, &m.model_name, m.interrupted, m.versions.len(), m.version_index).hash(&mut hash);
                            // The plan button shows only on the last plan while plan-first is on.
                            (m.plan, self.store.chats[i].agent.plan_first && self.store.chats[i].agent.enabled).hash(&mut hash);
                            m.stats.as_ref().map(|s| stats_line(s,s.elapsed_s)).hash(&mut hash);
                            // The icon beside the model name sets the header row's height.
                            (self.store.settings.model_icon_size.to_bits(), self.store.settings.model_icon).hash(&mut hash);
                            hash.finish()
                        } else { 0 };
                        if cacheable && geometry.skip(ui, n, signature) { continue; }
                        let rendered = ui.push_id((self.store.active,n), |ui| {
                            let user = m.role == "user";
                            let streaming = self.busy && n+1 == self.store.chats[i].messages.len();
                            let max_width = if user { (full * 0.78).min(660.0) } else if self.store.settings.transcript_width > 0.0 { full * 0.94 } else { (full * 0.94).min(920.0) };
                            let width = if user && self.editing.as_ref().is_none_or(|(index,_)| *index != n) {
                                let size = ui.fonts_mut(|f| f.layout(m.content.clone(), egui::FontId::proportional(self.store.settings.font_size),colors.text,(max_width-32.0).max(80.0))).size();
                                (size.x+32.0).max(210.0).min(max_width)
                            } else { max_width };
                            ui.allocate_ui_with_layout(egui::vec2(full,0.0),egui::Layout::top_down(if user {egui::Align::Max} else {egui::Align::Min}), |ui| {
                                let bubble = egui::Frame::new().fill(if user {colors.user} else {Color32::TRANSPARENT})
                                    .stroke(egui::Stroke::NONE)
                                    .corner_radius(14).inner_margin(16).show(ui, |ui| {
                                    ui.set_width((width-32.0).max(70.0));
                                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                        ui.horizontal(|ui| {
                                            if !user {
                                                // Moves only while this answer is being written.
                                                let live = self.busy && n + 1 == self.store.chats[i].messages.len();
                                                model_icon(ui,self.store.settings.model_icon_size,self.store.settings.model_icon,live);
                                            }
                                            ui.add(egui::Label::new(RichText::new(if user {tr("Вы")} else if m.model_name.is_empty() {tr("Ассистент")} else {&m.model_name})
                                                .size((self.store.settings.font_size-3.0).clamp(14.0,20.0)).color(if user {colors.accent} else {colors.muted})).truncate());
                                        });
                                        ui.add_space(4.0);
                                        if let Some((index,text)) = &mut self.editing {
                                            if *index == n {
                                                ui.add(egui::TextEdit::multiline(text).font(egui::FontId::proportional(self.store.settings.font_size)).desired_width(f32::INFINITY).desired_rows(3));
                                                ui.label(RichText::new(tr("Продолжение появится в новой ветке. Исходный чат сохранится.")).size((self.store.settings.font_size-3.0).clamp(14.0,20.0)).color(colors.muted));
                                                ui.horizontal_wrapped(|ui| {
                                                    if ui.add_enabled(can_reply && !self.busy && !self.connecting && (!text.trim().is_empty() || !m.attachments.is_empty()),egui::Button::new(tr("Отправить правку"))).clicked(){action=Some(Action::SaveEdit(n,text.clone()));}
                                                    if ui.small_button(tr("Отмена")).clicked(){action=Some(Action::CancelEdit);}
                                                });
                                                return;
                                            }
                                        }
                                        if !m.attachments.is_empty() {attachment_cards(ui,&m.attachments,&mut self.attachment_textures,&mut self.image_viewer,false);ui.add_space(7.0);}
                                        if !m.reasoning.is_empty() {
                                            let thinking_now = streaming && m.content.is_empty() && m.agent_actions.is_empty();
                                            reasoning_block(ui, egui::Id::new(("reasoning", self.store.active, n, m.version_index)), &m.reasoning, thinking_now, self.store.settings.font_size);
                                        }
                                        if !m.agent_actions.is_empty() {if let Some(a)=crate::agent_ui::cards(ui,&m.agent_actions,self.busy){action=Some(Action::UndoAgent(n,a));}ui.add_space(5.0);}
                                        if !m.agent_actions.is_empty() && !streaming && crate::agent_changes::panel(ui, egui::Id::new(("agent-changes", self.store.active, n, m.version_index)), &m.agent_actions, self.busy) {action=Some(Action::UndoAllAgent(n));}
                                        if m.content.is_empty() && m.attachments.is_empty() {
                                            ui.horizontal(|ui| {
                                                if streaming {crate::motion::dots(ui,colors.accent,(self.store.settings.font_size-2.0).clamp(14.0,22.0));}
                                                ui.label(RichText::new(if self.busy && n+1==self.store.chats[i].messages.len() {tr(self.reply_state.label())} else if m.interrupted {tr("Ответ прерван")} else {tr("Готовлю ответ…")}).color(colors.muted));
                                            });
                                        } else {
                                            let font_size=self.store.settings.font_size;
                                            let caret=streaming && !searching;
                                            let render=|ui:&mut egui::Ui|message_text(ui,m,font_size,&mut self.cache,caret);
                                            if searching {found.extend(find::highlight(ui,&query,selected,found.len(),render));}
                                            else {let mut render=render;render(ui);}
                                        }
                                        if let Some(stats)=&m.stats {
                                            if !self.busy || n+1<self.store.chats[i].messages.len() {
                                                ui.add_space(5.0);
                                                stats_fields(ui,stats);
                                            }
                                        }
                                        if m.plan && !self.busy && n+1==self.store.chats[i].messages.len() && self.store.chats[i].agent.enabled && self.store.chats[i].agent.plan_first && !m.content.is_empty() {
                                            ui.add_space(10.0);
                                            ui.horizontal_wrapped(|ui| {
                                                let go=egui::Button::new(RichText::new(tr("Выполнить план")).size(theme::size::EMPHASIS).color(colors.bg)).fill(colors.accent).corner_radius(9).min_size(egui::vec2(0.0,34.0));
                                                if ui.add_enabled(can_reply && !self.connecting, go).on_hover_text(tr("Агент начнёт работу строго по этому плану")).clicked() {action=Some(Action::ExecutePlan);}
                                                ui.add_space(6.0);
                                                ui.label(RichText::new(tr("или напишите, что поменять в плане")).size(theme::size::SMALL).color(colors.muted));
                                            });
                                        }
                                        if m.interrupted && !m.content.is_empty() {ui.label(RichText::new(tr("Ответ прерван; текст сохранён")).size((self.store.settings.font_size-3.0).clamp(14.0,20.0)).color(colors.muted));}
                                    });
                                });
                                // Actions stay readable but quiet; hovering the message brings them forward.
                                let area = ui.max_rect();
                                let zone = egui::Rect::from_min_max(egui::pos2(area.left(), bubble.response.rect.top()), egui::pos2(area.right(), bubble.response.rect.bottom() + 44.0));
                                let last = n + 1 == self.store.chats[i].messages.len();
                                let hovered = ui.rect_contains_pointer(zone);
                                let reveal = crate::motion::toggle(ctx, ui.id().with("actions-reveal"), last || hovered, 0.15);
                                let time_shown = crate::motion::toggle(ctx, ui.id().with("time-reveal"), hovered, 0.15);
                                ui.allocate_ui_with_layout(egui::vec2(width,0.0),egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),|ui| {
                                    ui.multiply_opacity(0.45 + 0.55 * reveal);
                                    if !m.content.is_empty() && ui.add(egui::Button::new(RichText::new(tr("Копировать")).size((self.store.settings.font_size-3.0).clamp(14.0,20.0)).color(colors.muted)).frame(false)).clicked() {ctx.copy_text(m.content.clone());}
                                    if !self.busy {
                                        if user {
                                            if ui.add(egui::Button::new(RichText::new(tr("Изменить")).size((self.store.settings.font_size-3.0).clamp(14.0,20.0)).color(colors.muted)).frame(false)).clicked(){action=Some(Action::Edit(n,m.content.clone()));}
                                        } else {
                                            if ui.add_enabled(can_reply && !self.connecting,egui::Button::new(RichText::new(tr("Повторить")).size((self.store.settings.font_size-3.0).clamp(14.0,20.0)).color(colors.muted)).frame(false)).clicked(){action=Some(Action::Retry(n));}
                                            if m.versions.len()>1 {
                                                if ui.add_enabled(m.version_index>0,egui::Button::new(RichText::new("‹").size(20.0)).frame(false)).clicked(){action=Some(Action::Version(n,m.version_index-1));}
                                                ui.label(RichText::new(format!("{} / {}",m.version_index+1,m.versions.len())).size((self.store.settings.font_size-3.0).clamp(14.0,20.0)).color(colors.muted));
                                                if ui.add_enabled(m.version_index+1<m.versions.len(),egui::Button::new(RichText::new("›").size(20.0)).frame(false)).clicked(){action=Some(Action::Version(n,m.version_index+1));}
                                            }
                                        }
                                    }
                                    // Always laid out (no jump on hover), visible only while hovered.
                                    if m.time > 0 {
                                        ui.scope(|ui| {
                                            ui.multiply_opacity(time_shown);
                                            ui.label(RichText::new(crate::clock::message_time(m.time)).size((self.store.settings.font_size-4.0).clamp(13.0,18.0)).color(colors.muted));
                                        });
                                    }
                                });
                            });
                            ui.add_space(18.0);
                        });
                        if cacheable { geometry.measured(n, signature, rendered.response.rect.height()); }
                    }
                    ctx.data_mut(|d| d.insert_temp(geometry_id, geometry));
                    });
                });
                if searching && self.find.jump {
                    if let Some(hit)=found.get(selected) {
                        let max_offset=(scroll.content_size.y-scroll.inner_rect.height()).max(0.0);
                        let mut state=egui::scroll_area::State::default();
                        state.offset=egui::vec2(scroll.state.offset.x,(scroll.state.offset.y+hit.rect.center().y-scroll.inner_rect.center().y).clamp(0.0,max_offset));
                        state.store(ctx,scroll.id);ctx.request_repaint();
                    }
                    self.find.jump=false;
                }
                let remaining=(scroll.content_size.y-scroll.inner_rect.height()-scroll.state.offset.y).max(0.0);
                let latest_shown=crate::motion::toggle(ctx,egui::Id::new(("latest-button",self.store.active)),remaining>32.0,0.18);
                if latest_shown>0.0 {
                    ui.set_opacity(crate::motion::ease_out(latest_shown));
                    let rect=egui::Rect::from_center_size(
                        egui::pos2(scroll.inner_rect.center().x,scroll.inner_rect.bottom()-25.0),
                        egui::vec2((scroll.inner_rect.width()-16.0).clamp(120.0,250.0),38.0));
                    if ui.put(rect,egui::Button::new(RichText::new(tr("↓ К последнему сообщению")).size(theme::size::EMPHASIS).color(colors.text))
                        .fill(colors.surface).stroke(egui::Stroke::new(1.0,colors.line)).corner_radius(19))
                        .on_hover_text(tr("Вернуться вниз и следить за новыми сообщениями")).clicked() {
                        let mut state=egui::scroll_area::State::default();
                        state.offset=egui::vec2(scroll.state.offset.x,(scroll.content_size.y-scroll.inner_rect.height()).max(0.0));
                        state.store(ctx,scroll.id);
                        self.scroll_follow_request=Some(self.store.active);
                        ctx.request_repaint();
                    }
                }
            });
        if self.find.count != found.len() {
            self.find.count = found.len();
            ctx.request_repaint();
        }
        if self.find.selected >= self.find.count && self.find.count > 0 {
            self.find.selected = self.find.count - 1;
            self.find.jump = true;
            ctx.request_repaint();
        }
        match action {
            Some(Action::UndoAgent(n, a)) => self.undo_agent_edit(n, a),
            Some(Action::Edit(n, text)) => self.editing = Some((n, text)),
            Some(Action::SaveEdit(n, text)) => self.edit_and_send(n, text, ctx),
            Some(Action::CancelEdit) => self.editing = None,
            Some(Action::Retry(n)) => self.regenerate(n, ctx),
            Some(Action::Version(n, v)) => self.choose_version(n, v),
            Some(Action::ExecutePlan) => self.execute_plan(ctx),
            Some(Action::UndoAllAgent(n)) => self.undo_all_agent_edits(n),
            None => {}
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.store.settings.language.activate();
        let zoom_wheel = self
            .input_hook
            .as_ref()
            .map_or(0, |hook| hook.take_zoom_wheel());
        if zoom_wheel != 0 {
            let scale = interface_wheel_scale(self.store.settings.ui_scale, zoom_wheel);
            if (scale - self.store.settings.ui_scale).abs() > f32::EPSILON {
                self.store.settings.ui_scale = scale;
                ctx.set_zoom_factor(scale);
                self.dirty = true;
            }
            self.last_activity = Instant::now();
        }
        if self.store.window.capture(self.native_window) {
            self.dirty = true;
        }
        self.store.settings.theme.apply(ctx);
        if crate::motion::enabled(ctx) != self.store.settings.animations
            || (ctx.style().animation_time == 0.0) == self.store.settings.animations
        {
            crate::motion::set_enabled(ctx, self.store.settings.animations);
        }
        self.poll(ctx);
        self.flush_queue(ctx);
        let viewing_image = self.image_viewer.is_open();
        if viewing_image {
            self.image_viewer.show(ctx);
        }
        let image_paste = self.input_hook.as_ref().is_some_and(|h| h.take())
            || ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))));
        if !viewing_image
            && image_paste
            && (ctx.memory(|m| m.has_focus(egui::Id::new("composer")))
                || !ctx.wants_keyboard_input())
        {
            self.paste_image(ctx, false);
        }

        let dropped = ctx.input_mut(|i| {
            std::mem::take(&mut i.raw.dropped_files)
                .into_iter()
                .filter_map(|f| f.path)
                .collect::<Vec<_>>()
        });
        if !viewing_image && !dropped.is_empty() {
            self.attach_paths(dropped, ctx);
        }

        if ctx.input(|i| !i.events.is_empty()) {
            self.last_activity = Instant::now();
        }
        if self.idle_unload_due() {
            self.last_activity = Instant::now();
            self.unload(ctx);
        }
        if !viewing_image && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F)) {
            self.find.open = true;
            self.find.focus = true;
            self.find.jump = true;
        }
        if !viewing_image && self.find.open {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.find.open = false;
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F3)) {
                self.find.step(true);
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F3)) {
                self.find.step(false);
            }
        }
        self.window_chrome(ctx);
        if !viewing_image
            && !self.busy
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::N))
        {
            self.new_chat();
        }
        self.panel_container(ctx, layout::PanelKind::Chats, Self::sidebar_contents);
        self.panel_container(ctx, layout::PanelKind::Inspector, Self::inspector_contents);
        self.header(ctx);
        if !viewing_image {
            self.find_bar(ctx);
        }
        self.composer(ctx);
        self.conversation(ctx);
        self.window_resize(ctx);
        self.chat_dialogs(ctx);
        self.agent_confirmation(ctx);
        self.panel_drop_overlay(ctx);
        if !viewing_image && self.image_viewer.is_open() {
            self.image_viewer.show(ctx);
        }
        crate::color_emoji::paint(ctx);
        if self.store.settings.idle_unload_minutes > 0 && self.ready {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        if self.scroll_follow_request.is_some() {
            ctx.request_repaint();
        }
        if self.busy || self.connecting || self.dirty || self.attachments_loading > 0 {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.store.window.capture(self.native_window);
        self.cancel.store(true, Ordering::Relaxed);
        self.close_cleanup
            .store(self.store.settings.unload_on_exit && !self.updating, Ordering::Relaxed);
        let i = self.index();
        if self.busy {
            if let Some(m) = self.store.chats[i].messages.last_mut() {
                m.interrupted = true;
            }
        }
        self.persist();
        if self.store.settings.unload_on_exit && !self.unloading && !self.updating {
            if let Some(choice) = &self.active_model {
                backends::stop_on_exit(&self.root, choice);
            }
        }
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    #[test]
    fn transcript_width_centers_messages_reflows_cache_and_persists() {
        let mut app = crate::app_tests::app();
        app.store.settings.transcript_width = 640.0;
        for n in 0..40 {
            app.store.chats[0].messages.push(Message::new(
                "assistant",
                format!("Message {n}\n\n{}", "A paragraph for wrapping. ".repeat(25)),
            ));
        }
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App| {
            time += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400.0, 900.0),
                    )),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| app.conversation(ctx),
            )
        };
        frame(&mut app);
        let shown = frame(&mut app);
        fn check(shape: &egui::Shape, count: &mut usize) {
            match shape {
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        check(shape, count);
                    }
                }
                egui::Shape::Text(t) if t.galley.job.text.starts_with("Message ") => {
                    let rect = t.galley.rect.translate(t.pos.to_vec2());
                    assert!(
                        rect.left() > 370.0 && rect.right() < 1025.0,
                        "message should stay in centered 640 px column: {rect:?}"
                    );
                    *count += 1;
                }
                _ => {}
            }
        }
        let mut count = 0;
        for shape in &shown.shapes {
            check(&shape.shape, &mut count);
        }
        assert!(count > 0);
        let id = egui::Id::new(("history-geometry", app.store.active));
        app.store.settings.transcript_width = 960.0;
        frame(&mut app);
        let geometry = ctx
            .data(|d| d.get_temp::<crate::history_layout::HistoryLayout>(id))
            .unwrap();
        assert_eq!(geometry.skipped, 0, "width changes must remeasure messages");
        app.persist();
        assert_eq!(
            Store::load(&app.data_file)
                .unwrap()
                .settings
                .transcript_width,
            960.0
        );
        assert_eq!(transcript_width(400.0, 960.0), 400.0);
        assert_eq!(transcript_width(1400.0, 0.0), 1400.0);
        let mut legacy = serde_json::to_value(model::Settings::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("transcript_width");
        assert_eq!(
            serde_json::from_value::<model::Settings>(legacy)
                .unwrap()
                .transcript_width,
            0.0
        );
    }
    #[test]
    fn interface_wheel_scale_handles_notches_high_resolution_and_limits() {
        assert!((interface_wheel_scale(0.85, 120) - 0.90).abs() < 0.0001);
        assert!((interface_wheel_scale(0.85, -240) - 0.75).abs() < 0.0001);
        let mut high_resolution = 0.85;
        for _ in 0..4 {
            high_resolution = interface_wheel_scale(high_resolution, 30);
        }
        assert!((high_resolution - 0.90f32).abs() < 0.0001);
        assert_eq!(interface_wheel_scale(1.50, 120), 1.50);
        assert_eq!(interface_wheel_scale(0.65, -120), 0.65);
        assert_eq!(interface_wheel_scale(1.0, i32::MAX), 1.50);
        assert_eq!(interface_wheel_scale(1.0, i32::MIN), 0.65);
    }
    #[test]
    fn sent_image_opens_on_click_and_escape_preserves_message() {
        let mut app = crate::app_tests::app();
        app.ready = false;
        let file = attachments::from_rgba(320, 200, vec![255; 320 * 200 * 4]).unwrap();
        let mut message = Message::new("user", "Картинка".into());
        message.attachments.push(file);
        app.store.chats[0].messages.push(message);
        let before = serde_json::to_value(&app.store.chats[0]).unwrap();
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App, events: Vec<egui::Event>| {
            time += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 900.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.conversation(ctx);
                    app.image_viewer.show(ctx);
                },
            )
        };
        frame(&mut app, vec![]);
        let shown = frame(&mut app, vec![]);
        let texture = app
            .attachment_textures
            .values()
            .find_map(|t| t.as_ref())
            .unwrap()
            .id();
        fn image_position(shape: &egui::Shape, texture: egui::TextureId) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| image_position(s, texture)),
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => {
                    Some(mesh.calc_bounds().center())
                }
                egui::Shape::Rect(rect) if rect.fill_texture_id() == texture => {
                    Some(rect.rect.center())
                }
                _ => None,
            }
        }
        let pos = shown
            .shapes
            .iter()
            .find_map(|s| image_position(&s.shape, texture))
            .expect("sent image preview");
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(app.image_viewer.is_open());
        frame(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!app.image_viewer.is_open());
        assert_eq!(serde_json::to_value(&app.store.chats[0]).unwrap(), before);
    }
    #[test]
    fn long_history_skips_hidden_markdown_and_invalidates_changed_geometry() {
        let mut app = crate::app_tests::app();
        for n in 0..400 {
            app.store.chats[0].messages.push(Message::new(
                if n % 2 == 0 { "user" } else { "assistant" },
                format!(
                    "Message {n}\n\n**Markdown answer** with text and `inline code`.\n\n{}",
                    "A paragraph to exercise wrapping and layout. ".repeat(5)
                ),
            ));
        }
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App, width: f32| {
            time += 0.1;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 700.0),
                    )),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| app.conversation(ctx),
            );
        };
        let id = egui::Id::new(("history-geometry", app.store.active));
        frame(&mut app, 1000.0);
        frame(&mut app, 1000.0);
        let warm = std::time::Instant::now();
        for _ in 0..20 {
            frame(&mut app, 1000.0);
        }
        let geometry = ctx
            .data(|d| d.get_temp::<crate::history_layout::HistoryLayout>(id))
            .unwrap();
        eprintln!(
            "400-message history: {} rendered, {} skipped; {:.2} ms/frame (20 warm frames)",
            geometry.rendered,
            geometry.skipped,
            warm.elapsed().as_secs_f64() * 1000.0 / 20.0
        );
        assert!(
            geometry.skipped > 380,
            "hidden messages should not be rebuilt"
        );
        assert!(geometry.rendered < 20);
        app.store.chats[0].messages[0].content = "Updated message with a different height".into();
        frame(&mut app, 1000.0);
        let changed = ctx
            .data(|d| d.get_temp::<crate::history_layout::HistoryLayout>(id))
            .unwrap();
        assert!(
            changed.height(0) < geometry.height(0),
            "changed hidden text must be measured again"
        );
        frame(&mut app, 800.0);
        let resized = ctx
            .data(|d| d.get_temp::<crate::history_layout::HistoryLayout>(id))
            .unwrap();
        assert_eq!(
            resized.skipped, 0,
            "width changes must invalidate cached heights"
        );
        app.find.open = true;
        app.find.query = "Markdown answer".into();
        frame(&mut app, 800.0);
        assert_eq!(
            app.find.count, 399,
            "search must still inspect hidden messages"
        );
    }
    #[test]
    fn autosave_waits_for_pointer_release_and_then_saves_settings() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        app.store.settings.top_p = 0.77;
        app.dirty = true;
        app.last_save = Instant::now() - Duration::from_secs(2);
        for pressed in [true, false] {
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(egui::pos2(100.0, 100.0)),
                        egui::Event::PointerButton {
                            pos: egui::pos2(100.0, 100.0),
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| app.poll(ctx),
            );
            assert_eq!(app.dirty, pressed);
        }
        let saved = Store::load(&app.data_file).unwrap();
        assert_eq!(saved.settings.top_p, 0.77);
    }
    #[test]
    fn narrow_inspector_metrics_wrap_inside_gutters_in_both_languages() {
        for language in [i18n::Language::Russian, i18n::Language::English] {
            language.activate();
            for width in [186.0, 240.0, 360.0] {
                let ctx = crate::theme::test_context();
                let mut app = crate::app_tests::app();
                language.activate();
                app.resources.ram_used = Some(13.0);
                app.resources.ram_total = Some(31.9);
                app.resources.vram_used = Some(1.2);
                app.resources.vram_total = Some(8.0);
                app.resources.commit_free = Some(21.9);
                app.stats.output_tokens = Some(8192);
                app.stats.prompt_tokens = Some(32768);
                app.stats.tokens_per_s = Some(123.4);
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width + 40.0, 1200.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::new().inner_margin(20))
                            .show(ctx, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                app.memory_panel(ui);
                                app.generation_statistics(ui);
                                row(
                                    ui,
                                    "Long label that must wrap inside the sidebar",
                                    "123456789 / 987654321 tokens",
                                );
                            });
                    },
                );
                fn check(shape: &egui::Shape, left: f32, right: f32) {
                    match shape {
                        egui::Shape::Vec(shapes) => {
                            for shape in shapes {
                                check(shape, left, right);
                            }
                        }
                        egui::Shape::Text(t) => {
                            let rect = t.galley.rect.translate(t.pos.to_vec2());
                            assert!(
                                rect.left() >= left - 0.5 && rect.right() <= right + 0.5,
                                "text escapes sidebar gutters: {:?}: {}",
                                rect,
                                t.galley.job.text
                            );
                        }
                        _ => {}
                    }
                }
                for shape in &output.shapes {
                    check(&shape.shape, 20.0, width + 20.0);
                }
            }
        }
        i18n::Language::Russian.activate();
    }
    #[test]
    fn emoji_category_keeps_popup_open_and_selection_inserts_into_composer() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App, click: Option<egui::Pos2>| {
            time += 0.1;
            let mut events = Vec::new();
            if let Some(pos) = click {
                events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 900.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| app.composer(ctx),
            )
        };
        fn position(shape: &egui::Shape, text: Option<&str>) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| position(s, text)),
                egui::Shape::Text(t) if text == Some(t.galley.job.text.as_str()) => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                egui::Shape::Circle(c) if text.is_none() && c.radius == 8.0 => Some(c.center),
                _ => None,
            }
        }
        frame(&mut app, None);
        let output = frame(&mut app, None);
        let button = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, None))
            .expect("emoji button");
        frame(&mut app, Some(button));
        let output = frame(&mut app, None);
        assert!(egui::Popup::is_any_open(&ctx));
        let category = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, Some("Жесты")))
            .expect("gestures category");
        frame(&mut app, Some(category));
        let output = frame(&mut app, None);
        assert!(
            egui::Popup::is_any_open(&ctx),
            "switching categories must not close picker"
        );
        let symbol = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, Some("👍")))
            .expect("gesture emoji");
        frame(&mut app, Some(symbol));
        assert_eq!(app.store.chats[0].draft, "👍");
        assert!(!egui::Popup::is_any_open(&ctx));
    }
    #[test]
    fn newly_selected_model_shows_load_while_previous_model_stays_active() {
        let mut app = crate::app_tests::app();
        let old = app.active_model.as_ref().unwrap().key.clone();
        let mut other = ModelChoice::strata();
        other.key = "lms:pending".into();
        other.label = "Pending model".into();
        app.models.push(other.clone());
        app.select_model(other.key.clone());
        let ctx = crate::theme::test_context();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.model_power(ui, ctx));
        });
        assert!(output.shapes.iter().any(
            |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text=="Загрузить модель")
        ));
        assert_eq!(app.active_model.as_ref().unwrap().key, old);
        assert!(!app.connecting);
    }
    #[test]
    fn reply_footer_shows_real_phase_and_rate_without_fake_processing_speed() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        app.store.chats[0]
            .messages
            .push(Message::new("assistant", String::new()));
        app.start_reply_tracking();
        app.stats.tokens_per_s = Some(24.5);
        let draw = |app: &App| {
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.reply_status(ui));
            });
            output
                .shapes
                .into_iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = s.shape {
                        Some(t.galley.job.text.clone())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        let texts = draw(&app);
        assert!(texts.iter().any(|t| t == "Обрабатывает запрос"));
        assert!(texts.iter().any(|t| t == "— t/s"));
        app.tx.send(Event::Chunk("Текст".into())).unwrap();
        app.poll(&ctx);
        let texts = draw(&app);
        assert!(texts.iter().any(|t| t == "Генерирует ответ"));
        assert!(texts.iter().any(|t| t == "24.5 t/s"));
        i18n::Language::English.activate();
        assert!(draw(&app).iter().any(|t| t == "Generating response"));
        app.request_stop();
        assert!(draw(&app).iter().any(|t| t == "Stopping response…"));
        app.tx.send(Event::Done(true)).unwrap();
        app.poll(&ctx);
        assert!(draw(&app).iter().any(|t| t == "Stopped"));
        i18n::Language::Russian.activate();
    }
    #[test]
    fn empty_chat_shows_model_load_timer_and_repaints_once_a_second() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        app.connecting = true;
        app.connect_started = Some(Instant::now() - std::time::Duration::from_secs(75));
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))),
            ..Default::default()
        };
        // egui repaints right after the very first frame; judge the second.
        let _ = ctx.run(input(), |ctx| app.conversation(ctx));
        let output = ctx.run(input(), |ctx| app.conversation(ctx));
        let texts: Vec<String> = output
            .shapes
            .into_iter()
            .filter_map(|e| match e.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "1:15"), "{texts:?}");
        assert!(texts.iter().any(|t| t == tr("Загружается в память")));
        let repaint = output.viewport_output.values().next().unwrap().repaint_delay;
        assert!(repaint >= std::time::Duration::from_millis(900), "{repaint:?}");
        // Once loaded, the usual empty state returns.
        app.connecting = false;
        let output = ctx.run(Default::default(), |ctx| app.conversation(ctx));
        assert!(!output.shapes.iter().any(|e| matches!(&e.shape, egui::Shape::Text(t) if t.galley.job.text == "1:15")));
    }
    #[test]
    fn english_interface_preserves_chat_data_and_language_survives_reload() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        app.store.chats[0].draft = "Русский вопрос 😊".into();
        app.store.chats[0]
            .messages
            .push(Message::new("user", "Мой текст".into()));
        app.store.settings.system_prompt = "Отвечай по-русски".into();
        let original = serde_json::to_value(&app.store.chats).unwrap();
        app.store.settings.language = i18n::Language::English;
        app.store.settings.language.activate();
        app.settings_open = true;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 1600.0),
                )),
                ..Default::default()
            },
            |ctx| {
                app.composer(ctx);
                egui::CentralPanel::default().show(ctx, |ui| app.inspector_contents(ui, ctx));
            },
        );
        let mut texts = vec![];
        for entry in output.shapes {
            if let egui::Shape::Text(t) = entry.shape {
                texts.push(t.galley.job.text.clone());
            }
        }
        assert!(texts.iter().any(|t| t == "Settings"));
        assert!(texts.iter().any(|t| t == "Interface language"));
        assert!(texts.iter().any(|t| t == "Send"));
        assert_eq!(serde_json::to_value(&app.store.chats).unwrap(), original);
        app.persist();
        let saved = Store::load(&app.data_file).unwrap();
        assert_eq!(saved.settings.language, i18n::Language::English);
        assert_eq!(saved.settings.system_prompt, "Отвечай по-русски");
        i18n::Language::Russian.activate();
    }
    #[test]
    fn composer_actions_have_matching_sizes_and_text_paste_still_works() {
        let ctx = crate::theme::test_context();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 700.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let attach =
                            composer_button(ui, ComposerIcon::Attach, Some("Файлы"), true, false)
                                .rect;
                        let send =
                            composer_button(ui, ComposerIcon::Send, Some("Отправить"), false, true)
                                .rect;
                        let stop = composer_button(
                            ui,
                            ComposerIcon::Stop,
                            Some("Остановить"),
                            true,
                            false,
                        )
                        .rect;
                        assert_eq!(attach.height(), 38.0);
                        assert_eq!(send.height(), attach.height());
                        assert_eq!(send.size(), stop.size());
                        assert!(attach.right() < send.left());
                    });
                    let a = composer_button(ui, ComposerIcon::Attach, None, true, false).rect;
                    let b = composer_button(ui, ComposerIcon::Send, None, true, true).rect;
                    assert_eq!(a.size(), b.size());
                });
            },
        );
        let mut app = crate::app_tests::app();
        app.ready = false;
        app.focus_input = true;
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 700.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input(), |ctx| app.composer(ctx));
        let mut raw = input();
        raw.events
            .push(egui::Event::Paste("Вставленный текст".into()));
        let _ = ctx.run(raw, |ctx| app.composer(ctx));
        assert_eq!(app.store.chats[0].draft, "Вставленный текст");
        assert!(app.store.chats[0].draft_attachments.is_empty());
    }
    #[test]
    fn image_attachment_preview_can_be_removed_without_deleting_source_or_draft() {
        let mut app = crate::app_tests::app();
        app.ready = false;
        let path = std::env::temp_dir().join(format!("lcl-preview-test-{}.png", model::now()));
        image::RgbImage::from_pixel(320, 240, image::Rgb([40u8, 80, 120]))
            .save(&path)
            .unwrap();
        let file = attachments::load(&app.root, &path).unwrap();
        app.store.chats[0].draft = "Вопрос к картинке".into();
        app.store.chats[0].draft_attachments.push(file);
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App, events: Vec<egui::Event>| {
            time += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 900.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| app.composer(ctx),
            )
        };
        frame(&mut app, vec![]);
        let shown = frame(&mut app, vec![]);
        assert_eq!(app.attachment_textures.len(), 1);
        assert!(app.attachment_textures.values().all(Option::is_some));
        fn remove_position(shape: &egui::Shape) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.job.text == "×" => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                egui::Shape::Vec(v) => v.iter().find_map(remove_position),
                _ => None,
            }
        }
        let position = shown
            .shapes
            .iter()
            .find_map(|s| remove_position(&s.shape))
            .expect("attachment remove button");
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(app.store.chats[0].draft_attachments.is_empty());
        assert_eq!(app.store.chats[0].draft, "Вопрос к картинке");
        assert!(path.exists());
    }
    #[test]
    fn find_counts_formatted_code_and_user_text_and_jumps_to_last_match() {
        let mut app = crate::app_tests::app();
        app.store.chats[0]
            .messages
            .push(Message::new("user", "ПрИвЕт".into()));
        let content = format!(
            "# Заголовок\n\n**привет** и `ПРИВЕТ`.\n\n```text\nПривет\n```\n\n{}\n\nФинальный привет",
            "Длинный абзац для проверки прокрутки.\n\n".repeat(70)
        );
        app.store.chats[0]
            .messages
            .push(Message::new("assistant", content));
        app.find.open = true;
        app.find.query = "привет".into();
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App| {
            time += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(850.0, 650.0),
                    )),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| app.conversation(ctx),
            )
        };
        for _ in 0..3 {
            frame(&mut app);
        }
        assert_eq!(
            app.find.count, 5,
            "search should include all visible Markdown text and code, not just the viewport"
        );
        app.find.step(true);
        assert_eq!(app.find.selected, 4);
        frame(&mut app);
        let jumped = frame(&mut app);
        fn has_final(shape: &egui::Shape) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.job.text.contains("Финальный"),
                egui::Shape::Vec(v) => v.iter().any(has_final),
                _ => false,
            }
        }
        assert!(
            jumped.shapes.iter().any(|s| has_final(&s.shape)),
            "the final match must be rendered in view after navigation"
        );
        app.find.query = "нет совпадений".into();
        app.find.changed();
        frame(&mut app);
        assert_eq!(app.find.count, 0);
    }
    #[test]
    fn latest_button_returns_to_bottom_and_resumes_following_new_text() {
        fn button_in(shapes: &[egui::epaint::ClippedShape]) -> Option<egui::Pos2> {
            fn find(shape: &egui::Shape) -> Option<egui::Pos2> {
                match shape {
                    egui::Shape::Text(t)
                        if t.galley.job.text.contains("К последнему сообщению") =>
                    {
                        Some(t.pos + t.galley.rect.center().to_vec2())
                    }
                    egui::Shape::Vec(items) => items.iter().find_map(find),
                    _ => None,
                }
            }
            shapes.iter().find_map(|s| find(&s.shape))
        }
        let mut app = crate::app_tests::app();
        for n in 0..35 {
            app.store.chats[0].messages.push(Message::new(
                "assistant",
                format!("Сообщение {n}\n{}", "Строка ответа.\n".repeat(4)),
            ));
        }
        let ctx = crate::theme::test_context();
        let mut tick = 0.0;
        let mut frame = |app: &mut App, events: Vec<egui::Event>| {
            tick += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(850.0, 650.0),
                    )),
                    time: Some(tick),
                    events,
                    ..Default::default()
                },
                |ctx| app.conversation(ctx),
            )
        };
        frame(&mut app, vec![]);
        let initial = frame(&mut app, vec![]);
        assert!(button_in(&initial.shapes).is_none());
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(egui::pos2(400.0, 300.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 500.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let scrolled = frame(&mut app, vec![]);
        let position = button_in(&scrolled.shapes).expect("button must appear after scrolling up");
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        frame(&mut app, vec![]);
        let bottom = frame(&mut app, vec![]);
        assert!(
            button_in(&bottom.shapes).is_none(),
            "button should disappear at bottom"
        );
        app.store.chats[0]
            .messages
            .last_mut()
            .unwrap()
            .content
            .push_str(&"\n\nНовый абзац\n\n".repeat(25));
        frame(&mut app, vec![]);
        let streaming = frame(&mut app, vec![]);
        assert!(
            button_in(&streaming.shapes).is_none(),
            "new text should stay in view after jump"
        );
    }
    #[test]
    fn hiding_a_panel_fades_out_and_keeps_width() {
        let mut app = crate::app_tests::app();
        app.store.layout.chats.width = 300.0;
        let ctx = crate::theme::test_context();
        let mut widths = vec![];
        // Frames 0..6: panel visible and settled.
        for frame in 0..7 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 850.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
        }
        // Hide it: the panel must still draw for a few frames while it fades.
        app.store.layout.chats.visible = false;
        let mut drawn_while_hiding = false;
        for frame in 7..13 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 850.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
            if app.store.layout.chats.width > 1.0 {
                drawn_while_hiding = true;
            }
            widths.push(app.store.layout.chats.width);
        }
        assert!(
            drawn_while_hiding,
            "panel vanished instantly without a fade: {widths:?}"
        );
        // Show it again: the width returns to the stored value.
        app.store.layout.chats.visible = true;
        for frame in 13..25 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 850.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
        }
        assert!(
            (app.store.layout.chats.width - 300.0).abs() < 2.0,
            "width did not settle back: {}",
            app.store.layout.chats.width
        );
    }
    #[test]
    fn docked_panels_do_not_expand_without_a_resize_gesture() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        let mut widths = vec![];
        for frame in 0..10 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 850.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    app.panel_container(ctx, layout::PanelKind::Inspector, App::inspector_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
            widths.push((
                app.store.layout.chats.width,
                app.store.layout.inspector.width,
            ));
        }
        assert!(
            (widths[3].0 - widths[9].0).abs() < 2.0 && (widths[3].1 - widths[9].1).abs() < 2.0,
            "panels grew without interaction: {widths:?}"
        );
    }
    #[test]
    fn floating_panel_geometry_stays_stable_across_frames() {
        let mut app = crate::app_tests::app();
        app.store.layout.inspector.dock = layout::Dock::Floating;
        app.store.layout.chats.visible = false;
        let ctx = crate::theme::test_context();
        let mut sizes = vec![];
        for frame in 0..8 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 850.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Inspector, App::inspector_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
            sizes.push(app.store.layout.inspector.floating_size);
        }
        let a = sizes[3];
        let b = sizes[7];
        assert!(
            (a[0] - b[0]).abs() < 2.0 && (a[1] - b[1]).abs() < 2.0,
            "floating panel grew each frame: {sizes:?}"
        );
        assert!(b[1] < 900.0, "floating panel exceeds viewport: {b:?}");
    }
    #[test]
    fn resizing_and_reset_do_not_change_chat_data() {
        let mut app = crate::app_tests::app();
        app.store.chats[0].draft = "Черновик".into();
        let id = app.store.active;
        app.store.layout.chats.width = 300.0;
        app.move_panel(layout::PanelKind::Chats, layout::Dock::Right, None);
        app.reset_layout();
        assert_eq!(app.store.layout, layout::Layout::default());
        assert_eq!(app.store.active, id);
        assert_eq!(app.store.chats[0].draft, "Черновик");
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;
    #[test]
    fn context_meter_shortens_numbers_and_warns_by_colour() {
        assert_eq!(compact_tokens(697), "697");
        assert_eq!(compact_tokens(2697), "2.7K");
        assert_eq!(compact_tokens(32768), "32.8K");
        assert_eq!(compact_tokens(262_144), "262K");
        let colors = theme::Theme::Strata.palette();
        let danger = Color32::RED;
        assert_eq!(usage_color(0.1, &colors, danger), colors.green);
        assert_eq!(usage_color(0.75, &colors, danger), colors.accent);
        assert_eq!(usage_color(0.95, &colors, danger), danger);
        assert_eq!(words(1), "1 слово");
        assert_eq!(words(23), "23 слова");
        assert_eq!(words(11), "11 слов");
        assert_eq!(words(105), "105 слов");
        assert_eq!(clock_duration(7), "0:07");
        assert_eq!(clock_duration(125), "2:05");
        assert_eq!(clock_duration(3725), "1:02:05");
        // VRAM is judged by what is left free, not by percent.
        assert_eq!(vram_color(6.0, 8.0, &colors, danger), colors.green);
        assert_eq!(vram_color(7.3, 8.0, &colors, danger), colors.accent);
        assert_eq!(vram_color(7.7, 8.0, &colors, danger), danger);
        assert_eq!(vram_color(20.0, 24.0, &colors, danger), colors.green);
    }
}
#[cfg(test)]
mod gauge_fit_tests {
    use super::*;
    #[test]
    fn gauges_narrow_before_any_is_dropped() {
        assert_eq!(gauge_fit(500.0), Some((3, GAUGE_WIDTH)));
        // A little short: all three stay, narrower.
        let (n, w) = gauge_fit(SPEED_WIDTH + 3.0 * (80.0 + GAUGE_GAP)).unwrap();
        assert_eq!(n, 3);
        assert!((w - 80.0).abs() < 0.01);
        // Less room: one goes, the rest widen back.
        let (n, w) = gauge_fit(SPEED_WIDTH + 3.0 * (GAUGE_MIN + GAUGE_GAP) - 1.0).unwrap();
        assert_eq!(n, 2);
        assert!(w > GAUGE_MIN);
        assert_eq!(gauge_fit(SPEED_WIDTH + 10.0), Some((0, GAUGE_WIDTH)));
        assert_eq!(gauge_fit(40.0), None);
    }
}
#[cfg(test)]
mod baseline_probe {
    use super::*;
    /// The bottom of "x" in inline code and of "х" in the Russian text
    /// around it land on the same pixel row, at several text sizes.
    #[test]
    fn inline_code_sits_on_the_text_baseline() {
        if !std::path::Path::new("C:/Windows/Fonts/CascadiaMono.ttf").exists() {
            return;
        }
        for size in [14.0f32, 16.0, 20.0, 24.0] {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::font_definitions());
        let mut cache = CommonMarkCache::default();
        let mut text = vec![];
        let mut code = vec![];
        for _ in 0..2 {
            text.clear();
            code.clear();
            let out = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 400.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.style_mut().text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(size));
                    ui.style_mut().text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace((size * crate::INLINE_CODE).max(12.0)));
                    CommonMarkViewer::new().show(ui, &mut cache, "хх `xx` хх");
                });
            });
            for clipped in &out.shapes {
                if let egui::Shape::Text(t) = &clipped.shape {
                    for row in &t.galley.rows {
                        for g in &row.glyphs {
                            if g.chr == 'x' || g.chr == 'х' {
                                let bottom = t.pos.y + row.pos.y + g.pos.y + g.uv_rect.offset.y + g.uv_rect.size.y;
                                if g.chr == 'x' { code.push(bottom) } else { text.push(bottom) }
                            }
                        }
                    }
                }
            }
        }
        assert!(!text.is_empty() && !code.is_empty());
        let gap = code[0] - text[0];
        assert!(gap.abs() <= 1.0, "size {size}: code baseline is {gap} px off the text");
        }
    }
}
