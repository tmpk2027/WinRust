//! Settings actions that write HKLM (Remote Desktop, machine startup,
//! Fast Startup, Developer Mode/sideloading, a system environment
//! variable, a service, a scheduled task) and installing Windows
//! updates: Settings stays unelevated, a click asks for administrator
//! rights by default — one UAC prompt into this exe again (`--admin …`,
//! an allowlist) — and the result is read back before it is shown done.

use super::*;

const TERMINAL: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const SYSTEM_ENV: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";

#[derive(Debug, PartialEq, Eq)]
enum Op {
    Remote(bool),
    Startup(String, bool),
    FastStartup(bool),
    Env(String, String),
    Wu(bool, Vec<String>),
    Service(String, String), // service name and action: start, stop, or a start mode (auto/delayed-auto/demand/disabled)
    Task(String, String),    // scheduled-task path and action: run, stop, enable, disable
    Unlock(String, bool),    // AppModelUnlock value name (developer.rs) and on/off
}

/// The service actions the helper takes; anything else is refused.
const SERVICE_ACTIONS: [&str; 6] = ["start", "stop", "auto", "delayed-auto", "demand", "disabled"];

/// The scheduled-task actions the helper takes; anything else is refused.
const TASK_ACTIONS: [&str; 4] = ["run", "stop", "enable", "disable"];

/// A scheduled-task path (`\Folder\Name`): rooted, no empty/`.`/`..`
/// segments or controls; existence is checked again in the helper.
fn valid_task_path(path: &str) -> bool {
    path.len() > 1 && path.len() <= 1024 && path.starts_with('\\') && !path.ends_with('\\')
        && !path.chars().any(|c| c.is_control())
        && path[1..].split('\\').all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// A service name as the SCM spells it (no path separators or controls).
fn valid_service_name(name: &str) -> bool { !name.is_empty() && name.len() <= 256 && !name.chars().any(|c| c.is_control() || c == '/' || c == '\\') }

fn bit(s: &str) -> Option<bool> { match s { "0" => Some(false), "1" => Some(true), _ => None } }

/// An update id as Windows reports it (a GUID, braced or not).
fn valid_update_id(id: &str) -> bool {
    let inner = id.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(id);
    inner.len() == 36 && inner.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// The helper's arguments, allowlisted. A trailing `--sid …` (elevate.rs)
/// is not part of the request.
fn parse(args: &[String]) -> Option<Op> {
    let args = match args {
        [.., flag, _] if flag == "--sid" => &args[..args.len() - 2],
        _ => args,
    };
    match args {
        [op, on] if op == "remote" => bit(on).map(Op::Remote),
        [op, on] if op == "fast-startup" => bit(on).map(Op::FastStartup),
        [op, on, name] if op == "startup" && !name.is_empty() && name.len() <= 512 => bit(on).map(|on| Op::Startup(name.clone(), on)),
        [op, name, value] if op == "env" && super::env_vars::valid_name(name) && value.chars().count() <= 2047 => Some(Op::Env(name.clone(), value.clone())),
        [op, picked, ids @ ..] if op == "wu" && ids.len() <= 64 && ids.iter().all(|id| valid_update_id(id)) => bit(picked).map(|picked| Op::Wu(picked, ids.to_vec())),
        [op, action, name] if op == "service" && SERVICE_ACTIONS.contains(&action.as_str()) && valid_service_name(name) => Some(Op::Service(name.clone(), action.clone())),
        [op, action, path] if op == "task" && TASK_ACTIONS.contains(&action.as_str()) && valid_task_path(path) => Some(Op::Task(path.clone(), action.clone())),
        [op, name, on] if op == "developer" && [super::developer::DEV, super::developer::SIDELOAD].contains(&name.as_str()) => bit(on).map(|on| Op::Unlock(name.clone(), on)),
        _ => None,
    }
}

fn args_of(op: &Op) -> Vec<String> {
    let b = |on: bool| if on { "1".into() } else { "0".into() };
    match op {
        Op::Remote(on) => vec!["--admin".into(), "remote".into(), b(*on)],
        Op::FastStartup(on) => vec!["--admin".into(), "fast-startup".into(), b(*on)],
        Op::Startup(name, on) => vec!["--admin".into(), "startup".into(), b(*on), name.clone()],
        Op::Env(name, value) => vec!["--admin".into(), "env".into(), name.clone(), value.clone()],
        Op::Wu(picked, ids) => {
            let mut v = vec!["--admin".into(), "wu".into(), b(*picked)];
            v.extend(ids.iter().cloned());
            v
        }
        Op::Service(name, action) => vec!["--admin".into(), "service".into(), action.clone(), name.clone()],
        Op::Task(path, action) => vec!["--admin".into(), "task".into(), action.clone(), path.clone()],
        Op::Unlock(name, on) => vec!["--admin".into(), "developer".into(), name.clone(), b(*on)],
    }
}

/// The stored name of a machine startup entry (any case), so the helper
/// only ever flips the flag of an entry that really is in the Run key.
fn machine_startup_name(name: &str) -> Option<String> { sys::value_names(HKEY_LOCAL_MACHINE, RUN).into_iter().find(|n| n.eq_ignore_ascii_case(name)) }

/// The write itself, in whichever process holds administrator rights.
fn write(op: &Op) -> bool {
    match op {
        Op::Remote(on) => sys::set_hklm_dword(TERMINAL, "fDenyTSConnections", u32::from(!on)),
        Op::FastStartup(on) => winrust_common::power::set_fast_startup(*on),
        Op::Startup(name, on) => {
            let Some(stored) = machine_startup_name(name) else { return false };
            let mut flag = [0u8; 12];
            flag[0] = if *on { 2 } else { 3 };
            sys::set_binary(HKEY_LOCAL_MACHINE, APPROVED, &stored, &flag)
        }
        Op::Env(name, value) => {
            if value.is_empty() {
                return sys::delete_hklm_value(SYSTEM_ENV, name);
            }
            let existing = super::env_vars::find(&super::env_vars::system_vars(), name).map(|v| v.expand);
            let expand = super::env_vars::expand_for(existing, value);
            sys::set_hklm_typed_string(SYSTEM_ENV, name, value, expand)
        }
        Op::Wu(..) => false, // updates install through wu::install_cli, not a registry write
        // only a real Win32 service (start_mode is None for boot/system drivers and unknown names)
        Op::Service(name, action) => winrust_common::svc::start_mode(name).is_some() && match action.as_str() {
            "start" => winrust_common::svc::start(name),
            "stop" => winrust_common::svc::stop(name),
            mode => winrust_common::svc::set_start(name, mode),
        },
        Op::Task(path, action) => super::tasks::apply(path, action) == 0,
        Op::Unlock(name, on) => sys::set_hklm_dword(super::developer::KEY, name, u32::from(*on)),
    }
}

/// Read back: the stored state is the one that was asked for.
fn verified(op: &Op) -> bool {
    match op {
        Op::Remote(on) => sys::dword(HKEY_LOCAL_MACHINE, TERMINAL, "fDenyTSConnections").unwrap_or(1) == u32::from(!on),
        Op::FastStartup(on) => winrust_common::power::fast_startup_switch() == Some(*on),
        Op::Startup(name, on) => machine_startup_name(name).is_some_and(|stored| {
            sys::binary(HKEY_LOCAL_MACHINE, APPROVED, &stored).is_none_or(|f| f.first() != Some(&3)) == *on
        }),
        Op::Env(name, value) => match super::env_vars::find(&super::env_vars::system_vars(), name) {
            None => value.is_empty(),
            Some(v) => v.value == *value,
        },
        Op::Wu(..) => false,
        Op::Service(name, action) => match action.as_str() {
            "start" => winrust_common::svc::state(name) == Some(4), // SERVICE_RUNNING
            "stop" => winrust_common::svc::state(name) == Some(1),  // SERVICE_STOPPED
            mode => winrust_common::svc::start_mode(name) == Some(mode),
        },
        Op::Task(path, action) => super::tasks::verified(path, action),
        Op::Unlock(name, on) => super::developer::unlock_on(sys::dword(HKEY_LOCAL_MACHINE, super::developer::KEY, name)) == *on,
    }
}

/// A service action with administrator rights: 0 done/read back,
/// 3 still starting/stopping after the wait, 1 refused/failed.
/// Start/stop wait (up to ~15 s) so "done" means the state changed.
fn apply_service(name: &str, action: &str) -> i32 {
    let op = Op::Service(name.into(), action.into());
    if winrust_common::svc::start_mode(name).is_none() {
        return 1;
    }
    if verified(&op) {
        return 0;
    }
    if !write(&op) {
        return i32::from(!verified(&op));
    }
    if !matches!(action, "start" | "stop") {
        return i32::from(!verified(&op));
    }
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if verified(&op) {
            return 0;
        }
    }
    let pending = if action == "start" { 2 } else { 3 }; // SERVICE_START_PENDING / SERVICE_STOP_PENDING
    if winrust_common::svc::state(name) == Some(pending) { 3 } else { 1 }
}

/// Entry point for the elevated helper: `rust-settings.exe --admin …`.
/// Exit: 0 done/read back, 1 refused/failed, 2 invalid arguments,
/// 3 some updates not installed, or a service/task not settled yet.
pub(crate) fn run_cli(args: &[String]) -> i32 {
    let Some(op) = parse(args) else { return 2 };
    if let Op::Wu(picked, ids) = &op {
        return crate::wu::install_cli(*picked, ids);
    }
    if let Op::Service(name, action) = &op {
        return apply_service(name, action);
    }
    if let Op::Task(path, action) = &op {
        return super::tasks::apply(path, action);
    }
    i32::from(!(write(&op) && verified(&op)))
}

fn cancelled() -> String {
    t!("Запрос прав администратора отменён, настройка не изменена; нажмите ещё раз, чтобы запросить снова.", "Administrator prompt cancelled, the setting was not changed; click again to request rights again.", zh: "已取消管理员确认，设置没有修改；再点一次会重新请求权限。", tw: "已取消系統管理員確認，設定沒有修改；再點一次會重新請求權限。", uk: "Запит прав адміністратора скасовано, налаштування не змінено; натисніть ще раз, щоб запитати знову.").into()
}
/// Why the elevated helper did not change the setting, by cause: a launch
/// Windows refused and a timeout are not a protected setting.
fn failed_outcome(outcome: super::elevate::Outcome) -> String {
    use super::elevate::Outcome;
    match outcome {
        Outcome::LaunchFailed(code) => tf!("没启动起来：Windows 拒绝启动辅助程序（错误 {}），设置没有修改", "Never started: Windows refused to launch the helper (error {}), the setting was not changed", zh: "没启动起来：Windows 拒绝启动辅助程序（错误 {}），设置没有修改", tw: "沒啟動起來：Windows 拒絕啟動輔助程式（錯誤 {}），設定沒有修改", uk: "Не запустилося: Windows відмовила в запуску помічника (помилка {}), налаштування не змінено", code),
        Outcome::TimedOut => t!("等了 10 分钟辅助程序还没结束，可能还在后台运行，结果不确定；稍后看开关状态，不要重复点", "The helper did not finish within 10 minutes and may still be running in the background; the result is uncertain, check the switch state later instead of clicking again", zh: "等了 10 分钟辅助程序还没结束，可能还在后台运行，结果不确定；稍后看开关状态，不要重复点", tw: "等了 10 分鐘輔助程式還沒結束，可能還在背景執行，結果不確定；稍後看開關狀態，不要重複點", uk: "Помічник не завершився за 10 хвилин і може ще працювати у фоні; результат непевний, перевірте стан перемикача пізніше, а не клацайте знову").into(),
        _ => failed(),
    }
}
fn failed() -> String {
    t!("已用管理员权限重试仍没改成：可能是受保护的系统项或被策略锁定，不是再要一次管理员权限能解决的。", "Retried with administrator rights and it still did not change: a protected system item or a policy lock, not something another administrator prompt can fix.", zh: "已用管理员权限重试仍没改成：可能是受保护的系统项或被策略锁定，不是再要一次管理员权限能解决的。", tw: "已用系統管理員權限重試仍沒改成：可能是受保護的系統項目或被原則鎖定，不是再要一次系統管理員權限能解決的。", uk: "Повторено з правами адміністратора і все одно не змінено: захищений системний елемент або блокування політикою, а не те, що вирішить ще один запит прав.").into()
}

/// One click: administrator rights by default (one UAC prompt), or
/// directly when already elevated. None: done and read back.
fn run(op: Op) -> Option<String> {
    if winrust_common::proc::elevated() {
        return (!(write(&op) && verified(&op))).then(failed);
    }
    let Some(exe) = std::env::current_exe().ok() else { return Some(failed()) };
    let owned = args_of(&op);
    let args: Vec<&str> = owned.iter().map(String::as_str).collect();
    match super::elevate::execute(&exe, &args, false) {
        super::elevate::Outcome::Done(0) if verified(&op) => None,
        super::elevate::Outcome::Cancelled => Some(cancelled()),
        outcome => Some(failed_outcome(outcome)),
    }
}

/// The Remote Desktop switch was clicked; Some(message) when it did not happen.
pub(crate) fn remote(on: bool) -> Option<String> { run(Op::Remote(on)) }

/// A machine (HKLM) startup entry was clicked; Err(message) when it did not happen.
pub(crate) fn startup(name: &str, on: bool) -> Result<(), String> { run(Op::Startup(name.into(), on)).map_or(Ok(()), Err) }

/// The Fast Startup switch was clicked; Some(message) when it did not happen.
pub(crate) fn fast_startup(on: bool) -> Option<String> { run(Op::FastStartup(on)) }

/// A Developer Mode / sideloading switch was clicked; Some(message) when it did not happen.
pub(crate) fn unlock(name: &str, on: bool) -> Option<String> { run(Op::Unlock(name.into(), on)) }

/// A system environment variable was saved (empty value deletes it);
/// the message for the bottom bar either way.
pub(crate) fn save_system_env(name: &str, value: &str) -> Result<String, String> {
    if let Some(m) = run(Op::Env(name.into(), value.into())) {
        return Err(m);
    }
    sys::announce_environment();
    Ok(if value.is_empty() {
        tf!("Системная переменная «{}» удалена", "System variable \"{}\" deleted", zh: "系统变量“{}”已删除", tw: "系統變數「{}」已刪除", uk: "Системну змінну «{}» видалено", name)
    } else {
        tf!("Системная переменная «{}» сохранена; новые программы увидят её сразу", "System variable \"{}\" saved; newly started programs see it at once", zh: "系统变量“{}”已保存；新打开的程序立即能看到", tw: "系統變數「{}」已儲存；新開啟的程式立即能看到", uk: "Системну змінну «{}» збережено; нові програми побачать її одразу", name)
    })
}

/// An action with an exit-code helper (a service or a scheduled
/// task) was picked: administrator rights by default (one UAC
/// prompt), or directly when already elevated. Ok(true): done and
/// read back; Ok(false): accepted, still settling; Err: it did not happen.
fn run_code(op: &Op, apply: &dyn Fn() -> i32) -> Result<bool, String> {
    if winrust_common::proc::elevated() {
        return match apply() { 0 => Ok(true), 3 => Ok(false), _ => Err(failed()) };
    }
    let Some(exe) = std::env::current_exe().ok() else { return Err(failed()) };
    let owned = args_of(op);
    let args: Vec<&str> = owned.iter().map(String::as_str).collect();
    match super::elevate::execute(&exe, &args, false) {
        super::elevate::Outcome::Done(0) if verified(op) => Ok(true),
        super::elevate::Outcome::Done(3) => Ok(false),
        super::elevate::Outcome::Cancelled => Err(cancelled()),
        outcome => Err(failed_outcome(outcome)),
    }
}

pub(crate) fn service(name: &str, action: &str) -> Result<bool, String> { run_code(&Op::Service(name.into(), action.into()), &|| apply_service(name, action)) }

pub(crate) fn task(path: &str, action: &str) -> Result<bool, String> { run_code(&Op::Task(path.into(), action.into()), &|| super::tasks::apply(path, action)) }

/// Installing Windows updates: one UAC prompt into the helper, which
/// downloads and installs there. Exit code, None when cancelled.
pub(crate) fn install_updates(picked: bool, ids: &[String]) -> Option<u32> {
    let exe = std::env::current_exe().ok()?;
    let owned = args_of(&Op::Wu(picked, ids.to_vec()));
    let args: Vec<&str> = owned.iter().map(String::as_str).collect();
    match super::elevate::execute(&exe, &args, false) {
        super::elevate::Outcome::Done(code) => Some(code),
        super::elevate::Outcome::Cancelled => None,
        // internal codes the helper never returns: 5 launch refused, 6 timeout
        super::elevate::Outcome::LaunchFailed(_) => Some(5),
        super::elevate::Outcome::TimedOut => Some(6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_the_allowlisted_actions_parse() {
        assert_eq!(parse(&args(&["remote", "1"])), Some(Op::Remote(true)));
        assert_eq!(parse(&args(&["developer", "AllowDevelopmentWithoutDevLicense", "1"])), Some(Op::Unlock("AllowDevelopmentWithoutDevLicense".into(), true)));
        assert_eq!(parse(&args(&["fast-startup", "0", "--sid", "S-1-5-21-1"])), Some(Op::FastStartup(false)));
        assert_eq!(parse(&args(&["startup", "0", "SecurityHealth"])), Some(Op::Startup("SecurityHealth".into(), false)));
        assert_eq!(parse(&args(&["env", "Path", r"C:\bin;%SystemRoot%"])), Some(Op::Env("Path".into(), r"C:\bin;%SystemRoot%".into())));
        assert_eq!(parse(&args(&["env", "Path", ""])), Some(Op::Env("Path".into(), String::new())));
        assert_eq!(parse(&args(&["wu", "1", "{12345678-1234-1234-1234-1234567890AB}"])).map(|op| matches!(op, Op::Wu(true, _))), Some(true));
        for bad in [
            args(&[]),
            args(&["remote", "2"]),
            args(&["remote", "1", "extra"]),
            args(&["startup", "1", ""]),
            args(&["env", "A=B", "x"]),
            args(&["wu", "1", "not-an-id"]),
            args(&["service", "restart", "Spooler"]),
            args(&["service", "stop", ""]),
            args(&["service", "stop", r"a\b"]),
            args(&["task", "delete", r"\WinRust\topbar"]),
            args(&["task", "run", "topbar"]),
            args(&["task", "run", r"\..\evil"]),
            args(&["task", "run", r"\a\\b"]),
            args(&["developer", "AllowAllTrustedApps", "2"]),
            args(&["developer", "SomethingElse", "1"]),
            args(&["shell", "calc"]),
        ] {
            assert_eq!(parse(&bad), None, "{bad:?}");
        }
        assert_eq!(run_cli(&args(&["remote", "2"])), 2);
    }

    #[test]
    fn helper_arguments_round_trip_through_parse() {
        for op in [Op::Remote(true), Op::Startup("My App".into(), false), Op::Env("Path".into(), String::new()), Op::Service("Spooler".into(), "delayed-auto".into()), Op::Task(r"\Microsoft\Windows\Defrag\ScheduledDefrag".into(), "disable".into()), Op::Unlock("AllowAllTrustedApps".into(), false)] {
            let owned = args_of(&op);
            assert_eq!(parse(&owned[1..]), Some(op));
        }
    }
}
