use super::*;

pub(crate) unsafe fn win_meta(w: HWND) -> (String, HICON) {
    let mut pid = 0u32;
    GetWindowThreadProcessId(w, &mut pid);
    let now = now_ms();
    if let Some(v) = META.with_borrow(|m| m.get(&(w as usize)).filter(|e| e.0 == pid && now.saturating_sub(e.1) < meta_ttl(w as usize)).map(|e| (e.2.clone(), e.3))) {
        return v;
    }
    let aumid = match win_aumid(w) {
        id if !id.is_empty() => id,
        id if is_app_frame(&exe_of(w)) => store_frame_aumid(w, "").map_or(id, |s| s.to_lowercase()),
        // a Store/MSIX pin is matched by app id alone: ask the process when the window carries none
        id => { let p = proc_aumid(pid); if p.is_empty() { id } else { p.to_lowercase() } }
    };
    let v = (aumid.clone(), win_icon(w, &aumid));
    META.with_borrow_mut(|m| {
        if m.len() > 512 {
            m.clear(); // closed windows never leave on their own
            mac::forget_icons();
        }
        m.insert(w as usize, (pid, now, v.0.clone(), v.1));
    });
    v
}

/// A minimized window that Windows left as a caption stub on the desktop (it sits at the bottom left with its restore /
/// maximize / close buttons) goes off screen, as explorer's taskbar would have done. Restoring it is unaffected.
unsafe fn hide_stub(w: HWND) {
    let mut r: RECT = zeroed();
    if IsIconic(w) != 0 && GetWindowRect(w, &mut r) != 0 && r.left > -30000 {
        SetWindowPos(w, null_mut(), -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

/// The desktop itself minimized (by an older bar, or anything else) is a white "rs-desktop" /
/// "Program Manager" caption stub at the bottom left that no button owns: put it back under
/// everything instead of hiding it like an app's stub.
unsafe fn heal_desktop() {
    for title in ["rs-desktop", "Program Manager"] {
        let w = FindWindowW(wide("Progman").as_ptr(), wide(title).as_ptr());
        if !w.is_null() && IsIconic(w) != 0 {
            ShowWindowAsync(w, SW_RESTORE);
            SetWindowPos(w, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
    }
}

/// Whether this status tick should broadcast TaskbarCreated so apps re-register their tray icons. A tray that already
/// has some icons is not complete: at logon the system's own icons arrive at once while the apps started before the bar
/// kept theirs in Explorer's hidden tray, so the ask must not stop at the first icon (#552).
pub(crate) fn announce_due(tick: u32, icons: usize) -> bool {
    matches!(tick, 2 | 6 | 14 | 26 | 42 | 58) || (tick >= 60 && icons == 0 && tick % 60 == 2)
}

pub(crate) fn refresh() {
    refresh_windows();
    refresh_status();
}

/// The buttons: on window events (win_event) and every few seconds as a safety net.
pub(crate) fn refresh_windows() {
    unsafe { heal_desktop() };
    refresh_buttons();
    BTNS.with_borrow(|b| b.iter().flat_map(|b| &b.wins).for_each(|&w| unsafe { hide_stub(w); fit_normal(w); fit_restored(w); mac::fit_app(w) }));
}

/// Whether this tick does the full status read. Dark or locked, nobody sees the
/// battery/wifi/volume it feeds: one tick in ten keeps the state from going stale
/// (Explorer gone, tray icons dead) and the first tick after wake is a full one,
/// so nothing shown is ever more than a second old.
fn status_due(tick: u32, awake: bool) -> bool {
    awake || tick.is_multiple_of(10)
}

/// Everything polled once a second: battery, volume, wifi, explorer, dead tray icons.
pub(crate) fn refresh_status() {
    let n = TICK.get();
    TICK.set(n + 1);
    if !status_due(n, crate::awake()) {
        return;
    }
    if !quiet::on() {
        rem::check(); // a reminder that fell due pops up; with "Do not disturb" on it waits
    }
    devbat::start();
    unsafe {
        shelf::update(); // the notch's clock and apps
        shelf::retop();
        let mut p: SYSTEM_POWER_STATUS = zeroed();
        let ok = GetSystemPowerStatus(&mut p) != 0 && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100;
        BAT.set(if ok { (p.BatteryLifePercent as i32, p.ACLineStatus == 1) } else { (-1, false) });
        CHARGING.store(ok && p.BatteryFlag & 8 != 0, Relaxed);
        SAVER.store(quick::energy_saver(), Relaxed);
        poll_volume();
        let up = !find_other("Shell_TrayWnd").is_null();
        // asked again only for a new shell window: it walks the process list
        thread_local!(static SHELL: Cell<usize> = const { Cell::new(usize::MAX) });
        let shell = GetShellWindow() as usize;
        if SHELL.replace(shell) != shell {
            SHELL_EXPLORER.store(winrust_common::settings::explorer_shell(), Relaxed);
        }
        if EXPLORER_UP.swap(up, Relaxed) && !up {
            place(BAR.load(Relaxed) as HWND); // Explorer (started for Settings) is gone and took the reserved strip with it
            // icons that apps put into Explorer's (hidden) tray went with it: ask every app to register again, now with us.
            // The empty-tray check below misses this when some icons already reached the bar.
            announce();
        }
        if n % 4 == 1 {
            let pop = opt(Opt::NoToasts) == 0; // every app (WeChat, QQ, ...) pushes on the island, Explorer or not
            if pop || mac_dock() && i18n::style::glass_cfg().bell {
                notif::poll(pop); // the dock's bell counts the list either way
            }
        }
        lowbat::check(up);
        // Back off during startup, then retry once a minute only if the tray is empty.
        if announce_due(n, TAPPS.with_borrow(|t| t.len())) {
            announce();
        }
        if n.is_multiple_of(3) { read_wifi() } else { show_wifi() }
        refresh_discord();
    }
    unsafe {
        // icons of apps that died without NIM_DELETE
        let (gone, dead) = TAPPS.with_borrow_mut(|t| {
            let n = t.len();
            let mut dead = Vec::new();
            t.retain(|x| {
                let alive = IsWindow(x.hwnd) != 0;
                if !alive {
                    dead.push(x.icon);
                }
                alive
            });
            (t.len() != n, dead)
        });
        if !dead.is_empty() {
            crate::shared::destroy_icons(dead);
        }
        if gone {
            fly_refresh(); // the open overflow flyout kept drawing the dead icon until the pointer moved over it (#737)
        }
        soda_music::poll(); // place the player before syncing the fallback tray inset
        sync_host(); // kept in front of explorer's Shell_TrayWnd, over the bar
    }
    if n % 15 == 7 {
        prune_eject_icons(); // sweep leftovers from missed NIM_DELETE / pre-startup unplug events
    }
    // the device-change timer is the real trigger; this is only a slow safety net for
    // a missed one (enumerating every present device every 3 s was pure idle cost)
    if n % 60 == 32 && crate::awake() {
        refresh_usb();
    }
}

/// Present devices Windows shows a Safely Remove Hardware icon for, by hotplug.dll's own rule: removable, not
/// surprise-removal-ok, not a dock device; started unless eject-supported. None when the list cannot be read, so
/// callers leave the icon alone.
fn hotplug_device_count() -> Option<usize> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_DRP_CAPABILITIES, CM_Get_DevNode_Registry_PropertyW, CM_Get_DevNode_Status, DIGCF_ALLCLASSES, DIGCF_PRESENT,
        DN_STARTED, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    };
    unsafe {
        let set = SetupDiGetClassDevsW(std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT);
        if set == 0 || set == -1 {
            return None;
        }
        let mut count = 0usize;
        let mut idx = 0u32;
        loop {
            let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
            info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
            if SetupDiEnumDeviceInfo(set, idx, &mut info) == 0 {
                break;
            }
            idx += 1;
            let mut caps = 0u32;
            let mut caps_len = size_of::<u32>() as u32;
            let caps_ok = CM_Get_DevNode_Registry_PropertyW(info.DevInst, CM_DRP_CAPABILITIES, std::ptr::null_mut(), &mut caps as *mut _ as *mut _, &mut caps_len, 0) == 0;
            if !caps_ok {
                continue;
            }
            let (mut status, mut problem): (u32, u32) = (0, 0);
            let started = CM_Get_DevNode_Status(&mut status, &mut problem, info.DevInst, 0) == 0 && status & DN_STARTED != 0;
            if is_hotplug_device(caps, started) {
                count += 1;
            }
        }
        SetupDiDestroyDeviceInfoList(set);
        Some(count)
    }
}

/// hotplug.dll's rule for a device that belongs under the Safely Remove Hardware icon.
fn is_hotplug_device(capabilities: u32, started: bool) -> bool {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{CM_DEVCAP_DOCKDEVICE, CM_DEVCAP_EJECTSUPPORTED, CM_DEVCAP_REMOVABLE, CM_DEVCAP_SURPRISEREMOVALOK};
    capabilities & CM_DEVCAP_REMOVABLE != 0
        && capabilities & (CM_DEVCAP_DOCKDEVICE | CM_DEVCAP_SURPRISEREMOVALOK) == 0
        && (started || capabilities & CM_DEVCAP_EJECTSUPPORTED != 0)
}

/// Whether this tray icon is Windows' Safely Remove Hardware icon: hotplug.dll registers it from a window of class
/// "HotPlugClass", which is the same in every language, unlike its tooltip.
pub(crate) fn is_hotplug_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = if hwnd.is_null() { 0 } else { unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) } };
    n > 0 && is_hotplug_class(&String::from_utf16_lossy(&buf[..n as usize]))
}

fn is_hotplug_class(class: &str) -> bool {
    class.eq_ignore_ascii_case("HotPlugClass")
}

/// Removes a leftover Safely Remove Hardware tray icon once no removable device is plugged in any more. Explorer's
/// icon often lives on a long-lived hidden window: IsWindow stays true after unplugging even though Explorer never
/// sent NIM_DELETE, so the icon lingered forever (#usb-eject). Also invoked by the bar's WM_DEVICECHANGE timer.
/// Our own removable-device icon's count: Explorer's Safely Remove icon never registers under our bar,
/// so a plugged-in USB drive showed nothing at all. Unknown (None) keeps the last count.
/// Whether a recount may start: one at a time, and a burst of device-change messages
/// (one insert makes several) counts once, not once per message.
fn usb_due(busy: bool, last_ms: u64, now_ms: u64) -> bool {
    !busy && (last_ms == 0 || now_ms.saturating_sub(last_ms) >= 2_000)
}

pub(crate) fn refresh_usb() {
    // Enumerating every present device on the UI thread froze the bar (and felt like Explorer) on USB insert:
    // count on a worker, repaint when the number lands. One count at a time; unknown keeps the last number.
    static BUSY: AtomicBool = AtomicBool::new(false);
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = unsafe { now_ms() };
    if !usb_due(BUSY.load(Relaxed), LAST.load(Relaxed), now) { return; }
    if BUSY.swap(true, Relaxed) { return; }
    LAST.store(now, Relaxed);
    std::thread::spawn(|| {
        let changed = match hotplug_device_count() {
            Some(n) => {
                let was_known = USB_KNOWN.swap(true, Relaxed);
                USB_N.swap(n, Relaxed) != n || !was_known
            }
            None => false, // unknown keeps the last number, and the last picture
        };
        BUSY.store(false, Relaxed);
        // an unchanged count invalidates nothing: the recount used to repaint the
        // whole bar (and re-arm the prune) every time, changed or not
        if changed {
            unsafe { let bar = BAR.load(Relaxed) as HWND; InvalidateRect(bar, std::ptr::null(), 0); SetTimer(bar, PRUNE_TIMER, 50, None); };
        }
    });
}

/// Opens Windows' safe-eject dialog (hotplug.dll): the one place both menus go through, so a failure to even
/// start it is said out loud instead of the menu just closing. Safe eject is not deleting: files stay.
pub(crate) fn open_safe_eject() {
    if Command::new(winrust_common::launch::system_program("rundll32.exe")).args(["shell32.dll,Control_RunDLL", "hotplug.dll"]).spawn().is_err() {
        crate::island::toast(t!("Не удалось открыть безопасное извлечение", "Could not open safe eject", zh: "无法打开安全退出，请确认 U 盘等设备已连接", tw: "無法開啟安全退出，請確認裝置已連接"));
    }
}

static USB_KNOWN: AtomicBool = AtomicBool::new(false); // a background count has landed at least once

pub(crate) fn prune_eject_icons() {
    // never enumerate every device on the UI thread (insert/remove is when that is slowest): the background
    // count in refresh_usb is the verdict, and an unknown count leaves the icon alone
    if !USB_KNOWN.load(Relaxed) || USB_N.load(Relaxed) != 0 {
        return;
    }
    unsafe {
        let (removed, dead) = TAPPS.with_borrow_mut(|t| {
            let n = t.len();
            let mut dead = Vec::new();
            t.retain(|x| {
                if is_hotplug_window(x.hwnd) {
                    dead.push(x.icon);
                    false
                } else {
                    true
                }
            });
            (t.len() != n, dead)
        });
        if !dead.is_empty() {
            crate::shared::destroy_icons(dead);
        }
        if removed {
            fly_refresh();
            InvalidateRect(BAR.load(Relaxed) as HWND, std::ptr::null(), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_hotplug_class_is_removed_not_any_tooltip_text() {
        assert!(is_hotplug_class("HotPlugClass"));
        assert!(is_hotplug_class("hotplugclass"));
        assert!(!is_hotplug_class("Safely Remove Hardware and Eject Media"));
        assert!(!is_hotplug_class(""));
        assert!(!is_hotplug_window(std::ptr::null_mut()));
    }

    #[test]
    fn a_dark_or_locked_bar_reads_its_status_at_a_heartbeat() {
        assert!((0..20).all(|n| status_due(n, true)), "awake: every tick");
        let dark: Vec<u32> = (0..20).filter(|&n| status_due(n, false)).collect();
        assert_eq!(dark, [0, 10], "dark/locked: one tick in ten, never none");
    }

    #[test]
    fn usb_recounts_coalesce_a_device_change_burst() {
        assert!(usb_due(false, 0, 10_000), "the first count goes at once");
        assert!(!usb_due(true, 0, 10_000), "one count at a time");
        assert!(!usb_due(false, 10_000, 11_999), "the same insert, again: coalesced");
        assert!(usb_due(false, 10_000, 12_000), "a later change counts again");
    }

    #[test]
    fn hotplug_devices_follow_windows_own_rule() {
        const REMOVABLE: u32 = 4;
        const EJECT: u32 = 2;
        const DOCK: u32 = 8;
        const SURPRISE: u32 = 128;
        assert!(is_hotplug_device(REMOVABLE, true), "USB disk: removable and started");
        assert!(is_hotplug_device(REMOVABLE | EJECT, false), "eject-supported counts before it has started");
        assert!(!is_hotplug_device(EJECT, true), "ejectable but not removable");
        assert!(!is_hotplug_device(REMOVABLE | SURPRISE, true), "surprise-removal device such as a USB mouse: no icon");
        assert!(!is_hotplug_device(REMOVABLE | DOCK, true), "dock device");
        assert!(!is_hotplug_device(REMOVABLE, false), "not started and not eject-supported");
    }
}
