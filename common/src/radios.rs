//! Switching Windows radios (Windows.Devices.Radios), shared by the Quick Settings tiles and WinRust Settings.
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioState};

/// Asks every radio to switch to `state`. Some(true): all of them allowed it; Some(false): at least one refused or failed;
/// None: there was no radio to ask. Every radio is asked even after a refusal, so airplane mode does not half-apply.
///
/// `SetStateAsync` answers Ok(DeniedByUser) and leaves the radio alone when Windows' "let apps control device radios" privacy
/// setting is off, so the status has to be read: a plain `is_ok()` would call that a switch (#933).
pub fn switch<'a>(radios: impl IntoIterator<Item = &'a Radio>, state: RadioState) -> Option<bool> {
    all_allowed(radios.into_iter().map(|r| r.SetStateAsync(state).and_then(|a| a.join())))
}

/// What was on before airplane mode, remembered across programs and restarts in
/// `%APPDATA%\WinRust\airplane.txt` ("wifi=1 bt=0"): leaving airplane mode restores
/// exactly that — Bluetooth that was off stays off instead of being forced on.
/// No record (airplane was turned on in Windows itself): only Wi-Fi comes back.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PreAirplane { pub wifi: bool, pub bluetooth: bool }

pub fn parse_pre_airplane(text: &str) -> Option<PreAirplane> {
    let get = |k: &str| text.split_whitespace().find_map(|p| p.strip_prefix(k)?.strip_prefix('=')).map(|v| v == "1");
    Some(PreAirplane { wifi: get("wifi")?, bluetooth: get("bt")? })
}

/// Which radios leaving airplane mode turns back on: (wifi, bluetooth).
pub fn restore_plan(pre: Option<PreAirplane>) -> (bool, bool) {
    pre.map_or((true, false), |p| (p.wifi, p.bluetooth))
}

fn pre_file() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("APPDATA")?).join(r"WinRust\airplane.txt"))
}
pub fn remember_pre_airplane(pre: PreAirplane) {
    if let Some(f) = pre_file() {
        let _ = f.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(f, format!("wifi={} bt={}", u8::from(pre.wifi), u8::from(pre.bluetooth)));
    }
}
pub fn take_pre_airplane() -> Option<PreAirplane> {
    let f = pre_file()?;
    let pre = parse_pre_airplane(&std::fs::read_to_string(&f).ok()?);
    let _ = std::fs::remove_file(f);
    pre
}
/// True while our own airplane record stands (the derived all-radios-off state alone
/// also fires when every radio was switched off by hand).
pub fn airplane_recorded() -> bool {
    pre_file().is_some_and(|f| f.exists())
}

fn all_allowed(results: impl IntoIterator<Item = windows::core::Result<RadioAccessStatus>>) -> Option<bool> {
    results.into_iter().fold(None, |all, r| Some(all.unwrap_or(true) & r.is_ok_and(|s| s == RadioAccessStatus::Allowed)))
}

#[cfg(test)]
mod tests {
    use super::{PreAirplane, RadioAccessStatus, all_allowed, parse_pre_airplane, restore_plan};

    #[test]
    fn a_refused_radio_is_not_a_switch() {
        let ok = || Ok(RadioAccessStatus::Allowed);
        assert_eq!(all_allowed([]), None);
        assert_eq!(all_allowed([ok()]), Some(true));
        assert_eq!(all_allowed([ok(), ok()]), Some(true));
        // "let apps control device radios" off: the call succeeds, the radio does not move
        assert_eq!(all_allowed([Ok(RadioAccessStatus::DeniedByUser)]), Some(false));
        assert_eq!(all_allowed([Ok(RadioAccessStatus::DeniedBySystem)]), Some(false));
        assert_eq!(all_allowed([Ok(RadioAccessStatus::Unspecified)]), Some(false));
        assert_eq!(all_allowed([ok(), Ok(RadioAccessStatus::DeniedByUser)]), Some(false));
        assert_eq!(all_allowed([Err(windows::core::Error::empty())]), Some(false));
        // every radio is still asked, so one refusal does not stop the rest
        let mut asked = 0;
        assert_eq!(all_allowed([Ok(RadioAccessStatus::DeniedByUser), ok()].into_iter().inspect(|_| asked += 1)), Some(false));
        assert_eq!(asked, 2);
    }

    #[test]
    fn leaving_airplane_restores_only_what_was_on() {
        assert_eq!(restore_plan(Some(PreAirplane { wifi: true, bluetooth: false })), (true, false)); // Bluetooth stays off
        assert_eq!(restore_plan(Some(PreAirplane { wifi: false, bluetooth: true })), (false, true));
        assert_eq!(restore_plan(None), (true, false)); // turned on in Windows: no forced Bluetooth
        assert_eq!(parse_pre_airplane("wifi=1 bt=0"), Some(PreAirplane { wifi: true, bluetooth: false }));
        assert_eq!(parse_pre_airplane("junk"), None);
    }
}
