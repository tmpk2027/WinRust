//! One UAC prompt at a time, waited for (see `run_elevated_wait`).
use winapi::um::{errhandlingapi::GetLastError, handleapi::CloseHandle};
use super::{launch::quote_args, wide};

/// One UAC prompt at a time, process-wide: the single authority every
/// "ask once and retry" path goes through, so two actions (or a double
/// click) cannot stack prompts or relaunch each other.
static ELEVATING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub enum Elevate {
    /// The elevated helper ran; its exit code.
    Done(u32),
    /// The user said no: nothing was run, and it is not asked again
    /// inside this action.
    Cancelled,
    /// Windows refused, or a prompt is already open.
    Failed,
}

/// Runs this exe elevated with fixed `args` (the `--winrust-admin`
/// allowlist in main), waits, and reports its exit code. Never through
/// the scheduled task: that chain is what once relaunched unelevated
/// copies in a loop and ate the CPU.
pub fn run_elevated_wait(args: &[String]) -> Elevate {
    use std::sync::atomic::Ordering;
    use winapi::um::{processthreadsapi::GetExitCodeProcess, shellapi::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW}, synchapi::WaitForSingleObject, winbase::INFINITE};
    if ELEVATING.swap(true, Ordering::SeqCst) {
        return Elevate::Failed;
    }
    let done = (|| {
        let exe = std::env::current_exe().ok()?;
        let (verb, file, params) = (wide("runas"), wide(&exe.to_string_lossy()), wide(&quote_args(args)));
        unsafe {
            let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
            i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            i.fMask = SEE_MASK_NOCLOSEPROCESS;
            i.lpVerb = verb.as_ptr();
            i.lpFile = file.as_ptr();
            i.lpParameters = params.as_ptr();
            i.nShow = 0; // SW_HIDE: the helper has no window
            if ShellExecuteExW(&mut i) == 0 || i.hProcess.is_null() {
                return Some(if GetLastError() == 1223 { Elevate::Cancelled } else { Elevate::Failed }); // ERROR_CANCELLED
            }
            WaitForSingleObject(i.hProcess, INFINITE);
            let mut code = 1u32;
            let read = GetExitCodeProcess(i.hProcess, &mut code);
            CloseHandle(i.hProcess);
            Some(if read != 0 { Elevate::Done(code) } else { Elevate::Failed })
        }
    })();
    ELEVATING.store(false, Ordering::SeqCst);
    done.unwrap_or(Elevate::Failed)
}

