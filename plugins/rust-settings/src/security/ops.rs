//! Security operations: CLI encoding, elevation, firewall/SmartScreen writes, and op dispatch.

use super::status::fw_state;
use super::verdict::{WriteVerdict, exclusion_present, restore_level, valid_smartscreen_level, write_verdict};
use super::wmi::{
    wmi_mp_bool, wmi_mp_exclusion, wmi_mp_exclusions, wmi_mp_u8, wmi_set_mp_bool, wmi_set_mp_u8,
};
use super::*;

pub(super) fn mp_bool_prop(key: &str) -> Option<&'static str> {
    match key {
        "realtime" => Some("DisableRealtimeMonitoring"),
        "behavior" => Some("DisableBehaviorMonitoring"),
        "ioav" => Some("DisableIOAVProtection"),
        "script" => Some("DisableScriptScanning"),
        _ => None,
    }
}

pub(super) fn mp_bool_key(prop: &str) -> Option<&'static str> {
    match prop {
        "DisableRealtimeMonitoring" => Some("realtime"),
        "DisableBehaviorMonitoring" => Some("behavior"),
        "DisableIOAVProtection" => Some("ioav"),
        "DisableScriptScanning" => Some("script"),
        _ => None,
    }
}

pub(super) fn mp_u8_spec(key: &str) -> Option<(&'static str, u8)> {
    match key {
        "pua" => Some(("PUAProtection", 2)),
        "cfa" => Some(("EnableControlledFolderAccess", 2)),
        "maps" => Some(("MAPSReporting", 2)),
        "samples" => Some(("SubmitSamplesConsent", 3)),
        _ => None,
    }
}

pub(super) fn mp_u8_key(prop: &str) -> Option<&'static str> {
    match prop {
        "PUAProtection" => Some("pua"),
        "EnableControlledFolderAccess" => Some("cfa"),
        "MAPSReporting" => Some("maps"),
        "SubmitSamplesConsent" => Some("samples"),
        _ => None,
    }
}

pub(super) fn valid_exclusion(p: &str) -> bool {
    let t = p.trim();
    !t.is_empty() && t.len() <= 512 && !t.chars().any(|c| c.is_control())
}

pub(super) fn parse_op(args: &[String]) -> Option<SecOp> {
    let bit = |s: &str| match s { "0" => Some(false), "1" => Some(true), _ => None };
    match args {
        [cmd, prof, val] if cmd == "fw" => {
            let profile: u8 = prof.parse().ok().filter(|p| matches!(p, 1 | 2 | 4))?;
            Some(SecOp::Firewall { profile, on: bit(val)? })
        }
        [cmd, val] if cmd == "smartscreen" => Some(SecOp::SmartScreen(bit(val)?)),
        [cmd, val] if cmd == "hvci" => Some(SecOp::MemoryIntegrity(bit(val)?)),
        [cmd, key, val] if cmd == "mp-bool" => Some(SecOp::MpBool { prop: mp_bool_prop(key)?, value: bit(val)? }),
        [cmd, key, val] if cmd == "mp-u8" => {
            let (prop, max) = mp_u8_spec(key)?;
            let value: u8 = val.parse().ok().filter(|&v| v <= max)?;
            Some(SecOp::MpU8 { prop, value })
        }
        [cmd, path] if cmd == "excl-add" && valid_exclusion(path) => Some(SecOp::AddExclusion(path.trim().to_string())),
        [cmd, path] if cmd == "excl-rm" && valid_exclusion(path) => Some(SecOp::RemoveExclusion(path.trim().to_string())),
        _ => None,
    }
}

pub(super) fn encode_op(op: &SecOp) -> Vec<String> {
    let b = |x: bool| if x { "1" } else { "0" }.to_string();
    match op {
        SecOp::Firewall { profile, on } => vec!["--sec".into(), "fw".into(), profile.to_string(), b(*on)],
        SecOp::SmartScreen(on) => vec!["--sec".into(), "smartscreen".into(), b(*on)],
        SecOp::MemoryIntegrity(on) => vec!["--sec".into(), "hvci".into(), b(*on)],
        SecOp::MpBool { prop, value } => vec!["--sec".into(), "mp-bool".into(), mp_bool_key(prop).unwrap_or("").into(), b(*value)],
        SecOp::MpU8 { prop, value } => vec!["--sec".into(), "mp-u8".into(), mp_u8_key(prop).unwrap_or("").into(), value.to_string()],
        SecOp::AddExclusion(p) => vec!["--sec".into(), "excl-add".into(), p.clone()],
        SecOp::RemoveExclusion(p) => vec!["--sec".into(), "excl-rm".into(), p.clone()],
    }
}

/// Quotes one argument for Windows `CommandLineToArgvW` (escapes backslashes before quotes and before the closing quote).
pub(super) fn quote_win_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| matches!(c, ' ' | '\t' | '"' | '\n' | '\r')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut bs = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => bs += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', bs * 2 + 1));
                out.push('"');
                bs = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', bs));
                out.push(ch);
                bs = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', bs * 2));
    out.push('"');
    out
}

pub(super) fn is_defender_uri(uri: &str) -> bool {
    uri.starts_with("windowsdefender://")
}

/// True when `Win32_DeviceGuard.SecurityServicesRunning` includes service code `2` (HVCI / Memory integrity).
pub(super) fn is_hvci_running_services(services: &[i32]) -> bool {
    services.contains(&2)
}

/// True when the configured Memory integrity registry state differs from the currently running boot state.
pub(super) fn hvci_needs_restart(reg_on: Option<bool>, running_on: Option<bool>) -> bool {
    matches!((reg_on, running_on), (Some(r), Some(run)) if r != run)
}

/// Entry point for elevated helper calls: `rust-settings.exe --sec ...`.
/// Returns process exit code: 0 ok, 1 refused/failed, 2 invalid arguments.
pub(crate) fn run_cli(args: &[String]) -> i32 {
    let Some(op) = parse_op(args) else { return 2 };
    apply_op(&op).exit_code()
}

/// True when this process runs with an elevated administrator token.
pub(super) fn is_admin() -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut tok: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return false;
        }
        let (mut elev, mut len) = (TOKEN_ELEVATION { TokenIsElevated: 0 }, 0u32);
        let ok = GetTokenInformation(tok, TokenElevation, &mut elev as *mut _ as *mut c_void, size_of::<TOKEN_ELEVATION>() as u32, &mut len) != 0;
        CloseHandle(tok);
        ok && elev.TokenIsElevated != 0
    }
}

/// Sets a Windows Firewall profile through the documented `INetFwPolicy2` COM interface.
pub(super) fn set_firewall_profile(profile: u8, on: bool) -> bool {
    use windows::{
        Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        core::{GUID, Interface},
    };
    // CLSID_NetFwPolicy2 and IID_INetFwPolicy2 from Windows SDK netfw.h (frozen since Vista).
    const CLSID_NET_FW_POLICY2: GUID = GUID::from_u128(0xE2B3_C97F_6AE1_41AC_817A_F6F9_2166_D7DD);
    const IID_INET_FW_POLICY2: GUID = GUID::from_u128(0x9832_5047_C671_4174_8D81_DEFC_D3F0_3186);
    if !matches!(profile, 1 | 2 | 4) {
        return false;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let raw: *mut c_void = match CoCreateInstance::<_, windows::core::IUnknown>(&CLSID_NET_FW_POLICY2, None, CLSCTX_INPROC_SERVER) {
            Ok(unk) => {
                let mut ppv: *mut c_void = std::ptr::null_mut();
                if unk.query(&IID_INET_FW_POLICY2, &mut ppv).is_err() || ppv.is_null() {
                    return false;
                }
                ppv
            }
            Err(_) => return false,
        };
        // Vtable: [0..2] IUnknown, [3..6] IDispatch, [7] get_CurrentProfileTypes, [8] get_FirewallEnabled, [9] put_FirewallEnabled.
        let vtbl = *(raw as *const *const *const c_void);
        let put_enabled: unsafe extern "system" fn(*mut c_void, i32, i16) -> i32 = std::mem::transmute(*vtbl.add(9));
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
        let hr = put_enabled(raw, profile as i32, if on { -1 } else { 0 });
        release(raw);
        hr >= 0
    }
}


/// Turning it back on restores the level it had: "RequireAdmin" or "Block" are stricter than "Warn".
/// Turning it off first saves that level and reads the save back; when the
/// save cannot be verified nothing is changed and `SaveFailed` says so,
/// instead of silently restoring the weaker default later. The write
/// itself counts only when `SmartScreenEnabled` reads back as written.
pub(super) fn set_smartscreen(on: bool) -> WriteVerdict {
    const SAVED: &str = r"SOFTWARE\WinRust\rust-settings";
    if on {
        let level = restore_level(sys::string(HKEY_LOCAL_MACHINE, SAVED, "SmartScreenBefore").as_deref());
        let wrote = sys::set_hklm_string(EXPLORER_KEY, "SmartScreenEnabled", level);
        return write_verdict(wrote, &level, sys::string(HKEY_LOCAL_MACHINE, EXPLORER_KEY, "SmartScreenEnabled").as_deref());
    }
    let now = sys::string(HKEY_LOCAL_MACHINE, EXPLORER_KEY, "SmartScreenEnabled");
    let old = match now.as_deref() {
        None => "Warn", // the Windows default, worth restoring as itself
        Some("Off") => {
            // Already off: keep the level saved earlier, change nothing.
            return write_verdict(true, &"Off", now.as_deref());
        }
        Some(level) if valid_smartscreen_level(level) => level,
        Some(_) => return WriteVerdict::SaveFailed, // an unknown level cannot be saved for restore
    };
    let saved = sys::set_hklm_string(SAVED, "SmartScreenBefore", old);
    if write_verdict(saved, &old, sys::string(HKEY_LOCAL_MACHINE, SAVED, "SmartScreenBefore").as_deref()) != WriteVerdict::Applied {
        return WriteVerdict::SaveFailed;
    }
    let wrote = sys::set_hklm_string(EXPLORER_KEY, "SmartScreenEnabled", "Off");
    write_verdict(wrote, &"Off", sys::string(HKEY_LOCAL_MACHINE, EXPLORER_KEY, "SmartScreenEnabled").as_deref())
}

/// Applies one security write and reads it back before believing it:
/// Tamper Protection and policy happily report success and then put the
/// old value back, so only an exact read-back is `Applied`.
pub(super) fn apply_op(op: &SecOp) -> WriteVerdict {
    match op {
        SecOp::Firewall { profile, on } => {
            let subkey = match profile { 1 => "DomainProfile", 2 => "StandardProfile", _ => "PublicProfile" };
            write_verdict(set_firewall_profile(*profile, *on), on, fw_state(subkey))
        }
        SecOp::SmartScreen(on) => set_smartscreen(*on),
        SecOp::MemoryIntegrity(on) => {
            let want = u32::from(*on);
            write_verdict(sys::set_hklm_dword(HVCI_KEY, "Enabled", want), &want, sys::dword(HKEY_LOCAL_MACHINE, HVCI_KEY, "Enabled"))
        }
        SecOp::MpBool { prop, value } => write_verdict(wmi_set_mp_bool(prop, *value), value, wmi_mp_bool(prop)),
        SecOp::MpU8 { prop, value } => write_verdict(wmi_set_mp_u8(prop, *value), value, wmi_mp_u8(prop)),
        SecOp::AddExclusion(path) => {
            let wrote = wmi_mp_exclusion(true, path);
            write_verdict(wrote, &true, wmi_mp_exclusions().map(|list| exclusion_present(&list, path)))
        }
        SecOp::RemoveExclusion(path) => {
            let wrote = wmi_mp_exclusion(false, path);
            write_verdict(wrote, &false, wmi_mp_exclusions().map(|list| exclusion_present(&list, path)))
        }
    }
}

pub(super) fn dispatch_op(op: SecOp, ok_msg: String, blocked_msg: String) {
    std::thread::spawn(move || {
        let code = if is_admin() {
            Some(apply_op(&op).exit_code())
        } else {
            run_elevated(&op)
        };
        forget();
        match code {
            Some(0) => note(ok_msg),
            Some(3) => note(t!("Не выключено: не удалось сохранить прежний уровень SmartScreen, ничего не изменено", "Not turned off: the previous SmartScreen level could not be saved, nothing was changed", zh: "未关闭：无法保存 SmartScreen 原来的级别，没有做任何更改", tw: "未關閉：無法儲存 SmartScreen 原來的等級，沒有做任何變更", uk: "Не вимкнено: не вдалося зберегти попередній рівень SmartScreen, нічого не змінено").into()),
            Some(4) => note(t!("Не применено: записано, но при проверке значение вернулось — сработала защита от подделки или политика", "Not applied: written, but the value read back had been put back by Tamper Protection or policy", zh: "未应用：已写入，但回读时值被篡改防护或策略改回去了", tw: "未套用：已寫入，但回讀時值被竄改防護或原則改回去了", uk: "Не застосовано: записано, але при перевірці значення повернулося — спрацював захист від підробки або політика").into()),
            Some(5) => note(t!("Не запущено: Windows отказала в запуске помощника, ничего не изменено", "Never started: Windows refused to launch the helper, nothing was changed", zh: "没启动起来：Windows 拒绝启动辅助程序，没有做任何更改", tw: "沒啟動起來：Windows 拒絕啟動輔助程式，沒有做任何變更", uk: "Не запустилося: Windows відмовила в запуску помічника, нічого не змінено").into()),
            Some(6) => note(t!("Помощник не завершился за 2 минуты и может ещё работать в фоне: результат неизвестен, проверьте состояние позже", "The helper did not finish within 2 minutes and may still be running in the background: the result is unknown, check the state later", zh: "辅助程序 2 分钟还没结束，可能还在后台运行：结果不确定，稍后查看状态", tw: "輔助程式 2 分鐘還沒結束，可能還在背景執行：結果不確定，稍後查看狀態", uk: "Помічник не завершився за 2 хвилини і може ще працювати у фоні: результат невідомий, перевірте стан пізніше").into()),
            Some(7) => note(t!("Не запущено: не удалось определить путь программы, ничего не изменено", "Never started: the program's own path could not be found, nothing was changed", zh: "没启动起来：找不到程序自身的路径，没有做任何更改", tw: "沒啟動起來：找不到程式自身的路徑，沒有做任何變更", uk: "Не запустилося: не вдалося визначити шлях програми, нічого не змінено").into()),
            Some(_) => note(blocked_msg),
            None => note(t!("Отменено", "Cancelled", ja: "キャンセルされました", pt: "Cancelado", zh: "已取消", es: "Cancelado", de: "Abgebrochen", fr: "Annulé", tr: "İptal edildi", tw: "已取消", ko: "취소됨", uk: "Скасовано").into()),
        }
    });
}

/// Runs `rust-settings.exe --sec ...` elevated via UAC. None only if the
/// user cancelled; else the exit code, 5 launch refused, 6 timeout, 7 our
/// own exe path not found — none of those is a cancellation.
pub(super) fn run_elevated(op: &SecOp) -> Option<i32> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
    };
    let Some(me) = std::env::current_exe().ok() else { return Some(7) };
    let args = encode_op(op).into_iter().map(|a| quote_win_arg(&a)).collect::<Vec<_>>().join(" ");
    let (verb, exe, params) = (wide("runas"), wide(&me.to_string_lossy()), wide(&args));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    (info.lpVerb, info.lpFile, info.lpParameters) = (verb.as_ptr(), exe.as_ptr(), params.as_ptr());
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return (GetLastError() != ERROR_CANCELLED).then_some(5);
        }
        if info.hProcess.is_null() {
            return Some(5);
        }
        let waited = WaitForSingleObject(info.hProcess, 120_000);
        let mut code = 1u32;
        let read = waited == WAIT_OBJECT_0 && GetExitCodeProcess(info.hProcess, &mut code) != 0;
        CloseHandle(info.hProcess);
        Some(if read { code as i32 } else if waited != WAIT_OBJECT_0 { 6 } else { 1 })
    }
}

