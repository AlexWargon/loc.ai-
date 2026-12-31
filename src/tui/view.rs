//! Drawing the text-mode interface from `TuiApp`. Three layouts (focus,
//! workspace, developer) share the header, the input, the buttons and the
//! status bar; settings, help and the agent's questions draw over them.
//! Every clickable part is recorded in `app.hits` for the mouse.

use super::anim;
use super::app::{FIELDS, Field, Focus, Hit, Screen, TuiApp, git_branch};
use super::look::{Mode, Palette, Tab};
use super::text::{self, clip, project_name, width};
use crate::i18n::tr;
use crate::model::{Message, SubStatus};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

type Hits = Vec<(Rect, Hit)>;

fn fg(color: Color) -> Style {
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
fn bar(w: usize, fraction: f64, color: Color, p: &Palette) -> Line<'static> {
    let filled = ((fraction.clamp(0.0, 1.0) * w as f64).round() as usize).min(w);
    Line::from(vec![Span::styled("█".repeat(filled), fg(color)), Span::styled("█".repeat(w - filled), fg(p.select))])
}

/// How alarming a share of something limited is.
fn level(fraction: f64, calm: Color, p: &Palette) -> Color {
    if fraction > 0.92 { p.red } else if fraction > 0.8 { p.orange } else { calm }
}

/// A heading with a rule after it, over a part of a panel.
fn section(text: &str, max: usize, p: &Palette) -> Line<'static> {
    let name = format!("{} ", text.to_uppercase());
    let rule = "─".repeat(max.saturating_sub(width(&name)));
    Line::from(vec![Span::styled(name, fg(p.accent).add_modifier(Modifier::BOLD)), Span::styled(rule, fg(p.line))])
}

/// A dim label on the left, its value on the right.
fn pair(label: &str, value: String, max: usize, style: Style, p: &Palette) -> Line<'static> {
    let label = clip(label, max.saturating_sub(width(&value) + 1));
    let free = max.saturating_sub(width(&label) + width(&value));
    Line::from(vec![Span::styled(label, fg(p.muted)), Span::raw(" ".repeat(free)), Span::styled(value, style)])
}

/// Where `area` is in something longer: a mark along its right edge.
fn scroll_mark(frame: &mut Frame, x: u16, area: Rect, total: usize, start: usize, p: &Palette) {
    let height = area.height as usize;
    if height == 0 || total <= height {
        return;
    }
    let size = (height * height / total).clamp(1, height);
    let top = (start * (height - size)).div_ceil(total - height).min(height - size);
    for n in top..top + size {
        frame.buffer_mut().set_string(x, area.y + n as u16, "▐", fg(p.line));
    }
}

/// `lines` in `area`, scrolled up from the end by `scroll` (kept in range),
/// with the scroll mark right of them.
fn scrolled(frame: &mut Frame, area: Rect, lines: Vec<Line<'static>>, scroll: &mut usize, mark: u16, p: &Palette) {
    let height = area.height as usize;
    *scroll = (*scroll).min(lines.len().saturating_sub(height));
    let end = lines.len() - *scroll;
    let start = end.saturating_sub(height);
    scroll_mark(frame, mark, area, lines.len(), start, p);
    frame.render_widget(Paragraph::new(lines[start..end].to_vec()), area);
}

/// The columns of the input's text: the box without its margins, borders
/// and prompt, and without the send button where there is one.
fn input_width(area: u16, focus: bool) -> u16 {
    area.saturating_sub(7 + if focus { 0 } else { SEND_WIDTH })
}
/// The send button with the gap before it.
const SEND_WIDTH: u16 = 15;

pub(crate) fn draw(frame: &mut Frame, app: &mut TuiApp) {
    app.hits.clear();
    let p = app.palette();
    let area = frame.size();
    frame.render_widget(Block::default().style(Style::default().bg(p.bg).fg(p.fg)), area);
    if area.width < 40 || area.height < 12 {
        frame.render_widget(Paragraph::new(tr("The terminal window is too small for loc.ai")).wrap(Wrap { trim: true }), area);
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
    let box_width = input_width(area.width, focus) as usize;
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
    let title = if chat.title.trim().is_empty() { tr("New chat").to_string() } else { chat.title.clone() };
    // The layouts, on the right of the tabs row (the title row in focus).
    let mut modes = vec![];
    for (n, m) in Mode::ALL.iter().enumerate() {
        if n > 0 {
            modes.push(("│".to_string(), fg(p.line), None));
        }
        let style = if *m == mode { fg(p.accent).add_modifier(Modifier::BOLD) } else { fg(p.muted) };
        modes.push((format!(" {} ", m.label()), style, Some(Hit::Mode(*m))));
    }
    let rule = "─".repeat(area.width as usize);
    // The first row is a bar, like the status at the bottom.
    frame.buffer_mut().set_style(Rect { height: 1, ..area }, Style::default().bg(p.panel));
    // A newer build is ready: a button, on the left of the layouts.
    let update = app.new_build.map(|_| (format!(" ↑ {} ", tr("Update")), Style::default().fg(p.ink()).bg(p.accent), Some(Hit::Update)));
    if let Some(button) = update.as_ref().filter(|_| mode == Mode::Focus) {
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
    area.x += 1;
    area.width = area.width.saturating_sub(if app.own_window { 1 } else { 2 });
    let mut pen = Pen::at(area, 0);
    pen.put(frame, hits, "♦ loc.ai", fg(p.accent).add_modifier(Modifier::BOLD), Some(Hit::Help));
    pen.put(frame, hits, "  ", Style::default(), None);
    if mode == Mode::Focus {
        let left = right_aligned(frame, hits, area, 0, &modes);
        pen.end = left.saturating_sub(1);
        let room = pen.end.saturating_sub(pen.x) as usize;
        pen.put(frame, hits, &clip(&title, room), fg(p.fg), None);
        return;
    }
    let (dot, word, color) = if app.model_ready() {
        ("●", tr("model ready"), p.green)
    } else if app.connecting {
        (anim::pulse(clock(app)), tr("loading…"), p.accent)
    } else {
        ("○", tr("model not loaded · F5"), p.muted)
    };
    let mut items = vec![];
    if let Some(button) = update {
        items.push(button);
        items.push(("  ".to_string(), fg(p.line), None));
    }
    items.push((format!("{dot} {word}"), fg(color), Some(Hit::Model)));
    let left = right_aligned(frame, hits, area, 0, &items);
    pen.end = left.saturating_sub(2);
    let room = pen.end.saturating_sub(pen.x) as usize;
    pen.put(frame, hits, &clip(&title, room), fg(p.fg).add_modifier(Modifier::BOLD), None);
    // The project and its branch.
    let area = Rect { x: full.x + 1, width: full.width.saturating_sub(2), ..full };
    let right = right_aligned(
        frame,
        hits,
        area,
        1,
        &[
            (format!(" {} ▼ ", app.theme_label()), fg(p.fg).bg(p.panel), Some(Hit::Theme)),
            ("   ".into(), Style::default(), None),
            ("F3 ".into(), fg(p.accent), Some(Hit::Settings)),
            (tr("settings").into(), fg(p.muted), Some(Hit::Settings)),
            ("   ".into(), Style::default(), None),
            ("F1 ".into(), fg(p.accent), Some(Hit::Help)),
            (tr("help").into(), fg(p.muted), Some(Hit::Help)),
        ],
    );
    let mut pen = Pen::at(area, 1);
    pen.end = right.saturating_sub(2).max(pen.x);
    let room = pen.end.saturating_sub(pen.x) as usize;
    let (project, branch) = &app.branch;
    if project.is_empty() {
        pen.put(frame, hits, &clip(tr("no project folder"), room), fg(p.muted), None);
    } else {
        pen.put(frame, hits, &clip(&project_name(project), room), fg(p.aqua), None);
        if !branch.is_empty() {
            pen.put(frame, hits, &format!(" · {branch}"), fg(p.muted), None);
        }
    }
    // The tabs and the layouts.
    frame.buffer_mut().set_string(full.x, full.y + 3, rule, fg(p.line));
    let mut pen = Pen::at(area, 2);
    for (n, tab) in Tab::ALL.iter().enumerate() {
        let selected = *tab == app.tab && app.screen == Screen::Chat;
        let style = if selected { fg(p.accent).bg(p.select).add_modifier(Modifier::BOLD) } else { fg(p.muted) };
        pen.put(frame, hits, &format!(" {} {} ", n + 1, tab.label()), style, Some(Hit::Tab(*tab)));
        pen.put(frame, hits, " ", Style::default(), None);
    }
    // Where both do not fit, the tabs stay and F6 still changes the layout.
    let total: usize = modes.iter().map(|(t, ..)| width(t)).sum();
    if pen.x as usize + total <= (area.x + area.width) as usize {
        right_aligned(frame, hits, area, 2, &modes);
    }
}

/// The latest answer with something of `has`, newest first.
fn latest<'a>(app: &'a TuiApp, has: impl Fn(&Message) -> bool) -> Option<&'a Message> {
    app.chat().messages.iter().rev().filter(|m| m.role == "assistant").find(|m| has(m))
}

/// The side panel with its border.
const SIDE_WIDTH: u16 = 34;
/// Longer lines are hard to read: the chat keeps to this on a wide screen.
const CHAT_WIDTH: u16 = 120;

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
            let [main, side] = Layout::horizontal([Constraint::Min(40), Constraint::Length(SIDE_WIDTH)]).areas(area);
            (main, Some(side), None)
        }
        Mode::Workspace => (area, None, None),
        Mode::Developer => {
            let rows = if area.height >= 18 { 7 } else { 0 };
            let [top, log] = Layout::vertical([Constraint::Min(5), Constraint::Length(rows)]).areas(area);
            if wide {
                let [main, side] = Layout::horizontal([Constraint::Min(40), Constraint::Length(SIDE_WIDTH)]).areas(top);
                (main, Some(side), (rows > 0).then_some(log))
            } else {
                (top, None, (rows > 0).then_some(log))
            }
        }
    };
    let mut inner = Rect { x: main.x + 1, width: main.width.saturating_sub(3), ..main };
    if app.tab == Tab::Session && inner.width > CHAT_WIDTH {
        if mode == Mode::Focus {
            inner.x += (inner.width - CHAT_WIDTH) / 2;
        }
        inner.width = CHAT_WIDTH;
    }
    let lines = match app.tab {
        Tab::Session if app.chat().messages.is_empty() => welcome(inner, p),
        Tab::Session => session_lines(app, inner.width as usize, p),
        Tab::Changes => changes_lines(app, inner.width as usize, p),
        Tab::Agents => agents_lines(app, inner.width as usize, p),
        Tab::System => system_lines(app, inner.width as usize, p),
    };
    scrolled(frame, inner, lines, &mut app.scroll, main.x + main.width.saturating_sub(1), p);
    if let Some(side) = side {
        let block = Block::default().borders(Borders::LEFT).border_style(fg(p.line));
        let inside = block.inner(side);
        frame.render_widget(block, side);
        let inside = Rect { x: inside.x + 1, width: inside.width.saturating_sub(2), ..inside };
        let lines = if mode == Mode::Developer { developer_side(app, inside.width as usize, p) } else { workspace_side(app, inside.width as usize, p) };
        frame.render_widget(Paragraph::new(lines), inside);
    }
    if let Some(log) = log {
        let block = Block::default().borders(Borders::TOP).border_style(fg(p.line)).title(Span::styled(format!(" {} ", tr("Log").to_uppercase()), fg(p.accent).add_modifier(Modifier::BOLD)));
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
    let top = Rect { x: inside.x + 1, width: inside.width.saturating_sub(2), ..inside };
    let mut pen = Pen::at(top, 0);
    pen.put(frame, hits, &tr("Chats").to_uppercase(), fg(p.accent).add_modifier(Modifier::BOLD), None);
    right_aligned(frame, hits, top, 0, &[(format!("+ {}", tr("new")), fg(p.aqua), Some(Hit::NewChat))]);
    let rows = inside.height.saturating_sub(1) as usize;
    let first = (app.selected + 1).saturating_sub(rows);
    for (n, chat) in app.store.chats.iter().enumerate().skip(first).take(rows) {
        let row = Rect { x: inside.x, y: inside.y + 1 + (n - first) as u16, width: inside.width, height: 1 };
        let title = if chat.title.trim().is_empty() { tr("New chat").to_string() } else { chat.title.clone() };
        let mark = if app.busy && chat.id == app.reply_chat { "● " } else if chat.agent.enabled { "» " } else { "  " };
        let mut style = if chat.id == app.store.active { fg(p.fg).add_modifier(Modifier::BOLD) } else { fg(p.muted) };
        if n == app.selected {
            style = style.bg(p.select).fg(p.fg);
            frame.buffer_mut().set_style(row, Style::default().bg(p.select));
        }
        let mut pen = Pen::at(row, 0);
        // The open chat has a bar at its edge, wherever the selection is.
        pen.put(frame, hits, if chat.id == app.store.active { "▌" } else { " " }, fg(p.accent), None);
        pen.put(frame, hits, mark, fg(p.aqua), None);
        pen.put(frame, hits, &clip(&title, (row.width as usize).saturating_sub(4)), style, None);
        hits.push((row, Hit::Chat(n)));
    }
}

/// What the moving marks go by: the time since the answer began, or since
/// the start while there is none (a model is loading).
fn clock(app: &TuiApp) -> anim::Clock {
    let from = app.started.filter(|_| app.busy).unwrap_or(app.opened);
    anim::Clock { ms: from.elapsed().as_millis(), braille: app.braille }
}

/// An empty chat: what to do and the main keys, in the middle of `area`.
fn welcome(area: Rect, p: &Palette) -> Vec<Line<'static>> {
    let keys = [
        ("F2", "switch the chat's mode: chat or agent"),
        ("F3", "settings: model, generation, agent, terminal look"),
        ("F5", "load the chosen model"),
        ("F6", "layout: focus, workspace, developer"),
        ("Tab", "chat list"),
        ("F1", "all keys"),
    ];
    let room = area.width as usize;
    let block = keys.iter().map(|(_, what)| width(tr(what)) + 6).max().unwrap_or(0).min(room);
    let pad = |w: usize| Span::raw(" ".repeat(room.saturating_sub(w) / 2));
    let title = "♦ loc.ai";
    let start = clip(tr("Shall we start? Write a message below and press Enter."), room);
    let mut lines = vec![
        Line::from(vec![pad(width(title)), Span::styled(title, fg(p.accent).add_modifier(Modifier::BOLD))]),
        Line::default(),
        Line::from(vec![pad(width(&start)), Span::styled(start, fg(p.fg))]),
        Line::default(),
    ];
    lines.extend(keys.iter().map(|(key, what)| Line::from(vec![pad(block), Span::styled(format!("{key:<6}"), fg(p.accent)), Span::styled(clip(tr(what), block.saturating_sub(6)), fg(p.muted))])));
    lines.truncate(area.height as usize);
    let above = (area.height as usize - lines.len()) / 2;
    let mut all = vec![Line::default(); above];
    all.extend(lines);
    all
}

fn session_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let chat = app.chat();
    let fresh = |id: u64| app.seen.get(&id).is_some_and(|t| t.elapsed() < anim::SETTLE);
    let look = text::Look { max, p, live: app.busy && chat.id == app.reply_chat, detailed: app.prefs.mode == Mode::Developer, clock: clock(app), fresh: &fresh };
    let mut lines = text::transcript(chat, &look);
    if app.plan_waiting() && !app.busy {
        lines.push(Line::default());
        lines.push(Line::styled(tr("Ctrl-E — carry out this plan, or write what to change in it"), fg(p.accent).add_modifier(Modifier::BOLD)));
    }
    lines
}

fn changes_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let Some(answer) = latest(app, |m| !crate::agent_changes::changed_files(&m.agent_actions).is_empty()) else {
        return vec![Line::styled(tr("The agent has not changed anything in this chat yet."), fg(p.muted))];
    };
    let files = crate::agent_changes::changed_files(&answer.agent_actions);
    let mut lines = vec![Line::styled(
        crate::lformat!("The latest answer with edits changed {} files", files.len()),
        fg(p.muted),
    )];
    for file in &files {
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::styled(format!("■ {}  ", file.path), fg(p.fg).add_modifier(Modifier::BOLD)),
            Span::styled(format!("+{}", file.added), fg(p.green)),
            Span::raw(" "),
            Span::styled(format!("-{}", file.removed), fg(p.red)),
            Span::styled(if file.before.is_none() { format!("  {}", tr("new")) } else { String::new() }, fg(p.aqua)),
        ]));
        lines.extend(text::diff_lines(file, max, p));
    }
    lines
}

fn sub_line(sub: &crate::model::SubAgent, last: bool, moving: Option<anim::Clock>, p: &Palette) -> (Line<'static>, Line<'static>) {
    let (word, color) = text::sub_status(sub.status, p);
    let goal = if sub.goal.is_empty() { crate::lformat!("step {}", sub.step) } else { sub.goal.clone() };
    let first = Line::from(vec![Span::styled(if last { "└ " } else { "├ " }, fg(p.line)), Span::styled(goal, fg(if sub.status == SubStatus::Running { p.accent } else { p.fg }))]);
    let tokens_used = if sub.tokens.is_empty() { String::new() } else { crate::lformat!("{} tok · ", tokens(sub.tokens.context)) };
    let second = Line::from(vec![
        Span::styled(if last { "  " } else { "│ " }, fg(p.line)),
        Span::styled(format!("{tokens_used}{}/{} · ", sub.turn, sub.max_turns), fg(p.muted)),
        Span::styled(moving.filter(|_| sub.status == SubStatus::Running).map(|t| format!("{} {word}", anim::gem(t))).unwrap_or_else(|| word.to_string()), fg(color)),
    ]);
    (first, second)
}

fn agents_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let Some(answer) = latest(app, |m| !m.subagents.is_empty()) else {
        return vec![
            Line::styled(tr("No sub-agents ran in this chat."), fg(p.muted)),
            Line::styled(tr("Turn them on with «Agent: sub-agents» in the settings (F3): the task is split into steps, each done by its own agent with a clean context."), fg(p.muted)),
        ];
    };
    let mut lines = vec![Line::styled(format!("● {}", tr("Main agent")), fg(p.accent).add_modifier(Modifier::BOLD))];
    if !answer.orchestrator.is_empty() {
        lines.push(usage_line(&answer.orchestrator, "  ", p));
    }
    let count = answer.subagents.len();
    for (n, sub) in answer.subagents.iter().enumerate() {
        let (word, color) = text::sub_status(sub.status, p);
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::styled(crate::lformat!("{} Step {} of {} · attempt {} · ", if n + 1 == count { "└" } else { "├" }, sub.step, sub.steps, sub.attempt), fg(p.fg)),
            Span::styled(word.to_string(), fg(color)),
            Span::styled(crate::lformat!(" · turn {}/{}", sub.turn, sub.max_turns), fg(p.muted)),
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
    let cache = t.cache_hit().map(|h| crate::lformat!(" (cache {}%)", format!("{:.0}", h * 100.0))).unwrap_or_default();
    Line::from(vec![
        Span::raw(pad.to_string()),
        Span::styled(crate::lformat!("context {}", tokens(t.context)), fg(p.aqua)),
        Span::styled(
            crate::lformat!(" · read {}{} · wrote {} · requests {}", tokens(t.input), cache, tokens(t.output), t.requests),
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
    let mut lines = vec![section(tr("Resources"), max, p)];
    for (name, used, total) in [("VRAM", r.vram_used, r.vram_total), ("RAM", r.ram_used, r.ram_total)] {
        match (used, total) {
            (Some(used), Some(total)) if total > 0.0 => {
                let fraction = used / total;
                lines.push(pair(name, format!("{used:.1} / {total:.0} {}", tr("GB")), max, fg(p.fg), p));
                lines.push(bar(max, fraction, level(fraction, p.green, p), p));
            }
            _ => lines.push(pair(name, "—".into(), max, fg(p.muted), p)),
        }
    }
    lines.push(Line::styled(
        if r.engine_busy { tr("Engine: busy") } else { tr("Engine: idle") }.to_string(),
        fg(if r.engine_busy { p.accent } else { p.muted }),
    ));
    lines
}

fn model_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut lines = vec![section(tr("Model"), max, p)];
    for line in text::wrap(&app.model_label(), max).into_iter().take(2) {
        lines.push(Line::styled(line, fg(p.fg)));
    }
    let (dot, state, color) = if app.model_ready() { ("●", tr("loaded"), p.green) } else if app.connecting { (anim::pulse(clock(app)), tr("loading…"), p.accent) } else { ("○", tr("not loaded"), p.muted) };
    lines.push(Line::styled(format!("{dot} {state}"), fg(color)));
    if let Some(choice) = &app.active_model {
        lines.push(pair(&format!("{:?}", choice.backend), format!("{} {}", tr("context"), tokens(context_size(app))), max, fg(p.fg), p));
    }
    if let Some(hit) = kv_hit(app) {
        lines.push(Line::styled(crate::lformat!("KV cache: {:.0}%", hit * 100.0), fg(p.aqua)));
    }
    lines
}

fn context_lines(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut lines = vec![section(tr("Context"), max, p)];
    let (used, total) = (app.chat().last_tokens, context_size(app));
    let fraction = if total > 0 { used as f64 / total as f64 } else { 0.0 };
    lines.push(pair(&format!("{} / {}", tokens(used), if total > 0 { tokens(total) } else { "—".into() }), if total > 0 { format!("{:.0}%", fraction * 100.0) } else { String::new() }, max, fg(p.fg), p));
    if total > 0 {
        lines.push(bar(max, fraction, level(fraction, p.aqua, p), p));
    }
    if let Some(hit) = kv_hit(app) {
        lines.push(Line::styled(crate::lformat!("KV cache: {:.0}%", hit * 100.0), fg(p.aqua)));
    }
    if let Some(s) = last_stats(app) {
        let mut push = |label: &str, value: Option<String>| {
            if let Some(v) = value {
                lines.push(pair(label, v, max, fg(p.fg), p));
            }
        };
        push(tr("prompt:"), s.prompt_tokens.map(tokens));
        push(tr("from cache:"), s.cached_tokens.map(tokens));
        push(tr("answer:"), s.output_tokens.map(tokens));
        push(tr("first token:"), s.ttft_s.map(|v| format!("{v:.2} {}", tr("s"))));
        push(tr("reading:"), s.prompt_per_s.map(|v| format!("{v:.0} t/s")));
        push(tr("generation:"), s.tokens_per_s.map(|v| format!("{v:.1} t/s")));
    }
    lines
}

fn agent_overview(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut lines = vec![section(tr("Agents"), max, p)];
    let answer = app.last_answer();
    let actions = answer.map(|m| m.agent_actions.len()).unwrap_or(0);
    let subs = answer.map(|m| m.subagents.as_slice()).unwrap_or(&[]);
    let main_active = app.busy && !subs.iter().any(|s| s.status == SubStatus::Running);
    let style = if main_active { Style::default().fg(p.accent).bg(p.select).add_modifier(Modifier::BOLD) } else { fg(p.fg) };
    lines.push(Line::styled(clip(&format!("{} {}", if main_active { anim::activity(answer, clock(app)) } else { "●" }, tr("Main")), max), style));
    // The orchestrator's own context in sub-agent mode, else the chat's.
    let context = answer.filter(|m| !m.orchestrator.is_empty()).map(|m| m.orchestrator.context).unwrap_or(app.chat().last_tokens);
    let used = if context > 0 { crate::lformat!("{} tok · ", tokens(context)) } else { String::new() };
    lines.push(Line::styled(crate::lformat!("  {}actions: {}", used, actions), fg(p.muted)));
    let shown = subs.len().min(6);
    for (n, sub) in subs[subs.len() - shown..].iter().enumerate() {
        let (first, second) = sub_line(sub, n + 1 == shown, app.busy.then(|| clock(app)), p);
        let first = Line::from(first.spans.into_iter().map(|s| Span::styled(clip(&s.content, max.saturating_sub(2)), s.style)).collect::<Vec<_>>());
        lines.push(first);
        lines.push(second);
    }
    lines
}

fn changed_overview(app: &TuiApp, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let files = app.last_answer().map(|m| crate::agent_changes::changed_files(&m.agent_actions)).unwrap_or_default();
    let mut lines = vec![section(tr("Changes"), max, p)];
    if files.is_empty() {
        lines.push(Line::styled(tr("none"), fg(p.muted)));
    }
    for file in files.iter().take(4) {
        let name = std::path::Path::new(&file.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (added, removed) = (format!("+{}", file.added), format!(" -{}", file.removed));
        let name = clip(&name, max.saturating_sub(added.len() + removed.len() + 1));
        let free = max.saturating_sub(width(&name) + added.len() + removed.len());
        lines.push(Line::from(vec![Span::styled(name, fg(p.fg)), Span::raw(" ".repeat(free)), Span::styled(added, fg(p.green)), Span::styled(removed, fg(p.red))]));
    }
    if files.len() > 4 {
        lines.push(Line::styled(crate::lformat!("{} more · tab 2", files.len() - 4), fg(p.muted)));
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
    lines.push(section(tr("Log"), column, p));
    lines.extend(app.log.iter().map(|l| Line::styled(clip(l, max), if l.contains("] !") { fg(p.red) } else { fg(p.muted) })));
    lines
}

fn input_pane(frame: &mut Frame, app: &TuiApp, hits: &mut Hits, area: Rect, p: &Palette) {
    let focus = app.prefs.mode == Mode::Focus;
    let replying = app.busy && app.reply_chat == app.store.active;
    let button = if focus { 0 } else { SEND_WIDTH };
    let field = Rect { x: area.x + 1, width: area.width.saturating_sub(2 + button), ..area };
    let focused = app.screen == Screen::Chat && app.focus == Focus::Input;
    let block = Block::default().borders(Borders::ALL).border_style(fg(if focused { p.accent } else { p.line }));
    let inner = block.inner(field);
    frame.render_widget(block, field);
    hits.push((field, Hit::Input));
    // The chat's mode is on the box: it says what a message will start.
    let agent = app.chat().agent.enabled;
    let mut pen = Pen { x: field.x + 2, y: field.y, end: field.x + field.width.saturating_sub(2) };
    pen.put(frame, hits, &format!(" {} ", if agent { tr("agent") } else { tr("chat") }), fg(if agent { p.orange } else { p.aqua }).add_modifier(Modifier::BOLD), Some(Hit::AgentMode));
    pen.put(frame, hits, "F2 ", fg(p.muted), Some(Hit::AgentMode));
    frame.buffer_mut().set_string(inner.x, inner.y, "›", fg(if focused { p.accent } else { p.muted }).add_modifier(Modifier::BOLD));
    let inner = Rect { x: inner.x + 2, width: input_width(area.width, focus), ..inner };
    let draft = &app.chat().draft;
    let width = inner.width as usize;
    if draft.is_empty() {
        let hint = if replying {
            tr("Answering · Esc — stop")
        } else if agent {
            tr("Describe the task for the agent · Enter — send, Shift+Enter — new line")
        } else {
            tr("Write a message · Enter — send, Shift+Enter — new line")
        };
        frame.buffer_mut().set_string(inner.x, inner.y, clip(hint, width), fg(p.muted));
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
        let (label, color, hit) = if replying { (format!("■ {}", tr("Stop")), p.red, Hit::Stop) } else { (format!("» {}", tr("Send")), if draft.trim().is_empty() { p.muted } else { p.accent }, Hit::Send) };
        let block = Block::default().borders(Borders::ALL).border_style(fg(if color == p.muted { p.line } else { color }));
        let inside = block.inner(rect);
        frame.render_widget(block, rect);
        let label = clip(&label, inside.width as usize);
        frame.buffer_mut().set_string(inside.x + (inside.width - text::width(&label) as u16) / 2, inside.y, &label, fg(color).add_modifier(Modifier::BOLD));
        hits.push((rect, hit));
    }
    let popup = app.pending.is_some() || app.confirm_delete.is_some() || app.editing.is_some();
    if focused && !popup {
        frame.set_cursor(inner.x + col as u16, inner.y + (row - first) as u16);
    }
}

fn buttons_row(frame: &mut Frame, app: &TuiApp, hits: &mut Hits, area: Rect, p: &Palette) {
    let button = Style::default().bg(p.panel);
    let mut items: Vec<(String, &str, Color, Hit)> = vec![];
    if app.busy {
        items.push((format!(" ■ {}", tr("Stop")), "Esc", p.red, Hit::Stop));
    }
    if app.plan_waiting() && !app.busy {
        items.push((format!(" ► {}", tr("Carry out the plan")), "Ctrl-E", p.green, Hit::RunPlan));
    }
    items.push((format!(" + {}", tr("New chat")), "Ctrl-N", p.fg, Hit::NewChat));
    items.push((format!(" ≡ {}", tr("Chats")), "Tab", p.fg, Hit::Chats));
    items.push((format!(" {}", tr("Window")), "F4", p.fg, Hit::Window));
    let mut pen = Pen::at(area, 0);
    pen.x += 1;
    for (text, key, color, hit) in items {
        // A button that does not fit whole is not drawn: its key works.
        if pen.x as usize + width(&text) + width(key) + 4 > pen.end as usize {
            break;
        }
        pen.put(frame, hits, &text, button.fg(color), Some(hit));
        pen.put(frame, hits, &format!(" · {key} "), button.fg(p.muted), Some(hit));
        pen.put(frame, hits, " ", Style::default(), None);
    }
}

fn status_bar(frame: &mut Frame, app: &TuiApp, area: Rect, p: &Palette) {
    let mode = app.prefs.mode;
    let stats = last_stats(app);
    // On the right: the speed, the context and the time, those there are.
    let (used, total) = (app.chat().last_tokens, context_size(app));
    let mut right: Vec<(String, Color)> = vec![];
    if mode == Mode::Focus {
        right.push((clip(&app.model_label(), 30), p.muted));
    }
    if let Some(speed) = stats.as_ref().and_then(|s| s.tokens_per_s).filter(|v| v.is_finite() && *v > 0.0) {
        right.push((format!("{speed:.1} t/s"), p.fg));
    }
    if total > 0 {
        let fraction = used as f64 / total as f64;
        right.push((format!("{}/{} · {:.0}%", tokens(used), tokens(total), fraction * 100.0), level(fraction, p.fg, p)));
    } else if used > 0 {
        right.push((tokens(used), p.fg));
    }
    let elapsed = match (&app.started, &stats) {
        (Some(start), _) if app.busy => start.elapsed().as_secs(),
        (_, Some(s)) => s.elapsed_s as u64,
        _ => 0,
    };
    if app.busy || elapsed > 0 {
        right.push((format!("{:02}:{:02}", elapsed / 60, elapsed % 60), p.fg));
    }
    let (sign, word, color) = if app.pending.is_some() {
        (if anim::lit(clock(app)) { "?" } else { " " }, tr("WAITING FOR YOU"), p.orange)
    } else if app.busy {
        (anim::activity(app.last_answer(), clock(app)), tr("RUNNING"), p.green)
    } else if app.connecting {
        (anim::pulse(clock(app)), tr("LOADING"), p.accent)
    } else if app.model_ready() {
        ("■", tr("READY"), p.accent)
    } else {
        ("○", tr("NO MODEL"), p.muted)
    };
    let badge = if mode == Mode::Developer { format!(" {sign} {word} · {} ", tr("DEBUG")) } else { format!(" {sign} {word} ") };
    // What does not fit goes from the left: the context and time stay.
    let taken = |right: &[(String, Color)]| right.iter().map(|(t, _)| width(t) + 3).sum::<usize>();
    while !right.is_empty() && width(&badge) + taken(&right) > area.width as usize {
        right.remove(0);
    }
    let room = (area.width as usize).saturating_sub(width(&badge) + taken(&right) + 2);
    let (message, tone) = match &app.error {
        Some(e) => (e.lines().next().unwrap_or(""), p.red),
        None => (app.status.as_str(), p.muted),
    };
    let message = if room > 3 { clip(message, room) } else { String::new() };
    let pad = (area.width as usize).saturating_sub(width(&badge) + width(&message) + taken(&right) + 1);
    let mut spans = vec![Span::styled(badge, Style::default().fg(p.ink()).bg(color).add_modifier(Modifier::BOLD)), Span::raw(" "), Span::styled(message, fg(tone)), Span::raw(" ".repeat(pad))];
    for (n, (text, color)) in right.into_iter().enumerate() {
        spans.push(Span::raw(if n > 0 { "   " } else { "  " }));
        spans.push(Span::styled(text, fg(color)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)).style(Style::default().bg(p.panel)), area);
}

fn settings(frame: &mut Frame, app: &TuiApp, hits: &mut Hits, area: Rect, p: &Palette) {
    let label_width = FIELDS.iter().map(|f| width(TuiApp::label(*f))).max().unwrap_or(10) + 4;
    let inner = Rect { x: area.x + 1, width: area.width.saturating_sub(3), height: area.height.saturating_sub(2), ..area };
    let value_width = (inner.width as usize).saturating_sub(label_width + 1);
    // The fields in groups: a blank row, the group's name, its fields.
    enum Row {
        Gap,
        Group(&'static str),
        Field(usize),
    }
    let mut rows = vec![];
    for (n, field) in FIELDS.iter().enumerate() {
        let group = match field {
            Field::Model => "Model",
            Field::Mode => "This chat",
            Field::Language => "Interface",
            _ => "",
        };
        if !group.is_empty() {
            if n > 0 {
                rows.push(Row::Gap);
            }
            rows.push(Row::Group(group));
        }
        rows.push(Row::Field(n));
    }
    let height = inner.height as usize;
    if rows.len() > height {
        rows.retain(|r| !matches!(r, Row::Gap));
    }
    let chosen = rows.iter().position(|r| matches!(r, Row::Field(n) if *n == app.setting)).unwrap_or(0);
    let first = (chosen + 1).saturating_sub(height);
    scroll_mark(frame, area.x + area.width.saturating_sub(1), inner, rows.len(), first, p);
    for (line, item) in rows.iter().skip(first).take(height).enumerate() {
        let row = Rect { y: inner.y + line as u16, height: 1, ..inner };
        let n = match item {
            Row::Gap => continue,
            Row::Group(name) => {
                frame.render_widget(Paragraph::new(section(tr(name), inner.width as usize, p)), row);
                continue;
            }
            Row::Field(n) => *n,
        };
        let selected = n == app.setting;
        if selected {
            frame.buffer_mut().set_style(row, Style::default().bg(p.select));
        }
        let label = TuiApp::label(FIELDS[n]);
        let value = app.value(FIELDS[n]);
        let color = if selected {
            p.accent
        } else if value == tr("on") {
            p.green
        } else if value == tr("off") || value.starts_with('(') {
            p.muted
        } else {
            p.fg
        };
        let mut pen = Pen::at(row, 0);
        pen.put(frame, hits, if selected { "► " } else { "  " }, fg(p.accent), None);
        pen.put(frame, hits, &format!("{label}{}", " ".repeat(label_width.saturating_sub(width(label) + 2))), fg(p.fg), None);
        pen.put(frame, hits, &clip(&value, value_width), fg(color), None);
        hits.push((row, Hit::Setting(n)));
    }
    let hint = Rect { y: area.y + area.height.saturating_sub(1), height: 1, ..inner };
    let text = tr("↑↓ — choose · ←→ — change · Enter or click — toggle · Esc — back");
    frame.render_widget(Paragraph::new(Line::styled(clip(text, hint.width as usize), fg(p.muted))), hint);
}

fn help(frame: &mut Frame, area: Rect, p: &Palette) {
    let rows: [(&str, &str); 21] = [
        ("Enter", "send the message"),
        ("Shift+Enter", "new line (or Alt+Enter, Ctrl-J)"),
        ("Esc", "stop the answer; close the settings or help"),
        ("Tab", "show the chat list and go to it, again — back to the input"),
        ("↑↓ Enter", "in the chat list: pick and open a chat"),
        ("N, Delete", "in the chat list: new chat, delete chat"),
        ("Ctrl-N", "new chat"),
        ("PageUp PageDown, ↑↓", "scroll the conversation"),
        ("F2", "switch the chat's mode: chat or agent"),
        ("F3", "settings: model, generation, agent, terminal look"),
        ("F4", "go to the loc.ai window (the model stays loaded)"),
        ("F5", "load the chosen model"),
        ("F6", "layout: focus, workspace, developer"),
        ("F7, Alt+1…4", "tabs: session, changes, agents, system"),
        ("Y / N", "answer the agent when it asks for permission"),
        ("Ctrl-E", "carry out the agent's plan (plan-first mode)"),
        ("Ctrl-W, Ctrl-U", "erase a word, erase the whole message"),
        ("Ctrl-C, Ctrl-Q", "quit (the history is kept)"),
        ("Click, wheel", "click tabs, buttons, chats and settings; the wheel scrolls"),
        ("", "to select text with the mouse, turn «Mouse control» off in the settings"),
        ("F1", "close the help"),
    ];
    let mut lines = vec![section(tr("Keys"), area.width.saturating_sub(4) as usize, p), Line::default()];
    lines.extend(rows.iter().map(|(keys, what)| Line::from(vec![Span::styled(format!("{:<22}", tr(keys)), fg(p.accent)), Span::styled(tr(what), fg(p.fg))])));
    lines.push(Line::default());
    lines.push(Line::styled(tr("The chats are those of the loc.ai window. The window and text mode do not open at the same time."), fg(p.muted)));
    lines.push(Line::styled(concat!("loc.ai v", env!("CARGO_PKG_VERSION")), fg(p.muted)));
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
    let button = |color| Style::default().fg(p.ink()).bg(color).add_modifier(Modifier::BOLD);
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
        let buttons = [(format!(" Y {} ", tr("Allow")), button(p.green), Hit::Allow), (format!(" N {} ", tr("Deny")), button(p.red), Hit::Deny)];
        question(frame, hits, area, tr("The agent asks for permission"), lines, &buttons, p);
    } else if let Some(id) = app.confirm_delete {
        let title = app.store.chats.iter().find(|c| c.id == id).map(|c| c.title.clone()).unwrap_or_default();
        let lines = vec![Line::styled(clip(&title, 70), fg(p.fg)), Line::styled(tr("It goes to the loc.ai window's trash."), fg(p.muted))];
        let buttons = [(format!(" Y {} ", tr("Delete")), button(p.red), Hit::DeleteYes), (format!(" {} ", tr("Cancel")), button(p.muted), Hit::DeleteNo)];
        question(frame, hits, area, tr("Delete chat?"), lines, &buttons, p);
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
        lines.push(Line::styled(tr("Enter — save, Esc — cancel"), fg(p.muted)));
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
        app.chat_mut().title = "First chat".into();
        app.chat_mut().messages.push(crate::model::Message::new("user", "How are you?".into()));
        app.chat_mut().draft = "draft".into();
        let shown = screen(&mut app, 110, 30);
        for part in ["loc.ai", "First chat", "1 Session", "4 System", "Workspace", "› How are you?", "draft", "AGENTS", "RESOURCES", "MODEL", "Qwen4 Heretic", "NO MODEL", "Gruvbox", "Send", "Chats · Tab"] {
            assert!(shown.contains(part), "{part} is missing:\n{shown}");
        }
    }

    #[test]
    fn an_empty_chat_greets_and_a_narrow_header_does_not_run_together() {
        let mut app = app();
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("Shall we start?") && shown.contains("load the chosen model"), "{shown}");
        app.chat_mut().agent.project = r"D:\games\a-rather-long-project-folder-name".into();
        for w in [40, 50, 60, 80] {
            let shown = screen(&mut app, w, 24);
            let row = shown.lines().nth(1).unwrap();
            assert!(row.contains("   Gruvbox ▼") || !row.contains('~'), "{w}: {row}");
        }
    }

    /// Nothing falls back to the console's own background.
    #[test]
    fn every_cell_has_the_themes_background() {
        let mut app = app();
        app.chat_mut().messages.push(Message::new("assistant", "# T\n- a\n\n```rust\nfn x() {}\n```\n|a|b|\n|-|-|\n|1|2|".into()));
        for (mode, screen) in [(Mode::Workspace, Screen::Chat), (Mode::Developer, Screen::Chat), (Mode::Focus, Screen::Chat), (Mode::Workspace, Screen::Settings), (Mode::Workspace, Screen::Help)] {
            (app.prefs.mode, app.screen) = (mode, screen);
            let mut terminal = Terminal::new(TestBackend::new(110, 34)).unwrap();
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            let bare = terminal.backend().buffer().content().iter().position(|c| c.bg == Color::Reset);
            assert_eq!(bare, None, "{mode:?}");
        }
    }

    #[test]
    fn a_long_chat_shows_where_it_is_scrolled() {
        let mut app = app();
        let marked = |app: &mut TuiApp| screen(app, 110, 30).lines().enumerate().filter(|(_, l)| l.contains('▐')).map(|(n, _)| n).collect::<Vec<_>>();
        app.chat_mut().messages.push(Message::new("user", "short".into()));
        assert!(marked(&mut app).is_empty(), "it all fits");
        app.chat_mut().messages.push(Message::new("user", "line\n".repeat(200)));
        let end = marked(&mut app);
        app.scroll = 10_000;
        let top = marked(&mut app);
        assert!(top[0] == 4 && end[0] > top[0], "{top:?} {end:?}");
    }

    #[test]
    fn focus_and_developer_layouts_differ() {
        let mut app = app();
        app.chat_mut().messages.push(crate::model::Message::new("user", "How are you?".into()));
        app.key(key(KeyCode::F(6)));
        app.key(key(KeyCode::F(6)));
        assert_eq!(app.prefs.mode, Mode::Focus);
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("› How are you?") && !shown.contains("AGENTS") && !shown.contains("1 Session"), "{shown}");
        app.key(key(KeyCode::F(6)));
        app.key(key(KeyCode::F(6)));
        assert_eq!(app.prefs.mode, Mode::Developer);
        app.note("Tool completed");
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("LOG") && shown.contains("Tool completed") && shown.contains("CONTEXT") && shown.contains("DEBUG"), "{shown}");
    }

    #[test]
    fn the_tabs_show_changes_agents_and_the_system() {
        let mut app = app();
        let mut answer = crate::model::Message::new("assistant", "done".into());
        answer.agent_actions.push(crate::agent_tools::Action {
            id: 1, tool: "edit_file".into(), arguments: serde_json::json!({"path":"src/main.rs"}), project: String::new(),
            state: crate::agent_tools::State::Done, result: String::new(), before: Some("a\nb\n".into()), after: Some("a\nc\n".into()), image: None,
        });
        let mut sub = crate::model::SubAgent { step: 1, steps: 2, attempt: 1, goal: "Find the function".into(), max_turns: 10, turn: 4, status: SubStatus::Done, ..Default::default() };
        sub.tokens.add(Some(6200), Some(5000), Some(310));
        answer.subagents.push(sub);
        answer.orchestrator.add(Some(12400), None, Some(90));
        app.chat_mut().messages.push(answer);
        app.key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::ALT));
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("src/main.rs") && shown.contains("- b") && shown.contains("+ c"), "{shown}");
        app.key(KeyEvent::new(KeyCode::Char('3'), KeyModifiers::ALT));
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("Step 1 of 2") && shown.contains("Find the function"), "{shown}");
        assert!(shown.contains("context 6.2k") && shown.contains("(cache 81%)") && shown.contains("context 12.4k"), "{shown}");
        assert!(shown.contains("6.2k tok · 4/10") && shown.contains("12.4k tok"), "the side panel: {shown}");
        app.key(KeyEvent::new(KeyCode::Char('4'), KeyModifiers::ALT));
        assert!(screen(&mut app, 110, 30).contains("LOG"));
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
            app.chat_mut().messages.push(crate::model::Message::new("user", format!("message {n}")));
        }
        let shown = screen(&mut app, 110, 30);
        assert!(shown.contains("message 39") && !shown.contains("message 0 "), "the newest is in view");
        app.key(key(KeyCode::PageUp));
        let shown = screen(&mut app, 110, 30);
        assert!(!shown.contains("message 39"), "{shown}");
        app.scroll = 10_000;
        screen(&mut app, 110, 30);
        assert!(app.scroll < 200, "scrolling stops at the top");
    }

    #[test]
    fn settings_help_and_the_agent_question_are_drawn() {
        let mut app = app();
        app.key(key(KeyCode::F(3)));
        let shown = screen(&mut app, 110, 34);
        assert!(shown.contains("Temperature") && shown.contains("Terminal theme") && shown.contains("Mouse control"), "{shown}");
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
        assert!(shown.contains("The agent asks for permission") && shown.contains("cargo test --offline") && shown.contains("Y Allow"), "{shown}");
        click(&mut app, Hit::Deny);
        assert_eq!(answer.recv().unwrap(), false);
        for theme in Theme::ALL {
            app.prefs.theme = theme;
            screen(&mut app, 110, 30);
        }
        assert!(screen(&mut app, 30, 8).contains("terminal"), "a tiny terminal gets a note, not a panic");
        screen(&mut app, 40, 12);
    }
}
