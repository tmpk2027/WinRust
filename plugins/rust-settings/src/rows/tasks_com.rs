//! The Task Scheduler COM side of `tasks`: connecting, walking every
//! folder (hidden tasks included), the few-second list cache, and the
//! actions themselves (run/stop/enable/disable, waited for and read
//! back). Split from `tasks.rs` for the ADR-0001 line ceiling; the
//! page rows and the action list live there.

use std::sync::Mutex;
use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::TaskScheduler::{IRegisteredTask, ITaskFolder, ITaskService, TASK_ENUM_HIDDEN, TaskScheduler};
use windows::Win32::System::Variant::VARIANT;
use windows::core::BSTR;

#[derive(Clone)]
pub(crate) struct TaskInfo {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) state: i32,
    pub(crate) enabled: bool,
    pub(crate) next: f64,
    pub(crate) last: f64,
}

/// Task Scheduler COM calls have no timeout of their own; a hung
/// Schedule service must not freeze the page, so each call runs on
/// its own thread with a limit (the installer's `task.rs` does the same).
fn bounded<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(std::time::Duration::from_secs(15)).ok()
}

fn connect() -> Option<ITaskService> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).ok()?;
        let v = VARIANT::default();
        s.Connect(&v, &v, &v, &v).ok()?;
        Some(s)
    }
}

fn info_of(t: &IRegisteredTask) -> Option<TaskInfo> {
    unsafe {
        let name = t.Name().ok()?.to_string();
        let path = t.Path().ok()?.to_string();
        if name.is_empty() || path.is_empty() {
            return None;
        }
        Some(TaskInfo {
            state: t.State().map(|s| s.0).unwrap_or(0),
            enabled: t.Enabled().ok() == Some(VARIANT_TRUE),
            next: t.NextRunTime().unwrap_or(0.0),
            last: t.LastRunTime().unwrap_or(0.0),
            name,
            path,
        })
    }
}

fn walk(folder: &ITaskFolder, out: &mut Vec<TaskInfo>, depth: u32) {
    if depth > 16 {
        return;
    }
    unsafe {
        if let Ok(tasks) = folder.GetTasks(TASK_ENUM_HIDDEN.0) {
            for i in 1..=tasks.Count().unwrap_or(0) {
                if let Ok(t) = tasks.get_Item(&VARIANT::from(i)) {
                    if let Some(info) = info_of(&t) {
                        out.push(info);
                    }
                }
            }
        }
        if let Ok(folders) = folder.GetFolders(0) {
            for i in 1..=folders.Count().unwrap_or(0) {
                if let Ok(f) = folders.get_Item(&VARIANT::from(i)) {
                    walk(&f, out, depth + 1);
                }
            }
        }
    }
}

fn read() -> Vec<TaskInfo> {
    let mut out = bounded(|| {
        let mut out = vec![];
        if let Some(s) = connect() {
            if let Ok(root) = unsafe { s.GetFolder(&BSTR::from("\\")) } {
                walk(&root, &mut out, 0);
            }
        }
        out
    })
    .unwrap_or_default();
    out.sort_by_cached_key(|t| t.path.to_lowercase());
    out
}

/// The tasks, read again at most every few seconds.
static CACHE: Mutex<Option<(std::time::Instant, Vec<TaskInfo>)>> = Mutex::new(None);

pub(crate) fn list() -> Vec<TaskInfo> {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, list)) = &*cache {
        if at.elapsed() < std::time::Duration::from_secs(5) {
            return list.clone();
        }
    }
    let list = read();
    *cache = Some((std::time::Instant::now(), list.clone()));
    list
}

/// The list is read again at once (after an action changed a task).
pub(crate) fn forget() {
    if let Ok(mut cache) = CACHE.lock() {
        *cache = None;
    }
}

/// One task by its full path (`\Folder\Name`), read fresh.
pub(crate) fn lookup(path: &str) -> Option<TaskInfo> {
    let path = path.to_string();
    bounded(move || {
        let s = connect()?;
        info_of(&get_task(&s, &path)?)
    })
    .flatten()
}

fn get_task(s: &ITaskService, path: &str) -> Option<IRegisteredTask> {
    let cut = path.rfind('\\')?;
    let (folder, name) = if cut == 0 { ("\\", &path[1..]) } else { (&path[..cut], &path[cut + 1..]) };
    if name.is_empty() {
        return None;
    }
    unsafe { s.GetFolder(&BSTR::from(folder)).ok()?.GetTask(&BSTR::from(name)).ok() }
}

/// The task action in the process that holds administrator rights:
/// 0 done and read back, 3 accepted but not settled inside the wait,
/// 1 refused or failed (including a task that does not exist).
pub(crate) fn apply(path: &str, action: &str) -> i32 {
    let (path, action) = (path.to_string(), action.to_string());
    bounded(move || apply_inner(&path, &action)).unwrap_or(1)
}

fn apply_inner(path: &str, action: &str) -> i32 {
    let Some(s) = connect() else { return 1 };
    let Some(t) = get_task(&s, path) else { return 1 };
    let Some(before) = info_of(&t) else { return 1 };
    let poll = |want: &dyn Fn(&TaskInfo) -> bool, rounds: u32| -> i32 {
        for _ in 0..rounds {
            if let Some(now) = info_of(&t) {
                if want(&now) {
                    return 0;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        3
    };
    unsafe {
        match action {
            "enable" | "disable" => {
                let on = action == "enable";
                if before.enabled == on {
                    return 0;
                }
                if t.SetEnabled(if on { VARIANT_TRUE } else { VARIANT_FALSE }).is_err() {
                    return 1;
                }
                i32::from(info_of(&t).is_none_or(|now| now.enabled != on))
            }
            "run" => {
                if !before.enabled || t.Run(&VARIANT::default()).is_err() {
                    return 1;
                }
                // queued/running, or already finished with a newer last-run stamp
                poll(&|now| matches!(now.state, 2 | 4) || now.last > before.last, 20)
            }
            "stop" => {
                if !matches!(before.state, 2 | 4) {
                    return 0;
                }
                if t.Stop(0).is_err() {
                    return 1;
                }
                poll(&|now| !matches!(now.state, 2 | 4), 60)
            }
            _ => 1,
        }
    }
}

/// Read back after the helper reported done: enable/disable and stop
/// have a state to check; a run may already be over, so its helper
/// exit code (which waited for queued/running or a newer stamp) stands.
pub(crate) fn verified(path: &str, action: &str) -> bool {
    match action {
        "enable" => lookup(path).is_some_and(|t| t.enabled),
        "disable" => lookup(path).is_some_and(|t| !t.enabled),
        "stop" => lookup(path).is_some_and(|t| !matches!(t.state, 2 | 4)),
        _ => lookup(path).is_some(),
    }
}

