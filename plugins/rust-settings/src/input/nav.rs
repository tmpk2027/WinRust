//! Page navigation, slider grabs, and scroll clamping.

use super::*;

/// Reads the rows of the page on screen again (not while a list is open or something is being dragged). The rows are read
/// outside the borrow of the state: the Win32/COM calls that read them can run the window procedure (STA message pumping).
pub(crate) unsafe fn refresh_page(hwnd: HWND) {
    if APP.with_borrow(|a| a.page == NET_PAGE) {
        netdata::read(); // `net_arrived` shows what it found
    }
    unsafe { show_page(hwnd) }
}

/// Builds the rows of a page that does not have them yet (the start skips what is not on screen).
pub(crate) fn fill(i: usize) {
    if APP.with_borrow(|a| a.pages.get(i).is_none_or(|p| !p.rows.is_empty())) {
        return;
    }
    if i == NET_PAGE {
        netdata::read();
    }
    let rows = pages_for(|j| j == i).swap_remove(i).rows; // outside the borrow, as in show_page
    APP.with_borrow_mut(|a| a.pages[i].rows = rows);
}

/// The network was read in its thread.
pub(crate) unsafe fn net_arrived(hwnd: HWND) {
    // a Properties request from the bar resolves against this fresh read, by GUID exactly
    let pending = PENDING_NET_PROPS.with_borrow_mut(|p| p.take());
    let mut scroll_to: Option<String> = None;
    if let Some(req) = pending {
        let found = req.guid.as_deref().and_then(|guid| {
            netdata::get().and_then(|d| d.adapters.into_iter().find(|a| a.guid.eq_ignore_ascii_case(guid)).map(|a| a.guid))
        });
        match found {
            Some(guid) => {
                // the expanded state is the GUID itself, so a same-named card is not expanded with it
                EXPANDED.with_borrow_mut(|e| *e = Some(guid.clone()));
                scroll_to = Some(guid);
            }
            None => {
                // say so and expand nothing: never another card in the missing one's place
                EXPANDED.with_borrow_mut(|e| *e = None);
                let msg = match &req.ssid {
                    Some(ssid) => tf!("Адаптер сети «{ssid}» не найден: ничего не раскрыто", "The adapter for \"{ssid}\" was not found: nothing was expanded", ja: "「{ssid}」のアダプターが見つかりません: 何も展開されていません", pt: "O adaptador de \"{ssid}\" não foi encontrado: nada foi expandido", zh: "找不到“{ssid}”的网卡：没有展开任何网卡", es: "No se encontró el adaptador de «{ssid}»: no se expandió nada", de: "Der Adapter für „{ssid}“ wurde nicht gefunden: nichts wurde aufgeklappt", fr: "La carte de « {ssid} » est introuvable : rien n’a été déplié", tr: "\"{ssid}\" bağdaştırıcısı bulunamadı: hiçbir şey açılmadı", tw: "找不到「{ssid}」的網路介面卡：沒有展開任何介面卡", uk: "Адаптер мережі «{ssid}» не знайдено: нічого не розкрито"),
                    None => t!("Текущий адаптер не найден: ничего не раскрыто", "The current adapter was not found: nothing was expanded", ja: "現在のアダプターが見つかりません: 何も展開されていません", pt: "O adaptador atual não foi encontrado: nada foi expandido", zh: "找不到当前连接的网卡：没有展开任何网卡", es: "No se encontró el adaptador actual: no se expandió nada", de: "Der aktuelle Adapter wurde nicht gefunden: nichts wurde aufgeklappt", fr: "La carte actuelle est introuvable : rien n’a été déplié", tr: "Geçerli bağdaştırıcı bulunamadı: hiçbir şey açılmadı", tw: "找不到目前連線的網路介面卡：沒有展開任何介面卡", uk: "Поточний адаптер не знайдено: нічого не розкрито").into(),
                };
                APP.with_borrow_mut(|a| a.msg = Some(msg));
                unsafe { SetTimer(hwnd, MSG_TIMER, MSG_MS, None) };
            }
        }
    }
    if APP.with_borrow(|a| a.page == NET_PAGE) {
        unsafe { show_page(hwnd) }
    } else {
        let rows = network_rows();
        APP.with_borrow_mut(|a| if let Some(p) = a.pages.get_mut(NET_PAGE) { p.rows = rows });
    }
    if let Some(guid) = scroll_to {
        unsafe { scroll_to_ip(hwnd, &guid) };
    }
}

/// A Properties request the bar left for this window (see `common::settings::net_props`): opens the
/// Network page and lets the fresh network read resolve it. Called when the window opens and when a
/// second launch shows it again; no request, nothing happens.
pub(crate) unsafe fn queue_net_properties(hwnd: HWND) {
    if let Some(req) = winrust_common::settings::take_network_properties() {
        PENDING_NET_PROPS.with_borrow_mut(|p| *p = Some(req));
        unsafe { goto(hwnd, NET_PAGE) }; // reads the network fresh; net_arrived resolves the request
    }
}

/// Expands the adapter with this GUID (a Wi-Fi row's Properties, inside this window) and scrolls to
/// its IP rows; a GUID no adapter has says so and expands nothing.
pub(crate) unsafe fn expand_adapter_by_guid(hwnd: HWND, guid: &str, ssid: Option<&str>) {
    PENDING_NET_PROPS.with_borrow_mut(|p| *p = Some(winrust_common::settings::NetProps { guid: Some(guid.to_string()), ssid: ssid.map(str::to_string) }));
    unsafe {
        netdata::read(); // net_arrived resolves it against the fresh read
        refresh_page(hwnd);
    }
}

/// The IP selector row of the adapter with GUID `guid` in the page's rows: the first IP action row after its
/// adapter row. Pure over (is this adapter's row, is an IP action row) so the rule is tested.
fn ip_row_from(flags: &[(bool, bool)]) -> Option<usize> {
    let start = flags.iter().position(|&(adapter, _)| adapter)?;
    flags[start..].iter().position(|&(_, ip)| ip).map(|i| start + i)
}

/// Scrolls the Network page so the IP selector of the adapter with GUID `guid` is at the top of the rows.
unsafe fn scroll_to_ip(hwnd: HWND, guid: &str) {
    unsafe {
        let idx = APP.with_borrow(|a| {
            let rows = &a.pages.get(NET_PAGE)?.rows;
            let flags: Vec<(bool, bool)> = rows
                .iter()
                .map(|r| match r {
                    Row::Adapter(ad, _) => (ad.guid.eq_ignore_ascii_case(guid), false), // by GUID: a same-named card's rows are not this one's
                    Row::Item(_, _, Cmd::Net(act)) => (false, matches!(act.op, netops::Op::IpAuto | netops::Op::Manual)),
                    _ => (false, false),
                })
                .collect();
            ip_row_from(&flags)
        });
        if let Some(idx) = idx {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            APP.with_borrow_mut(|a| a.scroll = (ROW_H * idx as i32).clamp(0, view_max(a, rc.right, rc.bottom)));
            InvalidateRect(hwnd, null(), 0);
        }
    }
}

unsafe fn show_page(hwnd: HWND) {
    unsafe {
        let (page, busy, mut apps) = APP.with_borrow_mut(|a| (a.page, a.pick.is_some() || a.drag.is_some() || a.arr.is_some(), a.apps.take()));
        let (rows, layout) = if busy { (None, None) } else { (dynamic(page, &mut apps), (page == 0).then(display::layout)) };
        APP.with_borrow_mut(|a| {
            a.apps = apps;
            if let Some(l) = layout {
                a.layout = l;
            }
            if let Some(rows) = rows {
                if let Some(p) = a.pages.get_mut(page) {
                    p.rows = rows;
                }
                // the overview and the pages of cards light up a card, not a row
                let cards = a.home || a.page == SECURITY_PAGE && security::is_home() || a.page == TOPBAR_PAGE && topbar_opts::is_home();
                a.hover = a.hover.filter(|&i| cards || a.pages.get(a.page).is_some_and(|p| i < p.rows.len()));
            }
        });
        clamp_scroll(hwnd, 0);
        InvalidateRect(hwnd, null(), 0);
    }
}

/// Opens page `i` (the pages that change by themselves are read fresh).
pub(crate) unsafe fn goto(hwnd: HWND, i: usize) {
    unsafe {
        close_prompt(hwnd);
        let search = GetDlgItem(hwnd, APP_SEARCH);
        if !search.is_null() {
            SetFocus(hwnd);
            DestroyWindow(search);
        }
        APP.with_borrow_mut(|a| {
            (a.pick, a.armed, a.found) = (None, None, None);
            (a.page, a.scroll, a.hover, a.home) = (i, 0, None, false);
            a.app_query.clear();
            if i == APPS_PAGE {
                a.apps = None; // read the programs again
            }
            if i == SECURITY_PAGE {
                security::close_view();
                security::forget();
            }
            if i == TOPBAR_PAGE {
                topbar_opts::go_cards();
            }
        });
        fill(i);
        // Reads below can pump messages: the first paint of the page must already know that it is new.
        fx::FX.with_borrow_mut(|f| f.enter());
        match i {
            APPS_PAGE => {
                open_app_search(hwnd);
                ext::read_programs(ping);
            }
            0 => bright::refresh(ping),
            NET_PAGE => {
                wifi::scan();
                hotspot::refresh(ping);
            }
            BT_PAGE => bt::refresh(ping),
            2 => {
                ext::measure_temp(ping);
                ext::measure_bin(ping);
            }
            _ => {}
        }
        refresh_page(hwnd);
    }
}

/// Grabs the slider `dial` whose bar runs from `l` to `r`, setting it to where it was pressed.
pub(crate) unsafe fn start_drag(hwnd: HWND, dial: Dial, l: i32, r: i32, x: i32) {
    if dial.level().is_none() {
        return; // no such device: the bar is only a track
    }
    let failed = !dial.set(slider_value(x, l, r), note);
    if failed {
        note(crate::types::sound_refused());
    }
    APP.with_borrow_mut(|a| a.drag = Some(Drag { dial, l, r, failed }));
    unsafe { SetCapture(hwnd) };
}

/// Closes a Security or Topbar sub-page back to its card grid.
pub(crate) unsafe fn close_subview(hwnd: HWND) -> bool {
    let closed = APP.with_borrow(|a| {
        if a.home {
            return false;
        }
        if a.page == SECURITY_PAGE && !security::is_home() {
            security::close_view();
            return true;
        }
        if a.page == TOPBAR_PAGE && !topbar_opts::is_home() {
            topbar_opts::close_view();
            return true;
        }
        false
    });
    if closed {
        APP.with_borrow_mut(|a| { (a.scroll, a.hover, a.armed) = (0, None, None); });
        unsafe {
            refresh_page(hwnd);
            InvalidateRect(hwnd, null(), 0);
        }
    }
    closed
}

/// Back to the overview (or from a Security / Topbar sub-page to its cards).
pub(crate) unsafe fn go_home(hwnd: HWND) {
    unsafe {
        if close_subview(hwnd) {
            return;
        }
        close_prompt(hwnd);
        let search = GetDlgItem(hwnd, APP_SEARCH);
        if !search.is_null() {
            SetFocus(hwnd);
            DestroyWindow(search);
        }
        APP.with_borrow_mut(|a| {
            (a.pick, a.armed) = (None, None);
            (a.scroll, a.hover, a.home) = (0, None, true);
            a.app_query.clear();
        });
        overview::read_display();
        overview::refresh();
        bright::refresh(ping);
        fx::FX.with_borrow_mut(|f| f.enter());
        InvalidateRect(hwnd, null(), 0);
    }
}


/// The most the view on screen (the overview, the Security cards or the rows of a page) can be scrolled (logical px) in a
/// client area `cw` x `ch` (device px).
pub(crate) fn view_max(a: &App, cw: i32, ch: i32) -> i32 {
    if a.home {
        overview::max_scroll(cw, ch, a.dpi)
    } else if a.page == SECURITY_PAGE && security::is_home() {
        security::home_max_scroll(cw, ch, a.dpi.max(1))
    } else if a.page == TOPBAR_PAGE && topbar_opts::is_home() {
        topbar_opts::home_max_scroll(cw, ch, a.dpi.max(1))
    } else {
        max_scroll(a.pages.get(a.page).map_or(0, |p| p.rows.len()), ch * 96 / a.dpi.max(1))
    }
}

pub(crate) unsafe fn clamp_scroll(hwnd: HWND, by: i32) {
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        APP.with_borrow_mut(|a| {
            a.scroll = (a.scroll + by).clamp(0, view_max(a, rc.right, rc.bottom));
            a.nav_scroll = a.nav_scroll.clamp(0, sidebar::max_scroll(sidebar::entries(&a.pages, &a.nav_query).len(), rc.bottom * 96 / a.dpi.max(1)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::ip_row_from;

    #[test]
    fn ip_row_is_the_first_ip_action_after_its_adapter() {
        // header, adapter A, its IP rows, details, adapter B, its IP rows
        let flags = [(false, false), (true, false), (false, true), (false, true), (false, false), (false, false), (false, true)];
        assert_eq!(ip_row_from(&flags), Some(2));
        // the second adapter's selector is not the first one's
        let flags = [(false, false), (false, true), (true, false), (false, true)];
        assert_eq!(ip_row_from(&flags), Some(3));
        assert_eq!(ip_row_from(&[(false, true)]), None, "no such adapter");
        assert_eq!(ip_row_from(&[(true, false), (false, false)]), None, "adapter without IP rows");
    }
}
