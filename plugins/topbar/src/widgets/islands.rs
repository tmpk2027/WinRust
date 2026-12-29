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
        Some((name, pct)) => format!("🤖 {} {pct}%", name.chars().take(8).collect::<String>()),
        None => "🤖 –".into(),
    };
    *last = Some((Instant::now(), s.clone()));
    s
}
/// The tightest quota in the file (its name and used percent), so the pill says whose it is.
fn ai_worst(s: &str) -> Option<(String, u32)> {
    s.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(|l| {
        let tok = l.split_whitespace().last()?;
        let name = l.split_whitespace().next()?;
        let pct = if let Some(p) = tok.strip_suffix('%') {
            p.parse::<f64>().ok()?
        } else {
            let (used, total) = tok.split_once('/')?;
            let (used, total) = (used.parse::<f64>().ok()?, total.parse::<f64>().ok()?);
            if total <= 0.0 { return None; }
            used * 100.0 / total
        };
        Some((name.to_string(), pct))
    }).fold(None, |worst: Option<(String, f64)>, cur| Some(worst.map_or(cur.clone(), |w| if cur.1 > w.1 { cur } else { w })))
        .map(|(name, pct)| (name, pct.round().clamp(0.0, 999.0) as u32))
}
/// The GitHub pill: today's public events of the user in `topbar-github.txt`, from the public API on a
/// worker, kept 15 minutes. No name or no network: a dash (or the last count), never a made-up number.
pub(super) fn github_text() -> String {
    static LAST: Mutex<Option<(Instant, String, String, bool)>> = Mutex::new(None); // (when, user, text, fetched ok)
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
        if let Some((at, u, s, ok)) = &*last && *u == user && at.elapsed() < Duration::from_secs(if *ok { 900 } else { 300 }) {
            return s.clone();
        }
    }
    let want = user.clone();
    crate::shared::spawn_one(&BUSY, move || {
        // the API stamps UTC; "today" is the user's local day, so count by local date
        let (today, offset) = local_day();
        let got = super::fetch_text(&format!("https://api.github.com/users/{want}/events/public?per_page=100"))
            .map(|json| format!("🐙 {}", github_today(&json, today, offset)));
        let mut last = LAST.lock().unwrap();
        match got {
            Some(s) => *last = Some((Instant::now(), want, s, true)),
            None => match &mut *last { // keep the old count; retry in 5 minutes, not every second
                Some((at, u, _, ok)) if *u == want => { *at = Instant::now(); *ok = false; }
                _ => *last = Some((Instant::now(), want, "🐙 –".into(), false)),
            },
        }
    });
    LAST.lock().unwrap().as_ref().filter(|(_, u, _, _)| *u == user).map_or_else(|| "🐙 –".into(), |(_, _, s, _)| s.clone())
}
/// Today as a day number (days from civil) and the local offset from UTC in seconds.
fn local_day() -> (i64, i64) {
    let epoch = |t: &crate::SYSTEMTIME| {
        crate::lunar::days_from_civil(t.wYear as i32, t.wMonth as u32, t.wDay as u32) as i64 * 86_400
            + t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64
    };
    let local = unsafe { crate::display_now() };
    let mut utc = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTime(&mut utc) };
    (crate::lunar::days_from_civil(local.wYear as i32, local.wMonth as u32, local.wDay as u32) as i64, epoch(&local) - epoch(&utc))
}
/// Public events created on the local day `today` (day number), from the API's UTC stamps.
fn github_today(json: &str, today: i64, offset_secs: i64) -> usize {
    let mut n = 0;
    let mut rest = json;
    while let Some(at) = rest.find("\"created_at\"") {
        rest = &rest[at + 12..];
        let Some(stamp) = rest.trim_start().strip_prefix(':').map(str::trim_start).and_then(|s| s.strip_prefix('"')) else { continue };
        let b = stamp.as_bytes();
        let num = |a: usize, z: usize| stamp.get(a..z).and_then(|s| s.parse::<i64>().ok());
        if b.len() >= 19 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T' {
            if let (Some(y), Some(m), Some(d), Some(h), Some(mi), Some(s)) = (num(0, 4), num(5, 7), num(8, 10), num(11, 13), num(14, 16), num(17, 19)) {
                let local = crate::lunar::days_from_civil(y as i32, m as u32, d as u32) as i64 * 86_400 + h * 3600 + mi * 60 + s + offset_secs;
                if local.div_euclid(86_400) == today {
                    n += 1;
                }
            }
        }
    }
    n
}
type ScreenState = (String, BTreeMap<String, u64>, Instant, Instant); // date, apps, saved at, last counted at
static SCREEN: Mutex<Option<ScreenState>> = Mutex::new(None);
static SCREEN_WEEK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0); // past 6 days, cached at day load
fn screen_save(date: &str, apps: &BTreeMap<String, u64>) { // keep history: replace only today, cap file; off the UI thread
    let (date, apps) = (date.to_string(), apps.clone());
    std::thread::spawn(move || {
    static SAVE_LOCK: Mutex<()> = Mutex::new(());
    let _g = SAVE_LOCK.lock().unwrap();
    let old = std::fs::read_to_string(screen_file()).unwrap_or_default();
    let mut lines: Vec<&str> = old.lines().filter(|l| !l.starts_with(&format!("{date}\t"))).collect();
    if lines.len() > 20000 { lines.drain(..lines.len() - 20000); }
    let mut body: String = lines.iter().map(|l| format!("{l}\n")).collect();
    body.extend(apps.iter().map(|(app, secs)| format!("{date}\t{app}\t{secs}\n")));
    let _ = std::fs::write(screen_file(), body);
    });
}
fn screen_total(s: &str, today: &str, days: i64) -> u64 { // seconds in last `days` days incl. today
    let parse = |d: &str| { let mut it = d.split('-'); Some(crate::lunar::days_from_civil(it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?) as i64) };
    let Some(now) = parse(today) else { return 0 };
    s.lines().filter_map(|l| { let mut it = l.split('\t'); let age = now - parse(it.next()?)?; let _ = it.next()?; (0 <= age && age < days).then(|| it.next()?.parse::<u64>().ok()).flatten() }).sum()
}
/// Saves today now (the pill was switched off): the last seconds are not lost with the state.
pub(super) fn screen_flush() {
    if let Some((date, apps, saved, _)) = SCREEN.lock().unwrap().as_mut() && saved.elapsed() >= Duration::from_secs(1) {
        *saved = Instant::now(); screen_save(&date.clone(), &apps.clone());
    }
}
/// Screen time: while the pill is on, the real seconds since the last count go to the foreground
/// app (never counted by calls, so an extra poll cannot inflate it, and a minute idle counts for
/// nobody); today is kept in `topbar-screentime.txt` (`date<TAB>app<TAB>seconds`, saved every
/// 30 s, on switch-off and across midnight) and only on this machine.
pub(super) fn screen_text() -> String {
    let t = unsafe { crate::display_now() };
    let today = format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay);
    let mut state = SCREEN.lock().unwrap();
    if state.as_ref().is_none_or(|(date, ..)| *date != today) {
        if let Some((date, apps, ..)) = state.take() {
            screen_save(&date, &apps); // yesterday's tail, before the new day replaces it
        }
        let raw = std::fs::read_to_string(screen_file()).unwrap_or_default();
        let apps = parse_screen(&raw, &today);
        // past 6 days from history; today's live seconds are added at label time (no file read per poll)
        SCREEN_WEEK.store(screen_total(&raw, &today, 7).saturating_sub(apps.values().sum()), std::sync::atomic::Ordering::Relaxed);
        *state = Some((today.clone(), apps, Instant::now(), Instant::now()));
    }
    let (date, apps, saved, counted) = state.as_mut().unwrap();
    let secs = counted.elapsed().as_secs().min(5); // a stalled bar does not bill the whole stall to one app
    *counted = Instant::now();
    if secs > 0 && super::muelle::idle_secs() < 60 {
        if let Some(app) = foreground_app() {
            *apps.entry(app).or_insert(0) += secs;
        }
    }
    if saved.elapsed() >= Duration::from_secs(30) {
        *saved = Instant::now();
        screen_save(&date.clone(), &apps.clone());
    }
    let today_secs: u64 = apps.values().sum();
    format!("⏱ {} · 7d {}", screen_label(today_secs), screen_label(today_secs + SCREEN_WEEK.load(std::sync::atomic::Ordering::Relaxed)))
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
static WALL_LAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);

pub(super) fn wallpaper_text() -> String {
    let mut last = WALL_LAST.lock().unwrap();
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
        if winrust_common::wallpaper::set(&next.to_string_lossy()) {
            *WALL_LAST.lock().unwrap() = None; // the pill names the new picture at once, not in 5 s
            let name = next.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            crate::island::toast(&tf!("Обои: {name}", "Wallpaper: {name}", zh: "已换壁纸：{name}", tw: "已換桌布：{name}", es: "Fondo: {name}", uk: "Шпалери: {name}"));
        } else {
            crate::island::toast(t!("Не удалось поставить обои", "Could not set the wallpaper", zh: "没能换上壁纸", tw: "沒能換上桌布", es: "No se pudo poner el fondo", uk: "Не вдалося поставити шпалери"));
        }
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
    use super::{ai_worst, github_today, next_picture, parse_screen, screen_label, screen_total};
    use std::path::PathBuf;

    #[test]
    fn ai_quota_shows_the_fullest_line() {
        assert_eq!(ai_worst("# note\nClaude 320/1000\nGPT 62%\nbad line\n"), Some(("GPT".into(), 62)));
        assert_eq!(ai_worst("Claude 1500/1000\n"), Some(("Claude".into(), 150)));
        assert_eq!(ai_worst(""), None);
        assert_eq!(ai_worst("Claude 5/0\n"), None);
    }

    #[test]
    fn github_counts_only_todays_events() {
        let json = r#"[{"created_at":"2026-12-28T01:00:00Z"},{"created_at": "2026-12-28T02:00:00Z"},{"created_at":"2026-12-27T23:00:00Z"}]"#;
        let today = crate::lunar::days_from_civil(2026, 12, 28) as i64;
        assert_eq!(github_today(json, today, 0), 2);
        assert_eq!(github_today(json, today, 8 * 3600), 3, "UTC+8: the 27th 23:00 UTC is already the 28th");
        assert_eq!(github_today("[]", today, 0), 0);
    }

    #[test]
    fn screen_time_keeps_only_today() {
        let apps = parse_screen("2026-12-28\tcode.exe\t3600\n2026-12-27\tcode.exe\t99\n2026-12-28\tchrome.exe\t60\njunk\n", "2026-12-28");
        assert_eq!(apps.values().sum::<u64>(), 3660);
        assert_eq!(screen_label(59), "0m");
        assert_eq!(screen_label(3660), "1h01m");
        let hist = "2026-12-28\tcode.exe\t3600\n2026-12-27\tcode.exe\t600\n2026-12-01\tcode.exe\t9999\n";
        assert_eq!(screen_total(hist, "2026-12-28", 7), 4200);
        assert_eq!(screen_total(hist, "2026-12-28", 365), 14199);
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
