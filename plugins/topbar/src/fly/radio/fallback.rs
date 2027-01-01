//! The Wi-Fi list while the location permission hides the scan (#279): the saved profiles of an adapter and
//! the rows the netsh fallback scan (`winrust_common::wlan_scan`) adds for it.

use super::*;
use super::wlan::{for_each_wlan, ssid_bytes, with_iface};

/// The saved profile names of one adapter. Unlike the scan list this is not gated by the location permission,
/// so a saved network stays one click away even while Windows hides every visible network (#279).
pub(super) unsafe fn saved_profiles(h: HANDLE, g: &windows_sys::core::GUID) -> Vec<String> {
    let mut list: *mut WLAN_PROFILE_INFO_LIST = null_mut();
    if WlanGetProfileList(h, g, null(), &mut list) != 0 || list.is_null() {
        return vec![];
    }
    let l = &*list;
    let names = (0..l.dwNumberOfItems as usize)
        .map(|i| {
            let p = &*l.ProfileInfo.as_ptr().add(i);
            String::from_utf16_lossy(&p.strProfileName[..p.strProfileName.iter().position(|&c| c == 0).unwrap_or(0)])
        })
        .filter(|s| !s.is_empty())
        .collect();
    WlanFreeMemory(list as *const _);
    names
}

/// The rows the fallback scan adds for one adapter while the location permission hides the real list: every
/// network netsh sees that is not already listed (a saved one carries its profile, so it connects with one
/// click; a new secured one asks for the password through the usual join; an open one joins at once), plus
/// every saved profile netsh did not see, so it can still be connected to by name.
pub(super) fn fallback_nets(scan: &[winrust_common::wlan_scan::ScanNet], profiles: &[String], existing: &[Net], connected: &[String], g: &windows_sys::core::GUID) -> Vec<Net> {
    let mut out: Vec<Net> = vec![];
    for s in scan {
        if existing.iter().any(|n| n.ssid == s.ssid) {
            continue;
        }
        out.push(Net { ssid: s.ssid.clone(), raw: s.ssid.as_bytes().to_vec(), q: s.quality as i32, secure: s.secure, profile: profiles.iter().find(|p| *p == &s.ssid).cloned(), connected: connected.iter().any(|c| c == &s.ssid), auth: s.auth, g: *g, adapter: String::new(), ways: vec![], conn: None });
    }
    for p in profiles {
        if existing.iter().any(|n| n.ssid == *p || n.profile.as_deref() == Some(p.as_str())) || out.iter().any(|n| n.ssid == *p) {
            continue;
        }
        // not seen by the scan (out of range, hidden, or netsh came back empty): signal and auth are unknown,
        // the saved profile is what connects, so the row only has to carry it
        out.push(Net { ssid: p.clone(), raw: p.as_bytes().to_vec(), q: -1, secure: true, profile: Some(p.clone()), connected: connected.iter().any(|c| c == p), auth: 0, g: *g, adapter: String::new(), ways: vec![], conn: None }); // q -1: signal unknown, not 0%
    }
    // The connected network itself, when neither the scan nor the profiles named it (a hidden SSID, a
    // profile renamed away from its SSID): without a row of its own nothing in the list says what the
    // machine is on, which is the one thing the panel must always show. The merge puts it first.
    for c in connected {
        if existing.iter().any(|n| n.ssid == *c || n.profile.as_deref() == Some(c.as_str())) || out.iter().any(|n| n.ssid == *c || n.profile.as_deref() == Some(c.as_str())) {
            continue;
        }
        out.push(Net { ssid: c.clone(), raw: c.as_bytes().to_vec(), q: -1, secure: true, profile: Some(c.clone()), connected: true, auth: 0, g: *g, adapter: String::new(), ways: vec![], conn: None });
    }
    out
}

/// Windows says an adapter is connected but no row is marked (the current-connection query and the
/// first netsh read both came back empty): ask netsh once more and mark/add the row, so the panel
/// never shows a plain saved list while the machine is on a network.
pub(super) fn mark_connected(lists: &mut [(windows_sys::core::GUID, Vec<Net>, Vec<String>, bool)]) {
    // netsh is refused while location is off (24H2+); the Network List Manager still names the
    // connected network per adapter, so both sources mark rows (NLM only on its own adapter)
    let connected = winrust_common::wlan_scan::connected();
    let live = winrust_common::wlan_scan::connected_networks();
    if connected.is_empty() && live.is_empty() {
        return;
    }
    for (g, o, _, _) in lists.iter_mut() {
        let mine: Vec<&str> = live.iter().filter(|(id, _)| winrust_common::wlan_scan::same_guid(id, &winrust_common::wlan_scan::guid_text(g))).map(|(_, n)| n.as_str()).collect();
        o.iter_mut().for_each(|n| n.connected |= connected.iter().any(|c| c == &n.ssid || n.profile.as_deref() == Some(c.as_str())) || mine.iter().any(|c| *c == n.ssid || n.profile.as_deref() == Some(c)));
    }
    // add a row only for a connected network no adapter listed (else a second connected row
    // for the same SSID would stand beside the real one)
    let missing: Vec<String> = connected.iter().filter(|c| !lists.iter().any(|(_, o, _, _)| o.iter().any(|n| &n.ssid == *c || n.profile.as_deref() == Some(c.as_str())))).cloned().collect();
    if let Some((g, o, profiles, _)) = lists.first_mut() {
        o.extend(fallback_nets(&[], profiles, o, &missing, g));
    }
}

/// Fully connected to `ssid`: still authenticating does not count, a wrong password gets that far.
/// While location hides the current connection (24H2+), the adapter state plus the Network List
/// Manager's name decide instead, so a profile that did connect is never deleted as a failure.
pub(super) unsafe fn connected_to(g: &windows_sys::core::GUID, ssid: &str) -> bool {
    let direct = with_iface(g, |h, g| {
        let (mut size, mut data) = (0u32, null_mut());
        if WlanQueryInterface(h, g, wlan_intf_opcode_current_connection, null(), &mut size, &mut data, null_mut()) != 0 {
            return None;
        }
        let at = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
        let a = &at.wlanAssociationAttributes;
        let ok = at.isState == wlan_interface_state_connected && ssid_label(ssid_bytes(&a.dot11Ssid)) == ssid;
        WlanFreeMemory(data as *const _);
        Some(ok)
    })
    .flatten();
    if let Some(ok) = direct { return ok; }
    let mut state_on = false;
    for_each_wlan(|_, gg, st| if winrust_common::wlan_scan::guid_text(gg) == winrust_common::wlan_scan::guid_text(g) { state_on = st; });
    if !state_on { return false; }
    let live = winrust_common::wlan_scan::connected_networks();
    // no name from NLM either: the adapter is connected to something and we cannot prove it is not
    // this network, so the profile stays
    live.iter().filter(|(id, _)| winrust_common::wlan_scan::same_guid(id, &winrust_common::wlan_scan::guid_text(g))).all(|(_, name)| name == ssid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use winrust_common::wlan_scan::ScanNet;

    #[test]
    fn fallback_rows_carry_what_joining_needs() {
        let g = windows_sys::core::GUID::from_u128(1);
        let scan = vec![
            ScanNet { ssid: "Home".into(), quality: 80, auth: 7, cipher: 4, secure: true },
            ScanNet { ssid: "Cafe".into(), quality: 50, auth: 1, cipher: 0, secure: false },
            ScanNet { ssid: "Now".into(), quality: 90, auth: 7, cipher: 4, secure: true },
            ScanNet { ssid: "New".into(), quality: 65, auth: 9, cipher: 4, secure: true },
        ];
        let profiles = vec!["Home".to_string(), "FarAway".to_string()];
        let existing = vec![Net { ssid: "Now".into(), raw: b"Now".to_vec(), q: 90, secure: true, profile: Some("Now".into()), connected: true, auth: 7, g, adapter: String::new(), ways: vec![], conn: None }];
        let rows = fallback_nets(&scan, &profiles, &existing, &["Home".to_string()], &g);
        let got: Vec<_> = rows.iter().map(|n| (n.ssid.as_str(), n.q, n.secure, n.profile.as_deref(), n.auth)).collect();
        // the connected network is not duplicated; Home connects by its saved profile, Cafe is open, and the
        // saved network netsh did not see is still listed so it can be joined by name
        assert_eq!(got, [("Home", 80, true, Some("Home"), 7), ("Cafe", 50, false, None, 1), ("New", 65, true, None, 9), ("FarAway", -1, true, Some("FarAway"), 0)]);
        assert!(rows[0].connected && !rows[1].connected, "the netsh-connected network is marked connected, not left connecting");
        // netsh empty too: the saved profiles alone remain
        let rows = fallback_nets(&[], &profiles, &[], &[], &g);
        assert_eq!(rows.iter().map(|n| n.ssid.as_str()).collect::<Vec<_>>(), ["Home", "FarAway"]);
        assert!(rows.iter().all(|n| n.profile.is_some()));
        // connected to a network neither the scan nor the profiles name: it still gets its own marked row
        let rows = fallback_nets(&[], &profiles, &[], &["Hidden".to_string()], &g);
        let hidden = rows.iter().find(|n| n.ssid == "Hidden").expect("the connected network is listed");
        assert!(hidden.connected && hidden.profile.as_deref() == Some("Hidden"));
    }
}
