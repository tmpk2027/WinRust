//! Smooth-style island pills: AI quota, GitHub activity, screen time, wallpaper. Ideas only, own code.
//! Each is off by default, reads only its own small file (GitHub also asks the public API on a worker,
//! at most four times an hour, for the user name in that file); a failure keeps the last text or a dash,
//! never the bar. Screen time stays on this machine; nothing here sends local data anywhere.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

fn ai_file() -> PathBuf { crate::appdata_file("topbar-ai-quota.txt") }
fn github_file() -> PathBuf { crate::appdata_file("topbar-github.txt") }
fn screen_file() -> PathBuf { crate::appdata_file("topbar-screentime.txt") }
fn wallpaper_file() -> PathBuf { crate::appdata_file("topbar-wallpaper.txt") }

fn first_line(path: &PathBuf) -> String {
    std::fs::read_to_string(path).unwrap_or_default().lines().map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").to_string()
}

/// The AI quota pill: the fullest line of `topbar-ai-quota.txt` — `name used/total` or `name 62%`,
/// written by the user or a script of theirs (no service is asked and no key is read here).
pub(super) fn ai_text() -> String {
    // read at most once in 5 s, like the to-do/countdown/wallpaper pills: the bar polls every second
    static LAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, s)) = &*last && at.elapsed() < Duration::from_secs(5) {
        return s.clone();
    }
    let s = match ai_worst(&std::fs::read_to_string(ai_file()).unwrap_or_default()) {
        Some(pct) => format!("🤖 {pct}%"),
        None => "🤖 –".into(),
    };
    *last = Some((Instant::now(), s.clone()));
    s
}

/// The highest used percent in the quota file, so the pill warns about the tightest quota first.
fn ai_worst(s: &str) -> Option<u32> {
    s.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(|l| {
        let tok = l.split_whitespace().last()?;
        if let Some(p) = tok.strip_suffix('%') {
            p.parse::<f64>().ok()
        } else {
            let (used, total) = tok.split_once('/')?;
            let (used, total) = (used.parse::<f64>().ok()?, total.parse::<f64>().ok()?);
            (total > 0.0).then(|| used * 100.0 / total)
        }
    }).fold(None, |worst: Option<f64>, pct| Some(worst.map_or(pct, |w| w.max(pct))))
        .map(|pct| pct.round().clamp(0.0, 999.0) as u32)
}

/// The GitHub pill: today's public events of the user in `topbar-github.txt`, from the public API on a
/// worker, kept 15 minutes. No name or no network: a dash (or the last count), never a made-up number.
pub(super) fn github_text() -> String {
    static LAST: Mutex<Option<(Instant, String, String)>> = Mutex::new(None); // (when, user, text)
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let user = {
        static NAME: Mutex<Option<(Instant, String)>> = Mutex::new(None);
        let mut name = NAME.lock().unwrap();
        if name.as_ref().is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(5)) {
            *name = Some((Instant::now(), first_line(&github_file())));
        }
        name.as_ref().unwrap().1.clone()
    };
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return "🐙 –".into();
    }
    {
        let last = LAST.lock().unwrap();
        if let Some((at, u, s)) = &*last && *u == user && at.elapsed() < Duration::from_secs(900) {
            return s.clone();
        }
    }
    let want = user.clone();
    crate::shared::spawn_one(&BUSY, move || {
        let today = {
            let t = unsafe { crate::display_now() };
            format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
        };
        let got = super::fetch_text(&format!("https://api.github.com/users/{want}/events/public?per_page=100"))
            .map(|json| format!("🐙 {}", github_today(&json, &today)));
        let mut last = LAST.lock().unwrap();
        match got {
            Some(s) => *last = Some((Instant::now(), want, s)),
            None => match &mut *last { // keep the old count, retry in 15 minutes, not every second
                Some((at, u, _)) if *u == want => *at = Instant::now(),
                _ => *last = Some((Instant::now(), want, "🐙 –".into())),
            },
        }
    });
    LAST.lock().unwrap().as_ref().filter(|(_, u, _)| *u == user).map_or_else(|| "🐙 –".into(), |(_, _, s)| s.clone())
}

/// Public events created on `today` (the API stamps UTC; close enough for a pill, and said so in the tip).
fn github_today(json: &str, today: &str) -> usize {
    json.matches(&format!("\"created_at\":\"{today}T")).count()
        + json.matches(&format!("\"created_at\": \"{today}T")).count()
}

/// Screen time: the foreground app is sampled once a second while the pill is on; today is kept in
/// `topbar-screentime.txt` (`date<TAB>app<TAB>seconds`, saved every 30 s) and only on this machine.
pub(super) fn screen_text() -> String {
    static STATE: Mutex<Option<(String, BTreeMap<String, u64>, Instant)>> = Mutex::new(None); // (date, apps, saved at)
    let t = unsafe { crate::display_now() };
    let today = format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay);
    let mut state = STATE.lock().unwrap();
    if state.as_ref().is_none_or(|(date, ..)| *date != today) {
        let apps = parse_screen(&std::fs::read_to_string(screen_file()).unwrap_or_default(), &today);
        *state = Some((today.clone(), apps, Instant::now()));
    }
    let (date, apps, saved) = state.as_mut().unwrap();
    if let Some(app) = foreground_app() {
        *apps.entry(app).or_insert(0) += 1;
    }
    if saved.elapsed() >= Duration::from_secs(30) {
        *saved = Instant::now();
        let body: String = apps.iter().map(|(app, secs)| format!("{date}\t{app}\t{secs}\n")).collect();
        let _ = std::fs::write(screen_file(), body);
    }
    format!("⏱ {}", screen_label(apps.values().sum()))
}

fn parse_screen(s: &str, today: &str) -> BTreeMap<String, u64> {
    s.lines().filter_map(|l| {
        let mut it = l.split('\t');
        let (date, app, secs) = (it.next()?, it.next()?, it.next()?);
        let secs: u64 = secs.parse().ok()?;
        (date == today && !app.is_empty()).then(|| (app.to_string(), secs))
    }).collect()
}

fn screen_label(secs: u64) -> String {
    if secs < 3600 { format!("{}m", secs / 60) } else { format!("{}h{:02}m", secs / 3600, secs % 3600 / 60) }
}

/// The foreground app's exe name ("code.exe"), or None for the desktop / a window we cannot name.
fn foreground_app() -> Option<String> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        windows_sys::Win32::Foundation::CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        PathBuf::from(path).file_name().map(|n| n.to_string_lossy().into_owned())
    }
}

/// The wallpaper pill: the current picture's name (short). Clicking steps to the next picture in the
/// folder named in `topbar-wallpaper.txt` (default: Pictures), through the same setter Settings uses.
pub(super) fn wallpaper_text() -> String {
    static LAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, s)) = &*last && at.elapsed() < Duration::from_secs(5) {
        return s.clone();
    }
    let name = winrust_common::wallpaper::stamp().0
        .and_then(|p| p.file_stem().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
    let s = if name.is_empty() { "🖼 –".into() } else { format!("🖼 {}", name.chars().take(12).collect::<String>()) };
    *last = Some((Instant::now(), s.clone()));
    s
}

fn wallpaper_folder() -> PathBuf {
    let named = first_line(&wallpaper_file());
    if !named.is_empty() {
        return PathBuf::from(named);
    }
    std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Pictures")).unwrap_or_default()
}

/// Pictures in the folder, sorted by name: the order clicking walks through.
fn pictures(folder: &PathBuf) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder).map(|rd| rd.flatten().map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "bmp" | "webp")))
        .collect()).unwrap_or_default();
    v.sort();
    v
}

/// The picture after `current` in `list`, wrapping round; the first when current is not in the list.
fn next_picture(list: &[PathBuf], current: Option<&PathBuf>) -> Option<PathBuf> {
    if list.is_empty() {
        return None;
    }
    let at = current.and_then(|c| list.iter().position(|p| p == c));
    Some(list[at.map_or(0, |i| (i + 1) % list.len())].clone())
}

/// Clicking the wallpaper pill: the next picture in the folder becomes the wallpaper.
pub(crate) fn cycle_wallpaper() {
    let list = pictures(&wallpaper_folder());
    let current = winrust_common::wallpaper::stamp().0;
    if let Some(next) = next_picture(&list, current.as_ref()) {
        winrust_common::wallpaper::end_slideshow();
        winrust_common::wallpaper::set(&next.to_string_lossy());
    } else {
        open_island_file(3); // no pictures there: show where the folder is named
    }
}

/// Clicking an island pill opens its file (made with a hint first time): 0 AI quota, 1 GitHub user,
/// 2 screen time (the per-app detail), 3 wallpaper folder.
pub(crate) fn open_island_file(which: u8) {
    let (path, hint) = match which {
        0 => (ai_file(), "# One quota per line: name used/total, or name percent.\n# Claude 320/1000\n# GPT 62%\n"),
        1 => (github_file(), "# Your GitHub user name on its own line, e.g.:\n# octocat\n"),
        2 => (screen_file(), ""),
        _ => (wallpaper_file(), "# Folder with pictures; clicking the pill steps through them.\n# Empty = your Pictures folder.\n"),
    };
    if !path.exists() && !hint.is_empty() {
        let _ = std::fs::write(&path, hint);
    }
    unsafe { crate::open(&crate::wide(&path.to_string_lossy())) };
}

#[cfg(test)]
mod tests {
    use super::{ai_worst, github_today, next_picture, parse_screen, screen_label};
    use std::path::PathBuf;

    #[test]
    fn ai_quota_shows_the_fullest_line() {
        assert_eq!(ai_worst("# note\nClaude 320/1000\nGPT 62%\nbad line\n"), Some(62));
        assert_eq!(ai_worst("Claude 1500/1000\n"), Some(150));
        assert_eq!(ai_worst(""), None);
        assert_eq!(ai_worst("Claude 5/0\n"), None);
    }

    #[test]
    fn github_counts_only_todays_events() {
        let json = r#"[{"created_at":"2026-12-28T01:00:00Z"},{"created_at": "2026-12-28T02:00:00Z"},{"created_at":"2026-12-27T23:00:00Z"}]"#;
        assert_eq!(github_today(json, "2026-12-28"), 2);
        assert_eq!(github_today("[]", "2026-12-28"), 0);
    }

    #[test]
    fn screen_time_keeps_only_today() {
        let apps = parse_screen("2026-12-28\tcode.exe\t3600\n2026-12-27\tcode.exe\t99\n2026-12-28\tchrome.exe\t60\njunk\n", "2026-12-28");
        assert_eq!(apps.values().sum::<u64>(), 3660);
        assert_eq!(screen_label(59), "0m");
        assert_eq!(screen_label(3660), "1h01m");
    }

    #[test]
    fn wallpaper_steps_and_wraps() {
        let list: Vec<PathBuf> = ["a.jpg", "b.png"].iter().map(PathBuf::from).collect();
        assert_eq!(next_picture(&list, None), Some(PathBuf::from("a.jpg")));
        assert_eq!(next_picture(&list, Some(&PathBuf::from("a.jpg"))), Some(PathBuf::from("b.png")));
        assert_eq!(next_picture(&list, Some(&PathBuf::from("b.png"))), Some(PathBuf::from("a.jpg")));
        assert_eq!(next_picture(&[], None), None);
    }
}
