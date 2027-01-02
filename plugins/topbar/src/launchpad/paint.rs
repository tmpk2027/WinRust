//! Painting the Launchpad grid: the style's own backdrop (the Glow style's colour flow included,
//! so the grid matches the bar and Start), soft aurora glows in the corners, glass tiles and a
//! search pill with a flowing accent line. Text stays on the palette's colours for contrast;
//! the glows are faint and behind everything.

use super::*;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject, FillRect, HBITMAP,
};

/// The search pill's rect, unscaled: centred, at most 560 px wide.
pub(super) fn search_rect(w: i32) -> (i32, i32, i32, i32) {
    let pw = 560.min((w - 64).max(200));
    ((w - pw) / 2, 56, (w + pw) / 2, 104)
}

fn argb(c: u32, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0) as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)
}

/// A soft radial glow: an ellipse whose centre is `c` at alpha `a`, fading to nothing at the rim.
unsafe fn glow(dc: HDC, cx: i32, cy: i32, rx: i32, ry: i32, c: u32, a: f32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathEllipse(path, (cx - rx) as f32, (cy - ry) as f32, (rx * 2) as f32, (ry * 2) as f32);
    let mut br: *mut GpPathGradient = null_mut();
    GdipCreatePathGradientFromPath(path, &mut br);
    if !br.is_null() {
        GdipSetPathGradientCenterColor(br, argb(c, a));
        let edge = argb(c, 0.0);
        let mut n = 1;
        GdipSetPathGradientSurroundColorsWithCount(br, &edge, &mut n);
        GdipFillPath(g, br as *mut GpBrush, path);
        GdipDeleteBrush(br as *mut GpBrush);
    }
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

/// The hue of the flowing line, cycling cyan -> violet -> magenta -> orange (the Glow style's
/// stops, so the two flows agree); still when Windows animations are off.
fn flow_colour() -> u32 { winrust_common::style::flow_colour(winrust_common::style::flow_phase()) }

/// Start's cached icon for a path, queueing it in the background when missing (the timer
/// repaints as they land).
unsafe fn cached_icon(path: &[u16], px: i32) -> HICON {
    fly::ICONS.with_borrow_mut(|m| {
        if let Some(&ic) = m.get(path) {
            ic
        } else {
            m.insert(path.to_vec(), null_mut());
            fly::enqueue_icon(path.to_vec(), px);
            null_mut()
        }
    })
}

pub(super) unsafe fn paint(hw: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hw, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(hw, &mut rc);
    let (pw, ph) = (rc.right.max(1), rc.bottom.max(1));
    // double-buffered: a full-screen grid must not flicker tile by tile
    let mem = CreateCompatibleDC(hdc);
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = pw;
    bi.bmiHeader.biHeight = -ph;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let mut bits = null_mut();
    let bmp: HBITMAP = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let ob = SelectObject(mem, bmp as _);
    SetBkMode(mem, TRANSPARENT as i32);
    draw(mem, pw, ph);
    BitBlt(hdc, 0, 0, pw, ph, mem, 0, 0, SRCCOPY);
    SelectObject(mem, ob);
    DeleteObject(bmp as _);
    DeleteDC(mem);
    EndPaint(hw, &ps);
}

unsafe fn draw(dc: HDC, pw: i32, ph: i32) {
    let p = pal();
    let (w, _h) = SIZE.get();
    let bg = CreateSolidBrush(p.bg);
    FillRect(dc, &RECT { left: 0, top: 0, right: pw, bottom: ph }, bg);
    DeleteObject(bg as _);
    winrust_common::style::backdrop(dc, RECT { left: 0, top: 0, right: pw, bottom: ph }, sc(100) as f32 / 100.0);
    // aurora corners: cyan top-left, violet bottom-right, magenta top-right, all faint
    let dim = if style().light() { 0.10 } else { 0.16 };
    glow(dc, sc(-80), sc(-60), sc(560), sc(380), rgb(45, 212, 255), dim);
    glow(dc, pw - sc(-80), ph - sc(-60), sc(620), sc(420), rgb(139, 92, 246), dim);
    glow(dc, pw - sc(120), sc(-140), sc(420), sc(300), rgb(236, 72, 200), dim * 0.7);

    let [f_txt, f_small, f_glyph, f_bold] = bar_fonts();
    // the search pill: glass, with the flowing accent line along its bottom edge
    let (sx, sy, sx2, sy2) = search_rect(w);
    let pill = RECT { left: sc(sx), top: sc(sy), right: sc(sx2), bottom: sc(sy2) };
    fill(dc, pill, mix(p.bg, p.text, 0.08), sc(24));
    fill(dc, RECT { left: pill.left + sc(18), top: pill.bottom - sc(3), right: pill.right - sc(18), bottom: pill.bottom - sc(1) }, flow_colour(), sc(2));
    SelectObject(dc, f_glyph);
    text(dc, "\u{E721}", RECT { left: pill.left + sc(14), top: pill.top, right: pill.left + sc(44), bottom: pill.bottom }, p.dim, DT_CENTER);
    SelectObject(dc, f_txt);
    QUERY.with_borrow(|q| {
        let at = RECT { left: pill.left + sc(48), top: pill.top, right: pill.right - sc(18), bottom: pill.bottom };
        let pre = ime::preedit();
        if q.is_empty() && pre.is_empty() {
            text(dc, t!("Поиск приложений", "Search apps", zh: "搜索应用", tw: "搜尋應用程式", es: "Buscar aplicaciones", uk: "Пошук програм", ja: "アプリを検索", pt: "Pesquisar aplicativos", de: "Apps suchen", fr: "Rechercher des applications", tr: "Uygulama ara", ko: "앱 검색"), at, p.dim, DT_LEFT);
        } else {
            // the IME preedit rides after the query, underlined until it is committed
            text(dc, &format!("{q}{pre}"), at, p.text, DT_LEFT);
            if !pre.is_empty() {
                let wq = winrust_common::dwrite::measure_text(dc, q, 0, DT_SINGLELINE | DT_NOPREFIX).0;
                let wp = winrust_common::dwrite::measure_text(dc, &pre, 0, DT_SINGLELINE | DT_NOPREFIX).0;
                fill(dc, RECT { left: at.left + wq, top: pill.bottom - sc(10), right: (at.left + wq + wp).min(at.right), bottom: pill.bottom - sc(9) }, p.accent, 0);
            }
        }
    });

    let (cols, rows, ox, oy) = layout();
    let scroll = SCROLL.get();
    let sel = SEL.get();
    let hover = HOVER.get();
    let view = VIEW.with_borrow(|v| v.clone());
    if view.is_empty() {
        SelectObject(dc, f_bold);
        text(dc, t!("Ничего не найдено", "No apps found", zh: "没有找到应用", tw: "找不到應用程式", es: "No se encontraron aplicaciones", uk: "Програм не знайдено", ja: "アプリが見つかりません", pt: "Nenhum aplicativo encontrado", de: "Keine Apps gefunden", fr: "Aucune application trouvée", tr: "Uygulama bulunamadı", ko: "앱을 찾을 수 없음"),
            RECT { left: 0, top: sc(grid::HEAD_H + 40), right: pw, bottom: sc(grid::HEAD_H + 80) }, p.dim, DT_CENTER);
    }
    let icon_px = sc(grid::ICON);
    for (i, &ai) in view.iter().enumerate() {
        let row = i / cols;
        if row < scroll || row >= scroll + rows {
            continue;
        }
        let (x, y, x2, y2) = grid::tile(i, cols, scroll, ox, oy);
        let tile = RECT { left: sc(x + 6), top: sc(y + 6), right: sc(x2 - 6), bottom: sc(y2 - 6) };
        if i == sel {
            fill(dc, tile, mix(p.bg, p.accent, 0.22), sc(20));
            fill(dc, RECT { left: tile.left, top: tile.top, right: tile.right, bottom: tile.top + sc(2) }, flow_colour(), sc(2));
        }
        // hover grows the icon itself, no grey tile (the bar's rule); the selection keeps its tint
        let grow = if hover == Some(i) { 1.12 } else if i == sel { 1.06 } else { 1.0 };
        let Some(app) = APPS.with_borrow(|a| a.get(ai).map(|a| (a.name.clone(), a.path.clone()))) else { continue };
        let ic = cached_icon(&app.1, icon_px.max(sc(48)));
        if !ic.is_null() {
            let size = icon_px as f32 * grow;
            crate::mac::draw_icon(dc, ic, (tile.left + tile.right) as f32 / 2.0 - size / 2.0, tile.top as f32 + sc(12) as f32 - (size - icon_px as f32) / 2.0, size, 0.0);
        }
        SelectObject(dc, f_small);
        let name = RECT { left: tile.left + sc(4), top: tile.top + sc(12) + icon_px + sc(6), right: tile.right - sc(4), bottom: tile.bottom - sc(4) };
        winrust_common::dwrite::draw_text(dc, &app.0, name, p.text, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS);
    }

    // page dots when the grid scrolls, and the keys along the bottom edge
    let pages = view.len().div_ceil(cols * rows.max(1));
    if pages > 1 {
        let page = (scroll / rows.max(1)).min(pages - 1);
        for i in 0..pages {
            let cx = pw / 2 + (i as i32 - pages as i32 / 2) * sc(16);
            let r = RECT { left: cx - sc(3), top: ph - sc(52), right: cx + sc(3), bottom: ph - sc(46) };
            fill(dc, r, if i == page { flow_colour() } else { mix(p.bg, p.text, 0.25) }, sc(6));
        }
    }
    SelectObject(dc, f_small);
    text(dc, t!("Esc — закрыть · ввод — поиск · Enter — открыть", "Esc closes · type to search · Enter opens", zh: "Esc 关闭 · 打字搜索 · 回车打开", tw: "Esc 關閉 · 打字搜尋 · Enter 開啟", es: "Esc cierra · escribe para buscar · Enter abre", uk: "Esc — закрити · введення — пошук · Enter — відкрити", ja: "Esc で閉じる · 入力で検索 · Enter で開く", pt: "Esc fecha · digite para pesquisar · Enter abre", de: "Esc schließt · tippen zum Suchen · Enter öffnet", fr: "Échap ferme · tapez pour chercher · Entrée ouvre", tr: "Esc kapatır · aramak için yazın · Enter açar", ko: "Esc 닫기 · 입력해 검색 · Enter 열기"),
        RECT { left: 0, top: ph - sc(40), right: pw, bottom: ph - sc(12) }, p.dim, DT_CENTER);
}
