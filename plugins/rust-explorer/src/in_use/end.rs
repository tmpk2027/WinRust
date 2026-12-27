//! Ending one owner process from "Who is using this file" (file_lock), after the user confirmed.
//! The list on screen can be stale, so nothing is ended on its word alone: Restart Manager is
//! asked again and must still name the same process (pid + creation time) as an ordinary
//! same-user, same-session, non-critical, non-elevated app. Services, the shell, console and
//! critical processes never get `can_end` (owners.rs), and neither does this program itself.
use super::owners::{ordinary, query, Owner};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::Threading::{
        GetProcessId, GetProcessTimes, OpenProcess, TerminateProcess, WaitForSingleObject,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    },
};

fn may_end(can_end: bool, pid: u32, me: u32) -> bool { can_end && pid != 0 && pid != me }

impl Owner {
    /// True when the process was ended. False leaves it running: it no longer uses the file,
    /// it changed identity, or it is not an ordinary app of this user any more.
    pub(crate) fn end_process(&self, path: &Path) -> bool {
        if !may_end(self.can_end, self.id.pid, std::process::id()) { return false; }
        // Still holding this file, still the same process, still endable?
        let fresh = query(path, Instant::now() + Duration::from_millis(2500));
        if !fresh.iter().any(|o| o.id == self.id && o.can_end) { return false; }
        unsafe {
            let access = PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
            let h = OpenProcess(access, 0, self.id.pid);
            if h.is_null() { return false; }
            let handle = OwnedHandle::from_raw_handle(h);
            let (mut created, mut exit, mut kernel, mut user) =
                (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
            if GetProcessId(h) != self.id.pid
                || GetProcessTimes(h, &mut created, &mut exit, &mut kernel, &mut user) == 0
            {
                return false;
            }
            let born = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
            // The very handle that would end it must be the same ordinary process, of this
            // account and session (user_process), alive a moment ago.
            if born == 0 || born != self.id.born || !ordinary(&handle) || self.id.user_process().is_none() {
                return false;
            }
            if TerminateProcess(handle.as_raw_handle(), 1) == 0 { return false; }
            WaitForSingleObject(handle.as_raw_handle(), 3000); // best effort: the end already happened
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_endable_other_process_may_be_ended() {
        assert!(may_end(true, 42, 7));
        assert!(!may_end(false, 42, 7)); // service / shell / critical / elevated / another user
        assert!(!may_end(true, 7, 7)); // ourselves
        assert!(!may_end(true, 0, 7));
    }
}
