//! Locating a process two ways (the idea is PixelR's; the code is ours):
//! who holds a file (Restart Manager, `owners`) and which process owns the
//! window under a dragged crosshair (`pick`). No state of the window here.
mod owners;
mod pick;

pub use owners::{end_owner, query_many};
pub use pick::{Frame, Target, target_at};

/// What Restart Manager says the holder is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    App,
    Service,
    Explorer,
    Console,
    Critical,
    Unknown,
}

/// One process holding the dropped file.
#[derive(Clone, Debug)]
pub struct Owner {
    pub name: String,
    pub pid: u32,
    /// Creation FILETIME from Restart Manager: with the PID it names one
    /// process, so a reused PID is never ended by mistake.
    pub born: u64,
    pub path: Option<String>,
    pub kind: Kind,
    /// May be ended from the panel (after the confirmation): an ordinary
    /// process of this session, not a system one.
    pub can_end: bool,
}

/// Processes whose end takes Windows down with them, by exe name.
const NEVER_END: [&str; 14] = [
    "system", "registry", "secure system", "memory compression", "smss.exe", "csrss.exe",
    "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "svchost.exe", "dwm.exe",
    "fontdrvhost.exe", "sihost.exe",
];

/// The protection rule in one place, pure so it is tested without Windows:
/// only an ordinary app/console/unknown process of this session, not marked
/// critical by Windows, not on the never-end list, and never ourselves.
pub fn endable(pid: u32, self_pid: u32, exe_name: &str, kind: Kind, critical: bool, same_session: bool) -> bool {
    pid > 4
        && pid != self_pid
        && same_session
        && !critical
        && matches!(kind, Kind::App | Kind::Console | Kind::Unknown)
        && !NEVER_END.contains(&exe_name.to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_apps_may_end_system_ones_may_not() {
        let me = 4242;
        assert!(endable(100, me, "notepad.exe", Kind::App, false, true));
        assert!(endable(100, me, "cmd.exe", Kind::Console, false, true));
        assert!(endable(100, me, "worker.exe", Kind::Unknown, false, true));
        // ourselves, the idle/system PIDs, another session, a critical flag
        assert!(!endable(me, me, "rtaskmgr.exe", Kind::App, false, true));
        assert!(!endable(4, me, "System", Kind::Unknown, false, true));
        assert!(!endable(0, me, "System Idle Process", Kind::Unknown, false, true));
        assert!(!endable(100, me, "notepad.exe", Kind::App, false, false));
        assert!(!endable(100, me, "notepad.exe", Kind::App, true, true));
        // services, the shell and critical processes are listed, never ended here
        for kind in [Kind::Service, Kind::Explorer, Kind::Critical] {
            assert!(!endable(100, me, "anything.exe", kind, false, true), "{kind:?}");
        }
        for name in ["CSRSS.EXE", "lsass.exe", "svchost.exe", "dwm.exe", "System"] {
            assert!(!endable(100, me, name, Kind::Unknown, false, true), "{name}");
        }
    }
}
