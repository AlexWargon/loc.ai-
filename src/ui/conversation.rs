//! The transcript: messages, code and reasoning cards, reply status, loading screen and chat dialogs.
use super::*;

pub(crate) fn transcript_width(available: f32, preferred: f32) -> f32 {
    if preferred <= 0.0 || !preferred.is_finite() {
        available
    } else {
        preferred.clamp(520.0, 1600.0).min(available)
    }
}
pub(crate) fn stats_line(s: &GenerationStats, elapsed: f64) -> String {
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
/// "23 слова" with the right Russian plural.
pub(crate) fn words(n: usize) -> String {
    let form = match (n % 10, n % 100) {
        (1, r) if r != 11 => "слово",
        (2..=4, r) if !(12..=14).contains(&r) => "слова",
        _ => "слов",
    };
    let unit = if crate::i18n::english() { if n == 1 { "word" } else { "words" } } else { form };
    format!("{n} {unit}")
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum ThinkingView { Folded, Compact, Full }

/// Only the live block opens automatically. A manual choice wins even
/// while tokens keep arriving. Return true when expanding on the next frame.
pub(crate) fn reasoning_block(ui: &mut egui::Ui, id: egui::Id, text: &str, thinking_now: bool, font_size: f32) -> bool {
    use ThinkingView::*;
    let colors = theme::current(ui.ctx());
    let mode_id = id.with("view");
    let mode = ui.ctx().data(|d| d.get_temp::<ThinkingView>(mode_id))
        .unwrap_or(if thinking_now { Compact } else { Folded });
    let open = mode != Folded;
    let mut next = mode;
    egui::Frame::new()
        .fill(colors.panel.gamma_multiply(0.6))
        .stroke(egui::Stroke::new(1.0, colors.line))
        .corner_radius(10)
        .inner_margin(egui::Margin { left: 12, right: 12, top: 7, bottom: if open { 10 } else { 7 } })
        .show(ui, |ui| {
            if mode == Full { ui.set_width(ui.available_width()); }
            else { ui.set_width(ui.available_width().min(760.0)); }
            let mut button_left = None;
            let header = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
                let glow = if thinking_now && ui.is_rect_visible(dot) { 0.45 + 0.55 * crate::motion::pulse(ui.ctx(), 1.6) } else { 1.0 };
                if thinking_now {
                    ui.painter().circle_filled(dot.center(), 4.0, colors.accent.gamma_multiply(glow));
                } else {
                    ui.painter().circle_stroke(dot.center(), 3.5, egui::Stroke::new(1.3, colors.accent));
                }
                ui.label(RichText::new(if thinking_now { tr("Размышляет…") } else { tr("Размышления") }).size(theme::size::SMALL).color(colors.text));
                if !open || ui.available_width() > 210.0 {
                    ui.label(RichText::new(words(text.split_whitespace().count())).font(theme::figures(theme::size::SMALL)).color(colors.muted));
                }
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
                    if open {
                        let label = if mode == Full { tr("Компактный вид") } else { tr("Раскрыть целиком") };
                        let button = ui.button(RichText::new(label).size(theme::size::SMALL).color(colors.accent));
                        button_left = Some(button.rect.left());
                        if button.clicked() { next = if mode == Full { Compact } else { Full }; }
                    }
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
            let mut rect = header.response.rect;
            if let Some(left) = button_left { rect.max.x = left; }
            let click = ui.interact(rect, id.with("header"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if click.clicked() { next = if open { Folded } else { Compact }; }
            if open {
                ui.add_space(6.0);
                let body = |ui: &mut egui::Ui| {
                    let size = if mode == Full { font_size } else { (font_size * 0.85).max(13.) };
                    ui.add(egui::Label::new(RichText::new(text.trim()).size(size)
                        .color(if mode == Full { colors.text } else { colors.muted })).wrap().selectable(true));
                };
                if mode == Full {
                    body(ui);
                } else {
                    egui::ScrollArea::vertical().id_salt(id.with("scroll"))
                        .max_height(320.).stick_to_bottom(thinking_now).show(ui, body);
                }
            }
        });
    ui.add_space(8.0);
    if next != mode {
        ui.ctx().data_mut(|d| d.insert_temp(mode_id, next));
        ui.ctx().request_repaint();
    }
    next != mode && next != Folded && mode != Full
}
pub(crate) fn message_text(
    ui: &mut egui::Ui,
    text: &str,
    user: bool,
    font_size: f32,
    cache: &mut CommonMarkCache,
    caret: bool,
) {
    let colors = theme::current(ui.ctx());
    if user {
        ui.add(
            egui::Label::new(RichText::new(text).size(font_size).color(colors.text))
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
                let parts = crate::code::split(text);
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

impl App {
    /// Seconds since the model load began; repaints once a second while
    /// loading so the readout ticks without continuous animation.
    pub(crate) fn loading_elapsed(&self, ctx: &egui::Context) -> Option<u64> {
        let started = self.connect_started.filter(|_| self.connecting)?;
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        Some(started.elapsed().as_secs())
    }
    /// Shown in an empty chat while the model loads. Static apart from the
    /// once-a-second timer; progress is visible on the RAM/VRAM gauges.
    pub(crate) fn loading_screen(&self, ui: &mut egui::Ui, seconds: u64) {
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
    pub(crate) fn reply_status(&self, ui: &mut egui::Ui) {
        let colors = self.store.settings.theme.palette();
        let active = self.reply_state != reply_state::ReplyState::Idle;
        let loading = if active { None } else { self.loading_elapsed(ui.ctx()) };
        let current = self.store.chats[self.index()].messages.last()
            .and_then(|m| m.agent_actions.last())
            .filter(|a| self.busy && a.state == crate::agent_tools::State::Running
                && self.reply_state == reply_state::ReplyState::Working);
        let status = if let Some(action) = current {
            tr(action.label()).to_owned()
        } else if active {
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
                    .color(colors.green),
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
    pub(crate) fn chat_dialogs(&mut self, ctx: &egui::Context) {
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
    pub(crate) fn conversation(&mut self, ctx: &egui::Context) {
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
            Learn(usize, crate::agent_changes::LearnAction),
            Snapshot(usize, crate::agent_changes::SnapshotAction),
            OpenSubAgent(usize, usize),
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
                if let Some((chat, n, k)) = self.subagent_view {
                    // A sub-agent's chat in place of the conversation, while
                    // it belongs to this chat and still exists.
                    match (chat == self.store.chats[i].id).then(|| self.subagent_chat(ui, i, n, k)).flatten() {
                        Some(undo) => {
                            if let Some(a) = undo { action = Some(Action::UndoAgent(n, a)); }
                            return;
                        }
                        None => self.subagent_view = None,
                    }
                }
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
                // Do not let bottom-follow jump past a card the reader just opened.
                let hold = egui::Id::new(("expand-thinking", self.store.active));
                let expanding = ctx.data_mut(|d| d.remove_temp::<bool>(hold)).unwrap_or(false);
                let scroll=egui::ScrollArea::vertical().id_salt(("thread",self.store.active))
                    .auto_shrink([false,false]).stick_to_bottom(!searching && !expanding).show(ui, |ui| {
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
                            && m.reasoning.is_empty() && m.subagents.is_empty();
                        let signature = if cacheable {
                            use std::hash::{Hash, Hasher};
                            let mut hash = std::collections::hash_map::DefaultHasher::new();
                            (&m.role, &m.content, &m.model_name, m.interrupted, m.versions.len(), m.version_index).hash(&mut hash);
                            // The plan button shows only on the last plan while plan-first is on.
                            (m.plan, m.checkpoint.is_some(), m.restored_from.is_some(), m.learned.iter().map(|l| l.status as u8).collect::<Vec<_>>(), self.store.chats[i].agent.plan_first && self.store.chats[i].agent.enabled).hash(&mut hash);
                            m.stats.as_ref().map(|s| stats_line(s,s.elapsed_s)).hash(&mut hash);
                            // The icon beside the model name sets the header row's height.
                            (self.store.settings.density as u8, self.store.settings.model_icon_size.to_bits(), self.store.settings.model_icon).hash(&mut hash);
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
                                        use crate::model::ReplyBlock;
                                        let blocks = m.reply_blocks();
                                        let times = m.stats.iter().flat_map(|s| &s.agent_steps)
                                            .filter_map(|s| Some((s.action_id?, s.seconds))).collect();
                                        let font_size = self.store.settings.font_size;
                                        for (part, block) in blocks.iter().enumerate() {
                                            let live = streaming && part + 1 == blocks.len();
                                            ui.push_id(("reply-block", m.version_index, m.time, part), |ui| {
                                                match block {
                                                    ReplyBlock::Thinking(r) => {
                                                        if reasoning_block(ui, ui.id(), &m.reasoning[r.clone()], live, font_size) {
                                                            ctx.data_mut(|d| d.insert_temp(hold, true));
                                                        }
                                                    }
                                                    ReplyBlock::Tools(r) => {
                                                        let actions = &m.agent_actions[r.clone()];
                                                        if let Some(a) = crate::agent_ui::cards(ui, actions, self.busy, &times) {
                                                            action = Some(Action::UndoAgent(n, r.start + a));
                                                        }
                                                    }
                                                    ReplyBlock::SubAgent { index, actions } => {
                                                        if let Some(sub) = m.subagents.get(*index) {
                                                            if crate::agent_ui::subagent_card(ui, sub, actions.len()) {
                                                                action = Some(Action::OpenSubAgent(n, *index));
                                                            }
                                                            ui.add_space(4.0);
                                                        }
                                                    }
                                                    ReplyBlock::Text(r) => {
                                                        let text = &m.content[r.clone()];
                                                        let mut render = |ui: &mut egui::Ui| {
                                                            message_text(ui, text, user, font_size, &mut self.cache, live && !searching)
                                                        };
                                                        if searching {
                                                            found.extend(find::highlight(ui, &query, selected, found.len(), render));
                                                        } else {
                                                            render(ui);
                                                        }
                                                    }
                                                }
                                            });
                                        }
                                        if !m.agent_actions.is_empty() && !streaming && crate::agent_changes::panel(ui, egui::Id::new(("agent-changes", self.store.active, n, m.version_index)), &m.agent_actions, self.busy) {action=Some(Action::UndoAllAgent(n));}
                                        let task_changed = m.agent_actions.iter().any(|a| a.state != crate::agent_tools::State::Failed && matches!(a.tool.as_str(), "edit_file" | "create_file" | "run_command"));
                                        if m.checkpoint.is_some() && task_changed && !streaming && !self.busy {
                                            if let Some(a) = crate::agent_changes::snapshot_row(ui, egui::Id::new(("agent-snapshot", self.store.active, n, m.version_index)), m.restored_from.is_some()) {action=Some(Action::Snapshot(n,a));}
                                        }
                                        if !m.learned.is_empty() && !streaming {
                                            if let Some(a) = crate::agent_changes::learned(ui, egui::Id::new(("agent-learned", self.store.active, n, m.version_index)), &m.learned) {action=Some(Action::Learn(n,a));}
                                        }
                                        if m.content.is_empty() && m.attachments.is_empty() {
                                            ui.horizontal(|ui| {
                                                if streaming {crate::motion::dots(ui,colors.accent,(self.store.settings.font_size-2.0).clamp(14.0,22.0));}
                                                ui.label(RichText::new(if self.busy && n+1==self.store.chats[i].messages.len() {tr(self.reply_state.label())} else if m.interrupted {tr("Ответ прерван")} else {tr("Готовлю ответ…")}).color(colors.muted));
                                            });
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
                            ui.add_space(2.0 + 2.0 * self.store.settings.density.gap());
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
            Some(Action::Learn(n, a)) => self.learn_action(n, a),
            Some(Action::Snapshot(n, a)) => self.snapshot_action(n, a),
            Some(Action::OpenSubAgent(n, k)) => {
                let i = self.index();
                self.subagent_view = Some((self.store.chats[i].id, n, k));
            }
            None => {}
        }
    }
    /// One sub-agent's conversation of answer `n`, in place of the chat:
    /// the step it got, then what it thought, did and reported. None when
    /// it no longer exists (or the user went back); otherwise the action
    /// to undo, if any.
    pub(crate) fn subagent_chat(&mut self, ui: &mut egui::Ui, i: usize, n: usize, k: usize) -> Option<Option<usize>> {
        use crate::model::ReplyBlock;
        let colors = self.store.settings.theme.palette();
        let font_size = self.store.settings.font_size;
        let busy = self.busy;
        let last = n + 1 == self.store.chats[i].messages.len();
        let m = self.store.chats[i].messages.get(n)?;
        let sub = m.subagents.get(k)?;
        let mut back = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let mut undo = None;
        let (mark, color, word) = crate::agent_ui::subagent_state(sub.status, &colors);
        let full = transcript_width(ui.available_width(), self.store.settings.transcript_width);
        ui.horizontal(|ui| {
            back |= ui.button(tr("← К чату")).on_hover_text(tr("Вернуться к ответу агента (Esc)")).clicked();
            ui.add_space(8.0);
            ui.label(RichText::new(mark).color(color));
            ui.label(RichText::new(crate::lformat!("Суб-агент · шаг {} из {}", "Sub-agent · step {} of {}", sub.step, sub.steps)).size(theme::size::TITLE).color(colors.text));
            if sub.attempt > 1 {
                ui.label(RichText::new(crate::lformat!("попытка {}", "attempt {}", sub.attempt)).color(colors.muted));
            }
            ui.label(RichText::new(word).color(color));
            ui.label(RichText::new(crate::lformat!("· ход {} из {}", "· turn {} of {}", sub.turn, sub.max_turns)).color(colors.muted));
        });
        ui.label(RichText::new(tr("Отдельный контекст: суб-агент видит только задание шага и карту проекта, а не весь чат.")).size(theme::size::SMALL).color(colors.muted));
        ui.add_space(8.0);
        ui.separator();
        egui::ScrollArea::vertical().id_salt(("subagent-chat", self.store.active, n, k))
            .auto_shrink([false, false]).stick_to_bottom(sub.status == crate::model::SubStatus::Running).show(ui, |ui| {
            let available = ui.available_width();
            ui.horizontal(|ui| {
                ui.add_space(((available - full) * 0.5).max(0.0));
                ui.vertical(|ui| {
                    ui.set_width(full);
                    ui.add_space(10.0);
                    // The step as the worker was given it.
                    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                        egui::Frame::new().fill(colors.user).corner_radius(14).inner_margin(16).show(ui, |ui| {
                            ui.set_max_width((full * 0.78).min(660.0));
                            // The bubble sits on the right; its text reads from the left.
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.label(RichText::new(tr("Задание шага")).size((font_size - 3.0).clamp(14.0, 20.0)).color(colors.accent));
                                ui.add_space(4.0);
                                ui.add(egui::Label::new(RichText::new(&sub.brief).size(font_size).color(colors.text)).wrap().selectable(true));
                            });
                        });
                    });
                    ui.add_space(10.0);
                    egui::Frame::new().inner_margin(16).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            crate::icons::model_icon(ui, self.store.settings.model_icon_size, self.store.settings.model_icon, busy && last && sub.status == crate::model::SubStatus::Running);
                            ui.label(RichText::new(tr("Суб-агент")).size((font_size - 3.0).clamp(14.0, 20.0)).color(colors.muted));
                        });
                        ui.add_space(4.0);
                        let times = m.stats.iter().flat_map(|s| &s.agent_steps)
                            .filter_map(|s| Some((s.action_id?, s.seconds))).collect();
                        let running = busy && last && sub.status == crate::model::SubStatus::Running;
                        for (part, block) in sub.blocks.iter().enumerate() {
                            let live = running && part + 1 == sub.blocks.len();
                            ui.push_id(("subagent-block", n, k, part), |ui| match block {
                                ReplyBlock::Thinking(r) => {
                                    if let Some(text) = sub.reasoning.get(r.clone()) {
                                        reasoning_block(ui, ui.id(), text, live, font_size);
                                    }
                                }
                                ReplyBlock::Tools(r) => {
                                    if let Some(actions) = m.agent_actions.get(r.clone()) {
                                        if let Some(a) = crate::agent_ui::cards(ui, actions, busy, &times) {
                                            undo = Some(r.start + a);
                                        }
                                    }
                                }
                                ReplyBlock::Text(r) => {
                                    if let Some(text) = sub.content.get(r.clone()) {
                                        message_text(ui, text, false, font_size, &mut self.cache, live);
                                    }
                                }
                                ReplyBlock::SubAgent { .. } => {}
                            });
                        }
                        if sub.blocks.is_empty() && running {
                            ui.horizontal(|ui| {
                                crate::motion::dots(ui, colors.accent, (font_size - 2.0).clamp(14.0, 22.0));
                                ui.label(RichText::new(tr("Суб-агент думает…")).color(colors.muted));
                            });
                        }
                        if !sub.summary.is_empty() {
                            ui.add_space(8.0);
                            egui::Frame::new().fill(colors.surface).stroke(egui::Stroke::new(1.0, colors.line)).corner_radius(10).inner_margin(12).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(mark).color(color));
                                    ui.label(RichText::new(tr("Отчёт оркестратору")).strong().color(colors.text));
                                });
                                ui.add(egui::Label::new(RichText::new(&sub.summary).color(colors.text)).wrap().selectable(true));
                            });
                        }
                    });
                    ui.add_space(20.0);
                });
            });
        });
        if back {
            self.subagent_view = None;
        }
        Some(undo)
    }
}
