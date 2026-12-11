use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PanelKind {
    Chats,
    Inspector,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dock {
    Left,
    Right,
    Floating,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelLayout {
    pub dock: Dock,
    pub width: f32,
    pub floating_size: [f32; 2],
    pub floating_pos: [f32; 2],
    pub visible: bool,
}
impl Default for PanelLayout {
    fn default() -> Self {
        Self {
            dock: Dock::Left,
            width: 225.0,
            floating_size: [280.0, 600.0],
            floating_pos: [120.0, 90.0],
            visible: true,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub chats: PanelLayout,
    pub inspector: PanelLayout,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            chats: PanelLayout::default(),
            inspector: PanelLayout {
                dock: Dock::Right,
                width: 305.0,
                floating_size: [330.0, 650.0],
                floating_pos: [500.0, 90.0],
                ..PanelLayout::default()
            },
        }
    }
}
impl Layout {
    pub fn panel(&self, kind: PanelKind) -> &PanelLayout {
        match kind {
            PanelKind::Chats => &self.chats,
            PanelKind::Inspector => &self.inspector,
        }
    }
    pub fn panel_mut(&mut self, kind: PanelKind) -> &mut PanelLayout {
        match kind {
            PanelKind::Chats => &mut self.chats,
            PanelKind::Inspector => &mut self.inspector,
        }
    }
    pub fn dock(&mut self, kind: PanelKind, dock: Dock, pos: Option<[f32; 2]>) {
        if dock != Dock::Floating {
            let other = match kind {
                PanelKind::Chats => PanelKind::Inspector,
                PanelKind::Inspector => PanelKind::Chats,
            };
            if self.panel(other).dock == dock {
                self.panel_mut(other).dock = if dock == Dock::Left {
                    Dock::Right
                } else {
                    Dock::Left
                };
            }
        }
        let p = self.panel_mut(kind);
        p.dock = dock;
        p.visible = true;
        if let Some(pos) = pos {
            p.floating_pos = pos;
        }
    }
    pub fn drop_target(x: f32, left: f32, right: f32) -> Dock {
        let edge = ((right - left) * 0.2).clamp(100.0, 240.0);
        if x < left + edge {
            Dock::Left
        } else if x > right - edge {
            Dock::Right
        } else {
            Dock::Floating
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_to_occupied_edge_swaps_panels_and_preserves_width() {
        let mut l = Layout::default();
        l.chats.width = 270.0;
        l.dock(PanelKind::Chats, Dock::Right, None);
        assert_eq!(l.chats.dock, Dock::Right);
        assert_eq!(l.inspector.dock, Dock::Left);
        assert_eq!(l.chats.width, 270.0);
    }
    #[test]
    fn floating_and_hidden_panels_round_trip() {
        let mut l = Layout::default();
        l.dock(PanelKind::Inspector, Dock::Floating, Some([200.0, 150.0]));
        l.chats.visible = false;
        let copy: Layout = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!(l, copy);
        assert_eq!(copy.inspector.floating_pos, [200.0, 150.0]);
    }
    #[test]
    fn pointer_targets_edges_and_floating_middle() {
        assert_eq!(Layout::drop_target(20.0, 0.0, 1200.0), Dock::Left);
        assert_eq!(Layout::drop_target(1180.0, 0.0, 1200.0), Dock::Right);
        assert_eq!(Layout::drop_target(600.0, 0.0, 1200.0), Dock::Floating);
    }
}
