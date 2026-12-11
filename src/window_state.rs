use serde::{Deserialize, Serialize};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, SW_SHOWMAXIMIZED, SW_SHOWNORMAL, SetWindowPlacement, WINDOWPLACEMENT,
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    pub normal_rect: Option<[i32; 4]>,
    pub maximized: bool,
}
impl WindowState {
    fn valid_rect(&self) -> Option<[i32; 4]> {
        self.normal_rect.filter(|r| {
            let width = r[2] as i64 - r[0] as i64;
            let height = r[3] as i64 - r[1] as i64;
            (200..=20000).contains(&width) && (200..=20000).contains(&height)
        })
    }
    pub fn restore(&self, handle: isize) {
        let Some([left, top, right, bottom]) = self.valid_rect() else {
            return;
        };
        if handle == 0 {
            return;
        }
        let mut placement: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
        placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        placement.showCmd = if self.maximized {
            SW_SHOWMAXIMIZED as u32
        } else {
            SW_SHOWNORMAL as u32
        };
        placement.ptMaxPosition.x = -1;
        placement.ptMaxPosition.y = -1;
        placement.ptMinPosition.x = -1;
        placement.ptMinPosition.y = -1;
        placement.rcNormalPosition = windows_sys::Win32::Foundation::RECT {
            left,
            top,
            right,
            bottom,
        };
        // Keep workspace coordinates paired with SetWindowPlacement. Windows also
        // brings a saved window back on screen when a monitor is disconnected.
        unsafe {
            SetWindowPlacement(handle as _, &placement);
        }
    }
    fn observed(&self, placement: &WINDOWPLACEMENT) -> Self {
        let r = placement.rcNormalPosition;
        let next = Self {
            normal_rect: Some([r.left, r.top, r.right, r.bottom]),
            maximized: match placement.showCmd as i32 {
                SW_SHOWMAXIMIZED => true,
                SW_SHOWNORMAL => false,
                _ => self.maximized,
            },
        };
        if next.valid_rect().is_some() {
            next
        } else {
            self.clone()
        }
    }
    pub fn capture(&mut self, handle: isize) -> bool {
        if handle == 0 {
            return false;
        }
        let mut placement: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
        placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if unsafe { GetWindowPlacement(handle as _, &mut placement) } == 0 {
            return false;
        }
        let next = self.observed(&placement);
        if *self == next {
            false
        } else {
            *self = next;
            true
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn placement(show: i32) -> WINDOWPLACEMENT {
        let mut p: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
        p.showCmd = show as u32;
        p.rcNormalPosition = windows_sys::Win32::Foundation::RECT {
            left: 150,
            top: 90,
            right: 1250,
            bottom: 850,
        };
        p
    }
    #[test]
    fn maximize_keeps_restored_bounds_and_minimize_does_not_replace_state() {
        let normal = WindowState::default().observed(&placement(SW_SHOWNORMAL));
        let max = normal.observed(&placement(SW_SHOWMAXIMIZED));
        assert!(max.maximized);
        assert_eq!(normal.normal_rect, max.normal_rect);
        let minimized = max.observed(&placement(2));
        assert!(minimized.maximized);
        let restored = minimized.observed(&placement(SW_SHOWNORMAL));
        assert!(!restored.maximized);
    }
    #[test]
    fn placement_round_trips_and_rejects_invalid_rectangles() {
        let state = WindowState::default().observed(&placement(SW_SHOWMAXIMIZED));
        let copy: WindowState =
            serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        assert_eq!(state, copy);
        let mut invalid = placement(SW_SHOWNORMAL);
        invalid.rcNormalPosition.right = 0;
        assert_eq!(state.observed(&invalid), state);
    }
}
