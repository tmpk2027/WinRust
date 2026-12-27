//! The island's home panel data: the stash (files dropped on the pill, kept in
//! `%APPDATA%\topbar-island-stash.txt`), dragging a stashed file or a fresh screenshot back out
//! into any program, microphone/camera-in-use from Windows' own ConsentStore, the live output
//! peak for the music waveform, and the panel's summary lines (to-dos, notifications, calendar).
//! Every read is local and failure-isolated: a missing file or key just means an empty line.

use super::*;

pub(super) const STASH_CAP: usize = 12;
thread_local! {
    static STASH: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    static PRIVACY: Cell<(u64, bool, bool)> = const { Cell::new((0, false, false)) }; // read at, mic, camera
    static PEAK: Cell<(u64, f32)> = const { Cell::new((0, 0.0)) };
}

fn stash_file() -> std::path::PathBuf { crate::appdata_file("topbar-island-stash.txt") }

/// The stashed file paths, newest first. Paths that no longer exist are dropped (and the file
/// rewritten) so the panel never offers a dead drag.
pub(super) fn stash() -> Vec<String> {
    STASH.with_borrow_mut(|s| {
        let v = s.get_or_insert_with(|| {
            std::fs::read_to_string(stash_file()).unwrap_or_default().lines().map(str::to_string).collect()
        });
        let alive: Vec<String> = v.iter().filter(|p| std::path::Path::new(p).exists()).cloned().collect();
        if alive.len() != v.len() {
            *v = alive;
            save(v);
        }
        v.clone()
    })
}
fn save(v: &[String]) {
    let _ = std::fs::write(stash_file(), v.iter().map(|p| format!("{p}\n")).collect::<String>());
}
/// Files dropped on the pill join the stash; returns how many are held now.
pub(super) fn stash_add(paths: &[String]) -> usize {
    let ok: Vec<String> = paths.iter().filter(|p| !p.contains(['\n', '\r']) && std::path::Path::new(p).exists()).cloned().collect();
    let merged = pure::stash_merge(&stash(), &ok, STASH_CAP);
    save(&merged);
    let n = merged.len();
    STASH.with_borrow_mut(|s| *s = Some(merged));
    n
}
pub(super) fn stash_clear() {
    save(&[]);
    STASH.with_borrow_mut(|s| *s = Some(Vec::new()));
}
/// A stashed file's short name for the panel.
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

/// One summary line of the home panel: (glyph, text). To-dos from the same file as the to-do
/// widget, notifications from Windows' list the calendar shows, the next reminder, the stash
/// and the last copied text. Empty parts are left out.
pub(super) fn home_lines() -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let todo = std::fs::read_to_string(crate::appdata_file("topbar-todo.txt")).unwrap_or_default();
    let open: Vec<&str> = todo.lines().map(str::trim).filter(|l| {
        !l.is_empty() && !l.starts_with('#') && !l.starts_with("[x]") && !l.starts_with("[X]")
            && !l.starts_with('✓') && !l.to_ascii_lowercase().starts_with("done:")
    }).collect();
    if !open.is_empty() {
        let (n, first) = (open.len(), open[0]);
        out.push(("\u{E73A}", tf!("Задачи: {n} · {first}", "To-dos: {n} · {first}", tw: "待辦 {n} 項 · {first}", zh: "待办 {n} 项 · {first}", es: "Tareas: {n} · {first}", uk: "Завдання: {n} · {first}")));
    }
    if let Ok(list) = crate::notif::LIST.lock() {
        if let Some(notes) = list.as_ref().filter(|v| !v.is_empty()) {
            let first = &notes[0];
            let line = if first.text.is_empty() { first.app.clone() } else { format!("{}: {}", first.app, first.text.lines().next().unwrap_or("")) };
            let n = notes.len();
            out.push((G_BELL, tf!("Уведомления: {n} · {line}", "Notifications: {n} · {line}", tw: "通知 {n} 則 · {line}", zh: "通知 {n} 条 · {line}", es: "Notificaciones: {n} · {line}", uk: "Сповіщення: {n} · {line}")));
        }
    }
    if let Some(r) = next_reminder() {
        out.push(("\u{E787}", r));
    }
    let held = stash();
    if !held.is_empty() {
        let (n, name) = (held.len(), short_name(&held[0]));
        out.push(("\u{E8B7}", tf!("В тайнике: {n} · {name}", "Stashed: {n} · {name}", tw: "暫存 {n} 個檔案 · {name}（拖出即可用）", zh: "暂存 {n} 个文件 · {name}（拖出即可用）", es: "Guardados: {n} · {name}", uk: "У сховку: {n} · {name}")));
    }
    if let Some(text) = crate::hist::recent_text() {
        let one = text.lines().next().unwrap_or("").trim().to_string();
        if !one.is_empty() {
            out.push(("\u{E8C8}", tf!("Скопировано: {one}", "Copied: {one}", tw: "最近複製：{one}", zh: "最近复制：{one}", es: "Copiado: {one}", uk: "Скопійовано: {one}")));
        }
    }
    out.truncate(3);
    out
}
