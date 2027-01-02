//! The System page: notifications, clipboard, mouse & keyboard, app permissions, gaming,
//! startup apps and Remote Desktop — real registry / SystemParametersInfo writes, with the
//! parts Windows keeps to itself left as labelled entries into Windows Settings.

use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETKEYBOARDDELAY, SPI_GETKEYBOARDSPEED, SPI_GETMOUSE,
    SPI_GETMOUSESPEED, SPI_SETKEYBOARDDELAY, SPI_SETKEYBOARDSPEED, SPI_SETMOUSE, SPI_SETMOUSEBUTTONSWAP,
    SPI_SETMOUSESPEED, SystemParametersInfoW,
};

const PUSH: &str = r"Software\Microsoft\Windows\CurrentVersion\PushNotifications";
const CLIP: &str = r"Software\Microsoft\Clipboard";
const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const MOUSE: &str = r"Control Panel\Mouse";
const KBD: &str = r"Control Panel\Keyboard";
const CONSENT: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";
const GAMEBAR: &str = r"Software\Microsoft\GameBar";
const GAMEDVR: &str = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
const GAMECFG: &str = r"System\GameConfigStore";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const TERMINAL: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server";

fn in_windows() -> String {
    t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中", uk: "у параметрах Windows", es: "en Configuración de Windows", de: "in den Windows-Einstellungen", fr: "dans les paramètres Windows", tr: "Windows Ayarları'nda").into()
}
/// Writes registry numbers + applies them live (SPI + read-back inside
/// `apply`); on any failure the old registry values go back, so the next
/// logon does not silently adopt a change Windows refused live. Err(true)
/// = rolled back, Err(false) = rollback failed too (say so, don't hide it).
fn with_rollback(pairs: &[(&str, &str, u32)], apply: impl FnOnce() -> bool) -> Result<(), bool> {
    let old: Vec<(&str, &str, Option<String>)> = pairs.iter()
        .map(|(k, n, _)| (*k, *n, sys::string(HKEY_CURRENT_USER, k, n))).collect();
    let written = pairs.iter().all(|(k, n, v)| set_num(k, n, *v));
    if written && apply() {
        return Ok(());
    }
    let restored = old.iter().all(|(k, n, v)| match v {
        Some(v) => sys::set_hkcu_string(k, n, v) && sys::string(HKEY_CURRENT_USER, k, n).as_deref() == Some(v.as_str()),
        None => sys::delete_hkcu_value(k, n) && sys::string(HKEY_CURRENT_USER, k, n).is_none(),
    });
    Err(restored)
}

fn failed_rolled(rolled: bool) -> String {
    if rolled {
        t!("Не удалось сохранить настройку: прежнее значение возвращено", "Could not save the setting: the previous value is back", zh: "设置保存失败：已恢复原来的值", tw: "設定儲存失敗：已恢復原來的值").into()
    } else {
        t!("Не удалось сохранить настройку, и вернуть прежнее значение тоже не вышло: проверьте настройку вручную", "Could not save the setting, and restoring the previous value failed too: check it by hand", zh: "设置保存失败，恢复原来的值也没成功：请手动检查这项设置", tw: "設定儲存失敗，恢復原來的值也沒成功：請手動檢查這項設定").into()
    }
}

fn failed() -> String {
    t!("Не удалось сохранить настройку", "Could not save the setting", zh: "设置保存失败", tw: "設定儲存失敗", uk: "Не вдалося зберегти налаштування").into()
}

/// A Control Panel string number ("10"), clamped; `def` when missing or not a number.
fn num(key: &str, name: &str, def: u32, lo: u32, hi: u32) -> u32 {
    sys::string(HKEY_CURRENT_USER, key, name).and_then(|s| s.trim().parse().ok()).unwrap_or(def).clamp(lo, hi)
}
fn set_num(key: &str, name: &str, v: u32) -> bool {
    // written and read back: the registry and the live system parameter must agree
    sys::set_hkcu_string(key, name, &v.to_string()) && num(key, name, u32::MAX, 0, u32::MAX) == v
}
/// A live system parameter as an integer (SPI_GET*), None when Windows refuses to say.
unsafe fn spi_get(action: u32) -> Option<u32> {
    let mut v = 0u32;
    (unsafe { SystemParametersInfoW(action, 0, &mut v as *mut u32 as _, 0) } != 0).then_some(v)
}
unsafe fn spi(action: u32, a: u32, b: *mut core::ffi::c_void) -> bool {
    unsafe { SystemParametersInfoW(action, a, b, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) != 0 }
}

// ids of Op::SysOpt: 0 mouse speed, 1 swap buttons, 2 pointer precision, 3 repeat delay,
// 4 repeat rate, 5..7 camera/microphone/location permission, 8 hidden files, 9 Explorer start,
// 10 Remote Desktop, 11..=26 the remaining permissions, 27 text size, 28 animation effects
// (see system_more.rs), 29..=31 the Storage Sense details (see storage_sense.rs),
// 32 touchpad cursor speed, 33 touchpad sensitivity (see touchpad.rs),
// 34 pause Windows Update (see pause_updates.rs, on the Update page),
// 35 pen writing hand, 36 pen visual effects, 37 pen cursor (see pen.rs),
// 38 sound scheme (see sound_scheme.rs, on the Sound page),
// 39..=41 graphics: windowed-games optimizations, Auto HDR, variable refresh rate
// (see graphics.rs, on the Display page), 42 Developer Mode, 43 sideloading
// (see developer.rs, HKLM through admin_opts), 44 mouse wheel lines per notch
// (-1 = one screen at a time, like Windows Settings), 45 AutoPlay for all
// media and devices (see autoplay.rs, on the Devices page), 46 set time zone
// automatically (datetime.rs, HKLM), 47 horizontal wheel chars (mouse_wheel.rs),
// 48/49 USB notifications (usb.rs, Devices page). Pickers: labels/picker.rs.
pub(crate) fn choices(id: u8) -> (Vec<String>, Option<usize>) {
    match id {
        44 => super::mouse_wheel::choices(),
        47 => super::mouse_wheel::chars_choices(),
        0 => ((1..=20).map(|n| n.to_string()).collect(), Some((num(MOUSE, "MouseSensitivity", 10, 1, 20) - 1) as usize)),
        3 => ((0..=3).map(|n| n.to_string()).collect(), Some(num(KBD, "KeyboardDelay", 1, 0, 3) as usize)),
        4 => ((0..=31).map(|n| n.to_string()).collect(), Some(num(KBD, "KeyboardSpeed", 31, 0, 31) as usize)),
        27 => system_more::text_choices(),
        29..=31 => storage_sense::choices(id),
        32 | 33 => touchpad::choices(id),
        34 => super::pause_updates::choices(),
        35 => super::pen::choices(),
        38 => super::sound_scheme::choices(),
        9 => (
            vec![
                t!("Этот компьютер", "This PC", zh: "此电脑", tw: "本機", uk: "Цей комп'ютер").into(),
                t!("Быстрый доступ", "Quick access", zh: "快速访问", tw: "快速存取", uk: "Швидкий доступ").into(),
            ],
            Some(usize::from(sys::dword(HKEY_CURRENT_USER, ADV, "LaunchTo").unwrap_or(2) != 1)),
        ),
        _ => (vec![], None), // an unknown option offers nothing instead of borrowing another row's list
    }
}

/// Applies picker entry `i`; Some(message) when it could not be saved.
pub(crate) fn apply_choice(id: u8, i: usize) -> Option<String> {
    if id == 34 {
        return super::pause_updates::apply(i); // HKLM: its own UAC prompt and message
    }
    let rolled = match id {
        0 => with_rollback(&[(MOUSE, "MouseSensitivity", i as u32 + 1)], || unsafe { spi(SPI_SETMOUSESPEED, 0, (i + 1) as *mut _) && spi_get(SPI_GETMOUSESPEED) == Some(i as u32 + 1) }),
        3 => with_rollback(&[(KBD, "KeyboardDelay", i as u32)], || unsafe { spi(SPI_SETKEYBOARDDELAY, i as u32, null_mut()) && spi_get(SPI_GETKEYBOARDDELAY) == Some(i as u32) }),
        4 => with_rollback(&[(KBD, "KeyboardSpeed", i as u32)], || unsafe { spi(SPI_SETKEYBOARDSPEED, i as u32, null_mut()) && spi_get(SPI_GETKEYBOARDSPEED) == Some(i as u32) }),
        44 => super::mouse_wheel::apply(i),
        47 => super::mouse_wheel::apply_chars(i),
        _ => Ok(()),
    };
    if matches!(id, 0 | 3 | 4 | 44 | 47) {
        return rolled.err().map(failed_rolled);
    }
    let ok = match id {
        27 => system_more::apply_text(i),
        29..=31 => storage_sense::apply(id, i),
        32 | 33 => touchpad::apply(id, i),
        35 => super::pen::apply_hand(i),
        38 => super::sound_scheme::apply(i),
        9 => { let v = if i == 0 { 1 } else { 2 }; sys::set_hkcu_dword(ADV, "LaunchTo", v) && sys::dword(HKEY_CURRENT_USER, ADV, "LaunchTo") == Some(v) }
        _ => false, // unknown option: write nothing rather than another setting
    };
    (!ok).then(failed)
}

/// A ConsentStore "Value": missing means Allow, the Windows default; only Deny turns it off.
pub(crate) fn consent_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| !v.eq_ignore_ascii_case("Deny"))
}
pub(crate) fn consent(cap: &str) -> Option<bool> {
    Some(consent_on(sys::string(HKEY_CURRENT_USER, &format!(r"{CONSENT}\{cap}"), "Value").as_deref()))
}
pub(crate) fn set_consent(cap: &str, on: bool) -> bool {
    sys::set_hkcu_string(&format!(r"{CONSENT}\{cap}"), "Value", if on { "Allow" } else { "Deny" }) && consent(cap) == Some(on)
}
fn cap(id: u8) -> &'static str {
    ["webcam", "microphone", "location"][(id - 5) as usize]
}

/// A switch row of this page was clicked; Some(message) to show in the bottom bar.
pub(crate) fn toggle(id: u8) -> Option<String> {
    if id == 1 || id == 2 {
        let rolled = if id == 1 {
            let on = num(MOUSE, "SwapMouseButtons", 0, 0, 1) == 0;
            with_rollback(&[(MOUSE, "SwapMouseButtons", u32::from(on))], || {
                (unsafe { spi(SPI_SETMOUSEBUTTONSWAP, u32::from(on), null_mut()) }) && swap_on() == Some(on)
            })
        } else {
            let on = num(MOUSE, "MouseSpeed", 1, 0, 1) == 0;
            let (t1, t2) = if on { (6, 10) } else { (0, 0) };
            with_rollback(
                &[(MOUSE, "MouseSpeed", u32::from(on)), (MOUSE, "MouseThreshold1", t1 as u32), (MOUSE, "MouseThreshold2", t2 as u32)],
                || {
                    let mut p = [t1, t2, i32::from(on)];
                    (unsafe { spi(SPI_SETMOUSE, 0, p.as_mut_ptr() as _) })
                        && { let mut q = [0i32; 3]; (unsafe { SystemParametersInfoW(SPI_GETMOUSE, 0, q.as_mut_ptr() as _, 0) } != 0) && q[2] == i32::from(on) }
                },
            )
        };
        return rolled.err().map(failed_rolled);
    }
    let ok = match id {
        5..=7 => set_consent(cap(id), !consent(cap(id)).unwrap_or(true)),
        11..=26 => system_more::toggle_cap(id),
        28 => system_more::toggle_animation(),
        36 | 37 => super::pen::toggle(id),
        39..=41 => super::graphics::toggle(id),
        42 | 43 => return super::developer::toggle(id),
        45 => return super::autoplay::toggle(),
        46 => return super::datetime::toggle(), 48 | 49 => return super::usb::toggle(id),
        8 => { let v = if hidden_on().unwrap_or(false) { 2 } else { 1 }; sys::set_hkcu_dword(ADV, "Hidden", v) && sys::dword(HKEY_CURRENT_USER, ADV, "Hidden") == Some(v) }
        // HKLM: a click asks for administrator rights by default (one UAC prompt, see admin_opts.rs)
        10 => return super::remote::toggle(remote_on().unwrap_or(false)), // on: preflight + risk confirmation first
        _ => return Some(failed()), // unknown switch: said out loud, nothing written
    };
    (!ok).then(failed)
}

fn swap_on() -> Option<bool> { Some(num(MOUSE, "SwapMouseButtons", 0, 0, 1) == 1) }
fn precision_on() -> Option<bool> { Some(num(MOUSE, "MouseSpeed", 1, 0, 1) == 1) }
fn cam_on() -> Option<bool> { consent("webcam") }
fn mic_on() -> Option<bool> { consent("microphone") }
fn loc_on() -> Option<bool> { consent("location") }
fn hidden_on() -> Option<bool> { Some(sys::dword(HKEY_CURRENT_USER, ADV, "Hidden").unwrap_or(2) == 1) }
fn remote_on() -> Option<bool> { Some(sys::dword(HKEY_LOCAL_MACHINE, TERMINAL, "fDenyTSConnections").unwrap_or(1) == 0) }
fn mouse_text() -> String { num(MOUSE, "MouseSensitivity", 10, 1, 20).to_string() }
fn delay_text() -> String { num(KBD, "KeyboardDelay", 1, 0, 3).to_string() }
fn rate_text() -> String { num(KBD, "KeyboardSpeed", 31, 0, 31).to_string() }
fn launch_text() -> String { choices(9).0[choices(9).1.unwrap_or(1)].clone() }

/// StartupApproved: first byte 2 = enabled, 3 = disabled; no value = enabled.
pub(crate) fn approved_on(flag: Option<&[u8]>) -> bool {
    flag.is_none_or(|b| b.first() != Some(&3))
}
/// Toggles one startup entry by its Cmd key; the message for the bottom bar.
pub(crate) fn toggle_startup(key: &str) -> String {
    let (root, name) = match key.split_once(':') {
        Some(("m", n)) => (HKEY_LOCAL_MACHINE, n),
        Some((_, n)) => (HKEY_CURRENT_USER, n),
        None => return failed(),
    };
    // a Startup-folder entry: its flag lives under StartupApproved\StartupFolder
    let approved = if key.starts_with("f:") { r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder" } else { APPROVED };
    let on = approved_on(sys::binary(root, approved, name).as_deref());
    // a machine (HKLM) entry asks for administrator rights by default (one UAC prompt, see admin_opts.rs)
    let done = if root == HKEY_LOCAL_MACHINE {
        super::admin_opts::startup(name, !on)
    } else {
        let mut flag = [0u8; 12];
        flag[0] = if on { 3 } else { 2 };
        if sys::set_binary(root, approved, name, &flag) && approved_on(sys::binary(root, approved, name).as_deref()) != on { Ok(()) } else { Err(failed()) }
    };
    match done {
        Err(m) => m,
        Ok(()) if on => {
            tf!("«{}» больше не запускается при входе", "\"{}\" will no longer start at sign-in", zh: "“{}”将不再开机启动", tw: "「{}」將不再開機啟動", uk: "«{}» більше не запускатиметься під час входу", name)
        }
        Ok(()) => tf!("«{}» будет запускаться при входе", "\"{}\" will start at sign-in", zh: "“{}”将开机启动", tw: "「{}」將開機啟動", uk: "«{}» запускатиметься під час входу", name),
    }
}

pub(crate) fn rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    let jump = |label: &str, uri: &'static str| Row::Item(label.into(), in_windows(), Cmd::NativeSettings(uri));
    let mut rows = super::optimize::rows();
    rows.extend([
        head(t!("Уведомления и буфер обмена", "Notifications & clipboard", zh: "通知和剪贴板", tw: "通知與剪貼簿", uk: "Сповіщення та буфер обміну")),
        toggle_row(t!("Уведомления приложений", "App notifications", zh: "应用通知", tw: "應用程式通知", uk: "Сповіщення програм"), PUSH, "ToastEnabled", 1, 1),
        toggle_row(t!("Журнал буфера обмена (Win+V)", "Clipboard history (Win+V)", zh: "剪贴板历史记录 (Win+V)", tw: "剪貼簿歷程記錄 (Win+V)", uk: "Журнал буфера обміну (Win+V)"), CLIP, "EnableClipboardHistory", 1, 0),
        jump(t!("Не беспокоить и фокусировка…", "Do not disturb & focus…", zh: "勿扰和专注…", tw: "勿擾與專注…", uk: "Не турбувати та фокус…"), "ms-settings:quietmomentshome"),
        jump(t!("Уведомления по приложениям…", "Notifications per app…", zh: "按应用设置通知…", tw: "依應用程式設定通知…", uk: "Сповіщення за програмами…"), "ms-settings:notifications"),
        head(t!("Мышь и клавиатура", "Mouse & keyboard", zh: "鼠标和键盘", tw: "滑鼠與鍵盤", uk: "Миша та клавіатура")),
        Row::Cycle(t!("Скорость указателя мыши", "Mouse pointer speed", zh: "鼠标指针速度", tw: "滑鼠指標速度", uk: "Швидкість вказівника миші").into(), mouse_text, Op::SysOpt(0)),
        Row::Switch(t!("Основная кнопка — правая", "Right button is primary", zh: "将右键设为主按钮", tw: "將右鍵設為主要按鈕", uk: "Основна кнопка — права").into(), swap_on, Op::SysOpt(1)),
        super::mouse_wheel::row(),
        super::mouse_wheel::chars_row(),
        Row::Switch(t!("Повышенная точность указателя", "Enhance pointer precision", zh: "提高指针精确度", tw: "增強指標精確度", uk: "Підвищена точність вказівника").into(), precision_on, Op::SysOpt(2)),
        Row::Cycle(t!("Задержка перед повтором клавиши (0–3)", "Keyboard repeat delay (0–3)", zh: "键盘重复延迟 (0–3)", tw: "鍵盤重複延遲 (0–3)", uk: "Затримка перед повтором клавіші (0–3)").into(), delay_text, Op::SysOpt(3)),
        Row::Cycle(t!("Скорость повтора клавиши (0–31)", "Keyboard repeat rate (0–31)", zh: "键盘重复速度 (0–31)", tw: "鍵盤重複速度 (0–31)", uk: "Швидкість повтору клавіші (0–31)").into(), rate_text, Op::SysOpt(4)),
    ]);
    rows.push(head(t!("Сенсорная панель", "Touchpad", zh: "触控板", tw: "觸控板", uk: "Сенсорна панель")));
    rows.extend(touchpad::rows());
    rows.extend([
        jump(t!("Жесты тремя и четырьмя пальцами…", "Three- and four-finger gestures…", zh: "三指/四指手势…", tw: "三指/四指手勢…", uk: "Жести трьома й чотирма пальцями…"), "ms-settings:devices-touchpad"),
        head(t!("Перо и Windows Ink", "Pen & Windows Ink", zh: "笔和 Windows Ink", tw: "手寫筆與 Windows Ink", uk: "Перо та Windows Ink")),
    ]);
    rows.extend(super::pen::rows());
    rows.extend([
        jump(t!("Кнопка пера и меню пера…", "Pen button & pen menu…", zh: "笔按钮和笔菜单…", tw: "手寫筆按鈕與手寫筆功能表…", uk: "Кнопка пера та меню пера…"), "ms-settings:pen"),
        head(t!("Разрешения приложений", "App permissions", zh: "应用权限", tw: "應用程式權限", uk: "Дозволи програм")),
        Row::Switch(t!("Камера", "Camera", zh: "相机", tw: "相機", uk: "Камера").into(), cam_on, Op::SysOpt(5)),
        Row::Switch(t!("Микрофон", "Microphone", zh: "麦克风", tw: "麥克風", uk: "Мікрофон").into(), mic_on, Op::SysOpt(6)),
        Row::Switch(t!("Расположение", "Location", zh: "位置", tw: "位置", uk: "Розташування").into(), loc_on, Op::SysOpt(7)),
    ]);
    rows.extend(system_more::privacy_rows());
    rows.extend([
        jump(t!("Разрешения по приложениям…", "Permissions per app…", zh: "按应用查看权限…", tw: "依應用程式查看權限…", uk: "Дозволи за програмами…"), "ms-settings:privacy"),
        head(t!("Игры", "Gaming", zh: "游戏", tw: "遊戲", uk: "Ігри")),
        toggle_row(t!("Игровой режим", "Game Mode", zh: "游戏模式", tw: "遊戲模式", uk: "Ігровий режим"), GAMEBAR, "AllowAutoGameMode", 1, 1),
        toggle_row(t!("Game DVR", "Game DVR", zh: "Game DVR", tw: "Game DVR", uk: "Game DVR"), GAMECFG, "GameDVR_Enabled", 1, 1),
        toggle_row(t!("Запись игр (захват)", "Game recording (capture)", zh: "游戏录制（捕获）", tw: "遊戲錄製（擷取）", uk: "Запис ігор (захоплення)"), GAMEDVR, "AppCaptureEnabled", 1, 1),
    ]);
    rows.extend(system_more::accessibility_rows());
    rows.extend([
        head(t!("Проводник и многозадачность", "Explorer & multitasking", zh: "资源管理器和多任务", tw: "檔案總管與多工", uk: "Провідник і багатозадачність")),
        toggle_row(t!("Макеты привязки окон", "Snap layouts flyout", zh: "贴靠布局浮出菜单", tw: "貼齊版面配置浮出功能表", uk: "Макети прив'язки вікон"), ADV, "EnableSnapAssistFlyout", 1, 1),
        toggle_row(t!("Заполнять место при привязке", "Snap fill", zh: "贴靠时填充空间", tw: "貼齊時填滿空間", uk: "Заповнювати місце під час прив'язки"), ADV, "SnapFill", 1, 1),
        toggle_row(t!("Показывать расширения файлов", "Show file name extensions", zh: "显示文件扩展名", tw: "顯示副檔名", uk: "Показувати розширення файлів"), ADV, "HideFileExt", 0, 1),
        Row::Switch(t!("Показывать скрытые файлы", "Show hidden files", zh: "显示隐藏文件", tw: "顯示隱藏檔案", uk: "Показувати приховані файли").into(), hidden_on, Op::SysOpt(8)),
        Row::Cycle(t!("Проводник открывается в", "File Explorer opens to", zh: "文件资源管理器打开位置", tw: "檔案總管開啟位置", uk: "Провідник відкривається у").into(), launch_text, Op::SysOpt(9)),
        head(t!("Автозагрузка", "Startup apps", zh: "开机启动", tw: "開機啟動", uk: "Автозавантаження")),
    ]);
    rows.extend(super::startup_apps::rows());
    rows.extend([
        head(t!("Удалённый рабочий стол", "Remote Desktop", zh: "远程桌面", tw: "遠端桌面", uk: "Віддалений робочий стіл")),
        Row::Switch(t!("Разрешить удалённый рабочий стол", "Allow Remote Desktop", zh: "允许远程桌面", tw: "允許遠端桌面", uk: "Дозволити віддалений робочий стіл").into(), remote_on, Op::SysOpt(10)),
        jump(t!("Параметры удалённого рабочего стола…", "Remote Desktop settings…", zh: "远程桌面设置…", tw: "遠端桌面設定…", uk: "Параметри віддаленого робочого столу…"), "ms-settings:remotedesktop"),
    ]);
    rows.extend(super::restore_point::rows());
    rows.extend(super::env_vars::rows());
    rows.extend(super::datetime::rows());
    rows.extend(super::developer::rows());
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_approved_flag_means_enabled_unless_three() {
        assert!(approved_on(None));
        assert!(approved_on(Some(&[2, 0, 0])));
        assert!(!approved_on(Some(&[3, 0, 0])));
        assert!(approved_on(Some(&[])));
    }

    #[test]
    fn consent_value_means_allow_unless_deny() {
        assert!(consent_on(None));
        assert!(consent_on(Some("Allow")));
        assert!(!consent_on(Some("Deny")));
        assert!(!consent_on(Some("deny")));
    }

    #[test]
    fn consent_capabilities_are_the_documented_names() {
        assert_eq!((cap(5), cap(6), cap(7)), ("webcam", "microphone", "location"));
    }

    #[test]
    fn unknown_options_offer_and_write_nothing() {
        assert!(choices(200).0.is_empty());
        assert!(apply_choice(200, 0).is_some());
        assert!(toggle(200).is_some());
    }

    #[test]
    fn picker_choices_cover_the_documented_ranges() {
        assert_eq!(choices(0).0.len(), 20);
        assert_eq!(choices(3).0, ["0", "1", "2", "3"]);
        assert_eq!(choices(4).0.len(), 32);
        assert_eq!(choices(9).0.len(), 2);
    }

    #[test]
    fn every_switch_id_has_a_state_reader() {
        for f in [swap_on, precision_on, cam_on, mic_on, loc_on, hidden_on, remote_on] {
            assert!(f().is_some());
        }
    }
}
