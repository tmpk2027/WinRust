use std::ptr::null_mut;
use winapi::um::{
    handleapi::CloseHandle,
    processthreadsapi::{GetPriorityClass, OpenProcess, SetPriorityClass},
    winbase::{
        ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, GetProcessAffinityMask,
        HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
    },
    winnt::{HANDLE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION},
};

// ---------- управление процессом ----------
pub(super) fn with_proc<T>(pid: u32, access: u32, f: impl FnOnce(HANDLE) -> T) -> Option<T> {
    unsafe {
        let h = OpenProcess(access, 0, pid);
        if h.is_null() {
            return None;
        }
        let r = f(h);
        CloseHandle(h);
        Some(r)
    }
}

pub static PRIORITIES: std::sync::LazyLock<[(&'static str, u32); 5]> = std::sync::LazyLock::new(|| [
    (t!("Низкий", "Low", ja: "低", pt: "Baixa", zh: "低", es: "Baja", de: "Niedrig", fr: "Faible", tr: "Düşük", tw: "低", uk: "Низький"), IDLE_PRIORITY_CLASS),
    (t!("Ниже среднего", "Below normal", ja: "通常以下", pt: "Abaixo do normal", zh: "低于正常", es: "Por debajo de lo normal", de: "Niedriger als normal", fr: "Inférieure à la normale", tr: "Normalin altında", tw: "低於標準", uk: "Нижче середнього"), BELOW_NORMAL_PRIORITY_CLASS),
    (t!("Обычный", "Normal", ja: "通常", pt: "Normal", zh: "正常", es: "Normal", tw: "標準", ko: "기본", uk: "Звичайний"), NORMAL_PRIORITY_CLASS),
    (t!("Выше среднего", "Above normal", ja: "通常以上", pt: "Acima do normal", zh: "高于正常", es: "Por encima de lo normal", de: "Höher als normal", fr: "Supérieure à la normale", tr: "Normalin üstünde", tw: "高於標準", uk: "Вище середнього"), ABOVE_NORMAL_PRIORITY_CLASS),
    (t!("Высокий", "High", ja: "高", pt: "Alta", zh: "高", es: "Alta", de: "Hoch", fr: "Élevée", tr: "Yüksek", tw: "高", uk: "Високий"), HIGH_PRIORITY_CLASS),
]);

pub fn set_priority(pid: u32, class: u32) -> bool {
    with_proc(pid, PROCESS_SET_INFORMATION, |h| unsafe { SetPriorityClass(h, class) != 0 }).unwrap_or(false)
}

pub fn priority_name(pid: u32) -> String {
    let c = with_proc(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe { GetPriorityClass(h) }).unwrap_or(0);
    PRIORITIES.iter().find(|p| p.1 == c).map_or("—".into(), |p| p.0.into())
}

/// The image name behind a handle, lowercased file name only.
pub(super) fn image_name(h: HANDLE) -> Option<String> {
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    if unsafe { winapi::um::winbase::QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut len) } == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&path[..len as usize]);
    Some(path.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase())
}

/// Keeps a running process at `class`. Ok(true): changed now; Ok(false):
/// already there; Err: could not (gone, PID reused by another image, or no
/// rights — a persistent rule reports that once instead of failing silently).
/// Name check and set go through one handle: a PID can be reused between
/// collecting the process list and this call.
pub fn apply_priority(pid: u32, expected_name: &str, class: u32) -> Result<bool, ()> {
    with_proc(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION, |h| unsafe {
        if image_name(h).as_deref() != Some(expected_name.to_lowercase().as_str()) {
            return Err(());
        }
        let current = GetPriorityClass(h);
        if current == 0 {
            Err(())
        } else if current == class {
            Ok(false)
        } else if SetPriorityClass(h, class) != 0 {
            Ok(true)
        } else {
            Err(())
        }
    }).unwrap_or(Err(()))
}

/// `half = true` — только первая половина логических ядер, иначе все.
pub fn set_affinity(pid: u32, half: bool) -> bool {
    with_proc(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe {
        let (mut pm, mut sm) = (0usize, 0usize);
        if GetProcessAffinityMask(h, &mut pm, &mut sm) == 0 {
            return false;
        }
        let cores = sm.count_ones();
        let mask = if half && cores > 1 { first_n_bits(sm, cores / 2) } else { sm };
        SetProcessAffinityMask64(h, mask) != 0
    })
    .unwrap_or(false)
}

/// Первые n установленных бит маски.
pub(super) fn first_n_bits(mask: usize, n: u32) -> usize {
    let (mut out, mut left) = (0usize, n);
    for b in 0..usize::BITS {
        if left == 0 {
            break;
        }
        if mask >> b & 1 == 1 {
            out |= 1 << b;
            left -= 1;
        }
    }
    out
}

#[link(name = "kernel32")]
unsafe extern "system" {
    // winapi 0.3 declares the mask as a 32-bit DWORD; the real parameter is a pointer-sized DWORD_PTR
    #[link_name = "SetProcessAffinityMask"]
    pub(super) fn SetProcessAffinityMask64(h: HANDLE, mask: usize) -> i32;
}


#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(h: HANDLE) -> i32;
    fn NtResumeProcess(h: HANDLE) -> i32;
}

pub fn suspend(pid: u32, on: bool) -> bool {
    with_proc(pid, 0x0800 /*PROCESS_SUSPEND_RESUME*/, |h| unsafe {
        (if on { NtSuspendProcess(h) } else { NtResumeProcess(h) }) >= 0
    })
    .unwrap_or(false)
}


/// Режим эффективности: низкий приоритет + энергосбережение (EcoQoS). `on = false` возвращает обычный режим.
pub fn set_efficiency(pid: u32, on: bool) -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetProcessInformation(h: HANDLE, class: i32, info: *const std::ffi::c_void, size: u32) -> i32;
    }
    #[repr(C)]
    struct Throttle {
        version: u32,
        control: u32,
        state: u32,
    }
    // приоритет до включения режима: его и возвращаем
    static BEFORE: std::sync::Mutex<Vec<(u32, u32)>> = std::sync::Mutex::new(Vec::new());
    with_proc(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe {
        // control = 0 при выключении: троттлинг снова решает Windows (control = 1, state = 0 запретил бы его)
        let t = Throttle { version: 1, control: on as u32 /*EXECUTION_SPEED*/, state: on as u32 };
        let a = SetProcessInformation(h, 4 /*ProcessPowerThrottling*/, &t as *const _ as *const _, std::mem::size_of::<Throttle>() as u32) != 0;
        let mut before = BEFORE.lock().unwrap();
        let found = before.iter().position(|b| b.0 == pid);
        let old = found.map(|i| before.swap_remove(i).1);
        let class = if on {
            let now = old.unwrap_or_else(|| GetPriorityClass(h));
            before.push((pid, now));
            IDLE_PRIORITY_CLASS
        } else {
            old.filter(|&c| c != 0).unwrap_or(NORMAL_PRIORITY_CLASS)
        };
        let b = SetPriorityClass(h, class) != 0;
        a || b
    })
    .unwrap_or(false)
}


/// Учётная запись, от имени которой запущен процесс: «Пользователь» или «ДОМЕН\Пользователь» для чужих.
/// Для защищённых системных процессов токен недоступен — возвращает None (вызывающий считает их системными).
pub fn process_user(pid: u32) -> Option<String> {
    use winapi::um::{processthreadsapi::OpenProcessToken, securitybaseapi::GetTokenInformation, winbase::LookupAccountSidW, winnt::{TOKEN_QUERY, TOKEN_USER}};
    with_proc(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe {
        let mut tok: HANDLE = null_mut();
        if OpenProcessToken(h, TOKEN_QUERY, &mut tok) == 0 {
            return None;
        }
        let mut buf = [0u64; 64]; // u64: TOKEN_USER holds pointers, a byte array is not aligned for it
        let mut need = 0u32;
        let ok = GetTokenInformation(tok, 1 /*TokenUser*/, buf.as_mut_ptr() as *mut _, size_of_val(&buf) as u32, &mut need) != 0;
        CloseHandle(tok);
        if !ok {
            return None;
        }
        let sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
        let (mut nl, mut dl, mut ty) = (256u32, 256u32, 0u32);
        let (mut name, mut dom) = ([0u16; 256], [0u16; 256]);
        if LookupAccountSidW(null_mut(), sid, name.as_mut_ptr(), &mut nl, dom.as_mut_ptr(), &mut dl, &mut ty) == 0 {
            return None;
        }
        let (n, dm) = (String::from_utf16_lossy(&name[..nl as usize]), String::from_utf16_lossy(&dom[..dl as usize]));
        let local = std::env::var("COMPUTERNAME").unwrap_or_default();
        Some(if dm.is_empty() || dm.eq_ignore_ascii_case(&local) || dm.eq_ignore_ascii_case("NT AUTHORITY") { n } else { format!("{dm}\\{n}") })
    })
    .flatten()
}


/// Creation time and kernel+user CPU time (100 ns units) of a process.
pub fn process_cpu_time(pid: u32) -> Option<(u64, u64)> {
    use winapi::{shared::minwindef::FILETIME, um::processthreadsapi::GetProcessTimes};
    with_proc(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe {
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut create, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
        if GetProcessTimes(h, &mut create, &mut exit, &mut kernel, &mut user) == 0 {
            return None;
        }
        Some((filetime_u64(create), filetime_u64(kernel) + filetime_u64(user)))
    })
    .flatten()
}

pub(super) fn filetime_u64(t: winapi::shared::minwindef::FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}

/// A FILETIME creation time as Unix seconds (what sysinfo reports as
/// a process's start_time), for identity checks before ending it.
pub fn born_unix(filetime: u64) -> u64 {
    (filetime / 10_000_000).saturating_sub(11_644_473_600)
}

/// The process behind the handle is the one that was picked: same
/// creation time (within sysinfo's second rounding) and, when known,
/// the same image name. A reused PID is a different process.
pub fn same_identity(born_filetime: u64, picked_start_unix: u64, image: Option<&str>, picked_name: Option<&str>) -> bool {
    let time_ok = picked_start_unix == 0 || born_unix(born_filetime).abs_diff(picked_start_unix) <= 2;
    let name_ok = match (image, picked_name) {
        (Some(image), Some(name)) if !name.is_empty() => image.eq_ignore_ascii_case(name),
        _ => true, // unreadable image (protected): the creation time still decides
    };
    time_ok && name_ok
}

/// Ends a process and reads back that it is gone (wait up to 3 s).
/// Identity is re-read through the very handle that terminates:
/// `picked_start_unix` / `picked_name` (0 / None when unknown) must
/// still match, and a critical process is refused. Err is the Win32
/// code, classified by `winrust_common::confirm::classify` at the
/// caller: 5 unelevated = ask UAC once and retry, 5 elevated =
/// protected, 87 = already gone (or the PID was reused).
pub fn end_checked(pid: u32, picked_start_unix: u64, picked_name: Option<&str>) -> Result<(), u32> {
    use winapi::{shared::minwindef::FILETIME, um::{errhandlingapi::GetLastError, processthreadsapi::{GetProcessTimes, IsProcessCritical, TerminateProcess}, synchapi::WaitForSingleObject, winnt::{PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, SYNCHRONIZE}}};
    if pid <= 4 || pid == std::process::id() {
        return Err(5); // System/idle/ourselves: protected, never ended from here
    }
    winrust_common::mem::enable_privilege("SeDebugPrivilege"); // an administrator may end other accounts' processes, as taskkill /F does
    with_proc(pid, PROCESS_TERMINATE | SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe {
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut created, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
        let born = if GetProcessTimes(h, &mut created, &mut exit, &mut kernel, &mut user) != 0 { filetime_u64(created) } else { 0 };
        if born != 0 && !same_identity(born, picked_start_unix, image_name(h).as_deref(), picked_name) {
            return Err(87); // the picked process is gone; this PID is somebody else now
        }
        let mut critical = 0;
        if IsProcessCritical(h, &mut critical) != 0 && critical != 0 {
            return Err(5);
        }
        if TerminateProcess(h, 1) == 0 {
            // already exited between the checks and here counts as ended
            return if WaitForSingleObject(h, 0) == 0 { Ok(()) } else { Err(GetLastError()) };
        }
        if WaitForSingleObject(h, 3000) == 0 { Ok(()) } else { Err(1460) } // ERROR_TIMEOUT: still going, said as such
    })
    .unwrap_or_else(|| Err(unsafe { GetLastError() }))
}

/// Ends a process the user chose. One that has already gone (children leave with their parent) counts as ended.
#[cfg(test)]
pub fn end(pid: u32) -> bool {
    matches!(end_checked(pid, 0, None), Ok(()) | Err(87))
}

/// Ends a process and waits until it is gone, at most `ms` (not for the UI thread). Err is the Win32 error code.
pub fn end_and_wait(pid: u32, ms: u32) -> Result<(), u32> {
    use winapi::{shared::winerror::WAIT_TIMEOUT, um::{errhandlingapi::GetLastError, processthreadsapi::TerminateProcess, synchapi::WaitForSingleObject, winnt::{PROCESS_TERMINATE, SYNCHRONIZE}}};
    winrust_common::mem::enable_privilege("SeDebugPrivilege");
    with_proc(pid, PROCESS_TERMINATE | SYNCHRONIZE, |h| unsafe {
        if TerminateProcess(h, 1) == 0 {
            return if WaitForSingleObject(h, 0) == 0 { Ok(()) } else { Err(GetLastError()) };
        }
        if WaitForSingleObject(h, ms) == 0 { Ok(()) } else { Err(WAIT_TIMEOUT) }
    })
    .unwrap_or_else(|| Err(unsafe { GetLastError() }))
}
