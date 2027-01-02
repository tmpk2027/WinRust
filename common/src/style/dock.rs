//! Bar mode: Dock, islands, or taskbar — one choice over the existing styles, never a second
//! source of truth. The style on disk decides the mode (`bar_mode` reads it back), so picking a
//! style in the gallery and picking a mode here can never disagree. `bar-mode.txt` only remembers
//! the last style used in each mode, so switching back restores e.g. Smooth instead of Glow.
//! Ideas (not code) from Seelen UI (AGPL-3.0), MyDockFinder / Winstep Nexus / RocketDock /
//! ObjectDock (proprietary): a dock on the bottom/left/right edge, auto-hide, hover
//! magnification, a separator between pinned and running apps, Start and Recycle Bin entries.
use super::{CachedU8, Side, Style, bar_style, read_file, side, try_set_side, try_set_style, write_file};
use std::io;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BarMode {
    Taskbar,
    Island,
    Dock,
}

pub const BAR_MODES: [BarMode; 3] = [BarMode::Taskbar, BarMode::Island, BarMode::Dock];
/// The edges a Dock may sit on: the bottom shelf, or a vertical dock on the left/right.
pub const DOCK_SIDES: [Side; 3] = [Side::Bottom, Side::Left, Side::Right];

impl BarMode {
    pub fn title(self) -> &'static str {
        match self {
            BarMode::Taskbar => crate::t!("Панель задач", "Taskbar", ja: "タスクバー", pt: "Barra de tarefas", zh: "任务栏", es: "Barra de tareas", tw: "工作列", uk: "Панель завдань", fr: "Barre des tâches", de: "Taskleiste", tr: "Görev çubuğu", ko: "작업 표시줄"),
            BarMode::Island => crate::t!("Острова", "Islands", ja: "島", pt: "Ilhas", zh: "岛", es: "Islas", tw: "島", uk: "Острови", fr: "Îlots", de: "Inseln", tr: "Adalar", ko: "섬"),
            BarMode::Dock => "Dock",
        }
    }
    fn key(self) -> &'static str {
        match self {
            BarMode::Taskbar => "taskbar",
            BarMode::Island => "island",
            BarMode::Dock => "dock",
        }
    }
    /// The style a mode starts in when it was never used.
    pub fn canonical(self) -> Style {
        match self {
            BarMode::Taskbar => Style::Win11Dark,
            BarMode::Island => Style::Glow,
            BarMode::Dock => Style::Mac,
        }
    }
}

/// Which mode a style belongs to: the macOS shelf and the floating pill are the Dock, the
/// Smooth family is islands, everything else is a taskbar.
pub fn mode_of(style: Style) -> BarMode {
    match style {
        Style::Mac | Style::Dock => BarMode::Dock,
        Style::Smooth | Style::Glow => BarMode::Island,
        _ => BarMode::Taskbar,
    }
}

/// The mode in effect now, read back from the style itself.
pub fn bar_mode() -> BarMode {
    mode_of(bar_style())
}

/// The edge a mode may use: a Dock has no top edge (that strip is a taskbar), so it falls
/// back to the bottom instead of silently turning into one.
pub fn dock_side_of(mode: BarMode, side: Side) -> Side {
    if mode == BarMode::Dock && side == Side::Top { Side::Bottom } else { side }
}

/// The remembered style per mode, from `bar-mode.txt` (`dock=oxid` lines). A remembered
/// style that belongs to another mode (a hand edit) is dropped, never applied.
pub fn parse_mode_styles(text: &str) -> [Option<Style>; 3] {
    let mut out = [None; 3];
    for line in text.lines() {
        let Some((key, name)) = line.trim().split_once('=') else { continue };
        let Some(mode) = BAR_MODES.into_iter().find(|m| m.key() == key.trim()) else { continue };
        let style = Style::parse(name);
        if mode_of(style) == mode && style.name().eq_ignore_ascii_case(name.trim()) {
            out[mode as usize] = Some(style);
        }
    }
    out
}

pub fn mode_styles_text(styles: [Option<Style>; 3]) -> String {
    BAR_MODES.into_iter().filter_map(|m| styles[m as usize].map(|s| format!("{}={}\n", m.key(), s.name()))).collect()
}

/// The style switching to `mode` lands on: the current one when already there, else the
/// remembered one for that mode, else its canonical style.
pub fn style_for_mode(mode: BarMode, current: Style, remembered: [Option<Style>; 3]) -> Style {
    if mode_of(current) == mode {
        current
    } else {
        remembered[mode as usize].filter(|&s| mode_of(s) == mode).unwrap_or_else(|| mode.canonical())
    }
}

/// Switches the bar to `mode` at once: remembers the style being left, restores the target
/// mode's style, keeps a Dock off the top edge, and broadcasts like any style change, so
/// every WinRust window repaints in the new mode without a restart.
pub fn try_set_bar_mode(mode: BarMode) -> io::Result<()> {
    let current = bar_style();
    let mut remembered = parse_mode_styles(&read_file("bar-mode.txt").unwrap_or_default());
    remembered[mode_of(current) as usize] = Some(current);
    let target = style_for_mode(mode, current, remembered);
    remembered[mode as usize] = Some(target);
    write_file("bar-mode.txt", &mode_styles_text(remembered))?;
    let edge = dock_side_of(mode, side());
    if edge != side() {
        try_set_side(edge)?;
    }
    try_set_style(target)
}

pub fn set_bar_mode(mode: BarMode) {
    let _ = try_set_bar_mode(mode);
}

static MAGNIFY: CachedU8 = CachedU8::new("dock-magnify.txt", 1);

/// Hover magnification of Dock icons (1.5x under the pointer, neighbours less), on unless
/// switched off. Re-read once a second.
pub fn dock_magnify_on() -> bool {
    MAGNIFY.get(|s| s.map_or(1, |s| u8::from(s.trim() != "0"))) != 0
}

pub fn try_set_dock_magnify(on: bool) -> io::Result<()> {
    MAGNIFY.set(on as u8, &(on as u8).to_string())
}

/// Icon scale from the hover animation of this icon and its neighbours (0..1 each): 1.5x
/// under the pointer, less beside it, never past 1.5x; 1.0 when magnification is off.
/// The layout never moves, so hit-testing stays put and no extra process or timer runs.
pub fn dock_magnify(own: f32, near: f32, far: f32, on: bool) -> f32 {
    if !on {
        return 1.0;
    }
    1.0 + 0.5 * (own.clamp(0.0, 1.0) + 0.55 * near.clamp(0.0, 1.0) + 0.22 * far.clamp(0.0, 1.0)).min(1.0)
}

/// Where the separator between pinned apps and running-only apps stands: the index of the
/// first running-only button, only when pinned buttons come first as one group and no
/// pinned button stands after it (a drag-reordered row gets no separator rather than a
/// lying one). `pinned` excludes the Start button.
pub fn pinned_separator(pinned: &[bool]) -> Option<usize> {
    let first_loose = pinned.iter().position(|&p| !p)?;
    (first_loose > 0 && !pinned[first_loose..].contains(&true)).then_some(first_loose)
}

pub(super) fn invalidate() {
    MAGNIFY.invalidate();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_belongs_to_one_mode() {
        assert_eq!(mode_of(Style::Mac), BarMode::Dock);
        assert_eq!(mode_of(Style::Dock), BarMode::Dock);
        assert_eq!(mode_of(Style::Glow), BarMode::Island);
        assert_eq!(mode_of(Style::Smooth), BarMode::Island);
        for s in [Style::Normal, Style::Win11Dark, Style::Lagoon, Style::Tiling, Style::Road] {
            assert_eq!(mode_of(s), BarMode::Taskbar, "{s:?}");
        }
        for m in BAR_MODES {
            assert_eq!(mode_of(m.canonical()), m);
        }
    }

    #[test]
    fn switching_restores_the_modes_own_style() {
        let remembered = parse_mode_styles("dock=dock\nisland=smooth\ntaskbar=normal\n");
        assert_eq!(style_for_mode(BarMode::Dock, Style::Glow, remembered), Style::Dock);
        assert_eq!(style_for_mode(BarMode::Island, Style::Mac, remembered), Style::Smooth);
        assert_eq!(style_for_mode(BarMode::Taskbar, Style::Mac, remembered), Style::Normal);
        // already there: the current style stays, remembered or not
        assert_eq!(style_for_mode(BarMode::Island, Style::Smooth, [None; 3]), Style::Smooth);
        // never used: the canonical style
        assert_eq!(style_for_mode(BarMode::Dock, Style::Glow, [None; 3]), Style::Mac);
        assert_eq!(style_for_mode(BarMode::Taskbar, Style::Glow, [None; 3]), Style::Win11Dark);
    }

    #[test]
    fn remembered_styles_round_trip_and_junk_is_dropped() {
        let styles = [Some(Style::Normal), Some(Style::Smooth), Some(Style::Mac)];
        assert_eq!(parse_mode_styles(&mode_styles_text(styles)), styles);
        // a style of another mode, an unknown name and junk lines remember nothing
        assert_eq!(parse_mode_styles("dock=glow\nisland=neon\njunk\ntaskbar=\n"), [None; 3]);
        assert_eq!(parse_mode_styles(""), [None; 3]);
    }

    #[test]
    fn a_dock_never_sits_on_the_top_edge() {
        assert_eq!(dock_side_of(BarMode::Dock, Side::Top), Side::Bottom);
        for s in DOCK_SIDES {
            assert_eq!(dock_side_of(BarMode::Dock, s), s);
        }
        assert_eq!(dock_side_of(BarMode::Taskbar, Side::Top), Side::Top);
        assert_eq!(dock_side_of(BarMode::Island, Side::Top), Side::Top);
    }

    #[test]
    fn magnification_fades_with_distance_and_can_be_off() {
        assert_eq!(dock_magnify(0.0, 0.0, 0.0, true), 1.0);
        assert!((dock_magnify(1.0, 0.0, 0.0, true) - 1.5).abs() < 0.001);
        assert!(dock_magnify(0.0, 1.0, 0.0, true) > dock_magnify(0.0, 0.0, 1.0, true));
        assert_eq!(dock_magnify(2.0, 2.0, 2.0, true), dock_magnify(1.0, 0.0, 0.0, true), "clamped, never past 1.5x");
        assert_eq!(dock_magnify(1.0, 1.0, 1.0, false), 1.0);
    }

    #[test]
    fn the_separator_needs_two_contiguous_groups() {
        assert_eq!(pinned_separator(&[true, true, false, false]), Some(2));
        assert_eq!(pinned_separator(&[true, false]), Some(1));
        assert_eq!(pinned_separator(&[true, true]), None, "nothing running-only");
        assert_eq!(pinned_separator(&[false, false]), None, "nothing pinned");
        assert_eq!(pinned_separator(&[true, false, true]), None, "dragged apart: no lying separator");
        assert_eq!(pinned_separator(&[]), None);
    }
}
