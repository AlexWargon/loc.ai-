use super::*;
use crate::i18n::tr;
use crate::icons::{interface_wheel_scale, model_icon, star};

mod chrome;
mod sidebar;
mod inspector;
mod header;
mod composer;
mod conversation;
pub(crate) use inspector::*;
pub(crate) use composer::*;

// Pass a directory to the shell as a single UTF-16 path, without Explorer's
// command-line parser (which can fall back to Documents on mixed separators).
fn shell_folder(path: &std::path::Path) -> std::io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    let path = std::fs::canonicalize(path)?;
    if !path.is_dir() {
        return Err(std::io::ErrorKind::NotADirectory.into());
    }
    let path = crate::agent_tools::command_root(&path);
    Ok(path.as_os_str().encode_wide().chain([0]).collect())
}

fn open_folder(path: &std::path::Path) -> std::io::Result<()> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let folder = shell_folder(path)?;
    let result = unsafe {
        ShellExecuteW(std::ptr::null_mut(), windows_sys::w!("open"), folder.as_ptr(),
            std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL)
    } as isize;
    if result > 32 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(result as i32)) }
}

pub(crate) fn section(ui: &mut egui::Ui, title: &str) {
    let colors = theme::current(ui.ctx());
    ui.add_space(17.0);
    ui.label(RichText::new(title).size(theme::size::UI).strong().color(colors.text));
    ui.add_space(5.0);
}
pub(crate) fn disclosure(ui: &mut egui::Ui, id: &str, title: &str, body: impl FnOnce(&mut egui::Ui)) {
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
pub(crate) fn row(ui: &mut egui::Ui, label: &str, value: &str) -> egui::Response {
    metric_row(ui, label, value, false)
}
pub(crate) fn metric_row(ui: &mut egui::Ui, label: &str, value: &str, prominent: bool) -> egui::Response {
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
            colors.green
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
pub(crate) fn flat_button(ui: &mut egui::Ui, text: &str, selected: bool) -> egui::Response {
    let colors = theme::current(ui.ctx());
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 39.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, text)
    });
    let hover =
        crate::motion::toggle(ui.ctx(), response.id.with("hover"), response.hovered(), 0.09);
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
    let icon = if selected { crate::icons::Glyph::Chat } else { crate::icons::Glyph::Settings };
    icon.paint(ui.painter(), rect.left_center() + egui::vec2(14.,0.), colors.muted);
    ui.painter().text(
        rect.left_center() + egui::vec2(30.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(theme::size::EMPHASIS),
        colors.text,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// 7 → "0:07", 125 → "2:05", 3725 → "1:02:05".
pub(crate) fn clock_duration(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}
/// Green while there is room, accent when filling up, red when nearly full.
pub(crate) fn usage_color(fraction: f32, colors: &theme::Palette, danger: Color32) -> Color32 {
    if fraction >= 0.9 {
        danger
    } else if fraction >= 0.7 {
        colors.accent
    } else {
        colors.green
    }
}
pub(crate) fn compact_tokens(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else if n < 100_000 {
        format!("{:.1}K", n as f64 / 1000.0)
    } else {
        format!("{}K", (n + 500) / 1000)
    }
}
/// Thin themed slider: 4 px rail, accent fill, small handle that grows on
/// hover/drag. Click or drag to set, arrow keys step when focused.
pub(crate) fn num_slider<T: egui::emath::Numeric>(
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
pub(crate) fn slim_slider(ui: &mut egui::Ui, value: &mut f64, min: f64, max: f64, step: f64) -> egui::Response {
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
    let accent = if enabled { colors.green } else { colors.muted };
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
pub(crate) fn window_drag(response: &egui::Response, ctx: &egui::Context) {
    if response.double_clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(
            !ctx.input(|i| i.viewport().maximized.unwrap_or(false)),
        ));
    } else if response.drag_started() {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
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
        self.store.settings.density.apply(ctx);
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
        self.downloads.show(ctx, &self.root, self.store.settings.theme.palette(), self.busy || self.connecting || self.ready);
        if self.strata_models.show(ctx, &self.root, self.busy || self.connecting || self.ready) {
            self.models = crate::backends::startup_catalog(&self.root);
            if let Some(key) = self.strata_models.selected_key.take() { self.select_model(key); }
            else if !self.models.iter().any(|m| m.key == self.store.settings.selected_model) {
                self.select_model("strata-heretic".into());
            }
        }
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
            crate::motion::schedule(ctx, 150);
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
mod tests;
