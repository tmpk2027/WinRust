//! Vertical secondary bar painting, tray geometry, and 4-edge popup positioning.

use super::*;
use super::HOT;
use super::layout::*;

/// Vertical space reserved at the bottom of a Left/Right secondary bar for the stacked clock (including 6 px bottom inset).
pub(super) fn clock_h() -> i32 {
    let has_week = unsafe { settings::clock_format::week(&display_now()).is_some() };
    sc(if has_week { 60 } else { 44 }) + sc(6)
}

/// Tray icon `slot` of `side`, `size` px square, on a vertical bar whose client area is `client`.
pub(super) fn tray_icon_bounds(client: RECT, side: &Side, slot: usize, size: i32) -> RECT {
    let left = client.right / 2 - size / 2;
    let top = side.tray_x(client.bottom, slot + usize::from(side.chev)) + (side.cell - size) / 2;
    RECT { left, top, right: left + size, bottom: top + size }
}

/// Screen y of the Start button's top edge on a vertical secondary bar, when Start is shown on it.
pub(crate) unsafe fn start_y(hwnd: HWND) -> Option<i32> {
    let (mut cr, mut wr): (RECT, RECT) = (zeroed(), zeroed());
    if GetClientRect(hwnd, &mut cr) == 0 || GetWindowRect(hwnd, &mut wr) == 0 {
        return None;
    }
    let list = shown(hwnd);
    let slot = list.iter().position(|&i| i == 0)?;
    let (sy, _) = *aligned(cr.bottom, &list, right(hwnd).0).1.get(slot)?;
    Some(wr.top + sy)
}

/// Vertical room in px available for a flyout next to a secondary bar (`pad` total top+bottom air).
pub(crate) fn panel_room(monitor: [i32; 4], bar: [i32; 4], pad: i32, edge: workarea::Edge) -> i32 {
    match edge {
        workarea::Edge::Top => monitor[3] - bar[3] - pad,
        workarea::Edge::Bottom => bar[1] - monitor[1] - pad,
        workarea::Edge::Left | workarea::Edge::Right => monitor[3] - monitor[1] - pad,
    }.max(1)
}

/// Screen `(x, y)` of a flyout panel (`w` x `h`) anchored to a secondary monitor's bar.
#[allow(clippy::too_many_arguments)]
pub(crate) fn panel_pos(
    is_start: bool,
    monitor: Option<[i32; 4]>,
    bar: [i32; 4],
    w: i32,
    h: i32,
    start_left: bool,
    start_y: Option<i32>,
    margin: i32,
    edge: workarea::Edge,
) -> (i32, i32) {
    match edge {
        workarea::Edge::Top | workarea::Edge::Bottom => {
            let raw_x = if is_start && start_left { bar[0] } else if is_start { (bar[0] + bar[2] - w) / 2 } else { bar[2] - w - margin };
            let x = match monitor {
                Some(m) => raw_x.min(m[2] - w - margin).max(m[0] + margin),
                None => raw_x,
            };
            let raw_y = if edge == workarea::Edge::Top { bar[3] + margin } else { bar[1] - margin - h };
            let y = match monitor {
                Some(m) => raw_y.max(m[1] + margin),
                None => raw_y,
            };
            (x, y)
        }
        workarea::Edge::Left | workarea::Edge::Right => {
            let raw_x = if edge == workarea::Edge::Left { bar[2] + margin } else { bar[0] - margin - w };
            let x = match monitor {
                Some(m) => raw_x.min(m[2] - w - margin).max(m[0] + margin),
                None => raw_x,
            };
            let raw_y = if is_start {
                start_y.unwrap_or_else(|| if start_left { bar[1] + margin } else { (bar[1] + bar[3] - h) / 2 })
            } else {
                bar[3] - margin - h
            };
            let y = match monitor {
                Some(m) => raw_y.min(m[3] - h - margin).max(m[1] + margin),
                None => raw_y,
            };
            (x, y)
        }
    }
}

/// Screen `(x, y)` of a context menu or tray overflow (`w` x `h`) anchored at `anchor` (screen x for horizontal bars,
/// screen y for vertical bars) next to a secondary monitor's bar.
pub(crate) fn menu_pos(
    anchor: i32,
    monitor: Option<[i32; 4]>,
    bar: [i32; 4],
    w: i32,
    h: i32,
    margin: i32,
    edge: workarea::Edge,
) -> (i32, i32) {
    let m = monitor.unwrap_or(bar);
    match edge {
        workarea::Edge::Top | workarea::Edge::Bottom => {
            let x = (anchor - w / 2).min(m[2] - w - margin).max(m[0] + margin);
            let raw_y = if edge == workarea::Edge::Top { bar[3] + margin } else { bar[1] - margin - h };
            (x, raw_y.max(m[1] + margin))
        }
        workarea::Edge::Left | workarea::Edge::Right => {
            let raw_x = if edge == workarea::Edge::Left { bar[2] + margin } else { bar[0] - margin - w };
            let x = match monitor {
                Some(mon) => raw_x.min(mon[2] - w - margin).max(mon[0] + margin),
                None => raw_x,
            };
            let y = (anchor - h / 2).min(m[3] - h - margin).max(m[1] + margin);
            (x, y)
        }
    }
}

/// Screen `(x, y)` of a hover preview (`w` x `h`) anchored at `anchor` (screen x for horizontal bars, screen y for
/// vertical bars) next to a secondary monitor's bar.
#[allow(clippy::too_many_arguments)]
pub(crate) fn preview_pos(
    monitor: [i32; 4],
    bar: [i32; 4],
    w: i32,
    h: i32,
    anchor: i32,
    gap: i32,
    margin: i32,
    edge: workarea::Edge,
) -> (i32, i32) {
    match edge {
        workarea::Edge::Top | workarea::Edge::Bottom => {
            let x = (anchor - w / 2).min(monitor[2] - w - margin).max(monitor[0] + margin);
            let y = if edge == workarea::Edge::Top { bar[3] + gap } else { bar[1] - h - gap };
            (x, y)
        }
        workarea::Edge::Left | workarea::Edge::Right => {
            let raw_x = if edge == workarea::Edge::Left { bar[2] + gap } else { bar[0] - w - gap };
            let x = raw_x.min(monitor[2] - w - margin).max(monitor[0] + margin);
            let y = (anchor - h / 2).min(monitor[3] - h - margin).max(monitor[1] + margin);
            (x, y)
        }
    }
}

/// Paints a Left/Right secondary bar: stacked buttons, tray chevron/icons, and 2-line (or 3-line with week) clock.
pub(super) unsafe fn paint_vert(hwnd: HWND, dc: HDC, cr: RECT, fonts: [HFONT; 4]) {
    let [f_txt, f_small, f_glyph, f_bold] = fonts;
    let (lft, rgt) = (sc(6), cr.right - sc(6));
    let cx = (lft + rgt) / 2;
    let left = i18n::style::side() == i18n::style::Side::Left;
    let titles = side_titles();
    let hot = if HOT.get().0 == hwnd { HOT.get().1 } else { NONE };
    let fg = GetForegroundWindow();
    let list = shown(hwnd);
    let (side, kept) = right(hwnd);
    let (side, slots) = aligned(cr.bottom, &list, side);
    // Smooth capsules along the height, as on the horizontal bars: Start, apps, tray, network, clock
    {
        let mut groups = crate::row_groups(&list, &slots);
        if side.tray && (side.chev || side.icons > 0) {
            groups.push((side.tray_x(cr.bottom, 0), side.tray_end(cr.bottom)));
        }
        if side.net_w > 0 {
            groups.push((side.net_x(cr.bottom), side.net_x(cr.bottom) + side.net_w));
        }
        if side.clock {
            groups.push((cr.bottom + side.shift - side.clock_w, cr.bottom + side.shift - side.tail));
        }
        groups.sort_unstable();
        crate::second_capsules(dc, &groups, cr.bottom, cr.right, true);
    }

    BTNS.with_borrow(|btns| {
        for (slot, &i) in list.iter().enumerate() {
            let Some(b) = btns.get(i) else { continue };
            let (y, bh) = slots[slot];
            let r = RECT { left: lft, top: y, right: rgt, bottom: y + bh };
            let mid = y + bh / 2;
            let away = crate::opt(crate::Opt::OwnMonitor) != 0 && b.mon == 0;
            let act = !away && b.wins.contains(&fg);
            let att = !act && flash_phase() && flashing_in(&b.wins);
            let (th, tp) = (hv(i as i32, hot == i as i32), press_t(i as i32));
            let grow = grow_scale(th, tp) * if att { 1.15 } else { 1.0 };
            if i == 0 {
                crate::paint::start_logo(dc, r, th, tp);
                continue;
            }
            let ic = match b.pin {
                Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                None => b.icon,
            };
            let ic = if ic.is_null() { b.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic };
            let ic = crisp_icon(b, ic);
            let tr = run_t(b, !away && !b.wins.is_empty(), away);
            if titles {
                let full = fit::side_icon(bh, icon_px().min(labeled_icon_cap()), sc(2));
                let isz = (full as f32 * app_icon::running_scale(tr).max(grow)).min((cr.right - sc(2)) as f32) as i32;
                let (pl, gl) = bar_label_pad();
                task_icon(dc, ic, lft + pl - (isz - full) / 2, mid - isz / 2, isz, att, &b.wins);
                if !away && !b.wins.is_empty() {
                    let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                    let tc = if act || att { pal().text } else if min { mix(pal().dim, pal().text, 0.3) } else { mix(pal().text, pal().dim, 0.15) };
                    SelectObject(dc, scaled_font(f_txt, grow));
                    text(dc, &b.title, expand_left(RECT { left: lft + pl + full + gl, right: rgt - pl, ..r }, grow), tc, DT_LEFT);
                }
            } else {
                let isz = ((bar_compact_icon() as f32 * app_icon::running_scale(tr).max(grow)) as i32).min(cr.right - sc(2)).max(sc(12));
                task_icon(dc, ic, cx - isz / 2, mid - isz / 2, isz, att, &b.wins);
            }
            if !away && !b.wins.is_empty() {
                let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                let pl = sc(6); // fixed short mark: active shows by colour, not length
                let col = if act || att { pal().accent } else if min { mix(pal().dim, pal().bg, 0.45) } else { pal().dim };
                let px = if left { sc(1) } else { cr.right - sc(4) };
                app_mark(dc, RECT { left: px, top: mid - pl / 2, right: px + sc(3), bottom: mid + pl / 2 }, bh, &b.wins, col, act || att, true);
            }
        }
    });

    if side.width() > 0 && !crate::smooth_style() {
        let sep_y = cr.bottom + side.shift - side.width() - sc(3);
        fill(dc, RECT { left: cx - sc(9), top: sep_y, right: cx + sc(9), bottom: sep_y + 1 }, pal().line, 0);
    }

    if side.tray {
        let cell = |k: usize| {
            let top = side.tray_x(cr.bottom, k);
            RECT { left: lft, top, right: rgt, bottom: top + side.cell }
        };
        if side.chev {
            let c0 = cell(0);
            let scale = press_scale(CHEV, hv(CHEV, hot == CHEV));
            chevron(dc, cx, (c0.top + c0.bottom) / 2, (icon_sc(5) as f32 * scale).round() as i32, if left { 90.0 } else { 270.0 }, pal().dim);
        }
        let size = sc(crate::tray::tray_px());
        TAPPS.with_borrow(|t| {
            for (k, &i) in kept.iter().enumerate() {
                let Some(app) = t.get(i) else { continue };
                let bounds = tray_icon_bounds(cr, &side, k, size);
                let size = (size as f32 * press_scale(TAPP + k as i32, hv(TAPP + k as i32, hot == TAPP + k as i32))).round() as i32;
                let (ix0, iy0) = ((bounds.left + bounds.right - size) / 2, (bounds.top + bounds.bottom - size) / 2);
                icon_contrast::draw(dc, ix0, iy0, app.icon, size);
                tray_attention(dc, i, ix0, iy0, size);
            }
        });
    }

    if side.net_w > 0 {
        // the primary bar's network icon, stacked above the clock as on the primary side bar
        let scale = press_scale(crate::WIFI_I, hv(crate::WIFI_I, hot == crate::WIFI_I));
        net_icon(dc, cx, side.net_x(cr.bottom) + side.net_w / 2, (icon_sc(17) as f32 * scale).round() as i32, f_glyph);
    }

    if side.clock {
        let cb = RECT { left: sc(3), top: cr.bottom + side.shift - side.clock_w, right: cr.right - sc(3), bottom: cr.bottom + side.shift - sc(6) };
        let scale = press_scale(CLOCK, hv(CLOCK, hot == CLOCK));
        let (tm, dt) = clock_texts_on(true);
        let week = settings::clock_format::week(&display_now());
        let end = if week.is_some() { cb.bottom - (cb.bottom - cb.top) / 3 } else { cb.bottom };
        let mid = (cb.top + end) / 2;
        SelectObject(dc, scaled_font(f_bold, scale));
        text(dc, &tm, expand(RECT { bottom: if dt.is_empty() { end } else { mid + sc(1) }, ..cb }, scale), pal().text, DT_CENTER);
        SelectObject(dc, scaled_font(f_small, scale));
        text(dc, &dt, expand(RECT { top: mid - sc(1), bottom: end, ..cb }, scale), mix(pal().dim, pal().text, 0.35), DT_CENTER);
        if let Some(n) = week {
            let label = settings::clock_format::week_label(n);
            let label = if text_size(dc, f_small, &label).0 > cb.right - cb.left { n.to_string() } else { label };
            text(dc, &label, expand(RECT { top: end, ..cb }, scale), mix(pal().dim, pal().text, 0.35), DT_CENTER);
        }
    }
}
