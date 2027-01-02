//! Waiting an uninstall out: the verdict is the registry key gone, not
//! the uninstaller merely started (see `apps::uninstall` for launching).

use super::apps::uninstall;
use crate::sys::wide;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_SUCCESS},
    System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
};

/// Whether the program's Uninstall registry key (`HKLM\...\Uninstall\<sub>`)
/// is still there — the proof an uninstall really happened.
pub fn key_still_there(reg: &str) -> bool {
    use windows_sys::Win32::System::Registry::{KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW};
    let Some((root, path)) = reg.split_once('\\') else { return false };
    let root = if root == "HKCU" { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE };
    let mut h = null_mut();
    let ok = unsafe { RegOpenKeyExW(root, wide(path).as_ptr(), 0, KEY_QUERY_VALUE, &mut h) } == ERROR_SUCCESS;
    if ok {
        unsafe { RegCloseKey(h) };
    }
    ok
}

/// How a waited uninstall ended, from (process exited, key gone).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Uninstalled {
    Gone,       // key disappeared: really uninstalled
    StillThere, // uninstaller ended but the key remains (cancelled / handed off)
    Running,    // still running after the wait: no verdict yet
}
pub fn verdict(exited: bool, key_gone: bool) -> Uninstalled {
    if key_gone {
        Uninstalled::Gone
    } else if exited {
        Uninstalled::StillThere
    } else {
        Uninstalled::Running
    }
}

/// Starts the uninstaller, waits for it (up to ~10 min), then gives a
/// handed-off child up to a minute to remove the registry key, and reports
/// the verdict through `note` — "uninstalling…" used to be the last word.
pub fn uninstall_waited(cmd: String, reg: String, label: String, note: fn(String)) {
    std::thread::spawn(move || {
        let handle = match uninstall(&cmd) {
            Ok(h) => h,
            Err(1223) => {
                note(tf!("已取消管理员确认，“{}”没有卸载", "Administrator prompt cancelled, \"{}\" was not uninstalled", zh: "已取消管理员确认，“{}”没有卸载", tw: "已取消系統管理員確認，「{}」沒有解除安裝", label));
                return;
            }
            Err(code) => {
                note(tf!("Не удалось запустить удаление «{}» (ошибка {})", "Could not start uninstalling \"{}\" (error {})", zh: "无法开始卸载“{}” （错误 {}）", tw: "無法開始解除安裝「{}」（錯誤 {}）", label, code));
                return;
            }
        };
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::WaitForSingleObject;
        let mut exited = handle == 0;
        // poll: the key can vanish while a stub uninstaller still runs
        for _ in 0..600 {
            if !key_still_there(&reg) {
                break;
            }
            if handle != 0 && unsafe { WaitForSingleObject(handle as _, 1000) } == WAIT_OBJECT_0 {
                exited = true;
                break;
            }
            if handle == 0 {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        }
        if exited {
            // a child process may still be finishing the removal
            for _ in 0..60 {
                if !key_still_there(&reg) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        }
        if handle != 0 {
            unsafe { CloseHandle(handle as _) };
        }
        note(match verdict(exited, !key_still_there(&reg)) {
            Uninstalled::Gone => tf!("«{}» удалено", "\"{}\" uninstalled", zh: "“{}”已卸载", tw: "「{}」已解除安裝", label),
            Uninstalled::StillThere => tf!("Удаление «{}» завершилось, но программа всё ещё в списке: возможно, удаление отменили или оно идёт в фоне", "Uninstalling \"{}\" ended but it is still listed: it may have been cancelled or continues in the background", zh: "“{}”的卸载程序已结束，但它还在列表里：可能已取消，或还在后台继续", tw: "「{}」的解除安裝程式已結束，但它還在清單裡：可能已取消，或還在背景繼續", label),
            Uninstalled::Running => tf!("«{}» всё ещё удаляется: проверьте список позже", "\"{}\" is still uninstalling: check the list later", zh: "“{}”还在卸载中：稍后查看列表确认", tw: "「{}」還在解除安裝中：稍後查看清單確認", label),
        });
    });
}

#[cfg(test)]
mod verdict_tests {
    use super::{Uninstalled, verdict};

    #[test]
    fn an_uninstall_counts_only_when_the_key_is_gone() {
        assert_eq!(verdict(true, true), Uninstalled::Gone);
        assert_eq!(verdict(false, true), Uninstalled::Gone, "key gone while a stub still runs");
        assert_eq!(verdict(true, false), Uninstalled::StillThere, "ended but listed: not uninstalled");
        assert_eq!(verdict(false, false), Uninstalled::Running);
    }
}
