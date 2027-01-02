//! Desktop widgets (DeskBox-style, own code): clock/calendar, system monitor,
//! weather, to-dos, sticky note and countdown as glass boxes on the desktop,
//! beside the smart-group boxes and shown whether grouping is on or off.
//! One of each kind. Placement lives in `desktop-groups.txt` as
//! `widget\tkind|col|row|cols|rows|collapsed`; old versions ignore the line.
//! Data and refresh live in `widget_data` / `widget_weather`; layout, drag and
//! resize in `desk::widget_host`; painting in `desk_alpha::widgets_draw`.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind { Clock, System, Weather, Todo, Note, Countdown }

pub(crate) const ALL: [Kind; 6] = [Kind::Clock, Kind::System, Kind::Weather, Kind::Todo, Kind::Note, Kind::Countdown];
/// Menu ids 920..=925 toggle one kind each, 926 folds/unfolds all of them.
pub(crate) const MENU_FIRST: i32 = 920;

impl Kind {
    pub(crate) fn key(self) -> &'static str {
        match self { Kind::Clock => "clock", Kind::System => "system", Kind::Weather => "weather",
            Kind::Todo => "todo", Kind::Note => "note", Kind::Countdown => "countdown" }
    }
    fn from_key(s: &str) -> Option<Kind> { ALL.iter().copied().find(|k| k.key() == s.trim()) }
    pub(crate) fn title(self) -> &'static str {
        match self {
            Kind::Clock => t!("Часы и календарь", "Clock & calendar", zh: "时钟日历", tw: "時鐘日曆"),
            Kind::System => t!("Монитор системы", "System monitor", zh: "系统监控", tw: "系統監控"),
            Kind::Weather => t!("Погода", "Weather", zh: "天气", tw: "天氣"),
            Kind::Todo => t!("Задачи", "To-dos", zh: "待办", tw: "待辦"),
            Kind::Note => t!("Заметка", "Sticky note", zh: "便签", tw: "便籤"),
            Kind::Countdown => t!("Обратный отсчёт", "Countdown", zh: "倒计时", tw: "倒數計時"),
        }
    }
    fn glyph(self) -> &'static str {
        match self { Kind::Clock => "\u{E823}", Kind::System => "\u{E9D9}", Kind::Weather => "\u{E706}",
            Kind::Todo => "\u{E73A}", Kind::Note => "\u{E70F}", Kind::Countdown => "\u{E787}" }
    }
    /// Default footprint in grid cells when first added.
    fn default_size(self) -> (i32, i32) {
        match self { Kind::Todo | Kind::Note => (3, 3), _ => (3, 2) }
    }
    /// The topbar data file this widget reads (double-click opens it), if any.
    /// Same files the topbar pills use, in `%APPDATA%` itself, read-only here.
    pub(crate) fn data_file(self) -> Option<PathBuf> {
        let name = match self {
            Kind::Weather => "topbar-weather.txt",
            Kind::Todo => "topbar-todo.txt",
            Kind::Note => "topbar-note.txt",
            Kind::Countdown => "topbar-countdown.txt",
            Kind::Clock | Kind::System => return None,
        };
        Some(PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(name))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WidgetDef {
    pub kind: Kind,
    pub col: i32,
    pub row: i32,
    pub cols: i32,
    pub rows: i32,
    pub collapsed: bool,
}

impl WidgetDef {
    /// Rows actually painted: a folded widget is its title row only.
    pub(crate) fn shown_rows(self) -> i32 { if self.collapsed { 1 } else { self.rows } }
}

/// `kind|col|row|cols|rows|collapsed`, sizes clamped to 2..=6 cells. Pure.
pub(crate) fn parse_line(v: &str) -> Option<WidgetDef> {
    let f: Vec<&str> = v.split('|').collect();
    if f.len() < 6 { return None; }
    let num = |i: usize| f[i].trim().parse::<i32>().ok();
    Some(WidgetDef {
        kind: Kind::from_key(f[0])?,
        col: num(1)?.max(0),
        row: num(2)?.max(0),
        cols: num(3)?.clamp(2, 6),
        rows: num(4)?.clamp(2, 6),
        collapsed: f[5].trim() == "1",
    })
}

pub(crate) fn format_line(w: &WidgetDef) -> String {
    format!("widget\t{}|{}|{}|{}|{}|{}\n", w.kind.key(), w.col, w.row, w.cols, w.rows, u8::from(w.collapsed))
}

/// A def kept wholly on the grid: size first, then position. Pure.
pub(crate) fn clamp_def(w: WidgetDef, grid_cols: i32, grid_rows: i32) -> WidgetDef {
    let cols = w.cols.clamp(2, 6).min(grid_cols.max(1));
    let rows = w.rows.clamp(2, 6).min(grid_rows.max(1));
    let shown = if w.collapsed { 1 } else { rows };
    let (col, row) = super::partition::clamp_in_bounds(w.col, w.row, cols, shown, (0, 0, grid_cols.max(1) - 1, grid_rows.max(1) - 1));
    WidgetDef { col, row, cols, rows, ..w }
}

/// First free spot (scanning rows, then columns) that overlaps no other widget. Pure.
fn default_def(kind: Kind, existing: &[WidgetDef]) -> WidgetDef {
    let (cols, rows) = kind.default_size();
    for row in 0..8 {
        for col in 0..12 {
            let hit = existing.iter().any(|w| col < w.col + w.cols && w.col < col + cols
                && row < w.row + w.shown_rows() && w.row < row + rows);
            if !hit { return WidgetDef { kind, col, row, cols, rows, collapsed: false }; }
        }
    }
    WidgetDef { kind, col: 0, row: 0, cols, rows, collapsed: false }
}

/// Add the kind if absent, remove it if present (single instance). Pure.
pub(crate) fn toggle(defs: &mut Vec<WidgetDef>, kind: Kind) {
    if let Some(i) = defs.iter().position(|w| w.kind == kind) { defs.remove(i); }
    else { let d = default_def(kind, defs); defs.push(d); }
}

/// Desktop right-click "View" rows: one checked row per kind (checked = on the
/// desktop; picking it adds or removes the widget), plus fold/unfold all.
pub(crate) unsafe fn menu_append(view: HMENU) {
    let cfg = super::groups::load_cfg();
    let sub = unsafe { CreatePopupMenu() };
    for (i, kind) in ALL.iter().enumerate() {
        let on = cfg.widgets.iter().any(|w| w.kind == *kind);
        unsafe { crate::menu::item(sub, (MENU_FIRST as usize) + i, kind.glyph(), kind.title(), on); }
    }
    if !cfg.widgets.is_empty() {
        unsafe { crate::menu::sep(sub); }
        let all_folded = cfg.widgets.iter().all(|w| w.collapsed);
        let label = if all_folded {
            t!("Развернуть все виджеты", "Expand all widgets", zh: "全部展开组件", tw: "全部展開元件")
        } else {
            t!("Свернуть все виджеты", "Collapse all widgets", zh: "全部折叠组件", tw: "全部摺疊元件")
        };
        unsafe { crate::menu::item(sub, (MENU_FIRST as usize) + 6, "\u{E70D}", label, false); }
    }
    unsafe { crate::menu::submenu(view, "\u{E8B7}", t!("Виджеты рабочего стола", "Desktop widgets", zh: "桌面组件", tw: "桌面元件"), sub); }
}

pub(crate) fn menu_pick(id: i32) {
    let mut cfg = super::groups::load_cfg();
    match id {
        MENU_FIRST..=925 => toggle(&mut cfg.widgets, ALL[(id - MENU_FIRST) as usize]),
        926 => {
            let fold = !cfg.widgets.iter().all(|w| w.collapsed);
            for w in &mut cfg.widgets { w.collapsed = fold; }
        }
        _ => return,
    }
    super::groups::save_cfg(&cfg);
    let list = ST.with_borrow(|st| st.list);
    desk::layout_widgets(list);
    unsafe { desk_alpha::request_render(list) };
}

/// Double-click on a file-backed widget opens its data file for editing
/// (created with the same hint the topbar writes, when missing).
pub(crate) fn open_data_file(kind: Kind) {
    let Some(path) = kind.data_file() else { return };
    if !path.exists() {
        let hint = match kind {
            Kind::Weather => "# One city name (or lat,lon) on its own line, e.g.:\n# Shanghai\n",
            Kind::Todo => "# One task per line. Done: [x] task / ✓ task\n",
            Kind::Countdown => "# One date per line: YYYY-MM-DD name, or *-MM-DD name for every year.\n# 2027-01-01 New Year\n# *-01-01 New Year\n",
            _ => "",
        };
        let _ = fs::write(&path, hint);
    }
    let _ = std::process::Command::new(winrust_common::launch::system_program("notepad.exe")).arg(&path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_line_round_trips_and_clamps() {
        let w = WidgetDef { kind: Kind::Todo, col: 4, row: 2, cols: 3, rows: 3, collapsed: true };
        assert_eq!(parse_line("todo|4|2|3|3|1"), Some(w));
        assert_eq!(format_line(&w), "widget\ttodo|4|2|3|3|1\n");
        // oversized / negative values are clamped, unknown kinds and junk refused
        assert_eq!(parse_line("clock|-3|0|99|1|0").map(|w| (w.col, w.cols, w.rows)), Some((0, 6, 2)));
        assert_eq!(parse_line("nope|0|0|3|2|0"), None);
        assert_eq!(parse_line("clock|0|0"), None);
        assert_eq!(parse_line("clock|a|0|3|2|0"), None);
    }

    #[test]
    fn toggle_keeps_a_single_instance() {
        let mut defs = Vec::new();
        toggle(&mut defs, Kind::Clock);
        toggle(&mut defs, Kind::Weather);
        assert_eq!(defs.len(), 2);
        assert_ne!((defs[0].col, defs[0].row), (defs[1].col, defs[1].row), "defaults do not stack");
        toggle(&mut defs, Kind::Clock);
        assert_eq!(defs.iter().map(|w| w.kind).collect::<Vec<_>>(), vec![Kind::Weather]);
        toggle(&mut defs, Kind::Weather);
        assert!(defs.is_empty());
    }

    #[test]
    fn clamp_keeps_the_widget_on_the_grid() {
        let w = WidgetDef { kind: Kind::Note, col: 99, row: 99, cols: 3, rows: 3, collapsed: false };
        assert_eq!(clamp_def(w, 16, 9), WidgetDef { col: 13, row: 6, ..w });
        // folded: only the title row must fit, the stored height survives
        let f = WidgetDef { collapsed: true, ..w };
        assert_eq!(clamp_def(f, 16, 9), WidgetDef { col: 13, row: 8, ..f });
        // a grid smaller than the widget shrinks the widget, never panics
        assert_eq!(clamp_def(w, 2, 2).cols, 2);
    }
}
