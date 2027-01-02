//! rust-settings: the brightness of the display the rows act on. A laptop's own panel answers through its driver
//! (`winrust_common::brightness`), a monitor on a cable through DDC/CI (dxva2). DDC/CI takes tens of milliseconds a call,
//! so reads and writes run in a thread and a drag only sends the newest level.

use super::display;
use std::sync::{
    Mutex,
    atomic::{AtomicI32, Ordering::Relaxed},
};
use windows_sys::Win32::{Devices::Display::*, Graphics::Gdi::HMONITOR};
use winrust_common::brightness;

static LEVEL: AtomicI32 = AtomicI32::new(-1); // percent; -1: this display has no brightness to set
/// (the writer is running, the level it has to write next)
static NEXT: Mutex<(bool, Option<(Screen, u8)>)> = Mutex::new((false, None));
static PREV: AtomicI32 = AtomicI32::new(-1); // shown level before the pending write, to restore on refusal

#[derive(Clone, Copy)]
enum Screen {
    Panel,
    Monitor(isize),
}

fn screen() -> Screen {
    if display::internal() { Screen::Panel } else { Screen::Monitor(display::handle() as isize) }
}

/// The level in percent of (min, current, max) as a monitor reports them.
fn percent(min: u32, cur: u32, max: u32) -> Option<u8> {
    (max > min).then(|| ((cur.clamp(min, max) - min) * 100 / (max - min)) as u8)
}

/// Runs `f` with the first physical monitor behind `m` that answers, and its brightness range.
fn ddc<T>(m: isize, f: impl Fn(&PHYSICAL_MONITOR, (u32, u32, u32)) -> Option<T>) -> Option<T> {
    unsafe {
        let (m, mut n) = (m as HMONITOR, 0);
        if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n) == 0 || n == 0 {
            return None;
        }
        let mut all = vec![std::mem::zeroed::<PHYSICAL_MONITOR>(); n as usize];
        if GetPhysicalMonitorsFromHMONITOR(m, n, all.as_mut_ptr()) == 0 {
            return None;
        }
        let r = all.iter().find_map(|pm| {
            let (mut min, mut cur, mut max) = (0, 0, 0);
            let h = std::ptr::addr_of!(pm.hPhysicalMonitor).read_unaligned();
            (GetMonitorBrightness(h, &mut min, &mut cur, &mut max) != 0).then(|| f(pm, (min, cur, max))).flatten()
        });
        DestroyPhysicalMonitors(n, all.as_ptr());
        r
    }
}

fn read(s: Screen) -> Option<u8> {
    match s {
        Screen::Panel => brightness::panel(),
        Screen::Monitor(m) => ddc(m, |_, (min, cur, max)| percent(min, cur, max)),
    }
}

fn write(s: Screen, v: u8) -> bool {
    match s {
        Screen::Panel => brightness::set_panel(v),
        Screen::Monitor(m) => ddc(m, |pm, (min, _, max)| unsafe {
            let h = std::ptr::addr_of!(pm.hPhysicalMonitor).read_unaligned();
            (SetMonitorBrightness(h, min + (max - min) * u32::from(v) / 100) != 0).then_some(())
        }).is_some(),
    }
}

/// The level to show after a write: the new one when it landed, else the one read back
/// (or the previous shown level when even the read fails) — never a refused level.
pub(crate) fn shown_after(want: u8, landed: bool, read_back: Option<u8>, previous: i32) -> i32 {
    if landed { i32::from(want) } else { read_back.map_or(previous, i32::from) }
}

/// 0.0..=1.0 as last read or set; None: no such control.
pub fn level() -> Option<f32> {
    u8::try_from(LEVEL.load(Relaxed)).ok().map(|v| f32::from(v) / 100.0)
}

/// Reads the level again in a thread; `done` runs only when it changed.
pub fn refresh(done: impl FnOnce() + Send + 'static) {
    let s = screen();
    std::thread::spawn(move || {
        let v = read(s).map_or(-1, i32::from);
        // a level being written right now is newer than the one read
        if !NEXT.lock().is_ok_and(|n| n.0) && LEVEL.swap(v, Relaxed) != v {
            done();
        }
    });
}

pub fn set(v: f32) {
    let v = (v * 100.0).round().clamp(1.0, 100.0) as u8; // never a black screen
    let previous = LEVEL.swap(i32::from(v), Relaxed);
    if previous == i32::from(v) {
        return;
    }
    PREV.store(previous, Relaxed);
    let Ok(mut n) = NEXT.lock() else { return };
    n.1 = Some((screen(), v));
    if !std::mem::replace(&mut n.0, true) {
        std::thread::spawn(|| {
            loop {
                let job = NEXT.lock().ok().and_then(|mut n| {
                    n.0 = n.1.is_some();
                    n.1.take()
                });
                let Some((s, v)) = job else { return };
                let landed = write(s, v);
                if !landed && NEXT.lock().is_ok_and(|n| n.1.is_none()) {
                    // refused and nothing newer queued: the slider goes back to the real level
                    LEVEL.store(shown_after(v, false, read(s), PREV.load(Relaxed)), Relaxed);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::percent;

    #[test]
    fn a_refused_brightness_write_restores_the_shown_level() {
        assert_eq!(super::shown_after(80, true, Some(80), 40), 80);
        assert_eq!(super::shown_after(80, false, Some(40), 40), 40);
        assert_eq!(super::shown_after(80, false, None, 40), 40);
        assert_eq!(super::shown_after(80, false, None, -1), -1);
    }

    #[test]
    fn a_monitors_own_range_reads_in_percent() {
        assert_eq!(percent(0, 72, 100), Some(72));
        assert_eq!(percent(10, 60, 110), Some(50));
        assert_eq!(percent(0, 999, 255), Some(100));
        assert_eq!(percent(0, 0, 0), None); // a monitor that answers nonsense has no slider
    }
}
