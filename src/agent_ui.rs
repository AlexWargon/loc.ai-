use crate::{
    App,
    agent_tools::{Action, State},
    i18n::tr,
    theme,
};
use eframe::egui::{self, RichText};

pub fn diff(action: &Action) -> String {
    let old: Vec<_> = action.before.as_deref().unwrap_or("").lines().collect();
    let new: Vec<_> = action.after.as_deref().unwrap_or("").lines().collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut lines = vec![
        format!(
            "--- {}",
            action.arguments["path"].as_str().unwrap_or("file")
        ),
        format!(
            "+++ {}",
            action.arguments["path"].as_str().unwrap_or("file")
        ),
    ];
    for line in &old[prefix.saturating_sub(3)..prefix] {
        lines.push(format!(" {line}"));
    }
    for line in &old[prefix..old.len() - suffix] {
        lines.push(format!("-{line}"));
    }
    for line in &new[prefix..new.len() - suffix] {
        lines.push(format!("+{line}"));
    }
    for line in new[new.len() - suffix..].iter().take(3) {
        lines.push(format!(" {line}"));
    }
    lines.join("\n")
}
fn code(ui: &mut egui::Ui, text: &str, id: impl std::hash::Hash) {
    egui::ScrollArea::both()
        .id_salt(id)
        .max_height(230.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let mut text = text;
            ui.add(
                egui::TextEdit::multiline(&mut text)
                    .font(egui::FontId::monospace(14.0))
                    .desired_width(680.0)
                    .desired_rows(3)
                    .code_editor(),
            );
        });
}
pub fn cards(ui: &mut egui::Ui, actions: &[Action], busy: bool) -> Option<usize> {
    let colors = theme::current(ui.ctx());
    let mut undo = None;
    for (n, action) in actions.iter().enumerate() {
        egui::Frame::new()
            .fill(colors.surface)
            .stroke(egui::Stroke::new(1.0, colors.line))
            .corner_radius(9)
            .inner_margin(9)
            .show(ui, |ui| {
                let path = action.arguments["path"].as_str().unwrap_or("");
                let title = format!(
                    "{} {} · {}",
                    tr(action.label()),
                    path,
                    tr(action.state.label())
                );
                egui::CollapsingHeader::new(RichText::new(title).size(theme::size::UI))
                    .id_salt(("agent-action", action.id))
                    .default_open(action.state == State::Waiting || action.state == State::Failed)
                    .show(ui, |ui| {
                        if action.tool == "edit_file" && action.after.is_some() {
                            code(ui, &diff(action), ("diff", action.id));
                        } else if action.tool == "run_command" {
                            code(
                                ui,
                                action.arguments["command"].as_str().unwrap_or(""),
                                ("command", action.id),
                            );
                        } else {
                            ui.label(
                                RichText::new(action.arguments.to_string())
                                    .size(theme::size::CAPTION)
                                    .color(colors.muted),
                            );
                        }
                        if !action.result.is_empty() {
                            code(ui, &action.result, ("result", action.id));
                        }
                        if !busy
                            && action.tool == "edit_file"
                            && action.state == State::Done
                            && ui.button(tr("Отменить правку")).clicked()
                        {
                            undo = Some(n);
                        }
                    });
            });
        ui.add_space(5.0);
    }
    undo
}
impl App {
    pub(super) fn agent_controls(&mut self, ui: &mut egui::Ui) {
        let i = self.index();
        let colors = self.store.settings.theme.palette();
        let mut changed = false;
        let mut pick = false;
        ui.add_enabled_ui(!self.busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                changed |= ui
                    .selectable_value(&mut self.store.chats[i].agent.enabled, false, tr("Чат"))
                    .changed();
                changed |= ui
                    .selectable_value(&mut self.store.chats[i].agent.enabled, true, tr("Агент"))
                    .changed();
                if self.store.chats[i].agent.enabled {
                    if ui.button(tr("Выбрать проект…")).clicked() {
                        pick = true;
                    }
                    changed |= ui
                        .checkbox(
                            &mut self.store.chats[i].agent.read_only,
                            tr("Только чтение"),
                        )
                        .changed();
                }
            });
        });
        if pick {
            if let Some(folder) = rfd::FileDialog::new()
                .set_title(tr("Выберите папку проекта"))
                .pick_folder()
            {
                self.store.chats[i].agent.project = folder.to_string_lossy().into();
                changed = true;
            }
        }
        if self.store.chats[i].agent.enabled {
            let project = &self.store.chats[i].agent.project;
            let label = if project.is_empty() {
                tr("Выберите проект для работы агента")
            } else {
                project.as_str()
            };
            ui.add(
                egui::Label::new(RichText::new(label).size(theme::size::CAPTION).color(colors.muted)).truncate(),
            )
            .on_hover_text(label);
        }
        if changed {
            self.persist();
        }
        ui.add_space(6.0);
    }
    pub(super) fn agent_confirmation(&mut self, ctx: &egui::Context) {
        let Some(pending) = &self.agent_pending else {
            return;
        };
        let action = pending.action.clone();
        let request = pending.request;
        let mut decision = None;
        let mut stop = false;
        let mut open = true;
        egui::Window::new(tr("Подтвердить действие")).id(egui::Id::new("agent-confirmation")).open(&mut open).collapsible(false).default_width(700.0).resizable(true).show(ctx,|ui|{
            ui.label(RichText::new(tr(action.label())).strong());
            ui.label(RichText::new(&action.project).size(theme::size::CAPTION));
            if action.tool=="edit_file" {
                ui.label(tr("Изменения будут записаны только после подтверждения."));
                code(ui,&diff(&action),("approval-diff",request,action.id));
            }else{
                ui.label(tr("Команда выполняется с правами пользователя; папка проекта — рабочая директория."));
                code(ui,action.arguments["command"].as_str().unwrap_or(""),("approval-command",request,action.id));
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(if action.tool=="edit_file"{tr("Применить")}else{tr("Выполнить")}).clicked(){decision=Some(true);}
                if ui.button(tr("Отклонить")).clicked(){decision=Some(false);}
                if ui.button(tr("Остановить агента")).clicked(){stop=true;}
            });
        });
        if !open {
            decision = Some(false);
        }
        if stop {
            self.request_stop();
        } else if let Some(value) = decision {
            if let Some(pending) = self.agent_pending.take() {
                let _ = pending.decision.send(value);
            }
        }
    }
    pub(super) fn undo_agent_edit(&mut self, message: usize, action: usize) {
        let i = self.index();
        let Some(change) = self.store.chats[i]
            .messages
            .get(message)
            .and_then(|m| m.agent_actions.get(action))
            .cloned()
        else {
            return;
        };
        match crate::agent_tools::undo(&change) {
            Ok(()) => {
                let message = &mut self.store.chats[i].messages[message];
                message.agent_actions[action].state = State::Undone;
                message.agent_wire.push(serde_json::json!({"role":"user","content":format!("The user undid the edit to {}. The file is restored to its previous content. Re-read it before further changes.",change.arguments["path"])}));
                if !message.versions.is_empty() {
                    message.save_version();
                }
                self.persist();
            }
            Err(error) => self.error = Some(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agent_tools::{
            self,
            tests::{Fixture, call},
        },
        model::{Message, Store},
        service::Event,
    };
    use serde_json::json;
    #[test]
    fn approval_button_reviews_then_signals_worker_and_undo_survives_history_reload() {
        let fixture = Fixture::new();
        std::fs::write(fixture.file("code.txt"), "before\n").unwrap();
        let mut action = agent_tools::prepare(
            &fixture.config,
            &call(
                "edit_file",
                json!({"path":"code.txt","old_text":"before","new_text":"after"}),
            ),
            1,
        )
        .unwrap();
        action.state = State::Waiting;
        let mut app = crate::app_tests::app();
        app.store.chats[0].agent = fixture.config.clone();
        app.store.chats[0]
            .messages
            .push(Message::new("assistant", String::new()));
        app.start_reply_tracking();
        let (tx, rx) = std::sync::mpsc::channel();
        app.tx
            .send(Event::AgentAction(app.request_id, action.clone()))
            .unwrap();
        app.tx
            .send(Event::AgentApproval(crate::agent::Pending {
                request: app.request_id,
                action: action.clone(),
                decision: tx,
            }))
            .unwrap();
        let ctx = egui::Context::default();
        app.poll(&ctx);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 900.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input(), |ctx| app.agent_confirmation(ctx));
        let output = ctx.run(input(), |ctx| app.agent_confirmation(ctx));
        let button = output
            .shapes
            .iter()
            .find_map(|entry| {
                if let egui::Shape::Text(t) = &entry.shape {
                    if t.galley.job.text == "Применить" {
                        Some(t.pos + t.galley.rect.size() / 2.0)
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
            .expect("Apply button is visible");
        assert!(rx.try_recv().is_err());
        assert_eq!(
            std::fs::read_to_string(fixture.file("code.txt")).unwrap(),
            "before\n"
        );
        for pressed in [true, false] {
            let mut raw = input();
            raw.events = vec![
                egui::Event::PointerMoved(button),
                egui::Event::PointerButton {
                    pos: button,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ];
            let _ = ctx.run(raw, |ctx| app.agent_confirmation(ctx));
        }
        assert!(rx.try_recv().unwrap());
        assert!(app.agent_pending.is_none());
        agent_tools::execute(
            &action,
            &std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
        .unwrap();
        action.state = State::Done;
        app.tx
            .send(Event::AgentAction(app.request_id, action))
            .unwrap();
        app.tx.send(Event::Done(false)).unwrap();
        app.poll(&ctx);
        app.undo_agent_edit(0, 0);
        assert_eq!(
            std::fs::read_to_string(fixture.file("code.txt")).unwrap(),
            "before\n"
        );
        let stored = Store::load(&app.data_file).unwrap();
        assert_eq!(
            stored.chats[0].messages[0].agent_actions[0].state,
            State::Undone
        );
        assert_eq!(stored.chats[0].agent.project, fixture.config.project);
        assert!(
            stored.chats[0].messages[0].agent_wire.last().unwrap()["content"]
                .as_str()
                .unwrap()
                .contains("undid")
        );
    }
    #[test]
    fn missing_project_keeps_draft_and_diff_shows_actual_replacement() {
        let mut app = crate::app_tests::app();
        app.ready = true;
        app.store.chats[0].agent.enabled = true;
        app.store.chats[0].draft = "Fix code".into();
        app.send(&egui::Context::default());
        assert!(!app.busy);
        assert_eq!(app.store.chats[0].draft, "Fix code");
        assert!(app.store.chats[0].messages.is_empty());
        let fixture = Fixture::new();
        std::fs::write(fixture.file("x.txt"), "a\nb\nc\n").unwrap();
        let action = agent_tools::prepare(
            &fixture.config,
            &call(
                "edit_file",
                json!({"path":"x.txt","old_text":"b","new_text":"changed"}),
            ),
            1,
        )
        .unwrap();
        let view = diff(&action);
        assert!(view.contains("-b\n+changed"));
    }
}
