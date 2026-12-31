//! topbar: Dynamic Island GDI+ shapes, equalizer, battery badge, and font cache.

use super::*;

/// The battery glyph and its percent, right-aligned in `r`.
pub(super) unsafe fn battery(dc: HDC, r: RECT, pct: i32, ac: bool, glyph_c: u32, text_c: u32, fonts: &Fonts) {
    SelectObject(dc, fonts.small);
    let pr = RECT { left: r.right - sc(40), ..r };
    text(dc, &format!("{pct}%"), pr, text_c, DT_RIGHT);
    SelectObject(dc, fonts.glyph);
    text(dc, if ac { "\u{E83E}" } else { "\u{E83F}" }, RECT { left: pr.left - sc(28), right: pr.left - sc(4), ..r }, glyph_c, DT_CENTER);
}

/// "Sun, 13 Dec" in the user's language.
pub(super) unsafe fn long_date() -> String {
    let t = display_now();
    let mut b = [0u16; 64];
    let n = GetDateFormatW(0x0400, 0, &t, wide("ddd, d MMM").as_ptr(), b.as_mut_ptr(), 64).max(1) as usize - 1;
    String::from_utf16_lossy(&b[..n])
}

/// The music waveform: seven bars following the live output peak (home::peak), coloured with a
/// flowing accent-to-cyan-to-magenta gradient. Silence settles to a low idle wave.
pub(super) unsafe fn equalizer(dc: HDC, x: i32, mid: i32, phase: f32, c: u32) {
    let (bw, gap, maxh) = (sc(2).max(2), sc(2).max(1), sc(16) as f32);
    let bars = pure::wave_bars(home::peak(), phase, 7);
    for (i, k) in bars.iter().enumerate() {
        let bh = (maxh * k).round().max(2.0) as i32;
        let bx = x + i as i32 * (bw + gap);
        let flow = (phase * 0.6 + i as f32 * 0.35).sin() * 0.5 + 0.5;
        let col = mix(mix(c, rgb(0, 220, 255), flow * 0.7), rgb(255, 80, 200), flow * flow * 0.45);
        round_fill(dc, RECT { left: bx, top: mid - bh / 2, right: bx + bw, bottom: mid - bh / 2 + bh }, col, bw as f32);
    }
}

/// A rectangle in `c` (GDI+), rounded unless the style is square.
pub(super) unsafe fn round_fill(dc: HDC, r: RECT, c: u32, d: f32) {
    let argb = 0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255);
    gp_rounded(dc, r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, d, false, argb);
}

/// The pill's shape in white on black: `d` is the corner diameter; a notch keeps square top corners.
pub(super) unsafe fn pill_mask(dc: HDC, w: i32, h: i32, d: f32, square_top: bool) {
    gp_rounded(dc, 0.0, 0.0, w as f32, h as f32, d, square_top, 0xFFFF_FFFF);
}

/// One capsule of the split compact island in the mask: the gaps between capsules stay
/// black, so their alpha is 0 and clicks there fall through to the window underneath.
pub(super) unsafe fn capsule_mask(dc: HDC, r: RECT, square_top: bool) {
    let d = ((r.bottom - r.top) as f32).min(sc(56) as f32); // a capsule while compact, soft corners while merging into the panel
    gp_rounded(dc, r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, d, square_top, 0xFFFF_FFFF);
}

/// The Smooth flow rim round one capsule or the whole panel: the shared iridescent
/// colour at the shared phase, so the island's light runs in step with the bar's
/// islands. Still (one colour, no travelling head) with Windows animations off,
/// because `flow_phase` itself stands still then.
pub(super) unsafe fn flow_rim(dc: HDC, r: RECT, d: f32, square_top: bool) {
    let (x, y) = (r.left as f32 + 0.5, r.top as f32 + 0.5);
    let (w, h) = ((r.right - r.left) as f32 - 1.0, (r.bottom - r.top) as f32 - 1.0);
    if w < 8.0 || h < 8.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let path = gp_path(x, y, w, h, d, square_top);
    let c = winrust_common::style::flow_colour(winrust_common::style::flow_phase());
    let argb = 0xC800_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255);
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(argb, (1.2 * SCALE.get()).max(1.0), UnitPixel, &mut pen);
    if !pen.is_null() {
        windows_sys::Win32::Graphics::GdiPlus::GdipDrawPath(g, pen, path);
        GdipDeletePen(pen);
    }
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

/// The rounded-rectangle path every island shape shares (fill, mask and rim alike,
/// so they can never disagree about where the edge is).
unsafe fn gp_path(x: f32, y: f32, w: f32, h: f32, d: f32, square_top: bool) -> *mut GpPath {
    let d = d.min(w).min(h).max(0.5);
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    if square_top {
        windows_sys::Win32::Graphics::GdiPlus::GdipAddPathLine(path, x, y, x + w, y);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    } else {
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    }
    GdipClosePathFigure(path);
    path
}

pub(super) unsafe fn gp_rounded(dc: HDC, x: f32, y: f32, w: f32, h: f32, d: f32, square_top: bool, argb: u32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        // no GDI+: a plain GDI round rect (jagged, but there)
        let b = CreateSolidBrush((argb >> 16 & 255) | (argb & 0xFF00) | (argb & 255) << 16);
        let (ob, op) = (SelectObject(dc, b), SelectObject(dc, GetStockObject(NULL_PEN)));
        RoundRect(dc, x as i32, y as i32, (x + w) as i32 + 1, (y + h) as i32 + 1, d as i32, d as i32);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        DeleteObject(b);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    // the island is Smooth in every style: always rounded, never the square-corner look
    let path = gp_path(x, y, w, h, d, square_top);
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(argb, &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

pub(super) struct Fonts {
    pub(super) big: HFONT,
    pub(super) semi: HFONT,
    pub(super) title: HFONT,
    pub(super) small: HFONT,
    pub(super) glyph: HFONT,
    pub(super) art: HFONT,
}

thread_local! {
    pub(super) static FONTS: RefCell<Option<(Fonts, u32)>> = const { RefCell::new(None) };
}

/// The island's fonts, made again when the scale changes.
pub(super) unsafe fn island_fonts(zoom: f32) -> Fonts {
    let key = (SCALE.get() * zoom).to_bits();
    FONTS.with_borrow_mut(|f| {
        if f.as_ref().is_none_or(|(_, k)| *k != key) {
            if let Some((old, _)) = f.take() {
                for h in [old.big, old.semi, old.title, old.small, old.glyph, old.art] {
                    DeleteObject(h);
                }
            }
            // always the system sans (Segoe UI Variable / Segoe UI): the island looks modern in every style, colours still follow it
            let (face, gface) = (wide(winrust_common::style::sans_face()), wide(winrust_common::style::icon_face()));
            let font = |f: &[u16], px: i32, wt: i32| CreateFontW(-(px as f32 * SCALE.get() * zoom).round() as i32, 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, f.as_ptr());
            *f = Some((Fonts { big: font(&face, 24, 600), semi: font(&face, 12, 600), title: font(&face, 13, 600), small: font(&face, 11, 400), glyph: font(&gface, 13, 400), art: font(&gface, 17, 400) }, key));
        }
        let (x, _) = f.as_ref().unwrap();
        Fonts { big: x.big, semi: x.semi, title: x.title, small: x.small, glyph: x.glyph, art: x.art }
    })
}

/// The mask shapes: the separate capsules while split (gaps stay black, so their alpha
/// is 0 and clicks fall through), else the one pill/panel. `radius` is the merged
/// shape's corner diameter.
pub(super) unsafe fn mask_shapes(dc: HDC, caps: &[capsules::Capsule], split: f32, lw: f32, lh: f32, w: i32, h: i32, radius: f32) {
    if split > 0.01 && caps.len() > 1 {
        for i in 0..caps.len() {
            capsule_mask(dc, capsules::rect(caps, i, lw, lh, split), notch());
        }
    } else {
        pill_mask(dc, w, h, radius, notch());
    }
}

/// The glass body over the mask: each capsule/panel filled, a soft top highlight, then
/// the flowing rim. One shape list for fill, highlight and rim, so they cannot disagree.
pub(super) unsafe fn glass_shapes(dc: HDC, caps: &[capsules::Capsule], split: f32, lw: f32, lh: f32, w: i32, h: i32, radius: f32, bg_argb: u32, highlight: u32) {
    let split_caps = split > 0.01 && caps.len() > 1;
    let shapes: Vec<RECT> = if split_caps {
        (0..caps.len()).map(|i| capsules::rect(caps, i, lw, lh, split)).collect()
    } else {
        vec![RECT { left: 0, top: 0, right: w, bottom: h }]
    };
    let inset = sc(1).max(1) as f32;
    for r in &shapes {
        let (iy, ih) = if notch() { (0.0, h as f32 - inset) } else { (inset, h as f32 - 2.0 * inset) };
        let d = if split_caps { ih.min(sc(56) as f32) } else { (radius - 2.0 * inset).max(1.0) };
        gp_rounded(dc, r.left as f32 + inset, iy, (r.right - r.left) as f32 - 2.0 * inset, ih, d, notch(), bg_argb);
        if lh > NUB.1 + 2.0 {
            round_fill(dc, RECT { left: r.left + sc(6), top: r.top + sc(1), right: r.right - sc(6), bottom: r.top + sc(3) }, highlight, sc(2) as f32);
            flow_rim(dc, *r, if split_caps { ((r.bottom - r.top) as f32).min(sc(56) as f32) } else { radius }, notch());
        }
    }
}
