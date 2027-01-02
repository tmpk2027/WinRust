//! Launchpad: a full-screen app grid (Ctrl+Alt+L), after Lumedesktop's idea, our own code.
//! The apps and icons are Start's own list and icon cache (`fly::pad_apps`), never a second
//! enumeration; typing filters with Start's ranking, arrows/Enter/click launch, Esc or a click
//! on the air around the grid closes. A failure here only closes the grid, never the bar.

use super::*;
use std::sync::Once;

mod grid;
mod ime;
mod paint;

pub(crate) const MSG: u32 = WM_APP + 93; // posted by the keyboard hook: open/close the grid (Ctrl+Alt+L)
const TIMER: usize = 1; // icon arrivals, the opening fade and the search pill's flowing line

thread_local! {
    static HW: Cell<HWND> = const { Cell::new(null_mut()) };
    static APPS: RefCell<Vec<fly::PadApp>> = const { RefCell::new(Vec::new()) };
    static VIEW: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) }; // indices into APPS, as shown
    static QUERY: RefCell<String> = const { RefCell::new(String::new()) };
    static SEL: Cell<usize> = const { Cell::new(0) };
    static HOVER: Cell<Option<usize>> = const { Cell::new(None) };
    static SCROLL: Cell<usize> = const { Cell::new(0) }; // first shown row
    static SIZE: Cell<(i32, i32)> = const { Cell::new((0, 0)) }; // client size, unscaled px
    static OPEN_AT: Cell<u64> = const { Cell::new(0) }; // for the opening fade
    static TICKS: Cell<u32> = const { Cell::new(0) };
    static DEACT_PENDING: Cell<bool> = const { Cell::new(false) }; // lost activation inside the open grace: re-check, do not flash-close
}

/// Open the grid, or close it if it is open (the shortcut, the settings row).
pub(crate) fn toggle() {
    unsafe {
        let hw = HW.get();
        if !hw.is_null() && IsWindowVisible(hw) != 0 {
            close();
        } else {
            show();
        }
    }
}

unsafe fn close() {
    let hw = HW.get();
    if !hw.is_null() {
        KillTimer(hw, TIMER);
        ShowWindow(hw, SW_HIDE);
    }
}

unsafe fn show() {
    static REG: Once = Once::new();
    let cls = wide("topbar_launchpad");
    REG.call_once(|| {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(null()), hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: cls.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
    });
    fly::close_now(); // Start and the grid never stack
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
    // the monitor under the pointer, whole: the grid is the screen for a moment
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon, &mut mi) == 0 {
        return;
    }
    let r = mi.rcMonitor;
    let mut hw = HW.get();
    if hw.is_null() {
        hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, cls.as_ptr(), null(), WS_POPUP,
            r.left, r.top, r.right - r.left, r.bottom - r.top, null_mut(), null_mut(), GetModuleHandleW(null()), null());
        if hw.is_null() {
            return;
        }
        HW.set(hw);
    }
    // Start's list, refreshed off-thread when it is missing or a minute old (as Start itself does)
    static LAST_LOAD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stale = now_ms().saturating_sub(LAST_LOAD.load(Relaxed)) >= 60_000;
    if APPS.with_borrow(|a| a.is_empty()) || stale {
        LAST_LOAD.store(now_ms(), Relaxed);
        crate::shared::spawn(fly::load_apps);
    }
    APPS.set(fly::pad_apps());
    QUERY.with_borrow_mut(|q| q.clear());
    ime::reset();
    SEL.set(0);
    HOVER.set(None);
    SCROLL.set(0);
    TICKS.set(0);
    refilter();
    let scale = display_scale().max(0.5);
    SIZE.set((((r.right - r.left) as f32 / scale) as i32, ((r.bottom - r.top) as f32 / scale) as i32));
    OPEN_AT.set(now_ms());
    DEACT_PENDING.set(false);
    let fade = winrust_common::motion::enabled();
    SetLayeredWindowAttributes(hw, 0, if fade { 0 } else { 255 }, LWA_ALPHA);
    SetWindowPos(hw, HWND_TOPMOST, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_SHOWWINDOW);
    force_fg(hw);
    SetFocus(hw);
    SetTimer(hw, TIMER, 40, None);
    InvalidateRect(hw, null(), 0);
}

fn refilter() {
    let view = APPS.with_borrow(|apps| QUERY.with_borrow(|q| grid::rank(apps, q)));
    VIEW.set(view);
    SEL.set(0);
    SCROLL.set(0);
}

/// Launch view row `i` and close; a store app counts its launch by name, like Start.
unsafe fn launch(i: usize) {
    let app = VIEW.with_borrow(|v| v.get(i).copied()).and_then(|ai| APPS.with_borrow(|a| a.get(ai).map(|a| (a.name.clone(), a.path.clone(), a.is_store))));
    if let Some((name, path, is_store)) = app {
        close();
        if is_store {
            bump_name(&name);
        }
        open(&path);
    }
}

/// (cols, visible rows, origin) for the current size and view.
fn layout() -> (usize, usize, i32, i32) {
    let (w, h) = SIZE.get();
    let cols = grid::cols(w);
    let rows = grid::rows(h);
    let n = VIEW.with_borrow(|v| v.len());
    let shown = rows.min(n.div_ceil(cols).max(1));
    let (ox, oy) = grid::origin(w, h, cols, shown);
    (cols, rows, ox, oy)
}

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = ime::message(hw, msg, wp, lp) {
        return r;
    }
    // composing: Enter/Esc/arrows are the IME's, not launch/close/move
    if msg == WM_KEYDOWN && winrust_common::ime::key_belongs_to_ime(ime::composing() || winrust_common::ime::composing(hw), wp as u32) {
        return DefWindowProcW(hw, msg, wp, lp);
    }
    match msg {
        WM_PAINT => paint::paint(hw),
        WM_ERASEBKGND => return 1,
        WM_TIMER if wp == TIMER => on_timer(hw),
        WM_KEYDOWN | WM_SYSKEYDOWN => on_key(hw, wp as u16),
        WM_CHAR => on_char(hw, wp as u32),
        WM_MOUSEMOVE => on_move(hw, lp),
        WM_LBUTTONDOWN => on_click(hw, lp),
        WM_MOUSEWHEEL => on_wheel(hw, wp),
        WM_ACTIVATE if wp & 0xFFFF == 0 => {
            // WA_INACTIVE: clicked away — unless the grid only just opened and the foreground is
            // still settling (the shortcut / bar click that opened it): reclaim and let the timer
            // close it after the grace if it is still not in front, instead of flashing shut
            if now_ms().saturating_sub(OPEN_AT.get()) < 1200 {
                DEACT_PENDING.set(true);
                force_fg(hw);
                SetFocus(hw);
            } else {
                close();
            }
        }
        WM_DESTROY => HW.set(null_mut()),
        _ => return DefWindowProcW(hw, msg, wp, lp),
    }
    0
}

/// 40 ms while open: the opening fade (ease-out, 200 ms), icons landing from Start's cache, a
/// late app list, and the search pill's flowing line (only its rect is invalidated). With
/// Windows animations off there is no fade and no flow; the timer then only waits for icons
/// and stops once they are in.
unsafe fn on_timer(hw: HWND) {
    if DEACT_PENDING.get() && now_ms().saturating_sub(OPEN_AT.get()) >= 1200 {
        DEACT_PENDING.set(false);
        if GetForegroundWindow() != hw {
            close();
            return;
        }
    }
    let ticks = TICKS.get() + 1;
    TICKS.set(ticks);
    let motion = winrust_common::motion::enabled();
    if motion {
        let t = (now_ms().saturating_sub(OPEN_AT.get()) as f32 / 200.0).min(1.0);
        SetLayeredWindowAttributes(hw, 0, (255.0 * (1.0 - (1.0 - t).powi(3))) as u8, LWA_ALPHA);
    }
    let mut dirty = fly::drain_ready_icons();
    if ticks == 15 && APPS.with_borrow(|a| a.is_empty()) {
        APPS.set(fly::pad_apps()); // the background load landed after we opened empty
        refilter();
        dirty = true;
    }
    if dirty {
        InvalidateRect(hw, null(), 0);
    } else if motion {
        let (w, _) = SIZE.get();
        let pill = paint::search_rect(w);
        let r = RECT { left: sc(pill.0), top: sc(pill.1), right: sc(pill.2), bottom: sc(pill.3) };
        InvalidateRect(hw, &r, 0);
    }
    if !motion && ticks > 75 {
        KillTimer(hw, TIMER); // icons had 3 s; nothing left to animate
    }
}

unsafe fn on_key(hw: HWND, vk: u16) {
    let (cols, rows, _, _) = layout();
    let n = VIEW.with_borrow(|v| v.len());
    let arrow = match vk {
        VK_LEFT => Some(0), VK_RIGHT => Some(1), VK_UP => Some(2), VK_DOWN => Some(3),
        _ => None,
    };
    match vk {
        VK_ESCAPE => close(),
        VK_RETURN => launch(SEL.get()),
        VK_BACK => {
            QUERY.with_borrow_mut(|q| { q.pop(); });
            refilter();
            InvalidateRect(hw, null(), 0);
        }
        VK_PRIOR | VK_NEXT => { // PageUp / PageDown: a screenful of rows
            let (sel, scroll) = grid::arrow(if vk == VK_PRIOR { 2 } else { 3 }, SEL.get(), SCROLL.get(), cols, rows, n);
            let step = rows.saturating_sub(1) * cols;
            let sel = if vk == VK_PRIOR { sel.saturating_sub(step) } else { (sel + step).min(n.saturating_sub(1)) };
            SEL.set(sel);
            SCROLL.set(scroll);
            InvalidateRect(hw, null(), 0);
        }
        _ if arrow.is_some() => {
            let (sel, scroll) = grid::arrow(arrow.unwrap(), SEL.get(), SCROLL.get(), cols, rows, n);
            SEL.set(sel);
            SCROLL.set(scroll);
            InvalidateRect(hw, null(), 0);
        }
        _ => {}
    }
}

unsafe fn on_char(hw: HWND, ch: u32) {
    if let Some(c) = char::from_u32(ch) && !c.is_control() {
        QUERY.with_borrow_mut(|q| q.push(c));
        refilter();
        InvalidateRect(hw, null(), 0);
    }
}

fn point(lp: LPARAM) -> (i32, i32) {
    let scale = display_scale().max(0.5);
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
    ((x as f32 / scale) as i32, (y as f32 / scale) as i32)
}

unsafe fn on_move(hw: HWND, lp: LPARAM) {
    let (x, y) = point(lp);
    let (cols, _, ox, oy) = layout();
    let n = VIEW.with_borrow(|v| v.len());
    let hit = grid::at(x, y, cols, SCROLL.get(), ox, oy, n);
    if hit != HOVER.get() {
        HOVER.set(hit);
        if let Some(i) = hit {
            SEL.set(i);
        }
        InvalidateRect(hw, null(), 0);
    }
}

unsafe fn on_click(hw: HWND, lp: LPARAM) {
    let (x, y) = point(lp);
    let (cols, _, ox, oy) = layout();
    let n = VIEW.with_borrow(|v| v.len());
    match grid::at(x, y, cols, SCROLL.get(), ox, oy, n) {
        Some(i) => launch(i),
        None => close(), // the air around the grid
    }
    let _ = hw;
}

unsafe fn on_wheel(hw: HWND, wp: WPARAM) {
    let delta = (wp >> 16) as i16 as i32;
    let (cols, rows, _, _) = layout();
    let n = VIEW.with_borrow(|v| v.len());
    let max_scroll = n.div_ceil(cols).saturating_sub(rows);
    let scroll = if delta > 0 { SCROLL.get().saturating_sub(1) } else { (SCROLL.get() + 1).min(max_scroll) };
    if scroll != SCROLL.get() {
        SCROLL.set(scroll);
        InvalidateRect(hw, null(), 0);
    }
}
