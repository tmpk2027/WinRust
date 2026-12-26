//! The disk widget's reading: the system drive's used share.

use std::sync::Mutex;

/// The system drive's used share ("C: 72%"), read at most once in 30 s: the share moves slowly and
/// `own` runs every second. None when Windows cannot tell (and nothing was read before).
pub(super) fn disk_text() -> Option<String> {
    static LAST: Mutex<Option<(std::time::Instant, String)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, s)) = &*last && at.elapsed() < std::time::Duration::from_secs(30) {
        return Some(s.clone());
    }
    let drive = std::env::var("SystemDrive").ok().filter(|d| d.len() == 2 && d.as_bytes()[1] == b':' && d.as_bytes()[0].is_ascii_alphabetic()).unwrap_or_else(|| "C:".into());
    let (mut free, mut total) = (0u64, 0u64);
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(crate::wide(&format!(r"{drive}\")).as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    if ok == 0 || total == 0 {
        return last.as_ref().map(|(_, s)| s.clone()); // a failed read keeps the old value
    }
    let s = format!("{} {}%", drive.to_ascii_uppercase(), ((total - free.min(total)) * 100 + total / 2) / total);
    *last = Some((std::time::Instant::now(), s.clone()));
    Some(s)
}

/// Whether a built-in pill's text is the disk pill's ("C: 72%", any drive letter).
pub(super) fn is_disk_text(s: &str) -> bool {
    s.as_bytes().get(1) == Some(&b':') && s.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
}
