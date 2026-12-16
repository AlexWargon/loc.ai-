//! What an agent answer changed: files with +/− line counts, a readable
//! diff per file, and one button that reverts every edit of the answer.
use crate::{
    agent_tools::{Action, State},
    i18n::tr,
    theme,
};
use eframe::egui::{self, Color32, FontId, RichText, TextFormat, text::LayoutJob};
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line {
    Same,
    Added,
    Removed,
}
/// Line diff: common start and end are skipped, the middle is matched by
/// longest common subsequence (or replaced wholesale when it is huge).
pub fn diff<'a>(before: &'a str, after: &'a str) -> Vec<(Line, &'a str)> {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (am, bm) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut out: Vec<(Line, &str)> = a[..prefix].iter().map(|l| (Line::Same, *l)).collect();
    if am.len() * bm.len() > 4_000_000 {
        out.extend(am.iter().map(|l| (Line::Removed, *l)));
        out.extend(bm.iter().map(|l| (Line::Added, *l)));
    } else {
        // lcs[i][j]: common lines of am[i..] and bm[j..].
        let w = bm.len() + 1;
        let mut lcs = vec![0u32; (am.len() + 1) * w];
        for i in (0..am.len()).rev() {
            for j in (0..bm.len()).rev() {
                lcs[i * w + j] = if am[i] == bm[j] {
                    lcs[(i + 1) * w + j + 1] + 1
                } else {
                    lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < am.len() || j < bm.len() {
            if i < am.len() && j < bm.len() && am[i] == bm[j] {
                out.push((Line::Same, am[i]));
                i += 1;
                j += 1;
            } else if j < bm.len() && (i == am.len() || lcs[i * w + j + 1] >= lcs[(i + 1) * w + j]) {
                out.push((Line::Added, bm[j]));
                j += 1;
            } else {
                out.push((Line::Removed, am[i]));
                i += 1;
            }
        }
    }
    out.extend(a[a.len() - suffix..].iter().map(|l| (Line::Same, *l)));
    out
}
#[derive(Clone, Debug, PartialEq)]
pub struct FileChange {
    pub path: String,
    /// Content before the first edit of the answer (None: file was created).
    pub before: Option<String>,
    pub after: String,
    pub added: usize,
    pub removed: usize,
}
/// Net change per file over the answer's applied (not undone) edits.
pub fn changed_files(actions: &[Action]) -> Vec<FileChange> {
    let mut files: Vec<FileChange> = Vec::new();
    for action in actions.iter().filter(|a| a.tool == "edit_file" && a.state == State::Done) {
        let path = action.arguments["path"].as_str().unwrap_or("").to_string();
        let after = action.after.clone().unwrap_or_default();
        match files.iter_mut().find(|f| f.path == path) {
            Some(file) => file.after = after,
            None => files.push(FileChange { path, before: action.before.clone(), after, added: 0, removed: 0 }),
        }
    }
    for file in &mut files {
        let lines = diff(file.before.as_deref().unwrap_or(""), &file.after);
        file.added = lines.iter().filter(|(k, _)| *k == Line::Added).count();
        file.removed = lines.iter().filter(|(k, _)| *k == Line::Removed).count();
    }
    files.retain(|f| f.before.as_deref() != Some(f.after.as_str()));
    files
}
/// Indexes of the edits "revert all" undoes, newest first, so each undo
/// finds the file exactly as the next newer edit left it.
pub fn undo_order(actions: &[Action]) -> Vec<usize> {
    actions
        .iter()
        .enumerate()
        .filter(|(_, a)| a.tool == "edit_file" && a.state == State::Done)
        .map(|(i, _)| i)
        .rev()
        .collect()
}
/// Changed lines with two lines of context around each hunk.
/// The net change of one edit action.
pub fn of_action(action: &Action) -> FileChange {
    let before = action.before.clone();
    let after = action.after.clone().unwrap_or_default();
    let lines = diff(before.as_deref().unwrap_or(""), &after);
    FileChange {
        path: action.arguments["path"].as_str().unwrap_or("").to_string(),
        added: lines.iter().filter(|(k, _)| *k == Line::Added).count(),
        removed: lines.iter().filter(|(k, _)| *k == Line::Removed).count(),
        before,
        after,
    }
}
pub fn diff_job(change: &FileChange, p: &theme::Palette, size: f32) -> LayoutJob {
    let lines = diff(change.before.as_deref().unwrap_or(""), &change.after);
    let near: Vec<bool> = (0..lines.len())
        .map(|i| {
            let lo = i.saturating_sub(2);
            let hi = (i + 3).min(lines.len());
            lines[lo..hi].iter().any(|(k, _)| *k != Line::Same)
        })
        .collect();
    let font = FontId::monospace(size);
    let mut job = LayoutJob::default();
    let mut shown = 0;
    let mut gap = false;
    for (i, (kind, text)) in lines.iter().enumerate() {
        if !near[i] {
            gap = true;
            continue;
        }
        if gap && shown > 0 {
            job.append("  ⋯\n", 0.0, TextFormat::simple(font.clone(), p.muted));
        }
        gap = false;
        if shown >= 400 {
            job.append(&format!("  … {}\n", tr("ещё строки скрыты")), 0.0, TextFormat::simple(font.clone(), p.muted));
            break;
        }
        let (mark, color, bg) = match kind {
            Line::Same => (" ", p.muted, Color32::TRANSPARENT),
            Line::Added => ("+", p.text, p.green.gamma_multiply(0.16)),
            Line::Removed => ("−", p.text, p.danger.gamma_multiply(0.16)),
        };
        let mut format = TextFormat::simple(font.clone(), if *kind == Line::Same { p.muted } else { color });
        format.background = bg;
        job.append(&format!("{mark} "), 0.0, format.clone());
        let lang = crate::code::lang_of(&change.path);
        if *kind == Line::Same {
            job.append(text, 0.0, format.clone());
        } else {
            crate::code::append_highlighted(&mut job, text, lang, &font, p, bg);
        }
        job.append("\n", 0.0, format);
        shown += 1;
    }
    job.wrap.max_width = f32::INFINITY;
    job
}
/// The changes panel under an agent answer. Returns true when the user
/// confirmed reverting all of them.
pub fn panel(ui: &mut egui::Ui, id: egui::Id, actions: &[Action], busy: bool) -> bool {
    let key = {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for a in actions.iter().filter(|a| a.tool == "edit_file") {
            (a.id, a.state as u8, a.after.as_ref().map(String::len)).hash(&mut h);
        }
        h.finish()
    };
    let cache_id = id.with(("changes", key));
    let files = match ui.ctx().data(|d| d.get_temp::<std::sync::Arc<Vec<FileChange>>>(cache_id)) {
        Some(files) => files,
        None => {
            let files = std::sync::Arc::new(changed_files(actions));
            ui.ctx().data_mut(|d| d.insert_temp(cache_id, files.clone()));
            files
        }
    };
    if files.is_empty() {
        return false;
    }
    let p = theme::current(ui.ctx());
    let mut revert = false;
    let (added, removed) = files.iter().fold((0, 0), |(a, r), f| (a + f.added, r + f.removed));
    ui.add_space(6.0);
    egui::Frame::new()
        .fill(p.panel.gamma_multiply(0.6))
        .stroke(egui::Stroke::new(1.0, p.line))
        .corner_radius(10)
        .inner_margin(egui::Margin { left: 12, right: 10, top: 8, bottom: 8 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width().min(760.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::lformat!("Изменено файлов: {}", "Files changed: {}", files.len())).size(theme::size::SMALL).color(p.text));
                counts(ui, added, removed, &p);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if busy {
                        return;
                    }
                    let confirm_id = id.with("confirm-revert");
                    let now = ui.ctx().input(|i| i.time);
                    let armed = ui.ctx().data(|d| d.get_temp::<f64>(confirm_id)).is_some_and(|t| now - t < 4.0);
                    let label = if armed { tr("Точно откатить?") } else { tr("Откатить всё") };
                    let button = egui::Button::new(RichText::new(label).size(theme::size::SMALL).color(p.danger))
                        .fill(if armed { p.danger.gamma_multiply(0.14) } else { Color32::TRANSPARENT })
                        .stroke(egui::Stroke::new(1.0, p.danger.gamma_multiply(0.5)))
                        .corner_radius(7);
                    let response = ui.add(button).on_hover_text(tr("Вернуть все файлы к виду до этого ответа. Нажмите ещё раз для подтверждения."));
                    if response.clicked() {
                        if armed {
                            revert = true;
                            ui.ctx().data_mut(|d| d.remove::<f64>(confirm_id));
                        } else {
                            ui.ctx().data_mut(|d| d.insert_temp(confirm_id, now));
                            ui.ctx().request_repaint_after(std::time::Duration::from_secs(4));
                        }
                    }
                });
            });
            ui.add_space(4.0);
            for file in files.iter() {
                let open_id = id.with(("file", &file.path));
                egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), open_id, false)
                    .show_header(ui, |ui| {
                        let name = std::path::Path::new(&file.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| file.path.clone());
                        ui.label(RichText::new(name).font(FontId::monospace(theme::size::SMALL)).color(p.text)).on_hover_text(&file.path);
                        if file.before.is_none() {
                            ui.label(RichText::new(tr("новый")).size(theme::size::CAPTION).color(p.green));
                        }
                        counts(ui, file.added, file.removed, &p);
                    })
                    .body(|ui| {
                        egui::Frame::new()
                            .fill(crate::code::background(&p))
                            .corner_radius(7)
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                egui::ScrollArea::both()
                                    .id_salt(open_id.with("scroll"))
                                    .max_height(360.0)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.add(egui::Label::new(diff_job(file, &p, theme::size::SMALL)).selectable(true).extend());
                                    });
                            });
                    });
            }
        });
    revert
}
pub fn counts(ui: &mut egui::Ui, added: usize, removed: usize, p: &theme::Palette) {
    if added > 0 || removed == 0 {
        ui.label(RichText::new(format!("+{added}")).font(FontId::monospace(theme::size::SMALL)).color(p.green));
    }
    if removed > 0 {
        ui.label(RichText::new(format!("−{removed}")).font(FontId::monospace(theme::size::SMALL)).color(p.danger));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn edit(id: u64, path: &str, before: Option<&str>, after: &str, state: State) -> Action {
        Action {
            id,
            tool: "edit_file".into(),
            arguments: json!({"path": path}),
            project: String::new(),
            state,
            result: String::new(),
            before: before.map(String::from),
            after: Some(after.into()),
            image: None,
        }
    }
    #[test]
    fn diff_finds_inserted_removed_and_changed_lines() {
        let d = diff("a\nb\nc\nd\n", "a\nB\nc\nd\ne\n");
        let marks: Vec<_> = d.iter().map(|(k, l)| (*k, *l)).collect();
        assert_eq!(
            marks,
            vec![(Line::Same, "a"), (Line::Added, "B"), (Line::Removed, "b"), (Line::Same, "c"), (Line::Same, "d"), (Line::Added, "e")]
        );
        assert!(diff("x\ny", "x\ny").iter().all(|(k, _)| *k == Line::Same));
        assert_eq!(diff("", "new\nfile").len(), 2);
    }
    #[test]
    fn files_sum_all_edits_of_the_answer_and_skip_undone_ones() {
        let actions = vec![
            edit(1, "src/a.rs", Some("1\n2\n3\n"), "1\n2b\n3\n", State::Done),
            edit(2, "src/a.rs", Some("1\n2b\n3\n"), "1\n2b\n3\n4\n", State::Done),
            edit(3, "src/new.rs", None, "fn x() {}\n", State::Done),
            edit(4, "src/b.rs", Some("q\n"), "w\n", State::Undone),
            edit(5, "src/c.rs", Some("q\n"), "w\n", State::Denied),
        ];
        let files = changed_files(&actions);
        assert_eq!(files.len(), 2);
        assert_eq!((files[0].path.as_str(), files[0].added, files[0].removed), ("src/a.rs", 2, 1));
        assert_eq!((files[1].path.as_str(), files[1].before.is_none(), files[1].added), ("src/new.rs", true, 1));
        assert_eq!(undo_order(&actions), vec![2, 1, 0]);
        // An edit undone back to the original leaves nothing to show.
        let back = vec![edit(1, "a", Some("x\n"), "y\n", State::Done), edit(2, "a", Some("y\n"), "x\n", State::Done)];
        assert!(changed_files(&back).is_empty());
    }
}

/// What the user did with the agent's proposals.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LearnAction {
    Save(usize),
    Reject(usize),
    SaveAll,
    RejectAll,
    Open(usize),
}

/// What the agent proposes to remember from this answer, with buttons to
/// save or reject each item; once nothing waits, a folded list of what was
/// saved.
pub fn learned(ui: &mut egui::Ui, id: egui::Id, items: &[crate::memory::Learned]) -> Option<LearnAction> {
    use crate::memory::Status;
    let p = theme::current(ui.ctx());
    let waiting = items.iter().filter(|l| l.status == Status::Proposed).count();
    let saved = items.iter().filter(|l| l.status == Status::Saved).count();
    let mut action = None;
    ui.add_space(6.0);
    if waiting > 0 {
        egui::Frame::new()
            .fill(p.panel.gamma_multiply(0.6))
            .stroke(egui::Stroke::new(1.0, p.accent.gamma_multiply(0.45)))
            .corner_radius(10)
            .inner_margin(egui::Margin { left: 12, right: 10, top: 8, bottom: 8 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width().min(760.0));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Агент предлагает запомнить")).size(theme::size::SMALL).color(p.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if waiting > 1 {
                            if small_button(ui, tr("Отклонить всё"), p.muted).clicked() {
                                action = Some(LearnAction::RejectAll);
                            }
                            if small_button(ui, tr("Сохранить всё"), p.accent).clicked() {
                                action = Some(LearnAction::SaveAll);
                            }
                        }
                    });
                });
                if let Some(a) = learned_rows(ui, items, &p) {
                    action = Some(a);
                }
            });
    } else if saved > 0 {
        let title = crate::lformat!("Запомнено из этого решения: {}", "Learned from this solution: {}", saved);
        egui::CollapsingHeader::new(RichText::new(title).size(theme::size::SMALL).color(p.muted))
            .id_salt(id)
            .default_open(false)
            .show(ui, |ui| {
                if let Some(a) = learned_rows(ui, items, &p) {
                    action = Some(a);
                }
            });
    }
    action
}
fn small_button(ui: &mut egui::Ui, label: &str, color: Color32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(theme::size::SMALL).color(color))
            .fill(Color32::TRANSPARENT)
            .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.5)))
            .corner_radius(7),
    )
}
fn learned_rows(ui: &mut egui::Ui, items: &[crate::memory::Learned], p: &theme::Palette) -> Option<LearnAction> {
    use crate::memory::{Item, Status};
    let mut action = None;
    for (n, item) in items.iter().enumerate().filter(|(_, l)| l.status != Status::Rejected) {
        ui.add_space(4.0);
        ui.separator();
        let place = if item.project { tr("проект") } else { tr("общее") };
        let kind = match (&item.item, item.update) {
            (Item::Lesson(_), _) => tr("урок"),
            (Item::Skill(_), false) => tr("навык"),
            (Item::Skill(_), true) => tr("исправление навыка"),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{place} · {kind}")).size(theme::size::SMALL).color(p.accent));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match item.status {
                Status::Proposed => {
                    if small_button(ui, tr("Отклонить"), p.muted).clicked() {
                        action = Some(LearnAction::Reject(n));
                    }
                    if small_button(ui, tr("Сохранить"), p.accent).clicked() {
                        action = Some(LearnAction::Save(n));
                    }
                }
                _ => {
                    if ui.link(RichText::new(tr("Открыть")).size(theme::size::SMALL)).on_hover_text(tr("Открыть файл: его можно править и удалять")).clicked() {
                        action = Some(LearnAction::Open(n));
                    }
                    ui.label(RichText::new(tr("сохранено")).size(theme::size::SMALL).color(p.muted));
                }
            });
        });
        match &item.item {
            Item::Lesson(text) => {
                ui.add(egui::Label::new(RichText::new(text).size(theme::size::SMALL).color(p.text)).wrap());
            }
            Item::Skill(skill) => {
                ui.add(egui::Label::new(RichText::new(&skill.title).size(theme::size::SMALL).strong().color(p.text)).wrap());
                if !skill.when.is_empty() {
                    ui.add(egui::Label::new(RichText::new(crate::lformat!("Когда: {}", "When: {}", skill.when)).size(theme::size::SMALL).color(p.muted)).wrap());
                }
                for (k, step) in skill.steps.iter().enumerate() {
                    ui.add(egui::Label::new(RichText::new(format!("{}. {step}", k + 1)).size(theme::size::SMALL).color(p.text)).wrap());
                }
            }
        }
    }
    action
}

/// What the user asked of the project snapshot taken before the task.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SnapshotAction {
    Restore,
    UndoRestore,
}

/// A line under the answer: put the whole project folder back as it was
/// before the task (asks once more first), or undo that return.
pub fn snapshot_row(ui: &mut egui::Ui, id: egui::Id, restored: bool) -> Option<SnapshotAction> {
    let p = theme::current(ui.ctx());
    let mut action = None;
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if restored {
            ui.label(RichText::new(tr("Проект возвращён к состоянию до задачи.")).size(theme::size::SMALL).color(p.muted));
            if small_button(ui, tr("Отменить возврат"), p.accent).clicked() {
                action = Some(SnapshotAction::UndoRestore);
            }
            return;
        }
        let confirm_id = id.with("confirm-restore");
        let now = ui.ctx().input(|i| i.time);
        let armed = ui.ctx().data(|d| d.get_temp::<f64>(confirm_id)).is_some_and(|t| now - t < 5.0);
        let label = if armed { tr("Точно вернуть?") } else { tr("Вернуть проект как до задачи") };
        let button = small_button(ui, label, if armed { p.danger } else { p.muted })
            .on_hover_text(tr("Всё в папке проекта станет как перед этой задачей: правки, новые файлы, результаты команд. Отменятся и более поздние изменения, ваши тоже; вернуть их можно кнопкой «Отменить возврат». Файлы из .gitignore не трогаются."));
        if button.clicked() {
            if armed {
                ui.ctx().data_mut(|d| d.remove::<f64>(confirm_id));
                action = Some(SnapshotAction::Restore);
            } else {
                ui.ctx().data_mut(|d| d.insert_temp(confirm_id, now));
            }
        }
        if armed {
            ui.label(RichText::new(tr("Отменятся и все более поздние изменения в папке проекта")).size(theme::size::SMALL).color(p.danger));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
    });
    action
}
