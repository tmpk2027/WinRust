//! Clicking a notification push: open the app (and its message) it came from.
use super::{locate, same_app, Note};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetForegroundWindow, GetWindowRect, GetWindowTextLengthW, IsIconic, IsWindow, IsWindowVisible, ShowWindow, SW_SHOW};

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

/// One app under every name it uses (微信 -> Weixin.exe, 飞书 -> Lark.exe): both sides naming one group belong together.
const GROUPS: &[&[&str]] = &[
    &["wechat", "weixin", "微信", "腾讯微信"], &["qq", "qqnt", "腾讯qq"], &["dingtalk", "dingding", "钉钉"],
    &["feishu", "lark", "飞书"], &["telegram", "电报"], &["discord"], &["whatsapp"], &["slack"],
    &["teams", "msteams", "microsoftteams"], &["outlook", "olk", "microsoftoutlook"],
    &["msedge", "microsoftedge"], &["code", "vscode", "visualstudiocode"], &["windowsterminal", "terminal"],
];

/// Host processes whose window stands for many apps: only an exact AUMID may claim one.
const HOSTS: &[&str] = &["applicationframehost", "explorer", "shellexperiencehost", "startmenuexperiencehost", "textinputhost", "runtimebroker", "svchost", "dwm"];

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

fn segments(id: &str) -> Vec<String> {
    id.split(|c: char| !c.is_alphanumeric()).map(norm).filter(|s| !s.is_empty()).collect()
}

/// Short tokens (qq, olk, code) match whole, so QQMusic is never taken for QQ; long ones may sit in a longer stem.
fn stem_in(stem: &str, group: &[&str]) -> bool {
    group.iter().any(|t| stem == *t || (t.len() >= 5 && stem.contains(t)))
}

/// The notification names this group, by app name or an AUMID segment.
fn note_in(n: &Note, group: &[&str]) -> bool {
    let app = norm(&n.app);
    let segs = segments(&n.aumid);
    group.iter().any(|t| {
        app == *t || segs.iter().any(|s| s == t) || (t.chars().count() >= 3 && app.contains(t)) || (t.len() >= 5 && norm(&n.aumid).contains(t))
    })
}

/// Does this notification belong to the app whose exe stem / window app id is `exe`/`win_id`?
fn belongs(n: &Note, exe: &str, win_id: &str) -> bool {
    if same_app(&n.aumid, win_id) {
        return true;
    }
    let base = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    let stem = norm(base.trim_end_matches(".exe").trim_end_matches(".EXE"));
    if stem.is_empty() || HOSTS.contains(&stem.as_str()) {
        return false;
    }
    if GROUPS.iter().any(|g| stem_in(&stem, g) && note_in(n, g)) {
        return true;
    }
    let (app, id) = (norm(&n.app), norm(&n.aumid));
    stem == app
        || segments(&n.aumid).contains(&stem)
        || (stem.len() >= 4 && app.contains(&stem)) // chrome.exe, "Google Chrome"
        || (app.len() >= 5 && stem.contains(&app))
        || (stem.len() >= 6 && id.contains(&stem))
}

/// A tray icon whose tooltip names the app (its exe key may not: a helper process).
fn tip_belongs(n: &Note, tip: &str) -> bool {
    let tip = norm(tip);
    let app = norm(&n.app);
    (tip == app || (app.len() >= 3 && tip.contains(&app))) || GROUPS.iter().any(|g| note_in(n, g) && g.iter().any(|t| t.chars().count() >= 3 && tip.contains(t)))
}

/// WeChat/QQ: the two whose messages people expect a click to land on the conversation.
pub fn chat_app(n: &Note) -> bool {
    GROUPS[..2].iter().any(|g| note_in(n, g) || g.iter().any(|t| norm(&n.sender) == *t))
}

fn generic(s: &str) -> bool {
    let s = norm(s);
    s.is_empty() || GROUPS.iter().copied().flatten().any(|t| s == *t)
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
unsafe fn locate_in(window: HWND, n: &Note) -> bool {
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

fn verdict(alive: bool, foreground: bool, visible: bool, iconic: bool, located: bool) -> Opened { // alive+front, or restored+visible; died/minimized/hidden = Failed, notification kept
    match (located, alive && (foreground || (visible && !iconic))) {
        (true, _) => Opened::Located, (false, true) => Opened::App, (false, false) => Opened::Failed,
    }
}
unsafe fn bring_found(w: HWND, n: &Note) -> Opened { // bring, then read the result back before calling it opened
    crate::activate::bring(w);
    for i in 0..6 {
        if GetForegroundWindow() == w { break; }
        if i < 5 { std::thread::sleep(std::time::Duration::from_millis(60)); }
    }
    let located = locate_in(w, n);
    verdict(IsWindow(w) != 0, GetForegroundWindow() == w, IsWindowVisible(w) != 0, IsIconic(w) != 0, located)
}

/// Best visible top-level window of the app (or of `exe`), button or not, any desktop; helper-sized ones excluded.
unsafe fn visible_window(n: &Note, exe: Option<&str>) -> Option<HWND> {
    struct Ctx<'a> {
        n: &'a Note,
        exe: Option<&'a str>,
        best: Option<(i64, HWND)>,
    }
    unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> i32 {
        let c = &mut *(lp as *mut Ctx);
        if IsWindowVisible(h) == 0 || crate::activate::is_shell_window(h) {
            return 1;
        }
        let mut pid = 0;
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(h, &mut pid);
        if pid == std::process::id() {
            return 1;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut r) == 0 || r.right - r.left < 120 || r.bottom - r.top < 60 {
            return 1;
        }
        let path = crate::apps::exe_of(h);
        // win_meta loads icons: ask it only for a packaged id the exe alone cannot claim
        let hit = c.exe.is_some_and(|e| !e.is_empty() && path.eq_ignore_ascii_case(e))
            || belongs(c.n, &path, "")
            || (c.n.aumid.contains('!') && same_app(&c.n.aumid, &crate::buttons::win_meta(h).0));
        if hit {
            let score = (GetForegroundWindow() == h) as i64 * 4 + (IsIconic(h) == 0) as i64 * 2 + (GetWindowTextLengthW(h) > 0) as i64;
            if c.best.is_none_or(|(s, _)| score > s) {
                c.best = Some((score, h));
            }
        }
        1
    }
    let mut c = Ctx { n, exe, best: None };
    EnumWindows(Some(cb), &mut c as *mut _ as LPARAM);
    c.best.map(|(_, h)| h)
}

/// Which Apps-folder entry launches the app; a tie at the top launches nothing rather than the wrong app.
fn catalog_pick<'a>(n: &Note, apps: &'a [(String, String)]) -> Option<&'a str> {
    let app = norm(&n.app);
    let mut best: Option<(i32, &str)> = None;
    let mut tied = false;
    for (name, id) in apps {
        let nm = norm(name);
        let score = if !n.aumid.is_empty() && id.eq_ignore_ascii_case(&n.aumid) {
            100
        } else if !app.is_empty() && nm == app {
            90
        } else if GROUPS.iter().any(|g| note_in(n, g) && g.iter().any(|t| nm == *t || segments(id).iter().any(|s| s == t))) {
            80
        } else if app.len() >= 5 && (nm.contains(&app) || app.contains(&nm)) && nm.len() >= 5 {
            60
        } else {
            0
        };
        if score > 0 {
            match best {
                Some((s, _)) if s == score => tied = true,
                Some((s, _)) if s > score => {}
                _ => {
                    best = Some((score, id));
                    tied = false;
                }
            }
        }
    }
    best.filter(|(s, _)| *s >= 100 || !tied).map(|(_, id)| id)
}

/// Last resort, no window and no tray icon: start it by packaged id, exe-path AUMID, or Apps-folder entry.
unsafe fn launch_app(n: &Note) -> bool {
    if n.aumid.contains('!') && crate::activate::activate_app(&n.aumid) {
        return true;
    }
    if n.aumid.to_lowercase().ends_with(".exe") && std::path::Path::new(&n.aumid).is_file() {
        return winrust_common::launch::executable_args(std::path::Path::new(&n.aumid), &[]);
    }
    let apps = crate::fly::apps_folder();
    let Some(id) = catalog_pick(n, &apps) else { return false };
    if id.contains('!') {
        crate::activate::activate_app(id)
    } else if id.to_lowercase().ends_with(".exe") && std::path::Path::new(id).is_file() {
        winrust_common::launch::executable_args(std::path::Path::new(id), &[])
    } else {
        crate::activate::open(&crate::wide(&format!(r"shell:AppsFolder\{id}")));
        true // handed to the shell; the caller still waits for the window before calling it opened
    }
}

/// Clicking a push: its window, tray icon, hidden main window, then a fresh launch. WeChat/QQ also try the
/// sender's session row (`Located`); `App` means only the app opened, `Failed` keeps the notification.
pub fn open_note(n: &Note) -> Opened {
    unsafe {
        let wins: Vec<_> = crate::BTNS.with_borrow(|b| b.iter().flat_map(|b| b.wins.iter().copied()).collect());
        let mut found: Option<(i64, HWND)> = None;
        for w in wins {
            if IsWindow(w) == 0 {
                continue;
            }
            let path = crate::apps::exe_of(w);
            if belongs(n, &path, "") || (n.aumid.contains('!') && same_app(&n.aumid, &crate::buttons::win_meta(w).0)) {
                let score = (GetForegroundWindow() == w) as i64 * 2 + (IsIconic(w) == 0) as i64;
                if found.is_none_or(|(s, _)| score > s) {
                    found = Some((score, w));
                }
            }
        }
        if let Some((_, w)) = found {
            return bring_found(w, n);
        }
        if let Some(w) = visible_window(n, None) {
            return bring_found(w, n);
        }
        let tray = crate::TAPPS.with_borrow(|t| {
            t.iter()
                .find(|x| !x.hwnd.is_null() && x.cb != 0 && (belongs(n, &x.key, "") || tip_belongs(n, &x.tip)))
                .map(|x| (x.hwnd, x.uid, x.cb, x.ver))
        });
        if let Some(t) = tray {
            let exe = crate::apps::exe_of(t.0);
            // already showing under a name we did not match: bring it, never tray-click it away
            if let Some(w) = visible_window(n, Some(&exe)) {
                return bring_found(w, n);
            }
            crate::tray::tray_click(t, true);
            for i in 0..12 {
                if i > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(70));
                }
                if let Some(w) = visible_window(n, Some(&exe)) {
                    return bring_found(w, n);
                }
            }
            if let Some((w, true)) = crate::apps::hidden_window_of(&exe) {
                ShowWindow(w, SW_SHOW);
                return bring_found(w, n);
            }
            return Opened::Failed; // tray clicked, no window came up (it may have toggled the app away): notification stays
        }
        if launch_app(n) {
            // handed to the shell is not opened until its window shows; slow starters get a wait, then failure keeps the notification
            for i in 0..16 {
                if i > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
                if let Some(w) = visible_window(n, None) {
                    return bring_found(w, n);
                }
            }
            return Opened::Failed;
        }
    }
    Opened::Failed
}

#[cfg(test)]
mod tests {
    #[test]
    fn chat_apps_match_by_alias_exe_and_id() {
        let n = |app: &str, aumid: &str| crate::notif::Note { id: 1, aumid: aumid.into(), app: app.into(), text: String::new(), sender: String::new(), reply: None };
        assert!(super::belongs(&n("微信", ""), "wechat.exe", ""));
        assert!(super::belongs(&n("QQ", "Tencent.QQ"), "qq.exe", ""));
        assert!(super::belongs(&n("", "wechat.exe"), "wechat.exe", "")); // a tray balloon carries the exe name
        assert!(super::belongs(&n("Mail", "Mail!App"), "other.exe", "mail!app"));
        assert!(!super::belongs(&n("微信", ""), "qq.exe", ""));
        assert!(!super::belongs(&n("", ""), "wechat.exe", ""));
    }

    #[test]
    fn sender_comes_from_the_toast_not_the_app_name() {
        let mut n = crate::notif::Note { id: 1, aumid: "wechat.exe".into(), app: "微信".into(), text: "张三 你好".into(), sender: "张三".into(), reply: None };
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

    #[test]
    fn renamed_exes_and_hosts_match_by_group_not_by_substring() {
        let n = |app: &str, aumid: &str| crate::notif::Note { id: 1, aumid: aumid.into(), app: app.into(), text: String::new(), sender: String::new(), reply: None };
        assert!(super::belongs(&n("微信", "Tencent.WeChat"), "Weixin.exe", "")); // WeChat 4.x
        assert!(super::belongs(&n("飞书", ""), "Lark.exe", ""));
        assert!(super::belongs(&n("Outlook", ""), "olk.exe", ""));
        assert!(super::belongs(&n("Microsoft Edge", ""), "msedge.exe", ""));
        assert!(super::belongs(&n("Google Chrome", ""), "chrome.exe", ""));
        assert!(!super::belongs(&n("QQ", "Tencent.QQ"), "QQMusic.exe", "")); // short tokens match whole
        assert!(!super::belongs(&n("Mail", "Mail!App"), "ApplicationFrameHost.exe", "")); // host needs the exact id
        assert!(super::belongs(&n("Mail", "Mail!App"), "ApplicationFrameHost.exe", "mail!app"));
        assert!(super::tip_belongs(&n("微信", ""), "微信：张三发来一条消息"));
        assert!(!super::tip_belongs(&n("微信", ""), "QQ"));
        assert!(!super::tip_belongs(&n("QQ", ""), "QQ音乐")); // a short ascii name must stand alone in the tip
    }

    #[test]
    fn only_a_window_really_up_counts_as_opened() {
        use super::Opened::*;
        assert_eq!(super::verdict(true, true, true, false, true), Located);
        assert_eq!(super::verdict(true, true, true, false, false), App);
        assert_eq!(super::verdict(true, false, true, false, false), App); // restored, just not foreground yet
        assert_eq!(super::verdict(true, false, true, true, false), Failed); // stayed minimized
        assert_eq!(super::verdict(true, false, false, false, false), Failed); // stayed hidden
        assert_eq!(super::verdict(false, false, false, false, false), Failed); // died on the way
    }

    #[test]
    fn catalog_launch_picks_one_app_or_none() {
        let n = |app: &str, aumid: &str| crate::notif::Note { id: 1, aumid: aumid.into(), app: app.into(), text: String::new(), sender: String::new(), reply: None };
        let apps = vec![
            ("微信".to_string(), r"C:\Apps\Weixin\Weixin.exe".to_string()),
            ("QQ".to_string(), r"C:\Apps\QQ\QQ.exe".to_string()),
            ("QQ音乐".to_string(), r"C:\Apps\QQMusic\QQMusic.exe".to_string()),
        ];
        assert_eq!(super::catalog_pick(&n("微信", "Tencent.WeChat"), &apps), Some(r"C:\Apps\Weixin\Weixin.exe"));
        assert_eq!(super::catalog_pick(&n("QQ", ""), &apps), Some(r"C:\Apps\QQ\QQ.exe"));
        assert_eq!(super::catalog_pick(&n("不存在的应用", ""), &apps), None);
        let dup = vec![("微信".to_string(), "a".to_string()), ("微信".to_string(), "b".to_string())];
        assert_eq!(super::catalog_pick(&n("微信", ""), &dup), None); // a tie starts nothing
    }
}

