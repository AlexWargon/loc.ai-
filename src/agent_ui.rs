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
/// Tools that only look at the project; successful runs of them in a row
/// are folded into one step.
const READS: [&str; 4] = ["list_files", "read_file", "search_files", "file_outline"];
fn folds(action: &Action) -> bool {
    action.state == State::Done && READS.contains(&action.tool.as_str())
}
/// What an action works on, short for the row and full for the tooltip.
pub fn subject(action: &Action) -> (String, String) {
    let args = &action.arguments;
    match action.tool.as_str() {
        "run_command" => {
            let command = args["command"].as_str().unwrap_or("").trim().to_string();
            let first = command.lines().next().unwrap_or("");
            let short: String = first.chars().take(60).collect();
            let short = if short.len() < command.len() { format!("{short}…") } else { short };
            (short, command)
        }
        "check" => ("cargo check".into(), "cargo check --all-targets".into()),
        "search_files" => {
            let query = args["query"].as_str().unwrap_or("");
            (format!("«{query}»"), format!("«{query}» in {}", args["path"].as_str().unwrap_or(".")))
        }
        _ => {
            let path = args["path"].as_str().unwrap_or("");
            let short = std::path::Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty() && path != ".")
                .unwrap_or_default();
            (short, path.to_string())
        }
    }
}
fn status_icon(ui: &mut egui::Ui, state: State) {
    let colors = theme::current(ui.ctx());
    let danger = ui.visuals().error_fg_color;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
    let c = rect.center();
    let p = ui.painter();
    match state {
        State::Done => {
            let stroke = egui::Stroke::new(1.8, colors.green);
            p.line_segment([c + egui::vec2(-4.5, 0.5), c + egui::vec2(-1.5, 3.5)], stroke);
            p.line_segment([c + egui::vec2(-1.5, 3.5), c + egui::vec2(4.5, -3.5)], stroke);
        }
        State::Failed => {
            let stroke = egui::Stroke::new(1.8, danger);
            p.line_segment([c + egui::vec2(-3.5, -3.5), c + egui::vec2(3.5, 3.5)], stroke);
            p.line_segment([c + egui::vec2(3.5, -3.5), c + egui::vec2(-3.5, 3.5)], stroke);
        }
        State::Running | State::Waiting => {
            p.circle_filled(c, 3.5, colors.accent);
        }
        State::Denied | State::Cancelled | State::Undone => {
            p.line_segment([c + egui::vec2(-3.5, 0.0), c + egui::vec2(3.5, 0.0)], egui::Stroke::new(1.8, colors.muted));
        }
    }
}
fn details(ui: &mut egui::Ui, action: &Action, n: usize, busy: bool, undo: &mut Option<usize>) {
    let colors = theme::current(ui.ctx());
    if action.tool == "edit_file" && action.after.is_some() {
        code(ui, &diff(action), ("diff", action.id));
    } else if action.tool == "run_command" {
        code(ui, action.arguments["command"].as_str().unwrap_or(""), ("command", action.id));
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
        *undo = Some(n);
    }
}
fn step(ui: &mut egui::Ui, action: &Action, n: usize, busy: bool, undo: &mut Option<usize>) {
    let colors = theme::current(ui.ctx());
    let danger = ui.visuals().error_fg_color;
    let id = ui.make_persistent_id(("agent-action", action.id));
    let (short, full) = subject(action);
    egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        action.state == State::Waiting,
    )
    .show_header(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        status_icon(ui, action.state);
        ui.label(RichText::new(tr(action.label())).size(theme::size::UI).color(colors.text));
        if !short.is_empty() {
            ui.add(egui::Label::new(RichText::new(&short).size(theme::size::UI).color(colors.muted)).truncate())
                .on_hover_text(&full);
        }
        if action.state != State::Done {
            let color = match action.state {
                State::Failed => danger,
                State::Running | State::Waiting => colors.accent,
                _ => colors.muted,
            };
            ui.label(RichText::new(tr(action.state.label())).size(theme::size::CAPTION).color(color));
        }
    })
    .body(|ui| details(ui, action, n, busy, undo));
    // A failure explains itself without opening the step.
    if action.state == State::Failed {
        if let Some(line) = action.result.lines().find(|l| !l.trim().is_empty()) {
            let line = line.trim().trim_start_matches("Tool error:").trim();
            ui.horizontal(|ui| {
                ui.add_space(42.0);
                ui.add(egui::Label::new(RichText::new(line).size(theme::size::CAPTION).color(colors.muted)).wrap());
            });
        }
    }
}
/// Agent steps as a compact list with a rail on the left. Consecutive
/// successful reads fold into one expandable step.
pub fn cards(ui: &mut egui::Ui, actions: &[Action], busy: bool) -> Option<usize> {
    let colors = theme::current(ui.ctx());
    let mut undo = None;
    let frame = egui::Frame::new()
        .inner_margin(egui::Margin { left: 14, right: 0, top: 2, bottom: 2 })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut i = 0;
            while i < actions.len() {
                let mut j = i;
                while j < actions.len() && folds(&actions[j]) {
                    j += 1;
                }
                if j - i >= 2 {
                    let group = &actions[i..j];
                    let names: Vec<String> = group.iter().map(|a| subject(a).0).filter(|n| !n.is_empty()).collect();
                    let shown = names.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
                    let rest = names.len().saturating_sub(4);
                    let id = ui.make_persistent_id(("agent-reads", group[0].id));
                    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false)
                        .show_header(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            status_icon(ui, State::Done);
                            ui.label(RichText::new(tr("Изучение проекта")).size(theme::size::UI).color(colors.text));
                            ui.label(RichText::new(group.len().to_string()).size(theme::size::UI).color(colors.muted));
                            let text = if rest > 0 { format!("{shown} +{rest}") } else { shown };
                            ui.add(egui::Label::new(RichText::new(text).size(theme::size::UI).color(colors.muted)).truncate())
                                .on_hover_text(names.join("\n"));
                        })
                        .body(|ui| {
                            for (k, action) in group.iter().enumerate() {
                                step(ui, action, i + k, busy, &mut undo);
                            }
                        });
                    i = j;
                } else {
                    step(ui, &actions[i], i, busy, &mut undo);
                    i += 1;
                }
            }
        });
    let rect = frame.response.rect;
    ui.painter().vline(
        rect.left() + 1.0,
        rect.y_range(),
        egui::Stroke::new(2.0, colors.line),
    );
    undo
}
#[cfg(test)]
mod step_tests {
    use super::*;
    use serde_json::json;
    fn action(tool: &str, arguments: serde_json::Value, state: State) -> Action {
        Action {
            id: 1,
            tool: tool.into(),
            arguments,
            project: String::new(),
            state,
            result: String::new(),
            before: None,
            after: None,
        }
    }
    #[test]
    fn steps_show_short_subjects_and_only_successful_reads_fold() {
        let read = action("read_file", json!({"path":"desktop-src\\src\\ui.rs"}), State::Done);
        assert_eq!(subject(&read), ("ui.rs".into(), "desktop-src\\src\\ui.rs".into()));
        let root = action("list_files", json!({"path":"."}), State::Done);
        assert_eq!(subject(&root).0, "");
        let search = action("search_files", json!({"query":"fn main"}), State::Done);
        assert_eq!(subject(&search).0, "«fn main»");
        let long = "cargo test --offline -- --nocapture --test-threads=1 some::very::long::test::path";
        let run = action("run_command", json!({"command":long}), State::Done);
        assert!(subject(&run).0.ends_with('…') && subject(&run).0.chars().count() == 61);
        assert_eq!(subject(&run).1, long);
        assert!(folds(&read) && folds(&search));
        assert!(!folds(&run));
        assert!(!folds(&action("read_file", json!({"path":"a"}), State::Failed)));
        assert!(!folds(&action("edit_file", json!({"path":"a"}), State::Done)));
    }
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
                    let read_only = self.store.chats[i].agent.read_only;
                    changed |= ui
                        .add_enabled(
                            !read_only,
                            egui::Checkbox::new(
                                &mut self.store.chats[i].agent.auto_approve,
                                tr("Без подтверждений"),
                            ),
                        )
                        .on_hover_text(tr("Агент правит файлы и запускает команды, не спрашивая каждый раз. Удаление файлов, сеть, изменения истории git и системы всё равно требуют подтверждения. Правки можно отменить, результат команд — нет."))
                        .changed();
                    changed |= ui
                        .add_enabled(
                            !read_only,
                            egui::Checkbox::new(&mut self.store.chats[i].agent.plan_first, tr("Сначала план")),
                        )
                        .on_hover_text(tr("Агент сначала только читает проект и предлагает план: какие файлы и что менять. Работу он начнёт после кнопки «Выполнить план»; можно попросить поправить план."))
                        .changed();
                    changed |= ui
                        .checkbox(
                            &mut self.store.chats[i].agent.long_run,
                            tr("Долгая работа (эксперимент)"),
                        )
                        .on_hover_text(tr("Агент работает до 300 действий вместо 40. Когда контекст заполняется, он пишет себе сводку прогресса и продолжает с чистого листа. Подробности из начала работы при этом теряются. Остановить можно кнопкой «Стоп»."))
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
    /// Reverts every applied edit of one answer, newest first. Stops at the
    /// first file changed since (by you or later work) and says which.
    pub(super) fn undo_all_agent_edits(&mut self, message: usize) {
        let i = self.index();
        let Some(m) = self.store.chats[i].messages.get(message) else {
            return;
        };
        let order = crate::agent_changes::undo_order(&m.agent_actions);
        let mut reverted = Vec::new();
        for a in order {
            let change = self.store.chats[i].messages[message].agent_actions[a].clone();
            if let Err(error) = crate::agent_tools::undo(&change) {
                self.error = Some(crate::lformat!(
                    "Не удалось откатить {}: {} Откачено правок: {}.",
                    "Could not revert {}: {} Edits reverted: {}.",
                    change.arguments["path"].as_str().unwrap_or("?"),
                    error,
                    reverted.len()
                ));
                break;
            }
            self.store.chats[i].messages[message].agent_actions[a].state = State::Undone;
            reverted.push(change.arguments["path"].as_str().unwrap_or("").to_string());
        }
        if reverted.is_empty() {
            return;
        }
        reverted.sort();
        reverted.dedup();
        let message = &mut self.store.chats[i].messages[message];
        message.agent_wire.push(serde_json::json!({"role":"user","content":format!("The user reverted all your edits in the reply above. These files are back to their previous content: {}. Re-read them before further changes.", reverted.join(", "))}));
        if !message.versions.is_empty() {
            message.save_version();
        }
        self.persist();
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
    fn revert_all_restores_every_file_of_the_answer_and_stops_on_outside_changes() {
        let fixture = Fixture::new();
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        std::fs::write(fixture.file("a.rs"), "one\ntwo\n").unwrap();
        let mut actions = vec![];
        for (n, args) in [
            json!({"path":"a.rs","old_text":"one","new_text":"ONE"}),
            json!({"path":"a.rs","old_text":"two","new_text":"TWO"}),
            json!({"path":"new.rs","old_text":"","new_text":"fn x() {}"}),
        ]
        .into_iter()
        .enumerate()
        {
            let mut action = agent_tools::prepare(&fixture.config, &call("edit_file", args), n as u64 + 1).unwrap();
            agent_tools::execute(&action, &flag).unwrap();
            action.state = State::Done;
            actions.push(action);
        }
        let mut app = crate::app_tests::app();
        let mut answer = Message::new("assistant", "done".into());
        answer.agent_actions = actions.clone();
        app.store.chats[0].messages = vec![Message::new("user", "go".into()), answer];
        app.undo_all_agent_edits(1);
        assert_eq!(std::fs::read_to_string(fixture.file("a.rs")).unwrap(), "one\ntwo\n");
        assert!(!fixture.file("new.rs").exists());
        assert!(app.store.chats[0].messages[1].agent_actions.iter().all(|a| a.state == State::Undone));
        assert!(app.store.chats[0].messages[1].agent_wire.last().unwrap()["content"].as_str().unwrap().contains("a.rs, new.rs"));
        // A file changed after the agent is left alone, with a clear error.
        let mut answer = Message::new("assistant", "again".into());
        let mut redo = actions[0].clone();
        agent_tools::execute(&redo, &flag).unwrap();
        redo.state = State::Done;
        answer.agent_actions = vec![redo];
        app.store.chats[0].messages.push(answer);
        std::fs::write(fixture.file("a.rs"), "edited by hand\n").unwrap();
        app.undo_all_agent_edits(2);
        assert!(app.error.as_deref().unwrap().contains("a.rs"));
        assert_eq!(std::fs::read_to_string(fixture.file("a.rs")).unwrap(), "edited by hand\n");
        assert_eq!(app.store.chats[0].messages[2].agent_actions[0].state, State::Done);
    }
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
