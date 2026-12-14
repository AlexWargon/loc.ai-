use crate::{
    App,
    agent_tools::{Action, State},
    i18n::tr,
    theme,
};
use eframe::egui::{self, RichText};

#[cfg(test)]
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
const READS: [&str; 7] = ["find_symbol", "read_files", "list_files", "read_file", "search_files", "file_outline", "read_skill"];
fn folds(action: &Action) -> bool {
    action.state == State::Done && READS.contains(&action.tool.as_str())
}
/// What an action works on, short for the row and full for the tooltip.
pub fn subject(action: &Action) -> (String, String) {
    let args = &action.arguments;
    match action.tool.as_str() {
        "read_files" => {
            let paths = args["files"].as_array().into_iter().flatten()
                .filter_map(|file| file["path"].as_str()).collect::<Vec<_>>();
            (paths.join(", "), paths.join("\n"))
        }
        "run_command" => {
            let command = args["command"].as_str().unwrap_or("").trim().to_string();
            let first = command.lines().next().unwrap_or("");
            let short: String = first.chars().take(60).collect();
            let short = if short.len() < command.len() { format!("{short}…") } else { short };
            (short, command)
        }
        "check" => ("cargo check".into(), "cargo check --all-targets".into()),
        "read_skill" => {
            let name = args["name"].as_str().unwrap_or("").to_string();
            (name.clone(), args["file"].as_str().unwrap_or(&name).to_string())
        }
        "find_symbol" | "search_files" => {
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
/// Lines of a read_file result: header "path (N lines total)", then
/// "number: text". Returns (total, numbered lines).
pub fn read_lines(result: &str) -> Option<(usize, Vec<(usize, &str)>)> {
    let mut lines = result.lines();
    let header = lines.next()?;
    let total = header.rsplit_once(" (")?.1.strip_suffix(" lines total)")?.parse().ok()?;
    let body = lines
        .map_while(|l| {
            let (n, text) = l.split_once(": ").or_else(|| l.strip_suffix(':').map(|n| (n, "")))?;
            Some((n.parse().ok()?, text))
        })
        .collect::<Vec<_>>();
    Some((total, body))
}
fn plain(text: &str, color: egui::Color32, size: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(text.trim_end().to_string(), egui::FontId::monospace(size), color, f32::INFINITY);
    job.wrap.max_width = f32::INFINITY;
    job
}
fn caption(ui: &mut egui::Ui, text: String, color: egui::Color32) {
    ui.label(RichText::new(text).size(theme::size::CAPTION).color(color));
}
/// The body of an opened step: what the agent looked at or changed,
/// formatted like code in the answer (highlighting, line numbers, diff).
fn details(ui: &mut egui::Ui, action: &Action, n: usize, busy: bool, undo: &mut Option<usize>) {
    let colors = theme::current(ui.ctx());
    let size = theme::size::SMALL;
    let id = ui.make_persistent_id(("agent-detail", action.id));
    ui.set_max_width(ui.available_width().min(780.0));
    let path = action.arguments["path"].as_str().unwrap_or("");
    let mut result_shown = false;
    match action.tool.as_str() {
        "edit_file" if action.after.is_some() => {
            let change = crate::agent_changes::of_action(action);
            let (added, removed) = (change.added, change.removed);
            crate::code::panel(
                ui,
                id,
                path,
                |ui| crate::agent_changes::counts(ui, added, removed, &colors),
                Some(&change.after),
                Some(360.0),
                crate::agent_changes::diff_job(&change, &colors, size),
            );
        }
        "read_file" if action.state == State::Done => {
            if let Some((total, lines)) = read_lines(&action.result) {
                let range = match (lines.first(), lines.last()) {
                    (Some(a), Some(b)) => crate::lformat!("строки {}–{} из {}", "lines {}–{} of {}", a.0, b.0, total),
                    _ => crate::lformat!("пусто", "empty"),
                };
                let text = lines.iter().map(|(_, l)| *l).collect::<Vec<_>>().join("\n");
                crate::code::panel(
                    ui,
                    id,
                    path,
                    |ui| caption(ui, range, colors.muted),
                    Some(&text),
                    Some(320.0),
                    crate::code::numbered(&lines, crate::code::lang_of(path), size, &colors),
                );
                result_shown = true;
            }
        }
        "run_command" => {
            let command = action.arguments["command"].as_str().unwrap_or("");
            let font = egui::FontId::monospace(size);
            let mut job = egui::text::LayoutJob::default();
            job.append("> ", 0.0, egui::TextFormat::simple(font.clone(), colors.accent));
            crate::code::append_highlighted(&mut job, command, "powershell", &font, &colors, egui::Color32::TRANSPARENT);
            if !action.result.trim().is_empty() {
                job.append("\n\n", 0.0, egui::TextFormat::simple(font.clone(), colors.muted));
                let color = if action.state == State::Failed { colors.danger } else { colors.muted };
                job.append(action.result.trim_end(), 0.0, egui::TextFormat::simple(font.clone(), color));
            }
            job.wrap.max_width = f32::INFINITY;
            crate::code::panel(ui, id, "powershell", |_| {}, Some(command), Some(320.0), job);
            result_shown = true;
        }
        "check" => {
            let color = if action.state == State::Failed { colors.danger } else { colors.green };
            crate::code::panel(ui, id, "cargo check", |_| {}, Some(&action.result), Some(320.0), plain(&action.result, color, size));
            result_shown = true;
        }
        _ => {
            let args: Vec<String> = action
                .arguments
                .as_object()
                .map(|o| o.iter().map(|(k, v)| format!("{k}: {}", v.as_str().map(String::from).unwrap_or_else(|| v.to_string()))).collect())
                .unwrap_or_default();
            if !args.is_empty() {
                caption(ui, args.join("  ·  "), colors.muted);
            }
        }
    }
    if !result_shown && !action.result.trim().is_empty() {
        let short = action.result.trim();
        if short.lines().count() == 1 && short.chars().count() < 160 {
            caption(ui, short.to_string(), if action.state == State::Failed { colors.danger } else { colors.muted });
        } else {
            let title = match action.tool.as_str() {
                "find_symbol" | "search_files" => tr("результаты поиска"),
                "list_files" => tr("файлы"),
                "file_outline" => tr("структура"),
                "read_skill" => tr("навык"),
                _ => tr("результат"),
            };
            let color = if action.state == State::Failed { colors.danger } else { colors.text };
            crate::code::panel(ui, id.with("result"), title, |_| {}, Some(&action.result), Some(280.0), plain(&action.result, color, size));
        }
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
    #[test]
    fn read_results_become_numbered_lines() {
        let (total, lines) = read_lines("src/a.rs (120 lines total)\n10: fn a() {\n11:\n12: }").unwrap();
        assert_eq!(total, 120);
        assert_eq!(lines, vec![(10, "fn a() {"), (11, ""), (12, "}")]);
        assert!(read_lines("Tool error: no such file").is_none());
    }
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
                let p=theme::current(ui.ctx());
                let change=crate::agent_changes::of_action(&action);
                let (added,removed)=(change.added,change.removed);
                crate::code::panel(ui,egui::Id::new(("approval-diff",request,action.id)),action.arguments["path"].as_str().unwrap_or(""),|ui|crate::agent_changes::counts(ui,added,removed,&p),None,Some(420.0),crate::agent_changes::diff_job(&change,&p,theme::size::SMALL));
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
    /// Puts the project back as it was before the task of answer `n`, or
    /// undoes that.
    pub(super) fn snapshot_action(&mut self, n: usize, action: crate::agent_changes::SnapshotAction) {
        use crate::agent_changes::SnapshotAction;
        let i = self.index();
        let Some(m) = self.store.chats[i].messages.get_mut(n) else { return };
        let Some(project) = m.agent_actions.first().map(|a| std::path::PathBuf::from(&a.project)) else { return };
        let target = match action {
            SnapshotAction::Restore => m.checkpoint.clone(),
            SnapshotAction::UndoRestore => m.restored_from.clone(),
        };
        let Some(target) = target else { return };
        match crate::checkpoint::restore(&project, &target) {
            Ok((count, backup)) => {
                m.restored_from = match action {
                    SnapshotAction::Restore => backup.or(m.restored_from.take()),
                    SnapshotAction::UndoRestore => None,
                };
                self.status = match action {
                    SnapshotAction::Restore => crate::lformat!("Проект возвращён к состоянию до задачи, файлов: {}", "Project put back as before the task, files: {}", count),
                    SnapshotAction::UndoRestore => crate::lformat!("Возврат отменён, файлов: {}", "Return undone, files: {}", count),
                };
                self.persist();
            }
            Err(error) => self.error = Some(error),
        }
    }
    /// Saves, rejects or opens what the agent proposed to remember under
    /// answer `n` of the active chat.
    pub(super) fn learn_action(&mut self, n: usize, action: crate::agent_changes::LearnAction) {
        use crate::agent_changes::LearnAction;
        use crate::memory::Status;
        let i = self.index();
        let Some(data) = self.data_file.parent().map(std::path::Path::to_path_buf) else { return };
        let Some(m) = self.store.chats[i].messages.get_mut(n) else { return };
        let Some(project) = m.agent_actions.first().map(|a| std::path::PathBuf::from(&a.project)) else { return };
        let places = crate::memory::Places { project, data };
        let waiting: Vec<usize> = (0..m.learned.len()).filter(|&k| m.learned[k].status == Status::Proposed).collect();
        let (targets, save) = match action {
            LearnAction::Save(k) => (vec![k], true),
            LearnAction::Reject(k) => (vec![k], false),
            LearnAction::SaveAll => (waiting, true),
            LearnAction::RejectAll => (waiting, false),
            LearnAction::Open(k) => {
                if let Some(item) = m.learned.get(k) {
                    let file = crate::memory::file_of(&places, item);
                    if file.exists() {
                        let _ = std::process::Command::new("explorer.exe").arg(file).spawn();
                    }
                }
                return;
            }
        };
        let mut failed = None;
        for k in targets {
            let Some(item) = m.learned.get_mut(k) else { continue };
            if !save {
                item.status = Status::Rejected;
            } else if let Err(error) = crate::memory::save(&places, item) {
                failed = Some(error);
                break;
            } else {
                item.status = Status::Saved;
            }
        }
        if failed.is_some() {
            self.error = failed;
        }
        self.persist();
    }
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
    fn learned_items_are_saved_or_rejected_from_the_answer() {
        use crate::agent_changes::LearnAction;
        use crate::memory::{Item, Learned, Status};
        let fixture = Fixture::new();
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut action = agent_tools::prepare(&fixture.config, &call("create_file", json!({"path":"a.rs","content":"fn a() {}"})), 1).unwrap();
        agent_tools::execute(&action, &flag).unwrap();
        action.state = State::Done;
        let mut app = crate::app_tests::app();
        let mut answer = Message::new("assistant", "done".into());
        answer.agent_actions = vec![action];
        let lesson = |project, text: &str| Learned { project, item: Item::Lesson(text.into()), status: Status::Proposed, update: false };
        answer.learned = vec![lesson(true, "Функции кладём в a.rs рядом с тестами"), lesson(false, "Проверяй сборку после каждой правки"), lesson(true, "Этот урок пользователь отклонит")];
        app.store.chats[0].messages = vec![Message::new("user", "go".into()), answer];
        app.learn_action(1, LearnAction::Reject(2));
        app.learn_action(1, LearnAction::SaveAll);
        let learned = &app.store.chats[0].messages[1].learned;
        assert_eq!(learned.iter().map(|l| l.status).collect::<Vec<_>>(), vec![Status::Saved, Status::Saved, Status::Rejected]);
        let project = std::fs::read_to_string(fixture.file(".agent/lessons.md")).unwrap();
        assert!(project.contains("- Функции кладём в a.rs") && !project.contains("отклонит"));
        let general = std::fs::read_to_string(app.data_file.parent().unwrap().join("lessons.md")).unwrap();
        assert!(general.contains("- Проверяй сборку"));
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
