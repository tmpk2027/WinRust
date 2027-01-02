//! Startup guards for `overlay()`: one watchdog per session, and the elevated topbar started through its task.

use crate::shell::{bar_up, find_exe, log, wide};
use crate::{NO_WINDOW, quiet};
use std::os::windows::process::CommandExt;

/// Wallpaper/desktop organisers need Explorer's actual shell, not a second Progman
/// painted over it. NativeDesktop overrides replacement AND suppresses our desktop.
/// Keeping Explorer alive alone would still leave two competing desktop surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DesktopPolicy {
    pub(crate) replace: bool,
    pub(crate) custom_desktop: bool,
}

impl DesktopPolicy {
    pub(crate) fn new(replace: bool, native: bool) -> Self {
        Self { replace: replace && !native, custom_desktop: !native }
    }
}

/// One overlay per session: started fast from the user's Run key at logon, while the "rs-overlay" scheduled task
/// (LogonTrigger can lag by 30-60 s) and manual restarts would otherwise run a second watchdog over the same desktop.
pub(crate) fn claim_overlay_singleton() -> bool {
    use std::sync::OnceLock;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
    };
    static HELD: OnceLock<isize> = OnceLock::new();
    if HELD.get().is_some() { return true; }
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 1, wide("Local\\WinRustRsShellOverlay").as_ptr());
        if h.is_null() { return true; } // cannot create mutex: never block the shell itself from starting
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            return false;
        }
        let _ = HELD.set(h as isize); // keep the mutex handle open for the life of this process
        true
    }
}

/// Starts the topbar as directly as possible. The bar's logon task is LeastPrivilege (the normal user), the same
/// token this overlay runs with, so a plain spawn is the fastest start there is: going through schtasks.exe and
/// the scheduler service first only added their latency to the native-taskbar flash. The task stays as the
/// fallback (and for an elevated overlay, whose child would wrongly inherit the admin token).
pub(crate) fn start_topbar_fast() {
    if bar_up() { return; }
    if !winrust_common::proc::elevated() {
        match quiet(find_exe("topbar.exe")).spawn() {
            Ok(_) => { log("topbar spawn (direct) -> ok"); return; }
            Err(e) => log(&format!("topbar spawn (direct) -> {e}")),
        }
    }
    // the task is run only when it is still the installer's own (our exe, no
    // arguments, the user interactively, least privilege): a replaced task would
    // otherwise get its program started by us, with its principal and run level
    let exe = find_exe("topbar.exe");
    let xml = winrust_common::run::output(
        quiet(winrust_common::launch::system_program("schtasks.exe")).args(["/Query", "/TN", "topbar", "/XML"]).creation_flags(NO_WINDOW),
        std::time::Duration::from_secs(15),
    );
    let ours = xml.as_ref().is_ok_and(|o| o.status.success() && winrust_common::taskcheck::task_is_ours(&winrust_common::taskcheck::decode_xml(&o.stdout), &exe.to_string_lossy()));
    let task_ok = ours && winrust_common::run::status(
        quiet(winrust_common::launch::system_program("schtasks.exe")).args(["/Run", "/TN", "topbar"]).creation_flags(NO_WINDOW),
        std::time::Duration::from_secs(15),
    ).map(|s| s.success()).unwrap_or(false);
    log(&format!("topbar scheduled task run -> {task_ok} (task verified ours: {ours})"));
    if !task_ok && !bar_up() {
        log(&format!("topbar spawn -> {:?}", quiet(find_exe("topbar.exe")).spawn().map(|_| ())));
    }
}

/// The shell parts fight every autostart app for the CPU in the first seconds after sign-in; above-normal
/// priority is what gets our first frame (and the native bar hidden) ahead of them. Explorer itself is normal.
pub(crate) fn raise_priority() {
    use windows_sys::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass};
    unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) };
}

/// How long the bar and the desktop must both be up, without a gap, before the shell Explorer is ended.
/// 300 ms of both windows existing is several frames of first paint; a surface that still dies right after
/// is caught by the respawn gates (and Explorer is handed back if the bar keeps dying), so a longer wait
/// only left the native desktop standing over ours (it sits above our HWND_BOTTOM desktop until it ends).
pub(crate) const HANDOFF_STABLE_MS: u64 = 300;

/// Watch poll while the native desktop still stands over ours, and after the handoff. The fast poll is
/// two `FindWindow` calls; the slow one is the steady-state guardian tick.
pub(crate) const HANDOFF_POLL_MS: u64 = 50;
pub(crate) const WATCH_POLL_MS: u64 = 1_000;
const _: () = assert!(HANDOFF_POLL_MS < HANDOFF_STABLE_MS, "the stable window must span several polls");

pub(crate) fn watch_poll_ms(replace: bool, killed: bool) -> u64 {
    if replace && !killed { HANDOFF_POLL_MS } else { WATCH_POLL_MS }
}

/// How long the desktop spawn may wait for the wallpaper conversion: a quick one still beats the first
/// paint, a slow one (big picture) must not hold the surface back — it reloads when the file lands.
pub(crate) const WALLPAPER_WAIT_MS: u64 = 200;

/// Shell mode: autostart waits for both surfaces, but never longer than this — a surface that will not
/// come up must not hold the user's Run entries back with it.
pub(crate) const AUTOSTART_WAIT_MS: u64 = 5_000;

pub(crate) fn autostart_due(elapsed_ms: u64, bar: bool, desktop: bool) -> bool {
    (bar && desktop) || elapsed_ms >= AUTOSTART_WAIT_MS
}

#[derive(Default)]
pub(crate) struct Handoff {
    since_ms: Option<u64>,
}

impl Handoff {
    /// One look at `now_ms` (any monotonic millisecond clock): true once both surfaces have been
    /// continuously up for [`HANDOFF_STABLE_MS`]. A gap restarts the clock.
    pub(crate) fn ready(&mut self, now_ms: u64, bar: bool, desktop: bool) -> bool {
        if !(bar && desktop) {
            self.since_ms = None;
            return false;
        }
        let since = *self.since_ms.get_or_insert(now_ms);
        now_ms.saturating_sub(since) >= HANDOFF_STABLE_MS
    }
}

/// When a missing surface may be started again. A surface that has never been seen gets a long grace: at
/// sign-in it may still be loading (or waiting for Explorer) for seconds, and respawning it every poll both
/// wasted the restart budget and could give up on a bar that was only slow. Once it has been up, a shorter
/// confirm is enough to tell a crash from a window that is merely being recreated.
pub(crate) struct Respawn {
    last_try_ms: u64,
    seen_up: bool,
    down_since_ms: Option<u64>,
}

impl Respawn {
    pub(crate) fn new(now_ms: u64) -> Self { Self { last_try_ms: now_ms, seen_up: false, down_since_ms: None } }

    /// One look: true when the caller should start the surface now (and counts as that try).
    pub(crate) fn due(&mut self, now_ms: u64, up: bool) -> bool {
        if up {
            self.seen_up = true;
            self.down_since_ms = None;
            return false;
        }
        let down_since = *self.down_since_ms.get_or_insert(now_ms);
        // never seen: wait out the loading grace from the last try; seen before: confirm the loss, but
        // also give the previous try time to have produced a window before starting another copy
        let ready_at = if self.seen_up {
            (down_since + 1_500).max(self.last_try_ms + 4_000)
        } else {
            self.last_try_ms + 8_000
        };
        if now_ms < ready_at {
            return false;
        }
        self.last_try_ms = now_ms;
        self.down_since_ms = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{AUTOSTART_WAIT_MS, HANDOFF_POLL_MS, HANDOFF_STABLE_MS, Handoff, Respawn, WATCH_POLL_MS, autostart_due, watch_poll_ms};

    #[test]
    fn the_watch_polls_fast_only_until_the_handoff() {
        assert_eq!(watch_poll_ms(true, false), HANDOFF_POLL_MS, "native desktop still up: notice ours at once");
        assert_eq!(watch_poll_ms(true, true), WATCH_POLL_MS, "handed over: steady guardian tick");
        assert_eq!(watch_poll_ms(false, false), WATCH_POLL_MS, "Explorer stays the shell: no race to win");
    }

    #[test]
    fn autostart_waits_for_both_surfaces_but_not_forever() {
        assert!(autostart_due(0, true, true), "both up: go at once");
        assert!(!autostart_due(0, true, false) && !autostart_due(0, false, true), "one surface missing: wait");
        assert!(!autostart_due(AUTOSTART_WAIT_MS - 1, false, false), "still inside the bound");
        assert!(autostart_due(AUTOSTART_WAIT_MS, false, false), "bound reached: autostart is not held hostage");
    }

    #[test]
    fn handoff_needs_both_surfaces_stable_without_a_gap() {
        let mut h = Handoff::default();
        assert!(!h.ready(0, true, false), "desktop missing: no handoff");
        assert!(!h.ready(100, true, true), "just came up");
        assert!(!h.ready(100 + HANDOFF_STABLE_MS - 1, true, true), "not stable long enough yet");
        assert!(h.ready(100 + HANDOFF_STABLE_MS, true, true), "stable: hand over");
        let mut h = Handoff::default();
        assert!(!h.ready(0, true, true));
        assert!(!h.ready(600, false, true), "bar blinked out: the clock restarts");
        assert!(!h.ready(700, true, true));
        assert!(h.ready(700 + HANDOFF_STABLE_MS, true, true));
    }

    #[test]
    fn a_slow_first_start_is_not_respawned_or_given_up_on() {
        let mut r = Respawn::new(0); // the overlay started the bar at t=0
        assert!(!r.due(250, false) && !r.due(7_999, false), "still loading at sign-in: leave it alone");
        assert!(r.due(8_000, false), "never appeared: start it again");
        assert!(!r.due(8_250, false), "the new try gets its own grace");
        assert!(!r.due(9_000, true), "it came up");
        assert!(!r.due(10_000, false), "gone for a moment: confirm first");
        assert!(!r.due(11_500, false), "the previous try still gets time to produce a window");
        assert!(r.due(12_000, false), "gone for good: respawn without the long grace");
    }
}
