//! A child process with a deadline, in a job object: on timeout the
//! whole tree is terminated, not just the direct child (a hung
//! debloat/schtasks must not hold the window or leak grandchildren).

use std::process::{Child, Command, Stdio};

pub struct Output {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Runs `cmd` capturing output; None when it could not start or did
/// not finish within `secs` (its job is terminated then).
pub fn run_output_timeout(cmd: &mut Command, secs: u64) -> Option<Output> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let job = assign_job(&child);
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();
    let read = |pipe: Option<std::process::ChildStdout>| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = vec![];
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            buf
        })
    };
    let read_err = |pipe: Option<std::process::ChildStderr>| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = vec![];
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            buf
        })
    };
    let (out_t, err_t) = (read(out_pipe), read_err(err_pipe));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => break None,
        }
    };
    let Some(status) = status else {
        terminate(job, &mut child);
        let _ = child.wait();
        return None;
    };
    close_job(job);
    Some(Output { success: status.success(), stdout: out_t.join().unwrap_or_default(), stderr: err_t.join().unwrap_or_default() })
}

type Job = isize;

fn assign_job(child: &Child) -> Job {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::*;
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return 0;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const core::ffi::c_void, size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
        if AssignProcessToJobObject(job, child.as_raw_handle() as _) == 0 {
            windows_sys::Win32::Foundation::CloseHandle(job);
            return 0;
        }
        job as Job
    }
}

fn terminate(job: Job, child: &mut Child) {
    if job != 0 {
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(job as _, 1);
            windows_sys::Win32::Foundation::CloseHandle(job as _);
        }
    } else {
        let _ = child.kill();
    }
}

fn close_job(job: Job) {
    if job != 0 {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(job as _) };
    }
}
