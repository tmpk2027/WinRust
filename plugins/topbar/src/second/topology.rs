//! The remembered display topology (`%APPDATA%\topbar-topology.txt`): one line per screen
//! ever seen, keyed by its stable device path (the same key `bar_displays` uses for the
//! no-taskbar list), so a screen keeps its identity when Windows renumbers the GDI names
//! (`\\.\DISPLAY2`), rearranges the desktop, or the screen is unplugged and plugged back.
//! A screen that is away keeps its last line — rectangle, DPI, whether it had a bar, and
//! its island offset — instead of being forgotten, so when it returns the bars and the
//! island land back on that screen at the remembered spot, rescaled to its size then.
//! The desktop group boxes keep their own saved grid positions in rust-explorer (a clamp
//! while a screen is away never overwrites them), so they too come back where they were.

use super::*;

/// Most screens remembered; absent ones beyond this are dropped oldest-first (present
/// screens are never dropped). Far above any real desk, it only bounds a corrupt file.
const KEEP: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Screen {
    pub key: String,            // stable device path, or the GDI name when Windows names none
    pub rect: [i32; 4],         // last seen rectangle (real pixels)
    pub dpi: u32,               // last seen effective DPI (96 = 100 %)
    pub primary: bool,
    pub bar: bool,              // a WinRust bar stood on it (main or secondary)
    pub island: Option<i32>,    // island offset from centre, permille of the width
}

thread_local! {
    static KNOWN: RefCell<Option<Vec<Screen>>> = const { RefCell::new(None) }; // None = file not read yet
}

fn file() -> PathBuf {
    appdata_file("topbar-topology.txt")
}

fn parse(text: &str) -> Vec<Screen> {
    let mut out: Vec<Screen> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 6 || f[0].trim().is_empty() || out.iter().any(|s| s.key.eq_ignore_ascii_case(f[0].trim())) {
            continue;
        }
        let n = |i: usize| f.get(i).and_then(|v| v.trim().parse::<i32>().ok());
        let (Some(l), Some(t), Some(r), Some(b)) = (n(1), n(2), n(3), n(4)) else { continue };
        if r <= l || b <= t {
            continue;
        }
        out.push(Screen {
            key: f[0].trim().to_string(),
            rect: [l, t, r, b],
            dpi: n(5).filter(|d| (48..=768).contains(d)).unwrap_or(96) as u32,
            primary: f.get(6).is_some_and(|v| v.trim() == "1"),
            bar: f.get(7).is_some_and(|v| v.trim() == "1"),
            island: n(8).map(|v| v.clamp(-500, 500)),
        });
        if out.len() >= KEEP {
            break;
        }
    }
    out
}

fn render(screens: &[Screen]) -> String {
    screens.iter().map(|s| format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", s.key,
        s.rect[0], s.rect[1], s.rect[2], s.rect[3], s.dpi,
        u8::from(s.primary), u8::from(s.bar),
        s.island.map_or_else(String::new, |v| v.to_string()))).collect()
}

/// `now` (the screens present) over `old` (the remembered ones): a present screen takes
/// its new rectangle/DPI/primary/bar, keeps its remembered island offset unless `now`
/// carries one; an absent screen is kept as it was, after the present ones.
fn merge(old: &[Screen], now: &[Screen]) -> Vec<Screen> {
    let mut out: Vec<Screen> = now.iter().map(|s| {
        let mut s = s.clone();
        if s.island.is_none() {
            s.island = old.iter().find(|o| o.key.eq_ignore_ascii_case(&s.key)).and_then(|o| o.island);
        }
        s
    }).collect();
    for o in old {
        if !out.iter().any(|s| s.key.eq_ignore_ascii_case(&o.key)) && out.len() < KEEP {
            out.push(o.clone());
        }
    }
    out.truncate(KEEP.max(now.len()));
    out
}

fn known() -> Vec<Screen> {
    KNOWN.with_borrow_mut(|k| k.get_or_insert_with(|| {
        std::fs::read_to_string(file()).map(|t| parse(&t)).unwrap_or_default()
    }).clone())
}

fn store(screens: Vec<Screen>) {
    if KNOWN.with_borrow(|k| k.as_ref() == Some(&screens)) {
        return; // nothing changed: sync runs on every placement, the file must not churn
    }
    let _ = i18n::style::write_atomic_bytes(&file(), render(&screens).as_bytes());
    KNOWN.set(Some(screens));
}

/// Notes the screens present now (called from the secondary bars' sync, which runs on
/// every display change): present ones are updated, absent ones stay remembered.
pub(crate) fn note(now: Vec<Screen>) {
    if now.is_empty() {
        return; // enumeration failed mid-change: keep what was remembered, never wipe it
    }
    store(merge(&known(), &now));
}

/// The island offset remembered for the screen standing at `rect`, in pixels at that
/// screen's current width (a resolution or DPI change rescales it instead of shifting it).
pub(crate) fn island_px(rect: [i32; 4]) -> Option<i32> {
    known().iter().find(|s| s.rect == rect).and_then(|s| s.island)
        .map(|permille| permille * (rect[2] - rect[0]).max(0) / 1000)
}

/// Remembers the island offset the user dropped on the screen at `rect` (pixels now,
/// stored as permille of its width so it survives that screen changing size).
pub(crate) fn set_island_px(rect: [i32; 4], px: i32) {
    let width = (rect[2] - rect[0]).max(1);
    let mut screens = known();
    if let Some(s) = screens.iter_mut().find(|s| s.rect == rect) {
        s.island = Some((px * 1000 / width).clamp(-500, 500));
        store(screens);
    }
}

/// Which existing bars survive a sync: (kept as (old index, want index), created want
/// indices, destroyed old indices), matched by stable key — never by rectangle, so a
/// resolution/DPI/rearrange change moves a bar instead of tearing every bar down, and
/// unplugging one screen destroys only its bar. A duplicated key keeps the first bar.
pub(super) fn reconcile(old: &[String], want: &[String]) -> (Vec<(usize, usize)>, Vec<usize>, Vec<usize>) {
    let (mut keep, mut create, mut used) = (Vec::new(), Vec::new(), vec![false; old.len()]);
    for (wi, key) in want.iter().enumerate() {
        match old.iter().position(|o| o.eq_ignore_ascii_case(key)).filter(|&oi| !used[oi]) {
            Some(oi) => { used[oi] = true; keep.push((oi, wi)); }
            None => create.push(wi),
        }
    }
    let destroy = used.iter().enumerate().filter(|(_, u)| !**u).map(|(i, _)| i).collect();
    (keep, create, destroy)
}

/// Brings BARS/KEYS to `want` (rect, key) by stable key: a bar whose screen is still
/// there keeps its window (hover, dock state, drop target) and is only moved by the
/// caller; `destroy` runs for the screens that left, `make` for the ones that came.
/// Unplugging one screen, or a resolution/DPI/rearrange change, therefore never tears
/// down the bars of the screens that stayed. No screens wanted = no bars, no error.
pub(super) unsafe fn reconcile_bars(want: &[([i32; 4], String)], mut make: impl FnMut([i32; 4]) -> HWND, destroy: unsafe fn(HWND)) {
    let (old, old_keys) = (bars(), KEYS.with_borrow(|k| k.clone()));
    let want_keys: Vec<String> = want.iter().map(|w| w.1.clone()).collect();
    let (keep, create, gone) = reconcile(&old_keys, &want_keys);
    if create.is_empty() && gone.is_empty() && old.len() == want.len() {
        BARS.set(old.into_iter().zip(want).map(|((w, _), &(m, _))| (w, m)).collect());
        return;
    }
    for &oi in &gone { destroy(old[oi].0); }
    let mut next: Vec<Option<HWND>> = vec![None; want.len()];
    for (oi, wi) in keep { next[wi] = Some(old[oi].0); }
    for wi in create { next[wi] = Some(make(want[wi].0)); }
    BARS.set(next.into_iter().zip(want).map(|(w, &(m, _))| (w.unwrap_or(null_mut()), m)).collect());
    KEYS.set(want_keys);
}

/// Every screen present now, for `note`: key, rectangle, DPI, primary, and whether a
/// WinRust bar stands there (the main bar's screen, or a secondary bar's). Asked fresh
/// each sync (placement/display change, never per frame): a different screen plugged
/// into the same spot at the same size must not inherit the old screen's identity.
pub(super) unsafe fn present(barred: &[[i32; 4]]) -> Vec<Screen> {
    crate::barmon::all().into_iter().filter(|(_, r, _)| r[2] > r[0] && r[3] > r[1])
        .map(|(dev, rect, primary)| {
            let mon = MonitorFromPoint(POINT { x: (rect[0] + rect[2]) / 2, y: (rect[1] + rect[3]) / 2 }, MONITOR_DEFAULTTONEAREST);
            let (mut dx, mut dy) = (96u32, 96u32);
            GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            Screen {
                key: crate::barmon::key_of(&dev.encode_utf16().chain([0]).collect::<Vec<_>>()),
                rect,
                dpi: if dx == 0 { 96 } else { dx },
                primary,
                bar: rect == crate::barmon::rect() || barred.contains(&rect),
                island: None,
            }
        }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(key: &str, rect: [i32; 4]) -> Screen {
        Screen { key: key.into(), rect, dpi: 96, primary: false, bar: true, island: None }
    }

    #[test]
    fn an_unplugged_screen_is_remembered_and_comes_back_as_itself() {
        let (a, b) = (screen("A", [0, 0, 1920, 1080]), screen("B", [1920, 0, 4480, 1440]));
        let mut b_away = b.clone();
        b_away.island = Some(120);
        let known = merge(&[a.clone(), b_away], std::slice::from_ref(&a)); // B unplugged: single screen, no error, B kept
        assert_eq!(known.len(), 2);
        assert_eq!(known[1].island, Some(120));
        // B returns renumbered and at a new spot/resolution: same key, new rect, island kept
        let back = merge(&known, &[a, screen("b", [0, -1440, 2560, 0])]);
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].rect, [0, -1440, 2560, 0]);
        assert_eq!(back[1].island, Some(120));
    }

    #[test]
    fn the_file_round_trips_and_bad_lines_are_skipped() {
        let mut s = screen(r"\\?\DISPLAY#DEL4321#5&1&0&UID1#{e6f0}", [-1920, 0, 0, 1080]);
        s.dpi = 144;
        s.island = Some(-80);
        let text = format!("garbage\n{}\n{}\t0\t0\t0\t0\t96\t0\t1\t\n", render(&[s.clone()]).trim_end(), s.key);
        assert_eq!(parse(&text), [s]);
        assert!(parse("").is_empty());
    }

    #[test]
    fn only_the_vanished_bar_is_destroyed() {
        let old = vec!["A".to_string(), "B".to_string(), "C".to_string()];
        // B unplugged, C moved (same key): A and C keep their windows, only B goes
        let (keep, create, destroy) = reconcile(&old, &["A".into(), "C".into()]);
        assert_eq!((keep, create, destroy), (vec![(0, 0), (2, 1)], vec![], vec![1]));
        // B returns and D is new; a single screen wants no secondary bar at all
        let (keep, create, destroy) = reconcile(&old[..1], &["A".into(), "B".into(), "D".into()]);
        assert_eq!((keep, create, destroy), (vec![(0, 0)], vec![1, 2], vec![]));
        assert_eq!(reconcile(&old, &[]), (vec![], vec![], vec![0, 1, 2]));
        assert_eq!(reconcile(&[], &[]), (vec![], vec![], vec![]));
    }
}
