//! External drag-and-drop payloads that carry no file paths — a browser link, a
//! dragged picture, plain text (WeChat/browser drags) — saved into the box's
//! folder as a real file: link -> `.url`, picture data -> `.png`/`.bmp`,
//! text -> `.txt`. Existing files are never overwritten (numbered names), and
//! a failed save says so. Path-carrying drops (CF_HDROP) and virtual files
//! (FileGroupDescriptor) keep the existing shell transfer in sh/drop.rs.

use super::*;
use std::io::Write as _;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{CF_DIB, CF_DIBV5, CF_UNICODETEXT, ReleaseStgMedium};

const MAX_IMAGE: usize = 64 * 1024 * 1024;
const MAX_TEXT: usize = 1024 * 1024;

fn fmt(cf: u16) -> FORMATETC {
    FORMATETC { cfFormat: cf, ptd: ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

fn registered(name: windows::core::PCWSTR) -> u16 {
    unsafe { windows::Win32::System::DataExchange::RegisterClipboardFormatW(name) as u16 }
}

fn has(data: &IDataObject, cf: u16) -> bool {
    cf != 0 && unsafe { data.QueryGetData(&fmt(cf)) } == windows::Win32::Foundation::S_OK
}

/// Read one HGLOBAL format as bytes. None = not offered or unreadable.
fn bytes(data: &IDataObject, cf: u16, cap: usize) -> Option<Vec<u8>> {
    if cf == 0 { return None; }
    unsafe {
        let mut med = data.GetData(&fmt(cf)).ok()?;
        let hg = med.u.hGlobal;
        let out = if hg.0.is_null() { None } else {
            let size = windows::Win32::System::Memory::GlobalSize(hg);
            let p = windows::Win32::System::Memory::GlobalLock(hg) as *const u8;
            let v = if p.is_null() || size == 0 || size > cap { None } else { Some(std::slice::from_raw_parts(p, size).to_vec()) };
            let _ = windows::Win32::System::Memory::GlobalUnlock(hg);
            v
        };
        ReleaseStgMedium(&mut med);
        out
    }
}

fn utf16_text(raw: &[u8]) -> String {
    let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&units).trim_end_matches('\0').trim().to_string()
}

/// True when the drag carries a link, picture data or text we can save, so the
/// drop target offers COPY over a box instead of refusing the drag.
pub(crate) fn has_box_data(data: &IDataObject) -> bool {
    has(data, registered(windows::core::w!("UniformResourceLocatorW")))
        || has(data, registered(windows::core::w!("PNG")))
        || has(data, CF_DIB.0) || has(data, CF_DIBV5.0)
        || has(data, CF_UNICODETEXT.0)
}

/// A single-token web address (what a dragged link carries). Pure.
fn is_url(s: &str) -> bool {
    let lower = s.to_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("ftp://"))
        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// File-name-safe stem for a saved link: host plus last path segment. Pure.
fn url_stem(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split('/').next().unwrap_or("");
    let last = rest.rsplit('/').next().unwrap_or("").split(['?', '#']).next().unwrap_or("");
    let raw = if last.is_empty() || last == host { host.to_string() } else { format!("{host} - {last}") };
    let stem: String = raw.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).take(60).collect();
    let stem = stem.trim().trim_end_matches('.').to_string();
    if stem.is_empty() { "Link".into() } else { stem }
}

/// Write `data` as `stem.ext` in `dir`, numbering `(2)`, `(3)`... instead of
/// ever overwriting. Returns the file made.
fn save_unique(dir: &Path, stem: &str, ext: &str, data: &[u8]) -> std::io::Result<PathBuf> {
    for n in 1..1000 {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") };
        let path = dir.join(name);
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(data)?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "too many same-name files"))
}

/// BMP file header for a DIB payload (BITMAPINFO + pixels), or None when the
/// payload is not a plausible DIB. Pure.
fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 { return None; }
    let header = u32::from_le_bytes(dib[0..4].try_into().ok()?) as usize;
    if !(40..=124).contains(&header) || header > dib.len() { return None; }
    let bit_count = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    let clr_used = u32::from_le_bytes(dib[32..36].try_into().ok()?) as usize;
    let colors = if bit_count <= 8 { if clr_used > 0 { clr_used } else { 1usize << bit_count } } else { clr_used };
    let masks = if compression == 3 && header == 40 { 12 } else { 0 }; // BI_BITFIELDS
    let data_off = 14 + header + colors * 4 + masks;
    if data_off >= 14 + dib.len() { return None; }
    let mut out = Vec::with_capacity(14 + dib.len());
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(data_off as u32).to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

fn say_fail(main: isize, what: &str) {
    warn(main as HWND, &tf!("Не удалось сохранить в коробку: {what}", "Couldn't save into the box: {what}", zh: "没能存进盒子：{what}", tw: "沒能存進盒子：{what}"));
}

/// Save a pathless drop into `dir`. None = not a payload we handle (the caller
/// falls through to the shell virtual-file transfer); Some(true) = saved;
/// Some(false) = ours but failed, already said out loud.
pub(crate) fn save_data_object(main: isize, data: &IDataObject, dir: &Path) -> Option<bool> {
    if !dir.is_dir() {
        say_fail(main, &dir.display().to_string());
        return Some(false);
    }
    // Picture data first: dragging an image also carries its page URL, and the
    // picture is what the user grabbed.
    if let Some(png) = bytes(data, registered(windows::core::w!("PNG")), MAX_IMAGE) {
        if png.starts_with(&[0x89, b'P', b'N', b'G']) {
            return Some(match save_unique(dir, "Image", "png", &png) {
                Ok(_) => true,
                Err(e) => { say_fail(main, &e.to_string()); false }
            });
        }
    }
    for cf in [CF_DIBV5.0, CF_DIB.0] {
        if let Some(dib) = bytes(data, cf, MAX_IMAGE) {
            return Some(match dib_to_bmp(&dib).and_then(|bmp| save_unique(dir, "Image", "bmp", &bmp).ok()) {
                Some(_) => true,
                None => { say_fail(main, t!("данные картинки не распознаны", "the picture data was not recognized", zh: "图片数据认不出来", tw: "圖片資料認不出來")); false }
            });
        }
    }
    let url = bytes(data, registered(windows::core::w!("UniformResourceLocatorW")), MAX_TEXT).map(|b| utf16_text(&b))
        .filter(|s| is_url(s))
        .or_else(|| bytes(data, registered(windows::core::w!("UniformResourceLocator")), MAX_TEXT)
            .map(|b| String::from_utf8_lossy(&b).trim_end_matches('\0').trim().to_string()).filter(|s| is_url(s)));
    let text = bytes(data, CF_UNICODETEXT.0, MAX_TEXT).map(|b| utf16_text(&b)).filter(|s| !s.is_empty());
    if let Some(url) = url.or_else(|| text.clone().filter(|s| is_url(s))) {
        let body = format!("[InternetShortcut]\r\nURL={url}\r\n");
        return Some(match save_unique(dir, &url_stem(&url), "url", body.as_bytes()) {
            Ok(_) => true,
            Err(e) => { say_fail(main, &e.to_string()); false }
        });
    }
    if let Some(text) = text {
        return Some(match save_unique(dir, "Text", "txt", text.as_bytes()) {
            Ok(_) => true,
            Err(e) => { say_fail(main, &e.to_string()); false }
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_detection_and_stem() {
        assert!(is_url("https://example.com/a b".trim_end_matches(" b")));
        assert!(!is_url("https://example.com/a b"));
        assert!(!is_url("just some text"));
        assert_eq!(url_stem("https://example.com/news/story.html?x=1"), "example.com - story.html");
        assert_eq!(url_stem("https://example.com/"), "example.com");
    }

    #[test]
    fn dib_wraps_into_bmp() {
        let mut dib = vec![0u8; 40 + 16];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[14..16].copy_from_slice(&32u16.to_le_bytes());
        let bmp = dib_to_bmp(&dib).unwrap();
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 54);
        assert!(dib_to_bmp(&[1, 2, 3]).is_none());
    }

    #[test]
    fn save_unique_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("rx-boxdrop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let a = save_unique(&dir, "Image", "png", b"one").unwrap();
        let b = save_unique(&dir, "Image", "png", b"two").unwrap();
        assert_ne!(a, b);
        assert_eq!(fs::read(&a).unwrap(), b"one");
        assert_eq!(fs::read(&b).unwrap(), b"two");
        let _ = fs::remove_dir_all(&dir);
    }
}
