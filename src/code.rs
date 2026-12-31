//! Fenced code blocks in answers: split out of the Markdown and drawn with
//! a header (language, copy), a readable monospace size and theme-coloured
//! highlighting.
use crate::theme::{self, Palette};
use eframe::egui::{self, Color32, FontId, RichText, text::LayoutJob, TextFormat};

#[derive(Debug, PartialEq)]
pub enum Segment<'a> {
    Markdown(&'a str),
    Code { lang: String, code: String, closed: bool },
}

/// Splits Markdown into prose and fenced code (``` or ~~~). An unclosed
/// fence (an answer still streaming) runs to the end.
pub fn split(text: &str) -> Vec<Segment<'_>> {
    let mut out = Vec::new();
    let mut prose_start = 0;
    let mut offset = 0;
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let start = offset;
        offset += line.len();
        let Some((fence, indent, lang)) = opening(line) else {
            continue;
        };
        if prose_start < start {
            out.push(Segment::Markdown(&text[prose_start..start]));
        }
        let mut code = String::new();
        let mut closed = false;
        while let Some(line) = lines.next() {
            offset += line.len();
            let trimmed = line.trim();
            if trimmed.starts_with(fence) && trimmed.chars().all(|c| c == fence.chars().next().unwrap()) {
                closed = true;
                break;
            }
            // Code inside a list item is indented like its fence.
            let strip = line.len() - line.trim_start_matches(' ').len();
            code.push_str(&line[strip.min(indent)..]);
        }
        if code.ends_with('\n') {
            code.pop();
            if code.ends_with('\r') {
                code.pop();
            }
        }
        out.push(Segment::Code { lang, code, closed });
        prose_start = offset;
    }
    if prose_start < text.len() {
        out.push(Segment::Markdown(&text[prose_start..]));
    }
    out
}
/// `(fence, indent, language)` when `line` opens a fenced block.
fn opening(line: &str) -> Option<(&'static str, usize, String)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = line.trim();
    let fence = if rest.starts_with("```") {
        "```"
    } else if rest.starts_with("~~~") {
        "~~~"
    } else {
        return None;
    };
    let info = rest.trim_start_matches(fence.chars().next().unwrap()).trim();
    if fence == "```" && info.contains('`') {
        return None;
    }
    let lang = info.split_whitespace().next().unwrap_or("").to_lowercase();
    Some((fence, indent, lang))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Token {
    Plain,
    Keyword,
    Str,
    Number,
    Comment,
}
struct Rules {
    line_comments: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    keywords: &'static [&'static str],
}
const C_LIKE: &[&str] = &[
    "fn", "let", "mut", "pub", "use", "mod", "impl", "struct", "enum", "trait", "match", "if", "else",
    "for", "while", "loop", "return", "break", "continue", "in", "as", "where", "const", "static",
    "self", "Self", "super", "crate", "async", "await", "move", "ref", "type", "dyn", "unsafe",
    "true", "false", "null", "nullptr", "None", "Some", "Ok", "Err", "function", "var", "class",
    "new", "this", "import", "export", "from", "default", "extends", "interface", "public",
    "private", "protected", "void", "int", "float", "double", "bool", "char", "string", "auto",
    "switch", "case", "try", "catch", "finally", "throw", "throws", "namespace", "using", "package",
    "func", "go", "defer", "chan", "map", "range", "struct", "typeof", "instanceof", "yield",
    "undefined", "readonly", "override", "virtual", "template", "typename", "include", "define",
];
const PYTHON: &[&str] = &[
    "def", "class", "return", "if", "elif", "else", "for", "while", "in", "not", "and", "or", "is",
    "import", "from", "as", "with", "try", "except", "finally", "raise", "pass", "break",
    "continue", "lambda", "yield", "global", "nonlocal", "True", "False", "None", "async", "await",
    "self", "assert", "del",
];
const SHELL: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "foreach", "in", "do", "done", "while", "function",
    "return", "case", "esac", "echo", "export", "local", "param", "try", "catch", "finally",
    "switch", "Write-Output", "Write-Host", "Get-ChildItem", "Set-Location", "Get-Content",
    "Set-Content", "New-Item", "Remove-Item", "Copy-Item", "Move-Item", "Test-Path", "cd", "ls",
    "cargo", "git", "npm", "pip", "python", "sudo",
];
const SQL: &[&str] = &[
    "select", "from", "where", "and", "or", "not", "insert", "into", "values", "update", "set",
    "delete", "create", "table", "drop", "alter", "join", "left", "right", "inner", "outer", "on",
    "group", "by", "order", "having", "limit", "as", "null", "is", "in", "distinct", "union",
    "primary", "key", "index", "SELECT", "FROM", "WHERE", "AND", "OR", "NOT", "INSERT", "INTO",
    "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "TABLE", "JOIN", "ON", "GROUP", "BY", "ORDER",
    "LIMIT", "AS", "NULL",
];
fn rules(lang: &str) -> Option<Rules> {
    Some(match lang {
        "rust" | "rs" | "c" | "h" | "cpp" | "c++" | "hpp" | "cs" | "csharp" | "java" | "kotlin" | "kt"
        | "go" | "js" | "javascript" | "jsx" | "ts" | "typescript" | "tsx" | "swift" | "dart"
        | "scala" | "php" | "glsl" | "hlsl" | "wgsl" => Rules {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            keywords: C_LIKE,
        },
        "python" | "py" => Rules { line_comments: &["#"], block_comment: None, keywords: PYTHON },
        "sh" | "bash" | "zsh" | "shell" | "console" | "powershell" | "ps1" | "ps" | "pwsh" | "bat"
        | "cmd" => Rules {
            line_comments: &["#", "REM ", "::"],
            block_comment: Some(("<#", "#>")),
            keywords: SHELL,
        },
        "sql" => Rules { line_comments: &["--"], block_comment: Some(("/*", "*/")), keywords: SQL },
        "toml" | "ini" | "yaml" | "yml" | "conf" => {
            Rules { line_comments: &["#", ";"], block_comment: None, keywords: &["true", "false", "null"] }
        }
        "json" => Rules { line_comments: &[], block_comment: None, keywords: &["true", "false", "null"] },
        "lua" => Rules {
            line_comments: &["--"],
            block_comment: None,
            keywords: &["local", "function", "end", "if", "then", "else", "elseif", "for", "while", "do", "return", "nil", "true", "false", "and", "or", "not", "in", "repeat", "until"],
        },
        _ => return None,
    })
}
/// Splits code into coloured tokens. Unknown languages stay plain.
pub(crate) fn tokens<'a>(code: &'a str, lang: &str) -> Vec<(Token, &'a str)> {
    let Some(rules) = rules(lang) else {
        return vec![(Token::Plain, code)];
    };
    let mut out: Vec<(Token, &str)> = Vec::new();
    let bytes = code.as_bytes();
    let mut spans: Vec<(Token, usize, usize)> = Vec::new();
    let mut i = 0;
    let mut plain = 0;
    let flush = |spans: &mut Vec<(Token, usize, usize)>, plain: usize, i: usize| {
        if plain < i {
            spans.push((Token::Plain, plain, i));
        }
    };
    while i < code.len() {
        let rest = &code[i..];
        if let Some((open, close)) = rules.block_comment {
            if rest.starts_with(open) {
                flush(&mut spans, plain, i);
                let end = rest[open.len()..].find(close).map(|n| i + open.len() + n + close.len()).unwrap_or(code.len());
                spans.push((Token::Comment, i, end));
                i = end;
                plain = i;
                continue;
            }
        }
        if rules.line_comments.iter().any(|c| rest.starts_with(c)) {
            flush(&mut spans, plain, i);
            let end = rest.find('\n').map(|n| i + n).unwrap_or(code.len());
            spans.push((Token::Comment, i, end));
            i = end;
            plain = i;
            continue;
        }
        let c = bytes[i];
        if c == b'"' || c == b'\'' || c == b'`' {
            // A Rust lifetime ('a) is not a string.
            let lifetime = c == b'\'' && rest.len() > 2 && rest.as_bytes()[2] != b'\'' && rest[1..].chars().next().is_some_and(|ch| ch.is_alphabetic()) && !rest[1..].contains('\'');
            if !lifetime {
                flush(&mut spans, plain, i);
                let mut j = i + 1;
                while j < code.len() {
                    let b = bytes[j];
                    if b == b'\\' {
                        j += 2;
                        continue;
                    }
                    if b == c || (b == b'\n' && c != b'`') {
                        j += 1;
                        break;
                    }
                    j += 1;
                }
                let end = j.min(code.len());
                spans.push((Token::Str, i, end));
                i = end;
                plain = i;
                continue;
            }
        }
        let starts_word = i == 0 || !is_word(bytes[i - 1]);
        if starts_word && c.is_ascii_digit() {
            flush(&mut spans, plain, i);
            let mut j = i;
            while j < code.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'.' || bytes[j] == b'_') {
                j += 1;
            }
            spans.push((Token::Number, i, j));
            i = j;
            plain = i;
            continue;
        }
        if starts_word && (c.is_ascii_alphabetic() || c == b'_' || c == b'$' || c == b'-') {
            let mut j = i;
            while j < code.len() && (is_word(bytes[j]) || bytes[j] == b'-' || bytes[j] == b'$') {
                j += 1;
            }
            let word = &code[i..j];
            if rules.keywords.contains(&word) {
                flush(&mut spans, plain, i);
                spans.push((Token::Keyword, i, j));
                plain = j;
            }
            i = j.max(i + 1);
            continue;
        }
        i += code[i..].chars().next().map_or(1, char::len_utf8);
    }
    flush(&mut spans, plain, code.len());
    for (kind, a, b) in spans {
        out.push((kind, &code[a..b]));
    }
    out
}
fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
pub fn highlight(code: &str, lang: &str, font: FontId, p: &Palette) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (kind, text) in tokens(code, lang) {
        let color = match kind {
            Token::Plain => p.text,
            Token::Keyword => p.accent,
            Token::Str => p.green,
            Token::Number => p.link,
            Token::Comment => p.muted,
        };
        let mut format = TextFormat::simple(font.clone(), color);
        if kind == Token::Comment {
            format.italics = true;
        }
        job.append(text, 0.0, format);
    }
    job.wrap.max_width = f32::INFINITY;
    job
}
/// Background of code: a step darker than the answer around it.
pub fn background(p: &Palette) -> Color32 {
    p.bg.lerp_to_gamma(Color32::BLACK, 0.28)
}
/// Highlighting language for a file name, by extension.
pub fn lang_of(path: &str) -> &'static str {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "py" => "python",
        "js" | "mjs" | "cjs" | "jsx" => "js",
        "ts" | "tsx" => "ts",
        "c" | "h" => "c",
        "cpp" | "hpp" | "cc" | "cxx" => "cpp",
        "cs" => "cs",
        "java" => "java",
        "kt" => "kotlin",
        "go" => "go",
        "lua" => "lua",
        "sql" => "sql",
        "ps1" | "psm1" => "powershell",
        "sh" | "bash" => "sh",
        "bat" | "cmd" => "bat",
        "toml" => "toml",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "ini" | "cfg" => "ini",
        _ => "",
    }
}
/// Appends highlighted `text` to `job`, every piece on `background`.
pub fn append_highlighted(job: &mut LayoutJob, text: &str, lang: &str, font: &FontId, p: &Palette, background: Color32) {
    for (kind, piece) in tokens(text, lang) {
        let color = match kind {
            Token::Plain => p.text,
            Token::Keyword => p.accent,
            Token::Str => p.green,
            Token::Number => p.link,
            Token::Comment => p.muted,
        };
        let mut format = TextFormat::simple(font.clone(), color);
        format.italics = kind == Token::Comment;
        format.background = background;
        job.append(piece, 0.0, format);
    }
}
/// Code lines with a muted line-number gutter.
pub fn numbered(lines: &[(usize, &str)], lang: &str, size: f32, p: &Palette) -> LayoutJob {
    let font = FontId::monospace(size);
    let width = lines.iter().map(|(n, _)| n.to_string().len()).max().unwrap_or(1);
    let mut job = LayoutJob::default();
    for (k, (n, text)) in lines.iter().enumerate() {
        job.append(&format!("{n:>width$}  "), 0.0, TextFormat::simple(font.clone(), p.muted.gamma_multiply(0.6)));
        append_highlighted(&mut job, text, lang, &font, p, Color32::TRANSPARENT);
        if k + 1 < lines.len() {
            job.append("\n", 0.0, TextFormat::simple(font.clone(), p.text));
        }
    }
    job.wrap.max_width = f32::INFINITY;
    job
}
/// A code panel: header (title, extra labels, copy) over a scrolled body.
pub fn panel(
    ui: &mut egui::Ui,
    id: egui::Id,
    title: &str,
    extra: impl FnOnce(&mut egui::Ui),
    copy: Option<&str>,
    max_height: Option<f32>,
    body: LayoutJob,
) {
    let p = theme::current(ui.ctx());
    egui::Frame::new()
        .fill(background(&p))
        .stroke(egui::Stroke::new(1.0, p.line))
        .corner_radius(9)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Frame::new()
                .fill(p.panel)
                .corner_radius(egui::CornerRadius { nw: 9, ne: 9, sw: 0, se: 0 })
                .inner_margin(egui::Margin { left: 14, right: 8, top: 4, bottom: 4 })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(RichText::new(title).font(FontId::monospace(theme::size::CAPTION)).color(p.muted));
                        extra(ui);
                        if let Some(code) = copy {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let copied_id = id.with("copied");
                                let copied = ui.ctx().data(|d| d.get_temp::<f64>(copied_id)).is_some_and(|t| ui.ctx().input(|i| i.time) - t < 1.5);
                                let label = if copied { crate::i18n::tr("Copied") } else { crate::i18n::tr("Copy") };
                                let button = egui::Button::new(RichText::new(label).size(theme::size::CAPTION).color(if copied { p.green } else { p.muted })).frame(false);
                                if ui.add(button).clicked() {
                                    ui.ctx().copy_text(code.to_string());
                                    let now = ui.ctx().input(|i| i.time);
                                    ui.ctx().data_mut(|d| d.insert_temp(copied_id, now));
                                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(1600));
                                }
                            });
                        }
                    });
                });
            ui.painter().hline(ui.min_rect().x_range(), ui.min_rect().bottom(), egui::Stroke::new(1.0, p.line));
            // Laid out up front: the scroll area gets its real height on the
            // first frame, so an idle window never shows a clipped block.
            let galley = ui.painter().layout_job(body);
            let height = galley.size().y + 18.0;
            let scroll = match max_height {
                Some(h) => egui::ScrollArea::both().max_height(h).min_scrolled_height(height.min(h)),
                None => egui::ScrollArea::horizontal(),
            };
            scroll.id_salt(id.with("scroll")).auto_shrink([false, true]).show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin { left: 14, right: 14, top: 8, bottom: 10 })
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(galley).selectable(true));
                    });
            });
        });
}
/// One fenced block: header with the language and a copy button, then the
/// code, scrolled sideways instead of wrapped.
pub fn block(ui: &mut egui::Ui, id: egui::Id, lang: &str, code: &str, font_size: f32) {
    let p = theme::current(ui.ctx());
    let size = (font_size * 0.8).clamp(12.0, 20.0);
    let name = if lang.is_empty() { crate::i18n::tr("code").to_string() } else { lang.to_string() };
    panel(ui, id, &name, |_| {}, Some(code), None, highlight(code, lang, FontId::monospace(size), &p));
    ui.add_space(6.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fences_are_split_from_prose_including_unclosed_and_indented_ones() {
        let text = "Intro\n```rust\nfn a() {}\n```\nMiddle\n  ~~~\n  x = 1\n  ~~~\nTail ```inline``` stays\n```py\nprint(1)";
        let parts = split(text);
        assert_eq!(parts[0], Segment::Markdown("Intro\n"));
        assert_eq!(parts[1], Segment::Code { lang: "rust".into(), code: "fn a() {}".into(), closed: true });
        assert_eq!(parts[2], Segment::Markdown("Middle\n"));
        assert_eq!(parts[3], Segment::Code { lang: "".into(), code: "x = 1".into(), closed: true });
        assert_eq!(parts[4], Segment::Markdown("Tail ```inline``` stays\n"));
        assert_eq!(parts[5], Segment::Code { lang: "py".into(), code: "print(1)".into(), closed: false });
        assert_eq!(split("plain"), vec![Segment::Markdown("plain")]);
    }
    #[test]
    fn highlighting_marks_keywords_strings_numbers_and_comments() {
        let t = tokens("let x = \"hi\"; // note\nfn f<'a>() -> u8 { 42 }", "rust");
        let find = |s: &str| t.iter().find(|(_, x)| *x == s).map(|(k, _)| *k);
        assert_eq!(find("let"), Some(Token::Keyword));
        assert_eq!(find("\"hi\""), Some(Token::Str));
        assert_eq!(find("// note"), Some(Token::Comment));
        assert_eq!(find("42"), Some(Token::Number));
        assert_eq!(find("fn"), Some(Token::Keyword));
        // Nothing is lost or reordered.
        let joined: String = t.iter().map(|(_, s)| *s).collect();
        assert_eq!(joined, "let x = \"hi\"; // note\nfn f<'a>() -> u8 { 42 }");
        let py: String = tokens("# c\nx = 'é' # ж", "python").iter().map(|(_, s)| *s).collect();
        assert_eq!(py, "# c\nx = 'é' # ж");
        assert_eq!(tokens("anything", "brainfuck"), vec![(Token::Plain, "anything")]);
    }
}
