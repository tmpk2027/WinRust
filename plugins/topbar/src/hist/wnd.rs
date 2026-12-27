//! Clipboard history popup keyboard handling and WndProc.

use super::*;
use super::clipboard::*;
use super::draw::paint;
use super::layout::*;
use super::panel::*;
use super::persist;
use super::store::*;

unsafe fn current_hit(x: i32, y: i32) -> Option<Hit> {
    super::trash::with_list(|v| {
        let (_, ph) = content_and_panel_h(v);
        let scroll = PANEL.with_borrow(|p| p.as_ref().map_or(0, |s| s.scroll));
        hit_test(v, super::trash::showing(), scroll, ph, x, y)
    })
}

/// History <-> trash view, back to the top of the other list.
unsafe fn toggle_trash(hw: HWND) {
    PANEL.with_borrow_mut(|p| {
        if let Some(st) = p.as_mut() {
            st.trash_view = !st.trash_view;
            st.scroll = 0;
            st.sel = 0;
            st.hover = None;
        }
    });
    resize_and_repaint(hw);
}

/// Remove / clear in the history (into the trash), or purge / empty in the trash view.
unsafe fn delete_at(hw: HWND, idx: usize) {
    if super::trash::showing() {
        super::trash::purge(idx);
        resize_and_repaint(hw);
    } else {
        let idx = super::trash::real_index(idx);
        mutate(hw, |v| { super::trash::remove_to_trash(v, idx); });
    }
}

/// A pin, remove, or clear, saved to the pins file and repainted. (Protection is not saved.)
unsafe fn mutate(hw: HWND, f: impl FnOnce(&mut Vec<Entry>)) {
    HIST.with_borrow_mut(|v| {
        f(v);
        persist::save(v);
    });
    resize_and_repaint(hw);
}

unsafe fn on_key(hw: HWND, vk: u16) {
    let trash_view = super::trash::showing();
    let len = super::trash::with_list(|v| v.len());
    // Ctrl+1..9 (forwarded with CTRL_KEY set) pastes that card at once; past the end, nothing happens.
    if vk & CTRL_KEY != 0 {
        let key = vk & !CTRL_KEY;
        let sel = PANEL.with_borrow(|p| p.as_ref().map_or(0, |st| st.sel));
        if trash_view {
            return;
        }
        match key {
            VK_1..=VK_9 if ((key - VK_1) as usize) < len => paste_index((key - VK_1) as usize),
            VK_RETURN if len > 0 => copy_index(sel), // Ctrl+Enter: copy only, no paste
            VK_P if len > 0 => { let idx = super::trash::real_index(sel); mutate(hw, |v| toggle_pin(v, idx)); } // Ctrl+P: keep / unkeep
            VK_TAB => { // Ctrl+Tab: all -> pictures -> texts -> files -> all
                PANEL.with_borrow_mut(|p| if let Some(st) = p.as_mut() { st.filter = (st.filter + 1) % 4; st.sel = 0; st.scroll = 0; st.hover = None; });
                resize_and_repaint(hw);
            }
            _ => {}
        }
        return;
    }
    match vk {
        VK_ESCAPE if trash_view => toggle_trash(hw), // first Esc leaves the trash, the next closes
        VK_ESCAPE => close_panel(),
        VK_UP if len > 0 => {
            let next = PANEL.with_borrow_mut(|p| {
                let st = p.as_mut()?;
                st.sel = st.sel.saturating_sub(1);
                Some(st.sel)
            });
            if let Some(s) = next {
                ensure_visible(s);
                InvalidateRect(hw, null(), 0);
            }
        }
        VK_DOWN if len > 0 => {
            let next = PANEL.with_borrow_mut(|p| {
                let st = p.as_mut()?;
                st.sel = (st.sel + 1).min(len - 1);
                Some(st.sel)
            });
            if let Some(s) = next {
                ensure_visible(s);
                InvalidateRect(hw, null(), 0);
            }
        }
        VK_RETURN if len > 0 => {
            if let Some(s) = PANEL.with_borrow(|p| p.as_ref().map(|st| st.sel)) {
                if trash_view {
                    super::trash::restore(s);
                    resize_and_repaint(hw);
                } else {
                    paste_index(s);
                }
            }
        }
        VK_DELETE if len > 0 => {
            if let Some(s) = PANEL.with_borrow(|p| p.as_ref().map(|st| st.sel)) {
                delete_at(hw, s);
            }
        }
        _ => {}
    }
}

pub(super) unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xffff) as i16 as i32;
    let y = ((lp >> 16) & 0xffff) as i16 as i32;
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hw);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT, // a click (or hover activation) must never focus us
        WM_TIMER if wp == CLOSE_TIMER => {
            // A no-activate panel never gets WA_INACTIVE, so light-dismiss by polling for a click
            // outside our rect. Skip while dragging: the pointer legitimately leaves the rect then.
            let (dragging, target) = PANEL.with_borrow(|p| p.as_ref().map_or((false, null_mut()), |s| (s.dragging, s.target)));
            let fg = GetForegroundWindow();
            if !fg.is_null() && fg != target && !target.is_null() && crate::layout_state::pid_of(target) != std::process::id() {
                close_panel(); // Alt+Tab, or a window that opened: the keys and the paste belong to it now
                return 0;
            }
            if clicked() && !dragging {
                let mut pt: POINT = zeroed();
                let mut rc: RECT = zeroed();
                if GetCursorPos(&mut pt) != 0 && GetWindowRect(hw, &mut rc) != 0 && PtInRect(&rc, pt) == 0 {
                    close_panel();
                }
            }
            0
        }
        KEY => {
            on_key(hw, wp as u16);
            0
        }
        WM_MOUSEMOVE => {
            let hit = current_hit(x, y);
            let mut need_paint = false;
            PANEL.with_borrow_mut(|p| {
                if let Some(st) = p.as_mut() {
                    if !st.tracking {
                        let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hw, dwHoverTime: 0 };
                        TrackMouseEvent(&mut tme);
                        st.tracking = true;
                    }
                    if st.hover != hit {
                        st.hover = hit;
                        need_paint = true;
                    }
                }
            });
            if need_paint {
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        crate::WM_MOUSELEAVE => {
            PANEL.with_borrow_mut(|p| {
                if let Some(st) = p.as_mut() {
                    st.tracking = false;
                    st.hover = None;
                }
            });
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            // Clicking empty space in the header lets the user drag the panel smoothly.
            if current_hit(x, y).is_none() && y < crate::sc(HEAD_H) {
                ReleaseCapture();
                PANEL.with_borrow_mut(|p| {
                    if let Some(st) = p.as_mut() {
                        st.dragging = true;
                    }
                });
                SendMessageW(hw, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0); // modal until the drag ends
                PANEL.with_borrow_mut(|p| {
                    if let Some(st) = p.as_mut() {
                        st.dragging = false;
                    }
                });
            }
            0
        }
        WM_LBUTTONUP => {
            let trash_view = super::trash::showing();
            match current_hit(x, y) {
                Some(Hit::Close) => close_panel(),
                Some(Hit::TrashToggle) => toggle_trash(hw),
                Some(Hit::Clear) if trash_view => {
                    super::trash::empty();
                    resize_and_repaint(hw);
                }
                Some(Hit::Clear) => mutate(hw, super::trash::clear_to_trash),
                Some(Hit::Remove(i)) => delete_at(hw, i),
                Some(Hit::Protect(i)) => {
                    let i = super::trash::real_index(i); HIST.with_borrow_mut(|v| toggle_protection(v, i));
                    resize_and_repaint(hw);
                }
                // In the trash the pin slot is Restore, and clicking the card restores too.
                Some(Hit::Pin(i) | Hit::Card(i)) if trash_view => {
                    super::trash::restore(i);
                    resize_and_repaint(hw);
                }
                Some(Hit::Pin(i)) => { let i = super::trash::real_index(i); mutate(hw, |v| toggle_pin(v, i)); }
                Some(Hit::Card(i)) => paste_index(i),
                None => {}
            }
            0
        }
        WM_RBUTTONUP => {
            let hit = current_hit(x, y);
            if let Some(Hit::Protect(i)) = hit {
                let i = super::trash::real_index(i); HIST.with_borrow_mut(|v| toggle_protection(v, i));
                resize_and_repaint(hw);
            } else if let Some(Hit::Card(i) | Hit::Pin(i) | Hit::Remove(i)) = hit {
                if super::trash::showing() {
                    super::trash::restore(i);
                    resize_and_repaint(hw);
                } else {
                    let i = super::trash::real_index(i);
                    mutate(hw, |v| toggle_pin(v, i));
                }
            }
            0
        }
        WM_MBUTTONUP => {
            if let Some(Hit::Card(i) | Hit::Pin(i) | Hit::Remove(i) | Hit::Protect(i)) = current_hit(x, y) {
                delete_at(hw, i);
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as i16 as i32;
            super::trash::with_list(|v| {
                let (_, ph) = content_and_panel_h(v);
                let ms = max_scroll(v, ph);
                PANEL.with_borrow_mut(|p| {
                    if let Some(st) = p.as_mut() {
                        st.scroll = (st.scroll - delta / 3).clamp(0, ms);
                    }
                });
            });
            InvalidateRect(hw, null(), 0);
            0
        }
        winrust_common::touch::WM_GESTURENOTIFY => {
            winrust_common::touch::allow_vertical_pan(hw);
            DefWindowProcW(hw, msg, wp, lp)
        }
        winrust_common::touch::WM_GESTURE => {
            if let Some(dy) = winrust_common::touch::vertical_pan_logical(hw, lp, crate::sc(96).max(96) as u32) {
                if dy != 0 {
                    super::trash::with_list(|v| {
                        let (_, ph) = content_and_panel_h(v);
                        let ms = max_scroll(v, ph);
                        PANEL.with_borrow_mut(|p| {
                            if let Some(st) = p.as_mut() {
                                st.scroll = st.scroll.saturating_add(dy).clamp(0, ms);
                            }
                        });
                    });
                    InvalidateRect(hw, null(), 0);
                }
                0
            } else {
                DefWindowProcW(hw, msg, wp, lp)
            }
        }
        WM_KEYDOWN => {
            on_key(hw, wp as u16);
            0
        }
        WM_DESTROY => {
            PANEL.with_borrow_mut(|p| {
                if p.as_ref().is_some_and(|s| s.hwnd == hw) {
                    *p = None;
                    PANEL_HW.store(0, Ordering::SeqCst);
                }
            });
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}

