//! Clicking a notification push: open the app (and its message) it came from.
use super::{same_app, Note};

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

/// Clicking a push: bring the app's window (and with it the message) to the front; an app
/// that lives in the tray (WeChat, QQ) is opened by clicking its tray icon, as Explorer would;
/// a packaged app with no window is activated by its id. False: nothing could be opened.
pub fn open_note(n: &Note) -> bool {
    let wins: Vec<_> = crate::BTNS.with_borrow(|b| b.iter().flat_map(|b| b.wins.iter().copied()).collect());
    for w in wins {
        unsafe {
            let exe = crate::apps::exe_of(w);
            let base = exe.rsplit('\\').next().unwrap_or("");
            if belongs(n, base, &crate::buttons::win_meta(w).0) {
                winrust_common::fg::force_restore(w);
                if windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() == w {
                    return true;
                }
            }
        }
    }
    let tray = crate::TAPPS.with_borrow(|t| {
        t.iter().find(|x| belongs(n, &x.key, "") && !x.hwnd.is_null() && x.cb != 0).map(|x| (x.hwnd, x.uid, x.cb, x.ver))
    });
    if let Some(t) = tray {
        unsafe { crate::tray::tray_click(t, true) };
        return true;
    }
    if n.aumid.contains('!') {
        return unsafe { crate::activate::activate_app(&n.aumid) };
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn chat_apps_match_by_alias_exe_and_id() {
        let n = |app: &str, aumid: &str| crate::notif::Note { id: 1, aumid: aumid.into(), app: app.into(), text: String::new() };
        assert!(super::belongs(&n("微信", ""), "wechat.exe", ""));
        assert!(super::belongs(&n("QQ", "Tencent.QQ"), "qq.exe", ""));
        assert!(super::belongs(&n("", "wechat.exe"), "wechat.exe", "")); // a tray balloon carries the exe name
        assert!(super::belongs(&n("Mail", "Mail!App"), "other.exe", "mail!app"));
        assert!(!super::belongs(&n("微信", ""), "qq.exe", ""));
        assert!(!super::belongs(&n("", ""), "wechat.exe", ""));
    }

}
