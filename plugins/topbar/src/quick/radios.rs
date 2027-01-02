use super::*;

use super::system::{HOT, read_hotspot};
use super::vpn::{VPN_BUSY, read_vpn};

static WIFI_RADIO: AtomicI8 = AtomicI8::new(-2);
static BT: AtomicI8 = AtomicI8::new(-2);
static AIR: AtomicI8 = AtomicI8::new(-2);
static BUSY: AtomicBool = AtomicBool::new(false);
// Windows refused the last switch: "let apps control device radios" is off, so the radio never moved (#933).
static DENIED: AtomicBool = AtomicBool::new(false);

pub(super) fn radios() -> Vec<Radio> {
    // the worker threads run WinRT calls: without COM on the thread they fail at once and no radio is ever found
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let _ = Radio::RequestAccessAsync().and_then(|a| a.join());
    Radio::GetRadiosAsync().and_then(|a| a.join()).map(|v| v.into_iter().collect()).unwrap_or_default()
}

/// Reads the radios again (one thread at a time).
pub fn refresh() {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    let started = crate::shared::spawn(|| {
        let rs = radios();
        let on = |r: &Radio| r.State().is_ok_and(|s| s == RadioState::On);
        let wifi: Vec<_> = rs.iter().filter(|r| r.Kind().is_ok_and(|k| k == RadioKind::WiFi)).collect();
        WIFI_RADIO.store(if wifi.is_empty() { -1 } else { wifi.iter().any(|r| on(r)) as i8 }, Relaxed);
        let bt: Vec<_> = rs.iter().filter(|r| r.Kind().is_ok_and(|k| k == RadioKind::Bluetooth)).collect();
        BT.store(if bt.is_empty() { -1 } else { bt.iter().any(|r| on(r)) as i8 }, Relaxed);
        AIR.store(if rs.is_empty() { -1 } else { rs.iter().all(|r| !on(r)) as i8 }, Relaxed);
        read_hotspot();
        read_media();
        if !VPN_BUSY.load(Relaxed) {
            read_vpn();
        }
        BUSY.store(false, Relaxed);
        crate::fly::radios_changed();
    });
    if !started {
        BUSY.store(false, Relaxed);
    }
}

/// Whether Windows refused the last radio switch, and forgets it: the panel reports it once. The panel also calls it when it
/// opens, to drop a refusal that arrived while no panel was open to show it.
pub fn take_radio_denied() -> bool {
    DENIED.swap(false, Relaxed)
}

pub fn wifi_radio() -> Option<bool> {
    match WIFI_RADIO.load(Relaxed) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub fn bluetooth() -> Option<bool> {
    match BT.load(Relaxed) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub fn airplane() -> Option<bool> {
    match AIR.load(Relaxed) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub(super) fn wifi_available(wlan_iface: Option<bool>, radio_state: i8) -> bool {
    if wlan_iface == Some(true) || radio_state >= 0 {
        return true;
    }
    if wlan_iface == Some(false) && radio_state <= -1 {
        return false;
    }
    radio_state != -1
}

pub(super) fn bluetooth_available(bt_state: i8) -> bool {
    bt_state != -1
}

pub(super) fn airplane_available(air_state: i8) -> bool {
    air_state != -1
}

pub(super) fn hotspot_available(has_wifi: bool, has_bluetooth: bool, hot_state: i8) -> bool {
    has_wifi || has_bluetooth || hot_state >= 0
}

pub fn has_wifi() -> bool {
    wifi_available(crate::wlan_present(), WIFI_RADIO.load(Relaxed))
}

pub fn has_bluetooth() -> bool {
    bluetooth_available(BT.load(Relaxed))
}

pub fn has_airplane() -> bool {
    airplane_available(AIR.load(Relaxed))
}

pub fn has_hotspot() -> bool {
    hotspot_available(has_wifi(), has_bluetooth(), HOT.load(Relaxed))
}

/// Switches Bluetooth, or airplane mode (everything off, remembering what was on; back
/// from it exactly that comes back — Bluetooth that was off is not forced on).
pub fn set(air: bool, on: bool) {
    if air {
        AIR.store(on as i8, Relaxed); // the tile follows the click at once; refresh() corrects it
    } else {
        BT.store(on as i8, Relaxed);
    }
    crate::shared::spawn(move || {
        let rs = radios();
        // a refusal would otherwise make the tile snap back with nothing said
        let denied = if air && on {
            let is_on = |kind: RadioKind| rs.iter().any(|r| r.Kind().is_ok_and(|k| k == kind) && r.State().is_ok_and(|s| s == RadioState::On));
            winrust_common::radios::remember_pre_airplane(winrust_common::radios::PreAirplane { wifi: is_on(RadioKind::WiFi), bluetooth: is_on(RadioKind::Bluetooth) });
            switch(rs.iter(), RadioState::Off) == Some(false)
        } else if air {
            let (wifi, bt) = winrust_common::radios::restore_plan(winrust_common::radios::take_pre_airplane());
            [(RadioKind::WiFi, wifi), (RadioKind::Bluetooth, bt)].into_iter().filter(|(_, back)| *back)
                .any(|(kind, _)| switch(rs.iter().filter(|r| r.Kind().is_ok_and(|k| k == kind)), RadioState::On) == Some(false))
        } else {
            switch(rs.iter().filter(|r| r.Kind().is_ok_and(|k| k == RadioKind::Bluetooth)), if on { RadioState::On } else { RadioState::Off }) == Some(false)
        };
        DENIED.store(denied, Relaxed);
        BUSY.store(false, Relaxed);
        refresh();
        if air { crate::fly::wifi_changed(); }
    });
}

/// Switches Wi-Fi through Windows' radio manager, like Settings does: the WLAN API alone cannot turn on a radio that airplane
/// mode or Settings switched off ("Wi-Fi is locked"). `fallback` runs when there is no Wi-Fi radio to ask or it refuses.
pub fn set_wifi(on: bool, fallback: impl FnOnce() + Send + 'static) {
    if WIFI_RADIO.load(Relaxed) >= 0 {
        WIFI_RADIO.store(on as i8, Relaxed); // the tile follows the click at once; refresh() corrects it
    }
    crate::shared::spawn(move || {
        let state = if on { RadioState::On } else { RadioState::Off };
        let res = switch(radios().iter().filter(|r| r.Kind().is_ok_and(|k| k == RadioKind::WiFi)), state);
        DENIED.store(res == Some(false), Relaxed);
        if res != Some(true) {
            fallback();
        }
        refresh();
        crate::fly::wifi_changed();
    });
}
// ---- energy saver ----
