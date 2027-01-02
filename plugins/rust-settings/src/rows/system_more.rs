//! More of the System page (batch 2): the remaining app-permission switches (the same
//! ConsentStore mechanism as camera/microphone/location) and the Accessibility text size
//! and animation-effects controls. Real registry / SystemParametersInfo writes; a write
//! that Windows refuses is reported by the caller, never shown as saved.

use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    SPI_GETCLIENTAREAANIMATION, SPI_SETCLIENTAREAANIMATION, SendMessageTimeoutW,
    SystemParametersInfoW, WM_SETTINGCHANGE,
};

const ACCESSIBILITY: &str = r"Software\Microsoft\Accessibility";
const WINDOW_METRICS: &str = r"Control Panel\Desktop\WindowMetrics";
const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

// Op::SysOpt ids: 11..=26 are these ConsentStore capabilities, in this order;
// 27 is the text-size picker, 28 the animation-effects switch.
pub(crate) const FIRST_CAP: u8 = 11;
pub(crate) const TEXT_ID: u8 = 27;
pub(crate) const ANIM_ID: u8 = 28;
const CAPS: [&str; 16] = [
    "contacts", "appointments", "email", "userDataTasks", "chat", "phoneCallHistory",
    "radios", "appDiagnostics", "userAccountInformation", "documentsLibrary",
    "picturesLibrary", "videosLibrary", "downloadsFolder", "broadFileSystemAccess",
    "bluetoothSync", "userNotificationListener",
];

pub(crate) fn cap_name(id: u8) -> Option<&'static str> {
    CAPS.get(usize::from(id.checked_sub(FIRST_CAP)?)).copied()
}

/// Toggles permission `id`; false when the registry write was refused.
pub(crate) fn toggle_cap(id: u8) -> bool {
    match cap_name(id) {
        Some(cap) => system_opts::set_consent(cap, !system_opts::consent(cap).unwrap_or(true)),
        None => false,
    }
}

fn cap_on<const N: usize>() -> Option<bool> { system_opts::consent(CAPS[N]) }

fn cap_labels() -> Vec<String> {
    vec![
        t!("Контакты", "Contacts", zh: "联系人", tw: "聯絡人", uk: "Контакти").into(),
        t!("Календарь", "Calendar", zh: "日历", tw: "行事曆", uk: "Календар").into(),
        t!("Электронная почта", "Email", zh: "电子邮件", tw: "電子郵件", uk: "Електронна пошта").into(),
        t!("Задачи", "Tasks", zh: "任务", tw: "任務", uk: "Задачі").into(),
        t!("Сообщения", "Messaging", zh: "消息", tw: "訊息", uk: "Повідомлення").into(),
        t!("Журнал вызовов", "Call history", zh: "通话记录", tw: "通話記錄", uk: "Журнал викликів").into(),
        t!("Управление радиомодулями", "Apps controlling radios", zh: "应用控制无线电", tw: "應用程式控制無線電", uk: "Керування радіомодулями").into(),
        t!("Диагностика приложений", "App diagnostics", zh: "应用诊断", tw: "應用程式診斷", uk: "Діагностика програм").into(),
        t!("Сведения об учётной записи", "Account info", zh: "帐户信息", tw: "帳戶資訊", uk: "Відомості про обліковий запис").into(),
        t!("Библиотека документов", "Documents library", zh: "文档库", tw: "文件庫", uk: "Бібліотека документів").into(),
        t!("Библиотека изображений", "Pictures library", zh: "图片库", tw: "圖片庫", uk: "Бібліотека зображень").into(),
        t!("Библиотека видео", "Videos library", zh: "视频库", tw: "影片庫", uk: "Бібліотека відео").into(),
        t!("Папка загрузок", "Downloads folder", zh: "下载文件夹", tw: "下載資料夾", uk: "Папка завантажень").into(),
        t!("Файловая система (все файлы)", "File system (all files)", zh: "文件系统（全部文件）", tw: "檔案系統（全部檔案）", uk: "Файлова система (усі файли)").into(),
        t!("Синхронизация с несопряжёнными устройствами", "Sync with unpaired devices", zh: "与未配对设备同步", tw: "與未配對裝置同步", uk: "Синхронізація з неспареними пристроями").into(),
        t!("Доступ к уведомлениям", "Notification access", zh: "通知访问", tw: "通知存取", uk: "Доступ до сповіщень").into(),
    ]
}

/// The permission switches past camera/microphone/location, one per capability.
pub(crate) fn privacy_rows() -> Vec<Row> {
    let readers: [fn() -> Option<bool>; 16] = [
        cap_on::<0>, cap_on::<1>, cap_on::<2>, cap_on::<3>, cap_on::<4>, cap_on::<5>,
        cap_on::<6>, cap_on::<7>, cap_on::<8>, cap_on::<9>, cap_on::<10>, cap_on::<11>,
        cap_on::<12>, cap_on::<13>, cap_on::<14>, cap_on::<15>,
    ];
    cap_labels().into_iter().zip(readers).enumerate()
        .map(|(i, (label, on))| Row::Switch(label, on, Op::SysOpt(FIRST_CAP + i as u8)))
        .collect()
}

/// Text size steps Windows offers (percent); the slider range is 100..=225.
pub(crate) fn text_steps() -> Vec<u32> { (100..=225).step_by(5).collect() }

/// Index of the step nearest `percent` (clamped into the slider range).
pub(crate) fn text_index(percent: u32) -> usize {
    let p = percent.clamp(100, 225);
    text_steps().iter().enumerate()
        .min_by_key(|&(_, &s)| s.abs_diff(p)).map(|(i, _)| i).unwrap_or(0)
}

fn text_percent() -> u32 {
    sys::dword(HKEY_CURRENT_USER, ACCESSIBILITY, "TextScaleFactor").unwrap_or(100).clamp(100, 225)
}
fn text_label() -> String { format!("{}%", text_percent()) }

pub(crate) fn text_choices() -> (Vec<String>, Option<usize>) {
    (text_steps().iter().map(|p| format!("{p}%")).collect(), Some(text_index(text_percent())))
}

/// Writes picker entry `i` as TextScaleFactor and reads it back; false when refused.
pub(crate) fn apply_text(i: usize) -> bool {
    let Some(&percent) = text_steps().get(i) else { return false };
    if !sys::set_hkcu_dword(ACCESSIBILITY, "TextScaleFactor", percent)
        || sys::dword(HKEY_CURRENT_USER, ACCESSIBILITY, "TextScaleFactor") != Some(percent)
    {
        return false;
    }
    // tell running programs, as Windows' own Text size page does on Apply
    std::thread::spawn(|| {
        let what: Vec<u16> = "Accessibility\0".encode_utf16().collect();
        unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, what.as_ptr() as isize, SMTO_ABORTIFHUNG, 2000, null_mut()) };
    });
    true
}

fn anim_on() -> Option<bool> {
    let mut on = 1i32;
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut i32).cast(), 0) };
    (ok != 0).then_some(on != 0)
}

/// Flips the animation-effects switch (client-area animation, window minimize/maximize
/// animation and taskbar animations together, as the Accessibility page does).
/// A refused part puts the live parameter and both registry values back.
pub(crate) fn toggle_animation() -> bool {
    let Some(was) = anim_on() else { return false };
    let on = !was;
    let old_min = sys::string(HKEY_CURRENT_USER, WINDOW_METRICS, "MinAnimate");
    let old_taskbar = sys::dword(HKEY_CURRENT_USER, ADVANCED, "TaskbarAnimations");
    let spi = |v: bool| unsafe {
        SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, u32::from(v), null_mut(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) != 0
    };
    let ok = spi(on) && anim_on() == Some(on)
        && sys::set_hkcu_string(WINDOW_METRICS, "MinAnimate", if on { "1" } else { "0" })
        && sys::string(HKEY_CURRENT_USER, WINDOW_METRICS, "MinAnimate").as_deref() == Some(if on { "1" } else { "0" })
        && sys::set_hkcu_dword(ADVANCED, "TaskbarAnimations", u32::from(on))
        && sys::dword(HKEY_CURRENT_USER, ADVANCED, "TaskbarAnimations") == Some(u32::from(on));
    if ok {
        return true;
    }
    // roll back live and registry alike; the caller reports the failure
    let _ = spi(was);
    match &old_min {
        Some(v) => { let _ = sys::set_hkcu_string(WINDOW_METRICS, "MinAnimate", v); }
        None => { let _ = sys::delete_hkcu_value(WINDOW_METRICS, "MinAnimate"); }
    }
    match old_taskbar {
        Some(v) => { let _ = sys::set_hkcu_dword(ADVANCED, "TaskbarAnimations", v); }
        None => { let _ = sys::delete_hkcu_value(ADVANCED, "TaskbarAnimations"); }
    }
    false
}

/// The Accessibility section: text size, animation effects, and the
/// Sticky/Toggle/Filter Keys switches (accessibility_keys.rs).
pub(crate) fn accessibility_rows() -> Vec<Row> {
    let mut rows = vec![
        Row::Header(t!("Специальные возможности", "Accessibility", zh: "辅助功能", tw: "協助工具", uk: "Спеціальні можливості").into()),
        Row::Cycle(
            t!("Размер текста (100–225%)", "Text size (100–225%)", zh: "文本大小 (100–225%)", tw: "文字大小 (100–225%)", uk: "Розмір тексту (100–225%)").into(),
            text_label, Op::SysOpt(TEXT_ID),
        ),
        Row::Switch(
            t!("Эффекты анимации", "Animation effects", zh: "动画效果", tw: "動畫效果", uk: "Ефекти анімації").into(),
            anim_on, Op::SysOpt(ANIM_ID),
        ),
    ];
    rows.extend(super::accessibility_keys::rows());
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_ids_map_to_the_documented_names() {
        assert_eq!(cap_name(11), Some("contacts"));
        assert_eq!(cap_name(12), Some("appointments"));
        assert_eq!(cap_name(26), Some("userNotificationListener"));
        assert_eq!(cap_name(10), None);
        assert_eq!(cap_name(TEXT_ID), None);
        let mut names = CAPS.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CAPS.len(), "capability names must be unique");
        assert_eq!(cap_labels().len(), CAPS.len());
        assert_eq!(privacy_rows().len(), CAPS.len());
    }

    #[test]
    fn text_steps_cover_the_slider_range() {
        let steps = text_steps();
        assert_eq!(steps.first(), Some(&100));
        assert_eq!(steps.last(), Some(&225));
        assert!(steps.windows(2).all(|w| w[1] - w[0] == 5));
        assert_eq!(text_choices().0.len(), steps.len());
    }

    #[test]
    fn text_index_picks_the_nearest_step_and_clamps() {
        assert_eq!(text_steps()[text_index(100)], 100);
        assert_eq!(text_steps()[text_index(124)], 125);
        assert_eq!(text_steps()[text_index(122)], 120);
        assert_eq!(text_steps()[text_index(0)], 100);
        assert_eq!(text_steps()[text_index(999)], 225);
    }

    #[test]
    fn accessibility_rows_have_both_controls() {
        let rows = accessibility_rows();
        assert_eq!(rows.len(), 6);
        assert!(matches!(rows[1], Row::Cycle(_, _, Op::SysOpt(TEXT_ID))));
        assert!(matches!(rows[2], Row::Switch(_, _, Op::SysOpt(ANIM_ID))));
        for (row, id) in rows[3..].iter().zip([50, 51, 52]) {
            assert!(matches!(row, Row::Hint(inner, _) if matches!(**inner, Row::Switch(_, _, Op::SysOpt(x)) if x == id)));
        }
    }
}
