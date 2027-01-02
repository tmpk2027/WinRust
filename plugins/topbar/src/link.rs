//! Which network icon the bar shows: the connection in use, not just any adapter that happens to be connected.
//! Pure, so the rule can be tested on the host (see the tests at the bottom).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Link {
    Wifi(Option<i32>),       // on wifi with internet, signal 0..100 when Windows says
    NoInternet(Option<i32>), // on wifi, but no way out
    Cable,           // internet over a wired (non-Wi-Fi) connection
    Offline,         // no connection at all
}

/// Only a physical non-Wi-Fi route can outrank connected Wi-Fi.
pub(crate) fn wired_route(is_wifi: bool, hardware: bool) -> bool {
    hardware && !is_wifi
}

/// The icon state for the current connection.
/// `wifi`: Wi-Fi signal 0..100, -2 connected but signal unknown, -1 when no Wi-Fi interface is connected.
/// `online`: Windows sees a way to the internet.
/// `wired`: the interface that carries the default route is a physical non-Wi-Fi adapter.
pub(crate) fn link(wifi: i32, online: bool, wired: bool) -> Link {
    if wired {
        // A cable in use outranks a Wi-Fi adapter that is still connected: Windows' own tray icon shows
        // the connection it actually routes over (#555).
        return if online { Link::Cable } else { Link::Offline };
    }
    match (wifi, online) {
        (q, true) if q >= 0 => Link::Wifi(Some(q)),
        (q, false) if q >= 0 => Link::NoInternet(Some(q)),
        (-2, true) => Link::Wifi(None),
        (-2, false) => Link::NoInternet(None),
        (_, true) => Link::Cable,
        _ => Link::Offline,
    }
}

/// An adapter GUID as "{8-4-4-4-12 hex}": the form rust-settings expands an adapter by, and the form
/// GetAdaptersAddresses names it. The parts are a Win32 GUID's fields, kept apart so this stays pure.
pub(crate) fn guid_text(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> String {
    format!("{{{data1:08X}-{data2:04X}-{data3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}", data4[0], data4[1], data4[2], data4[3], data4[4], data4[5], data4[6], data4[7])
}

/// One row of the network icon's right-click menu, in the order Windows' own menu has them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NetMenu {
    Current,       // the connection in use; a click opens its panel (Wi-Fi list, or the Network page on a cable)
    Properties,    // that adapter expanded in rust-settings, by GUID
    Settings,      // the Network page
    Troubleshoot,  // Windows' own troubleshooters page
}

/// The panel the menu's "current connection" row opens: the Wi-Fi list only when Wi-Fi is the
/// connection in use (or nothing is connected but there is Wi-Fi hardware to connect with); a cable
/// in use opens the Network page even on a machine that also has Wi-Fi hardware.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NetPanel {
    Wifi,
    NetworkPage,
}

/// The right-click menu for a connection state: always the same four rows (a menu, not a panel
/// guessed from whether Wi-Fi hardware exists), with the current row aimed by the route in use.
/// `route_wifi`: the default route's adapter is Wi-Fi; None: no default route at all.
/// `has_wifi`: Wi-Fi hardware is present. The third value is whether Properties can be picked:
/// with no route there is no current adapter to expand, so the row is greyed, not a dead click.
pub(crate) fn net_menu(route_wifi: Option<bool>, has_wifi: bool) -> ([NetMenu; 4], NetPanel, bool) {
    let panel = match route_wifi {
        Some(true) => NetPanel::Wifi,
        Some(false) => NetPanel::NetworkPage, // a cable in use: its panel is the Network page, Wi-Fi hardware or not
        None if has_wifi => NetPanel::Wifi,   // nothing connected: the list is how a connection gets made
        None => NetPanel::NetworkPage,
    };
    ([NetMenu::Current, NetMenu::Properties, NetMenu::Settings, NetMenu::Troubleshoot], panel, route_wifi.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_states_are_kept() {
        assert_eq!(link(80, true, false), Link::Wifi(Some(80)));
        assert_eq!(link(80, false, false), Link::NoInternet(Some(80))); // wifi without a way out: the warning icon
        assert_eq!(link(-2, true, false), Link::Wifi(None)); // connected, signal unknown: not cable, not 100%
        assert_eq!(link(-2, false, false), Link::NoInternet(None));
        assert_eq!(link(-1, true, false), Link::Cable);
        assert_eq!(link(-1, false, false), Link::Offline); // nothing at all: the crossed-out wifi icon
    }

    #[test]
    fn a_virtual_route_does_not_hide_connected_wifi() {
        assert_eq!(link(80, true, wired_route(false, false)), Link::Wifi(Some(80)));
        assert_eq!(link(80, false, wired_route(false, false)), Link::NoInternet(Some(80)));
        assert_eq!(link(80, true, wired_route(true, true)), Link::Wifi(Some(80)));
        assert_eq!(link(80, true, wired_route(false, true)), Link::Cable);
        assert_eq!(link(-1, true, wired_route(false, false)), Link::Cable);
    }

    #[test]
    fn a_cable_in_use_outranks_connected_wifi() {
        assert_eq!(link(80, true, true), Link::Cable);
        assert_eq!(link(80, false, true), Link::Offline);
    }

    #[test]
    fn guid_text_is_the_braced_form_settings_expands_by() {
        assert_eq!(guid_text(0x12345678, 0x9ABC, 0xDEF0, [0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0]), "{12345678-9ABC-DEF0-1234-56789ABCDEF0}");
        assert_eq!(guid_text(0, 0, 0, [0; 8]), "{00000000-0000-0000-0000-000000000000}");
    }

    #[test]
    fn right_click_is_always_a_menu_aimed_by_the_route_in_use() {
        let rows = [NetMenu::Current, NetMenu::Properties, NetMenu::Settings, NetMenu::Troubleshoot];
        assert_eq!(net_menu(Some(true), true), (rows, NetPanel::Wifi, true));
        // a cable in use on a machine with Wi-Fi hardware: the current row is the cable's, not the Wi-Fi list
        assert_eq!(net_menu(Some(false), true), (rows, NetPanel::NetworkPage, true));
        assert_eq!(net_menu(Some(false), false), (rows, NetPanel::NetworkPage, true));
        // nothing connected: Properties has no current adapter to expand and is greyed
        assert_eq!(net_menu(None, true), (rows, NetPanel::Wifi, false));
        assert_eq!(net_menu(None, false), (rows, NetPanel::NetworkPage, false));
    }
}
