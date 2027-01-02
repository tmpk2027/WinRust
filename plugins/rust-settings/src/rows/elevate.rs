//! Click-to-elevate for the optimization actions: Settings itself stays
//! unelevated, so a click on an action that needs administrator rights asks
//! for them by default (one UAC prompt, `runas`) and then continues on its
//! own — instead of starting a hidden unelevated console helper and hoping
//! its nested prompt surfaces. The signed-in user's SID rides along
//! (`--sid`, understood by debloat.exe and purge.exe) so per-user items and
//! journals still name that user when UAC is answered with another
//! administrator account. Only our own installed exes with fixed arguments.
//! The debloat/purge actions also pass `--result-file` (the child already
//! honours it inside its own per-user folder): the per-item lines it prints
//! come back here instead of dying in the hidden console, so a failure can
//! name the item and the reason. The file is unique per run, created empty
//! before the launch (no stale result can pose as this run's), read after
//! the wait and deleted; a leftover from a timed-out child is never reused.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Outcome {
    /// The helper ran; its exit code.
    Done(u32),
    /// The user said no at the UAC prompt: nothing was run.
    Cancelled,
    /// Windows refused to start it; the Win32/io error code says why
    /// (5 refused, 2/3 not found, 225/226 antivirus…).
    LaunchFailed(u32),
    /// The wait ran out: an elevated child may still be running (it cannot
    /// be killed from here), a direct one was stopped; either way the
    /// result is not known and must not be reported as done or refused.
    TimedOut,
}

/// One run with its result-file lines (empty when the helper has none).
pub(crate) struct Report {
    pub(crate) outcome: Outcome,
    pub(crate) lines: Vec<String>,
}

/// Why a launch was refused, for wording that separates the causes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum LaunchKind { Refused, Missing, Blocked, Other }
pub(crate) fn launch_kind(code: u32) -> LaunchKind {
    match code {
        5 | 740 => LaunchKind::Refused, // ERROR_ACCESS_DENIED / ERROR_ELEVATION_REQUIRED
        2 | 3 => LaunchKind::Missing,   // ERROR_FILE_NOT_FOUND / ERROR_PATH_NOT_FOUND
        225 | 226 => LaunchKind::Blocked, // ERROR_VIRUS_INFECTED / ERROR_VIRUS_DELETED
        _ => LaunchKind::Other,
    }
}

/// This process's user SID, for the elevated helper's `--sid`.
fn current_sid() -> Option<String> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree},
        Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut len = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
        let mut buf = vec![0u8; len as usize];
        let ok = len > 0
            && GetTokenInformation(token, TokenUser, buf.as_mut_ptr() as *mut _, len, &mut len) != 0;
        CloseHandle(token);
        if !ok {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut text: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 || text.is_null() {
            return None;
        }
        let n = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text as *mut _);
        winrust_common::reg::valid_sid(&sid).then_some(sid)
    }
}

/// Fixed arguments plus `--sid <sid>` and `--result-file <path>`, quoted
/// for `CommandLineToArgvW`.
fn args_string(args: &[&str], sid: Option<&str>, result: Option<&std::path::Path>) -> String {
    let mut all: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    if let Some(sid) = sid {
        all.push("--sid".into());
        all.push(sid.into());
    }
    if let Some(result) = result {
        all.push("--result-file".into());
        all.push(result.display().to_string());
    }
    all.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" ")
}

/// The result file for one debloat/purge run: inside that component's own
/// per-user folder (the only place the child honours), unique to this run
/// and created empty up front — `create_new` also refuses a planted link,
/// so nothing stale or foreign can be read back as this run's output.
fn prepare_result(component: &str) -> Result<std::path::PathBuf, u32> {
    let dir = winrust_common::install::local_data_dir()
        .map(|d| d.join(component))
        .ok_or(3u32)?; // ERROR_PATH_NOT_FOUND: no per-user folder to write in
    std::fs::create_dir_all(&dir).map_err(|e| e.raw_os_error().unwrap_or(5) as u32)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = dir.join(format!("result-{}-{stamp}.txt", std::process::id()));
    std::fs::OpenOptions::new().write(true).create_new(true).open(&path)
        .map_err(|e| e.raw_os_error().unwrap_or(5) as u32)?;
    Ok(path)
}

/// The child's printed lines, bounded: a runaway helper must not flood the
/// bottom bar. Lossy UTF-8, blank lines dropped, each line capped.
fn read_result(path: &std::path::Path) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    String::from_utf8_lossy(&bytes[..bytes.len().min(256 * 1024)])
        .lines()
        .map(|l| l.trim().chars().take(300).collect::<String>())
        .filter(|l| !l.is_empty())
        .take(400)
        .collect()
}

/// One argument as `CommandLineToArgvW` reads it back: quoted when it is
/// empty or holds a space or a quote, backslashes doubled before a quote
/// or the closing quote (a `Path` value ending in `\` stays one argument).
fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '"', '\t']) {
        return a.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in a.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                slashes = 0;
                out.push(c);
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

/// Runs `exe` elevated through one UAC prompt and waits for its exit code.
fn run_elevated(exe: &std::path::Path, args: &[&str], result: Option<&std::path::Path>) -> Outcome {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
    };
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params = wide(&args_string(args, current_sid().as_deref(), result));
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = params.as_ptr();
    sei.nShow = SW_HIDE;
    if unsafe { ShellExecuteExW(&mut sei) } == 0 || sei.hProcess.is_null() {
        let err = unsafe { GetLastError() };
        return if err == ERROR_CANCELLED { Outcome::Cancelled } else { Outcome::LaunchFailed(err) };
    }
    let mut code = 1u32;
    let (waited, read) = unsafe {
        // an action may take minutes; ten is the hang line. On timeout the
        // elevated child is left running (we cannot kill it) and this says so.
        let waited = WaitForSingleObject(sei.hProcess, 600_000);
        let read = if waited == WAIT_OBJECT_0 { GetExitCodeProcess(sei.hProcess, &mut code) } else { 0 };
        CloseHandle(sei.hProcess);
        (waited, read)
    };
    if waited == WAIT_TIMEOUT {
        Outcome::TimedOut
    } else if read != 0 {
        Outcome::Done(code)
    } else {
        Outcome::LaunchFailed(unsafe { GetLastError() })
    }
}

/// One action: elevated by default on click; already admin, it runs
/// directly with null stdio (never this GUI process's handles).
pub(crate) fn execute(exe: &std::path::Path, args: &[&str], admin: bool) -> Outcome {
    execute_report(exe, args, admin, None).outcome
}

/// The same, with the child's per-item output brought back through a result
/// file in `component`'s per-user folder (`debloat` / `purge` — the only
/// helpers that honour `--result-file`). The file is read whatever the
/// outcome (a timed-out child's lines so far still name what it did) and
/// deleted after; if it cannot be created the action is not started at
/// all, rather than run with its result swallowed again.
pub(crate) fn execute_report(exe: &std::path::Path, args: &[&str], admin: bool, component: Option<&str>) -> Report {
    let result = match component {
        Some(component) => match prepare_result(component) {
            Ok(path) => Some(path),
            Err(code) => return Report { outcome: Outcome::LaunchFailed(code), lines: vec![] },
        },
        None => None,
    };
    let outcome = if !admin {
        run_elevated(exe, args, result.as_deref())
    } else {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new(exe);
        cmd.args(args);
        if result.is_some() {
            // the same naming the elevated path passes, so per-user items
            // and the result file still belong to this account
            if let Some(sid) = current_sid() {
                cmd.args(["--sid", &sid]);
            }
            cmd.arg("--result-file").arg(result.as_deref().unwrap());
        }
        match winrust_common::run::status(
            cmd.stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(0x0800_0000), // CREATE_NO_WINDOW
            std::time::Duration::from_secs(600),
        ) {
            Ok(status) => Outcome::Done(status.code().unwrap_or(1) as u32),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => Outcome::TimedOut,
            Err(e) => Outcome::LaunchFailed(e.raw_os_error().unwrap_or(5) as u32),
        }
    };
    let lines = result.as_deref().map(read_result).unwrap_or_default();
    if let Some(path) = &result {
        let _ = std::fs::remove_file(path); // a timed-out child may still hold it; the name is never reused
    }
    Report { outcome, lines }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sid_rides_along_and_args_stay_fixed() {
        assert_eq!(args_string(&["--apply", "background"], Some("S-1-5-21-1-2-3-1001"), None), "--apply background --sid S-1-5-21-1-2-3-1001");
        assert_eq!(args_string(&["--apply"], None, None), "--apply");
        assert_eq!(args_string(&["a b"], None, None), "\"a b\"");
        assert_eq!(args_string(&["env", "Path", ""], None, None), "env Path \"\"");
        assert_eq!(args_string(&[r"C:\Program Files\app\"], None, None), r#""C:\Program Files\app\\""#);
        // the result file rides along last, quoted when the profile path has spaces
        let result = std::path::Path::new(r"C:\Users\A B\AppData\Local\WinRust\debloat\result-1-2.txt");
        assert_eq!(
            args_string(&["--undo", "promo"], Some("S-1-5-21-1"), Some(result)),
            "--undo promo --sid S-1-5-21-1 --result-file \"C:\\Users\\A B\\AppData\\Local\\WinRust\\debloat\\result-1-2.txt\""
        );
    }

    #[test]
    fn launch_refusals_are_classified_by_cause() {
        assert_eq!(launch_kind(5), LaunchKind::Refused);
        assert_eq!(launch_kind(740), LaunchKind::Refused);
        assert_eq!(launch_kind(2), LaunchKind::Missing);
        assert_eq!(launch_kind(3), LaunchKind::Missing);
        assert_eq!(launch_kind(225), LaunchKind::Blocked);
        assert_eq!(launch_kind(226), LaunchKind::Blocked);
        assert_eq!(launch_kind(1223), LaunchKind::Other, "cancel is its own outcome, never a launch failure");
        assert_eq!(launch_kind(1), LaunchKind::Other);
    }

    #[test]
    fn result_lines_are_bounded_and_blank_free() {
        let path = std::env::temp_dir().join(format!("winrust-result-test-{}.txt", std::process::id()));
        std::fs::write(&path, "done  a\n\n  FAILED  b  \n").unwrap();
        assert_eq!(read_result(&path), ["done  a", "FAILED  b"]);
        let _ = std::fs::remove_file(&path);
        assert!(read_result(&path).is_empty(), "a missing result file reads as no lines, not as success");
    }
}
