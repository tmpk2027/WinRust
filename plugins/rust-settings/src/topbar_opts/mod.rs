//! Topbar %APPDATA% option files (`topbar-*.txt` and `bar-clock.txt`) read/written directly by rust-settings.
//! `%APPDATA%` is user-writable even when topbar runs elevated, so no ACL changes are needed.

use super::*;
use std::path::PathBuf;

pub(crate) mod barmenu_ui; pub(crate) mod cards; pub(crate) mod editors;
pub(crate) mod position_ui;
pub(crate) mod preview;
mod preview_buttons;
pub(crate) mod enhancements;
pub(crate) mod hotcorner;
pub(crate) mod tiler;
pub(crate) mod sections;
mod sections_more;

pub(crate) use cards::{card_at, card_count, card_rect, click_card, close_view, go_cards, home_max_scroll, is_home, open_view, page_title, paint_home, refresh_index, subtitle, with_index};

/// Toggle descriptors for `Op::BarFlag(id)`: `(file, inverted)`.
/// Special IDs handled explicitly: 0 (Island), 1 (IslandHud), 47 (PrtScRegion), 49/50 (ShotClip/File), 53..=57 (clock).
const FLAGS: &[(usize, &str, bool)] = &[
    (2, "topbar-island-stats.txt", false),
    (3, "topbar-island-fullscreen.txt", false),
    (4, "topbar-side-titles.txt", false),
    (5, "topbar-fit-content.txt", false),
    (6, "topbar-no-icon-contrast.txt", true),
    (7, "topbar-no-charge-animation.txt", true),
    (8, "topbar-float-dock.txt", false),
    (9, "topbar-dock-space.txt", false),
    (10, "topbar-start-first.txt", false),
    (11, "topbar-never-combine.txt", false),
    (12, "topbar-no-start-search.txt", false),
    (13, "topbar-no-start-pins.txt", true),
    (14, "topbar-no-search.txt", true),
    (15, "topbar-search-pill.txt", false),
    (16, "topbar-no-taskview.txt", true),
    (17, "topbar-no-store.txt", true),
    (18, "topbar-start-grid.txt", false),
    (19, "topbar-start-all-shortcuts.txt", true),
    (20, "topbar-no-discord-count.txt", true),
    (21, "topbar-keyboard.txt", false),
    (22, "topbar-no-lang.txt", true),
    (23, "topbar-no-network.txt", true),
    (24, "topbar-no-gear.txt", true),
    (25, "topbar-recycle-bin.txt", false),
    (26, "topbar-no-menu-hints.txt", true),
    (27, "topbar-widget-memory.txt", false),
    (28, "topbar-widget-gpu.txt", false),
    (29, "topbar-widget-network.txt", false),
    (30, "topbar-compact-stats.txt", false),
    (31, "topbar-no-drag-snap.txt", true),
    (32, "topbar-own-monitor.txt", false),
    (33, "topbar-second-no-start.txt", true),
    (34, "topbar-second-no-pins.txt", true),
    (35, "topbar-second-no-tray.txt", true),
    (36, "topbar-second-no-clock.txt", true),
    (37, "topbar-menu-click.txt", true),
    (38, "topbar-wheel-window.txt", false),
    (39, "topbar-no-kill.txt", true),
    (40, "topbar-big-alttab.txt", false),
    (41, "topbar-no-alttab-hover.txt", true),
    (42, "topbar-no-toasts.txt", true),
    (43, "topbar-no-low-battery.txt", true),
    (44, "topbar-no-snip.txt", true),
    (45, "topbar-shot-lens.txt", false),
    (46, "topbar-shot-always.txt", false),
    (48, "topbar-prtsc-windows.txt", false),
    (51, "topbar-record-no-sound.txt", true),
    (52, "topbar-shot-upload.txt", false),
    (58, "topbar-no-sound.txt", true),
    (59, "topbar-no-clock.txt", true),
    (78, "topbar-no-emoji.txt", true),
    (79, "topbar-break-remind.txt", false), (80, "topbar-wallpaper-rotate.txt", false), (81, "topbar-genie-minimize.txt", false), (82, "topbar-no-run-grow.txt", true), (83, "topbar-no-movable-bar.txt", true), (84, "topbar-minimized-thumbs.txt", false), (85, "topbar-search-chips.txt", false),
    (86, "topbar-show-tray-dupes.txt", false), (87, "topbar-system-icons.txt", false), (88, "topbar-text-expand.txt", false), (89, "topbar-flat.txt", true), (112, "topbar-key-remap.txt", false), (98, "topbar-island-home-off.txt", true), (99, "topbar-island-code-off.txt", true),
    (100, "topbar-widget-weather.txt", false), (101, "topbar-widget-todo.txt", false), (102, "topbar-widget-day.txt", false), (103, "topbar-widget-countdown.txt", false), (104, "topbar-widget-ai.txt", false), (105, "topbar-widget-github.txt", false), (106, "topbar-widget-screentime.txt", false),
    (107, "topbar-widget-wallpaper.txt", false), (108, "topbar-widget-disk.txt", false), (109, "topbar-second-no-widgets.txt", true), (110, "topbar-alttab-pointer.txt", false), (111, "topbar-record-mic.txt", false), (113, "topbar-no-device-battery.txt", true), // inverted: file 1 = hide, the switch reads "show"
];

fn appdata_dir() -> Option<PathBuf> { std::env::var_os("APPDATA").map(PathBuf::from) }

fn read_opt_in(dir: &std::path::Path, name: &str) -> Option<u32> {
    std::fs::read_to_string(dir.join(name)).ok().and_then(|s| s.trim().parse().ok())
}

/// Smooth-default options in topbar (`smooth_default_opt` in its options.rs): no file means Smooth turns them on,
/// so "off" must be an explicit 0 file, never a deletion, or they switch themselves back on at the next start.
const SMOOTH_DEFAULT_FILES: [&str; 6] = ["topbar-island.txt", "topbar-island-rest.txt", "topbar-island-stats.txt", "topbar-widget-cpu.txt", "topbar-widget-memory.txt", "topbar-widget-network.txt"];

fn write_opt_in(dir: &std::path::Path, name: &str, v: u32) -> bool {
    let f = dir.join(name);
    if v == 0 && !SMOOTH_DEFAULT_FILES.contains(&name) { !f.exists() || std::fs::remove_file(f).is_ok() } else { winrust_common::style::write_atomic_bytes(&f, v.to_string().as_bytes()).is_ok() }
}

pub(super) fn read_opt(name: &str) -> u32 {
    appdata_dir().and_then(|d| read_opt_in(&d, name)).unwrap_or(0)
}

/// Smooth/Glow turn the Smooth-default options on while their file is absent (topbar's `opt_smooth`): switches show that effective state, else they read off while the pill shows and the first click only writes 1 (still on).
pub(super) fn smooth_style() -> bool { matches!(winrust_common::style::style(), winrust_common::style::Style::Smooth | winrust_common::style::Style::Glow) }
pub(super) fn smooth_on_in(dir: &std::path::Path, name: &str, smooth: bool) -> bool { match read_opt_in(dir, name) { Some(v) => v != 0, None => smooth && SMOOTH_DEFAULT_FILES.contains(&name) } }
pub(super) fn smooth_on(name: &str) -> bool { appdata_dir().is_some_and(|d| smooth_on_in(&d, name, smooth_style())) }
pub(super) fn smooth_value(name: &str) -> u32 { if smooth_on(name) { read_opt(name).max(1) } else { 0 } } // untouched in Smooth reads as on (1), never off

pub(super) fn write_opt(name: &str, v: u32, hint: usize) {
    let ok = appdata_dir().is_some_and(|d| write_opt_in(&d, name, v));
    if !ok { crate::note(t!("Не удалось сохранить настройку панели", "Could not save the taskbar setting", zh: "任务栏设置保存失败", tw: "工作列設定儲存失敗").into()); }
    reload_topbar(hint);
}

pub(crate) fn reload_topbar(hint: usize) {
    let hw = look::topbar_hwnd();
    if hw.is_null() {
        return;
    }
    unsafe {
        let msg = RegisterWindowMessageW(wide("WinRustReloadBarOpts").as_ptr());
        if msg != 0 {
            PostMessageW(hw, msg, hint, 0);
        }
    }
}

pub(super) fn resolve_island_rest(rest: Option<u32>, slim: Option<u32>, keep_open: Option<u32>) -> u32 {
    if let Some(v) = rest { return v; }
    if slim.is_some_and(|v| v != 0) { return 0; }
    if keep_open.is_some_and(|v| v != 0) { return 2; }
    0
}

pub(super) fn alerts_enabled(setting: u32, island: bool) -> bool {
    setting == 2 || (setting == 0 && island)
}

pub(super) fn island_rest() -> u32 {
    let Some(d) = appdata_dir() else { return 0 };
    let (rest, slim, keep) = (read_opt_in(&d, "topbar-island-rest.txt"), read_opt_in(&d, "topbar-island-slim.txt"), read_opt_in(&d, "topbar-island-keep-open.txt"));
    if smooth_style() && rest.is_none() && slim.is_none() && keep.is_none() { return 2; } // untouched in Smooth/Glow: rests as the clock pill (topbar's rest_mode)
    resolve_island_rest(rest, slim, keep).min(2)
}

pub(super) fn island_hud_on() -> bool {
    alerts_enabled(read_opt("topbar-island-quiet.txt"), smooth_on("topbar-island.txt"))
}

/// Binary 4-byte clock format shared with `topbar/src/settings/clock_format.rs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ClockFormat {
    pub(super) hour: u8,
    pub(super) date: u8,
    pub(super) seconds: bool,
    pub(super) weekday: bool,
    pub(super) inline: bool,
    pub(super) date_first: bool,
    pub(super) week: bool,
}

impl ClockFormat {
    pub(super) fn decode(raw: &[u8]) -> Self {
        match raw {
            [1, hour @ (0 | 12 | 24), date @ 0..=3, flags @ 0..=31] => Self {
                hour: *hour, date: *date, seconds: flags & 1 != 0, weekday: flags & 2 != 0,
                inline: flags & 4 != 0, date_first: flags & 8 != 0, week: flags & 16 != 0,
            },
            _ => Self::default(),
        }
    }
    pub(super) fn encode(self) -> [u8; 4] {
        let flags = self.seconds as u8 | (self.weekday as u8) << 1 | (self.inline as u8) << 2
            | (self.date_first as u8) << 3 | (self.week as u8) << 4;
        [1, self.hour, self.date, flags]
    }
}

pub(super) fn clock_format() -> ClockFormat {
    appdata_dir().and_then(|d| std::fs::read(d.join("bar-clock.txt")).ok()).map_or_else(ClockFormat::default, |b| ClockFormat::decode(&b))
}

pub(super) fn set_clock_format(f: ClockFormat) {
    let ok = appdata_dir().is_some_and(|d| std::fs::write(d.join("bar-clock.txt"), f.encode()).is_ok());
    if !ok { crate::note(t!("Не удалось сохранить формат часов", "Could not save the clock format", zh: "时钟格式保存失败", tw: "時鐘格式儲存失敗").into()); }
    reload_topbar(0);
}

pub(super) const HIDE_START_POWER_FILE: &str = "topbar-hide-start-power.txt";
pub(super) const START_POWER_FLAG_BASE: u8 = 90;

pub(super) fn start_power_shown_in(dir: &std::path::Path, power_id: u8) -> bool {
    let mask = read_opt_in(dir, HIDE_START_POWER_FILE).unwrap_or(0);
    power_id >= 32 || (mask & (1u32 << power_id)) == 0
}

pub(super) fn toggle_start_power_in(dir: &std::path::Path, power_id: u8) -> u32 {
    let mask = read_opt_in(dir, HIDE_START_POWER_FILE).unwrap_or(0);
    let next = if power_id < 32 { mask ^ (1u32 << power_id) } else { mask };
    write_opt_in(dir, HIDE_START_POWER_FILE, next);
    next
}

pub(super) fn flag_state(id: u8) -> Option<bool> {
    let on = match id {
        0 => smooth_on("topbar-island.txt"),
        1 => island_hud_on(),
        47 => read_opt("topbar-prtsc-region.txt") == 1,
        49 => read_opt("topbar-shot-no-clipboard.txt") == 0,
        50 => read_opt("topbar-shot-no-file.txt") == 0,
        53 => clock_format().seconds,
        54 => clock_format().weekday,
        55 => clock_format().week,
        56 => clock_format().date_first,
        57 => clock_format().inline,
        70..=77 => return enhancements::flag(id),
        60..=69 => return editors::extra_flag_state(id),
        START_POWER_FLAG_BASE..=96 => appdata_dir().is_none_or(|d| start_power_shown_in(&d, id - START_POWER_FLAG_BASE)),
        _ => {
            let &(_, file, inv) = FLAGS.iter().find(|f| f.0 == id as usize)?;
            if SMOOTH_DEFAULT_FILES.contains(&file) { smooth_on(file) } else if inv { read_opt(file) == 0 } else { read_opt(file) != 0 }
        }
    };
    Some(on)
}

pub(crate) fn toggle_flag(id: u8) {
    match id {
        tiler::FLAG => tiler::toggle(),
        0 => {
            // Preserve the legacy link when IslandQuiet has never been set explicitly.
            if read_opt("topbar-island-quiet.txt") == 0 {
                write_opt("topbar-island-quiet.txt", if island_hud_on() { 2 } else { 1 }, 0);
            }
            write_opt("topbar-island.txt", (!smooth_on("topbar-island.txt")) as u32, 0);
        }
        1 => write_opt("topbar-island-quiet.txt", if island_hud_on() { 1 } else { 2 }, 0),
        47 => write_opt("topbar-prtsc-region.txt", if read_opt("topbar-prtsc-region.txt") == 1 { 2 } else { 1 }, 0),
        49 => {
            let next = (read_opt("topbar-shot-no-clipboard.txt") == 0) as u32;
            write_opt("topbar-shot-no-clipboard.txt", next, 0);
            if next != 0 { write_opt("topbar-shot-no-file.txt", 0, 0); }
        }
        50 => {
            let next = (read_opt("topbar-shot-no-file.txt") == 0) as u32;
            write_opt("topbar-shot-no-file.txt", next, 0);
            if next != 0 { write_opt("topbar-shot-no-clipboard.txt", 0, 0); }
        }
        53..=57 => {
            let mut f = clock_format();
            match id {
                53 => f.seconds = !f.seconds,
                54 => f.weekday = !f.weekday,
                55 => f.week = !f.week,
                56 => f.date_first = !f.date_first,
                _ => f.inline = !f.inline,
            }
            set_clock_format(f);
        }
        70..=77 => enhancements::toggle(id),
        60..=69 => editors::extra_toggle_flag(id),
        START_POWER_FLAG_BASE..=96 => {
            if let Some(d) = appdata_dir() {
                toggle_start_power_in(&d, id - START_POWER_FLAG_BASE);
            }
            reload_topbar(0);
        }
        _ => {
            let Some(&(_, file, _)) = FLAGS.iter().find(|f| f.0 == id as usize) else { return };
            // flip the effective state: an untouched Smooth default is on, one click writes explicit 0
            let on = if SMOOTH_DEFAULT_FILES.contains(&file) { smooth_on(file) } else { read_opt(file) != 0 };
            write_opt(file, (!on) as u32, 0);
        }
    }
}

pub(super) fn flag_fn<const ID: u8>() -> Option<bool> { flag_state(ID) }

pub(crate) fn choice_value<const ID: u8>() -> String {
    let (mut list, cur) = choices(ID);
    cur.filter(|&i| i < list.len()).map(|i| list.swap_remove(i)).unwrap_or_default()
}

pub(crate) fn choices(id: u8) -> (Vec<String>, Option<usize>) {
    if matches!(id, 80..=84) { return enhancements::choices(id); }
    if matches!(id, hotcorner::FIRST..=hotcorner::LAST) { return hotcorner::choices(id); }
    sections::choices(id)
}

pub(crate) fn choose(id: u8, i: usize) {
    if matches!(id, 80..=84) { return enhancements::choose(id, i); }
    if matches!(id, hotcorner::FIRST..=hotcorner::LAST) { return hotcorner::choose(id, i); }
    sections::choose(id, i);
}

pub(crate) fn rows() -> Vec<Row> { sections::rows_for(cards::current_view()) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_legacy_rules_match_topbar() {
        assert_eq!(resolve_island_rest(Some(1), Some(1), Some(1)), 1);
        assert_eq!(resolve_island_rest(None, Some(1), Some(1)), 0);
        assert_eq!(resolve_island_rest(None, None, Some(1)), 2);
        assert_eq!(resolve_island_rest(None, None, None), 0);
        assert!(alerts_enabled(0, true));
        assert!(!alerts_enabled(0, false));
        assert!(!alerts_enabled(1, true));
        assert!(alerts_enabled(2, false));
    }

    #[test]
    fn clock_format_round_trips_and_rejects_bad_bytes() {
        let f = ClockFormat { hour: 24, date: 2, seconds: true, weekday: true, inline: false, date_first: true, week: true };
        assert_eq!(ClockFormat::decode(&f.encode()), f);
        assert_eq!(ClockFormat::decode(&[0, 12, 1, 0]), ClockFormat::default());
        assert_eq!(ClockFormat::decode(&[1, 99, 1, 0]), ClockFormat::default());
    }

    #[test]
    fn opt_file_zero_deletes_except_smooth_defaults() {
        let dir = std::env::temp_dir().join(format!("wr_opt_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_opt_in(&dir, "topbar-no-search.txt", 1);
        assert_eq!(read_opt_in(&dir, "topbar-no-search.txt"), Some(1));
        write_opt_in(&dir, "topbar-no-search.txt", 0);
        assert_eq!(read_opt_in(&dir, "topbar-no-search.txt"), None);
        // Smooth defaults keep an explicit 0: a missing file would read as untouched and Smooth would re-enable them.
        for name in SMOOTH_DEFAULT_FILES {
            write_opt_in(&dir, name, 1);
            write_opt_in(&dir, name, 0);
            assert_eq!(read_opt_in(&dir, name), Some(0), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn smooth_defaults_show_on_and_one_click_turns_them_off() {
        let dir = std::env::temp_dir().join(format!("wr_smooth_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in SMOOTH_DEFAULT_FILES {
            assert!(smooth_on_in(&dir, name, true), "{name} untouched in Smooth is on");
            assert!(!smooth_on_in(&dir, name, false), "{name} untouched elsewhere is off");
            write_opt_in(&dir, name, 0); // one click off: explicit 0, stays off
            assert!(!smooth_on_in(&dir, name, true), "{name}");
            write_opt_in(&dir, name, 1);
            assert!(smooth_on_in(&dir, name, true), "{name}");
        }
        assert!(!smooth_on_in(&dir, "topbar-widget-gpu.txt", true)); // not a Smooth default
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn topbar_grid_fits_all_cards() {
        assert_eq!(cards::grid_cols(360), 1);
        assert_eq!(cards::grid_cols(460), 2);
        assert_eq!(cards::grid_cols(680), 2);
        assert_eq!(cards::grid_cols(860), 2);
        assert_eq!(card_count(), 9);
    }

    #[test]
    fn start_power_bitmask_persists_and_toggles_cleanly() {
        let dir = std::env::temp_dir().join(format!("wr_start_power_opt_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Absent file means every Start power/session button is shown.
        for id in 0..=6u8 {
            assert!(start_power_shown_in(&dir, id));
        }
        // Hide Lock (0), Sign out (5), and Sleep (1).
        assert_eq!(toggle_start_power_in(&dir, 0), 1 << 0);
        assert_eq!(toggle_start_power_in(&dir, 5), (1 << 0) | (1 << 5));
        assert_eq!(toggle_start_power_in(&dir, 1), (1 << 0) | (1 << 5) | (1 << 1));
        assert!(!start_power_shown_in(&dir, 0));
        assert!(!start_power_shown_in(&dir, 5));
        assert!(!start_power_shown_in(&dir, 1));
        assert!(start_power_shown_in(&dir, 2));
        assert!(start_power_shown_in(&dir, 3));
        assert_eq!(read_opt_in(&dir, HIDE_START_POWER_FILE), Some((1 << 0) | (1 << 5) | (1 << 1)));
        // Toggling them back on restores mask 0 and removes the file.
        assert_eq!(toggle_start_power_in(&dir, 5), (1 << 0) | (1 << 1));
        assert!(start_power_shown_in(&dir, 5));
        assert_eq!(toggle_start_power_in(&dir, 0), 1 << 1);
        assert_eq!(toggle_start_power_in(&dir, 1), 0);
        assert_eq!(read_opt_in(&dir, HIDE_START_POWER_FILE), None);
        assert!(!dir.join(HIDE_START_POWER_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
