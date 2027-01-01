//! Settings actions that write HKLM (Remote Desktop, a machine startup
//! entry, Fast Startup, a system environment variable, a service's
//! start/stop/start type through the SCM) and installing
//! Windows updates: Settings itself stays unelevated so per-user settings
//! never land in another administrator's account, and a click on one of
//! these asks for administrator rights by default — one UAC prompt into
//! this exe again (`--admin …`, an allowlist: the helper takes nothing
//! else), then the result is read back before it is shown as done.
//! Already elevated, the write happens directly with no prompt. Saying
//! no at the prompt changes nothing and is said out loud.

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
}

/// The service actions the helper takes; anything else is refused.
const SERVICE_ACTIONS: [&str; 6] = ["start", "stop", "auto", "delayed-auto", "demand", "disabled"];

/// A service name as the SCM spells it (no path separators or controls).
fn valid_service_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 256 && !name.chars().any(|c| c.is_control() || c == '/' || c == '\\')
}

fn bit(s: &str) -> Option<bool> {
    match s {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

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
        [op, on, name] if op == "startup" && !name.is_empty() && name.len() <= 512 => {
            bit(on).map(|on| Op::Startup(name.clone(), on))
        }
        [op, name, value] if op == "env" && super::env_vars::valid_name(name) && value.chars().count() <= 2047 => {
            Some(Op::Env(name.clone(), value.clone()))
        }
        [op, picked, ids @ ..] if op == "wu" && ids.len() <= 64 && ids.iter().all(|id| valid_update_id(id)) => {
            bit(picked).map(|picked| Op::Wu(picked, ids.to_vec()))
        }
        [op, action, name] if op == "service" && SERVICE_ACTIONS.contains(&action.as_str()) && valid_service_name(name) => {
            Some(Op::Service(name.clone(), action.clone()))
        }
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
    }
}

/// The stored name of a machine startup entry (any case), so the helper
/// only ever flips the flag of an entry that really is in the Run key.
fn machine_startup_name(name: &str) -> Option<String> {
    sys::value_names(HKEY_LOCAL_MACHINE, RUN).into_iter().find(|n| n.eq_ignore_ascii_case(name))
}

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
    }
}

/// A service action in the process that holds administrator rights:
/// 0 done and read back, 3 accepted but still starting/stopping after
/// the wait, 1 refused or failed. Start/stop are waited for (up to
/// about 15 s) so "done" means the state really changed.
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
/// Exit code: 0 done and read back, 1 refused/failed, 2 invalid
/// arguments, 3 some updates were not installed (wu) or a service is
/// still starting/stopping.
pub(crate) fn run_cli(args: &[String]) -> i32 {
    let Some(op) = parse(args) else { return 2 };
    if let Op::Wu(picked, ids) = &op {
        return crate::wu::install_cli(*picked, ids);
    }
    if let Op::Service(name, action) = &op {
        return apply_service(name, action);
    }
    i32::from(!(write(&op) && verified(&op)))
}

fn cancelled() -> String {
    t!("Запрос прав администратора отменён, настройка не изменена; нажмите ещё раз, чтобы запросить снова.", "Administrator prompt cancelled, the setting was not changed; click again to request rights again.", zh: "已取消管理员确认，设置没有修改；再点一次会重新请求权限。", tw: "已取消系統管理員確認，設定沒有修改；再點一次會重新請求權限。", uk: "Запит прав адміністратора скасовано, налаштування не змінено; натисніть ще раз, щоб запитати знову.").into()
}
fn failed() -> String {
    t!("Не удалось изменить настройку даже с правами администратора.", "Could not change the setting even with administrator rights.", zh: "即使有管理员权限也没改成，请重试。", tw: "即使有系統管理員權限也沒改成，請重試。", uk: "Не вдалося змінити налаштування навіть із правами адміністратора.").into()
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
        _ => Some(failed()),
    }
}

/// The Remote Desktop switch was clicked; Some(message) when it did not happen.
pub(crate) fn remote(on: bool) -> Option<String> {
    run(Op::Remote(on))
}

/// A machine (HKLM) startup entry was clicked; Err(message) when it did not happen.
pub(crate) fn startup(name: &str, on: bool) -> Result<(), String> {
    run(Op::Startup(name.into(), on)).map_or(Ok(()), Err)
}

/// The Fast Startup switch was clicked; Some(message) when it did not happen.
pub(crate) fn fast_startup(on: bool) -> Option<String> {
    run(Op::FastStartup(on))
}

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

/// A service action was picked: administrator rights by default (one
/// UAC prompt), or directly when already elevated. Ok(true): done and
/// read back; Ok(false): accepted, still starting/stopping;
/// Err(message): it did not happen.
pub(crate) fn service(name: &str, action: &str) -> Result<bool, String> {
    if winrust_common::proc::elevated() {
        return match apply_service(name, action) {
            0 => Ok(true),
            3 => Ok(false),
            _ => Err(failed()),
        };
    }
    let Some(exe) = std::env::current_exe().ok() else { return Err(failed()) };
    let owned = args_of(&Op::Service(name.into(), action.into()));
    let args: Vec<&str> = owned.iter().map(String::as_str).collect();
    match super::elevate::execute(&exe, &args, false) {
        super::elevate::Outcome::Done(0) if verified(&Op::Service(name.into(), action.into())) => Ok(true),
        super::elevate::Outcome::Done(3) => Ok(false),
        super::elevate::Outcome::Cancelled => Err(cancelled()),
        _ => Err(failed()),
    }
}

/// Installing Windows updates from the unelevated window: one UAC prompt
/// into the helper, which downloads and installs there. The exit code
/// of `run_cli` (0 all, 3 some not, 1 failed), None when cancelled.
pub(crate) fn install_updates(picked: bool, ids: &[String]) -> Option<u32> {
    let exe = std::env::current_exe().ok()?;
    let owned = args_of(&Op::Wu(picked, ids.to_vec()));
    let args: Vec<&str> = owned.iter().map(String::as_str).collect();
    match super::elevate::execute(&exe, &args, false) {
        super::elevate::Outcome::Done(code) => Some(code),
        super::elevate::Outcome::Cancelled => None,
        super::elevate::Outcome::Failed => Some(1),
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
            args(&["shell", "calc"]),
        ] {
            assert_eq!(parse(&bad), None, "{bad:?}");
        }
        assert_eq!(run_cli(&args(&["remote", "2"])), 2);
    }

    #[test]
    fn helper_arguments_round_trip_through_parse() {
        for op in [Op::Remote(true), Op::Startup("My App".into(), false), Op::Env("Path".into(), String::new()), Op::Service("Spooler".into(), "delayed-auto".into())] {
            let owned = args_of(&op);
            assert_eq!(parse(&owned[1..]), Some(op));
        }
    }
}
