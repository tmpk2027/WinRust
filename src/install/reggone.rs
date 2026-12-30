//! "Already gone" is done, not a failure, for registry deletes (see regfix.rs
//! for the hardened-ACL write fallback).
use crate::*;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HKEY_USERS, KEY_QUERY_VALUE,
    KEY_WOW64_64KEY, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};

/// True when a failed `reg delete` actually finished the job: the key/value is
/// already gone (never written, or removed by an earlier step), so reg.exe's
/// "unable to find the specified registry key or value" must not stop the
/// install/update. Checked natively (tri-state: gone / there / cannot tell),
/// not by matching that message, which Windows prints in its own language,
/// and not by a second reg.exe, whose own failure (antivirus, timeout) used
/// to count as "gone" and report a removal that never happened.
pub(crate) fn reg_delete_gone(args: &[&str]) -> bool {
    if !args.first().is_some_and(|a| a.eq_ignore_ascii_case("delete")) { return false; }
    let Some(key) = args.get(1) else { return false };
    let name = args.iter().position(|a| a.eq_ignore_ascii_case("/v"))
        .map(|i| args.get(i + 1).copied())
        .unwrap_or_else(|| args.iter().any(|a| a.eq_ignore_ascii_case("/ve")).then_some(Some("")));
    let Some(name) = name else { return false };
    gone_native(&i18n::reg::user_path(key), name) == Some(true)
}

/// Some(true) = provably gone, Some(false) = still there, None = cannot tell
/// (access denied, unknown root): the caller then keeps the original error.
fn gone_native(key: &str, name: Option<&str>) -> Option<bool> {
    use windows_sys::Win32::System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_USERS};
    let (root, sub) = key.split_once('\\').unwrap_or((key, ""));
    let root = match root.to_ascii_uppercase().as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKCU" | "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKU" | "HKEY_USERS" => HKEY_USERS,
        "HKCR" | "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
        _ => return None,
    };
    let w = i18n::utf16::wide(sub);
    let mut h: HKEY = null_mut();
    let code = unsafe { RegOpenKeyExW(root, w.as_ptr(), 0, KEY_QUERY_VALUE | KEY_WOW64_64KEY, &mut h) };
    if matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) { return Some(true); }
    if code != 0 { return None; }
    let gone = name.map(|n| {
        let w = i18n::utf16::wide(n);
        let code = unsafe { RegQueryValueExW(h, if n.is_empty() { null() } else { w.as_ptr() }, null_mut(), null_mut(), null_mut(), null_mut()) };
        match code { 0 => Some(false), ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Some(true), _ => None }
    }).unwrap_or(Some(false));
    unsafe { RegCloseKey(h) };
    gone
}

