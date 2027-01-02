//! Input-method (IME) composition shared by every text field of ours, and the
//! layering rule that keeps our always-on-top bars from climbing over the
//! system candidate window while somebody types Chinese in another app.
//!
//! Two rules live here so no field re-invents them:
//! - while a composition is open, Enter/Esc/arrows/Tab belong to the IME
//!   (commit, cancel, pick a candidate), never to the field's own action;
//! - a periodic re-raise (`SetWindowPos(HWND_TOPMOST)`) of a bar or island
//!   must not jump over a visible candidate window: among topmost windows
//!   the newest raise wins, so re-raising once a second buried the candidate
//!   list under the island whenever the two overlapped.

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
    UI::{
        Input::Ime::{
            CANDIDATEFORM, CFS_CANDIDATEPOS, CFS_EXCLUDE, CFS_POINT, COMPOSITIONFORM, GCS_COMPSTR,
            IMR_CANDIDATEWINDOW, IMR_COMPOSITIONWINDOW, ImmGetCompositionStringW, ImmGetContext,
            ImmReleaseContext, ImmSetCandidateWindow, ImmSetCompositionWindow,
        },
        WindowsAndMessaging::{
            GW_HWNDPREV, GetClassNameW, GetWindow, GetWindowRect, IsWindowVisible,
        },
    },
};

/// `VK_PROCESSKEY`: the key was taken by the IME; the app must not act on it.
pub const VK_PROCESSKEY: u32 = 0xE5;

/// Whether a key-down belongs to the IME rather than to the field or window
/// that received it. Pure, so the rule is testable without a live IME.
pub fn key_belongs_to_ime(composing: bool, vk: u32) -> bool {
    // A process key is the IME's by definition, composition or not (the flag
    // can lag a message behind). While composing, every ordinary key is the
    // IME's too: letters extend the preedit, digits/space/arrows pick a
    // candidate, Enter commits it, Esc cancels it, Backspace edits it.
    // Bare modifiers change nothing in the composition and stay the app's,
    // so a Ctrl chord the field handles is not swallowed by a stale flag.
    if vk == VK_PROCESSKEY {
        return true;
    }
    composing && !matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

/// Whether window `h` (this thread's) has an open IME composition: the
/// preedit string is not empty. Native `EDIT` fields and owner-drawn fields
/// alike; a null context (IME disabled for the window) is not composing.
///
/// # Safety
/// `h` must be a live window of the calling thread.
pub unsafe fn composing(h: HWND) -> bool {
    unsafe {
        if h.is_null() {
            return false;
        }
        let ctx = ImmGetContext(h);
        if ctx.is_null() {
            return false;
        }
        let bytes = ImmGetCompositionStringW(ctx, GCS_COMPSTR, std::ptr::null_mut(), 0);
        ImmReleaseContext(h, ctx);
        bytes > 0
    }
}

/// Tells the IME where the caret is (client coordinates of `h`): composition
/// text at `(x, y)`, candidate list excluded from the field box
/// `x..x+1, y..bottom`, so it opens under the field instead of at (0, 0).
///
/// # Safety
/// `h` must be a live window of the calling thread.
pub unsafe fn place_candidate(h: HWND, x: i32, y: i32, bottom: i32) {
    unsafe {
        if h.is_null() {
            return;
        }
        let ctx = ImmGetContext(h);
        if ctx.is_null() {
            return;
        }
        let pt = POINT { x, y };
        let area = RECT { left: x, top: y, right: x + 1, bottom };
        ImmSetCompositionWindow(ctx, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: pt, rcArea: area });
        ImmSetCandidateWindow(ctx, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: pt, rcArea: area });
        ImmReleaseContext(h, ctx);
    }
}

/// Answers `WM_IME_REQUEST` for a field whose caret anchor `(x, top, bottom)`
/// (client coordinates) is known: TSF input methods (Microsoft Pinyin among
/// them) ask the window instead of taking the `hIMC` position, and an
/// unanswered request leaves their candidate list at the screen corner.
/// Returns 0 when the question is not one we answer.
///
/// # Safety
/// `lp` must be the `WM_IME_REQUEST` lParam of a live message.
pub unsafe fn answer_request(wp: WPARAM, lp: LPARAM, anchor: (i32, i32, i32)) -> isize {
    unsafe {
        if lp == 0 {
            return 0;
        }
        let (x, top, bottom) = anchor;
        match wp as u32 {
            IMR_COMPOSITIONWINDOW => {
                let cf = lp as usize as *mut COMPOSITIONFORM;
                (*cf).dwStyle = CFS_POINT;
                (*cf).ptCurrentPos = POINT { x, y: top };
                1
            }
            IMR_CANDIDATEWINDOW => {
                let cand = lp as usize as *mut CANDIDATEFORM;
                (*cand).dwIndex = 0;
                (*cand).dwStyle = CFS_CANDIDATEPOS;
                (*cand).ptCurrentPos = POINT { x, y: bottom };
                1
            }
            _ => 0,
        }
    }
}

/// Whether a window class names an IME candidate/composition UI. Microsoft
/// Pinyin's list is `Microsoft.IME.CandidateWindow`, the TSF frame is
/// `CiceroUIWndFrame` / `MSCTFIME UI`; third-party IMEs name theirs with
/// "IME" and "Candidate" too. A browser or editor class never matches.
pub fn is_candidate_class(class: &str) -> bool {
    let c = class.to_ascii_lowercase();
    c == "msctfime ui"
        || c == "ciceroUIWndFrame".to_ascii_lowercase()
        || (c.contains("ime") && (c.contains("candidate") || c.contains("composition")))
}

/// One window above ours in the topmost band, as the re-raise rule sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Above {
    pub visible: bool,
    pub overlaps: bool,
    pub candidate: bool,
}

/// Whether a periodic re-raise is needed at all: only a visible, overlapping
/// window that is not the IME candidate list is worth climbing over. Nothing
/// above (the usual case) needs no raise, and a candidate list above stays
/// above — it is the user's typing, not a rival bar.
pub fn retop_needed(above: &[Above]) -> bool {
    above.iter().any(|w| w.visible && w.overlaps && !w.candidate)
}

/// The windows above `h` in z-order, nearest first, capped so a pathological
/// desktop cannot make the once-a-second check walk forever.
///
/// # Safety
/// `h` must be a live window.
pub unsafe fn above_windows(h: HWND) -> Vec<Above> {
    unsafe {
        let mut mine: RECT = std::mem::zeroed();
        if h.is_null() || GetWindowRect(h, &mut mine) == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut w = GetWindow(h, GW_HWNDPREV);
        while !w.is_null() && out.len() < 64 {
            let mut r: RECT = std::mem::zeroed();
            let visible = IsWindowVisible(w) != 0 && GetWindowRect(w, &mut r) != 0;
            let overlaps = visible
                && r.left < mine.right && mine.left < r.right
                && r.top < mine.bottom && mine.top < r.bottom;
            if overlaps {
                let mut cls = [0u16; 128];
                let n = GetClassNameW(w, cls.as_mut_ptr(), cls.len() as i32).max(0) as usize;
                let class = String::from_utf16_lossy(&cls[..n.min(cls.len())]);
                out.push(Above { visible, overlaps, candidate: is_candidate_class(&class) });
            }
            w = GetWindow(w, GW_HWNDPREV);
        }
        out
    }
}

/// Whether `h` should re-raise itself over what is above it now (see
/// [`retop_needed`]). Callers keep their own show/hide logic; this only
/// answers the z-order question.
///
/// # Safety
/// `h` must be a live window.
pub unsafe fn should_retop(h: HWND) -> bool {
    retop_needed(&unsafe { above_windows(h) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composing_keys_belong_to_the_ime_not_the_field() {
        // Enter commits, Esc cancels, arrows/digits pick, letters extend:
        // none of them may trigger the field's own action mid-composition.
        for vk in [0x0D, 0x1B, 0x09, 0x08, 0x20, 0x25, 0x26, 0x27, 0x28, b'Z' as u32, b'1' as u32] {
            assert!(key_belongs_to_ime(true, vk), "{vk:#x}");
            assert!(!key_belongs_to_ime(false, vk), "{vk:#x}");
        }
        assert!(key_belongs_to_ime(false, VK_PROCESSKEY));
        // bare modifiers stay the app's even while composing
        for vk in [0x10, 0x11, 0x12, 0x5B, 0xA2] {
            assert!(!key_belongs_to_ime(true, vk), "{vk:#x}");
        }
    }

    #[test]
    fn candidate_classes_are_recognised_and_apps_are_not() {
        for class in ["Microsoft.IME.CandidateWindow", "MSCTFIME UI", "CiceroUIWndFrame", "Sogou_IME_Candidate"] {
            assert!(is_candidate_class(class), "{class}");
        }
        for class in ["Chrome_WidgetWin_1", "MozillaWindowClass", "topbar_island", "Shell_TrayWnd", ""] {
            assert!(!is_candidate_class(class), "{class}");
        }
    }

    #[test]
    fn a_periodic_reraise_never_climbs_over_the_candidate_list() {
        let cand = Above { visible: true, overlaps: true, candidate: true };
        let rival = Above { visible: true, overlaps: true, candidate: false };
        let hidden = Above { visible: false, overlaps: true, candidate: false };
        let elsewhere = Above { visible: true, overlaps: false, candidate: false };
        assert!(!retop_needed(&[]), "nothing above: no raise, candidate stays wherever it is");
        assert!(!retop_needed(&[cand]), "only the candidate list above: leave it");
        assert!(retop_needed(&[cand, rival]), "a real rival over us is still climbed over");
        assert!(!retop_needed(&[hidden, elsewhere]), "invisible or non-overlapping windows do not count");
    }
}
