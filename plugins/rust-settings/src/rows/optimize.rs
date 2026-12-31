//! One-click optimization (System page): the Win11Debloat-style cleanup as
//! rows. The work itself is the existing reversible `debloat.exe` (ads,
//! tracking, Copilot, Recall, Start/taskbar/Explorer cleanup, background
//! services and tasks; old values journaled, `--undo` restores them) plus
//! the existing `purge.exe` for preinstalled junk apps. Only fixed argument
//! arrays to our own installed exes, never a shell string.

use super::*;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;

const NO_WINDOW: u32 = 0x0800_0000; // CREATE_NO_WINDOW
const NEW_CONSOLE: u32 = 0x0000_0010; // CREATE_NEW_CONSOLE

fn exe(rel: &str) -> Option<PathBuf> {
    let p = winrust_common::install::component_path(rel);
    p.is_file().then_some(p)
}

/// The debloat undo journals (per-user or system) of the base and background
/// groups: their presence is what "optimization applied" means.
fn applied() -> bool {
    let user = winrust_common::install::local_data_dir().map(|d| d.join("debloat"));
    let system = PathBuf::from(winrust_common::launch::program_data_dir()).join("winrust-debloat");
    ["undo.txt", "undo-background.txt"].iter().any(|f| {
        [user.as_ref().map(|d| d.join(f)), Some(system.join(f))]
            .into_iter()
            .flatten()
            .any(|p| std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() > 0))
    })
}

fn state_text() -> String {
    if exe(r"debloat\debloat.exe").is_none() {
        t!("未安装", "Not installed", zh: "未安装", tw: "未安裝", uk: "Не встановлено").into()
    } else if applied() {
        t!("已优化，可恢复", "Optimized, can restore", zh: "已优化，可恢复", tw: "已最佳化，可還原", uk: "Оптимізовано, можна відновити").into()
    } else {
        t!("未优化", "Not optimized", zh: "未优化", tw: "未最佳化", uk: "Не оптимізовано").into()
    }
}

pub(crate) fn rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    let hint = |label: String, value: String, cmd: Cmd, text: &str| {
        Row::Hint(Box::new(Row::Item(label, value, cmd)), text.into())
    };
    vec![
        head(t!("一键优化", "One-click optimization", zh: "一键优化", tw: "一鍵最佳化", uk: "Оптимізація в один клік")),
        hint(
            t!("一键优化（关广告追踪、Copilot、Recall）", "Optimize now (ads, tracking, Copilot, Recall off)", zh: "一键优化（关广告追踪、Copilot、Recall）", tw: "一鍵最佳化（關廣告追蹤、Copilot、Recall）", uk: "Оптимізувати (реклама, стеження, Copilot, Recall вимкнено)").into(),
            state_text(),
            Cmd::Optimize(0),
            t!("清理开始菜单、任务栏和资源管理器推荐，减少后台服务和计划任务；旧值先记录，可一键恢复，系统项会弹一次管理员确认", "Cleans Start, taskbar and Explorer recommendations and cuts background services and tasks; old values are journaled first and one click restores them; system items ask once for administrator rights", zh: "清理开始菜单、任务栏和资源管理器推荐，减少后台服务和计划任务；旧值先记录，可一键恢复，系统项会弹一次管理员确认", tw: "清理開始功能表、工作列和檔案總管推薦，減少背景服務和排程工作；舊值先記錄，可一鍵還原，系統項目會彈一次系統管理員確認", uk: "Чистить рекомендації меню Пуск, панелі завдань і Провідника, ріже фонові служби та завдання; старі значення записуються, один клік відновлює; системні пункти раз запитають права адміністратора"),
        ),
        hint(
            t!("恢复一键优化", "Restore before optimization", zh: "恢复一键优化", tw: "還原一鍵最佳化", uk: "Відновити до оптимізації").into(),
            String::new(),
            Cmd::Optimize(1),
            t!("把广告、追踪、Copilot、Recall 和后台服务恢复成优化前的样子", "Puts ads, tracking, Copilot, Recall and background services back as they were", zh: "把广告、追踪、Copilot、Recall 和后台服务恢复成优化前的样子", tw: "把廣告、追蹤、Copilot、Recall 和背景服務還原成最佳化前的樣子", uk: "Повертає рекламу, стеження, Copilot, Recall і фонові служби як було"),
        ),
        hint(
            t!("查看将卸载的预装软件…", "See preinstalled apps to remove…", zh: "查看将卸载的预装软件…", tw: "查看將解除安裝的預裝軟體…", uk: "Подивитися попередньо встановлені програми…").into(),
            String::new(),
            Cmd::Optimize(2),
            t!("只列清单，不删除任何东西", "Lists them only, removes nothing", zh: "只列清单，不删除任何东西", tw: "只列清單，不刪除任何東西", uk: "Лише список, нічого не видаляє"),
        ),
        hint(
            t!("卸载预装垃圾软件", "Remove preinstalled junk apps", zh: "卸载预装垃圾软件", tw: "解除安裝預裝垃圾軟體", uk: "Видалити попередньо встановлений мотлох").into(),
            t!("点两次确认", "Click twice to confirm", zh: "点两次确认", tw: "點兩次確認", uk: "Клацніть двічі для підтвердження").into(),
            Cmd::Optimize(3),
            t!("卸载系统预装的推广应用（不含 OneDrive 和 Edge，不动商店、设置和运行库）；卸掉的只能从商店或 winget 装回", "Removes preinstalled promotional apps (not OneDrive or Edge; Store, Settings and runtimes stay); removed apps come back only from the Store or winget", zh: "卸载系统预装的推广应用（不含 OneDrive 和 Edge，不动商店、设置和运行库）；卸掉的只能从商店或 winget 装回", tw: "解除安裝系統預裝的推廣應用程式（不含 OneDrive 和 Edge，不動商店、設定和執行階段）；卸掉的只能從商店或 winget 裝回", uk: "Видаляє попередньо встановлені рекламні програми (без OneDrive і Edge; Store, параметри та середовища лишаються); повернути можна лише зі Store або winget"),
        ),
    ]
}

/// (exe relative path, fixed arguments, console window?) for each action.
fn plan(action: u8) -> Option<(&'static str, &'static [&'static str], bool)> {
    Some(match action {
        0 => (r"debloat\debloat.exe", &["--apply", "background"], false),
        1 => (r"debloat\debloat.exe", &["--undo", "background"], false),
        2 => (r"purge\purge.exe", &[], true),
        3 => (r"purge\purge.exe", &["--apply"], false),
        _ => return None,
    })
}

/// Runs one action in a thread and reports the real outcome; a missing exe or
/// a failed run is said out loud, never shown as success.
pub(crate) fn run(action: u8, note: fn(String)) {
    let Some((rel, args, console)) = plan(action) else { return };
    let Some(path) = exe(rel) else {
        note(t!("找不到优化组件，请重新安装 WinRust", "Optimization component not found, reinstall WinRust", zh: "找不到优化组件，请重新安装 WinRust", tw: "找不到最佳化元件，請重新安裝 WinRust", uk: "Компонент оптимізації не знайдено, перевстановіть WinRust").into());
        return;
    };
    if console {
        let ok = std::process::Command::new(&path).creation_flags(NEW_CONSOLE).spawn().is_ok();
        if !ok {
            note(t!("打不开预装软件清单", "Could not open the preinstalled apps list", zh: "打不开预装软件清单", tw: "打不開預裝軟體清單", uk: "Не вдалося відкрити список програм").into());
        }
        return;
    }
    note(t!("正在优化…", "Optimizing…", zh: "正在优化…", tw: "正在最佳化…", uk: "Оптимізація…").into());
    std::thread::spawn(move || {
        let ok = std::process::Command::new(&path)
            .args(args)
            .creation_flags(NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        note(if ok {
            match action {
                1 => t!("已恢复优化前的设置", "Restored the settings from before optimization", zh: "已恢复优化前的设置", tw: "已還原最佳化前的設定", uk: "Налаштування до оптимізації відновлено").into(),
                3 => t!("预装垃圾软件已卸载", "Preinstalled junk apps removed", zh: "预装垃圾软件已卸载", tw: "預裝垃圾軟體已解除安裝", uk: "Попередньо встановлений мотлох видалено").into(),
                _ => t!("一键优化完成，部分项目重启或重新登录后生效", "Optimization done; some items apply after a restart or sign-in", zh: "一键优化完成，部分项目重启或重新登录后生效", tw: "一鍵最佳化完成，部分項目重新啟動或重新登入後生效", uk: "Оптимізацію завершено; частина пунктів діє після перезапуску чи входу").into(),
            }
        } else {
            t!("优化没完成，可能是取消了管理员确认或系统拒绝，设置没有假装成功", "Optimization did not finish (administrator prompt cancelled or Windows refused); nothing is faked as done", zh: "优化没完成，可能是取消了管理员确认或系统拒绝，设置没有假装成功", tw: "最佳化沒完成，可能是取消了系統管理員確認或系統拒絕，設定沒有假裝成功", uk: "Оптимізацію не завершено (скасовано запит адміністратора або Windows відмовила); успіх не підроблено").into()
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_are_fixed_and_reversible_first() {
        assert_eq!(plan(0).map(|p| p.1), Some(&["--apply", "background"][..]));
        assert_eq!(plan(1).map(|p| p.1), Some(&["--undo", "background"][..]));
        assert_eq!(plan(2).map(|p| (p.1.len(), p.2)), Some((0, true)), "preview removes nothing");
        assert_eq!(plan(3).map(|p| p.1), Some(&["--apply"][..]));
        assert!(plan(4).is_none());
        // app removal never carries the OneDrive/Edge opt-ins
        assert!(!plan(3).unwrap().1.iter().any(|a| a.contains("onedrive") || a.contains("edge")));
    }

    #[test]
    fn rows_cover_apply_restore_preview_remove() {
        let cmds: Vec<u8> = rows()
            .iter()
            .filter_map(|r| match r {
                Row::Hint(inner, _) => match inner.as_ref() {
                    Row::Item(_, _, Cmd::Optimize(a)) => Some(*a),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(cmds, [0, 1, 2, 3]);
    }
}
