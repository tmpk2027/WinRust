//! IME composition for the Launchpad search pill: the preedit is drawn in the
//! pill (underlined), the candidate list anchors under it, and while composing
//! the keys are the IME's — Enter commits a candidate instead of launching an
//! app, Esc cancels the preedit instead of closing the grid. Without this the
//! full-screen topmost grid composed at the screen corner with no preview.

use super::*;
use windows_sys::Win32::UI::Input::Ime::*;

thread_local! {
    static PREEDIT: RefCell<String> = const { RefCell::new(String::new()) };
    static ANCHOR: Cell<(i32, i32, i32)> = const { Cell::new((0, 0, 0)) }; // caret x, pill top, pill bottom (client px)
}

pub(super) fn preedit() -> String {
    PREEDIT.with_borrow(Clone::clone)
}

pub(super) fn composing() -> bool {
    PREEDIT.with_borrow(|s| !s.is_empty())
}

pub(super) fn reset() {
    PREEDIT.set(String::new());
}

/// The pill's caret spot in client pixels, from the last paint's geometry.
fn anchor() -> (i32, i32, i32) {
    let (w, _) = SIZE.get();
    let (sx, sy, _, sy2) = paint::search_rect(w);
    (sc(sx + 48), sc(sy + 10), sc(sy2))
}

unsafe fn read(ctx: HIMC, kind: IME_COMPOSITION_STRING) -> Option<String> {
    let bytes = ImmGetCompositionStringW(ctx, kind, null_mut(), 0);
    if bytes < 0 || bytes % 2 != 0 { return None }
    if bytes == 0 { return Some(String::new()) }
    let mut buf = vec![0u16; bytes as usize / 2];
    let n = ImmGetCompositionStringW(ctx, kind, buf.as_mut_ptr().cast(), bytes as u32);
    if n < 0 || n > bytes || n % 2 != 0 { return None }
    Some(String::from_utf16_lossy(&buf[..n as usize / 2]))
}

/// One IME/focus message; `Some` when handled. The result string is inserted
/// into QUERY here, so DefWindowProc must not send it again as WM_CHAR.
pub(super) unsafe fn message(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_SETFOCUS => {
            CreateCaret(hw, null_mut(), 1, sc(20));
            let a = anchor();
            ANCHOR.set(a);
            SetCaretPos(a.0, a.1);
            winrust_common::ime::place_candidate(hw, a.0, a.1, a.2);
            None
        }
        WM_KILLFOCUS => {
            DestroyCaret();
            reset(); // focus lost mid-composition: no stale preedit on the next open
            None
        }
        WM_IME_SETCONTEXT => Some(DefWindowProcW(hw, msg, wp, lp & !(ISC_SHOWUICOMPOSITIONWINDOW as isize))),
        WM_IME_STARTCOMPOSITION => {
            reset();
            let a = anchor();
            ANCHOR.set(a);
            winrust_common::ime::place_candidate(hw, a.0, a.1, a.2);
            Some(0)
        }
        WM_IME_COMPOSITION => {
            let ctx = ImmGetContext(hw);
            if ctx.is_null() { return None }
            let flags = lp as u32;
            let result = (flags & GCS_RESULTSTR != 0).then(|| read(ctx, GCS_RESULTSTR)).flatten();
            let pre = if flags & (GCS_COMPSTR | GCS_CURSORPOS | GCS_COMPATTR | GCS_COMPCLAUSE) != 0 {
                read(ctx, GCS_COMPSTR).unwrap_or_default()
            } else { String::new() };
            ImmReleaseContext(hw, ctx);
            if flags & GCS_RESULTSTR != 0 && result.is_none() { return None }
            PREEDIT.set(pre);
            if let Some(text) = result.filter(|s| !s.is_empty()) {
                QUERY.with_borrow_mut(|q| q.extend(text.chars().filter(|c| !c.is_control())));
                refilter();
            }
            InvalidateRect(hw, null(), 0);
            Some(0)
        }
        WM_IME_ENDCOMPOSITION => {
            reset();
            InvalidateRect(hw, null(), 0);
            Some(0)
        }
        WM_IME_REQUEST => Some(winrust_common::ime::answer_request(wp, lp, ANCHOR.get())),
        _ => None,
    }
}
