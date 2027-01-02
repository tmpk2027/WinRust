//! Who holds a file, from the Restart Manager: a real query, not a guess
//! from open handles. A folder is read through its files (bounded, junctions
//! not followed), because Restart Manager takes files only.
use super::{Kind, Owner, endable};
use std::{
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    ptr::null_mut,
    time::{Duration, Instant},
};
use winapi::{
    shared::{minwindef::FILETIME, winerror::{ERROR_MORE_DATA, ERROR_SUCCESS}},
    um::{
        handleapi::CloseHandle,
        processthreadsapi::{GetProcessTimes, IsProcessCritical, OpenProcess, ProcessIdToSessionId, TerminateProcess},
        restartmanager::*,
        synchapi::WaitForSingleObject,
        winbase::QueryFullProcessImageNameW,
        winnt::{HANDLE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, SYNCHRONIZE},
    },
};

const MAX_FILES: usize = 512;
const WAIT_MS: u32 = 3000;

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(buf.split(|&c| c == 0).next().unwrap_or_default())
}

fn born(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

/// The files of one dropped path: itself, or a folder's files up to a bound.
fn resources(path: &Path, files: &mut Vec<Vec<u16>>, deadline: Instant) {
    if files.len() >= MAX_FILES || Instant::now() >= deadline {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else { return };
    if meta.file_attributes() & 0x400 != 0 {
        return; // a junction or symlink: its target is another question
    }
    if meta.is_dir() {
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                resources(&entry.path(), files, deadline);
            }
        }
    } else {
        files.push(wide(path.as_os_str()));
    }
}

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { RmEndSession(self.0) };
    }
}

fn exe_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn critical(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return true; // cannot ask: treat as protected, never as safe
        }
        let mut flag = 0;
        let ok = IsProcessCritical(h, &mut flag) != 0;
        CloseHandle(h);
        !ok || flag != 0
    }
}

fn own_session() -> u32 {
    let mut session = u32::MAX;
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    session
}

fn kind_of(app_type: RM_APP_TYPE) -> Kind {
    // RM_APP_TYPE is a plain integer in winapi, so compare, not pattern-match
    if app_type == RmMainWindow || app_type == RmOtherWindow {
        Kind::App
    } else if app_type == RmService {
        Kind::Service
    } else if app_type == RmExplorer {
        Kind::Explorer
    } else if app_type == RmConsole {
        Kind::Console
    } else if app_type == RmCritical {
        Kind::Critical
    } else {
        Kind::Unknown
    }
}

fn owner(info: &RM_PROCESS_INFO, session: u32) -> Owner {
    let pid = info.Process.dwProcessId;
    let path = exe_path(pid);
    let exe_name = path.as_deref().and_then(|p| p.rsplit(['\\', '/']).next()).unwrap_or_default().to_string();
    let mut name = text(&info.strAppName);
    if name.is_empty() {
        name = if exe_name.is_empty() { format!("PID {pid}") } else { exe_name.clone() };
    }
    let svc = text(&info.strServiceShortName);
    if !svc.is_empty() && !name.contains(&svc) {
        name = format!("{name} ({svc})");
    }
    let kind = kind_of(info.ApplicationType);
    let same_session = info.TSSessionId == session;
    let can_end = endable(pid, std::process::id(), &exe_name, kind, critical(pid), same_session);
    Owner { name, pid, born: born(info.Process.ProcessStartTime), path, kind, can_end }
}

/// The holders of one path. `Err` is the Win32 error of the query itself, so
/// "nobody holds it" is never confused with "the query failed".
fn query(path: &Path, deadline: Instant) -> Result<Vec<Owner>, u32> {
    let mut files = Vec::new();
    resources(path, &mut files, deadline);
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let names: Vec<*const u16> = files.iter().map(|f| f.as_ptr()).collect();
    unsafe {
        let mut key = [0u16; CCH_RM_SESSION_KEY + 1];
        let mut handle = 0u32;
        let err = RmStartSession(&mut handle, 0, key.as_mut_ptr());
        if err != ERROR_SUCCESS {
            return Err(err);
        }
        let _session = Session(handle);
        let err = RmRegisterResources(handle, names.len() as u32, names.as_ptr() as *mut _, 0, null_mut(), 0, null_mut());
        if err != ERROR_SUCCESS {
            return Err(err);
        }
        let mut infos: Vec<RM_PROCESS_INFO> = vec![std::mem::zeroed(); 8];
        loop {
            let (mut needed, mut count, mut reasons) = (0u32, infos.len() as u32, 0u32);
            match RmGetList(handle, &mut needed, &mut count, infos.as_mut_ptr(), &mut reasons) {
                ERROR_MORE_DATA if needed as usize > infos.len() => {
                    infos.resize(needed as usize, std::mem::zeroed());
                }
                ERROR_SUCCESS => {
                    infos.truncate(count as usize);
                    let session = own_session();
                    let mut out: Vec<Owner> = infos.iter().map(|i| owner(i, session)).collect();
                    out.sort_by_key(|o| o.pid);
                    out.dedup_by_key(|o| (o.pid, o.born));
                    return Ok(out);
                }
                err => return Err(err),
            }
            if Instant::now() >= deadline {
                return Err(1460); // ERROR_TIMEOUT: the panel says the query failed, not "free"
            }
        }
    }
}

/// The holders of every dropped path, merged: one row per process.
pub fn query_many(paths: &[PathBuf]) -> Result<Vec<Owner>, u32> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let (mut out, mut first_err) = (Vec::new(), None);
    for path in paths {
        match query(path, deadline) {
            Ok(owners) => out.extend(owners),
            Err(e) => first_err = first_err.or(Some(e)),
        }
    }
    out.sort_by_key(|o| o.pid);
    out.dedup_by_key(|o| (o.pid, o.born));
    if out.is_empty() {
        if let Some(e) = first_err {
            return Err(e);
        }
    }
    Ok(out)
}

/// Ends one holder the user confirmed. The identity is re-read through the
/// very handle that terminates: same PID, same creation time, still not
/// critical, still endable — a process that exited and whose PID was reused
/// is left alone. Ok when it is gone afterwards; Err is the Win32 code.
pub fn end_owner(owner: &Owner) -> Result<(), u32> {
    if !owner.can_end || owner.born == 0 {
        return Err(5);
    }
    unsafe {
        winrust_common::mem::enable_privilege("SeDebugPrivilege");
        let h: HANDLE = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, owner.pid);
        if h.is_null() {
            return Err(winapi::um::errhandlingapi::GetLastError());
        }
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut created, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
        let same = GetProcessTimes(h, &mut created, &mut exit, &mut kernel, &mut user) != 0 && born(created) == owner.born;
        let mut flag = 0;
        let safe = IsProcessCritical(h, &mut flag) != 0 && flag == 0;
        let exe_name = owner.path.as_deref().and_then(|p| p.rsplit(['\\', '/']).next()).unwrap_or_default();
        let allowed = same && safe && endable(owner.pid, std::process::id(), exe_name, owner.kind, false, true);
        let result = if !allowed {
            Err(87) // gone or PID reused: not the holder that was picked
        } else if TerminateProcess(h, 1) == 0 {
            if WaitForSingleObject(h, 0) == 0 { Ok(()) } else { Err(winapi::um::errhandlingapi::GetLastError()) }
        } else if WaitForSingleObject(h, WAIT_MS) == 0 {
            Ok(())
        } else {
            Err(1460)
        };
        CloseHandle(h);
        result
    }
}
