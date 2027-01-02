//! Vertical bar painting layout.

use super::*;
use super::icons::battery_level;

/// The side bar: the same layout as the bottom one, run along the height (top to bottom: gear, search, Start, pins and windows,
/// tray, system, clock), icons only, or with the windows' titles (side_titles).
pub(super) unsafe fn paint_vert(dc: HDC, cr: RECT, fonts: [HFONT; 4]) {
    let [f_txt, f_small, f_glyph, f_bold] = fonts;
    let l = layout(cr.bottom);
    let fg = GetForegroundWindow();
    let (lft, rgt) = (sc(6), cr.right - sc(6));
    let cx = (lft + rgt) / 2;
    let left = i18n::style::side() == i18n::style::Side::Left;
    let hot = HOT.get();
    let cell = |y: i32, len: i32| RECT { left: lft, top: y, right: rgt, bottom: y + len };
    let titles = side_titles();
    super::smooth::islands_vert(dc, &l, cr); // Smooth: one capsule under each group, as on the bottom bar

    paint_lead(dc, &l, hot, f_glyph, cell);

    BTNS.with_borrow(|btns| {
        for (i, b) in btns.iter().take(PRIMARY_N.get()).enumerate() {
            let y = l.btn_pos(i as i32);
            let r = cell(y, l.bw);
            let mid = y + l.bw / 2;
            let act = b.wins.contains(&fg);
            let att = !act && flash_phase() && flashing_in(&b.wins); // flashing: blinks until it is activated (#129)
            let (th, tp, tr) = (hv(i as i32, hot == i as i32), press_t(i as i32), run_t(b, !b.wins.is_empty(), false));
            // no background on hover/click: the icon (and title) grow past the cell instead
            let grow = dock_grow(th, tp) * if att { 1.15 } else { 1.0 };
            if i == 0 {
                start_logo(dc, r, th, tp);
                continue;
            }
            let ic = match b.pin {
                Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                None => b.icon,
            };
            let ic = if ic.is_null() { b.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic }; // a pin whose icon failed to load (#91)
            // no pop-in: an icon is always drawn at the size it was loaded at (the 260 ms zoom read as "the icons
            // changed size when the app opened")
            let full = if titles { fit::side_icon(l.bw, icon_px().min(labeled_icon_cap()), sc(2)) } else { icon_px().min(l.bw - sc(6)) };
            let isz = ((full as f32 * app_icon::running_scale(tr).max(grow)).min((cr.right - sc(2)) as f32)) as i32;
            let (pl, gl) = bar_label_pad();
            let icx = if titles { lft + pl + full / 2 } else { cx };
            task_icon(dc, ic, icx - isz / 2, mid - isz / 2, isz, att, &b.wins);
            if titles && !b.wins.is_empty() {
                let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                let tc = if act || att { pal().text } else if min { mix(pal().dim, pal().text, 0.3) } else { mix(pal().text, pal().dim, 0.15) };
                SelectObject(dc, scaled_font(f_txt, grow));
                text(dc, &b.title, expand_left(RECT { left: lft + pl + full + gl, right: rgt - pl, ..r }, grow), tc, DT_LEFT);
            }
            if !b.wins.is_empty() {
                // the running-app pill stands on the edge facing the screen's border
                let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                let pl = sc(6); // fixed short mark: active shows by colour, not length
                let col = if act || att { pal().accent } else if min { mix(pal().dim, pal().bg, 0.45) } else { pal().dim };
                let px = if left { sc(1) } else { cr.right - sc(4) };
                app_mark(dc, RECT { left: px, top: mid - pl / 2, right: px + sc(3), bottom: mid + pl / 2 }, l.bw, &b.wins, col, act || att, true);
            }
        }
    });

    if let Some(at) = pinned_separator_at() { // pinned | running-only, in the existing gap
        let y = l.btn_pos(at as i32);
        if y > 0 && y < l.apps.0 { fill(dc, RECT { left: cx - sc(9), top: y - sc(3), right: cx + sc(9), bottom: y - sc(2) }, i18n::style::flow_colour(i18n::style::flow_phase()), 0); }
    }
    if !smooth_style() { fill(dc, RECT { left: cx - sc(9), top: l.apps.0 - sc(5), right: cx + sc(9), bottom: l.apps.0 - sc(5) + 1 }, pal().line, 0); }

    let has_chevron = tray::chevron_shown();
    if has_chevron {
        let turn = hv(TF_KEY, IsWindowVisible(TRAYFLY.get()) != 0);
        let scale = press_scale(TAPP, hv(TAPP, hot == TAPP || IsWindowVisible(TRAYFLY.get()) != 0));
        chevron(dc, cx, l.apps.0 + sc(TRAY_SLOT) / 2, (icon_sc(5) as f32 * scale).round() as i32, if left { 90.0 } else { 270.0 } + 180.0 * turn, mix(pal().text, pal().accent, turn));
    }
    SelectObject(dc, f_txt);
    let bar = bar_idx();
    TAPPS.with_borrow(|t| {
        for (k, &ix) in bar.iter().enumerate() {
            let (id, ti) = (k + 1, &t[ix]);
            let y = l.apps.0 + tray::tray_slot(k, has_chevron) as i32 * sc(TRAY_SLOT);
            if !ti.icon.is_null() {
                let r = tray::main_icon_bounds(cr, y);
                let size = ((r.right - r.left) as f32 * press_scale(TAPP + id as i32, hv(TAPP + id as i32, hot == TAPP + id as i32))).round() as i32;
                let (ix0, iy0) = ((r.left + r.right - size) / 2, (r.top + r.bottom - size) / 2);
                icon_contrast::draw(dc, ix0, iy0, ti.icon, size);
                tray_attention(dc, ix, ix0, iy0, size);
            }
        }
    });

    paint_power(dc, &l, hot, f_glyph, cell);
    // each system piece grows on its own; no group background
    let sys_scale = |k: i32| press_scale(k, hv(k, hot == k || fly::is_open(fly::Kind::Quick) && matches!(k, WIFI_I | VOL_I | BAT_I)));
    SelectObject(dc, f_bold);
    if lang_slot() > 0 {
        paint_language(dc, cell(l.sys.0, sc(lang_slot())), pal().text, sys_scale(LANG));
    }
    let y0 = l.sys.0 + sc(lang_slot());
    if net_slot() > 0 { net_icon(dc, cx, y0 + sc(SYS_WIFI) / 2, (icon_sc(17) as f32 * sys_scale(WIFI_I)).round() as i32, f_glyph); }
    let y1 = y0 + sc(net_slot());
    if vol_slot() > 0 {
        let scale = sys_scale(VOL_I);
        SelectObject(dc, scaled_font(f_glyph, scale));
        if !crate::status::themes::speaker(dc, cx, y1 + sc(SYS_VOL)/2, (icon_sc(19) as f32 * scale).round() as i32, pal().text) {
            let (vol, muted) = VOL.get();
            let vg = if muted || vol == 0 { "\u{E74F}" } else if vol < 34 { "\u{E993}" } else if vol < 67 { "\u{E994}" } else { "\u{E995}" };
            text(dc, vg, expand(cell(y1, sc(SYS_VOL)), scale), if muted { BAD } else { pal().text }, DT_CENTER);
        }
    }
    let (pct, ac) = BAT.get();
    if pct >= 0 {
        let col = battery_color(pct, ac, SAVER.load(Relaxed), pal().text);
        let scale = sys_scale(BAT_I);
        let (bw0, bh0) = (icon_sc(SYS_BAT_W), icon_sc(11));
        let (bw, bh) = ((bw0 as f32 * scale).round() as i32, (bh0 as f32 * scale).round() as i32);
        // the icon-over-percent block stands centred in its slot, not hugging its top
        // with all the air underneath (the slot is the horizontal width, run downwards)
        let slot_top = y1 + sc(vol_slot());
        let (bx, by) = (cx - bw / 2 - sc(1), slot_top + sc(19) + (bh0 - bh) / 2);
        if !crate::status::themes::battery(dc, cx, by + bw/2, bw + sc(1), col) {
            fill(dc, RECT { left: bx, top: by, right: bx + bw, bottom: by + bh }, col, sc(4));
            fill(dc, RECT { left: bx + sc(1), top: by + sc(1), right: bx + bw - sc(1), bottom: by + bh - sc(1) }, if glow_style() { rgb(8, 8, 10) } else { pal().bg }, sc(3));
            battery_level(dc, RECT { left: bx, top: by, right: bx + bw, bottom: by + bh }, pct, ac, col);
            fill(dc, RECT { left: bx + bw + sc(1), top: by + sc(3), right: bx + bw + sc(3), bottom: by + bh - sc(3) }, col, sc(1));
        }
        SelectObject(dc, scaled_font(f_small, scale));
        text(dc, &format!("{pct}%"), expand(cell(slot_top + sc(36), sc(20)), scale), pal().text, DT_CENTER);
    }
    if usb_slot() > 0 { // removable device plugged in: safe-exit entry, same as the bottom bar
        let scale = sys_scale(USB_I);
        SelectObject(dc, scaled_font(f_glyph, scale));
        text(dc, "\u{E88E}", expand(cell(y1 + sc(vol_slot()) + if pct >= 0 { sc(SYS_BAT) } else { 0 }, sc(SYS_USB)), scale), pal().text, DT_CENTER);
    }

    if l.clock.1 <= l.clock.0 { return; }
    let cb = cell(l.clock.0, l.clock.1 - l.clock.0);
    let scale = press_scale(CLOCK, hv(CLOCK, hot == CLOCK || fly::is_open(fly::Kind::Cal) && !fly::month_only()));
    let (tm, dt) = clock_texts_on(true);
    // the bar is too narrow for the week number beside the date: a third line, and the number alone where even that is cut
    let week = settings::clock_format::week(&display_now());
    let end = if week.is_some() { cb.bottom - (cb.bottom - cb.top) / 3 } else { cb.bottom };
    let mid = (cb.top + end) / 2;
    SelectObject(dc, scaled_font(f_bold, scale));
    text(dc, &tm, expand(RECT { left: cb.left, top: cb.top, right: cb.right, bottom: if dt.is_empty() { end } else { mid + sc(1) } }, scale), pal().text, DT_CENTER);
    SelectObject(dc, scaled_font(f_small, scale));
    text(dc, &dt, expand(RECT { left: cb.left, top: mid - sc(1), right: cb.right, bottom: end }, scale), mix(pal().dim, pal().text, 0.35), DT_CENTER);
    if let Some(n) = week {
        let label = settings::clock_format::week_label(n);
        let label = if text_size(dc, f_small, &label).0 > cb.right - cb.left { n.to_string() } else { label };
        text(dc, &label, expand(RECT { top: end, ..cb }, scale), mix(pal().dim, pal().text, 0.35), DT_CENTER);
    }
}

