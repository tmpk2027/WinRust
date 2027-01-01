//! The optional-widget catalog: 100+ small readings the user picks by id in
//! `topbar-widget-catalog.txt` (one per line, the first four show, joined in one
//! pill). Every id is a real local reading — clock fields, UTC offsets, drive
//! shares, memory, uptime, folders — never a made-up number: what Windows will
//! not say shows a dash. Nothing here leaves the machine.

/// Every selectable id. `utc-12`..`utc+14` and `drive-a`..`drive-z` are spelled
/// out so the file the user edits lists them all.
pub(super) const IDS: &[&str] = &[
    "date", "time", "time-sec", "year", "month", "day", "weekday", "yearday", "days-left", "quarter",
    "week", "hour", "minute", "second", "unix", "day-pct", "month-pct", "year-pct",
    "utc-12", "utc-11", "utc-10", "utc-9", "utc-8", "utc-7", "utc-6", "utc-5", "utc-4", "utc-3", "utc-2", "utc-1",
    "utc+0", "utc+1", "utc+2", "utc+3", "utc+4", "utc+5", "utc+6", "utc+7", "utc+8", "utc+9", "utc+10", "utc+11", "utc+12", "utc+13", "utc+14",
    "drive-a", "drive-b", "drive-c", "drive-d", "drive-e", "drive-f", "drive-g", "drive-h", "drive-i", "drive-j", "drive-k", "drive-l", "drive-m",
    "drive-n", "drive-o", "drive-p", "drive-q", "drive-r", "drive-s", "drive-t", "drive-u", "drive-v", "drive-w", "drive-x", "drive-y", "drive-z",
    "mem-pct", "mem-free", "mem-used", "mem-total", "pagefile-pct", "cpu-count", "uptime-h", "uptime-d", "battery", "ac",
    "processes", "screen", "screen-w", "screen-h", "scale", "mouse", "idle", "foreground", "clipboard",
    "hostname", "username", "wifi", "online", "volume", "muted",
    "desktop-files", "downloads-files", "documents-files", "pictures-files", "home-files", "temp-files",
    "todo-open", "note-chars", "countdown-next",
];

/// The pill text: the picked ids joined, or a dash when none is picked yet.
pub(super) fn text(picked: &[String]) -> String {
    let shown: Vec<String> = picked.iter().filter(|id| IDS.contains(&id.as_str())).take(4).map(|id| value(id)).collect();
    if shown.is_empty() { "🧩 –".into() } else { format!("🧩 {}", shown.join(" · ")) }
}

/// Ids the user picked: one per line, `#` lines and unknown ids skipped.
pub(super) fn picked(file: &str) -> Vec<String> {
    file.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#') && IDS.contains(l)).map(str::to_string).collect()
}

fn dash(label: &str) -> String { format!("{label} –") }

fn value(id: &str) -> String {
    if let Some(off) = id.strip_prefix("utc").and_then(|s| s.parse::<i32>().ok()) {
        return utc_time(off);
    }
    if let Some(letter) = id.strip_prefix("drive-").and_then(|s| s.chars().next()) {
        return drive(letter);
    }
    let t = unsafe { crate::display_now() };
    let (y, mo, d) = (t.wYear as i32, t.wMonth as u32, t.wDay as u32);
    match id {
        "date" => format!("{y}-{mo:02}-{d:02}"),
        "time" => format!("{:02}:{:02}", t.wHour, t.wMinute),
        "time-sec" => format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond),
        "year" => format!("{y}"),
        "month" => format!("{mo}"),
        "day" => format!("{d}"),
        "weekday" => ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].get(t.wDayOfWeek as usize).unwrap_or(&"–").to_string(),
        "yearday" => format!("{}", yearday(y, mo, d)),
        "days-left" => format!("{}", days_in_year(y) - yearday(y, mo, d)),
        "quarter" => format!("Q{}", (mo - 1) / 3 + 1),
        "week" => format!("W{}", (yearday(y, mo, d) - 1) / 7 + 1),
        "hour" => format!("{}", t.wHour),
        "minute" => format!("{}", t.wMinute),
        "second" => format!("{}", t.wSecond),
        "unix" => unix().map_or_else(|| dash("unix"), |s| s.to_string()),
        "day-pct" => format!("{}%", (t.wHour as u32 * 60 + t.wMinute as u32) * 100 / 1440),
        "month-pct" => format!("{}%", d * 100 / days_in_month(y, mo)),
        "year-pct" => format!("{}%", yearday(y, mo, d) * 100 / days_in_year(y)),
        "mem-pct" | "mem-free" | "mem-used" | "mem-total" | "pagefile-pct" => memory(id),
        "cpu-count" => std::thread::available_parallelism().map_or_else(|_| dash("CPU"), |n| format!("CPU {n}")),
        "uptime-h" => format!("⏱ {}h", uptime_secs() / 3600),
        "uptime-d" => format!("⏱ {}d", uptime_secs() / 86_400),
        "battery" | "ac" => battery(id),
        "processes" => processes().map_or_else(|| dash("proc"), |n| format!("proc {n}")),
        "screen" | "screen-w" | "screen-h" => screen(id),
        "scale" => format!("{}%", crate::sc(100)),
        "mouse" => mouse(),
        "idle" => idle().map_or_else(|| dash("idle"), |s| format!("idle {s}s")),
        "foreground" => foreground(),
        "clipboard" => clipboard(),
        "hostname" => std::env::var("COMPUTERNAME").unwrap_or_else(|_| dash("host")),
        "username" => std::env::var("USERNAME").unwrap_or_else(|_| dash("user")),
        "wifi" => { let w = crate::WIFI.with(|c| c.get()); if w == -1 { dash("Wi-Fi") } else if w < 0 { "Wi-Fi".into() } else { format!("Wi-Fi {w}%") } }
        "online" => if crate::INET.with(|c| c.get()) { "🌐 on".into() } else { "🌐 off".into() },
        "volume" | "muted" => { let (v, m) = crate::VOL.with(|c| c.get());
            if id == "muted" { if m { "🔇".into() } else { "🔊".into() } } else if v < 0 { dash("vol") } else { format!("vol {v}%") } }
        "desktop-files" => folder("Desktop"),
        "downloads-files" => folder("Downloads"),
        "documents-files" => folder("Documents"),
        "pictures-files" => folder("Pictures"),
        "home-files" => std::env::var("USERPROFILE").map_or_else(|_| dash("home"), |h| count_dir(&h, "home")),
        "temp-files" => std::env::temp_dir().to_str().map_or_else(|| dash("temp"), |h| count_dir(h, "temp")),
        "todo-open" => super::super::life::todo_text(),
        "note-chars" => format!("📝 {}", std::fs::read_to_string(crate::appdata_file("topbar-note.txt")).unwrap_or_default().chars().count()),
        "countdown-next" => super::super::life::countdown_text(),
        _ => dash(id),
    }
}

fn leap(y: i32) -> bool { y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) }
fn days_in_year(y: i32) -> u32 { if leap(y) { 366 } else { 365 } }
fn days_in_month(y: i32, m: u32) -> u32 { match m { 2 => if leap(y) { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, _ => 31 } }
fn yearday(y: i32, m: u32, d: u32) -> u32 { (1..m).map(|k| days_in_month(y, k)).sum::<u32>() + d }

fn utc_time(offset: i32) -> String {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTime(&mut t) };
    let mins = (t.wHour as i32 * 60 + t.wMinute as i32 + offset * 60).rem_euclid(1440);
    format!("UTC{offset:+} {:02}:{:02}", mins / 60, mins % 60)
}

fn drive(letter: char) -> String {
    let (mut free, mut total) = (0u64, 0u64);
    let root = format!("{}:\\", letter.to_ascii_uppercase());
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(crate::wide(&root).as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    if ok == 0 || total == 0 { return dash(&root[..2]); }
    format!("{} {}%", &root[..2], ((total - free.min(total)) * 100 + total / 2) / total)
}

fn memory(id: &str) -> String {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 { return dash("RAM"); }
    let gb = |b: u64| format!("{:.1}G", b as f64 / 1_073_741_824.0);
    match id {
        "mem-pct" => format!("RAM {}%", m.dwMemoryLoad),
        "mem-free" => format!("free {}", gb(m.ullAvailPhys)),
        "mem-used" => format!("used {}", gb(m.ullTotalPhys.saturating_sub(m.ullAvailPhys))),
        "mem-total" => format!("RAM {}", gb(m.ullTotalPhys)),
        _ if m.ullTotalPageFile > 0 => format!("page {}%", (m.ullTotalPageFile - m.ullAvailPageFile.min(m.ullTotalPageFile)) * 100 / m.ullTotalPageFile),
        _ => dash("page"),
    }
}

fn uptime_secs() -> u64 { (unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }) / 1000 }

fn unix() -> Option<i64> {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTime(&mut t) };
    let days = crate::lunar::days_from_civil(t.wYear as i32, t.wMonth as u32, t.wDay as u32) as i64;
    Some(days * 86_400 + t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64)
}

fn battery(id: &str) -> String {
    let (pct, ac) = crate::BAT.with(|c| c.get());
    if id == "ac" { return if ac { "🔌 AC".into() } else { "🔋 batt".into() }; }
    if pct < 0 { dash("🔋") } else { format!("🔋 {pct}%") }
}

fn processes() -> Option<usize> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE { return None; }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut n = 0usize;
        if Process32FirstW(snap, &mut e) != 0 {
            n = 1;
            while Process32NextW(snap, &mut e) != 0 { n += 1; }
        }
        windows_sys::Win32::Foundation::CloseHandle(snap);
        (n > 0).then_some(n)
    }
}

fn screen(id: &str) -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if w <= 0 || h <= 0 { return dash("screen"); }
    match id { "screen-w" => format!("{w}"), "screen-h" => format!("{h}"), _ => format!("{w}×{h}") }
}

fn mouse() -> String {
    let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) } == 0 { return dash("🖱"); }
    format!("🖱 {},{}", p.x, p.y)
}

fn idle() -> Option<u64> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if unsafe { GetLastInputInfo(&mut info) } == 0 { return None; }
    Some((unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } as u32).wrapping_sub(info.dwTime) as u64 / 1000)
}

fn foreground() -> String {
    let title = unsafe { crate::window_name(windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow()) };
    let short: String = title.chars().take(16).collect();
    if short.is_empty() { dash("app") } else { short }
}

fn clipboard() -> String {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 { return dash("📋"); }
        let h = GetClipboardData(13); // CF_UNICODETEXT
        let n = if h.is_null() { None } else {
            let p = windows_sys::Win32::System::Memory::GlobalLock(h) as *const u16;
            if p.is_null() { None } else {
                let len = (0..).take_while(|&i| *p.add(i) != 0).count();
                windows_sys::Win32::System::Memory::GlobalUnlock(h);
                Some(len)
            }
        };
        CloseClipboard();
        n.map_or_else(|| dash("📋"), |n| format!("📋 {n}"))
    }
}

fn folder(name: &str) -> String {
    std::env::var("USERPROFILE").map_or_else(|_| dash(name), |h| count_dir(&format!(r"{h}\{name}"), name))
}

fn count_dir(path: &str, label: &str) -> String {
    match std::fs::read_dir(path) {
        Ok(it) => format!("{label} {}", it.count()),
        Err(_) => dash(label),
    }
}

#[cfg(test)]
mod tests {
    use super::{IDS, picked, yearday};

    #[test]
    fn the_catalog_offers_over_a_hundred_real_choices() {
        assert!(IDS.len() > 100, "{}", IDS.len());
        let mut sorted = IDS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), IDS.len(), "no duplicate ids");
    }

    #[test]
    fn picks_skip_notes_and_unknown_ids() {
        assert_eq!(picked("# pick\nutc+8\nnope\ndrive-c\n\n"), ["utc+8", "drive-c"]);
        assert_eq!(yearday(2028, 3, 1), 61);
        assert_eq!(yearday(2027, 12, 31), 365);
    }
}
