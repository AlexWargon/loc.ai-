//! The text-mode interface: `loc.ai.exe --tui` (or `LOCAI_TUI=1`, or the
//! terminal icon in the window's header; F4 goes back). The same
//! chats, models, chat and agent modes and settings as the window, in a
//! terminal. The release exe is a window program with no console, so it
//! opens a console window of its own.
//!
//! `app` holds the state and what keys and events do, `view` draws it,
//! `text` wraps and edits text. Only this file touches the terminal.

mod anim;
pub(crate) mod app;
mod look;
mod markdown;
mod text;
mod view;

use crate::model::Store;
use crossterm::event::{self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Duration;

/// Started in text mode: by the `--tui` argument or `LOCAI_TUI=1`.
pub(crate) fn wanted() -> bool {
    std::env::args().any(|a| a == "--tui") || std::env::var("LOCAI_TUI").is_ok_and(|v| v == "1")
}

/// Runs the text-mode interface until the user quits. `lock` is the app's
/// single-instance lock: held until the end, like the window holds it.
pub(crate) fn run(root: PathBuf, data_file: PathBuf, store: Store, lock: std::fs::File) -> Result<(), String> {
    console()?;
    store.settings.language.activate();
    let mut app = app::TuiApp::new(root, data_file, store);
    // Without escape codes (an old console) the themes' 24-bit colours do
    // not show: the terminal's own colours then.
    app.truecolor = escape_codes();
    app.start();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        previous(info);
    }));
    let result = setup().and_then(|mut terminal| {
        let app = &mut app;
        // In loc.ai's own console window the header is the title bar.
        let window = frame::Window::own();
        app.own_window = window.is_some();
        app.window_grips = window.as_ref().is_some_and(frame::Window::has_grips);
        // The font first, the window rect after: a font change keeps the
        // character grid, so it resizes the window in pixels, and the saved
        // rect (taken at the scaled font) must win over that.
        // The base font is measured once, at scale 1, and kept in tui.json.
        // The console may snap an enlarged font to a size of its own and
        // start with it next time, so at any other scale what it reports
        // is not a base: measuring it again would scale it a second time.
        let saved = app.prefs.font_base;
        let base = if saved > 0 && (app.prefs.scale - 1.0).abs() > 1e-3 { saved } else { current_font_height(1.0) };
        if base > 0 && base != saved {
            app.prefs.font_base = base;
            app.save_prefs();
        }
        let first_face = console_face();
        app.braille = apply_font(app, &first_face);
        // Back to the size and place it had when it last closed.
        if let (Some(window), Some(rect)) = (window.as_ref(), app.prefs.rect) {
            window.restore_rect(rect);
        }
        let result = event_loop(&mut terminal, app, window, &first_face);
        // Leave the console at its base font, so the next start begins there.
        apply_console_font(app.prefs.font_base, 1.0, if app.own_window { &first_face } else { "" });
        result
    });
    restore();
    app.shutdown();
    // F4: the window starts and waits for this process to let go of the lock.
    let result = result.and_then(|()| {
        if app.to_update {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            crate::update::install_and_relaunch(&exe, &crate::update::build_path(&app.root), true)
        } else if app.to_window {
            crate::update::relaunch(false)
        } else {
            Ok(())
        }
    });
    drop(lock);
    result
}

/// A console of our own when the exe has none (the release build is a
/// window program): a new console window, UTF-8 in and out.
#[cfg(windows)]
fn console() -> Result<(), String> {
    use windows_sys::Win32::System::Console::{AllocConsole, GetConsoleWindow, SetConsoleCP, SetConsoleOutputCP, SetConsoleTitleW};
    // SAFETY: plain Win32 calls without pointers kept past the call.
    unsafe {
        if GetConsoleWindow().is_null() && AllocConsole() == 0 {
            return Err("Could not open the console window for the terminal mode.".into());
        }
        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
        let title: Vec<u16> = "loc.ai".encode_utf16().chain([0]).collect();
        SetConsoleTitleW(title.as_ptr());
    }
    Ok(())
}

/// Whether the console takes escape codes (24-bit colour among them):
/// turned on here, as it is off in a fresh console.
#[cfg(windows)]
fn escape_codes() -> bool {
    use windows_sys::Win32::System::Console::{ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleMode};
    // SAFETY: the handle is the process's own; `mode` outlives the calls.
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0;
        GetConsoleMode(out, &mut mode) != 0 && SetConsoleMode(out, mode | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}
#[cfg(not(windows))]
fn escape_codes() -> bool {
    true
}
#[cfg(not(windows))]
fn console() -> Result<(), String> {
    Ok(())
}

/// The console font height for `scale`: the remembered base height times
/// the scale, rounded, never below 1. Pure, so the size is absolute — it
/// depends only on the base and the scale, not on the current console
/// size or the already applied font, and cannot compound upward.
fn scaled_font_height(base: i32, scale: f32) -> i32 {
    if base <= 0 {
        return 0;
    }
    (base as f32 * scale).round().max(1.0) as i32
}

/// The console's current font height divided by `scale` (the console may
/// have been left at the scaled font): the base height. 0 if unknown.
#[cfg(windows)]
fn current_font_height(scale: f32) -> i32 {
    use windows_sys::Win32::System::Console::{CONSOLE_FONT_INFOEX, GetCurrentConsoleFontEx, GetStdHandle, STD_OUTPUT_HANDLE};
    // SAFETY: plain Win32 calls; `font` outlives them.
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut font: CONSOLE_FONT_INFOEX = std::mem::zeroed();
        font.cbSize = std::mem::size_of::<CONSOLE_FONT_INFOEX>() as u32;
        if GetCurrentConsoleFontEx(out, 0, &mut font) == 0 {
            return 0;
        }
        (font.dwFontSize.Y as f32 / scale.max(1.0)).round() as i32
    }
}
#[cfg(not(windows))]
fn current_font_height(_: f32) -> i32 {
    0
}

/// The chosen font and scale; whether braille shows in what came out. Only
/// loc.ai's own window changes its font. A font that is not installed gives
/// the console's first one, not whatever Windows puts in its place.
fn apply_font(app: &app::TuiApp, first_face: &str) -> bool {
    let (base, scale) = (app.prefs.font_base, app.prefs.scale);
    if !app.own_window {
        apply_console_font(base, scale, "");
    } else if app.prefs.font == look::Font::Cascadia {
        apply_console_font(base, scale, look::Font::CASCADIA);
        if console_face() != look::Font::CASCADIA {
            apply_console_font(base, scale, first_face);
        }
    } else {
        apply_console_font(base, scale, first_face);
    }
    has_braille(&console_face(), std::env::var_os("WT_SESSION").is_some())
}

/// Windows Terminal takes missing characters from other fonts; the classic
/// console shows boxes, and of Windows' console fonts only Cascadia has them.
fn has_braille(face: &str, windows_terminal: bool) -> bool {
    cfg!(not(windows)) || windows_terminal || face.starts_with("Cascadia")
}

/// The name of the console's font; empty if unknown.
#[cfg(windows)]
fn console_face() -> String {
    use windows_sys::Win32::System::Console::{CONSOLE_FONT_INFOEX, GetCurrentConsoleFontEx, GetStdHandle, STD_OUTPUT_HANDLE};
    // SAFETY: plain Win32 calls; `font` outlives them.
    unsafe {
        let mut font: CONSOLE_FONT_INFOEX = std::mem::zeroed();
        font.cbSize = std::mem::size_of::<CONSOLE_FONT_INFOEX>() as u32;
        if GetCurrentConsoleFontEx(GetStdHandle(STD_OUTPUT_HANDLE), 0, &mut font) == 0 {
            return String::new();
        }
        let name = font.FaceName;
        String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(name.len())])
    }
}
#[cfg(not(windows))]
fn console_face() -> String {
    String::new()
}

/// The console's font at `scale` times `base` (the font height at scale 1):
/// the text scale of Ctrl + wheel, kept in tui.json. A console without a
/// settable font (a terminal someone started loc.ai in) keeps its own.
/// An empty `face` keeps the font and changes its size only.
#[cfg(windows)]
fn apply_console_font(base: i32, scale: f32, face: &str) {
    use windows_sys::Win32::System::Console::{CONSOLE_FONT_INFOEX, GetCurrentConsoleFontEx, GetStdHandle, SetCurrentConsoleFontEx, STD_OUTPUT_HANDLE};
    // SAFETY: plain Win32 calls; `font` outlives them.
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut font: CONSOLE_FONT_INFOEX = std::mem::zeroed();
        font.cbSize = std::mem::size_of::<CONSOLE_FONT_INFOEX>() as u32;
        if GetCurrentConsoleFontEx(out, 0, &mut font) == 0 {
            return;
        }
        let h = scaled_font_height(base, scale);
        let mut name = [0u16; 32];
        for (to, from) in name[..31].iter_mut().zip(face.encode_utf16()) {
            *to = from;
        }
        let same_face = face.is_empty() || name == font.FaceName;
        if h <= 0 || h == font.dwFontSize.Y as i32 && same_face {
            return;
        }
        font.dwFontSize.Y = h as i16;
        if !same_face {
            font.FaceName = name;
            // The new font's own width for that height.
            font.dwFontSize.X = 0;
        }
        SetCurrentConsoleFontEx(out, 0, &font);
    }
}
#[cfg(not(windows))]
fn apply_console_font(_: i32, _: f32, _: &str) {}

fn setup() -> Result<Terminal<CrosstermBackend<io::Stdout>>, String> {
    enable_raw_mode().map_err(|e| crate::lformat!("The terminal did not switch mode: {}", e))?;
    let mut out = io::stdout();
    execute!(out, EnterAlternateScreen).map_err(|e| e.to_string())?;
    // Not every console has it; a paste then comes as typed keys.
    let _ = execute!(out, EnableBracketedPaste);
    Terminal::new(CrosstermBackend::new(out)).map_err(|e| e.to_string())
}

/// The terminal as it was: on quit, on an error and on a panic.
fn restore() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste, LeaveAlternateScreen, crossterm::cursor::Show);
    let _ = io::stdout().flush();
}

fn event_loop(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, app: &mut app::TuiApp, window: Option<frame::Window>, first_face: &str) -> Result<(), String> {
    let mut mouse = false;
    let mut painted = None;
    let mut applied = (app.prefs.scale, app.prefs.font);
    loop {
        if let Some(window) = &window {
            // The console puts its scroll bars back when it resizes.
            window.hide_scroll_bars();
            window.place_grips();
            // What is left of a character cell at the window's edge is
            // painted in the console's background: the theme's here.
            let bg = app.palette().bg;
            if painted != Some(bg) {
                painted = Some(bg);
                window.paint_background(bg);
            }
            if let Some(action) = app.window_action.take() {
                window.act(action);
            }
        }
        // The mouse setting: on, clicks come here; off, the terminal
        // selects text again.
        if app.prefs.mouse != mouse {
            mouse = app.prefs.mouse;
            let _ = if mouse { execute!(io::stdout(), EnableMouseCapture) } else { execute!(io::stdout(), DisableMouseCapture) };
        }
        app.check_update();
        app.poll();
        if app.quit {
            // The window's size and place go to tui.json for next time.
            if let Some(window) = &window {
                app.prefs.rect = Some(window.current_rect());
            }
            app.save_prefs();
            return Ok(());
        }
        terminal.draw(|frame| view::draw(frame, app)).map_err(|e| e.to_string())?;
        // Faster while a reply streams in.
        let wait = Duration::from_millis(if app.busy || app.connecting { 40 } else { 120 });
        if !event::poll(wait).map_err(|e| e.to_string())? {
            continue;
        }
        // A burst of keys (fast typing, a paste without bracketed paste)
        // is handled before the next frame.
        loop {
            match event::read().map_err(|e| e.to_string())? {
                Event::Key(key) if key.kind != KeyEventKind::Release => app.key(key),
                Event::Paste(text) => app.paste(&text),
                Event::Mouse(m) if mouse => app.mouse(m),
                _ => {}
            }
            if app.quit || !event::poll(Duration::ZERO).map_err(|e| e.to_string())? {
                break;
            }
        }
        // Ctrl + wheel or the settings changed the text: the console follows.
        if (app.prefs.scale, app.prefs.font) != applied {
            applied = (app.prefs.scale, app.prefs.font);
            app.braille = apply_font(app, first_face);
        }
    }
}

/// loc.ai's own console window without its title bar and scroll bars:
/// the header draws the title bar instead and asks for what it does.
mod frame {
    use super::app::WindowAction;

    /// The console's window, its background colour before loc.ai's, and
    /// where it was before it filled the screen.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) struct Window(isize, std::cell::OnceCell<u32>, std::cell::Cell<Option<[i32; 4]>>, Option<Grips>);

    #[cfg(windows)]
    impl Window {
        /// The console window, when it is loc.ai's alone and a classic one:
        /// not a terminal someone started loc.ai in, not Windows Terminal.
        pub fn own() -> Option<Window> {
            use windows_sys::Win32::System::Console::{GetConsoleProcessList, GetConsoleWindow};
            use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetClassNameW, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_CAPTION, WS_THICKFRAME};
            // SAFETY: plain Win32 calls; the buffers outlive them.
            unsafe {
                let hwnd = GetConsoleWindow();
                let mut processes = [0u32; 4];
                if hwnd.is_null() || GetConsoleProcessList(processes.as_mut_ptr(), 4) != 1 {
                    return None;
                }
                let mut class = [0u16; 64];
                let n = GetClassNameW(hwnd, class.as_mut_ptr(), 64);
                if String::from_utf16_lossy(&class[..n.max(0) as usize]) != "ConsoleWindowClass" {
                    return None;
                }
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                // No title bar and no frame: Windows' colours stay off it.
                SetWindowLongPtrW(hwnd, GWL_STYLE, style & !((WS_CAPTION | WS_THICKFRAME) as isize));
                SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
                let window = Window(hwnd as isize, std::cell::OnceCell::new(), std::cell::Cell::new(None), Grips::new(hwnd as isize));
                window.hide_scroll_bars();
                Some(window)
            }
        }

        fn hwnd(&self) -> windows_sys::Win32::Foundation::HWND {
            self.0 as _
        }

        /// Where the window's cells are in it: left, top, right, bottom,
        /// from its top left corner. `None` if the console does not say.
        fn cells(&self) -> Option<[i32; 4]> {
            use windows_sys::Win32::Foundation::{POINT, RECT};
            use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
            use windows_sys::Win32::System::Console::{CONSOLE_FONT_INFOEX, CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetCurrentConsoleFontEx, GetStdHandle, STD_OUTPUT_HANDLE};
            use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};
            // SAFETY: plain Win32 calls; the structs outlive them.
            unsafe {
                let out = GetStdHandle(STD_OUTPUT_HANDLE);
                let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
                let mut font = CONSOLE_FONT_INFOEX { cbSize: std::mem::size_of::<CONSOLE_FONT_INFOEX>() as u32, ..Default::default() };
                let (mut window, mut client, mut origin) = (RECT::default(), RECT::default(), POINT::default());
                if GetConsoleScreenBufferInfo(out, &mut info) == 0
                    || GetCurrentConsoleFontEx(out, 0, &mut font) == 0
                    || GetWindowRect(self.hwnd(), &mut window) == 0
                    || GetClientRect(self.hwnd(), &mut client) == 0
                    || ClientToScreen(self.hwnd(), &mut origin) == 0
                {
                    return None;
                }
                let (fw, fh) = (font.dwFontSize.X as i32, font.dwFontSize.Y as i32);
                if fw <= 0 || fh <= 0 {
                    return None;
                }
                let cols = (info.srWindow.Right - info.srWindow.Left + 1) as i32;
                let rows = (info.srWindow.Bottom - info.srWindow.Top + 1) as i32;
                let (x, y) = (origin.x - window.left, origin.y - window.top);
                Some([x, y, x + (cols * fw).min(client.right), y + (rows * fh).min(client.bottom)])
            }
        }

        pub fn has_grips(&self) -> bool {
            self.3.is_some()
        }

        pub fn place_grips(&self) {
            if let Some(grips) = &self.3 {
                grips.place(self.hwnd());
            }
        }

        pub fn hide_scroll_bars(&self) {
            use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_HSCROLL, WS_VSCROLL};
            let bars = (WS_VSCROLL | WS_HSCROLL) as isize;
            // SAFETY: plain Win32 calls on the console's window.
            unsafe {
                let style = GetWindowLongPtrW(self.hwnd(), GWL_STYLE);
                if style & bars != 0 {
                    SetWindowLongPtrW(self.hwnd(), GWL_STYLE, style & !bars);
                    SetWindowPos(self.hwnd(), std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
                }
            }
        }

        /// Puts the window back where it was last time: the saved
        /// [x, y, width, height].
        pub fn restore_rect(&self, [x, y, width, height]: [i32; 4]) {
            use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};
            // SAFETY: plain Win32 call on the console's window.
            unsafe {
                SetWindowPos(self.hwnd(), std::ptr::null_mut(), x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }

        /// The window's rect now, as [x, y, width, height], to save.
        pub fn current_rect(&self) -> [i32; 4] {
            use windows_sys::Win32::Foundation::RECT;
            use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
            // SAFETY: plain Win32 call; the struct outlives it.
            unsafe {
                let mut r = RECT::default();
                GetWindowRect(self.hwnd(), &mut r);
                [r.left, r.top, r.right - r.left, r.bottom - r.top]
            }
        }

        /// The console's own background colour, where the terminal shows
        /// no cells; the console's first one back for the terminal's own
        /// colours.
        pub fn paint_background(&self, color: ratatui::style::Color) {
            use windows_sys::Win32::System::Console::{CONSOLE_SCREEN_BUFFER_INFOEX, GetConsoleScreenBufferInfoEx, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleScreenBufferInfoEx};
            // SAFETY: `info` is sized and outlives the calls.
            unsafe {
                let out = GetStdHandle(STD_OUTPUT_HANDLE);
                let mut info = CONSOLE_SCREEN_BUFFER_INFOEX { cbSize: std::mem::size_of::<CONSOLE_SCREEN_BUFFER_INFOEX>() as u32, ..Default::default() };
                if GetConsoleScreenBufferInfoEx(out, &mut info) == 0 {
                    return;
                }
                let index = ((info.wAttributes >> 4) & 0xF) as usize;
                let first = *self.1.get_or_init(|| info.ColorTable[index]);
                info.ColorTable[index] = match color {
                    ratatui::style::Color::Rgb(r, g, b) => r as u32 | (g as u32) << 8 | (b as u32) << 16,
                    _ => first,
                };
                // The window comes back one cell smaller without this.
                info.srWindow.Right += 1;
                info.srWindow.Bottom += 1;
                SetConsoleScreenBufferInfoEx(out, &info);
            }
        }

        pub fn act(&self, action: WindowAction) {
            use windows_sys::Win32::Foundation::RECT;
            use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
            use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, SW_MINIMIZE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindowAsync};
            // SAFETY: plain Win32 calls on the console's window; the
            // structs outlive them.
            unsafe {
                match action {
                    WindowAction::Minimize => {
                        ShowWindowAsync(self.hwnd(), SW_MINIMIZE);
                    }
                    // Windows would cover the taskbar too with no title bar:
                    // the screen's work area, and back.
                    WindowAction::Maximize => {
                        let [l, t, r, b] = match self.2.take() {
                            Some(before) => before,
                            None => {
                                let mut now = RECT::default();
                                GetWindowRect(self.hwnd(), &mut now);
                                self.2.set(Some([now.left, now.top, now.right, now.bottom]));
                                let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                                GetMonitorInfoW(MonitorFromWindow(self.hwnd(), MONITOR_DEFAULTTONEAREST), &mut info);
                                let w = info.rcWork;
                                // The frame, hidden, goes past the work area.
                                let [l, t, r, b] = self.cells().unwrap_or([0, 0, now.right - now.left, now.bottom - now.top]);
                                let (right, bottom) = (now.right - now.left - r, now.bottom - now.top - b);
                                [w.left - l, w.top - t, w.right + right, w.bottom + bottom]
                            }
                        };
                        SetWindowPos(self.hwnd(), std::ptr::null_mut(), l, t, r - l, b - t, SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                    WindowAction::Drag => {
                        self.2.set(None);
                        follow(self.0, None);
                    }
                    WindowAction::Resize(edge) => {
                        self.2.set(None);
                        follow(self.0, Some(edge));
                    }
                }
            }
        }
    }

    /// Thin windows of loc.ai's own along the console window's left, right
    /// and bottom edges, nearly transparent: over them Windows shows the
    /// resize cursors, which loc.ai cannot set over the console's window;
    /// pressed, they resize it. Owned by it, they stay above it and hide
    /// with it.
    #[cfg(windows)]
    pub(crate) struct Grips([isize; 3], std::cell::Cell<Option<[i32; 4]>>);

    #[cfg(windows)]
    static CONSOLE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

    #[cfg(windows)]
    impl Grips {
        /// How thick they are, and how far the corners reach along them.
        const THICK: i32 = 6;
        const CORNER: i32 = 18;

        fn new(console: isize) -> Option<Grips> {
            use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DispatchMessageW, GWLP_USERDATA, GetMessageW, LWA_ALPHA, MSG, RegisterClassW, SetLayeredWindowAttributes, SetWindowLongPtrW, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP};
            CONSOLE.store(console, std::sync::atomic::Ordering::SeqCst);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let class: Vec<u16> = "locai-grip".encode_utf16().chain([0]).collect();
                // SAFETY: plain Win32 calls; `class` and `msg` outlive them.
                unsafe {
                    let wc = WNDCLASSW { lpfnWndProc: Some(grip_proc), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
                    RegisterClassW(&wc);
                    let mut made = [0isize; 3];
                    for (kind, slot) in made.iter_mut().enumerate() {
                        let h = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 1, 1, console as _, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
                        if h.is_null() {
                            let _ = tx.send(None);
                            return;
                        }
                        SetWindowLongPtrW(h, GWLP_USERDATA, kind as isize);
                        // Not quite clear: a clear one gets no clicks.
                        SetLayeredWindowAttributes(h, 0, 1, LWA_ALPHA);
                        *slot = h as isize;
                    }
                    let _ = tx.send(Some(made));
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        DispatchMessageW(&msg);
                    }
                }
            });
            rx.recv().ok().flatten().map(|made| Grips(made, std::cell::Cell::new(None)))
        }

        /// Along the window's edges again when it has moved or resized.
        fn place(&self, console: windows_sys::Win32::Foundation::HWND) {
            use windows_sys::Win32::Foundation::RECT;
            use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos};
            let g = Self::THICK;
            // SAFETY: plain Win32 calls; `r` outlives them.
            unsafe {
                let mut r = RECT::default();
                if IsIconic(console) != 0 || GetWindowRect(console, &mut r) == 0 {
                    return;
                }
                let key = [r.left, r.top, r.right, r.bottom];
                if self.1.get() == Some(key) {
                    return;
                }
                self.1.set(Some(key));
                // Below the header's row, which drags the window.
                let top = r.top + 3 * g;
                let places = [(r.left, top, g, r.bottom - top), (r.right - g, top, g, r.bottom - top), (r.left, r.bottom - g, r.right - r.left, g)];
                for (h, (x, y, w, height)) in self.0.iter().zip(places) {
                    SetWindowPos(*h as _, std::ptr::null_mut(), x, y, w, height, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
                }
            }
        }
    }

    /// A grip's answers to Windows: which edge the mouse is on (the
    /// cursor follows from it), and a press starts resizing the console.
    #[cfg(windows)]
    unsafe extern "system" fn grip_proc(h: windows_sys::Win32::Foundation::HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
        use super::app::Edge;
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, GWLP_USERDATA, GetWindowLongPtrW, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, MA_NOACTIVATE, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_NCLBUTTONDOWN};
        // SAFETY: called by Windows on the grips' thread with their handles.
        unsafe {
            match msg {
                WM_NCHITTEST => {
                    let (x, y) = (lparam as u16 as i16 as i32, (lparam >> 16) as u16 as i16 as i32);
                    let mut r = RECT::default();
                    GetWindowRect(h, &mut r);
                    let c = Grips::CORNER;
                    let edge = match GetWindowLongPtrW(h, GWLP_USERDATA) {
                        0 if y >= r.bottom - c => HTBOTTOMLEFT,
                        0 => HTLEFT,
                        1 if y >= r.bottom - c => HTBOTTOMRIGHT,
                        1 => HTRIGHT,
                        _ if x < r.left + c => HTBOTTOMLEFT,
                        _ if x >= r.right - c => HTBOTTOMRIGHT,
                        _ => HTBOTTOM,
                    };
                    edge as isize
                }
                WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
                WM_NCLBUTTONDOWN => {
                    let edge = match wparam as u32 {
                        HTLEFT => Edge::Left,
                        HTRIGHT => Edge::Right,
                        HTBOTTOMLEFT => Edge::BottomLeft,
                        HTBOTTOMRIGHT => Edge::BottomRight,
                        _ => Edge::Bottom,
                    };
                    follow(CONSOLE.load(std::sync::atomic::Ordering::SeqCst), Some(edge));
                    0
                }
                _ => DefWindowProcW(h, msg, wparam, lparam),
            }
        }
    }

    /// The mouse moves or resizes the window now (`follow`).
    #[cfg(windows)]
    static FOLLOWING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// Moves (or with an edge resizes) the window after the mouse while its
    /// button is down: the console does not tell loc.ai about the mouse
    /// once it leaves the window, so this asks Windows where it is.
    #[cfg(windows)]
    fn follow(hwnd: isize, edge: Option<super::app::Edge>) {
        use super::app::Edge;
        use std::sync::atomic::Ordering;
        use windows_sys::Win32::Foundation::{POINT, RECT};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, GetWindowRect, SM_SWAPBUTTON, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos};
        if FOLLOWING.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || {
            let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
            // SAFETY: plain Win32 calls; the structs outlive them.
            unsafe {
                let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
                let (mut start, mut rect) = (POINT::default(), RECT::default());
                GetCursorPos(&mut start);
                GetWindowRect(hwnd, &mut rect);
                let mut last = start;
                let (min_w, min_h) = (420, 220);
                while GetAsyncKeyState(button as i32) < 0 {
                    let mut now = POINT::default();
                    GetCursorPos(&mut now);
                    if (now.x, now.y) != (last.x, last.y) {
                        last = now;
                        let (dx, dy) = (now.x - start.x, now.y - start.y);
                        let RECT { mut left, mut top, mut right, mut bottom } = rect;
                        match edge {
                            None => (left, right, top, bottom) = (left + dx, right + dx, top + dy, bottom + dy),
                            Some(edge) => {
                                if matches!(edge, Edge::Left | Edge::BottomLeft) {
                                    left = (left + dx).min(right - min_w);
                                }
                                if matches!(edge, Edge::Right | Edge::BottomRight) {
                                    right = (right + dx).max(left + min_w);
                                }
                                if matches!(edge, Edge::Bottom | Edge::BottomLeft | Edge::BottomRight) {
                                    bottom = (bottom + dy).max(top + min_h);
                                }
                            }
                        }
                        let keep = if edge.is_none() { SWP_NOSIZE } else { 0 };
                        SetWindowPos(hwnd, std::ptr::null_mut(), left, top, right - left, bottom - top, SWP_NOZORDER | SWP_NOACTIVATE | keep);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(8));
                }
            }
            FOLLOWING.store(false, Ordering::SeqCst);
        });
    }

    #[cfg(not(windows))]
    impl Window {
        pub fn own() -> Option<Window> {
            None
        }
        pub fn hide_scroll_bars(&self) {}
        pub fn place_grips(&self) {}
        pub fn has_grips(&self) -> bool {
            false
        }
        pub fn paint_background(&self, _: ratatui::style::Color) {}
        pub fn act(&self, _: WindowAction) {}
        pub fn restore_rect(&self, _: [i32; 4]) {}
        pub fn current_rect(&self) -> [i32; 4] {
            [0, 0, 0, 0]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{has_braille, scaled_font_height};

    #[test]
    #[cfg(windows)]
    fn the_spinner_needs_a_font_with_braille() {
        assert!(has_braille("Cascadia Mono", false) && has_braille("Consolas", true));
        assert!(!has_braille("Consolas", false) && !has_braille("", false));
    }

    #[test]
    fn the_font_height_is_the_base_times_the_scale_rounded() {
        assert_eq!(scaled_font_height(16, 1.0), 16, "scale 1 keeps the base height");
        assert_eq!(scaled_font_height(16, 1.5), 24, "1.5 rounds 24 exactly");
        assert_eq!(scaled_font_height(16, 1.2), 19, "1.2 rounds 19.2 down to 19");
        assert_eq!(scaled_font_height(16, 1.25), 20, "1.25 rounds 20 exactly");
        assert_eq!(scaled_font_height(16, 2.0), 32, "scale 2 doubles it");
        assert_eq!(scaled_font_height(16, 3.0), 48, "scale 3 triples it");
        assert_eq!(scaled_font_height(20, 1.35), 27, "20 * 1.35 = 27 exactly");
    }

    #[test]
    fn the_font_height_never_drops_below_one() {
        assert_eq!(scaled_font_height(16, 0.01), 1, "a tiny scale still leaves one row");
        assert_eq!(scaled_font_height(1, 0.4), 1, "even a small base stays at 1");
    }

    #[test]
    fn a_missing_base_height_yields_no_change() {
        assert_eq!(scaled_font_height(0, 1.5), 0, "no base means the caller keeps the font");
        assert_eq!(scaled_font_height(-8, 2.0), 0, "a broken base too");
    }
}
