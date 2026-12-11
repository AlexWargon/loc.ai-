use eframe::egui;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicI32, Ordering},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{GetKeyState, VK_LCONTROL},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{WM_KEYDOWN, WM_MOUSEWHEEL, WM_NCDESTROY, WM_PASTE},
    },
};

struct State {
    pending: AtomicBool,
    zoom_wheel: AtomicI32,
    installed: AtomicBool,
    ctx: egui::Context,
}
pub struct InputHook {
    hwnd: isize,
    state: Arc<State>,
    reference: usize,
}
const HOOK_ID: usize = 0x4c434c56;
impl InputHook {
    pub fn install(hwnd: isize, ctx: egui::Context) -> Self {
        let state = Arc::new(State {
            pending: AtomicBool::new(false),
            zoom_wheel: AtomicI32::new(0),
            installed: AtomicBool::new(false),
            ctx,
        });
        let reference = Arc::into_raw(state.clone()) as usize;
        let installed = hwnd != 0
            && unsafe { SetWindowSubclass(hwnd as _, Some(paste_proc), HOOK_ID, reference) } != 0;
        state.installed.store(installed, Ordering::Relaxed);
        if !installed {
            unsafe {
                drop(Arc::from_raw(reference as *const State));
            }
        }
        Self {
            hwnd,
            state,
            reference,
        }
    }
    pub fn take(&self) -> bool {
        self.state.pending.swap(false, Ordering::Relaxed)
    }
    pub fn take_zoom_wheel(&self) -> i32 {
        self.state.zoom_wheel.swap(0, Ordering::Relaxed)
    }
}
impl Drop for InputHook {
    fn drop(&mut self) {
        if self.state.installed.load(Ordering::Relaxed)
            && unsafe { RemoveWindowSubclass(self.hwnd as _, Some(paste_proc), HOOK_ID) } != 0
        {
            self.state.installed.store(false, Ordering::Relaxed);
            unsafe {
                drop(Arc::from_raw(self.reference as *const State));
            }
        }
    }
}
unsafe extern "system" fn paste_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    reference: usize,
) -> LRESULT {
    let state = unsafe { &*(reference as *const State) };
    // Capture the side-specific modifier at native event time. Consuming the
    // message prevents egui from also scrolling a panel or zooming an image.
    if msg == WM_MOUSEWHEEL
        && state.capture_zoom(wparam, unsafe { GetKeyState(VK_LCONTROL as i32) } < 0)
    {
        return 0;
    }
    if msg == WM_NCDESTROY {
        state.installed.store(false, Ordering::Relaxed);
        unsafe {
            RemoveWindowSubclass(hwnd, Some(paste_proc), HOOK_ID);
        }
        let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        unsafe {
            drop(Arc::from_raw(reference as *const State));
        }
        return result;
    }
    let repeated = (lparam as usize & (1 << 30)) != 0;
    let shortcut = if msg == WM_KEYDOWN && !repeated {
        let control = unsafe { GetKeyState(0x11) } < 0;
        let shift = unsafe { GetKeyState(0x10) } < 0;
        (wparam == 0x56 && control) || (wparam == 0x2d && shift)
    } else {
        false
    };
    if msg == WM_PASTE || shortcut {
        state.pending.store(true, Ordering::Relaxed);
        state.ctx.request_repaint();
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
impl State {
    fn capture_zoom(&self, wparam: WPARAM, left_control: bool) -> bool {
        if !left_control {
            return false;
        }
        let delta = (wparam >> 16) as u16 as i16 as i32;
        if delta == 0 {
            return false;
        }
        self.zoom_wheel.fetch_add(delta, Ordering::Relaxed);
        self.ctx.request_repaint();
        true
    }
}

pub fn image() -> Result<Option<arboard::ImageData<'static>>, String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("Не удалось открыть буфер обмена: {e}"))?;
    match clipboard.get_image() {
        Ok(image) => Ok(Some(image)),
        Err(arboard::Error::ContentNotAvailable) => Ok(None),
        Err(e) => Err(format!("Не удалось прочитать картинку из буфера: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE, SendMessageW,
    };
    #[test]
    fn zoom_wheel_requires_left_control_accumulates_signed_deltas_and_drains_once() {
        let hook = InputHook {
            hwnd: 0,
            reference: 0,
            state: Arc::new(State {
                pending: AtomicBool::new(false),
                zoom_wheel: AtomicI32::new(0),
                installed: AtomicBool::new(false),
                ctx: egui::Context::default(),
            }),
        };
        let up = (120usize << 16) | 8; // MK_CONTROL alone must not trigger zoom.
        assert!(!hook.state.capture_zoom(up, false));
        assert_eq!(hook.take_zoom_wheel(), 0);
        assert!(hook.state.capture_zoom(up, true));
        assert!(hook.state.capture_zoom(60usize << 16, true));
        assert!(
            hook.state
                .capture_zoom(((-120i16) as u16 as usize) << 16, true)
        );
        assert!(!hook.state.capture_zoom(0, true));
        assert_eq!(hook.take_zoom_wheel(), 60);
        assert_eq!(hook.take_zoom_wheel(), 0);
        assert!(!hook.take());
    }
    #[test]
    fn native_paste_hook_captures_once_and_releases_window_reference() {
        // A message-only STATIC window tests native dispatch without reading or
        // changing the user's system clipboard.
        let class: Vec<u16> = "STATIC".encode_utf16().chain([0]).collect();
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                1,
                1,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let hook = InputHook::install(hwnd as isize, egui::Context::default());
        assert!(hook.state.installed.load(Ordering::Relaxed));
        assert_eq!(Arc::strong_count(&hook.state), 2);
        unsafe {
            SendMessageW(hwnd, WM_PASTE, 0, 0);
        }
        assert!(hook.take());
        assert!(!hook.take());
        unsafe {
            DestroyWindow(hwnd);
        }
        assert!(!hook.state.installed.load(Ordering::Relaxed));
        assert_eq!(Arc::strong_count(&hook.state), 1);
    }
}
