//! rust-store: a Microsoft Store replacement written in Rust.
//! Native Win32 window; searching/installing goes through winget, which
//! ships with Windows, so installs are real packages from the winget
//! community source. No Electron, no web view, one small exe.
//!
//! CLI: rust-store search <query> | install <id> | upgrade | list
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod single;
mod theme;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
struct App {
    name: String,
    id: String,
    version: String,
}

static APPS: Mutex<Vec<App>> = Mutex::new(Vec::new());
static STATUS_MSG: Mutex<String> = Mutex::new(String::new());
static mut SEARCH_BOX: HWND = std::ptr::null_mut();
static mut LIST_BOX: HWND = std::ptr::null_mut();
static mut STATUS: HWND = std::ptr::null_mut();

const ID_SEARCH: usize = 101;
const ID_INSTALL: usize = 102;
const ID_UPGRADE: usize = 103;
const ID_LIST: usize = 104;
const WM_RESULTS: u32 = WM_APP + 1;

fn winget(args: &[&str]) -> Result<String, String> {
    let alias = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join(r"Microsoft\WindowsApps\winget.exe")).filter(|p| p.exists()); // a WindowsApps execution alias, not in System32
    let out = Command::new(alias.as_deref().map_or(std::ffi::OsStr::new("winget"), |p| p.as_os_str()))
        .args(args)
        .args(["--disable-interactivity", "--accept-source-agreements"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("winget not available: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let detail = if err.is_empty() { text.trim().to_string() } else { err };
        return Err(if detail.is_empty() { format!("winget exited with {}", out.status) } else { detail });
    }
    Ok(text)
}

/// winget search prints a fixed-width table: Name  Id  Version  Match  Source.
/// The Id column start is taken from the header line.
fn parse_search(text: &str) -> Vec<App> {
    let mut apps = Vec::new();
    let mut id_col = None;
    for line in text.lines() {
        if id_col.is_none() {
            if let Some(pos) = line.find("Id") {
                if line.contains("Name") && line.contains("Version") {
                    id_col = Some(pos);
                }
            }
            continue;
        }
        let col = id_col.unwrap();
        let chars: Vec<char> = line.chars().collect();
        if chars.len() <= col {
            continue;
        }
        let name: String = chars[..col].iter().collect::<String>().trim().to_string();
        let rest: String = chars[col..].iter().collect();
        let mut parts = rest.split_whitespace();
        let (Some(id), version) = (parts.next(), parts.next().unwrap_or("")) else {
            continue;
        };
        if name.is_empty() || !id.contains('.') {
            continue;
        }
        apps.push(App { name, id: id.to_string(), version: version.to_string() });
    }
    apps
}

fn search(query: &str) -> Result<Vec<App>, String> {
    Ok(parse_search(&winget(&["search", "--query", query, "--count", "60"])?))
}

fn install(id: &str) -> Result<String, String> {
    if id.trim().is_empty() { return Err("no app selected".into()); }
    winget(&["install", "--id", id, "-e", "--accept-package-agreements"])
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain([0]).collect()
}

unsafe fn set_status(text: &str) {
    SetWindowTextW(STATUS, wide(text).as_ptr());
}

unsafe fn fill_list(apps: &[App]) {
    SendMessageW(LIST_BOX, LB_RESETCONTENT, 0, 0);
    for a in apps {
        let label = wide(&format!("{}    {}    {}", a.name, a.version, a.id));
        SendMessageW(LIST_BOX, LB_ADDSTRING, 0, label.as_ptr() as LPARAM);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => theme::erase(hwnd, wp as HDC),
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC => theme::ctl_color(wp as HDC, msg),
        WM_COMMAND => {
            let id = if wp & 0xffff == 3 && (wp >> 16) & 0xffff == 2 { ID_INSTALL } else { wp & 0xffff }; // double-click a result = Install
            match id {
                ID_SEARCH => {
                    let mut buf = [0u16; 256];
                    let n = GetWindowTextW(SEARCH_BOX, buf.as_mut_ptr(), 256);
                    let query = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
                    if query.trim().is_empty() { set_status("Type an app name first, then press Search"); return 0; }
                    set_status("Searching…");
                    let target = hwnd as isize;
                    std::thread::spawn(move || {
                        match search(query.trim()) {
                            Ok(apps) => { *APPS.lock().unwrap() = apps; PostMessageW(target as HWND, WM_RESULTS, 0, 0); }
                            Err(e) => { *STATUS_MSG.lock().unwrap() = format!("Search failed: {e}"); PostMessageW(target as HWND, WM_RESULTS + 1, 0, 0); }
                        }
                    });
                }
                ID_INSTALL => {
                    let sel = SendMessageW(LIST_BOX, LB_GETCURSEL, 0, 0);
                    if sel < 0 {
                        set_status("Pick an app first");
                        return 0;
                    }
                    let app = APPS.lock().unwrap().get(sel as usize).cloned();
                    if let Some(app) = app {
                        set_status(&format!("Installing {}…", app.name));
                        let target = hwnd as isize;
                        std::thread::spawn(move || {
                            let msg = match install(&app.id) {
                                Ok(_) => format!("Installed {}", app.name),
                                Err(e) => format!("Failed: {e}"),
                            };
                            *STATUS_MSG.lock().unwrap() = msg;
                            PostMessageW(target as HWND, WM_RESULTS + 1, 0, 0);
                        });
                    }
                }
                ID_UPGRADE => {
                    set_status("Upgrading everything…");
                    let target = hwnd as isize;
                    std::thread::spawn(move || {
                        let msg = match winget(&["upgrade", "--all", "--accept-package-agreements"]) {
                            Ok(_) => "Upgrade finished".to_string(),
                            Err(e) => format!("Upgrade failed: {e}"),
                        };
                        *STATUS_MSG.lock().unwrap() = msg;
                        PostMessageW(target as HWND, WM_RESULTS + 1, 0, 0);
                    });
                }
                ID_LIST => {
                    set_status("Listing installed…");
                    let target = hwnd as isize;
                    std::thread::spawn(move || {
                        match winget(&["list"]).map(|t| parse_search(&t)) {
                            Ok(apps) => { *APPS.lock().unwrap() = apps; PostMessageW(target as HWND, WM_RESULTS, 0, 0); }
                            Err(e) => { *STATUS_MSG.lock().unwrap() = format!("List failed: {e}"); PostMessageW(target as HWND, WM_RESULTS + 1, 0, 0); }
                        }
                    });
                }
                _ => {}
            }
            0
        }
        WM_RESULTS => {
            let apps = APPS.lock().unwrap().clone();
            fill_list(&apps);
            set_status(&format!("{} apps — pick one and press Install", apps.len()));
            0
        }
        x if x == WM_RESULTS + 1 => {
            let msg = STATUS_MSG.lock().unwrap().clone();
            set_status(&msg);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn gui() {
    if single::show_existing() {
        return;
    }
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide("RustStore");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: theme::bg_brush(),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("WinRust Store").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            760,
            560,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        let mk = |cls: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: usize| {
            CreateWindowExW(
                0,
                wide(cls).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                x,
                y,
                w,
                h,
                hwnd,
                id as HMENU,
                hinst,
                std::ptr::null(),
            )
        };
        SEARCH_BOX = mk("EDIT", "", WS_BORDER | ES_AUTOHSCROLL as u32, 16, 16, 430, 32, 1);
        mk("BUTTON", "Search", BS_DEFPUSHBUTTON as u32, 456, 16, 90, 32, ID_SEARCH);
        mk("BUTTON", "Install", 0, 554, 16, 90, 32, ID_INSTALL);
        mk("BUTTON", "Update all", 0, 16, 56, 120, 30, ID_UPGRADE);
        mk("BUTTON", "Installed", 0, 144, 56, 120, 30, ID_LIST);
        STATUS = mk("STATIC", "Type an app name and press Search", 0, 280, 60, 450, 24, 2);
        LIST_BOX = mk("LISTBOX", "", WS_BORDER | WS_VSCROLL | LBS_NOTIFY as u32, 16, 96, 714, 400, 3);
        SetFocus(SEARCH_BOX);
        let mut msg: MSG = std::mem::zeroed();
        // not `> 0`: one failed call (a UAC prompt) must not end the program
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) != 0 {
            if msg.message == WM_KEYDOWN && msg.wParam == VK_RETURN as usize {
                SendMessageW(hwnd, WM_COMMAND, ID_SEARCH, 0);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("search") => match search(&args[1..].join(" ")) {
            Ok(apps) => for a in apps { println!("{}\t{}\t{}", a.name, a.id, a.version); },
            Err(e) => { eprintln!("{e}"); std::process::exit(1); }
        },
        Some("install") => match args.get(1) {
            Some(id) => match install(id) {
                Ok(t) => println!("{t}"),
                Err(e) => { eprintln!("{e}"); std::process::exit(1); }
            },
            None => { eprintln!("usage: rust-store install <id>"); std::process::exit(2); }
        },
        Some("upgrade") => match winget(&["upgrade", "--all", "--accept-package-agreements"]) {
            Ok(t) => println!("{t}"),
            Err(e) => { eprintln!("{e}"); std::process::exit(1); }
        },
        Some("list") => match winget(&["list"]) {
            Ok(t) => println!("{t}"),
            Err(e) => { eprintln!("{e}"); std::process::exit(1); }
        },
        _ => gui(),
    }
}
