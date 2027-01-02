//! What a debloat/purge run actually did, from the per-item lines it
//! printed into the result file (rows/elevate.rs), and the bottom-bar
//! wording when it did not fully succeed. The exit code alone used to be
//! all Settings knew, so every failure read the same; now a failure names
//! the items that failed, how many succeeded, the component's own summary
//! line, and whether it was a cancel, a refused launch, a timeout or a
//! non-zero exit. The switch state itself is never taken from here: the
//! caller re-reads it (group_on) and the note refreshes the page.
use super::elevate::{LaunchKind, Outcome, launch_kind};

/// Left-margin markers of the per-item lines, every language debloat and
/// purge print them in (items.rs `done`, undo.rs `restored`, purge `did`).
const DONE: &[&str] = &[
    "готово", "done", "完了", "pronto", "完成", "listo", "fertig", "terminé", "tamamlandı",
    "восстановлено", "restored", "復元", "restaurado", "已恢复", "wiederhergestellt", "restauré",
    "geri yüklendi", "已還原", "відновлено",
    "удалено", "removed", "削除しました", "removido", "已移除", "quitado", "entfernt", "supprimé",
    "kaldırıldı", "видалено",
];
const FAILED: &[&str] = &[
    "ОШИБКА", "FAILED", "失敗", "FALHOU", "失败", "FALLÓ", "FEHLER", "ÉCHEC", "BAŞARISIZ",
    "ПОМИЛКА",
];
const SKIPPED: &[&str] = &[
    "пропуск", "skip", "スキップ", "ignorar", "跳过", "omite", "überspr.", "ignoré", "atla",
    "略過", "건너뜀", "pular",
];
/// The child's own verdict line: it only says "see above", never the cause.
const VERDICT: &[&str] = &[
    "системная часть:", "system part:", "システム部分:", "parte de sistema:", "系统部分：",
    "Systemteil:", "partie système", "sistem kısmı:", "系統部分：", "시스템 부분:",
    "системна частина:",
];

#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Parsed {
    pub(crate) done: usize,
    pub(crate) skipped: usize,
    /// The failed items, marker stripped: what was attempted, as printed.
    pub(crate) failed: Vec<String>,
    /// The component's last summary line (its own reason), when it left one.
    pub(crate) note: Option<String>,
}

fn strip_marker<'a>(line: &'a str, markers: &[&str]) -> Option<&'a str> {
    markers.iter().find_map(|m| line.strip_prefix(m)).map(str::trim_start)
}

/// Splits result-file lines into per-item outcomes and the summary note.
/// Unknown lines are not guessed at: the last one is the component's own
/// summary (printed after the verdict line), the rest are progress text.
pub(crate) fn parse(lines: &[String]) -> Parsed {
    let mut parsed = Parsed::default();
    for line in lines {
        let line = line.trim();
        if line.is_empty() || VERDICT.iter().any(|v| line.starts_with(v)) {
            continue;
        }
        if let Some(item) = strip_marker(line, FAILED) {
            parsed.failed.push(item.to_string());
        } else if strip_marker(line, DONE).is_some() {
            parsed.done += 1;
        } else if strip_marker(line, SKIPPED).is_some() {
            parsed.skipped += 1;
        } else {
            parsed.note = Some(line.to_string());
        }
    }
    parsed
}

/// "成功 X 项，跳过 Y 项" as far as it is known; empty when nothing counted.
fn counts(parsed: &Parsed) -> String {
    let mut parts = vec![];
    if parsed.done > 0 {
        let n = parsed.done;
        parts.push(tf!("выполнено: {}", "{} done", zh: "成功 {} 项", tw: "成功 {} 項", uk: "виконано: {}", n));
    }
    if parsed.skipped > 0 {
        let n = parsed.skipped;
        parts.push(tf!("пропущено: {}", "{} skipped", zh: "跳过 {} 项", tw: "略過 {} 項", uk: "пропущено: {}", n));
    }
    parts.join(t!(", ", ", ", zh: "，", tw: "，", uk: ", "))
}

/// The bottom-bar text for every outcome that is not a clean success;
/// None only for exit 0 with no failed item line (the caller then reports
/// the read-back verdict or the success). `named` is the read-back list of
/// items still in the old state, `undo` whether this was a restore.
pub(crate) fn failure(undo: bool, outcome: &Outcome, parsed: &Parsed, named: &str, admin: bool) -> Option<String> {
    let switch = t!("开关状态以实际回读为准", "the switch shows the real read-back state", zh: "开关状态以实际回读为准", tw: "開關狀態以實際回讀為準", uk: "перемикач показує справжній стан");
    Some(match outcome {
        Outcome::Cancelled => t!("已取消管理员确认，这次没有执行；再点一次会重新请求权限", "Administrator prompt cancelled, nothing was run; click again to request rights again", zh: "已取消管理员确认，这次没有执行；再点一次会重新请求权限", tw: "已取消系統管理員確認，這次沒有執行；再點一次會重新請求權限", uk: "Запит адміністратора скасовано, нічого не виконано; клацніть ще раз, щоб запитати знову").into(),
        Outcome::LaunchFailed(code) => {
            let code = *code;
            match launch_kind(code) {
                LaunchKind::Refused => tf!("没启动起来：Windows 拒绝启动优化组件（错误 {}），这次没有执行，可能是权限、策略或杀毒软件拦的；{}", "Never started: Windows refused to launch the optimization component (error {}), nothing was run; rights, policy or antivirus may be blocking it; {}", zh: "没启动起来：Windows 拒绝启动优化组件（错误 {}），这次没有执行，可能是权限、策略或杀毒软件拦的；{}", tw: "沒啟動起來：Windows 拒絕啟動最佳化元件（錯誤 {}），這次沒有執行，可能是權限、原則或防毒軟體攔的；{}", uk: "Не запустилося: Windows відмовила в запуску компонента оптимізації (помилка {}), нічого не виконано; можливо, блокують права, політика або антивірус; {}", code, switch),
                LaunchKind::Missing => tf!("没启动起来：找不到优化组件文件（错误 {}），这次没有执行，请重新安装 WinRust；{}", "Never started: the optimization component file is missing (error {}), nothing was run; reinstall WinRust; {}", zh: "没启动起来：找不到优化组件文件（错误 {}），这次没有执行，请重新安装 WinRust；{}", tw: "沒啟動起來：找不到最佳化元件檔案（錯誤 {}），這次沒有執行，請重新安裝 WinRust；{}", uk: "Не запустилося: файлу компонента оптимізації немає (помилка {}), нічого не виконано; перевстановіть WinRust; {}", code, switch),
                LaunchKind::Blocked => tf!("没启动起来：优化组件被杀毒软件拦截（错误 {}），这次没有执行；{}", "Never started: antivirus blocked the optimization component (error {}), nothing was run; {}", zh: "没启动起来：优化组件被杀毒软件拦截（错误 {}），这次没有执行；{}", tw: "沒啟動起來：最佳化元件被防毒軟體攔截（錯誤 {}），這次沒有執行；{}", uk: "Не запустилося: антивірус заблокував компонент оптимізації (помилка {}), нічого не виконано; {}", code, switch),
                LaunchKind::Other => tf!("没启动起来：Windows 没能启动优化组件（错误 {}），这次没有执行；{}", "Never started: Windows could not launch the optimization component (error {}), nothing was run; {}", zh: "没启动起来：Windows 没能启动优化组件（错误 {}），这次没有执行；{}", tw: "沒啟動起來：Windows 沒能啟動最佳化元件（錯誤 {}），這次沒有執行；{}", uk: "Не запустилося: Windows не змогла запустити компонент оптимізації (помилка {}), нічого не виконано; {}", code, switch),
            }
        }
        Outcome::TimedOut => {
            let done = counts(parsed);
            let done = if done.is_empty() { String::new() } else { format!("（{done}）") };
            if admin {
                tf!("等了 10 分钟还没结束，已停止优化组件，这次结果不确定{}；{}，确认后再点一次", "Still not finished after 10 minutes, so the component was stopped; this run's result is uncertain{}; {}, check before clicking again", zh: "等了 10 分钟还没结束，已停止优化组件，这次结果不确定{}；{}，确认后再点一次", tw: "等了 10 分鐘還沒結束，已停止最佳化元件，這次結果不確定{}；{}，確認後再點一次", uk: "За 10 хвилин не завершилося, компонент зупинено; результат цього запуску непевний{}; {}, перевірте, перш ніж клацати знову", done, switch)
            } else {
                tf!("等了 10 分钟还没结束，优化组件可能还在后台运行，这次结果不确定{}；{}，稍等一会再看，不要重复点", "Still not finished after 10 minutes; the component may still be running in the background, so this run's result is uncertain{}; {}, wait a little and check, do not click again yet", zh: "等了 10 分钟还没结束，优化组件可能还在后台运行，这次结果不确定{}；{}，稍等一会再看，不要重复点", tw: "等了 10 分鐘還沒結束，最佳化元件可能還在背景執行，這次結果不確定{}；{}，稍等一會再看，不要重複點", uk: "За 10 хвилин не завершилося; компонент може ще працювати у фоні, тож результат цього запуску непевний{}; {}, зачекайте трохи і перевірте, поки не клацайте знову", done, switch)
            }
        }
        Outcome::Done(0) if parsed.failed.is_empty() => return None,
        Outcome::Done(code) => {
            let code = *code;
            let counts = counts(parsed);
            let head = if code == 0 {
                // exit 0 but item lines failed (e.g. a telemetry task Windows
                // refused): never call that a clean success
                t!("没全部完成", "Not fully done", zh: "没全部完成", tw: "沒全部完成", uk: "Не все виконано").to_string()
            } else if parsed.done + parsed.skipped > 0 {
                tf!("部分完成，组件以错误结束（退出码 {}）", "Partly done; the component ended with an error (exit code {})", zh: "部分完成，组件以错误结束（退出码 {}）", tw: "部分完成，元件以錯誤結束（結束代碼 {}）", uk: "Виконано частково; компонент завершився з помилкою (код {})", code)
            } else {
                tf!("没完成，组件以错误结束（退出码 {}）", "Did not finish; the component ended with an error (exit code {})", zh: "没完成，组件以错误结束（退出码 {}）", tw: "沒完成，元件以錯誤結束（結束代碼 {}）", uk: "Не завершено; компонент завершився з помилкою (код {})", code)
            };
            let mut text = head;
            if !counts.is_empty() {
                text += &format!("：{counts}");
            }
            if !parsed.failed.is_empty() {
                let n = parsed.failed.len();
                let names = super::slim_state::name_missing(&parsed.failed);
                text += &tf!("；失败 {} 项：{}", "; {} failed: {}", zh: "；失败 {} 项：{}", tw: "；失敗 {} 項：{}", uk: "; не вдалося: {}: {}", n, names);
            }
            if code != 0 {
                if let Some(note) = &parsed.note {
                    text += &tf!("。组件说：{}", ". The component said: {}", zh: "。组件说：{}", tw: "。元件說：{}", uk: ". Компонент повідомив: {}", note);
                } else if parsed.failed.is_empty() {
                    text += t!("，组件没有留下逐项结果", ", and the component left no per-item result", zh: "，组件没有留下逐项结果", tw: "，元件沒有留下逐項結果", uk: ", і компонент не залишив результату за пунктами");
                }
            }
            if undo && !named.is_empty() {
                text += &tf!("。这些还被关着，所以开关仍开着：{}", ". These are still held off, so the switch stays on: {}", zh: "。这些还被关着，所以开关仍开着：{}", tw: "。這些還被關著，所以開關仍開著：{}", uk: ". Це досі вимкнено, тому перемикач лишається увімкненим: {}", named);
            } else if !undo && code != 0 && !named.is_empty() {
                text += &tf!("。回读发现这些还没禁用成功：{}", ". Read-back shows these did not disable: {}", zh: "。回读发现这些还没禁用成功：{}", tw: "。回讀發現這些還沒停用成功：{}", uk: ". Зворотне читання показує, що не вимкнулося: {}", named);
            }
            text += &format!("；{switch}");
            text
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn parses_per_item_lines_and_the_summary() {
        let parsed = parse(&lines(&[
            "完成  SilentInstalledAppsEnabled = 0",
            "跳过   DiagTrack：已禁用",
            "失败    DiagTrack: auto -> disabled",
            "已恢复  reg|HKCU\\Software\\Example|Value|-",
            "失败    svc|DiagTrack|auto",
            "系统部分：有项目失败（见上）",
            "2 项未能恢复；撤销文件保留在 C:\\x\\undo-telemetry.txt",
        ]));
        assert_eq!((parsed.done, parsed.skipped), (2, 1));
        assert_eq!(parsed.failed, ["DiagTrack: auto -> disabled", "svc|DiagTrack|auto"]);
        assert_eq!(parsed.note.as_deref(), Some("2 项未能恢复；撤销文件保留在 C:\\x\\undo-telemetry.txt"));
    }

    #[test]
    fn parses_russian_and_english_markers() {
        let parsed = parse(&lines(&[
            "готово  DiagTrack: auto -> disabled",
            "ОШИБКА  AllowTelemetry = 0",
            "пропуск DiagTrack: уже отключена",
            "restored  svc|DiagTrack|auto",
            "FAILED  task|\\Microsoft\\X",
            "removed  app Microsoft.BingNews",
            "system part: some items failed (see above)",
            "2 item(s) not restored; the undo file is kept at C:\\x",
        ]));
        assert_eq!((parsed.done, parsed.skipped), (3, 1));
        assert_eq!(parsed.failed.len(), 2);
        assert!(parsed.note.unwrap().starts_with("2 item(s)"));
        assert_eq!(parse(&[]), Parsed::default());
    }

    #[test]
    fn failure_wording_separates_the_causes() {
        let empty = Parsed::default();
        // clean success is not a failure message
        assert!(failure(false, &Outcome::Done(0), &empty, "", false).is_none());
        let cancelled = failure(true, &Outcome::Cancelled, &empty, "", false).unwrap();
        let refused = failure(true, &Outcome::LaunchFailed(5), &empty, "", false).unwrap();
        let missing = failure(true, &Outcome::LaunchFailed(2), &empty, "", false).unwrap();
        let blocked = failure(true, &Outcome::LaunchFailed(225), &empty, "", false).unwrap();
        let timeout = failure(true, &Outcome::TimedOut, &empty, "", false).unwrap();
        let timeout_admin = failure(true, &Outcome::TimedOut, &empty, "", true).unwrap();
        for (a, b) in [(&cancelled, &refused), (&refused, &missing), (&missing, &blocked), (&blocked, &timeout), (&timeout, &timeout_admin)] {
            assert_ne!(a, b);
        }
        assert!(refused.contains('5') && missing.contains('2') && blocked.contains("225"));
    }

    #[test]
    fn partial_success_names_failed_items_and_the_reason() {
        let parsed = parse(&lines(&[
            "完成  A = 0",
            "失败    DiagTrack: auto -> disabled",
            "1 项更改失败（请以管理员身份运行）",
        ]));
        let text = failure(false, &Outcome::Done(1), &parsed, "遥测服务", false).unwrap();
        assert!(text.contains("退出码 1") || text.contains("код 1"), "{text}");
        assert!(text.contains("DiagTrack"), "{text}");
        assert!(text.contains("1 项更改失败"), "{text}");
        // exit 0 with a failed item line is still not a clean success
        let text = failure(false, &Outcome::Done(0), &parsed, "", false).unwrap();
        assert!(text.contains("DiagTrack"), "{text}");
        // undo failure explains why the switch stays on
        let text = failure(true, &Outcome::Done(1), &parsed, "遥测服务", false).unwrap();
        assert!(text.contains("遥测服务"), "{text}");
        // no lines at all: the exit code is still said, nothing is invented
        let text = failure(true, &Outcome::Done(2), &Parsed::default(), "", false).unwrap();
        assert!(text.contains('2'), "{text}");
    }
}
