//! Takeover guards for removal: an IFEO Debugger or a Winlogon Shell value still pointing
//! at a WinRust exe means that exe's folder must stay until the takeover itself is gone —
//! deleting the exe first leaves Ctrl+Shift+Esc (or the logon shell) pointing at nothing.
//! Pure classification, tested on its own (`[[test]] install-guards`); the registry reads
//! and the folder lists live in clean.rs/rollback.rs.

use std::path::PathBuf;

/// An IFEO Debugger value is ours when it names the component (its folder or exe).
pub(crate) fn ifeo_ours(debugger: Option<&str>, needle: &str) -> bool {
    debugger.is_some_and(|d| d.to_lowercase().contains(needle))
}

/// The SearchHost block is ours by its exact value: it points at no WinRust exe
/// (`cmd.exe /c exit`), so a folder-name check would never see it and complete
/// removal would leave Windows Search blocked forever.
pub(crate) fn searchhost_blocked(debugger: Option<&str>) -> bool {
    debugger.is_some_and(|d| d.trim().eq_ignore_ascii_case("cmd.exe /c exit"))
}

/// A Winlogon Shell value is ours when it starts rs-shell instead of Explorer.
pub(crate) fn shell_ours(shell: Option<&str>) -> bool {
    shell.is_some_and(|s| s.to_lowercase().contains("rs-shell"))
}

/// The folders to keep: every guarded component's folders, each once, in order.
pub(crate) fn kept_dirs(guards: &[(bool, Vec<PathBuf>)]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for (guarded, dirs) in guards {
        if *guarded {
            for d in dirs {
                if !out.contains(d) {
                    out.push(d.clone());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_takeovers_guard_their_exe() {
        assert!(ifeo_ours(Some(r#""C:\Users\a\AppData\Local\Programs\rtaskmgr\rtaskmgr-win32.exe""#), "rtaskmgr"));
        assert!(ifeo_ours(Some(r"C:\Program Files\wintools\wintools.exe"), "wintools"));
        assert!(!ifeo_ours(Some(r"C:\Tools\procexp64.exe"), "rtaskmgr")); // another replacement stays
        assert!(!ifeo_ours(None, "rtaskmgr"));
        assert!(searchhost_blocked(Some("cmd.exe /c exit")));
        assert!(!searchhost_blocked(Some(r"C:\Tools\other.exe")));
        assert!(shell_ours(Some(r"C:\Users\a\Programs\rust-explorer\rs-shell.exe")));
        assert!(!shell_ours(Some("explorer.exe")));
        assert!(!shell_ours(None));
    }

    #[test]
    fn guarded_folders_are_kept_once_and_unguarded_go() {
        let (a, b, c) = (PathBuf::from(r"C:\a"), PathBuf::from(r"C:\b"), PathBuf::from(r"C:\c"));
        let guards = vec![(true, vec![a.clone(), b.clone()]), (false, vec![c]), (true, vec![b, a.clone()])];
        assert_eq!(kept_dirs(&guards), vec![a, PathBuf::from(r"C:\b")]);
        assert!(kept_dirs(&[(false, vec![PathBuf::from(r"C:\x")])]).is_empty());
    }
}
