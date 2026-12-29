//! Muelle-style Genie minimize and restore (opt-in, off by default): the window folds into its
//! taskbar button in horizontal strips, each strip a DWM thumbnail of that slice of the window,
//! narrowing toward the button; bringing it back from the bar plays the fold in reverse while the
//! window is still minimized, then restores it for real. Any failure (no thumbnail, protected
//! window, animations off) leaves the system minimize/restore untouched: the overlay is only a
//! picture, and the DWM transition guard is dropped when the animation ends, so a crash
//! mid-flight restores normal transitions.
use super::*;
use windows_sys::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE, DWM_TNP_VISIBLE,
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};

const STRIPS: i32 = 28;
const MS: u64 = 420;
static BUSY: AtomicBool = AtomicBool::new(false);
/// Where each Genie-minimized window was and which button it folded into, so the restore can
/// unfold from the same button. A window minimized before the bar started (or with Genie off)
/// has no entry and restores the plain way. Capped; dead windows are dropped on the way in.
static FOLDED: Mutex<Vec<(isize, RECT, RECT)>> = Mutex::new(Vec::new());
/// Each window's button rect as of the last button rebuild (the bar thread's layout, readable
/// from the switch thread a restore runs on: BTNS itself is thread-local to the bar). A restore
/// unfolds from where the button stands now, not where it stood when the window folded.
static BUTTONS: Mutex<Vec<(isize, RECT)>> = Mutex::new(Vec::new());

/// The bar thread, after a button rebuild: snapshot where every window's button now stands.
/// Only while Genie is on; turning it off drops the snapshot.
pub(crate) unsafe fn note_layout() {
    let bar = BAR.load(Relaxed) as HWND;
    let mut snap = BUTTONS.lock().unwrap_or_else(|e| e.into_inner());
    snap.clear();
    if !on() || bar.is_null() {
        return;
    }
    BTNS.with_borrow(|b| {
        for btn in b.iter() {
            for &w in &btn.wins {
                snap.push((w as isize, button_rect(w, bar)));
            }
        }
    });
}

pub(crate) fn on() -> bool {
    opt(Opt::GenieMin) != 0 && winrust_common::motion::enabled()
}

/// One strip's destination (overlay-relative) at progress `t` (0..1): row `row` of the source rect
/// `src`, folding toward the button rect `dst` (both screen coords; `origin` is the overlay's corner).
/// Lower rows lead, upper rows follow, so the window pours into the button like a genie into a lamp.
fn strip_dest(t: f32, row: i32, src: RECT, dst: RECT, origin: (i32, i32)) -> RECT {
    let frac = row as f32 / STRIPS as f32; // 0 top .. 1 bottom
    let lead = ((t * 1.35) - (1.0 - frac) * 0.35).clamp(0.0, 1.0);
    let e = lead * lead * (3.0 - 2.0 * lead); // smoothstep
    let (sw, sh) = ((src.right - src.left) as f32, (src.bottom - src.top) as f32);
    let (dw, dh) = ((dst.right - dst.left) as f32, (dst.bottom - dst.top) as f32);
    let w = sw + (dw - sw) * e;
    let cx = (src.left as f32 + sw / 2.0) + ((dst.left as f32 + dw / 2.0) - (src.left as f32 + sw / 2.0)) * e;
    let row_h = sh / STRIPS as f32;
    let y0 = src.top as f32 + frac * sh;
    let y = y0 + ((dst.top as f32 + dh * frac) - y0) * e;
    let h = (row_h + (dh / STRIPS as f32 - row_h) * e).max(1.0);
    RECT {
        left: (cx - w / 2.0) as i32 - origin.0,
        top: y as i32 - origin.1,
        right: (cx + w / 2.0) as i32 - origin.0,
        bottom: (y + h + 1.0) as i32 - origin.1,
    }
}

fn strip_src(row: i32, size: SIZE) -> RECT {
    let top = size.cy * row / STRIPS;
    let bottom = if row + 1 == STRIPS { size.cy } else { size.cy * (row + 1) / STRIPS };
    RECT { left: 0, top, right: size.cx, bottom: bottom.max(top + 1) }
}

/// EVENT_SYSTEM_MINIMIZESTART for `w`: fold it into its button. Called on the bar thread; the
/// animation itself runs on a worker so the bar never stalls. One at a time; extras minimize normally.
pub(crate) unsafe fn on_minimize(w: HWND, bar: HWND) {
    if !on() || w.is_null() || bar.is_null() || IsIconic(w) != 0 {
        return;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(w, &mut pid);
    if pid == std::process::id() {
        return; // never fold our own windows
    }
    let mut affinity = WDA_NONE;
    if GetWindowDisplayAffinity(w, &mut affinity) != 0 && affinity != WDA_NONE {
        return; // protected content: no thumbnail, system minimize as usual
    }
    let mut src: RECT = zeroed();
    if GetWindowRect(w, &mut src) == 0 || src.right - src.left < 80 || src.bottom - src.top < 60 {
        return;
    }
    let dst = button_rect(w, bar);
    // The DWM-transition guard is made here, on the event thread, before the system minimize
    // gets going, and moves into the worker; if a fold is already in flight the closure (and
    // the guard) is dropped unused and the window minimizes the plain way. The fold record is
    // written by run() only once its thumbnails registered: a fold that never played must not
    // leave a record a later restore would unfold from.
    let guard = winrust_common::fg::NoTransitions::new(w);
    let (w, src, dst) = (w as isize, src, dst);
    shared::spawn_one(&BUSY, move || unsafe { run(w as HWND, src, dst, false, Some(guard)); });
}

/// The window is gone for good: its fold record must not unfold a recycled handle later.
pub(crate) fn forget(w: HWND) {
    FOLDED.lock().unwrap_or_else(|e| e.into_inner()).retain(|&(x, _, _)| x != w as isize);
}

/// Bringing a Genie-minimized window back from the bar: unfold it from its button first (the
/// window is still minimized under the picture), synchronously on the caller's switch thread.
/// True when the unfold played; false (Genie off, no record, another fold in flight, protected)
/// leaves the plain restore to the caller at once. Interrupting is safe: a newer switch request
/// is checked by the caller after this returns, and a minimize during the unfold simply wins
/// after it, as it would against the system animation.
pub(crate) unsafe fn restore_first(w: HWND) -> bool {
    if !on() || w.is_null() || IsIconic(w) == 0 {
        return false;
    }
    // Busy first: a restore that cannot play must not consume the record (the next restore
    // of the same window, once the fold in flight ends, still unfolds).
    if BUSY.swap(true, Relaxed) {
        return false; // one fold at a time; this restore goes the plain way, no queueing delay
    }
    let rec = {
        let mut folded = FOLDED.lock().unwrap_or_else(|e| e.into_inner());
        folded.iter().position(|&(x, _, _)| x == w as isize).map(|i| folded.remove(i))
    };
    let Some((_, src, old_dst)) = rec else {
        BUSY.store(false, Relaxed);
        return false;
    };
    // Only src is kept from the fold: the button may have moved since (buttons rebuilt, bar
    // dragged to another edge), so dst is where the button stands now; the fold's own dst is
    // the fallback when the snapshot has no button for this window.
    let dst = BUTTONS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|&&(x, _)| x == w as isize).map(|&(_, r)| r).unwrap_or(old_dst);
    let played = run(w, src, dst, true, None);
    BUSY.store(false, Relaxed);
    played
}

unsafe fn run(w: HWND, src: RECT, dst: RECT, reverse: bool, guard: Option<winrust_common::fg::NoTransitions>) -> bool {
    // Skip DWM's own shrink while ours plays; dropping the guard restores it, crash or not.
    // A minimize hands in the guard its event thread already made; a restore makes its own.
    let _no_transitions = guard.unwrap_or_else(|| winrust_common::fg::NoTransitions::new(w));
    let origin = (src.left.min(dst.left), src.top.min(dst.top));
    let (ow, oh) = (src.right.max(dst.right) - origin.0, src.bottom.max(dst.bottom) - origin.1);
    if ow <= 0 || oh <= 0 {
        return false;
    }
    let class = wide("topbar_genie");
    let mut wc: WNDCLASSW = zeroed();
    wc.lpfnWndProc = Some(DefWindowProcW);
    wc.hInstance = GetModuleHandleW(null());
    wc.lpszClassName = class.as_ptr();
    RegisterClassW(&wc); // already registered is fine
    let overlay = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        class.as_ptr(), null(), WS_POPUP, origin.0, origin.1, ow, oh, null_mut(), null_mut(), wc.hInstance, null(),
    );
    if overlay.is_null() {
        return false;
    }
    // Magenta key: the overlay itself is invisible, only the DWM strips show.
    SetLayeredWindowAttributes(overlay, 0x00FF00FF, 255, LWA_COLORKEY);
    let mut thumbs: Vec<isize> = Vec::new();
    let mut size = SIZE { cx: 0, cy: 0 };
    for row in 0..STRIPS {
        let mut id = 0isize;
        if DwmRegisterThumbnail(overlay, w, &mut id) != 0 {
            break;
        }
        if row == 0 && DwmQueryThumbnailSourceSize(id, &mut size) < 0 {
            DwmUnregisterThumbnail(id);
            break;
        }
        thumbs.push(id);
        let _ = row;
    }
    if thumbs.len() as i32 != STRIPS || size.cx <= 0 || size.cy <= 0 {
        for id in thumbs { DwmUnregisterThumbnail(id); }
        DestroyWindow(overlay);
        return false; // no picture: the system minimize/restore carries on alone
    }
    if !reverse {
        // the fold is really playing now: only now does the window earn its restore record
        let mut folded = FOLDED.lock().unwrap_or_else(|e| e.into_inner());
        folded.retain(|&(x, _, _)| x != w as isize && IsWindow(x as HWND) != 0);
        folded.push((w as isize, src, dst));
        if folded.len() > 32 {
            folded.remove(0);
        }
    }
    ShowWindow(overlay, SW_SHOWNA);
    let start = GetTickCount64();
    loop {
        let t = ((GetTickCount64() - start) as f32 / MS as f32).min(1.0);
        // minimizing folds 0 -> 1 into the button; restoring unfolds 1 -> 0 out of it
        let fold = if reverse { 1.0 - t } else { t };
        for (row, &id) in thumbs.iter().enumerate() {
            let p = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: strip_dest(fold, row as i32, src, dst, origin),
                rcSource: strip_src(row as i32, size),
                opacity: (255.0 * (1.0 - fold * fold * 0.35)) as u8,
                fVisible: 1,
                fSourceClientAreaOnly: 0,
            };
            DwmUpdateThumbnailProperties(id, &p);
        }
        if t >= 1.0 {
            break;
        }
        // paced by the screen, like every other animation: a fixed 8 ms sleep beats against
        // 120/144/165 Hz and judders; DwmFlush waits for the next composed frame
        let frame = std::time::Instant::now();
        if windows_sys::Win32::Graphics::Dwm::DwmFlush() < 0 || frame.elapsed() < std::time::Duration::from_millis(1) {
            std::thread::sleep(std::time::Duration::from_millis(4)); // no composition (display off, remote): do not spin
        }
    }
    for id in thumbs { DwmUnregisterThumbnail(id); }
    DestroyWindow(overlay);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(l: i32, t: i32, rr: i32, b: i32) -> RECT { RECT { left: l, top: t, right: rr, bottom: b } }
    #[test]
    fn strips_start_on_the_window_and_end_on_the_button() {
        let (src, dst) = (r(100, 100, 900, 700), r(480, 1040, 528, 1080));
        let top = strip_dest(0.0, 0, src, dst, (100, 100));
        assert_eq!((top.left, top.top, top.right), (0, 0, 800));
        let end = strip_dest(1.0, STRIPS - 1, src, dst, (100, 100));
        assert!(end.left >= dst.left - 100 - 2 && end.right <= dst.right - 100 + 2, "folded into the button");
        assert!(end.bottom <= dst.bottom - 100 + 2);
    }
    #[test]
    fn lower_rows_lead_upper_rows() {
        let (src, dst) = (r(0, 0, 800, 600), r(380, 1000, 428, 1040));
        let width = |row| { let d = strip_dest(0.4, row, src, dst, (0, 0)); d.right - d.left };
        assert!(width(STRIPS - 1) < width(0), "the bottom pours first");
    }
    #[test]
    fn source_strips_tile_the_window() {
        let size = SIZE { cx: 800, cy: 601 };
        assert_eq!(strip_src(0, size).top, 0);
        assert_eq!(strip_src(STRIPS - 1, size).bottom, 601);
        for row in 0..STRIPS - 1 {
            assert_eq!(strip_src(row, size).bottom, strip_src(row + 1, size).top);
        }
    }
}
