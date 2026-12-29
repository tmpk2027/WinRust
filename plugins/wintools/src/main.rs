#![windows_subsystem = "windows"]
// wintools <notepad|calc|regedit|events|devices|disks|player|notify|ocr|translate|flow> [args]
// Small replacements of the Windows accessories, one exe. Nothing of Windows is replaced or hooked.
mod anim;
mod calc;
mod devices;
mod draw;
mod disks;
mod events;
mod flow;
mod gui;
mod look_order;
mod notepad;
mod notify;
mod ocr;
mod player;
mod redirect;
mod regedit;
mod regperm;
mod regsearch;
mod richedit;
mod theme;
mod translate;

/// Order = icon resource ids 1.. in app.rc.
const TOOLS: [&str; 8] = ["notepad", "calc", "regedit", "events", "devices", "disks", "player", "notify"];

fn main() {
    let mut args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    // per-user App Paths alias (notepad.exe hardlink to this exe): the alias name is the program to stand in for
    if let Some(stem) = std::env::current_exe().ok().and_then(|e| e.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        && winrust_common::assoc::WT_REPLACES.iter().any(|r| r.strip_suffix(".exe") == Some(stem.as_str())) {
        args.insert(0, format!("{stem}.exe").into());
    }
    let mut args = args.into_iter();
    let tool = args.next().and_then(|a| a.into_string().ok()).unwrap_or_default();
    let rest: Vec<std::ffi::OsString> = args.collect();
    let mut file = rest.first().map(std::path::PathBuf::from);
    // started by Windows in place of one of its own programs (IFEO): the first argument is that program
    let tool = if let Some(program) = redirect::program(&tool) {
        let args: Vec<String> = rest.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        match redirect::route(&program, &args) {
            redirect::To::Tool(t, f) => {
                file = f.map(Into::into);
                t.to_string()
            }
            redirect::To::Windows => return redirect::pass_through(&tool, &args),
            redirect::To::Exit => return,
        }
    } else {
        tool
    };
    if let Some(i) = TOOLS.iter().position(|&t| t == tool) {
        gui::ICON.store(i + 1, std::sync::atomic::Ordering::Relaxed);
    } else if matches!(tool.as_str(), "ocr" | "translate" | "flow") {
        gui::ICON.store(0, std::sync::atomic::Ordering::Relaxed); // not in TOOLS/app.rc: default icon, no borrowed identity
    }
    if TOOLS.contains(&tool.as_str()) || matches!(tool.as_str(), "ocr" | "translate" | "flow") {
        // separate taskbar buttons, each with its own icon
        unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(gui::w(&format!("WinRust.{tool}")).as_ptr()) };
    }
    match tool.as_str() {
        "notepad" => notepad::run(file),
        "calc" => calc::run(),
        "regedit" => regedit::run(),
        "events" => events::run(),
        "devices" => devices::run(),
        "disks" => disks::run(),
        "player" => player::run(file),
        "notify" => notify::run(&rest.iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>()),
        // ocr/translate/flow have no icon of their own in app.rc (ids 1..8 are the tools above): default icon
        "ocr" => ocr::run(file),
        "translate" => translate::run(rest.iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")),
        "flow" => flow::run(),
        _ => gui::info(std::ptr::null_mut(), winrust_common::t!("wintools notepad | calc | regedit | events | devices | disks | player | notify <title> <text> | ocr [image] | translate [text] | flow", "wintools notepad | calc | regedit | events | devices | disks | player | notify <title> <text> | ocr [image] | translate [text] | flow", zh: "用法：wintools notepad | calc | regedit | events | devices | disks | player | notify <标题> <内容> | ocr [图片] | translate [文本] | flow", tw: "用法：wintools notepad | calc | regedit | events | devices | disks | player | notify <標題> <內容> | ocr [圖片] | translate [文字] | flow", uk: "wintools notepad | calc | regedit | events | devices | disks | player | notify <заголовок> <текст> | ocr [зображення] | translate [текст] | flow", es: "wintools notepad | calc | regedit | events | devices | disks | player | notify <título> <texto> | ocr [imagen] | translate [texto] | flow")),
    }
}
