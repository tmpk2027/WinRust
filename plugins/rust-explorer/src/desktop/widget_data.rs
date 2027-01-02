//! What each desktop widget shows, refreshed on the desktop's existing 2 s timer
//! (`follow_bin`) — no new resident polling. The painter only reads the cached
//! lines; files are re-read when their stamp changes, CPU/memory come from real
//! system counters. To-dos, note, countdown, weather city: the topbar's files.

use super::widgets::{Kind, WidgetDef};
use super::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::{Instant, SystemTime};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line { pub text: String, pub bar: Option<u8> }

fn line(text: String) -> Line { Line { text, bar: None } } fn bar_line(text: String, pct: u32) -> Line { Line { text, bar: Some(pct.min(100) as u8) } }

thread_local! {
    static LINES: RefCell<HashMap<Kind, Vec<Line>>> = RefCell::new(HashMap::new());
    static STAMPS: RefCell<HashMap<Kind, (u64, u64, i32)>> = RefCell::new(HashMap::new()); // (mtime secs, len, day)
    static CPU_LAST: RefCell<Option<(Instant, (u64, u64))>> = const { RefCell::new(None) };
    static WEATHER_SEEN: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn lines(kind: Kind) -> Vec<Line> { LINES.with_borrow(|m| m.get(&kind).cloned().unwrap_or_default()) }

/// The desktop's 2 s tick: relayout when the widget set changed (menu, file
/// edit, another instance), otherwise refresh data and repaint on change.
pub(crate) fn tick(list: HWND) {
    let cfg = super::groups::load_cfg();
    if desk::widgets_stale(&cfg.widgets) {
        desk::layout_widgets(list);
        unsafe { desk_alpha::request_render(list) };
        return;
    }
    if refresh(&cfg.widgets) { unsafe { desk_alpha::request_render(list) }; }
}

/// Recompute the shown lines of every unfolded widget; true when any changed.
pub(crate) fn refresh(defs: &[WidgetDef]) -> bool {
    let mut changed = false;
    for def in defs.iter().filter(|d| !d.collapsed) {
        let Some(fresh) = compute(def.kind) else { continue };
        changed |= LINES.with_borrow_mut(|m| m.insert(def.kind, fresh.clone()).as_ref() != Some(&fresh));
    }
    changed
}

/// None: nothing to recompute (data file stamp unchanged, CPU sampled <1 s ago).
fn compute(kind: Kind) -> Option<Vec<Line>> {
    match kind {
        Kind::Clock => Some(clock_lines()),
        Kind::System => system_lines(),
        Kind::Weather => weather_lines(),
        Kind::Todo | Kind::Note | Kind::Countdown => {
            if !stamp_changed(kind) { return None; }
            let text = kind.data_file().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
            Some(match kind {
                Kind::Todo => todo_lines(&text),
                Kind::Note => note_lines(&text),
                _ => countdown_lines(&text, today()),
            })
        }
    }
}

fn stamp_changed(kind: Kind) -> bool {
    let meta = kind.data_file().and_then(|p| fs::metadata(p).ok());
    let stamp = (
        meta.as_ref().and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_nanos() as u64).unwrap_or(0),
        meta.as_ref().map(|m| m.len()).unwrap_or(0),
        if kind == Kind::Countdown { days_from_civil(today().0, today().1, today().2) } else { 0 },
    );
    STAMPS.with_borrow_mut(|m| m.insert(kind, stamp) != Some(stamp))
}

fn local_now() -> windows_sys::Win32::Foundation::SYSTEMTIME {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    t
}

fn today() -> (i32, u32, u32) { let t = local_now(); (t.wYear as i32, t.wMonth as u32, t.wDay as u32) }

fn weekday(dow: u16) -> &'static str {
    match dow % 7 {
        0 => t!("воскресенье", "Sunday", zh: "星期日", tw: "星期日"), 1 => t!("понедельник", "Monday", zh: "星期一", tw: "星期一"),
        2 => t!("вторник", "Tuesday", zh: "星期二", tw: "星期二"), 3 => t!("среда", "Wednesday", zh: "星期三", tw: "星期三"),
        4 => t!("четверг", "Thursday", zh: "星期四", tw: "星期四"), 5 => t!("пятница", "Friday", zh: "星期五", tw: "星期五"),
        _ => t!("суббота", "Saturday", zh: "星期六", tw: "星期六"),
    }
}

fn clock_lines() -> Vec<Line> {
    let t = local_now();
    let (y, m, d) = (t.wYear, t.wMonth, t.wDay);
    let day = weekday(t.wDayOfWeek);
    let pct = ((t.wHour as u32) * 60 + t.wMinute as u32) * 100 / 1440;
    vec![line(format!("{:02}:{:02}", t.wHour, t.wMinute)),
        line(tf!("{y}-{m}-{d} {day}", "{y}-{m}-{d} {day}", zh: "{y}年{m}月{d}日 {day}", tw: "{y}年{m}月{d}日 {day}")),
        bar_line(tf!("Сегодня прошло {pct}%", "Day {pct}% gone", zh: "今天已过 {pct}%", tw: "今天已過 {pct}%"), pct),
    ]
}

/// Busy percent between two (idle, total) samples. Pure.
fn cpu_busy(was: (u64, u64), now: (u64, u64)) -> u32 {
    let (idle, total) = (now.0.saturating_sub(was.0), now.1.saturating_sub(was.1));
    if total == 0 { 0 } else { ((total.saturating_sub(idle) * 100 + total / 2) / total) as u32 }
}

fn cpu_times() -> (u64, u64) {
    use windows_sys::Win32::Foundation::FILETIME;
    let mut t: [FILETIME; 3] = unsafe { std::mem::zeroed() };
    let [idle, kernel, user] = &mut t;
    unsafe { windows_sys::Win32::System::Threading::GetSystemTimes(idle, kernel, user) };
    let n = |f: &FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    (n(&t[0]), n(&t[1]) + n(&t[2])) // kernel time includes idle
}

/// (load %, used GiB, total GiB); None when Windows will not say.
fn mem_info() -> Option<(u32, f64, f64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 || m.ullTotalPhys == 0 { return None; }
    let gib = |b: u64| b as f64 / (1u64 << 30) as f64;
    Some((m.dwMemoryLoad, gib(m.ullTotalPhys - m.ullAvailPhys), gib(m.ullTotalPhys)))
}

fn system_lines() -> Option<Vec<Line>> {
    let now = cpu_times();
    let was = CPU_LAST.with_borrow_mut(|c| {
        if c.as_ref().is_some_and(|(at, _)| at.elapsed() < std::time::Duration::from_secs(1)) { return None; }
        c.replace((Instant::now(), now))
    });
    // sampled too recently (layout right after a tick): keep the shown lines
    if was.is_none() && LINES.with_borrow(|m| m.contains_key(&Kind::System)) { return None; }
    let cpu = was.filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(30))
        .map(|(_, was)| cpu_busy(was, now));
    let mut out = vec![match cpu { Some(pct) => bar_line(format!("CPU {pct}%"), pct),
        None => line("CPU –".into()) }]; // first sample: no honest interval yet
    match mem_info() {
        Some((pct, used, total)) => out.push(bar_line(
            tf!("Память {pct}% · {used:.1}/{total:.1} ГБ", "Memory {pct}% · {used:.1}/{total:.1} GB",
                zh: "内存 {pct}% · {used:.1}/{total:.1} GB", tw: "記憶體 {pct}% · {used:.1}/{total:.1} GB"), pct)),
        None => out.push(line(t!("Память –", "Memory –", zh: "内存 –", tw: "記憶體 –").into())),
    }
    Some(out)
}

fn weather_lines() -> Option<Vec<Line>> {
    super::widget_weather::maybe_fetch();
    let version = super::widget_weather::VERSION.load(Ordering::Relaxed);
    let seen = WEATHER_SEEN.replace(version);
    if seen == version && LINES.with_borrow(|m| m.contains_key(&Kind::Weather)) && !stamp_changed(Kind::Weather) {
        return None;
    }
    let _ = stamp_changed(Kind::Weather);
    let city = super::widget_weather::city();
    if city.is_empty() {
        return Some(vec![
            line(t!("Город не задан", "No city set", zh: "还没设置城市", tw: "還沒設定城市").into()), line(t!("Двойной щелчок — открыть файл", "Double-click to open the file", zh: "双击打开设置文件", tw: "雙擊開啟設定檔案").into()),
        ]);
    }
    let Some(w) = super::widget_weather::current().filter(|w| w.city == city && w.fetched_unix > 0) else {
        let failed = super::widget_weather::current().is_some_and(|w| w.city == city && !w.ok);
        return Some(vec![
            line(city),
            line(if failed {
                t!("Не удалось получить (сеть или город)", "Fetch failed (network or city)", zh: "获取失败（网络或城市名不对）", tw: "取得失敗（網路或城市名不對）").into()
            } else {
                t!("Получаем…", "Fetching…", zh: "正在获取…", tw: "正在取得…").into()
            }),
        ]);
    };
    let (icon, word) = super::widget_weather::describe(w.code);
    let temp = w.temp;
    let mut out = vec![line(city), line(format!("{icon} {temp}° {word}"))];
    let age_min = (SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
        .saturating_sub(w.fetched_unix)) / 60;
    if !w.ok {
        out.push(line(tf!("Обновить не удалось, данным {age_min} мин", "Refresh failed; data {age_min} min old",
            zh: "刷新失败，数据是 {age_min} 分钟前的", tw: "重新整理失敗，資料是 {age_min} 分鐘前的")));
    } else if age_min >= 35 {
        out.push(line(tf!("Данным {age_min} мин", "Data {age_min} min old", zh: "数据是 {age_min} 分钟前的", tw: "資料是 {age_min} 分鐘前的")));
    }
    Some(out)
}

/// Open/done split of the topbar to-do file: `[x]`/`✓`/`done:` is done, `#` a
/// comment. Pure.
fn parse_todos(s: &str) -> Vec<(bool, String)> {
    s.lines().filter_map(|l| {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') { return None; }
        let (done, text) = if let Some(t) = l.strip_prefix("[x]").or_else(|| l.strip_prefix("[X]")).or_else(|| l.strip_prefix('✓')) {
            (true, t.trim())
        } else if l.to_ascii_lowercase().starts_with("done:") {
            (true, l[5..].trim())
        } else if let Some(t) = l.strip_prefix("[ ]") {
            (false, t.trim())
        } else {
            (false, l)
        };
        (!text.is_empty()).then(|| (done, text.to_string()))
    }).collect()
}

fn todo_lines(text: &str) -> Vec<Line> {
    let items = parse_todos(text);
    let (open, done) = (items.iter().filter(|(d, _)| !d).count(), items.iter().filter(|(d, _)| *d).count());
    if items.is_empty() {
        return vec![
            line(t!("Задач нет", "No to-dos yet", zh: "暂无待办", tw: "暫無待辦").into()), line(t!("Двойной щелчок — открыть файл", "Double-click to open the file", zh: "双击打开清单文件", tw: "雙擊開啟清單檔案").into()),
        ];
    }
    let mut out: Vec<Line> = items.iter().filter(|(d, _)| !d).take(8)
        .map(|(_, t)| line(format!("☐ {t}"))).collect();
    out.push(line(tf!("Осталось {open}, сделано {done}", "{open} open, {done} done",
        zh: "还剩 {open} 件，已完成 {done} 件", tw: "還剩 {open} 件，已完成 {done} 件")));
    out
}

fn note_lines(text: &str) -> Vec<Line> {
    let out: Vec<Line> = text.lines().map(str::trim).filter(|l| !l.is_empty()).take(8).map(|l| line(l.to_string())).collect();
    if out.is_empty() {
        vec![line(t!("Заметка пуста", "The note is empty", zh: "便签是空的", tw: "便籤是空的").into()),
            line(t!("Двойной щелчок — открыть файл", "Double-click to open the file", zh: "双击打开便签文件", tw: "雙擊開啟便籤檔案").into())]
    } else { out }
}

pub(crate) fn days_from_civil(y: i32, m: u32, d: u32) -> i32 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = (y - era * 400) as u32;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i32 - 719_468
}

fn days_in_month(y: i32, m: u32) -> Option<u32> {
    Some(match m { 1 | 3 | 5 | 7 | 8 | 10 | 12 => 31, 4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29, 2 => 28, _ => return None })
}

/// (name, signed days from today) per valid countdown line (`YYYY-MM-DD name`
/// once, `*-MM-DD name` yearly; a yearly 29 Feb lands on 28 Feb). Pure.
fn parse_countdown(s: &str, today: (i32, u32, u32)) -> Vec<(String, i32)> {
    let now = days_from_civil(today.0, today.1, today.2);
    s.lines().filter_map(|line| {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') { return None; }
        let (date, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim();
        if name.is_empty() { return None; }
        let mut it = date.split('-');
        let (y, m, d) = (it.next()?, it.next()?, it.next()?);
        if it.next().is_some() { return None; }
        let (m, d) = (m.parse::<u32>().ok()?, d.parse::<u32>().ok()?);
        if d == 0 || d > 31 { return None; }
        let days = if y == "*" {
            let at = |year: i32| Some(days_from_civil(year, m, d.min(days_in_month(year, m)?)));
            let this = at(today.0)?;
            if this >= now { this - now } else { at(today.0 + 1)? - now }
        } else {
            let y = y.parse::<i32>().ok()?;
            if d > days_in_month(y, m)? { return None; }
            days_from_civil(y, m, d) - now
        };
        Some((name.to_string(), days))
    }).collect()
}

fn countdown_lines(text: &str, today: (i32, u32, u32)) -> Vec<Line> {
    let mut items = parse_countdown(text, today);
    if items.is_empty() {
        return vec![
            line(t!("Дат нет", "No dates yet", zh: "暂无倒计时", tw: "暫無倒數計時").into()), line(t!("Двойной щелчок — открыть файл", "Double-click to open the file", zh: "双击打开倒计时文件", tw: "雙擊開啟倒數計時檔案").into()),
        ];
    }
    // upcoming first (nearest on top), then the most recently passed
    items.sort_by_key(|(_, d)| if *d >= 0 { (0, *d) } else { (1, -*d) });
    items.iter().take(6).map(|(name, days)| {
        let days = *days;
        line(if days > 0 {
            tf!("{name}: {days} дн.", "{name} in {days}d", zh: "{name} 还有 {days} 天", tw: "{name} 還有 {days} 天")
        } else if days == 0 {
            tf!("{name}: сегодня", "{name} today", zh: "{name} 就是今天", tw: "{name} 就是今天")
        } else {
            let days = -days;
            tf!("{name}: {days} дн. назад", "{name} {days}d ago", zh: "{name} 已过 {days} 天", tw: "{name} 已過 {days} 天")
        })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todos_split_open_and_done() {
        let items = parse_todos("buy milk\n\n# note\n[x] done thing\n✓ also done\ndone: third\n[ ] fourth\n");
        assert_eq!(items.iter().filter(|(d, _)| !d).count(), 2);
        assert_eq!(items.iter().filter(|(d, _)| *d).count(), 3);
        assert!(todo_lines("").len() == 2);
        assert!(note_lines("  \n").len() == 2);
        assert_eq!(note_lines("hello\nworld")[0].text, "hello");
    }

    #[test]
    fn countdown_parses_sorts_and_rolls_yearly() {
        let today = (2026, 12, 28);
        let items = parse_countdown("# note\n2027-01-01 New Year\n*-06-15 Birthday\n2026-12-25 Christmas\nbad\n2027-02-30 Nope\n", today);
        assert_eq!(items, vec![("New Year".into(), 4), ("Birthday".into(), 169), ("Christmas".into(), -3)]);
        let lines = countdown_lines("2026-12-25 Christmas\n2027-01-01 New Year\n2026-12-28 Today\n", today);
        assert!(lines[0].text.starts_with("Today"), "{lines:?}");
        assert!(lines[1].text.contains('4'), "{lines:?}");
        assert_eq!(parse_countdown("*-02-29 Leap\n", (2027, 2, 27)), vec![("Leap".into(), 1)]);
    }

    #[test]
    fn cpu_busy_is_a_real_share() {
        assert_eq!(cpu_busy((0, 0), (50, 100)), 50);
        assert_eq!(cpu_busy((0, 0), (100, 100)), 0);
        assert_eq!(cpu_busy((0, 0), (0, 100)), 100);
        assert_eq!(cpu_busy((10, 10), (10, 10)), 0);
    }
}
