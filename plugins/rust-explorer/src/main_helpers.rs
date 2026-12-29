#![allow(unsafe_op_in_unsafe_fn)]
use super::*;

/// Named shell locations arrive as `::{GUID}` or `shell:...`, not file-system paths.
pub(crate) fn namespace_target() -> Option<String> {
    winrust_common::launch::args().skip(1).find_map(|a| {
        let t = a.trim_matches('"').rsplit(',').next().unwrap_or("").to_string(); // `/e,::{...}`
        let l = t.to_lowercase();
        (l.starts_with("::{") || l.starts_with("shell:")).then_some(t)
    })
}

/// `--bin`, or the Recycle Bin's own address (`::{645FF040-...}`, `shell:RecycleBinFolder`) from Start, search or a shortcut.
pub(crate) fn bin_wanted() -> bool {
    winrust_common::launch::args().any(|a| a == "--bin") || namespace_target().is_some_and(|t| { let l = t.to_lowercase(); l.contains("645ff040-5081-101b-9f08-00aa002f954e") || l.ends_with("recyclebinfolder") })
}

pub(crate) fn focus_is_text_input(root: HWND) -> bool {
    unsafe {
        let focus = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus();
        if focus.is_null() || (focus != root && IsChild(root, focus) == 0) { return false; }
        let mut class = [0u16; 64];
        let n = GetClassNameW(focus, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let cls = String::from_utf16_lossy(&class[..n.min(class.len())]).to_ascii_lowercase();
        cls == "edit" || cls.starts_with("richedit") || cls == "scintilla"
    }
}

/// The window over its whole monitor without caption and border; again = back where it was.
pub(crate) unsafe fn toggle_fullscreen(h: HWND) { unsafe {
    thread_local! { static WAS: std::cell::Cell<Option<WINDOWPLACEMENT>> = const { std::cell::Cell::new(None) }; }
    let style = GetWindowLongW(h, GWL_STYLE) as u32;
    if style & WS_OVERLAPPEDWINDOW != 0 {
        let mut place: WINDOWPLACEMENT = std::mem::zeroed();
        place.length = size_of::<WINDOWPLACEMENT>() as u32;
        let mut mi: windows_sys::Win32::Graphics::Gdi::MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of_val(&mi) as u32;
        use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
        if GetWindowPlacement(h, &mut place) == 0 || GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return;
        }
        WAS.set(Some(place));
        SetWindowLongW(h, GWL_STYLE, (style & !WS_OVERLAPPEDWINDOW) as i32);
        let r = mi.rcMonitor;
        SetWindowPos(h, HWND_TOP, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
    } else if let Some(place) = WAS.take() {
        SetWindowLongW(h, GWL_STYLE, (style | WS_OVERLAPPEDWINDOW) as i32);
        SetWindowPlacement(h, &place);
        SetWindowPos(h, ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
    }
}}

/// The mouse wheel over the folder area (items, empty space and margins). With Ctrl: bigger or smaller, as in Explorer.
/// Without it: empty space in the list reports itself transparent, so there and in the left margin Windows gives the wheel
/// to the window behind the list, which passes it on (#1779). True when the message is done with.
pub(crate) unsafe fn folder_wheel(msg: &MSG) -> bool { unsafe {
    let list = ST.with_borrow(|st| st.list);
    if msg.wParam & 0x0008 != 0 { // 8 = MK_CONTROL
        if msg.hwnd != list && !ui::over_list_area(list, msg.lParam) { return false; }
        zoom(GetAncestor(msg.hwnd, GA_ROOT), (msg.wParam >> 16) as u16 as i16 as i32);
    } else {
        if desk() || msg.hwnd != GetParent(list) || !ui::over_list_area(list, msg.lParam) { return false; }
        SendMessageW(list, WM_MOUSEWHEEL, msg.wParam, msg.lParam);
    }
    true
}}

/// A namespace address that is really a folder on disk (`shell:Downloads`, the Downloads GUID, ...):
/// opening it ourselves keeps Explorer's window from rebounding for an ordinary folder.
pub(crate) fn namespace_folder(t: &str) -> Option<PathBuf> {
    let l = t.to_lowercase();
    let name = l.strip_prefix("shell:").unwrap_or(&l).trim_matches(|c| c == '{' || c == '}');
    let home = PathBuf::from(env::var_os("USERPROFILE")?);
    let roaming = env::var_os("APPDATA").map(PathBuf::from);
    let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let dir = match name {
        "downloads" | "374de290-123f-4565-9164-39c4925e467b" => home.join("Downloads"),
        "desktop" | "b4bfcc3a-db2c-424c-b029-7fe99a87c641" => home.join("Desktop"),
        "personal" | "documents" | "my documents" | "fdd39ad0-238f-46af-adb4-6c85480369c6" => home.join("Documents"),
        "my pictures" | "pictures" | "33e28130-4e1e-4676-835a-98395c3bc3bb" => home.join("Pictures"),
        "my music" | "music" | "4bd8d571-6d19-48d3-be97-422220080e43" => home.join("Music"),
        "my video" | "videos" | "18989b1d-99b5-455b-841c-ab7c74e4ddfc" => home.join("Videos"),
        "profile" | "userprofile" | "home" => home.clone(),
        "appdata" => roaming.clone()?,
        "local appdata" | "localappdata" => local?,
        "startup" => roaming?.join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
        "sendto" => roaming?.join(r"Microsoft\Windows\SendTo"),
        "recent" => roaming?.join(r"Microsoft\Windows\Recent"),
        "favorites" => home.join("Favorites"),
        "links" => home.join("Links"),
        "savedgames" | "saved games" => home.join("Saved Games"),
        "searches" => home.join("Searches"),
        "contacts" => home.join("Contacts"),
        _ => return None,
    };
    dir.is_dir().then_some(dir)
}

/// Hand a namespace address on: a real folder opens in our own window; only a true namespace
/// (Control Panel, Fonts, Printers, AppsFolder...) goes to Explorer's "explore" verb, once (hop mark).
pub(crate) fn namespace_hop(t: &str) {
    if let Some(dir) = namespace_folder(t) {
        if let Ok(exe) = env::current_exe() {
            let _ = std::process::Command::new(exe).arg(dir).spawn();
        }
        return;
    }
    if env::var_os("RX_NS_HOP").is_some() { return; }
    let addr = if t.starts_with("::") { format!("shell:{t}") } else { t.to_string() };
    unsafe { env::set_var("RX_NS_HOP", "1") }; // inherited by whatever the shell starts from here
    let (f, v) = (w(&addr), w("explore"));
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = 0x0000_0100 | 0x0000_0400; // SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI
    sei.lpVerb = v.as_ptr();
    sei.lpFile = f.as_ptr();
    sei.nShow = SW_SHOWNORMAL;
    unsafe { ShellExecuteExW(&mut sei) };
}
