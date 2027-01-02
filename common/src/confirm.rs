//! One rule for destructive second clicks and for "needs administrator"
//! failures, shared by rust-settings and rtaskmgr so the two cannot drift.
//!
//! Arming: a first click arms ONE identity (never a display label: two
//! programs can share a name, and a list can change under a label), the
//! second click on that same identity within [`ARM_MS`] confirms, any
//! other identity replaces the armed one, and an expired arm starts over.
//! Callers clear the arm when the selection or page changes.
//!
//! Failures: a Win32 error is classified once. Access denied while
//! unelevated may ask UAC once and retry the original action; access
//! denied while already elevated is a protected/system target and must
//! be said as such, never as "needs administrator rights" again.

/// How long a second click still confirms (10-15 s by design).
pub const ARM_MS: u64 = 12_000;

/// A destructive action waiting for its confirming second click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Armed {
    pub key: String,
    pub at_ms: u64,
}

impl Armed {
    pub fn new(key: &str, now_ms: u64) -> Self {
        Self { key: key.to_string(), at_ms: now_ms }
    }

    /// Still armed for exactly this identity at `now_ms`.
    pub fn is_for(&self, key: &str, now_ms: u64) -> bool {
        self.key == key && now_ms.saturating_sub(self.at_ms) <= ARM_MS
    }
}

/// Arms `key`, or confirms it when it was already armed and unexpired.
/// Returns true only for the confirming click; the arm is then cleared.
/// Another key (or the same key after expiry) arms afresh and returns
/// false, so arming row A can never confirm row B.
pub fn arm(armed: &mut Option<Armed>, key: &str, now_ms: u64) -> bool {
    let again = armed.as_ref().is_some_and(|a| a.is_for(key, now_ms));
    *armed = if again { None } else { Some(Armed::new(key, now_ms)) };
    again
}

/// Milliseconds on a monotonic clock, for [`arm`] callers.
pub fn now_ms() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// An unambiguous identity from its parts: length-prefixed, so
/// ("ab", "c") and ("a", "bc") are different identities and a part
/// holding the separator cannot forge another identity.
pub fn key(kind: &str, parts: &[&str]) -> String {
    let mut out = String::from(kind);
    for part in parts {
        out.push('|');
        out.push_str(&part.len().to_string());
        out.push(':');
        out.push_str(part);
    }
    out
}

/// Why an action on a process, service or task did not happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    /// Already gone (no such PID, service or task): counts as done.
    Gone,
    /// Refused for rights while unelevated: one UAC prompt, then retry.
    NeedAdmin,
    /// Refused even with administrator rights: a protected (PPL),
    /// critical or other-account system target Windows will not let go.
    Protected,
    /// Anything else, with its Win32 code said out loud.
    Other(u32),
}

/// Classifies a Win32 error from ending a process, stopping a service
/// or ending/disabling a task. `is_admin` is whether this process
/// already holds administrator rights.
pub fn classify(err: u32, is_admin: bool) -> Fail {
    match err {
        // ERROR_INVALID_PARAMETER (no such PID), ERROR_NOT_FOUND,
        // ERROR_SERVICE_DOES_NOT_EXIST, ERROR_NOT_READY is not here:
        // a busy target is Other, never silently "gone".
        87 | 2 | 1060 => Fail::Gone,
        // ERROR_ACCESS_DENIED, ERROR_ELEVATION_REQUIRED,
        // ERROR_PRIVILEGE_NOT_HELD
        5 | 740 | 1314 if !is_admin => Fail::NeedAdmin,
        5 | 740 | 1314 => Fail::Protected,
        other => Fail::Other(other),
    }
}

/// Whether this failure may ask for administrator rights now: only a
/// rights refusal, only while unelevated, and only once per action —
/// a cancelled prompt is not asked again inside the same action, and
/// an already-elevated process never prompts at all.
pub fn may_elevate(fail: Fail, is_admin: bool, already_asked: bool) -> bool {
    fail == Fail::NeedAdmin && !is_admin && !already_asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_identity_confirms_within_the_window() {
        let mut armed = None;
        assert!(!arm(&mut armed, "uninstall|a", 1_000));
        assert!(!arm(&mut armed, "uninstall|b", 2_000), "arming A must not confirm B, even with the same display name");
        assert!(arm(&mut armed, "uninstall|b", 3_000));
        assert_eq!(armed, None);
        assert!(!arm(&mut armed, "uninstall|b", 4_000), "it starts over");
    }

    #[test]
    fn an_expired_arm_starts_over_instead_of_confirming() {
        let mut armed = None;
        assert!(!arm(&mut armed, "service|Spooler", 0));
        assert!(armed.as_ref().unwrap().is_for("service|Spooler", ARM_MS));
        assert!(!armed.as_ref().unwrap().is_for("service|Spooler", ARM_MS + 1));
        assert!(!arm(&mut armed, "service|Spooler", ARM_MS + 1), "stale arm re-arms, never confirms");
        assert!(arm(&mut armed, "service|Spooler", ARM_MS + 2));
    }

    #[test]
    fn identities_cannot_be_forged_by_separators() {
        assert_ne!(key("uninstall", &["ab", "c"]), key("uninstall", &["a", "bc"]));
        assert_ne!(key("uninstall", &[r"HKLM\...\A|1:x", "cmd"]), key("uninstall", &[r"HKLM\...\A", "x|cmd"]));
        assert_eq!(key("service", &["Spooler"]), key("service", &["Spooler"]));
        assert_ne!(key("service", &["Spooler"]), key("task", &["Spooler"]));
    }

    #[test]
    fn denied_means_ask_once_unelevated_and_protected_when_elevated() {
        assert_eq!(classify(5, false), Fail::NeedAdmin);
        assert_eq!(classify(740, false), Fail::NeedAdmin);
        assert_eq!(classify(5, true), Fail::Protected, "already admin: never say 'needs administrator' again");
        assert_eq!(classify(1314, true), Fail::Protected);
        assert_eq!(classify(87, false), Fail::Gone);
        assert_eq!(classify(1060, true), Fail::Gone);
        assert_eq!(classify(1460, false), Fail::Other(1460));
        assert!(may_elevate(Fail::NeedAdmin, false, false));
        assert!(!may_elevate(Fail::NeedAdmin, false, true), "one prompt per action");
        assert!(!may_elevate(Fail::NeedAdmin, true, false));
        assert!(!may_elevate(Fail::Protected, false, false));
        assert!(!may_elevate(Fail::Gone, false, false));
    }
}
