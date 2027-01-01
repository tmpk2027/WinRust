//! Quick reply from the island (learned from Pilune's idea, own code): a toast that carries a
//! text input plus a callback action can be answered without opening the app. The listener API
//! only gives texts, so the toast XML is read from Windows' notification store (read-only,
//! indexed by id, only for listed toasts) and the reply goes through the app's registered
//! toast activator. Apps whose toast has no reply input (WeChat/QQ today) keep the old
//! click-to-open-conversation path; nothing here pretends otherwise.

#[derive(Clone, PartialEq, Debug)]
pub struct Reply {
    pub input_id: String,
    pub args: String,
    pub clsid: u128,
    pub hint: String,
}

fn decode(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// Attribute `key="value"` inside one tag's text.
fn attr(tag: &str, key: &str) -> Option<String> {
    let at = tag.find(&format!("{key}=\""))? + key.len() + 2;
    let rest = &tag[at..];
    Some(decode(&rest[..rest.find('"')?]))
}

/// Tags named `name` in the XML (toast payloads are small and machine-written).
fn tags<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name} ");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find(&open) {
        rest = &rest[at..];
        let Some(end) = rest.find('>') else { break };
        out.push(&rest[..end]);
        rest = &rest[end..];
    }
    out
}

/// The reply a toast offers, if any: a text input and an action bound to it whose activation
/// is a callback (foreground/background), never a protocol or system action.
pub fn parse(xml: &str, clsid: Option<u128>) -> Option<Reply> {
    let clsid = clsid?;
    if xml.len() > 262_144 {
        return None;
    }
    let inputs: Vec<(String, String)> = tags(xml, "input").into_iter()
        .filter(|t| attr(t, "type").as_deref() == Some("text"))
        .filter_map(|t| Some((attr(t, "id").filter(|i| !i.is_empty() && i.len() <= 128)?,
            attr(t, "placeHolderContent").or_else(|| attr(t, "title")).unwrap_or_default())))
        .take(5).collect();
    for action in tags(xml, "action") {
        if action.contains("placement=\"contextMenu\"") {
            continue;
        }
        let Some(input_id) = attr(action, "hint-inputId") else { continue };
        let Some((_, hint)) = inputs.iter().find(|(id, _)| *id == input_id) else { continue };
        match attr(action, "activationType").as_deref() {
            None | Some("foreground") | Some("background") => {}
            _ => continue,
        }
        let args = attr(action, "arguments").filter(|a| a.len() <= 8192)?;
        return Some(Reply { input_id, args, clsid, hint: hint.clone() });
    }
    None
}

/// Payload XML bytes (UTF-8 or UTF-16 with BOM) as text.
fn xml_text(bytes: &[u8]) -> Option<String> {
    if bytes.len() > 262_144 {
        return None;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let units: Vec<u16> = bytes[2..].chunks_exact(2)
            .map(|b| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }).collect();
        String::from_utf16(&units).ok()
    } else {
        std::str::from_utf8(bytes).ok().map(|s| s.trim_start_matches('\u{feff}').to_string())
    }
}

/// The app's registered toast activator CLSID: registry first, then the shell item property.
/// The CLSID never comes from the toast XML itself.
fn activator(aumid: &str) -> Option<u128> {
    use windows::core::{GUID, HSTRING};
    if aumid.is_empty() || aumid.len() > 512 || aumid.contains(['\\', '/', ':', '\0']) {
        return None;
    }
    let parse = |s: &str| GUID::try_from(s.trim_matches(['{', '}'])).ok()
        .filter(|g| *g != GUID::zeroed()).map(|g| g.to_u128());
    for root in ["HKCU", "HKLM"] {
        let key = format!(r"{root}\Software\Classes\AppUserModelId\{aumid}");
        if let Some(id) = winrust_common::reg::get_text(&key, "CustomActivator").and_then(|s| parse(&s)) {
            return Some(id);
        }
    }
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ToastActivatorCLSID;
    use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};
    let path = HSTRING::from(format!(r"shell:AppsFolder\{aumid}"));
    unsafe {
        let item = SHCreateItemFromParsingName::<_, _, IShellItem2>(&path, None).ok()?;
        let id = item.GetCLSID(&PKEY_AppUserModel_ToastActivatorCLSID).ok()?;
        (id != GUID::zeroed()).then(|| id.to_u128())
    }
}

/// Reads reply offers for the listed toasts from the notification store, read-only via the
/// SQLite copy Windows ships. Any failure leaves the notes reply-less (click still opens).
pub fn enrich(notes: &mut [super::Note]) {
    if notes.is_empty() {
        return;
    }
    let Some(root) = std::env::var_os("LOCALAPPDATA") else { return };
    let db_path = std::path::PathBuf::from(root).join(r"Microsoft\Windows\Notifications\wpndatabase.db");
    let Some(db) = Db::open(&db_path) else { return };
    let mut cache: std::collections::HashMap<String, Option<u128>> = Default::default();
    for note in notes.iter_mut() {
        let Some(payload) = db.payload(note.id) else { continue };
        let Some(xml) = xml_text(&payload) else { continue };
        if !xml.contains("hint-inputId") {
            continue;
        }
        let clsid = *cache.entry(note.aumid.clone()).or_insert_with(|| activator(&note.aumid));
        note.reply = parse(&xml, clsid);
    }
}

/// Sends the reply through the app's activator. True only when the app accepted the call.
pub fn send(aumid: &str, reply: &Reply, text: &str) -> bool {
    use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoAllowSetForegroundWindow, CoCreateInstance};
    use windows::Win32::UI::Notifications::{INotificationActivationCallback, NOTIFICATION_USER_INPUT_DATA};
    use windows::core::{GUID, HSTRING, PCWSTR};
    let (key, value) = (HSTRING::from(&reply.input_id), HSTRING::from(text));
    let fields = [NOTIFICATION_USER_INPUT_DATA { Key: PCWSTR(key.as_ptr()), Value: PCWSTR(value.as_ptr()) }];
    unsafe {
        let Ok(cb) = CoCreateInstance::<_, INotificationActivationCallback>(
            &GUID::from_u128(reply.clsid), None, CLSCTX_LOCAL_SERVER) else { return false };
        let _ = CoAllowSetForegroundWindow(&cb, None);
        cb.Activate(&HSTRING::from(aumid), &HSTRING::from(&reply.args), &fields).is_ok()
    }
}

/// Minimal read-only SQLite over winsqlite3.dll (ships with Windows; no new dependency).
struct Db {
    db: *mut std::ffi::c_void,
    prepare: unsafe extern "system" fn(*mut std::ffi::c_void, *const u8, i32, *mut *mut std::ffi::c_void, *mut *const u8) -> i32,
    bind: unsafe extern "system" fn(*mut std::ffi::c_void, i32, i64) -> i32,
    step: unsafe extern "system" fn(*mut std::ffi::c_void) -> i32,
    blob: unsafe extern "system" fn(*mut std::ffi::c_void, i32) -> *const std::ffi::c_void,
    bytes: unsafe extern "system" fn(*mut std::ffi::c_void, i32) -> i32,
    finalize: unsafe extern "system" fn(*mut std::ffi::c_void) -> i32,
    close: unsafe extern "system" fn(*mut std::ffi::c_void) -> i32,
}

impl Db {
    fn open(path: &std::path::Path) -> Option<Db> {
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        unsafe {
            let dll = LoadLibraryW(winrust_common::utf16::wide("winsqlite3.dll").as_ptr());
            if dll.is_null() {
                return None;
            }
            macro_rules! sym {
                ($name:literal) => {
                    std::mem::transmute::<_, _>(GetProcAddress(dll, concat!($name, "\0").as_ptr())?)
                };
            }
            let open: unsafe extern "system" fn(*const u16, *mut *mut std::ffi::c_void, i32, *const u8) -> i32 = sym!("sqlite3_open_v2");
            let mut db = std::ptr::null_mut();
            // SQLITE_OPEN_READONLY | SQLITE_OPEN_FULLMUTEX
            if open(winrust_common::utf16::wide(&path.to_string_lossy()).as_ptr(), &mut db, 0x1 | 0x10000, std::ptr::null()) != 0 || db.is_null() {
                return None;
            }
            let busy: unsafe extern "system" fn(*mut std::ffi::c_void, i32) -> i32 = sym!("sqlite3_busy_timeout");
            busy(db, 50);
            Some(Db { db, prepare: sym!("sqlite3_prepare_v2"), bind: sym!("sqlite3_bind_int64"),
                step: sym!("sqlite3_step"), blob: sym!("sqlite3_column_blob"), bytes: sym!("sqlite3_column_bytes"),
                finalize: sym!("sqlite3_finalize"), close: sym!("sqlite3_close") })
        }
    }

    fn payload(&self, id: u32) -> Option<Vec<u8>> {
        unsafe {
            let sql = b"SELECT Payload FROM Notification WHERE Id=?1\0";
            let mut stmt = std::ptr::null_mut();
            if (self.prepare)(self.db, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) != 0 {
                return None;
            }
            (self.bind)(stmt, 1, id as i64);
            let out = if (self.step)(stmt) == 100 { // SQLITE_ROW
                let (ptr, len) = ((self.blob)(stmt, 0), (self.bytes)(stmt, 0));
                if ptr.is_null() || !(0..=262_144).contains(&len) {
                    None
                } else {
                    Some(std::slice::from_raw_parts(ptr as *const u8, len as usize).to_vec())
                }
            } else {
                None
            };
            (self.finalize)(stmt);
            out
        }
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { (self.close)(self.db) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_callback_text_reply_is_offered() {
        let xml = r#"<toast><actions><input type="text" id="msg" placeHolderContent="Reply"/>
            <action content="Send" arguments="send&amp;1" hint-inputId="msg" activationType="background"/>
            <action content="Open" arguments="app:1" activationType="protocol"/></actions></toast>"#;
        let r = parse(xml, Some(7)).unwrap();
        assert_eq!((r.input_id.as_str(), r.args.as_str(), r.hint.as_str()), ("msg", "send&1", "Reply"));
        assert!(parse(xml, None).is_none());
        let proto = xml.replace("background", "protocol");
        assert!(parse(&proto, Some(7)).is_none());
        let plain = r#"<toast><visual><binding><text>hi</text></binding></visual></toast>"#;
        assert!(parse(plain, Some(7)).is_none());
    }
}
