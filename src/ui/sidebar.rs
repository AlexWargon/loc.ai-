//! Left panel: logo, navigation and the chat list.
use super::*;

pub(crate) fn logo(ui: &mut egui::Ui) {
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

impl App {
    pub(crate) fn sidebar_contents(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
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
        // Every row has one width, taken from the panel before the list and
        // a little narrower than it. Measured per row, a row a few pixels too
        // wide widened the space for the next one ("⋯" crept right); measured
        // inside the list, or as wide as the panel, the rows held the panel
        // at its width, so it would not narrow and a floating one spread.
        let row_width = (ui.available_width() - 12.0).max(120.0);
        egui::ScrollArea::vertical()
            .id_salt("recent")
            .auto_shrink([false, false])
            .max_height(ui.available_height().max(40.0))
            .show(ui, |ui| {
                let busy = self.busy;
                let mut row = |ui: &mut egui::Ui, c: &crate::model::Chat| {
                    ui.push_id(c.id, |ui| {
                        // A fixed box per row: the title button on the left,
                        // the menu in a fixed slot on the right. Nothing in a
                        // row can move the menu, whatever the title.
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(row_width, 37.0), egui::Sense::hover());
                        let menu_width = 32.0;
                        let title_rect = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right() - menu_width - 6.0, rect.bottom()));
                        let menu_rect = egui::Rect::from_min_max(egui::pos2(rect.right() - menu_width, rect.top()), rect.max);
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
                        let r = ui
                            .add_enabled_ui(!busy, |ui| {
                                ui.put(
                                    title_rect,
                                    egui::Button::new(RichText::new(title).size(theme::size::UI).color(colors.text))
                                        .fill(if c.id == active { colors.selection } else { Color32::TRANSPARENT })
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
                        ui.scope_builder(egui::UiBuilder::new().max_rect(menu_rect), |ui| {
                            ui.add_enabled_ui(!busy, |ui| {
                                egui::containers::menu::MenuButton::from_button(
                                    egui::Button::new(RichText::new("⋯").size(19.0).color(colors.muted))
                                        .frame_when_inactive(false)
                                        .min_size(egui::vec2(menu_width, 37.0)),
                                )
                                .ui(ui, |ui| {
                                    if ui.button(tr("Переименовать")).clicked() {
                                        chat_action = Some(ChatAction::Rename(c.id, c.title.clone()));
                                        ui.close();
                                    }
                                    if ui
                                        .button(if c.pinned { tr("Открепить") } else { tr("Закрепить") })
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
                };
                let groups = chat_groups(&self.store.chats, &self.search);
                // With one project (or none) a header would only take room.
                if groups.len() < 2 {
                    for c in groups.iter().flat_map(|(_, chats)| chats) {
                        row(ui, c);
                    }
                    return;
                }
                for (project, chats) in &groups {
                    let name = if project.is_empty() {
                        tr("Без проекта").to_string()
                    } else {
                        std::path::Path::new(project)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| project.clone())
                    };
                    let group = egui::CollapsingHeader::new(
                        RichText::new(name).size(theme::size::SMALL).color(colors.muted),
                    )
                    .id_salt(("chat-group", project.as_str()))
                    .default_open(true)
                    .show_unindented(ui, |ui| {
                        for c in chats {
                            row(ui, c);
                        }
                    });
                    if !project.is_empty() {
                        group.header_response.on_hover_text(project.as_str());
                    }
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
}

/// Chats that match the search, grouped by agent project: groups by their
/// latest chat, chats pinned first and then newest first.
pub(crate) fn chat_groups<'a>(chats: &'a [crate::model::Chat], search: &str) -> Vec<(String, Vec<&'a crate::model::Chat>)> {
    let mut groups: Vec<(String, Vec<&crate::model::Chat>)> = Vec::new();
    for c in chats.iter().filter(|c| c.matches(search)) {
        match groups.iter_mut().find(|(project, _)| *project == c.agent.project) {
            Some((_, list)) => list.push(c),
            None => groups.push((c.agent.project.clone(), vec![c])),
        }
    }
    for (_, list) in &mut groups {
        list.sort_by_key(|c| (std::cmp::Reverse(c.pinned), std::cmp::Reverse(c.updated)));
    }
    groups.sort_by_key(|(_, list)| std::cmp::Reverse(list.iter().map(|c| c.updated).max().unwrap_or(0)));
    groups
}
