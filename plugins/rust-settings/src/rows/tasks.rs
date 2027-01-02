//! Scheduled tasks (batch 3), at the end of Devices & printers after
//! Services: the real task list from the Task Scheduler COM API
//! (`ITaskService`, every folder walked, hidden tasks included, the
//! list cached for a few seconds like the services). Clicking a task
//! opens its action list: run it now or stop it (stopping asks twice)
//! and enable/disable it. Every action goes through `admin_opts`:
//! Settings stays unelevated, the click requests administrator rights
//! by default, and the result is read back before it is reported done;
//! a task that does not settle inside the wait is reported as such,
//! never as done. Triggers, conditions and history stay in the Windows
//! Task Scheduler, a labelled jump in the device-management section.

use super::*;
use super::tasks_com::{TaskInfo, forget, list, lookup};
use std::sync::Mutex;

pub(crate) use super::tasks_com::{apply, verified};

/// The action picker entry `i` means: entry 0 runs the task, or stops
/// it while it is queued/running; entry 1 flips enabled.
pub(crate) fn action_for(state: i32, enabled: bool, i: usize) -> Option<&'static str> {
    match i {
        0 if matches!(state, 2 | 4) => Some("stop"), // TASK_STATE_QUEUED / RUNNING
        0 => Some("run"),
        1 => Some(if enabled { "disable" } else { "enable" }),
        _ => None,
    }
}

fn state_text(state: i32) -> String {
    match state {
        1 => t!("отключена", "disabled", zh: "已禁用", tw: "已停用", uk: "вимкнено").into(),
        2 => t!("в очереди", "queued", zh: "排队中", tw: "排隊中", uk: "у черзі").into(),
        3 => t!("готова", "ready", zh: "就绪", tw: "就緒", uk: "готово").into(),
        4 => t!("выполняется", "running", zh: "运行中", tw: "執行中", uk: "виконується").into(),
        other => tf!("состояние {}", "state {}", zh: "状态 {}", tw: "狀態 {}", uk: "стан {}", other),
    }
}

/// An OLE DATE (days since 1899-12-30, as `NextRunTime` reports it)
/// as `YYYY-MM-DD HH:MM`; None for the never/unknown values.
fn date_text(date: f64) -> Option<String> {
    if !date.is_finite() || date <= 0.0 {
        return None;
    }
    let days = date.floor() as i64 - 25_569; // to days since 1970-01-01
    let mins = ((date - date.floor()) * 1440.0).round() as i64;
    let (days, mins) = if mins >= 1440 { (days + 1, mins - 1440) } else { (days, mins) };
    // civil-from-days (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (2000..=2100).contains(&y).then(|| format!("{y}-{m:02}-{d:02} {:02}:{:02}", mins / 60, mins % 60))
}

pub(crate) fn rows() -> Vec<Row> {
    let tasks = list();
    let mut rows = vec![Row::Header(t!("Задачи планировщика", "Scheduled tasks", zh: "计划任务", tw: "排程工作", uk: "Завдання планувальника").into())];
    if tasks.is_empty() {
        rows.push(Row::Info(
            t!("Задачи планировщика", "Scheduled tasks", zh: "计划任务", tw: "排程工作", uk: "Завдання планувальника").into(),
            t!("не удалось прочитать список", "the list could not be read", zh: "未能读到任务列表", tw: "未能讀到工作清單", uk: "не вдалося прочитати список").into(),
        ));
        return rows;
    }
    let running = tasks.iter().filter(|t| t.state == 4).count();
    rows.push(Row::Info(
        t!("Нажмите задачу, чтобы выполнить, остановить, включить или отключить", "Click a task to run it, stop it, enable or disable it", zh: "点一个任务可运行、停止、启用或禁用", tw: "點一個工作可執行、停止、啟用或停用", uk: "Натисніть завдання, щоб виконати, зупинити, увімкнути або вимкнути").into(),
        tf!("всего {}, выполняется {}", "{} in all, {} running", zh: "共 {} 个，运行中 {} 个", tw: "共 {} 個，執行中 {} 個", uk: "усього {}, виконується {}", tasks.len(), running),
    ));
    for t in &tasks {
        let mut value = format!("{} · {}", state_text(t.state), t.path);
        if let Some(next) = date_text(t.next) {
            value = format!("{} · {} {next}", state_text(t.state), t!("следующий запуск", "next run", zh: "下次运行", tw: "下次執行", uk: "наступний запуск"));
            value = format!("{value} · {}", t.path);
        }
        rows.push(Row::Item(t.name.clone(), value, Cmd::Task(t.path.clone())));
    }
    rows
}

/// The task whose action list is open, and the one armed for a
/// confirming second stop choice.
static SELECTED: Mutex<Option<String>> = Mutex::new(None);
static ARMED_STOP: Mutex<Option<winrust_common::confirm::Armed>> = Mutex::new(None);

/// A task row was clicked; its action list opens next.
pub(crate) fn select(path: &str) {
    // switching the selection disarms a pending stop of another task
    if SELECTED.lock().is_ok_and(|s| s.as_deref() != Some(path)) {
        if let Ok(mut armed) = ARMED_STOP.lock() { *armed = None; }
    }
    if let Ok(mut selected) = SELECTED.lock() {
        *selected = Some(path.to_string());
    }
}

fn selected() -> Option<TaskInfo> {
    lookup(&SELECTED.lock().ok()?.clone()?)
}

/// The action list for the selected task.
pub(crate) fn choices() -> Option<(Vec<String>, Option<usize>)> {
    let task = selected()?;
    let first = if action_for(task.state, task.enabled, 0) == Some("stop") {
        t!("Остановить…", "Stop…", zh: "停止…", tw: "停止…", uk: "Зупинити…").into()
    } else {
        t!("Выполнить сейчас", "Run now", zh: "立即运行", tw: "立即執行", uk: "Виконати зараз").into()
    };
    let second = if task.enabled {
        t!("Отключить", "Disable", zh: "禁用", tw: "停用", uk: "Вимкнути").into()
    } else {
        t!("Включить", "Enable", zh: "启用", tw: "啟用", uk: "Увімкнути").into()
    };
    Some((vec![first, second], None))
}

/// Applies action-list entry `i` to the selected task; the message
/// for the bottom bar either way.
pub(crate) fn choose(i: usize) -> Option<String> {
    let task = selected()?;
    let action = action_for(task.state, task.enabled, i)?;
    if matches!(action, "stop" | "disable") {
        // one identity (task path + action), 12 s: a stale or another
        // task's arm re-arms instead of confirming
        let key = winrust_common::confirm::key("task", &[&task.path, action]);
        let mut armed = ARMED_STOP.lock().unwrap_or_else(|e| e.into_inner());
        if !winrust_common::confirm::arm(&mut armed, &key, winrust_common::confirm::now_ms()) {
            return Some(if action == "stop" {
                tf!("Ещё раз выберите «Остановить», чтобы остановить «{}»", "Choose Stop once more to stop \"{}\"", zh: "再选一次“停止”才会停掉“{}”", tw: "再選一次「停止」才會停掉「{}」", uk: "Виберіть «Зупинити» ще раз, щоб зупинити «{}»", task.name)
            } else {
                tf!("再选一次“禁用”才会禁用“{}”", "Choose Disable once more to disable \"{}\"", zh: "再选一次“禁用”才会禁用“{}”", tw: "再選一次「停用」才會停用「{}」", uk: "Виберіть «Вимкнути» ще раз, щоб вимкнути «{}»", task.name)
            });
        }
    } else if let Ok(mut armed) = ARMED_STOP.lock() {
        *armed = None; // another action disarms a pending stop/disable
    }
    if action == "run" && !task.enabled {
        return Some(tf!("«{}» отключена: сначала включите её", "\"{}\" is disabled: enable it first", zh: "“{}”已被禁用：先启用它再运行", tw: "「{}」已被停用：先啟用它再執行", uk: "«{}» вимкнено: спочатку увімкніть її", task.name));
    }
    let result = super::admin_opts::task(&task.path, action);
    forget();
    Some(match result {
        Ok(true) => match action {
            "run" => tf!("«{}» запущена", "\"{}\" was started", zh: "“{}”已启动运行", tw: "「{}」已啟動執行", uk: "«{}» запущено", task.name),
            "stop" => tf!("«{}» остановлена", "\"{}\" is stopped", zh: "“{}”已停止", tw: "「{}」已停止", uk: "«{}» зупинено", task.name),
            "enable" => tf!("«{}» включена", "\"{}\" is enabled", zh: "“{}”已启用", tw: "「{}」已啟用", uk: "«{}» увімкнено", task.name),
            _ => tf!("«{}» отключена", "\"{}\" is disabled", zh: "“{}”已禁用", tw: "「{}」已停用", uk: "«{}» вимкнено", task.name),
        },
        Ok(false) => tf!("Запрос для «{}» принят, состояние обновится через несколько секунд", "The request for \"{}\" was accepted; the state refreshes in a few seconds", zh: "“{}”的请求已接受，几秒后状态会更新", tw: "「{}」的請求已接受，幾秒後狀態會更新", uk: "Запит для «{}» прийнято, стан оновиться за кілька секунд", task.name),
        Err(m) => m,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_follow_the_state() {
        assert_eq!(action_for(3, true, 0), Some("run"));
        assert_eq!(action_for(1, false, 0), Some("run"));
        assert_eq!(action_for(4, true, 0), Some("stop"));
        assert_eq!(action_for(2, true, 0), Some("stop"));
        assert_eq!(action_for(3, true, 1), Some("disable"));
        assert_eq!(action_for(1, false, 1), Some("enable"));
        assert_eq!(action_for(3, true, 2), None);
    }

    #[test]
    fn ole_dates_become_readable() {
        assert_eq!(date_text(45_292.5).as_deref(), Some("2024-01-01 12:00"));
        assert_eq!(date_text(46_023.0).as_deref(), Some("2026-01-01 00:00"));
        assert_eq!(date_text(0.0), None);
        assert_eq!(date_text(-1.0), None);
        assert_eq!(date_text(f64::NAN), None);
    }

    #[test]
    fn states_have_words() {
        assert_eq!(state_text(4), "выполняется");
        assert_eq!(state_text(3), "готова");
        assert_eq!(state_text(9), "состояние 9");
    }
}
