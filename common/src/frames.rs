//! Animation frames paced by the screen: a `WM_TIMER` after the next composed frame instead of a `SetTimer` of
//! 15 or 16 ms, which beats against 120 / 144 / 165 Hz and shows as judder.
//!
//! `next` is one-shot: a step that still moves asks again. Animations must move by elapsed time, not per call.
// shortcut: DwmFlush follows the primary monitor's rate; a faster second monitor needs its own vblank wait.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer, WM_TIMER};

static WAITING: Mutex<Vec<(isize, usize)>> = Mutex::new(Vec::new());
static WAKE: Condvar = Condvar::new();

/// One `WM_TIMER` with `wparam == id` for `h` after the next frame; a `SetTimer` of the same id is stopped.
/// Call it on the window's own thread.
///
/// # Safety
/// `h` is a window of the calling thread.
pub unsafe fn next(h: HWND, id: usize) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if !RUNNING.swap(true, Relaxed) && std::thread::Builder::new().spawn(pace).is_err() {
        RUNNING.store(false, Relaxed); // out of memory: an ordinary timer this time, and try again on the next frame
        unsafe { SetTimer(h, id, 16, None) };
        return;
    }
    unsafe { KillTimer(h, id) };
    let mut q = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    if !q.contains(&(h as isize, id)) {
        q.push((h as isize, id));
        WAKE.notify_one();
    }
}

/// How long to wait before the next frame when there is no composition to wait for. A fixed 4 ms
/// here meant every running animation repainted ~250 times a second all the while the display
/// was off, so the machine (and the pointer, once the display came back) stayed busy with work
/// nobody could see. Back off to a calm 10 fps instead (the first frame after wake waits at
/// most that 100 ms, and the wake settle covers it); a real composed frame resets it.
fn idle_backoff(prev_ms: u64, composed: bool) -> u64 {
    if composed { 4 } else { (prev_ms * 2).clamp(4, 100) }
}

fn pace() {
    let mut backoff_ms = 4;
    loop {
        let q = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        drop(WAKE.wait_while(q, |q| q.is_empty()));
        let t = Instant::now();
        // no composition to wait for (display off, remote session): it returns at once, do not spin.
        // But a call made just before vblank also returns in under 1 ms on a live display:
        // that is a composed frame, not a dead one — retry once before backing off, or
        // high-refresh animations stalled into the backoff sleep and juddered.
        let mut composed = unsafe { DwmFlush() } >= 0 && t.elapsed() >= Duration::from_millis(1);
        if !composed && unsafe { DwmFlush() } >= 0 && t.elapsed() >= Duration::from_millis(2) {
            composed = true;
        }
        if !composed {
            std::thread::sleep(Duration::from_millis(backoff_ms));
        }
        backoff_ms = idle_backoff(backoff_ms, composed);
        let due = std::mem::take(&mut *WAITING.lock().unwrap_or_else(|e| e.into_inner()));
        for (h, id) in due {
            unsafe { PostMessageW(h as HWND, WM_TIMER, id, 0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW};

    #[test]
    fn no_composition_backs_off_instead_of_spinning() {
        let mut ms = 4;
        for want in [8, 16, 32, 64, 100, 100] {
            ms = idle_backoff(ms, false);
            assert_eq!(ms, want);
        }
        assert_eq!(idle_backoff(ms, true), 4, "the display is back: full frame rate again");
    }

    #[test]
    fn next_posts_one_timer_message() {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        unsafe {
            let h = CreateWindowExW(0, class.as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            assert!(!h.is_null());
            next(h, 7);
            next(h, 7); // asked twice before the frame: still one
            let (mut m, mut got, t): (MSG, _, _) = (std::mem::zeroed(), 0, Instant::now());
            while t.elapsed() < Duration::from_millis(300) {
                while PeekMessageW(&mut m, h, WM_TIMER, WM_TIMER, PM_REMOVE) != 0 {
                    assert_eq!(m.wParam, 7);
                    got += 1;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            DestroyWindow(h);
            // two only if the frame came between the two calls
            assert!((1..=2).contains(&got), "{got}");
        }
    }
}
