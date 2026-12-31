//! The wallpaper as the BMP the rust-explorer desktop paints (%LOCALAPPDATA%\rs-shell\wallpaper.bmp). rs-shell makes it at
//! sign-in; the desktop makes it again when the wallpaper changes while it runs (#188).
use std::{path::{Path, PathBuf}, ptr, time::SystemTime};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// GDI+ decodes any format it knows and saves a BMP (what the desktop paints without explorer's transcoder).
fn to_bmp(src: &str, dst: &Path) {
    use windows_sys::{core::GUID, Win32::Graphics::GdiPlus::*};
    const BMP: GUID = GUID { data1: 0x557C_F400, data2: 0x1A04, data3: 0x11D3, data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E] }; // image/bmp encoder
    unsafe {
        let (mut token, mut input): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
        input.GdiplusVersion = 1;
        if GdiplusStartup(&mut token, &input, ptr::null_mut()) != 0 {
            return;
        }
        let mut img = ptr::null_mut();
        if GdipLoadImageFromFile(wide(src).as_ptr(), &mut img) == 0 {
            GdipSaveImageToFile(img, wide(&dst.to_string_lossy()).as_ptr(), &BMP, ptr::null());
            GdipDisposeImage(img);
        }
        GdiplusShutdown(token);
    }
}

fn value() -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW};
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(r"Control Panel\Desktop").as_ptr(), wide("WallPaper").as_ptr(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len) };
    if r != 0 { return None; }
    buf.truncate((len as usize / 2).saturating_sub(1));
    Some(String::from_utf16_lossy(&buf)).filter(|s| !s.trim().is_empty())
}

/// The picture to show: the WallPaper value, else Explorer's own decoded copy (Spotlight, slideshow and a moved or deleted
/// source still leave it). None = a solid colour.
fn source() -> Option<PathBuf> {
    let transcoded = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Themes\TranscodedWallpaper"));
    value().map(PathBuf::from).into_iter().chain(transcoded).find(|p| p.is_file())
}

fn copy_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|b| PathBuf::from(b).join("rs-shell").join("wallpaper.bmp"))
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Sets the Windows desktop wallpaper to the given image file (any format GDI+ decodes).
pub fn set(path: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW};
    let w = wide(path);
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, w.as_ptr() as *mut _, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) != 0 }
}

/// Changes when another picture is chosen or the current one is rewritten.
pub fn stamp() -> (Option<PathBuf>, Option<SystemTime>) {
    let src = source();
    let time = src.as_deref().and_then(modified);
    (src, time)
}

/// Whether GDI+ can open the picture. One it cannot read would leave the desktop black.
pub fn readable(p: &Path) -> bool {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
        let (mut token, mut input): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
        input.GdiplusVersion = 1;
        if GdiplusStartup(&mut token, &input, ptr::null_mut()) != 0 {
            return false;
        }
        let mut img = ptr::null_mut();
        let ok = GdipLoadImageFromFile(wide(&p.to_string_lossy()).as_ptr(), &mut img) == 0;
        if ok { GdipDisposeImage(img); }
        GdiplusShutdown(token);
        ok
    }
}

const BACKGROUND: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers";

/// Windows is set to a desktop slideshow (0 = picture, 1 = solid colour, 2 = slideshow, 3 = Spotlight).
pub fn slideshow() -> bool {
    crate::reg::get_dword(BACKGROUND, "BackgroundType") == Some(2)
}

/// The user chose one picture: the slideshow must not replace it at its next turn (#1934).
pub fn end_slideshow() {
    if slideshow() { crate::reg::set_dword(BACKGROUND, "BackgroundType", 0); }
}

/// What the desktop shows: the common picture, then each screen's own, with the time each file was written.
pub type Stamps = Vec<(String, Option<PathBuf>, Option<SystemTime>)>;

/// Changes when `stamp` does, for the common picture or for a screen's own.
pub fn stamps() -> Stamps {
    let (src, time) = stamp();
    let own = screens().into_iter().map(|(key, p)| { let time = modified(&p); (key, Some(p), time) });
    [(String::new(), src, time)].into_iter().chain(own).collect()
}

/// `stamp` for the screen `key`: its own picture, else the common one (also when its own file is gone).
pub fn screen_stamp(key: &str) -> (Option<PathBuf>, Option<SystemTime>) {
    let own = screens().into_iter().find(|(k, p)| k.eq_ignore_ascii_case(key) && p.is_file());
    own.map_or_else(stamp, |(_, p)| { let time = modified(&p); (Some(p), time) })
}

/// The screens with a picture of their own: `monitor key<TAB>file`, one per line.
fn screens_file() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"WinRust\wallpaper-screens.txt"))
}

fn parse_screens(s: &str) -> Vec<(String, PathBuf)> {
    s.lines().filter_map(|l| l.split_once('\t')).filter(|(k, p)| !k.is_empty() && !p.is_empty()).map(|(k, p)| (k.to_owned(), PathBuf::from(p))).collect()
}

/// `list` with the picture `p` for the screen `key` (device paths do not keep their case the same everywhere).
fn with_screen(mut list: Vec<(String, PathBuf)>, key: &str, p: &Path) -> Vec<(String, PathBuf)> {
    list.retain(|(k, _)| !k.eq_ignore_ascii_case(key));
    list.push((key.to_owned(), p.to_owned()));
    list
}

pub fn screens() -> Vec<(String, PathBuf)> {
    screens_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|s| parse_screens(&s)).unwrap_or_default()
}

/// Gives the screen `key` a picture of its own; the other screens keep theirs.
pub fn set_screen(key: &str, p: &Path) -> std::io::Result<()> {
    let f = screens_file().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(f.parent().unwrap_or(&f))?;
    let list = with_screen(screens(), key, p);
    std::fs::write(f, list.iter().map(|(k, p)| format!("{k}\t{}\n", p.display())).collect::<String>())
}

/// Every screen shows the common picture again.
pub fn clear_screens() -> std::io::Result<()> {
    match screens_file().map(std::fs::remove_file) {
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The picture file as an HBITMAP the caller deletes. 0 = missing, or not a picture GDI+ reads.
pub fn bitmap(p: &Path) -> isize {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
        let (mut token, mut input): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
        input.GdiplusVersion = 1;
        if GdiplusStartup(&mut token, &input, ptr::null_mut()) != 0 {
            return 0;
        }
        let (mut img, mut bmp) = (ptr::null_mut(), ptr::null_mut());
        if GdipCreateBitmapFromFile(wide(&p.to_string_lossy()).as_ptr(), &mut img) == 0 {
            GdipCreateHBITMAPFromBitmap(img, &mut bmp, 0xFF00_0000);
            GdipDisposeImage(img.cast());
        }
        GdiplusShutdown(token);
        bmp as isize
    }
}

/// When the converted copy last changed (and its size): the desktop watches this so a conversion that
/// finishes after its first paint still replaces the picture it started with.
pub fn copy_stamp() -> Option<(SystemTime, u64)> {
    let dst = copy_path()?;
    let m = std::fs::metadata(&dst).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Whether the converted copy already shows `src`: same size and not older. `changed` (the picture was
/// just switched) always wins, even when the new file is older than the copy.
fn copy_fresh(changed: bool, dst: Option<(u64, Option<SystemTime>)>, src: (u64, Option<SystemTime>)) -> bool {
    !changed && dst.is_some_and(|(len, mtime)| len == src.0 && mtime >= src.1)
}

/// Whether the copy must be converted again from `src`.
fn needs_conversion(changed: bool, dst: Option<SystemTime>, src: Option<SystemTime>) -> bool {
    changed || dst.is_none() || dst < src
}

/// Puts `tmp` in place as `dst` in one rename, so the desktop never loads a half-written picture and the
/// previous one stays paintable while the next converts (the desktop now starts beside the conversion).
fn replace(tmp: &Path, dst: &Path) -> bool {
    if std::fs::rename(tmp, dst).is_ok() {
        return true;
    }
    // a reader may hold the old file for a moment: one retry after removing it
    let _ = std::fs::remove_file(dst);
    std::fs::rename(tmp, dst).is_ok()
}

/// Makes the BMP and returns the file to show. A failed conversion leaves no stale or missing path behind: the old code
/// then pointed Windows at a file that did not exist, and the desktop went black until the next reboot (#108, #111).
/// `changed`: the wallpaper was just switched, so the copy is stale even if the new picture is an older file.
pub fn bmp(changed: bool) -> Option<PathBuf> {
    let src = source()?;
    let dst = copy_path()?;
    // the system wallpaper may be our own copy (rs-shell sets it): removing it here would delete the source
    if src.to_string_lossy().eq_ignore_ascii_case(&dst.to_string_lossy()) {
        return Some(src);
    }
    std::fs::create_dir_all(dst.parent()?).ok()?;
    let tmp = dst.with_extension(format!("bmp.tmp-{}", std::process::id()));
    if src.extension().is_some_and(|e| e.eq_ignore_ascii_case("bmp")) {
        // already a BMP: copy it over only when it actually differs, not on every sign-in
        let meta = |p: &Path| std::fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()));
        let fresh = meta(&src).is_some_and(|s| copy_fresh(changed, meta(&dst), s));
        if !fresh && std::fs::copy(&src, &tmp).is_ok() {
            replace(&tmp, &dst);
        }
        let _ = std::fs::remove_file(&tmp);
        return Some(src);
    }
    if needs_conversion(changed, dst.is_file().then(|| modified(&dst)).flatten(), modified(&src)) {
        let _ = std::fs::remove_file(&tmp); // a crashed run's leftover: GDI+ will not overwrite it
        to_bmp(&src.to_string_lossy(), &tmp);
        if tmp.is_file() {
            replace(&tmp, &dst);
        }
        let _ = std::fs::remove_file(&tmp);
    }
    dst.is_file().then_some(dst)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_screen_keeps_one_picture_of_its_own() {
        use std::path::{Path, PathBuf};
        let list = super::parse_screens("A\tC:\\a b.png\r\nbroken line\n\tC:\\x.png\nB\tC:\\b.jpg\n");
        assert_eq!(list, [("A".to_owned(), PathBuf::from(r"C:\a b.png")), ("B".to_owned(), PathBuf::from(r"C:\b.jpg"))]);
        let list = super::with_screen(list, "a", Path::new(r"C:\new.png"));
        assert_eq!(list, [("B".to_owned(), PathBuf::from(r"C:\b.jpg")), ("a".to_owned(), PathBuf::from(r"C:\new.png"))]);
    }

    #[test]
    fn the_copy_is_redone_only_when_the_picture_actually_changed() {
        use std::time::{Duration, SystemTime};
        let (old, new) = (SystemTime::UNIX_EPOCH, SystemTime::UNIX_EPOCH + Duration::from_secs(60));
        // BMP source: same size, copy not older -> no copy on every sign-in
        assert!(super::copy_fresh(false, Some((10, Some(new))), (10, Some(old))));
        assert!(!super::copy_fresh(false, Some((10, Some(old))), (10, Some(new))), "source rewritten");
        assert!(!super::copy_fresh(false, Some((9, Some(new))), (10, Some(old))), "different picture, same name");
        assert!(!super::copy_fresh(false, None, (10, Some(old))), "no copy yet");
        assert!(!super::copy_fresh(true, Some((10, Some(new))), (10, Some(old))), "just switched: always redo");
        // conversion: missing or older copy, or a switch, converts; a current copy does not
        assert!(super::needs_conversion(false, None, Some(old)));
        assert!(super::needs_conversion(false, Some(old), Some(new)));
        assert!(super::needs_conversion(true, Some(new), Some(old)));
        assert!(!super::needs_conversion(false, Some(new), Some(old)));
        assert!(!super::needs_conversion(false, Some(old), Some(old)), "same instant: already converted");
    }

    #[test]
    fn a_missing_picture_gives_no_bitmap() {
        assert_eq!(super::bitmap(std::path::Path::new(r"C:\no such picture.png")), 0);
    }

    #[test]
    fn a_missing_picture_is_not_readable() {
        assert!(!super::readable(std::path::Path::new(r"C:\no such picture.png")));
    }

    #[test]
    fn converts_a_jpeg_to_bmp() {
        let src = r"C:\Windows\Web\Wallpaper\Windows\img0.jpg";
        if !std::path::Path::new(src).is_file() {
            return;
        }
        let dst = std::env::temp_dir().join("winrust-wallpaper-test.bmp");
        let _ = std::fs::remove_file(&dst);
        super::to_bmp(src, &dst);
        assert_eq!(&std::fs::read(&dst).unwrap()[..2], b"BM");
        let _ = std::fs::remove_file(dst);
    }
}
