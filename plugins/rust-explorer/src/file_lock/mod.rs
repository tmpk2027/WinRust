//! "Who is using this file": the processes holding one file (or a folder's files), from Restart
//! Manager through in_use::Lookup, in a small deep-black window with a flowing colour strip.
//! Opened on demand from the file's right-click menu, on its own thread, gone when closed:
//! nothing stays resident and no shortcut is registered anywhere. Inside the window only the
//! standard dialog keys work (Esc closes, F5 refreshes, arrows pick, Enter switches to the app);
//! ending a process is a button plus a confirmation, never a key. The idea is File Locksmith's;
//! the code is ours, on the lookup the file jobs already use.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::in_use::{Lookup, Owner};
use crate::*;
use std::cell::RefCell;
use windows_sys::Win32::{Graphics::Gdi::*, UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_F5, VK_RETURN, VK_UP}};
use winrust_common::style::{mix, rgb};
mod layout;
use layout::*;
pub(crate) use layout::label;

const WM_MOUSELEAVE: u32 = 0x02A3; // not exported under the enabled features


#[derive(Clone, Copy, PartialEq)]
enum Hit { None, Row(usize), Refresh, End, Close }

struct Dlg {
    path: PathBuf,
    owners: Option<Vec<Owner>>, // None while Restart Manager is being asked
    lookup: Option<Lookup>,
    sel: usize,
    first: usize,
    hot: Hit,
    tracking: bool,
    phase: u32,
    status: String,
    keep_status: bool, // a result ("ended X") stays over the fresh count once
    fonts: [isize; 3], // title, rows, small
    done: bool,
}

thread_local! { static DLG: RefCell<Option<Dlg>> = const { RefCell::new(None) }; }

fn with<T>(f: impl FnOnce(&mut Dlg) -> T) -> Option<T> { DLG.with_borrow_mut(|d| d.as_mut().map(f)) }



/// Ask Restart Manager again. `keep` leaves the status line (an end result) over the new count.
fn refresh(keep: bool) {
    with(|d| {
        d.lookup = Some(Lookup::start(&d.path));
        d.owners = None;
        d.sel = 0;
        d.first = 0;
        d.keep_status = keep;
        if !keep { d.status = searching(); }
    });
}

fn selected() -> Option<Owner> { with(|d| d.owners.as_ref().and_then(|o| o.get(d.sel)).cloned()).flatten() }



unsafe fn draw(dc: HDC, rc: RECT, d: &Dlg) {
    let (bg, text, dim) = (rgb(9, 9, 15), rgb(242, 244, 255), rgb(154, 160, 184));
    ui::fill(dc, rc, bg, 0);
    let strip = ui::sc(4);
    for i in 0..48 {
        let (x0, x1) = (rc.right * i / 48, rc.right * (i + 1) / 48);
        ui::fill(dc, RECT { left: x0, top: 0, right: x1, bottom: strip }, flow(d.phase, i as f32 / 48.0), 0);
    }
    let l = lay(rc.right, rc.bottom);
    let old = SelectObject(dc, d.fonts[0] as _);
    ui::text(dc, label(), l.title, text, DT_LEFT);
    SelectObject(dc, d.fonts[2] as _);
    ui::text(dc, &d.path.to_string_lossy(), l.path, dim, DT_LEFT);
    match &d.owners {
        None => ui::text(dc, &searching(), l.list, dim, DT_CENTER),
        Some(owners) if owners.is_empty() => ui::text(dc,
            t!("Ни одна программа не использует этот файл (или её не удалось определить).", "No app is using this file (or it could not be identified).", zh: "没有程序占用这个文件（或无法识别占用程序）。", tw: "沒有程式佔用這個檔案（或無法識別佔用程式）。"),
            l.list, dim, DT_CENTER),
        Some(owners) => {
            SelectObject(dc, d.fonts[1] as _);
            for (row, owner) in owners.iter().skip(d.first).take(visible(&l)).enumerate() {
                let i = d.first + row;
                let top = l.list.top + row as i32 * ui::sc(ROW);
                let r = RECT { top, bottom: top + ui::sc(ROW) - ui::sc(4), ..l.list };
                let base = if i == d.sel { mix(bg, rgb(76, 92, 255), 0.38) } else if d.hot == Hit::Row(i) { rgb(30, 32, 48) } else { rgb(19, 20, 31) };
                ui::fill(dc, r, base, ui::sc(10));
                let name = RECT { left: r.left + ui::sc(14), right: r.right - ui::sc(190), ..r };
                ui::text(dc, &name_of(owner), name, text, DT_LEFT);
                let pid = owner.id.pid;
                let side = if owner.can_end {
                    format!("PID {pid}")
                } else {
                    tf!("PID {pid} · защищён", "PID {pid} · protected", zh: "PID {pid} · 受保护", tw: "PID {pid} · 受保護")
                };
                let side_r = RECT { left: r.right - ui::sc(190), right: r.right - ui::sc(14), ..r };
                ui::text(dc, &side, side_r, if owner.can_end { dim } else { rgb(248, 150, 150) }, DT_RIGHT);
            }
        }
    }
    SelectObject(dc, d.fonts[2] as _);
    ui::text(dc, &d.status, l.status, dim, DT_LEFT);
    let can_end = d.owners.as_ref().and_then(|o| o.get(d.sel)).is_some_and(|o| o.can_end);
    let labels = [
        t!("Обновить", "Refresh", zh: "刷新", tw: "重新整理"),
        t!("Завершить процесс", "End process", zh: "结束占用进程", tw: "結束佔用程式"),
        t!("Закрыть", "Close", zh: "关闭", tw: "關閉"),
    ];
    SelectObject(dc, d.fonts[1] as _);
    for (i, (r, label)) in l.buttons.iter().zip(labels).enumerate() {
        let hot = d.hot == [Hit::Refresh, Hit::End, Hit::Close][i];
        let (fill, fg) = match i {
            1 if can_end => (if hot { rgb(225, 55, 85) } else { rgb(190, 40, 68) }, rgb(255, 255, 255)),
            1 => (rgb(26, 27, 40), rgb(105, 110, 130)),
            _ => (if hot { rgb(44, 47, 68) } else { rgb(30, 32, 48) }, text),
        };
        ui::fill(dc, *r, fill, ui::sc(12));
        ui::text(dc, label, *r, fg, DT_CENTER);
    }
    SelectObject(dc, old);
}

unsafe fn on_paint(hw: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let wdc = BeginPaint(hw, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hw, &mut rc);
    let dc = CreateCompatibleDC(wdc);
    let bmp = CreateCompatibleBitmap(wdc, rc.right, rc.bottom);
    let old = SelectObject(dc, bmp as _);
    SetBkMode(dc, TRANSPARENT as i32);
    with(|d| draw(dc, rc, d));
    BitBlt(wdc, 0, 0, rc.right, rc.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp as _);
    DeleteDC(dc);
    EndPaint(hw, &ps);
}

unsafe fn hit(hw: HWND, lp: isize) -> Hit {
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hw, &mut rc);
    let l = lay(rc.right, rc.bottom);
    let inside = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    for (i, r) in l.buttons.iter().enumerate() {
        if inside(r) { return [Hit::Refresh, Hit::End, Hit::Close][i]; }
    }
    if inside(&l.list) {
        let row = ((y - l.list.top) / ui::sc(ROW)) as usize;
        let i = with(|d| d.first).unwrap_or(0) + row;
        if with(|d| d.owners.as_ref().is_some_and(|o| i < o.len())).unwrap_or(false) { return Hit::Row(i); }
    }
    Hit::None
}

fn tick(hw: HWND) {
    let changed = with(|d| {
        if winrust_common::motion::enabled() { d.phase = d.phase.wrapping_add(1); }
        if let Some(owners) = d.lookup.as_ref().and_then(|l| l.poll()) {
            d.lookup = None;
            let n = owners.len();
            if !d.keep_status {
                d.status = if owners.is_empty() {
                    t!("Файл свободен.", "The file is free.", zh: "文件未被占用。", tw: "檔案未被佔用。").into()
                } else {
                    tf!("Программ, использующих файл: {n}. Двойной щелчок — перейти к программе.", "{n} app(s) using this file. Double-click to switch to one.", zh: "共 {n} 个程序占用。双击可切换到该程序。", tw: "共 {n} 個程式佔用。按兩下可切換到該程式。")
                };
            }
            d.keep_status = false;
            d.owners = Some(owners);
        }
    });
    if changed.is_some() { unsafe { InvalidateRect(hw, ptr::null(), 0) }; }
}

/// Confirm, then end the picked process (in_use::end revalidates it first) and ask again.
unsafe fn end_selected(hw: HWND) {
    let Some(owner) = selected().filter(|o| o.can_end) else { return };
    let (name, pid) = (name_of(&owner), owner.id.pid);
    let question = tf!("Завершить «{name}» (PID {pid})? Несохранённые данные в этой программе будут потеряны.", "End \"{name}\" (PID {pid})? Unsaved data in that app will be lost.", zh: "确定结束「{name}」（PID {pid}）吗？该程序中未保存的数据将丢失。", tw: "確定結束「{name}」（PID {pid}）嗎？該程式中未儲存的資料將遺失。");
    if MessageBoxW(hw, w(&question).as_ptr(), w(label()).as_ptr(), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES { return; }
    with(|d| d.status = tf!("Завершение «{name}»…", "Ending \"{name}\"…", zh: "正在结束「{name}」…", tw: "正在結束「{name}」…"));
    InvalidateRect(hw, ptr::null(), 0);
    UpdateWindow(hw);
    let path = with(|d| d.path.clone()).unwrap_or_default();
    let ended = owner.end_process(&path);
    with(|d| d.status = if ended {
        tf!("«{name}» завершён.", "\"{name}\" was ended.", zh: "已结束「{name}」。", tw: "已結束「{name}」。")
    } else {
        tf!("Не удалось завершить «{name}»: программа уже не использует файл или защищена.", "Could not end \"{name}\": it no longer uses the file, or it is protected.", zh: "无法结束「{name}」：它已不再占用文件，或受到保护。", tw: "無法結束「{name}」：它已不再佔用檔案，或受到保護。")
    });
    refresh(true);
    InvalidateRect(hw, ptr::null(), 0);
}

fn pick(hw: HWND, delta: isize) {
    with(|d| {
        let n = d.owners.as_ref().map_or(0, |o| o.len());
        if n == 0 { return; }
        d.sel = d.sel.saturating_add_signed(delta).min(n - 1);
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(hw, &mut rc) };
        let rows = visible(&lay(rc.right, rc.bottom));
        if d.sel < d.first { d.first = d.sel; }
        if d.sel >= d.first + rows { d.first = d.sel + 1 - rows; }
    });
    unsafe { InvalidateRect(hw, ptr::null(), 0) };
}

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: usize, lp: isize) -> LRESULT {
    match msg {
        WM_PAINT => on_paint(hw),
        WM_ERASEBKGND => return 1,
        WM_TIMER => tick(hw),
        WM_CLOSE | WM_DESTROY => { with(|d| d.done = true); }
        WM_KEYDOWN => match wp as u16 {
            VK_ESCAPE => { with(|d| d.done = true); }
            VK_F5 => { refresh(false); InvalidateRect(hw, ptr::null(), 0); }
            VK_UP => pick(hw, -1),
            VK_DOWN => pick(hw, 1),
            VK_RETURN => if let Some(owner) = selected() { owner.switch_to(); },
            _ => {}
        },
        WM_MOUSEWHEEL => {
            let delta = if (wp >> 16) as i16 > 0 { -1 } else { 1 };
            with(|d| {
                let n = d.owners.as_ref().map_or(0, |o| o.len());
                d.first = d.first.saturating_add_signed(delta).min(n.saturating_sub(1));
            });
            InvalidateRect(hw, ptr::null(), 0);
        }
        WM_MOUSEMOVE => {
            let hot = hit(hw, lp);
            let (changed, track) = with(|d| (std::mem::replace(&mut d.hot, hot) != hot, !std::mem::replace(&mut d.tracking, true))).unwrap_or_default();
            if track { TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hw, dwHoverTime: 0 }); }
            if changed { InvalidateRect(hw, ptr::null(), 0); }
        }
        WM_MOUSELEAVE => {
            with(|d| (d.hot, d.tracking) = (Hit::None, false));
            InvalidateRect(hw, ptr::null(), 0);
        }
        WM_LBUTTONUP => match hit(hw, lp) {
            Hit::Row(i) => { with(|d| d.sel = i); InvalidateRect(hw, ptr::null(), 0); }
            Hit::Refresh => { refresh(false); InvalidateRect(hw, ptr::null(), 0); }
            Hit::End => end_selected(hw),
            Hit::Close => { with(|d| d.done = true); }
            Hit::None => {}
        },
        WM_LBUTTONDBLCLK => if let Hit::Row(i) = hit(hw, lp) {
            with(|d| d.sel = i);
            if let Some(owner) = selected() { owner.switch_to(); }
            InvalidateRect(hw, ptr::null(), 0);
        },
        _ => return DefWindowProcW(hw, msg, wp, lp),
    }
    0
}

/// Returns at once: the window lives on its own thread and the folder window keeps working.
pub(crate) fn start(path: PathBuf) { std::thread::spawn(move || run(path)); }

fn run(path: PathBuf) {
    unsafe {
        ui::init_scale(); // SCALE is per-thread; this thread has its own
        let (inst, class) = (GetModuleHandleW(ptr::null()), w("RxFileLock"));
        RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(), hCursor: LoadCursorW(0 as _, IDC_ARROW), ..std::mem::zeroed() });
        let fonts = [ui::font(17, 600, ui::ui_face()), ui::font(14, 400, ui::ui_face()), ui::font(12, 400, ui::ui_face())];
        DLG.set(Some(Dlg { path, owners: None, lookup: None, sel: 0, first: 0, hot: Hit::None, tracking: false, phase: 0, status: searching(), keep_status: false, fonts, done: false }));
        let (style, ex) = (WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME);
        let mut r = RECT { left: 0, top: 0, right: ui::sc(540), bottom: ui::sc(420) };
        AdjustWindowRectEx(&mut r, style, 0, ex);
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        let (x, y) = appchooser::centred(ptr::null_mut(), ww, wh);
        let win = CreateWindowExW(ex, class.as_ptr(), w(label()).as_ptr(), style, x, y, ww, wh, ptr::null_mut(), ptr::null_mut(), inst, ptr::null());
        if win.is_null() {
            if let Some(d) = DLG.take() { for f in d.fonts { DeleteObject(f as _); } }
            return;
        }
        ui::dark_title(win);
        refresh(false);
        SetTimer(win, 1, 50, None);
        ShowWindow(win, SW_SHOW);
        SetForegroundWindow(win);
        SetFocus(win);
        let mut msg: MSG = std::mem::zeroed();
        while with(|d| !d.done).unwrap_or(false) {
            if !winrust_common::msg::next(&mut msg) { break; } // WM_QUIT: this thread is done
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(win, 1);
        DestroyWindow(win);
        if let Some(d) = DLG.take() { for f in d.fonts { DeleteObject(f as _); } }
    }
}

