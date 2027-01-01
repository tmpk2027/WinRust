//! Developer settings, at the end of the System page. Windows keeps
//! Developer Mode and app sideloading as two DWORDs under
//! HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock
//! (verified 2027-01-01, Microsoft Learn and several other sources
//! agree): `AllowDevelopmentWithoutDevLicense` is Developer Mode,
//! `AllowAllTrustedApps` is installing apps from outside the Store;
//! 1 is on, 0 or a missing value is off. Both live in HKLM, so a click
//! asks for administrator rights by default through `admin_opts`
//! (one UAC prompt), and the result is read back before it is shown
//! as done. Turning either on lowers the install bar, which the hints
//! say; a managed (company policy) machine may overwrite the values,
//! and the switches then simply show the stored state again. The rest
//! of the Windows developer page (terminal, PowerShell execution
//! policy, long paths) stays a labelled jump to Windows Settings.

use super::*;

// Op::SysOpt ids 42..=43: Developer Mode, sideloading.
pub(crate) const DEV_ID: u8 = 42;
pub(crate) const SIDELOAD_ID: u8 = 43;

pub(crate) const KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock";
pub(crate) const DEV: &str = "AllowDevelopmentWithoutDevLicense";
pub(crate) const SIDELOAD: &str = "AllowAllTrustedApps";

/// The stored value name for a switch id; None for any other id. The
/// elevated helper takes only these two names (see admin_opts).
pub(crate) fn value_name(id: u8) -> Option<&'static str> {
    match id {
        DEV_ID => Some(DEV),
        SIDELOAD_ID => Some(SIDELOAD),
        _ => None,
    }
}

/// A stored DWORD as a switch state: only an explicit 1 is on, a
/// missing value is the Windows default (off).
pub(crate) fn unlock_on(value: Option<u32>) -> bool {
    value == Some(1)
}

fn state(id: u8) -> Option<bool> {
    value_name(id).map(|name| unlock_on(sys::dword(HKEY_LOCAL_MACHINE, KEY, name)))
}
fn dev_on() -> Option<bool> { state(DEV_ID) }
fn sideload_on() -> Option<bool> { state(SIDELOAD_ID) }

/// A switch was clicked: administrator rights by default (one UAC
/// prompt), written and read back. Some(message) when it did not happen.
pub(crate) fn toggle(id: u8) -> Option<String> {
    let name = value_name(id)?;
    super::admin_opts::unlock(name, !state(id).unwrap_or(false))
}

/// The developer section: the two switches, then the labelled jump
/// for the rest of the Windows developer page.
pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row::Header(t!("Для разработчиков", "For developers", zh: "开发者选项", tw: "開發人員選項", uk: "Для розробників").into()),
        Row::Hint(Box::new(Row::Switch(
            t!("Режим разработчика", "Developer Mode", zh: "开发者模式", tw: "開發人員模式", uk: "Режим розробника").into(),
            dev_on, Op::SysOpt(DEV_ID),
        )), t!(
            "Разрешает устанавливать и отлаживать свои приложения без лицензии разработчика. Нажмите — Windows спросит права администратора. Включайте, только если понимаете зачем: порог установки ниже.",
            "Lets you install and debug your own apps without a developer licence. Clicking asks for administrator rights. Turn it on only if you know why: the install bar is lower.",
            zh: "允许不用开发者许可证安装和调试自己的应用。点击会请求管理员权限。不清楚用途就别开：开启后安装门槛降低。",
            tw: "允許不用開發人員授權安裝和偵錯自己的應用程式。點選會請求系統管理員權限。不清楚用途就別開：開啟後安裝門檻降低。",
            uk: "Дозволяє встановлювати й налагоджувати власні програми без ліцензії розробника. Натискання запитає права адміністратора. Вмикайте, лише якщо розумієте навіщо: поріг встановлення нижчий."
        ).into()),
        Row::Hint(Box::new(Row::Switch(
            t!("Установка приложений не из Store", "Install apps from outside the Store", zh: "允许安装非商店应用（旁加载）", tw: "允許安裝非商店應用程式（旁載入）", uk: "Встановлення програм не зі Store").into(),
            sideload_on, Op::SysOpt(SIDELOAD_ID),
        )), t!(
            "Разрешает ставить подписанные приложения в обход Microsoft Store. Ставьте только из доверенных источников; на управляемой компании машине политика может вернуть значение обратно.",
            "Allows installing signed apps outside the Microsoft Store. Install only from sources you trust; on a company-managed machine, policy may set the value back.",
            zh: "允许绕过 Microsoft Store 安装已签名的应用。只装可信来源；公司托管的电脑上策略可能把值改回去。",
            tw: "允許繞過 Microsoft Store 安裝已簽署的應用程式。只裝可信來源；公司託管的電腦上原則可能把值改回去。",
            uk: "Дозволяє ставити підписані програми в обхід Microsoft Store. Ставте лише з довірених джерел; на керованій компанією машині політика може повернути значення назад."
        ).into()),
        Row::Item(
            t!("Остальные параметры разработчика…", "More developer settings…", zh: "其余开发者设置…", tw: "其餘開發人員設定…", uk: "Інші параметри розробника…").into(),
            t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中", uk: "у параметрах Windows").into(),
            Cmd::NativeSettings("ms-settings:developers"),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_one_is_on() {
        assert!(unlock_on(Some(1)));
        assert!(!unlock_on(Some(0)));
        assert!(!unlock_on(None));
        assert!(!unlock_on(Some(2)));
    }

    #[test]
    fn switch_ids_map_to_the_documented_value_names() {
        assert_eq!(value_name(DEV_ID), Some("AllowDevelopmentWithoutDevLicense"));
        assert_eq!(value_name(SIDELOAD_ID), Some("AllowAllTrustedApps"));
        assert_eq!(value_name(41), None);
        assert_eq!(value_name(44), None);
        assert_eq!(toggle(41), None);
    }

    #[test]
    fn rows_are_header_two_switches_then_the_jump() {
        let rows = rows();
        assert_eq!(rows.len(), 4);
        assert!(matches!(rows[0], Row::Header(_)));
        for (i, id) in [DEV_ID, SIDELOAD_ID].into_iter().enumerate() {
            assert!(matches!(&rows[i + 1], Row::Hint(inner, _) if matches!(**inner, Row::Switch(_, _, Op::SysOpt(got)) if got == id)), "row {}", i + 1);
        }
        assert!(matches!(rows.last(), Some(Row::Item(_, _, Cmd::NativeSettings("ms-settings:developers")))));
    }
}
