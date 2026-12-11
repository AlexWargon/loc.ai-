use crate::{attachments::Attachment, i18n::tr, theme};
use base64::Engine;
use eframe::egui::{self, RichText};
use std::sync::mpsc::{self, Receiver};

struct Decoded {
    image: egui::ColorImage,
    original: egui::Vec2,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn viewer_loads_in_background_and_wheel_and_drag_control_image() {
        let ctx = egui::Context::default();
        let file = crate::attachments::from_rgba(1000, 500, vec![255; 1000 * 500 * 4]).unwrap();
        let mut viewer = ImageViewer::default();
        viewer.open(&file, &ctx);
        let mut time = 0.0;
        let mut frame = |viewer: &mut ImageViewer, events: Vec<egui::Event>| {
            time += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 700.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| viewer.show(ctx),
            )
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while viewer.texture.is_none() && std::time::Instant::now() < deadline {
            frame(&mut viewer, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(viewer.texture.is_some(), "background image load");
        let output = frame(&mut viewer, vec![]);
        let texture = viewer.texture.as_ref().unwrap().id();
        fn center(shape: &egui::Shape, texture: egui::TextureId) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| center(s, texture)),
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => {
                    Some(mesh.calc_bounds().center())
                }
                _ => None,
            }
        }
        let pos = output
            .shapes
            .iter()
            .find_map(|s| center(&s.shape, texture))
            .unwrap();
        let before = viewer.zoom;
        frame(
            &mut viewer,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 120.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(viewer.zoom > before, "wheel should zoom image");
        assert!(!viewer.fit);
        viewer.zoom_at(2.0, egui::Vec2::ZERO);
        viewer.pan = egui::Vec2::ZERO;
        frame(
            &mut viewer,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        frame(
            &mut viewer,
            vec![egui::Event::PointerMoved(pos + egui::vec2(40.0, 20.0))],
        );
        assert!(viewer.pan.x > 0.0, "drag should move zoomed image");
    }
    #[test]
    fn zoom_keeps_pointer_anchor_and_pan_stays_inside_image() {
        let mut viewer = ImageViewer {
            original: egui::vec2(1000.0, 500.0),
            fit: true,
            ..Default::default()
        };
        let canvas = egui::vec2(500.0, 300.0);
        viewer.fit_to(canvas);
        assert_eq!(viewer.zoom, 0.5);
        let anchor = egui::vec2(50.0, 20.0);
        let before = (anchor - viewer.pan) / viewer.zoom;
        viewer.zoom_at(1.0, anchor);
        assert!(((anchor - viewer.pan) / viewer.zoom - before).length() < 0.001);
        viewer.pan = egui::vec2(10000.0, -10000.0);
        viewer.clamp_pan(canvas);
        assert_eq!(viewer.pan, egui::vec2(250.0, -100.0));
        viewer.fit_to(canvas);
        assert_eq!(viewer.pan, egui::Vec2::ZERO);
        viewer.zoom_at(0.0, egui::Vec2::ZERO);
        assert_eq!(viewer.zoom, 0.02);
        viewer.zoom_at(1000.0, egui::Vec2::ZERO);
        assert_eq!(viewer.zoom, 16.0);
    }
    #[test]
    fn decodes_saved_image_instead_of_thumbnail_and_respects_texture_limit() {
        let file = crate::attachments::from_rgba(320, 200, vec![255; 320 * 200 * 4]).unwrap();
        let full = decode(file.image_data.as_ref().unwrap(), 8192).unwrap();
        assert_eq!(full.image.size, [320, 200]);
        let preview = decode(file.preview_png.as_ref().unwrap(), 8192).unwrap();
        assert!(preview.image.size[0] < full.image.size[0]);
        let limited = decode(file.image_data.as_ref().unwrap(), 128).unwrap();
        assert_eq!(limited.original, egui::vec2(320.0, 200.0));
        assert_eq!(limited.image.size, [128, 80]);
        assert!(decode("not an image", 2048).is_err());
    }
}
#[derive(Default)]
pub struct ImageViewer {
    open: bool,
    name: String,
    pending: Option<Receiver<Result<Decoded, String>>>,
    texture: Option<egui::TextureHandle>,
    original: egui::Vec2,
    zoom: f32,
    fit: bool,
    pan: egui::Vec2,
    error: Option<String>,
    preview_only: bool,
}
fn decode(payload: &str, max_side: u32) -> Result<Decoded, String> {
    let encoded = payload.split_once(',').map_or(payload, |(_, data)| data);
    if encoded.len() > 24 * 1024 * 1024 {
        return Err("Image data exceeds 24 MiB".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|e| e.to_string())?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let mut image = reader.decode().map_err(|e| e.to_string())?;
    let original = egui::vec2(image.width() as f32, image.height() as f32);
    if image.width().max(image.height()) > max_side {
        image = image.resize(max_side, max_side, image::imageops::FilterType::Lanczos3);
    }
    let image = image.to_rgba8();
    Ok(Decoded {
        original,
        image: egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ),
    })
}
impl ImageViewer {
    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn open(&mut self, file: &Attachment, ctx: &egui::Context) {
        *self = Self {
            open: true,
            name: file.name.clone(),
            zoom: 1.0,
            fit: true,
            preview_only: file.image_data.is_none(),
            ..Default::default()
        };
        let Some(payload) = file
            .image_data
            .as_ref()
            .or(file.preview_png.as_ref())
            .cloned()
        else {
            self.error = Some("Изображение не сохранено в этом чате".into());
            return;
        };
        let max_side = ctx.input(|i| i.max_texture_side).clamp(1, 8192) as u32;
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let ctx = ctx.clone();
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("image-viewer-canvas")));
        std::thread::spawn(move || {
            let _ = tx.send(decode(&payload, max_side));
            ctx.request_repaint();
        });
    }
    fn zoom_at(&mut self, zoom: f32, anchor: egui::Vec2) {
        let zoom = zoom.clamp(0.02, 16.0);
        self.pan = anchor - (anchor - self.pan) * (zoom / self.zoom.max(0.02));
        self.zoom = zoom;
        self.fit = false;
    }
    fn fit_to(&mut self, canvas: egui::Vec2) {
        self.zoom = (canvas.x / self.original.x.max(1.0))
            .min(canvas.y / self.original.y.max(1.0))
            .min(1.0)
            .clamp(0.02, 16.0);
        self.pan = egui::Vec2::ZERO;
    }
    fn clamp_pan(&mut self, canvas: egui::Vec2) {
        let limit = ((self.original * self.zoom - canvas) * 0.5).max(egui::Vec2::ZERO);
        self.pan = self.pan.clamp(-limit, limit);
    }
    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let previous_zoom = self.zoom;
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    match result {
                        Ok(decoded) => {
                            self.original = decoded.original;
                            self.texture = Some(ctx.load_texture(
                                "image-viewer",
                                decoded.image,
                                egui::TextureOptions::LINEAR,
                            ));
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.error = Some("Не удалось открыть изображение".into());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50))
                }
            }
        }
        let colors = theme::current(ctx);
        let size = (ctx.content_rect().size() - egui::vec2(64.0, 90.0))
            .min(egui::vec2(1200.0, 900.0))
            .max(egui::vec2(220.0, 220.0));
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("image-viewer"))
            .frame(egui::Frame::new().fill(colors.panel).inner_margin(14).corner_radius(12).stroke(egui::Stroke::new(1.0, colors.line)))
            .backdrop_color(egui::Color32::from_black_alpha(190))
            .show(ctx, |ui| {
                ui.set_width(size.x);
                ui.style_mut().text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(theme::size::UI));
                ui.style_mut().text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(theme::size::UI));
                ui.horizontal(|ui| {
                    ui.add_sized([ui.available_width() - 42.0, 30.0], egui::Label::new(RichText::new(&self.name).strong()).truncate()).on_hover_text(&self.name);
                    close |= ui.add_sized([30.0, 30.0], egui::Button::new("×").frame(false)).on_hover_text(tr("Закрыть изображение · Esc")).clicked();
                });
                ui.add_enabled_ui(self.texture.is_some(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(self.zoom > 0.02, egui::Button::new("−")).on_hover_text(tr("Уменьшить")).clicked() { self.zoom_at(self.zoom / 1.25, egui::Vec2::ZERO); }
                        ui.label(format!("{:.0}%", self.zoom * 100.0));
                        if ui.add_enabled(self.zoom < 16.0, egui::Button::new("+")).on_hover_text(tr("Увеличить")).clicked() { self.zoom_at(self.zoom * 1.25, egui::Vec2::ZERO); }
                        if ui.button("100%").clicked() { self.zoom = 1.0; self.fit = false; self.pan = egui::Vec2::ZERO; }
                        if ui.button(tr("Вписать")).clicked() { self.fit = true; }
                        if self.original.x > 0.0 { ui.label(RichText::new(format!("{:.0} × {:.0} px", self.original.x, self.original.y)).color(colors.muted)); }
                        if self.preview_only { ui.label(tr("Сохранённое превью")); }
                    });
                });
                let (rect, response) = ui.allocate_exact_size(egui::vec2(size.x, (size.y - 115.0).max(100.0)), egui::Sense::click_and_drag());
                let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                painter.rect_filled(rect, 6, colors.bg);
                if self.texture.is_some() {
                    if self.fit { self.fit_to(rect.size()); }
                    if response.double_clicked() {
                        if self.fit { self.zoom_at(if self.zoom < 1.0 { 1.0 } else { 2.0 }, egui::Vec2::ZERO); }
                        else { self.fit = true; self.fit_to(rect.size()); }
                    }
                    if response.hovered() || response.dragged() {
                        let (factor, pointer) = ctx.input_mut(|i| {
                            let zoom = i.zoom_delta();
                            let wheel = i.smooth_scroll_delta.y;
                            i.smooth_scroll_delta = egui::Vec2::ZERO;
                            i.raw_scroll_delta = egui::Vec2::ZERO;
                            (if (zoom - 1.0).abs() > 0.001 { zoom } else { (wheel * 0.004).exp() }, i.pointer.hover_pos())
                        });
                        if (factor - 1.0).abs() > 0.0001 { self.zoom_at(self.zoom * factor, pointer.unwrap_or(rect.center()) - rect.center()); }
                        if response.dragged() { self.pan += response.drag_delta(); }
                        ctx.set_cursor_icon(if response.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
                    }
                    self.clamp_pan(rect.size());
                    let image_rect = egui::Rect::from_center_size(rect.center() + self.pan, self.original * self.zoom);
                    painter.image(self.texture.as_ref().unwrap().id(), image_rect, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                } else if let Some(error) = &self.error {
                    painter.text(rect.center(), egui::Align2::CENTER_CENTER, tr("Не удалось открыть изображение"), egui::FontId::proportional(theme::size::EMPHASIS), colors.text);
                    response.on_hover_text(tr(error));
                } else {
                    ui.put(egui::Rect::from_center_size(rect.center(), egui::vec2(30.0, 30.0)), egui::Spinner::new());
                }
                ui.add(egui::Label::new(RichText::new(tr("Колесо — масштаб · перетаскивание — перемещение · двойной клик — вписать / увеличить")).size(theme::size::SMALL).color(colors.muted)).wrap());
            });
        if self.zoom != previous_zoom {
            ctx.request_repaint();
        }
        if close || modal.should_close() {
            *self = Self::default();
        }
    }
}
