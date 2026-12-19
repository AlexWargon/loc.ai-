//! Drawing the text-mode interface from `TuiApp`. Three layouts (focus,
//! workspace, developer) share the header, the input, the buttons and the
//! status bar; settings, help and the agent's questions draw over them.
//! Every clickable part is recorded in `app.hits` for the mouse.

use super::app::{FIELDS, Field, Focus, Hit, Screen, TuiApp, git_branch};
use super::look::{Mode, Palette, Tab};
use super::text::{self, clip, project_name, width};
use crate::i18n::tr;
use crate::model::{Message, SubStatus};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

type Hits = Vec<(Rect, Hit)>;

fn fg(color: ratatui::style::Color) -> Style {
    Style::default().fg(color)
}

/// Writes `text` at the pen and moves it on; a `hit` makes it clickable.
struct Pen {
    x: u16,
    y: u16,
    end: u16,
}

impl Pen {
    fn at(area: Rect, row: u16) -> Self {
        Pen { x: area.x, y: area.y + row, end: area.x + area.width }
    }
    fn put(&mut self, frame: &mut Frame, hits: &mut Hits, text: &str, style: Style, hit: Option<Hit>) {
        let room = self.end.saturating_sub(self.x) as usize;
        if room == 0 {
            return;
        }
        let (x, _) = frame.buffer_mut().set_stringn(self.x, self.y, text, room, style);
        if let Some(hit) = hit {
            hits.push((Rect::new(self.x, self.y, x - self.x, 1), hit));
        }
        self.x = x;
    }
}

/// Items written from the right edge of `area` leftwards, in the order given.
fn right_aligned(frame: &mut Frame, hits: &mut Hits, area: Rect, row: u16, items: &[(String, Style, Option<Hit>)]) -> u16 {
    let total: usize = items.iter().map(|(t, ..)| width(t)).sum();
    let x = (area.x + area.width).saturating_sub(total as u16).max(area.x);
    let mut pen = Pen { x, y: area.y + row, end: area.x + area.width };
    for (text, style, hit) in items {
        pen.put(frame, hits, text, *style, *hit);
    }
    x
}

/// A box of `w`×`h` in the middle of `area`.
fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect { x: area.x + (area.width - w) / 2, y: area.y + (area.height - h) / 2, width: w, height: h }
}

/// 12400 → "12.4k".
fn tokens(n: u64) -> String {
    if n >= 1000 { format!("{:.1}k", n as f64 / 1000.0).replace(".0k", "k") } else { n.to_string() }
}

/// A bar `w` columns wide, `fraction` of it filled.
fn bar(w: usize, fraction: f64, color: ratatui::style::Color, p: &Palette) -> Line<'static> {
    let filled = ((fraction.clamp(0.0, 1.0) * w as f64).round() as usize).min(w);
    Line::from(vec![Span::styled("█".repeat(filled), fg(color)), Span::styled("░".repeat(w - filled), fg(p.line))])
}

fn heading(text: &str, p: &Palette) -> Line<'static> {
    Line::styled(text.to_uppercase(), fg(p.accent).add_modifier(Modifier::BOLD))
}

/// `lines` in `area`, scrolled up from the end by `scroll` (kept in range).
fn scrolled(frame: &mut Frame, area: Rect, lines: Vec<Line<'static>>, scroll: &mut usize) {
    let height = area.height as usize;
    *scroll = (*scroll).min(lines.len().saturating_sub(height));
    let end = lines.len() - *scroll;
    let start = end.saturating_sub(height);
    frame.render_widget(Paragraph::new(lines[start..end].to_vec()), area);
}

pub(crate) fn draw(frame: &mut Frame, app: &mut TuiApp) {
    app.hits.clear();
    let p = app.palette();
    let area = frame.size();
    frame.render_widget(Block::default().style(Style::default().bg(p.bg).fg(p.fg)), area);
    if area.width < 40 || area.height < 12 {
        frame.render_widget(Paragraph::new(tr("Окно терминала слишком маленькое для loc.ai")).wrap(Wrap { trim: true }), area);
        if app.own_window && !app.window_grips {
            window_edges(&mut app.hits, area);
        }
        return;
    }
    let project = app.chat().agent.project.clone();
    if app.branch.0 != project {
        let branch = if project.is_empty() { String::new() } else { git_branch(&project) };
        app.branch = (project, branch);
    }
    let mode = app.prefs.mode;
    let focus = mode == Mode::Focus;
    let box_width = area.width.saturating_sub(if focus { 4 } else { 19 }) as usize;
    let draft_rows = text::hard_wrap(&app.chat().draft, box_width).len().clamp(1, 6) as u16;
    let [header, body, input, buttons, status] = Layout::vertical([
        Constraint::Length(if focus { 2 } else { 4 }),
        Constraint::Min(3),
        Constraint::Length(draft_rows + 2),
        Constraint::Length(if focus { 0 } else { 1 }),
        Constraint::Length(1),
    ])
    .areas(area);
    let mut hits = std::mem::take(&mut app.hits);
    draw_header(frame, app, &mut hits, header, &p);
    match app.screen {
        Screen::Settings => settings(frame, app, &mut hits, body, &p),
        Screen::Help => help(frame, body, &p),
        Screen::Chat => draw_body(frame, app, &mut hits, body, &p),
    }
    input_pane(frame, app, &mut hits, input, &p);
    if !focus {
        buttons_row(frame, app, &mut hits, buttons, &p);
    }
    status_bar(frame, app, status, &p);
    popups(frame, app, &mut hits, area, &p);
    if app.own_window && !app.window_grips {
        window_edges(&mut hits, area);
    }
    app.hits = hits;
}

/// The outer cells of loc.ai's own window resize it, as its frame would:
/// the window has none. Over everything, below the header's row.
fn window_edges(hits: &mut Hits, area: Rect) {
    use crate::tui::app::Edge;
    if area.width < 3 || area.height < 3 {
        return;
    }
    let (right, bottom) = (area.x + area.width - 1, area.y + area.height - 1);
    let side = |x| Rect { x, y: area.y + 1, width: 1, height: area.height - 1 };
    hits.push((side(area.x), Hit::Edge(Edge::Left)));
    hits.push((side(right), Hit::Edge(Edge::Right)));
    hits.push((Rect { y: bottom, height: 1, ..area }, Hit::Edge(Edge::Bottom)));
    hits.push((Rect { x: area.x, y: bottom, width: 2, height: 1 }, Hit::Edge(Edge::BottomLeft)));
    hits.push((Rect { x: right - 1, y: bottom, width: 2, height: 1 }, Hit::Edge(Edge::BottomRight)));
}

fn draw_header(frame: &mut Frame, app: &TuiApp, hits: &mut Hits, area: Rect, p: &Palette) {
    let mode = app.prefs.mode;
    let chat = app.chat();
    let title = if chat.title.trim().is_empty() { tr("Новый чат").to_string() } else { chat.title.clone() };
    // The layouts, on the right of the tabs row (the title row in focus).
    let mut modes = vec![];
    for (n, m) in Mode::ALL.iter().enumerate() {
        if n > 0 {
            modes.push(("│".to_string(), fg(p.line), None));
        }
        let style = if *m == mode { fg(p.accent).add_modifier(Modifier::BOLD) } else { fg(p.muted) };
        modes.push((format!(" {} ", m.label()), style, Some(Hit::Mode(*m))));
    }
    let rule = Line::styled("─".repeat(area.width as usize), fg(p.line));
    // A newer build is ready: a button, on the left of the layouts.
    let update = app.new_build.map(|_| (format!(" ↑ {} ", tr("Обновить")), Style::default().fg(p.bg).bg(p.accent), Some(Hit::Update)));
    if let Some(button) = &update {
        modes.insert(0, ("  ".to_string(), fg(p.line), None));
        modes.insert(0, button.clone());
    }
    // loc.ai's own console window has no title bar: the first row is it.
    let full = area;
    let mut area = area;
    if app.own_window {
        hits.push((Rect { height: 1, ..area }, Hit::Title));
        let controls = [("  ─  ", Hit::Minimize), ("  □  ", Hit::Maximize), ("  ×  ", Hit::Close)];
        let w: u16 = controls.iter().map(|(t, _)| width(t) as u16).sum();
        let mut pen = Pen { x: (area.x + area.width).saturating_sub(w), y: area.y, end: area.x + area.width };
        for (text, hit) in controls {
            pen.put(frame, hits, text, fg(if hit == Hit::Close { p.red } else { p.muted }), Some(hit));
        }
        area.width = area.width.saturating_sub(w + 1);
    }
    let mut pen = Pen::at(area, 0);
    pen.put(frame, hits, "loc.ai", fg(p.accent).add_modifier(Modifier::BOLD), Some(Hit::Help));
    if mode == Mode::Focus {
        let left = right_aligned(frame, hits, area, 0, &modes);
        pen.end = left.saturating_sub(1);
        pen.put(frame, hits, &format!("  {}", title), fg(p.muted), None);
        frame.render_widget(Paragraph::new(rule.clone()), Rect { y: full.y + 1, height: 1, ..full });
        return;
    }
    let version = format!(" v{} ", env!("CARGO_PKG_VERSION"));
    pen.put(frame, hits, &version, fg(p.muted), None);
    let (dot, word, color) = if app.model_ready() {
        ("●", tr("модель готова"), p.green)
    } else if app.connecting {
        ("○", tr("загрузка…"), p.accent)
    } else {
        ("○", tr("модель не загружена · F5"), p.muted)
    };
    let mut items = vec![];
    if let Some(button) = update {
        items.push(button);
        items.push(("  ".to_string(), fg(p.line), None));
    }
    items.push((format!("{dot} {word}  "), fg(color), Some(Hit::Model)));
    items.push((format!(" {} ▼ ", app.theme_label()), Style::default().fg(p.fg).bg(p.panel), Some(Hit::Theme)));
    let left = right_aligned(frame, hits, area, 0, &items);
    pen.end = left.saturating_sub(1);
    pen.put(frame, hits, &format!("· {title}"), fg(p.fg), None);
    // The project and its branch; the agent or chat mode.
    let area = full;
    let mut pen = Pen::at(area, 1);
    let (project, branch) = &app.branch;
    let place = if project.is_empty() {
        tr("без папки проекта").to_string()
    } else {
        let shown = clip(&project_name(project), (area.width as usize / 2).max(20));
        if branch.is_empty() { shown } else { format!("{shown} · {branch}") }
    };
    pen.put(frame, hits, &place, fg(p.muted), None);
    let agent = if chat.agent.enabled { tr("агент") } else { tr("чат") };
    right_aligned(
        frame,
        hits,
        area,
        1,
        &[
            (format!("{}: {agent} · F2  ", tr("режим")), fg(p.aqua), Some(Hit::AgentMode)),
            (format!("F3 {}  ", tr("настройки")), fg(p.muted), Some(Hit::Settings)),
            (format!("F1 {}", tr("справка")), fg(p.muted), Some(Hit::Help)),
        ],
    );
    // The tabs and the layouts.
    let mut pen = Pen::at(area, 2);
    for (n, tab) in Tab::ALL.iter().enumerate() {
        let selected = *tab == app.tab && app.screen == Screen::Chat;
        let style = if selected { Style::default().fg(p.accent).bg(p.select).add_modifier(Modifier::BOLD) } else { fg(p.muted) };
        pen.put(frame, hits, &format!(" {} {} ", n + 1, tab.label()), style, Some(Hit::Tab(*tab)));
        pen.put(frame, hits, " ", Style::default(), None);
    }
    right_aligned(frame, hits, area, 2, &modes);
    frame.render_widget(Paragraph::new(rule), Rect { y: full.y + 3, height: 1, ..full });
}

/// The latest answer with something of `has`, newest first.
fn latest<'a>(app: &'a TuiApp, has: impl Fn(&Message) -> bool) -> Option<&'a Message> {
    app.chat().messages.iter().rev().filter(|m| m.role == "assistant").find(|m| has(m))
}

fn draw_body(frame: &mut Frame, app: &mut TuiApp, hits: &mut Hits, area: Rect, p: &Palette) {
    let mut area = area;
    if app.focus == Focus::Chats {
        let w = (area.width / 3).clamp(20, 32);
        let [list, rest] = Layout::horizontal([Constraint::Length(w), Constraint::Min(10)]).areas(area);
        chat_list(frame, app, hits, list, p);
        area = rest;
    }
    let mode = app.prefs.mode;
    let wide = area.width >= 90;
    let (main, side, log) = match mode {
        Mode::Focus => (area, None, None),
        Mode::Workspace if wide => {
            let [main, side] = Layout::horizontal([Constraint::Min(40), Constraint::Length(30)]).areas(area);
            (main, Some(side), None)
        }
        Mode::Workspace => (area, None, None),
        Mode::Developer => {
            let rows = if area.height >= 18 { 7 } else { 0 };
            let [top, log] = Layout::vertical([Constraint::Min(5), Constraint::Length(rows)]).areas(area);
            if wide {
                let [main, side] = Layout::horizontal([Constraint::Min(40), Constraint::Length(32)]).areas(top);
                (main, Some(side), (rows > 0).then_some(log))
            } else {
                (top, None, (rows > 0).then_some(log))
            }
        }
    };
    let inner = Rect { x: main.x + 1, y: main.y, width: main.width.saturating_sub(2), height: main.height };
    let lines = match app.tab {
        Tab::Session => session_lines(app, inner.width as usize, p),
        Tab::Changes => changes_lines(app, inner.width as usize, p),
        Tab::Agents => agents_lines(app, inner.width as usize, p),
        Tab::System => system_lines(app, inner.width as usize, p),
    };
    scrolled(frame, inner, lines, &mut app.scroll);
    if let Some(side) = side {
        let block = Block::default().borders(Borders::LEFT).border_style(fg(p.line));
        let inside = block.inner(side);
        frame.render_widget(block, side);
        let inside = Rect { x: inside.x + 1, width: inside.width.saturating_sub(1), ..inside };
        let lines = if mode == Mode::Developer { developer_side(app, inside.width as usize, p) } else { workspace_side(app, inside.width as usize, p) };
        frame.render_widget(Paragraph::new(lines), inside);
    }
    if let Some(log) = log {
        let block = Block::default().borders(Borders::TOP).border_style(fg(p.line)).title(Span::styled(format!(" {} ", tr("Журнал").to_uppercase()), fg(p.accent).add_modifier(Modifier::BOLD)));
        let inside = block.inner(log);
        frame.render_widget(block, log);
        let lines: Vec<Line> = app
            .log
            .iter()
            .rev()
            .take(inside.height as usize)
            .rev()
            .map(|l| Line::styled(clip(l, inside.width as usize), if l.contains("] !") { fg(p.red) } else { fg(p.muted) }))
            .collect();
        frame.render_widget(Paragraph::new(lines), Rect { x: inside.x + 1, width: inside.width.saturating_sub(1), ..inside });
    }
}

fn chat_list(frame: &mut Frame, app: &TuiApp, hits: &mut Hits, area: Rect, p: &Palette) {
    let block = Block::default().borders(Borders::RIGHT).border_style(fg(p.line));
    let inside = block.inner(area);
    frame.render_widget(block, area);
    let mut pen = Pen::at(inside, 0);
    pen.put(frame, hits, &tr("Чаты").to_uppercase(), fg(p.accent).add_modifier(Modifier::BOLD), None);
    right_aligned(frame, hits, Rect { width: inside.width.saturating_sub(1), ..inside }, 0, &[(format!("+ {}", tr("новый")), fg(p.aqua), Some(Hit::NewChat))]);
    let rows = inside.height.saturating_sub(1) as usize;
    let first = (app.selected + 1).saturating_sub(rows);
    for (n, chat) in app.store.chats.iter().enumerate().skip(first).take(rows) {
        let row = Rect { x: inside.x, y: inside.y + 1 + (n - first) as u16, width: inside.width, height: 1 };
        let title = if chat.title.trim().is_empty() { tr("Новый чат").to_string() } else { chat.title.clone() };
        let mark = if app.busy && chat.id == app.reply_chat { "● " } else if chat.agent.enabled { "» " } else { "  " };
        let mut style = if chat.id == app.store.active { fg(p.fg).add_modifier(Modifier::BOLD) } else { fg(p.muted) };
        if n == app.selected {
            style = style.bg(p.select).fg(p.fg);
            frame.buffer_mut().set_style(row, Style::default().bg(p.select));
        }
        let mut pen = Pen::at(row, 0);
        pen.put(frame, hits, mark, fg(p.accent), None);
        pen.put(frame, hits, &clip(&title, (row.width as usize).saturating_sub(3)), style, None);
        hits.push((row, Hit::Chat(n)));
    }
}

fn session_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let chat = app.chat();
    let look = text::Look { max, p, live: app.busy && chat.id == app.reply_chat, detailed: app.prefs.mode == Mode::Developer };
    let mut lines = text::transcript(chat, &look);
    if lines.is_empty() {
        lines.push(Line::styled(tr("Начнём разговор? Напишите сообщение внизу и нажмите Enter."), fg(p.muted)));
        lines.push(Line::styled(tr("F2 — режим агента, F3 — настройки и модель, F6 — раскладка, F1 — все клавиши."), fg(p.muted)));
    }
    if app.plan_waiting() && !app.busy {
        lines.push(Line::default());
        lines.push(Line::styled(tr("Ctrl-E — выполнить этот план, или напишите, что в нём поменять"), fg(p.accent).add_modifier(Modifier::BOLD)));
    }
    lines
}

fn changes_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let Some(answer) = latest(app, |m| !crate::agent_changes::changed_files(&m.agent_actions).is_empty()) else {
        return vec![Line::styled(tr("В этом чате агент ещё ничего не менял."), fg(p.muted))];
    };
    let files = crate::agent_changes::changed_files(&answer.agent_actions);
    let mut lines = vec![Line::styled(
        crate::lformat!("Последний ответ с правками изменил файлов: {}", "The latest answer with edits changed {} files", files.len()),
        fg(p.muted),
    )];
    for file in &files {
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::styled(format!("■ {}  ", file.path), fg(p.fg).add_modifier(Modifier::BOLD)),
            Span::styled(format!("+{}", file.added), fg(p.green)),
            Span::raw(" "),
            Span::styled(format!("-{}", file.removed), fg(p.red)),
            Span::styled(if file.before.is_none() { format!("  {}", tr("новый")) } else { String::new() }, fg(p.aqua)),
        ]));
        lines.extend(text::diff_lines(file, max, p));
    }
    lines
}

fn sub_line(sub: &crate::model::SubAgent, last: bool, p: &Palette) -> (Line<'static>, Line<'static>) {
    let (word, color) = text::sub_status(sub.status, p);
    let goal = if sub.goal.is_empty() { crate::lformat!("шаг {}", "step {}", sub.step) } else { sub.goal.clone() };
    let first = Line::from(vec![Span::styled(if last { "└ " } else { "├ " }, fg(p.line)), Span::styled(goal, fg(if sub.status == SubStatus::Running { p.accent } else { p.fg }))]);
    let tokens_used = if sub.tokens.is_empty() { String::new() } else { crate::lformat!("{} ток. · ", "{} tok · ", tokens(sub.tokens.context)) };
    let second = Line::from(vec![
        Span::styled(if last { "  " } else { "│ " }, fg(p.line)),
        Span::styled(format!("{tokens_used}{}/{} · ", sub.turn, sub.max_turns), fg(p.muted)),
        Span::styled(word.to_string(), fg(color)),
    ]);
    (first, second)
}

fn agents_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let Some(answer) = latest(app, |m| !m.subagents.is_empty()) else {
        return vec![
            Line::styled(tr("Суб-агенты в этом чате не запускались."), fg(p.muted)),
            Line::styled(tr("Их включает строка «Агент: суб-агенты» в настройках (F3): задача делится на шаги, каждый делает свой агент с чистым контекстом."), fg(p.muted)),
        ];
    };
    let mut lines = vec![Line::styled(format!("● {}", tr("Главный агент")), fg(p.accent).add_modifier(Modifier::BOLD))];
    if !answer.orchestrator.is_empty() {
        lines.push(usage_line(&answer.orchestrator, "  ", p));
    }
    let count = answer.subagents.len();
    for (n, sub) in answer.subagents.iter().enumerate() {
        let (word, color) = text::sub_status(sub.status, p);
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::styled(crate::lformat!("{} Шаг {} из {} · попытка {} · ", "{} Step {} of {} · attempt {} · ", if n + 1 == count { "└" } else { "├" }, sub.step, sub.steps, sub.attempt), fg(p.fg)),
            Span::styled(word.to_string(), fg(color)),
            Span::styled(crate::lformat!(" · ход {}/{}", " · turn {}/{}", sub.turn, sub.max_turns), fg(p.muted)),
        ]));
        for line in text::wrap(&sub.goal, max.saturating_sub(2)) {
            lines.push(Line::styled(format!("  {line}"), fg(p.fg)));
        }
        if !sub.tokens.is_empty() {
            lines.push(usage_line(&sub.tokens, "  ", p));
        }
        if !sub.summary.is_empty() {
            for line in text::wrap(&sub.summary, max.saturating_sub(4)).into_iter().take(6) {
                lines.push(Line::styled(format!("    {line}"), fg(p.muted)));
            }
        }
    }
    lines
}

/// An agent's tokens in full: its context now, all it read (and the cache's
/// share of it), what it wrote, in how many requests.
fn usage_line(t: &crate::model::TokenUse, pad: &str, p: &Palette) -> Line<'static> {
    let cache = t.cache_hit().map(|h| crate::lformat!(" (кеш {:.0}%)", " (cache {:.0}%)", h * 100.0)).unwrap_or_default();
    Line::from(vec![
        Span::raw(pad.to_string()),
        Span::styled(crate::lformat!("контекст {}", "context {}", tokens(t.context)), fg(p.aqua)),
        Span::styled(
            crate::lformat!(" · прочитано {}{} · написано {} · запросов {}", " · read {}{} · wrote {} · requests {}", tokens(t.input), cache, tokens(t.output), t.requests),
            fg(p.muted),
        ),
    ])
}

fn kv_hit(app: &TuiApp) -> Option<f64> {
    let stats = if app.busy { Some(&app.stats) } else { latest(app, |m| m.stats.is_some()).and_then(|m| m.stats.as_ref()) }?;
    let (cached, prompt) = (stats.cached_tokens?, stats.prompt_tokens?);
    (prompt > 0).then(|| cached as f64 / prompt as f64)
}

fn last_stats(app: &TuiApp) -> Option<crate::model::GenerationStats> {
    if app.busy { Some(app.stats.clone()) } else { latest(app, |m| m.stats.is_some()).and_then(|m| m.stats.clone()) }
}

fn context_size(app: &TuiApp) -> u64 {
    if app.context > 0 { app.context } else { app.active_model.as_ref().map(|m| m.context).unwrap_or(0) }
}

fn resource_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let r = &app.resources;
    let mut lines = vec![heading(tr("Ресурсы"), p)];
    for (name, used, total) in [("VRAM", r.vram_used, r.vram_total), ("RAM", r.ram_used, r.ram_total)] {
        match (used, total) {
            (Some(used), Some(total)) if total > 0.0 => {
                let fraction = used / total;
                lines.push(Line::styled(format!("{name} {used:.1}/{total:.0} {}", tr("ГБ")), fg(p.fg)));
                lines.push(bar(max, fraction, if fraction > 0.92 { p.red } else { p.green }, p));
            }
            _ => lines.push(Line::styled(format!("{name} —"), fg(p.muted))),
        }
    }
    lines.push(Line::styled(
        if r.engine_busy { tr("Движок: занят") } else { tr("Движок: свободен") }.to_string(),
        fg(if r.engine_busy { p.accent } else { p.muted }),
    ));
    lines
}

fn model_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut lines = vec![heading(tr("Модель"), p)];
    for line in text::wrap(&app.model_label(), max).into_iter().take(2) {
        lines.push(Line::styled(line, fg(p.fg)));
    }
    let state = if app.model_ready() { tr("загружена") } else if app.connecting { tr("загружается…") } else { tr("не загружена") };
    lines.push(Line::styled(state.to_string(), fg(if app.model_ready() { p.green } else { p.muted })));
    if let Some(choice) = &app.active_model {
        lines.push(Line::styled(format!("{:?} · {} {}", choice.backend, tr("контекст"), tokens(context_size(app))), fg(p.muted)));
    }
    if let Some(hit) = kv_hit(app) {
        lines.push(Line::styled(crate::lformat!("KV-кеш: {:.0}%", "KV cache: {:.0}%", hit * 100.0), fg(p.aqua)));
    }
    lines
}

fn context_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut lines = vec![heading(tr("Контекст"), p)];
    let (used, total) = (app.chat().last_tokens, context_size(app));
    lines.push(Line::styled(format!("{} / {}", tokens(used), if total > 0 { tokens(total) } else { "—".into() }), fg(p.fg)));
    if total > 0 {
        let fraction = used as f64 / total as f64;
        lines.push(bar(max, fraction, if fraction > 0.85 { p.red } else { p.aqua }, p));
    }
    if let Some(hit) = kv_hit(app) {
        lines.push(Line::styled(crate::lformat!("KV-кеш: {:.0}%", "KV cache: {:.0}%", hit * 100.0), fg(p.aqua)));
    }
    if let Some(s) = last_stats(app) {
        let mut push = |label: &str, value: Option<String>| {
            if let Some(v) = value {
                lines.push(Line::from(vec![Span::styled(format!("{label} "), fg(p.muted)), Span::styled(v, fg(p.fg))]));
            }
        };
        push(tr("промпт:"), s.prompt_tokens.map(tokens));
        push(tr("из кеша:"), s.cached_tokens.map(tokens));
        push(tr("ответ:"), s.output_tokens.map(tokens));
        push(tr("первый токен:"), s.ttft_s.map(|v| format!("{v:.2} {}", tr("с"))));
        push(tr("чтение:"), s.prompt_per_s.map(|v| format!("{v:.0} t/s")));
        push(tr("генерация:"), s.tokens_per_s.map(|v| format!("{v:.1} t/s")));
    }
    lines
}

fn agent_overview(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut lines = vec![heading(tr("Агенты"), p)];
    let answer = app.last_answer();
    let actions = answer.map(|m| m.agent_actions.len()).unwrap_or(0);
    let subs = answer.map(|m| m.subagents.as_slice()).unwrap_or(&[]);
    let main_active = app.busy && !subs.iter().any(|s| s.status == SubStatus::Running);
    let style = if main_active { Style::default().fg(p.accent).bg(p.select).add_modifier(Modifier::BOLD) } else { fg(p.fg) };
    lines.push(Line::styled(clip(&format!("● {}", tr("Главный")), max), style));
    // The orchestrator's own context in sub-agent mode, else the chat's.
    let context = answer.filter(|m| !m.orchestrator.is_empty()).map(|m| m.orchestrator.context).unwrap_or(app.chat().last_tokens);
    let used = if context > 0 { crate::lformat!("{} ток. · ", "{} tok · ", tokens(context)) } else { String::new() };
    lines.push(Line::styled(crate::lformat!("  {}действий: {}", "  {}actions: {}", used, actions), fg(p.muted)));
    let shown = subs.len().min(6);
    for (n, sub) in subs[subs.len() - shown..].iter().enumerate() {
        let (first, second) = sub_line(sub, n + 1 == shown, p);
        let first = Line::from(first.spans.into_iter().map(|s| Span::styled(clip(&s.content, max.saturating_sub(2)), s.style)).collect::<Vec<_>>());
        lines.push(first);
        lines.push(second);
    }
    lines
}

fn changed_overview(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let files = app.last_answer().map(|m| crate::agent_changes::changed_files(&m.agent_actions)).unwrap_or_default();
    let mut lines = vec![heading(tr("Изменения"), p)];
    if files.is_empty() {
        lines.push(Line::styled(tr("нет"), fg(p.muted)));
    }
    for file in files.iter().take(4) {
        let name = std::path::Path::new(&file.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let counts = format!("+{} -{} ", file.added, file.removed);
        lines.push(Line::from(vec![Span::styled(counts.clone(), fg(p.green)), Span::styled(clip(&name, max.saturating_sub(counts.len())), fg(p.fg))]));
    }
    if files.len() > 4 {
        lines.push(Line::styled(crate::lformat!("ещё {} · вкладка 2", "{} more · tab 2", files.len() - 4), fg(p.muted)));
    }
    lines
}

fn workspace_side(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut lines = agent_overview(app, max, p);
    for part in [changed_overview(app, max, p), resource_lines(app, max, p), model_lines(app, max, p)] {
        lines.push(Line::default());
        lines.extend(part);
    }
    lines
}

fn developer_side(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut lines = resource_lines(app, max, p);
    for part in [context_lines(app, max, p), changed_overview(app, max, p)] {
        lines.push(Line::default());
        lines.extend(part);
    }
    lines
}

fn system_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let column = max.min(48);
    let mut lines = model_lines(app, column, p);
    for part in [resource_lines(app, column, p), context_lines(app, column, p)] {
        lines.push(Line::default());
        lines.extend(part);
    }
    lines.push(Line::default());
    lines.push(heading(tr("Журнал"), p));
    lines.extend(app.log.iter().map(|l| Line::styled(clip(l, max), if l.contains("] !") { fg(p.red) } else { fg(p.muted) })));
    lines
}

fn input_pane(frame: &mut Frame, app: &TuiApp, hits: &mut Hits, area: Rect, p: &Palette) {
    let focus = app.prefs.mode == Mode::Focus;
    let replying = app.busy && app.reply_chat == app.store.active;
    let button = if focus { 0 } else { 15 };
    let prompt = Rect { width: 2, height: 1, y: area.y + 1, ..area };
    frame.buffer_mut().set_string(prompt.x, prompt.y, "›", fg(p.accent).add_modifier(Modifier::BOLD));
    let field = Rect { x: area.x + 2, width: area.width.saturating_sub(2 + button), ..area };
    let focused = app.screen == Screen::Chat && app.focus == Focus::Input;
    let block = Block::default().borders(Borders::ALL).border_style(fg(if focused { p.accent } else { p.line }));
    let inner = block.inner(field);
    frame.render_widget(block, field);
    hits.push((field, Hit::Input));
    let draft = &app.chat().draft;
    let width = inner.width as usize;
    if draft.is_empty() {
        let hint = if replying {
            tr("Идёт ответ · Esc — остановить")
        } else if app.chat().agent.enabled {
            tr("Опишите задачу агенту · Enter — отправить, Shift+Enter — новая строка")
        } else {
            tr("Напишите сообщение · Enter — отправить, Shift+Enter — новая строка")
        };
        frame.buffer_mut().set_stringn(inner.x, inner.y, hint, width, fg(p.muted));
    }
    let rows = text::hard_wrap(draft, width);
    let (col, row) = text::cursor_at(draft, app.cursor.min(draft.len()), width);
    let height = inner.height as usize;
    let first = (row + 1).saturating_sub(height);
    if !draft.is_empty() {
        let lines: Vec<Line> = rows.into_iter().skip(first).take(height).map(|l| Line::styled(l, fg(p.fg))).collect();
        frame.render_widget(Paragraph::new(lines), inner);
    }
    if button > 0 {
        let rect = Rect { x: field.x + field.width + 1, width: button - 1, ..area };
        let (label, color, hit) = if replying { (format!("■ {}", tr("Стоп")), p.red, Hit::Stop) } else { (format!("» {}", tr("Отправить")), p.accent, Hit::Send) };
        let block = Block::default().borders(Borders::ALL).border_style(fg(p.line));
        let inside = block.inner(rect);
        frame.render_widget(block, rect);
        frame.buffer_mut().set_stringn(inside.x, inside.y, clip(&label, inside.width as usize), inside.width as usize, fg(color).add_modifier(Modifier::BOLD));
        hits.push((rect, hit));
    }
    let popup = app.pending.is_some() || app.confirm_delete.is_some() || app.editing.is_some();
    if focused && !popup {
        frame.set_cursor(inner.x + col as u16, inner.y + (row - first) as u16);
    }
}

fn buttons_row(frame: &mut Frame, app: &TuiApp, hits: &mut Hits, area: Rect, p: &Palette) {
    let button = Style::default().fg(p.fg).bg(p.panel);
    let mut items: Vec<(String, Style, Hit)> = vec![];
    if app.busy {
        items.push((format!(" ■ {} · Esc ", tr("Стоп")), button.fg(p.red), Hit::Stop));
    }
    if app.plan_waiting() && !app.busy {
        items.push((format!(" ► {} · Ctrl-E ", tr("Выполнить план")), button.fg(p.green), Hit::RunPlan));
    }
    items.push((format!(" + {} · Ctrl-N ", tr("Новый чат")), button, Hit::NewChat));
    items.push((format!(" ≡ {} · Tab ", tr("Чаты")), button, Hit::Chats));
    items.push((format!(" {} · F4 ", tr("Окно")), button, Hit::Window));
    let mut pen = Pen::at(area, 0);
    pen.x += 2;
    for (text, style, hit) in items {
        pen.put(frame, hits, &text, style, Some(hit));
        pen.put(frame, hits, " ", Style::default(), None);
    }
}

fn status_bar(frame: &mut Frame, app: &TuiApp, area: Rect, p: &Palette) {
    let mode = app.prefs.mode;
    let stats = last_stats(app);
    let speed = stats.as_ref().and_then(|s| s.tokens_per_s).filter(|v| v.is_finite()).unwrap_or(0.0);
    let used = app.chat().last_tokens;
    let total = context_size(app);
    let ctx = if total > 0 { format!("{}/{}", tokens(used), tokens(total)) } else { tokens(used) };
    if mode == Mode::Focus {
        let right = format!("{} · {} ctx · {speed:.0} t/s ", clip(&app.model_label(), 30), ctx);
        let room = (area.width as usize).saturating_sub(width(&right) + 2);
        let left = match &app.error {
            Some(e) => Span::styled(clip(e.lines().next().unwrap_or(""), room), fg(p.red)),
            None => Span::styled(clip(&app.status, room), fg(p.muted)),
        };
        let pad = (area.width as usize).saturating_sub(width(&left.content) + width(&right) + 1);
        frame.render_widget(Paragraph::new(Line::from(vec![Span::raw(" "), left, Span::raw(" ".repeat(pad)), Span::styled(right, fg(p.muted))])), area);
        return;
    }
    frame.buffer_mut().set_style(area, Style::default().bg(p.panel));
    let (badge, color) = if app.pending.is_some() {
        (format!("? {}", tr("ЖДЁТ ОТВЕТА")), p.orange)
    } else if app.busy {
        (format!("● {}", tr("РАБОТАЕТ")), p.green)
    } else if app.connecting {
        (format!("○ {}", tr("ЗАГРУЗКА")), p.accent)
    } else if app.model_ready() {
        (format!("■ {}", tr("ГОТОВ")), p.accent)
    } else {
        (format!("○ {}", tr("НЕТ МОДЕЛИ")), p.muted)
    };
    let badge = if mode == Mode::Developer { format!(" {badge} · {} ", tr("ОТЛАДКА")) } else { format!(" {badge} ") };
    let elapsed = match (&app.started, &stats) {
        (Some(start), _) if app.busy => start.elapsed().as_secs(),
        (_, Some(s)) => s.elapsed_s as u64,
        _ => 0,
    };
    let right = format!("{speed:.1} t/s   {ctx}   {:02}:{:02} ", elapsed / 60, elapsed % 60);
    let room = (area.width as usize).saturating_sub(width(&badge) + width(&right) + 2);
    let middle = match &app.error {
        Some(e) => Span::styled(clip(e.lines().next().unwrap_or(""), room), Style::default().fg(p.red).bg(p.panel)),
        None => Span::styled(clip(&app.status, room), Style::default().fg(p.muted).bg(p.panel)),
    };
    let pad = (area.width as usize).saturating_sub(width(&badge) + width(&middle.content) + width(&right) + 1);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(badge, Style::default().fg(color).bg(p.panel).add_modifier(Modifier::BOLD)),
            Span::raw(" "),
            middle,
            Span::raw(" ".repeat(pad)),
            Span::styled(right, Style::default().fg(p.fg).bg(p.panel)),
        ]))
        .style(Style::default().bg(p.panel)),
        area,
    );
}

fn settings(frame: &mut Frame, app: &TuiApp, hits: &mut Hits, area: Rect, p: &Palette) {
    let label_width = FIELDS.iter().map(|f| width(TuiApp::label(*f))).max().unwrap_or(10) + 2;
    let inner = Rect { x: area.x + 2, width: area.width.saturating_sub(4), ..area };
    let value_width = (inner.width as usize).saturating_sub(label_width + 2);
    let mut pen = Pen::at(inner, 0);
    pen.put(frame, hits, &tr("Настройки").to_uppercase(), fg(p.accent).add_modifier(Modifier::BOLD), None);
    let rows = inner.height.saturating_sub(4) as usize;
    let first = (app.setting + 1).saturating_sub(rows);
    for (n, field) in FIELDS.iter().enumerate().skip(first).take(rows) {
        let row = Rect { y: inner.y + 2 + (n - first) as u16, height: 1, ..inner };
        let selected = n == app.setting;
        if selected {
            frame.buffer_mut().set_style(row, Style::default().bg(p.select));
        }
        let label = TuiApp::label(*field);
        let chat_row = matches!(field, Field::Mode | Field::Project | Field::ReadOnly | Field::AutoApprove | Field::PlanFirst | Field::SubAgents | Field::SubContext | Field::SubChecks);
        let tui_row = matches!(field, Field::Layout | Field::Theme | Field::Mouse | Field::ResetView);
        let color = if chat_row { p.aqua } else if tui_row { p.orange } else { p.fg };
        let mut pen = Pen::at(row, 0);
        pen.put(frame, hits, &format!("{label}{}", " ".repeat(label_width.saturating_sub(width(label)))), fg(color), None);
        pen.put(frame, hits, &clip(&app.value(*field), value_width), fg(if selected { p.accent } else { p.fg }), None);
        hits.push((row, Hit::Setting(n)));
    }
    let hint = Rect { y: inner.y + inner.height.saturating_sub(1), height: 1, ..inner };
    frame.render_widget(
        Paragraph::new(Line::styled(
            tr("↑↓ — выбрать · ←→ — изменить · Enter или клик — переключить · голубые — этот чат, оранжевые — терминал · Esc — назад"),
            fg(p.muted),
        )),
        hint,
    );
}

fn help(frame: &mut Frame, area: Rect, p: &Palette) {
    let rows: [(&str, &str); 21] = [
        ("Enter", "отправить сообщение"),
        ("Shift+Enter", "новая строка (или Alt+Enter, Ctrl-J)"),
        ("Esc", "остановить ответ; закрыть настройки или справку"),
        ("Tab", "показать список чатов и перейти в него, обратно — к вводу"),
        ("↑↓ Enter", "в списке чатов: выбрать и открыть чат"),
        ("N, Delete", "в списке чатов: новый чат, удалить чат"),
        ("Ctrl-N", "новый чат"),
        ("PageUp PageDown, ↑↓", "прокрутить разговор"),
        ("F2", "переключить режим чата: чат или агент"),
        ("F3", "настройки: модель, генерация, агент, вид терминала"),
        ("F4", "перейти в окно loc.ai (модель останется загруженной)"),
        ("F5", "загрузить выбранную модель"),
        ("F6", "раскладка: фокус, работа, разработка"),
        ("F7, Alt+1…4", "вкладки: сессия, изменения, агенты, система"),
        ("Y / N", "ответить агенту, когда он просит разрешения"),
        ("Ctrl-E", "выполнить план агента (режим «сначала план»)"),
        ("Ctrl-W, Ctrl-U", "стереть слово, стереть всё сообщение"),
        ("Ctrl-C, Ctrl-Q", "выйти (история сохранится)"),
        ("Клик, колесо", "клик по вкладкам, кнопкам, чатам и настройкам; колесо — прокрутка"),
        ("", "чтобы выделить текст мышью, выключите «Управление мышью» в настройках"),
        ("F1", "закрыть справку"),
    ];
    let mut lines = vec![heading(tr("Клавиши"), p), Line::default()];
    lines.extend(rows.iter().map(|(keys, what)| Line::from(vec![Span::styled(format!("{:<22}", tr(keys)), fg(p.accent)), Span::styled(tr(what), fg(p.fg))])));
    lines.push(Line::default());
    lines.push(Line::styled(tr("Чаты те же, что в окне loc.ai. Окно и терминальный режим не открываются одновременно."), fg(p.muted)));
    frame.render_widget(Paragraph::new(lines), Rect { x: area.x + 2, width: area.width.saturating_sub(4), ..area });
}

/// A box over everything, with buttons on its last line.
fn question(frame: &mut Frame, hits: &mut Hits, area: Rect, title: &str, lines: Vec<Line<'static>>, buttons: &[(String, Style, Hit)], p: &Palette) {
    let height = (lines.len() as u16 + 4).min(area.height);
    let box_area = centered(area, area.width.saturating_sub(8).min(90), height);
    frame.render_widget(Clear, box_area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(fg(p.accent))
        .style(Style::default().bg(p.panel).fg(p.fg))
        .title(Span::styled(format!(" {title} "), fg(p.accent).add_modifier(Modifier::BOLD)));
    let inner = block.inner(box_area);
    frame.render_widget(block, box_area);
    let inner = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };
    frame.render_widget(Paragraph::new(lines), Rect { height: inner.height.saturating_sub(2), ..inner });
    let mut pen = Pen::at(inner, inner.height.saturating_sub(1));
    for (text, style, hit) in buttons {
        pen.put(frame, hits, text, *style, Some(*hit));
        pen.put(frame, hits, "  ", Style::default(), None);
    }
}

fn popups(frame: &mut Frame, app: &TuiApp, hits: &mut Hits, area: Rect, p: &Palette) {
    let button = |color| Style::default().fg(p.bg).bg(color).add_modifier(Modifier::BOLD);
    if let Some(pending) = &app.pending {
        let action = &pending.action;
        let width = area.width.saturating_sub(14).min(86) as usize;
        let (_, full) = crate::agent_ui::subject(action);
        let mut lines = vec![Line::styled(tr(action.label()).to_string(), fg(p.fg).add_modifier(Modifier::BOLD))];
        lines.extend(text::wrap(&full, width).into_iter().take(6).map(|l| Line::styled(l, fg(p.fg))));
        if action.tool == "edit_file" || action.tool == "create_file" {
            lines.push(Line::default());
            for (key, sign, color) in [("old_text", "-", p.red), ("new_text", "+", p.green), ("content", "+", p.green)] {
                if let Some(t) = action.arguments[key].as_str() {
                    lines.extend(t.lines().take(5).map(|l| Line::styled(clip(&format!("{sign} {l}"), width), fg(color))));
                }
            }
        }
        let buttons = [(format!(" Y {} ", tr("Разрешить")), button(p.green), Hit::Allow), (format!(" N {} ", tr("Запретить")), button(p.red), Hit::Deny)];
        question(frame, hits, area, tr("Агент просит разрешения"), lines, &buttons, p);
    } else if let Some(id) = app.confirm_delete {
        let title = app.store.chats.iter().find(|c| c.id == id).map(|c| c.title.clone()).unwrap_or_default();
        let lines = vec![Line::styled(clip(&title, 70), fg(p.fg)), Line::styled(tr("Он попадёт в корзину окна loc.ai."), fg(p.muted))];
        let buttons = [(format!(" Y {} ", tr("Удалить")), button(p.red), Hit::DeleteYes), (format!(" {} ", tr("Отмена")), button(p.muted), Hit::DeleteNo)];
        question(frame, hits, area, tr("Удалить чат?"), lines, &buttons, p);
    } else if let Some(editing) = &app.editing {
        let box_area = centered(area, area.width.saturating_sub(8).min(90), 9);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(fg(p.accent))
            .style(Style::default().bg(p.panel).fg(p.fg))
            .title(Span::styled(format!(" {} ", TuiApp::label(editing.field)), fg(p.accent)));
        let inner = block.inner(box_area);
        frame.render_widget(Clear, box_area);
        frame.render_widget(block, box_area);
        let w = inner.width as usize;
        let rows = text::hard_wrap(&editing.text, w);
        let (col, row) = text::cursor_at(&editing.text, editing.cursor, w);
        let visible = inner.height.saturating_sub(2) as usize;
        let first = (row + 1).saturating_sub(visible);
        let mut lines: Vec<Line> = rows.iter().skip(first).take(visible).map(|r| Line::from(r.clone())).collect();
        while lines.len() < visible {
            lines.push(Line::default());
        }
        lines.push(Line::default());
        lines.push(Line::styled(tr("Enter — сохранить, Esc — отмена"), fg(p.muted)));
        frame.render_widget(Paragraph::new(lines), inner);
        frame.set_cursor(inner.x + col as u16, inner.y + (row - first) as u16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::app::tests::{app, key};
    use crate::tui::look::Theme;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend};

    fn screen(app: &mut TuiApp, w: u16, h: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..h).map(|y| (0..w).map(|x| buffer.get(x, y).symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    fn click(app: &mut TuiApp, hit: Hit) {
        let (rect, _) = *app.hits.iter().find(|(_, h)| *h == hit).unwrap_or_else(|| panic!("{hit:?} is not on screen"));
        app.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: rect.x, row: rect.y, modifiers: KeyModifiers::NONE });
    }

    #[test]
    fn the_workspace_shows_the_header_tabs_chat_side_panel_and_status() {
        let mut app = app();
        app.chat_mut().title = "Первый чат".into();
        app.chat_mut().messages.push(crate::model::Message::new("user", "Как дела?".into()));
        app.chat_mut().draft = "черновик".into();
        let shown = screen(&mut app, 110, 30);
        for part in ["loc.ai", "Первый чат", "1 Сессия", "4 Система", "Работа", "› Как дела?", "черновик", "АГЕНТЫ", "РЕСУРСЫ", "МОДЕЛЬ", "Qwen4 Heretic", "НЕТ МОДЕЛИ", "Gruvbox", "Отправить", "Чаты · Tab"] {
            assert!(shown.contains(part), "{part} is missing:\n{shown}");
        }
    }

    #[test]
    fn focus_and_developer_layouts_differ() {
        let mut app = app();
        app.chat_mut().messages.push(crate::model::Message::new("user", "Как дела?".into()));
        app.key(key(KeyCode::F(6)));
        app.key(key(KeyCode::F(6)));
        assert_eq!(app.prefs.mode, Mode::Focus);
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("› Как дела?") && !shown.contains("АГЕНТЫ") && !shown.contains("1 Сессия"), "{shown}");
        app.key(key(KeyCode::F(6)));
        app.key(key(KeyCode::F(6)));
        assert_eq!(app.prefs.mode, Mode::Developer);
        app.note("Tool completed");
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("ЖУРНАЛ") && shown.contains("Tool completed") && shown.contains("КОНТЕКСТ") && shown.contains("ОТЛАДКА"), "{shown}");
    }

    #[test]
    fn the_tabs_show_changes_agents_and_the_system() {
        let mut app = app();
        let mut answer = crate::model::Message::new("assistant", "готово".into());
        answer.agent_actions.push(crate::agent_tools::Action {
            id: 1, tool: "edit_file".into(), arguments: serde_json::json!({"path":"src/main.rs"}), project: String::new(),
            state: crate::agent_tools::State::Done, result: String::new(), before: Some("a\nb\n".into()), after: Some("a\nc\n".into()), image: None,
        });
        let mut sub = crate::model::SubAgent { step: 1, steps: 2, attempt: 1, goal: "Найти функцию".into(), max_turns: 10, turn: 4, status: SubStatus::Done, ..Default::default() };
        sub.tokens.add(Some(6200), Some(5000), Some(310));
        answer.subagents.push(sub);
        answer.orchestrator.add(Some(12400), None, Some(90));
        app.chat_mut().messages.push(answer);
        app.key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::ALT));
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("src/main.rs") && shown.contains("- b") && shown.contains("+ c"), "{shown}");
        app.key(KeyEvent::new(KeyCode::Char('3'), KeyModifiers::ALT));
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("Шаг 1 из 2") && shown.contains("Найти функцию"), "{shown}");
        assert!(shown.contains("контекст 6.2k") && shown.contains("(кеш 81%)") && shown.contains("контекст 12.4k"), "{shown}");
        assert!(shown.contains("6.2k ток. · 4/10") && shown.contains("12.4k ток."), "the side panel: {shown}");
        app.key(KeyEvent::new(KeyCode::Char('4'), KeyModifiers::ALT));
        assert!(screen(&mut app, 110, 30).contains("ЖУРНАЛ"));
    }

    #[test]
    fn clicks_reach_what_is_drawn() {
        let mut app = app();
        screen(&mut app, 110, 30);
        click(&mut app, Hit::Tab(Tab::Agents));
        assert_eq!(app.tab, Tab::Agents);
        screen(&mut app, 110, 30);
        click(&mut app, Hit::Mode(Mode::Developer));
        assert_eq!(app.prefs.mode, Mode::Developer);
        screen(&mut app, 110, 30);
        click(&mut app, Hit::Theme);
        assert_eq!(app.prefs.theme, Theme::ALL[1]);
        screen(&mut app, 110, 30);
        click(&mut app, Hit::Chats);
        assert_eq!(app.focus, Focus::Chats);
        screen(&mut app, 110, 30);
        click(&mut app, Hit::NewChat);
        assert_eq!(app.store.chats.len(), 2);
        screen(&mut app, 110, 30);
        click(&mut app, Hit::Settings);
        assert_eq!(app.screen, Screen::Settings);
        screen(&mut app, 110, 30);
        click(&mut app, Hit::Setting(FIELDS.iter().position(|f| *f == Field::SubAgents).unwrap()));
        click(&mut app, Hit::Setting(FIELDS.iter().position(|f| *f == Field::SubAgents).unwrap()));
        assert!(app.chat().agent.subagents, "the first click picks the row, the second toggles it");
    }

    #[test]
    fn its_own_console_window_gets_buttons_in_the_header() {
        let mut app = app();
        assert!(!screen(&mut app, 110, 30).contains("×"), "not in someone else's terminal");
        app.own_window = true;
        for mode in [Mode::Workspace, Mode::Focus, Mode::Developer] {
            app.prefs.mode = mode;
            let shown = screen(&mut app, 110, 30);
            let first = shown.lines().next().unwrap();
            assert!(first.ends_with("  ─    □    ×  ") && first.contains("loc.ai"), "{mode:?}: {first}");
        }
        click(&mut app, Hit::Minimize);
        assert_eq!(app.window_action, Some(crate::tui::app::WindowAction::Minimize));
        // A click on the header's free space drags; its buttons stay buttons.
        screen(&mut app, 110, 30);
        app.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: 40, row: 0, modifiers: KeyModifiers::NONE });
        assert_eq!(app.window_action, Some(crate::tui::app::WindowAction::Drag));
        // Its edges resize it; the last cell of the header is still ×.
        use crate::tui::app::{Edge, WindowAction};
        for (column, row, edge) in [(0, 10, Edge::Left), (109, 10, Edge::Right), (50, 29, Edge::Bottom), (109, 29, Edge::BottomRight), (0, 29, Edge::BottomLeft)] {
            app.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column, row, modifiers: KeyModifiers::NONE });
            assert_eq!(app.window_action.take(), Some(WindowAction::Resize(edge)), "{column},{row}");
        }
        app.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: 109, row: 0, modifiers: KeyModifiers::NONE });
        assert!(app.quit);
    }

    #[test]
    fn a_long_chat_scrolls_from_its_end() {
        let mut app = app();
        for n in 0..40 {
            app.chat_mut().messages.push(crate::model::Message::new("user", format!("сообщение {n}")));
        }
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("сообщение 39") && !shown.contains("сообщение 0 "), "the newest is in view");
        app.key(key(KeyCode::PageUp));
        let shown = screen(&mut app, 110, 30);
        assert!(!shown.contains("сообщение 39"), "{shown}");
        app.scroll = 10_000;
        screen(&mut app, 110, 30);
        assert!(app.scroll < 200, "scrolling stops at the top");
    }

    #[test]
    fn settings_help_and_the_agent_question_are_drawn() {
        let mut app = app();
        app.key(key(KeyCode::F(3)));
        let shown = screen(&mut app, 110, 34);
        assert!(shown.contains("Температура") && shown.contains("Тема терминала") && shown.contains("Управление мышью"), "{shown}");
        app.key(key(KeyCode::F(1)));
        assert!(screen(&mut app, 110, 34).contains("Ctrl-E"));
        app.key(key(KeyCode::Esc));
        let (decision, answer) = std::sync::mpsc::channel();
        app.busy = true;
        app.pending = Some(crate::agent::Pending {
            request: 0,
            action: crate::agent_tools::Action {
                id: 1, tool: "run_command".into(), arguments: serde_json::json!({"command":"cargo test --offline"}), project: String::new(),
                state: crate::agent_tools::State::Waiting, result: String::new(), before: None, after: None, image: None,
            },
            decision,
        });
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("Агент просит разрешения") && shown.contains("cargo test --offline") && shown.contains("Y Разрешить"), "{shown}");
        click(&mut app, Hit::Deny);
        assert_eq!(answer.recv().unwrap(), false);
        for theme in Theme::ALL {
            app.prefs.theme = theme;
            screen(&mut app, 110, 30);
        }
        assert!(screen(&mut app, 30, 8).contains("маленькое"), "a tiny terminal gets a note, not a panic");
        screen(&mut app, 40, 12);
    }
}
