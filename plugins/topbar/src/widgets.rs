//! topbar: widgets: the built-in processor and memory ones (#205) and the mods'. The `widget` blocks of the mods run in rs-launcher (with the user's normal rights, never in this
//! elevated bar); their texts arrive in %LOCALAPPDATA%\WinRust\widgets.txt, one per line, rewritten only when one
//! changes. They sit as small pills between the tray icons and the system group. Not on a side bar: text does not fit.
//!
//! A pill keeps the room it was given. `Layout` takes the widgets' width off the row (`sys.0 - widgets::width()`), and the
//! tray, the button width and the start of the row are laid out from that number. Measuring the text as it is at the
//! moment made "CPU 9%" and "CPU 100%" two different widths, so the whole bar (icons included) jumped sideways every time
//! the value was repainted (#466).
use super::*;
use std::sync::Mutex;

mod disk; mod islands; mod muelle; // AI quota / GitHub / screen time / wallpaper
mod life; mod desk; // weather/to-dos/day; DeskBox-style checklist, note, weather/music menus, capsule
mod draw; mod net; mod numflow; mod parts; mod extras; // Gmail / metals / smart home / Notion / the 100+ catalog
pub(crate) use {desk::{music_menu, note_first, note_menu, set_capsule, todo_menu, weather_menu}, draw::{own_width, pill_at, pill_span, tip}, islands::{cycle_wallpaper, open_island_file}, life::{fetch as fetch_text, json_num as json_number, open_countdown_file, open_life_file}, net::island_stats, extras::{enabled as extras_enabled, toggle as extras_toggle, open_file as open_extra_file}};
use net::{Rates, net_octets, rates};
use parts::sample;

static TEXTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static STAMP: Mutex<Option<std::time::SystemTime>> = Mutex::new(None);

fn file() -> Option<PathBuf> { winrust_common::mods::widgets_file() }

/// Hit-test id of the disk pill (the other built-in pills share `WIDGET` and open the task manager): clear of `WIDGET` (-32), the ids grow downwards.
pub(crate) const DISK: i32 = -33; // and the life pills: WEATHER, TODO, DAY below
pub(crate) const WEATHER: i32 = -34; pub(crate) const TODO: i32 = -35; pub(crate) const DAY: i32 = -36; pub(crate) const COUNTDOWN: i32 = -37;
pub(crate) const AIQUOTA: i32 = -43; pub(crate) const GITHUB: i32 = -44; pub(crate) const SCREENTIME: i32 = -45; pub(crate) const WALLPAPER: i32 = -46; // -38..-42 are TRASH/TOOLS/TF_KEY
pub(crate) const NOTE: i32 = -48; pub(crate) const MUSIC: i32 = -49; pub(crate) const CAPSULE: i32 = -50; pub(crate) const GMAIL: i32 = -51; pub(crate) const METALS: i32 = -52; pub(crate) const HOME: i32 = -53; pub(crate) const NOTION: i32 = -54; pub(crate) const CATALOG: i32 = -55;
pub(crate) const LIFE_PILLS: [i32; 17] = [DISK, WEATHER, TODO, DAY, COUNTDOWN, AIQUOTA, GITHUB, SCREENTIME, WALLPAPER, NOTE, MUSIC, CAPSULE, GMAIL, METALS, HOME, NOTION, CATALOG]; pub(crate) fn is_life_pill(h: i32) -> bool { LIFE_PILLS.contains(&h) }
static OWN: Mutex<Vec<String>> = Mutex::new(Vec::new()); // the built-in ones, left of the mods'
static OWN_KINDS: Mutex<Vec<i32>> = Mutex::new(Vec::new()); // their hit ids, parallel to OWN
static TIMES: Mutex<Option<(std::time::Instant, (u64, u64))>> = Mutex::new(None); // when, and (idle, total) processor time at the last look

fn busy(was: (u64, u64), now: (u64, u64)) -> u64 {
    let (idle, total) = (now.0.saturating_sub(was.0), now.1.saturating_sub(was.1));
    if total == 0 { 0 } else { (total.saturating_sub(idle) * 100 + total / 2) / total }
}

/// Busy percent of the graphics card as Task Manager counts it: the processes of one engine add up, the busiest engine wins.
fn gpu_sample() -> Option<u32> {
    use windows_sys::Win32::System::Performance::*;
    static QUERY: std::sync::OnceLock<Option<(usize, usize)>> = std::sync::OnceLock::new();
    let &Some((query, counter)) = QUERY.get_or_init(|| unsafe {
        let (mut q, mut c) = (std::ptr::null_mut(), std::ptr::null_mut());
        let path = wide(r"\GPU Engine(*)\Utilization Percentage");
        (PdhOpenQueryW(null(), 0, &mut q) == 0 && PdhAddEnglishCounterW(q, path.as_ptr(), 0, &mut c) == 0).then_some((q as usize, c as usize))
    }) else { return None };
    unsafe {
        if PdhCollectQueryData(query as _) != 0 { return None; }
        let (mut size, mut count) = (0u32, 0u32);
        if PdhGetFormattedCounterArrayW(counter as _, PDH_FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut()) != PDH_MORE_DATA || size == 0 {
            return None;
        }
        let mut buf = vec![0u64; size as usize / 8 + 8]; // u64: the alignment the items need
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter as _, PDH_FMT_DOUBLE, &mut size, &mut count, items) != 0 { return None; }
        Some(busiest_engine((0..count as usize).filter_map(|i| {
            let it = &*items.add(i);
            if it.szName.is_null() || it.FmtValue.CStatus != 0 {
                return None;
            }
            let n = (0..).take_while(|&n| *it.szName.add(n) != 0).count();
            Some((String::from_utf16_lossy(std::slice::from_raw_parts(it.szName, n)), it.FmtValue.Anonymous.doubleValue))
        })))
    }
}

/// The GPU percent as the bar and the island show it: `gpu_sample` runs on a worker, this hands back the last
/// answer (None until the first one lands, so the island can say "–" instead of a made-up 0%). PDH costs about
/// a millisecond and grows with the number of GPU processes, so the bar's thread must not pay it every second.
fn gpu_load() -> Option<u32> {
    static LAST: Mutex<Option<u32>> = Mutex::new(None);
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    cached_sample(&LAST, &BUSY, gpu_sample)
}

/// Hand back `last`'s cached value while a worker runs `sample` to refresh it; `busy` keeps the refreshes from
/// overlapping. The same shape as the network widget's `net_octets`: a slow system read stays off the caller's thread.
fn cached_sample(last: &'static Mutex<Option<u32>>, busy: &'static std::sync::atomic::AtomicBool, sample: impl Fn() -> Option<u32> + Send + 'static) -> Option<u32> {
    crate::shared::spawn_one(busy, move || {
        *last.lock().unwrap() = sample(); // a failed read clears it: the pill shows a dash, not a stale or made-up 0
    });
    *last.lock().unwrap()
}

/// Instances are "pid_1_luid_A_B_phys_0_eng_3_engtype_3D": one engine is everything after the process id.
fn busiest_engine(items: impl Iterator<Item = (String, f64)>) -> u32 {
    let mut sum = std::collections::HashMap::new();
    for (name, v) in items {
        let engine = name.find("luid_").map_or(name.as_str(), |i| &name[i..]).to_string();
        *sum.entry(engine).or_insert(0.0) += v;
    }
    sum.into_values().fold(0.0, f64::max).clamp(0.0, 100.0).round() as u32
}

#[cfg(test)]
mod gpu_tests {
    #[test]
    fn processes_of_one_engine_add_up() {
        let v = [("pid_1_luid_A_eng_0_engtype_3D", 20.0), ("pid_2_luid_A_eng_0_engtype_3D", 30.0), ("pid_1_luid_A_eng_1_engtype_Copy", 40.0)];
        assert_eq!(super::busiest_engine(v.iter().map(|&(n, x)| (n.to_string(), x))), 50);
    }

    #[test]
    fn a_slow_read_is_handed_back_from_the_cache_while_a_worker_fills_it() {
        static LAST: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);
        static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        *LAST.lock().unwrap() = Some(7); // as if an earlier sample had landed
        let start = std::time::Instant::now();
        let v = super::cached_sample(&LAST, &BUSY, || { std::thread::sleep(std::time::Duration::from_millis(60)); Some(9) });
        assert_eq!(v, Some(7), "the cached answer, not the slow sample");
        assert!(start.elapsed() < std::time::Duration::from_millis(60), "the read did not wait for the slow sampler");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while *LAST.lock().unwrap() != Some(9) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(*LAST.lock().unwrap(), Some(9), "the worker landed the slow sample in the background");
    }
}

/// A rate in at most 4 characters ("512B", "34K", "1.2M", "120M"), so the pill never needs more than `sample` gives it.
fn rate(bytes: u64) -> String {
    let b = bytes as f64;
    if bytes < 1000 { format!("{bytes}B") }
    else if b < 1000.0 * 1024.0 { format!("{:.0}K", b / 1024.0) }
    else if b < 10.0 * 1048576.0 { format!("{:.1}M", b / 1048576.0) }
    else { format!("{:.0}M", (b / 1048576.0).min(999.0)) }
}

fn net_text() -> String {
    static LAST: Mutex<Rates> = Mutex::new(None);
    match rates(&mut LAST.lock().unwrap(), net_octets()) { // no two readings yet: dashes, not a made-up 0B
        Some((down, up)) => format!("↓{} ↑{}", rate(down), rate(up)),
        None => "↓– ↑–".into(),
    }
}

const HISTORY: usize = 6;
static LOAD: Mutex<Option<[u8; HISTORY]>> = Mutex::new(None); // None until the first real sample: no made-up zeros

fn record(samples: &mut [u8; HISTORY], percent: u8) -> bool {
    let before = *samples;
    samples.rotate_left(1);
    samples[HISTORY - 1] = percent;
    *samples != before
}

pub(crate) fn meter_width() -> i32 { if crate::opt(Opt::CpuWidget) == 2 && !vert() && !second::hides().widgets { sc(30) } else { 0 } }

pub(crate) fn cpu_tip() -> String { LOAD.lock().unwrap().map_or_else(|| "CPU \u{2013}".into(), |s| format!("CPU {}%", s[HISTORY - 1])) }

// Six one-second samples, newest at the right. A faint full-height track shows the scale.
unsafe fn paint_meter(dc: HDC, left: i32, mid: i32, w: i32) {
    let p = pal();
    let samples = LOAD.lock().unwrap().unwrap_or([0; HISTORY]);
    let scale = press_scale(CPU_METER, hv(CPU_METER, HOT.get() == CPU_METER));
    let h = (sc(18) as f32 * scale).round() as i32;
    let start = left + (w - (sc(23) as f32 * scale).round() as i32) / 2;
    for (i, &pct) in samples.iter().enumerate() {
        let x = (i as f32 * 4.0 * scale).round() as i32;
        let r = RECT { left: start + sc(x), right: start + sc(x) + (sc(3) as f32 * scale).round() as i32, top: mid - h / 2, bottom: mid - h / 2 + h };
        fill(dc, r, mix(p.bg, p.text, 0.14), sc(2));
        let height = ((h * pct as i32 + 50) / 100).max(sc(2));
        let color = if i == HISTORY - 1 { p.text } else { p.accent };
        fill(dc, RECT { top: r.bottom - height, ..r }, color, sc(2));
    }
}

fn cpu_times() -> (u64, u64) {
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let mut t: [FILETIME; 3] = unsafe { zeroed() };
    let [idle, kernel, user] = &mut t;
    unsafe { GetSystemTimes(idle, kernel, user) };
    let n = |f: &FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    (n(&t[0]), n(&t[1]) + n(&t[2])) // kernel time includes the idle time
}

/// Percent of the physical memory in use; None when Windows will not say (never a made-up 0).
fn mem_load() -> Option<u32> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m.dwMemoryLoad)
}

fn own() -> (Vec<String>, Vec<i32>, bool) {
    let mut changed = false;
    let mut v = Vec::new();
    let mut kinds = Vec::new();
    let mut cpu: Option<String> = None;
    if crate::opt_smooth(Opt::CpuWidget) {
        let now = cpu_times();
        let was = TIMES.lock().unwrap().replace((std::time::Instant::now(), now));
        // first look / first after being off: no honest interval, a dash instead of a since-boot average
        let pct = was.filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(5)).map(|(_, was)| busy(was, now) as u8);
        if crate::opt(Opt::CpuWidget) == 2 {
            if let Some(pct) = pct {
                changed = record(LOAD.lock().unwrap().get_or_insert([0; HISTORY]), pct);
            }
        } else {
            cpu = Some(pct.map_or_else(|| "CPU \u{2013}".into(), |pct| format!("CPU {pct}%")));
        }
    }
    let mut ram: Option<String> = None;
    if crate::opt_smooth(Opt::MemWidget) {
        ram = Some(mem_load().map_or_else(|| "RAM \u{2013}".into(), |m| format!("RAM {m}%")));
    }
    // compact (the default off): CPU and RAM share one pill, CPU over RAM, instead of two pills of the row
    match (cpu, ram) {
        (Some(c), Some(r)) if crate::opt(Opt::CompactStats) != 0 => { v.push(format!("{c}\n{r}")); kinds.push(WIDGET); }
        (c, r) => {
            if c.is_some() { kinds.push(WIDGET); }
            if r.is_some() { kinds.push(WIDGET); }
            v.extend(c);
            v.extend(r);
        }
    }
    if crate::opt(Opt::GpuWidget) != 0 { v.push(gpu_load().map_or_else(|| "GPU \u{2013}".to_string(), |g| format!("GPU {g}%"))); kinds.push(WIDGET); }
    if crate::opt_smooth(Opt::NetWidget) { v.push(net_text()); kinds.push(WIDGET); }
    // Solis-style life widgets, before the disk pill so it stays the tail (see draw::pill_span)
    let life_pills: [(Opt, fn() -> String, i32); 10] = [(Opt::WeatherWidget, life::weather_text, WEATHER), (Opt::TodoWidget, life::todo_text, TODO),
        (Opt::NoteWidget, desk::note_text, NOTE), (Opt::MusicWidget, desk::music_text, MUSIC),
        (Opt::DayWidget, life::day_text, DAY), (Opt::CountdownWidget, life::countdown_text, COUNTDOWN), (Opt::AiWidget, islands::ai_text, AIQUOTA),
        (Opt::GithubWidget, islands::github_text, GITHUB), (Opt::ScreenWidget, islands::screen_text, SCREENTIME), (Opt::WallpaperWidget, islands::wallpaper_text, WALLPAPER)];
    // idle: every desk widget folded into one capsule pill; a click unfolds them all again
    if desk::capsule_on() && life_pills.iter().any(|(on, _, _)| crate::opt(*on) != 0) {
        let weather = if crate::opt(Opt::WeatherWidget) != 0 { life::weather_text() } else { String::new() };
        let playing = crate::opt(Opt::MusicWidget) != 0 && desk::music_text().starts_with('♪');
        v.push(desk::capsule_text(&life::todo_text(), &weather, playing)); kinds.push(CAPSULE);
    } else {
        for (on, text, kind) in life_pills { if crate::opt(on) != 0 { v.push(text()); kinds.push(kind); } }
    }
    for (n, kind) in [GMAIL, METALS, HOME, NOTION, CATALOG].into_iter().enumerate() { if extras::enabled(n) { v.push(extras::text(n)); kinds.push(kind); } } // never folded into the capsule
    // last of the built-in pills, so its span is the tail of `own_width` (see draw::pill_span); off by
    // default even in Smooth (not in smooth_default_opt): one more pill would crowd the bar
    if crate::opt(Opt::DiskWidget) != 0 { v.push(disk::disk_text().unwrap_or_else(|| "\u{1f4be} \u{2013}".to_string())); kinds.push(DISK); }
    (v, kinds, changed)
}

fn texts() -> Vec<String> {
    if second::hides().widgets {
        return Vec::new();
    }
    let mut v = OWN.lock().unwrap().clone();
    v.extend(TEXTS.lock().unwrap().iter().cloned());
    v
}

pub(crate) fn poll() -> bool { muelle::tick();
    if crate::opt(Opt::ScreenWidget) == 0 { islands::screen_flush(); } // off saves today at once
    let (new, kinds, meter_changed) = own();
    let kinds_changed = std::mem::replace(&mut *OWN_KINDS.lock().unwrap(), kinds.clone()) != kinds;
    let changed = std::mem::replace(&mut *OWN.lock().unwrap(), new.clone()) != new || kinds_changed;
    poll_mods() | changed | meter_changed
}

/// Reads the file again when it changed; true when the texts did.
fn poll_mods() -> bool {
    let Some(f) = file() else { return false };
    let stamp = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
    if *STAMP.lock().unwrap() == stamp {
        return false;
    }
    *STAMP.lock().unwrap() = stamp;
    let new = parse(&std::fs::read_to_string(&f).unwrap_or_default());
    let mut t = TEXTS.lock().unwrap();
    let changed = *t != new;
    *t = new;
    changed
}

/// At most 6 widgets of at most 40 characters: a mod must not push the tray off the bar.
fn parse(s: &str) -> Vec<String> { winrust_common::mods::parse_widgets(s) }

const PAD: i32 = 12; // inside a pill, each side
const GAP: i32 = 8; // between widget pills inside their capsule

type Latched = std::collections::BTreeMap<i32, Vec<i32>>;
/// The pill widths by the digit cell they were latched at: bars on monitors of different scales must not reset each other's.
static SLOTS: Mutex<Latched> = Mutex::new(Latched::new());

/// The entry of `cell` for `n` pills, measured afresh for a new scale or face, or another set of widgets.
fn latched(all: &mut Latched, cell: i32, n: usize) -> &mut Vec<i32> {
    let widths = all.entry(cell).or_default();
    if widths.len() != n {
        *widths = vec![0; n];
    }
    widths
}

/// Pill widths for these texts: whole digit cells, and never smaller than a pill has already been in this run, so a value
/// that gains or loses a digit (or a mod that rewrites its text) cannot resize anything on the bar.
fn slots(dc: HDC, f: HFONT, t: &[String]) -> Vec<i32> {
    let cell = unsafe { text_size(dc, f, "0").0.max(1) };
    let mut all = SLOTS.lock().unwrap();
    let widths = latched(&mut all, cell, t.len());
    for (i, s) in t.iter().enumerate() {
        let sam = sample(s);
        let want = if let Some(p) = winrust_common::mods::parts::decode(s) {
            (unsafe { draw::content_width(dc, f, &p) }) + 2 * sc(PAD)
        } else if sam.contains('\n') {
            sam.lines().map(|l| unsafe { text_size(dc, f, l).0 }).max().unwrap_or(0) + 2 * sc(PAD)
        } else {
            (unsafe { text_size(dc, f, sam).0 }) + 2 * sc(PAD)
        };
        let want = (want + cell - 1) / cell * cell; // a digit more is a whole cell, never half of one
        widths[i] = widths[i].max(want);
    }
    widths.clone()
}

/// The width the widgets take on the bar (0 without any, or on a side bar).
pub(crate) fn width() -> i32 {
    let t = texts();
    if t.is_empty() || vert() {
        return meter_width();
    }
    unsafe {
        let [_, f_small, _, _] = bar_fonts();
        let dc = CreateCompatibleDC(null_mut());
        let w: i32 = slots(dc, f_small, &t).iter().map(|w| w + sc(GAP)).sum::<i32>() + sc(GAP);
        DeleteDC(dc);
        w + meter_width()
    }
}

pub(crate) unsafe fn paint(dc: HDC, x0: i32, top: i32, bot: i32) {
    if !vert() { paint_for(dc, x0, top, bot, style().glass(), bar_alpha()); }
}

pub(crate) unsafe fn paint_for(dc: HDC, x0: i32, top: i32, bot: i32, glass: bool, alpha: u8) {
    let meter = meter_width();
    if meter > 0 { paint_meter(dc, x0, (top + bot) / 2, meter); }
    let t = texts();
    if t.is_empty() { return; }
    let [_, f_small, _, _] = bar_fonts();
    let ws = slots(dc, f_small, &t); // the widths `width()` gave the layout: a pill keeps its size when it is repainted
    let mut x = x0 + meter + sc(GAP);
    let (pt, pb) = (top + sc(4), bot - sc(4));
    let kinds = OWN_KINDS.lock().unwrap().clone();
    for (i, s) in t.iter().enumerate() {
        let w = ws.get(i).copied().unwrap_or(0);
        let r = RECT { left: x, top: pt, right: x + w, bottom: pb };
        let pill = mix(pal().bg, pal().hover, 0.8);
        numflow::pill_ground(dc, r, pill, glass, alpha); // resting ground; hover/click adds none, the text grows
        let scale = kinds.get(i).map_or(1.0, |&k| press_scale(k, hv(k, HOT.get() == k)));
        let font = scaled_font(f_small, scale);
        SelectObject(dc, font);
        if let Some(p) = winrust_common::mods::parts::decode(s) {
            draw::pill(dc, font, &p, expand(RECT { left: x + sc(PAD), top: pt, right: x + w - sc(PAD), bottom: pb }, scale), pill);
        } else if s.contains('\n') {
            // the compact pill: one line per reading, each centred in its own half, never overlapping
            let slot = (pb - pt) / s.lines().count() as i32;
            for (k, l) in s.lines().enumerate() {
                let lt = pt + k as i32 * slot;
                text(dc, l, expand(RECT { top: lt, bottom: lt + slot, ..r }, scale), pal().text, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        } else {
            numflow::paint(dc, font, s, expand(r, scale), pill); // NumberFlow rolling digits for readings like CPU 42%
        }
        x = r.right + sc(GAP);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rates_are_short() {
        assert_eq!(super::rate(0), "0B");
        assert_eq!(super::rate(999), "999B");
        assert_eq!(super::rate(1000), "1K");
        assert_eq!(super::rate(34 * 1024), "34K");
        assert_eq!(super::rate(1_500_000), "1.4M");
        assert_eq!(super::rate(120 * 1048576), "120M");
        assert_eq!(super::rate(u64::MAX), "999M");
    }

    #[test]
    fn processor_load_is_the_share_not_idle() {
        assert_eq!(super::busy((100, 200), (150, 400)), 75);
        assert_eq!(super::busy((0, 0), (0, 0)), 0);
    }

    #[test]
    fn meter_keeps_six_samples_and_stops_repainting_at_rest() {
        let mut samples = [0; super::HISTORY];
        for v in [100, 0, 25, 50, 75, 99, 30] {
            assert!(super::record(&mut samples, v));
        }
        assert_eq!(samples, [0, 25, 50, 75, 99, 30]);
        for _ in 0..5 { assert!(super::record(&mut samples, 30)); }
        assert!(!super::record(&mut samples, 30));
    }

    #[test]
    fn caps() {
        let many = (0..9).map(|i| format!("w{i}")).collect::<Vec<_>>().join("\n");
        assert_eq!(super::parse(&many).len(), 6);
        assert_eq!(super::parse(&"x".repeat(80))[0].chars().count(), 40);
        assert_eq!(super::parse("\n  \nCPU 5%\n"), vec!["CPU 5%"]);
    }

    #[test]
    fn a_built_in_pill_is_measured_at_its_widest() {
        // 9% and 100% must be the same pill: the layout takes its width, so the value must not move the tray
        assert_eq!(super::sample("CPU 9%"), "CPU 100%");
        assert_eq!(super::sample("RAM 7%"), "RAM 100%");
        assert_eq!(super::sample("CPU 100%"), "CPU 100%");
        assert_eq!(super::sample("C: 72%"), "C: 100%");
        assert_eq!(super::sample("12:30"), "12:30"); // a mod's own text is taken as it is
    }

    #[test]
    fn bars_of_different_scales_keep_their_own_widths() {
        let mut all = super::Latched::new();
        super::latched(&mut all, 7, 2)[0] = 70;
        super::latched(&mut all, 10, 2)[0] = 100;
        assert_eq!(*super::latched(&mut all, 7, 2), [70, 0], "the other bar's scale leaves these alone");
        assert_eq!(*super::latched(&mut all, 7, 3), [0, 0, 0], "another set of widgets");
        assert_eq!(*super::latched(&mut all, 10, 2), [100, 0]);
    }

    #[test]
    fn the_compact_pill_is_measured_at_both_lines_widest() {
        assert_eq!(super::sample("CPU 9%\nRAM 7%"), "CPU 100%\nRAM 100%");
        assert!(super::sample("CPU 9%\nRAM 7%").lines().all(|l| super::sample(l) == l)); // each line already stands at its widest
    }
}
