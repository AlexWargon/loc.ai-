use crate::service::{self, Event};
use serde_json::Value;
use std::{os::windows::process::CommandExt, process::Command, sync::mpsc::Sender, time::Duration};

#[derive(Clone, Default, Debug)]
pub struct Resources {
    pub ram_used: Option<f64>,
    pub ram_total: Option<f64>,
    pub commit_free: Option<f64>,
    pub vram_used: Option<f64>,
    pub vram_total: Option<f64>,
    pub arena_mib: Option<u64>,
    pub gpu_cache_mib: Option<u64>,
    pub engine_busy: bool,
}
pub fn from_metrics(v: &Value, r: &mut Resources) {
    let h = &v["hardware"];
    r.vram_used = h["gpu_mem_used"].as_f64().map(|n| n / 1073741824.0);
    r.vram_total = h["gpu_mem_total"].as_f64().map(|n| n / 1073741824.0);
    r.arena_mib = v["engine"]["arena_mib"].as_u64();
    r.gpu_cache_mib = v["engine"]["expert_cache_mib"].as_u64();
    r.engine_busy = v["live"]["state"].as_str().is_some_and(|s| s != "idle")
        || v["live"]["queued"].as_u64().unwrap_or(0) > 0;
}
pub fn start(tx: Sender<Event>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let Ok(client) = service::client(2) else {
            return;
        };
        loop {
            let mut r = Resources::default();
            let mut memory: windows_sys::Win32::System::SystemInformation::MEMORYSTATUSEX =
                unsafe { std::mem::zeroed() };
            memory.dwLength = std::mem::size_of_val(&memory) as u32;
            if unsafe {
                windows_sys::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut memory)
            } != 0
            {
                r.ram_total = Some(memory.ullTotalPhys as f64 / 1073741824.0);
                r.ram_used =
                    Some((memory.ullTotalPhys - memory.ullAvailPhys) as f64 / 1073741824.0);
                r.commit_free = Some(memory.ullAvailPageFile as f64 / 1073741824.0);
            }
            if let Ok(v) = client
                .get(format!("{}/metrics", service::URL))
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.json::<Value>())
            {
                from_metrics(&v, &mut r);
            }
            if r.vram_used.is_none() {
                if let Ok(out) = Command::new("nvidia-smi")
                    .args([
                        "--query-gpu=memory.used,memory.total",
                        "--format=csv,noheader,nounits",
                    ])
                    .creation_flags(0x08000000)
                    .output()
                {
                    if out.status.success() {
                        let text = String::from_utf8_lossy(&out.stdout);
                        if let Some(line) = text.lines().next() {
                            let mut parts = line
                                .split(',')
                                .map(|s| s.trim().parse::<f64>().ok().map(|n| n / 1024.0));
                            r.vram_used = parts.next().flatten();
                            r.vram_total = parts.next().flatten();
                        }
                    }
                }
            }
            if tx.send(Event::Resources(r)).is_err() {
                break;
            }
            ctx.request_repaint();
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_arena_and_remote_generation_without_fake_zeroes() {
        let mut r = Resources::default();
        from_metrics(
            &serde_json::json!({"engine":{"arena_mib":6384},"live":{"state":"generating","queued":0},"hardware":{"gpu_mem_used":4294967296u64}}),
            &mut r,
        );
        assert_eq!(r.arena_mib, Some(6384));
        assert_eq!(r.vram_used, Some(4.0));
        assert!(r.engine_busy);
        assert!(r.vram_total.is_none());
    }
}
