//! The reply card: a small input near where it was asked for (the island, the notification
//! list, the shortcut's screen). Enter submits, Esc cancels; the card stays with the typed
//! text and says so when submitting fails. The activator accepting the call is all Windows
//! confirms — the receipt says "submitted", never "sent": whether the message really went
//! out is the app's to know.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use winrust_common::{t, utf16::wide};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, CreateFontW, GetMonitorInfoW, GetStockObject, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint, MonitorFromWindow, SetBkMode, SetTextColor, TRANSPARENT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::Ime::{GCS_COMPSTR, ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static OPEN: AtomicBool = AtomicBool::new(false);
pub const MSG: u32 = WM_APP + 97; // posted by the keyboard hook: reply to the newest replyable note

/// Opens the reply card for the newest notification that offers quick reply.
pub fn open_latest() {
    let note = super::LIST.lock().unwrap().iter().flatten().find(|n| n.reply.is_some()).cloned();
    match note {
        Some(n) => open(&n, None),
        None => crate::island::toast(t!("没有可直接回复的通知", "No notification can be replied to directly", zh: "没有可直接回复的通知", tw: "沒有可直接回覆的通知")),
    }
}

/// `anchor`: the window the reply was asked from (island, notification list); the card
/// opens on that window's screen. None (the shortcut) follows the pointer instead.
pub fn open(note: &super::Note, anchor: Option<isize>) {
    let Some(reply) = note.reply.clone() else { return };
    if OPEN.swap(true, Relaxed) {
        return;
    }
    let (aumid, id) = (note.aumid.clone(), note.id);
    let title = if note.sender.is_empty() { note.app.clone() } else { format!("{} · {}", note.app, note.sender) };
    crate::shared::spawn(move || {
        let ok = unsafe { card(&title, &reply.hint, anchor, |text| super::reply::send(&aumid, &reply, text)) };
        OPEN.store(false, Relaxed);
        if ok {
            super::dismiss(id);
            crate::island::toast(t!("已提交给应用（是否真发出以应用为准）", "Submitted to the app (the app decides whether it really sends)", zh: "已提交给应用（是否真发出以应用为准）", tw: "已提交給應用程式（是否真送出以應用程式為準）"));
        }
    });
}

/// Where the card goes inside a work area: centred along the top, clamped inside.
fn card_pos(work: (i32, i32, i32, i32), w: i32, h: i32) -> (i32, i32) {
    let (l, t, r, b) = work;
    (((l + r - w) / 2).clamp(l, (r - w).max(l)), (t + 64).clamp(t, (b - h).max(t)))
}

/// The work area of the anchor window's screen, else the pointer's, else the primary.
unsafe fn work_area(anchor: Option<isize>) -> (i32, i32, i32, i32) {
    unsafe {
        let mon = match anchor.filter(|a| *a != 0) {
            Some(a) => MonitorFromWindow(a as HWND, MONITOR_DEFAULTTONEAREST),
            None => {
                let mut pt: POINT = std::mem::zeroed();
                if GetCursorPos(&mut pt) != 0 {
                    MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
                } else {
                    MonitorFromWindow(std::ptr::null_mut(), MONITOR_DEFAULTTOPRIMARY)
                }
            }
        };
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if !mon.is_null() && GetMonitorInfoW(mon, &mut mi) != 0 {
            (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom)
        } else {
            (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
        }
    }
}

struct State {
    done: bool,
    ok: bool,
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let state = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut State;
        match msg {
            WM_COMMAND if wp & 0xFFFF == 1 && !state.is_null() => {
                // handled by the modal loop below through a posted message
                PostMessageW(h, WM_APP + 1, 0, 0);
                0
            }
            WM_CLOSE => {
                if !state.is_null() {
                    (*state).done = true;
                }
                0
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let dc = wp as _;
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextColor(dc, 0x00F2F2F2);
                GetStockObject(BLACK_BRUSH) as LRESULT
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

unsafe fn card(title: &str, hint: &str, anchor: Option<isize>, send: impl Fn(&str) -> bool) -> bool {
    unsafe {
        let hi = GetModuleHandleW(std::ptr::null());
        let class = wide("WinRustReplyCard");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() });
        let (w, hgt) = (420, 118);
        let (x, y) = card_pos(work_area(anchor), w, hgt); // the screen it was asked from, not always the primary
        let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class.as_ptr(), wide(title).as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU, x, y, w, hgt, std::ptr::null_mut(), std::ptr::null_mut(), hi, std::ptr::null());
        if h.is_null() {
            return false;
        }
        let font = CreateFontW(-15, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
        let mk = |cls: &str, text: &str, style: u32, x: i32, y: i32, cw: i32, ch: i32, id: usize| {
            let c = CreateWindowExW(0, wide(cls).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style,
                x, y, cw, ch, h, id as _, hi, std::ptr::null());
            SendMessageW(c, WM_SETFONT, font as WPARAM, 1);
            c
        };
        let status = mk("STATIC", hint, 0, 12, 8, w - 24, 20, 0);
        let edit = mk("EDIT", "", ES_AUTOHSCROLL as u32 | WS_BORDER, 12, 34, w - 104, 28, 2);
        mk("BUTTON", t!("发送", "Send", zh: "发送", tw: "傳送"), BS_DEFPUSHBUTTON as u32, w - 84, 34, 72, 28, 1);
        let mut state = State { done: false, ok: false };
        SetWindowLongPtrW(h, GWLP_USERDATA, &mut state as *mut State as isize);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        SetFocus(edit);
        let mut msg: MSG = std::mem::zeroed();
        while !state.done && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
                break;
            }
            let enter = msg.message == WM_KEYDOWN && msg.wParam == VK_RETURN as usize && !composing(edit);
            if enter || msg.message == WM_APP + 1 {
                let mut buf = vec![0u16; 4096];
                let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
                let text = String::from_utf16_lossy(&buf[..n]);
                if text.trim().is_empty() {
                    continue;
                }
                SetWindowTextW(status, wide(t!("提交中…", "Submitting…", zh: "提交中…", tw: "提交中…")).as_ptr());
                if send(text.trim()) {
                    state.ok = true;
                    break;
                }
                SetWindowTextW(status, wide(t!("提交失败，内容还在，可重试或按 Esc 取消", "Submitting failed; your text is kept, retry or press Esc", zh: "提交失败，内容还在，可重试或按 Esc 取消", tw: "提交失敗，內容還在，可重試或按 Esc 取消")).as_ptr());
                SetFocus(edit);
                continue;
            }
            if !IsDialogMessageW(h, &msg) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        SetWindowLongPtrW(h, GWLP_USERDATA, 0);
        DestroyWindow(h);
        state.ok
    }
}

unsafe fn composing(edit: HWND) -> bool {
    unsafe {
        let ctx = ImmGetContext(edit);
        if ctx.is_null() {
            return false;
        }
        let n = ImmGetCompositionStringW(ctx, GCS_COMPSTR, std::ptr::null_mut(), 0);
        ImmReleaseContext(edit, ctx);
        n > 0
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_card_follows_the_screen_it_was_asked_from() {
        assert_eq!(super::card_pos((0, 0, 1920, 1040), 420, 118), (750, 64));
        assert_eq!(super::card_pos((1920, 0, 3840, 1040), 420, 118), (2670, 64)); // second screen, not the primary
        assert_eq!(super::card_pos((-1080, -200, 0, 1720), 420, 118), (-750, -136)); // portrait left of primary
        assert_eq!(super::card_pos((0, 0, 400, 100), 420, 118), (0, 0)); // smaller than the card: clamped inside
    }
}

