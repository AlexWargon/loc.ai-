//! Keep Unicode text/layout intact and replace only its monochrome glyph quads.
//! The atlas is rendered locally from the installed Segoe UI Emoji font.
use eframe::egui::{self, Color32, Rect, Shape};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
};

static INDEX: LazyLock<HashMap<char, [u32; 4]>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../desktop/emoji-atlas.json")).expect("emoji index")
});

fn supported(c: char) -> bool {
    c as u32 >= 0x2300 && INDEX.contains_key(&c)
}

fn decorate(shape: &mut Shape, texture: egui::TextureId, atlas: egui::Vec2) {
    if let Shape::Vec(shapes) = shape {
        for shape in shapes {
            decorate(shape, texture, atlas);
        }
        return;
    }
    let Shape::Text(text) = shape else { return };
    if text.angle != 0.0
        || !text
            .galley
            .rows
            .iter()
            .any(|r| r.glyphs.iter().any(|g| supported(g.chr)))
    {
        return;
    }
    let mut pictures = vec![];
    let galley = Arc::make_mut(&mut text.galley);
    for placed in &mut galley.rows {
        let origin = text.pos.to_vec2() + placed.pos.to_vec2();
        let row = Arc::make_mut(&mut placed.row);
        for n in 0..row.glyphs.len() {
            let glyph = row.glyphs[n];
            let Some(&[x, y, w, h]) = INDEX.get(&glyph.chr) else {
                continue;
            };
            // Leave unsupported joined sequences and skin tones intact rather
            // than painting a different, unmodified person over their text.
            let previous = n.checked_sub(1).map(|i| row.glyphs[i].chr);
            let next = row.glyphs.get(n + 1).map(|g| g.chr);
            let joined = |c: char| c == '\u{200d}' || ('\u{1f3fb}'..='\u{1f3ff}').contains(&c);
            if previous.is_some_and(joined) || next.is_some_and(joined) {
                continue;
            }
            let start = glyph.first_vertex as usize;
            let end = row
                .glyphs
                .get(n + 1)
                .map_or(row.visuals.glyph_vertex_range.end, |g| {
                    g.first_vertex as usize
                });
            if end < start + 4 || start + 4 > row.visuals.mesh.vertices.len() {
                continue;
            }
            let logical = glyph.logical_rect().translate(origin);
            let side = glyph.font_height.min(glyph.advance_width * 1.2);
            let scale = side / w.max(h) as f32;
            let rect = Rect::from_center_size(
                logical.center(),
                egui::vec2(w as f32 * scale, h as f32 * scale),
            );
            let uv = Rect::from_min_max(
                egui::pos2(x as f32 / atlas.x, y as f32 / atlas.y),
                egui::pos2((x + w) as f32 / atlas.x, (y + h) as f32 / atlas.y),
            );
            let mut mesh = egui::Mesh::with_texture(texture);
            mesh.add_rect_with_uv(rect, uv, Color32::WHITE.gamma_multiply(text.opacity_factor));
            pictures.push(Shape::mesh(mesh));
            // Degenerate triangles stay hidden even with override_text_color.
            let point = row.visuals.mesh.vertices[start].pos;
            for vertex in &mut row.visuals.mesh.vertices[start..start + 4] {
                vertex.pos = point;
            }
        }
    }
    if !pictures.is_empty() {
        let original = std::mem::replace(shape, Shape::Noop);
        let mut shapes = vec![original];
        shapes.extend(pictures);
        *shape = Shape::Vec(shapes);
    }
}

pub fn paint(ctx: &egui::Context) {
    let id = egui::Id::new("color-emoji-atlas");
    let texture = ctx
        .data_mut(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let image = image::load_from_memory(include_bytes!("../../desktop/emoji-atlas.png"))
                .expect("emoji atlas")
                .to_rgba8();
            let texture = ctx.load_texture(
                "color-emoji",
                egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            );
            ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
            texture
        });
    let layers: Vec<_> = ctx.memory(|m| m.layer_ids().collect());
    ctx.graphics_mut(|graphics| {
        for layer in layers {
            if let Some(list) = graphics.get_mut(layer) {
                for n in 0..list.next_idx().0 {
                    list.mutate_shape(egui::layers::ShapeIdx(n), |entry| {
                        decorate(&mut entry.shape, texture.id(), texture.size_vec2())
                    });
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn color_rendering_preserves_text_and_hides_only_emoji_quad() {
        let atlas =
            image::load_from_memory(include_bytes!("../../desktop/emoji-atlas.png")).unwrap();
        for &[x, y, w, h] in INDEX.values() {
            assert!(x + w <= atlas.width() && y + h <= atlas.height());
        }
        let [_, _, w, h] = INDEX[&'😊'];
        assert!(
            w as f32 / h as f32 > 0.8,
            "smiling face must not be cropped"
        );
        let ctx = egui::Context::default();
        let mut original = None;
        let _ = ctx.run(Default::default(), |ctx| {
            original = Some(ctx.fonts_mut(|f| {
                f.layout_no_wrap(
                    "Привет 😊!".into(),
                    egui::FontId::proportional(20.0),
                    Color32::WHITE,
                )
            }));
        });
        let original = original.unwrap();
        let mut shape = Shape::Text(egui::epaint::TextShape::new(
            egui::pos2(10.0, 20.0),
            original.clone(),
            Color32::WHITE,
        ));
        decorate(
            &mut shape,
            egui::TextureId::Managed(42),
            egui::vec2(atlas.width() as f32, atlas.height() as f32),
        );
        let Shape::Vec(shapes) = shape else {
            panic!("missing color image")
        };
        assert_eq!(shapes.len(), 2);
        let Shape::Text(text) = &shapes[0] else {
            panic!()
        };
        assert_eq!(text.galley.job.text, original.job.text);
        assert_eq!(text.galley.rect, original.rect);
        let row = &text.galley.rows[0];
        let glyph = row.glyphs.iter().find(|g| g.chr == '😊').unwrap();
        let start = glyph.first_vertex as usize;
        assert!(
            row.visuals.mesh.vertices[start..start + 4]
                .iter()
                .all(|v| v.pos == row.visuals.mesh.vertices[start].pos)
        );
        assert_ne!(
            original.rows[0].visuals.mesh.vertices[start + 1].pos,
            original.rows[0].visuals.mesh.vertices[start].pos
        );
    }
}
