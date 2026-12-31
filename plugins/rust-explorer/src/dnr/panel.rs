//! The right DNR panel window, the F-key bar and the command-line edit subclass.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use windows_sys::Win32::Graphics::Gdi::*;

pub(crate) const ROW_H: i32 = 22;
pub(crate) const HEAD_H: i32 = 30;
pub(crate) const FOOT_H: i32 = 24;
static CMD_OLD: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub(crate) unsafe fn subclass_cmd(cmd: HWND) {
    CMD_OLD.store(SetWindowLongPtrW(cmd, GWLP_WNDPROC, cmd_proc as *const () as isize), Relaxed);
    SendMessageW(cmd, WM_SETFONT, ui::kept_font(13, 400, ui::ui_face()) as usize, 1);
}
unsafe extern "system" fn cmd_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_KEYDOWN {
            let root = GetAncestor(h, GA_ROOT);
            match wp as u32 {
                0x0D => { cmd::run_command(root); return 0; }
                0x1B => { SetWindowTextW(h, w("").as_ptr()); if right_active() { focus_right(); } else { focus_left(); } return 0; }
                0x26 | 0x28 => { cmd::history(h, wp as u32 == 0x26); return 0; }
                0x09 => { if right_active() { focus_left(); } else { focus_right(); } return 0; }
                _ => {}
            }
        }
        if m == WM_CHAR && matches!(wp, 13 | 27 | 9) { return 0; }
        CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(CMD_OLD.load(Relaxed)), h, m, wp, lp)
    }
}

fn fmt_size(e: &Entry) -> String {
    if e.name == ".." { "<UP>".into() } else if e.dir { "<DIR>".into() } else { size_text(e.size) }
}

unsafe fn paint_panel(h: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(h, &mut cr);
    let pal = ui::pal();
    ui::fill(dc, cr, ui::listbg(), 0);
    let active = right_active() && !quick();
    // header: path, lit while this panel is the active one
    let head = ui::rc(0, 0, cr.right, ui::sc(HEAD_H));
    ui::fill(dc, head, if active { ui::mix(pal.bg, pal.accent, 0.28) } else { pal.bg }, 0);
    ui::fill(dc, ui::rc(0, head.bottom - 1, cr.right, head.bottom), pal.line, 0);
    let f = ui::kept_font(13, 600, ui::ui_face()) as HFONT;
    let of = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as i32);
    if quick() {
        ui::text(dc, &format!("{}  {}", t!("Быстрый просмотр", "Quick view", zh: "快速查看", tw: "快速檢視"), "Ctrl+Q"), ui::rc(ui::sc(10), 0, cr.right - ui::sc(8), head.bottom), pal.text, DT_LEFT);
        SelectObject(dc, ui::kept_font(13, 400, ui::ui_face()) as HFONT);
        for (i, line) in cmd::quick_lines().iter().enumerate() {
            let y = head.bottom + ui::sc(6) + i as i32 * ui::sc(ROW_H);
            if y + ui::sc(ROW_H) > cr.bottom { break; }
            ui::text(dc, line, ui::rc(ui::sc(10), y, cr.right - ui::sc(8), y + ui::sc(ROW_H)), pal.text, DT_LEFT);
        }
        SelectObject(dc, of);
        EndPaint(h, &ps);
        return;
    }
    let (dir, rows, cursor, top, marked, err) = D.with_borrow(|d| (d.dir.clone(), d.rows.clone(), d.cursor, d.top, d.marked.clone(), d.err.clone()));
    ui::text(dc, &dir.display().to_string(), ui::rc(ui::sc(10), 0, cr.right - ui::sc(8), head.bottom), pal.text, DT_LEFT);
    SelectObject(dc, ui::kept_font(13, 400, ui::ui_face()) as HFONT);
    let body_b = cr.bottom - ui::sc(FOOT_H);
    let visible = ((body_b - head.bottom) / ui::sc(ROW_H)).max(1) as usize;
    let top = top.min(cursor).max(cursor.saturating_sub(visible - 1));
    if let Some(e) = &err {
        ui::text(dc, e, ui::rc(ui::sc(10), head.bottom + ui::sc(8), cr.right - ui::sc(8), head.bottom + ui::sc(8 + ROW_H)), ui::error_red(), DT_LEFT);
    }
    for (vi, e) in rows.iter().skip(top).take(visible).enumerate() {
        let i = top + vi;
        let y = head.bottom + vi as i32 * ui::sc(ROW_H);
        let r = ui::rc(ui::sc(4), y, cr.right - ui::sc(4), y + ui::sc(ROW_H));
        let is_marked = marked.contains(&e.name);
        if i == cursor {
            ui::fill(dc, r, if active { ui::mix(pal.bg, pal.accent, 0.45) } else { pal.hover }, ui::sc(6));
        } else if is_marked {
            ui::fill(dc, r, ui::mix(pal.bg, pal.accent, 0.16), ui::sc(6));
        }
        let name_c = if is_marked { pal.accent } else if e.dir { pal.text } else { ui::mix(pal.text, pal.dim, 0.25) };
        let shown = if e.dir && e.name != ".." { format!("[{}]", e.name) } else { e.name.clone() };
        ui::text(dc, &shown, ui::rc(r.left + ui::sc(8), y, r.right - ui::sc(196), y + ui::sc(ROW_H)), name_c, DT_LEFT);
        ui::text(dc, &fmt_size(e), ui::rc(r.right - ui::sc(196), y, r.right - ui::sc(118), y + ui::sc(ROW_H)), pal.dim, DT_RIGHT);
        ui::text(dc, &date_text(e.time), ui::rc(r.right - ui::sc(110), y, r.right - ui::sc(8), y + ui::sc(ROW_H)), pal.dim, DT_LEFT);
    }
    // footer: counts, marked total, free space of the drive
    let foot = ui::rc(0, body_b, cr.right, cr.bottom);
    ui::fill(dc, foot, pal.bg, 0);
    ui::fill(dc, ui::rc(0, foot.top, cr.right, foot.top + 1), pal.line, 0);
    let files: Vec<&Entry> = rows.iter().filter(|e| e.name != "..").collect();
    let marked_bytes: u64 = files.iter().filter(|e| marked.contains(&e.name)).map(|e| e.size).sum();
    let mut left = format!("{}  ·  {}", ui::items_text(files.len()), size_text(files.iter().map(|e| e.size).sum()));
    if !marked.is_empty() {
        left = format!("{left}  ·  {} {}", marked.len(), size_text(marked_bytes));
    }
    ui::text(dc, &left, ui::rc(ui::sc(10), foot.top, cr.right - ui::sc(8), foot.bottom), pal.dim, DT_LEFT);
    SelectObject(dc, of);
    EndPaint(h, &ps);
}

fn row_at(h: HWND, y: i32) -> Option<usize> {
    let mut cr: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(h, &mut cr) };
    if y < ui::sc(HEAD_H) || y >= cr.bottom - ui::sc(FOOT_H) { return None; }
    let visible = (((cr.bottom - ui::sc(FOOT_H) - ui::sc(HEAD_H)) / ui::sc(ROW_H)).max(1)) as usize;
    D.with_borrow(|d| {
        let top = d.top.min(d.cursor).max(d.cursor.saturating_sub(visible - 1));
        let i = top + ((y - ui::sc(HEAD_H)) / ui::sc(ROW_H)) as usize;
        (i < d.rows.len()).then_some(i)
    })
}

pub(crate) unsafe extern "system" fn panel_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => { paint_panel(h); 0 }
            WM_ERASEBKGND => 1,
            WM_SETFOCUS => { D.with_borrow_mut(|d| d.right_active = true); repaint(); 0 }
            WM_KILLFOCUS => { repaint(); 0 }
            WM_TIMER => { ops::tick(); 0 }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                SetFocus(h);
                let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
                if x < ui::sc(6) { // splitter drag
                    SetCapture(h);
                    D.with_borrow_mut(|d| d.seen_sel = vec![PathBuf::from("__split__")]);
                    return 0;
                }
                if let Some(i) = row_at(h, y) {
                    D.with_borrow_mut(|d| d.cursor = i);
                    repaint();
                    if m == WM_RBUTTONDOWN { ops::right_menu(GetAncestor(h, GA_ROOT)); }
                }
                0
            }
            WM_LBUTTONDBLCLK => {
                let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
                if let Some(i) = row_at(h, y) { D.with_borrow_mut(|d| d.cursor = i); }
                ops::open_cursor(GetAncestor(h, GA_ROOT));
                0
            }
            WM_MOUSEMOVE if GetCapture() == h => {
                let root = GetAncestor(h, GA_ROOT);
                let mut cr: RECT = std::mem::zeroed();
                GetClientRect(root, &mut cr);
                let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: 0 };
                ClientToScreen(h, &mut pt);
                ScreenToClient(root, &mut pt);
                let avail = (cr.right - ui::sc(ui::LIST_MARGIN) - ui::sc(6)).max(1);
                D.with_borrow_mut(|d| d.split = ((pt.x - ui::sc(ui::LIST_MARGIN)) as f32 / avail as f32).clamp(0.25, 0.75));
                ui::layout_children(cr.right, cr.bottom);
                0
            }
            WM_LBUTTONUP if GetCapture() == h => { ReleaseCapture(); save(); 0 }
            WM_MOUSEWHEEL => {
                let delta = ((wp >> 16) & 0xFFFF) as i16 as i32;
                ops::move_cursor(if delta > 0 { -3 } else { 3 });
                0
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let mods = winrust_common::shortcuts::current_mods();
                if ops::key(GetAncestor(h, GA_ROOT), wp as u32, mods, true) { 0 } else { DefWindowProcW(h, m, wp, lp) }
            }
            WM_CHAR => 0, // typing goes to the command line / quick search, not beeps
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

/// F-key captions: (vk, label). Clicking runs the same action as the key.
pub(crate) fn fkeys() -> [(u32, &'static str); 10] {
    [
        (0x70, t!("Помощь", "Help", zh: "帮助", tw: "說明")),
        (0x71, t!("Имя", "Rename", zh: "重命名", tw: "重新命名")),
        (0x72, t!("Смотр", "View", zh: "查看", tw: "檢視")),
        (0x73, t!("Правка", "Edit", zh: "编辑", tw: "編輯")),
        (0x74, t!("Копия", "Copy", zh: "复制", tw: "複製")),
        (0x75, t!("Перенос", "Move", zh: "移动", tw: "移動")),
        (0x76, t!("Папка", "MkDir", zh: "新建文件夹", tw: "新增資料夾")),
        (0x77, t!("Удалить", "Delete", zh: "删除", tw: "刪除")),
        (0x78, t!("Меню", "Menu", zh: "菜单", tw: "選單")),
        (0x79, t!("Выход", "Quit", zh: "退出", tw: "結束")),
    ]
}

pub(crate) unsafe extern "system" fn bar_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(h, &mut ps);
                let mut cr: RECT = std::mem::zeroed();
                GetClientRect(h, &mut cr);
                let pal = ui::pal();
                ui::fill(dc, cr, pal.bg, 0);
                ui::fill(dc, ui::rc(0, 0, cr.right, 1), pal.line, 0);
                let f = ui::kept_font(12, 400, ui::ui_face()) as HFONT;
                let of = SelectObject(dc, f);
                SetBkMode(dc, TRANSPARENT as i32);
                let bw = ((cr.right as f32 * 0.58) as i32) / 10;
                for (i, (_, label)) in fkeys().iter().enumerate() {
                    let r = ui::rc(i as i32 * bw + ui::sc(2), ui::sc(3), (i as i32 + 1) * bw - ui::sc(2), cr.bottom - ui::sc(3));
                    ui::fill(dc, r, pal.hover, ui::sc(6));
                    ui::text(dc, &format!("F{} {}", i + 1, label), ui::rc(r.left + ui::sc(4), r.top, r.right - ui::sc(2), r.bottom), pal.text, DT_LEFT);
                }
                // the prompt lives in the command edit's cue banner (set in repaint)
                SelectObject(dc, of);
                EndPaint(h, &ps);
                0
            }
            WM_ERASEBKGND => 1,
            WM_CTLCOLOREDIT => {
                let dc = wp as HDC;
                SetTextColor(dc, ui::pal().text);
                SetBkColor(dc, ui::listbg());
                thread_local!(static BRUSH: std::cell::Cell<(u32, isize)> = const { std::cell::Cell::new((0, 0)) });
                let c = ui::listbg();
                BRUSH.with(|b| { let (old_c, old) = b.get(); if old == 0 || old_c != c { if old != 0 { DeleteObject(old as _); } b.set((c, CreateSolidBrush(c) as isize)); } b.get().1 })
            }
            WM_LBUTTONDOWN => {
                let mut cr: RECT = std::mem::zeroed();
                GetClientRect(h, &mut cr);
                let x = (lp & 0xFFFF) as i16 as i32;
                let bw = (((cr.right as f32 * 0.58) as i32) / 10).max(1);
                if x < bw * 10 {
                    let vk = fkeys()[(x / bw).clamp(0, 9) as usize].0;
                    ops::key(GetAncestor(h, GA_ROOT), vk, 0, right_active());
                }
                0
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}
