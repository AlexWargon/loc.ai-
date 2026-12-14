//! Capture only a client area owned by this command's Windows job.
//! Never fall back to a desktop rectangle (other windows may cover it).
use super::{AtomicBool, Duration, Job, Ordering};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, RECT},
    Graphics::Gdi::*,
    Storage::Xps::PrintWindow,
    System::{
        JobObjects::IsProcessInJob,
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::WindowsAndMessaging::*,
};

struct Candidate<'a> {
    job: &'a Job,
    hwnd: HWND,
    area: i64,
}

fn owned(hwnd: HWND, job: &Job) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut member = 0;
        let ok = IsProcessInJob(process, job.0, &mut member);
        CloseHandle(process);
        ok != 0 && member != 0
    }
}

unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
    // EnumWindows invokes us synchronously with the stack value below.
    unsafe {
        let best = &mut *(data as *mut Candidate<'_>);
        let mut r = RECT::default();
        if IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 && GetClientRect(hwnd, &mut r) != 0 {
            let area = i64::from(r.right) * i64::from(r.bottom);
            if area > best.area && owned(hwnd, best.job) {
                best.hwnd = hwnd;
                best.area = area;
            }
        }
    }
    1
}

pub(super) fn window(job: &Job, cancel: &AtomicBool) -> Result<Option<(String, String)>, String> {
    let mut best = Candidate {
        job,
        hwnd: std::ptr::null_mut(),
        area: 0,
    };
    unsafe {
        EnumWindows(Some(visit), &mut best as *mut _ as LPARAM);
    }
    if best.hwnd.is_null() {
        return Ok(None);
    }
    let handle = best.hwnd as isize;
    let mut r = RECT::default();
    if unsafe { GetClientRect(best.hwnd, &mut r) } == 0 || !owned(best.hwnd, job) {
        return Ok(None);
    }
    let (w, h) = (r.right, r.bottom);
    if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 16_000_000 {
        return Err("Unsupported client dimensions".into());
    }
    // PrintWindow is synchronous. The supervisor can still terminate a
    // non-responsive child on timeout or user cancellation.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(pixels(handle as HWND, w, h));
    });
    for _ in 0..50 {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(frame) => {
                let bytes = frame?;
                if !owned(best.hwnd, job) {
                    return Err("Window closed during capture".into());
                }
                return encode(w as u32, h as u32, bytes).map(Some);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return Err("Capture worker stopped".into()),
        }
    }
    Err("Window did not respond".into())
}

fn pixels(hwnd: HWND, w: i32, h: i32) -> Result<Vec<u8>, String> {
    // A top-down 32-bit DIB has exactly width*4 bytes per row. Copy before
    // deleting the bitmap, and release every GDI object on all return paths.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return Err("No capture DC".into());
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut ptr = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, std::ptr::null_mut(), 0);
        let mut frame = None;
        if !bitmap.is_null() && !ptr.is_null() {
            let old = SelectObject(dc, bitmap);
            if !old.is_null() {
                let len = w as usize * h as usize * 4;
                std::ptr::write_bytes(ptr.cast::<u8>(), 0, len);
                // PW_CLIENTONLY | PW_RENDERFULLCONTENT
                if PrintWindow(hwnd, dc, 3) != 0 {
                    GdiFlush();
                    frame = Some(std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec());
                }
                SelectObject(dc, old);
            }
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        frame.ok_or_else(|| "Cannot render client area".into())
    }
}

fn encode(w: u32, h: u32, mut bytes: Vec<u8>) -> Result<(String, String), String> {
    use base64::Engine;
    let mut varied = 0usize;
    let first = bytes.get(..3).ok_or("Empty frame")?.to_vec();
    for pixel in bytes.chunks_exact_mut(4) {
        if pixel[..3] != first {
            varied += 1;
        }
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let rgba = image::RgbaImage::from_raw(w, h, bytes).ok_or("Invalid frame")?;
    let frame = image::DynamicImage::ImageRgba8(rgba)
        .thumbnail(1280, 960)
        .to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88)
        .encode_image(&frame)
        .map_err(|e| e.to_string())?;
    let note = if varied < (w as usize * h as usize) / 100 + 1 {
        "Nearly uniform frame: blank scene or unavailable GPU capture. Do not report visual success."
    } else {
        "Inspect the frame for actual scene content. A single frame does not verify interaction."
    };
    Ok((
        format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(jpeg)
        ),
        format!("Captured {w}x{h} client frame; test process stopped. {note}"),
    ))
}

#[test]
fn blank_frame_is_not_proof_of_rendering() {
    let (url, note) = encode(64, 64, vec![90; 64 * 64 * 4]).unwrap();
    assert!(note.contains("uniform"));
    assert!(url.starts_with("data:image/jpeg;base64,"));
}
