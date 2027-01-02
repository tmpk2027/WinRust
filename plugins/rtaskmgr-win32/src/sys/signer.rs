//! Who signed a file, for running a sibling exe with administrator
//! rights. The install folder is per-user writable, so "it sits next to
//! us" proves nothing: an ordinary process could replace debloat.exe
//! and wait for the elevated task manager to run it. What cannot be
//! forged without the publisher's key is the Authenticode signature:
//! the file must be intact (WinVerifyTrust) and signed by the very
//! certificate that signed this exe. Our self-signed certificate need
//! not be imported into the machine store for that comparison — an
//! untrusted root is accepted, a bad digest or another signer is not.
//! An unsigned build has no anchor and must refuse elevated execution.

use std::path::Path;

/// WinVerifyTrust verdicts that still mean "intact signature":
/// fully trusted, or signed by a root this machine does not trust
/// (our self-signed publisher certificate before it is imported).
fn intact(rc: u32) -> bool {
    matches!(rc, 0 | 0x800B_0109) // ERROR_SUCCESS / CERT_E_UNTRUSTEDROOT
}

fn signature_intact(path: &Path) -> bool {
    use windows_sys::Win32::Security::WinTrust::*;
    let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    unsafe {
        let mut file = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: wide.as_ptr(), hFile: std::ptr::null_mut(), pgKnownSubject: std::ptr::null_mut() };
        let mut data: WINTRUST_DATA = std::mem::zeroed();
        data.cbStruct = size_of::<WINTRUST_DATA>() as u32;
        data.dwUIChoice = WTD_UI_NONE;
        data.fdwRevocationChecks = WTD_REVOKE_NONE;
        data.dwUnionChoice = WTD_CHOICE_FILE;
        data.Anonymous.pFile = &mut file;
        data.dwStateAction = WTD_STATEACTION_VERIFY;
        data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE;
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let no_ui = -1isize as *mut core::ffi::c_void;
        let rc = WinVerifyTrust(no_ui, &mut action, &mut data as *mut _ as *mut core::ffi::c_void);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(no_ui, &mut action, &mut data as *mut _ as *mut core::ffi::c_void);
        intact(rc as u32)
    }
}

/// The signing certificate's thumbprint (SHA-1), None when unsigned
/// or unreadable.
fn signer_thumbprint(path: &Path) -> Option<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::*;
    let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    unsafe {
        let (mut encoding, mut content, mut format) = (0u32, 0u32, 0u32);
        let (mut store, mut msg): (HCERTSTORE, *mut core::ffi::c_void) = (std::ptr::null_mut(), std::ptr::null_mut());
        let ok = CryptQueryObject(
            CERT_QUERY_OBJECT_FILE, wide.as_ptr() as *const core::ffi::c_void,
            CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED, CERT_QUERY_FORMAT_FLAG_BINARY, 0,
            &mut encoding, &mut content, &mut format, &mut store, &mut msg, std::ptr::null_mut(),
        );
        if ok == 0 || store.is_null() || msg.is_null() {
            if !store.is_null() { CertCloseStore(store, 0); }
            if !msg.is_null() { CryptMsgClose(msg); }
            return None;
        }
        let thumb = (|| {
            let mut len = 0u32;
            if CryptMsgGetParam(msg, CMSG_SIGNER_CERT_INFO_PARAM, 0, std::ptr::null_mut(), &mut len) == 0 || len == 0 {
                return None;
            }
            let mut info = vec![0u8; len as usize];
            if CryptMsgGetParam(msg, CMSG_SIGNER_CERT_INFO_PARAM, 0, info.as_mut_ptr() as *mut core::ffi::c_void, &mut len) == 0 {
                return None;
            }
            let cert = CertFindCertificateInStore(store, encoding, 0, CERT_FIND_SUBJECT_CERT, info.as_ptr() as *const core::ffi::c_void, std::ptr::null());
            if cert.is_null() {
                return None;
            }
            let mut hash = vec![0u8; 64];
            let mut hash_len = hash.len() as u32;
            let ok = CertGetCertificateContextProperty(cert, CERT_HASH_PROP_ID, hash.as_mut_ptr() as *mut core::ffi::c_void, &mut hash_len);
            CertFreeCertificateContext(cert);
            if ok == 0 || hash_len == 0 || hash_len as usize > hash.len() {
                return None;
            }
            hash.truncate(hash_len as usize);
            Some(hash)
        })();
        CertCloseStore(store, 0);
        CryptMsgClose(msg);
        thumb
    }
}

/// `other` may run with this process's administrator rights: intact
/// signature, same signer certificate as this exe. False when either
/// is unsigned — there is then nothing to verify against.
pub fn same_signer(other: &Path) -> bool {
    let Ok(me) = std::env::current_exe() else { return false };
    if !signature_intact(other) || !signature_intact(&me) {
        return false;
    }
    match (signer_thumbprint(&me), signer_thumbprint(other)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::intact;

    #[test]
    fn only_trusted_or_untrusted_root_signatures_are_intact() {
        assert!(intact(0));
        assert!(intact(0x800B_0109), "self-signed publisher, not imported yet");
        assert!(!intact(0x800B_0100), "TRUST_E_NOSIGNATURE");
        assert!(!intact(0x8009_6010), "TRUST_E_BAD_DIGEST: tampered after signing");
        assert!(!intact(0x800B_010C), "CERT_E_REVOKED");
    }
}
