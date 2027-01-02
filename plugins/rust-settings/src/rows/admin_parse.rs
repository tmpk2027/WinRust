//! The `--admin` helper's allowlist grammar: parsing its arguments and
//! building them back. Anything outside the allowlist parses to None.

use super::admin_opts::Op;

/// The service actions the helper takes; anything else is refused.
pub(crate) const SERVICE_ACTIONS: [&str; 6] = ["start", "stop", "auto", "delayed-auto", "demand", "disabled"];

/// The scheduled-task actions the helper takes; anything else is refused.
pub(crate) const TASK_ACTIONS: [&str; 4] = ["run", "stop", "enable", "disable"];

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
/// A result-file path this helper may write: `result-<pid>-<stamp>.txt`
/// inside a `WinRust\wu` folder (rows/elevate.rs prepare_result), nothing
/// else — an elevated write must not follow an arbitrary command-line path.
fn valid_result_file(path: &str) -> bool {
    let p = std::path::Path::new(path);
    let name_ok = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
        n.strip_prefix("result-").and_then(|r| r.strip_suffix(".txt"))
            .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
    });
    let dir_ok = p.parent().is_some_and(|d| {
        d.file_name().is_some_and(|n| n == "wu")
            && d.parent().and_then(|g| g.file_name()).is_some_and(|n| n == "WinRust")
    });
    name_ok && dir_ok && !path.contains("..")
}

pub(crate) fn parse(args: &[String]) -> Option<Op> {
    // trailing --sid / --result-file (elevate.rs) are not part of the request
    let mut detail = None;
    let mut args = args;
    loop {
        match args {
            [.., flag, value] if flag == "--sid" => args = &args[..args.len() - 2],
            [.., flag, value] if flag == "--result-file" && detail.is_none() => {
                if !valid_result_file(value) {
                    return None;
                }
                detail = Some(std::path::PathBuf::from(value));
                args = &args[..args.len() - 2];
            }
            _ => break,
        }
    }
    match args {
        [op, on] if op == "remote" => bit(on).map(Op::Remote),
        [op, on] if op == "fast-startup" => bit(on).map(Op::FastStartup),
        [op, on, name] if op == "startup" && !name.is_empty() && name.len() <= 512 => bit(on).map(|on| Op::Startup(name.clone(), on)),
        [op, name, value] if op == "env" && super::env_vars::valid_name(name) && value.chars().count() <= 2047 => Some(Op::Env(name.clone(), value.clone())),
        [op, picked, ids @ ..] if op == "wu" && ids.len() <= 64 && ids.iter().all(|id| valid_update_id(id)) => bit(picked).map(|picked| Op::Wu(picked, ids.to_vec(), detail)),
        [op, action, name] if op == "service" && SERVICE_ACTIONS.contains(&action.as_str()) && valid_service_name(name) => Some(Op::Service(name.clone(), action.clone())),
        [op, action, path] if op == "task" && TASK_ACTIONS.contains(&action.as_str()) && valid_task_path(path) => Some(Op::Task(path.clone(), action.clone())),
        [op, on] if op == "auto-timezone" => bit(on).map(Op::AutoTimezone),
        [op, name, on] if op == "developer" && [super::developer::DEV, super::developer::SIDELOAD].contains(&name.as_str()) => bit(on).map(|on| Op::Unlock(name.clone(), on)),
        _ => None,
    }
}

pub(crate) fn args_of(op: &Op) -> Vec<String> {
    let b = |on: bool| if on { "1".into() } else { "0".into() };
    match op {
        Op::Remote(on) => vec!["--admin".into(), "remote".into(), b(*on)],
        Op::FastStartup(on) => vec!["--admin".into(), "fast-startup".into(), b(*on)],
        Op::Startup(name, on) => vec!["--admin".into(), "startup".into(), b(*on), name.clone()],
        Op::Env(name, value) => vec!["--admin".into(), "env".into(), name.clone(), value.clone()],
        Op::Wu(picked, ids, _) => {
            let mut v = vec!["--admin".into(), "wu".into(), b(*picked)];
            v.extend(ids.iter().cloned());
            v
        }
        Op::Service(name, action) => vec!["--admin".into(), "service".into(), action.clone(), name.clone()],
        Op::Task(path, action) => vec!["--admin".into(), "task".into(), action.clone(), path.clone()],
        Op::Unlock(name, on) => vec!["--admin".into(), "developer".into(), name.clone(), b(*on)],
        Op::AutoTimezone(on) => vec!["--admin".into(), "auto-timezone".into(), b(*on)],
    }
}

