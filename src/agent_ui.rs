use crate::{
    App,
    agent_tools::{Action, State},
    i18n::tr,
    icons::Glyph,
    theme,
};
use eframe::egui::{self, RichText};

/// The Shared / Isolated switch of the sub-agent mode. True when it changed.
pub(crate) fn subagent_context_switch(ui: &mut egui::Ui, strategy: &mut crate::subagent::ContextStrategy, enabled: bool) -> bool {
    use crate::subagent::ContextStrategy::{Isolated, Shared};
    let mut changed = false;
    ui.add_enabled_ui(enabled, |ui| {
        for (value, hint) in [(Shared, tr("Каждый шаг — отдельный чат суб-агента, но не больше 16 тыс. токенов: старые результаты инструментов сжимаются после 12 тыс. Кеш модели остаётся маленьким, это бережёт видеопамять.")), (Isolated, tr("Каждый шаг — новый чат суб-агента со всем контекстом модели и своей историей. Суб-агенты работают по очереди на одной модели; главному агенту возвращается только короткий итог шага."))] {
            changed |= ui.selectable_value(strategy, value, value.word()).on_hover_text(hint).changed();
        }
    });
    changed
}

/// The sub-agents' extra checks. True when it changed.
pub(crate) fn subagent_checks_box(ui: &mut egui::Ui, checks: &mut bool, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Checkbox::new(checks, tr("Проверки")))
        .on_hover_text(tr("Добавки к суб-агентам: тесты проекта до и после каждого шага (шаг, сломавший прошедший тест, не засчитывается), проверяющий результата по условию задачи, правила задачи в каждом шаге и заметки для следующих шагов. Работает дольше. Выключено: каждый суб-агент получает полное условие и свой шаг."))
        .changed()
}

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
        "run_command" | "run_and_capture" => {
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
        "explore_project" => {
            let query = args["query"].as_str().unwrap_or("");
            (crate::agent_tools::clipped(query, 70), query.to_string())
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
    let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
    if !ui.is_rect_visible(rect) { return; }
    let c = rect.center();
    let p = ui.painter();
    let color = match state {
        State::Done => colors.green, State::Failed => danger,
        State::Running | State::Waiting => colors.accent, _ => colors.muted,
    };
    p.circle_filled(c, 10.0, colors.bg.lerp_to_gamma(color,0.23));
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
        State::Running => {
            let t = crate::motion::pulse(ui.ctx(), 5.0);
            p.circle_stroke(c, 5.0 + 4.0*t, egui::Stroke::new(1.4, colors.accent.gamma_multiply(1.0 - 0.75*t)));
            p.circle_filled(c, 3.0, colors.accent);
        }
        State::Waiting => {
            for x in [-2., 2.] {
                p.line_segment([c+egui::vec2(x,-4.), c+egui::vec2(x,4.)], egui::Stroke::new(2., colors.accent));
            }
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
/// The frame `run_and_capture` saw, as a texture, or None when the data-URL
/// cannot be decoded. The handle is cached per action id in egui memory: the
/// texture lives as long as the handle, so keeping only its id would free it.
fn frame_texture(ui: &egui::Ui, action: &Action) -> Option<egui::TextureHandle> {
    let url = action.image.as_deref()?;
    let key = egui::Id::new(("agent-frame", action.id, url.len()));
    if let Some(handle) = ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(handle);
    }
    use base64::Engine;
    let encoded = url.split_once(',')?.1;
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let handle = ui.ctx().load_texture(
        format!("agent-frame-{}", action.id),
        egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
        egui::TextureOptions::LINEAR,
    );
    ui.ctx().data_mut(|d| d.insert_temp(key, handle.clone()));
    Some(handle)
}
/// The captured frame under a `run_and_capture` step, visible without
/// opening the step, scaled down to fit with its aspect ratio kept.
fn seen_frame(ui: &mut egui::Ui, action: &Action) {
    if action.tool != "run_and_capture" { return; }
    let Some(texture) = frame_texture(ui, action) else { return; };
    let colors = theme::current(ui.ctx());
    ui.horizontal(|ui| {
        ui.add_space(26.0);
        ui.vertical(|ui| {
            caption(ui, tr("Что видел агент").to_string(), colors.muted);
            let width = (ui.available_width() - 8.0).clamp(80.0, 560.0);
            ui.add(
                egui::Image::new(&texture)
                    .fit_to_original_size(1.0)
                    .max_size(egui::vec2(width, 420.0))
                    .corner_radius(4),
            );
        });
    });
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
        "run_command" | "run_and_capture" => {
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase { Explore, Edit, Verify, Command }

impl Phase {
    fn successful(a: &Action) -> Option<Self> {
        if a.state != State::Done { return None; }
        match a.tool.as_str() {
            _ if folds(a) => Some(Self::Explore),
            "edit_file" | "create_file" => Some(Self::Edit),
            "check" => Some(Self::Verify),
            "run_command" | "run_and_capture" => {
                let mut words = a.arguments["command"].as_str().unwrap_or("").split_whitespace();
                let verify = matches!((words.next(), words.next()),
                    (Some("cargo" | "dotnet"), Some("test" | "check" | "build" | "clippy"))
                    | (Some("npm" | "pnpm" | "yarn"), Some("test" | "build"))
                    | (Some("pytest" | "ruff" | "mypy"), _));
                Some(if verify { Self::Verify } else { Self::Command })
            }
            _ => None,
        }
    }

    fn heading(self) -> (Glyph, &'static str) {
        match self {
            Self::Explore => (Glyph::Search, tr("Изучение проекта")),
            Self::Edit => (Glyph::Edit, tr("Изменение кода")),
            Self::Verify => (Glyph::Check, tr("Проверки")),
            Self::Command => (Glyph::Terminal, tr("Команды")),
        }
    }
}

fn phase_group(actions: &[Action]) -> Option<(Phase, usize)> {
    let phase = Phase::successful(actions.first()?)?;
    let len = actions.iter().take_while(|a| Phase::successful(a) == Some(phase)).count();
    (len >= 2).then_some((phase, len))
}

fn summary(phase: Phase, group: &[Action]) -> String {
    if matches!(phase, Phase::Explore | Phase::Edit) {
        let mut files = std::collections::HashSet::new();
        let mut searches = 0;
        for a in group {
            match a.tool.as_str() {
                "read_files" => files.extend(a.arguments["files"].as_array().into_iter()
                    .flatten().filter_map(|f| f["path"].as_str())),
                "search_files" | "find_symbol" => searches += 1,
                "edit_file" | "create_file" | "read_file" | "file_outline" => {
                    if let Some(path) = a.arguments["path"].as_str() { files.insert(path); }
                }
                _ => {}
            }
        }
        let mut parts = Vec::new();
        if !files.is_empty() { parts.push(crate::lformat!("Файлов: {}", "Files: {}", files.len())); }
        if searches > 0 { parts.push(crate::lformat!("Поисков: {searches}", "Searches: {searches}")); }
        if !parts.is_empty() { return parts.join(" · "); }
    }
    crate::lformat!("Шагов: {}", "Steps: {}", group.len())
}

fn end_labels(ui: &mut egui::Ui, seconds: Option<f64>, state: Option<(&str, egui::Color32)>) {
    if seconds.is_none() && state.is_none() { return; }
    let muted = theme::current(ui.ctx()).muted;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add_space(8.);
        if let Some(s) = seconds.filter(|_| ui.available_width() > 62.) {
            let text = if s < 0.01 {crate::lformat!("{:.1} мс","{:.1} ms",s*1000.0)}
                else {crate::lformat!("{s:.2} с","{s:.2} s")};
            ui.label(RichText::new(text).size(theme::size::CAPTION).color(muted));
            ui.add_space(8.);
        }
        if let Some((label, tone)) = state {
            ui.add(egui::Label::new(RichText::new(label).size(theme::size::CAPTION).color(tone)).truncate())
                .on_hover_text(label);
        }
    });
}

fn step(ui: &mut egui::Ui, action: &Action, n: usize, busy: bool, undo: &mut Option<usize>, seconds: Option<f64>) {
    let colors = theme::current(ui.ctx());
    let id = ui.make_persistent_id(("agent-action", action.id, action.state == State::Waiting));
    let (short, full) = subject(action);
    let active = matches!(action.state, State::Waiting | State::Running);
    let tone = match action.state {
        State::Failed => colors.danger,
        State::Waiting | State::Running => colors.accent,
        State::Done => colors.text,
        _ => colors.muted,
    };
    let highlighted = active || action.state == State::Failed;
    let fill = if highlighted { colors.bg.lerp_to_gamma(tone, 0.10) } else { egui::Color32::TRANSPARENT };
    egui::Frame::new().fill(fill).corner_radius(7).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let mut clicked = false;
        let mut header = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, action.state == State::Waiting)
            .show_header(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                status_icon(ui, action.state);
                let room = ui.available_width();
                let label = tr(action.label());
                let heading = if room < 295. && action.state != State::Done {
                    format!("{} · {label}", tr(action.state.label()))
                } else { label.to_owned() };
                ui.scope(|ui| {
                    ui.set_max_width((room * 0.65).max(40.));
                    clicked = ui.add(egui::Label::new(RichText::new(&heading).size(theme::size::UI).color(tone))
                        .sense(egui::Sense::click()).truncate()).on_hover_text(&heading).clicked();
                });
                let state_label = (room >= 295. && action.state != State::Done)
                    .then(|| (tr(action.state.label()), tone));
                let status_width = state_label.map_or(0., |(label, _)| {
                    ui.painter().layout_no_wrap(label.into(), egui::FontId::proportional(theme::size::CAPTION), tone)
                        .size().x + 22.
                });
                let counts = action.tool == "edit_file" && action.state == State::Done
                    && action.after.is_some() && ui.available_width() > 225.;
                let reserve = status_width + if seconds.is_some() && ui.available_width() > status_width + 150. { 82. } else { 0. }
                    + if counts { 96. } else { 0. };
                if !short.is_empty() && ui.available_width() > reserve + 28. {
                    ui.scope(|ui| {
                        ui.set_max_width((ui.available_width()-reserve-8.).max(16.));
                        ui.add(egui::Label::new(RichText::new(short).size(theme::size::UI).color(colors.muted)).truncate())
                            .on_hover_text(full);
                    });
                }
                if counts {
                    let key = id.with("line-counts");
                    let (added, removed) = ui.ctx().data(|d| d.get_temp::<(usize,usize)>(key)).unwrap_or_else(|| {
                        let change = crate::agent_changes::of_action(action);
                        let counts = (change.added, change.removed);
                        ui.ctx().data_mut(|d| d.insert_temp(key, counts));
                        counts
                    });
                    crate::agent_changes::counts(ui, added, removed, &colors);
                }
                let timed = seconds.filter(|_| ui.available_width() > status_width + 70.);
                end_labels(ui, timed, state_label);
            });
        if clicked { header.toggle(); }
        header.body(|ui| details(ui, action, n, busy, undo));
    });
    seen_frame(ui, action);
    // A failure explains itself without opening the step.
    if action.state == State::Failed {
        if let Some(line) = action.result.lines().find(|l| !l.trim().is_empty()) {
            let line = line.trim().trim_start_matches("Tool error:").trim();
            ui.horizontal(|ui| {
                ui.add_space(42.0);
                ui.add(egui::Label::new(RichText::new(line).size(theme::size::CAPTION).color(colors.danger)).wrap());
            });
        }
    }
}
/// Mark, colour and word for a sub-agent's state.
pub fn subagent_state(status: crate::model::SubStatus, colors: &theme::Palette) -> (&'static str, egui::Color32, &'static str) {
    use crate::model::SubStatus::*;
    match status {
        Running => ("▶", colors.accent, tr("работает")),
        Done => ("✓", colors.green, tr("готово")),
        Failed => ("✗", colors.danger, tr("не удалось")),
        Blocked => ("⛔", colors.danger, tr("заблокирован")),
        Stopped => ("■", colors.muted, tr("остановлен")),
    }
}
/// A sub-agent's run as one card in the answer: its step, state and turns.
/// Returns true when the user opens its chat.
pub fn subagent_card(ui: &mut egui::Ui, sub: &crate::model::SubAgent, actions: usize) -> bool {
    let colors = theme::current(ui.ctx());
    let (mark, color, word) = subagent_state(sub.status, &colors);
    let running = sub.status == crate::model::SubStatus::Running;
    let mut open = false;
    let frame = egui::Frame::new()
        .fill(colors.surface)
        .stroke(egui::Stroke::new(1.0, if running { colors.accent } else { colors.line }))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().min(640.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(mark).color(color));
                ui.label(RichText::new(crate::lformat!("Суб-агент · шаг {} из {}", "Sub-agent · step {} of {}", sub.step, sub.steps)).strong().color(colors.text));
                if sub.attempt > 1 {
                    ui.label(RichText::new(crate::lformat!("попытка {}", "attempt {}", sub.attempt)).size(theme::size::SMALL).color(colors.muted));
                }
                ui.label(RichText::new(word).size(theme::size::SMALL).color(color));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    open = ui.button(tr("Открыть чат ›")).on_hover_text(tr("Переписка этого суб-агента: задание шага, его размышления, действия и отчёт")).clicked();
                });
            });
            ui.add(egui::Label::new(RichText::new(&sub.goal).color(colors.text)).truncate());
            let mut details = crate::lformat!("ход {} из {} · действий: {}", "turn {} of {} · actions: {}", sub.turn, sub.max_turns, actions);
            if !sub.tokens.is_empty() {
                let t = sub.tokens;
                details.push_str(&crate::lformat!(" · контекст {} · написано {}", " · context {} · wrote {}", crate::ui::compact_tokens(t.context), crate::ui::compact_tokens(t.output)));
            }
            if !running {
                if let Some(line) = sub.summary.lines().map(str::trim).find(|l| !l.is_empty()) {
                    details.push_str(" · ");
                    details.push_str(line);
                }
            }
            ui.add(egui::Label::new(RichText::new(details).size(theme::size::SMALL).color(colors.muted)).truncate());
        });
    open || frame.response.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
/// Keep original indices for undo. Failed, pending and cancelled actions always stand alone.
pub fn cards(ui: &mut egui::Ui, actions: &[Action], busy: bool, times: &std::collections::HashMap<u64, f64>) -> Option<usize> {
    let colors = theme::current(ui.ctx());
    let mut undo = None;
    let time = |a: &Action| times.get(&a.id).copied();
    let frame = egui::Frame::new()
        .inner_margin(egui::Margin { left: 12, right: 0, top: 2, bottom: 2 })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = (ui.spacing().item_spacing.y - 3.).max(2.);
            let mut i = 0;
            while i < actions.len() {
                if let Some((phase, len)) = phase_group(&actions[i..]) {
                    let group = &actions[i..i+len];
                    let id = ui.make_persistent_id(("agent-phase", group[0].id));
                    let mut clicked = false;
                    let mut header = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false)
                        .show_header(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 6.;
                            let (icon, heading) = phase.heading();
                            icon.show(ui, colors.green);
                            let text = summary(phase, group);
                            clicked = ui.add(egui::Label::new(RichText::new(heading).size(theme::size::UI).color(colors.text))
                                .sense(egui::Sense::click()).truncate()).on_hover_text(&text).clicked();
                            ui.add_space(5.);
                            let total = group.iter().map(time).sum::<Option<f64>>();
                            let room = ui.available_width() - if total.is_some() { 80. } else { 8. };
                            if room > 44. {
                                ui.scope(|ui| {
                                    ui.set_max_width(room);
                                    ui.add(egui::Label::new(RichText::new(&text).size(theme::size::SMALL).color(colors.muted)).truncate())
                                        .on_hover_text(text);
                                });
                            }
                            end_labels(ui, total, None);
                        });
                    if clicked { header.toggle(); }
                    header.body(|ui| {
                        for (k, action) in group.iter().enumerate() {
                            step(ui, action, i + k, busy, &mut undo, time(action));
                        }
                    });
                    i += len;
                } else {
                    step(ui, &actions[i], i, busy, &mut undo, time(&actions[i]));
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
            image: None,
        }
    }
    #[test]
    fn grouped_edits_open_and_undo_the_original_action_index() {
        let ctx = theme::test_context();
        crate::motion::set_enabled(&ctx, false);
        let mut actions = vec![action("read_file", json!({"path":"a.rs"}), State::Done)];
        for (id, path) in [(2, "b.rs"), (3, "c.rs")] {
            let mut edit = action("edit_file", json!({"path":path}), State::Done);
            edit.id = id;
            edit.before = Some("old".into());
            edit.after = Some("new".into());
            actions.push(edit);
        }
        let mut fail = action("check", json!({}), State::Failed);
        fail.id = 4;
        fail.result = "Tool error: test error".into();
        actions.push(fail);
        let mut time = 0.;
        let mut frame = |click: Option<egui::Pos2>| {
            time += 0.25;
            let mut events = Vec::new();
            if let Some(pos) = click {
                events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    events.push(egui::Event::PointerButton {
                        pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            let mut undo = None;
            let output = ctx.run(egui::RawInput {
                events, time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 800.))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    undo = cards(ui, &actions, false, &Default::default());
                });
            });
            let mut labels = std::collections::HashMap::new();
            for item in output.shapes {
                if let egui::Shape::Text(t) = item.shape {
                    labels.insert(t.galley.job.text.clone(), t.pos + t.galley.rect.center().to_vec2());
                }
            }
            (labels, undo)
        };
        frame(None);
        let (closed, _) = frame(None);
        assert!(closed.contains_key("test error"));
        assert!(!closed.contains_key("c.rs"));
        frame(Some(closed[tr("Изменение кода")]));
        let (open, _) = frame(None);
        assert!(open.contains_key("b.rs") && open.contains_key("c.rs"));
        // Both edits have the same label. The last rendered one is c.rs.
        frame(Some(open[tr("Редактирует файл")]));
        let (details, _) = frame(None);
        let (_, undo) = frame(Some(details[tr("Отменить правку")]));
        assert_eq!(undo, Some(2));
    }

    #[test]
    fn timeline_only_combines_adjacent_successes() {
        let edit = action("edit_file", json!({"path":"x.cs"}), State::Done);
        let check = action("check", json!({}), State::Done);
        let test = action("run_command", json!({"command":"dotnet test"}), State::Done);
        assert_eq!(phase_group(&[check.clone(), test]), Some((Phase::Verify, 2)));
        assert_eq!(phase_group(&[edit.clone(), edit.clone(), check.clone()]), Some((Phase::Edit, 2)));
        for state in [State::Failed, State::Running, State::Waiting, State::Cancelled, State::Undone, State::Denied] {
            let mut mid = edit.clone();
            mid.state = state;
            assert_eq!(phase_group(&[edit.clone(), mid.clone(), edit.clone()]), None);
            assert_eq!(phase_group(&[mid, edit.clone()]), None);
        }
        let read = action("read_files", json!({"files":[{"path":"a"},{"path":"b"}]}), State::Done);
        let query = action("search_files", json!({"query":"foo"}), State::Done);
        let info = summary(Phase::Explore, &[read.clone(), read, query]);
        assert!(info.contains('2') && info.contains('1'));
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

    #[test]
    fn capture_step_shows_the_frame_the_agent_saw() {
        let ctx = theme::test_context();
        crate::motion::set_enabled(&ctx, false);
        let mut png = Vec::new();
        let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 8, image::Rgb([9, 8, 7])));
        image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        use base64::Engine;
        let url = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png));
        let mut capture = action("run_and_capture", json!({"command":"python main.py"}), State::Done);
        capture.image = Some(url);
        let mut time = 0.;
        let mut frame = |click: Option<egui::Pos2>| {
            time += 0.25;
            let mut events = Vec::new();
            if let Some(pos) = click {
                events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    events.push(egui::Event::PointerButton {
                        pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            let output = ctx.run(egui::RawInput {
                events, time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 800.))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    cards(ui, &[capture.clone()], false, &Default::default());
                });
            });
            let mut labels = std::collections::HashMap::new();
            for item in output.shapes {
                if let egui::Shape::Text(t) = item.shape {
                    labels.insert(t.galley.job.text.clone(), t.pos + t.galley.rect.center().to_vec2());
                }
            }
            labels
        };
        frame(None);
        let closed = frame(None);
        assert!(closed.contains_key(tr("Снимает окно приложения")));
        // Visible right away, without opening the step.
        assert!(closed.contains_key(tr("Что видел агент")));
        assert!(ctx.tex_manager().read().allocated().any(|(_, meta)| meta.name.starts_with("agent-frame-")),
            "the frame texture must stay alive while it is shown");
        frame(Some(closed[tr("Снимает окно приложения")]));
        let open = frame(None);
        assert!(open.contains_key(tr("Что видел агент")));
    }
}
impl App {
    pub(super) fn agent_controls(&mut self, ui: &mut egui::Ui) {
        let i = self.index();
        let colors = self.store.settings.theme.palette();
        let mut changed = false;
        let mut pick = false;
        let enabled = self.store.chats[i].agent.enabled;
        let label = if enabled {tr("Агент")} else {tr("Чат")};
        let trigger = ui.add_enabled(!self.busy, egui::Button::new(format!("{label}  ▾"))
            .min_size(egui::vec2(74.0,38.0)).corner_radius(9)
            .stroke(egui::Stroke::new(1.0,if enabled {colors.accent} else {colors.line}))
            .fill(colors.surface)).on_hover_text(tr("Параметры агента"));
        egui::Popup::menu(&trigger).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_min_width(210.0);
            ui.add_enabled_ui(!self.busy, |ui| {
                ui.horizontal(|ui| {
                    changed |= ui.selectable_value(&mut self.store.chats[i].agent.enabled,false,tr("Чат")).changed();
                    changed |= ui.selectable_value(&mut self.store.chats[i].agent.enabled,true,tr("Агент")).changed();
                });
                if self.store.chats[i].agent.enabled {
                    ui.separator();
                    if ui.button(tr("Выбрать проект…")).clicked() {pick=true;ui.close();}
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
                    changed |= ui
                        .add_enabled(
                            !read_only,
                            egui::Checkbox::new(&mut self.store.chats[i].agent.subagents, tr("Суб-агенты (эксперимент)")),
                        )
                        .on_hover_text(tr("Планировщик делит задачу на 3–7 проверяемых шагов, и каждый шаг делает отдельный суб-агент в своём чистом чате, не больше 10 ходов. Контекст суб-агента: Shared — до 16 тыс. токенов, Isolated — весь контекст модели. Перед каждым шагом делается снимок проекта; неудачный шаг откатывается и повторяется с описанием ошибки. Повторы одного и того же действия блокируются. В ответе остаётся только итоговый отчёт по шагам."))
                        .changed();
                    if self.store.chats[i].agent.subagents {
                        ui.horizontal(|ui| {
                            ui.label(tr("Контекст суб-агента:"));
                            changed |= subagent_context_switch(ui, &mut self.store.chats[i].agent.subagent_context, !read_only);
                        });
                        changed |= subagent_checks_box(ui, &mut self.store.chats[i].agent.subagent_checks, !read_only);
                    }
                }
            });
        });
        if pick { self.choose_agent_project(); }
        if changed { self.persist(); }
    }
    pub(super) fn choose_agent_project(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().set_title(tr("Выберите папку проекта")).pick_folder() {
            let i = self.index();
            self.store.chats[i].agent.project = folder.to_string_lossy().into();
            self.persist();
        }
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
                if action.tool == "run_and_capture" {
                    ui.label(tr("После запуска loc.ai передаст один снимок окна этой команды модели Vision и остановит тестовый процесс. Снимок также показывается в карточке шага."));
                }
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
