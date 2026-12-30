//! Registry writes on PCs where even an elevated admin is refused (os error 5): some devices
//! harden the Winlogon / IFEO keys (security policy, antivirus, a changed ACL), so `reg.exe`
//! add/delete fails although the installer runs as administrator and the same package installs
//! fine elsewhere. The fallback enables the backup/restore/take-ownership privileges the
//! elevated token already holds and opens the key with REG_OPTION_BACKUP_RESTORE, which is
//! Windows' own way for an administrator to write past such an ACL. It only runs after the
//! plain `reg.exe` call was refused, and only for HKLM: per-user keys keep the session rules.
use crate::*;
use windows_sys::Win32::Security::{
    Authorization::{EXPLICIT_ACCESS_W, GRANT_ACCESS, GetSecurityInfo, SE_REGISTRY_KEY, SetEntriesInAclW,
        SetSecurityInfo, TRUSTEE_IS_GROUP, TRUSTEE_IS_SID, TRUSTEE_W},
    CreateWellKnownSid, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSID,
    WinBuiltinAdministratorsSid,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_SET_VALUE, KEY_WOW64_64KEY,
    REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ, REG_OPTION_BACKUP_RESTORE, REG_QWORD, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyExW, RegDeleteValueW, RegEnumKeyExW, RegSetValueExW,
};

/// True for an "access denied" failure, in whichever language Windows or reg.exe printed it.
pub(crate) fn access_denied(e: &str) -> bool {
    let e = e.to_lowercase();
    ["os error 5", "access is denied", "access denied", "отказано в доступе", "拒绝访问", "拒絕存取", "zugriff verweigert", "accès refusé", "acceso denegado", "erişim engellendi", "acesso negado", "アクセスが拒否"]
        .iter().any(|s| e.contains(s))
}

/// The `reg query` that checks whether a `reg delete` target is still there; None for
/// anything that is not a delete of a named key (so adds/queries keep their errors).
fn reg_delete_query(args: &[&str]) -> Option<Vec<String>> {
    if !args.first().is_some_and(|a| a.eq_ignore_ascii_case("delete")) {
        return None;
    }
    let key = args.get(1)?;
    let mut q = vec!["query".to_string(), key.to_string()];
    if let Some(i) = args.iter().position(|a| a.eq_ignore_ascii_case("/v")) {
        q.push("/v".to_string());
        q.push(args.get(i + 1)?.to_string());
    } else if args.iter().any(|a| a.eq_ignore_ascii_case("/ve")) {
        q.push("/ve".to_string());
    }
    Some(q)
}

/// True when a failed `reg delete` actually finished the job: the key/value is already
/// gone (never written, or removed by an earlier step), so reg.exe's "unable to find the
/// specified registry key or value" must not stop the install/update. Checked by querying
/// the target instead of matching that message, which Windows prints in its own language.
/// A target that still exists, cannot be read (access denied), or whose check timed out
/// is not "gone": the caller keeps the original error.
pub(crate) fn reg_delete_gone(args: &[&str]) -> bool {
    let Some(q) = reg_delete_query(args) else { return false };
    let refs: Vec<&str> = q.iter().map(String::as_str).collect();
    match super::out("reg", &refs) {
        Ok(_) => false,
        Err(e) => !access_denied(&e)
            && !["did not answer", "не ответил", "没反应", "沒反應"].iter().any(|s| e.contains(s)),
    }
}

fn enable_privileges() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        for p in ["SeBackupPrivilege", "SeRestorePrivilege", "SeTakeOwnershipPrivilege"] {
            i18n::mem::enable_privilege(p);
        }
    });
}

fn subkey_of(key: &str) -> Option<&str> {
    key.strip_prefix(r"HKLM\").or_else(|| key.strip_prefix(r"HKEY_LOCAL_MACHINE\"))
}

fn open_once(sub: &str, access: u32) -> Result<HKEY, u32> {
    let w = i18n::utf16::wide(sub);
    let mut h: HKEY = null_mut();
    let code = unsafe {
        RegCreateKeyExW(HKEY_LOCAL_MACHINE, w.as_ptr(), 0, null(), REG_OPTION_BACKUP_RESTORE,
            access | KEY_WOW64_64KEY, null(), &mut h, null_mut())
    };
    if code == 0 { Ok(h) } else { Err(code) }
}

/// Last resort on a key whose ACL refuses even backup/restore: take ownership for the
/// Administrators group (SeTakeOwnershipPrivilege) and grant it full control, merging the
/// existing DACL so nobody else's access is taken away. This is what "clean it completely"
/// needs on those PCs; without it the old takeover stays behind half-removed.
fn take_ownership(sub: &str) -> Result<(), u32> {
    enable_privileges();
    // WRITE_OWNER (0x80000) is the one access SeTakeOwnershipPrivilege always grants
    let h = open_once(sub, 0x0008_0000)?;
    let mut sid = [0u8; 68];
    let mut sid_len = sid.len() as u32;
    let ok = unsafe {
        CreateWellKnownSid(WinBuiltinAdministratorsSid, null_mut(), sid.as_mut_ptr().cast(), &mut sid_len)
    };
    if ok == 0 {
        unsafe { RegCloseKey(h) };
        return Err(ERROR_ACCESS_DENIED);
    }
    let admin: PSID = sid.as_mut_ptr().cast();
    let code = unsafe {
        SetSecurityInfo(h as _, SE_REGISTRY_KEY, OWNER_SECURITY_INFORMATION, admin, null_mut(), null(), null())
    };
    unsafe { RegCloseKey(h) };
    if code != 0 {
        return Err(code);
    }
    // owner now: reopen for the DACL and merge in Administrators full control
    let h = open_once(sub, 0x0002_0000 | 0x0004_0000)?; // READ_CONTROL | WRITE_DAC
    let mut dacl: *mut windows_sys::Win32::Security::ACL = null_mut();
    let mut sd: windows_sys::Win32::Security::PSECURITY_DESCRIPTOR = null_mut();
    let code = unsafe {
        GetSecurityInfo(h as _, SE_REGISTRY_KEY, DACL_SECURITY_INFORMATION,
            null_mut(), null_mut(), &mut dacl, null_mut(), &mut sd)
    };
    if code != 0 {
        unsafe { RegCloseKey(h) };
        return Err(code);
    }
    let ea = EXPLICIT_ACCESS_W {
        grfAccessPermissions: KEY_ALL_ACCESS,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: 3, // CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE: subkeys too
        Trustee: TRUSTEE_W {
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_GROUP,
            ptstrName: admin.cast(),
            ..Default::default()
        },
    };
    let mut new_dacl: *mut windows_sys::Win32::Security::ACL = null_mut();
    let code = unsafe { SetEntriesInAclW(1, &ea, dacl, &mut new_dacl) };
    let code = if code == 0 {
        unsafe { SetSecurityInfo(h as _, SE_REGISTRY_KEY, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), new_dacl, null()) }
    } else {
        code
    };
    unsafe {
        if !new_dacl.is_null() {
            windows_sys::Win32::Foundation::LocalFree(new_dacl.cast());
        }
        if !sd.is_null() {
            windows_sys::Win32::Foundation::LocalFree(sd.cast());
        }
        RegCloseKey(h);
    }
    if code == 0 { Ok(()) } else { Err(code) }
}

/// Opens (creating if needed) an HKLM key past a hardened ACL; Err is the Win32 code.
fn open_hklm(sub: &str, access: u32) -> Result<HKEY, u32> {
    enable_privileges();
    match open_once(sub, access) {
        Ok(h) => Ok(h),
        Err(ERROR_ACCESS_DENIED) => {
            take_ownership(sub)?;
            open_once(sub, access)
        }
        Err(code) => Err(code),
    }
}

/// Can this HKLM key be written at all (after privileges and ownership)? Checked before a
/// clean update removes anything, so a PC that still refuses stops whole, not half-removed.
pub(crate) fn probe_hklm(key: &str) -> Result<(), String> {
    let Some(sub) = subkey_of(key) else { return Ok(()) };
    match open_hklm(sub, KEY_SET_VALUE) {
        Ok(h) => {
            unsafe { RegCloseKey(h) };
            Ok(())
        }
        Err(code) => Err(err(key, "", code)),
    }
}

fn err(key: &str, what: &str, code: u32) -> String {
    format!(r"{key}\{what}: {}", std::io::Error::from_raw_os_error(code as i32))
}

/// Deletes one HKLM value past a hardened ACL. A value that is already gone is success.
pub(crate) fn delete_value_hklm(key: &str, name: &str) -> Result<(), String> {
    let Some(sub) = subkey_of(key) else { return Err(format!("{key}: not HKLM")) };
    let h = open_hklm(sub, KEY_SET_VALUE).map_err(|c| err(key, name, c))?;
    let w = i18n::utf16::wide(name);
    let code = unsafe { RegDeleteValueW(h, w.as_ptr()) };
    unsafe { RegCloseKey(h) };
    if code == 0 || code == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(err(key, name, code))
    }
}

/// Writes one HKLM value (raw bytes + type) past a hardened ACL.
pub(crate) fn set_value_hklm(key: &str, name: &str, ty: u32, data: &[u8]) -> Result<(), String> {
    let Some(sub) = subkey_of(key) else { return Err(format!("{key}: not HKLM")) };
    let h = open_hklm(sub, KEY_SET_VALUE).map_err(|c| err(key, name, c))?;
    let w = i18n::utf16::wide(name);
    let name_ptr = if name.is_empty() { null() } else { w.as_ptr() };
    let code = unsafe { RegSetValueExW(h, name_ptr, 0, ty, data.as_ptr(), data.len() as u32) };
    unsafe { RegCloseKey(h) };
    if code == 0 { Ok(()) } else { Err(err(key, name, code)) }
}

pub(crate) fn set_dword_hklm(key: &str, name: &str, value: u32) -> Result<(), String> {
    set_value_hklm(key, name, REG_DWORD, &value.to_le_bytes())
}

/// Deletes an HKLM key and everything under it past a hardened ACL (reg delete /f's job).
pub(crate) fn delete_key_hklm(key: &str) -> Result<(), String> {
    let Some(sub) = subkey_of(key) else { return Err(format!("{key}: not HKLM")) };
    let (parent, leaf) = match sub.rsplit_once('\\') {
        Some((p, l)) => (p.to_string(), l.to_string()),
        None => (String::new(), sub.to_string()),
    };
    // children first: RegDeleteKeyExW refuses a key that still has subkeys
    if let Ok(h) = open_hklm(sub, KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE) {
        let mut kids = Vec::new();
        loop {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            let code = unsafe { RegEnumKeyExW(h, kids.len() as u32, name.as_mut_ptr(), &mut len, null_mut(), null_mut(), null_mut(), null_mut()) };
            if code != 0 {
                break;
            }
            kids.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        unsafe { RegCloseKey(h) };
        for kid in kids {
            delete_key_hklm(&format!(r"{key}\{kid}"))?;
        }
    }
    // a missing parent means the key itself is already gone: that is success, not a failure
    let h = if parent.is_empty() {
        HKEY_LOCAL_MACHINE
    } else {
        match open_hklm(&parent, KEY_SET_VALUE) {
            Ok(h) => h,
            Err(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => return Ok(()),
            Err(c) => return Err(err(key, &leaf, c)),
        }
    };
    let w = i18n::utf16::wide(&leaf);
    let code = unsafe { RegDeleteKeyExW(h, w.as_ptr(), KEY_WOW64_64KEY, 0) };
    if !parent.is_empty() {
        unsafe { RegCloseKey(h) };
    }
    if code == 0 || code == ERROR_FILE_NOT_FOUND || code == ERROR_PATH_NOT_FOUND {
        Ok(())
    } else {
        Err(err(key, &leaf, code))
    }
}

fn typed_bytes(ty: &str, data: &str) -> Option<(u32, Vec<u8>)> {
    let text = |s: &str| -> Vec<u8> {
        s.encode_utf16().chain([0]).flat_map(|u| u.to_le_bytes()).collect()
    };
    Some(match ty.to_ascii_uppercase().as_str() {
        "REG_SZ" => (REG_SZ, text(data)),
        "REG_EXPAND_SZ" => (REG_EXPAND_SZ, text(data)),
        "REG_DWORD" => (REG_DWORD, data.trim().parse::<u32>().ok()?.to_le_bytes().to_vec()),
        "REG_QWORD" => (REG_QWORD, data.trim().parse::<u64>().ok()?.to_le_bytes().to_vec()),
        // reg.exe takes binary as hex and multi-string as \0-separated text
        "REG_BINARY" => (REG_BINARY, (0..data.len()).step_by(2)
            .map(|i| u8::from_str_radix(data.get(i..i + 2)?, 16).ok()).collect::<Option<Vec<u8>>>()?),
        "REG_MULTI_SZ" => (REG_MULTI_SZ, data.split(r"\0").flat_map(|s| s.encode_utf16().chain([0]))
            .chain([0]).flat_map(|u| u.to_le_bytes()).collect()),
        _ => return None,
    })
}

/// The native retry of a refused `reg.exe` add/delete on HKLM; None = not a form we redo
/// (a query, a per-user key, an unknown type), so the caller keeps the original error.
pub(crate) fn reg_fallback(args: &[&str]) -> Option<Result<(), String>> {
    let key = *args.get(1)?;
    subkey_of(key)?;
    let flag = |f: &str| args.iter().position(|a| a.eq_ignore_ascii_case(f)).and_then(|i| args.get(i + 1)).copied();
    match args.first().map(|a| a.to_ascii_lowercase()).as_deref() {
        Some("delete") => Some(match flag("/v") {
            Some(name) => delete_value_hklm(key, name),
            None => delete_key_hklm(key),
        }),
        Some("add") => {
            let name = if args.iter().any(|a| a.eq_ignore_ascii_case("/ve")) { "" } else { flag("/v").unwrap_or("") };
            match (flag("/t"), flag("/d")) {
                (Some(ty), Some(data)) => {
                    let (ty, bytes) = typed_bytes(ty, data)?;
                    Some(set_value_hklm(key, name, ty, &bytes))
                }
                // `reg add KEY /f`: just make sure the key exists
                _ => Some(open_hklm(subkey_of(key)?, KEY_SET_VALUE).map(|h| { unsafe { RegCloseKey(h) }; })
                    .map_err(|c| err(key, "", c))),
            }
        }
        _ => None,
    }
}
