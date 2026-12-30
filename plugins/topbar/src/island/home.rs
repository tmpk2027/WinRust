//! The island's home panel data: dragging a fresh screenshot back out into any program,
//! microphone/camera-in-use from Windows' own ConsentStore, the live output
//! peak for the music waveform, and the panel's summary lines (to-dos, notifications, calendar).
//! Every read is local and failure-isolated: a missing file or key just means an empty line.

use super::*;

thread_local! {
    static PRIVACY: Cell<(u64, bool, bool)> = const { Cell::new((0, false, false)) }; // read at, mic, camera
    static PEAK: Cell<(u64, f32)> = const { Cell::new((0, 0.0)) };
}

/// A file's short name for the panel.
pub(super) fn short_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

/// Drags one file out of the island into any program (chat, folder, editor): the shell's own
/// data object for the file, so the drop is a real copy/move/link as the target offers.
/// Blocks until the drag ends, like every OLE drag source. False when the file is gone.
pub(super) unsafe fn drag_out(hwnd: HWND, path: &str) -> bool {
    use windows::{Win32::{System::{Com::IDataObject, Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE}}, UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop}}, core::HSTRING};
    let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(path), None) else { return false };
    let Ok(data) = item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) else { return false };
    SHDoDragDrop(Some(windows::Win32::Foundation::HWND(hwnd)), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK).is_ok()
}

/// Is an app using the microphone / camera right now? Windows records it in the ConsentStore
/// (the same source as the tray privacy icons); read at most twice a second, local only.
pub(super) fn privacy() -> (bool, bool) {
    let t = now();
    let (at, mic, cam) = PRIVACY.get();
    if at != 0 && t.saturating_sub(at) < 500 {
        return (mic, cam);
    }
    let v = (cap_in_use("microphone"), cap_in_use("webcam"));
    PRIVACY.set((t, v.0, v.1));
    v
}
fn cap_in_use(cap: &str) -> bool {
    let base = format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{cap}");
    let mut keys = vec![base.clone()];
    for sub in winrust_common::reg::subkeys(&base) {
        keys.push(format!(r"{base}\{sub}"));
        if sub == "NonPackaged" {
            for app in winrust_common::reg::subkeys(&format!(r"{base}\NonPackaged")) {
                keys.push(format!(r"{base}\NonPackaged\{app}"));
            }
        }
    }
    keys.iter().any(|k| {
        let (mut start, mut stop) = (0u64, 0u64);
        for (name, ty, data) in winrust_common::reg::values(k) {
            if ty == 11 && data.len() >= 8 {
                let v = u64::from_le_bytes(data[..8].try_into().unwrap());
                if name == "LastUsedTimeStart" { start = v; }
                if name == "LastUsedTimeStop" { stop = v; }
            }
        }
        pure::in_use(start, stop)
    })
}

/// The live peak of the default output (0..1) for the waveform, read at most every 50 ms.
/// Any failure (no device, no meter) reads as silence and the bars fall back to a gentle idle.
pub(super) fn peak() -> f32 {
    let t = now();
    let (at, v) = PEAK.get();
    if at != 0 && t.saturating_sub(at) < 50 {
        return v;
    }
    let v = read_peak().unwrap_or(0.0);
    PEAK.set((t, v));
    v
}
fn read_peak() -> Option<f32> {
    use windows::Win32::{Media::Audio::{Endpoints::IAudioMeterInformation, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender}, System::Com::{CLSCTX_ALL, CoCreateInstance}};
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = all.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let meter: IAudioMeterInformation = dev.Activate(CLSCTX_ALL, None).ok()?;
        meter.GetPeakValue().ok()
    }
}

/// How many notifications wait unread in Windows' list (the calendar's list): the clock pill's
/// bell badge. A busy list lock reads as none rather than waiting on another thread.
pub(super) fn unread() -> usize {
    crate::notif::LIST.try_lock().map(|list| list.as_ref().map_or(0, Vec::len)).unwrap_or(0)
}

/// One line of the home panel. A notification line carries its note: clicking it opens
/// that notification's app (and, for WeChat/QQ, its conversation when it can be found).
pub(super) struct HomeLine {
    pub glyph: &'static str,
    pub text: String,
    pub note: Option<crate::notif::Note>,
}

fn line(glyph: &'static str, text: String) -> HomeLine {
    HomeLine { glyph, text, note: None }
}

/// The home panel lines: every notification on its own line (newest first, never grouped
/// into an "app ×N" summary), then to-dos, the next reminder and the last copied text
/// in whatever room is left. Three lines fit the open island; the calendar's list
/// (right click the island, Notifications) scrolls through all of them.
pub(super) fn home_lines() -> Vec<HomeLine> {
    let mut out = Vec::new();
    if let Ok(list) = crate::notif::LIST.lock() {
        if let Some(notes) = list.as_ref() {
            for n in notes.iter().take(3) {
                let text = if n.text.is_empty() {
                    n.app.clone()
                } else if n.app.is_empty() {
                    n.text.lines().next().unwrap_or("").to_string()
                } else {
                    format!("{}: {}", n.app, n.text.lines().next().unwrap_or(""))
                };
                out.push(HomeLine { glyph: G_BELL, text, note: Some(n.clone()) });
            }
        }
    }
    let todo = std::fs::read_to_string(crate::appdata_file("topbar-todo.txt")).unwrap_or_default();
    let open: Vec<&str> = todo.lines().map(str::trim).filter(|l| {
        !l.is_empty() && !l.starts_with('#') && !l.starts_with("[x]") && !l.starts_with("[X]")
            && !l.starts_with('✓') && !l.to_ascii_lowercase().starts_with("done:")
    }).collect();
    if !open.is_empty() {
        let (n, first) = (open.len(), open[0]);
        out.push(line("\u{E73A}", tf!("Задачи: {n} · {first}", "To-dos: {n} · {first}", tw: "待辦 {n} 項 · {first}", zh: "待办 {n} 项 · {first}", es: "Tareas: {n} · {first}", uk: "Завдання: {n} · {first}")));
    }
    if let Some(r) = next_reminder() {
        out.push(line("\u{E787}", r));
    }
    if let Some(text) = crate::hist::recent_text() {
        let one = text.lines().next().unwrap_or("").trim().to_string();
        if !one.is_empty() {
            out.push(line("\u{E8C8}", tf!("Скопировано: {one}", "Copied: {one}", tw: "最近複製：{one}", zh: "最近复制：{one}", es: "Copiado: {one}", uk: "Скопійовано: {one}")));
        }
    }
    out.truncate(3);
    out
}
