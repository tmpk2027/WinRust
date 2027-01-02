//! Content-wide geometry for a Dock/Smooth/Glow bar on another monitor.
use super::*;

/// The bar's rect on monitor `m` (height `size`, monitor id `id`): as wide as its
/// contents and floating with the main bar's gap, as the primary bar is — not
/// full-width flush to the edge, whose clear parts blocked clicks. `None` keeps
/// the full-width rect (spread alignment, side bars, other styles).
pub(super) unsafe fn rect(m: [i32; 4], size: i32, id: isize) -> Option<[i32; 4]> {
    let align = i18n::style::island_align();
    if crate::vert() || align == i18n::style::BarAlign::Spread
        || !matches!(style(), Style::Dock | Style::Smooth | Style::Glow) { return None; }
    let own = (crate::opt(crate::Opt::OwnMonitor) != 0).then_some(id);
    let n = super::layout::pick(&super::layout::entries(), own,
        crate::opt(crate::Opt::SecondNoStart) != 0, crate::opt(crate::Opt::SecondNoPins) != 0).len() as i32;
    let gap = if crate::smooth_style() { sc(18) } else { sc(4) };
    let tray = if crate::opt(crate::Opt::SecondNoTray) != 0 { 0 } else {
        TAPPS.with_borrow(|t| t.iter().filter(|x| !x.hidden).count()) as i32 * sc(TRAY_SLOT) + gap };
    let clock = if crate::opt(crate::Opt::SecondNoClock) != 0 { 0 } else { super::layout::clock_w() + gap };
    let widgets = if crate::opt(crate::Opt::SecondNoWidgets) != 0 { 0 } else { crate::widgets::width() + gap };
    let net = if net_slot() > 0 { sc(net_slot()) + gap } else { 0 }; // the network icon's cell, as right() lays it out
    let btn = if crate::show_labels() { crate::bar_button_limits().1 } else { sc(super::layout::BTN_W + crate::spacing_delta()) };
    let content = 2 * sc(crate::BAR_EDGE) + n * btn + (n - 1).max(0) * sc(6) + tray + net + clock + widgets;
    let w = crate::fit::fitted_width(m[2] - m[0], content, sc(240));
    let x = m[0] + crate::fit::aligned_x(m[2] - m[0], w, align, sc(10));
    let g = crate::dock_gap();
    let y = if crate::at_top() { m[1] + g } else { m[3] - g - size };
    Some([x, y, x + w, y + size])
}

/// Windows 10 has no DWM corner rounding: a floating dock there needs a window
/// region, as the main bar gets in place() — the secondary bar never had one.
pub(super) unsafe fn region(w: HWND, b: [i32; 4]) {
    if crate::dock() && !crate::smooth_style() && !crate::mac_dock() && !style().square() {
        let round: i32 = 2;
        if windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(w, 33, &round as *const i32 as _, 4) != 0 {
            SetWindowRgn(w, CreateRoundRectRgn(0, 0, b[2] - b[0] + 1, b[3] - b[1] + 1, b[3] - b[1], b[3] - b[1]), 1);
            return;
        }
    }
    if !crate::mac_dock() { SetWindowRgn(w, null_mut(), 1); }
}
