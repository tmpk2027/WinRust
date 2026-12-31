use super::super::*;
use super::*;
use super::model::Stroke;
use super::paint::{cell_rect, cells};

use windows_sys::Win32::Graphics::GdiPlus::{GdipDisposeImage, GdipLoadImageFromFile, GpImage};

pub(super) unsafe fn do_act(hw: HWND, act: Act) {
    match act {
        Act::Close => return close(hw),
        Act::Pen => BD.with_borrow_mut(|s| s.as_mut().unwrap().eraser = false),
        Act::Eraser => BD.with_borrow_mut(|s| s.as_mut().unwrap().eraser = true),
        Act::Color(i) => BD.with_borrow_mut(|s| {
            let b = s.as_mut().unwrap();
            b.color = i;
            b.eraser = false;
        }),
        Act::Width => BD.with_borrow_mut(|s| {
            let b = s.as_mut().unwrap();
            b.width = (b.width + 1) % WIDTHS.len();
        }),
        Act::Undo => BD.with_borrow_mut(|s| {
            s.as_mut().unwrap().board.undo();
        }),
        Act::Clear => BD.with_borrow_mut(|s| s.as_mut().unwrap().board.clear()),
        Act::Bg => BD.with_borrow_mut(|s| {
            let b = s.as_mut().unwrap();
            b.bg = match b.bg {
                Bg::Clear => Bg::White,
                Bg::White => Bg::Black,
                _ => Bg::Clear,
            };
        }),
        Act::Image => pick_image(hw),
        Act::Pass => toggle_pass(hw),
        Act::Snap => snapshot(),
        Act::Rec => toggle_rec(),
    }
    refresh(hw);
}

unsafe fn toggle_pass(hw: HWND) {
    // the canvas is the other window when the toolbar was clicked
    let cls = crate::wide("WinRustBoard");
    let canvas = if BD.with_borrow(|s| s.as_ref().is_some_and(|b| b.bar == hw)) {
        FindWindowExW(null_mut(), null_mut(), cls.as_ptr(), null())
    } else {
        hw
    };
    if canvas.is_null() {
        return;
    }
    let on = BD.with_borrow_mut(|s| {
        let b = s.as_mut().unwrap();
        b.pass = !b.pass;
        b.pass
    });
    let ex = GetWindowLongPtrW(canvas, GWL_EXSTYLE);
    let ex = if on { ex | WS_EX_TRANSPARENT as isize } else { ex & !(WS_EX_TRANSPARENT as isize) };
    SetWindowLongPtrW(canvas, GWL_EXSTYLE, ex);
}

unsafe fn toggle_rec() {
    if crate::rec::running() {
        crate::rec::stop();
        set_status(t!("Запись остановлена", "Recording stopped", zh: "已停止录制", tw: "已停止錄製").into());
        return;
    }
    let mon = BD.with_borrow(|s| s.as_ref().unwrap().mon);
    crate::rec::start((mon.left, mon.top, mon.right, mon.bottom), crate::rec::Sound { computer: sound_on(), mic: mic_on() });
    set_status(t!("Идёт запись экрана", "Recording the screen", zh: "正在录制当前屏", tw: "正在錄製目前螢幕").into());
}

fn set_status(text: String) {
    BD.with_borrow_mut(|s| {
        if let Some(b) = s.as_mut() {
            b.status = text;
        }
    });
}

unsafe fn pick_image(hw: HWND) {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let mut buf = [0u16; 1024];
    let filter = crate::wide("Images (*.png;*.jpg;*.jpeg;*.bmp;*.gif)\0*.png;*.jpg;*.jpeg;*.bmp;*.gif\0All files (*.*)\0*.*\0");
    let mut ofn: OPENFILENAMEW = zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = hw;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if GetOpenFileNameW(&mut ofn) == 0 {
        return;
    }
    let mut img: *mut GpImage = null_mut();
    if GdipLoadImageFromFile(buf.as_ptr(), &mut img) != 0 || img.is_null() {
        set_status(t!("Не удалось открыть картинку", "Could not open the image", zh: "图片打开失败", tw: "圖片開啟失敗").into());
        return;
    }
    BD.with_borrow_mut(|s| {
        let b = s.as_mut().unwrap();
        if !b.img.is_null() {
            GdipDisposeImage(b.img);
        }
        b.img = img;
        b.bg = Bg::Image;
    });
}

/// Save the board as a PNG in the screenshots folder (a transparent board on white).
unsafe fn snapshot() {
    let path = BD.with_borrow(|s| {
        let b = s.as_ref().unwrap();
        let (w, h) = (b.mon.right - b.mon.left, b.mon.bottom - b.mon.top);
        let scr = GetDC(null_mut());
        let mem = CreateCompatibleDC(scr);
        let bmp = CreateCompatibleBitmap(scr, w, h);
        let old = SelectObject(mem, bmp);
        super::paint::paint_canvas(b, mem, RECT { left: 0, top: 0, right: w, bottom: h }, true);
        SelectObject(mem, old);
        DeleteDC(mem);
        ReleaseDC(null_mut(), scr);
        let dir = crate::shot::folder(&crate::shot::cfg());
        let _ = std::fs::create_dir_all(&dir);
        let mut t: SYSTEMTIME = zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        let stem = format!("Whiteboard {:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        let path = (1..).map(|n| dir.join(if n == 1 { format!("{stem}.png") } else { format!("{stem} ({n}).png") })).find(|p| !p.exists()).unwrap_or_default();
        let ok = crate::shot::encode(bmp, &path, "png");
        DeleteObject(bmp);
        ok.then(|| path.to_string_lossy().into_owned())
    });
    match path {
        Some(p) => set_status(tf!("Снимок: {p}", "Saved: {p}", zh: "快照已保存：{p}", tw: "快照已儲存：{p}")),
        None => set_status(t!("Не удалось сохранить снимок", "Could not save the snapshot", zh: "快照保存失败", tw: "快照儲存失敗").into()),
    }
}


pub(super) fn hit(pt: (i32, i32)) -> Option<Act> {
    BD.with_borrow(|s| {
        let b = s.as_ref()?;
        cells().iter().map(|c| c.0).find(|&a| {
            let r = cell_rect(b.scale, a);
            pt.0 >= r.left && pt.0 < r.right && pt.1 >= r.top && pt.1 < r.bottom
        })
    })
}

pub(super) unsafe fn key(hw: HWND, vk: u16) {
    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
    match (ctrl, vk) {
        (_, VK_ESCAPE) => close(hw),
        (true, 0x5A) => do_act(hw, Act::Undo), // Ctrl+Z
        (true, 0x53) => do_act(hw, Act::Snap), // Ctrl+S
        (false, 0x45) => do_act(hw, Act::Eraser), // E
        (false, 0x50) => do_act(hw, Act::Pen), // P
        _ => {}
    }
}

/// Close from either window: destroying the canvas ends the loop.
pub(super) unsafe fn close(hw: HWND) {
    let canvas = BD.with_borrow(|s| s.as_ref().map_or(hw, |b| if b.bar == hw { null_mut() } else { hw }));
    if canvas.is_null() {
        // the toolbar was clicked: find the canvas by its class on this thread
        let cls = crate::wide("WinRustBoard");
        let found = FindWindowExW(null_mut(), null_mut(), cls.as_ptr(), null());
        if !found.is_null() {
            DestroyWindow(found);
        }
    } else {
        DestroyWindow(canvas);
    }
}

unsafe fn refresh(hw: HWND) {
    InvalidateRect(hw, null(), 0);
    let bar = BD.with_borrow(|s| s.as_ref().map_or(null_mut(), |b| b.bar));
    if !bar.is_null() && bar != hw {
        InvalidateRect(bar, null(), 0);
    }
    if bar == hw {
        // acted from the toolbar: the canvas must repaint too (undo, clear, background)
        let cls = crate::wide("WinRustBoard");
        let canvas = FindWindowExW(null_mut(), null_mut(), cls.as_ptr(), null());
        if !canvas.is_null() {
            InvalidateRect(canvas, null(), 0);
        }
    }
}

pub(super) unsafe fn canvas_down(hw: HWND, pt: (i32, i32)) {
    SetCapture(hw);
    crate::force_fg(hw);
    BD.with_borrow_mut(|s| {
        let b = s.as_mut().unwrap();
        if b.eraser {
            b.erase_before = Some(b.board.strokes.clone());
        } else {
            b.drawing = Some(Stroke { color: COLORS[b.color], width: (WIDTHS[b.width] as f32 * b.scale) as i32, pts: vec![pt] });
        }
    });
    canvas_move(hw, pt);
}

pub(super) unsafe fn canvas_move(hw: HWND, pt: (i32, i32)) {
    let boxes = BD.with_borrow_mut(|s| {
        let b = s.as_mut().unwrap();
        if b.eraser {
            if b.erase_before.is_some() {
                return b.board.erase_at(pt, (14.0 * b.scale) as i32);
            }
            return Vec::new();
        }
        let Some(d) = b.drawing.as_mut() else { return Vec::new() };
        let last = *d.pts.last().unwrap();
        if (pt.0 - last.0).abs() + (pt.1 - last.1).abs() < 2 && d.pts.len() > 1 {
            return Vec::new();
        }
        d.pts.push(pt);
        vec![Stroke { color: d.color, width: d.width, pts: vec![last, pt] }.bbox()]
    });
    for (l, t, r, bo) in boxes {
        let rect = RECT { left: l, top: t, right: r, bottom: bo };
        InvalidateRect(hw, &rect, 0); // partial repaint: only the segment / erased stroke box
    }
}

pub(super) fn canvas_up() {
    BD.with_borrow_mut(|s| {
        let b = s.as_mut().unwrap();
        if let Some(d) = b.drawing.take() {
            b.board.add(d);
        }
        if let Some(before) = b.erase_before.take() {
            b.board.commit_erase(before);
        }
    });
}

