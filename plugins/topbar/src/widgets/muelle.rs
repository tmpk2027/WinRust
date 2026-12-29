//! Muelle extras that ride the once-a-second widget poll: the break reminder, wallpaper rotation
//! and the accessory low-battery note. Each is off by default and stops dead when switched off.
use super::*;
use std::sync::Mutex;

const BREAK_AFTER_SECS: u32 = 45 * 60;
const ROTATE_SECS: u64 = 30 * 60;

/// Active seconds since the last real break (5 idle minutes reset the count), pure for tests.
fn break_step(active: u32, idle_secs: u32) -> (u32, bool) {
    if idle_secs >= 300 {
        return (0, false);
    }
    if idle_secs >= 60 {
        return (active, false);
    }
    let next = active + 1;
    if next >= BREAK_AFTER_SECS { (0, true) } else { (next, false) }
}

pub(super) fn idle_secs() -> u32 {
    unsafe {
        let mut info: LASTINPUTINFO = zeroed();
        info.cbSize = size_of::<LASTINPUTINFO>() as u32;
        if GetLastInputInfo(&mut info) == 0 {
            return 0;
        }
        (GetTickCount64() as u32).wrapping_sub(info.dwTime) / 1000
    }
}

/// Called from `widgets::poll` (once a second). Cheap when everything is off.
pub(super) fn tick() {
    static ACTIVE: Mutex<u32> = Mutex::new(0);
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if crate::opt(Opt::BreakRemind) != 0 {
        let mut active = ACTIVE.lock().unwrap();
        let (next, due) = break_step(*active, idle_secs());
        *active = next;
        drop(active);
        if due {
            let msg = t!("Пора отдохнуть: 45 минут за компьютером", "Time for a break: 45 minutes at the computer", zh: "休息一下吧：已经连续用了 45 分钟", tw: "休息一下吧：已經連續用了 45 分鐘", es: "Hora de descansar: 45 minutos frente al ordenador", uk: "Час відпочити: 45 хвилин за комп'ютером");
            if island::alerting() { island::remind(msg); } else { unsafe { crate::shot::say(crate::BAR.load(std::sync::atomic::Ordering::Relaxed) as HWND, msg.to_string()); } }
        }
    } else { *ACTIVE.lock().unwrap() = 0; }
    if crate::opt(Opt::WallpaperRotate) == 0 { *LAST.lock().unwrap() = None; }
    if crate::opt(Opt::WallpaperRotate) != 0 {
        let mut last = LAST.lock().unwrap();
        let due = last.is_some_and(|at| at.elapsed().as_secs() >= ROTATE_SECS);
        if last.is_none() || due {
            *last = Some(std::time::Instant::now());
            drop(last);
            if due {
                cycle_wallpaper();
            }
        }
    }
    // Accessory low battery: once per device under 15%, and the NoLowBattery switch turns it off.
    static WARNED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let low: Vec<String> = if crate::opt(Opt::NoLowBattery) != 0 || crate::opt(Opt::NoDevBat) != 0 { Vec::new() } else { crate::devbat::list().into_iter()
        .filter(|d| d.pct < 15)
        .map(|d| format!("{} {}%", d.name, d.pct)).collect() };
    let mut warned = WARNED.lock().unwrap();
    for item in &low {
        let name = item.rsplit_once(' ').map_or(item.as_str(), |(n, _)| n);
        if !warned.iter().any(|w| w == name) {
            warned.push(name.to_string());
            island::toast(&format!("🔋 {item}"));
        }
    }
    warned.retain(|w| low.iter().any(|item| item.starts_with(w.as_str())));
}

#[cfg(test)]
mod tests {
    use super::break_step;
    #[test]
    fn break_counts_active_time_only() {
        assert_eq!(break_step(10, 0), (11, false));
        assert_eq!(break_step(10, 120), (10, false), "away a little: paused, not reset");
        assert_eq!(break_step(10, 400), (0, false), "a real break resets");
        assert_eq!(break_step(45 * 60 - 1, 0), (0, true));
    }
}
