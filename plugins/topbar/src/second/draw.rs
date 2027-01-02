//! Secondary bar painting.

use super::*;
use super::HOT;
use super::layout::*;

pub(super) unsafe fn paint(hwnd: HWND) {
    if crate::mac_dock() {
        return dock::paint(hwnd);
    }
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hwnd, &mut cr);
    if cr.right <= 0 || cr.bottom <= 0 {
        EndPaint(hwnd, &ps);
        return;
    }
    // Smooth: frameless like the primary bar — clear background, one capsule per group
    let smooth = crate::smooth_style();
    let alpha = if smooth { 0 } else { bar_alpha() };
    let per_pixel = alpha < 255;
    let dib = per_pixel || crate::dim::enabled();
    let (dc, bits) = FRAMES.with_borrow_mut(|frames| {
        let slot = frames.entry(hwnd).or_insert_with(|| Cell::new(FrameBuf::EMPTY));
        frame_buffer(slot, wdc, cr.right, cr.bottom, dib)
    });
    if dc.is_null() {
        EndPaint(hwnd, &ps);
        return;
    }
    let _pm = winrust_common::dwrite::premultiplied_scope(per_pixel); // as the main bar: `present` reads the alpha
    SetBkMode(dc, TRANSPARENT as i32);
    let [f_txt, f_small, f_glyph, f_bold] = bar_fonts();
    let of = SelectObject(dc, f_txt);
    if smooth && !bits.is_null() {
        std::slice::from_raw_parts_mut(bits, (cr.right * cr.bottom) as usize).fill(0);
    } else if crate::win7() {
        crate::paint::aero_layer(dc, cr); // the same aero pane as the main bar's
    } else {
        // the main bar's frosted layer, not a flat fill (the two bars must match);
        // no edge hairline: it read as a black line above the taskbar (main bar alike)
        crate::paint::frosted_layer(dc, cr, crate::opt(crate::Opt::FlatBar) != 0);
    }
    winrust_common::dwrite::begin_text_frame(dc, cr.right, cr.bottom);
    let bg = if per_pixel { background(bits, cr.right, cr.bottom) } else { Vec::new() };

    // this bar's own hover/click grow animation, framed until it settles
    super::dock::with_anim(hwnd, || {
        if vert() {
            vertical::paint_vert(hwnd, dc, cr, [f_txt, f_small, f_glyph, f_bold]);
        } else {
            paint_horiz(hwnd, dc, cr, [f_txt, f_small, f_glyph, f_bold]);
        }
    });

    winrust_common::dwrite::finish_text_frame();
    present(hwnd, wdc, dc, bits, &bg, cr, alpha, per_pixel, crate::dim::amount(hwnd));
    SelectObject(dc, of);
    // Colour glow's rim flows here too, screen-paced like the primary bar (wnd.rs timer 51):
    // without this the rim stood still until some other repaint happened to move it.
    if crate::paint::flowing(hwnd) { winrust_common::frames::next(hwnd, 51); } else { KillTimer(hwnd, 51); }
    EndPaint(hwnd, &ps);
}

unsafe fn paint_horiz(hwnd: HWND, dc: HDC, cr: RECT, fonts: [HFONT; 4]) {
    let [f_txt, f_small, f_glyph, f_bold] = fonts;

    let inset = if crate::smooth_style() { sc(5) } else { bar_btn_inset() };
    let (top, bot) = (inset, cr.bottom - inset);
    let mid = (top + bot) / 2;
    let hot = if HOT.get().0 == hwnd { HOT.get().1 } else { NONE };
    let fg = GetForegroundWindow();
    let list = shown(hwnd);
    let (side, kept) = right(hwnd);
    let (side, slots) = aligned(cr.right, &list, side);
    // Smooth capsules: Start, apps, widgets, tray, network, clock — each its own, gaps between.
    // Content spans are the hit spans themselves, so clicks land exactly where they did.
    {
        let mut groups = crate::row_groups(&list, &slots);
        if side.widgets_w > 0 {
            groups.push((side.widgets_x(cr.right), side.widgets_x(cr.right) + side.widgets_w));
        }
        if side.tray && (side.chev || side.icons > 0) {
            groups.push((side.tray_x(cr.right, 0), side.tray_end(cr.right)));
        }
        if side.net_w > 0 {
            groups.push((side.net_x(cr.right), side.net_x(cr.right) + side.net_w));
        }
        if side.clock {
            groups.push((cr.right + side.shift - side.clock_w, cr.right + side.shift - side.tail));
        }
        groups.sort_unstable();
        crate::second_capsules(dc, &groups, cr.right, cr.bottom, false);
    }
    BTNS.with_borrow(|btns| {
        for (slot, &i) in list.iter().enumerate() {
            let Some(b) = btns.get(i) else { continue };
            let (x, bw) = slots[slot];
            let r = RECT { left: x, top, right: x + bw, bottom: bot };
            let away = crate::opt(crate::Opt::OwnMonitor) != 0 && b.mon == 0;
            let labeled = crate::show_labels() && i > 0 && !away && !b.wins.is_empty() && bw > sc(60);
            let act = !away && b.wins.contains(&fg);
            let att = !act && flash_phase() && flashing_in(&b.wins);
            // no background on hover/click: the icon (and label) grow past the cell instead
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
            if labeled {
                let base = icon_px().min(labeled_icon_cap()).min((bot - top - sc(8)).max(sc(12)));
                let isz = (base as f32 * app_icon::running_scale(tr).max(grow)).min((cr.bottom - sc(2)) as f32) as i32;
                let (pl, gl) = bar_label_pad();
                let ix = x + pl;
                task_icon(dc, ic, ix - (isz - base) / 2, mid - isz / 2 - sc(1), isz, att, &b.wins);
                let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                let tc = if act || att { pal().text } else if min { mix(pal().dim, pal().text, 0.3) } else { mix(pal().text, pal().dim, 0.15) };
                SelectObject(dc, scaled_font(f_txt, grow));
                text(dc, &b.title, expand_left(RECT { left: ix + base + gl, top, right: x + bw - pl, bottom: bot - sc(2) }, grow), tc, DT_LEFT);
                SelectObject(dc, f_txt);
                let pw = sc(8); // fixed short mark: active shows by colour, not length
                let col = if act || att { pal().accent } else if min { mix(pal().dim, pal().bg, 0.45) } else { pal().dim };
                app_mark(dc, RECT { left: x + (bw - pw) / 2, top: bot - bar_mark_gap(), right: x + (bw + pw) / 2, bottom: bot - sc(1) }, bw, &b.wins, col, act || att, false);
            } else {
                let isz = ((bar_compact_icon() as f32 * app_icon::running_scale(tr).max(grow)) as i32).min(cr.bottom - sc(2));
                task_icon(dc, ic, x + (bw - isz) / 2, mid - isz / 2 - sc(2), isz, att, &b.wins);
                if !away && !b.wins.is_empty() {
                    let pw = sc(6); // fixed short pill: active shows by colour, not length
                    app_pill(dc, RECT { left: x + (bw - pw) / 2, top: bot - bar_mark_gap(), right: x + (bw + pw) / 2, bottom: bot - sc(1) }, bw, &b.wins, if act || att { pal().accent } else { pal().dim }, act || att);
                }
            }
        }
    });

    if side.tray {
        let cell = |k: usize| {
            let left = side.tray_x(cr.right, k);
            RECT { left, top, right: left + side.cell, bottom: bot }
        };
        if side.chev {
            let scale = press_scale(CHEV, hv(CHEV, hot == CHEV));
            SelectObject(dc, scaled_font(f_glyph, scale));
            text(dc, if at_top() { "⌄" } else { "⌃" }, expand(cell(0), scale), pal().dim, DT_CENTER);
            SelectObject(dc, f_glyph);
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
        // the primary bar's network icon, in its own cell: left click the quick panel, right
        // click the same connection/Properties/settings/troubleshoot menu (wnd.rs)
        let scale = press_scale(crate::WIFI_I, hv(crate::WIFI_I, hot == crate::WIFI_I));
        net_icon(dc, side.net_x(cr.right) + side.net_w / 2, mid, (icon_sc(17) as f32 * scale).round() as i32, f_glyph);
    }

    if side.clock {
        let cb = RECT { left: cr.right + side.shift - side.clock_w, top, right: cr.right + side.shift - sc(crate::BAR_EDGE), bottom: bot };
        let scale = press_scale(CLOCK, hv(CLOCK, hot == CLOCK));
        let (tm, dt) = clock_texts();
        SelectObject(dc, scaled_font(f_bold, scale));
        text(dc, &tm, expand(RECT { bottom: if dt.is_empty() { cb.bottom } else { mid + sc(1) }, ..cb }, scale), pal().text, DT_CENTER);
        SelectObject(dc, scaled_font(f_small, scale));
        text(dc, &dt, expand(RECT { top: mid - sc(1), ..cb }, scale), mix(pal().dim, pal().text, 0.35), DT_CENTER);
    }

    if side.widgets_w > 0 {
        crate::widgets::paint(dc, side.widgets_x(cr.right), top, bot);
    }
}

