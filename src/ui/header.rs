//! Top bar of the chat: breadcrumb, instruments (speed, context, RAM, VRAM), header icons, the update button and in-chat find.
use super::*;

/// Strata fills the card on purpose; what matters is the free remainder.
/// Below 1 GiB free Windows may page GPU memory and decode slows down.
pub(crate) fn vram_color(used: f64, total: f64, colors: &theme::Palette, danger: Color32) -> Color32 {
    let free = total - used;
    if free < 0.5 {
        danger
    } else if free < 1.0 {
        colors.accent
    } else {
        colors.green
    }
}
pub(crate) const GAUGE_WIDTH: f32 = 92.0;
/// Narrowest a gauge gets before one is dropped: "11.6 / 32 ГиБ" still fits.
pub(crate) const GAUGE_MIN: f32 = 74.0;
pub(crate) const SPEED_WIDTH: f32 = 70.0;
pub(crate) const GAUGE_GAP: f32 = 16.0;
/// How many gauges (after speed) fit in `room`, and how wide each is:
/// they narrow first, and only then the leftmost is dropped.
pub(crate) fn gauge_fit(room: f32) -> Option<(usize, f32)> {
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
pub(crate) const INSTRUMENTS_FULL: f32 = SPEED_WIDTH + 3.0 * (GAUGE_MIN + GAUGE_GAP);
/// Instrument: caption, thin rail, value. Static; repaints come from data updates.
pub(crate) fn gauge(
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
/// Plain-text version of the breakdown for the header gauge's tooltip.
pub(crate) fn context_summary(b: &crate::context::Breakdown, p: &theme::Palette) -> String {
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
#[derive(Clone, Copy)]
pub(crate) enum HeaderIcon {
    Folder,
    Search,
    Theme,
    Panels,
    Inspector(bool),
    Terminal,
}
/// A compact painted icon button; `label` is its tooltip and accessible name.
pub(crate) fn header_icon(ui: &mut egui::Ui, icon: HeaderIcon, label: &str) -> egui::Response {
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
        HeaderIcon::Folder => crate::icons::Glyph::Folder.paint(painter, c, color),
        HeaderIcon::Search => crate::icons::Glyph::Search.paint(painter, c, color),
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
        HeaderIcon::Terminal => {
            let frame = egui::Rect::from_center_size(c, egui::vec2(16.0, 12.0));
            painter.rect_stroke(frame, 2, stroke, egui::StrokeKind::Middle);
            let (x, y) = (frame.left() + 3.5, c.y);
            painter.line_segment([egui::pos2(x, y - 2.5), egui::pos2(x + 3.0, y)], stroke);
            painter.line_segment([egui::pos2(x + 3.0, y), egui::pos2(x, y + 2.5)], stroke);
            painter.line_segment([egui::pos2(x + 5.0, y + 3.0), egui::pos2(x + 9.0, y + 3.0)], stroke);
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

impl App {
    /// "Update" in the title bar when a newer build of loc.ai is ready:
    /// the agent can build the app it runs in, and this swaps it in.
    pub(crate) fn update_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
    /// The terminal icon: loc.ai starts again in text mode (`--tui`) and
    /// this window closes; the model stays loaded, as after an update.
    pub(crate) fn open_text_mode(&mut self, ctx: &egui::Context) {
        if self.busy {
            self.error = Some(tr("Дождитесь конца ответа, затем переходите в терминальный режим.").into());
            return;
        }
        self.store.last_mode = crate::model::Mode::Tui;
        self.persist();
        match crate::update::relaunch(true) {
            Ok(()) => {
                self.updating = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(error) => self.error = Some(error),
        }
    }
    pub(crate) fn instruments(&self, ui: &mut egui::Ui) {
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
    pub(crate) fn header(&mut self, ctx: &egui::Context) {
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
                    let folder = std::path::Path::new(&self.store.chats[self.index()].agent.project)
                        .file_name().and_then(|name|name.to_str()).unwrap_or(tr("Разговоры"));
                    crate::icons::Glyph::Folder.show(ui, colors.accent);
                    if ui.available_width() > 420.0 {
                        ui.scope(|ui| {
                            ui.set_max_width((ui.available_width() * 0.19).min(180.0));
                            ui.add(egui::Label::new(RichText::new(folder)
                                .size(theme::size::EMPHASIS).color(colors.muted)).truncate())
                                .on_hover_text(folder);
                        });
                        ui.label(RichText::new("›").color(colors.muted));
                    }
                    let title: String = self.store.chats[self.index()]
                        .title
                        .chars()
                        .take(34)
                        .collect();
                    // The title gives way to the instruments: it is cut with
                    // "…" (full on hover) before any gauge is dropped.
                    let icons = 5.0 * 25.0 + 18.0;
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
                        if header_icon(ui, HeaderIcon::Terminal, tr("Терминальный режим: loc.ai откроется в окне консоли с теми же чатами, модель останется загруженной. Обратно в окно — F4")).clicked() {
                            self.open_text_mode(ctx);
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
    pub(crate) fn find_bar(&mut self, ctx: &egui::Context) {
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
}
