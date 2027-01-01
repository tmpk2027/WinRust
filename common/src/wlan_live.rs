//! The live Wi-Fi facts Windows still answers while location access is off for desktop apps
//! (Windows 11 24H2+ refuses the scan, the current-connection query and netsh then): which
//! network each adapter is on (Network List Manager) and the real signal quality (the realtime
//! quality / RSSI opcodes are not on the refusal list). Re-exported by `wlan_scan`.

/// The networks Windows says are connected right now, as (adapter GUID text, network name), from the
/// Network List Manager. Unlike the WLAN scan, the current-connection query and netsh (all three are
/// refused while location access is off for desktop apps on Windows 11 24H2+), NLM still answers, and
/// for a Wi-Fi network its name is the SSID unless the user renamed the network. Callers must only
/// mark a row when the adapter GUID matches their Wi-Fi adapter AND the name matches that row, so a
/// wired network or a renamed one never marks the wrong row. Blocks briefly (COM): worker threads only.
#[cfg(feature = "radios")]
pub fn connected_networks() -> Vec<(String, String)> {
    use windows::Win32::{Networking::NetworkListManager::*, System::Com::*};
    let mut out = vec![];
    unsafe {
        // worker threads may have no apartment yet; a second call on an initialized thread changes nothing
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(nlm) = CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL) else { return out };
        let Ok(conns) = nlm.GetNetworkConnections() else { return out };
        loop {
            let mut one = [None];
            let mut n = 0u32;
            if conns.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            let Some(c) = one[0].take() else { break };
            if c.IsConnected().is_ok_and(|v| v.0 != 0) {
                if let (Ok(id), Ok(net)) = (c.GetAdapterId(), c.GetNetwork()) {
                    if let Ok(name) = net.GetName() {
                        let name = name.to_string();
                        if !name.is_empty() {
                            out.push((format!("{{{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}}}", id.data1, id.data2, id.data3, id.data4[0], id.data4[1], id.data4[2], id.data4[3], id.data4[4], id.data4[5], id.data4[6], id.data4[7]), name));
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(not(feature = "radios"))]
pub fn connected_networks() -> Vec<(String, String)> {
    vec![]
}

/// An adapter GUID as "{...}" text, the form `connected_networks` reports.
pub fn guid_text(g: &windows_sys::core::GUID) -> String {
    format!("{{{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}}}", g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7])
}

/// Whether two adapter GUID texts name the same adapter, braces and case aside.
pub fn same_guid(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().trim_matches(|c| c == '{' || c == '}').to_ascii_lowercase();
    !a.is_empty() && norm(a) == norm(b)
}

/// RSSI (dBm) as the 0..=100 quality Windows itself defines: 0 at -100 dBm, 100 at -50 dBm, linear between.
pub fn quality_of_rssi(dbm: i32) -> u32 {
    (2 * (dbm + 100)).clamp(0, 100) as u32
}

/// The real signal quality (0..=100) of the connection on one adapter, or None when Windows will not
/// say. The realtime quality and the RSSI are not on the location-permission refusal list that hides
/// the current-connection query on Windows 11 24H2+, so they are asked first; the current connection
/// is the last resort for older Windows. Never invents a number: unknown stays None.
pub fn signal_quality(h: windows_sys::Win32::Foundation::HANDLE, g: &windows_sys::core::GUID) -> Option<u32> {
    use windows_sys::Win32::NetworkManagement::WiFi::*;
    if !crate::wlan_api() {
        return None;
    }
    // wlan_intf_opcode_realtime_connection_quality (24H2+): WLAN_REALTIME_CONNECTION_QUALITY starts
    // with dot11PhyType, then ulLinkQuality (0..=100) at offset 4. windows-sys has neither yet.
    let query = |opcode: i32| -> Option<Vec<u8>> {
        let (mut size, mut data) = (0u32, std::ptr::null_mut());
        if unsafe { WlanQueryInterface(h, g, opcode, std::ptr::null(), &mut size, &mut data, std::ptr::null_mut()) } != 0 || data.is_null() {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(data as *const u8, size as usize) }.to_vec();
        unsafe { WlanFreeMemory(data) };
        Some(bytes)
    };
    if let Some(b) = query(19) {
        if b.len() >= 8 {
            let q = u32::from_ne_bytes([b[4], b[5], b[6], b[7]]);
            if q <= 100 {
                return Some(q);
            }
        }
    }
    if let Some(b) = query(wlan_intf_opcode_rssi) {
        if b.len() >= 4 {
            let dbm = i32::from_ne_bytes([b[0], b[1], b[2], b[3]]);
            if (-120..=0).contains(&dbm) {
                return Some(quality_of_rssi(dbm));
            }
        }
    }
    let b = query(wlan_intf_opcode_current_connection)?;
    if b.len() < std::mem::size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
        return None;
    }
    let at = unsafe { &*(b.as_ptr() as *const WLAN_CONNECTION_ATTRIBUTES) };
    (at.isState == wlan_interface_state_connected).then_some(at.wlanAssociationAttributes.wlanSignalQuality.min(100))
}

#[cfg(test)]
mod tests {
    use super::{quality_of_rssi, same_guid};

    #[test]
    fn rssi_maps_like_windows_defines_it() {
        assert_eq!((quality_of_rssi(-100), quality_of_rssi(-75), quality_of_rssi(-50)), (0, 50, 100));
        assert_eq!((quality_of_rssi(-120), quality_of_rssi(-30)), (0, 100));
    }

    #[test]
    fn guid_text_ignores_braces_and_case() {
        assert!(same_guid("{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "12345678-9abc-def0-1234-56789abcdef0"));
        assert!(!same_guid("", ""));
        assert!(!same_guid("{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "{12345678-9ABC-DEF0-1234-56789ABCDEF1}"));
    }
}
