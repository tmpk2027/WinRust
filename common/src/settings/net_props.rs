//! "Properties" of one network adapter, from the bar (the network icon's menu, a Wi-Fi row's menu) into
//! rust-settings: the Network page with that adapter expanded at its IP rows. A second launch of
//! rust-settings only posts "show page N" to the open window, so the adapter's GUID (and the SSID, for
//! the message when the adapter is gone) rides in a small request file the settings window takes
//! (reads and deletes) when it opens or is shown again. The request is stamped: one left behind by a
//! launch that never happened expires instead of expanding a card on some later, unrelated open.

/// One properties request: the adapter by GUID (None: the caller had no adapter to name, e.g. no
/// default route — the settings page says so instead of expanding some other card), and the Wi-Fi
/// network it was asked from, when there is one.
#[derive(Clone, PartialEq, Debug)]
pub struct NetProps {
    pub guid: Option<String>,
    pub ssid: Option<String>,
}

/// How long a request stays valid, seconds: a launch takes a moment, a stale file must not act later.
const FRESH_SECS: i64 = 120;

/// A "{8-4-4-4-12 hex}" adapter GUID, the form GetAdaptersAddresses and the WLAN API name adapters by.
pub fn valid_guid(guid: &str) -> bool {
    let h: Vec<char> = guid.chars().collect();
    h.len() == 38
        && h.iter().enumerate().all(|(i, c)| match i {
            0 => *c == '{',
            37 => *c == '}',
            9 | 14 | 19 | 24 => *c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// The request file's text: version, unix seconds, GUID (or `-`), SSID (may be empty). An invalid GUID
/// is written as `-` (no adapter named), never passed through: the reader expands by GUID or not at all.
fn format_request(now: i64, guid: Option<&str>, ssid: Option<&str>) -> String {
    let guid = guid.filter(|g| valid_guid(g)).unwrap_or("-");
    let ssid: String = ssid.unwrap_or_default().chars().filter(|c| !c.is_control()).take(64).collect();
    format!("1\n{now}\n{guid}\n{ssid}\n")
}

/// A request read back, when it is well formed and fresh (a few seconds of clock skew allowed).
fn parse_request(text: &str, now: i64) -> Option<NetProps> {
    let mut lines = text.lines();
    if lines.next()? != "1" {
        return None;
    }
    let stamped: i64 = lines.next()?.trim().parse().ok()?;
    if !(-5..=FRESH_SECS).contains(&(now - stamped)) {
        return None;
    }
    let guid = match lines.next()?.trim() {
        "-" => None,
        g if valid_guid(g) => Some(g.to_string()),
        _ => return None,
    };
    let ssid = lines.next().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    Some(NetProps { guid, ssid })
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// `%APPDATA%\WinRust\net-properties.txt`, shared by the bar (writer) and rust-settings (reader).
fn request_file() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join(r"WinRust\net-properties.txt"))
}

/// Opens rust-settings on the Network page with adapter `guid` expanded at its IP rows (or, with no
/// GUID, with a plain "adapter not found" note and nothing expanded). Windows' own Settings only when
/// rust-settings is missing or will not start, like `open_own`; the request then simply expires.
pub fn open_network_properties(guid: Option<&str>, ssid: Option<&str>) {
    if let Some(file) = request_file() {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&file, format_request(now_secs(), guid, ssid));
    }
    super::open_own("ms-settings:network-wifi");
}

/// Takes the pending request, if any: rust-settings calls this when it opens and when a second launch
/// shows it again. The file is removed either way, so one request acts once.
pub fn take_network_properties() -> Option<NetProps> {
    let file = request_file()?;
    let text = std::fs::read_to_string(&file).ok()?;
    let _ = std::fs::remove_file(&file);
    parse_request(&text, now_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID: &str = "{12345678-9ABC-DEF0-1234-56789ABCDEF0}";

    #[test]
    fn a_request_round_trips_with_guid_and_ssid() {
        let text = format_request(1_000, Some(GUID), Some("Home Wi-Fi"));
        assert_eq!(parse_request(&text, 1_000), Some(NetProps { guid: Some(GUID.into()), ssid: Some("Home Wi-Fi".into()) }));
        // no SSID (the bar's menu on a cable) and no GUID (no default route) both round-trip
        assert_eq!(parse_request(&format_request(1_000, Some(GUID), None), 1_030), Some(NetProps { guid: Some(GUID.into()), ssid: None }));
        assert_eq!(parse_request(&format_request(1_000, None, None), 1_000), Some(NetProps { guid: None, ssid: None }));
    }

    #[test]
    fn a_stale_or_malformed_request_never_acts() {
        let text = format_request(1_000, Some(GUID), None);
        assert_eq!(parse_request(&text, 1_000 + FRESH_SECS + 1), None, "left behind by a launch that never happened");
        assert_eq!(parse_request(&text, 900), None, "stamped in the future");
        assert_eq!(parse_request("2\n1000\n-\n\n", 1_000), None, "unknown version");
        assert_eq!(parse_request("1\n1000\nnot-a-guid\n\n", 1_000), None, "a GUID that is not one expands nothing");
        assert_eq!(parse_request("", 1_000), None);
        // an invalid GUID from the caller is written as "no adapter named", not passed through
        assert_eq!(parse_request(&format_request(1_000, Some("Ethernet"), Some("x")), 1_000).unwrap().guid, None);
    }

    #[test]
    fn ssid_control_characters_cannot_forge_request_lines() {
        let text = format_request(1_000, Some(GUID), Some("evil\n1\n9999999999\n-"));
        let got = parse_request(&text, 1_000).unwrap();
        assert_eq!(got.guid.as_deref(), Some(GUID));
        assert_eq!(got.ssid.as_deref(), Some("evil19999999999-"));
    }

    #[test]
    fn guid_shape_is_exact() {
        assert!(valid_guid(GUID));
        assert!(valid_guid("{12345678-9abc-def0-1234-56789abcdef0}"));
        assert!(!valid_guid("12345678-9ABC-DEF0-1234-56789ABCDEF0"), "braces are part of the id");
        assert!(!valid_guid("{12345678-9ABC-DEF0-1234-56789ABCDEF}"), "short");
        assert!(!valid_guid("{12345678-9ABC-DEF0-1234-56789ABCDEFZ}"), "non-hex");
        assert!(!valid_guid(""));
    }
}
