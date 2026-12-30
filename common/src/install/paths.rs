//! Per-user install/data paths, with the legacy administrator layout read for migration.
use std::{fs, path::{Path, PathBuf}};

/// The per-user "Installed apps" entry: WinRust can be removed from Windows
/// Settings even when the downloaded exe is gone (#178), without administrator.
pub const ARP_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\WinRust";
/// The pre-per-user entry, read for migration and removed only by an optional
/// administrator run (a standard user cannot delete another scope's entry).
pub const LEGACY_ARP_KEY: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\WinRust";

/// Component folders below the install base. The layout is the same in the
/// per-user base and in legacy Program Files, so sibling lookup stays simple.
pub const COMPONENT_DIRS: &[&str] = &[
    "WinRust", "topbar", "rs-search", "rtaskmgr", "rust-explorer", "winrust-files",
    "winrust-disk", "photoview", "rust-settings", "rust-shortcuts", "wintools",
    "debloat", "purge", "rust-store",
];

fn expand_profile(raw: &str) -> PathBuf {
    let mut out = raw.to_string();
    for name in ["SystemDrive", "USERPROFILE"] {
        if let Ok(v) = std::env::var(name) {
            out = out.replace(&format!("%{name}%"), &v);
        }
    }
    PathBuf::from(out)
}

/// The signed-in user's profile. When UAC was answered by another administrator
/// the installer passes that user's SID in `WINRUST_SID`; its own environment
/// then names the wrong profile, so ProfileList wins.
pub fn user_profile_dir() -> Option<PathBuf> {
    if let Ok(sid) = std::env::var(crate::reg::SID_ENV) {
        if crate::reg::valid_sid(&sid) {
            let key = format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}");
            if let Some(p) = crate::reg::get_text(&key, "ProfileImagePath") {
                return Some(expand_profile(&p));
            }
        }
    }
    std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn local_app_data() -> Option<PathBuf> {
    if std::env::var(crate::reg::SID_ENV).is_ok_and(|s| crate::reg::valid_sid(&s)) {
        return user_profile_dir().map(|p| p.join("AppData").join("Local"));
    }
    crate::launch::local_app_data_dir().map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(PathBuf::from))
        .or_else(|| user_profile_dir().map(|p| p.join("AppData").join("Local")))
}

pub fn roaming_app_data() -> Option<PathBuf> {
    if std::env::var(crate::reg::SID_ENV).is_ok_and(|s| crate::reg::valid_sid(&s)) {
        return user_profile_dir().map(|p| p.join("AppData").join("Roaming"));
    }
    crate::launch::roaming_app_data_dir().map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").filter(|v| !v.is_empty()).map(PathBuf::from))
        .or_else(|| user_profile_dir().map(|p| p.join("AppData").join("Roaming")))
}

/// `%LOCALAPPDATA%\Programs`: where a normal user installs and updates WinRust.
pub fn user_base() -> PathBuf {
    // never Program Files as a fallback: a per-user install cannot write
    // there, so a broken LOCALAPPDATA turned into an access-denied failure
    local_app_data().map(|d| d.join("Programs"))
        .or_else(|| user_profile_dir().map(|p| p.join(r"AppData\Local\Programs")))
        .unwrap_or_else(|| std::env::temp_dir().join("WinRust-Programs"))
}

/// The old administrator install base, still recognised for migration/cleanup.
pub fn legacy_base() -> PathBuf {
    PathBuf::from(crate::launch::program_files_dir())
}

/// Where new files go. Always the signed-in user's folder, even when the
/// installer was optionally run as administrator for system integration.
pub fn install_base() -> PathBuf {
    user_base()
}

fn current_base() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let name = dir.file_name()?.to_string_lossy();
    COMPONENT_DIRS.iter().any(|d| d.eq_ignore_ascii_case(&name)).then(|| dir.parent().map(Path::to_path_buf))?
}

/// Every base that may hold a component, best first: the running copy's own
/// siblings, the per-user install, then legacy Program Files.
pub fn bases() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for b in [current_base(), Some(user_base()), Some(legacy_base())].into_iter().flatten() {
        if !out.iter().any(|x| x.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())) {
            out.push(b);
        }
    }
    out
}

/// A component file (`topbar\topbar.exe`): the first existing copy, else where
/// a per-user install would put it.
pub fn component_path(rel: &str) -> PathBuf {
    for b in bases() {
        let p = b.join(rel);
        if p.is_file() {
            return p;
        }
    }
    // developer user-mode copies live flat in plugin-launcher\bin
    if let Some(local) = local_app_data() {
        if let Some(name) = Path::new(rel).file_name() {
            let p = local.join("plugin-launcher").join("bin").join(name);
            if p.is_file() {
                return p;
            }
        }
    }
    user_base().join(rel)
}

pub fn component_dir(name: &str) -> PathBuf {
    user_base().join(name)
}

/// Per-user settings (`%APPDATA%\WinRust`); legacy ProgramData is migrated in.
pub fn data_dir() -> Option<PathBuf> {
    roaming_app_data().map(|d| d.join("WinRust"))
}

pub fn legacy_data_dir() -> PathBuf {
    PathBuf::from(crate::launch::program_data_dir()).join("WinRust")
}

/// Copies one legacy shared setting into the per-user folder when the user
/// copy does not exist yet, so updating does not reset the look/language.
pub fn migrate_data_file(name: &str) -> Option<PathBuf> {
    let dir = data_dir()?;
    let dst = dir.join(name);
    if !dst.exists() {
        let src = legacy_data_dir().join(name);
        if src.is_file() && fs::create_dir_all(&dir).is_ok() {
            let _ = fs::copy(&src, &dst);
        }
    }
    Some(dst)
}

pub fn local_data_dir() -> Option<PathBuf> {
    local_app_data().map(|d| d.join("WinRust"))
}

/// `%LOCALAPPDATA%\Programs\WinRust`, where the installed `WinRust.exe` and
/// its update markers live.
pub fn home() -> PathBuf {
    user_base().join("WinRust")
}

pub fn legacy_home() -> PathBuf {
    legacy_base().join("WinRust")
}

/// The installed installer copy.
pub fn self_exe() -> PathBuf {
    home().join("WinRust.exe")
}

/// `WinRust Updater.exe`: installed only when `rust-settings` is not installed.
pub fn updater_exe() -> PathBuf {
    home().join("WinRust Updater.exe")
}

/// `rust-settings.exe`, wherever it is installed.
pub fn settings_exe() -> PathBuf {
    component_path(r"rust-settings\rust-settings.exe")
}

/// True when WinRust Settings is installed (in which case Settings handles updates and standalone Updater is removed).
pub fn settings_installed() -> bool {
    settings_exe().is_file()
}

/// The per-user `version.txt`.
pub fn version_file() -> PathBuf {
    home().join("version.txt")
}

