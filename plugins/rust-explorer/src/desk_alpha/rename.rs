//! The desktop's inline rename box in live layered mode: SysListView32's EDIT control is a child of the layered
//! desktop list and the compositor draws its text itself. The box follows the desktop label's own wrap width and
//! GDI font (the same `wrap_label` / label mask code), wraps the whole name instead of forcing one line, and is
//! centred on the icon; the native EDIT is kept on the same rect so clicks and arrow keys line up with the text.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use super::font::desktop_logfont;
use crate::w;
use std::{cell::{Cell, RefCell}, ptr};

thread_local! {
    /// The EDIT control's font (same face/size as the drawn desktop labels); replaced on the next rename.
    static EDIT_FONT: Cell<isize> = const { Cell::new(0) };
    /// The drawn/client rect of the rename box: the list view may move its EDIT child while typing, so the
    /// compositor draws the box at this fixed rect and puts the native EDIT back on it.
    static BOX: RefCell<Option<RECT>> = const { RefCell::new(None) };
    /// (icon centre x, label top, label wrap width, desktop width) of the item being renamed.
    static ANCHOR: RefCell<Option<(i32, i32, i32, i32)>> = const { RefCell::new(None) };
    static BLINK_ON: Cell<bool> = const { Cell::new(true) };
    static BLINK_TIMER: Cell<bool> = const { Cell::new(false) };
    /// The native EDIT caret is hidden exactly once per rename (HideCaret/ShowCaret are counted:
    /// hiding on every render/keystroke drove the count so negative no later caret could show).
    static NATIVE_CARET_HIDDEN: Cell<bool> = const { Cell::new(false) };
}

pub(super) const BLINK_TIMER_ID: usize = 0x0D57;
const BLINK_MS: u32 = 530;

pub(super) fn box_rect() -> Option<RECT> { BOX.with_borrow(|b| *b) }
pub(super) fn blink_on() -> bool { BLINK_ON.get() }
pub(super) fn blink_toggle() { BLINK_ON.set(!BLINK_ON.get()); }
pub(crate) fn reset_blink() { BLINK_ON.set(true); }
/// Only the live (layered) desktop draws the rename caret itself; on a static wallpaper the native
/// EDIT paints the box, so its own caret must stay visible there.
pub(super) fn draw_caret(live: bool, edit_visible: bool) -> bool { live && edit_visible }
/// Hides the native EDIT caret once, after it has focus (before focus the EDIT shows it again on
/// WM_SETFOCUS, so hiding then would be undone and leave a second caret beside the drawn one).
/// Live mode only: hiding it on a static wallpaper left no caret at all, as nothing draws one there.
pub(crate) unsafe fn hide_native_caret(edit: HWND) {
    if LIVE_MODE.get() && !edit.is_null() && GetFocus() == edit && !NATIVE_CARET_HIDDEN.replace(true) { HideCaret(edit); }
}
/// Balances `hide_native_caret` when the rename ends, while the EDIT still owns the caret.
pub(crate) unsafe fn show_native_caret(edit: HWND) {
    if !edit.is_null() && NATIVE_CARET_HIDDEN.replace(false) { ShowCaret(edit); }
}
pub(super) unsafe fn blink_start(list: HWND) {
    if !BLINK_TIMER.replace(true) {
        BLINK_ON.set(true);
        SetTimer(list, BLINK_TIMER_ID, BLINK_MS, None);
    }
}
pub(super) unsafe fn blink_stop(list: HWND) {
    if BLINK_TIMER.replace(false) { KillTimer(list, BLINK_TIMER_ID); }
    BOX.with_borrow_mut(|b| *b = None);
    ANCHOR.with_borrow_mut(|a| *a = None);
}
/// The rename is still open but the native EDIT paints it (static wallpaper): stop blinking the
/// drawn caret without forgetting the box, so switching back to live mid-rename keeps its place.
pub(super) unsafe fn blink_pause(list: HWND) {
    if BLINK_TIMER.replace(false) { KillTimer(list, BLINK_TIMER_ID); }
    BLINK_ON.set(true);
}

unsafe fn box_for(lines: i32, line_h: i32) -> Option<RECT> {
    let (cx, lbl_top, max_lbl_w, cw) = ANCHOR.with_borrow(|a| *a)?;
    let (pad_x, pad_y) = (crate::ui::sc(8).max(6), crate::ui::sc(4).max(2));
    let box_w = (max_lbl_w + pad_x * 2).max(crate::ui::sc(64));
    let box_h = (line_h * lines.max(1) + pad_y * 2).max(crate::ui::sc(24));
    let left = (cx - box_w / 2).clamp(crate::ui::sc(4), (cw - box_w - crate::ui::sc(4)).max(crate::ui::sc(4)));
    let top = (lbl_top - pad_y).max(crate::ui::sc(2));
    let r = RECT { left, top, right: left + box_w, bottom: top + box_h };
    BOX.with_borrow_mut(|b| *b = Some(r));
    Some(r)
}

/// Recomputes the box for the current text (it grows by a line when the name wraps further) and returns it.
pub(super) unsafe fn box_for_text(text: &str) -> Option<RECT> {
    let (_, _, max_lbl_w, _) = ANCHOR.with_borrow(|a| *a)?;
    let layout = super::edit_box::layout_edit_text(text, max_lbl_w)?;
    box_for(layout.lines.len() as i32, layout.line_h)
}

/// Places the rename EDIT control over the desktop label: full displayed name, centred on the icon, wrapped to the
/// label's own width (like the label), and remembers its rect so the list view cannot shrink or move it while typing.
pub(crate) unsafe fn begin_rename(list: HWND, edit: HWND, item: usize, is_dir: bool, name: &str) {
    let shown = crate::edit_name(name, true); // the real name, not the repaired display (see edit_name)
    let (cw, anchor) = STATE.with_borrow(|s| {
        (s.cw.max(1), s.items.iter().find(|it| it.idx == item).map(|it| (it.cx, it.lbl_top, it.max_lbl_w)))
    });
    let lf = desktop_logfont();
    let hf = CreateFontIndirectW(&lf);
    if hf.is_null() {
        crate::ui::select_rename_stem(edit, is_dir, name);
        return;
    }
    let old = EDIT_FONT.replace(hf as isize);
    SendMessageW(edit, WM_SETFONT, hf as usize, 1);
    if old != 0 && old != hf as isize { DeleteObject(old as HGDIOBJ); }
    let (cx, lbl_top, max_lbl_w) = match anchor {
        Some((cx, top, w)) => (cx, top, w.max(24)),
        None => {
            let mut r = RECT { left: LVIR_ICON as i32, ..std::mem::zeroed() };
            if SendMessageW(list, LVM_GETITEMRECT, item, &mut r as *mut _ as isize) == 0 {
                (cw / 2, crate::ui::sc(40), crate::ui::sc(160))
            } else {
                ((r.left + r.right) / 2, r.bottom + crate::ui::sc(4), crate::ui::sc(160))
            }
        }
    };
    ANCHOR.with_borrow_mut(|a| *a = Some((cx, lbl_top, max_lbl_w, cw)));
    let Some(er) = box_for_text(&shown) else { return; };
    reset_blink();
    crate::ui::EDIT_ROW.set(item as isize);
    crate::ui::EDIT_RECT.set(er);
    let style = GetWindowLongPtrW(edit, GWL_STYLE);
    SetWindowLongPtrW(edit, GWL_STYLE, style & !(WS_BORDER as isize));
    let pad_x = crate::ui::sc(8).max(6);
    SendMessageW(edit, 0x00D3, 0x0003, ((pad_x & 0xFFFF) | ((pad_x & 0xFFFF) << 16)) as isize);
    SetWindowPos(edit, ptr::null_mut(), er.left, er.top, er.right - er.left, er.bottom - er.top,
        SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    // Select only the stem of the *displayed* name, after the list view has filled the box: for `a.b.c.R` that is
    // `a.b.c` (last dot only); a name without an extension (or a folder) is selected whole.
    let stem = crate::ui::stem_utf16_len(&shown, is_dir);
    let _ = crate::wm::LABEL_FULL.post(edit as isize, (w(&shown), stem));
    hide_native_caret(edit);
}
/// One blink of the caret: only the box is painted again.
pub(super) unsafe fn blink_tick(list: HWND) {
    blink_toggle();
    let dirty = box_rect().map(|r| RECT { left: r.left - 2, top: r.top - 2, right: r.right + 2, bottom: r.bottom + 2 });
    super::render::render_core(list, dirty, None);
}

#[cfg(test)]
mod tests {
    use super::draw_caret;

    #[test]
    fn only_the_live_desktop_draws_the_rename_caret() {
        assert!(draw_caret(true, true));
        // static wallpaper: the native EDIT paints the box, its caret stays visible
        assert!(!draw_caret(false, true));
        assert!(!draw_caret(true, false));
        assert!(!draw_caret(false, false));
    }
}
