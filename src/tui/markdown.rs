//! An answer's Markdown as styled lines: headings, lists, quotes, tables,
//! inline marks and highlighted code. It reads line by line and forgives
//! unfinished marks, as the text is drawn while it streams in.

use super::look::Palette;
use super::text::width_of;
use crate::code::{self, Segment, Token};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

/// Text with a style for every character: what wrapping works on.
type Chars = Vec<(char, Style)>;

fn fg(color: Color) -> Style {
    Style::default().fg(color)
}

fn chars_width(chars: &[(char, Style)]) -> usize {
    chars.iter().map(|(c, _)| width_of(*c)).sum()
}

/// Neighbours of one style become one span.
fn spans(chars: &[(char, Style)]) -> Vec<Span<'static>> {
    let mut out: Vec<Span<'static>> = vec![];
    for (c, style) in chars {
        match out.last_mut() {
            Some(last) if last.style == *style => last.content.to_mut().push(*c),
            _ => out.push(Span::styled(c.to_string(), *style)),
        }
    }
    out
}

/// Word wrap to `max` columns; words longer than a line are cut.
fn wrap(chars: &[(char, Style)], max: usize) -> Vec<Chars> {
    let max = max.max(1);
    let mut out = vec![Chars::new()];
    let mut used = 0;
    let mut i = 0;
    while i < chars.len() {
        let space = (i..chars.len()).find(|&n| chars[n].0 == ' ').unwrap_or(chars.len());
        if used > 0 && used + chars_width(&chars[i..space]) > max {
            out.push(Chars::new());
            used = 0;
        }
        let end = (space + 1).min(chars.len());
        for &(c, style) in &chars[i..end] {
            let w = width_of(c);
            if used + w > max && used > 0 {
                // A space at the edge goes: the line ends there anyway.
                if c == ' ' {
                    continue;
                }
                out.push(Chars::new());
                used = 0;
            }
            out.last_mut().unwrap().push((c, style));
            used += w;
        }
        i = end;
    }
    for line in &mut out {
        while line.last().is_some_and(|(c, _)| *c == ' ') {
            line.pop();
        }
    }
    out
}

/// `chars` wrapped after a marker; the lines below stand under the text.
fn hanging(out: &mut Vec<Line<'static>>, chars: &[(char, Style)], max: usize, first: Vec<Span<'static>>, rest: Vec<Span<'static>>) {
    let used: usize = first.iter().map(|s| super::text::width(&s.content)).sum();
    for (n, line) in wrap(chars, max.saturating_sub(used)).iter().enumerate() {
        let mut all = if n == 0 { first.clone() } else { rest.clone() };
        all.extend(spans(line));
        out.push(Line::from(all));
    }
}

/// `**bold**`, `*italic*`, `` `code` ``, `~~struck~~` and links. A mark
/// without its pair stays as it is written.
fn inline(text: &str, base: Style, p: &Palette) -> Chars {
    let source: Vec<char> = text.replace('\t', "    ").chars().collect();
    let mut out = vec![];
    inline_into(&mut out, &source, base, p);
    out
}

fn inline_into(out: &mut Chars, c: &[char], base: Style, p: &Palette) {
    let mut i = 0;
    while i < c.len() {
        let mark = c[i];
        let run = c[i..].iter().take_while(|x| **x == mark).count();
        match mark {
            '\\' if c.get(i + 1).is_some_and(|n| "*_`[]~|#".contains(*n)) => {
                out.push((c[i + 1], base));
                i += 2;
                continue;
            }
            '`' => {
                let close = closing(c, i + run, mark, run, |_| true);
                if let Some(end) = close {
                    let mut code = &c[i + run..end];
                    if code.len() > 2 && code[0] == ' ' && code[code.len() - 1] == ' ' {
                        code = &code[1..code.len() - 1];
                    }
                    out.extend(code.iter().map(|x| (*x, base.fg(p.aqua))));
                    i = end + run;
                    continue;
                }
            }
            '*' | '_' | '~' if run <= 3 && (mark != '~' || run == 2) => {
                let word = |n: Option<&char>| n.is_some_and(|x| x.is_alphanumeric());
                // snake_case is not emphasis.
                let opens = c.get(i + run).is_some_and(|n| !n.is_whitespace()) && !(mark == '_' && i > 0 && word(c.get(i - 1)));
                let close = if opens { closing(c, i + run, mark, run, |end| !c[end - 1].is_whitespace() && !(mark == '_' && word(c.get(end + run)))) } else { None };
                if let Some(end) = close {
                    let mut style = base;
                    if mark == '~' {
                        style = style.fg(p.muted).add_modifier(Modifier::CROSSED_OUT);
                    } else {
                        if run >= 2 {
                            style = style.add_modifier(Modifier::BOLD);
                        }
                        if run != 2 {
                            style = style.add_modifier(Modifier::ITALIC);
                        }
                    }
                    inline_into(out, &c[i + run..end], style, p);
                    i = end + run;
                    continue;
                }
            }
            '[' => {
                if let Some((label, url, end)) = link(c, i) {
                    inline_into(out, label, base.fg(p.aqua).add_modifier(Modifier::UNDERLINED), p);
                    if label != url && !url.is_empty() {
                        out.extend([' ', '('].into_iter().chain(url.iter().copied()).chain([')']).map(|x| (x, fg(p.muted))));
                    }
                    i = end;
                    continue;
                }
            }
            _ => {}
        }
        let plain = if "`*_~".contains(mark) { run } else { 1 };
        out.extend(c[i..i + plain].iter().map(|x| (*x, base)));
        i += plain;
    }
}

/// Where a run of exactly `run` marks closes what opened before `from`.
fn closing(c: &[char], from: usize, mark: char, run: usize, fits: impl Fn(usize) -> bool) -> Option<usize> {
    let mut i = from;
    while i < c.len() {
        if c[i] != mark {
            i += 1;
            continue;
        }
        let n = c[i..].iter().take_while(|x| **x == mark).count();
        if n == run && i > from && fits(i) {
            return Some(i);
        }
        i += n;
    }
    None
}

/// `[label](url)` at `at`: the label, the address and where it ends.
fn link(c: &[char], at: usize) -> Option<(&[char], &[char], usize)> {
    let close = (at + 1..c.len()).find(|&n| c[n] == ']')?;
    if c.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = (close + 2..c.len()).find(|&n| c[n] == ')')?;
    Some((&c[at + 1..close], &c[close + 2..end], end + 1))
}

/// A blank line, unless there is one or nothing is above.
pub(super) fn gap(out: &mut Vec<Line<'static>>) {
    if out.last().is_some_and(|l| l.spans.iter().any(|s| !s.content.is_empty())) {
        out.push(Line::default());
    }
}

/// `text` as lines `max` columns wide.
pub(super) fn lines(text: &str, max: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut out = vec![];
    for segment in code::split(text) {
        match segment {
            Segment::Markdown(prose) => prose_lines(&mut out, prose.strip_suffix('\n').unwrap_or(prose), max, p),
            Segment::Code { lang, code, .. } => code_lines(&mut out, &code, &lang, max, p),
        }
    }
    while out.last().is_some_and(|l| l.spans.is_empty()) {
        out.pop();
    }
    out
}

fn prose_lines(out: &mut Vec<Line<'static>>, text: &str, max: usize, p: &Palette) {
    let source: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    let mut i = 0;
    while i < source.len() {
        let line = source[i];
        let body = line.trim_start();
        if body.is_empty() {
            gap(out);
            i += 1;
            continue;
        }
        let rows = table(out, &source[i..], max, p);
        if rows > 0 {
            i += rows;
            continue;
        }
        i += 1;
        let pad = " ".repeat(super::text::width(&line[..line.len() - body.len()]).min(max / 3));
        if let Some((level, title)) = heading(body) {
            gap(out);
            let style = fg(if level <= 2 { p.accent } else { p.fg }).add_modifier(Modifier::BOLD);
            hanging(out, &inline(title, style, p), max, vec![], vec![]);
        } else if is_rule(body) {
            out.push(Line::styled("─".repeat(max), fg(p.line)));
        } else if body.starts_with('>') {
            let quoted = body.trim_start_matches(['>', ' ']);
            let bar = vec![Span::raw(pad), Span::styled("│ ", fg(p.accent))];
            hanging(out, &inline(quoted, fg(p.muted), p), max, bar.clone(), bar);
        } else if let Some((marker, color, item)) = list_item(body, p) {
            let under = " ".repeat(pad.len() + super::text::width(&marker));
            hanging(out, &inline(item, fg(p.fg), p), max, vec![Span::raw(pad), Span::styled(marker, fg(color))], vec![Span::raw(under)]);
        } else {
            hanging(out, &inline(body, fg(p.fg), p), max, vec![Span::raw(pad.clone())], vec![Span::raw(pad)]);
        }
    }
}

fn heading(body: &str) -> Option<(usize, &str)> {
    let level = body.len() - body.trim_start_matches('#').len();
    let title = body[level..].strip_prefix(' ')?;
    (1..=6).contains(&level).then(|| (level, title.trim_end_matches('#').trim()))
}

fn is_rule(body: &str) -> bool {
    let marks: Vec<char> = body.chars().filter(|c| *c != ' ').collect();
    marks.len() >= 3 && "-*_".contains(marks[0]) && marks.iter().all(|c| *c == marks[0])
}

/// The marker to draw, its colour and the item's text.
fn list_item<'a>(body: &'a str, p: &Palette) -> Option<(String, Color, &'a str)> {
    if let Some(item) = ["- ", "* ", "+ "].iter().find_map(|m| body.strip_prefix(m)) {
        let item = item.trim_start();
        if let Some(rest) = item.strip_prefix("[ ] ") {
            return Some(("□ ".into(), p.muted, rest));
        }
        if let Some(rest) = item.strip_prefix("[x] ").or_else(|| item.strip_prefix("[X] ")) {
            return Some(("√ ".into(), p.green, rest));
        }
        return Some(("• ".into(), p.accent, item));
    }
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &body[digits..];
    if !(1..=3).contains(&digits) || !(rest.starts_with(". ") || rest.starts_with(") ")) {
        return None;
    }
    Some((body[..digits + 2].to_string(), p.accent, rest[2..].trim_start()))
}

/// The cells of a table's row; `\|` and a `|` in code do not split it.
fn cells(row: &str) -> Vec<String> {
    let row = row.trim();
    let row = row.strip_prefix('|').unwrap_or(row);
    let mut out = vec![String::new()];
    let (mut code, mut escaped) = (false, false);
    for c in row.chars() {
        if c == '|' && !code && !escaped {
            out.push(String::new());
            continue;
        }
        if c == '`' {
            code = !code;
        }
        escaped = c == '\\' && !escaped;
        out.last_mut().unwrap().push(c);
    }
    if out.len() > 1 && out.last().is_some_and(|c| c.trim().is_empty()) {
        out.pop();
    }
    out.iter().map(|c| c.trim().to_string()).collect()
}

/// Draws the table `source` starts with; how many source lines it took,
/// 0 when there is none or it cannot fit.
fn table(out: &mut Vec<Line<'static>>, source: &[&str], max: usize, p: &Palette) -> usize {
    if source.len() < 2 || !source[0].contains('|') || !source[1].contains('-') {
        return 0;
    }
    let (head, marks) = (cells(source[0]), cells(source[1]));
    let is_mark = |c: &String| c.contains('-') && c.trim_matches(':').chars().all(|x| x == '-');
    if marks.len() != head.len() || !marks.iter().all(is_mark) {
        return 0;
    }
    let columns = head.len();
    let taken = 2 + source[2..].iter().take_while(|l| l.contains('|')).count();
    let rows: Vec<Vec<Chars>> = std::iter::once(source[0])
        .chain(source[2..taken].iter().copied())
        .enumerate()
        .map(|(n, row)| {
            let style = if n == 0 { fg(p.fg).add_modifier(Modifier::BOLD) } else { fg(p.fg) };
            let mut row: Vec<Chars> = cells(row).iter().map(|c| inline(c, style, p)).collect();
            row.resize(columns, vec![]);
            row
        })
        .collect();
    let mut widths: Vec<usize> = (0..columns).map(|k| rows.iter().map(|r| chars_width(&r[k])).max().unwrap_or(0).max(1)).collect();
    let room = max.saturating_sub(3 * (columns - 1));
    // The widest columns give way first.
    while widths.iter().sum::<usize>() > room {
        let widest = (0..columns).max_by_key(|k| widths[*k]).unwrap_or(0);
        if widths[widest] <= 4 {
            return 0;
        }
        widths[widest] -= 1;
    }
    for (n, row) in rows.iter().enumerate() {
        let wrapped: Vec<Vec<Chars>> = row.iter().zip(&widths).map(|(c, w)| wrap(c, *w)).collect();
        for k in 0..wrapped.iter().map(Vec::len).max().unwrap_or(1) {
            let mut line = vec![];
            for (column, cell) in wrapped.iter().enumerate() {
                if column > 0 {
                    line.push(Span::styled(" │ ", fg(p.line)));
                }
                let empty = vec![];
                let text = cell.get(k).unwrap_or(&empty);
                let free = widths[column].saturating_sub(chars_width(text));
                let left = match (marks[column].starts_with(':'), marks[column].ends_with(':')) {
                    (true, true) => free / 2,
                    (false, true) => free,
                    _ => 0,
                };
                line.push(Span::raw(" ".repeat(left)));
                line.extend(spans(text));
                line.push(Span::raw(" ".repeat(free - left)));
            }
            out.push(Line::from(line));
        }
        if n == 0 {
            let rule: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
            out.push(Line::styled(rule.join("─┼─"), fg(p.line)));
        }
    }
    taken
}

/// Code on a band of its own, its language in the corner. No frame: the
/// code stays clean when it is selected with the mouse.
fn code_lines(out: &mut Vec<Line<'static>>, code: &str, lang: &str, max: usize, p: &Palette) {
    let bg = p.code_bg();
    let band = Style::default().bg(bg);
    let room = max.saturating_sub(2).max(1);
    if !lang.is_empty() {
        let label = super::text::clip(lang, room);
        out.push(Line::from(vec![Span::styled(" ".repeat(max.saturating_sub(super::text::width(&label) + 1)), band), Span::styled(format!("{label} "), band.fg(p.muted))]));
    }
    // Without a band or highlighting the colour alone sets code apart.
    let code = code.replace('\t', "    ").replace('\r', "");
    let tokens = code::tokens(&code, lang);
    let plain = if bg == Color::Reset || tokens.len() == 1 { p.aqua } else { p.fg };
    let mut line = Chars::new();
    let mut used = 0;
    let mut finish = |line: &mut Chars, used: &mut usize| {
        let mut all = vec![Span::styled(" ", band)];
        all.extend(spans(line));
        all.push(Span::styled(" ".repeat((max.saturating_sub(1)).saturating_sub(*used)), band));
        out.push(Line::from(all));
        line.clear();
        *used = 0;
    };
    for (kind, text) in tokens {
        let style = band.fg(match kind {
            Token::Plain => plain,
            Token::Keyword => p.accent,
            Token::Str => p.green,
            Token::Number => p.orange,
            Token::Comment => p.muted,
        });
        for c in text.chars() {
            if c == '\n' {
                finish(&mut line, &mut used);
                continue;
            }
            let w = width_of(c);
            if used + w > room {
                finish(&mut line, &mut used);
            }
            line.push((c, style));
            used += w;
        }
    }
    finish(&mut line, &mut used);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::look::Theme;

    fn shown(text: &str, max: usize) -> Vec<String> {
        lines(text, max, &Theme::Gruvbox.palette()).iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect::<String>().trim_end().to_string()).collect()
    }
    fn styled(text: &str, part: &str) -> Style {
        let all = lines(text, 80, &Theme::Gruvbox.palette());
        all.iter().flat_map(|l| &l.spans).find(|s| s.content == part).unwrap_or_else(|| panic!("no span {part:?}: {all:?}")).style
    }

    #[test]
    fn inline_marks_become_styles_and_unpaired_ones_stay() {
        assert_eq!(shown("a **bold** and `x*y*z` ~~old~~", 80), ["a bold and x*y*z old"]);
        assert!(styled("a **bold** b", "bold").add_modifier.contains(Modifier::BOLD));
        assert!(styled("a *it* b", "it").add_modifier.contains(Modifier::ITALIC));
        assert_eq!(styled("a `code` b", "code").fg, Some(Theme::Gruvbox.palette().aqua));
        for same in ["2 * 3 * 4", "snake_case_name", "an open **mark", "an open `tick", r"D:\dir\file", "[not a link]", "a ~ b"] {
            assert_eq!(shown(same, 80), [same]);
        }
        assert_eq!(shown(r"\*plain\*", 80), ["*plain*"]);
        assert_eq!(shown("see [docs](https://a.b)", 80), ["see docs (https://a.b)"]);
    }

    #[test]
    fn headings_lists_quotes_and_rules() {
        assert_eq!(shown("text\n## Title\n\n\n\nmore", 40), ["text", "", "Title", "", "more"], "a heading stands apart, blank lines fold");
        assert_eq!(shown("- one two three\n  - in\n10. ten\n- [x] did\n- [ ] will", 11), ["• one two", "  three", "  • in", "10. ten", "√ did", "□ will"]);
        assert_eq!(shown("> quoted text", 10), ["│ quoted", "│ text"]);
        assert_eq!(shown("---", 5), ["─────"]);
        assert_eq!(shown("#hashtag\n-5", 20), ["#hashtag", "-5"], "without the space it is text");
    }

    #[test]
    fn tables_are_aligned_and_shrink_to_the_column() {
        let text = "| File | Lines |\n|---|---:|\n| a.rs | 7 |\n| `x|y` | 1200 |\nafter";
        assert_eq!(shown(text, 40), ["File │ Lines", "─────┼──────", "a.rs │     7", "x|y  │  1200", "after"]);
        let wide = "| A | B |\n|---|---|\n| one two three four | five six seven |";
        for max in 11..40 {
            for line in lines(wide, max, &Theme::Gruvbox.palette()) {
                assert!(line.width() <= max, "{max}: {line:?}");
            }
        }
        assert_eq!(shown("a | b\nc", 20), ["a | b", "c"], "no rule under it, no table");
    }

    #[test]
    fn code_is_highlighted_on_a_band() {
        let text = "Do:\n```rust\nfn main() {\n\tlet x = 1;\n}\n```\nend";
        assert_eq!(shown(text, 20), ["Do:", "               rust", " fn main() {", "     let x = 1;", " }", "end"]);
        let p = Theme::Gruvbox.palette();
        assert_eq!(styled(text, "fn"), Style::default().fg(p.accent).bg(p.code_bg()));
        assert_eq!(shown("```\nstill com", 20), [" still com"], "an open fence, still streaming");
        for line in lines(&format!("```\n{}\n```", "длинная строка ".repeat(9)), 30, &p) {
            assert_eq!(line.width(), 30);
        }
    }

    /// Whatever arrives half-way through a stream is drawn within the column.
    #[test]
    fn every_prefix_of_an_answer_fits() {
        let text = "# T\n\n**жирный** _и_ `код`\n\n1. а\n   - б\n\n|а|б|\n|-|:-:|\n|1|[x](y)|\n\n```py\nprint('日本')\n```\n> ц\n***\n~~з~~ \\";
        let p = Theme::Nord.palette();
        for (end, _) in text.char_indices() {
            for max in [1, 7, 30] {
                for line in lines(&text[..end], max, &p) {
                    assert!(max < 7 || line.width() <= max, "{end} {max}: {line:?}");
                }
            }
        }
    }
}
