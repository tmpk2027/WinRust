//! Services (batch 3), at the end of Devices & printers: the real Win32
//! service list from the Service Control Manager
//! (`EnumServicesStatusExW`, state and start type read per service, the
//! list cached for a few seconds like the printers). Clicking a service
//! opens its action list: start or stop (stopping asks twice, so a stray
//! click cannot take a system service down) and the start type
//! (automatic / delayed / manual / disabled). Every action goes through
//! `admin_opts`: Settings stays unelevated, the click requests
//! administrator rights by default, and the result is read back before
//! it is reported done; a service still starting or stopping after the
//! wait is reported as such, never as done. Dependencies, recovery
//! actions and the log-on account stay in the Windows services console,
//! a labelled jump in the device-management section above.

use super::*;
use std::sync::Mutex;
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, EnumServicesStatusExW, OpenSCManagerW, OpenServiceW, QueryServiceConfig2W, QueryServiceConfigW,
    ENUM_SERVICE_STATUS_PROCESSW, QUERY_SERVICE_CONFIGW, SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_CONNECT,
    SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START, SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
    SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_QUERY_CONFIG, SERVICE_STATE_ALL,
    SERVICE_WIN32,
};

#[derive(Clone)]
pub(crate) struct Svc {
    pub(crate) name: String,
    pub(crate) display: String,
    pub(crate) state: u32,
    pub(crate) mode: Option<&'static str>,
}

/// The start modes in picker order, spelled as `winrust_common::svc` spells them.
const MODES: [&str; 4] = ["auto", "delayed-auto", "demand", "disabled"];

/// The action picker entry `i` means for a service in `state`: entry 0
/// starts a stopped service or stops a running/paused one (None while
/// it is already starting or stopping), entries 1..=4 set the start type.
pub(crate) fn action_for(state: u32, i: usize) -> Option<&'static str> {
    match i {
        0 => match state {
            1 => Some("start"),       // SERVICE_STOPPED
            4 | 7 => Some("stop"),    // SERVICE_RUNNING / SERVICE_PAUSED
            _ => None,
        },
        1..=4 => Some(MODES[i - 1]),
        _ => None,
    }
}

/// The picker entry of a start mode (entry 0 is start/stop), for marking
/// the current one; None when the mode could not be read.
pub(crate) fn mode_entry(mode: Option<&str>) -> Option<usize> {
    MODES.iter().position(|m| Some(*m) == mode).map(|i| i + 1)
}

fn state_text(state: u32) -> String {
    match state {
        1 => t!("остановлена", "stopped", zh: "已停止", tw: "已停止", uk: "зупинено").into(),
        2 => t!("запускается", "starting", zh: "正在启动", tw: "正在啟動", uk: "запускається").into(),
        3 => t!("останавливается", "stopping", zh: "正在停止", tw: "正在停止", uk: "зупиняється").into(),
        4 => t!("работает", "running", zh: "运行中", tw: "執行中", uk: "працює").into(),
        7 => t!("на паузе", "paused", zh: "已暂停", tw: "已暫停", uk: "на паузі").into(),
        other => tf!("состояние {}", "state {}", zh: "状态 {}", tw: "狀態 {}", uk: "стан {}", other),
    }
}

fn mode_text(mode: Option<&str>) -> String {
    match mode {
        Some("auto") => t!("автоматически", "automatic", zh: "自动", tw: "自動", uk: "автоматично").into(),
        Some("delayed-auto") => t!("автоматически (отложенный запуск)", "automatic (delayed start)", zh: "自动（延迟启动）", tw: "自動（延遲啟動）", uk: "автоматично (відкладений запуск)").into(),
        Some("demand") => t!("вручную", "manual", zh: "手动", tw: "手動", uk: "вручну").into(),
        Some("disabled") => t!("отключена", "disabled", zh: "已禁用", tw: "已停用", uk: "вимкнено").into(),
        _ => t!("тип запуска неизвестен", "start type unknown", zh: "启动类型未知", tw: "啟動類型未知", uk: "тип запуску невідомий").into(),
    }
}

fn text(p: windows_sys::core::PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    unsafe {
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

/// One service's start mode through the already open SCM handle, the
/// same reading as `winrust_common::svc::start_mode` without reopening
/// the SCM for every service in the list.
fn mode_of(scm: SC_HANDLE, name: &str) -> Option<&'static str> {
    unsafe {
        let s = OpenServiceW(scm, wide(name).as_ptr(), SERVICE_QUERY_CONFIG);
        if s.is_null() {
            return None;
        }
        let mut need = 0u32;
        QueryServiceConfigW(s, std::ptr::null_mut(), 0, &mut need);
        let mut buf = vec![0u64; need as usize / 8 + 1]; // u64: QUERY_SERVICE_CONFIGW holds pointers
        let cfg = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
        let mode = if QueryServiceConfigW(s, cfg, (buf.len() * 8) as u32, &mut need) == 0 {
            None
        } else {
            match (*cfg).dwStartType {
                SERVICE_AUTO_START => {
                    let mut d = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: 0 };
                    let ok = QueryServiceConfig2W(s, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, (&mut d as *mut SERVICE_DELAYED_AUTO_START_INFO).cast(), size_of::<SERVICE_DELAYED_AUTO_START_INFO>() as u32, &mut need) != 0;
                    Some(if ok && d.fDelayedAutostart != 0 { "delayed-auto" } else { "auto" })
                }
                SERVICE_DEMAND_START => Some("demand"),
                SERVICE_DISABLED => Some("disabled"),
                _ => None,
            }
        };
        CloseServiceHandle(s);
        mode
    }
}

fn read() -> Vec<Svc> {
    let mut out: Vec<Svc> = vec![];
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE);
        if scm.is_null() {
            return out;
        }
        let (mut need, mut count, mut resume) = (0u32, 0u32, 0u32);
        loop {
            EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, std::ptr::null_mut(), 0, &mut need, &mut count, &mut resume, std::ptr::null());
            let mut buf = vec![0u64; need as usize / 8 + 8192]; // slack: services can appear between the two calls
            let ok = EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut need, &mut count, &mut resume, std::ptr::null());
            if count == 0 {
                break;
            }
            let entries = std::slice::from_raw_parts(buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), count as usize);
            for e in entries {
                let name = text(e.lpServiceName);
                if name.is_empty() {
                    continue;
                }
                let display = text(e.lpDisplayName);
                out.push(Svc { display: if display.is_empty() { name.clone() } else { display }, state: e.ServiceStatusProcess.dwCurrentState, mode: None, name });
            }
            if ok != 0 || resume == 0 {
                break;
            }
        }
        for svc in &mut out {
            svc.mode = mode_of(scm, &svc.name);
        }
        CloseServiceHandle(scm);
    }
    out.sort_by_cached_key(|s| s.display.to_lowercase());
    out
}

/// The services, read again at most every few seconds.
static CACHE: Mutex<Option<(std::time::Instant, Vec<Svc>)>> = Mutex::new(None);

fn list() -> Vec<Svc> {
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

/// The list is read again at once (after an action changed a service).
fn forget() {
    if let Ok(mut cache) = CACHE.lock() {
        *cache = None;
    }
}

pub(crate) fn rows() -> Vec<Row> {
    let services = list();
    let mut rows = vec![Row::Header(t!("Службы", "Services", zh: "服务", tw: "服務", uk: "Служби").into())];
    if services.is_empty() {
        rows.push(Row::Info(
            t!("Службы", "Services", zh: "服务", tw: "服務", uk: "Служби").into(),
            t!("не удалось прочитать список", "the list could not be read", zh: "未能读到服务列表", tw: "未能讀到服務清單", uk: "не вдалося прочитати список").into(),
        ));
        return rows;
    }
    let running = services.iter().filter(|s| s.state == 4).count();
    rows.push(Row::Info(
        t!("Нажмите службу, чтобы запустить, остановить или сменить тип запуска", "Click a service to start it, stop it, or change its start type", zh: "点一个服务可启动、停止或改启动类型", tw: "點一個服務可啟動、停止或改啟動類型", uk: "Натисніть службу, щоб запустити, зупинити або змінити тип запуску").into(),
        tf!("всего {}, работает {}", "{} in all, {} running", zh: "共 {} 个，运行中 {} 个", tw: "共 {} 個，執行中 {} 個", uk: "усього {}, працює {}", services.len(), running),
    ));
    for s in &services {
        let value = format!("{} · {} · {}", state_text(s.state), mode_text(s.mode), s.name);
        rows.push(Row::Item(s.display.clone(), value, Cmd::Service(s.name.clone())));
    }
    rows
}

/// The service whose action list is open, and the one armed for a
/// confirming second stop choice.
static SELECTED: Mutex<Option<String>> = Mutex::new(None);
static ARMED_STOP: Mutex<Option<winrust_common::confirm::Armed>> = Mutex::new(None);

/// A service row was clicked; its action list opens next.
pub(crate) fn select(name: &str) {
    // switching the selection disarms a pending stop of another service
    if SELECTED.lock().is_ok_and(|s| s.as_deref() != Some(name)) {
        if let Ok(mut armed) = ARMED_STOP.lock() { *armed = None; }
    }
    if let Ok(mut selected) = SELECTED.lock() {
        *selected = Some(name.to_string());
    }
}

/// The selected service as it stands right now (state and start mode
/// read fresh, the display name from the cached list).
fn selected() -> Option<Svc> {
    let name = SELECTED.lock().ok()?.clone()?;
    let display = list().into_iter().find(|s| s.name == name).map(|s| s.display).unwrap_or_else(|| name.clone());
    Some(Svc { state: winrust_common::svc::state(&name)?, mode: winrust_common::svc::start_mode(&name), display, name })
}

/// The action list for the selected service and the entry of its
/// current start type.
pub(crate) fn choices() -> Option<(Vec<String>, Option<usize>)> {
    let svc = selected()?;
    let first = match action_for(svc.state, 0) {
        Some("start") => t!("Запустить", "Start", zh: "启动", tw: "啟動", uk: "Запустити").into(),
        Some(_) => t!("Остановить…", "Stop…", zh: "停止…", tw: "停止…", uk: "Зупинити…").into(),
        None => state_text(svc.state),
    };
    let mut items = vec![first];
    items.extend(MODES.iter().map(|m| mode_text(Some(m))));
    Some((items, mode_entry(svc.mode)))
}

/// Applies action-list entry `i` to the selected service; the message
/// for the bottom bar either way.
pub(crate) fn choose(i: usize) -> Option<String> {
    let svc = selected()?;
    let Some(action) = action_for(svc.state, i) else {
        return Some(tf!("«{}» уже {}; подождите и откройте список снова", "\"{}\" is already {}; wait and open the list again", zh: "“{}”正在{}，稍等再打开列表看", tw: "「{}」正在{}，稍等再開啟清單看", uk: "«{}» уже {}; зачекайте і відкрийте список знову", svc.display, state_text(svc.state)));
    };
    if matches!(action, "stop" | "disabled") {
        // one identity (service + action), 12 s: a stale or another
        // service's arm re-arms instead of confirming
        let key = winrust_common::confirm::key("service", &[&svc.name, action]);
        let mut armed = ARMED_STOP.lock().unwrap_or_else(|e| e.into_inner());
        if !winrust_common::confirm::arm(&mut armed, &key, winrust_common::confirm::now_ms()) {
            return Some(if action == "stop" {
                tf!("Ещё раз выберите «Остановить», чтобы остановить «{}»; зависящие от неё службы и функции могут перестать работать", "Choose Stop once more to stop \"{}\"; services and features that depend on it may stop working", zh: "再选一次“停止”才会停掉“{}”；依赖它的服务和功能可能跟着不能用", tw: "再選一次「停止」才會停掉「{}」；依賴它的服務和功能可能跟著不能用", uk: "Виберіть «Зупинити» ще раз, щоб зупинити «{}»; залежні служби й функції можуть перестати працювати", svc.display)
            } else {
                tf!("再选一次“已禁用”才会禁用“{}”", "Choose Disabled once more to disable \"{}\"", zh: "再选一次“已禁用”才会禁用“{}”", tw: "再選一次「已停用」才會停用「{}」", uk: "Виберіть «Вимкнено» ще раз, щоб вимкнути «{}»", svc.display)
            });
        }
    } else if let Ok(mut armed) = ARMED_STOP.lock() {
        *armed = None; // another action disarms a pending stop/disable
    }
    if action == "start" && svc.mode == Some("disabled") {
        return Some(tf!("«{}» отключена: сначала смените тип запуска на «Вручную» или «Автоматически»", "\"{}\" is disabled: change its start type to Manual or Automatic first", zh: "“{}”已被禁用：先把启动类型改成“手动”或“自动”再启动", tw: "「{}」已被停用：先把啟動類型改成「手動」或「自動」再啟動", uk: "«{}» вимкнено: спочатку змініть тип запуску на «Вручну» або «Автоматично»", svc.display));
    }
    let result = super::admin_opts::service(&svc.name, action);
    forget();
    Some(match result {
        Ok(true) => match action {
            "start" => tf!("«{}» запущена", "\"{}\" is running", zh: "“{}”已启动", tw: "「{}」已啟動", uk: "«{}» запущено", svc.display),
            "stop" => tf!("«{}» остановлена", "\"{}\" is stopped", zh: "“{}”已停止", tw: "「{}」已停止", uk: "«{}» зупинено", svc.display),
            mode => tf!("Тип запуска «{}»: {}", "Start type of \"{}\": {}", zh: "“{}”的启动类型已改为{}", tw: "「{}」的啟動類型已改為{}", uk: "Тип запуску «{}»: {}", svc.display, mode_text(Some(mode))),
        },
        Ok(false) => tf!("«{}» ещё {}; список обновится через несколько секунд", "\"{}\" is still {}; the list refreshes in a few seconds", zh: "“{}”还在{}，几秒后列表会更新", tw: "「{}」還在{}，幾秒後清單會更新", uk: "«{}» ще {}; список оновиться за кілька секунд", svc.display, state_text(if action == "start" { 2 } else { 3 })),
        Err(m) => m,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_follow_the_state() {
        assert_eq!(action_for(1, 0), Some("start"));
        assert_eq!(action_for(4, 0), Some("stop"));
        assert_eq!(action_for(7, 0), Some("stop"));
        for pending in [2, 3, 5, 6] {
            assert_eq!(action_for(pending, 0), None, "state {pending}");
        }
        assert_eq!(action_for(4, 1), Some("auto"));
        assert_eq!(action_for(1, 2), Some("delayed-auto"));
        assert_eq!(action_for(1, 3), Some("demand"));
        assert_eq!(action_for(1, 4), Some("disabled"));
        assert_eq!(action_for(1, 5), None);
    }

    #[test]
    fn the_current_start_type_is_marked() {
        assert_eq!(mode_entry(Some("auto")), Some(1));
        assert_eq!(mode_entry(Some("delayed-auto")), Some(2));
        assert_eq!(mode_entry(Some("demand")), Some(3));
        assert_eq!(mode_entry(Some("disabled")), Some(4));
        assert_eq!(mode_entry(None), None);
        assert_eq!(mode_entry(Some("boot")), None);
    }

    #[test]
    fn states_and_modes_have_words() {
        assert_eq!(state_text(4), "работает");
        assert_eq!(state_text(1), "остановлена");
        assert_eq!(state_text(9), "состояние 9");
        assert_eq!(mode_text(Some("demand")), "вручную");
        assert_eq!(mode_text(None), "тип запуска неизвестен");
    }
}
