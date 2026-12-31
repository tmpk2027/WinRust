//! Low-level keyboard hook (`WH_KEYBOARD_LL`): lock keys, volume/touchpad, remote desktop, Alt+Tab, and lone Win key.

use super::*;
use super::desktops::lock_pressed;
use super::hook_match::{InjectedAction, held_after, match_touchpad_gesture, step_injected_gesture};
use super::hook_shortcuts::handle_shortcuts;
use super::synth::{dispatch_touchpad_gesture, mask_injected_win_release, note_suppress, queue_mask, queue_release, remote_win, should_probe_win, stuck_win, win_down_after};
use crate::switcher::filter::{Act, decide};

/// Win key on its own opens our Start. Runs on its own thread so a busy bar can never stall the system keyboard.
pub(crate) unsafe extern "system" fn kb_hook(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n >= 0 {
        let k = &*(l as *const KBDLLHOOKSTRUCT);
        let down0 = w == WM_KEYDOWN as usize || w == WM_SYSKEYDOWN as usize;
        // the settings window waits for the new screenshot hotkey
        if down0 && settings::record_key(k.vkCode) {
            WIN_ALONE.store(false, Relaxed); // Win+something: letting Win go must not open Start
            return 1;
        }
        if k.vkCode == VK_F1 as u32 {
            let modified = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|&v| GetAsyncKeyState(v as i32) < 0);
            if suppress_help(w == WM_KEYDOWN as usize, modified, HELP_ENABLED.load(Relaxed), BLOCK_F1.load(Relaxed)) && !crate::assist::remapped(k.vkCode) {
                return 1;
            }
        }
        // Auto-repeat must not flash a second state. Each lock is independent.
        if matches!(k.vkCode as u16, VK_CAPITAL | VK_NUMLOCK | VK_SCROLL) {
            static CAPS: AtomicBool = AtomicBool::new(false);
            static NUM: AtomicBool = AtomicBool::new(false);
            static SCROLL: AtomicBool = AtomicBool::new(false);
            let held = match k.vkCode as u16 { VK_NUMLOCK => &NUM, VK_SCROLL => &SCROLL, _ => &CAPS };
            if lock_pressed(held, down0) && !crate::assist::remapped(k.vkCode) { island::keys(k.vkCode as usize); }
        } else if down0 && !crate::assist::remapped(k.vkCode) && [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE].iter().any(|&vk| k.vkCode == vk as u32) {
            island::keys(0);
        }
        // without explorer nobody handles the volume keys, and Surface's power + volume-up arrives as an injected Win+PrtSc
        // (the injected events are skipped below, so these two are taken before that check)
        if !EXPLORER_UP.load(Relaxed) && !crate::assist::remapped(k.vkCode) {
            let vol = [(VK_VOLUME_UP, 0), (VK_VOLUME_DOWN, 1), (VK_VOLUME_MUTE, 2)].into_iter().find(|&(vk, _)| k.vkCode == vk as u32);
            if let Some((_, v)) = vol {
                if down0 {
                    crate::popups::request_vol_osd();
                    PostMessageW(BAR.load(Relaxed) as HWND, VOLKEY, v, 0);
                }
                return 1;
            }
            if k.vkCode == VK_SNAPSHOT as u32 && k.flags & LLKHF_INJECTED != 0 && !crate::snip::external_capture_running() {
                static PRINT: AtomicBool = AtomicBool::new(false);
                if lock_pressed(&PRINT, down0) {
                    let alt = GetAsyncKeyState(VK_MENU as i32) < 0;
                    PostMessageW(BAR.load(Relaxed) as HWND, SNIP, if alt { 3 } else { 1 }, k.vkCode as LPARAM);
                }
                return 1;
            }
        }
        // Precision Touchpad gestures arrive as injected Win chords (tap -> Win+Ctrl+Shift+F22, swipe down -> Win+D,
        // swipe up -> Win+Tab). Injected keys are skipped below, so handle them here and mask Win's release with 0xE8.
        if k.flags & LLKHF_INJECTED != 0 {
            static SWALLOWED: AtomicU32 = AtomicU32::new(0);
            static MASK_WIN: AtomicBool = AtomicBool::new(false);
            let g = match_touchpad_gesture(k.vkCode, held_mods(k), REMOTE_FG.load(Relaxed), EXPLORER_UP.load(Relaxed), k.dwExtraInfo == PROBE_TAG);
            match step_injected_gesture(&SWALLOWED, &MASK_WIN, k.vkCode, down0, g) {
                InjectedAction::Trigger(g) => { dispatch_touchpad_gesture(g); return 1; }
                InjectedAction::Swallow => return 1,
                InjectedAction::MaskWinRelease if mask_injected_win_release(k.vkCode) => return 1,
                InjectedAction::MaskWinRelease | InjectedAction::Pass => {}
            }
        }
        // Ignore our own SendInput capability probe so it never clears WIN_ALONE.
        if k.vkCode == 0xE8 && k.dwExtraInfo == PROBE_TAG {
            return CallNextHookEx(null_mut(), n, w, l);
        }
        // 0xE8 means "Win was used"
        if k.vkCode == 0xE8 && down0 {
            WIN_ALONE.store(false, Relaxed);
        }
        let prev_win = WIN_DOWN.load(Relaxed);
        let next_win = win_down_after(prev_win, k.vkCode, down0);
        if next_win != prev_win {
            WIN_DOWN.store(next_win, Relaxed);
            if k.vkCode == b'L' as u32 && down0 {
                WIN_ALONE.store(false, Relaxed); // Win+L release goes to the Secure Desktop
            }
        } else if !matches!(k.vkCode as u16, VK_LWIN | VK_RWIN) && down0 && k.flags & LLKHF_INJECTED == 0 {
            // a lost release leaves Win held: typing G then opened the Game Bar (#308). Win+V's panel steals the keyboard
            // while Win is mid-release and can leave it held the same way: swallow the key that catches the stuck state, so
            // it is not read as a Win+shortcut (typing e opened Explorer, Win+E) while the release lands.
            let sys = (GetAsyncKeyState(VK_LWIN as i32) < 0) as u8 | ((GetAsyncKeyState(VK_RWIN as i32) < 0) as u8) << 1;
            let stuck = stuck_win(next_win, sys);
            if stuck != 0 {
                for (bit, vk) in [(1, VK_LWIN), (2, VK_RWIN)] {
                    if stuck & bit != 0 {
                        queue_release(vk, true);
                    }
                }
                return 1;
            }
            // The opposite stale state: our hook still thinks Win is down, but Windows has both Win keys up (a Win
            // release the hook missed or swallowed). Without this, every later letter would be read as Win+letter
            // (i -> Settings, e -> file manager, arrows -> snap) until the user presses Win again.
            if next_win != 0 && sys == 0 {
                WIN_DOWN.store(0, Relaxed);
                WIN_ALONE.store(false, Relaxed);
                WIN_HELD.store(0, Relaxed);
            }
        }
        if k.flags & LLKHF_INJECTED == 0 {
            WIN_HELD.store(held_after(WIN_HELD.load(Relaxed), k.vkCode, down0), Relaxed); // also when Win was let go first
            // the release of a key swallowed at key-down (SendInput blocked) is swallowed too
            if !down0 {
                if k.vkCode == b'L' as u32 && SWALLOWED_L.swap(false, Relaxed) {
                    return 1;
                }
                let swallowed_key = SWALLOWED_KEYS.with_borrow_mut(|keys| {
                    keys.iter().position(|&vk| vk == k.vkCode).map(|i| keys.swap_remove(i)).is_some()
                });
                if swallowed_key {
                    return 1;
                }
            }
            // Let remote desktop / VM clients handle Win, Win+<key>, and Alt+Tab themselves (#771). A lone Win the client does
            // not take opens our Start instead of Windows' own.
            if REMOTE_FG.load(Relaxed) && !SWITCHING.load(Relaxed) {
                let r = CallNextHookEx(null_mut(), n, w, l);
                let win = matches!(k.vkCode as u16, VK_LWIN | VK_RWIN);
                let (alone, start) = remote_win(r != 0, win, down0, next_win == prev_win, WIN_ALONE.load(Relaxed));
                WIN_ALONE.store(alone, Relaxed);
                if start && queue_release(k.vkCode as u16, true) {
                    note_suppress(true);
                    PostMessageW(BAR.load(Relaxed) as HWND, WIN_START, 0, 0);
                    return 1;
                }
                return r;
            }
            // The clipboard panel is WS_EX_NOACTIVATE: it never owns the focus, so its navigation and search-typing keys
            // must be routed here instead of arriving as WM_KEYDOWN. Eat them so the window behind it
            // (Start's search box, an input field) does not act on the same press. Ctrl+1..9 (numpad
            // too) pastes that card at once, forwarded with CTRL_KEY set to tell it from a bare digit.
            let digit = match k.vkCode as u16 { VK_1..=VK_9 => Some(k.vkCode as u16), VK_NUMPAD1..=VK_NUMPAD9 => Some(VK_1 + k.vkCode as u16 - VK_NUMPAD1), _ => None };
            if down0 && digit.is_some() && SWALLOWED_KEYS.with_borrow(|keys| keys.contains(&k.vkCode)) {
                return 1; // auto-repeat of a forwarded Ctrl+digit: the panel has closed, the app must not get it
            }
            if down0 && crate::hist::is_open() && GetAsyncKeyState(VK_LWIN as i32) >= 0 && GetAsyncKeyState(VK_RWIN as i32) >= 0 && GetAsyncKeyState(VK_MENU as i32) >= 0 {
                let ctrl = GetAsyncKeyState(VK_CONTROL as i32) < 0;
                let jump = ctrl && GetAsyncKeyState(VK_SHIFT as i32) >= 0;
                // Ctrl+Enter copy only, Ctrl+Tab filter, Ctrl+P pin, Ctrl+V paste a search query
                let ctrl_key = jump && matches!(k.vkCode as u16, VK_RETURN | VK_TAB | 0x50 | 0x56);
                let typing = !ctrl && crate::hist::search::wants_typing(k.vkCode as u16);
                let fwd = if jump { digit.map(|d| d | crate::hist::CTRL_KEY).or_else(|| ctrl_key.then_some(k.vkCode as u16 | crate::hist::CTRL_KEY)) } else if !ctrl && (typing || matches!(k.vkCode as u16, VK_UP | VK_DOWN | VK_RETURN | VK_DELETE | VK_ESCAPE)) { Some(k.vkCode as u16) } else { None };
                if let Some(fwd) = fwd {
                    crate::hist::forward_key_ex(fwd, k.scanCode as u16, GetAsyncKeyState(VK_SHIFT as i32) < 0);
                    if jump { SWALLOWED_KEYS.with_borrow_mut(|keys| if !keys.contains(&k.vkCode) { keys.push(k.vkCode) }); }
                    return 1;
                }
            }
            if down0
                && crate::emoji::is_open()
                && GetAsyncKeyState(VK_LWIN as i32) >= 0
                && GetAsyncKeyState(VK_RWIN as i32) >= 0
                && WIN_DOWN.load(Relaxed) == 0
            {
                let lalt = GetAsyncKeyState(VK_LMENU as i32) < 0;
                let ralt = GetAsyncKeyState(VK_RMENU as i32) < 0;
                let ctrl = GetAsyncKeyState(VK_CONTROL as i32) < 0;
                let altgr = ctrl && ralt && !lalt;
                let alt_only = (lalt || ralt || k.flags & LLKHF_ALTDOWN != 0) && !altgr;
                let eff_ctrl = ctrl && !altgr;
                if !alt_only && crate::emoji::wants_key(k.vkCode as u16, eff_ctrl) {
                    let shift = GetAsyncKeyState(VK_SHIFT as i32) < 0;
                    if crate::emoji::forward_key(k.vkCode as u16, k.scanCode as u16, eff_ctrl, shift, altgr) {
                        SWALLOWED_KEYS.with_borrow_mut(|keys| {
                            if !keys.contains(&k.vkCode) { keys.push(k.vkCode); }
                        });
                        return 1;
                    }
                }
            }
            let bar = BAR.load(Relaxed) as HWND;
            // The open switcher owns its keys before the shortcuts can take them (Alt+letter is typing
            // into its filter, not a chord); Ctrl/Win held hands the typing keys back (decide, filter.rs).
            if SWITCHING.load(Relaxed) {
                let ctrl_win = [VK_CONTROL, VK_LWIN, VK_RWIN].iter().any(|&v| GetAsyncKeyState(v as i32) < 0) || WIN_DOWN.load(Relaxed) != 0;
                let (act, qlen, sticky) = decide(k.vkCode, down0, SW_QLEN.load(Relaxed), SW_STICKY.load(Relaxed), ctrl_win, GetAsyncKeyState(VK_SHIFT as i32) < 0);
                SW_QLEN.store(qlen, Relaxed);
                SW_STICKY.store(sticky, Relaxed);
                match act {
                    Act::Pass => {}
                    Act::Eat => return 1,
                    Act::Post => { PostMessageW(bar, ALT_KEY, k.vkCode as usize, 0); return 1; }
                    Act::Cycle(back) => { PostMessageW(bar, ALT_TAB, back as usize, 0); return 1; }
                    Act::CloseSel => { PostMessageW(bar, ALT_UP, 2, 0); return 1; }
                    Act::Confirm => { SWITCHING.store(false, Relaxed); PostMessageW(bar, ALT_UP, 0, 0); queue_mask(0); return 1; } // Enter: the Alt release after it opens no menu
                    Act::Cancel => { SWITCHING.store(false, Relaxed); PostMessageW(bar, ALT_UP, 1, 0); return 1; }
                    Act::AltUp(stay) => {
                        if !stay { SWITCHING.store(false, Relaxed); }
                        // Swallow the real Alt release and send [0xE8, Alt-up] atomically off-hook so the
                        // real Alt-up cannot outrun the mask and open the target app's menu bar. Sticky
                        // (typed): the same mask, but the switcher stays open for Enter/Esc/a click.
                        let queued = queue_release(k.vkCode as u16, k.vkCode as u16 == VK_RMENU);
                        if !stay { PostMessageW(bar, ALT_UP, 0, 0); }
                        if queued || stay { return 1; }
                    }
                }
            }
            if crate::assist::pre_shortcut(k, down0) {
                return 1; // a remapped key: swallowed, its target is queued off-hook
            }
            if handle_shortcuts(k, down0) {
                return 1;
            }
            if crate::assist::expand_key(k, down0) {
                return 1; // an abbreviation fired: the trigger key is part of the queued expansion
            }
            let down = w == WM_KEYDOWN as usize || w == WM_SYSKEYDOWN as usize;
            // Alt+Tab: our own switcher. Without explorer Windows only flips to the next window blindly, and a fullscreen
            // game often takes the focus straight back.
            if k.vkCode == VK_TAB as u32 && k.flags & LLKHF_ALTDOWN != 0 && GetAsyncKeyState(VK_CONTROL as i32) >= 0 {
                if down {
                    SWITCHING.store(true, Relaxed);
                    PostMessageW(bar, ALT_TAB, (GetAsyncKeyState(VK_SHIFT as i32) < 0) as usize, 0);
                }
                return 1;
            }
            if k.vkCode == VK_LWIN as u32 || k.vkCode == VK_RWIN as u32 {
                let win_bit = if k.vkCode == VK_LWIN as u32 { 1 } else { 2 };
                if down {
                    let already_down = prev_win & win_bit != 0;
                    if !already_down {
                        // Clear any stale bit left behind by Win+L switching straight to the Secure Desktop.
                        SWALLOWED_WIN.fetch_and(!win_bit, Relaxed);
                        WIN_ALONE.store(true, Relaxed);
                    }
                    if SWALLOWED_WIN.load(Relaxed) & win_bit != 0 {
                        return 1;
                    }
                    // a protected game blocks SendInput: then no 0xE8 can keep the stock Start shut, so Win is swallowed
                    if should_probe_win(FULLSCREEN.load(Relaxed), SENDINPUT_BLOCKED.load(Relaxed), already_down) {
                        if SENDINPUT_BLOCKED.load(Relaxed) {
                            SWALLOWED_WIN.fetch_or(win_bit, Relaxed);
                            return 1;
                        }
                        queue_mask(PROBE_TAG);
                    }
                } else if SWALLOWED_WIN.fetch_and(!win_bit, Relaxed) & win_bit != 0 {
                    if WIN_ALONE.swap(false, Relaxed) {
                        note_suppress(false);
                        PostMessageW(BAR.load(Relaxed) as HWND, WIN_START, 0, 0);
                    }
                    CHORD_NEEDS_E8.store(false, Relaxed);
                    return 1;
                } else if WIN_ALONE.swap(false, Relaxed) {
                    // A lone Win *release* is what opens Windows' own Start. An E8 sent from here used to be queued behind
                    // the release already being dispatched, so the shell sometimes saw no other key in time and opened its
                    // Start on top of ours. Swallow the real release and hand the shell an E8 and then a synthetic Win-up:
                    // it sees a key between down and up (so no Start), and the synthetic up still clears the Win key for
                    // everything else (our own hook skips it: injected). A Win+key chord never reaches here: the key down
                    // clears WIN_ALONE before the release.
                    let queued = queue_release(k.vkCode as u16, true);
                    if queued {
                        note_suppress(true);
                        PostMessageW(BAR.load(Relaxed) as HWND, WIN_START, 0, 0);
                        return 1; // otherwise (UIPI/blocked, queue full, or worker unavailable) let the real release through without double Start
                    }
                    note_suppress(false);
                } else if CHORD_NEEDS_E8.swap(false, Relaxed) {
                    // If a chord's 0xE8 failed while a protected game had focus, try masked_release now that focus may have moved.
                    if queue_release(k.vkCode as u16, true) {
                        return 1;
                    }
                    note_suppress(false);
                }
            } else if down {
                WIN_ALONE.store(false, Relaxed); // Win+something else: a shortcut, not a Start press
                if SWALLOWED_WIN.load(Relaxed) != 0 && !sc::is_modifier_vk(k.vkCode) {
                    SWALLOWED_KEYS.with_borrow_mut(|keys| {
                        if !keys.contains(&k.vkCode) {
                            keys.push(k.vkCode);
                        }
                    });
                    return 1; // prevent unhandled Win+key (e.g. Win+Tab, Win+G) from leaking a bare key into the game
                }
            }
        }
    }
    CallNextHookEx(null_mut(), n, w, l)
}

/// The modifiers held as the key `k` comes, as `sc::MOD_*` bits (Alt also from the key's own flag, set before Alt's state is).
pub(super) unsafe fn held_mods(k: &KBDLLHOOKSTRUCT) -> u32 {
    let held = |vk: u16| GetAsyncKeyState(vk as i32) < 0;
    (if held(VK_MENU) || k.flags & LLKHF_ALTDOWN != 0 { sc::MOD_ALT } else { 0 })
        | (if held(VK_CONTROL) { sc::MOD_CONTROL } else { 0 })
        | (if held(VK_SHIFT) { sc::MOD_SHIFT } else { 0 })
        | (if held(VK_LWIN) || held(VK_RWIN) || WIN_DOWN.load(Relaxed) != 0 { sc::MOD_WIN } else { 0 })
}
