//! What moves while an answer comes: a mark of its own for every kind of
//! agent action, a light running over its text, the typing caret. All of
//! it follows the milliseconds since the answer began, so a frame is a
//! pure function of the time. Only characters Consolas has, and the braille
//! spinner where the console's font has it.

use super::look::Palette;
use crate::model::Message;
use ratatui::style::{Color, Style};
use ratatui::text::Span;
use std::time::Duration;

/// Reading a file takes a moment: an action keeps moving at least this
/// long, or most would never be seen to.
pub(crate) const SETTLE: Duration = Duration::from_millis(700);

/// The time since the answer began, and whether the font has braille.
#[derive(Clone, Copy, Default)]
pub(crate) struct Clock {
    pub ms: u128,
    pub braille: bool,
}

fn frame(frames: &[&'static str], t: Clock, each: u128) -> &'static str {
    frames[(t.ms / each) as usize % frames.len()]
}

/// The moving mark of a running tool: what it does, in one column.
pub(crate) fn tool(name: &str, t: Clock) -> &'static str {
    match name {
        // Lines of a page going by.
        "read_file" | "read_files" | "file_outline" | "read_skill" => frame(&["─", "═", "≡", "═"], t, 130),
        // Looking around.
        "search_files" | "find_symbol" => frame(&["▲", "►", "▼", "◄"], t, 130),
        // Branches of a tree.
        "list_files" | "explore_project" => frame(&["├", "┬", "┤", "┴"], t, 130),
        // A pen going up and down.
        "edit_file" | "create_file" => frame(&["▄", "█", "▀", "█"], t, 110),
        // A build filling up.
        "check" => frame(&["░", "▒", "▓", "█", "▓", "▒"], t, 120),
        // A shutter.
        "run_and_capture" => frame(&["□", "■"], t, 260),
        "run_command" if !t.braille => frame(&["|", "/", "─", "\\"], t, 90),
        _ => pulse(t),
    }
}

/// Work without a mark of its own: the braille spinner, or a dot that grows
/// and shrinks where the font would show boxes instead.
pub(crate) fn pulse(t: Clock) -> &'static str {
    if t.braille {
        return frame(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"], t, 80);
    }
    frame(&["●", "•", "·", "•"], t, 220)
}

/// Thinking: dots running by, three columns.
pub(crate) fn dots(t: Clock) -> &'static str {
    frame(&["·  ", "·· ", "···", " ··", "  ·", "   "], t, 160)
}

/// A sub-agent at work.
pub(crate) fn gem(t: Clock) -> &'static str {
    frame(&["♦", "◊"], t, 350)
}

/// Whether what blinks (the caret, a waiting question) is lit.
pub(crate) fn lit(t: Clock) -> bool {
    t.ms / 450 % 2 == 0
}

/// `text` with a light running over it, `offset` columns into the line.
pub(crate) fn shimmer(text: &str, offset: usize, line: usize, base: Color, t: Clock, p: &Palette) -> Vec<Span<'static>> {
    let at = (t.ms / 35) as usize % (line + 14);
    let mut out: Vec<Span<'static>> = vec![];
    for (n, c) in text.chars().enumerate() {
        let far = (offset + n + 4).abs_diff(at);
        let style = Style::default().fg(p.glow(base, 1.0 - far as f32 / 5.0));
        match out.last_mut() {
            Some(last) if last.style == style => last.content.to_mut().push(c),
            _ => out.push(Span::styled(c.to_string(), style)),
        }
    }
    out
}

/// What the answer is busy with, in one column: its running tool's mark.
pub(crate) fn activity(answer: Option<&Message>, t: Clock) -> &'static str {
    let running = answer.and_then(|m| m.agent_actions.iter().rev().find(|a| a.state == crate::agent_tools::State::Running));
    running.map(|a| tool(&a.tool, t)).unwrap_or_else(|| pulse(t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::look::Theme;
    use crate::tui::text::width;

    #[test]
    fn kinds_of_actions_move_differently_and_keep_their_width() {
        let kinds = ["read_file", "search_files", "list_files", "edit_file", "check", "run_and_capture", "run_command", "something_new"];
        let at = |n: u128| Clock { ms: n * 50, braille: false };
        let strips: Vec<String> = kinds.iter().map(|k| (0..60).map(|n| tool(k, at(n))).collect()).collect();
        for (n, strip) in strips.iter().enumerate() {
            assert_eq!(width(strip), 60, "{}: one column in every frame", kinds[n]);
            assert!(strip.chars().any(|c| c != strip.chars().next().unwrap()), "{} moves", kinds[n]);
            assert!(!strips[..n].contains(strip), "{} looks like another", kinds[n]);
        }
        assert!((0..60).all(|n| width(dots(at(n))) == 3 && width(gem(at(n))) == 1));
        let braille = |c: char| ('\u{2800}'..='\u{28ff}').contains(&c);
        assert!(!strips.concat().contains(braille), "boxes in a font without it");
        let spinner: String = (0..60).map(|n| tool("run_command", Clock { braille: true, ..at(n) })).collect();
        assert!(width(&spinner) == 60 && spinner.chars().all(braille), "{spinner}");
    }

    #[test]
    fn the_light_changes_colours_only() {
        for theme in [Theme::Gruvbox, Theme::Terminal] {
            let p = theme.palette();
            let shown = |ms| shimmer("Читает файл", 0, 11, p.muted, Clock { ms, braille: false }, &p);
            for ms in (0..3000).step_by(70) {
                assert_eq!(shown(ms).iter().map(|s| s.content.as_ref()).collect::<String>(), "Читает файл");
            }
            assert_ne!(shown(0), shown(280), "{theme:?}");
        }
    }
}
