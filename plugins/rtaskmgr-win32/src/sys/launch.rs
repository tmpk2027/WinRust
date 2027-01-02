use std::ptr::null_mut;
use winapi::um::{
    errhandlingapi::GetLastError,
    handleapi::CloseHandle,
    winnt::{HANDLE, PROCESS_QUERY_LIMITED_INFORMATION, TOKEN_ELEVATION_TYPE, TokenElevationTypeLimited},
};
use super::{wide, process::with_proc};

#[link(name = "shell32")]
unsafe extern "system" {
    fn IsUserAnAdmin() -> i32;
}

// ---------- администратор ----------
pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

fn elevation_type() -> Option<TOKEN_ELEVATION_TYPE> {
    use winapi::um::{processthreadsapi::{GetCurrentProcess, OpenProcessToken}, securitybaseapi::GetTokenInformation, winnt::{TOKEN_QUERY, TokenElevationType}};
    let mut token = null_mut();
    let mut kind: TOKEN_ELEVATION_TYPE = 0;
    let mut len = 0;
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let ok = GetTokenInformation(token, TokenElevationType, (&mut kind as *mut TOKEN_ELEVATION_TYPE).cast(), size_of::<TOKEN_ELEVATION_TYPE>() as u32, &mut len);
        CloseHandle(token);
        (ok != 0).then_some(kind)
    }
}

// For a standard user "Highest" starts another standard instance, which would request the task again.
fn can_elevate_via_task(kind: Option<TOKEN_ELEVATION_TYPE>) -> bool {
    kind == Some(TokenElevationTypeLimited)
}

/// The task definition as text: `schtasks /query /xml` prints UTF-16, a redirected copy may be UTF-8.
fn decode_task_xml(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.get(1) == Some(&0) {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Will running the `rtaskmgr` task really start *this* exe elevated? A per-user install registers
/// the task LeastPrivilege (a user-writable exe must not run highest), so trusting it blindly made
/// every launch hand over to another unelevated copy, which handed over again: no window ever
/// opened. Only a HighestAvailable task pointing at this very exe may be trusted; anything else
/// opens unelevated right here (the menu still offers "Restart as administrator").
fn task_will_elevate(xml: &str, exe: &str) -> bool {
    let norm = |p: &str| expand(p.trim().trim_matches('"')).replace('/', "\\").to_lowercase();
    // every principal and every action, not just the first of each: a
    // second LeastPrivilege principal or a second command must not ride
    // along on the first one's check, and no arguments may be smuggled
    let all = |tag: &str| {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        let mut out = vec![];
        let mut rest = xml;
        while let Some(i) = rest.find(&open) {
            let Some(j) = rest[i + open.len()..].find(&close) else { break };
            out.push(rest[i + open.len()..i + open.len() + j].trim());
            rest = &rest[i + open.len() + j + close.len()..];
        }
        out
    };
    let levels = all("RunLevel");
    let commands = all("Command");
    !levels.is_empty() && levels.iter().all(|l| *l == "HighestAvailable")
        && commands.len() == 1 && norm(&xml_unescape(commands[0])) == norm(exe)
        && all("Arguments").iter().all(|a| a.is_empty())
}

/// Only a legacy Program Files copy may have a HighestAvailable task worth asking about; a
/// per-user copy opens at once, without spawning schtasks on every launch.
fn under_program_files(exe: &str, dirs: &[Option<String>]) -> bool {
    let exe = exe.replace('/', "\\").to_lowercase();
    dirs.iter().flatten().any(|d| {
        let d = d.trim_end_matches('\\').replace('/', "\\").to_lowercase();
        !d.is_empty() && exe.starts_with(&format!("{d}\\"))
    })
}

/// Запускает задачу `rtaskmgr` только для администратора с ограниченным токеном, и только если она
/// правда поднимет этот же exe (см. `task_will_elevate`).
pub fn run_elevated_task() -> bool {
    use std::os::windows::process::CommandExt;
    if !can_elevate_via_task(elevation_type()) {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let pf = [std::env::var("ProgramFiles").ok(), std::env::var("ProgramFiles(x86)").ok()];
    if !under_program_files(&exe.to_string_lossy(), &pf) {
        return false;
    }
    let schtasks = winrust_common::launch::system_program("schtasks");
    let query = super::run_output_timeout(std::process::Command::new(&schtasks).args(["/query", "/tn", "rtaskmgr", "/xml"]).creation_flags(0x0800_0000), 10);
    let trusted = query.is_some_and(|o| o.success && task_will_elevate(&decode_task_xml(&o.stdout), &exe.to_string_lossy()));
    // schtasks succeeding is not a window: only hand over when the
    // elevated copy's window really appears, else the caller falls
    // back (UAC once, or unelevated) instead of opening nothing
    trusted && super::run_output_timeout(std::process::Command::new(&schtasks).args(["/run", "/tn", "rtaskmgr"]).creation_flags(0x0800_0000), 10).is_some_and(|o| o.success)
        && crate::single::wait_window(5000)
}

/// The arguments as one command-line tail for an elevated relaunch: an IFEO start passes
/// the stock taskmgr.exe path first, and it may contain spaces.
pub fn quote_args(args: &[String]) -> String {
    args.iter().map(|a| if a.is_empty() || a.contains([' ', '"']) { format!("\"{}\"", a.replace('"', "\\\"")) } else { a.clone() }).collect::<Vec<_>>().join(" ")
}

/// Запускает себя заново с запросом UAC и аргументами `args`. true — пользователь согласился.
pub fn relaunch_as_admin(args: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let (verb, path, params) = (wide("runas"), wide(&exe.to_string_lossy()), wide(args));
    unsafe { winapi::um::shellapi::ShellExecuteW(null_mut(), verb.as_ptr(), path.as_ptr(), params.as_ptr(), std::ptr::null(), 1) as usize > 32 }
}

/// The Properties window of a file.
pub fn properties(path: &str) {
    use winapi::um::{shellapi::{SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW, ShellExecuteExW}, winuser::SW_SHOW};
    let (verb, file) = (wide("properties"), wide(path));
    unsafe {
        let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
        i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = SEE_MASK_INVOKEIDLIST;
        (i.lpVerb, i.lpFile, i.nShow) = (verb.as_ptr(), file.as_ptr(), SW_SHOW);
        ShellExecuteExW(&mut i);
    }
}

// ---------- системный диспетчер задач ----------

/// Запуск через IFEO: Windows передаёт первым аргументом путь к taskmgr.exe, дальше — его собственные аргументы
/// (например `/0 /startup` из «Параметров»). Возвращает эти аргументы; None — нас запустили напрямую.
pub fn taskmgr_args(args: &[String]) -> Option<String> {
    let first = args.first()?;
    first.to_lowercase().trim_matches('"').ends_with("taskmgr.exe").then(|| args[1..].join(" "))
}

/// Создаёт процесс под отладкой и сразу отпускает: такой запуск проходит мимо IFEO "Debugger".
/// Возвращает (дескриптор процесса, код ошибки CreateProcess).
pub(super) fn spawn_past_ifeo(exe: &str, cmdline: &str) -> Result<HANDLE, u32> {
    use winapi::um::{debugapi::DebugActiveProcessStop, processthreadsapi::*, winbase::{DEBUG_ONLY_THIS_PROCESS, DebugSetProcessKillOnExit}};
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let mut cmd = wide(cmdline);
        let ok = CreateProcessW(wide(exe).as_ptr(), cmd.as_mut_ptr(), null_mut(), null_mut(), 0, DEBUG_ONLY_THIS_PROCESS, null_mut(), null_mut(), &mut si, &mut pi);
        if ok == 0 {
            return Err(GetLastError());
        }
        DebugSetProcessKillOnExit(0); // our exit must not take it down
        DebugActiveProcessStop(pi.dwProcessId);
        CloseHandle(pi.hThread);
        Ok(pi.hProcess)
    }
}

/// Открывает настоящий диспетчер задач Windows (обходя наш собственный IFEO-перехват, иначе снова запустились бы мы).
/// Без прав администратора Taskmgr.exe не стартует (ERROR_ELEVATION_REQUIRED): тогда просим UAC для себя
/// с `--real-taskmgr` и делаем это уже оттуда; `elevate` = false не даёт этому зациклиться.
pub fn start_real_taskmgr(args: &str, elevate: bool) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let exe = format!(r"{root}\System32\Taskmgr.exe");
    match spawn_past_ifeo(&exe, &format!("\"{exe}\" {args}")) {
        Ok(h) => {
            unsafe { CloseHandle(h) };
            true
        }
        Err(740) if elevate => relaunch_as_admin(&format!("--real-taskmgr {args}")),
        Err(_) => false,
    }
}


/// Запускает команду так, как её ввели: сначала целой командной строкой (аргументы сохраняются),
/// при неудаче — через ShellExecute (URL, документы, ассоциации, переменные окружения).
/// Окно «Выполнить» самого проводника здесь не используется: оно живёт в отдельном COM-процессе
/// explorer.exe, который после закрытия диалога висит ещё десятки секунд (своё время жизни COM-сервера).
pub fn run_task(cmd: &str) -> bool {
    use winapi::um::processthreadsapi::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
    let cmd = &expand(cmd.trim());
    if cmd.is_empty() {
        return false;
    }
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let mut line = wide(cmd);
        let ok = CreateProcessW(std::ptr::null(), line.as_mut_ptr(), null_mut(), null_mut(), 0, 0, null_mut(), null_mut(), &mut si, &mut pi) != 0;
        if ok {
            CloseHandle(pi.hProcess);
            CloseHandle(pi.hThread);
            return true;
        }
        let open = |file: &str, args: &str| {
            let (op, file, args) = (wide("open"), wide(file), wide(args));
            winapi::um::shellapi::ShellExecuteW(null_mut(), op.as_ptr(), file.as_ptr(), args.as_ptr(), std::ptr::null(), 1) as usize > 32
        };
        // "chrome https://…": only the shell knows where such a program is (App Paths), and it wants its arguments apart
        open(cmd, "") || split_args(cmd).is_some_and(|(file, args)| open(file, args))
    }
}

/// The program and its arguments, when there are any.
fn split_args(cmd: &str) -> Option<(&str, &str)> {
    let (file, args) = match cmd.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?,
        None => cmd.split_once(' ')?,
    };
    let args = args.trim();
    (!args.is_empty()).then_some((file, args))
}

/// `%VARIABLES%` put in; unknown ones stay as typed.
fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some((before, after)) = rest.split_once('%') {
        out += before;
        match after.split_once('%').and_then(|(name, tail)| Some((std::env::var(name).ok().filter(|_| !name.is_empty())?, tail))) {
            Some((value, tail)) => { out += &value; rest = tail; }
            None => { out.push('%'); rest = after; }
        }
    }
    out + rest
}

// ---------- запуск с обычными правами ----------
/// Запускает `cmdline` с токеном процесса-донора из нашего сеанса (sihost.exe: есть всегда и работает без повышения).
/// Иначе программа, закрытая профилем и запущенная обратно отсюда, унаследовала бы права администратора.
pub fn run_unelevated(donors: &[u32], cmdline: &str) -> bool {
    use winapi::um::{
        processthreadsapi::{OpenProcessToken, PROCESS_INFORMATION, ProcessIdToSessionId, STARTUPINFOW},
        securitybaseapi::DuplicateTokenEx,
        winnt::{SecurityImpersonation, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary, MAXIMUM_ALLOWED},
    };
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn CreateProcessWithTokenW(tok: HANDLE, logon: u32, app: *const u16, cmd: *mut u16, flags: u32, env: *mut std::ffi::c_void, dir: *const u16, si: *mut STARTUPINFOW, pi: *mut PROCESS_INFORMATION) -> i32;
    }
    let mut mine = 0u32;
    unsafe { ProcessIdToSessionId(std::process::id(), &mut mine) };
    for &pid in donors {
        let mut s = u32::MAX;
        if unsafe { ProcessIdToSessionId(pid, &mut s) } == 0 || s != mine {
            continue;
        }
        let ok = with_proc(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe {
            let mut tok: HANDLE = null_mut();
            if OpenProcessToken(h, TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY, &mut tok) == 0 {
                return false;
            }
            let mut prim: HANDLE = null_mut();
            let dup = DuplicateTokenEx(tok, MAXIMUM_ALLOWED, null_mut(), SecurityImpersonation, TokenPrimary, &mut prim) != 0;
            CloseHandle(tok);
            if !dup {
                return false;
            }
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = size_of::<STARTUPINFOW>() as u32;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let mut cmd = wide(cmdline);
            let r = CreateProcessWithTokenW(prim, 0, std::ptr::null(), cmd.as_mut_ptr(), 0x0400 /*CREATE_UNICODE_ENVIRONMENT*/, null_mut(), std::ptr::null(), &mut si, &mut pi) != 0;
            if r {
                CloseHandle(pi.hProcess);
                CloseHandle(pi.hThread);
            }
            CloseHandle(prim);
            r
        });
        if ok == Some(true) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_limited_split_token_can_use_the_highest_task() {
        use winapi::um::winnt::{TokenElevationTypeDefault, TokenElevationTypeFull};
        assert!(!can_elevate_via_task(Some(TokenElevationTypeDefault)));
        assert!(!can_elevate_via_task(Some(TokenElevationTypeFull)));
        assert!(!can_elevate_via_task(None));
        assert!(can_elevate_via_task(Some(TokenElevationTypeLimited)));
    }

    #[test]
    fn only_a_highest_task_for_this_exe_is_trusted_to_elevate() {
        let exe = r"C:\Program Files\rtaskmgr\rtaskmgr-win32.exe";
        let xml = |level: &str, cmd: &str| format!("<Task><Principals><Principal><RunLevel>{level}</RunLevel></Principal></Principals><Actions><Exec><Command>{cmd}</Command></Exec></Actions></Task>");
        assert!(task_will_elevate(&xml("HighestAvailable", exe), exe));
        assert!(task_will_elevate(&xml("HighestAvailable", &format!("\"{}\"", exe.to_uppercase())), exe), "quotes and case do not matter");
        // the per-user install's LeastPrivilege task: trusting it looped launches forever, no window
        assert!(!task_will_elevate(&xml("LeastPrivilege", exe), exe));
        assert!(!task_will_elevate(&xml("HighestAvailable", r"C:\Users\u\AppData\Local\Programs\rtaskmgr\rtaskmgr-win32.exe"), exe), "another copy is not this one");
        assert!(!task_will_elevate("<Task></Task>", exe));
        assert!(!task_will_elevate("", exe));
    }

    #[test]
    fn only_program_files_copies_ask_the_task() {
        let pf = [Some(r"C:\Program Files".into()), Some(r"C:\Program Files (x86)".into())];
        assert!(under_program_files(r"C:\Program Files\rtaskmgr\rtaskmgr-win32.exe", &pf));
        assert!(!under_program_files(r"C:\Users\u\AppData\Local\Programs\rtaskmgr\rtaskmgr-win32.exe", &pf));
        assert!(!under_program_files(r"C:\Program Files2\rtaskmgr-win32.exe", &pf), "a sibling folder is not Program Files");
        assert!(!under_program_files(r"C:\Program Files\rtaskmgr-win32.exe", &[None, None]));
    }

    #[test]
    fn task_xml_decodes_utf16_and_utf8() {
        let text = "<Task><RunLevel>HighestAvailable</RunLevel></Task>";
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode_task_xml(&utf16), format!("\u{FEFF}{text}"));
        assert_eq!(decode_task_xml(text.as_bytes()), text);
    }

    #[test]
    fn a_typed_line_is_split_into_program_and_arguments() {
        assert_eq!(split_args("msedge https://example.com /x"), Some(("msedge", "https://example.com /x")));
        assert_eq!(split_args(r#""C:\My Apps\a.exe"  -v"#), Some((r"C:\My Apps\a.exe", "-v")));
        assert_eq!(split_args("msedge"), None);
        assert_eq!(split_args(r#""C:\My Apps\a.exe""#), None);
    }

    #[test]
    fn a_relaunch_keeps_arguments_with_spaces_together() {
        let args = vec![r"C:\Program Files\taskmgr.exe".to_string(), "/0".into(), "/startup".into()];
        assert_eq!(quote_args(&args), r#""C:\Program Files\taskmgr.exe" /0 /startup"#);
        assert_eq!(quote_args(&[]), "");
    }

    #[test]
    fn known_variables_are_put_in() {
        let path = std::env::var("PATH").unwrap();
        assert_eq!(expand("a %PATH% b"), format!("a {path} b"));
        assert_eq!(expand("50% %no such one% %%"), "50% %no such one% %%");
    }
}
