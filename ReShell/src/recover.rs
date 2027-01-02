//! The watchdog's hands: ending a hung bar/desktop (by verified exe path, never by
//! window class alone) and bringing the taskbar/bar back. Split out of watchdog.rs
//! for ADR-0001; the decisions (when to act, budgets, backoffs) stay there.
use std::{io, os::windows::process::CommandExt, path::Path, process::{Command, ExitStatus}, thread, time::Duration};
use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess}, UI::WindowsAndMessaging::GetWindowThreadProcessId};
use crate::watchdog::{End, NO_WINDOW, log};

/// Whether `exe` (a window owner's image path, lowercased) is the program we mean:
/// the exact sibling path for the bar, a `rust-explorer\rust-explorer.exe` for the
/// desktop. A window class alone is no proof: any program can register "topbar".
pub(crate) fn is_ours(exe: Option<&str>, want: &Path) -> bool {
    let Some(exe) = exe else { return false };
    let want = want.to_string_lossy().to_lowercase().replace('/', "\\");
    exe.replace('/', "\\") == want
}

pub(crate) fn is_desktop_exe(exe: Option<&str>) -> bool {
    exe.is_some_and(|e| e.replace('/', "\\").ends_with(r"\rust-explorer\rust-explorer.exe"))
}

/// Ends the process owning `w`, but only when its image is `want` (verified by path,
/// not by the window class that found it). False when it could not be verified or
/// opened: the caller must not then start a second copy beside a live one.
pub(crate) fn kill_window(w: windows_sys::Win32::Foundation::HWND, want: &Path) -> bool {
    if !is_ours(window_exe(w).as_deref(), want) {
        log(&format!("hung window not killed: its exe is not {}", want.display()));
        return false;
    }
    kill_pid_of(w)
}

pub(crate) fn kill_desktop(w: windows_sys::Win32::Foundation::HWND) -> bool {
    if !is_desktop_exe(window_exe(w).as_deref()) {
        log("hung desktop not killed: its exe is not rust-explorer");
        return false;
    }
    kill_pid_of(w)
}

pub(crate) fn kill_pid_of(w: windows_sys::Win32::Foundation::HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(w, &mut pid) };
    if pid == 0 { return false; }
    let h = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if h.is_null() {
        return false; // could not open it: it may still be running, do not double-start
    }
    let ok = unsafe { TerminateProcess(h, 1) } != 0;
    unsafe { CloseHandle(h) };
    ok
}

/// The exe owning a window, lowercased; None when it cannot be read.
pub(crate) fn window_exe(w: windows_sys::Win32::Foundation::HWND) -> Option<String> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(w, &mut pid) };
    if pid == 0 { return None; }
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() { return None; }
    let mut buf = [0u16; 520];
    let mut n = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) } != 0;
    unsafe { CloseHandle(h) };
    ok.then(|| String::from_utf16_lossy(&buf[..n as usize]).to_lowercase())
}

pub(crate) fn desktop_exe() -> std::path::PathBuf {
    std::path::PathBuf::from(winrust_common::launch::program_files_dir()).join(r"rust-explorer\rust-explorer.exe")
}

pub(crate) fn start_desktop() -> String {
    let exe = desktop_exe();
    match Command::new(&exe).arg("--desktop").creation_flags(NO_WINDOW).spawn() {
        Ok(_) => "desktop started again".into(),
        Err(e) => format!("desktop start failed ({e}), {}", start_explorer()),
    }
}

/// The fallback when WinRust's desktop will not stay up: Explorer's own desktop.
pub(crate) fn start_explorer() -> String {
    match Command::new(winrust_common::launch::system_program("explorer.exe")).creation_flags(NO_WINDOW).spawn() {
        Ok(_) => "Explorer started as the fallback desktop".into(),
        Err(e) => format!("Explorer start failed: {e}"),
    }
}

/// One try: the taskbar back, then, with `restart`, the bar. The bar's own logon task (`topbar`, made by the installer) starts
/// it elevated, as at sign-in, and the user may run their own task without elevation. Without that task (a Run-key install,
/// user mode) the exe itself, with this process's normal rights. Returns what happened, for the log.
/// Runs a command with a hard deadline: a hung child must not stall the watchdog loop forever.
pub(crate) fn status_bounded(cmd: &mut Command, secs: u64) -> io::Result<ExitStatus> {
    let mut child = cmd.spawn()?;
    let deadline = std::time::Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(s) = child.try_wait()? {
            return Ok(s);
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

pub(crate) fn recover(topbar: &Path, end: crate::watchdog::End, restart: bool) -> String {
    let mut rc = Command::new(topbar);
    rc.arg("--restore");
    if restart { rc.arg("--no-shell"); } // the bar comes right back: never rebound to Explorer in between
    let restore = status_bounded(rc.creation_flags(NO_WINDOW), 15);
    let how = match end {
        End::Crashed(c) => format!("crashed, exit code {c:#X}"),
        End::Stopped(c) => format!("ended, exit code {c:#X}"),
        End::Unknown => "exit code unknown".into(),
    };
    let done = format!("topbar gone ({how}), taskbar hidden: --restore {}", shown(&restore));
    if !restart {
        return format!("{done}, bar left closed");
    }
    // a bar process still alive without its window (its handle could not be opened
    // earlier, so its end read as unknown) must not get a second copy beside it
    let alive = winrust_common::proc::pids("topbar.exe").into_iter()
        .any(|pid| is_ours(winrust_common::proc::exe_path(pid).map(|p| p.to_lowercase()).as_deref(), topbar));
    if alive {
        return format!("{done}, a topbar process is still running: no second copy started");
    }
    // the task runs only when it is still the installer's own (see taskcheck)
    let xml = winrust_common::run::output(
        Command::new(winrust_common::launch::system_program("schtasks")).args(["/query", "/tn", "topbar", "/xml"]).creation_flags(NO_WINDOW),
        Duration::from_secs(15),
    );
    let ours = xml.as_ref().is_ok_and(|o| o.status.success() && winrust_common::taskcheck::task_is_ours(&winrust_common::taskcheck::decode_xml(&o.stdout), &topbar.to_string_lossy()));
    let start = match if ours {
        status_bounded(Command::new(winrust_common::launch::system_program("schtasks")).args(["/run", "/tn", "topbar"]).creation_flags(NO_WINDOW), 15)
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidData, "the topbar task is not the installer's own"))
    } {
        Ok(s) if s.success() => "bar started by its task".to_string(),
        task => {
            let exe = Command::new(topbar).creation_flags(NO_WINDOW).spawn(); // detached: the bar outlives this call
            format!("task: {}, bar started from the exe: {}", shown(&task), exe.map_or_else(|e| e.to_string(), |_| "yes".into()))
        }
    };
    format!("{done}, {start}")
}

pub(crate) fn shown(r: &io::Result<ExitStatus>) -> String {
    r.as_ref().map_or_else(|e| e.to_string(), |s| s.to_string())
}


#[cfg(test)]
mod tests {
    use super::{is_desktop_exe, is_ours};
    use std::path::Path;

    #[test]
    fn a_hung_window_is_killed_by_path_not_by_class() {
        let want = Path::new(r"C:\Program Files\topbar\topbar.exe");
        assert!(is_ours(Some(r"c:\program files\topbar\topbar.exe"), want));
        assert!(!is_ours(Some(r"c:\users\public\topbar.exe"), want), "same name, another folder: not ours");
        assert!(!is_ours(None, want), "unreadable exe: not killed");
        assert!(is_desktop_exe(Some(r"c:\program files\rust-explorer\rust-explorer.exe")));
        assert!(!is_desktop_exe(Some(r"c:\users\public\rust-explorer.exe")));
        assert!(!is_desktop_exe(None));
    }

}
