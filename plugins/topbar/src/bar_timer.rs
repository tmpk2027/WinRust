//! topbar: WM_TIMER dispatch for the main bar window.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// Which shell-state polls run on the 1 s tick, resolved in one place: the three
/// (Explorer taskbar sliver, desktop icon list, Argus strip) share the awake gate
/// instead of each deciding, and each apply is idempotent/change-triggered inside
/// (tray generation cache, icon-list verdict cache, Argus cadence/backoff), so a
/// resolved "run" with nothing changed costs a few window queries, not a repaint.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ShellPolls {
    pub(crate) hide_taskbar: bool,
    pub(crate) desk_icons: bool,
    pub(crate) argus: bool,
}

pub(crate) fn resolve_shell_polls(awake: bool) -> ShellPolls {
    ShellPolls { hide_taskbar: awake, desk_icons: awake, argus: awake }
}

pub(super) unsafe fn on_timer(hwnd: HWND, wp: WPARAM) {
    match wp {
        _ if wp == DIM_TIMER => dim::tick(hwnd),
        _ if wp == 41 => mac::width_step(hwnd),
        _ if wp == 43 => {
            KillTimer(hwnd, 43);
            liquid::refresh(hwnd);
            InvalidateRect(hwnd, null(), 0);
        }
        _ if wp == 42 => {
            KillTimer(hwnd, 42);
            let h = HOT.get();
            if h >= 1 && !fly::any_open() && thumbs::show_preview(h, tip_cx(&bar_layout(hwnd), h)) {
                hide_tip(hwnd);
            }
        }
        _ if wp == 2 && mac_dock() => {
            KillTimer(hwnd, 2);
            let h = HOT.get();
            if h != NONE && !(h == SEARCH && mac::search().2) && !fly::any_open() {
                if thumbs::preview_of() == h {
                    return; // back on the app whose previews are open: they say more than its name
                }
                thumbs::hide_preview(); // another app's
                let cx = tip_cx(&bar_layout(hwnd), h);
                show_tip(if h >= 0 { mac::label(h) } else { tip_text(h) }, cx, false);
                if h >= 1 {
                    SetTimer(hwnd, 42, bar_input::hover_ms(opt(Opt::PreviewDelay), true).1, None);
                }
            }
        }
        _ if wp == 2 => {
            KillTimer(hwnd, 2);
            let h = HOT.get();
            if h != NONE && !fly::any_open() {
                let cx = tip_cx(&bar_layout(hwnd), h);
                // an app button with windows shows their live previews (#92), anything else its tip
                if !thumbs::show_preview(h, cx) {
                    thumbs::hide_preview();
                    show_tip(tip_text(h), cx, false);
                }
            }
        }
        _ if wp == 6 => {
            // the volume readout after a wheel turn, a screenshot's notice (which waits while the pointer is on it)
            if shot::notice_on() {
                shot::notice_tick(hwnd); // the fade line ticks, the pointer's presence holds it, the end brings the next shot up
            } else {
                let (mut pt, mut tr): (POINT, RECT) = (zeroed(), zeroed());
                GetCursorPos(&mut pt);
                GetWindowRect(TIPWND.get(), &mut tr);
                if !popups::tip_is_osd() && pt.x >= tr.left && pt.x < tr.right && pt.y >= tr.top && pt.y < tr.bottom {
                    SetTimer(hwnd, 6, 1000, None);
                } else {
                    KillTimer(hwnd, 6);
                    shot::forget_notice();
                    hide_tip(hwnd);
                }
            }
        }
        _ if wp == 3 => {
            // display off: nobody sees the bar hide or show; one look a second is
            // enough to be right when it comes back, four a second is idle wakeups
            thread_local!(static DARK_TICKS: Cell<u32> = const { Cell::new(0) });
            if crate::awake() || DARK_TICKS.replace(DARK_TICKS.get().wrapping_add(1)).is_multiple_of(4) {
                tiler::watch();
                fs_update(hwnd);
                hide_taskbar_if_shown(); // Explorer's sliver re-shows on hover: 250 ms, not the 1 s tick's window
            }
        }
        _ if wp == tray::hover::TIMER => tray::hover::show(hwnd),
        _ if wp == 44 => edge_watch(hwnd),
        _ if wp == hotcorner::TIMER => hotcorner::tick(hwnd),
        _ if wp == 45 => drop_target::bring_rest(hwnd), // a drag rested on an app button: its first window comes forward
        _ if wp == 46 => drop_target::drag_tick(), // a drag is over the bar: its picture stays above the bar, the cancel is polled
        _ if wp == EJECT_TIMER => {
            KillTimer(hwnd, EJECT_TIMER);
            buttons::refresh_usb(); // recount in the background; PRUNE_TIMER then drops leftover icons
            InvalidateRect(hwnd, null(), 0);
        }
        _ if wp == PRUNE_TIMER => {
            KillTimer(hwnd, PRUNE_TIMER);
            buttons::prune_eject_icons();
        }
        _ if wp == HOST_TIMER => host_back(hwnd),
        _ if wp == UNLOCK_TIMER => unlock_look(hwnd),
        _ if wp == 7 => {
            KillTimer(hwnd, 7);
            let (tid, before, next, asked) = LANG_TRY.get();
            match lang_retry(before, GetKeyboardLayout(tid) as usize, asked, lang_target() as isize) {
                LangRetry::Cancel => {} // the user moved to another window: never retry into it (#1337)
                LangRetry::Done => {}
                LangRetry::Retry if !system_switcher() => {
                    // no explorer, so no system switcher to fall back on: ask the app's top-level window as well (some apps
                    // only listen there, not on the focused child)
                    PostMessageW(app_window(), WM_INPUTLANGCHANGEREQUEST, 0, next as isize);
                }
                // an injected Win up while the key is still held would turn the next Space into a typed one: wait for the release
                LangRetry::Retry if GetAsyncKeyState(VK_LWIN as i32) < 0 || GetAsyncKeyState(VK_RWIN as i32) < 0 => {
                    SetTimer(hwnd, 7, 50, None);
                }
                LangRetry::Retry => {
                    let w = app_window();
                    if GetForegroundWindow() != w {
                        force_fg(w); // Win+Space switches the window in front: put the app back there first
                    }
                    keys(&[VK_LWIN, VK_SPACE]); // the app ignored the request: explorer's switcher reaches it another way
                }
            }
            refresh_lang();
        }
        _ if wp == tiler::SETTLE_TIMER => {
            KillTimer(hwnd, tiler::SETTLE_TIMER);
            tiler::settle();
        }
        _ if wp == FLASH_TIMER => {
            if blink_pending() {
                FLASH_ON.set(!FLASH_ON.get());
                redraw_attention(hwnd);
            } else {
                KillTimer(hwnd, FLASH_TIMER);
            }
        }
        _ if wp == LANG_TIMER => {
            // display off: the indicator is unseen; skip the IME query (a message to
            // another process 12x a second for a Chinese layout) and the OSD poll.
            // The timer keeps its period, so wake needs no re-arming.
            if crate::awake() {
                refresh_lang();
                drop_target::poll(); // a drag held over a button of an elevated bar (no drop target there) brings its window forward
                popups::poll_brightness_osd();
            }
        }
        _ if wp == 51 => {
            // Colour glow's rim light step, screen-paced: a frame that comes early re-asks
            // instead of repainting, so the head moves evenly at ~30 fps on any refresh rate.
            // Invalidate only the island cards' rim strips (top and bottom edges, where the
            // light spends most of its trip); paint redraws the rim from the clock.
            thread_local!(static FLOW_LAST: Cell<u64> = const { Cell::new(0) });
            // untouched, the rim flows at half rate (paint::flow_step_ms): the repaint
            // is the whole bar, and 30 of those a second for a resting decoration is
            // the idle cost this timer used to charge
            let step = paint::flow_step_ms(HOT.get() != NONE || fly::any_open() || BUTTON_DRAG.with_borrow(|d| d.is_some()));
            if paint::flowing(hwnd) && !paint::flow_due_step(FLOW_LAST.get(), now_ms(), step) {
                // sleep until just before the step instead of waking on every vsync (kernel idle spin)
                match paint::flow_wait_step(FLOW_LAST.get(), now_ms(), step) {
                    0 => winrust_common::frames::next(hwnd, 51),
                    wait => _ = SetTimer(hwnd, 51, wait, None),
                }
            } else if paint::flowing(hwnd) {
                FLOW_LAST.set(now_ms());
                let mut cr: RECT = zeroed();
                GetClientRect(hwnd, &mut cr);
                if vert() {
                    InvalidateRect(hwnd, &RECT { right: sc(9), ..cr }, 0);
                    InvalidateRect(hwnd, &RECT { left: cr.right - sc(9), ..cr }, 0);
                } else {
                    InvalidateRect(hwnd, &RECT { bottom: sc(9), ..cr }, 0);
                    InvalidateRect(hwnd, &RECT { top: cr.bottom - sc(9), ..cr }, 0);
                }
            } else {
                KillTimer(hwnd, 51);
            }
        }
        _ if wp == 9 => _ = InvalidateRect(hwnd, null(), 0), // the next charging bar
        _ if wp == 4 => {
            InvalidateRect(hwnd, null(), 0);
        }
        _ if wp == 5 => bar_step(hwnd),
        _ if wp == 8 => {
            // window events since the last look (win_event): one refresh for the whole burst; defer until a slide lands so
            // EnumWindows / WM_GETICON / multi-bar repaints do not hitch the bar animation
            KillTimer(hwnd, 8);
            if bar_sliding() || !crate::awake() {
                WIN_DIRTY.set(true); // the 1 s tick refreshes it once the display is back
                return;
            }
            WIN_DIRTY.set(false);
            hide_taskbar_if_shown();
            refresh_windows();
            keep_in_place(hwnd); // content-fit sizing follows opened, closed, or retitled app buttons immediately
            repaint_if_changed(hwnd, false);
        }
        _ => {
            // Long idle / sleep / timer throttling: the first tick back must be light, or the
            // safety nets below all land on the user's first mouse move. Decorative work also
            // waits out the settle; the heavy nets run on their next (staggered) tick instead.
            thread_local!(static LAST_TICK: Cell<u64> = const { Cell::new(0) });
            let now = now_ms();
            let prev = LAST_TICK.replace(now);
            let idle_gap = prev != 0 && now.saturating_sub(prev) > 3000;
            if idle_gap {
                wake_settle();
            }
            hotcorner::sync(hwnd); // a corner switched on or off (here or in rust-settings) starts or stops its poll
            second::follow_hidden(); // a display taken off or put back on the list in rust-settings
            outside_click::sweep(); // expire a swallowed outside-click whose button-up was lost
            if bar_sliding() {
                return;
            }
            // dark or locked: the shell-state polls and the style/work-area nets wait
            // for wake (timer 3 keeps a 1 s heartbeat on the taskbar sliver, and
            // refresh_status its own 1-in-10); nothing shown can go stale unseen
            let awake = crate::awake();
            let polls = resolve_shell_polls(awake);
            if polls.hide_taskbar {
                hide_taskbar_if_shown();
            }
            if polls.desk_icons {
                desk_icons::ensure();
            }
            if awake {
                if work_area_drifted() { if may_fix_drift() { fix_work_area_drift(hwnd); } } else { note_work_area_healthy(); }
                if wp == 1 { keep_maximized_clear_of_bar(GetForegroundWindow()); }
            }
            refresh_status();
            note_front();
            if polls.argus {
                argus::poll(hwnd); // an Argus readings strip is taken over, followed, or given back here
            }
            if crate::awake() && widgets::poll() { // display off: pill texts nobody sees, sampled again on wake
                if HOT.get() == CPU_METER && IsWindowVisible(TIPWND.get()) != 0 {
                    show_tip(widgets::cpu_tip(), tip_cx(&bar_layout(hwnd), CPU_METER), false);
                }
                invalidate_widgets(BAR.load(Relaxed) as HWND); // this tick may run on another window
                second::invalidate_widgets();
            }
            if crate::awake() && (WIN_DIRTY.get() || (!idle_gap && TICK.get() % 5 == 2)) {
                WIN_DIRTY.set(false);
                refresh_windows(); // safety net for a window event the hook did not report (staggered off the other nets)
            }
            if !idle_gap && TICK.get() % 30 == 17 {
                i18n::shortcuts::reload(); crate::assist::sync(); // a safety net for a missed broadcast, kept off the hook thread
                quiet::reload(); // the same
            }
            if awake {
                fs_update(hwnd); // style switches (auto-hide, dock) take effect without a window event
                keep_in_place(hwnd);
                repaint_if_changed(hwnd, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{resolve_shell_polls, ShellPolls};

    #[test]
    fn the_shell_state_polls_share_one_awake_gate() {
        assert_eq!(resolve_shell_polls(true), ShellPolls { hide_taskbar: true, desk_icons: true, argus: true });
        assert_eq!(resolve_shell_polls(false), ShellPolls { hide_taskbar: false, desk_icons: false, argus: false },
            "dark or locked: none of the three polls; timer 3 and refresh_status keep their heartbeats");
    }
}
