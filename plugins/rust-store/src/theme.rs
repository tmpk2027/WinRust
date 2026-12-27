//! Colour-glow theme for the store window, matching every other WinRust surface: deep black with
//! a violet-blue fall, an iridescent hairline at the top, white text on near-black fields.
//! The native push buttons keep the system look; everything around them carries the glow.
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

pub const BG: u32 = rgb(10, 10, 12);
const FIELD: u32 = rgb(22, 22, 25);
const TEXT: u32 = rgb(245, 245, 247);
const DIM: u32 = rgb(160, 162, 168);

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

static FIELD_BRUSH: AtomicUsize = AtomicUsize::new(0);
static BG_BRUSH: AtomicUsize = AtomicUsize::new(0);

/// The window class background brush (deep black; the gradient is painted on erase).
pub unsafe fn bg_brush() -> HBRUSH {
    if BG_BRUSH.load(Relaxed) == 0 {
        BG_BRUSH.store(CreateSolidBrush(BG) as usize, Relaxed);
        FIELD_BRUSH.store(CreateSolidBrush(FIELD) as usize, Relaxed);
    }
    BG_BRUSH.load(Relaxed) as HBRUSH
}

/// WM_ERASEBKGND: the colour-glow fall with an iridescent hairline, in 4 px rows.
pub unsafe fn erase(hwnd: HWND, dc: HDC) -> LRESULT {
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut r);
    let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
    let mut y = 0;
    while y < h {
        // deep violet-black at the top falling to pure black, the colour-glow gradient
        let t = y as f32 / h as f32;
        let mix = |a: f32, b: f32| (a * (1.0 - t) + b * t) as u8;
        let brush = CreateSolidBrush(rgb(mix(26.0, 5.0), mix(18.0, 5.0), mix(44.0, 8.0)));
        let row = RECT { left: 0, top: y, right: w, bottom: (y + 4).min(h) };
        FillRect(dc, &row, brush);
        DeleteObject(brush as _);
        y += 4;
    }
    // iridescent hairline: cyan -> violet -> magenta -> orange across the top
    const STOPS: [(u8, u8, u8); 4] = [(45, 212, 255), (139, 92, 246), (236, 72, 200), (251, 146, 60)];
    for i in 0..64 {
        let t = i as f32 / 64.0 * STOPS.len() as f32;
        let (a, b, f) = (STOPS[(t as usize) % 4], STOPS[((t as usize) + 1) % 4], t.fract());
        let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
        let pen = CreatePen(PS_SOLID, 2, rgb(ch(a.0, b.0), ch(a.1, b.1), ch(a.2, b.2)));
        let old = SelectObject(dc, pen as _);
        MoveToEx(dc, w * i / 64, 0, std::ptr::null_mut());
        LineTo(dc, w * (i + 1) / 64 + 1, 0);
        SelectObject(dc, old);
        DeleteObject(pen as _);
    }
    1
}

/// WM_CTLCOLOR*: white text on near-black for the search field, the list and the status line.
pub unsafe fn ctl_color(dc: HDC, msg: u32) -> LRESULT {
    let _ = bg_brush();
    SetTextColor(dc, if msg == WM_CTLCOLORSTATIC { DIM } else { TEXT });
    SetBkColor(dc, FIELD);
    FIELD_BRUSH.load(Relaxed) as LRESULT
}
