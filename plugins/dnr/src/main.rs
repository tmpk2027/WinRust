//! dnr.exe — the installable DNR dual-panel plugin's entry point.
//! The panels themselves live in rust-explorer (left panel = its full file list); this
//! component's presence is what enables them. Installing the plugin puts this exe and a
//! Start shortcut in place; removing it takes the dual panels away again.
//! Usage: dnr [left-folder] [right-folder]
#![windows_subsystem = "windows"]
use std::path::PathBuf;
use winrust_common::t;

fn explorer_exe() -> Option<PathBuf> {
    [
        r"rust-explorer\rust-explorer.exe",
        r"winrust-files\rs-files.exe",
    ]
    .iter()
    .map(|rel| winrust_common::install::component_path(rel))
    .find(|p| p.is_file())
}

fn main() {
    let args: Vec<String> = winrust_common::launch::args().skip(1).collect();
    let Some(exe) = explorer_exe() else {
        let text = t!(
            "Сначала установите плагин файлового менеджера (rust-explorer) в WinRust: DNR работает внутри него.",
            "Install the WinRust file manager plugin (rust-explorer) first: DNR runs inside it.",
            zh: "先在 WinRust 里安装文件管理器插件（rust-explorer）：DNR 双栏在它里面运行。",
            tw: "先在 WinRust 裡安裝檔案管理員外掛（rust-explorer）：DNR 雙欄在它裡面執行。"
        );
        unsafe {
            let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                std::ptr::null_mut(),
                wide(text).as_ptr(),
                wide("WinRust DNR").as_ptr(),
                windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING,
            );
        }
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--new-window").arg("--dnr");
    if let Some(left) = args.first() {
        cmd.arg(left);
    }
    if let Some(right) = args.get(1) {
        cmd.arg(format!("--dnr-right={right}"));
    }
    let _ = cmd.spawn();
}
