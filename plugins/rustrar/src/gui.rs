//! The rustrar window: what is inside the archive, and the two extract buttons.
//! Native controls only — no painting of its own, so it cannot fight the shell's
//! styles; the engine does the work on a thread and posts the result back.
use std::{
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{COLOR_WINDOW, DEFAULT_GUI_FONT, GetStockObject},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
};

use rustrar::{format, safe, unpack};

const ID_LIST: usize = 101;
const ID_HERE: usize = 102;
const ID_FOLDER: usize = 103;
const ID_STATUS: usize = 104;
const WM_DONE: u32 = WM_APP + 1;
static BUSY: AtomicBool = AtomicBool::new(false);

struct State {
    archive: Option<PathBuf>,
    list: HWND,
    here: HWND,
    folder: HWND,
    status: HWND,
}

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text).encode_wide().chain([0]).collect()
}

pub fn message(text: &str, error: bool) {
    unsafe {
        MessageBoxW(null_mut(), wide(text).as_ptr(), wide("RustRAR").as_ptr(),
            if error { MB_OK | MB_ICONERROR } else { MB_OK | MB_ICONINFORMATION });
    }
}

/// The format boundary, said in the window itself so nobody has to guess.
fn boundary_lines() -> Vec<String> {
    vec![
        t!("Создание: ZIP, 7z, TAR, TAR.GZ. Распаковка: ещё RAR, TAR.BZ2, TAR.XZ, TAR.ZST.",
           "Create: ZIP, 7z, TAR, TAR.GZ. Extract: also RAR, TAR.BZ2, TAR.XZ, TAR.ZST.",
           zh: "可创建：ZIP、7z、TAR、TAR.GZ。可解压：另外还有 RAR、TAR.BZ2、TAR.XZ、TAR.ZST。",
           tw: "可建立：ZIP、7z、TAR、TAR.GZ。可解壓縮：另外還有 RAR、TAR.BZ2、TAR.XZ、TAR.ZST。").to_string(),
        t!("RAR только распаковывается: формат закрытый, создавать его вправе только WinRAR.",
           "RAR is extract-only: the format is proprietary and only WinRAR may create it.",
           zh: "RAR 只能解压：格式是专有的，只有 WinRAR 能创建。",
           tw: "RAR 只能解壓縮：格式是專有的，只有 WinRAR 能建立。").to_string(),
        t!("Архивы с паролем и многотомные архивы эта версия не открывает.",
           "Password archives and split volumes are not opened in this version.",
           zh: "此版本不打开带密码的压缩包和分卷压缩包。",
           tw: "此版本不開啟有密碼的壓縮檔和分卷壓縮檔。").to_string(),
        t!("Сжатие: правый клик по файлу или папке. Открытие: двойной клик по архиву.",
           "Compress from the right-click menu; open an archive by double-clicking it.",
           zh: "压缩：在文件或文件夹上点右键。打开：双击压缩包。",
           tw: "壓縮：在檔案或資料夾上按右鍵。開啟：雙擊壓縮檔。").to_string(),
    ]
}

pub fn run(archive: Option<PathBuf>) -> i32 {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("WinRustRustrar");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_WINDOW + 1) as _,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let title = match &archive {
            Some(path) => format!("RustRAR — {}", path.file_name().unwrap_or_default().to_string_lossy()),
            None => "RustRAR".to_string(),
        };
        let state = Box::into_raw(Box::new(State { archive, list: null_mut(), here: null_mut(), folder: null_mut(), status: null_mut() }));
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide(&title).as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE, CW_USEDEFAULT, CW_USEDEFAULT, 720, 520,
            null_mut(), null_mut(), instance, state.cast());
        if hwnd.is_null() {
            return 1;
        }
        let mut msg: MSG = std::mem::zeroed();
        while winrust_common::msg::next(&mut msg) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        0
    }
}

unsafe fn control(parent: HWND, class: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: usize) -> HWND {
    let hwnd = CreateWindowExW(0, wide(class).as_ptr(), wide(text).as_ptr(),
        WS_CHILD | WS_VISIBLE | style, x, y, w, h, parent, id as _, GetModuleHandleW(null()), null());
    SendMessageW(hwnd, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as WPARAM, 1);
    hwnd
}

unsafe fn fill(state: &State) {
    let lines = match &state.archive {
        None => boundary_lines(),
        Some(archive) => match unpack::list(archive) {
            Ok(entries) => entries.iter()
                .map(|e| if e.is_dir { format!("{}/", e.name.trim_end_matches('/')) } else { format!("{}    ({} B)", e.name, e.size) })
                .collect(),
            Err(e) => vec![e],
        },
    };
    for line in lines {
        SendMessageW(state.list, LB_ADDSTRING, 0, wide(&line).as_ptr() as LPARAM);
    }
    let enabled = state.archive.is_some();
    EnableWindow(state.here, i32::from(enabled));
    EnableWindow(state.folder, i32::from(enabled));
}

unsafe fn extract(state: &State, hwnd: HWND, to_folder: bool) {
    let Some(archive) = state.archive.clone() else { return };
    if BUSY.swap(true, Relaxed) {
        return;
    }
    EnableWindow(state.here, 0);
    EnableWindow(state.folder, 0);
    SetWindowTextW(state.status, wide(t!("Распаковка…", "Extracting…", zh: "正在解压…", tw: "正在解壓縮…")).as_ptr());
    let dir = archive.parent().map_or_else(PathBuf::new, std::path::Path::to_path_buf);
    let out = if to_folder { safe::unused(dir.join(format::stem(&archive))) } else { dir };
    let target = hwnd as isize;
    std::thread::spawn(move || {
        let text = match unpack::extract(&archive, &out) {
            Ok(report) => crate::done_text(&report, &out),
            Err(e) => e,
        };
        BUSY.store(false, Relaxed);
        PostMessageW(target as HWND, WM_DONE, 0, Box::into_raw(Box::new(text)) as LPARAM);
    });
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
    match msg {
        WM_CREATE => {
            let create = &*(lp as *const CREATESTRUCTW);
            let state = create.lpCreateParams as *mut State;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
            let s = &mut *state;
            s.list = control(hwnd, "LISTBOX", "", WS_VSCROLL | LBS_NOINTEGRALHEIGHT as u32, 12, 12, 680, 400, ID_LIST);
            s.here = control(hwnd, "BUTTON", t!("Распаковать сюда", "Extract here", zh: "解压到此处", tw: "解壓縮到此處"), BS_PUSHBUTTON as u32, 12, 424, 180, 32, ID_HERE);
            s.folder = control(hwnd, "BUTTON", t!("Распаковать в папку", "Extract to folder", zh: "解压到文件夹", tw: "解壓縮到資料夾"), BS_PUSHBUTTON as u32, 204, 424, 200, 32, ID_FOLDER);
            s.status = control(hwnd, "STATIC", "", 0, 416, 430, 280, 22, ID_STATUS);
            fill(s);
            0
        }
        WM_COMMAND if !state.is_null() => {
            match wp & 0xffff {
                ID_HERE => extract(&*state, hwnd, false),
                ID_FOLDER => extract(&*state, hwnd, true),
                _ => {}
            }
            0
        }
        WM_DONE if !state.is_null() => {
            let text = Box::from_raw(lp as *mut String);
            SetWindowTextW((*state).status, wide(&text).as_ptr());
            EnableWindow((*state).here, 1);
            EnableWindow((*state).folder, 1);
            0
        }
        WM_DESTROY => {
            if !state.is_null() {
                drop(Box::from_raw(state));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
