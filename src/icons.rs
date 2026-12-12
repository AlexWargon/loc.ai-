use eframe::egui::{self, Color32};
use std::time::Duration;

use super::theme;

pub fn star(ui: &mut egui::Ui, size: f32) {
    let colors = theme::current(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let c = rect.center();
    for n in 0..10 {
        let a = n as f32 * std::f32::consts::TAU / 10.0;
        let d = egui::vec2(a.cos(), a.sin());
        ui.painter().line_segment(
            [c + d * size * 0.15, c + d * size * 0.43],
            egui::Stroke::new(1.7, colors.accent),
        );
    }
}
/// 0…1: how shut the robot skull's eyes are at time `t` seconds — open most
/// of the time, blinking for a fifth of a second every three seconds.
fn blink(t: f32) -> f32 {
    let phase = t.rem_euclid(3.0);
    if phase >= 2.85 {
        ((phase - 2.85) / 0.15 * std::f32::consts::PI).sin()
    } else {
        0.0
    }
}
/// The icon drawn beside the model name in the chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ModelIcon {
    #[default]
    Skull,
    Robot,
    Cat,
    Cube,
}
impl ModelIcon {
    pub const ALL: [Self; 4] = [Self::Skull, Self::Robot, Self::Cat, Self::Cube];
    pub fn label(self) -> &'static str {
        match self {
            Self::Skull => "Череп",
            Self::Robot => "Робот",
            Self::Cat => "Кот",
            Self::Cube => "Куб",
        }
    }
}
/// The little icon beside the model name. It moves (bobbing at 12 frames
/// per second, eyes blinking, the cat's tail wagging, the cube turning) only
/// while `live` — the answer is being written — so an idle window does not
/// repaint. Otherwise it is drawn still.
pub fn model_icon(ui: &mut egui::Ui, size: f32, icon: ModelIcon, live: bool) {
    let ctx = ui.ctx().clone();
    let colors = theme::current(&ctx);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let animated = live && crate::motion::enabled(&ctx);
    if animated {
        ctx.request_repaint_after(Duration::from_millis(83));
    }
    // Time quantised to 12 fps, so the motion steps instead of sliding.
    let t = if animated { (ctx.input(|i| i.time) as f32 * 12.0).floor() / 12.0 } else { 0.0 };
    let bob = (t * 2.0).sin() * size * 0.06;
    let c = rect.center() + egui::vec2(0.0, bob);
    let stroke = egui::Stroke::new(1.7, colors.accent);
    let p = ui.painter();
    let shut = blink(t);
    let eye_r = size * 0.075;
    match icon {
        ModelIcon::Robot => {
            // Robot head: rounded square, side bolts, a visor with eyes.
            let half = size * 0.34;
            let head = c + egui::vec2(0.0, size * 0.06);
            let rect_head = egui::Rect::from_center_size(head, egui::vec2(half * 2.0, half * 1.8));
            p.add(egui::Shape::rect_stroke(rect_head, size * 0.09, stroke, egui::StrokeKind::Middle));
            // Antenna: stem from the top, ball on the end.
            p.line_segment([head + egui::vec2(0.0, -half * 0.9), head + egui::vec2(0.0, -size * 0.44)], stroke);
            p.circle(head + egui::vec2(0.0, -size * 0.48), size * 0.05, colors.accent, egui::Stroke::NONE);
            // Side bolts.
            for side in [-1.0f32, 1.0] {
                p.line_segment([head + egui::vec2(side * half, 0.0), head + egui::vec2(side * (half + size * 0.08), 0.0)], stroke);
            }
            // Visor: a horizontal band across the head.
            let visor_y = head.y - half * 0.15;
            p.line_segment([egui::pos2(rect_head.left() + size * 0.06, visor_y), egui::pos2(rect_head.right() - size * 0.06, visor_y)], stroke);
            // Eyes: squares that squash into lines while blinking.
            for x in [-size * 0.15, size * 0.15] {
                let eye = head + egui::vec2(x, -half * 0.15);
                let ry = eye_r * (1.0 - 0.85 * shut);
                if ry < 0.5 {
                    p.line_segment([eye + egui::vec2(-eye_r, 0.0), eye + egui::vec2(eye_r, 0.0)], stroke);
                } else {
                    let mut points = Vec::with_capacity(5);
                    for k in 0..=4 {
                        let a = k as f32 * std::f32::consts::TAU / 4.0 + std::f32::consts::FRAC_PI_4;
                        points.push(eye + egui::vec2(a.cos() * eye_r, a.sin() * ry));
                    }
                    p.add(egui::Shape::closed_line(points, stroke));
                }
            }
            // Mouth: a short grille of verticals under the visor.
            let mouth_y = head.y + half * 0.45;
            p.line_segment([head + egui::vec2(-size * 0.16, mouth_y), head + egui::vec2(size * 0.16, mouth_y)], stroke);
            for x in [-size * 0.08, 0.0, size * 0.08] {
                p.line_segment([head + egui::vec2(x, mouth_y), head + egui::vec2(x, mouth_y + size * 0.07)], stroke);
            }
        }
        ModelIcon::Cat => {
            // Cat: round head, big triangular ears, big eyes with pupils, whiskers, wagging tail.
            let r = size * 0.32;
            let head = c + egui::vec2(0.0, size * 0.10);
            // Ears: two large triangles, tips pointing up and outward.
            for side in [-1.0f32, 1.0] {
                let base_l = head + egui::vec2(side * r * 0.65, -r * 0.75);
                let base_r = head + egui::vec2(side * r * 1.05, -r * 0.55);
                let tip = head + egui::vec2(side * r * 1.05, -r * 1.45);
                p.line_segment([base_l, tip], stroke);
                p.line_segment([base_r, tip], stroke);
                p.line_segment([base_l, base_r], stroke);
                // Inner ear: a short diagonal line for depth.
                let inner = base_l.lerp(tip, 0.35);
                let inner2 = base_r.lerp(tip, 0.35);
                p.line_segment([inner, inner2], stroke);
            }
            // Head: round.
            p.circle(head, r, Color32::TRANSPARENT, stroke);
            // Eyes: large circles that squash into lines while blinking.
            let eye_r = size * 0.10;
            let pupil_dx = (t * 0.5).sin() * eye_r * 0.2;
            for x in [-size * 0.13, size * 0.13] {
                let eye = head + egui::vec2(x, -r * 0.15);
                let ry = eye_r * (1.0 - 0.85 * shut);
                if ry < 0.5 {
                    p.line_segment([eye + egui::vec2(-eye_r, 0.0), eye + egui::vec2(eye_r, 0.0)], stroke);
                } else {
                    let mut points = Vec::with_capacity(17);
                    for k in 0..=16 {
                        let a = k as f32 * std::f32::consts::TAU / 16.0;
                        points.push(eye + egui::vec2(a.cos() * eye_r, a.sin() * ry));
                    }
                    p.add(egui::Shape::closed_line(points, stroke));
                    // Pupil: a small filled circle that drifts slightly.
                    let pupil = eye + egui::vec2(pupil_dx, 0.0);
                    p.circle(pupil, eye_r * 0.4, colors.accent, egui::Stroke::NONE);
                }
            }
            // Nose: a small downward triangle between the eyes.
            let nose = head + egui::vec2(0.0, r * 0.15);
            p.line_segment([nose + egui::vec2(-size * 0.05, 0.0), nose + egui::vec2(size * 0.05, 0.0)], stroke);
            p.line_segment([nose + egui::vec2(-size * 0.05, 0.0), nose + egui::vec2(0.0, size * 0.06)], stroke);
            p.line_segment([nose + egui::vec2(size * 0.05, 0.0), nose + egui::vec2(0.0, size * 0.06)], stroke);
            // Whiskers: three lines on each side, fanning outward and down.
            for side in [-1.0f32, 1.0] {
                let wx = head.x + side * r * 0.35;
                for dy in [-0.04f32, 0.0, 0.04] {
                    p.line_segment([egui::pos2(wx, nose.y + dy * size), egui::pos2(wx + side * size * 0.28, nose.y + (dy + 0.02) * size)], stroke);
                }
            }
            // Mouth: two small arcs forming a "w" shape.
            let mouth_y = nose.y + size * 0.08;
            for side in [-1.0f32, 1.0] {
                let mut points = Vec::with_capacity(5);
                for k in 0..=4 {
                    let a = k as f32 * std::f32::consts::PI / 4.0;
                    points.push(egui::pos2(head.x + side * size * 0.06 * (k as f32 / 4.0 - 0.5) * 2.0, mouth_y + a.sin() * size * 0.04));
                }
                p.add(egui::Shape::closed_line(points, stroke));
            }
            // Tail: a curved line to the right, tip wagging.
            let wag = (t * 3.0).sin() * 0.3;
            let tail_base = head + egui::vec2(r * 0.85, r * 0.3);
            let tail_mid = tail_base + egui::vec2(size * 0.15, -size * 0.1);
            let tail_tip = tail_mid + egui::vec2(size * 0.12 * (wag.cos()), -size * 0.15 + size * 0.08 * wag.sin());
            p.line_segment([tail_base, tail_mid], stroke);
            p.line_segment([tail_mid, tail_tip], stroke);
            // Second tail line for thickness.
            let tail_base2 = tail_base + egui::vec2(0.0, size * 0.02);
            let tail_mid2 = tail_mid + egui::vec2(0.0, size * 0.02);
            p.line_segment([tail_base2, tail_mid2], stroke);
        }
        ModelIcon::Cube => {
            // 3D cube: rotating around Y and Z axes with fixed X tilt, orthographic projection.
            let angle = t * 1.5;
            let half = size * 0.32;
            // 8 vertices of the cube in 3D space.
            let vertices = [
                [-half, -half, -half], [half, -half, -half], [half, half, -half], [-half, half, -half],
                [-half, -half, half], [half, -half, half], [half, half, half], [-half, half, half],
            ];
            // Rotate around Y axis, then Z axis, then apply fixed X tilt.
            let cos_y = angle.cos();
            let sin_y = angle.sin();
            let cos_z = (angle * 0.7).cos();
            let sin_z = (angle * 0.7).sin();
            let tilt_x = 0.5_f32; // Fixed tilt to always see the top face.
            let cos_x = tilt_x.cos();
            let sin_x = tilt_x.sin();
            let rotated: Vec<[f32; 3]> = vertices.iter().map(|v| {
                // Rotate around Y.
                let x1 = v[0] * cos_y - v[2] * sin_y;
                let z1 = v[0] * sin_y + v[2] * cos_y;
                // Rotate around Z.
                let x2 = x1 * cos_z - v[1] * sin_z;
                let y2 = x1 * sin_z + v[1] * cos_z;
                // Apply fixed X tilt.
                let y3 = y2 * cos_x - z1 * sin_x;
                let z3 = y2 * sin_x + z1 * cos_x;
                [x2, y3, z3]
            }).collect();
            // Orthographic projection: use x and y directly.
            let projected: Vec<egui::Pos2> = rotated.iter().map(|v| {
                c + egui::vec2(v[0], v[1])
            }).collect();
            // 6 faces of the cube: front, back, left, right, top, bottom.
            let faces = [
                (0, 1, 2, 3), // front
                (4, 5, 6, 7), // back
                (0, 1, 5, 4), // bottom
                (2, 3, 7, 6), // top
                (0, 3, 7, 4), // left
                (1, 2, 6, 5), // right
            ];
            // Face colors with transparency for depth effect.
            let face_colors = [
                colors.accent.gamma_multiply(0.25),   // front
                colors.muted.gamma_multiply(0.15),    // back
                colors.line.gamma_multiply(0.20),     // bottom
                colors.muted.gamma_multiply(0.18),    // top
                colors.line.gamma_multiply(0.22),     // left
                colors.accent.gamma_multiply(0.20),   // right
            ];
            // Draw faces as filled polygons.
            for (i, &(a, b, c_idx, d)) in faces.iter().enumerate() {
                let points = vec![projected[a], projected[b], projected[c_idx], projected[d]];
                p.add(egui::Shape::convex_polygon(points, face_colors[i], egui::Stroke::NONE));
            }
            // 12 edges of the cube with constant thickness.
            let edges = [
                (0, 1), (1, 2), (2, 3), (3, 0), // front face
                (4, 5), (5, 6), (6, 7), (7, 4), // back face
                (0, 4), (1, 5), (2, 6), (3, 7), // connecting edges
            ];
            for &(a, b) in edges.iter() {
                // Use average z to determine if edge is front or back.
                let avg_z = (rotated[a][2] + rotated[b][2]) / 2.0;
                let color = if avg_z > 0.0 { colors.accent } else { colors.muted };
                p.line_segment([projected[a], projected[b]], egui::Stroke::new(1.7, color));
            }
        }
        ModelIcon::Skull => {
            // Skull: round head, flat jaw below.
            let r = size * 0.30;
            let head = c + egui::vec2(0.0, size * 0.08);
            // Antenna: stem from the top of the skull, ball on the end.
            p.line_segment([head + egui::vec2(0.0, -r), head + egui::vec2(0.0, -size * 0.42)], stroke);
            p.circle(head + egui::vec2(0.0, -size * 0.46), size * 0.05, colors.accent, egui::Stroke::NONE);
            p.circle(head, r, Color32::TRANSPARENT, stroke);
            let jaw_w = size * 0.30;
            p.line_segment([head + egui::vec2(-jaw_w, r * 0.75), head + egui::vec2(jaw_w, r * 0.75)], stroke);
            p.line_segment([head + egui::vec2(-jaw_w, r * 0.75), head + egui::vec2(-jaw_w, size * 0.42)], stroke);
            p.line_segment([head + egui::vec2(jaw_w, r * 0.75), head + egui::vec2(jaw_w, size * 0.42)], stroke);
            p.line_segment([head + egui::vec2(-jaw_w, size * 0.42), head + egui::vec2(jaw_w, size * 0.42)], stroke);
            // Teeth: two short verticals hanging from the jaw line.
            for x in [-jaw_w / 2.0, jaw_w / 2.0] {
                p.line_segment([head + egui::vec2(x, r * 0.75), head + egui::vec2(x, size * 0.42)], stroke);
            }
            // Eyes: circles that squash into lines while blinking.
            for x in [-size * 0.13, size * 0.13] {
                let eye = head + egui::vec2(x, -r * 0.15);
                let ry = eye_r * (1.0 - 0.85 * shut);
                if ry < 0.5 {
                    p.line_segment([eye + egui::vec2(-eye_r, 0.0), eye + egui::vec2(eye_r, 0.0)], stroke);
                } else {
                    let mut points = Vec::with_capacity(17);
                    for k in 0..=16 {
                        let a = k as f32 * std::f32::consts::TAU / 16.0;
                        points.push(eye + egui::vec2(a.cos() * eye_r, a.sin() * ry));
                    }
                    p.add(egui::Shape::closed_line(points, stroke));
                }
            }
        }
    }
}
pub fn interface_wheel_scale(current: f32, delta: i32) -> f32 {
    (current + delta as f32 / 120.0 * 0.05).clamp(0.65, 1.5)
}
#[cfg(test)]
mod robot_skull_tests {
    use super::*;
    #[test]
    fn blink_is_bounded_and_repeats_every_three_seconds() {
        for k in 0..=300 {
            let t = k as f32 / 12.0;
            let v = blink(t);
            assert!((0.0..=1.0).contains(&v), "t={t}: {v}");
            // The blink repeats: the same phase gives the same value
            // (compared approximately — f32 rounding differs in the last bits).
            assert!((blink(t) - blink(t + 3.0)).abs() < 1e-5, "t={t}");
        }
        // Open most of the time, shut at the middle of the blink window.
        assert_eq!(blink(0.0), 0.0);
        assert_eq!(blink(2.0), 0.0);
        assert!((blink(2.85 + 0.075) - 1.0).abs() < 0.001);
        // Over ten seconds there are both open and blinking moments.
        let open = (0..120).filter(|&k| blink(k as f32 / 12.0) == 0.0).count();
        let shut = (0..120).filter(|&k| blink(k as f32 / 12.0) > 0.0).count();
        assert!(open > shut && shut > 0);
    }
    #[test]
    fn settings_from_the_numbered_build_keep_the_chosen_icon() {
        let old: crate::model::Settings = serde_json::from_str(r#"{"skull_style":2,"skull_size":30.0}"#).unwrap();
        assert_eq!((old.model_icon, old.model_icon_size), (ModelIcon::Cat, 30.0));
        let new: crate::model::Settings = serde_json::from_str(r#"{"model_icon":"Cube"}"#).unwrap();
        assert_eq!(new.model_icon, ModelIcon::Cube);
        assert_eq!(serde_json::from_str::<crate::model::Settings>("{}").unwrap().model_icon, ModelIcon::Skull);
    }
    #[test]
    fn a_still_icon_does_not_keep_the_window_repainting() {
        for live in [false, true] {
            let ctx = crate::theme::test_context();
            let mut asked = false;
            for frame in 0..2 {
                let out = ctx.run(egui::RawInput { time: Some(frame as f64), ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        for icon in ModelIcon::ALL {
                            model_icon(ui, 22.0, icon, live);
                        }
                    });
                });
                asked = out.viewport_output.values().any(|v| v.repaint_delay < std::time::Duration::from_secs(1));
            }
            assert_eq!(asked, live && crate::motion::enabled(&ctx), "live={live}");
        }
    }
}