//! Clicking a notification push: open the app (and its message) it came from.
use super::{locate, same_app, Note};

/// What clicking a notification managed to open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opened {
    /// The conversation itself was found and selected (WeChat/QQ session row).
    Located,
    /// Only the app was brought forward; no deep link to the message exists.
    App,
    /// Nothing could be opened; the notification is kept.
    Failed,
}

/// Known chat apps by the names Windows and the apps themselves use: a notification's app
/// name / id rarely equals the exe name (微信 -> WeChat.exe), so they are matched by alias.
const ALIASES: &[(&str, &[&str])] = &[
    ("wechat", &["wechat", "weixin", "微信"]),
    ("qq", &["qq", "腾讯qq"]),
    ("dingtalk", &["dingtalk", "钉钉"]),
    ("feishu", &["feishu", "lark", "飞书"]),
    ("telegram", &["telegram"]),
    ("discord", &["discord"]),
    ("whatsapp", &["whatsapp"]),
    ("slack", &["slack"]),
    ("teams", &["teams", "microsoft teams"]),
    ("outlook", &["outlook"]),
];

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Does this notification belong to the app whose exe stem / window app id is `exe`/`win_id`?
fn belongs(n: &Note, exe: &str, win_id: &str) -> bool {
    if same_app(&n.aumid, win_id) {
        return true;
    }
    let stem = norm(exe.trim_end_matches(".exe"));
    if stem.is_empty() {
        return false;
    }
    let (app, id) = (norm(&n.app), norm(&n.aumid));
    if stem == id || stem == app || (!app.is_empty() && (app.contains(&stem) || stem.contains(&app))) {
        return true;
    }
    ALIASES.iter().any(|(key, names)| {
        (stem.contains(key) || norm(win_id).contains(key))
            && names.iter().any(|a| app.contains(&norm(a)) || id.contains(&norm(a)))
    })
}

/// WeChat/QQ: the two whose messages people expect a click to land on the conversation.
pub fn chat_app(n: &Note) -> bool {
    let (app, id, sender) = (norm(&n.app), norm(&n.aumid), norm(&n.sender));
    ALIASES[..2].iter().any(|(key, names)| {
        id.contains(key) || names.iter().any(|a| app.contains(&norm(a)) || id.contains(&norm(a)))
            || (!sender.is_empty() && names.iter().any(|a| sender == norm(a)))
    })
}

fn generic(s: &str) -> bool {
    let s = norm(s);
    s.is_empty() || ALIASES.iter().any(|(key, names)| s == *key || names.iter().any(|a| s == norm(a)))
}

/// The conversation to look for: the toast's sender, a balloon title that is not the app,
/// or the head of "sender: message". Empty when the notification does not say.
fn sender_of(n: &Note) -> String {
    for cand in [&n.sender, &n.app] {
        let cand = cand.trim().trim_end_matches([':', '：']);
        if !generic(cand) && cand.chars().count() <= 40 {
            return cand.to_string();
        }
    }
    if let Some((head, _)) = n.text.split_once([':', '：']) {
        let head = head.trim();
        if !generic(head) && head.chars().count() <= 40 && !head.contains(' ') {
            return head.to_string();
        }
    }
    String::new()
}

/// After the app is in front, look for the sender's session row a few times while its
/// list builds. True only when the row was really selected.
unsafe fn locate_in(window: windows_sys::Win32::Foundation::HWND, n: &Note) -> bool {
    if !chat_app(n) {
        return false;
    }
    let sender = sender_of(n);
    if sender.is_empty() {
        return false;
    }
    for i in 0..4 {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(180));
        }
        if locate::locate(windows::Win32::Foundation::HWND(window as _), &sender) {
            return true;
        }
    }
    false
}

/// The app window in front right now, when it is this notification's app (after a tray click
/// opened it): waited for briefly, as the window takes a moment to come up.
unsafe fn front_window(n: &Note) -> Option<windows_sys::Win32::Foundation::HWND> {
    for i in 0..12 {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(70));
        }
        let w = windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        if !w.is_null() {
            let exe = crate::apps::exe_of(w);
            let base = exe.rsplit('\\').next().unwrap_or("");
            if belongs(n, base, &crate::buttons::win_meta(w).0) {
                return Some(w);
            }
        }
    }
    None
}

/// Clicking a push: bring the app's window to the front; an app that lives in the tray
/// (WeChat, QQ) is opened by clicking its tray icon, as Explorer would; a packaged app
/// with no window is activated by its id. For WeChat/QQ the sender's session row is then
/// selected when UI Automation can see it (`Opened::Located`); otherwise only the app
/// opened (`Opened::App`) -- there is no public deep link to the conversation.
pub fn open_note(n: &Note) -> Opened {
    let wins: Vec<_> = crate::BTNS.with_borrow(|b| b.iter().flat_map(|b| b.wins.iter().copied()).collect());
    for w in wins {
        unsafe {
            let exe = crate::apps::exe_of(w);
            let base = exe.rsplit('\\').next().unwrap_or("");
            if belongs(n, base, &crate::buttons::win_meta(w).0) {
                winrust_common::fg::force_restore(w);
                if windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() == w {
                    return if locate_in(w, n) { Opened::Located } else { Opened::App };
                }
            }
        }
    }
    let tray = crate::TAPPS.with_borrow(|t| {
        t.iter().find(|x| belongs(n, &x.key, "") && !x.hwnd.is_null() && x.cb != 0).map(|x| (x.hwnd, x.uid, x.cb, x.ver))
    });
    if let Some(t) = tray {
        unsafe {
            crate::tray::tray_click(t, true);
            if chat_app(n) {
                if let Some(w) = front_window(n) {
                    return if locate_in(w, n) { Opened::Located } else { Opened::App };
                }
            }
        }
        return Opened::App;
    }
    if n.aumid.contains('!') && unsafe { crate::activate::activate_app(&n.aumid) } {
        return Opened::App;
    }
    Opened::Failed
}

#[cfg(test)]
mod tests {
    #[test]
    fn chat_apps_match_by_alias_exe_and_id() {
        let n = |app: &str, aumid: &str| crate::notif::Note { id: 1, aumid: aumid.into(), app: app.into(), text: String::new(), sender: String::new() };
        assert!(super::belongs(&n("微信", ""), "wechat.exe", ""));
        assert!(super::belongs(&n("QQ", "Tencent.QQ"), "qq.exe", ""));
        assert!(super::belongs(&n("", "wechat.exe"), "wechat.exe", "")); // a tray balloon carries the exe name
        assert!(super::belongs(&n("Mail", "Mail!App"), "other.exe", "mail!app"));
        assert!(!super::belongs(&n("微信", ""), "qq.exe", ""));
        assert!(!super::belongs(&n("", ""), "wechat.exe", ""));
    }

    #[test]
    fn sender_comes_from_the_toast_not_the_app_name() {
        let mut n = crate::notif::Note { id: 1, aumid: "wechat.exe".into(), app: "微信".into(), text: "张三 你好".into(), sender: "张三".into() };
        assert!(super::chat_app(&n));
        assert_eq!(super::sender_of(&n), "张三");
        n.sender = String::new();
        n.app = "李四".into(); // a balloon title is the conversation
        assert_eq!(super::sender_of(&n), "李四");
        n.app = "QQ".into();
        n.aumid = "QQ.exe".into();
        n.text = "王五：你好".into();
        assert!(super::chat_app(&n));
        assert_eq!(super::sender_of(&n), "王五");
        n.text = "你好".into();
        assert_eq!(super::sender_of(&n), ""); // nothing says who: app only, said out loud
    }
}
