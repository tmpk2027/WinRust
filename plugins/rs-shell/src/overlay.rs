use crate::autostart::{
    autostart, autostart_handled, expected_autostart, fallback_commands, launch,
    mark_autostart_done, mark_session_value, missing_autostart, record_running, start_night_light,
    startup_folder_ran, startup_run,
};
use crate::overlay_boot::{Handoff, Respawn, WALLPAPER_WAIT_MS, claim_overlay_singleton, raise_priority, start_topbar_fast, watch_poll_ms};
use crate::restarts::{Restarts, StrayGuard};
use crate::schedule;
use crate::shell::{bar_up, dir, find_exe, find_explorer_exe, hotkey_loop, log, watch_stray_windows, wide};
use crate::{NO_WINDOW, quiet};
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetShellWindow};
use winrust_common::reg;

/// `rs-shell --overlay`: runs next to explorer.exe, which stays the real shell (Win+D / Win+E / wallpaper / Run keys are
/// its job). Starts topbar and the rust-explorer desktop on top of it and keeps the bar alive. Started from the user's
/// Run key, so it can live in a folder the user owns (Windows stopped starting our own shell at logon).
/// The rust-explorer plugin's "replace Explorer" switch (HKCU\Software\rs-shell\ReplaceExplorer = 1).
pub(crate) fn replace_on() -> bool {
    winrust_common::reg::get_dword(r"HKCU\Software\rs-shell", "ReplaceExplorer") == Some(1)
}

pub(crate) use crate::overlay_boot::DesktopPolicy;

/// Ends the Explorer that runs as the shell (started without arguments). Folder windows (started with a path) and the COM
/// host (`/factory ... -Embedding`) are other explorer.exe processes and keep running.
fn kill_shell_explorer() -> bool {
    let n = winrust_common::proc::kill_shell_explorers();
    log(&format!("explorer shell stopped: {n}"));
    n > 0
}


/// Store apps (Calculator) need the immersive shell services Explorer hosted: without them activation fails with "Class not
/// registered" or a hidden window (#242). ShellAppRuntime provides them without an Explorer shell.
pub(crate) fn start_app_runtime() {
    if winrust_common::settings::explorer_shell() { return; } // any other shell window (the topbar's, our desktop's) hosts no Store apps
    let Some(root) = std::env::var_os("SystemRoot") else { return };
    let runtime = PathBuf::from(root).join(r"System32\ShellAppRuntime.exe");
    if !runtime.exists() || winrust_common::proc::list().iter().any(|(_, n)| n.eq_ignore_ascii_case("ShellAppRuntime.exe")) { return; }
    mark_autostart_done(); // whoever calls this has run the autostart
    log(&format!("ShellAppRuntime spawn -> {:?}", quiet(runtime).spawn().map(|p| p.id())));
}

/// Gives the user Explorer back (with a normal, not elevated, token: the shell must never run elevated).
pub(crate) fn start_shell_explorer() {
    let r = winrust_common::proc::start_shell_explorer();
    log(&format!("explorer shell started -> {:?}", r.map(|_| ())));
}

/// Use the same desktop-session launcher as other WinRust programs: inheriting
/// an elevated overlay's token can break packaged shell experiences.
fn start_native_explorer() {
    let started = winrust_common::launch::program(r"C:\Windows\explorer.exe");
    log(&format!("native explorer start requested: {started}"));
}

pub(crate) fn overlay() {
    unsafe { windows_sys::Win32::System::Console::FreeConsole() };
    if !claim_overlay_singleton() {
        log("overlay already running: duplicate start skipped");
        return;
    }
    raise_priority(); // ahead of the autostart crowd: our first frame is what ends the native flash
    let policy = DesktopPolicy::new(replace_on(), reg::get_dword(r"HKCU\Software\rs-shell", "NativeDesktop") == Some(1));
    let replace = policy.replace;
    log(&format!("overlay start (replace explorer: {replace}, native desktop: {})", !policy.custom_desktop));
    if !policy.custom_desktop && winrust_common::proc::shell_explorers().is_empty() {
        start_native_explorer();
    }
    if replace { watch_stray_windows(); } // Explorer is ended below: keep its dialogs on screen (#191)
    // The BMP the desktop paints; the system wallpaper stays Explorer's. Conversion (a fresh install, a new
    // or Spotlight-rotated wallpaper) runs beside the surface spawns and is only waited on briefly below:
    // holding the desktop spawn for a big picture's whole conversion was native desktop on screen, and the
    // desktop reloads the picture when the converted file lands (places::follow_wallpaper).
    let (wp_tx, wp_rx) = std::sync::mpsc::channel::<()>();
    thread::spawn(move || { winrust_common::wallpaper::bmp(false); let _ = wp_tx.send(()); });
    // Surfaces first, everything else after: bar and desktop each wait for Explorer themselves when it stays the shell, so spawning them now overlaps their load with Explorer's start instead of serialising behind it here.
    start_topbar_fast();
    let _ = wp_rx.recv_timeout(Duration::from_millis(WALLPAPER_WAIT_MS));
    let desktop = find_explorer_exe().unwrap_or_else(|| dir().join("rust-explorer.exe"));
    let up = || unsafe { !FindWindowW(wide("Progman").as_ptr(), wide("rs-desktop").as_ptr()).is_null() };
    if policy.custom_desktop && desktop.exists() && !up() {
        let ok = winrust_common::launch::executable_args(&desktop, &["--desktop"]);
        log(&format!("desktop spawn (user token) -> {ok}"));
    }
    // Win+I / Win+E / Win+D live in reshell: its Run entry may be missing (another account's HKCU), and without it Explorer's own Win+I
    // fails once the shell is gone. A second copy exits at once (one hook per session). After the surfaces: hotkeys are not the first frame.
    let hk = find_exe("reshell.exe");
    if hk.exists() { log(&format!("reshell spawn -> {:?}", quiet(&hk).creation_flags(NO_WINDOW).spawn().map(|_| ()))); }
    // Night Light and its schedule (#1831) touch the registry and gamma, not the first frame: off the
    // handoff path, so a slow read there cannot delay the watch that ends the native desktop.
    thread::spawn(|| { start_night_light(); schedule::apply(); });
    if !replace {
        // Explorer kept as the shell: only logged now (bar/desktop waited for it themselves; see Respawn).
        let t = Instant::now();
        let ok = winrust_common::settings::wait_for_explorer(Duration::from_secs(45));
        log(&format!("explorer shell {} after {} ms", if ok { "up" } else { "not up" }, t.elapsed().as_millis()));
    }
    if replace {
        // Explorer is being replaced: this thread watches, the main one owns Win+D / Win+E
        thread::spawn(move || overlay_watch(policy, desktop, up));
        hotkey_loop();
    } else {
        overlay_watch(policy, desktop, up);
    }
}

/// Keeps topbar and the desktop alive. With `replace` it also ends the shell Explorer once both are up, and gives it back
/// (so the user is never left without a shell) if the bar will not stay up.
fn overlay_watch(policy: DesktopPolicy, desktop: PathBuf, up: impl Fn() -> bool) {
    let replace = policy.replace;
    let mut native_retry = Instant::now();
    let mut killed = false;
    let (mut handoff, mut bar_gate, mut desk_gate) = (Handoff::default(), Respawn::new(0), Respawn::new(0));
    let mut runtime_check: Option<Instant> = None;
    let began = Instant::now();
    let (mut bar, mut desk, mut desk_rest, mut stray) = (Restarts::new(began), Restarts::new(began), began, StrayGuard::new(began));
    let (list, expected) = if replace {
        let list = autostart();
        let (expected, untracked) = expected_autostart(&list);
        log(&format!("autostart to watch: {} exe(s) {:?}, {} other entr(ies)", expected.len(), expected, untracked));
        (list, expected)
    } else {
        (Vec::new(), Vec::new())
    };
    let handled = replace && autostart_handled();
    let (mut seen_procs, mut ticks) = (std::collections::HashSet::new(), 0u64); // ticks: the slow cadences below
    // Record what is already running on the first tick, not after 1 s: the faster handoff can land before
    // that, and an autostart app Explorer already started (and that exited) must not be started a second time.
    let (mut last_schedule, mut last_record) = (began, began.checked_sub(Duration::from_secs(1)).unwrap_or(began));
    loop {
        // Poll fast until the handoff (the native desktop stands over ours until then; two FindWindow calls
        // are cheap), then 1 s: a dead surface is back in ~1.5 s, not ~6 s.
        thread::sleep(Duration::from_millis(watch_poll_ms(replace, killed)));
        ticks = ticks.wrapping_add(1); // guardian ticks
        let now_ms = began.elapsed().as_millis() as u64;
        if last_schedule.elapsed() >= Duration::from_secs(15) { // minute-granular schedule: 15 s is soon enough
            last_schedule = Instant::now();
            schedule::apply(); // turns Night Light on and off at the user's times while the session runs
        }
        if !policy.custom_desktop && native_retry.elapsed() >= Duration::from_secs(15) {
            native_retry = Instant::now();
            if winrust_common::proc::shell_explorers().is_empty() { start_native_explorer(); }
        }
        if replace && !killed {
            // full process snapshot 1/s only until handoff, only while an expected exe is unseen
            if last_record.elapsed() >= Duration::from_secs(1) && !missing_autostart(&expected, &seen_procs).is_empty() {
                last_record = Instant::now();
                record_running(&mut seen_procs, &winrust_common::proc::list());
            }
            // Hand over once both surfaces are up without a gap for HANDOFF_STABLE_MS: waiting for Explorer's serial Run/Startup pass keeps a second Progman alive while live-wallpaper apps attach to it (#1232); missing entries are started right after.
            if handoff.ready(now_ms, bar_up(), up()) {
                let missing = missing_autostart(&expected, &seen_procs);
                log(&format!("handoff to WinRust desktop (markers: {}, after {} s, not running: {:?})", startup_run(), began.elapsed().as_secs(), missing));
                let ended = kill_shell_explorer();
                killed = true;
                if ended {
                    thread::sleep(Duration::from_millis(100)); // let the shell Explorer's windows actually go before the WorkerW/autostart pass
                    // Pre-create rs-desktop's WorkerW before any autostart app runs so a live wallpaper app finds
                    // its host window on the first try.
                    let progman = unsafe { FindWindowW(wide("Progman").as_ptr(), wide("rs-desktop").as_ptr()) };
                    if !progman.is_null() {
                        use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, SMTO_ABORTIFHUNG};
                        let mut res: usize = 0;
                        unsafe { SendMessageTimeoutW(progman, 0x052C, 0xD, 1, SMTO_ABORTIFHUNG, 1000, &mut res) };
                    }
                    let relaunch = !handled;
                    let include_untracked_startup = !startup_folder_ran();
                    record_running(&mut seen_procs, &winrust_common::proc::list());
                    let mut missing_cmds = fallback_commands(&list, &seen_procs, relaunch, include_untracked_startup);
                    // The wallpaper takes the longest to appear and is what the user sees first: start Wallpaper
                    // Engine before the other missed entries (stable sort keeps the Run order for the rest).
                    missing_cmds.sort_by_key(|c| {
                        let low = c.to_lowercase();
                        !(low.contains("wallpaper32.exe") || low.contains("wallpaper64.exe"))
                    });
                    if !missing_cmds.is_empty() {
                        // Launch missed entries on a worker thread with 0.8 s spacing: the heavy apps (WeChat, QQ,
                        // AdGuard, WE, Clash, Creative Cloud) fired all at once would initialise in the same few
                        // seconds and spike CPU/disk right when the user first clicks the desktop; spread them out,
                        // bar/desktop stay responsive.
                        thread::spawn(move || {
                            for c in missing_cmds {
                                log(&format!("autostart fallback: {c}"));
                                launch(&c);
                                thread::sleep(Duration::from_millis(800));
                            }
                        });
                    }
                    mark_autostart_done();
                    mark_session_value("StartupHasBeenRun");
                    mark_session_value("WinRustAutostartDone");
                }
                crate::runonce::start_hkcu_run_once(replace);
            }
        }
        // The runtime can exit later (Snipping Tool clipboard breaks): once Explorer has ended, a shell window may be the topbar's, not the runtime's.
        if replace && runtime_check.is_none_or(|last| last.elapsed() >= Duration::from_secs(30))
            && (unsafe { GetShellWindow().is_null() } || (killed && !winrust_common::settings::explorer_lent()))
        {
            start_app_runtime();
            runtime_check = Some(Instant::now());
        }
        // A shell Explorer back after we ended it is Settings lending it (a desktop raised under it leaves Store apps cloaked); the lent marker is set before our desktop ends, so the gap is covered too.
        let desk_up = up();
        let lent = !desk_up && (winrust_common::settings::explorer_lent() || (replace && killed && !winrust_common::proc::shell_explorers().is_empty()));
        if policy.custom_desktop && desktop.exists() && Instant::now() >= desk_rest && desk_gate.due(now_ms, desk_up || lent) {
            if !desk.allow(Instant::now()) {
                let pause = desk.pause();
                log(&format!("overlay: the desktop keeps dying, left alone for {} minutes", pause.as_secs() / 60));
                desk_rest = Instant::now() + pause;
            } else {
                let ok = winrust_common::launch::executable_args(&desktop, &["--desktop"]);
                log(&format!("desktop respawn (user token) -> {ok}"));
            }
        }
        // A stray shell Explorer back after we ended it: end it again, unless Settings is showing (lent, marker
        // or not). One that keeps coming back is respawned by something (Winlogon AutoRestartShell a per-user
        // install could not clear): its windows are hidden at creation and StrayGuard backs off, never leaves it.
        // every fifth tick: process enumeration + command-line reads every second was the steady cost; a stray is hidden at creation meanwhile
        if replace && killed && ticks.is_multiple_of(5) && !winrust_common::settings::explorer_lent() && !winrust_common::settings::settings_showing() {
            let explorers = winrust_common::proc::shell_explorers();
            if explorers.is_empty() { stray.absent(Instant::now()); } else {
                let mut log_once = false;
                if stray.may_kill(Instant::now(), &mut log_once) {
                    log(&format!("stray shell explorer detected: {}", explorers.len()));
                    kill_shell_explorer();
                } else if log_once { log("stray shell explorer keeps coming back (AutoRestartShell?): hidden at creation and ended again with backoff, never left visible"); }
            }
        }
        if !bar_gate.due(now_ms, bar_up()) { continue; }
        if !bar.allow(Instant::now()) {
            // A style/setting the bar cannot start with must not quietly become the system taskbar:
            // fall back to the plain style once and give the bar a fresh budget before giving up.
            if winrust_common::style::style() != winrust_common::style::Style::Normal {
                log("overlay: topbar keeps dying, resetting the style to Normal and retrying");
                winrust_common::style::set_style(winrust_common::style::Style::Normal);
                bar = Restarts::new(Instant::now());
                start_topbar_fast();
                continue;
            }
            // the bar will not stay up: give the system's taskbar (and, if we ended it, Explorer) back and stop
            restore_and_exit(
                replace,
                || { let _ = winrust_common::run::status(quiet(find_exe("topbar.exe")).arg("--restore").creation_flags(NO_WINDOW), Duration::from_secs(15)); },
                start_shell_explorer,
                || log("overlay: topbar keeps dying, system shell restored"),
                std::process::exit,
            );
        }
        log("topbar respawn"); // a failed start counts as one of the tries
        start_topbar_fast();
    }
}

/// Restores the taskbar (and Explorer when replaced) and exits the process so `hotkey_loop()` does not stay alive (#2725).
fn restore_and_exit<R>(replace: bool, restore_bar: impl FnOnce(), restore_shell: impl FnOnce(), on_done: impl FnOnce(), exit: impl FnOnce(i32) -> R) -> R {
    restore_bar(); if replace { restore_shell(); } on_done(); exit(0)
}

/// Windows will not start a shell from a folder the user can write to (a boot from %LOCALAPPDATA% fell back to explorer),
/// so a legacy copy in Program Files is only a loader: it runs the real rs-shell from the per-user install
/// (%LOCALAPPDATA%\Programs\rust-explorer, or the older %LOCALAPPDATA%\plugin-launcher\bin), which can be
/// updated without admin. true = the user-folder shell took over (the loader must not run the shell logic as well).
/// A missing copy or one that dies within 3 s (it started nothing yet) leaves false: the loader then does the job itself.
pub(crate) fn bootstrap() -> bool {
    let Ok(base) = std::env::var("LOCALAPPDATA") else { return false };
    let me0 = std::env::current_exe().and_then(|p| p.canonicalize()).ok();
    // not component_path: that prefers this (legacy) copy's own base over the per-user one
    let real = [winrust_common::install::user_base().join(r"rust-explorer\rs-shell.exe"),
                PathBuf::from(base).join(r"plugin-launcher\bin\rs-shell.exe")]
        .into_iter().find(|p| p.is_file() && p.canonicalize().ok() != me0)
        .unwrap_or_else(|| PathBuf::from(r"rust-explorer\rs-shell.exe"));
    let me = std::env::current_exe().and_then(|p| p.canonicalize()).ok();
    let age = |p: &PathBuf| p.metadata().and_then(|m| m.modified()).ok();
    // an older user copy is a leftover (nothing writes there any more): the installed shell runs itself
    if !real.exists() || real.canonicalize().ok() == me || age(&real) < std::env::current_exe().ok().as_ref().and_then(age) {
        return false;
    }
    let t = Instant::now();
    match quiet(&real).creation_flags(NO_WINDOW).spawn() {
        Ok(mut child) => {
            log(&format!("loader: started {}", real.display()));
            let _ = child.wait();
            t.elapsed() > Duration::from_secs(3)
        }
        Err(e) => {
            log(&format!("loader: cannot start {}: {e}", real.display()));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::restore_and_exit;
    use std::cell::RefCell;

    #[test]
    fn restore_and_exit_stops_process_after_restoring_shell_when_replacing() {
        let steps = RefCell::new(Vec::new());
        let code = restore_and_exit(
            true,
            || steps.borrow_mut().push("topbar"),
            || steps.borrow_mut().push("explorer"),
            || steps.borrow_mut().push("log"),
            |c| { steps.borrow_mut().push("exit"); c },
        );
        assert_eq!(code, 0);
        assert_eq!(*steps.borrow(), vec!["topbar", "explorer", "log", "exit"]);
    }

    #[test]
    fn restore_and_exit_skips_explorer_when_not_replacing() {
        let steps = RefCell::new(Vec::new());
        let code = restore_and_exit(
            false,
            || steps.borrow_mut().push("topbar"),
            || steps.borrow_mut().push("explorer"),
            || steps.borrow_mut().push("log"),
            |c| { steps.borrow_mut().push("exit"); c },
        );
        assert_eq!(code, 0);
        assert_eq!(*steps.borrow(), vec!["topbar", "log", "exit"]);
    }
}

