//! Windows' accessibility switches every self-drawn WinRust surface follows: "Animation effects"
//! (SPI_GETCLIENTAREAANIMATION; off = animations jump to their end state), "Transparency effects"
//! (EnableTransparency; off = glass goes solid) and high contrast (SPI_GETHIGHCONTRAST; on = solid
//! too, the user's contrast colours win). Cached about a second, like the language file: painters
//! may ask once per frame and button without a system call each time, and a change in Settings
//! shows up on the next frames.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(true);
static READ_AT: AtomicU64 = AtomicU64::new(0);
static TRANSPARENT: AtomicBool = AtomicBool::new(true);
static CONTRAST: AtomicBool = AtomicBool::new(false);
static GLASS_READ_AT: AtomicU64 = AtomicU64::new(0);

fn tick() -> u64 {
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

/// Whether Windows' animation effects are on.
pub fn enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let now = tick();
    let at = READ_AT.load(Relaxed);
    if at == 0 || now.saturating_sub(at) >= 1000 {
        let mut on = 1i32;
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut i32).cast(), 0) };
        ON.store(on != 0, Relaxed);
        READ_AT.store(now, Relaxed);
    }
    ON.load(Relaxed)
}

/// EnableTransparency as read: missing (never toggled) is Windows' default, on.
pub fn decide_transparency(v: Option<u32>) -> bool { v != Some(0) }

/// Glass must be solid when transparency is off or a contrast theme is on.
pub fn decide_solid(transparency: bool, high_contrast: bool) -> bool { !transparency || high_contrast }

fn glass_read() {
    use windows_sys::Win32::UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW},
    };
    let now = tick();
    let at = GLASS_READ_AT.load(Relaxed);
    if at != 0 && now.saturating_sub(at) < 1000 {
        return;
    }
    // claim the slot first: racing painters then read the last values, not the registry twice
    GLASS_READ_AT.store(now, Relaxed);
    let v = crate::reg::get_dword(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency");
    TRANSPARENT.store(decide_transparency(v), Relaxed);
    let mut c = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let on = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, c.cbSize, (&raw mut c).cast(), 0) != 0 && c.dwFlags & HCF_HIGHCONTRASTON != 0 };
    CONTRAST.store(on, Relaxed);
}

/// Whether Windows' transparency effects are on (default on).
pub fn transparency() -> bool { glass_read(); TRANSPARENT.load(Relaxed) }

/// Whether a high-contrast theme is on.
pub fn high_contrast() -> bool { glass_read(); CONTRAST.load(Relaxed) }

/// Whether glass surfaces must paint solid (no see-through, no flowing rim).
pub fn glass_solid() -> bool { decide_solid(transparency(), high_contrast()) }

#[cfg(test)]
mod tests {
    use super::{decide_solid, decide_transparency};

    #[test]
    fn transparency_defaults_on_and_solid_follows_either_switch() {
        assert!(decide_transparency(None), "never toggled: Windows' default is on");
        assert!(decide_transparency(Some(1)));
        assert!(!decide_transparency(Some(0)));
        assert!(!decide_solid(true, false));
        assert!(decide_solid(false, false), "transparency off: solid");
        assert!(decide_solid(true, true), "contrast theme: solid");
        assert!(decide_solid(false, true));
    }
}
