//! Running an adapter action through one UAC prompt (`--net` helper) and
//! waiting for its verdict, part by part, with Windows' own words carried
//! back in this run's result file.

use super::verify::{Part, from_exit_code};
use super::{Action, encode_cli};

/// True when this process runs with an elevated administrator token (the bar starts settings elevated,
/// so often no prompt is needed at all).
pub(crate) fn is_admin() -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut tok: windows_sys::Win32::Foundation::HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return false;
        }
        let (mut elev, mut len) = (TOKEN_ELEVATION { TokenIsElevated: 0 }, 0u32);
        let ok = GetTokenInformation(tok, TokenElevation, &mut elev as *mut _ as *mut std::ffi::c_void, size_of::<TOKEN_ELEVATION>() as u32, &mut len) != 0;
        CloseHandle(tok);
        ok && elev.TokenIsElevated != 0
    }
}

/// How an action ended, with its reason kept: never a bare "cancelled" for a helper that never
/// started or a wait that timed out. The wait is bounded (the UAC prompt itself is the user's).
pub(crate) enum Elev {
    Done,              // done and read back as asked
    Cancelled,         // the user declined the UAC prompt
    LaunchFailed(u32), // the elevated helper never started (the Windows error)
    TimedOut,          // the helper outlived the wait; it may still be running
    Failed(Vec<Part>, Vec<Part>, Option<String>), // ran: parts that did not take, parts in effect, Windows' own words
}
const ELEVATED_WAIT_MS: u32 = 120_000;

/// Runs `rust-settings.exe --net ...` elevated through one UAC prompt and waits for it, bounded.
pub(crate) fn elevated(act: &Action) -> Elev {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
    };
    let Ok(me) = std::env::current_exe() else { return Elev::LaunchFailed(2) }; // ERROR_FILE_NOT_FOUND-ish: no exe to elevate, not a cancellation
    // this run's own result file for netsh's words (unique, created empty:
    // no stale detail can pose as this run's); without one, still run
    let result = winrust_common::install::local_data_dir().and_then(|d| {
        let dir = d.join("net");
        std::fs::create_dir_all(&dir).ok()?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let path = dir.join(format!("result-{}-{stamp}.txt", std::process::id()));
        std::fs::OpenOptions::new().write(true).create_new(true).open(&path).ok().map(|_| path)
    });
    let mut cli = encode_cli(act);
    if let Some(path) = &result {
        cli.push("--result-file".into());
        cli.push(path.display().to_string());
    }
    let args = cli.iter().map(|a| quote_win_arg(a)).collect::<Vec<_>>().join(" ");
    let (verb, exe, params) = (crate::sys::wide("runas"), crate::sys::wide(&me.to_string_lossy()), crate::sys::wide(&args));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    (info.lpVerb, info.lpFile, info.lpParameters) = (verb.as_ptr(), exe.as_ptr(), params.as_ptr());
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            let error = GetLastError();
            return if error == ERROR_CANCELLED { Elev::Cancelled } else { Elev::LaunchFailed(error) };
        }
        if info.hProcess.is_null() {
            return Elev::LaunchFailed(0);
        }
        if WaitForSingleObject(info.hProcess, ELEVATED_WAIT_MS) != WAIT_OBJECT_0 {
            CloseHandle(info.hProcess); // the helper keeps running; killing it mid-netsh could leave half a setup
            return Elev::TimedOut;
        }
        let mut code = 1u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        let said = result.as_deref().and_then(|f| std::fs::read_to_string(f).ok()).filter(|s| !s.trim().is_empty());
        if let Some(f) = &result {
            let _ = std::fs::remove_file(f);
        }
        match code {
            0 => Elev::Done,
            code => match from_exit_code(code) {
                Some((bad, applied)) => Elev::Failed(bad, applied, said),
                None => Elev::Failed(vec![Part::Action], vec![], said),
            },
        }
    }
}

/// Quotes one argument for Windows `CommandLineToArgvW` (escapes backslashes before quotes and the end).
pub(crate) fn quote_win_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| matches!(c, ' ' | '\t' | '"' | '\n' | '\r')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut bs = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => bs += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', bs * 2 + 1));
                out.push('"');
                bs = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', bs));
                out.push(ch);
                bs = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', bs * 2));
    out.push('"');
    out
}

