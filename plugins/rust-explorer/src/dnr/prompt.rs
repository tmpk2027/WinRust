//! A small modal one-line prompt (DNR F5/F6 destination, F7 name, right-panel F2 rename).
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use windows_sys::Win32::{Graphics::Gdi::*, UI::Input::KeyboardAndMouse::EnableWindow};

thread_local! {
    static RESULT: RefCell<Option<String>> = const { RefCell::new(None) };
    static EDIT: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static BRUSH: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

pub(crate) unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_COMMAND => {
                match wp & 0xFFFF {
                    1 => { // OK
                        let edit = EDIT.get() as HWND;
                        let mut buf = vec![0u16; 1024];
                        let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
                        RESULT.set(Some(String::from_utf16_lossy(&buf[..n])));
                        DestroyWindow(h);
                    }
                    2 => { DestroyWindow(h); }
                    _ => {}
                }
                0
            }
            WM_CTLCOLOREDIT => {
                let dc = wp as HDC;
                SetTextColor(dc, ui::pal().text);
                SetBkColor(dc, ui::listbg());
                if BRUSH.get() == 0 { BRUSH.set(CreateSolidBrush(ui::listbg()) as isize); }
                BRUSH.get()
            }
            WM_CLOSE => { DestroyWindow(h); 0 }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

/// Modal prompt; None when cancelled. The parent is disabled while it is up, focus returns after.
pub(crate) fn ask(parent: HWND, title: &str, initial: &str) -> Option<String> { unsafe {
    RESULT.set(None);
    let inst = GetModuleHandleW(ptr::null());
    let p = winrust_common::place::centered(ui::sc(520), ui::sc(130));
    let win = CreateWindowExW(WS_EX_DLGMODALFRAME, w("RxDnrPrompt").as_ptr(), w(title).as_ptr(),
        WS_POPUP | WS_CAPTION | WS_SYSMENU, p.x, p.y, p.w, p.h, parent, 0 as _, inst, ptr::null());
    if win.is_null() { return None; }
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(win, &mut cr);
    let edit = CreateWindowExW(0, w("EDIT").as_ptr(), w(initial).as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        ui::sc(14), ui::sc(16), cr.right - ui::sc(28), ui::sc(28), win, 0 as _, inst, ptr::null());
    EDIT.set(edit as isize);
    SendMessageW(edit, WM_SETFONT, ui::kept_font(14, 400, ui::ui_face()) as usize, 1);
    let ok_label = t!("ОК", "OK", zh: "确定", tw: "確定");
    let cancel_label = t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消", es: "Cancelar", de: "Abbrechen", fr: "Annuler", tr: "İptal", tw: "取消", ko: "취소", uk: "Скасувати");
    for (id, label, x) in [(1usize, ok_label, cr.right - ui::sc(196)), (2, cancel_label, cr.right - ui::sc(104))] {
        let b = CreateWindowExW(0, w("BUTTON").as_ptr(), w(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | if id == 1 { BS_DEFPUSHBUTTON as u32 } else { 0 },
            x, cr.bottom - ui::sc(46), ui::sc(88), ui::sc(30), win, id as _, inst, ptr::null());
        SendMessageW(b, WM_SETFONT, ui::kept_font(13, 400, ui::ui_face()) as usize, 1);
    }
    ui::dark_title(win);
    EnableWindow(parent, 0);
    ShowWindow(win, SW_SHOW);
    SetFocus(edit);
    SendMessageW(edit, EM_SETSEL, 0, -1);
    let mut msg: MSG = std::mem::zeroed();
    while IsWindow(win) != 0 && GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
        // composing in the field: Esc cancels the preedit, Enter commits it — neither answers the prompt
        let composing = winrust_common::ime::composing(edit);
        if msg.message == WM_KEYDOWN && msg.wParam == 0x1B && !composing { DestroyWindow(win); break; }
        if composing && msg.message == WM_KEYDOWN {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        } else if IsDialogMessageW(win, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    EnableWindow(parent, 1);
    SetForegroundWindow(parent);
    RESULT.take().filter(|s| !s.trim().is_empty())
    }
}
