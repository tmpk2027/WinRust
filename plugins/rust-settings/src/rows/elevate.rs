//! Click-to-elevate for the optimization actions: Settings itself stays
//! unelevated, so a click on an action that needs administrator rights asks
//! for them by default (one UAC prompt, `runas`) and then continues on its
//! own — instead of starting a hidden unelevated console helper and hoping
//! its nested prompt surfaces. The signed-in user's SID rides along
//! (`--sid`, understood by debloat.exe and purge.exe) so per-user items and
//! journals still name that user when UAC is answered with another
//! administrator account. Only our own installed exes with fixed arguments.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Outcome {
    /// The elevated helper ran; its exit code.
    Done(u32),
    /// The user said no at the UAC prompt: nothing was run.
    Cancelled,
    /// Windows refused to start it (antivirus, policy, missing exe…).
    Failed,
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

/// Fixed arguments plus `--sid <sid>`, quoted for `CommandLineToArgvW`.
fn args_string(args: &[&str], sid: Option<&str>) -> String {
    let mut all: Vec<&str> = args.to_vec();
    if let Some(sid) = sid {
        all.push("--sid");
        all.push(sid);
    }
    all.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" ")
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
pub(crate) fn run_elevated(exe: &std::path::Path, args: &[&str]) -> Outcome {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
    };
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params = wide(&args_string(args, current_sid().as_deref()));
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = params.as_ptr();
    sei.nShow = SW_HIDE;
    if unsafe { ShellExecuteExW(&mut sei) } == 0 || sei.hProcess.is_null() {
        let err = unsafe { GetLastError() };
        return if err == ERROR_CANCELLED { Outcome::Cancelled } else { Outcome::Failed };
    }
    let mut code = 1u32;
    let read = unsafe {
        // an optimization action may take minutes; ten is the hang line. On timeout
        // the elevated child is left running (we cannot kill it) and this says failed.
        let waited = WaitForSingleObject(sei.hProcess, 600_000);
        let read = if waited == WAIT_OBJECT_0 { GetExitCodeProcess(sei.hProcess, &mut code) } else { 0 };
        CloseHandle(sei.hProcess);
        read
    };
    if read != 0 { Outcome::Done(code) } else { Outcome::Failed }
}

/// One optimization action: elevated by default on click; already admin,
/// it runs directly with null stdio (never this GUI process's handles).
pub(crate) fn execute(exe: &std::path::Path, args: &[&str], admin: bool) -> Outcome {
    if !admin {
        return run_elevated(exe, args);
    }
    use std::os::windows::process::CommandExt;
    let done = winrust_common::run::status(
        std::process::Command::new(exe)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x0800_0000), // CREATE_NO_WINDOW
        std::time::Duration::from_secs(600),
    )
    .is_ok_and(|s| s.success());
    if done { Outcome::Done(0) } else { Outcome::Failed }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sid_rides_along_and_args_stay_fixed() {
        assert_eq!(args_string(&["--apply", "background"], Some("S-1-5-21-1-2-3-1001")), "--apply background --sid S-1-5-21-1-2-3-1001");
        assert_eq!(args_string(&["--apply"], None), "--apply");
        assert_eq!(args_string(&["a b"], None), "\"a b\"");
        assert_eq!(args_string(&["env", "Path", ""], None), "env Path \"\"");
        assert_eq!(args_string(&[r"C:\Program Files\app\"], None), r#""C:\Program Files\app\\""#);
    }
}
