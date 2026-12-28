//! A button released over the previews: drop a dragged card, a media or thumbnail button, close, or bring forward.

use super::*;
use super::preview_state::{DRAG_CARD, PV, PV_AWAY, PV_BAR, PV_HOLD, PreviewCard, PreviewHold, move_card};
use super::preview_wnd::layout_cards;
use super::thumbbar;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;

pub(super) unsafe fn release(hwnd: HWND, msg: u32, x: i32, y: i32) {
    if msg == WM_LBUTTONUP && let Some((source, sx, sy)) = DRAG_CARD.take() {
        if GetCapture() == hwnd { ReleaseCapture(); }
        if (sx - x).abs() >= sc(4) || (sy - y).abs() >= sc(4) {
            let (mut cards, cx, to) = PV.with_borrow(|p| (p.cards.clone(), p.cx, card_at(&p.rects, x, y)));
            if to.is_some() {
                // dropped on another card: reorder, as before
                if to.is_some_and(|k| move_card(&mut cards, source, k)) {
                    crate::buttons::order_previews(&cards.iter().filter_map(PreviewCard::window_hwnd).collect::<Vec<_>>());
                    layout_cards(hwnd, cards, cx);
                }
            } else {
                // dragged out of the preview: move the window itself there (any screen), size kept;
                // Esc during the drag cancels before anything moves
                let mut pt = POINT { x, y };
                ClientToScreen(hwnd, &mut pt);
                move_window_to(source, pt);
                hide_preview();
            }
            return;
        }
    }
    if msg == WM_LBUTTONUP && PV_HOLD.get() == PreviewHold::WaitingRelease {
        // a header click released over a card (e.g. top bar or multi-row grid) must not pick or close that window
        PV_HOLD.set(PreviewHold::Hover);
        PV_AWAY.set(0);
        SetTimer(hwnd, 1, 150, None);
        return;
    }
    let Some((k, card, r, media)) = PV.with_borrow(|p| card_at(&p.rects, x, y).map(|k| (k, p.cards[k].clone(), p.rects[k], p.media.get(k).copied().unwrap_or(false)))) else { return };
    if msg == WM_LBUTTONUP && media {
        let tb = PV.with_borrow(|p| p.tb.get(k).cloned().unwrap_or_default());
        if tb.is_empty() {
            if let Some(j) = media_hit(&r, x, y) {
                crate::quick::media(j);
                InvalidateRect(hwnd, null(), 0);
                return;
            }
        } else if let Some(j) = tb_hit(&r, tb.len(), x, y) {
            if !tb[j as usize].enabled() {
                return;
            }
            if let Some(w) = card.window_hwnd() {
                thumbbar::click(w, tb[j as usize].id);
            }
            hide_preview();
            return;
        }
    }
    let c = close_rect(&r);
    let is_close = msg == WM_MBUTTONUP || (x >= c.left && x < c.right && y >= c.top && y < c.bottom);
    match card {
        PreviewCard::Group { members, focus, .. } => {
            let member_hwnds: Vec<HWND> = members.iter().map(|&(w, _)| w).collect();
            if is_close {
                for &w in &member_hwnds {
                    close_window(w);
                }
                let mut rest = PV.with_borrow(|p| p.cards.clone());
                if k < rest.len() && rest[k].is_group() {
                    rest.remove(k);
                }
                rest.retain(|card| match card {
                    PreviewCard::Window(w) => !member_hwnds.contains(w),
                    PreviewCard::Group { .. } => true,
                });
                if rest.is_empty() {
                    hide_preview();
                } else {
                    let mut wr: RECT = zeroed();
                    GetWindowRect(hwnd, &mut wr);
                    layout_cards(hwnd, rest, if vert() && PV_BAR.get().is_null() { (wr.top + wr.bottom) / 2 } else { (wr.left + wr.right) / 2 });
                }
            } else {
                hide_preview();
                bring_group(&member_hwnds, Some(focus));
            }
        }
        PreviewCard::Window(w) => {
            if is_close {
                close_window(w);
                let mut rest = PV.with_borrow(|p| p.cards.clone());
                if rest.is_empty() {
                    return;
                }
                if k < rest.len() && rest[k].window_hwnd() == Some(w) {
                    rest.remove(k);
                } else {
                    rest.retain(|card| card.window_hwnd() != Some(w));
                }
                let mut pruned = Vec::with_capacity(rest.len());
                for card in rest {
                    match card {
                        PreviewCard::Group { mut members, work, focus } => {
                            members.retain(|&(mw, _)| mw != w);
                            if members.len() >= 2 {
                                let next_focus = if members.iter().any(|&(mw, _)| mw == focus) { focus } else { members[0].0 };
                                pruned.push(PreviewCard::Group { members, work, focus: next_focus });
                            }
                        }
                        other => pruned.push(other),
                    }
                }
                if pruned.is_empty() {
                    hide_preview();
                } else {
                    let mut wr: RECT = zeroed();
                    GetWindowRect(hwnd, &mut wr);
                    layout_cards(hwnd, pruned, if vert() && PV_BAR.get().is_null() { (wr.top + wr.bottom) / 2 } else { (wr.left + wr.right) / 2 });
                }
            } else {
                hide_preview();
                bring(w);
            }
        }
    }
}

/// Where a window of width `w` lands when its preview is dropped at `pt`: centred on the pointer,
/// clamped so a title-bar strip stays on the work area it was dropped on.
pub(super) fn drop_pos(pt: (i32, i32), w: i32, work: RECT) -> (i32, i32) {
    let x = (pt.0 - w / 2).clamp(work.left - w + 80, (work.right - 80).max(work.left - w + 80));
    let y = (pt.1 - 20).clamp(work.top, (work.bottom - 40).max(work.top));
    (x, y)
}

unsafe fn move_window_to(w: HWND, pt: POINT) {
    if IsWindow(w) == 0 {
        return;
    }
    if IsZoomed(w) != 0 || IsIconic(w) != 0 {
        ShowWindowAsync(w, SW_RESTORE); // a maximized/minimized window ignores the move
    }
    let mut r: RECT = zeroed();
    if GetWindowRect(w, &mut r) == 0 {
        return;
    }
    let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let work = if GetMonitorInfoW(mon, &mut mi) != 0 { mi.rcWork } else { r };
    let (x, y) = drop_pos((pt.x, pt.y), r.right - r.left, work);
    SetWindowPos(w, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    bring(w);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_preview_centres_on_the_pointer_and_stays_reachable() {
        let work = RECT { left: 1920, top: 0, right: 3840, bottom: 1040 }; // the second screen
        assert_eq!(drop_pos((2880, 520), 800, work), (2480, 500));
        assert_eq!(drop_pos((1920, 0), 800, work), (1920 - 400, 0)); // centred on the edge, half still on screen
        assert_eq!(drop_pos((0, 0), 800, work), (1920 - 720, 0)); // clamped: an 80px title strip stays reachable
        assert_eq!(drop_pos((9999, 9999), 800, work), (3840 - 80, 1000));
    }
}
