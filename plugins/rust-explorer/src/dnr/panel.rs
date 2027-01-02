//! The right DNR panel window, the F-key bar and the command-line edit subclass.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use windows_sys::Win32::Graphics::Gdi::*;

pub(crate) const HEAD_H: i32 = 30;
static CMD_OLD: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub(crate) unsafe fn subclass_cmd(cmd: HWND) {
    CMD_OLD.store(SetWindowLongPtrW(cmd, GWLP_WNDPROC, cmd_proc as *const () as isize), Relaxed);
    SendMessageW(cmd, WM_SETFONT, ui::kept_font(13, 400, ui::ui_face()) as usize, 1);
}
unsafe extern "system" fn cmd_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        // composing: Enter commits the candidate (not run), Esc cancels it (not clear), arrows pick it
        if m == WM_KEYDOWN && winrust_common::ime::key_belongs_to_ime(winrust_common::ime::composing(h), wp as u32) { return 0; }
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


pub(crate) const DRIVE_H: i32 = 52;

/// The fixed drive rail on the left: every drive, always in the same place. Clicking one
/// opens it in the main list on the right; folders then navigate there, as in Explorer.
unsafe fn paint_panel(h: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(h, &mut cr);
    let pal = ui::pal();
    ui::fill(dc, cr, ui::listbg(), 0);
    let head = ui::rc(0, 0, cr.right, ui::sc(HEAD_H));
    ui::fill(dc, head, pal.bg, 0);
    ui::fill(dc, ui::rc(0, head.bottom - 1, cr.right, head.bottom), pal.line, 0);
    let of = SelectObject(dc, ui::kept_font(13, 600, ui::ui_face()) as HFONT);
    SetBkMode(dc, TRANSPARENT as i32);
    ui::text(dc, t!("Диски", "Drives", zh: "盘符", tw: "磁碟機", uk: "Диски"),
        ui::rc(ui::sc(12), 0, cr.right - ui::sc(8), head.bottom), pal.text, DT_LEFT);
    let cur_letter = cur_dir().to_string_lossy().chars().next().map(|c| c.to_ascii_uppercase());
    let body_b = cr.bottom;
    let visible = (((body_b - head.bottom) / ui::sc(DRIVE_H)).max(1)) as usize;
    // borrow, not clone: paint runs on every hover/tick and the inventory carries labels+capacity
    D.with_borrow(|dnr| {
    let (drives, cursor) = (&dnr.drives, dnr.cursor);
    let top = dnr.top.min(cursor).max(cursor.saturating_sub(visible - 1));
    for (vi, d) in drives.iter().skip(top).take(visible).enumerate() {
        let i = top + vi;
        let y = head.bottom + vi as i32 * ui::sc(DRIVE_H);
        let r = ui::rc(ui::sc(6), y + ui::sc(3), cr.right - ui::sc(6), y + ui::sc(DRIVE_H) - ui::sc(3));
        let here = cur_letter.is_some_and(|c| d.root.starts_with(c));
        if here || i == cursor && right_active() {
            ui::fill(dc, r, ui::mix(pal.bg, pal.accent, if here { 0.32 } else { 0.18 }), ui::sc(8));
        }
        SelectObject(dc, ui::kept_font(13, 600, ui::ui_face()) as HFONT);
        ui::text(dc, &d.title, ui::rc(r.left + ui::sc(10), r.top + ui::sc(4), r.right - ui::sc(8), r.top + ui::sc(24)), pal.text, DT_LEFT);
        SelectObject(dc, ui::kept_font(12, 400, ui::ui_face()) as HFONT);
        if let Some(cap) = d.cap {
            ui::usage_bar(dc, ui::rc(r.left + ui::sc(10), r.top + ui::sc(26), r.right - ui::sc(10), r.top + ui::sc(32)), ui::listbg(), cap);
            ui::text(dc, &ui::free_text(cap), ui::rc(r.left + ui::sc(10), r.top + ui::sc(32), r.right - ui::sc(8), r.bottom), pal.dim, DT_LEFT);
        } else {
            ui::text(dc, d.kind, ui::rc(r.left + ui::sc(10), r.top + ui::sc(26), r.right - ui::sc(8), r.bottom), pal.dim, DT_LEFT);
        }
    }
    });
    SelectObject(dc, of);
    EndPaint(h, &ps);
}

fn drive_at(h: HWND, y: i32) -> Option<usize> {
    let mut cr: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(h, &mut cr) };
    if y < ui::sc(HEAD_H) { return None; }
    let visible = (((cr.bottom - ui::sc(HEAD_H)) / ui::sc(DRIVE_H)).max(1)) as usize;
    D.with_borrow(|d| {
        let top = d.top.min(d.cursor).max(d.cursor.saturating_sub(visible - 1));
        let i = top + ((y - ui::sc(HEAD_H)) / ui::sc(DRIVE_H)) as usize;
        (i < d.drives.len()).then_some(i)
    })
}

/// Open drive `i` in the main list on the right; the rail itself never moves.
pub(crate) unsafe fn open_drive(h: HWND, i: usize) {
    let root = D.with_borrow_mut(|d| { d.cursor = i; d.auto_done = true; d.drives.get(i).map(|x| PathBuf::from(&x.root)) });
    if let Some(root) = root {
        go(h, root);
        focus_left();
    }
    repaint();
}

pub(crate) unsafe extern "system" fn panel_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => { paint_panel(h); 0 }
            WM_ERASEBKGND => 1,
            WM_SETFOCUS => { D.with_borrow_mut(|d| d.right_active = true); repaint(); 0 }
            WM_KILLFOCUS => { D.with_borrow_mut(|d| d.right_active = false); repaint(); 0 }
            WM_TIMER => { ops::tick(); 0 }
            WM_LBUTTONDOWN => {
                let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
                if let Some(i) = drive_at(h, y) { open_drive(GetAncestor(h, GA_ROOT), i); }
                0
            }
            WM_RBUTTONDOWN => {
                SetFocus(h);
                let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
                if let Some(i) = drive_at(h, y) {
                    let root = D.with_borrow_mut(|d| { d.cursor = i; d.drives.get(i).map(|v| PathBuf::from(&v.root)) });
                    repaint();
                    if let Some(root) = root {
                        let mut at = POINT { x, y };
                        ClientToScreen(h, &mut at);
                        crate::nav_menu(GetAncestor(h, GA_ROOT), root, false, usize::MAX, at);
                        refresh();
                    }
                }
                0
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp >> 16) & 0xFFFF) as i16 as i32;
                let steps = ((delta.abs() + 60) / 120).clamp(1, 5);
                ops::move_cursor(if delta > 0 { -steps } else { steps });
                0
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let mods = winrust_common::shortcuts::current_mods();
                if ops::rail_key(GetAncestor(h, GA_ROOT), wp as u32, mods) { 0 } else { DefWindowProcW(h, m, wp, lp) }
            }
            WM_CHAR => 0,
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
                    ops::key(GetAncestor(h, GA_ROOT), vk, 0, false);
                }
                0
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}
