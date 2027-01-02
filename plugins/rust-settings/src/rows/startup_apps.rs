//! Startup apps from every source Windows uses, not only the Run keys: Run (user/machine,
//! toggleable), the Startup folders (user folder toggleable through StartupApproved, the
//! common folder labelled), 32-bit Run, and packaged-app / scheduled-task logon entries
//! named as a labelled jump (Windows keeps those switches to itself). Lists are capped
//! with the cap said out loud instead of silently truncated.

use super::*;
use super::system_opts::approved_on;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_FOLDER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
pub(crate) const CAP: usize = 30;

/// (shown, hidden) for a list of `total` capped at CAP.
pub(crate) fn capped(total: usize) -> (usize, usize) {
    (total.min(CAP), total.saturating_sub(CAP))
}

fn state_text(on: bool, source: &str) -> String {
    let s = if on {
        t!("включено · нажмите, чтобы выключить", "on · click to turn off", zh: "已启用 · 点击禁用", tw: "已啟用 · 點選停用")
    } else {
        t!("выключено · нажмите, чтобы включить", "off · click to turn on", zh: "已禁用 · 点击启用", tw: "已停用 · 點選啟用")
    };
    format!("{s} · {source}")
}

fn cap_row(rows: &mut Vec<Row>, total: usize) {
    let (_, hidden) = capped(total);
    if hidden > 0 {
        rows.push(Row::Info(
            tf!("Показаны первые {}", "First {} shown", zh: "仅显示前 {} 个", tw: "僅顯示前 {} 個", CAP),
            tf!("ещё {} — остальные в параметрах Windows", "{} more — the rest are in Windows Settings", zh: "还有 {} 个——其余在 Windows 设置中", tw: "還有 {} 個——其餘在 Windows 設定中", hidden),
        ));
    }
}

fn folder_entries(common: bool) -> Vec<String> {
    let scope = if common { winrust_common::startup::Scope::HklmStartupFolder } else { winrust_common::startup::Scope::HkcuStartupFolder };
    let Some(dir) = scope.folder_path() else { return vec![] };
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.eq_ignore_ascii_case("desktop.ini")).collect())
        .unwrap_or_default();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

pub(crate) fn rows() -> Vec<Row> {
    let mut rows = vec![];
    for (root, scope, source) in [(HKEY_CURRENT_USER, 'u', "Run"), (HKEY_LOCAL_MACHINE, 'm', "Run · HKLM")] {
        let mut names = sys::value_names(root, RUN);
        names.sort_by_key(|n| n.to_lowercase());
        let total = names.len();
        for name in names.into_iter().take(CAP) {
            let on = approved_on(sys::binary(root, APPROVED_RUN, &name).as_deref());
            rows.push(Row::Item(name.clone(), state_text(on, source), Cmd::Startup(format!("{scope}:{name}"))));
        }
        cap_row(&mut rows, total);
    }
    // the user's Startup folder: toggleable through its StartupApproved flag
    let user_folder = folder_entries(false);
    let total = user_folder.len();
    for name in user_folder.into_iter().take(CAP) {
        let on = approved_on(sys::binary(HKEY_CURRENT_USER, APPROVED_FOLDER, &name).as_deref());
        rows.push(Row::Item(name.clone(), state_text(on, t!("папка автозагрузки", "Startup folder", zh: "启动文件夹", tw: "啟動資料夾")), Cmd::Startup(format!("f:{name}"))));
    }
    cap_row(&mut rows, total);
    // sources whose switch Windows keeps: listed and labelled, never silently missing
    let common = folder_entries(true);
    if !common.is_empty() {
        rows.push(Row::Item(
            tf!("Общая папка автозагрузки: {}", "Common Startup folder: {}", zh: "公共启动文件夹：{} 项", tw: "公用啟動資料夾：{} 項", common.len()),
            t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中").into(),
            Cmd::NativeSettings("ms-settings:startupapps"),
        ));
    }
    let run32 = sys::value_names(HKEY_LOCAL_MACHINE, RUN32).len();
    if run32 > 0 {
        rows.push(Row::Item(
            tf!("32-битные программы автозагрузки: {}", "32-bit startup programs: {}", zh: "32 位开机启动程序：{} 个", tw: "32 位元開機啟動程式：{} 個", run32),
            t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中").into(),
            Cmd::NativeSettings("ms-settings:startupapps"),
        ));
    }
    rows.push(Row::Item(
        t!("Приложения из Microsoft Store и задачи при входе…", "Microsoft Store apps and logon tasks…", zh: "Microsoft Store 应用和登录任务…", tw: "Microsoft Store 應用程式和登入工作…").into(),
        t!("пакетные приложения — в параметрах Windows, задачи — на странице «Устройства»", "packaged apps in Windows Settings, tasks on the Devices page", zh: "打包应用在 Windows 设置中，计划任务在“设备”页", tw: "封裝應用程式在 Windows 設定中，排程工作在「裝置」頁").into(),
        Cmd::NativeSettings("ms-settings:startupapps"),
    ));
    if rows.len() == 1 {
        rows.insert(0, Row::Info(t!("Программы автозагрузки", "Startup apps", zh: "开机启动应用", tw: "開機啟動應用程式").into(), t!("нет", "none", zh: "无", tw: "無").into()));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::{CAP, capped};

    #[test]
    fn truncation_is_counted_not_silent() {
        assert_eq!(capped(0), (0, 0));
        assert_eq!(capped(CAP), (CAP, 0));
        assert_eq!(capped(CAP + 7), (CAP, 7));
    }
}
