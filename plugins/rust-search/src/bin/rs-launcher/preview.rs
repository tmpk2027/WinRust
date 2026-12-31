//! AnyTXT-style preview window beside the search card: the selected content hit's file,
//! every place it occurs (line/column/paragraph/offset), context in the original case,
//! keyword highlighted. F3 walks places; it never takes the card's focus.
use crate::*;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
const PW: i32 = 460; // logical width of the preview window
const HEAD_H: i32 = 104;
const FOOT_H2: i32 = 30;
const LINE_H: i32 = 19;
const PLACE_HEAD: i32 = 24;
static PREVIEW: AtomicIsize = AtomicIsize::new(0);
static CARD: AtomicIsize = AtomicIsize::new(0);
#[derive(Default)]
struct Pv {
    path: String,
    hit: Option<content::Hit>,
    at: usize,      // the place F3 last landed on
    scroll: i32,    // logical pixels scrolled
    content_h: i32, // logical height of all place blocks, for clamping the scroll
    view_h: i32,
}
thread_local!(static PV: RefCell<Pv> = RefCell::new(Pv::default()));
fn pv<R>(f: impl FnOnce(&mut Pv) -> R) -> R {
    PV.with(|p| f(&mut p.borrow_mut()))
}
pub(crate) unsafe fn preview_init(hi: HINSTANCE) {
    let cls = wide("rs_preview");
    RegisterClassW(&WNDCLASSW {
        style: CS_DROPSHADOW | CS_DBLCLKS,
        lpfnWndProc: Some(preview_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hi,
        hIcon: null_mut(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: cls.as_ptr(),
    });
    // WS_EX_NOACTIVATE: clicking or scrolling it must not steal the card's keyboard focus
    let h = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | 0x0800_0000, cls.as_ptr(), wide(launcher_title()).as_ptr(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), hi, null());
    PREVIEW.store(h as isize, Relaxed);
}
pub(crate) fn row_file(row: &str) -> Option<String> {
    match quick::split(row) {
        Some((.., act)) => act.strip_prefix("file:").map(str::to_string),
        None => Some(row.to_string()),
    }
}
pub(crate) unsafe fn sync_preview(card: HWND) {
    let pw = PREVIEW.load(Relaxed) as HWND;
    if pw.is_null() {
        return;
    }
    CARD.store(card as isize, Relaxed);
    let (hit, scale, alpha) = st(|s| {
        let hit = (s.ta > 0.0 && !s.run && s.purge.is_none() && s.rename.is_none())
            .then(|| s.results.get(s.sel))
            .flatten()
            .and_then(|r| row_file(r))
            .and_then(|p| s.previews.get(&p.to_lowercase()).cloned());
        (hit, s.scale, s.alpha)
    });
    let Some(hit) = hit else {
        if IsWindowVisible(pw) != 0 { ShowWindow(pw, SW_HIDE); }
        pv(|p| *p = Pv::default());
        return;
    };
    let changed = pv(|p| {
        if p.path != hit.path {
            *p = Pv { path: hit.path.clone(), hit: Some(hit.clone()), ..Pv::default() };
            true
        } else if p.hit.as_ref() != Some(&hit) {
            p.hit = Some(hit.clone()); // more places streamed in for the same file
            true
        } else {
            false
        }
    });
    let mut rc: RECT = zeroed();
    GetWindowRect(card, &mut rc);
    let mon = MonitorFromWindow(card, MONITOR_DEFAULTTOPRIMARY);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(mon, &mut mi);
    let work = mi.rcWork;
    let p = |v: i32| (v as f32 * scale).round() as i32;
    let (w, gap) = (p(PW), p(10));
    let hgt = (rc.bottom - rc.top).max(p(460)).min(work.bottom - work.top);
    // right of the card, else left of it, else pinned inside the work area's right edge
    let x = if rc.right + gap + w <= work.right { rc.right + gap }
        else if rc.left - gap - w >= work.left { rc.left - gap - w }
        else { (work.right - w).max(work.left) };
    let y = rc.top.clamp(work.top, (work.bottom - hgt).max(work.top));
    SetLayeredWindowAttributes(pw, 0, (alpha * 255.0).round() as u8, LWA_ALPHA);
    SetWindowPos(pw, HWND_TOPMOST, x, y, w, hgt, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    if changed {
        InvalidateRect(pw, null(), 0);
    }
}
pub(crate) unsafe fn preview_next(back: bool) -> bool {
    let pw = PREVIEW.load(Relaxed) as HWND;
    if pw.is_null() || IsWindowVisible(pw) == 0 {
        return false;
    }
    pv(|p| {
        let n = p.hit.as_ref().map_or(0, |h| h.places.len());
        if n > 0 {
            p.at = if back { (p.at + n - 1) % n } else { (p.at + 1) % n };
            p.scroll = place_top(p, p.at).saturating_sub(8);
        }
    });
    InvalidateRect(pw, null(), 0);
    true
}
fn place_top(p: &Pv, i: usize) -> i32 {
    p.hit.as_ref().map_or(0, |h| h.places.iter().take(i).map(|pl| PLACE_HEAD + pl.context.len() as i32 * LINE_H + 12).sum())
}
unsafe extern "system" fn preview_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => { paint_preview(h); 0 }
        WM_ERASEBKGND => 1,
        WM_MOUSEWHEEL => {
            let d = i32::from((wp >> 16) as i16);
            pv(|p| {
                let max = (p.content_h - (p.view_h - HEAD_H - FOOT_H2)).max(0);
                p.scroll = (p.scroll - d / 3).clamp(0, max);
            });
            InvalidateRect(h, null(), 0);
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let y = (lp >> 16) as i16 as i32;
            let scale = st(|s| s.scale);
            let ly = (y as f32 / scale) as i32 - HEAD_H;
            pv(|p| {
                let rel = ly + p.scroll;
                if let Some(hit) = &p.hit {
                    let mut top = 0;
                    for (i, pl) in hit.places.iter().enumerate() {
                        let bh = PLACE_HEAD + pl.context.len() as i32 * LINE_H + 12;
                        if (top..top + bh).contains(&rel) {
                            p.at = i;
                            break;
                        }
                        top += bh;
                    }
                }
            });
            InvalidateRect(h, null(), 0);
            if m == WM_LBUTTONDBLCLK {
                let card = CARD.load(Relaxed) as HWND;
                if !card.is_null() { open(card, false); }
            }
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}
/// A long hit line cut to a window around the keyword, so the highlight stays in the pane.
fn fit_line(line: &str, term: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    if chars.len() <= 68 { return line.to_string(); }
    let at = find_ci(line, term).map_or(0, |(a, _)| line[..a].chars().count());
    let start = at.saturating_sub(24).min(chars.len() - 68);
    let mut out: String = chars[start..start + 68].iter().collect();
    if start > 0 { out.insert(0, '\u{2026}'); }
    if start + 68 < chars.len() { out.push('\u{2026}'); }
    out
}
fn find_ci(line: &str, term: &str) -> Option<(usize, usize)> {
    let (lc, tc): (Vec<(usize, char)>, Vec<char>) = (line.char_indices().collect(), term.chars().collect());
    if tc.is_empty() || tc.len() > lc.len() {
        return None;
    }
    (0..=lc.len() - tc.len()).find_map(|i| {
        let eq = tc.iter().enumerate().all(|(j, t)| lc[i + j].1.to_lowercase().eq(t.to_lowercase()));
        eq.then(|| (lc[i].0, lc.get(i + tc.len()).map_or(line.len(), |c| c.0)))
    })
}
unsafe fn text_w(dc: HDC, font: isize, s: &str) -> i32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    let old = SelectObject(dc, font as _);
    let mut sz: SIZE = zeroed();
    GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut sz);
    SelectObject(dc, old);
    sz.cx
}
unsafe fn paint_preview(h: HWND) {
    let (hit, at, scroll) = pv(|p| (p.hit.clone(), p.at, p.scroll));
    let (scale, fonts) = st(|s| (s.scale, s.fonts));
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    let (w, hgt) = (rc.right, rc.bottom);
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, w, hgt);
    let old = SelectObject(mem, bmp);
    SetBkMode(mem, TRANSPARENT as i32);
    fill(mem, 0, 0, w, hgt, c_bg());
    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(mem, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let outline = cr(mixc(pal().bg, pal().text, if style().light() { 0.31 } else { 0.37 }));
    round_rect(g, 0., 0., w as f32, hgt as f32, RADIUS as f32 * scale, outline);
    if style().smooth_family() {
        winrust_common::style::backdrop_rounded(mem, RECT { left: 1, top: 1, right: w - 1, bottom: hgt - 1 }, scale, (RADIUS as f32 * scale * 2.0) as i32);
    } else {
        round_rect(g, 1., 1., (w - 2) as f32, (hgt - 2) as f32, (RADIUS as f32 * scale - 1.).max(1.), c_bg());
    }
    GdipDeleteGraphics(g);
    if let Some(hit) = &hit {
        draw_preview(mem, w, hgt, scale, fonts, hit, at, scroll);
    }
    BitBlt(dc, 0, 0, w, hgt, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    EndPaint(h, &ps);
}
unsafe fn draw_preview(dc: HDC, w: i32, hgt: i32, scale: f32, fonts: [isize; 5], hit: &content::Hit, at: usize, scroll: i32) {
    let p = |v: i32| (v as f32 * scale).round() as i32;
    let name = hit.path.rsplit('\\').next().unwrap_or(&hit.path);
    text(dc, fonts[F_ICON], c_accent(), RECT { left: p(16), top: p(12), right: p(44), bottom: p(40) }, "\u{E721}", DT_SINGLELINE | DT_VCENTER | DT_CENTER);
    text(dc, fonts[F_NAME], c_text(), RECT { left: p(48), top: p(12), right: w - p(16), bottom: p(38) }, name, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    text(dc, fonts[F_PATH], c_dim(), RECT { left: p(16), top: p(40), right: w - p(16), bottom: p(72) }, &hit.path, DT_WORDBREAK | DT_END_ELLIPSIS);
    let size = std::fs::metadata(&hit.path).map(|m| size_text(m.len())).unwrap_or_default();
    let places = winrust_common::tf!("совпадений: {} · показано {}", "{} matches · showing {}", zh: "共 {} 处 · 已显示 {}", tw: "共 {} 處 · 已顯示 {}", uk: "збігів: {} · показано {}", hit.total, hit.places.len());
    let meta = if size.is_empty() { places } else { format!("{size}  ·  {places}") };
    text(dc, fonts[F_HINT], c_accent(), RECT { left: p(16), top: p(74), right: w - p(16), bottom: p(96) }, &meta, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    fill(dc, p(16), p(HEAD_H) - 1, w - p(16), p(HEAD_H), c_border());
    // the places, clipped between the header and the footer
    let saved = SaveDC(dc);
    IntersectClipRect(dc, 0, p(HEAD_H), w, hgt - p(FOOT_H2));
    let mut y = p(HEAD_H) - p(scroll);
    let mut content_h = 0;
    for (i, pl) in hit.places.iter().enumerate() {
        let bh = p(PLACE_HEAD + pl.context.len() as i32 * LINE_H + 12);
        content_h += PLACE_HEAD + pl.context.len() as i32 * LINE_H + 12;
        if y + bh >= p(HEAD_H) && y <= hgt - p(FOOT_H2) {
            if i == at {
                let mut g: *mut GpGraphics = null_mut();
                GdipCreateFromHDC(dc, &mut g);
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                round_rect(g, p(8) as f32, y as f32, (w - p(16)) as f32, bh as f32, 10.0 * scale, c_sel());
                round_rect(g, p(12) as f32, y as f32 + bh as f32 / 2.0 - p(10) as f32, 3.0 * scale, p(20) as f32, 1.5 * scale, c_accent());
                GdipDeleteGraphics(g);
            }
            let head = winrust_common::tf!(
                "строка {} · столбец {} · абзац {} · символ {}",
                "line {} · column {} · paragraph {} · character {}",
                zh: "第 {} 行 · 第 {} 列 · 第 {} 段 · 第 {} 个字符",
                tw: "第 {} 行 · 第 {} 列 · 第 {} 段 · 第 {} 個字元",
                uk: "рядок {} · стовпець {} · абзац {} · символ {}",
                pl.line, pl.col, pl.para, pl.offset + 1
            );
            text(dc, fonts[F_HINT], if i == at { c_accent() } else { c_dim() }, RECT { left: p(20), top: y + p(3), right: w - p(16), bottom: y + p(PLACE_HEAD) }, &head, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            for (j, (ln, line)) in pl.context.iter().enumerate() {
                let ly = y + p(PLACE_HEAD + j as i32 * LINE_H);
                let is_hit = *ln == pl.line;
                text(dc, fonts[F_HINT], c_faint(), RECT { left: p(16), top: ly, right: p(58), bottom: ly + p(LINE_H) }, &ln.to_string(), DT_SINGLELINE | DT_RIGHT);
                let x0 = p(66);
                let raw = if line.trim().is_empty() { " " } else { line.trim_start() };
                let fitted;
                let shown = if is_hit { fitted = fit_line(raw, &pl.term); &fitted } else { raw };
                match is_hit.then(|| find_ci(shown, &pl.term)).flatten() {
                    Some((a, b)) => {
                        let (pre, mid, post) = (&shown[..a], &shown[a..b], &shown[b..]);
                        text(dc, fonts[F_PATH], c_dim(), RECT { left: x0, top: ly, right: w, bottom: ly + p(LINE_H) }, pre, DT_SINGLELINE | DT_NOCLIP);
                        let x1 = x0 + text_w(dc, fonts[F_PATH], pre);
                        fill(dc, x1 - p(1), ly + p(1), x1 + text_w(dc, fonts[F_PATH], mid) + p(1), ly + p(LINE_H) - p(2), cr(mixc(pal().bg, pal().accent, 0.45)));
                        text(dc, fonts[F_PATH], c_text(), RECT { left: x1, top: ly, right: w, bottom: ly + p(LINE_H) }, mid, DT_SINGLELINE | DT_NOCLIP);
                        let x2 = x1 + text_w(dc, fonts[F_PATH], mid);
                        text(dc, fonts[F_PATH], c_dim(), RECT { left: x2, top: ly, right: w, bottom: ly + p(LINE_H) }, post, DT_SINGLELINE | DT_NOCLIP);
                    }
                    None => text(dc, fonts[F_PATH], if is_hit { c_text() } else { c_dim() }, RECT { left: x0, top: ly, right: w - p(14), bottom: ly + p(LINE_H) }, shown, DT_SINGLELINE | DT_END_ELLIPSIS),
                }
            }
        }
        y += bh;
    }
    RestoreDC(dc, saved);
    pv(|pv| {
        pv.content_h = content_h;
        pv.view_h = (hgt as f32 / scale) as i32;
    });
    let foot = winrust_common::t!(
        "F3 следующее · Shift+F3 предыдущее · ↵ открыть · Ctrl+↵ папка",
        "F3 next · Shift+F3 previous · ↵ open · Ctrl+↵ folder",
        zh: "F3 下一处 · Shift+F3 上一处 · ↵ 打开 · Ctrl+↵ 文件夹",
        tw: "F3 下一處 · Shift+F3 上一處 · ↵ 開啟 · Ctrl+↵ 資料夾",
        uk: "F3 наступне · Shift+F3 попереднє · ↵ відкрити · Ctrl+↵ тека"
    );
    text(dc, fonts[F_HINT], c_faint(), RECT { left: p(16), top: hgt - p(FOOT_H2), right: w - p(14), bottom: hgt - p(4) }, foot, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_file_reads_plain_and_content_rows() {
        assert_eq!(row_file(r"C:\a\b.txt").as_deref(), Some(r"C:\a\b.txt"));
        assert_eq!(row_file(&quick::row("b.txt", "sub", "\u{E721}", r"file:C:\a\b.txt")).as_deref(), Some(r"C:\a\b.txt"));
        assert_eq!(row_file(&quick::row("= 4", "calc", "", "copy:4")), None);
    }

    #[test]
    fn fit_line_keeps_the_keyword_visible() {
        let line = format!("{} needle {}", "x".repeat(200), "y".repeat(200));
        let out = fit_line(&line, "needle");
        assert!(out.contains("needle") && out.chars().count() <= 70, "{out}");
        assert_eq!(fit_line("short needle", "needle"), "short needle");
    }

    #[test]
    fn find_ci_keeps_original_bytes() {
        assert_eq!(find_ci("Hello NEEDLE here", "needle"), Some((6, 12)));
        assert_eq!(find_ci("中文关键词后", "关键词"), Some((6, 15)));
        assert_eq!(find_ci("abc", "abcd"), None);
        assert_eq!(find_ci("abc", ""), None);
    }
}
