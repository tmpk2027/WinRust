//! Life widgets: weather, to-do count, day progress and countdowns. Ideas from Solis / Lumedesktop only: no code of theirs. Each is off by default and
//! reads only its own small file (weather also asks Open-Meteo, on a worker, at most twice an hour);
//! a failure keeps the last text or a dash, never the bar.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(super) fn weather_file() -> PathBuf { crate::appdata_file("topbar-weather.txt") } pub(super) fn todo_file() -> PathBuf { crate::appdata_file("topbar-todo.txt") } pub(super) fn countdown_file() -> PathBuf { crate::appdata_file("topbar-countdown.txt") }

/// The sun by day, the moon by night, and how much of the day is gone: "☀ 62%".
pub(super) fn day_text() -> String {
    let t = unsafe { crate::display_now() };
    let (icon, pct) = day_progress(t.wHour, t.wMinute);
    format!("{icon} {pct}%")
}

fn day_progress(hour: u16, minute: u16) -> (&'static str, u32) {
    let mins = (hour.min(23) as u32) * 60 + minute.min(59) as u32;
    (if (6..18).contains(&hour) { "☀" } else { "🌙" }, mins * 100 / 1440) }

/// Open items in the to-do file: a line each; blank lines, `#` notes and done lines
/// (`[x]`, `✓`, `done:`) do not count. Read at most once in 5 s (the bar polls every second).
pub(super) fn todo_text() -> String {
    static LAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, s)) = &*last && at.elapsed() < Duration::from_secs(5) {
        return s.clone();
    }
    let n = count_todo(&std::fs::read_to_string(todo_file()).unwrap_or_default());
    let s = if n > 99 { "☑ 99+".into() } else { format!("☑ {n}") };
    *last = Some((Instant::now(), s.clone()));
    s
}

fn count_todo(s: &str) -> usize {
    s.lines().map(str::trim).filter(|l| {
        !l.is_empty() && !l.starts_with('#') && !l.starts_with("[x]") && !l.starts_with("[X]")
            && !l.starts_with('✓') && !l.to_ascii_lowercase().starts_with("done:")
    }).count()
}

/// The weather pill: "☀ 26°" for the city (or `lat,lon`) in `topbar-weather.txt`. The fetch runs on
/// a worker and the answer is kept 30 minutes; until the first one lands, or without a city, a dash.
static WEATHER_CITY: Mutex<Option<(Instant, String)>> = Mutex::new(None);
static WEATHER: Mutex<Option<(Instant, String, String, bool)>> = Mutex::new(None); // (when, city, text, fetched ok)

/// (city, pill text, last fetch ok) for the weather menu: a failure is said, never dressed as data.
pub(super) fn weather_state() -> (String, String, bool) {
    let city = std::fs::read_to_string(weather_file()).unwrap_or_default()
        .lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").to_string();
    let ok = WEATHER.lock().unwrap().as_ref().is_some_and(|(_, c, _, ok)| *c == city && *ok);
    (city, weather_text(), ok)
}

/// Drops the cached answer so the next poll fetches again (the menu's Refresh / a new city).
pub(super) fn weather_refresh() { *WEATHER.lock().unwrap() = None; *WEATHER_CITY.lock().unwrap() = None; }

pub(super) fn weather_text() -> String {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let city = {
        let mut cached = WEATHER_CITY.lock().unwrap();
        if cached.as_ref().is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(5)) {
            let city = std::fs::read_to_string(weather_file()).unwrap_or_default()
                .lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").to_string();
            *cached = Some((Instant::now(), city));
        }
        cached.as_ref().unwrap().1.clone()
    };
    if city.is_empty() { return "☁ –".into(); }
    {
        let last = WEATHER.lock().unwrap();
        if let Some((at, c, s, ok)) = &*last && *c == city && at.elapsed() < Duration::from_secs(if *ok { 1800 } else { 300 }) {
            return s.clone();
        }
    }
    let want = city.clone();
    crate::shared::spawn_one(&BUSY, move || {
        if let Some(s) = fetch_weather(&want) {
            *WEATHER.lock().unwrap() = Some((Instant::now(), want, s, true));
        } else {
            // keep the old text; retry in 5 minutes, not every second and not in half an hour
            let mut last = WEATHER.lock().unwrap();
            match &mut *last {
                Some((at, c, _, ok)) if *c == want => { *at = Instant::now(); *ok = false; }
                _ => *last = Some((Instant::now(), want, "☁ !".into(), false)), // failed, said out loud
            }
        }
    });
    WEATHER.lock().unwrap().as_ref().filter(|(_, c, _, _)| *c == city).map_or_else(|| "☁ –".into(), |(_, _, s, _)| s.clone())
}

/// City name to coordinates, then the current temperature and WMO weather code (Open-Meteo, no key).
fn fetch_weather(city: &str) -> Option<String> {
    let (lat, lon) = match city.split_once(',') {
        Some((a, b)) if a.trim().parse::<f64>().is_ok() && b.trim().parse::<f64>().is_ok() => {
            (a.trim().parse().ok()?, b.trim().parse().ok()?)
        }
        _ => {
            let geo = fetch(&format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=1", encode(city)))?;
            (json_num(&geo, "latitude")?, json_num(&geo, "longitude")?)
        }
    };
    let now = fetch(&format!("https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code"))?;
    let temp = json_num(&now, "temperature_2m")?;
    let code = json_num(&now, "weather_code").unwrap_or(-1.0) as i32;
    Some(format!("{} {}°", weather_icon(code), temp.round() as i32))
}

fn weather_icon(code: i32) -> &'static str { match code {
        0 => "☀",
        1 | 2 => "🌤",
        3 => "☁",
        45 | 48 => "🌫",
        51..=67 | 80..=82 => "🌧",
        71..=77 | 85 | 86 => "🌨",
        95..=99 => "⛈",
        _ => "☁",
    } }

/// The first `"key": number` in a JSON text.
pub(crate) fn json_num(json: &str, key: &str) -> Option<f64> {
    let rest = json.split(&format!("\"{key}\"")).nth(1)?.trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '.' | 'e' | 'E' | '+'))).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn encode(s: &str) -> String { let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// One HTTPS GET as text, small answers only (the same WinINet shape as wintools' translate).
pub(crate) fn fetch(url: &str) -> Option<String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinInet::*;
    struct Handle(*mut std::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { InternetCloseHandle(self.0) };
            }
        }
    }
    unsafe {
        let net = Handle(InternetOpenW(crate::wide("WinRust").as_ptr(), INTERNET_OPEN_TYPE_PRECONFIG, null(), null(), 0));
        if net.0.is_null() {
            return None;
        }
        let ms = 10_000u32;
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT] {
            InternetSetOptionW(net.0, opt, &ms as *const u32 as _, 4);
        }
        const FLAGS: u32 = INTERNET_FLAG_NO_AUTH | INTERNET_FLAG_NO_COOKIES | INTERNET_FLAG_NO_UI | INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE;
        let h = Handle(InternetOpenUrlW(net.0, crate::wide(url).as_ptr(), null(), 0, FLAGS, 0));
        if h.0.is_null() {
            return None;
        }
        let (mut code, mut n) = (0u32, 4u32);
        if HttpQueryInfoW(h.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, &mut code as *mut u32 as _, &mut n, null_mut()) == 0 || code != 200 {
            return None;
        }
        let (mut out, mut buf) = (Vec::new(), vec![0u8; 16 << 10]);
        loop {
            let (mut ready, mut got) = (0u32, 0u32);
            if InternetQueryDataAvailable(h.0, &mut ready, 0, 0) == 0
                || InternetReadFile(h.0, buf.as_mut_ptr() as _, ready.min(buf.len() as u32), &mut got) == 0
            {
                return None;
            }
            if got == 0 {
                break;
            }
            out.extend_from_slice(&buf[..got as usize]);
            if out.len() > (256 << 10) {
                return None;
            }
        }
        Some(String::from_utf8_lossy(&out).into_owned())
    }
}

/// The countdown pill: the nearest date from `topbar-countdown.txt`, one per line —
/// `2027-01-01 New Year` once, `*-01-01 New Year` every year (a name may carry its own emoji).
/// Read at most once in 5 s (the bar polls every second); no dates, a dash.
pub(super) fn countdown_text() -> String {
    static LAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, s)) = &*last && at.elapsed() < Duration::from_secs(5) {
        return s.clone();
    }
    let t = unsafe { crate::display_now() };
    let today = (t.wYear as i32, t.wMonth as u32, t.wDay as u32);
    let text = std::fs::read_to_string(countdown_file()).unwrap_or_default();
    let s = countdown_pick(&parse_countdown(&text, today)).map_or_else(|| "📅 –".into(), |(name, days)| countdown_label(&name, days));
    *last = Some((Instant::now(), s.clone()));
    s
}

/// (name, signed days from today) per valid line; `#` notes and blank lines are skipped, a bad date
/// is skipped too (one typo must not blank the pill). A yearly 29 February falls on 28 February in
/// a common year.
fn parse_countdown(s: &str, today: (i32, u32, u32)) -> Vec<(String, i32)> {
    let now = crate::lunar::days_from_civil(today.0, today.1, today.2);
    s.lines().filter_map(|line| {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let (date, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let mut it = date.split('-');
        let (y, m, d) = (it.next()?, it.next()?, it.next()?);
        if it.next().is_some() {
            return None;
        }
        let (m, d) = (m.parse::<u32>().ok()?, d.parse::<u32>().ok()?);
        if d == 0 || d > 31 {
            return None;
        }
        let days = if y == "*" {
            // this year's date, or next year's once it has passed
            let at = |year: i32| Some(crate::lunar::days_from_civil(year, m, d.min(days_in_month(year, m)?)));
            let this = at(today.0)?;
            if this >= now { this - now } else { at(today.0 + 1)? - now }
        } else {
            let y = y.parse::<i32>().ok()?;
            if d > days_in_month(y, m)? {
                return None;
            }
            crate::lunar::days_from_civil(y, m, d) - now
        };
        Some((name.to_string(), days))
    }).collect()
}

fn days_in_month(y: i32, m: u32) -> Option<u32> { Some(match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => return None,
    })
}

/// The one the pill shows: today first, then the nearest ahead; only when every date has passed,
/// the one that passed most recently (an anniversary counting up).
fn countdown_pick(items: &[(String, i32)]) -> Option<(String, i32)> {
    items.iter().filter(|(_, d)| *d >= 0).min_by_key(|(_, d)| *d)
        .or_else(|| items.iter().max_by_key(|(_, d)| *d))
        .cloned()
}

/// "🎂 Birthday 12d", "🎉 New Year today", "📅 Wedding 300d ago" — a name that already starts with
/// an emoji keeps its own.
fn countdown_label(name: &str, days: i32) -> String {
    let own = name.chars().next().is_some_and(|c| !c.is_alphanumeric() && c as u32 > 0x2000);
    let icon = if own { "" } else if name.contains("生日") || name.to_lowercase().contains("birthday") { "🎂 " }
        else if days == 0 { "🎉 " } else { "📅 " };
    if days > 0 {
        tf!("{icon}{name}: {days} дн.", "{icon}{name} in {days}d", zh: "{icon}{name} {days}天", tw: "{icon}{name} {days}天", es: "{icon}{name} en {days} d", uk: "{icon}{name}: {days} дн.")
    } else if days == 0 {
        tf!("{icon}{name}: сегодня", "{icon}{name} today", zh: "{icon}{name} 今天", tw: "{icon}{name} 今天", es: "{icon}{name} hoy", uk: "{icon}{name}: сьогодні")
    } else {
        let days = -days;
        tf!("{icon}{name}: {days} дн. назад", "{icon}{name} {days}d ago", zh: "{icon}{name} 已过{days}天", tw: "{icon}{name} 已過{days}天", es: "{icon}{name} hace {days} d", uk: "{icon}{name}: {days} дн. тому")
    }
}

/// Clicking the countdown pill opens its file (made with examples first time).
pub(crate) fn open_countdown_file() {
    let path = countdown_file();
    if !path.exists() {
        let _ = std::fs::write(&path, "# One date per line: YYYY-MM-DD name, or *-MM-DD name for every year.\n# 2027-01-01 New Year\n# *-01-01 New Year\n# *-06-15 Birthday\n");
    }
    unsafe { crate::open(&crate::wide(&path.to_string_lossy())) };
}

/// Clicking the weather or to-do pill opens its file (made with a hint first time), so setting the
/// city or writing tasks needs no hunting through AppData.
pub(crate) fn open_life_file(weather: bool) {
    let (path, hint) = if weather {
        (weather_file(), "# One city name (or lat,lon) on its own line, e.g.:\n# Shanghai\n")
    } else {
        (todo_file(), "# One task per line. Done: [x] task / ✓ task\n")
    };
    if !path.exists() {
        let _ = std::fs::write(&path, hint);
    }
    unsafe { crate::open(&crate::wide(&path.to_string_lossy())) };
}

#[cfg(test)]
mod tests {
    use super::{count_todo, countdown_label, countdown_pick, day_progress, encode, json_num, parse_countdown, weather_icon};

    #[test]
    fn day_progress_runs_sun_to_moon() {
        assert_eq!(day_progress(0, 0), ("🌙", 0));
        assert_eq!(day_progress(12, 0), ("☀", 50));
        assert_eq!(day_progress(18, 0), ("🌙", 75));
        assert_eq!(day_progress(23, 59).1, 99);
    }

    #[test]
    fn todo_counts_only_open_lines() {
        assert_eq!(count_todo("buy milk\n\n# note\n[x] done thing\n✓ also done\ndone: third\ncall mum\n"), 2);
        assert_eq!(count_todo(""), 0);
    }

    #[test]
    fn weather_answer_parses() {
        let json = r#"{"current":{"temperature_2m":26.4,"weather_code":61}}"#;
        assert_eq!(json_num(json, "temperature_2m"), Some(26.4));
        assert_eq!(json_num(json, "weather_code"), Some(61.0));
        assert_eq!(json_num(json, "missing"), None);
        assert_eq!(weather_icon(0), "☀");
        assert_eq!(weather_icon(61), "🌧");
        assert_eq!(weather_icon(999), "☁");
        assert_eq!(encode("San José"), "San%20Jos%C3%A9");
    }
    #[test]
    fn countdown_dates_parse_and_pick_the_nearest() {
        let today = (2026, 12, 28);
        let items = parse_countdown("# note\n\n2027-01-01 New Year\n*-06-15 Birthday\n2026-12-25 Christmas\nbad line\n2027-02-30 Nope\n2027-13-01 Nope\n", today);
        assert_eq!(items, vec![("New Year".into(), 4), ("Birthday".into(), 169), ("Christmas".into(), -3)]);
        assert_eq!(countdown_pick(&items), Some(("New Year".into(), 4))); // the nearest ahead wins over the one just past
        assert_eq!(countdown_pick(&parse_countdown("2026-12-28 Today\n2027-01-01 Later\n", today)), Some(("Today".into(), 0)));
        // every date past: the most recent one counts up
        assert_eq!(countdown_pick(&parse_countdown("2020-01-01 Old\n2026-12-25 Near\n", today)), Some(("Near".into(), -3)));
        assert_eq!(countdown_pick(&[]), None);
        // a yearly date that already passed this year rolls to the next; 29 February lands on the 28th
        assert_eq!(parse_countdown("*-12-25 Christmas\n", today), vec![("Christmas".into(), 362)]);
        assert_eq!(parse_countdown("*-02-29 Leap\n", (2027, 2, 27)), vec![("Leap".into(), 1)]);
        assert_eq!(parse_countdown("*-02-29 Leap\n", (2028, 2, 28)), vec![("Leap".into(), 1)]);
    }

    #[test]
    fn countdown_labels_carry_an_icon() {
        // the unit-test language is Russian; the shape is what matters here
        assert!(countdown_label("Birthday", 12).starts_with("🎂 Birthday"));
        assert!(countdown_label("New Year", 0).starts_with("🎉 New Year"));
        assert!(countdown_label("🎓 Graduation", 5).starts_with("🎓 Graduation"));
        assert!(countdown_label("Wedding", -30).contains("30"));
    }
}
