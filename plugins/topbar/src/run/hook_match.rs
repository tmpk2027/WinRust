//! Pure shortcut-table matchers for the low-level keyboard hook.

use super::*;

/// The modifiers Windows holds around the F22 it injects for a three-finger tap set to "Search": exactly Win+Ctrl+Shift.
pub(super) fn touchpad_search_tap(mods: u32) -> bool {
    mods == sc::MOD_WIN | sc::MOD_CONTROL | sc::MOD_SHIFT
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TouchpadGesture { Search, ShowDesktop, TaskView }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InjectedAction { Pass, Swallow, Trigger(TouchpadGesture), MaskWinRelease }

/// Matches synthetic Win chords Windows' Precision Touchpad driver injects for multi-finger gestures:
/// 3/4-finger tap (`Win+Ctrl+Shift+F22`), swipe down (`Win+D`), and swipe up (`Win+Tab` when Explorer is absent).
pub(super) fn match_touchpad_gesture(
    vk: u32,
    mods: u32,
    remote_fg: bool,
    explorer_up: bool,
    own_probe: bool,
) -> Option<TouchpadGesture> {
    if remote_fg || own_probe {
        return None;
    }
    if vk == VK_F22 as u32 && touchpad_search_tap(mods) {
        Some(TouchpadGesture::Search)
    } else if vk == b'D' as u32 && mods == sc::MOD_WIN {
        Some(TouchpadGesture::ShowDesktop)
    } else if vk == VK_TAB as u32 && mods == sc::MOD_WIN && !explorer_up {
        Some(TouchpadGesture::TaskView)
    } else {
        None
    }
}

/// Tracks the held key and Win-release masking for injected Precision Touchpad gestures so repeats do not re-fire,
/// matching key-ups are swallowed even if Win releases first, and the injected Win release does not open stock Start.
pub(super) fn step_injected_gesture(
    swallowed: &AtomicU32,
    mask_win: &AtomicBool,
    vk: u32,
    down: bool,
    gesture: Option<TouchpadGesture>,
) -> InjectedAction {
    let is_win = matches!(vk as u16, VK_LWIN | VK_RWIN);
    if !down {
        if is_win && mask_win.swap(false, Relaxed) {
            return InjectedAction::MaskWinRelease;
        }
        let matched = vk != 0 && swallowed.compare_exchange(vk, 0, Relaxed, Relaxed).is_ok();
        return if matched || gesture.is_some() { InjectedAction::Swallow } else { InjectedAction::Pass };
    }
    if is_win {
        swallowed.store(0, Relaxed);
        mask_win.store(false, Relaxed);
        return InjectedAction::Pass;
    }
    match gesture {
        Some(g) if swallowed.swap(vk, Relaxed) != vk => {
            mask_win.store(true, Relaxed);
            InjectedAction::Trigger(g)
        }
        Some(_) => InjectedAction::Swallow,
        None => {
            if vk != 0 {
                let _ = swallowed.compare_exchange(vk, 0, Relaxed, Relaxed);
            }
            InjectedAction::Pass
        }
    }
}

/// The configurable Start key (default Ctrl+Esc; Ctrl+Shift+Esc stays the Task Manager), unless the user gave the
/// same key to another global action of their own. Disabled or remapped, Ctrl+Esc itself goes back to Windows.
pub(super) fn ctrl_esc_start(table: &sc::Table, mods: u32, vk: u32) -> bool {
    table[Action::BarStartCtrlEsc as usize].matches(mods, vk)
        && !sc::ALL.iter().any(|&a| a != Action::BarStartCtrlEsc && a.global() && table[a as usize].matches(mods, vk))
}

#[test]
fn ctrl_esc_opens_start_and_its_neighbours_stay_windows_own() {
    const ESC: u32 = VK_ESCAPE as u32;
    let mut table = sc::ALL.map(|a| a.default());
    assert!(ctrl_esc_start(&table, sc::MOD_CONTROL, ESC));
    for mods in [0, sc::MOD_CONTROL | sc::MOD_SHIFT, sc::MOD_CONTROL | sc::MOD_ALT, sc::MOD_CONTROL | sc::MOD_WIN] {
        assert!(!ctrl_esc_start(&table, mods, ESC));
    }
    assert!(!ctrl_esc_start(&table, sc::MOD_CONTROL, VK_TAB as u32));
    table[Action::BarClip as usize] = sc::Shortcut::new(sc::MOD_CONTROL, ESC);
    assert!(!ctrl_esc_start(&table, sc::MOD_CONTROL, ESC), "another global action on the key wins");
    table = sc::ALL.map(|a| a.default());
    table[Action::BarStartCtrlEsc as usize] = sc::NONE;
    assert!(!ctrl_esc_start(&table, sc::MOD_CONTROL, ESC), "disabled: Ctrl+Esc is Windows' again");
    table[Action::BarStartCtrlEsc as usize] = sc::Shortcut::new(sc::MOD_CONTROL | sc::MOD_ALT, ESC);
    assert!(!ctrl_esc_start(&table, sc::MOD_CONTROL, ESC));
    assert!(ctrl_esc_start(&table, sc::MOD_CONTROL | sc::MOD_ALT, ESC), "the remap opens Start");
}

/// Task View (default Win+Tab): Explorer's while it runs and the binding is the default, ours without it or on a
/// remap. Win+Shift+Tab stays a guarded fallback of the default, as before it was registered.
pub(super) fn matches_task_view(table: &sc::Table, mods: u32, vk: u32, explorer_up: bool) -> bool {
    let configured = table[Action::BarTaskView as usize];
    if configured.is_none() {
        return false;
    }
    if configured.matches(mods, vk) {
        return !explorer_up || configured != Action::BarTaskView.default();
    }
    !explorer_up
        && configured == Action::BarTaskView.default()
        && mods == sc::MOD_WIN | sc::MOD_SHIFT
        && vk == VK_TAB as u32
        && !sc::ALL.iter().any(|&a| a.global() && table[a as usize].matches(mods, vk))
}

#[test]
fn task_view_defers_to_explorer_only_on_the_default() {
    const TAB: u32 = VK_TAB as u32;
    let mut table = sc::ALL.map(|a| a.default());
    assert!(matches_task_view(&table, sc::MOD_WIN, TAB, false));
    assert!(!matches_task_view(&table, sc::MOD_WIN, TAB, true), "Explorer's Task View");
    assert!(matches_task_view(&table, sc::MOD_WIN | sc::MOD_SHIFT, TAB, false), "the old fallback");
    assert!(!matches_task_view(&table, sc::MOD_WIN | sc::MOD_SHIFT, TAB, true));
    assert!(!matches_task_view(&table, sc::MOD_WIN | sc::MOD_CONTROL, TAB, false));
    table[Action::BarTaskView as usize] = sc::Shortcut::new(sc::MOD_WIN, 0x55); // Win+U
    assert!(matches_task_view(&table, sc::MOD_WIN, 0x55, true), "a remap is ours also next to Explorer");
    assert!(!matches_task_view(&table, sc::MOD_WIN, TAB, false), "the old default stops matching");
    assert!(!matches_task_view(&table, sc::MOD_WIN | sc::MOD_SHIFT, TAB, false), "and so does its fallback");
    table[Action::BarTaskView as usize] = sc::NONE;
    assert!(!matches_task_view(&table, sc::MOD_WIN, TAB, false));
}

/// Win+A / Win+N / Win+P / Win+B panels (quick settings, notifications, project, tray): Explorer's while it runs and the binding
/// is the default, ours without it or on a remap. Returns the panel's own key for the WIN_PANEL message.
pub(super) fn match_panel(table: &sc::Table, mods: u32, vk: u32, explorer_up: bool) -> Option<u32> {
    [(Action::BarQuickSettings, 0x41), (Action::BarNotifications, 0x4E), (Action::BarProject, 0x50), (Action::BarTrayFocus, 0x42)]
        .into_iter()
        .find_map(|(act, panel)| {
            let configured = table[act as usize];
            (configured.matches(mods, vk) && (!explorer_up || configured != act.default())).then_some(panel)
        })
}

#[test]
fn panels_defer_to_explorer_only_on_the_default() {
    let mut table = sc::ALL.map(|a| a.default());
    for key in [0x41, 0x4E, 0x50, 0x42] {
        assert_eq!(match_panel(&table, sc::MOD_WIN, key, false), Some(key));
        assert_eq!(match_panel(&table, sc::MOD_WIN, key, true), None, "Explorer's panel");
        assert_eq!(match_panel(&table, sc::MOD_WIN | sc::MOD_SHIFT, key, false), None);
    }
    table[Action::BarQuickSettings as usize] = sc::Shortcut::new(sc::MOD_WIN | sc::MOD_ALT, 0x41);
    assert_eq!(match_panel(&table, sc::MOD_WIN | sc::MOD_ALT, 0x41, true), Some(0x41), "a remap is ours also next to Explorer");
    assert_eq!(match_panel(&table, sc::MOD_WIN, 0x41, false), None, "the old default stops matching");
    table[Action::BarNotifications as usize] = sc::NONE;
    assert_eq!(match_panel(&table, sc::MOD_WIN, 0x4E, false), None);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ShellHook { Files, Desktop, Settings, Terminal }

pub(super) fn match_shell_hook(table: &i18n::shortcuts::Table, cur: u32, vk: u32) -> Option<ShellHook> {
    [
        (Action::ShellOpenFiles, ShellHook::Files),
        (Action::ShellShowDesktop, ShellHook::Desktop),
        (Action::ShellOpenSettings, ShellHook::Settings),
        (Action::ShellOpenTerminal, ShellHook::Terminal),
    ]
    .into_iter()
    .find_map(|(act, hook)| table[act as usize].matches(cur, vk).then_some(hook))
}

/// Default Win+E belongs to WinRust only while its file manager replaces Explorer. Otherwise leave the key
/// to Windows or to another file manager's integration (e.g. Arke, #1070); a user's own remap is still ours.
pub(super) fn owns_shell_hook(act: ShellHook, files_default: bool, has_file_manager: bool) -> bool {
    act != ShellHook::Files || !files_default || has_file_manager
}

pub(super) fn match_window_mgmt_hook(table: &i18n::shortcuts::Table, cur: u32, vk: u32, explorer_up: bool) -> Option<(u32, usize, isize)> {
    use i18n::shortcuts::Action;
    for (act, msg, wp, lp) in [
        (Action::BarSnapLeft, WIN_ARROW, 0, 0),
        (Action::BarSnapRight, WIN_ARROW, 1, 0),
        (Action::BarSnapUp, WIN_ARROW, 2, 0),
        (Action::BarSnapDown, WIN_ARROW, 3, 0),
        (Action::BarMoveLeftMonitor, WIN_ARROW, 0, 1),
        (Action::BarMoveRightMonitor, WIN_ARROW, 1, 1),
        (Action::BarMinimizeAll, WIN_MIN, 0, 0),
        (Action::BarRestoreAll, WIN_MIN, 1, 0),
        (Action::BarMinimizeOthers, WIN_MIN, 2, 0),
    ] {
        let configured = table[act as usize];
        if (!explorer_up || configured != act.default()) && configured.matches(cur, vk) {
            return Some((msg, wp, lp));
        }
    }
    None
}

pub(super) fn matches_win_q_fallback(table: &i18n::shortcuts::Table, cur: u32, vk: u32) -> bool {
    use i18n::shortcuts::{self as sc, Action};
    vk == 0x51
        && cur == sc::MOD_WIN
        && table[Action::SearchWinS as usize] == Action::SearchWinS.default()
        && !sc::ALL.iter().any(|&a| a.global() && table[a as usize].matches(sc::MOD_WIN, 0x51))
}

pub(super) fn matches_emoji_hook(table: &i18n::shortcuts::Table, cur: u32, vk: u32, explorer_up: bool, disabled: bool) -> bool {
    if disabled {
        return false;
    }
    use i18n::shortcuts::{self as sc, Action};
    let configured = table[Action::BarEmoji as usize];
    let is_default = configured == Action::BarEmoji.default();
    if (!explorer_up || !is_default) && configured.matches(cur, vk) {
        return true;
    }
    !explorer_up
        && is_default
        && cur == sc::MOD_WIN
        && vk == VK_OEM_1 as u32
        && !sc::ALL.iter().any(|&a| a.global() && table[a as usize].matches(sc::MOD_WIN, VK_OEM_1 as u32))
}

/// Whether this event is a new press of a Win+key shortcut, not the auto-repeat of the key in `held`.
pub(super) fn first_press(held: &AtomicU32, vk: u32, down: bool) -> bool {
    down && held.swap(vk, Relaxed) != vk
}

/// The key in `WIN_HELD` after this event. Pressing Win clears it too: a release on the UAC or lock screen never gets here.
pub(super) fn held_after(held: u32, vk: u32, down: bool) -> u32 {
    let win = matches!(vk as u16, VK_LWIN | VK_RWIN);
    let over = if down { win } else { held == vk };
    if over { 0 } else { held }
}

#[test]
fn a_held_win_shortcut_acts_once_per_press() {
    const WIN: u32 = VK_LWIN as u32;
    let presses = |keys: &[(u32, bool)]| {
        let held = AtomicU32::new(0);
        keys.iter().filter(|&&(vk, down)| {
            held.store(held_after(held.load(Relaxed), vk, down), Relaxed);
            vk != WIN && first_press(&held, vk, down)
        }).count()
    };
    let (win, one, one_up, two) = ((WIN, true), (0x31, true), (0x31, false), (0x32, true));
    assert_eq!(presses(&[win, one, one, one, one_up]), 1, "auto-repeat");
    assert_eq!(presses(&[win, one, one_up, one, one_up]), 2, "pressed twice while Win stays down");
    assert_eq!(presses(&[win, one, two, two]), 2, "another key");
    // UAC or the lock screen took the releases: the next Win press starts over
    assert_eq!(presses(&[win, one, win, one]), 2, "a lost release");
}

/// Clipboard history (DeskBox): default Alt+V, ours also next to Explorer (Explorer does not
/// own Alt+V; the registry checked free of conflicts, and rust-shortcuts flags a user-made
/// clash). Win+V stays a guarded fallback while Explorer is down and the binding is still the
/// default; remapping onto Win+V hands it back to Explorer while Explorer runs. If another
/// global action sits on the same key, the clipboard yields instead of fighting it silently.
pub(super) fn matches_clipboard(table: &sc::Table, mods: u32, vk: u32, explorer_up: bool) -> bool {
    let configured = table[Action::BarClip as usize];
    if configured.is_none() || sc::ALL.iter().any(|&a| a != Action::BarClip && a.global() && table[a as usize].matches(mods, vk)) {
        return false;
    }
    if configured.matches(mods, vk) {
        return !(explorer_up && configured == sc::Shortcut::new(sc::MOD_WIN, 0x56));
    }
    !explorer_up && configured == Action::BarClip.default() && mods == sc::MOD_WIN && vk == 0x56
}

#[test]
fn clipboard_alt_v_is_ours_and_win_v_is_the_guarded_fallback() {
    let mut table = sc::ALL.map(|a| a.default());
    assert_eq!(Action::BarClip.default(), sc::Shortcut::new(sc::MOD_ALT, 0x56), "DeskBox Alt+V");
    assert!(matches_clipboard(&table, sc::MOD_ALT, 0x56, true), "Alt+V also next to Explorer");
    assert!(matches_clipboard(&table, sc::MOD_ALT, 0x56, false));
    assert!(matches_clipboard(&table, sc::MOD_WIN, 0x56, false), "Win+V fallback without Explorer");
    assert!(!matches_clipboard(&table, sc::MOD_WIN, 0x56, true), "Win+V is Explorer's while it runs");
    assert!(!matches_clipboard(&table, sc::MOD_ALT | sc::MOD_SHIFT, 0x56, false));
    table[Action::BarClip as usize] = sc::Shortcut::new(sc::MOD_WIN, 0x56);
    assert!(!matches_clipboard(&table, sc::MOD_WIN, 0x56, true), "remapped onto Win+V: Explorer's again");
    assert!(matches_clipboard(&table, sc::MOD_WIN, 0x56, false));
    assert!(!matches_clipboard(&table, sc::MOD_ALT, 0x56, false), "the old default stops matching");
    table[Action::BarClip as usize] = sc::Shortcut::new(sc::MOD_CONTROL | sc::MOD_ALT, 0x56);
    assert!(matches_clipboard(&table, sc::MOD_CONTROL | sc::MOD_ALT, 0x56, true), "a remap is ours");
    assert!(!matches_clipboard(&table, sc::MOD_WIN, 0x56, false), "and the fallback goes with it");
    table = sc::ALL.map(|a| a.default());
    table[Action::BarEmoji as usize] = sc::Shortcut::new(sc::MOD_ALT, 0x56);
    assert!(!matches_clipboard(&table, sc::MOD_ALT, 0x56, false), "a clash yields; rust-shortcuts flags it");
    table[Action::BarClip as usize] = sc::NONE;
    assert!(!matches_clipboard(&table, sc::MOD_ALT, 0x56, false), "disabled");
    assert!(!matches_clipboard(&table, sc::MOD_WIN, 0x56, false), "disabled: no fallback either");
}
