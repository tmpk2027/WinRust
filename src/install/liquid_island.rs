//! liquid-island: the optional LiquidNotch form component for topbar's island.
use crate::*;

/// LiquidNotch Island (optional, never part of "install everything"): the island's form
/// component for topbar — Essential/Complete presets, resting-capsule and expanded-panel
/// sizes, follow-the-pointer / chosen display. The island code lives in topbar.exe; this
/// component is its marker, and topbar keeps the form settings dormant without it, so the
/// island every user already has is unchanged until this is installed on request.
/// Uninstalling removes the marker (the form choices stay on disk, dormant, and return if
/// the component is installed again); the basic island and its switches are untouched.
pub(crate) fn li_install() -> Result<(), String> {
    fs::create_dir_all(li_dir()).map_err(|e| format!("{}: {e}", li_dir().display()))?;
    let marker = li_dir().join("liquid-island.txt");
    fs::write(&marker, "1\n").map_err(|e| format!("{}: {e}", marker.display()))?;
    if !any_component_file(r"topbar\topbar.exe") {
        soft("liquid-island", Err(t!("topbar ещё не установлен: компонент встанет, но остров появится только вместе с topbar", "topbar is not installed yet: the component is in, but the island comes with topbar", zh: "还没装 topbar：组件已装好，但灵动岛要等装了 topbar 才有", tw: "還沒裝 topbar：元件已裝好，但動態島要等裝了 topbar 才有").to_string()));
    }
    li_notify_topbar();
    Ok(())
}

pub(crate) fn li_uninstall() -> Result<(), String> {
    let dir = li_dir();
    if dir.is_dir() {
        fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        if dir.exists() {
            let dir = dir.display().to_string();
            return Err(tf!("папка {dir} не удалена: компонент LiquidNotch Island всё ещё установлен", "the folder {dir} was not deleted: the LiquidNotch Island component is still installed", zh: "文件夹 {dir} 没删掉：LiquidNotch Island 组件还在", tw: "資料夾 {dir} 沒刪掉：LiquidNotch Island 元件還在"));
        }
    }
    li_notify_topbar();
    Ok(())
}

/// A running topbar re-reads its options (and the component marker) at once, instead of
/// waiting for its next start. No topbar running is fine: it reads the marker on start.
fn li_notify_topbar() {
    unsafe {
        let bar = FindWindowW(i18n::utf16::wide("topbar").as_ptr(), i18n::utf16::wide("topbar").as_ptr());
        if !bar.is_null() {
            let msg = RegisterWindowMessageW(i18n::utf16::wide("WinRustReloadBarOpts").as_ptr());
            if msg != 0 {
                PostMessageW(bar, msg, 0, 0);
            }
        }
    }
}

