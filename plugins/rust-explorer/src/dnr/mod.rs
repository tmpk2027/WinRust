//! DNR mode (own implementation): a fixed drive rail on the left — every drive, always in
//! the same place — and the full WinRust file list on the right. Clicking a drive opens it
//! on the right; folders then navigate there, as in Explorer. An F-key bar and a command
//! line sit at the bottom and act on the right-hand list. View menu / Ctrl+O turns it off.
//! This is the file manager's own shape now (the dnr plugin is only a launcher shortcut):
//! on by default, View menu / Ctrl+O turns it off and that choice is remembered.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::*;

pub(crate) mod cmd;
pub(crate) mod ops;
mod panel;
pub(crate) mod prompt;
pub(crate) mod view;
pub(crate) use panel::{bar_proc, open_drive, panel_proc};
pub(crate) use prompt::ask;
pub(crate) use view::show as view_file;

pub(crate) struct Dnr {
    pub on: bool, pub right_active: bool, pub auto_done: bool,
    pub dir: PathBuf, pub cursor: usize, pub top: usize,
    pub panel: HWND, pub bar: HWND, pub cmd: HWND,
    pub drives: Vec<ui::Drive>,
    pub seen_sel: Vec<PathBuf>, pub history: Vec<String>, pub hist_pos: usize,
}
thread_local! {
    pub(crate) static D: RefCell<Dnr> = const { RefCell::new(Dnr {
        on: true, right_active: false, auto_done: false, dir: PathBuf::new(), cursor: 0, top: 0,
        panel: 0 as _, bar: 0 as _, cmd: 0 as _, drives: vec![],
        seen_sel: vec![], history: vec![], hist_pos: 0,
    }) };
}
pub(crate) const BAR_H: i32 = 30;

fn state_file() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(r"rust-explorer\dnr.txt")
}
thread_local! {
    static CUE: RefCell<String> = const { RefCell::new(String::new()) };
}
pub(crate) fn on() -> bool { !desk() && D.with_borrow(|d| d.on) }
pub(crate) fn right_active() -> bool { D.with_borrow(|d| d.right_active) }
pub(crate) fn right_dir() -> PathBuf { D.with_borrow(|d| d.dir.clone()) }
pub(crate) fn label() -> String {
    t!("Панель дисков (DNR)", "Drive rail (DNR)", ja: "2ペイン (DNR)", pt: "Dois painéis (DNR)", zh: "盘符栏（DNR）", es: "Dos paneles (DNR)", de: "Zwei Panels (DNR)", fr: "Deux panneaux (DNR)", tr: "Çift panel (DNR)", tw: "磁碟機欄（DNR）", ko: "이중 패널 (DNR)", uk: "Дві панелі (DNR)").to_string()
}

pub(crate) fn save() {
    let text = D.with_borrow(|d| format!("v=2\non={}\nright={}\n", d.on as u8, d.dir.display()));
    let f = state_file();
    if let Some(p) = f.parent() { let _ = fs::create_dir_all(p); }
    let _ = fs::write(f, text);
}
fn load_state() {
    let Ok(text) = fs::read_to_string(state_file()) else { return }; // first run: DNR on, as asked
    // v=2: DNR became the file manager itself. An old file's on=0 (often just "plugin
    // never installed") is ignored once; turning it off now writes v=2 and is remembered.
    let v2 = text.lines().any(|l| l.trim() == "v=2");
    D.with_borrow_mut(|d| {
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("on=") { if v2 { d.on = v.trim() != "0"; } }
            if let Some(v) = line.strip_prefix("right=") { let p = PathBuf::from(v.trim()); if p.is_dir() { d.dir = p; } }
        }
    });
}

/// Creates the right panel, the F-key bar and the command line inside the folder window.
pub(crate) unsafe fn init(parent: HWND) {
    load_state();
    // dnr.exe launches us with --dnr [--dnr-right=<folder>]: panels on, right folder set.
    for a in env::args().skip(1) {
        if a == "--dnr" { D.with_borrow_mut(|d| d.on = true); }
        if let Some(p) = a.strip_prefix("--dnr-right=") {
            let p = PathBuf::from(p);
            if p.is_dir() { D.with_borrow_mut(|d| d.dir = p); }
        }
    }
    let inst = GetModuleHandleW(ptr::null());
    let panel = CreateWindowExW(0, w("RxDnr").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | WS_TABSTOP, 0, 0, 0, 0, parent, 0 as _, inst, ptr::null());
    let bar = CreateWindowExW(0, w("RxDnrBar").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE, 0, 0, 0, 0, parent, 0 as _, inst, ptr::null());
    let cmd = CreateWindowExW(0, w("EDIT").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, 0, 0, 0, 0, bar, 0 as _, inst, ptr::null());
    panel::subclass_cmd(cmd);
    D.with_borrow_mut(|d| { d.panel = panel; d.bar = bar; d.cmd = cmd; });
    refresh();
    // dnr [left] [right] / starting at This PC: the first tick opens the right folder (or
    // the system drive) in the main list, once the start folder has loaded
    SetTimer(panel, 1, 700, None); // plugin removal + current-drive highlight
}

/// View menu: dual panels on/off, remembered. Turning off restores nav pane + details exactly.
pub(crate) unsafe fn toggle(h: HWND) {
    D.with_borrow_mut(|d| { d.on = !d.on; if !d.on { d.right_active = false; } });
    save();
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(h, &mut cr);
    ui::layout_children(cr.right, cr.bottom);
    InvalidateRect(h, ptr::null(), 0);
    if on() {
        D.with_borrow_mut(|d| d.auto_done = true);
        refresh();
        // from This PC the right side would only repeat the rail: open the system drive there
        if this_pc(&cur_dir()) {
            if let Some(root) = system_drive() { go(h, root); }
        }
    }
}

/// Width of the fixed drive rail: wide enough for a drive name, its usage bar and free
/// space, never more than a third of the window.
pub(crate) fn rail_w(cw: i32) -> i32 {
    ui::sc(248).min((cw / 3).max(ui::sc(140))).max(0)
}
/// Bottom reserve for the F-key bar + command line (0 in single-panel mode).
pub(crate) fn bottom_h() -> i32 { if on() { ui::sc(BAR_H) } else { 0 } }

/// Places/hides the DNR children for a client area of cw x ch. Called from the layout.
pub(crate) unsafe fn place(cw: i32, ch: i32) {
    let (panel, bar, cmd, is_on) = D.with_borrow(|d| (d.panel, d.bar, d.cmd, d.on));
    if panel.is_null() { return; }
    let show = if is_on && !desk() { SW_SHOW } else { SW_HIDE };
    for x in [panel, bar, cmd] { ShowWindow(x, show); }
    if show == SW_HIDE { return; }
    let top = ui::sc(ui::CHROME_H);
    let h = (ch - top - ui::sc(ui::STATUS_H) - bottom_h()).max(0);
    MoveWindow(panel, ui::sc(ui::LIST_MARGIN), top, rail_w(cw), h, 1);
    let by = ch - ui::sc(ui::STATUS_H) - bottom_h();
    MoveWindow(bar, 0, by, cw, bottom_h(), 1);
    // command line on the right half of the bar; the F keys take the left
    let cmd_x = (cw as f32 * 0.58) as i32;
    MoveWindow(cmd, cmd_x + ui::sc(8), ui::sc(4), (cw - cmd_x - ui::sc(16)).max(0), ui::sc(22), 1);
    InvalidateRect(bar, ptr::null(), 0);
}

/// Reads the drive list again for the rail (a drive came or went, capacity moved).
pub(crate) fn refresh() {
    let drives = ui::drive_inventory();
    let cur = cur_dir().to_string_lossy().to_lowercase();
    D.with_borrow_mut(|d| {
        d.cursor = drives.iter().position(|x| cur.starts_with(&x.root.to_lowercase()))
            .unwrap_or_else(|| d.cursor.min(drives.len().saturating_sub(1)));
        d.drives = drives;
    });
    repaint();
}
/// Navigation moved: only the current-drive highlight/cursor follow. The full inventory
/// (volume label + capacity per drive, slow on a stick) runs on device change, not per folder.
pub(crate) fn refresh_light() {
    let cur = cur_dir().to_string_lossy().to_lowercase();
    D.with_borrow_mut(|d| {
        if let Some(i) = d.drives.iter().position(|x| cur.starts_with(&x.root.to_lowercase())) { d.cursor = i; }
    });
    repaint();
}
pub(crate) fn repaint() {
    let (panel, bar, cmd) = D.with_borrow(|d| (d.panel, d.bar, d.cmd));
    unsafe {
        if !panel.is_null() { InvalidateRect(panel, ptr::null(), 0); }
        if !bar.is_null() { InvalidateRect(bar, ptr::null(), 0); }
        if !cmd.is_null() {
            let cue = format!("{}>", cur_dir().display());
            if CUE.with_borrow(|c| *c != cue) {
                SendMessageW(cmd, 0x1501, 1, w(&cue).as_ptr() as isize); // EM_SETCUEBANNER
                CUE.set(cue);
            }
        }
    }
}
pub(crate) fn system_drive() -> Option<PathBuf> {
    env::var_os("SystemDrive").map(|d| PathBuf::from(format!("{}\\", d.to_string_lossy()))).filter(|p| p.is_dir())
}
pub(crate) fn focus_right() {
    D.with_borrow_mut(|d| d.right_active = true);
    let panel = D.with_borrow(|d| d.panel);
    unsafe { if !panel.is_null() { SetFocus(panel); } }
    repaint();
}
pub(crate) fn focus_left() {
    D.with_borrow_mut(|d| d.right_active = false);
    let list = ST.with_borrow(|st| st.list);
    unsafe { if !list.is_null() { SetFocus(list); } }
    repaint();
}
/// The main list's selected paths (the F keys act on the right-hand list).
pub(crate) fn right_paths() -> Vec<PathBuf> { selected().2 }
pub(crate) fn cursor_path() -> Option<PathBuf> { selected().2.into_iter().next() }
