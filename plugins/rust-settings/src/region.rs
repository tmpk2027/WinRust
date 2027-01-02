//! Region (Windows Geo location) and regional format, on the Personalization page under Language.
//! The Geo location is a per-user setting: `SetUserGeoID` needs no administrator rights and no restart
//! (programs already running may keep the old one until they restart). The regional format itself
//! (date/number formats) has no documented setter, so that row only shows it and the next row opens
//! Windows' own page (`ms-settings:regionlanguage`) for it.

use std::cell::RefCell;

const GEOCLASS_NATION: i32 = 16;
const GEO_ISO2: i32 = 4;
const GEO_FRIENDLYNAME: i32 = 8;
const LOCALE_SLOCALIZEDDISPLAYNAME: u32 = 0x2;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserGeoID(geo_class: i32) -> i32;
    fn SetUserGeoID(geoid: i32) -> i32;
    fn EnumSystemGeoID(geo_class: i32, parent: i32, proc: extern "system" fn(i32) -> i32) -> i32;
    fn GetGeoInfoW(geoid: i32, geo_type: i32, buf: *mut u16, len: i32, langid: u16) -> i32;
    fn GetUserDefaultUILanguage() -> u16;
    fn GetUserDefaultLocaleName(buf: *mut u16, len: i32) -> i32;
    fn GetLocaleInfoEx(name: *const u16, lctype: u32, buf: *mut u16, len: i32) -> i32;
}

fn geo_info(geoid: i32, geo_type: i32) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetGeoInfoW(geoid, geo_type, buf.as_mut_ptr(), buf.len() as i32, GetUserDefaultUILanguage()) };
    if n <= 1 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(n as usize - 1).min(buf.len())])
}

/// "China (CN)" for a Geo id, the ISO code alone when Windows gives no friendly name.
fn geo_name(geoid: i32) -> String {
    let (name, iso) = (geo_info(geoid, GEO_FRIENDLYNAME), geo_info(geoid, GEO_ISO2));
    match (name.is_empty(), iso.is_empty()) {
        (false, false) => format!("{name} ({iso})"),
        (false, true) => name,
        _ => iso,
    }
}

/// The current region as shown on the row.
pub(crate) fn current_text() -> String {
    let id = unsafe { GetUserGeoID(GEOCLASS_NATION) };
    let name = if id > 0 { geo_name(id) } else { String::new() };
    if name.is_empty() { "?".into() } else { name }
}

/// The regional format (the user locale, e.g. "Chinese (Simplified, China) · zh-CN"), shown only:
/// changing it is Windows' own page's job (see the module note).
pub(crate) fn format_text() -> String {
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 1 {
        return "?".into();
    }
    let locale: Vec<u16> = buf[..n as usize].to_vec(); // with the closing NUL, as GetLocaleInfoEx wants
    let name = String::from_utf16_lossy(&locale[..locale.len() - 1]);
    let mut disp = [0u16; 128];
    let m = unsafe { GetLocaleInfoEx(locale.as_ptr(), LOCALE_SLOCALIZEDDISPLAYNAME, disp.as_mut_ptr(), disp.len() as i32) };
    if m <= 1 {
        return name;
    }
    format!("{} · {name}", String::from_utf16_lossy(&disp[..(m as usize - 1).min(disp.len())]))
}

thread_local! {
    static IDS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}

extern "system" fn collect(geoid: i32) -> i32 {
    IDS.with_borrow_mut(|v| v.push(geoid));
    1
}

/// Every region Windows offers, by name, without duplicates; the pure half, for the test.
fn sorted(mut v: Vec<(i32, String)>) -> Vec<(i32, String)> {
    v.retain(|(id, name)| *id > 0 && !name.is_empty());
    v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
    v.dedup_by(|a, b| a.0 == b.0);
    v
}

fn all() -> Vec<(i32, String)> {
    IDS.with_borrow_mut(|v| v.clear());
    unsafe { EnumSystemGeoID(GEOCLASS_NATION, 0, collect) };
    let ids = IDS.with_borrow(|v| v.clone());
    sorted(ids.into_iter().map(|id| (id, geo_name(id))).collect())
}

/// The picker's list and the current region in it.
pub(crate) fn choices() -> (Vec<String>, Option<usize>) {
    let list = all();
    let cur = unsafe { GetUserGeoID(GEOCLASS_NATION) };
    (list.iter().map(|(_, n)| n.clone()).collect(), list.iter().position(|(id, _)| *id == cur))
}

/// Sets the region to entry `i` of `choices()`; true when Windows took it and it reads back as set.
pub(crate) fn choose(i: usize) -> bool {
    let Some(&(id, _)) = all().get(i) else { return false };
    if unsafe { SetUserGeoID(id) } == 0 || unsafe { GetUserGeoID(GEOCLASS_NATION) } != id {
        return false;
    }
    // tell running programs the international settings changed, as Windows' own page does
    std::thread::spawn(|| {
        use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE};
        let what: Vec<u16> = "intl\0".encode_utf16().collect();
        unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, what.as_ptr() as isize, SMTO_ABORTIFHUNG, 2000, std::ptr::null_mut()) };
    });
    true
}

/// Windows' own Language & region page, for the regional format and everything past the Geo location.
/// Goes through the shared opener, which lends Explorer as shell when rust-explorer replaced it.
pub(crate) fn open_system() -> bool {
    winrust_common::settings::open_native_checked("ms-settings:regionlanguage")
}

#[cfg(test)]
mod tests {
    use super::sorted;

    #[test]
    fn regions_are_sorted_by_name_without_duplicates_or_blanks() {
        let v = vec![(45, "China (CN)".into()), (244, "United States (US)".into()), (45, "China (CN)".into()), (0, "Nowhere".into()), (75, "".into()), (122, "Japan (JP)".into())];
        assert_eq!(sorted(v), [(45, "China (CN)".into()), (122, "Japan (JP)".into()), (244, "United States (US)".into())]);
    }
}
