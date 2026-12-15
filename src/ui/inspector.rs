//! Right panel: model, generation settings, context breakdown, memory and statistics, plus the settings page.
use super::*;

/// Reply statistics as labelled fields: caption above, value below.
pub(crate) fn stats_fields(ui: &mut egui::Ui, s: &GenerationStats) {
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
pub(crate) fn memory_meter(ui: &mut egui::Ui, used: Option<f64>, total: Option<f64>) {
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
pub(crate) const CONTEXT_SIZES: [u64; 9] = [4096, 8192, 16384, 24576, 32768, 49152, 65536, 98304, 131072];
/// 697 → "697", 2697 → "2.7K", 32768 → "32.8K".
/// The parts of the context window, as (label, tokens, colour), in the
/// order they are drawn; "free" last.
pub(crate) fn context_parts(b: &crate::context::Breakdown, p: &theme::Palette) -> Vec<(String, u64, Color32)> {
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
pub(crate) fn context_view(ui: &mut egui::Ui, b: &crate::context::Breakdown, server: u64) {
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

// Token categories are estimates. Keep fixed instructions and tools when possible and match the
// server's actual total for the current agent window after compaction.
fn agent_window(mut b: crate::context::Breakdown, reported: u64) -> crate::context::Breakdown {
    if reported == 0 || b.context == 0 { return b; }
    let used = reported.min(b.context);
    let estimate = (b.instructions + b.agent + b.attachments).max(used);
    let scale = |n: u64| (n as u128 * used as u128 / estimate as u128) as u64;
    b.instructions = scale(b.instructions);
    b.agent = scale(b.agent);
    b.attachments = scale(b.attachments);
    b.messages = used - b.instructions - b.agent - b.attachments;
    b.reply = b.reply.min(b.context - used);
    b.free = b.context - used - b.reply;
    b
}

fn switch(ui: &mut egui::Ui, value: &mut bool, text: &str) -> egui::Response {
    let p = theme::current(ui.ctx());
    let (rect, mut r) = ui.allocate_exact_size(egui::vec2(ui.available_width(),32.0),egui::Sense::click());
    if r.clicked() { *value = !*value; r.mark_changed(); }
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox,ui.is_enabled(),*value,text));
    let rail = egui::Rect::from_center_size(rect.right_center()-egui::vec2(21.0,0.0),egui::vec2(40.0,22.0));
    let v = crate::motion::toggle(ui.ctx(), r.id, *value, 0.16);
    ui.painter().rect_filled(rail,11,p.line.lerp_to_gamma(p.accent,v));
    if r.has_focus() || r.hovered() {
        ui.painter().rect_stroke(rail.expand(2.0),13,egui::Stroke::new(1.0,p.accent),egui::StrokeKind::Outside);
    }
    ui.painter().circle_filled(rail.left_center()+egui::vec2(11.0+v*18.0,0.0),8.0,Color32::WHITE);
    ui.painter().with_clip_rect(ui.clip_rect().intersect(egui::Rect::from_min_max(rect.min,rail.left_bottom()-egui::vec2(6.0,-5.0))))
        .text(rect.left_center(),egui::Align2::LEFT_CENTER,text,egui::FontId::proportional(theme::size::UI),p.text);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[test]
fn agent_window_tracks_the_server_even_after_history_is_compacted() {
    let b = crate::context::Breakdown { context:49152,messages:219000,agent:2000,instructions:45,reply:8192,..Default::default() };
    let active = agent_window(b.clone(),21645);
    assert_eq!(active.used(),21645);
    assert_eq!(active.agent,2000);
    assert_eq!(active.instructions,45);
    assert_eq!(active.used()+active.reply+active.free,49152);
    assert_eq!(agent_window(b.clone(),0),b);
    assert_eq!(agent_window(b,49152).reply,0);
}

impl App {
    pub(crate) fn inspector_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
                let t = crate::motion::toggle(ctx, r.id.with("tab-underline"), selected, 0.18);
                if t > 0.0 {
                    let center = r.rect.center_bottom() + egui::vec2(0., 7.);
                    let offset = egui::vec2(0.5 * r.rect.width() * t, 0.);
                    ui.painter().line_segment([center - offset, center + offset],
                        egui::Stroke::new(2.5, colors.accent.gamma_multiply(t)));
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
                let gap = self.store.settings.density.gap();
                ui.spacing_mut().item_spacing = egui::vec2(8.0, gap);
                ui.spacing_mut().interact_size.y = 26.0 + gap;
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
                    let i = self.index();
                    let tokens = self.store.chats[i].last_tokens.max(self.used);
                    let b = self.context_breakdown(ui.ctx());
                    section(ui, tr("Окно контекста"));
                    ui.horizontal(|ui| {
                        let used = format!("≈{} / {}", compact_tokens(b.used()), compact_tokens(b.context));
                        ui.label(RichText::new(used).font(theme::figures(theme::size::UI)).color(colors.text))
                            .on_hover_text(tr("Занято"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let pct = b.used() as f32 / b.context.max(1) as f32 * 100.0;
                            ui.label(RichText::new(format!("{pct:.0}%")).font(theme::figures(theme::size::UI)).color(colors.green));
                        });
                    });
                    ui.add_space(6.0);
                    ui.scope(|ui| {ui.spacing_mut().interact_size.y=20.0; context_view(ui, &b, tokens);});
                    ui.add_space(10.0);
                    self.context_size_picker(ui,ctx);
                    ui.add_space(8.0);
                    ui.separator();
                    section(ui,tr("Производительность"));
                    self.performance(ui);
                    ui.add_space(8.0);
                    ui.separator();
                    section(ui,tr("Модель"));
                    self.model_picker(ui,ctx);
                    ui.horizontal_wrapped(|ui| {
                        if ui.link(tr("Модели Strata…")).clicked() { self.strata_models.open=true; }
                        if ui.link(tr("Загрузки моделей")).clicked() { self.downloads.open(); }
                    });
                    disclosure(ui,"generation-options",tr("Параметры генерации"),|ui| {
                    ui.add_space(15.0);row(ui,"Temperature",&format!("{:.2}",self.store.settings.temperature));
                    changed|=num_slider(ui,&mut self.store.settings.temperature,0.0..=1.5,0.01).changed();
                    ui.add_space(10.0);row(ui,tr("Максимальный ответ"),&format!("{}",self.store.settings.max_tokens));
                    changed|=num_slider(ui,&mut self.store.settings.max_tokens,256..=8192,64.0).changed();
                    ui.add_space(10.0);ui.label(RichText::new(tr("Размышления")).size(theme::size::UI).color(colors.muted));
                    let mut thinking=self.store.settings.thinking;
                    egui::ComboBox::from_id_salt("thinking-level").selected_text(tr(thinking.label())).width(ui.available_width()-8.0).show_ui(ui,|ui| {
                        for level in crate::model::ThinkingLevel::ALL {
                            ui.selectable_value(&mut thinking,level,tr(level.label()));
                        }
                    });
                    if thinking!=self.store.settings.thinking {
                        self.store.settings.thinking=thinking;
                        changed=true;
                    }
                    changed |= ui.checkbox(&mut self.store.settings.fast_navigation,
                        tr("Ускорять навигацию агента в Strata"))
                        .on_hover_text(tr("После поиска, списка файлов или оглавления агент снижает размышления до низкого уровня на один запрос. Выключенные размышления остаются выключенными."))
                        .changed();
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
                    ui.add_space(10.0);row(ui,"Top-k",&format!("{}",self.store.settings.top_k));
                    changed|=num_slider(ui,&mut self.store.settings.top_k,1..=200,1.0).changed();
                    ui.add(egui::Label::new(RichText::new(tr("На каждом шаге остаются только k наиболее вероятных токенов. Больше — больше разнообразия, меньше — связнее.")).size(theme::size::SMALL).color(colors.muted)).wrap());
                    ui.add_space(10.0);row(ui,"Frequency penalty",&format!("{:.2}",self.store.settings.frequency_penalty));
                    changed|=num_slider(ui,&mut self.store.settings.frequency_penalty,0.0..=2.0,0.05).changed();
                    ui.add(egui::Label::new(RichText::new(tr("Штраф за частоту: чем чаще токен встречался, тем сильнее он подавляется. Помогает в длинных ответах от повторов.")).size(theme::size::SMALL).color(colors.muted)).wrap());
                    });
                    ui.add_space(8.0);
                    });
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
                        section(ui, tr("Плотность интерфейса"));
                        let density = &mut self.store.settings.density;
                        egui::ComboBox::from_id_salt("interface-density")
                            .selected_text(density.label())
                            .width(ui.available_width() - 8.0)
                            .show_ui(ui, |ui| {
                                use theme::Density::*;
                                for mode in [Compact, Normal, Comfortable] {
                                    changed |= ui.selectable_value(density, mode, mode.label()).changed();
                                }
                            });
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
                        section(ui, tr("Обучение агента"));
                        let mut learning = self.store.settings.learning;
                        egui::ComboBox::from_id_salt("agent-learning")
                            .selected_text(tr(learning.label()))
                            .width((ui.available_width() - 8.0).max(64.0))
                            .show_ui(ui, |ui| {
                                for mode in crate::memory::Mode::ALL {
                                    ui.selectable_value(&mut learning, mode, tr(mode.label()));
                                }
                            });
                        if learning != self.store.settings.learning { self.store.settings.learning = learning; changed = true; }
                        ui.add(egui::Label::new(RichText::new(tr("После решения, прошедшего проверку, агент предлагает уроки и навыки. Они хранятся в .agent\\ проекта и в папке истории; их можно править и удалять.")).size(theme::size::SMALL).color(colors.muted)).wrap());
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
                        if ui.button(tr("Открыть папку истории")).clicked() {
                            if let Err(e) = open_folder(self.data_file.parent().unwrap_or(&self.root)) {
                                self.error = Some(lformat!("Не удалось открыть папку истории: {e}", "Could not open history folder: {e}"));
                            }
                        }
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
    pub(crate) fn change_theme(&mut self, selected: theme::Theme, ctx: &egui::Context) {
        if self.store.settings.theme == selected {
            return;
        }
        self.store.settings.theme = selected;
        selected.apply(ctx);
        self.cache = CommonMarkCache::default();
        self.persist();
    }
    pub(crate) fn theme_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
    pub(crate) fn model_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let colors = self.store.settings.theme.palette();
        let mut key = self.store.settings.selected_model.clone();
        let label = self.model_label();
        ui.add_enabled_ui(!self.busy && !self.connecting && !self.strata_models.preparing(), |ui| {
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
                                                "{}{}{}{}",
                                                m.label,
                                                if m.backend == backends::Backend::Strata { format!(" · {}K", m.context / 1024) } else { String::new() },
                                                if m.mtp { " · MTP" } else { "" },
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
                    if ui.button(tr("Модели Strata…")).clicked() {
                        self.strata_models.open = true;
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            !self.busy && !self.connecting && !self.strata_models.preparing(),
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
                    !self.busy && !self.connecting && !self.strata_models.preparing(),
                    egui::Button::new(tr("Выгрузить текущую модель")).frame(false),
                )
                .clicked()
            {
                self.unload(ctx);
            }
        }
    }
    pub(crate) fn model_power(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.model_power_button(ui, ctx, true);
    }
    pub(crate) fn model_power_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, full_width: bool) {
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
                !self.busy && !self.connecting && !self.strata_models.preparing(),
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
    pub(crate) fn context_size_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
                ui.add_enabled_ui(!self.busy && !self.connecting && !self.strata_models.preparing(), |ui| {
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
                crate::strata_models::set_context(&self.root, &model, chosen)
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
        if strata {
            let (mut mtp, mut vision) = (model.mtp, model.vision);
            ui.add_space(6.0);
            ui.add_enabled_ui(!self.busy && !self.connecting && !self.strata_models.preparing(), |ui| {
                switch(ui,&mut mtp, tr("MTP · ускорение генерации"))
                    .on_hover_text(tr("Ускоряет генерацию кода. На длинном входе ожидание первого токена может вырасти."));
                switch(ui,&mut vision, tr("Vision · анализ изображений"))
                    .on_hover_text(tr("Разрешает отправлять изображения в Strata. Требует дополнительной памяти."));
            });
            if (mtp, vision) != (model.mtp, model.vision) {
                match crate::strata_models::set_features(&self.root, &model, mtp, vision) {
                    Ok(saved) => {
                        if let Some(entry) = self.models.iter_mut().find(|m| m.key == key) {
                            *entry = saved;
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
        let loaded = self.active_model.as_ref().filter(|a| a.key == key);
        let wanted = if strata {
            self.models.iter().find(|m| m.key == key).map_or(configured, |m| m.context)
        } else {
            self.store.settings.context_sizes.get(&key).copied().unwrap_or(model.context)
        };
        let pending = loaded.is_some_and(|active| {
            active.context != wanted || (strata && self.models.iter().any(|m| m.key == key
                && (active.mtp != m.mtp || active.vision != m.vision)))
        });
        if strata {
            if let Some(active) = loaded {
                let state = |on: bool| if on { tr("Вкл") } else { tr("Выкл") };
                let status = format!("{}K · MTP {} · Vision {}", active.context / 1024,
                    state(active.mtp), state(active.vision));
                ui.label(RichText::new(format!("{}  {}", tr("Сейчас"), status)).size(theme::size::SMALL));
            } else if !self.connecting {
                ui.small(tr("Настройки применятся при загрузке модели."));
            }
        }
        if pending {
            ui.add(egui::Label::new(RichText::new(tr("Изменения применятся после перезапуска модели."))
                .size(theme::size::SMALL).color(colors.accent)).wrap());
            if ui.add_enabled(!self.busy && !self.connecting && !self.strata_models.preparing(), egui::Button::new(tr("Перезапустить модель"))).clicked() {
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
        let vision = self.active_model.as_ref().is_some_and(|m| m.vision);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.store.active, chat.messages.len(), chat.window_start, self.context, self.store.settings.max_tokens).hash(&mut h);
        (self.store.settings.system_prompt.len(), agent, vision, chat.agent.read_only, chat.token_scale.to_bits()).hash(&mut h);
        if let Some(m) = chat.messages.last() {
            (m.content.len(), m.agent_wire.len(), m.attachments.len()).hash(&mut h);
        }
        let id = egui::Id::new(("context-breakdown", h.finish()));
        if let Some(b) = ctx.data(|d| d.get_temp::<std::sync::Arc<crate::context::Breakdown>>(id)) {
            return if agent {agent_window((*b).clone(),chat.last_tokens.max(self.used))} else {(*b).clone()};
        }
        let tools = agent.then(|| crate::agent_tools::definitions(chat.agent.read_only, false, vision).to_string());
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
        if agent {agent_window(b,chat.last_tokens.max(self.used))} else {b}
    }

    fn performance(&self, ui: &mut egui::Ui) {
        let p = theme::current(ui.ctx());
        let mut samples: Vec<_> = self.stats.agent_steps.iter().rev().filter_map(|step| step.request.as_ref()?.rate)
            .filter(|v| v.is_finite() && *v > 0.0).take(32).collect();
        samples.reverse();
        let speed = self.stats.tokens_per_s.filter(|v| v.is_finite() && *v > 0.0);
        let (r, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(),52.0),egui::Sense::hover());
        let graph = egui::Rect::from_min_max(r.min+egui::vec2(1.0,5.0),r.max-egui::vec2(94.0,6.0));
        if samples.len() >= 2 && graph.width()>32.0 {
            let max = samples.iter().copied().fold(1.0,f64::max);
            let mut prev = None;
            for (i,v) in samples.iter().enumerate() {
                let pt = egui::pos2(graph.left()+graph.width()*i as f32/(samples.len()-1) as f32,
                    graph.bottom()-graph.height()*(*v/max) as f32);
                if let Some(last) = prev {ui.painter().line_segment([last,pt], egui::Stroke::new(1.8,p.accent));}
                prev = Some(pt);
            }
            if let Some(pt) = prev {ui.painter().circle_filled(pt,3.0,p.accent);}
            response.on_hover_text(tr("График скорости по запросам"));
        } else if graph.width()>55.0 {
            ui.painter().text(r.left_center(),egui::Align2::LEFT_CENTER,tr("Скорость"),egui::FontId::proportional(13.0),p.muted);
        }
        let rate = speed.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
        ui.painter().text(r.right_center(),egui::Align2::RIGHT_CENTER,format!("{rate} t/s"),theme::figures(19.0),p.text);
        if let Some(first)=self.stats.ttft_s { row(ui,"TTFT",&lformat!("{first:.2} с","{first:.2} s")); }
        if let Some((cached,total))=self.stats.agent_cache() {
            row(ui,tr("KV-кэш задачи"), &format!("{:.1}%",cached as f64*100.0/total as f64));
        }
    }
    pub(crate) fn generation_statistics(&self, ui: &mut egui::Ui) {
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
        if !self.stats.agent_steps.is_empty() {
            if let Some((cached, total)) = self.stats.agent_cache() {
                let ratio = cached as f64 * 100.0 / total as f64;
                row(ui, tr("KV-кэш задачи"), &format!("{ratio:.1}%"));
                ui.small(lformat!("{cached} из {total} входных токенов использованы повторно",
                                  "{cached} of {total} input tokens reused"));
            }
            disclosure(ui, "agent-timings", tr("Шаги агента"), |ui| {
                let count = |n: Option<u64>| n.map(|v| v.to_string()).unwrap_or_else(|| "—".into());
                for (i, step) in self.stats.agent_steps.iter().enumerate() {
                    let title = format!("{}. {}", i + 1, step.name);
                    let s = step.seconds;
                    row(ui, &title, &lformat!("{s:.2} с", "{s:.2} s"));
                    if let Some(r) = &step.request {
                        let first = r.first_s.map(|v| format!("{v:.2}")).unwrap_or_else(|| "—".into());
                        let rate = r.rate.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
                        ui.small(format!("{} · TTFT {} s · {} t/s", tr(r.effort.label()), first, rate));
                        let (input, cached, output) = (count(r.input), count(r.cached), count(r.output));
                        ui.small(lformat!("Вход {input} · кэш {cached} · выход {output}",
                                          "Input {input} · cached {cached} · output {output}"));
                    }
                }
            });
        }
        if let Some(n) = self.stats.cached_tokens {
            row(ui, tr("Из кэша"), &lformat!("{n} ток.", "{n} tokens"));
        }
        if let Some(n) = self.stats.prompt_per_s {
            row(ui, tr("Обработка запроса"), &format!("{n:.0} t/s"));
        }
    }
    pub(crate) fn memory_panel(&self, ui: &mut egui::Ui) {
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
}
