//! Background Win32 clipboard reading and writing.

use super::*;
use super::panel::resize_and_repaint;
use super::pack::*;
use super::store::*;

/// Posted to the bar when a copy has been read: `read_done` keeps it.
pub const READ: u32 = WM_APP + 61;
/// A navigation key forwarded from the low-level hook. The panel is WS_EX_NOACTIVATE and never takes the focus,
/// so it cannot receive WM_KEYDOWN itself; the hook posts this instead (same trick as the Alt+Tab switcher).
pub const KEY: u32 = WM_APP + 62;
/// Panel hwnd exposed to the hook thread; the panel state itself is thread-local on the UI thread.
pub(super) static PANEL_HW: AtomicIsize = AtomicIsize::new(0);
pub(super) const CLOSE_TIMER: usize = 1;
static READING: AtomicBool = AtomicBool::new(false);
static AGAIN: AtomicBool = AtomicBool::new(false);
static READ_OUT: Mutex<Vec<Content>> = Mutex::new(Vec::new());

/// WM_CLIPBOARDUPDATE. Asking for the data can wait for the app that copied it (it may render it only when asked), and a
/// busy one held the bar meanwhile: the clipboard is read on a thread of its own, one copy after the other.
pub unsafe fn on_update(bar: HWND) {
    AGAIN.store(true, Ordering::SeqCst);
    if READING.swap(true, Ordering::SeqCst) {
        return; // the reader looks again when it is done
    }
    let bar = bar as usize;
    let started = std::thread::Builder::new().name("clipboard".into()).spawn(move || loop {
        while AGAIN.swap(false, Ordering::SeqCst) {
            if let Some(c) = unsafe { read() } {
                READ_OUT.lock().unwrap_or_else(|e| e.into_inner()).push(c);
                unsafe { PostMessageW(bar as HWND, READ, 0, 0) };
            }
        }
        READING.store(false, Ordering::SeqCst);
        // a copy that came in between the last look and now
        if !AGAIN.load(Ordering::SeqCst) || READING.swap(true, Ordering::SeqCst) {
            break;
        }
    });
    if started.is_err() {
        READING.store(false, Ordering::SeqCst);
    }
}

/// The copies the reader has kept go into the history, on the bar's thread.
pub unsafe fn read_done() {
    let fresh = std::mem::take(&mut *READ_OUT.lock().unwrap_or_else(|e| e.into_inner()));
    if fresh.is_empty() {
        return;
    }
    HIST.with_borrow_mut(|v| fresh.into_iter().for_each(|c| push(v, c)));
    HIST.with_borrow(|v| super::ocr::queue_all(v)); // new pictures get their OCR words in the background
    if let Some(hw) = PANEL.with_borrow(|p| p.as_ref().map(|s| s.hwnd)) {
        resize_and_repaint(hw);
    }
}

/// The new text or image, unless the copying app asked clipboard history not to keep it.
pub(super) unsafe fn read() -> Option<Content> {
    let excluded = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"].iter().any(|f| IsClipboardFormatAvailable(format(f)) != 0);
    let has_text = IsClipboardFormatAvailable(CF_UNICODETEXT) != 0;
    let has_dib = IsClipboardFormatAvailable(CF_DIB) != 0;
    let has_files = IsClipboardFormatAvailable(CF_HDROP) != 0;
    if excluded || (!has_text && !has_dib && !has_files) {
        return None;
    }
    // per-app exclusion list: the copying app's exe name against the user's file
    let owner = GetClipboardOwner();
    if !owner.is_null() {
        let mut pid = 0u32;
        GetWindowThreadProcessId(owner, &mut pid);
        if pid != 0 {
            if let (Some(exe), Some(list)) = (winrust_common::proc::exe_name(pid),
                std::env::var_os("APPDATA").and_then(|d| std::fs::read_to_string(std::path::PathBuf::from(d).join("topbar-clip-exclude.txt")).ok())) {
                if excluded_app(&list, &exe) {
                    return None;
                }
            }
        }
    }
    if !open(null_mut()) {
        return None;
    }
    let can_include_fmt = format("CanIncludeInClipboardHistory");
    let mut allowed = true;
    if IsClipboardFormatAvailable(can_include_fmt) != 0 {
        let h = GetClipboardData(can_include_fmt);
        if !h.is_null() {
            let len = GlobalSize(h as _);
            let p = GlobalLock(h as _) as *const u8;
            if !p.is_null() {
                allowed = allows_history(Some(std::slice::from_raw_parts(p, len.min(4))));
                GlobalUnlock(h as _);
            }
        }
    }
    let mut captured = None;
    let mut image = None;
    if allowed && has_files {
        let h = GetClipboardData(CF_HDROP);
        if !h.is_null() {
            let len = GlobalSize(h as _);
            let p = GlobalLock(h as _) as *const u8;
            if !p.is_null() {
                captured = super::files::parse_dropfiles(std::slice::from_raw_parts(p, len)).map(Content::Files);
                GlobalUnlock(h as _);
            }
        }
    }
    if allowed && captured.is_none() && has_text {
        let h = GetClipboardData(CF_UNICODETEXT);
        if !h.is_null() {
            let p = GlobalLock(h as _) as *const u16;
            if !p.is_null() {
                let n = (0..(GlobalSize(h as _) / 2).min(MAX_TEXT_UNITS + 1)).take_while(|&i| *p.add(i) != 0).count();
                let s = if n <= MAX_TEXT_UNITS { String::from_utf16_lossy(std::slice::from_raw_parts(p, n)) } else { String::new() };
                GlobalUnlock(h as _);
                if !s.trim().is_empty() {
                    captured = Some(Content::Text(s));
                }
            }
        }
    }
    if allowed && captured.is_none() && has_dib {
        let h = GetClipboardData(CF_DIB);
        if !h.is_null() {
            let len = GlobalSize(h as _);
            if (40..=MAX_RAW_IMAGE_BYTES).contains(&len) {
                let p = GlobalLock(h as _) as *const u8;
                if !p.is_null() {
                    let bytes = std::slice::from_raw_parts(p, len).to_vec();
                    GlobalUnlock(h as _);
                    if let Some((w, h)) = dib_dims(&bytes).filter(|_| dib_complete(&bytes)) {
                        image = Some((bytes, w, h));
                    }
                }
            }
        }
    }
    CloseClipboard();
    // packed only now: other programs must not wait for the clipboard meanwhile
    captured.or_else(|| image.map(|(dib, w, h)| Content::Image { thumb: thumbnail(&dib, w, h), dib: Packed::new(dib), w, h }))
}

/// Opens the clipboard; another program may have it open for a moment.
pub(crate) unsafe fn open(owner: HWND) -> bool {
    (0..5).any(|i| {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        OpenClipboard(owner) != 0
    })
}

unsafe fn set_bytes(bar: HWND, fmt: u32, bytes: &[u8]) -> bool {
    set_many(bar, &[(fmt, bytes)])
}

/// Several formats in one clipboard session (a file list plus its drop effect).
unsafe fn set_many(bar: HWND, parts: &[(u32, &[u8])]) -> bool {
    let mut blocks: Vec<(u32, HGLOBAL)> = Vec::new();
    for &(fmt, bytes) in parts {
        let g = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if g.is_null() {
            blocks.iter().for_each(|&(_, g)| { GlobalFree(g); });
            return false;
        }
        let p = GlobalLock(g) as *mut u8;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        GlobalUnlock(g);
        blocks.push((fmt, g));
    }
    if !open(bar) {
        blocks.iter().for_each(|&(_, g)| { GlobalFree(g); });
        return false;
    }
    EmptyClipboard();
    let mut ok = true;
    for (fmt, g) in blocks {
        if SetClipboardData(fmt, g as _).is_null() {
            GlobalFree(g); // the clipboard owns the memory only once it took it
            ok = false;
        }
    }
    CloseClipboard();
    ok
}

/// Reads up to `max_chars` characters of Unicode clipboard text without allocating unbounded buffers.
pub(crate) unsafe fn get_text_capped(hw: HWND, max_chars: usize) -> Option<String> {
    if max_chars == 0 || IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 || OpenClipboard(hw) == 0 {
        return None;
    }
    let h = GetClipboardData(CF_UNICODETEXT);
    let mut s = None;
    if !h.is_null() {
        let p = GlobalLock(h as _) as *const u16;
        if !p.is_null() {
            // Allow up to 2 UTF-16 code units per requested char for surrogate pairs.
            let cap = (GlobalSize(h as _) / 2).min(max_chars.saturating_mul(2));
            let n = (0..cap).take_while(|&i| *p.add(i) != 0).count();
            s = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)).chars().take(max_chars).collect());
            GlobalUnlock(h as _);
        }
    }
    CloseClipboard();
    s
}

pub(crate) unsafe fn set_text(bar: HWND, s: &str) -> bool {
    let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
    let bytes = std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2);
    set_bytes(bar, CF_UNICODETEXT, bytes)
}

pub(super) unsafe fn set_entry(bar: HWND, entry: &Entry) -> bool {
    match &entry.content {
        Content::Text(s) => set_text(bar, s),
        Content::Image { dib, .. } => dib.unpack().is_some_and(|b| set_bytes(bar, CF_DIB, &b)),
        Content::Files(paths) => {
            // DROPEFFECT_COPY: pasting the card copies the files, never moves them
            let effect = 1u32.to_le_bytes();
            set_many(bar, &[(CF_HDROP, &super::files::build_dropfiles(paths)), (format("Preferred DropEffect"), &effect)])
        }
    }
}

