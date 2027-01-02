//! topbar: the settings files and use counters.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(super) static OPT_VALS: std::sync::OnceLock<[std::sync::atomic::AtomicU32; OPTS.len()]> = std::sync::OnceLock::new();

pub(super) fn appdata_file(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(name)
}

fn read_opt_file(name: &str) -> Option<u32> {
    std::fs::read_to_string(appdata_file(name)).ok().and_then(|s| s.trim().parse().ok())
}

const ISLAND_REST_LINE: u32 = 0;
const ISLAND_REST_PILL: u32 = 2;

/// Maps legacy Dynamic Island files onto `Opt::IslandRest` when `topbar-island-rest.txt` is absent.
/// `set_opt` deletes files when set to 0, so on real upgrades legacy flags are absent or non-zero:
/// `IslandSlim` (1) folded the island into a thin line at rest, while `IslandKeepOpen` (1) without
/// `IslandSlim` kept it visible instead of folding to a line.
/// Lock Dock icons before it was an Opt lived in `topbar-lock.txt` ("Lock the taskbar"): its 1 migrates when the new file is absent; `set_opt`/`reset_opt` delete the legacy file so an unlock cannot resurrect.
pub(crate) fn resolve_lock_dock_icons(new: Option<u32>, legacy_on: bool) -> u32 { new.unwrap_or(u32::from(legacy_on)) }
fn resolve_island_rest(rest: Option<u32>, slim: Option<u32>, keep_open: Option<u32>) -> u32 {
    if let Some(v) = rest {
        return v;
    }
    if slim.is_some_and(|v| v != 0) {
        return ISLAND_REST_LINE;
    }
    if keep_open.is_some_and(|v| v != 0) {
        return ISLAND_REST_PILL;
    }
    ISLAND_REST_LINE
}

pub(super) fn opt_vals() -> &'static [std::sync::atomic::AtomicU32; OPTS.len()] {
    OPT_VALS.get_or_init(|| {
        let raw = OPTS.map(|(_, f)| read_opt_file(f));
        let mut vals = raw.map(|v| v.unwrap_or(0));
        vals[Opt::IslandRest as usize] = resolve_island_rest(
            raw[Opt::IslandRest as usize],
            raw[Opt::IslandSlim as usize],
            raw[Opt::IslandKeepOpen as usize],
        );
        vals[Opt::LockDockIcons as usize] = resolve_lock_dock_icons(raw[Opt::LockDockIcons as usize], std::fs::read_to_string(appdata_file("topbar-lock.txt")).is_ok_and(|s| s.trim() == "1"));
        vals[Opt::Attention as usize] = attention::Mode::from_opt(vals[Opt::Attention as usize]) as u32;
        vals.map(Into::into)
    })
}

pub(crate) fn opt(o: Opt) -> u32 { opt_vals()[o as usize].load(Relaxed) }

/// Smooth-default options: "never touched" (no file) vs "switched off" (a file holding 0, which
/// `set_opt` writes for these): Smooth's default applies only to the former, so its switches work.
pub(crate) fn smooth_default_opt(o: Opt) -> bool { matches!(o, Opt::Island | Opt::IslandRest | Opt::IslandStats | Opt::CpuWidget | Opt::MemWidget | Opt::NetWidget) }
pub(super) static OPT_TOUCHED: std::sync::OnceLock<[std::sync::atomic::AtomicBool; OPTS.len()]> = std::sync::OnceLock::new();
pub(crate) fn opt_touched(o: Opt) -> bool { OPT_TOUCHED.get_or_init(|| OPTS.map(|(_, f)| std::sync::atomic::AtomicBool::new(appdata_file(f).exists())))[o as usize].load(Relaxed) }
/// A Smooth-default option as the user left it: their switch wins, the default fills only the untouched.
pub(crate) fn smooth_effective(raw: u32, touched: bool, smooth: bool) -> bool { raw != 0 || (smooth && !touched) }
pub(crate) fn opt_smooth(o: Opt) -> bool { smooth_effective(opt(o), opt_touched(o), crate::smooth_style()) }
pub(crate) fn opt_smooth_value(o: Opt) -> u32 { if opt_smooth(o) { opt(o).max(1) } else { 0 } } // untouched in Smooth reads as on, never off
pub(crate) fn island_rest_effective(raw: u32, touched: bool, smooth: bool) -> u32 { if smooth && !touched { 2 } else { raw.min(2) } }
pub(crate) fn island_rest_value() -> u32 { island_rest_effective(opt(Opt::IslandRest), opt_touched(Opt::IslandRest), crate::smooth_style()) }
static PRESET_BUSY: AtomicBool = AtomicBool::new(false); /* applying a preset: its own writes must not clear it back to Custom; 1 Essential (line at rest, alerts only), 2 Complete (clock pill, stats, home, codes), 0 Custom sets nothing. */ pub(crate) fn island_preset_bundle(v: u32) -> Option<[(Opt, u32); 6]> { match v { 1 => Some([(Opt::Island, 1), (Opt::IslandRest, 0), (Opt::IslandStats, 0), (Opt::IslandHomeOff, 1), (Opt::IslandCodeOff, 1), (Opt::IslandQuiet, 2)]), 2 => Some([(Opt::Island, 1), (Opt::IslandRest, 2), (Opt::IslandStats, 1), (Opt::IslandHomeOff, 0), (Opt::IslandCodeOff, 0), (Opt::IslandQuiet, 2)]), _ => None } }
pub(crate) fn apply_island_preset(v: u32) { if winrust_common::install::component_path(r"liquid-island\liquid-island.txt").is_file() && !PRESET_BUSY.swap(true, Relaxed) { if let Some(b) = island_preset_bundle(v) { for (o, x) in b { set_opt(o, x); } } set_opt(Opt::IslandPreset, v.min(2)); PRESET_BUSY.store(false, Relaxed); } }
pub(crate) fn mid_click_of(raw: u32, touched: bool) -> u32 { if touched { raw.min(2) } else { 1 } } // 0 close, 1 new window (default), 2 nothing; every bar reads it here, the raw option's 0 closed windows on secondary bars
pub(crate) fn mid_click() -> u32 { mid_click_of(opt(Opt::MidNew), opt_touched(Opt::MidNew)) }

/// Windows-style Start's Recent layout. The original toggle saved 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)] #[repr(u32)] pub(crate) enum StartRecentLayout {
    Off = 0,
    Vertical = 1,
    Horizontal = 2,
}

impl StartRecentLayout {
    fn from_opt(value: u32) -> Self {
        match value {
            1 => Self::Vertical,
            2 => Self::Horizontal,
            _ => Self::Off,
        }
    }
}

pub(crate) fn start_recent_layout() -> StartRecentLayout { StartRecentLayout::from_opt(opt(Opt::StartRecent)) }

#[cfg(test)]
#[test]
fn start_recent_layout_preserves_the_legacy_flag() {
    use StartRecentLayout::*;
    assert_eq!(StartRecentLayout::from_opt(0), Off);
    assert_eq!(StartRecentLayout::from_opt(1), Vertical);
    assert_eq!(StartRecentLayout::from_opt(2), Horizontal);
    assert_eq!(StartRecentLayout::from_opt(3), Off);
    assert_eq!([Off as u32, Vertical as u32, Horizontal as u32], [0, 1, 2]);
}

/// The air on each side of an app icon, in logical px, by the Spacing option: normal, tight, tighter, wide, very wide.
/// The settings list shows them narrowest first.
pub(crate) const SPACING_AIR: [i32; 5] = [8, 4, 6, 11, 14];

/// The Spacing choice in effect: untouched in Smooth reads as Wide (11, end icons clear the
/// capsule rim); an explicit choice — Normal included — is kept and shown as itself.
pub(crate) fn spacing_value() -> u32 { if smooth_style() && !opt_touched(Opt::Spacing) { 3 } else { opt(Opt::Spacing) } }
fn spacing_air() -> i32 { SPACING_AIR.get(spacing_value() as usize).copied().unwrap_or(SPACING_AIR[0]) }

/// How much wider (or narrower) than normal an icon-only app button is, in logical px: both sides' air.
pub(crate) fn spacing_delta() -> i32 { 2 * (spacing_air() - SPACING_AIR[0]) }

/// The air on each side of an app icon, scaled: what `fit::compact_width` adds to the icon.
pub(crate) fn icon_air() -> i32 { sc(spacing_air()) }

/// PrtSc and the island's Screenshot button share this choice. 1 selects an area, 2 captures the whole screen;
/// unset defaults to the whole screen, regardless of the selected style.
pub(crate) fn prtsc_region() -> bool { prtsc_region_of(opt(Opt::PrtScRegion)) }
pub(crate) fn prtsc_region_of(set: u32) -> bool { set == 1 }

pub(crate) fn uncombine() -> bool { opt(Opt::NeverCombine) != 0 || side_titles() }

/// The wide side bar: a row with the title for every window (island styles: compact buttons only).
pub(crate) fn side_titles() -> bool { opt(Opt::SideTitles) != 0 && vert() && !smooth_style() }

/// Windows 7 style: every taskbar button is a wide pane with the app's name on it, a two-column Start menu and a dark
/// taskbar with its tools behind one dropdown.
pub(crate) fn win7() -> bool { style() == Style::Win7 }

/// Whether the Settings gear shows at the bar's left end. The Windows 7 style keeps it in the tools dropdown.
pub(crate) fn gear_on_bar() -> bool { opt(Opt::NoGear) == 0 && !win7() }

/// Bar button width limits in bar pixels for the current style and bar size: (smallest compact, largest compact,
/// largest labeled). The Windows 7 style is slimmer, so more of the taskbar fits on one row.
pub(crate) fn bar_button_limits() -> (i32, i32, i32) {
    let s = i18n::style::bar_size() as usize % 4;
    if win7() {
        (sc(14), sc(36 + [-4, 0, 6, -8][s]), sc(124 + [-12, 0, 16, -20][s]))
    } else {
        (sc(16), sc(44 + [-6, 0, 8, -12][s] + spacing_delta()), sc(160 + [-12, 0, 20, -24][s]))
    }
}

/// Gap between the bar's app buttons.
pub(crate) fn bar_gap() -> i32 {
    sc(if side_titles() { 2 } else if win7() { 3 } else if smooth_style() { 8 } else { 4 })
}

/// Whether app buttons get a label and a wide slot: never-combine on any style, always in Win7 (never grouped there).
pub(crate) fn show_labels() -> bool {
    // Smooth/Colour glow: every button stays compact, a running app shows by colour, never a wide labeled pane
    (uncombine() || win7()) && !vert() && !smooth_style()
}

/// The width the show-desktop strip at the bar's right end takes in logical px (12 like Windows 7's own).
pub(super) fn showdesk_w() -> i32 { 12 }

pub(super) fn fit_mode() -> bool {
    fit::keep_natural_widths(opt(Opt::FitContent) != 0, floating_bar()) && !vert()
}

pub(crate) unsafe fn win_title(w: HWND) -> String {
    let mut b = [0u16; 256];
    let n = GetWindowTextW(w, b.as_mut_ptr(), 256).max(0) as usize;
    let t = String::from_utf16_lossy(&b[..n]);
    if !t.trim().is_empty() {
        return t;
    }
    let exe = exe_of(w);
    std::path::Path::new(&exe).file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string()
}

pub(crate) fn set_opt(o: Opt, v: u32) {
    let v = match o { Opt::FontPct if v != 0 => v.clamp(50, 200), Opt::HideDelay => v.min(30_000), Opt::ShotQuality if v != 0 => v.clamp(1, 100), Opt::IslandPreset | Opt::IslandScreenMode => v.min(2), Opt::IslandCapsuleSize | Opt::IslandPanelSize => v.min(7), _ => v };
    opt_vals()[o as usize].store(v, Relaxed);
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() && matches!(o, Opt::Attention) { unsafe { PostMessageW(bar, ATTENTION_CHANGED, 0, 0); } }
    if !bar.is_null() && matches!(o, Opt::DimIdle | Opt::DimStrength | Opt::DimDelay) { unsafe { PostMessageW(bar, DIM_CHANGED, 0, 0); } }
    let dir = std::env::var_os("APPDATA").filter(|d| !d.is_empty()).map(PathBuf::from); // no %APPDATA%: in-memory only, never a bare file name in the working directory
    let f = dir.as_ref().map(|d| d.join(OPTS[o as usize].1));
    let saved = if smooth_default_opt(o) || o == Opt::Spacing { // keep an explicit 0: deleting it reads as untouched, Smooth's default returns
        let _ = opt_touched(o); if let Some(t) = OPT_TOUCHED.get() { t[o as usize].store(true, Relaxed); }
        f.as_ref().is_none_or(|f| winrust_common::style::write_atomic_bytes(f, v.to_string().as_bytes()).is_ok())
    } else if let Some(f) = &f {
        if v == 0 { std::fs::remove_file(f).is_ok() || !f.exists() } else { winrust_common::style::write_atomic_bytes(f, v.to_string().as_bytes()).is_ok() }
    } else { true }; // no %APPDATA%: in-memory only, by design
    if !saved { crate::island::toast(t!("Не удалось сохранить настройку: после перезапуска она вернётся", "Could not save the setting: it will revert after a restart", zh: "设置保存失败，重启后会恢复原样", tw: "設定儲存失敗，重新啟動後會恢復原樣")); }
    if matches!(o, Opt::LockDockIcons) { if let Some(d) = &dir { let _ = std::fs::remove_file(d.join("topbar-lock.txt")); } } // the legacy lock file must not resurrect an unlock
    if matches!(o, Opt::StartProgram) { start_program::forget(); } else if !PRESET_BUSY.load(Relaxed) && matches!(o, Opt::Island | Opt::IslandRest | Opt::IslandStats | Opt::IslandHomeOff | Opt::IslandCodeOff | Opt::IslandQuiet) && opt(Opt::IslandPreset) != 0 { set_opt(Opt::IslandPreset, 0); } // a hand-changed switch is Custom again, not the preset it left
    // The global reset uses the same setting path as the explicit Off choice.
    if matches!(o, Opt::StartRecent) && StartRecentLayout::from_opt(v) == StartRecentLayout::Off {
        crate::fly::clear_windows_recent();
    }
    // Clear legacy Dynamic Island files once the user saves the new rest setting so 0 is not overridden on next start.
    if matches!(o, Opt::IslandRest) {
        for legacy in [Opt::IslandSlim, Opt::IslandKeepOpen] {
            opt_vals()[legacy as usize].store(0, Relaxed);
            if let Some(d) = &dir { let _ = std::fs::remove_file(d.join(OPTS[legacy as usize].1)); }
        }
    }
}

/// Back to untouched: the file goes and Smooth defaults apply again (writing 0 would keep them off).
pub(crate) fn reset_opt(o: Opt) {
    opt_vals()[o as usize].store(0, Relaxed);
    if let Some(t) = OPT_TOUCHED.get() { t[o as usize].store(false, Relaxed); }
    if let Some(d) = std::env::var_os("APPDATA").filter(|d| !d.is_empty()) { let _ = std::fs::remove_file(PathBuf::from(d).join(OPTS[o as usize].1)); }
    if matches!(o, Opt::LockDockIcons) { let _ = std::fs::remove_file(appdata_file("topbar-lock.txt")); }
    if matches!(o, Opt::StartProgram) { start_program::forget(); }
    if matches!(o, Opt::StartRecent) { crate::fly::clear_windows_recent(); }
    if matches!(o, Opt::IslandRest) { for legacy in [Opt::IslandSlim, Opt::IslandKeepOpen] { reset_opt(legacy); } }
}
/// Launches of the app called `name` (lower case). Shared with the search card, which counts its launches too.
pub(super) fn uses(name: &str) -> u32 {
    winrust_common::usage::count(name)
}

/// Counts one launch of the shortcut at `path` (by file name, so the same app pinned and in Start counts together).
pub(super) fn bump(path: &str) {
    bump_name(&std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy());
}

/// Counts one launch of the app called `name` (Start search ranks by it).
pub(super) fn bump_name(name: &str) {
    let name = name.to_lowercase();
    winrust_common::usage::bump(&name); // on top of what the search card counted since
    stamp(&name);
    RECENT_GEN.fetch_add(1, Relaxed); // also when the stamp was too fresh to write: the count changed
}

/// When each app was last used, unix seconds, by the name its launches are counted under (topbar-recent.txt): Start's
/// recent apps in the macOS style.
static RECENT: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
/// Goes up whenever a use is counted or stamped: Start orders its list again.
pub(super) static RECENT_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub(super) fn last_used(name: &str) -> u64 {
    RECENT
        .lock()
        .unwrap()
        .get_or_insert_with(|| std::fs::read_to_string(appdata_file("topbar-recent.txt")).unwrap_or_default().lines().filter_map(|l| l.rsplit_once('\t')).filter_map(|(k, n)| Some((k.to_string(), n.parse().ok()?))).collect())
        .get(name)
        .copied()
        .unwrap_or(0)
}

/// The app called `name` (lower case) was used now. One it was stamped for in the last 20 seconds is left alone, so
/// going back and forth between two windows does not write a file each time.
pub(super) fn stamp(name: &str) {
    let (was, now) = (last_used(name), unix_now()); // loads the file first
    if name.is_empty() || now.saturating_sub(was) < 20 {
        return;
    }
    let mut g = RECENT.lock().unwrap();
    let m = g.as_mut().unwrap();
    m.insert(name.to_string(), now);
    // the newest 200 are plenty for a list of a dozen
    if m.len() > 240 {
        let mut all: Vec<(String, u64)> = m.drain().collect();
        all.sort_by(|a, b| b.1.cmp(&a.1));
        all.truncate(200);
        m.extend(all);
    }
    let _ = std::fs::write(appdata_file("topbar-recent.txt"), m.iter().map(|(k, n)| format!("{k}\t{n}\n")).collect::<String>());
    RECENT_GEN.fetch_add(1, Relaxed);
}

/// The app in front counts as used now, however it was started (the macOS style's recent apps). Once a second: only
/// a change of the window in front does any work.
pub(super) unsafe fn note_front() {
    thread_local! { static FRONT: Cell<isize> = const { Cell::new(0) }; }
    if !mac() {
        return;
    }
    let w = GetForegroundWindow();
    if w.is_null() || FRONT.replace(w as isize) == w as isize {
        return;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(w, &mut pid);
    if pid == windows_sys::Win32::System::Threading::GetCurrentProcessId() {
        return; // the bar's own panels
    }
    let exe = exe_of(w);
    if !exe.is_empty() {
        stamp(&mac::real_name(&exe, w, "").to_lowercase());
    }
}

pub(super) fn lnk_uses(lnk: &std::path::Path) -> u32 {
    uses(&lnk.file_stem().unwrap_or_default().to_string_lossy().to_lowercase())
}

pub(super) use winrust_common::utf16::wide;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_region_is_opt_in_and_style_independent() {
        assert!(!prtsc_region_of(0)); // the documented default is the whole screen for every style
        assert!(prtsc_region_of(1));
        assert!(!prtsc_region_of(2));
        assert!(!prtsc_region_of(u32::MAX));
    }

    #[test]
    fn middle_click_defaults_to_a_new_window_on_every_bar() {
        assert_eq!(mid_click_of(0, false), 1); // untouched: new window, never an accidental close
        assert_eq!(mid_click_of(0, true), 0); // the user chose close
        assert_eq!(mid_click_of(1, true), 1);
        assert_eq!(mid_click_of(2, true), 2);
        assert_eq!(mid_click_of(9, true), 2); // a stray value reads as do-nothing, not close
    }

    #[test]
    fn spacing_normal_keeps_the_old_air_and_the_choices_are_ordered() {
        assert_eq!(SPACING_AIR[0], 8); // unset = the width every bar had before the option
        let width = |i: usize| crate::fit::compact_width(24, SPACING_AIR[i]);
        // narrowest first, as the settings list shows them: tight, tighter, normal, wide, very wide
        let order = [1, 2, 0, 3, 4].map(width);
        assert!(order.windows(2).all(|p| p[0] < p[1]), "{order:?}");
        assert!(SPACING_AIR.iter().all(|&a| a > 0));
    }

    #[test]
    fn smooth_defaults_show_on_and_one_flip_turns_them_off() {
        // untouched in Smooth/Glow: on (the pill shows), so settings must show on too
        assert!(smooth_effective(0, false, true));
        // the user switched it off once: the explicit 0 file is touched, off for good
        assert!(!smooth_effective(0, true, true));
        assert!(smooth_effective(1, true, true));
        assert!(!smooth_effective(0, false, false)); // other styles: untouched is off
        assert!(smooth_effective(2, false, false));
        assert_eq!(island_rest_effective(0, false, true), 2); // untouched Smooth rest is the clock pill
        assert_eq!(island_rest_effective(0, true, true), 0);
        assert_eq!(island_rest_effective(1, false, false), 1);
    }

    #[test]
    fn legacy_island_settings_migrate_when_new_files_are_absent() {
        assert_eq!(resolve_island_rest(Some(1), Some(1), Some(1)), 1);
        assert_eq!(resolve_island_rest(None, Some(1), None), ISLAND_REST_LINE);
        assert_eq!(resolve_island_rest(None, Some(1), Some(1)), ISLAND_REST_LINE);
        assert_eq!(resolve_island_rest(None, None, Some(1)), ISLAND_REST_PILL);
        assert_eq!(resolve_island_rest(None, Some(0), Some(1)), ISLAND_REST_PILL);
        assert_eq!(resolve_island_rest(None, Some(0), None), ISLAND_REST_LINE);
        assert_eq!(resolve_island_rest(None, None, None), ISLAND_REST_LINE);
    }

    #[test]
    fn legacy_lock_migrates_only_when_the_new_file_is_absent() {
        assert_eq!(resolve_lock_dock_icons(None, true), 1); // old "Lock the taskbar" on: still locked
        assert_eq!(resolve_lock_dock_icons(None, false), 0);
        assert_eq!(resolve_lock_dock_icons(Some(0), true), 0); // an explicit unlock wins over the legacy file
        assert_eq!(resolve_lock_dock_icons(Some(1), false), 1);
    }

    #[test]
    fn island_presets_set_their_switches_and_custom_sets_nothing() {
        assert!(island_preset_bundle(0).is_none());
        assert!(island_preset_bundle(3).is_none());
        let essential = island_preset_bundle(1).unwrap();
        assert!(essential.contains(&(Opt::IslandRest, 0)) && essential.contains(&(Opt::IslandStats, 0)));
        assert!(essential.contains(&(Opt::IslandHomeOff, 1)) && essential.contains(&(Opt::IslandCodeOff, 1)));
        let complete = island_preset_bundle(2).unwrap();
        assert!(complete.contains(&(Opt::IslandRest, 2)) && complete.contains(&(Opt::IslandStats, 1)));
        assert!(complete.contains(&(Opt::IslandHomeOff, 0)) && complete.contains(&(Opt::IslandCodeOff, 0)));
        // both keep the island itself and its alerts on; neither touches size or screen
        for b in [essential, complete] {
            assert!(b.contains(&(Opt::Island, 1)) && b.contains(&(Opt::IslandQuiet, 2)));
            assert!(!b.iter().any(|(o, _)| matches!(o, Opt::IslandCapsuleSize | Opt::IslandPanelSize | Opt::IslandScreenMode)));
        }
    }
}
