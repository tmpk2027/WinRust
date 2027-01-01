//! The Wi-Fi list while the location permission hides the scan: saved profiles, the current connection, and
//! the rows the netsh fallback scan (`winrust_common::wlan_scan`) adds for one adapter.

use super::*;

/// The saved profile names of one adapter: not gated by the location permission, unlike the scan list.
pub(super) fn saved_profiles(c: &Client, guid: &GUID) -> Vec<String> {
    let mut list: *mut WLAN_PROFILE_INFO_LIST = null_mut();
    if unsafe { WlanGetProfileList(c.0, guid, null(), &mut list) } != 0 || list.is_null() {
        return vec![];
    }
    let items = unsafe { std::slice::from_raw_parts((*list).ProfileInfo.as_ptr(), (*list).dwNumberOfItems as usize) };
    let names = items.iter().map(|p| utf16(&p.strProfileName)).filter(|s| !s.is_empty()).collect();
    unsafe { WlanFreeMemory(list as _) };
    names
}

/// The network one adapter is connected to right now, if any: also readable while the scan list is hidden.
pub(super) fn current(c: &Client, guid: &GUID) -> Option<Net> {
    let (mut size, mut data) = (0u32, null_mut());
    if unsafe { WlanQueryInterface(c.0, guid, wlan_intf_opcode_current_connection, null(), &mut size, &mut data, null_mut()) } != 0 || data.is_null() {
        return None;
    }
    let at = unsafe { &*(data as *const WLAN_CONNECTION_ATTRIBUTES) };
    // still authenticating is not connected: a wrong password gets that far
    let net = (at.isState == wlan_interface_state_connected).then(|| {
        let a = &at.wlanAssociationAttributes;
        let raw = a.dot11Ssid.ucSSID[..(a.dot11Ssid.uSSIDLength as usize).min(32)].to_vec();
        let auth = at.wlanSecurityAttributes.dot11AuthAlgorithm;
        let cipher = at.wlanSecurityAttributes.dot11CipherAlgorithm;
        let ssid = String::from_utf8_lossy(&raw).into_owned();
        Net { profile: Some(ssid.clone()), ssid, raw, quality: Some(a.wlanSignalQuality), connected: true, sec: Sec::of(auth != DOT11_AUTH_ALGO_80211_OPEN || cipher != DOT11_CIPHER_ALGO_NONE, auth, cipher), eap: eap_of(true, auth), iface: *guid }
    });
    unsafe { WlanFreeMemory(data) };
    net.filter(|n| !n.raw.is_empty())
}

/// The rows the fallback scan adds for one adapter while the location permission hides the real list: every
/// network netsh sees that is not already listed (saved ones carry their profile and connect with one click, a
/// new secured one asks for the password, an open one joins at once), plus every saved profile netsh did not
/// see, so it can still be connected to by name.
pub(super) fn fallback_nets(scan: &[winrust_common::wlan_scan::ScanNet], profiles: &[String], existing: &[Net], connected: &[String], guid: &GUID) -> Vec<Net> {
    let mut out: Vec<Net> = vec![];
    for s in scan {
        if existing.iter().any(|n| n.ssid == s.ssid) {
            continue;
        }
        out.push(Net { ssid: s.ssid.clone(), raw: s.ssid.as_bytes().to_vec(), quality: Some(s.quality), connected: connected.iter().any(|c| c == &s.ssid), profile: profiles.iter().find(|p| *p == &s.ssid).cloned(), sec: Sec::of(s.secure, s.auth, s.cipher), eap: eap_of(s.secure, s.auth), iface: *guid });
    }
    for p in profiles {
        if existing.iter().any(|n| n.ssid == *p || n.profile.as_deref() == Some(p.as_str())) || out.iter().any(|n| n.ssid == *p) {
            continue;
        }
        // not seen by the scan (out of range, hidden, or netsh came back empty): the saved profile is what
        // connects, so the row only has to carry it
        out.push(Net { ssid: p.clone(), raw: p.as_bytes().to_vec(), quality: None, connected: connected.iter().any(|c| c == p), profile: Some(p.clone()), sec: None, eap: None, iface: *guid });
    }
    // The connected network itself, when neither the scan nor the profiles named it (a hidden SSID, a
    // profile renamed away from its SSID): without a row of its own nothing in the list says what the
    // machine is on. `tidy` puts it first.
    for c in connected {
        if existing.iter().any(|n| n.ssid == *c || n.profile.as_deref() == Some(c.as_str())) || out.iter().any(|n| n.ssid == *c || n.profile.as_deref() == Some(c.as_str())) {
            continue;
        }
        out.push(Net { ssid: c.clone(), raw: c.as_bytes().to_vec(), quality: None, connected: true, profile: Some(c.clone()), sec: None, eap: None, iface: *guid });
    }
    out
}

/// Cross-checks the list against the current connections: the network in use reads
/// 已连接/Disconnect, never Connect. netsh is refused while location is off (24H2+); the Network
/// List Manager still names the connected network per adapter, trusted only on its own adapter
/// and a matching row (or a saved profile / scanned SSID for a fallback row). A connected row
/// built from profiles alone gets the real signal, not a fake 0.
pub(super) fn cross_check(out: &mut Vec<Net>, blocked: &[(GUID, Vec<String>)], c: &Client) {
    let connected = winrust_common::wlan_scan::connected();
    let live = winrust_common::wlan_scan::connected_networks();
    out.iter_mut().for_each(|n| {
        n.connected |= connected.iter().any(|x| x == &n.ssid || n.profile.as_deref() == Some(x.as_str()))
            || live.iter().any(|(id, name)| winrust_common::wlan_scan::same_guid(id, &winrust_common::wlan_scan::guid_text(&n.iface)) && (name == &n.ssid || n.profile.as_deref() == Some(name.as_str())));
    });
    if !blocked.is_empty() {
        let seen = winrust_common::wlan_scan::scan();
        for (guid, profiles) in blocked {
            let mut mine = connected.clone();
            for (id, name) in &live {
                let trusted = profiles.iter().any(|p| p == name) || seen.iter().any(|s| &s.ssid == name);
                if trusted && winrust_common::wlan_scan::same_guid(id, &winrust_common::wlan_scan::guid_text(guid)) && !mine.contains(name) { mine.push(name.clone()); }
            }
            out.extend(fallback_nets(&seen, profiles, out, &mine, guid));
        }
    }
    out.iter_mut().filter(|n| n.connected && n.quality.is_none()).for_each(|n| n.quality = winrust_common::wlan_scan::signal_quality(c.0, &n.iface));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str, q: u32, c: bool, p: Option<&str>) -> Net {
        Net { ssid: s.into(), raw: s.as_bytes().to_vec(), quality: Some(q), connected: c, profile: p.map(Into::into), sec: Some(Sec::Wpa2 { tkip: false }), eap: None, iface: unsafe { std::mem::zeroed() } }
    }

    #[test]
    fn fallback_rows_carry_what_joining_needs() {
        use winrust_common::wlan_scan::ScanNet;
        let g = GUID::from_u128(1);
        let scan = vec![
            ScanNet { ssid: "Home".into(), quality: 80, auth: 7, cipher: 4, secure: true },
            ScanNet { ssid: "Cafe".into(), quality: 50, auth: 1, cipher: 0, secure: false },
            ScanNet { ssid: "Corp".into(), quality: 60, auth: 6, cipher: 4, secure: true },
            ScanNet { ssid: "Now".into(), quality: 90, auth: 7, cipher: 4, secure: true },
            ScanNet { ssid: "New".into(), quality: 65, auth: 9, cipher: 4, secure: true },
            ScanNet { ssid: "Old".into(), quality: 30, auth: 1, cipher: 257, secure: true },
            ScanNet { ssid: "Enhanced".into(), quality: 45, auth: 10, cipher: 4, secure: true },
        ];
        let profiles = vec!["Home".to_string(), "FarAway".to_string()];
        let mut now = n("Now", 90, true, Some("Now"));
        now.iface = g;
        let rows = fallback_nets(&scan, &profiles, &[now], &["Home".to_string()], &g);
        let got: Vec<_> = rows.iter().map(|n| (n.ssid.as_str(), n.quality, n.profile.as_deref(), n.sec, n.eap)).collect();
        // Home connects by its saved profile, Cafe joins open, Corp asks for enterprise credentials, the
        // connected network is not duplicated, and a saved network netsh missed is still listed by name
        assert_eq!(got, [("Home", Some(80), Some("Home"), Some(Sec::Wpa2 { tkip: false }), None), ("Cafe", Some(50), None, Some(Sec::Open), None), ("Corp", Some(60), None, None, Some("WPA2")), ("New", Some(65), None, Some(Sec::Wpa3), None), ("Old", Some(30), None, Some(Sec::Wep { shared: false }), None), ("Enhanced", Some(45), None, Some(Sec::Owe), None), ("FarAway", None, Some("FarAway"), None, None)]);
        // the click decision inputs: saved connects at once, open/OWE need no key, WPA2/WPA3/WEP ask for one
        assert!(rows.iter().filter(|n| n.profile.is_some()).all(|n| n.ssid == "Home" || n.ssid == "FarAway"));
        assert_eq!(rows.iter().map(|n| n.sec.map(|s| s.needs_key())).collect::<Vec<_>>(), [Some(true), Some(false), None, Some(true), Some(true), Some(false), None]);
        // netsh empty too: the saved profiles alone remain, each connectable with one click
        let rows = fallback_nets(&[], &profiles, &[], &[], &g);
        assert_eq!(rows.iter().map(|n| n.ssid.as_str()).collect::<Vec<_>>(), ["Home", "FarAway"]);
        assert!(rows.iter().all(|n| n.profile.is_some()));
        // connected to a network neither the scan nor the profiles name: it still gets its own marked row
        let rows = fallback_nets(&[], &profiles, &[], &["Hidden".to_string()], &g);
        let hidden = rows.iter().find(|n| n.ssid == "Hidden").expect("the connected network is listed");
        assert!(hidden.connected && hidden.profile.as_deref() == Some("Hidden"));
    }

}
