//! Clipboard panel keyboard handling: navigation, Ctrl+digit paste, category tabs
//! (Ctrl+Tab / Ctrl+Shift+Tab / Left / Right),
//! Ctrl+Enter copy-only, Ctrl+P pin, Ctrl+V paste-a-search-query, and search typing.
//! The panel is no-activate, so these keys arrive forwarded from the keyboard hook.

use super::*;
use super::panel::*;
use super::store::*;
use super::wnd::{delete_at, mutate, toggle_trash};

pub(super) unsafe fn on_key(hw: HWND, vk: u16, scan: u16, shift: bool) {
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
            0x56 if !trash_view => { // Ctrl+V: paste a search query, do not paste a card
                if let Some(t) = super::clipboard::get_text_capped(hw, super::search::MAX_QUERY_CHARS) {
                    PANEL.with_borrow_mut(|p| if let Some(st) = p.as_mut() { st.query = t.trim().chars().take(super::search::MAX_QUERY_CHARS).collect(); st.sel = 0; st.scroll = 0; });
                    resize_and_repaint(hw);
                }
            }
            VK_TAB => { // Ctrl+Tab walks the category tabs, Ctrl+Shift+Tab walks back
                PANEL.with_borrow_mut(|p| if let Some(st) = p.as_mut() { st.filter = next_filter(st.filter, shift); st.sel = 0; st.scroll = 0; st.hover = None; });
                resize_and_repaint(hw);
            }
            _ => {}
        }
        return;
    }
    if !trash_view && super::search::wants_typing(vk) {
        let target = PANEL.with_borrow(|p| p.as_ref().map_or(null_mut(), |s| s.target));
        let changed = PANEL.with_borrow_mut(|p| p.as_mut().is_some_and(|st| super::search::apply_key(&mut st.query, vk, scan, shift, target)));
        if changed {
            PANEL.with_borrow_mut(|p| if let Some(st) = p.as_mut() { st.sel = 0; st.scroll = 0; st.hover = None; });
            resize_and_repaint(hw);
        }
        return;
    }
    match vk {
        VK_ESCAPE if trash_view => toggle_trash(hw), // first Esc leaves the trash, the next closes
        VK_ESCAPE if PANEL.with_borrow(|p| p.as_ref().is_some_and(|s| !s.query.is_empty())) => {
            PANEL.with_borrow_mut(|p| if let Some(st) = p.as_mut() { st.query.clear(); st.sel = 0; st.scroll = 0; });
            resize_and_repaint(hw);
        }
        VK_ESCAPE => close_panel(),
        VK_LEFT | VK_RIGHT if !trash_view => { // the category tabs, from the keyboard
            PANEL.with_borrow_mut(|p| if let Some(st) = p.as_mut() { st.filter = next_filter(st.filter, vk == VK_LEFT); st.sel = 0; st.scroll = 0; st.hover = None; });
            resize_and_repaint(hw);
        }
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

