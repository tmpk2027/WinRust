//! Secondary bar layout, tray icon selection, and hit testing.
use super::*;
use super::monitors::invalidate;
/// (left of first button, button width) for `n` buttons on a bar `w` wide, right `side` px for tray+clock: centred, pushed left only into the group.
#[cfg(test)]
pub(super) fn row(w: i32, n: i32, gap: i32, min: i32, max: i32, side: i32, left: bool) -> (i32, i32) { row_edge(w, n, gap, min, max, side, left, gap) }
/// `row` with the bar-edge air (`edge`, wider than the button gap) kept clear at both ends.
pub(super) fn row_edge(w: i32, n: i32, gap: i32, min: i32, max: i32, side: i32, left: bool, edge: i32) -> (i32, i32) {
    let (n, room) = (n.max(1), (w - side - 2 * edge).max(1));
    let bw = ((room + gap) / n - gap).clamp(min, max); let used = n * (bw + gap) - gap;
    (if left { edge } else { ((w - used) / 2).min(w - side - edge - used).max(edge) }, bw)
}
/// The right group: widgets, tray (chevron only while folding, then `icons` cells), the network icon
/// (the primary bar's, same click/menu) and clock, each hidden by its setting. Plain numbers in this
/// bar's pixels, so slots, hit test, paint and icon rects agree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Side {
    pub(super) tray: bool,
    pub(super) clock: bool,
    pub(super) icons: usize, // the tray icons shown: 0 with the tray hidden
    pub(super) clock_w: i32, // 0 with the clock hidden: the tray then meets the bar's right edge
    pub(super) cell: i32,
    pub(super) chev: bool, // the fold/choose cell before the icons: gone while every icon shows (the default)
    pub(super) widgets_w: i32, // 0 without widgets
    pub(super) net_w: i32, // the network icon's cell between tray and clock: 0 when the icon is hidden (Opt::NoNet)
    pub(super) gap: i32, // air between the groups (Smooth capsules: as on the primary bar, so end icons clear the rim)
    pub(super) tail: i32, // empty inset after the clock's painted capsule, inside clock_w (the bar-edge air)
    pub(super) shift: i32, // island alignment: the whole right group moved by this much (0 = spread, at the end)
}
impl Side {
    pub(super) fn new(tray: bool, clock: bool, icons: usize, clock_w: i32, cell: i32) -> Side {
        Side { tray, clock, icons: if tray { icons } else { 0 }, clock_w: if clock { clock_w.max(0) } else { 0 }, cell: cell.max(1), chev: true, widgets_w: 0, net_w: 0, gap: 0, tail: 0, shift: 0 }
    }
    pub(super) fn with_chev(self, chev: bool) -> Side { Side { chev, ..self } } pub(super) fn with_widgets(self, widgets_w: i32) -> Side { Side { widgets_w: widgets_w.max(0), ..self } }
    pub(super) fn with_gap(self, gap: i32) -> Side { Side { gap: gap.max(0), ..self } } pub(super) fn with_tail(self, tail: i32) -> Side { Side { tail: if self.clock { tail.clamp(0, self.clock_w) } else { 0 }, ..self } }
    pub(super) fn with_shift(self, shift: i32) -> Side { Side { shift, ..self } } pub(super) fn with_net(self, net_w: i32) -> Side { Side { net_w: net_w.max(0), ..self } }
    fn tray_cells(&self) -> i32 { if self.tray { self.icons as i32 + i32::from(self.chev) } else { 0 } }
    /// Groups actually standing there: widgets, a tray with a cell to show, the network icon, the clock.
    fn groups(&self) -> i32 { i32::from(self.widgets_w > 0) + i32::from(self.tray_cells() > 0) + i32::from(self.net_w > 0) + i32::from(self.clock && self.clock_w > 0) }
    /// The room the row of buttons leaves free on the right, gaps included, 0 with all hidden.
    pub(super) fn width(&self) -> i32 { self.widgets_w + self.clock_w + self.net_w + self.tray_cells() * self.cell + self.gap * (self.groups() - 1).max(0) }
    /// Left edge of the network icon's cell: a gap short of the clock, the bar's edge without one.
    pub(super) fn net_x(&self, width: i32) -> i32 { width + self.shift - self.clock_w - self.net_w - if self.clock && self.clock_w > 0 && self.net_w > 0 { self.gap } else { 0 } }
    /// Where the tray's last cell ends: a gap short of the network icon/clock, the edge with neither.
    pub(super) fn tray_end(&self, width: i32) -> i32 {
        if self.net_w > 0 { return self.net_x(width) - if self.tray_cells() > 0 { self.gap } else { 0 }; }
        width + self.shift - self.clock_w - if self.clock && self.clock_w > 0 && self.tray_cells() > 0 { self.gap } else { 0 }
    }
    /// Left edge of tray cell `k` (the chevron is the leftmost, k = 0) on a bar `width` wide.
    pub(super) fn tray_x(&self, width: i32, k: usize) -> i32 { self.tray_end(width) - (self.tray_cells() - k as i32) * self.cell }
    pub(super) fn widgets_x(&self, width: i32) -> i32 { width + self.shift - self.width() } // left edge of the widgets
    /// CLOCK, WIFI_I, CHEV or TAPP + the icon's place at `x`, a widget pill's own id on the widgets, NONE right of the last cell; None left of the group.
    pub(super) fn hit(&self, width: i32, x: i32) -> Option<i32> {
        if self.clock && x >= width + self.shift - self.clock_w && x < width + self.shift { return Some(CLOCK); }
        if self.net_w > 0 && x >= self.net_x(width) && x < self.net_x(width) + self.net_w { return Some(crate::WIFI_I); }
        if !self.tray || x < self.tray_x(width, 0) {
            // each pill does here what it does on the primary bar; the gap after them is nobody's pill
            let wx = self.widgets_x(width);
            return (self.widgets_w > 0 && x >= wx && x < wx + self.widgets_w).then(|| crate::widgets::pill_at(x - wx).unwrap_or(crate::WIDGET));
        }
        if x >= self.tray_end(width) { return Some(NONE); } // the gap before the network icon/clock is not an icon
        Some(match ((x - self.tray_x(width, 0)) / self.cell) as usize {
            0 if self.chev => CHEV,
            k if k - usize::from(self.chev) < self.icons => TAPP + (k - usize::from(self.chev)) as i32,
            _ => NONE,
        })
    }
}
/// A button is about 1.5x the icon wide with a hair of air between buttons, so the row stays compact while icons are large.
pub(super) const BTN_W: i32 = 36; const BTN_GAP: i32 = 2; // button width / gap, logical px
/// Clock cell plus the bar-edge outer inset the paint rectangle leaves (the Side's tail).
pub(super) fn clock_w() -> i32 { super::clock_width::clock_cell() + sc(crate::BAR_EDGE) }
pub(super) const CHEV: i32 = -20; // chooses the tray icons of this monitor
const TRAY_W: i32 = 36; // same cell as the main bar TRAY_SLOT // one tray cell, logical px
/// topbar-tray-monitors.txt: one "left,top<TAB>icon key" line per icon kept on a monitor.
pub(super) fn kept(file: &str, monitor: [i32; 4]) -> Vec<String> {
    let id = format!("{},{}\t", monitor[0], monitor[1]);
    file.lines().filter_map(|l| l.strip_prefix(&id)).map(str::to_string).collect()
}
pub(super) fn flipped(file: &str, monitor: [i32; 4], key: &str) -> String {
    let line = format!("{},{}\t{key}", monitor[0], monitor[1]);
    let mut v: Vec<&str> = file.lines().filter(|l| *l != line).collect();
    if v.len() == file.lines().count() { v.push(&line); }
    v.join("\n")
}
fn tray_file() -> PathBuf { appdata_file("topbar-tray-monitors.txt") }
thread_local! {
    pub(super) static KEPT: RefCell<Option<String>> = const { RefCell::new(None) }; // the file, read once: paint asks all the time
}
fn kept_file() -> String {
    KEPT.with_borrow_mut(|k| k.get_or_insert_with(|| std::fs::read_to_string(tray_file()).unwrap_or_default()).clone())
}
pub(super) fn monitor_of(hwnd: HWND) -> [i32; 4] { bars().into_iter().find(|b| b.0 == hwnd).map_or([0; 4], |b| b.1) }
/// Indices into TAPPS of the running icons this bar shows.
pub(super) fn icons(hwnd: HWND) -> Vec<usize> {
    // the default, as on the primary bar: every icon shows, none folds behind a chevron
    if i18n::style::tray_all() { return TAPPS.with_borrow(|t| (0..t.len()).filter(|&i| !t[i].hidden).collect()); }
    let keys = kept(&kept_file(), monitor_of(hwnd));
    let dupes = crate::tray::tray_dupes(); // one icon per app here too: no tray twin of a taskbar button
    TAPPS.with_borrow(|t| (0..t.len()).filter(|&i| !t[i].hidden && keys.contains(&t[i].key) && !dupes.contains(&t[i])).collect())
}
/// This bar's end group at the scale in effect, and the TAPPS indices of the tray icons it shows (none with the tray hidden).
pub(super) fn right(hwnd: HWND) -> (Side, Vec<usize>) {
    let tray = crate::opt(crate::Opt::SecondNoTray) == 0;
    let shown = if tray { icons(hwnd) } else { Vec::new() };
    let clock = crate::opt(crate::Opt::SecondNoClock) == 0;
    let clock_len = if !clock { 0 } else if vert() { vertical::clock_h() } else { clock_w() };
    let widgets = if crate::opt(crate::Opt::SecondNoWidgets) == 0 { crate::widgets::width() } else { 0 };
    // Smooth: the primary bar's group air between capsules, so the tray's end icon and the clock clear their rims
    let gap = if crate::smooth_style() { sc(18) } else { 0 };
    let tail = if vert() { sc(6) } else { sc(crate::BAR_EDGE) }; // the clock capsule's empty outer inset (draw.rs / vertical.rs)
    (Side::new(tray, clock, shown.len(), clock_len, sc(TRAY_W)).with_chev(!i18n::style::tray_all()).with_widgets(widgets).with_net(sc(net_slot())).with_gap(gap).with_tail(tail), shown)
}
/// Tray icon `slot` of `side`, `size` px square, on a bar whose client area is `client`.
pub(super) fn tray_icon_bounds(client: RECT, side: &Side, slot: usize, size: i32) -> RECT {
    let (left, top) = (side.tray_x(client.right, slot + usize::from(side.chev)) + (side.cell - size) / 2, client.bottom / 2 - size / 2);
    RECT { left, top, right: left + size, bottom: top + size }
}
pub(crate) unsafe fn tray_icon_rects(index: usize) -> Vec<(HWND, RECT)> {
    bars().into_iter().filter_map(|(window, _)| {
        if IsWindowVisible(window) == 0 { return None; }
        if crate::mac_dock() { return dock::tray_rect(window, index).map(|r| (window, r)); }
        at_monitor(window, || {
            let shown = icons(window); // a hidden tray shows no icon: no rectangle to light up or click
            let slot = shown.iter().position(|&i| i == index)?;
            let mut client = RECT::default();
            if GetClientRect(window, &mut client) == 0 { return None; }
            let list = crate::second::layout::shown(window);
            let (side, _) = aligned(if vert() { client.bottom } else { client.right }, &list, right(window).0);
            let size = sc(crate::tray::tray_px());
            Some((window, if vert() { vertical::tray_icon_bounds(client, &side, slot, size) } else { tray_icon_bounds(client, &side, slot, size) }))
        })
    }).collect()
}
pub(super) unsafe fn choose(hwnd: HWND) {
    let monitor = monitor_of(hwnd);
    let keys = kept(&kept_file(), monitor);
    let all: Vec<(String, String)> = TAPPS.with_borrow(|t| t.iter().filter(|x| !x.hidden).map(|x| (x.key.clone(), x.tip.lines().next().unwrap_or("").trim().to_string())).collect());
    let items = all.iter().map(|(key, tip)| fly::MItem::new(if tip.is_empty() { key.clone() } else { tip.clone() }).on(keys.contains(key))).collect();
    let head = (null_mut(), "\u{E7F4}", t!("Значки на этом мониторе", "Icons on this monitor", ja: "このモニターのアイコン", pt: "Ícones neste monitor", zh: "此显示器上的图标", es: "Iconos en este monitor", de: "Symbole auf diesem Monitor", fr: "Icônes sur cet écran", tr: "Bu ekrandaki simgeler", tw: "此顯示器上的圖示", uk: "Значки на цьому моніторі").to_string(), t!("Нажмите, чтобы показать или убрать", "Click to show or hide", ja: "クリックで表示 / 非表示", pt: "Clique para mostrar ou ocultar", zh: "点击显示或隐藏", es: "Haz clic para mostrar u ocultar", de: "Klicken zum Ein- oder Ausblenden", fr: "Cliquez pour afficher ou masquer", tr: "Göstermek veya gizlemek için tıklayın", tw: "按一下以顯示或隱藏", uk: "Натисніть, щоб показати або сховати").to_string());
    let mut b: RECT = zeroed();
    GetWindowRect(hwnd, &mut b);
    fly::menu(if vert() { (b.top + b.bottom) / 2 } else { (b.left + b.right) / 2 }, Some(head), items, move |i| {
        if let Some((key, _)) = all.get(i) {
            let new = flipped(&kept_file(), monitor, key);
            let _ = std::fs::write(tray_file(), &new);
            KEPT.set(Some(new));
            invalidate();
        }
    });
    fly::move_to_bar(fly::Kind::Menu, hwnd, at_top());
}
/// What choosing a bar's buttons needs of a BTNS entry: its monitor (`mon_id`, 0 = the primary bar's), its pin, its windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Entry { pub(super) mon: isize, pub(super) pin: Option<usize>, pub(super) running: bool }
/// The BTNS indices a bar shows, Start (index 0) first. `own` is this bar's monitor with OwnMonitor on, None with it off.
/// `no_start` leaves Start out, `no_pins` the pins with no window here; running buttons, pinned or not, always stay.
pub(super) fn pick(btns: &[Entry], own: Option<isize>, no_start: bool, no_pins: bool) -> Vec<usize> {
    // Start stays unless hidden; another button unless pins are hidden and it is a pin with no window here
    let keep = |i: usize| if i == 0 { !no_start } else { !(no_pins && btns[i].pin.is_some() && !btns[i].running) };
    let Some(m) = own else {
        // the primary bar's buttons, mirrored
        return (0..btns.len()).filter(|&i| keep(i)).collect();
    };
    if m == 0 {
        // mon_id failed: keep the old pick exactly (the primary entries counted as this bar's own too)
        let idle = |&i: &usize| i > 0 && !no_pins && btns[i].mon == 0 && btns[i].pin.is_some() && !btns.iter().any(|o| o.mon == m && o.pin == btns[i].pin);
        return (!no_start).then_some(0).into_iter().chain((0..btns.len()).filter(idle)).chain((0..btns.len()).filter(|&i| btns[i].mon == m && keep(i))).collect();
    }
    // Start (listed even before BTNS fills, as it always was), then the pinned slots in their primary order: a pin running
    // on this monitor takes its own slot instead of the idle pin, followed by this monitor's unpinned buttons.
    let mut out: Vec<usize> = (!no_start).then_some(0).into_iter().collect();
    let mut used = vec![false; btns.len()];
    for i in 1..btns.len() {
        if btns[i].mon != 0 || btns[i].pin.is_none() { continue; }
        let local = (0..btns.len()).find(|&j| btns[j].mon == m && btns[j].pin == btns[i].pin && keep(j));
        if let Some(j) = local {
            out.push(j);
            used[j] = true;
        } else if !no_pins {
            out.push(i);
        }
    }
    for i in 1..btns.len() { if btns[i].mon == m && !used[i] && keep(i) { out.push(i); } }
    out
}
pub(super) fn entries() -> Vec<Entry> {
    BTNS.with_borrow(|b| b.iter().map(|b| Entry { mon: b.mon, pin: b.pin, running: !b.wins.is_empty() }).collect())
}
/// The BTNS indices this bar shows, Start first (unless hidden).
pub(super) unsafe fn shown(w: HWND) -> Vec<usize> {
    let own = if crate::opt(crate::Opt::OwnMonitor) != 0 { Some(crate::mon_id(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST))) } else { None };
    pick(&entries(), own, crate::opt(crate::Opt::SecondNoStart) != 0, crate::opt(crate::Opt::SecondNoPins) != 0)
}
/// `row`'s `n` buttons as (x, width) each: none for an empty row.
pub(super) fn row_slots(w: i32, n: usize, gap: i32, min: i32, max: i32, side: i32, left: bool) -> Vec<(i32, i32)> {
    let (x0, bw) = row_edge(w, n as i32, gap, min, max, side, left, sc(crate::BAR_EDGE).max(gap));
    (0..n).map(|slot| (x0 + slot as i32 * (bw + gap), bw)).collect()
}
/// Each button's (x, width) on a bar `width` wide whose right `side` pixels hold the tray and the clock (`Side::width`):
/// reserving room for the whole tray here, as before, squeezed bars that show only a few icons.
pub(super) unsafe fn slots(width: i32, list: &[usize], side: i32) -> Vec<(i32, i32)> {
    if list.is_empty() {
        return Vec::new();
    }
    let gap = if crate::smooth_style() { sc(6) } else { sc(BTN_GAP) };
    if vert() || !crate::show_labels() { // island styles: compact same-width buttons on every screen
        return row_slots(width, list.len(), gap, sc(16), sc(BTN_W + crate::spacing_delta()), side, i18n::style::align_left());
    }
    let own = crate::opt(crate::Opt::OwnMonitor) != 0;
    let labeled: Vec<bool> = BTNS.with_borrow(|btns| {
        list.iter()
            .map(|&i| i > 0 && btns.get(i).is_some_and(|b| !(own && b.mon == 0) && !b.wins.is_empty()))
            .collect()
    });
    let labeled_n = labeled.iter().filter(|&&on| on).count() as i32;
    let compact_n = labeled.len() as i32 - labeled_n;
    let edge = sc(crate::BAR_EDGE).max(gap);
    let avail = (width - side - 2 * edge).max(1);
    let (icon_min, icon_max, label_max) = bar_button_limits(); // the main bar's, so both follow the style and bar size
    let (bw, lw) = crate::compute_widths(avail, gap, compact_n, labeled_n, icon_min, icon_max, label_max, false);
    let row_w = compact_n * bw + labeled_n * lw + (labeled.len() as i32 - 1).max(0) * gap;
    let right_limit = width - side - edge - row_w;
    let mut cur = if i18n::style::align_left() { edge } else { ((width - row_w) / 2).min(right_limit).max(edge) };
    labeled
        .into_iter()
        .map(|on| {
            let w_i = if on { lw } else { bw };
            let out = (cur, w_i);
            cur += w_i + gap;
            out
        })
        .collect()
}
/// Island alignment on a secondary bar, as on the primary: button row + right group
/// compact into one row left/centred/right (along the height on a side bar), every style
/// but the Mac dock. Spread is untouched; paint/hit/tray rects all come through here.
pub(super) unsafe fn aligned(width: i32, list: &[usize], side: Side) -> (Side, Vec<(i32, i32)>) {
    let base = slots(width, list, side.width());
    let align = i18n::style::island_align();
    if align == i18n::style::BarAlign::Spread {
        return (side, base);
    }
    let gap = if crate::smooth_style() { sc(18) } else { sc(4) };
    let row_w = base.last().map_or(0, |&(x, w)| x + w) - base.first().map_or(0, |&(x, _)| x);
    // a spread-sized row must not push tray/clock off the end compacted: squeeze buttons, keep the group whole
    let avail = aligned_avail(width, side.width() - side.tail, gap, sc(crate::BAR_EDGE), sc(16));
    let (base, row_w) = if row_w > avail && !base.is_empty() {
        let (x0, f) = (base[0].0, avail as f32 / row_w as f32);
        (base.into_iter().map(|(x, w)| (x0 + ((x - x0) as f32 * f) as i32, ((w as f32 * f) as i32).max(1))).collect::<Vec<_>>(), avail)
    } else { (base, row_w) };
    let (start, shift) = aligned_math(width, row_w, side.width(), side.tail, gap, align, sc(crate::BAR_EDGE));
    let row_dx = base.first().map_or(0, |&(x, _)| start - x);
    (side.with_shift(shift), base.into_iter().map(|(x, w)| (x + row_dx, w)).collect())
}
/// Room for the button row beside a right group of painted width `visual_side` (the
/// clock's empty tail inset must not squeeze the row or skew the centring).
pub(super) fn aligned_avail(width: i32, visual_side: i32, gap: i32, edge: i32, min_w: i32) -> i32 { (width - 2 * edge - visual_side - if visual_side > 0 { gap } else { 0 }).max(min_w) }
/// (row start, right-group shift): row + group air + painted group width (`side_w` less
/// the clock's empty `tail`) placed as one, so centred keeps equal air at both ends. Pure.
pub(super) fn aligned_math(width: i32, row_w: i32, side_w: i32, tail: i32, gap: i32, align: i18n::style::BarAlign, edge: i32) -> (i32, i32) {
    let (visual, air) = ((side_w - tail).max(0), if row_w > 0 && side_w > tail { gap } else { 0 });
    let start = i18n::style::align_start(align, width, row_w + visual + air, edge);
    (start, start + row_w + air - (width - side_w))
}
/// The right group's element at `x`, else the button `list[slot]` whose slot holds `x`, else NONE: the hit test of a bar
/// `width` wide, pure.
pub(super) fn classify(side: &Side, width: i32, x: i32, slots: &[(i32, i32)], list: &[usize]) -> i32 {
    side.hit(width, x).unwrap_or_else(|| {
        slots.iter().zip(list).find(|&(&(sx, sw), _)| x >= sx && x < sx + sw).map_or(NONE, |(_, &i)| i as i32)
    })
}
/// CLOCK, CHEV, TAPP + the icon's place on this bar, a button index (0 = Start) or NONE.
/// `pos` is client x on horizontal bars and client y on vertical bars.
pub(super) unsafe fn hit(w: HWND, pos: i32) -> i32 {
    if crate::mac_dock() {
        return dock::hit(w, pos);
    }
    let mut r: RECT = zeroed();
    GetClientRect(w, &mut r);
    let axis = if vert() { r.bottom } else { r.right };
    let list = shown(w);
    let (side, slots) = aligned(axis, &list, right(w).0);
    classify(&side, axis, pos, &slots, &list)
}

/// `hit` for where the pointer is right now: a drag over the bar sends it no mouse messages (drop_target.rs).
pub(crate) unsafe fn button_at_cursor(hwnd: HWND) -> i32 {
    at_monitor(hwnd, || {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        ScreenToClient(hwnd, &mut p);
        hit(hwnd, if vert() { p.y } else { p.x })
    })
}

