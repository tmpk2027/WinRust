//! topbar: Dynamic Island window procedure, pointer hit-testing, and wake helpers.

use super::*;
use super::feed::lock_state;

/// The pointer over the island, in window px. An open island keeps a margin around it and the strip up to the screen
/// edge. A closed one that shows something (a change, the clock, a countdown) takes its own rectangle and that strip;
/// the line at rest, or nothing at all, takes a short stretch of the very edge of the screen: the place a pointer
/// thrown at the top of the screen lands in, and nothing else is there.
pub(super) unsafe fn pointer_in(hwnd: HWND, open: bool) -> Option<(i32, i32)> {
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    let offset = edge_y() - crate::barmon::top();
    let (shown, tall) = ST.with_borrow(|s| (s.shown, s.h >= 16.0));
    let mut result = None;
    screens::each(hwnd, |surface, area| {
        let edge = area[1] + offset;
        if shown && (open || tall) {
            let mut r: RECT = zeroed();
            GetWindowRect(surface, &mut r);
            let m = if open { sc(8) } else { 0 };
            if p.x >= r.left - m && p.x < r.right + m && p.y >= edge && p.y < r.bottom + m {
                result = Some((p.x - r.left, p.y - r.top));
            }
        } else {
            let cx = area[0] + (area[2] - area[0]) / 2;
            if (p.x - cx).abs() <= sc(28) && p.y >= edge && p.y < edge + sc(3).max(2) {
                result = Some((-1, -1));
            }
        }
    });
    result
}

/// Clicks go through the island (on) or reach it (off).
pub(super) unsafe fn set_through(h: HWND, on: bool) {
    if ST.with_borrow_mut(|s| std::mem::replace(&mut s.through, on)) != on {
        screens::each(h, |h, _| {
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            SetWindowLongW(h, GWL_EXSTYLE, (if on { ex | WS_EX_TRANSPARENT } else { ex & !WS_EX_TRANSPARENT }) as i32);
        });
    }
}

/// The sound goes to the next output in the list (with two of them: to the other one).
pub(super) fn next_output() {
    let d = winrust_common::audio::devices(false);
    if d.len() > 1 {
        let cur = d.iter().position(|x| x.default).unwrap_or(0);
        winrust_common::audio::set_default(&d[(cur + 1) % d.len()].id);
    }
}

/// The button at this window point: the open island's controls only. Folded, the
/// capsules carry no buttons (sound/screenshot/timer live in the expanded island);
/// the download capsule's click is handled in input.rs, the gaps are not the island's.
pub(super) unsafe fn button_at(x: i32, y: i32) -> Option<(RECT, Btn)> {
    if let Some(found) = card::button_at(x, y) {
        return found;
    }
    let (lw, lh, timer) = ST.with_borrow(|s| (s.w, s.h, s.timer_end != 0));
    let (w, hh) = (sc(lw as i32), sc(lh as i32));
    if !has_controls(hh) {
        return None; // folded: no buttons at all, however the pointer rests on it
    }
    let has_media = media().is_some();
    if home_on() {
        // each notification is its own line and opens its own app
        for (i, line) in home::home_lines().iter().enumerate() {
            if let Some(n) = &line.note {
                let r = home_line_rect(w, has_media, i);
                if hit(&r, x, y) {
                    return Some((r, Btn::Note(n.id)));
                }
            }
        }
    }
    buttons(w, hh, has_media, timer, DATE_W.get()).into_iter().find(|(r, _)| hit(r, x, y))
}

pub(super) unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = input::handle(h, msg, wp, lp) {
        return r;
    }
    match msg {
        WM_TIMER if wp == TIMER => {
            if !crate::display_on() {
                // display off: no pointer/media/watch work at 1 Hz, just look again in a second
                SetTimer(h, TIMER, 1000, None);
                return 0;
            }
            let t = now();
            let screen = screen();
            let fs = screen != Screen::Free;
            // The pointer is asked for, not waited for: the window takes no mouse messages while clicks go through it.
            let (was_open, alert) = ST.with_borrow(|s| (s.hover || s.pinned, s.shown && s.hud.is_some()));
            agent::CAN_SHOW.store(on() && !fs, Relaxed);
            let asking = agent::lock().card.is_some() && !fs;
            let hit = if (on() || alert) && !fs { pointer_in(h, was_open || asking) } else { None };
            // Pause only on the actual alert. The strip above it still opens the island.
            let holding = alert && !was_open && hit.is_some_and(|(_, y)| y >= 0);
            let over = if on() && !holding { hit } else { None };
            let hot = over.filter(|_| was_open || asking || !alert).and_then(|(x, y)| button_at(x, y)).map(|(_, b)| b);
            // a pressed button is a drag (a window carried to the top edge) or a click meant for what is under the line
            // (a click on the open island never gets here as one: it is open already)
            let pressed = GetAsyncKeyState(1) < 0 || GetAsyncKeyState(2) < 0;
            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            let (changed, waiting, open) = ST.with_borrow_mut(|s| {
                if fs {
                    // a game or a video has the screen: shut, and not open again when it ends. The answer to a
                    // key stays up over a video; over a game that owns the screen nothing does
                    (s.hover, s.pinned) = (false, false);
                    if stays_away(screen, s.hud.as_ref().is_some_and(|h| h.key), s.hud.as_ref().is_some_and(|h| h.prio == Prio::Urgent)) {
                        s.hud = None;
                    }
                }
                if let Some(hud) = &mut s.hud { hud.hold(t, holding); }
                match over {
                    Some(_) => {
                        s.left = 0;
                        if s.enter == 0 {
                            s.enter = t; // the rest starts
                            s.moved = t;
                        }
                        if s.pt != (pt.x, pt.y) {
                            (s.pt, s.moved) = ((pt.x, pt.y), t);
                        }
                        if pressed && !s.hover && !s.pinned {
                            s.block = true; // that click was for the tab or title bar under the line: not until the pointer has left
                        }
                    }
                    None => {
                        (s.enter, s.block) = (0, false);
                        if s.left == 0 {
                            s.left = t;
                        }
                    }
                }
                let quiet = t.saturating_sub(if over.is_some() { s.moved } else { s.left });
                if s.pinned && !stays_open(over.is_some(), quiet, true) {
                    s.pinned = false;
                }
                let hover = if s.hover {
                    let stays = !s.block && stays_open(over.is_some(), quiet, s.pinned && over.is_some());
                    if !stays && over.is_some() {
                        s.block = true; // closed under a pointer that lies there: not again until it has left
                    }
                    stays
                } else {
                    over.is_some() && !s.block && !pressed && t.saturating_sub(s.enter) >= dwell_ms()
                };
                let c = s.hover != hover || s.hot != hot;
                (s.hover, s.hot) = (hover, hot);
                if asking {
                    (s.hover, s.pinned) = (false, false); // the card is all there is until it is answered
                }
                (c, over.is_some() && !hover && !s.block, s.hover || s.pinned || asking)
            });
            // a change with an action (copy the code, drag the screenshot) takes clicks itself;
            // so do the folded capsules (wheel volume, the download click, drag to move) —
            // WM_NCHITTEST then lets only the capsules themselves through, gaps click-through
            let actionable = ST.with_borrow(|s| s.hud.as_ref().is_some_and(|hud| hud.action.is_some() && !hud.expired(t)));
            let compact = !fs && on() && !alert && ST.with_borrow(|s| s.split > 0.5 && s.alpha > 0.0 && is_compact_h(s.h, compact_h()));
            set_through(h, !open && !actionable && !compact);
            if ST.with_borrow(|s| t.saturating_sub(s.last_watch) >= 80) {
                ST.with_borrow_mut(|s| s.last_watch = t);
                watch(t);
            }
            let moving = step(screen) || changed;
            // full frame rate only while the shape moves; the equalizer alone gets 20 fps; at rest ten looks a second
            let (hover, alpha, burst) = ST.with_borrow(|s| (s.hover, s.alpha, t < s.burst));
            let shape_moves = ST.with_borrow(|s| s.vw.abs() > 1.0 || s.vh.abs() > 1.0 || s.vsplit.abs() > 0.05 || (s.alpha > 0.0 && s.alpha < 1.0 && s.alpha != NUB_ALPHA));
            let ms = if shape_moves || changed {
                FRAME_MS
            } else if waiting || burst {
                FRAME_MS * 2 // the pointer rests on the edge, or the volume is about to change
            } else if moving {
                WATCH_MS // only the equalizer (and the rim) moves: the flow pace
            } else if hover || asking {
                FRAME_MS * 4 // watching the pointer over the buttons
            } else {
                if ST.with_borrow_mut(|s| {
                    let due = t.saturating_sub(s.last_top) >= 1000;
                    if due {
                        s.last_top = t;
                    }
                    due
                }) {
                    retop(h);
                }
                100 // at rest ten looks a second (the comment above): 33 ms forever is kernel idle spin
            };
            // display off: nothing to watch at frame rate; just after wake the equalizer and the
            // spring wait out the settle (hover and an asking card stay at full rate: input first)
            let ms = if !crate::display_on() {
                1000
            } else if crate::settling() && !hover && !asking {
                ms.max(50)
            } else {
                ms
            };
            // the media is read on time whatever moves: the equalizer's 50 ms ticks used to skip the poll for good
            if (on() || hud_on()) && ST.with_borrow(|s| t.saturating_sub(s.last_poll) >= if s.hover || s.pinned { POLL_MS } else { POLL_REST_MS }) {
                ST.with_borrow_mut(|s| s.last_poll = t);
                poll_media();
            }
            if !on() && !hud_on() && alpha == 0.0 && ST.with_borrow(|s| s.hud.is_none() && s.timer_end == 0) {
                KillTimer(h, TIMER); // switched off: nothing runs until update() is called again
            } else {
                if ms == FRAME_MS {
                    winrust_common::frames::next(h, TIMER);
                } else {
                    SetTimer(h, TIMER, ms, None);
                }
            }
            0
        }
        WM_TIMER if wp == SNIP_TIMER => {
            KillTimer(h, SNIP_TIMER);
            PostMessageW(BAR.load(Relaxed) as HWND, SNIP, 1, 0); // follow the PrtSc capture preference
            0
        }
        WM_AGENT => {
            card::notice();
            winrust_common::frames::next(h, TIMER);
            0
        }
        WM_MEDIA => {
            ST.with_borrow_mut(|s| s.dirty = true);
            winrust_common::frames::next(h, TIMER); // the new track at once
            0
        }
        WM_KEYS => {
            if alerting() {
                if wp != 0 {
                    // Lock keys switch after the hook has let the key through. A thread's own picture of the keys is
                    // taken when its queue is made, so a fresh thread reads the new state for certain.
                    let hw = h as isize;
                    crate::shared::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(40));
                        PostMessageW(hw as HWND, WM_LOCK_STATE, wp, (GetKeyState(wp as i32) & 1) as isize);
                    });
                } else {
                    ST.with_borrow_mut(|s| s.burst = now() + 500);
                    SetTimer(h, TIMER, FRAME_MS * 2, None);
                }
            }
            0
        }
        WM_LOCK_STATE => {
            lock_state(h, wp, lp);
            0
        }
        WM_RBUTTONUP => {
            let host = HWND_ISL.load(Relaxed) as HWND;
            if agent::lock().card.is_some() {
                agent::answer("", now()); // a card goes to the terminal
            } else if ST.with_borrow(|s| s.hot == Some(Btn::Timer) && s.timer_end != 0) {
                ST.with_borrow_mut(|s| (s.timer_end, s.dirty) = (0, true)); // on the running timer: stop it
            } else {
                input::menu(h, lp); // keep open, notifications, clear them, settings, hide now
            }
            winrust_common::frames::next(host, TIMER);
            0
        }
        WM_NCHITTEST => input::hit_test(h, lp),
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// Wakes the island for a change it should show at once (fullscreen came or went); does nothing while it is off.
pub(crate) unsafe fn wake() {
    let h = ST.with_borrow(|s| s.hwnd);
    if !h.is_null() {
        retop(h);
        winrust_common::frames::next(h, TIMER);
    }
}

/// Another app may have put itself in the top band: take the top again (no move, no size, no activation).
/// Once a second at rest, so it must not climb over the IME candidate list of somebody typing in
/// another app (`should_retop`): an unconditional raise buried the list under the island each second.
pub(super) unsafe fn retop(h: HWND) {
    if ST.with_borrow(|s| s.shown) {
        screens::each(h, |h, _| {
            if winrust_common::ime::should_retop(h) {
                SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        });
    }
}

