use super::*;
use std::result::Result::Ok;
use super::font::{desktop_logfont, wrap_label};
use super::input::{desk_list_sub};
use super::render::{render_core};
use std::{mem::size_of, ptr};
use crate::wm::WM_DESK_RENDER;

/// Draws the wrapped, centred label with GDI (hinted glyphs, grayscale AA) into a white-on-black DIB
/// and returns its coverage as an alpha mask. The label is `max_w` wide, uses the font's own line
/// height, and is limited to `lines` lines with `…` on the last line when the text does not fit.
unsafe fn gdi_text_mask(lf: &LOGFONTW, text: &str, max_w: i32, lines: u8, pad: i32) -> Option<(Vec<u8>, i32, i32, i32)> {
    let hdc = CreateCompatibleDC(ptr::null_mut());
    if hdc.is_null() { return None; }
    let hfont = CreateFontIndirectW(lf);
    if hfont.is_null() { DeleteDC(hdc); return None; }
    let old_font = SelectObject(hdc, hfont as HGDIOBJ);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, 0x00FF_FFFF); // COLORREF 0x00BBGGRR: white
    let mut tm: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(hdc, &mut tm);
    let line_h = (tm.tmHeight + tm.tmExternalLeading).max(1);
    let measure = move |s: &str| -> i32 {
        let u: Vec<u16> = s.encode_utf16().collect();
        let mut sz: SIZE = std::mem::zeroed();
        GetTextExtentPoint32W(hdc, u.as_ptr(), u.len() as i32, &mut sz);
        sz.cx
    };
    let wrapped = wrap_label(text, max_w, lines as usize, &measure);
    let measured_h = line_h * wrapped.len() as i32;
    let (bw, bh) = (max_w + pad * 2, measured_h + pad * 2 + 2);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: bw, biHeight: -bh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
    let mut bits: *mut std::ffi::c_void = ptr::null_mut();
    let bmp = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        SelectObject(hdc, old_font); DeleteObject(hfont as HGDIOBJ); DeleteDC(hdc);
        return None;
    }
    let old_bmp = SelectObject(hdc, bmp as HGDIOBJ);
    std::ptr::write_bytes(bits as *mut u8, 0, (bw * bh) as usize * 4);
    for (i, line) in wrapped.iter().enumerate() {
        let u: Vec<u16> = line.encode_utf16().collect();
        if u.is_empty() { continue; }
        let top = pad + i as i32 * line_h;
        let mut dr = RECT { left: pad, top, right: pad + max_w, bottom: top + line_h };
        DrawTextW(hdc, u.as_ptr(), u.len() as i32, &mut dr, DT_CENTER | DT_SINGLELINE | DT_NOPREFIX);
    }
    // White on black. ClearType writes each sub-pixel's coverage into the R, G and B channels of
    // edge pixels; averaging them recovers the pixel's perceived coverage. Taking the largest
    // channel instead inflates the ink by about a third and makes the glyphs look bold.
    let alpha: Vec<u8> = std::slice::from_raw_parts(bits as *const u32, (bw * bh) as usize)
        .iter()
        .map(|&p| (((p & 0xFF) + ((p >> 8) & 0xFF) + ((p >> 16) & 0xFF) + 1) / 3) as u8)
        .collect();
    SelectObject(hdc, old_bmp);
    DeleteObject(bmp as HGDIOBJ);
    SelectObject(hdc, old_font);
    DeleteObject(hfont as HGDIOBJ);
    DeleteDC(hdc);
    Some((alpha, bw, bh, measured_h))
}

unsafe fn build_cached_label(key: &LabelKey) -> Option<CachedLabel> {
    let max_w = key.max_w.max(24);
    let pad = 4i32; // the 5x5 blur reaches 2 px, the shadow sits 1 px down and right
    let (alpha_mask, bw, bh, measured_h) = gdi_text_mask(&desktop_logfont(), &key.text, max_w, key.lines, pad)?;
    let shadow = crate::desktop::shadow::desktop_label_shadows();
    let mut final_px = composite_label(&alpha_mask, bw as usize, bh as usize, shadow).into_boxed_slice();
    let mut gp: *mut GpBitmap = ptr::null_mut();
    if GdipCreateBitmapFromScan0(bw, bh, bw * 4, PX_PARGB, final_px.as_mut_ptr() as *mut u8, &mut gp) != 0 || gp.is_null() { return None; }
    Some(CachedLabel { gp, w: bw, h: bh, text_h: measured_h, pad, _buf: final_px })
}

pub(super) unsafe fn ensure_label(text: &str, max_w: i32, font_px: f32, lines: u8) -> Option<(*mut GpBitmap, i32, i32, i32, i32)> {
    let key = LabelKey { text: text.to_string(), max_w: max_w.max(24), px10: (font_px * 10.0).round() as i32, lines };
    if let Some(hit) = LABELS.with_borrow(|m| m.get(&key).map(|c| (c.gp, c.w, c.h, c.text_h, c.pad))) { return Some(hit); }
    let built = build_cached_label(&key)?;
    let info = (built.gp, built.w, built.h, built.text_h, built.pad);
    LABELS.with_borrow_mut(|m| { if m.len() > 512 { m.clear(); } m.insert(key, built); });
    Some(info)
}

pub(super) unsafe fn draw_crisp_marquee(g: *mut GpGraphics, mr: RECT, accent: u32) {
    let (w, h) = (mr.right - mr.left, mr.bottom - mr.top);
    if w <= 1 || h <= 1 { return; }
    GdipSetSmoothingMode(g, SmoothingModeNone);
    GdipSetPixelOffsetMode(g, PixelOffsetModeNone);
    let (mut br, mut pen) = (ptr::null_mut(), ptr::null_mut());
    if GdipCreateSolidFill(argb(66, accent), &mut br) == 0 && !br.is_null() { GdipFillRectangleI(g, br as *mut GpBrush, mr.left, mr.top, w, h); GdipDeleteBrush(br as *mut GpBrush); }
    if GdipCreatePen1(argb(225, accent), 1.0, UnitPixel, &mut pen) == 0 && !pen.is_null() { GdipDrawRectangleI(g, pen, mr.left, mr.top, w - 1, h - 1); GdipDeletePen(pen); }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
}

pub unsafe fn clear_label_cache() {
    LABELS.with_borrow_mut(|m| m.clear());
    SYS_FONT.with_borrow_mut(|f| *f = None);
}

fn rects_eq(a: &[RECT], b: &[RECT]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.left == y.left && x.top == y.top && x.right == y.right && x.bottom == y.bottom)
}

pub(super) fn mark_surface_dirty() {
    SURFACE_DIRTY.set(true);
    SURFACE.with(|s| if let Ok(mut s) = s.try_borrow_mut() { s.ready = false; });
}

#[allow(dead_code)]
pub(super) fn surface_is_ready() -> bool {
    !SURFACE_DIRTY.get() && SURFACE.with(|s| s.try_borrow().is_ok_and(|s| s.ready))
}

pub unsafe fn set_live(h: HWND, list: HWND, active: bool, cutouts: Vec<RECT>) {
    let was = LIVE_MODE.get();
    let changed = STATE.with_borrow_mut(|s| { let ch = was != active || !rects_eq(&s.cutouts, &cutouts); s.cutouts = cutouts; s.pending = false; ch });
    LIVE_MODE.set(active);
    if !changed { return; }
    mark_surface_dirty();
    let ex = GetWindowLongPtrW(list, GWL_EXSTYLE);
    if active {
        if !was {
            if (ex & WS_EX_LAYERED as isize) != 0 { SetWindowLongPtrW(list, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize)); }
            SetWindowLongPtrW(list, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
        }
        render_core(list, None, None);
    } else {
        SetWindowLongPtrW(list, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
        render_core(list, None, None);
        RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
}

pub unsafe fn invalidate_wallpaper(list: HWND) { mark_surface_dirty(); request_render(list); }

pub unsafe fn request_render(list: HWND) {
    if list.is_null() || !ATTACHED.get() || SUPPRESS_POST.get() { return; }
    // While icons are being dragged, a full-surface render on every item-state change made every
    // other icon flicker; the ghost and drop highlight paint only their own dirty rects, and the
    // drag's end asks for the full render again.
    if crate::desk::dragging() { return; } // the drag's end asks for the full render again
    let post = STATE.with_borrow_mut(|s| if s.pending { false } else { s.pending = true; true });
    if post && PostMessageW(list, WM_DESK_RENDER, 0, 0) == 0 {
        // Message queue full or window gone: never leave `pending` stuck true (that swallowed every later render until a
        // hover happened to paint the tile directly). Clear the flag and render synchronously if we can.
        STATE.with_borrow_mut(|s| s.pending = false);
        render_core(list, None, None);
    }
}

pub(super) fn drag_ghost_bounds(g: &DragGhost, px: i32) -> Option<RECT> {
    let mut bounds = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    for icon in &g.icons {
        let r = RECT { left: icon.x - 2, top: icon.y - 2, right: icon.x + px + 2, bottom: icon.y + px + 2 };
        bounds = rect_union(bounds, r);
    }
    (!rect_empty(bounds)).then_some(bounds)
}

/// Repaint `rects` (old and new positions of a moving thing) as separate dirty rects when their
/// union bounding box would repaint far more than both together: a ghost jumping across the
/// desktop otherwise repaints everything between its old and new cells, every frame.
/// Repaint only one icon's tile after a selection/focus change. A full-surface
/// render for every click made neighbouring icons flicker (wallpaper blit +
/// every label redrawn); the tile (plus room for the expanded label) is enough.
pub unsafe fn render_item_state(list: HWND, idx: usize) {
    if list.is_null() || !ATTACHED.get() || crate::desk::dragging() { return; }
    let st = SendMessageW(list, LVM_GETITEMSTATE, idx, (LVIS_SELECTED | LVIS_DROPHILITED) as isize) as u32;
    let tile = STATE.with_borrow_mut(|s| {
        let it = s.items_mut().get_mut(idx)?;
        it.sel = st & LVIS_SELECTED != 0;
        it.drop_lit = st & LVIS_DROPHILITED != 0;
        Some(it.tile)
    });
    if let Some(tile) = tile {
        render_rects(list, &[rect_inflate(tile, crate::ui::sc(28))]);
    } else {
        request_render(list);
    }
}

pub(super) unsafe fn render_rects(list: HWND, rects: &[RECT]) {
    let rects: Vec<RECT> = rects.iter().copied().filter(|r| !rect_empty(*r)).collect();
    if rects.is_empty() { return; }
    let area = |r: &RECT| (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
    let union = rects.iter().fold(rects[0], |a, &b| rect_union(a, b));
    if rects.len() > 1 && area(&union) > rects.iter().map(area).sum::<i64>() * 3 / 2 {
        for r in rects { render_core(list, Some(r), None); }
    } else {
        render_core(list, Some(union), None);
    }
}

thread_local! {
    /// (bits, w, h, bitmap, graphics): the GDI+ wrapper of the surface, rebuilt only when it moves/resizes.
    static GP_SURFACE: Cell<(usize, i32, i32, usize, usize)> = const { Cell::new((0, 0, 0, 0, 0)) };
    static ALPHA_ATTRS: RefCell<Vec<(u32, usize)>> = const { RefCell::new(Vec::new()) };
}

/// The cached GDI+ graphics over the surface bits (null on failure). Creating the bitmap+graphics
/// pair from scratch was part of every drag frame; the surface itself rarely moves.
pub(super) unsafe fn gp_surface(bits: *mut u32, w: i32, h: i32) -> *mut GpGraphics {
    let (b, cw, ch, bmp, g) = GP_SURFACE.get();
    if b == bits as usize && cw == w && ch == h && g != 0 { return g as *mut GpGraphics; }
    if g != 0 { GdipDeleteGraphics(g as *mut GpGraphics); }
    if bmp != 0 { GdipDisposeImage(bmp as *mut GpImage); }
    GP_SURFACE.set((0, 0, 0, 0, 0));
    let mut bmp: *mut GpBitmap = ptr::null_mut();
    if GdipCreateBitmapFromScan0(w, h, w * 4, PX_PARGB, bits as *mut u8, &mut bmp) != 0 || bmp.is_null() { return ptr::null_mut(); }
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g) != 0 || g.is_null() {
        GdipDisposeImage(bmp as *mut GpImage);
        return ptr::null_mut();
    }
    GP_SURFACE.set((bits as usize, w, h, bmp as usize, g as usize));
    g
}

/// A cached constant-alpha image attribute (the drag ghost at 0.72, cut files at 0.5): building
/// one per icon per frame was pure churn. Never disposed; a handful live for the process.
pub(super) unsafe fn alpha_attrs(alpha: f32) -> *mut GpImageAttributes {
    let key = alpha.to_bits();
    if let Some(ia) = ALPHA_ATTRS.with_borrow(|v| v.iter().find(|(k, _)| *k == key).map(|&(_, ia)| ia)) { return ia as *mut GpImageAttributes; }
    let mut ia: *mut GpImageAttributes = ptr::null_mut();
    if GdipCreateImageAttributes(&mut ia) != 0 || ia.is_null() { return ptr::null_mut(); }
    let cm = ColorMatrix { m: [1.0,0.0,0.0,0.0,0.0, 0.0,1.0,0.0,0.0,0.0, 0.0,0.0,1.0,0.0,0.0, 0.0,0.0,0.0,alpha,0.0, 0.0,0.0,0.0,0.0,1.0] };
    GdipSetImageAttributesColorMatrix(ia, ColorAdjustTypeBitmap, 1, &cm, ptr::null(), ColorMatrixFlagsDefault);
    ALPHA_ATTRS.with_borrow_mut(|v| v.push((key, ia as usize)));
    ia
}

pub unsafe fn set_drag_ghost(list: HWND, ghost: Option<DragGhost>) {
    let px = STATE.with_borrow(|s| s.icon_px.max(1));
    let same = STATE.with_borrow(|s| s.drag_ghost == ghost);
    if same { return; }
    let new_rect = ghost.as_ref().and_then(|g| drag_ghost_bounds(g, px));
    let old = STATE.with_borrow_mut(|s| std::mem::replace(&mut s.drag_ghost, ghost));
    let old_rect = old.as_ref().and_then(|g| drag_ghost_bounds(g, px));
    render_rects(list, &[old_rect.unwrap_or_default(), new_rect.unwrap_or_default()]);
}

/// The drop highlight moved from item `old` to item `new`: repaint only those two tiles.
pub unsafe fn set_drop_lit(list: HWND, old: isize, new: isize) {
    let dirty = STATE.with_borrow_mut(|s| {
        let mut dirty = Vec::new();
        for it in s.items_mut() {
            let want = it.idx as isize == new;
            if it.drop_lit != want && (it.idx as isize == old || want) {
                it.drop_lit = want;
                dirty.push(rect_inflate(it.tile, 6));
            }
        }
        dirty
    });
    render_rects(list, &dirty);
}

pub unsafe fn attach(list: HWND) {
    ATTACHED.set(true);
    SetWindowSubclass(list, Some(desk_list_sub), 2, 0);
    let st = GetWindowLongPtrW(list, GWL_STYLE);
    if (st & (WS_HSCROLL | WS_VSCROLL) as isize) != 0 {
        SetWindowLongPtrW(list, GWL_STYLE, st & !(WS_HSCROLL | WS_VSCROLL) as isize);
    }
}

/// Returns the surface size for `list`. In layered live-wallpaper mode `UpdateLayeredWindow` resizes the window rect
/// to `psize`, so we must use `GetWindowRect` rather than `GetClientRect` (otherwise any non-client inset such as
/// scrollbars creates a `UpdateLayeredWindow -> WM_SIZE -> shrink` loop that collapses the desktop to a tiny speck).
pub(super) unsafe fn surface_extent(list: HWND, live: bool) -> (i32, i32) {
    if live {
        let mut wr: RECT = std::mem::zeroed();
        if GetWindowRect(list, &mut wr) == 0 { return (0, 0); }
        (wr.right - wr.left, wr.bottom - wr.top)
    } else {
        let mut cr: RECT = std::mem::zeroed();
        if GetClientRect(list, &mut cr) == 0 { return (0, 0); }
        (cr.right, cr.bottom)
    }
}
