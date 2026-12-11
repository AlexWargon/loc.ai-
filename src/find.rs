use eframe::egui::{self, Color32, Rect, Shape};

#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    pub count: usize,
    pub focus: bool,
    pub jump: bool,
    pub chat: Option<u64>,
}
impl Find {
    pub fn sync(&mut self, chat: u64) {
        if self.chat != Some(chat) {
            self.chat = Some(chat);
            self.selected = 0;
            self.count = 0;
            self.jump = true;
        }
    }
    pub fn step(&mut self, backwards: bool) {
        if self.count == 0 {
            return;
        }
        self.selected = if backwards {
            (self.selected + self.count - 1) % self.count
        } else {
            (self.selected + 1) % self.count
        };
        self.jump = true;
    }
    pub fn changed(&mut self) {
        self.selected = 0;
        self.count = 0;
        self.jump = true;
    }
}
pub struct Hit {
    pub rect: Rect,
}

fn ranges(text: &[char], query: &str) -> Vec<std::ops::Range<usize>> {
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return vec![];
    }
    let mut folded = Vec::new();
    let mut original = Vec::new();
    for (index, &ch) in text.iter().enumerate() {
        for lower in ch.to_lowercase() {
            folded.push(lower);
            original.push(index);
        }
    }
    let mut result = vec![];
    let mut offset = 0;
    while offset + needle.len() <= folded.len() {
        if folded[offset..offset + needle.len()] == needle {
            result.push(original[offset]..original[offset + needle.len() - 1] + 1);
            offset += needle.len();
        } else {
            offset += 1;
        }
    }
    result
}

// A disabled shadow layout provides every glyph's position, including text out
// of view. Discard its shapes, then paint highlights behind the normal Markdown.
pub fn highlight(
    ui: &mut egui::Ui,
    query: &str,
    selected: usize,
    base: usize,
    mut render: impl FnMut(&mut egui::Ui),
) -> Vec<Hit> {
    let ctx = ui.ctx().clone();
    let layer = ui.layer_id();
    let marker = ui.painter().add(Shape::Noop);
    let mut shadow = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("find-shadow")
            .max_rect(ui.available_rect_before_wrap())
            .layout(*ui.layout()),
    );
    shadow.disable();
    shadow.set_clip_rect(Rect::EVERYTHING);
    let start = ctx.graphics(|g| g.get(layer).unwrap().next_idx().0);
    render(&mut shadow);
    let text_shapes = ctx.graphics_mut(|g| {
        let list = g.get_mut(layer).unwrap();
        let end = list.next_idx().0;
        let mut texts = vec![];
        for entry in list.all_entries().skip(start) {
            if let Shape::Text(t) = &entry.shape {
                texts.push(t.clone());
            }
        }
        for index in start..end {
            list.reset_shape(egui::layers::ShapeIdx(index));
        }
        texts
    });
    let mut chars = vec![];
    let mut boxes: Vec<Option<Rect>> = vec![];
    for shape in text_shapes {
        let first = shape.galley.rows.first().and_then(|r| {
            r.glyphs.first().map(|g| {
                g.logical_rect()
                    .translate(shape.pos.to_vec2() + r.pos.to_vec2())
            })
        });
        let previous = boxes.iter().rev().flatten().next().copied();
        if let (Some(previous), Some(first)) = (previous, first) {
            if first.top() > previous.bottom() + 3.0
                && chars.last().is_some_and(|c: &char| !c.is_whitespace())
            {
                chars.push('\n');
                boxes.push(None);
            }
        }
        for row in &shape.galley.rows {
            for glyph in &row.glyphs {
                chars.push(glyph.chr);
                boxes.push(Some(
                    glyph
                        .logical_rect()
                        .translate(shape.pos.to_vec2() + row.pos.to_vec2()),
                ));
            }
            if row.ends_with_newline {
                chars.push('\n');
                boxes.push(None);
            }
        }
    }
    let colors = crate::theme::current(&ctx);
    let mut highlights = vec![];
    let mut hits = vec![];
    for range in ranges(&chars, query) {
        let mut lines: Vec<Rect> = vec![];
        for rect in boxes[range].iter().flatten() {
            if let Some(last) = lines.last_mut() {
                if (last.top() - rect.top()).abs() < 3.0 && rect.left() <= last.right() + 4.0 {
                    *last = last.union(*rect);
                    continue;
                }
            }
            lines.push(*rect);
        }
        let Some(rect) = lines.iter().copied().reduce(Rect::union) else {
            continue;
        };
        let active = base + hits.len() == selected;
        for line in lines {
            let fill = Color32::from_rgba_unmultiplied(
                colors.accent.r(),
                colors.accent.g(),
                colors.accent.b(),
                if active { 110 } else { 48 },
            );
            highlights.push(Shape::rect_filled(line.expand(1.0), 2, fill));
            if active {
                highlights.push(Shape::rect_stroke(
                    line.expand(1.0),
                    2,
                    egui::Stroke::new(1.0, colors.accent),
                    egui::StrokeKind::Inside,
                ));
            }
        }
        hits.push(Hit { rect });
    }
    ui.painter().set(marker, Shape::Vec(highlights));
    render(ui);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cyrillic_and_unicode_expansions_keep_original_ranges() {
        assert_eq!(
            ranges(&"Привет ПРИВЕТ".chars().collect::<Vec<_>>(), "привет"),
            vec![0..6, 7..13]
        );
        assert_eq!(ranges(&"İX".chars().collect::<Vec<_>>(), "x"), vec![1..2]);
        assert!(ranges(&['a'], "").is_empty());
    }
    #[test]
    fn navigation_wraps_and_handles_empty_results() {
        let mut find = Find::default();
        find.count = 3;
        find.step(true);
        assert_eq!(find.selected, 2);
        find.step(false);
        assert_eq!(find.selected, 0);
        find.changed();
        find.step(true);
        assert_eq!(find.selected, 0);
        find.sync(42);
        assert_eq!(find.chat, Some(42));
    }
}
