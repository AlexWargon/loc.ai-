//! Window frame: title bar controls, resizing, dockable panels and drag-to-dock.
use super::*;

pub(crate) fn window_control(ui: &mut egui::Ui, icon: u8, maximized: bool) -> egui::Response {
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

pub(super) fn title_bar_height(size: f32) -> f32 {
    (size.clamp(18.0, 48.0) + 12.0).max(42.0)
}

impl App {
    pub(crate) fn window_chrome(&mut self, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        // The bar grows with the icon so a 48 px icon never spills out.
        let icon_size = self.store.settings.model_icon_size.clamp(18.0, 48.0);
        let bar = title_bar_height(icon_size);
        egui::TopBottomPanel::top("window-chrome")
            .exact_height(bar)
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
                            crate::icons::model_icon(ui, icon_size, self.store.settings.model_icon, false);
                            let title = ui.add_sized(
                                [53.0, 27.0],
                                egui::Label::new(
                                    RichText::new("loc.ai").size(18.0).strong().color(colors.text),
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
    pub(crate) fn window_resize(&self, ctx: &egui::Context) {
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
    pub(crate) fn reset_layout(&mut self) {
        self.store.layout = layout::Layout::default();
        self.layout_epoch += 1;
        self.panel_drag = None;
        self.persist();
    }
    pub(crate) fn move_panel(&mut self, kind: layout::PanelKind, dock: layout::Dock, pos: Option<[f32; 2]>) {
        self.store.layout.dock(kind, dock, pos);
        self.layout_epoch += 1;
        self.persist();
    }
    pub(crate) fn panel_header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, kind: layout::PanelKind) {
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
                        RichText::new(title)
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
            let grip = drag.rect.left_center() + egui::vec2(8., 0.);
            for x in [-2., 2.] {
                for y in [-4., 0., 4.] {
                    ui.painter().circle_filled(grip + egui::vec2(x,y), 1.2,
                        if drag.hovered() { colors.accent } else { colors.muted });
                }
            }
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
    pub(crate) fn panel_container(
        &mut self,
        ctx: &egui::Context,
        kind: layout::PanelKind,
        content: fn(&mut Self, &mut egui::Ui, &egui::Context),
    ) {
        let colors = self.store.settings.theme.palette();
        let state = self.store.layout.panel(kind).clone();
        // Smooth show/hide: the panel fades and its width animates over ~0.22s.
        let t = crate::motion::toggle(
            ctx,
            egui::Id::new(("panel-open", kind)),
            state.visible,
            0.22,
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
            let top = viewport.top() + title_bar_height(self.store.settings.model_icon_size);
            let pos = egui::pos2(
                state.floating_pos[0].clamp(
                    viewport.left(),
                    (viewport.right() - min_width).max(viewport.left()),
                ),
                state.floating_pos[1].clamp(
                    top,
                    (viewport.bottom() - 100.0).max(top),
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
    pub(crate) fn panel_drop_overlay(&mut self, ctx: &egui::Context) {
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
}
