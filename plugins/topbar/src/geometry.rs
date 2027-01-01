//! topbar: where the bar and its parts go: sides, floating mode, DPI scaling and widths.
//! (split out of main.rs; shares its items through `super::*`).
use super::*;
/// A corner radius in logical px, 0 in the square styles.
pub(super) fn rr(v: i32) -> i32 { if style().square() { 0 } else { sc(v) } }
/// The bar sits at the top of the screen (by position setting, or the tiling style with no position chosen).
pub(super) fn at_top() -> bool { !vert() && (i18n::style::side() == i18n::style::Side::Top || (i18n::style::tiling_top() && !dock())) }
/// The bar stands on the left or right edge of the screen (its "width" is bar_h(), it spans the screen height).
pub(super) fn vert() -> bool { matches!(i18n::style::side(), i18n::style::Side::Left | i18n::style::Side::Right) }
/// Whether the bottom-edge bar uses the floating layout: always for Dock and the macOS style, with the floating dock
/// option on (the bar then floats over windows that keep the whole screen), or otherwise only when autohide and the
/// option are on.
pub(super) fn floats(s: Style, side: i18n::style::Side, autohide: bool, enabled: bool, float_dock: bool) -> bool {
    side == i18n::style::Side::Bottom && (matches!(s, Style::Dock | Style::Mac | Style::Smooth | Style::Glow) || float_dock || (autohide && enabled))
}
pub(super) fn floating_bar() -> bool { !matches!(style(), Style::Dock | Style::Mac | Style::Smooth | Style::Glow) && floats(style(), i18n::style::side(), i18n::style::autohide(), i18n::style::floating(), opt(Opt::FloatDock) != 0) }

/// The floating dock (a pill in the middle of the bottom edge); the macOS style is a dock too.
pub(super) fn dock() -> bool { floats(style(), i18n::style::side(), i18n::style::autohide(), i18n::style::floating(), opt(Opt::FloatDock) != 0) }
/// The macOS style.
pub(super) fn mac() -> bool { style() == Style::Mac }
/// The Smooth family: floating islands, a centre pill, springy motion. Mono glow is the same layout
/// on deep black with a coloured rim light, so every Smooth rule (frameless cards, defaults, sizing) covers it too.
pub(super) fn smooth_style() -> bool { matches!(style(), Style::Smooth | Style::Glow) }
/// The deep-black style with the iridescent light running round each island card's rim.
pub(super) fn glow_style() -> bool { style() == Style::Glow }
/// The macOS dock: a glass shelf as wide as its icons, magnifying under the pointer.
pub(super) fn mac_dock() -> bool { mac() && dock() }

/// Screen x of a side bar's current left edge, slid away by the show/hide animation.
pub(super) unsafe fn bar_x() -> i32 {
    if let Some((x, _)) = dragbar::free_clamped((bar_h(), barmon::height())) {
        return x + slide_dx();
    }
    let left = barmon::left();
    if i18n::style::side() == i18n::style::Side::Left { left - bar_off() } else { left + barmon::width() - bar_h() + bar_off() }
}

/// Top-left of the bar window now.
pub(super) unsafe fn bar_pos() -> (i32, i32) {
    if vert() {
        (bar_x(), dragbar::free_clamped((bar_h(), barmon::height())).map_or(barmon::top(), |p| p.1))
    } else {
        (bar_x_w().0 + slide_dx(), bar_y())
    }
}

/// A floating bar's panels open toward the roomier half of the screen; an edge bar's away from its edge.
pub(super) unsafe fn pop_down() -> bool {
    match dragbar::free_clamped((bar_x_w().1, bar_h())) {
        Some((_, y)) => y + bar_h() / 2 < barmon::top() + barmon::height() / 2,
        None => at_top(),
    }
}

/// Screen x of a popup of width `w` next to a side bar.
pub(super) unsafe fn side_x(w: i32) -> i32 {
    if let Some((x, _)) = dragbar::free_clamped((bar_h(), barmon::height())) {
        // floating vertical bar: panels open toward the roomier side, kept on screen
        let right = x + bar_h() / 2 < barmon::left() + barmon::width() / 2;
        let px = if right { x + bar_h() + sc(8) } else { x - sc(8) - w };
        return px.clamp(barmon::left() + sc(4), (barmon::left() + barmon::width() - w - sc(4)).max(barmon::left() + sc(4)));
    }
    if i18n::style::side() == i18n::style::Side::Left { barmon::left() + bar_h() + sc(8) } else { barmon::left() + barmon::width() - bar_h() - sc(8) - w }
}

/// Length of the bar's long axis: the screen height for a side bar, the width otherwise.
pub(super) unsafe fn axis_len() -> i32 { if vert() { barmon::height() } else { barmon::width() } }

/// Gap under the floating dock.
pub(super) fn dock_gap() -> i32 { if mac_dock() { sc(4) } else if smooth_style() { sc(10) } else if dock() { sc(8) } else { 0 } }

/// Screen x and width of the bar. Island alignment is adaptive on a bottom dock: centred/left/right
/// hug the content (centred keeps the same air both sides), spread keeps the wide window; a dragged
/// free spot does not skew an aligned dock, alignment wins on this axis.
pub(super) unsafe fn bar_x_w() -> (i32, i32) {
    let (cx, left) = (barmon::width(), barmon::left());
    let align = i18n::style::island_align();
    let free_x = |w: i32| dragbar::free_clamped((w, bar_h())).map_or(left + fit::centered_x(cx, w), |p| p.0);
    if mac_dock() {
        let w = mac::width();
        let x = if align == i18n::style::BarAlign::Spread { free_x(w) } else { left + fit::aligned_x(cx, w, align, sc(10)) }; // spread: one shelf stays centred/free
        (x, w)
    } else if (dock() || matches!(style(), Style::Dock | Style::Smooth | Style::Glow)) && !vert() && align != i18n::style::BarAlign::Spread {
        // adaptive: as wide as the islands themselves, placed left/centred/right on the screen.
        // Also at the top (dock() is bottom-only): a full-width clear window there blocked
        // clicks on everything under its transparent parts.
        let w = fit::fitted_width(cx, natural_content_w(), 0);
        (left + fit::aligned_x(cx, w, align, sc(10)), w)
    } else if dock() {
        // Smooth's islands span most of the width: at the dock's 3/5 the forced widget pills and the tray
        // squeezed the app row until icons shrank and the last ones ran under the tray (shown incomplete).
        let default_w = if smooth_style() { (cx * 9 / 10).max(sc(960)) } else { (cx * 3 / 5).max(sc(720)) };
        let w = fit::dock_width(cx, default_w, fit_content_w(), sc(720), sc(240));
        (free_x(w), w)
    } else if let Some(w) = fit_content_w() {
        let w = fit::fitted_width(cx, w, sc(240));
        (free_x(w), w)
    } else {
        (dragbar::free_clamped((cx, bar_h())).map_or(left, |p| p.0), cx)
    }
}

/// Natural width needed by the buttons and controls, when sized to contents at all.
pub(super) unsafe fn fit_content_w() -> Option<i32> {
    if !fit::keep_natural_widths(opt(Opt::FitContent) != 0, floating_bar()) || vert() { None } else { Some(natural_content_w()) }
}

/// The island row's own width: left cluster, buttons and the right-hand groups actually standing
/// there, group air between them, edge air at both ends. Empty groups reserve nothing: a phantom
/// group here made the centred row sit off-centre with a bigger gap on the left.
pub(super) unsafe fn natural_content_w() -> i32 {
    let (_, icon_slot, label_max) = bar_button_limits();
    let start_left = i18n::style::start_left();
    let gap = bar_gap();
    let (compact_n, labeled_n) = if show_labels() {
        let n = primary_n();
        BTNS.with_borrow(|buttons| {
            let labeled: Vec<bool> = buttons.iter().take(n).enumerate().map(|(i, b)| i > 0 && !b.wins.is_empty()).collect();
            let labeled_n = labeled.iter().filter(|&&on| on).count() as i32;
            let idle_pins = labeled.iter().skip(1).filter(|&&on| !on).count() as i32;
            (lead_keys().len() as i32 + i32::from(!start_left) + idle_pins, labeled_n)
        })
    } else {
        ((primary_n() as i32 + lead_keys().len() as i32 - i32::from(start_left)).max(0), 0)
    };
    // What one icon-only button takes depends on the row: a row with labels draws them at the bar-size icon slot,
    // a row without them at `icon_px() + 2 * sc(8)` (`layout()`'s pitch), which the icon size setting moves.
    // Reserving the wrong one left the bar narrower than the row it holds and its last buttons under the tray
    // chevron and the widget pills (#540, #1915). Labeled buttons are accounted for separately below.
    let compact_w = fit::compact_reserve(show_labels(), icon_slot, fit::compact_width(icon_px(), icon_air()));
    let left = sc(GEAR_X.0) + if start_left { compact_w + gap } else { 0 } + if gear_on_bar() { sc(GEAR_X.1 + 6) } else { 0 };
    // the right-hand groups as `compact()` places them: each standing group with
    // one group-air before it, empty groups (no widgets, no power keys, no tray,
    // no clock) reserving neither width nor air
    let grp = if smooth_style() { sc(18) } else { sc(4) };
    let groups = [sc(TRAY_SLOT) * tray_count() as i32, widgets::width() + argus::width(), sys_w(), sc(32) * power_keys().len() as i32, clock_w()];
    let right = sc(BAR_EDGE) + groups.iter().filter(|&&w| w > 0).map(|&w| w + grp).sum::<i32>() + sc(i32::from(win7() && !vert()) * showdesk_w()); // strip right of clock
    fit::content_width(compact_n, labeled_n, gap, compact_w, label_max, left, right)
}

/// Screen y of the bar's current top edge, slid away by the show/hide animation.
/// How far a floating bar has slid toward its nearest edge on each axis (auto-hide / fullscreen).
pub(super) unsafe fn slide_dx() -> i32 {
    match dragbar::nearest() {
        Some(i18n::style::Side::Left) => -bar_off(),
        Some(i18n::style::Side::Right) => bar_off(),
        _ => 0,
    }
}

pub(super) unsafe fn bar_y() -> i32 {
    if let Some((_, y)) = dragbar::free_clamped((bar_x_w().1, bar_h())) {
        let dy = match dragbar::nearest() {
            Some(i18n::style::Side::Top) => -bar_off(),
            Some(i18n::style::Side::Bottom) => bar_off(),
            _ => 0,
        };
        return y + dy;
    }
    if at_top() { barmon::top() - bar_off() } else { bar_top() + bar_off() }
}

/// Screen y of a popup of height `h` next to the bar: above it, or below it when the bar is at the top.
pub(super) unsafe fn pop_y(h: i32) -> i32 {
    if vert() { barmon::top() + barmon::height() - sc(8) - h } else if pop_down() { bar_top() + bar_h() + sc(8) } else { bar_top() - sc(8) - h }
}

/// Height in px a popup next to the bar can take without leaving the screen (8 px kept free at both ends).
pub(super) unsafe fn pop_room() -> i32 {
    let sh = barmon::height();
    if vert() { sh - sc(16) } else if pop_down() { barmon::top() + sh - bar_top() - bar_h() - sc(16) } else { bar_top() - barmon::top() - sc(16) }
}

pub(super) fn display_scale() -> f32 { pick_scale(SCALE.get(), f32::from_bits(SCALE_BITS.load(Relaxed))) }

/// This thread's scale; a thread that never set one (a worker, 0.0) takes the main bar's. A monitor at 100% is a scale
/// too: taking it for "not set" drew its bar at the primary monitor's scale (#1267).
fn pick_scale(own: f32, shared: f32) -> f32 { if own > 0.0 { own } else { shared } }

pub(super) fn sc(v: i32) -> i32 { (v as f32 * display_scale()) as i32 }

/// Taskbar symbols use the chosen size; slots and hit targets stay unchanged.
pub(super) fn icon_sc(v: i32) -> i32 {
    if mac_dock() {
        return ((v as f32 * mac::side().1 * display_scale()).round() as i32).max(1); // the Oxid dock: by its height
    }
    // a shrunken island shrinks its symbols too, else the right-hand icons clip out of the capsule.
    // Every style: the size setting was dead outside Smooth (and on side bars).
    let island = i18n::style::island_size() as f32 / 100.0;
    sc((v as f32 * i18n::style::icon_size() as f32 / 100.0 * island).round() as i32).max(1)
}

pub(super) fn bar_h() -> i32 {
    if mac_dock() {
        return mac::bar_height();
    }
    let d = [-6, 0, 8, -12][i18n::style::bar_size() as usize % 4]; // small / normal / large / very small
    // Smooth's island cards need air above and below the icons: at the plain 48 px the card edge sat
    // 3 px from the bar edge and icons looked clipped by the rounded corners.
    let extra = if smooth_style() && !vert() { 8 } else { 0 };
    // the island size setting scales the bar in every style (100 = as before), side bars too:
    // it used to do nothing outside Smooth, a dead setting there
    if vert() { i18n::style::island_scaled(sc(fit::side_width(d, side_titles())), i18n::style::island_size()) } else {
        i18n::style::island_scaled(sc(BAR_H + d + extra), i18n::style::island_size())
    }
}

pub(super) fn lang_slot() -> i32 {
    // topbar-no-lang.txt = 1: no label, and no slot for it either (paint() and the hit test then skip it).
    if opt(Opt::NoLang) != 0 {
        return 0;
    }
    // A single CJK layout indicator needs less room than a three-letter tag.
    if !vert() && !has_icon() && LANG_LABEL.with_borrow(|s| s.chars().count() == 1) { 36 } else { SYS_LANG }
}

/// The network icon's slot, 0 when it is hidden (topbar-no-network.txt).
pub(super) fn net_slot() -> i32 { if opt(Opt::NoNet) != 0 { 0 } else { SYS_WIFI } }

/// The sound icon's slot, 0 when it is hidden (topbar-no-sound.txt).
pub(super) fn vol_slot() -> i32 { if opt(Opt::NoSound) != 0 { 0 } else { SYS_VOL } }

/// The removable-device slot, 0 while none is plugged in (the side bar shows it too).
pub(super) fn usb_slot() -> i32 { if USB_N.load(Relaxed) == 0 { 0 } else { SYS_USB } }

/// The width of the right group: exactly what paint() draws at those offsets. A wider slot was a hole between the
/// volume icon and the clock (and a click on empty space opened the battery panel).
pub(super) fn sys_w() -> i32 {
    if mac_dock() {
        return unsafe { mac::status().0.w }; // the Oxid dock lays the group out by its symbols' ink
    }
    let devs = if vert() { 0 } else { SYS_DEV * devbat::list().len() as i32 }; // the side bar is too narrow for them
    let pill = net_slot() + vol_slot() + devs + if BAT.get().0 >= 0 { SYS_BAT } else { 0 } + usb_slot();
    sc(lang_slot() + if pill > 0 { pill + SYS_END } else { 0 })
}

/// Width and height of `s` in the font `f` of `dc`.
pub(super) unsafe fn text_size(dc: HDC, f: HFONT, s: &str) -> (i32, i32) {
    SelectObject(dc, f);
    winrust_common::dwrite::measure_text(dc, s, 0, DT_SINGLELINE | DT_NOPREFIX)
}

/// The clock cell: the wider of the time and the date in the bar's own fonts (the ones it paints them with), with the
/// same air on both sides, so a narrow clock ("9:05") and a wide date sit the same in it.
pub(super) fn clock_w() -> i32 {
    if opt(Opt::NoClock) != 0 || second::hides().clock {
        return 0;
    }
    clock_width_for(mac_dock())
}

// Secondary bars always paint the two-line clock, even if the primary uses the dock.
pub(super) fn clock_width_for(dock: bool) -> i32 {
    unsafe {
        let [f_txt, f_small, _, f_bold] = bar_fonts();
        let dc = CreateCompatibleDC(null_mut());
        if dock {
            let w = text_size(dc, f_txt, &mac::clock_line()).0 + 2 * sc(10);
            DeleteDC(dc);
            return w;
        }
        let (tm, dt) = clock_texts();
        let w = clock_cell_w(text_size(dc, f_bold, &tm).0, text_size(dc, f_small, &dt).0);
        DeleteDC(dc);
        w
    }
}

/// The cell of the clock: the wider of its two lines plus the same air on both sides.
pub(super) fn clock_cell_w(tw: i32, dw: i32) -> i32 { (tw.max(dw) + 2 * sc(CLOCK_PAD)).max(sc(CLOCK_MIN)) }

/// Screen y of the bar's top edge when it is in place (bottom of its monitor, or its top in the tiling style).
pub(super) unsafe fn bar_top() -> i32 {
    if let Some((_, y)) = dragbar::free_clamped((bar_x_w().1, bar_h())) {
        return y;
    }
    if at_top() { barmon::top() } else { barmon::top() + barmon::height() - bar_h() - dock_gap() }
}

#[cfg(test)]
mod scale_tests {
    #[test]
    fn a_monitor_at_100_percent_keeps_its_own_scale() {
        assert_eq!(super::pick_scale(1.0, 1.5), 1.0);
        assert_eq!(super::pick_scale(2.0, 1.5), 2.0);
        assert_eq!(super::pick_scale(0.0, 1.5), 1.5);
    }
}
