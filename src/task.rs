//! Scheduled tasks through the Task Scheduler COM API (ITaskService): no hidden PowerShell or schtasks.exe children,
//! which antivirus heuristics read as malware persistence (#519, #546, #603).
use std::{path::Path, sync::atomic::{AtomicU64, Ordering::Relaxed}, time::Duration};
use winrust_common::tf;
use windows::Win32::Foundation::VARIANT_TRUE;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::TaskScheduler::{ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TASK_LOGON_SERVICE_ACCOUNT, TaskScheduler};
use windows::Win32::System::Variant::VARIANT;
use windows::core::BSTR;

/// When a task starts.
#[derive(Clone, Copy, PartialEq)]
pub enum When {
    /// At the user's sign-in.
    Logon,
    /// Only when something runs it (rtaskmgr re-launching itself elevated): parallel instances allowed.
    OnDemand,
}

/// Who it runs as: a user's SID with their interactive token, or None for SYSTEM.
pub struct Task<'a> {
    pub name: &'a str,
    pub exe: &'a Path,
    pub args: &'a str,
    pub user: Option<&'a str>,
    pub highest: bool,
    pub when: When,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

impl Task<'_> {
    /// The task definition. A logon task is part of the shell takeover, so it runs above normal priority (2) with an
    /// explicit zero trigger delay: the default priority 7 gives every child Low I/O priority (#486), and a logon
    /// trigger left to the scheduler's own timing can lag the sign-in by tens of seconds, which is exactly the
    /// native-taskbar flash at boot. On-demand tasks keep normal priority (4).
    pub fn xml(&self) -> String {
        let user = self.user.map(esc);
        let triggers = match (self.when, &user) {
            (When::Logon, Some(u)) => format!("<LogonTrigger><Enabled>true</Enabled><Delay>PT0S</Delay><UserId>{u}</UserId></LogonTrigger>"),
            (When::Logon, None) => "<LogonTrigger><Enabled>true</Enabled><Delay>PT0S</Delay></LogonTrigger>".into(),
            (When::OnDemand, _) => String::new(),
        };
        let principal = match &user {
            Some(u) => format!("<UserId>{u}</UserId><LogonType>InteractiveToken</LogonType>"),
            // no LogonType: the XML schema has no ServiceAccount value, Task Scheduler rejects it (0x80041318)
            None => "<UserId>S-1-5-18</UserId>".into(),
        };
        let level = if self.highest { "HighestAvailable" } else { "LeastPrivilege" };
        // StartWhenAvailable: a logon trigger the scheduler missed (service still starting) runs as soon as it can
        // instead of never; the Run key the installer also writes is the other half of that race.
        let (instances, limit, extra, priority) = match self.when {
            When::OnDemand => ("Parallel", "PT0S", "", 4),
            When::Logon => ("IgnoreNew", "PT0S", "<StartWhenAvailable>true</StartWhenAvailable>", 2),
        };
        let args = if self.args.is_empty() { String::new() } else { format!("<Arguments>{}</Arguments>", esc(self.args)) };
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><Triggers>{triggers}</Triggers><Principals><Principal id="Author">{principal}<RunLevel>{level}</RunLevel></Principal></Principals><Settings><MultipleInstancesPolicy>{instances}</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>{extra}<ExecutionTimeLimit>{limit}</ExecutionTimeLimit><Priority>{priority}</Priority></Settings><Actions Context="Author"><Exec><Command>{}</Command>{args}</Exec></Actions></Task>"#,
            esc(&self.exe.to_string_lossy())
        )
    }

    /// Creates or replaces the task in the root folder.
    pub fn register(&self) -> Result<(), String> {
        let logon = if self.user.is_some() { TASK_LOGON_INTERACTIVE_TOKEN } else { TASK_LOGON_SERVICE_ACCOUNT };
        let (name, xml) = (self.name.to_string(), self.xml());
        let label = name.clone();
        bounded(move || {
            let v = VARIANT::default();
            unsafe { root()?.RegisterTask(&BSTR::from(name.as_str()), &BSTR::from(xml.as_str()), TASK_CREATE_OR_UPDATE.0, &v, &v, logon, &v) }
                .map(|_| ())
                .map_err(|e| format!("task {name}: {e}"))
        })
        .unwrap_or_else(|| Err(stuck(&label)))
    }
}

fn root() -> Result<ITaskFolder, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // already initialized on this thread (either model) is fine
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let v = VARIANT::default();
        s.Connect(&v, &v, &v, &v).map_err(|e| e.to_string())?;
        s.GetFolder(&BSTR::from("\\")).map_err(|e| e.to_string())
    }
}

/// Task Scheduler COM calls have no timeout of their own: a hung Schedule service
/// froze the whole install (clean update stops/deletes many tasks) with no message.
/// Each call runs on its own thread with a limit. One slow answer (a busy PC, an
/// antivirus scan) must not poison every later task for the whole run, though:
/// after a timeout the service is rested for a while, then probed again, and a
/// success clears the mark. Callers fall back to the Run key meanwhile.
static COM_STUCK_UNTIL: AtomicU64 = AtomicU64::new(0);

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn bounded<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if now_secs() < COM_STUCK_UNTIL.load(Relaxed) {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    match rx.recv_timeout(Duration::from_secs(30)) {
        Ok(v) => {
            COM_STUCK_UNTIL.store(0, Relaxed);
            Some(v)
        }
        Err(_) => {
            COM_STUCK_UNTIL.store(now_secs() + 30, Relaxed);
            None
        }
    }
}

fn stuck(name: &str) -> String {
    tf!("задача {name}: планировщик заданий не ответил за 30 с (служба зависла). Перезагрузите компьютер и попробуйте снова",
        "task {name}: Task Scheduler did not answer within 30 s (its service is stuck). Restart the PC and try again",
        zh: "计划任务 {name}：任务计划服务超过 30 秒没反应（服务卡住了）。请重启电脑后再试",
        tw: "排程工作 {name}：工作排程器服務超過 30 秒沒反應（服務卡住了）。請重新啟動電腦後再試")
}

/// Starts a registered task now.
pub fn run(name: &str) -> Result<(), String> {
    let owned = name.to_string();
    bounded(move || unsafe { root()?.GetTask(&BSTR::from(owned.as_str())).and_then(|t| t.Run(&VARIANT::default())) }.map(|_| ()).map_err(|e| format!("task {owned}: {e}")))
        .unwrap_or_else(|| Err(stuck(name)))
}

/// Starts every enabled root-folder task whose name starts with `prefix`. Returns how many started.
pub fn run_prefix(prefix: &str) -> usize {
    let owned = prefix.to_string();
    bounded(move || run_prefix_inner(&owned)).unwrap_or(0)
}

fn run_prefix_inner(prefix: &str) -> usize {
    let Ok(folder) = root() else { return 0 };
    let Ok(tasks) = (unsafe { folder.GetTasks(0) }) else { return 0 };
    let count = unsafe { tasks.Count() }.unwrap_or(0);
    let mut started = 0;
    for i in 1..=count {
        let Ok(t) = (unsafe { tasks.get_Item(&VARIANT::from(i)) }) else { continue };
        let Ok(name) = (unsafe { t.Name() }) else { continue };
        if !name.to_string().starts_with(prefix) {
            continue;
        }
        if unsafe { t.Enabled() }.ok() == Some(VARIANT_TRUE) && unsafe { t.Run(&VARIANT::default()) }.is_ok() {
            started += 1;
        }
    }
    started
}

/// Ends the running copies of a task: `delete` leaves them running (#1569).
pub fn stop(name: &str) -> Result<(), String> {
    let owned = name.to_string();
    bounded(move || unsafe { root()?.GetTask(&BSTR::from(owned.as_str())).and_then(|t| t.Stop(0)) }.map_err(|e| format!("task {owned}: {e}")))
        .unwrap_or_else(|| Err(stuck(name)))
}

/// True when a task with this name (root folder, or a path like `\WinRust\Update apps`) exists.
pub fn exists(name: &str) -> bool {
    let owned = name.to_string();
    bounded(move || root().is_ok_and(|f| unsafe { f.GetTask(&BSTR::from(owned.as_str())) }.is_ok())).unwrap_or(false)
}

/// Removes a task; a missing one is not an error worth reporting (callers ignore the result).
pub fn delete(name: &str) -> Result<(), String> {
    let owned = name.to_string();
    bounded(move || unsafe { root()?.DeleteTask(&BSTR::from(owned.as_str()), 0) }.map_err(|e| format!("task {owned}: {e}")))
        .unwrap_or_else(|| Err(stuck(name)))
}

/// Stops and removes every root-folder task whose name starts with `prefix` (the per-drive
/// `rs-search-<letter>` SYSTEM tasks): a removal that leaves them behind gets its component
/// restarted at the next boot. Returns how many were removed.
pub fn stop_delete_prefix(prefix: &str) -> usize {
    let owned = prefix.to_string();
    bounded(move || stop_delete_prefix_inner(&owned)).unwrap_or(0)
}

fn stop_delete_prefix_inner(prefix: &str) -> usize {
    let Ok(folder) = root() else { return 0 };
    let Ok(tasks) = (unsafe { folder.GetTasks(0) }) else { return 0 };
    let count = unsafe { tasks.Count() }.unwrap_or(0);
    let names: Vec<String> = (1..=count)
        .filter_map(|i| unsafe { tasks.get_Item(&VARIANT::from(i)) }.ok())
        .filter_map(|t| unsafe { t.Name() }.ok().map(|n| n.to_string()))
        .filter(|n| n.starts_with(prefix))
        .collect();
    let mut removed = 0;
    for name in &names {
        let _ = root().and_then(|f| unsafe { f.GetTask(&BSTR::from(name.as_str())) }.map_err(|e| e.to_string())).and_then(|t| unsafe { t.Stop(0) }.map_err(|e| e.to_string()));
        if root().is_ok_and(|f| unsafe { f.DeleteTask(&BSTR::from(name.as_str()), 0) }.is_ok()) {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "creates a real scheduled task of the current user for a moment"]
    fn a_deleted_task_leaves_its_program_running_and_stop_ends_it() {
        let who = std::process::Command::new("whoami").args(["/user", "/fo", "csv", "/nh"]).output().unwrap();
        let sid = String::from_utf8_lossy(&who.stdout).trim().rsplit(',').next().unwrap().trim_matches('"').to_string();
        let name = format!("WinRust-test-stop-{}", std::process::id());
        let exe = std::env::temp_dir().join(format!("{name}.exe"));
        std::fs::copy(r"C:\Windows\System32\ping.exe", &exe).unwrap();
        // Windows refuses to open the exe of a running program for writing
        let running = |want: bool| (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            std::fs::OpenOptions::new().write(true).open(&exe).is_err() == want
        });
        let task = Task { name: &name, exe: &exe, args: "-n 60 127.0.0.1", user: Some(&sid), highest: false, when: When::OnDemand };
        let start = || task.register().and_then(|_| run(&name));
        let first = start().map(|_| running(true));
        let stopped = stop(&name).map(|_| running(false));
        let _ = delete(&name);
        let again = start().map(|_| running(true));
        let deleted = delete(&name).map(|_| !running(false));
        let _ = std::process::Command::new("taskkill").args(["/f", "/im", &format!("{name}.exe")]).output();
        running(false);
        let _ = std::fs::remove_file(&exe);
        assert_eq!((first, stopped), (Ok(true), Ok(true)), "stop ends the program");
        assert_eq!((again, deleted), (Ok(true), Ok(true)), "delete alone does not");
    }

    /// TASK_VALIDATE_ONLY: Task Scheduler reads the definition and registers nothing.
    /// (There is deliberately no hourly variant: the hourly automatic-update task is disabled.)
    #[test]
    fn task_scheduler_accepts_the_logon_definition() {
        use windows::Win32::System::TaskScheduler::TASK_VALIDATE_ONLY;
        let x = Task { name: "x", exe: Path::new(r"C:\x.exe"), args: "", user: None, highest: true, when: When::Logon }.xml();
        let v = VARIANT::default();
        // on success there is no task object to return, which the binding reports as an error with an S_OK code
        let check = |x: &str| match unsafe { root().unwrap().RegisterTask(&BSTR::from("WinRust-test-validate"), &BSTR::from(x), TASK_VALIDATE_ONLY.0, &v, &v, TASK_LOGON_SERVICE_ACCOUNT, &v) } {
            Err(e) if e.code().is_err() => Err(e),
            _ => Ok(()),
        };
        assert_eq!(check(&x), Ok(()));
        assert!(check(&x.replace("<Delay>PT0S</Delay>", "<Delay>")).is_err(), "a broken definition is refused");
    }

    #[test]
    fn xml_escapes_and_picks_the_settings() {
        let t = Task { name: "x", exe: Path::new(r"C:\A & B\x.exe"), args: "--overlay", user: Some("S-1-5-21-1"), highest: false, when: When::Logon };
        let x = t.xml();
        assert!(x.contains(r"<Command>C:\A &amp; B\x.exe</Command><Arguments>--overlay</Arguments>"));
        assert!(x.contains("<LogonTrigger><Enabled>true</Enabled><Delay>PT0S</Delay><UserId>S-1-5-21-1</UserId></LogonTrigger>"), "zero-delay logon trigger");
        assert!(x.contains("<LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel>"));
        assert!(x.contains("<Priority>2</Priority>") && x.contains("<StartWhenAvailable>true</StartWhenAvailable>"), "logon tasks take over at once");
        let u = Task { name: "u", exe: Path::new(r"C:\u.exe"), args: "", user: None, highest: true, when: When::OnDemand }.xml();
        assert!(u.contains("<UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel>"));
        assert!(!u.contains("<Arguments>") && !u.contains("PT1H"), "no hourly repetition anywhere");
        assert!(u.contains("<Priority>4</Priority>") && !u.contains("<Delay>"), "on-demand tasks stay normal");
        let d = Task { name: "d", exe: Path::new(r"C:\d.exe"), args: "", user: Some("S-1-5-21-1"), highest: true, when: When::OnDemand }.xml();
        assert!(d.contains("<Triggers></Triggers>") && d.contains("<MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>"));
    }
}

