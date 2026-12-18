//! Message box: input, attachments, queue, thinking toggle and send/stop.
use super::*;

#[derive(Clone, Copy)]
pub(crate) enum ComposerIcon {
    Attach,
    Emoji,
    Send,
    Stop,
}
/// Composer chip that opens a menu with the model's thinking level.
pub(crate) fn thinking_toggle(ui: &mut egui::Ui, level: crate::model::ThinkingLevel, wide: bool) -> egui::Response {
    let colors = theme::current(ui.ctx());
    let on = level.enabled();
    let label = if on { tr(level.label()) } else if wide { tr("Размышления") } else { tr("Мысли") };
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
/// Thinking-level menu opened by the composer chip: click the chip to open it.
/// Returns true when the level changed.
pub(crate) fn thinking_menu(ui: &mut egui::Ui, level: &mut crate::model::ThinkingLevel) -> bool {
    let mut changed = false;
    for candidate in crate::model::ThinkingLevel::ALL {
        if ui.selectable_label(*level == candidate, tr(candidate.label())).clicked() {
            changed = *level != candidate;
            *level = candidate;
            ui.close();
        }
    }
    changed
}
pub(crate) fn composer_button(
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
        let hover = crate::motion::toggle(ui.ctx(),
            response.id.with("hover"),
            enabled && response.hovered(),
            0.09,
        );
        let pressed = enabled && response.is_pointer_button_down_on();
        let background = if primary && enabled {
            colors
                .green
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
                    colors.green
                } else if primary && enabled {
                    colors.green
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
pub(crate) fn attachment_cards(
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

impl App {
    fn composer_modes(&mut self, ui: &mut egui::Ui, wide: bool) {
        self.agent_controls(ui);
        let chip = thinking_toggle(ui,self.store.settings.thinking,wide).on_hover_text(tr("Размышления: модель сначала думает, потом отвечает. Медленнее, но лучше на сложных задачах. Размышления тратят токены из «Макс. токенов» ответа."));
        let picked = egui::Popup::menu(&chip).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            thinking_menu(ui,&mut self.store.settings.thinking)
        }).is_some_and(|r| r.inner);
        if picked {
            self.persist();
        }
    }

    /// Messages waiting for the current reply to end, each removable.
    pub(crate) fn queued_messages(&mut self, ui: &mut egui::Ui, i: usize) {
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
    pub(crate) fn composer(&mut self, ctx: &egui::Context) {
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
                let agent_mode = self.store.chats[i].agent.enabled;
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
                        if self.attachments_loading>0 {ui.horizontal(|ui|{crate::motion::dots(ui, colors.accent, 14.);ui.label(RichText::new(tr("Читаю файлы…")).size(theme::size::SMALL).color(colors.muted));});}
                        ui.horizontal_top(|ui| {
                            let input = ui.add(
                                egui::TextEdit::multiline(&mut self.store.chats[i].draft)
                                    .id(id)
                                    .font(egui::FontId::proportional(self.store.settings.font_size))
                                    .hint_text(if agent_mode {tr("Опишите задачу…")} else {tr("Напишите сообщение…")})
                                    .desired_rows(match self.store.settings.density {
                                        theme::Density::Compact => 1,
                                        theme::Density::Normal => 2,
                                        theme::Density::Comfortable => 3,
                                    })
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
                        let compact = ui.available_width() < 470.0;
                        if compact {
                            ui.horizontal(|ui| self.composer_modes(ui, false));
                        }
                        ui.horizontal(|ui| {
                            let wide=ui.available_width()>=600.0;
                            let attach=composer_button(ui,ComposerIcon::Attach,None,true,false)
                                .on_hover_text(tr("Прикрепить файлы или вставить картинку из буфера · Ctrl+V"));
                            egui::Popup::menu(&attach).show(|ui| {
                                if ui.button(tr("Выбрать файлы…")).clicked(){ui.close();self.attach_dialog(ctx);}
                                if ui.button(tr("Вставить картинку · Ctrl+V")).clicked(){ui.close();self.paste_image(ctx,true);}
                            });
                            let emoji = composer_button(ui,ComposerIcon::Emoji,None,true,false).on_hover_text(tr("Смайлики"));
                            if !compact { self.composer_modes(ui, wide); }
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
                                    if composer_button(ui,ComposerIcon::Send,wide.then(||tr("Отправить")),enabled,true).on_hover_text(tip).clicked() || enter {self.send(ctx);}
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
                if self.store.chats[i].agent.enabled {
                    ui.horizontal_wrapped(|ui| {
                        crate::icons::Glyph::Folder.show(ui, colors.green);
                        let cfg = &self.store.chats[i].agent;
                        let name = std::path::Path::new(&cfg.project).file_name()
                            .and_then(|p|p.to_str()).unwrap_or(tr("Выбрать проект…"));
                        let choose = ui.add_enabled(!self.busy,egui::Button::new(name.chars().take(28).collect::<String>()).frame(false))
                            .on_hover_text(&cfg.project).clicked();
                        let status = if cfg.read_only {tr("Только чтение")} else if cfg.auto_approve {tr("Без подтверждений")} else {""};
                        if !status.is_empty() {ui.label(RichText::new(status).size(theme::size::SMALL).color(colors.green));}
                        if cfg.plan_first && !cfg.read_only {ui.small(tr("Сначала план"));}
                        if cfg.long_run && !(cfg.subagents && !cfg.read_only) {ui.small(tr("Долгая работа (эксперимент)"));}
                        // Always in sight: the switch between one long session
                        // and steps done by sub-agents with a clean context.
                        let read_only = cfg.read_only;
                        let subagents = ui.add_enabled(!self.busy && !read_only,
                            egui::Checkbox::new(&mut self.store.chats[i].agent.subagents, tr("Суб-агенты")))
                            .on_hover_text(tr("Планировщик делит задачу на 3–7 проверяемых шагов, и каждый шаг делает отдельный суб-агент в своём чистом чате, не больше 10 ходов. Контекст суб-агента: Shared — до 16 тыс. токенов, Isolated — весь контекст модели. Перед каждым шагом делается снимок проекта; неудачный шаг откатывается и повторяется с описанием ошибки. Повторы одного и того же действия блокируются. В ответе остаётся только итоговый отчёт по шагам."))
                            .on_disabled_hover_text(tr("В режиме «Только чтение» суб-агенты не работают: им нужно править файлы."));
                        let mut changed = subagents.changed();
                        if self.store.chats[i].agent.subagents && !read_only {
                            changed |= crate::agent_ui::subagent_context_switch(ui, &mut self.store.chats[i].agent.subagent_context, !self.busy);
                            changed |= crate::agent_ui::subagent_checks_box(ui, &mut self.store.chats[i].agent.subagent_checks, !self.busy);
                        }
                        if changed { self.persist(); }
                        if choose { self.choose_agent_project(); }
                    });
                }
                self.reply_status(ui);
            });
    }
}
