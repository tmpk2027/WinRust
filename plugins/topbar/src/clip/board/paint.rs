use super::super::*;
use super::*;
use super::model::Stroke;
use windows_sys::Win32::Graphics::GdiPlus::{GdipCreateFromHDC, GdipDeleteGraphics, GdipDrawImageRectI, GpGraphics};

/// Toolbar cells: (action, width in unscaled px). Labels are drawn, colours are swatches.
pub(super) fn cells() -> [(Act, i32); 17] {
    use Act::*;
    [
        (Pen, 52),
        (Eraser, 52),
        (Color(0), 30),
        (Color(1), 30),
        (Color(2), 30),
        (Color(3), 30),
        (Color(4), 30),
        (Color(5), 30),
        (Width, 52),
        (Undo, 52),
        (Clear, 52),
        (Bg, 52),
        (Image, 52),
        (Pass, 52),
        (Snap, 52),
        (Rec, 64),
        (Close, 52),
    ]
}

pub(super) fn bar_size(scale: f32) -> (i32, i32) {
    let w: i32 = cells().iter().map(|c| c.1).sum::<i32>() + 12;
    ((w as f32 * scale) as i32, (58.0 * scale) as i32) // cells plus a status strip
}

pub(super) fn cell_rect(scale: f32, act: Act) -> RECT {
    let mut x = 6.0 * scale;
    for (a, w) in cells() {
        let ww = w as f32 * scale;
        if a == act {
            return RECT { left: x as i32, top: (6.0 * scale) as i32, right: (x + ww) as i32, bottom: (38.0 * scale) as i32 };
        }
        x += ww;
    }
    RECT { left: 0, top: 0, right: 0, bottom: 0 }
}

fn label(act: Act) -> &'static str {
    match act {
        Act::Pen => t!("Перо", "Pen", zh: "画笔", tw: "畫筆"),
        Act::Eraser => t!("Ластик", "Eraser", zh: "橡皮", tw: "橡皮擦"),
        Act::Width => t!("Толщина", "Width", zh: "粗细", tw: "粗細"),
        Act::Undo => t!("Отмена", "Undo", zh: "撤销", tw: "復原"),
        Act::Clear => t!("Очистить", "Clear", zh: "清空", tw: "清空"),
        Act::Bg => t!("Фон", "Bg", zh: "背景", tw: "背景"),
        Act::Image => t!("Картинка", "Image", zh: "图片", tw: "圖片"),
        Act::Pass => t!("Сквозь", "Pass", zh: "穿透", tw: "穿透"),
        Act::Snap => t!("Снимок", "Snap", zh: "快照", tw: "快照"),
        Act::Rec if crate::rec::running() => t!("Стоп", "Stop", zh: "停录", tw: "停錄"),
        Act::Rec => t!("Запись", "Record", zh: "录制", tw: "錄製"),
        Act::Close => t!("Выход", "Exit", zh: "退出", tw: "退出"),
        Act::Color(_) => "",
    }
}

pub(super) unsafe fn paint_canvas(b: &Bd, dc: HDC, clip: RECT, snap: bool) {
    let (w, h) = (b.mon.right - b.mon.left, b.mon.bottom - b.mon.top);
    let bg = match b.bg {
        Bg::Clear if snap => rgb(255, 255, 255), // a snapshot of the transparent board, on white
        Bg::Clear => KEY,
        Bg::White => rgb(255, 255, 255),
        Bg::Black => rgb(0, 0, 0),
        Bg::Image => rgb(255, 255, 255),
    };
    let brush = CreateSolidBrush(bg);
    FillRect(dc, &clip, brush);
    DeleteObject(brush);
    if b.bg == Bg::Image && !b.img.is_null() {
        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
            GdipDrawImageRectI(g, b.img, 0, 0, w, h);
            GdipDeleteGraphics(g);
        }
    }
    for s in b.board.strokes.iter().chain(b.drawing.iter()) {
        let (l, t, r, bo) = s.bbox();
        if r <= clip.left || l >= clip.right || bo <= clip.top || t >= clip.bottom {
            continue; // outside the repaint box
        }
        draw_stroke(dc, s);
    }
}

unsafe fn draw_stroke(dc: HDC, s: &Stroke) {
    if s.pts.len() == 1 {
        let (x, y) = s.pts[0];
        let r = (s.width / 2).max(1);
        let brush = CreateSolidBrush(s.color);
        let pen = CreatePen(PS_SOLID, 1, s.color);
        let (ob, op) = (SelectObject(dc, brush), SelectObject(dc, pen));
        Ellipse(dc, x - r, y - r, x + r, y + r);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        DeleteObject(brush);
        DeleteObject(pen);
        return;
    }
    let lb = LOGBRUSH { lbStyle: BS_SOLID, lbColor: s.color, lbHatch: 0 };
    let pen = ExtCreatePen((PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND) as u32, s.width.max(1) as u32, &lb, 0, null());
    let old = SelectObject(dc, pen);
    let pts: Vec<POINT> = s.pts.iter().map(|&(x, y)| POINT { x, y }).collect();
    Polyline(dc, pts.as_ptr(), pts.len() as i32);
    SelectObject(dc, old);
    DeleteObject(pen);
}

pub(super) unsafe fn paint_bar(b: &Bd, dc: HDC) {
    let p = pal();
    let (bw, bh) = bar_size(b.scale);
    let full = RECT { left: 0, top: 0, right: bw, bottom: bh };
    let brush = CreateSolidBrush(p.bg);
    FillRect(dc, &full, brush);
    DeleteObject(brush);
    SetBkMode(dc, TRANSPARENT as i32);
    let old_f = SelectObject(dc, b.font);
    for (act, _) in cells() {
        let r = cell_rect(b.scale, act);
        let active = match act {
            Act::Pen => !b.eraser,
            Act::Eraser => b.eraser,
            Act::Color(i) => i == b.color && !b.eraser,
            Act::Pass => b.pass,
            Act::Rec => crate::rec::running(),
            _ => false,
        };
        if active {
            let br = CreateSolidBrush(p.active);
            FillRect(dc, &r, br);
            DeleteObject(br);
        }
        if let Act::Color(i) = act {
            let inset = (7.0 * b.scale) as i32;
            let sw = RECT { left: r.left + inset, top: r.top + inset, right: r.right - inset, bottom: r.bottom - inset };
            let br = CreateSolidBrush(COLORS[i]);
            FillRect(dc, &sw, br);
            DeleteObject(br);
            let edge = CreateSolidBrush(p.line);
            FrameRect(dc, &sw, edge);
            DeleteObject(edge);
        } else {
            SetTextColor(dc, if active { p.text } else { p.dim });
            let text = if act == Act::Width {
                crate::wide(&format!("{} {}", label(act), ["S", "M", "L"][b.width]))
            } else {
                crate::wide(label(act))
            };
            let mut tr = r;
            DrawTextW(dc, text.as_ptr(), -1, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
    }
    SelectObject(dc, old_f);
    if !b.status.is_empty() {
        // status rides under the toolbar's right end, on the canvas side it would be keyed out
        SetTextColor(dc, p.dim);
        let old = SelectObject(dc, b.font);
        let text = crate::wide(&b.status);
        let mut tr = RECT { left: 6, top: bh - (16.0 * b.scale) as i32, right: bw - 6, bottom: bh };
        DrawTextW(dc, text.as_ptr(), -1, &mut tr, DT_RIGHT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(dc, old);
    }
}
