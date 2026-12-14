use eframe::egui::{self, Color32};

use super::theme;

/// Navigation and tool icons share an 18-point canvas.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph { Chat, Folder, Settings, Search, Edit, Terminal, Check, Pin }

impl Glyph {
    pub fn show(self, ui: &mut egui::Ui, color: Color32) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(18., 18.), egui::Sense::hover());
        self.paint(ui.painter(), rect.center(), color);
    }
    pub fn paint(self, p: &egui::Painter, c: egui::Pos2, color: Color32) {
        let stroke = egui::Stroke::new(1.5, color);
        let at = |x, y| c + egui::vec2(x, y);
        let line = |points: &[(f32, f32)]| {
            p.add(egui::Shape::line(points.iter().map(|&(x,y)| at(x,y)).collect(), stroke));
        };
        match self {
            Self::Chat => {
                line(&[(-6.,4.),(-6.,7.),(-2.,4.),(5.,4.),(7.,2.),(7.,-4.),
                        (5.,-6.),(-5.,-6.),(-7.,-4.),(-7.,3.),(-6.,4.)]);
                line(&[(-3.,-1.),(3.,-1.)]);
            }
            Self::Folder => line(&[(-8.,-6.),(-2.,-6.),(0.,-4.),(8.,-4.),(8.,6.),(-8.,6.),(-8.,-6.)]),
            Self::Settings => {
                for (x,y) in [(-3.,-5.),(4.,0.),(-2.,5.)] {
                    line(&[(-7.,y),(x-2.,y)]);
                    line(&[(x+2.,y),(7.,y)]);
                    p.circle_stroke(at(x,y), 1.8, stroke);
                }
            }
            Self::Search => {
                p.circle_stroke(at(-1.5,-1.5), 5., stroke);
                line(&[(2.,2.),(7.,7.)]);
            }
            Self::Edit => {
                line(&[(-7.,7.),(-6.,3.),(4.,-7.),(7.,-4.),(-3.,6.),(-7.,7.)]);
                line(&[(1.,-4.),(4.,-1.)]);
            }
            Self::Terminal => {
                line(&[(-6.,-5.),(-1.,0.),(-6.,5.)]);
                line(&[(0.,5.),(7.,5.)]);
            }
            Self::Check => {
                p.circle_stroke(c, 7., stroke);
                line(&[(-3.5,0.),(-1.,2.5),(4.,-2.5)]);
            }
            Self::Pin => {
                line(&[(-4.,-7.),(4.,-7.),(3.,-1.),(6.,2.),(-6.,2.),(-3.,-1.),(-4.,-7.)]);
                line(&[(0.,2.),(0.,8.)]);
            }
        }
    }
}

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
    #[serde(alias = "Heart")]
    Chaos,
}
impl ModelIcon {
    pub const ALL: [Self; 5] = [Self::Skull, Self::Robot, Self::Cat, Self::Cube, Self::Chaos];
    pub fn label(self) -> &'static str {
        match self {
            Self::Skull => "Череп",
            Self::Robot => "Робот",
            Self::Cat => "Кот",
            Self::Cube => "Куб",
            Self::Chaos => "Звезда хаоса",
        }
    }
}
/// Points of an ellipse, for outlines and filled shapes.
fn ellipse(c: egui::Pos2, rx: f32, ry: f32, n: usize) -> Vec<egui::Pos2> {
    (0..n)
        .map(|k| {
            let a = k as f32 * std::f32::consts::TAU / n as f32;
            c + egui::vec2(a.cos() * rx, a.sin() * ry)
        })
        .collect()
}
/// A filled eye that squashes to a line as `shut` goes to 1.
fn eye(p: &egui::Painter, c: egui::Pos2, rx: f32, ry: f32, shut: f32, color: Color32, stroke: egui::Stroke) {
    let ry = ry * (1.0 - shut);
    if ry < 0.6 {
        p.line_segment([c - egui::vec2(rx, 0.0), c + egui::vec2(rx, 0.0)], stroke);
    } else {
        p.add(egui::Shape::convex_polygon(ellipse(c, rx, ry, 20), color, egui::Stroke::NONE));
    }
}
/// The cube's pose at time `t`: (yaw, pitch). At rest it shows three faces.
fn cube_pose(t: f32) -> (f32, f32) {
    (std::f32::consts::FRAC_PI_4 + t * 1.2, -0.62)
}
/// Visible faces of a unit cube at `pose`, back to front: four projected
/// corners and a brightness (top lightest), back faces culled.
fn cube_faces((yaw, pitch): (f32, f32)) -> Vec<([egui::Vec2; 4], f32)> {
    const V: [[f32; 3]; 8] = [
        [-1., -1., -1.], [1., -1., -1.], [1., 1., -1.], [-1., 1., -1.],
        [-1., -1., 1.], [1., -1., 1.], [1., 1., 1.], [-1., 1., 1.],
    ];
    // Faces wound counter-clockwise seen from outside; y points down on screen.
    const F: [([usize; 4], f32); 6] = [
        ([0, 1, 2, 3], 0.55), ([5, 4, 7, 6], 0.55), // z sides
        ([4, 0, 3, 7], 0.75), ([1, 5, 6, 2], 0.75), // x sides
        ([4, 5, 1, 0], 1.0), ([3, 2, 6, 7], 0.35),  // top (y = -1), bottom
    ];
    let (cy, sy, cp, sp) = (yaw.cos(), yaw.sin(), pitch.cos(), pitch.sin());
    let r: Vec<[f32; 3]> = V
        .iter()
        .map(|v| {
            let (x, z) = (v[0] * cy - v[2] * sy, v[0] * sy + v[2] * cy);
            let (y, z) = (v[1] * cp - z * sp, v[1] * sp + z * cp);
            [x, y, z]
        })
        .collect();
    let mut faces: Vec<(f32, [egui::Vec2; 4], f32)> = F
        .iter()
        .filter_map(|(idx, light)| {
            let q = idx.map(|k| egui::vec2(r[k][0], r[k][1]));
            // Signed area on screen: negative = facing away.
            let area: f32 = (0..4).map(|k| q[k].x * q[(k + 1) % 4].y - q[(k + 1) % 4].x * q[k].y).sum();
            let depth = idx.iter().map(|&k| r[k][2]).sum::<f32>();
            (area < -1e-3).then_some((depth, q, *light))
        })
        .collect();
    faces.sort_by(|a, b| b.0.total_cmp(&a.0));
    faces.into_iter().map(|(_, q, l)| (q, l)).collect()
}
/// The little icon beside the model name. It moves (bobbing at 12 frames
/// per second, eyes blinking, the cat's ears twitching, the cube turning)
/// only while `live` — the answer is being written — so an idle window does
/// not repaint. Otherwise it is drawn still. One style for all four: line
/// width follows the size, eyes are filled, few details, so it still reads
/// at 18–24 px.
pub fn model_icon(ui: &mut egui::Ui, size: f32, icon: ModelIcon, live: bool) {
    let ctx = ui.ctx().clone();
    let colors = theme::current(&ctx);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    if !ui.is_rect_visible(rect) { return; }
    let animated = live && crate::motion::enabled(&ctx) && crate::motion::foreground(&ctx);
    if animated {
        crate::motion::schedule(&ctx, 83);
    }
    // Time quantised to 12 fps, so the motion steps instead of sliding.
    let t = if animated { (ctx.input(|i| i.time) as f32 * 12.0).floor() / 12.0 } else { 0.0 };
    let bob = if animated { (t * 2.0).sin() * size * 0.04 } else { 0.0 };
    let c = rect.center() + egui::vec2(0.0, bob);
    let ink = colors.accent;
    let width = (size * 0.075).clamp(1.3, 3.5);
    let stroke = egui::Stroke::new(width, ink);
    let p = ui.painter();
    let shut = if animated { blink(t) } else { 0.0 };
    let u = size / 24.0; // drawn on a 24-unit grid
    let at = |x: f32, y: f32| c + egui::vec2(x * u, y * u);
    match icon {
        ModelIcon::Skull => {
            // Cranium: a wide dome, cheeks narrowing into the jaw.
            let mut outline = vec![];
            for k in 0..=14 {
                let a = std::f32::consts::PI * (1.0 + k as f32 / 14.0);
                outline.push(at(a.cos() * 8.5, -1.5 + a.sin() * 8.5));
            }
            outline.extend([at(8.5, 2.5), at(5.5, 5.5), at(5.5, 9.0), at(-5.5, 9.0), at(-5.5, 5.5), at(-8.5, 2.5)]);
            p.add(egui::Shape::closed_line(outline, stroke));
            // Sockets, nose, teeth.
            for x in [-3.6, 3.6] {
                eye(p, at(x, 0.5), 2.4 * u, 2.6 * u, shut, ink, stroke);
            }
            p.add(egui::Shape::convex_polygon(vec![at(0.0, 3.2), at(1.2, 5.4), at(-1.2, 5.4)], ink, egui::Stroke::NONE));
            for x in [-1.8, 1.8] {
                p.line_segment([at(x, 6.8), at(x, 9.0)], stroke);
            }
        }
        ModelIcon::Robot => {
            let head = egui::Rect::from_min_max(at(-8.5, -5.0), at(8.5, 8.5));
            p.add(egui::Shape::rect_stroke(head, 3.0 * u, stroke, egui::StrokeKind::Middle));
            // Antenna and ears.
            p.line_segment([at(0.0, -5.0), at(0.0, -8.5)], stroke);
            p.circle_filled(at(0.0, -9.5), 1.7 * u, ink);
            for x in [-10.0, 10.0] {
                p.line_segment([at(x, 0.0), at(x, 4.0)], stroke);
            }
            // Eyes and a mouth that opens while answering.
            for x in [-3.6, 3.6] {
                eye(p, at(x, 0.5), 2.0 * u, 2.0 * u, shut, ink, stroke);
            }
            let talk = if animated { ((t * 6.0).sin() * 0.5 + 0.5) * 1.4 } else { 0.0 };
            p.add(egui::Shape::rect_stroke(egui::Rect::from_min_max(at(-3.5, 4.6 - talk * 0.5), at(3.5, 5.4 + talk * 0.5)), u, stroke, egui::StrokeKind::Middle));
        }
        ModelIcon::Cat => {
            // One outline: ears grow out of the head; the right ear twitches.
            let twitch = if animated && (t * 0.7).sin() > 0.93 { 1.2 } else { 0.0 };
            let mut outline = vec![at(-8.0, -1.0), at(-7.5, -9.5), at(-3.0, -5.5), at(3.0, -5.5), at(7.5 + twitch * 0.5, -9.5 + twitch), at(8.0, -1.0)];
            for k in 0..=12 {
                let a = std::f32::consts::PI * k as f32 / 12.0;
                outline.push(at(a.cos() * 8.0, -1.0 + a.sin() * 8.5));
            }
            p.add(egui::Shape::closed_line(outline, stroke));
            // Tall eyes, a nose, two whiskers each side.
            for x in [-3.4, 3.4] {
                eye(p, at(x, 0.5), 1.5 * u, 2.4 * u, shut, ink, stroke);
            }
            p.add(egui::Shape::convex_polygon(vec![at(-1.2, 3.6), at(1.2, 3.6), at(0.0, 4.9)], ink, egui::Stroke::NONE));
            let thin = egui::Stroke::new(width * 0.7, ink);
            for side in [-1.0f32, 1.0] {
                for dy in [-0.6f32, 1.0] {
                    p.line_segment([at(side * 3.0, 4.4 + dy * 0.6), at(side * 10.5, 3.6 + dy * 1.6)], thin);
                }
            }
        }
        ModelIcon::Cube => {
            let scale = 7.2 * u;
            for (q, light) in cube_faces(cube_pose(t)) {
                let points: Vec<egui::Pos2> = q.iter().map(|v| c + *v * scale).collect();
                let fill = ink.gamma_multiply(0.12 + 0.38 * light);
                p.add(egui::Shape::convex_polygon(points.clone(), fill, egui::Stroke::NONE));
                p.add(egui::Shape::closed_line(points, egui::Stroke::new(width * 0.85, ink)));
            }
        }
        ModelIcon::Chaos => {
            // Chaos star: eight rays radiating from a central ring, each
            // tipped with an arrowhead. Lines instead of a filled outline so
            // the shape still reads at 18–24 px.
            let pulse = if animated { 1.0 + (t * 3.0).sin() * 0.08 } else { 1.0 };
            let s = 0.85 * u * pulse; // Scale factor.
            let ray = egui::Stroke::new(width * 0.8, ink);
            // Eight rays, each a line from the ring out to near the tip.
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::PI / 4.0;
                let (ca, sa) = (a.cos(), a.sin());
                p.line_segment([at(ca * 5.5 * s, sa * 5.5 * s), at(ca * 8.0 * s, sa * 8.0 * s)], ray);
                // Arrowhead: filled triangle at the tip, pointing outward.
                // One arrow extends and retracts at a time, in order around
                // the star: arrow k moves during step k of an 8-step cycle.
                let pos = (t * 2.0) % 8.0;
                let e = if (pos as i32) == k { (pos.fract() * std::f32::consts::PI).sin() } else { 0.0 };
                let tip = at(ca * (9.5 + e * 1.5) * s, sa * (9.5 + e * 1.5) * s);
                let base = at(ca * (7.2 + e * 1.5) * s, sa * (7.2 + e * 1.5) * s);
                let side1 = at(ca * (7.2 + e * 1.5) * s + (a + std::f32::consts::PI / 2.0).cos() * 1.0 * s,
                              sa * (7.2 + e * 1.5) * s + (a + std::f32::consts::PI / 2.0).sin() * 1.0 * s);
                let side2 = at(ca * (7.2 + e * 1.5) * s + (a - std::f32::consts::PI / 2.0).cos() * 1.0 * s,
                              sa * (7.2 + e * 1.5) * s + (a - std::f32::consts::PI / 2.0).sin() * 1.0 * s);
                p.add(egui::Shape::convex_polygon(vec![tip, side1, base, side2], ink, egui::Stroke::NONE));
            }
            // Central ring with a small dot, separated from the rays.
            p.add(egui::Shape::circle_stroke(at(0.0, 0.0), 5.5 * u, stroke));
            p.circle_filled(at(0.0, 0.0), 2.2 * u, ink);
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
    fn cube_shows_three_faces_at_rest_and_never_more_than_three() {
        let rest = cube_faces(cube_pose(0.0));
        assert_eq!(rest.len(), 3);
        // The lightest face (the top) is drawn at rest.
        assert!(rest.iter().any(|(_, l)| *l == 1.0));
        for k in 0..120 {
            let faces = cube_faces(cube_pose(k as f32 / 12.0));
            assert!((1..=3).contains(&faces.len()), "t={k}: {}", faces.len());
        }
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