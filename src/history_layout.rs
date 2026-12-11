//! Remember measured message geometry so scrolling does not rebuild hidden Markdown.
use eframe::egui;
use std::collections::HashMap;

#[derive(Clone, Default)]
pub struct HistoryLayout {
    key: Option<(u32, u32, u32, bool, bool, bool)>,
    rows: HashMap<usize, (u64, f32)>,
    pub rendered: usize,
    pub skipped: usize,
}
impl HistoryLayout {
    #[cfg(test)]
    pub fn height(&self, index: usize) -> f32 {
        self.rows[&index].1
    }
    pub fn prepare(
        &mut self,
        width: f32,
        font: f32,
        zoom: f32,
        english: bool,
        busy: bool,
        connected: bool,
        count: usize,
    ) {
        let key = (
            width.to_bits(),
            font.to_bits(),
            zoom.to_bits(),
            english,
            busy,
            connected,
        );
        if self.key != Some(key) {
            self.rows.clear();
            self.key = Some(key);
        }
        self.rows.retain(|index, _| *index < count);
        self.rendered = 0;
        self.skipped = 0;
    }
    pub fn skip(&mut self, ui: &mut egui::Ui, index: usize, signature: u64) -> bool {
        let Some(&(old, height)) = self.rows.get(&index) else {
            return false;
        };
        if old != signature {
            return false;
        }
        let predicted =
            egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), height));
        // Prefill the next screenful as well, so fast scrolling stays ready.
        if predicted.intersects(ui.clip_rect().expand(300.0)) {
            return false;
        }
        ui.allocate_exact_size(predicted.size(), egui::Sense::hover());
        self.skipped += 1;
        true
    }
    pub fn measured(&mut self, index: usize, signature: u64, height: f32) {
        if height.is_finite() && height > 0.0 {
            self.rows.insert(index, (signature, height));
        }
        self.rendered += 1;
    }
}
