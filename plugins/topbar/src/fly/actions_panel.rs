//! topbar flyouts: calendar, notification, network, Start, and power actions.

use super::*;

/// The notification list's right-click menu rows: reply (only where the toast itself
/// offers one — WeChat/QQ do not, and the row says so by staying grey), open, dismiss.
pub(super) fn note_menu_rows(replyable: bool) -> [(usize, bool); 3] {
    [(1, replyable), (2, true), (3, true)]
}

pub(super) unsafe fn note_menu(hw: HWND, id: u32, x: i32, y: i32) {
    let Some(note) = crate::notif::LIST.lock().unwrap().iter().flatten().find(|n| n.id == id).cloned() else { return };
    let m = CreatePopupMenu();
    if m.is_null() {
        return;
    }
    let labels = [
        t!("Ответить", "Reply", zh: "回复这条", tw: "回覆這條", uk: "Відповісти"),
        t!("Открыть приложение", "Open the app", zh: "打开应用", tw: "開啟應用程式", uk: "Відкрити програму"),
        t!("Убрать уведомление", "Dismiss", zh: "消除这条通知", tw: "消除這條通知", uk: "Прибрати сповіщення"),
    ];
    for ((cmd, enabled), label) in note_menu_rows(note.reply.is_some()).into_iter().zip(labels) {
        AppendMenuW(m, if enabled { MF_STRING } else { MF_STRING | MF_GRAYED }, cmd, wide(label).as_ptr());
    }
    let mut pt = POINT { x, y };
    ClientToScreen(hw, &mut pt);
    i18n::style::menus();
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hw, null());
    DestroyMenu(m);
    match cmd {
        1 if note.reply.is_some() => {
            close();
            crate::notif::reply_ui::open(&note, Some(hw as isize)); // the card follows this panel's screen
        }
        2 => run_act(Act::NoteOpen(id), zeroed(), x),
        3 => run_act(Act::Note(id), zeroed(), x),
        _ => {}
    }
}

pub(super) unsafe fn run_panel_act(a: Act, rect: RECT, x: i32) {
    match a {
        Act::CalPrev | Act::CalNext => {
            let (mut y, mut m) = CAL.get();
            m += if a == Act::CalNext { 1 } else { -1 };
            (y, m) = if m < 1 { (y - 1, 12) } else if m > 12 { (y + 1, 1) } else { (y, m) };
            CAL.set((y, m));
        }
        Act::Note(id) => crate::notif::dismiss(id),
        Act::NoteOpen(id) => {
            crate::notif::mark_seen(id);
            if READING.get() == Some(id) {
                READING.set(None);
            } else {
                let note = crate::notif::LIST.lock().unwrap().iter().flatten().find(|n| n.id == id).cloned();
                match crate::notif::activate(id) {
                    crate::notif::Opened::Failed => {
                        NOTE_SCROLL.set(0);
                        READING.set(Some(id)); // read it here instead
                    }
                    opened => {
                        crate::notif::dismiss(id);
                        close();
                        if opened == crate::notif::Opened::App && note.as_ref().is_some_and(crate::notif::chat_app) {
                            crate::island::toast(t!("Открыто приложение, диалог не найден", "App opened; conversation not located", tw: "已開啟應用，未能定位到會話", zh: "已打开应用，未能定位到会话", es: "App abierta; conversación no localizada", uk: "Програму відкрито, діалог не знайдено"));
                        }
                    }
                }
            }
        }
        Act::NoteClear => crate::notif::clear(),
        Act::CalToday => {
            let t = display_now();
            CAL.set((t.wYear as i32, t.wMonth as i32));
            SELDAY.set((0, 0, 0));
            REM_PAST.set(false);
        }
        Act::CalDay(d) => {
            let (y, m) = CAL.get();
            SELDAY.set((y, m, d));
            REM_PAST.set(false);
        }
        Act::RemEvery => {
            use crate::rem::Every;
            REM_PAST.set(false);
            REM_EVERY.set(match REM_EVERY.get() {
                Every::Once => Every::Day,
                Every::Day => Every::Week,
                Every::Week => Every::Month(0), // the picked day's number, once it is added
                Every::Month(_) => Every::Once,
            });
        }
        Act::RemTime(choice) => quick_time::activate(choice),
        Act::RemAdd => {
            REM_PAST.set(false);
            rem_commit();
        }
        Act::RemDel(i) => {
            if let Some(r) = calendar_page().reminders.0.get(i) {
                crate::rem::remove(r);
            }
        }
        Act::Net(i) => {
            // a click on the row only opens it: the Connect/Disconnect button under it is what acts
            if let Some(net) = NETS.with_borrow(|n| n.get(i).map(|n| (n.ssid.clone(), n.g))) {
                NET_PICK.with_borrow_mut(|p| *p = if p.as_ref().is_some_and(|(ssid, g)| *ssid == net.0 && same_adapter(g, &net.1)) { None } else { Some(net) });
                resize_state_panel(FH.get(), Kind::Wifi);
                InvalidateRect(FH.get(), null(), 0);
            }
        }
        Act::NetGo(i) => match NETS.with_borrow(|n| n.get(i).map(|n| (n.connected, n.ways.len(), CONNECTING.with_borrow(|c| c.as_ref().is_some_and(|c| c.0 == n.ssid))))) {
            None | Some((true, _, _)) | Some((_, _, true)) => {} // already joining: the button hides, its strip must not re-join
            Some((_, 2.., _)) => open_ctx(i, x, rect.bottom), // several adapters see it: the menu asks which one joins (#1572)
            _ => join_with(i, 0),
        },
        Act::NetOff(i) => {
            // only the clicked network's adapter: a second adapter keeps its connection (#1335)
            let done = NETS.with_borrow(|n| disconnect_target(n, i))
                .is_some_and(|g| with_iface(&g, |h, g| WlanDisconnect(h, g, null()) == 0).unwrap_or(false));
            CONNECTING.set(None);
            NET_PICK.set(None);
            NOTE.set(if done { t!("Отключено", "Disconnected", ja: "切断", pt: "Desconectado", zh: "已断开", es: "Desconectado", de: "Getrennt", fr: "Déconnecté", tr: "Bağlı değil", tw: "已中斷連線", uk: "Відключено").into() }
                else { t!("Не удалось отключиться", "Could not disconnect", zh: "断开失败，请重试", tw: "中斷連線失敗，請重試").into() });
            networks_changed();
        }
        Act::Ctx(j) => {
            let Some((ssid, g, ..)) = CTX.take() else { return };
            let row = NETS.with_borrow(|n| row_of(n, &ssid, &g));
            match ctx_items(&ssid, &g).get(j as usize).map(|i| i.1) {
                Some(0) => {
                    if let Some(i) = row {
                        run_act(Act::NetGo(i), rect, x);
                    }
                }
                Some(1) => {
                    if let Some(i) = row {
                        run_act(Act::NetOff(i), rect, x);
                    }
                }
                Some(k @ CTX_WAY..) => {
                    if let Some(i) = row {
                        join_with(i, (k - CTX_WAY) as usize);
                    }
                }
                Some(2) => forget(&ssid),
                Some(3) => {
                    open(&wide("ms-settings:network-wifisettings"));
                    close();
                }
                Some(4) => {
                    // Windows' Properties for the network: our network page with this row's adapter
                    // expanded at its IP rows, named by GUID (and SSID) — never a generic page, and
                    // never some other Wi-Fi card when this one is gone
                    let guid = crate::link::guid_text(g.data1, g.data2, g.data3, g.data4);
                    winrust_common::settings::open_network_properties(Some(&guid), Some(&ssid));
                    close();
                }
                _ => {}
            }
        }
        Act::App(i) => {
            if launch(i) {
                close();
            }
        }
        Act::Fav(ai) => {
            let Some(app) = APPS.lock().unwrap().get(ai).cloned() else { return };
            if app.is_store {
                bump_name(&app.name);
            }
            open(&app.path);
            close();
        }
        Act::PinGroupBackdrop | Act::PinGroupCard => {
            close_pin_group(FH.get(), true);
        }
        Act::PinGroupTitle => {
            start_group_rename(FH.get(), rect, x);
        }
        Act::PinItem(idx) => {
            // In Win7 style Start, a pin item is a left-column row: open its app, or open its group card for a group.
            // Non-Win7 styles activate pins on mouse-up via activate_pin_item in finish_pin_drag.
            if style() == i18n::style::Style::Win7 {
                let item = lock_pins().items.get(idx).cloned();
                match item {
                    Some(crate::start_pins::StartItem::App(path)) => {
                        launch_path(&path);
                        close();
                    }
                    Some(crate::start_pins::StartItem::Group { .. }) => {
                        POWER_MENU.set(false);
                        open_pin_group_at(idx, rect);
                    }
                    None => {}
                }
            }
        }
        Act::PinGroupMember(_) => {}
        Act::PowerMenu => {
            // Win7 Start's shut-down arrow: open or close the power menu above the button.
            if style() == i18n::style::Style::Win7 {
                let (w, h) = size(Kind::Start);
                let open = !POWER_MENU.get() && win7::power_menu_rows(w, h, power_order().len()) > 0;
                POWER_MENU.set(open);
                CONFIRM.set(-1);
                OVER.set(None);
                if open {
                    close_pin_group(FH.get(), true);
                }
            }
        }
        Act::PowerMenuClose => {
            POWER_MENU.set(false);
            OVER.set(None);
        }
        // lock, sleep, hibernate, restart and shut down ask first (two buttons in place of the icons); nothing happens
        // before the red one is pressed
        Act::Power(p) if !crate::mac() => {
            POWER_MENU.set(false);
            CONFIRM.set(p as i32);
            OVER.set(None); // the question's buttons now sit where the icons were: no stale hover (and name hint) of the icon
        }
        Act::PowerNo => {
            CONFIRM.set(-1);
            OVER.set(None);
        }
        Act::Power(p) | Act::PowerGo(p) => {
            if a == Act::Power(p) && matches!(p, 2 | 3 | 5) && CONFIRM.get() != p as i32 {
                CONFIRM.set(p as i32); // the macOS style: the first click only arms it
                return;
            }
            close();
            match p {
                0 => {
                    let _ = Command::new(winrust_common::launch::system_program("rundll32.exe")).args(["user32.dll,LockWorkStation"]).creation_flags(NO_WINDOW).spawn();
                }
                1 => {
                    // on its own thread: the call returns only after wake-up
                    crate::shared::spawn(sleep_now);
                }
                // the macOS style with a Windows update waiting: the buttons say "Update and ...", and do that
                2 if update_at_power() && crate::mac::power_with_update(true) => {}
                3 if update_at_power() && crate::mac::power_with_update(false) => {}
                2 => {
                    let args = winrust_common::power::Action::Restart.shutdown_args().unwrap_or(&["/r", "/t", "0"]);
                    let _ = Command::new(winrust_common::launch::system_program("shutdown")).args(args).creation_flags(NO_WINDOW).spawn();
                }
                4 => {
                    let _ = Command::new(winrust_common::launch::system_program("shutdown")).arg("/h").creation_flags(NO_WINDOW).spawn();
                }
                5 => {
                    let _ = winrust_common::power::Action::SignOut.run();
                }
                6 => crate::switch_user(),
                _ => {
                    let args = winrust_common::power::Action::ShutDown.shutdown_args().unwrap_or(&["/s", "/t", "0"]);
                    let _ = Command::new(winrust_common::launch::system_program("shutdown")).args(args).creation_flags(NO_WINDOW).spawn();
                }
            }
        }
        _ => {}
    }
}
