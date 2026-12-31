//! Full-screen demo whiteboard (SnowAir's idea, own code: its Ling dependency is unpublished).
//! A colour-keyed canvas over the monitor the pointer is on (transparent = draw over the desktop,
//! or white / black / a picture), plus a separate toolbar window that stays clickable while the
//! canvas lets the mouse through. Recording reuses `rec.rs` on the whole monitor.
//! Repaints are partial: a stroke segment or an erased stroke invalidates only its own box.

mod act;
mod model;
mod paint;

use act::{canvas_down, canvas_move, canvas_up, do_act, hit, key};
use paint::{bar_size, paint_bar, paint_canvas};

use super::*;
use model::{Board, Stroke};
use windows_sys::Win32::Graphics::GdiPlus::{GdipDisposeImage, GpImage};

const KEY: u32 = rgb(1, 2, 3); // the transparent colour; no pen colour equals it
const COLORS: [u32; 6] = [rgb(255, 59, 48), rgb(255, 149, 0), rgb(52, 199, 89), rgb(0, 122, 255), rgb(20, 20, 20), rgb(255, 255, 255)];
const WIDTHS: [i32; 3] = [3, 6, 12];
static OPEN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq)]
enum Bg {
    Clear,
    White,
    Black,
    Image,
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Pen,
    Eraser,
    Color(usize),
    Width,
    Undo,
    Clear,
    Bg,
    Image,
    Pass,
    Snap,
    Rec,
    Close,
}

struct Bd {
    mon: RECT, // the monitor, physical pixels
    scale: f32,
    board: Board,
    bg: Bg,
    img: *mut GpImage,
    eraser: bool,
    color: usize,
    width: usize,
    pass: bool,
    drawing: Option<Stroke>,
    erase_before: Option<Vec<Stroke>>,
    status: String,
    bar: HWND,
    font: HFONT,
}

thread_local! {
    static BD: RefCell<Option<Bd>> = const { RefCell::new(None) };
}

/// Open the board on its own thread (from the snip toolbar or `topbar --board`).
pub(crate) fn start() {
    crate::shared::spawn_one(&OPEN, || unsafe { run() });
}

pub(crate) unsafe fn run() {
    windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(-4isize as _);
    let mut p = POINT { x: 0, y: 0 };
    GetCursorPos(&mut p);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
        return;
    }
    let mon = mi.rcMonitor;
    let scr = GetDC(null_mut());
    let scale = (GetDeviceCaps(scr, LOGPIXELSX as i32) as f32 / 96.0).max(1.0);
    ReleaseDC(null_mut(), scr);
    let font = CreateFontW(-((13.0 * scale).round() as i32), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, crate::wide(ui_face()).as_ptr());
    BD.set(Some(Bd {
        mon,
        scale,
        board: Board::default(),
        bg: Bg::Clear,
        img: null_mut(),
        eraser: false,
        color: 0,
        width: 1,
        pass: false,
        drawing: None,
        erase_before: None,
        status: String::new(),
        bar: null_mut(),
        font,
    }));
    let hi = GetModuleHandleW(null());
    for (name, cursor) in [("WinRustBoard", IDC_CROSS), ("WinRustBoardBar", IDC_ARROW)] {
        let cls = crate::wide(name);
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = hi;
        wc.hCursor = LoadCursorW(null_mut(), cursor);
        wc.lpszClassName = cls.as_ptr();
        RegisterClassW(&wc); // 0 when it exists already: fine
    }
    let cls = crate::wide("WinRustBoard");
    let hw = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
        cls.as_ptr(),
        null(),
        WS_POPUP | WS_VISIBLE,
        mon.left,
        mon.top,
        mon.right - mon.left,
        mon.bottom - mon.top,
        null_mut(),
        null_mut(),
        hi,
        null(),
    );
    if hw.is_null() {
        BD.set(None);
        DeleteObject(font);
        return;
    }
    SetLayeredWindowAttributes(hw, KEY, 255, LWA_COLORKEY);
    let (bw, bh) = bar_size(scale);
    let bar_cls = crate::wide("WinRustBoardBar");
    let bar = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        bar_cls.as_ptr(),
        null(),
        WS_POPUP | WS_VISIBLE,
        mon.left + ((mon.right - mon.left) - bw) / 2,
        mon.top + (12.0 * scale) as i32,
        bw,
        bh,
        null_mut(),
        null_mut(),
        hi,
        null(),
    );
    BD.with_borrow_mut(|s| {
        if let Some(b) = s.as_mut() {
            b.bar = bar;
        }
    });
    crate::force_fg(hw);
    SetTimer(bar, 1, 500, None); // the Record label follows rec::running()
    let mut m: MSG = zeroed();
    while winrust_common::msg::next(&mut m) {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    if let Some(b) = BD.take() {
        if !b.img.is_null() {
            GdipDisposeImage(b.img);
        }
        DeleteObject(b.font);
    }
}

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let is_bar = BD.with_borrow(|s| s.as_ref().is_some_and(|b| b.bar == hw));
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hw, &mut ps);
            BD.with_borrow(|s| {
                if let Some(b) = s.as_ref() {
                    if is_bar {
                        paint_bar(b, dc);
                    } else {
                        paint_canvas(b, dc, ps.rcPaint, false);
                    }
                }
            });
            EndPaint(hw, &ps);
            0
        }
        WM_TIMER if is_bar => {
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            let pt = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
            if is_bar {
                if let Some(act) = hit(pt) {
                    do_act(hw, act);
                }
            } else {
                canvas_down(hw, pt);
            }
            0
        }
        WM_MOUSEMOVE if !is_bar && wp & 1 != 0 => { // MK_LBUTTON
            canvas_move(hw, ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32));
            0
        }
        WM_LBUTTONUP if !is_bar => {
            canvas_up();
            ReleaseCapture();
            0
        }
        WM_KEYDOWN => {
            key(hw, wp as u16);
            0
        }
        WM_DESTROY if !is_bar => {
            let bar = BD.with_borrow(|s| s.as_ref().map_or(null_mut(), |b| b.bar));
            if !bar.is_null() && bar != hw {
                DestroyWindow(bar);
            }
            PostQuitMessage(0);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}

