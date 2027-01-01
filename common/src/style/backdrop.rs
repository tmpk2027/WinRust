//! GDI style backdrop painter and Win32 acrylic glass composition helper.
use super::{Style, mix, pal, rgb, style};

/// `backdrop` clipped to a rounded corner of diameter `radius_d` (device px): panels paint a
/// capsule corner and set the same window region, but the backdrop itself is a rectangle and
/// its square corners would glow past the capsule edge without the clip.
///
/// # Safety
/// `dc` must be a valid device context for the whole call.
pub unsafe fn backdrop_rounded(dc: windows_sys::Win32::Graphics::Gdi::HDC, r: windows_sys::Win32::Foundation::RECT, scale: f32, radius_d: i32) {
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, ExtSelectClipRgn, RGN_AND, RestoreDC, SaveDC};
    unsafe {
        let saved = SaveDC(dc);
        if radius_d > 0 {
            let rgn = CreateRoundRectRgn(r.left, r.top, r.right + 1, r.bottom + 1, radius_d, radius_d);
            ExtSelectClipRgn(dc, rgn, RGN_AND);
            DeleteObject(rgn as _);
        }
        backdrop(dc, r, scale);
        RestoreDC(dc, saved);
    }
}

/// # Safety
/// `dc` must be a valid device context for the whole call.
pub unsafe fn backdrop(dc: windows_sys::Win32::Graphics::Gdi::HDC, r: windows_sys::Win32::Foundation::RECT, scale: f32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    if crate::motion::glass_solid() {
        return; // transparency off / contrast theme: the caller's plain pal().bg stands, no glows or flow
    }
    let s = style();
    let ruby = s == Style::Ruby;
    let glows = s.glows();
    if s != Style::Road && !ruby && glows.is_none() {
        return;
    }
    let mut g: *mut GpGraphics = std::ptr::null_mut();
    if unsafe { GdipCreateFromHDC(dc, &mut g) } != 0 || g.is_null() {
        return;
    }
    // the glows and the lattice reach far past `r`: unclipped, a thin strip cost as much as the whole window
    unsafe { GdipSetClipRectI(g, r.left, r.top, r.right - r.left, r.bottom - r.top, CombineModeIntersect) };
    let argb = |c: u32, a: f32| ((a.clamp(0.0, 1.0) * 255.0) as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255);
    if let Some(glows) = glows {
        unsafe {
            tinted(g, r, glows, argb);
            if s.smooth_family() {
                // Smooth keeps its glass glows and Glow its deep black, but both get the dark
                // scrim + flowing band: bare glows lifted the ground under dim text below AA.
                colour_flow(g, r, argb, if s.glow() { 0.55 } else { 0.42 }, if s.glow() { 0.13 } else { 0.09 });
            }
            GdipDeleteGraphics(g);
        }
        return;
    }
    if ruby {
        // smooth: a vertical ruby gradient (lighter on top, near-black garnet below) and a soft gloss over the upper third
        let (x, y, w, h) = (r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1));
        let bg = pal().bg;
        unsafe {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            let mut br: *mut GpLineGradient = std::ptr::null_mut();
            GdipCreateLineBrushI(&Point { X: x, Y: y }, &Point { X: x, Y: y + h }, argb(mix(bg, rgb(150, 18, 42), 0.62), 1.0), argb(mix(bg, rgb(0, 0, 0), 0.25), 1.0), WrapModeTileFlipXY, &mut br);
            GdipFillRectangleI(g, br as *mut GpBrush, x, y, w, h);
            GdipDeleteBrush(br as *mut GpBrush);
            let gh = (h / 3).max(1);
            GdipCreateLineBrushI(&Point { X: x, Y: y }, &Point { X: x, Y: y + gh }, argb(rgb(255, 255, 255), 0.09), argb(rgb(255, 255, 255), 0.0), WrapModeTileFlipXY, &mut br);
            GdipFillRectangleI(g, br as *mut GpBrush, x, y, w, gh);
            GdipDeleteBrush(br as *mut GpBrush);
            GdipDeleteGraphics(g);
        }
        return;
    }
    let (x0, y0, w, h) = (r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
    let s = 58.0 * scale.max(0.5);
    let (cols, rows) = ((w / s) as i32 + 2, (h / (s * 0.866)) as i32 + 2);
    // a lattice of equilateral-ish triangles; each vertex nudged by a hash so the facets look cut by hand
    let pt = |i: i32, j: i32| {
        let (hx, hy) = (hash(i, j, 1) - 0.5, hash(i, j, 2) - 0.5);
        let off = if j & 1 == 1 { s * 0.5 } else { 0.0 };
        PointF { X: x0 + i as f32 * s - off + hx * s * 0.34, Y: y0 + j as f32 * s * 0.866 + hy * s * 0.3 - s * 0.4 }
    };
    let p = pal();
    let (bg, gold) = (p.bg, p.accent);
    unsafe {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        let mut br: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(0, &mut br);
        let mut pen: *mut GpPen = std::ptr::null_mut();
        GdipCreatePen1(0, 1.0, UnitPixel, &mut pen);
        for j in 0..rows {
            for i in 0..cols {
                let (a, b, c, d) = if j & 1 == 0 { (pt(i, j), pt(i + 1, j), pt(i, j + 1), pt(i + 1, j + 1)) } else { (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i + 2, j + 1)) };
                for (k, tri) in [[a, b, c], [b, d, c]].iter().enumerate() {
                    let v = hash(i, j, 3 + k as u32);
                    // light from the top left: most facets near white, some a touch warmer or greyer
                    let shade = if v < 0.5 { mix(bg, rgb(255, 255, 255), 0.25 + v) } else { mix(bg, rgb(226, 214, 190), (v - 0.5) * 0.45) };
                    GdipSetSolidFillColor(br, argb(shade, 1.0));
                    GdipFillPolygon(g, br as *mut GpBrush, tri.as_ptr(), 3, FillModeAlternate);
                    // facet edges: a hairline of white; one triangle in nine traced in gold
                    let (edge, wd) = if hash(i, j, 7 + k as u32) > 0.84 { (argb(gold, 0.6), 1.0 * scale) } else { (argb(rgb(255, 255, 255), 0.7), 0.6) };
                    GdipSetPenColor(pen, edge);
                    GdipSetPenWidth(pen, wd);
                    GdipDrawPolygon(g, pen, tri.as_ptr(), 3);
                }
            }
        }
        GdipDeletePen(pen);
        GdipDeleteBrush(br as *mut GpBrush);
        GdipDeleteGraphics(g);
    }
}

/// Colour glow's surfaces: a black-to-charcoal diagonal gradient with a soft iridescent light band
/// flowing across it (one slow pass, phase from the clock so repaints move it; still when Windows
/// animations are off). Painted over the coloured glows `tinted` laid down; text stays on near-black.
unsafe fn colour_flow(g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics, r: windows_sys::Win32::Foundation::RECT, argb: impl Fn(u32, f32) -> u32, scrim: f32, band_a: f32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let (x, y, w, h) = (r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1));
    unsafe {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        // diagonal fall: a touch of charcoal at the top-left, pure black at the bottom-right
        let mut br: *mut GpLineGradient = std::ptr::null_mut();
        GdipCreateLineBrushI(&Point { X: x, Y: y }, &Point { X: x + w, Y: y + h }, argb(rgb(38, 38, 42), scrim), argb(rgb(0, 0, 0), scrim), WrapModeTileFlipXY, &mut br);
        if !br.is_null() {
            GdipFillRectangleI(g, br as *mut GpBrush, x, y, w, h);
            GdipDeleteBrush(br as *mut GpBrush);
        }
        // the flowing colour band: a wide, faint diagonal streak whose centre travels left to right,
        // its hue cycling cyan -> violet -> magenta -> orange as it goes
        let phase = super::flow_phase();
        let band_colour = super::flow_colour(phase);
        let cx = x as f32 + (phase * 1.6 - 0.3) * w as f32;
        let bw = (w as f32 * 0.42).max(24.0);
        let slant = h as f32 * 0.55;
        let band = [
            PointF { X: cx - bw, Y: y as f32 },
            PointF { X: cx, Y: y as f32 },
            PointF { X: cx - slant, Y: (y + h) as f32 },
            PointF { X: cx - bw - slant, Y: (y + h) as f32 },
        ];
        let mut path: *mut GpPath = std::ptr::null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        if path.is_null() {
            return;
        }
        GdipAddPathPolygon(path, band.as_ptr(), 4);
        let mut pbr: *mut GpPathGradient = std::ptr::null_mut();
        GdipCreatePathGradientFromPath(path, &mut pbr);
        if !pbr.is_null() {
            GdipSetPathGradientCenterColor(pbr, argb(band_colour, band_a));
            let (edge, mut n) = (argb(band_colour, 0.0), 1);
            GdipSetPathGradientSurroundColorsWithCount(pbr, &edge, &mut n);
            GdipFillPath(g, pbr as *mut GpBrush, path);
            GdipDeleteBrush(pbr as *mut GpBrush);
        }
        GdipDeletePath(path);
        // an iridescent hairline along the top edge, hue travelling with the band
        let mut pen: *mut GpPen = std::ptr::null_mut();
        GdipCreatePen1(argb(super::flow_colour(phase + 0.25), 0.45), 1.0, UnitPixel, &mut pen);
        if !pen.is_null() {
            GdipDrawLine(g, pen, x as f32, y as f32 + 0.5, (x + w) as f32, y as f32 + 0.5);
            GdipDeletePen(pen);
        }
    }
}

/// The background of Sakura and Lagoon: the plain colour with three soft glows, top left, right and bottom. The glows
/// are soft enough to be made at an eighth of the size and stretched: at full size a resize repainted for too long.
unsafe fn tinted(g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics, r: windows_sys::Win32::Foundation::RECT, glows: [u32; 3], argb: impl Fn(u32, f32) -> u32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    const PARGB32: i32 = 0x000E_200B;
    let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
    let (sw, sh) = ((w / 8).max(2), (h / 8).max(2));
    // A large surface repaints on every hover/animation frame; rebuilding the glow bitmap each
    // time was pure waste (same size, ground and glows). Keep the last one per thread and only
    // stretch it instead of rebuilding it.
    type Key = (i32, i32, u32, [u32; 3]);
    // two slots: a panel and a thin strip alternate within one frame and must not evict each other
    thread_local! { static GLOW_BMP: std::cell::Cell<[(Key, usize); 2]> = const { std::cell::Cell::new([((0, 0, 0, [0; 3]), 0); 2]) }; }
    let key: Key = (sw, sh, pal().bg, glows);
    let slot = usize::from(w >= 320 && h >= 200);
    unsafe {
        let mut bmp: *mut GpBitmap = std::ptr::null_mut();
        let (k, ptr) = GLOW_BMP.get()[slot];
        if k == key && ptr != 0 {
            bmp = ptr as *mut GpBitmap;
        }
        if !bmp.is_null() {
            stretch_glows(g, r, bmp, sw, sh);
            return;
        }
        let mut small: *mut GpGraphics = std::ptr::null_mut();
        if GdipCreateBitmapFromScan0(sw, sh, 0, PARGB32, std::ptr::null(), &mut bmp) != 0 {
            return;
        }
        if GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut small) != 0 {
            GdipDisposeImage(bmp as *mut GpImage);
            return;
        }
        let (x, y) = (0, 0);
        let (full, g, w, h) = (g, small, sw, sh);
        let mut solid: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(pal().bg, 1.0), &mut solid);
        GdipFillRectangleI(g, solid as *mut GpBrush, x, y, w, h);
        GdipDeleteBrush(solid as *mut GpBrush);
        for (color, (at_x, at_y)) in glows.into_iter().zip([(0.05, 0.0), (1.0, 0.3), (0.35, 1.05)]) {
            let size = w.max(h) as f32 * 1.2;
            let mut path: *mut GpPath = std::ptr::null_mut();
            GdipCreatePath(FillModeAlternate, &mut path);
            GdipAddPathEllipse(path, x as f32 + w as f32 * at_x - size / 2.0, y as f32 + h as f32 * at_y - size / 2.0, size, size);
            let mut br: *mut GpPathGradient = std::ptr::null_mut();
            GdipCreatePathGradientFromPath(path, &mut br);
            if !br.is_null() {
                GdipSetPathGradientCenterColor(br, argb(color, 0.34));
                let (edge, mut n) = (argb(color, 0.0), 1);
                GdipSetPathGradientSurroundColorsWithCount(br, &edge, &mut n);
                GdipFillPath(g, br as *mut GpBrush, path);
                GdipDeleteBrush(br as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
        GdipDeleteGraphics(g);
        stretch_glows(full, r, bmp, sw, sh);
        let mut slots = GLOW_BMP.get();
        let old = slots[slot].1;
        slots[slot] = (key, bmp as usize);
        GLOW_BMP.set(slots);
        if old != 0 && old != bmp as usize {
            GdipDisposeImage(old as *mut GpImage);
        }
    }
}

/// Stretches the eighth-size glow picture over `r` (shared by the cached and fresh paths).
unsafe fn stretch_glows(g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics, r: windows_sys::Win32::Foundation::RECT, bmp: *mut windows_sys::Win32::Graphics::GdiPlus::GpBitmap, sw: i32, sh: i32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
        let mut wrap: *mut GpImageAttributes = std::ptr::null_mut();
        GdipCreateImageAttributes(&mut wrap);
        GdipSetImageAttributesWrapMode(wrap, WrapModeTileFlipXY, 0, 0); // no fading toward the edges
        GdipSetInterpolationMode(g, InterpolationModeBilinear);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        let (dw, dh) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        GdipDrawImageRectRectI(g, bmp as *mut GpImage, r.left, r.top, dw, dh, 0, 0, sw, sh, UnitPixel, wrap, 0, std::ptr::null_mut());
        GdipDisposeImageAttributes(wrap);
    }
}

/// 0..1 from a lattice point (stable between paints).
pub(super) fn hash(i: i32, j: i32, salt: u32) -> f32 {
    let mut x = (i as u32).wrapping_mul(0x9E37_79B1) ^ (j as u32).wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

///
/// # Safety
/// `hwnd` must be a valid, live window handle for the duration of this call.
pub unsafe fn set_glass(hwnd: windows_sys::Win32::Foundation::HWND, tint: u32, alpha: Option<u8>) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    #[repr(C)]
    struct Accent { state: u32, flags: u32, color: u32, anim: u32 }
    #[repr(C)]
    struct Data { attr: u32, data: *mut Accent, size: usize }
    type Swca = unsafe extern "system" fn(windows_sys::Win32::Foundation::HWND, *mut Data) -> i32;
    let u: Vec<u16> = "user32.dll\0".encode_utf16().collect();
    let Some(f) = (unsafe { GetProcAddress(GetModuleHandleW(u.as_ptr()), c"SetWindowCompositionAttribute".as_ptr() as *const u8) }) else { return };
    let f: Swca = unsafe { std::mem::transmute(f) };
    // transparency off / contrast theme: acrylic would ignore both, so it is never enabled then
    let alpha = if crate::motion::glass_solid() { None } else { alpha };
    // ACCENT_ENABLE_ACRYLICBLURBEHIND (4) takes an ABGR tint; ACCENT_DISABLED (0) takes the glass away
    let (r, g, b) = (tint & 255, (tint >> 8) & 255, (tint >> 16) & 255);
    let mut a = match alpha {
        Some(al) => Accent { state: 4, flags: 2, color: (al as u32) << 24 | b << 16 | g << 8 | r, anim: 0 },
        None => Accent { state: 0, flags: 0, color: 0, anim: 0 },
    };
    let mut d = Data { attr: 19 /* WCA_ACCENT_POLICY */, data: &mut a, size: std::mem::size_of::<Accent>() };
    unsafe { f(hwnd, &mut d) };
}

