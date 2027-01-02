//! Pure three-state and read-back verdicts for the Security page.
//!
//! The rule of this module: unknown is never good. A probe that could not
//! answer (`None`) makes the verdict `Unknown` (grey, "status unknown"),
//! never `Good`; a write counts as applied only when reading the value
//! back shows exactly what was written, so a Tamper Protection or policy
//! rollback is reported instead of faked as success. The same
//! write-everything-then-read-everything-back shape the pause-updates
//! picker uses (`rows/pause_updates.rs`), applied to security writes.

use super::Badge;

/// A security state as far as it is actually known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tri {
    Good,
    Bad,
    Unknown,
}

impl Tri {
    pub(super) fn badge(self) -> Badge {
        match self {
            Tri::Good => Badge::Ok,
            Tri::Bad => Badge::Warn,
            Tri::Unknown => Badge::Unknown,
        }
    }
}

/// All of `states` must be known-on for `Good`: one known-off is `Bad`,
/// any unanswered probe (or no probe at all) is `Unknown`.
pub(super) fn tri_all(states: &[Option<bool>]) -> Tri {
    if states.contains(&Some(false)) {
        Tri::Bad
    } else if states.is_empty() || states.contains(&None) {
        Tri::Unknown
    } else {
        Tri::Good
    }
}

/// Windows Security Center health (0 = good, anything else = attention)
/// when it answered; otherwise the direct probe, unknown staying unknown.
pub(super) fn tri_health(health: Option<i32>, direct: Option<bool>) -> Tri {
    match health {
        Some(0) => Tri::Good,
        Some(_) => Tri::Bad,
        None => tri_all(&[direct]),
    }
}

/// Firewall: a profile known off, or the Security Center asking for
/// attention, is `Bad`; every profile known on is `Good` even when the
/// Security Center did not answer; anything less is `Unknown`.
pub(super) fn tri_firewall(health: Option<i32>, profiles: [Option<bool>; 3]) -> Tri {
    if health.is_some_and(|c| c != 0) || profiles.contains(&Some(false)) {
        Tri::Bad
    } else if profiles.iter().all(|p| *p == Some(true)) {
        Tri::Good
    } else {
        Tri::Unknown
    }
}

/// Device security: Memory integrity off (or waiting for its restart) is
/// `Bad`; it and Secure Boot both known on is `Good`; Secure Boot known
/// off is `Bad`; an unanswered probe is `Unknown`.
pub(super) fn tri_device(hvci: Option<bool>, needs_restart: bool, secure_boot: Option<bool>) -> Tri {
    if needs_restart || hvci == Some(false) || secure_boot == Some(false) {
        Tri::Bad
    } else {
        tri_all(&[hvci, secure_boot])
    }
}

/// How a security write ended, as far as reading it back can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WriteVerdict {
    /// Written and read back exactly as written.
    Applied,
    /// The write itself was refused.
    Refused,
    /// The write reported success but the value read back differs:
    /// Tamper Protection or policy put it back.
    RolledBack,
    /// SmartScreen's previous level could not be saved (and read back),
    /// so turning it off was aborted before anything changed.
    SaveFailed,
}

impl WriteVerdict {
    /// Exit code of the elevated `--sec` helper (2 is invalid arguments).
    pub(super) fn exit_code(self) -> i32 {
        match self {
            WriteVerdict::Applied => 0,
            WriteVerdict::Refused => 1,
            WriteVerdict::SaveFailed => 3,
            WriteVerdict::RolledBack => 4,
        }
    }
}

/// The verdict for one written value: applied only when the write
/// succeeded *and* the read-back is exactly the wanted value.
pub(super) fn write_verdict<T: PartialEq>(wrote: bool, want: &T, read_back: Option<T>) -> WriteVerdict {
    if !wrote {
        WriteVerdict::Refused
    } else if read_back.as_ref() == Some(want) {
        WriteVerdict::Applied
    } else {
        WriteVerdict::RolledBack
    }
}

/// SmartScreen levels Windows accepts for apps and files.
pub(super) fn valid_smartscreen_level(level: &str) -> bool {
    matches!(level, "Warn" | "RequireAdmin" | "Block")
}

/// A stored `SmartScreenEnabled` as a switch state: a missing value is
/// the Windows default (on, "Warn"), "Off" is off, a known level is on,
/// and anything else is unknown rather than guessed on.
pub(super) fn smartscreen_level_on(stored: Option<&str>) -> Option<bool> {
    match stored {
        None => Some(true),
        Some("Off") => Some(false),
        Some(level) if valid_smartscreen_level(level) => Some(true),
        Some(_) => None,
    }
}

/// The level turning SmartScreen back on restores: the saved one only
/// when it is a known level, otherwise the Windows default "Warn" —
/// never a stored "Off" or junk that would silently stay off.
pub(super) fn restore_level(saved: Option<&str>) -> &'static str {
    match saved {
        Some("RequireAdmin") => "RequireAdmin",
        Some("Block") => "Block",
        _ => "Warn",
    }
}

/// Whether `path` is in a Defender exclusion list as read back (Windows
/// paths compare case-insensitively; a trailing separator is the same
/// folder).
pub(super) fn exclusion_present(list: &[String], path: &str) -> bool {
    let norm = |p: &str| p.trim().trim_end_matches('\\').to_lowercase();
    let want = norm(path);
    list.iter().any(|p| norm(p) == want)
}

/// How a quarantine restore ended, from the MpCmdRun exit code and the
/// file's existence before and after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RestoreVerdict {
    /// MpCmdRun succeeded and the file appeared where none was.
    Restored,
    /// The file was already there: nothing proves a restore happened.
    AlreadyThere,
    /// A file is there now but MpCmdRun did not report success.
    Unverified,
    /// No file afterwards: cancelled, refused, or no longer quarantined.
    NotRestored,
}

pub(super) fn restore_verdict(exit_ok: Option<bool>, before: bool, after: bool) -> RestoreVerdict {
    match (exit_ok, before, after) {
        (_, true, true) => RestoreVerdict::AlreadyThere,
        (Some(true), false, true) => RestoreVerdict::Restored,
        (_, false, true) => RestoreVerdict::Unverified,
        _ => RestoreVerdict::NotRestored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_is_never_good() {
        assert_eq!(tri_all(&[Some(true), Some(true)]), Tri::Good);
        assert_eq!(tri_all(&[Some(true), Some(false)]), Tri::Bad);
        assert_eq!(tri_all(&[Some(true), None]), Tri::Unknown);
        assert_eq!(tri_all(&[None]), Tri::Unknown);
        assert_eq!(tri_all(&[]), Tri::Unknown, "no evidence is not good");
        assert_eq!(tri_all(&[None, Some(false)]), Tri::Bad, "known bad beats unknown");
        assert_eq!(Tri::Unknown.badge(), Badge::Unknown);
        assert_ne!(Tri::Unknown.badge(), Badge::Ok);
    }

    #[test]
    fn health_and_direct_probes_combine_honestly() {
        assert_eq!(tri_health(Some(0), None), Tri::Good, "Security Center counts other antiviruses");
        assert_eq!(tri_health(Some(1), Some(true)), Tri::Bad);
        assert_eq!(tri_health(None, Some(true)), Tri::Good);
        assert_eq!(tri_health(None, Some(false)), Tri::Bad);
        assert_eq!(tri_health(None, None), Tri::Unknown, "neither answered: not good");
        let on = [Some(true); 3];
        assert_eq!(tri_firewall(None, on), Tri::Good, "every profile known on is evidence enough");
        assert_eq!(tri_firewall(Some(0), [Some(true), None, Some(true)]), Tri::Unknown);
        assert_eq!(tri_firewall(None, [Some(true), None, None]), Tri::Unknown);
        assert_eq!(tri_firewall(None, [Some(true), Some(false), None]), Tri::Bad);
        assert_eq!(tri_firewall(Some(2), on), Tri::Bad);
    }

    #[test]
    fn device_security_needs_both_known_on() {
        assert_eq!(tri_device(Some(true), false, Some(true)), Tri::Good);
        assert_eq!(tri_device(Some(false), false, Some(true)), Tri::Bad);
        assert_eq!(tri_device(Some(true), true, Some(true)), Tri::Bad, "restart still owed");
        assert_eq!(tri_device(Some(true), false, Some(false)), Tri::Bad, "Secure Boot known off");
        assert_eq!(tri_device(None, false, Some(true)), Tri::Unknown);
        assert_eq!(tri_device(Some(true), false, None), Tri::Unknown);
        assert_eq!(tri_device(None, false, None), Tri::Unknown);
    }

    #[test]
    fn a_write_counts_only_when_read_back_exactly() {
        assert_eq!(write_verdict(true, &1u32, Some(1)), WriteVerdict::Applied);
        assert_eq!(write_verdict(true, &1u32, Some(0)), WriteVerdict::RolledBack, "policy put it back");
        assert_eq!(write_verdict(true, &1u32, None), WriteVerdict::RolledBack, "unreadable is unverified");
        assert_eq!(write_verdict(false, &1u32, Some(1)), WriteVerdict::Refused);
        assert_eq!(write_verdict(true, &true, Some(true)), WriteVerdict::Applied);
        assert_eq!(write_verdict(true, &"Off", Some("Warn")), WriteVerdict::RolledBack);
        assert_eq!(WriteVerdict::Applied.exit_code(), 0);
        assert_ne!(WriteVerdict::SaveFailed.exit_code(), WriteVerdict::RolledBack.exit_code());
    }

    #[test]
    fn smartscreen_levels_are_whitelisted() {
        assert_eq!(smartscreen_level_on(None), Some(true), "missing is the Windows default");
        assert_eq!(smartscreen_level_on(Some("Off")), Some(false));
        for level in ["Warn", "RequireAdmin", "Block"] {
            assert_eq!(smartscreen_level_on(Some(level)), Some(true));
            assert!(valid_smartscreen_level(level));
        }
        assert_eq!(smartscreen_level_on(Some("warn")), None, "junk is unknown, not on");
        assert_eq!(smartscreen_level_on(Some("")), None);
        assert_eq!(restore_level(Some("Block")), "Block");
        assert_eq!(restore_level(Some("RequireAdmin")), "RequireAdmin");
        assert_eq!(restore_level(Some("Off")), "Warn", "never restore into off");
        assert_eq!(restore_level(Some("junk")), "Warn");
        assert_eq!(restore_level(None), "Warn");
    }

    #[test]
    fn exclusions_and_restores_are_checked_not_assumed() {
        let list = vec![r"C:\Dev Folder".to_string(), r"D:\Tools\".to_string()];
        assert!(exclusion_present(&list, r"c:\dev folder"));
        assert!(exclusion_present(&list, r"D:\Tools"));
        assert!(!exclusion_present(&list, r"C:\Other"));
        assert!(!exclusion_present(&[], r"C:\Dev Folder"));
        assert_eq!(restore_verdict(Some(true), false, true), RestoreVerdict::Restored);
        assert_eq!(restore_verdict(Some(true), true, true), RestoreVerdict::AlreadyThere);
        assert_eq!(restore_verdict(Some(false), true, true), RestoreVerdict::AlreadyThere);
        assert_eq!(restore_verdict(Some(false), false, true), RestoreVerdict::Unverified);
        assert_eq!(restore_verdict(None, false, true), RestoreVerdict::Unverified, "cancelled launch");
        assert_eq!(restore_verdict(Some(true), false, false), RestoreVerdict::NotRestored);
        assert_eq!(restore_verdict(None, false, false), RestoreVerdict::NotRestored);
    }
}
