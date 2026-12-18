//! Text for the terminal: wrapping by display width, the input line's
//! editing, and a chat turned into styled lines. No terminal here, so all
//! of it is tested directly.

use crate::agent_tools::{Action, State};
use crate::i18n::tr;
use crate::model::{Chat, Message, ReplyBlock, SubStatus};
use super::look::Palette;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

fn width_of(c: char) -> usize {
    if c == '\t' { 4 } else { c.width().unwrap_or(0) }
}

pub(crate) fn width(text: &str) -> usize {
    text.chars().map(width_of).sum()
}

/// Word wrap to `max` columns; words longer than a line are cut. Every
/// source line gives at least one line, so blank lines stay.
pub(crate) fn wrap(text: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let mut out = vec![];
    for source in text.split('\n') {
        let source = source.trim_end_matches('\r').replace('\t', "    ");
        let mut line = String::new();
        let mut used = 0;
        for word in source.split_inclusive(' ') {
            let w = width(word);
            let bare = width(word.trim_end_matches(' '));
            if used + bare > max && used > 0 {
                out.push(std::mem::take(&mut line).trim_end().to_string());
                used = 0;
            }
            if w > max {
                for c in word.chars() {
                    let cw = width_of(c);
                    if used + cw > max && used > 0 {
                        out.push(std::mem::take(&mut line));
                        used = 0;
                    }
                    line.push(c);
                    used += cw;
                }
                continue;
            }
            line.push_str(word);
            used += w;
        }
        out.push(line.trim_end().to_string());
    }
    out
}

/// Character wrap (no word breaks), so the cursor's place is the same in a
/// prefix as in the whole text: the input box.
pub(crate) fn hard_wrap(text: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let mut out = vec![String::new()];
    let mut used = 0;
    for c in text.chars() {
        if c == '\n' {
            out.push(String::new());
            used = 0;
            continue;
        }
        let cw = width_of(c);
        if used + cw > max {
            out.push(String::new());
            used = 0;
        }
        out.last_mut().unwrap().push(c);
        used += cw;
    }
    out
}

/// Where the cursor at byte `cursor` stands in the hard-wrapped text:
/// (column, row).
pub(crate) fn cursor_at(text: &str, cursor: usize, max: usize) -> (usize, usize) {
    let before = hard_wrap(&text[..cursor.min(text.len())], max);
    let row = before.len() - 1;
    let col = width(&before[row]);
    // A full line puts the cursor at the start of the next one.
    if col >= max.max(1) { (0, row + 1) } else { (col, row) }
}

/// The input line's editing: `cursor` is a byte index on a char boundary.
pub(crate) mod edit {
    pub fn insert(text: &mut String, cursor: &mut usize, s: &str) {
        text.insert_str(*cursor, s);
        *cursor += s.len();
    }
    pub fn backspace(text: &mut String, cursor: &mut usize) {
        if let Some((at, _)) = text[..*cursor].char_indices().next_back() {
            text.replace_range(at..*cursor, "");
            *cursor = at;
        }
    }
    pub fn delete(text: &mut String, cursor: &mut usize) {
        if let Some(c) = text[*cursor..].chars().next() {
            text.replace_range(*cursor..*cursor + c.len_utf8(), "");
        }
    }
    pub fn left(text: &str, cursor: &mut usize) {
        if let Some((at, _)) = text[..*cursor].char_indices().next_back() {
            *cursor = at;
        }
    }
    pub fn right(text: &str, cursor: &mut usize) {
        if let Some(c) = text[*cursor..].chars().next() {
            *cursor += c.len_utf8();
        }
    }
    /// Back over the word before the cursor (Ctrl-W, Ctrl-Backspace).
    pub fn delete_word(text: &mut String, cursor: &mut usize) {
        let head = &text[..*cursor];
        let trimmed = head.trim_end();
        let start = trimmed.rfind(char::is_whitespace).map(|i| i + 1).unwrap_or(0);
        text.replace_range(start..*cursor, "");
        *cursor = start;
    }
}

/// The project folder as the header shows it: `~` and the folder's own
/// name, not the whole path. A drive root stays as it is.
pub(crate) fn project_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rsplit(['/', '\\']).next().filter(|name| !name.is_empty() && !name.ends_with(':')) {
        Some(name) => format!("~{name}"),
        None => path.to_string(),
    }
}

/// `text` cut to `max` columns, with "…" when it was longer.
pub(crate) fn clip(text: &str, max: usize) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = width_of(c);
        if used + w + 1 > max {
            break;
        }
        out.push(c);
        used += w;
    }
    out + "…"
}

/// Marks the Windows console fonts (Consolas, Lucida Console) have.
fn mark(state: State, p: &Palette) -> (&'static str, Color) {
    match state {
        State::Done => ("√", p.green),
        State::Running => ("•", p.accent),
        State::Waiting => ("?", p.orange),
        State::Denied => ("×", p.red),
        State::Failed => ("!", p.red),
        State::Cancelled => ("■", p.muted),
        State::Undone => ("←", p.muted),
    }
}

/// One agent action as a line: its state, what it does and to what.
pub(crate) fn action_line(action: &Action, max: usize, p: &Palette) -> Line<'static> {
    let (sign, color) = mark(action.state, p);
    let (subject, _) = crate::agent_ui::subject(action);
    let text = clip(&format!("{} {}", tr(action.label()), subject), max.saturating_sub(4));
    let style = if action.state == State::Running { Style::default().fg(p.accent) } else { Style::default().fg(p.fg) };
    Line::from(vec![Span::raw("  "), Span::styled(sign.to_string(), Style::default().fg(color)), Span::raw(" "), Span::styled(text, style)])
}

/// The developer view's lines under an action: an edit's old and new text,
/// or the first lines of what the tool returned.
fn action_details(out: &mut Vec<Line<'static>>, action: &Action, max: usize, p: &Palette) {
    let pad = "      ";
    let room = max.saturating_sub(pad.len());
    if action.tool == "edit_file" || action.tool == "create_file" {
        for (key, sign, color) in [("old_text", "-", p.red), ("new_text", "+", p.green), ("content", "+", p.green)] {
            if let Some(t) = action.arguments[key].as_str() {
                for l in t.lines().take(3) {
                    out.push(Line::styled(format!("{pad}{}", clip(&format!("{sign} {l}"), room)), Style::default().fg(color)));
                }
            }
        }
        return;
    }
    for l in action.result.lines().filter(|l| !l.trim().is_empty()).take(3) {
        out.push(Line::styled(format!("{pad}{}", clip(l.trim_end(), room)), Style::default().fg(p.muted)));
    }
}

pub(crate) fn sub_status(status: SubStatus, p: &Palette) -> (&'static str, Color) {
    match status {
        SubStatus::Running => (tr("работает"), p.accent),
        SubStatus::Done => (tr("готово"), p.green),
        SubStatus::Failed => (tr("не удалось"), p.red),
        SubStatus::Blocked => (tr("заблокирован"), p.red),
        SubStatus::Stopped => (tr("остановлен"), p.muted),
    }
}

/// The text of an answer, with code fences set apart.
fn text_lines(out: &mut Vec<Line<'static>>, text: &str, max: usize, code: &mut bool, p: &Palette) {
    for source in text.split('\n') {
        if source.trim_start().starts_with("```") {
            *code = !*code;
            out.push(Line::styled(source.trim_end().to_string(), Style::default().fg(p.muted)));
            continue;
        }
        let style = if *code { Style::default().fg(p.aqua) } else { Style::default().fg(p.fg) };
        let lines = if *code { hard_wrap(source, max) } else { wrap(source, max) };
        out.extend(lines.into_iter().map(|l| Line::styled(l, style)));
    }
}

/// How a chat is drawn: the column, the theme, whether its last answer
/// is still coming, and the developer view's details.
pub(crate) struct Look<'a> {
    pub max: usize,
    pub p: &'a Palette,
    pub live: bool,
    pub detailed: bool,
}

fn message_lines(out: &mut Vec<Line<'static>>, m: &Message, look: &Look, live: bool) {
    let (max, p) = (look.max, look.p);
    if m.role == "user" {
        let prompt = Style::default().fg(p.aqua);
        for (n, line) in wrap(m.content.trim_end(), max.saturating_sub(2)).into_iter().enumerate() {
            out.push(Line::from(vec![Span::styled(if n == 0 { "› " } else { "  " }, prompt.add_modifier(Modifier::BOLD)), Span::styled(line, prompt)]));
        }
        return;
    }
    let name = if m.model_name.is_empty() { tr("Ассистент").to_string() } else { m.model_name.clone() };
    out.push(Line::styled(format!("♦ {name}"), Style::default().fg(p.accent).add_modifier(Modifier::BOLD)));
    let blocks = m.reply_blocks();
    let mut code = false;
    for (n, block) in blocks.iter().enumerate() {
        let last = n + 1 == blocks.len();
        match block {
            ReplyBlock::Thinking(r) => {
                let thought = m.reasoning.get(r.clone()).unwrap_or("");
                let text = if live && last {
                    // The newest thought, as it comes.
                    let tail = thought.trim_end().rsplit('\n').next().unwrap_or("").trim();
                    format!("{} {}", tr("размышляет:"), tail)
                } else {
                    crate::lformat!("размышления · {} слов", "thinking · {} words", thought.split_whitespace().count())
                };
                let mut line = text;
                if width(&line) > max {
                    line = line.chars().rev().take(max.saturating_sub(1)).collect::<Vec<_>>().into_iter().rev().collect();
                }
                out.push(Line::styled(line, Style::default().fg(p.muted).add_modifier(Modifier::ITALIC)));
            }
            ReplyBlock::Tools(r) => {
                for action in m.agent_actions.get(r.clone()).into_iter().flatten() {
                    out.push(action_line(action, max, p));
                    if look.detailed {
                        action_details(out, action, max, p);
                    }
                }
            }
            ReplyBlock::SubAgent { index, actions } => {
                if let Some(sub) = m.subagents.get(*index) {
                    let (word, color) = sub_status(sub.status, p);
                    let head = crate::lformat!("♦ Суб-агент · шаг {} из {} · ", "♦ Sub-agent · step {} of {} · ", sub.step, sub.steps);
                    let tail = crate::lformat!(" · ход {}/{}, действий: {}", " · turn {}/{}, actions: {}", sub.turn, sub.max_turns, actions.len());
                    out.push(Line::from(vec![Span::styled(format!("  {head}"), Style::default().fg(p.fg)), Span::styled(word.to_string(), Style::default().fg(color)), Span::styled(tail, Style::default().fg(p.muted))]));
                    for line in wrap(&sub.goal, max.saturating_sub(4)).into_iter().take(2) {
                        out.push(Line::styled(format!("    {line}"), Style::default().fg(p.muted)));
                    }
                    let all: Vec<&Action> = m.agent_actions.get(actions.clone()).into_iter().flatten().collect();
                    // Its whole trace in the developer view, its newest
                    // steps while it works otherwise.
                    let shown = if look.detailed { all.len() } else if sub.status == SubStatus::Running { 3 } else { 0 };
                    for action in &all[all.len().saturating_sub(shown)..] {
                        out.push(action_line(action, max, p));
                        if look.detailed {
                            action_details(out, action, max, p);
                        }
                    }
                }
            }
            ReplyBlock::Text(r) => text_lines(out, m.content.get(r.clone()).unwrap_or(""), max, &mut code, p),
        }
    }
    if m.content.is_empty() && live {
        out.push(Line::styled(format!("• {}", tr("Готовлю ответ…")), Style::default().fg(p.accent)));
    }
    if m.interrupted {
        out.push(Line::styled(tr("Ответ прерван").to_string(), Style::default().fg(p.muted)));
    }
}

/// The whole chat as lines.
pub(crate) fn transcript(chat: &Chat, look: &Look) -> Vec<Line<'static>> {
    let mut out = vec![];
    let count = chat.messages.len();
    for (n, m) in chat.messages.iter().enumerate() {
        if n > 0 {
            out.push(Line::default());
        }
        message_lines(&mut out, m, look, look.live && n + 1 == count);
    }
    out
}

/// A file's diff as lines: the changed lines with two around each hunk.
pub(crate) fn diff_lines(change: &crate::agent_changes::FileChange, max: usize, p: &Palette) -> Vec<Line<'static>> {
    use crate::agent_changes::{Line as Kind, diff};
    let mut lines = diff(change.before.as_deref().unwrap_or(""), &change.after);
    // In each run of changed lines the removed ones first, as in `git diff`.
    let mut i = 0;
    while i < lines.len() {
        let end = (i..lines.len()).find(|&j| lines[j].0 == Kind::Same).unwrap_or(lines.len());
        lines[i..end].sort_by_key(|(k, _)| *k != Kind::Removed);
        i = end + 1;
    }
    let near = |i: usize| lines[i.saturating_sub(2)..(i + 3).min(lines.len())].iter().any(|(k, _)| *k != Kind::Same);
    let mut out = vec![];
    let mut gap = false;
    for (i, (kind, text)) in lines.iter().enumerate() {
        if !near(i) {
            gap = true;
            continue;
        }
        if gap && !out.is_empty() {
            out.push(Line::styled("    ⋮".to_string(), Style::default().fg(p.muted)));
        }
        gap = false;
        let (sign, color) = match kind {
            Kind::Added => ("+", p.green),
            Kind::Removed => ("-", p.red),
            Kind::Same => (" ", p.muted),
        };
        out.push(Line::styled(clip(&format!("{sign} {text}"), max), Style::default().fg(color)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_wrap_by_display_width_and_long_words_are_cut() {
        assert_eq!(wrap("один два три", 8), ["один два", "три"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("a\n\nb", 10), ["a", "", "b"], "blank lines stay");
        // Wide characters take two columns.
        assert_eq!(wrap("日本語テキスト", 6), ["日本語", "テキス", "ト"]);
        for line in wrap(&"слово ".repeat(40), 17) {
            assert!(width(&line) <= 17, "{line}");
        }
    }

    #[test]
    fn the_cursor_is_placed_in_the_hard_wrapped_input() {
        let text = "привет мир";
        assert_eq!(cursor_at(text, 0, 4), (0, 0));
        assert_eq!(cursor_at(text, "прив".len(), 4), (0, 1), "a full line moves it down");
        assert_eq!(cursor_at(text, text.len(), 4), (2, 2));
        assert_eq!(cursor_at("a\nbc", 4, 10), (2, 1));
        assert_eq!(hard_wrap("ab\ncd", 10), ["ab", "cd"]);
    }

    #[test]
    fn editing_keeps_the_cursor_on_char_boundaries() {
        let (mut text, mut at) = (String::new(), 0);
        edit::insert(&mut text, &mut at, "приве");
        edit::insert(&mut text, &mut at, "т");
        edit::left(&text, &mut at);
        edit::left(&text, &mut at);
        edit::insert(&mut text, &mut at, "!");
        assert_eq!(text, "прив!ет");
        edit::backspace(&mut text, &mut at);
        edit::delete(&mut text, &mut at);
        assert_eq!(text, "привт");
        edit::right(&text, &mut at);
        edit::right(&text, &mut at);
        assert_eq!(at, text.len(), "it stops at the end");
        let (mut text, mut at) = ("один два  ".to_string(), 0);
        at += text.len();
        edit::delete_word(&mut text, &mut at);
        assert_eq!((text.as_str(), at), ("один ", "один ".len()));
        edit::backspace(&mut String::new(), &mut 0);
    }

    #[test]
    fn the_project_is_shown_by_its_folder_name() {
        assert_eq!(project_name(r"D:\Program Files (x86)\LMStudio\Strata2"), "~Strata2");
        assert_eq!(project_name("/home/me/game/"), "~game");
        assert_eq!(project_name("crypt"), "~crypt");
        assert_eq!(project_name(r"D:\"), r"D:\", "a drive root has no name of its own");
    }

    #[test]
    fn clipping_and_diffs_fit_the_column() {
        assert_eq!(clip("короткий", 20), "короткий");
        assert_eq!(clip("длинная строка", 8), "длинная…");
        assert!(width(&clip("日本語テキスト", 7)) <= 7);
        let p = super::super::look::Theme::Gruvbox.palette();
        let before: String = (1..=20).map(|n| format!("line {n}\n")).collect();
        let after = before.replace("line 10\n", "line ten\n");
        let change = crate::agent_changes::FileChange { path: "a.rs".into(), before: Some(before), after, added: 1, removed: 1 };
        let text: Vec<String> = diff_lines(&change, 40, &p).iter().map(|l| l.spans[0].content.to_string()).collect();
        assert_eq!(text, ["  line 8", "  line 9", "- line 10", "+ line ten", "  line 11", "  line 12"], "only the hunk and two lines around it");
    }

    #[test]
    fn a_chat_becomes_lines_with_actions_thinking_and_code() {
        let mut chat = Chat::new();
        chat.messages.push(Message::new("user", "Почини сборку".into()));
        let mut reply = Message::new("assistant", String::new());
        reply.model_name = "Qwen".into();
        reply.append_thinking("смотрю\nнашёл ошибку");
        reply.update_action(Action {
            id: 1, tool: "read_file".into(), arguments: serde_json::json!({"path":"src/main.rs"}), project: String::new(),
            state: State::Done, result: String::new(), before: None, after: None, image: None,
        });
        reply.append_text("Готово:\n```rust\nfn main() {}\n```");
        chat.messages.push(reply);
        let p = super::super::look::Theme::Gruvbox.palette();
        let look = Look { max: 40, p: &p, live: true, detailed: false };
        let lines = |chat: &Chat, look: &Look| -> Vec<String> { transcript(chat, look).iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect()).collect() };
        let text = lines(&chat, &look);
        assert_eq!(text[0], "› Почини сборку");
        assert_eq!(text[2], "♦ Qwen");
        assert_eq!(text[3], "размышления · 3 слов", "an earlier thought is folded");
        assert!(text[4].contains("√") && text[4].contains("main.rs"), "{text:?}");
        assert_eq!(&text[5..], ["Готово:", "```rust", "fn main() {}", "```"]);
        // The developer view adds what the tool returned.
        chat.messages[1].agent_actions[0].result = "fn main() {}\n".into();
        let detailed = lines(&chat, &Look { detailed: true, ..look });
        assert_eq!(detailed[5].trim(), "fn main() {}");
        // While the thought is the newest block, its last line shows.
        let mut live = Message::new("assistant", String::new());
        live.append_thinking("первое\nвторое");
        chat.messages.push(live);
        let last: String = transcript(&chat, &look).last().unwrap().spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(last.contains("второе") || last.contains("Готовлю"), "{last}");
    }
}
