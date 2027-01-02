//! The slots file as text: one `[n]` section a slot, `key=value` lines, the pinned-apps
//! lists as `pin=`/`unpin=` lines after their marker.
//!
//! Parsing is strict on purpose: a section that is present but incomplete, out of range,
//! duplicated or carrying an unknown key is a corrupt slot, never a silently repaired
//! preset — applying it must say so instead of landing a different look and claiming
//! success. The corrupt section's raw text is kept so saving another slot does not throw
//! it away; only clearing or overwriting that slot removes it. Sections and lines outside
//! the three slots are preserved verbatim (`extra`) for the same reason. The desktop and
//! top-island keys are all-or-none: a preset saved before they existed has none of them
//! and applying it leaves the desktop and top island as they are.
use super::super::{ALL, AutoHide, BarAlign, Corners, ICON_SIZES, ISLAND_SIZES, Side, Style};
use super::desktop::{DESKTOP_LABELS, DESKTOP_SCALES, DESKTOP_SPACINGS, DesktopLayout, TopIslandSizes};
use super::{LookPreset, PRESET_SLOTS, PresetSlot};

fn autohide_name(m: AutoHide) -> &'static str {
    match m {
        AutoHide::Off => "off",
        AutoHide::Always => "always",
        AutoHide::Smart => "smart",
    }
}

fn align_name(a: BarAlign) -> &'static str {
    match a {
        BarAlign::Spread => "spread",
        BarAlign::Center => "center",
        BarAlign::Right => "right",
        BarAlign::Left => "left",
    }
}

fn corners_name(c: Corners) -> &'static str {
    match c {
        Corners::Style => "style",
        Corners::Round => "round",
        Corners::Square => "square",
    }
}

pub(super) fn preset_text(p: &LookPreset) -> String {
    let b = |v: bool| if v { "1" } else { "0" };
    let mut s = format!(
        "style={}\nside={}\nautohide={}\nbar-size={}\nicon-size={}\nopacity={}\nalign-left={}\nstart-left={}\nfloating={}\nisland-align={}\nisland-size={}\ncorners={}\nicons={}\n",
        p.style.name(), p.side.name(), autohide_name(p.autohide), p.bar_size, p.icon_size, p.opacity,
        b(p.align_left), b(p.start_left), b(p.floating), align_name(p.island_align), p.island_size,
        corners_name(p.corners), p.icons,
    );
    match &p.colors {
        None => s.push_str("colors=none\n"),
        Some(colors) => {
            let list: Vec<String> = colors.iter().map(|&c| if c == u32::MAX { "-".into() } else { format!("{c:06x}") }).collect();
            s.push_str(&format!("colors={}\n", list.join(",")));
        }
    }
    if let Some(t) = &p.top_island {
        s.push_str(&format!("top-island-rest={}\ntop-island-panel={}\n", t.rest, t.panel));
    }
    if let Some(d) = &p.desktop {
        s.push_str(&format!(
            "desktop-scale={}\ndesktop-label={}\ndesktop-spacing={}\ndesktop-icon-style={}\ndesktop-label-lines={}\ndesktop-arrow={}\ndesktop-groups={}\n",
            d.scale, d.label, d.spacing, d.icon_style, d.label_lines, b(d.arrow), b(d.groups),
        ));
    }
    if let Some(pins) = &p.pins {
        s.push_str("pin-order=1\n");
        for pin in pins {
            s.push_str(&format!("pin={pin}\n"));
        }
    }
    if let Some(unpinned) = &p.unpinned {
        s.push_str("unpinned-list=1\n");
        for pin in unpinned {
            s.push_str(&format!("unpin={pin}\n"));
        }
    }
    s
}

pub(super) fn presets_text(slots: &[PresetSlot; PRESET_SLOTS], extra: &str) -> String {
    let mut s = String::new();
    for (i, slot) in slots.iter().enumerate() {
        s.push_str(&slot.raw_text(i));
    }
    s.push_str(extra);
    s
}

/// The keys every saved section must carry exactly once (`pin`/`unpin` repeat by design).
const CORE: [&str; 14] = ["style", "side", "autohide", "bar-size", "icon-size", "opacity", "align-left", "start-left", "floating", "island-align", "island-size", "corners", "icons", "colors"];
const TOP: [&str; 2] = ["top-island-rest", "top-island-panel"];
const DESKTOP: [&str; 7] = ["desktop-scale", "desktop-label", "desktop-spacing", "desktop-icon-style", "desktop-label-lines", "desktop-arrow", "desktop-groups"];

struct Section {
    slot: usize,
    raw: String,
    preset: LookPreset,
    seen: Vec<&'static str>,
    bad: Option<&'static str>,
}

impl Section {
    fn mark(&mut self, key: &'static str) {
        if self.seen.contains(&key) {
            self.bad.get_or_insert("duplicate-key");
        } else {
            self.seen.push(key);
        }
    }
    fn fail(&mut self, key: &'static str) {
        self.bad.get_or_insert(key);
    }
    fn finish(self) -> PresetSlot {
        let mut bad = self.bad;
        if bad.is_none() && !CORE.iter().all(|k| self.seen.contains(k)) {
            bad = Some("incomplete");
        }
        let group = |keys: &[&str]| keys.iter().filter(|k| self.seen.contains(k)).count();
        if bad.is_none() && group(&TOP) == 1 {
            bad = Some("top-island");
        }
        if bad.is_none() && !matches!(group(&DESKTOP), 0 | 7) {
            bad = Some("desktop");
        }
        match bad {
            Some(reason) => PresetSlot::Corrupt { reason, raw: self.raw },
            None => PresetSlot::Saved(self.preset),
        }
    }
}

fn parse_section_line(sec: &mut Section, key: &str, value: &str) {
    let v = value.trim();
    let num = |allowed: &[u8]| v.parse::<u8>().ok().filter(|n| allowed.contains(n));
    let boolean = match v {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    };
    macro_rules! set {
        ($name:literal, $field:expr, $parsed:expr) => {{
            let parsed = $parsed;
            sec.mark($name);
            match parsed {
                Some(parsed) => $field = parsed,
                None => sec.fail($name),
            }
        }};
    }
    match key {
        "style" => set!("style", sec.preset.style, ALL.into_iter().find(|s| s.name().eq_ignore_ascii_case(v)).or_else(|| v.eq_ignore_ascii_case("macos").then_some(Style::Mac))),
        "side" => set!("side", sec.preset.side, match v { "bottom" => Some(Side::Bottom), "top" => Some(Side::Top), "left" => Some(Side::Left), "right" => Some(Side::Right), _ => None }),
        "autohide" => set!("autohide", sec.preset.autohide, match v { "off" => Some(AutoHide::Off), "always" => Some(AutoHide::Always), "smart" => Some(AutoHide::Smart), _ => None }),
        "bar-size" => set!("bar-size", sec.preset.bar_size, num(&[0, 1, 2, 3])),
        "icon-size" => set!("icon-size", sec.preset.icon_size, num(&ICON_SIZES)),
        "opacity" => set!("opacity", sec.preset.opacity, v.parse::<u8>().ok().filter(|n| *n <= 100)),
        "align-left" => set!("align-left", sec.preset.align_left, boolean),
        "start-left" => set!("start-left", sec.preset.start_left, boolean),
        "floating" => set!("floating", sec.preset.floating, boolean),
        "island-align" => set!("island-align", sec.preset.island_align, match v { "spread" => Some(BarAlign::Spread), "center" => Some(BarAlign::Center), "right" => Some(BarAlign::Right), "left" => Some(BarAlign::Left), _ => None }),
        "island-size" => set!("island-size", sec.preset.island_size, num(&ISLAND_SIZES)),
        "corners" => set!("corners", sec.preset.corners, match v { "style" => Some(Corners::Style), "round" => Some(Corners::Round), "square" => Some(Corners::Square), _ => None }),
        "icons" => set!("icons", sec.preset.icons, num(&[0, 1, 2])),
        "colors" => {
            sec.mark("colors");
            if v == "none" {
                sec.preset.colors = None;
            } else {
                let parts: Vec<&str> = v.split(',').collect();
                let mut colors = [u32::MAX; 7];
                let mut ok = parts.len() == 7;
                for (i, part) in parts.iter().enumerate().take(7) {
                    match part.trim() {
                        "-" => {}
                        hex => match u32::from_str_radix(hex, 16).ok().filter(|c| *c <= 0xFF_FFFF) {
                            Some(c) => colors[i] = c,
                            None => ok = false,
                        },
                    }
                }
                if ok {
                    sec.preset.colors = Some(colors);
                } else {
                    sec.fail("colors");
                }
            }
        }
        "top-island-rest" => {
            sec.preset.top_island.get_or_insert_with(TopIslandSizes::default);
            set!("top-island-rest", sec.preset.top_island.as_mut().expect("just set").rest, num(&[0, 1, 2, 3, 4, 5, 6, 7]));
        }
        "top-island-panel" => {
            sec.preset.top_island.get_or_insert_with(TopIslandSizes::default);
            set!("top-island-panel", sec.preset.top_island.as_mut().expect("just set").panel, num(&[0, 1, 2, 3, 4, 5, 6, 7]));
        }
        "desktop-scale" | "desktop-label" | "desktop-spacing" | "desktop-icon-style" | "desktop-label-lines" | "desktop-arrow" | "desktop-groups" => {
            sec.preset.desktop.get_or_insert_with(DesktopLayout::default);
            match key {
                "desktop-scale" => set!("desktop-scale", sec.preset.desktop.as_mut().expect("just set").scale, num(&DESKTOP_SCALES)),
                "desktop-label" => set!("desktop-label", sec.preset.desktop.as_mut().expect("just set").label, num(&DESKTOP_LABELS)),
                "desktop-spacing" => set!("desktop-spacing", sec.preset.desktop.as_mut().expect("just set").spacing, num(&DESKTOP_SPACINGS)),
                "desktop-icon-style" => set!("desktop-icon-style", sec.preset.desktop.as_mut().expect("just set").icon_style, num(&[0, 1, 2])),
                "desktop-label-lines" => set!("desktop-label-lines", sec.preset.desktop.as_mut().expect("just set").label_lines, num(&[1, 2, 3])),
                "desktop-arrow" => set!("desktop-arrow", sec.preset.desktop.as_mut().expect("just set").arrow, boolean),
                _ => set!("desktop-groups", sec.preset.desktop.as_mut().expect("just set").groups, boolean),
            }
        }
        "pin-order" => {
            sec.mark("pin-order");
            if v == "1" && sec.preset.pins.is_none() {
                sec.preset.pins = Some(Vec::new());
            } else {
                sec.fail("pin-order");
            }
        }
        "pin" => match &mut sec.preset.pins {
            Some(pins) => pins.push(value.to_string()),
            None => sec.fail("pin"),
        },
        "unpinned-list" => {
            sec.mark("unpinned-list");
            if v == "1" && sec.preset.unpinned.is_none() {
                sec.preset.unpinned = Some(Vec::new());
            } else {
                sec.fail("unpinned-list");
            }
        }
        "unpin" => match &mut sec.preset.unpinned {
            Some(unpinned) => unpinned.push(value.to_string()),
            None => sec.fail("unpin"),
        },
        _ => sec.fail("unknown-key"),
    }
}

/// Parses the slots file into the three slots plus everything outside them, kept verbatim.
pub(super) fn parse_presets(text: &str) -> ([PresetSlot; PRESET_SLOTS], String) {
    let mut slots: [PresetSlot; PRESET_SLOTS] = [PresetSlot::Empty, PresetSlot::Empty, PresetSlot::Empty];
    let mut extra = String::new();
    let mut cur: Option<Section> = None;
    let mut in_extra = false;
    fn finish(cur: &mut Option<Section>, slots: &mut [PresetSlot; PRESET_SLOTS]) {
        if let Some(sec) = cur.take() {
            let slot = sec.slot;
            let parsed = sec.finish();
            slots[slot] = match (std::mem::replace(&mut slots[slot], PresetSlot::Empty), parsed) {
                (PresetSlot::Empty, parsed) => parsed,
                // the same slot twice: corrupt, and both copies stay in the file
                (first, second) => {
                    let raw = format!("{}{}", first.raw_text(slot), second.raw_text(slot));
                    PresetSlot::Corrupt { reason: "duplicate", raw }
                }
            };
        }
    }
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let header = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')).and_then(|l| l.trim().parse::<usize>().ok());
        if let Some(n) = header {
            finish(&mut cur, &mut slots);
            in_extra = !(1..=PRESET_SLOTS).contains(&n);
            if in_extra {
                extra.push_str(line);
                extra.push('\n');
            } else {
                cur = Some(Section {
                    slot: n - 1,
                    raw: format!("{line}\n"),
                    preset: LookPreset::default(),
                    seen: Vec::new(),
                    bad: None,
                });
            }
            continue;
        }
        if in_extra || cur.is_none() {
            if !line.trim().is_empty() || in_extra {
                extra.push_str(line);
                extra.push('\n');
            }
            continue;
        }
        let sec = cur.as_mut().expect("section open");
        sec.raw.push_str(line);
        sec.raw.push('\n');
        if line.trim().is_empty() {
            continue;
        }
        match line.split_once('=') {
            Some((key, value)) => parse_section_line(sec, key.trim(), value),
            None => sec.fail("line"),
        }
    }
    finish(&mut cur, &mut slots);
    (slots, extra)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> LookPreset {
        LookPreset {
            style: Style::Glow,
            side: Side::Left,
            autohide: AutoHide::Smart,
            bar_size: 2,
            icon_size: 80,
            opacity: 70,
            align_left: true,
            start_left: true,
            floating: true,
            island_align: BarAlign::Right,
            island_size: 125,
            corners: Corners::Round,
            icons: 2,
            colors: Some([0x112233, u32::MAX, 0, 0xFF_FFFF, 0xABCDEF, 1, 2]),
            pins: Some(vec![r"C:\Apps\a.exe|--flag=x".into(), "b.lnk".into()]),
            unpinned: Some(vec![]),
            desktop: Some(DesktopLayout { scale: 115, label: 85, spacing: 130, icon_style: 1, label_lines: 3, arrow: false, groups: true }),
            top_island: Some(TopIslandSizes { rest: 7, panel: 2 }),
        }
    }

    fn saved(p: LookPreset) -> PresetSlot {
        PresetSlot::Saved(p)
    }

    #[test]
    fn slots_round_trip_and_empty_stays_empty() {
        let slots = [saved(sample()), PresetSlot::Empty, saved(LookPreset::default())];
        let (back, extra) = parse_presets(&presets_text(&slots, ""));
        assert_eq!(back, slots);
        assert_eq!(extra, "");
        assert_eq!(parse_presets("").0, [PresetSlot::Empty, PresetSlot::Empty, PresetSlot::Empty]);
        let mut no_pins = sample();
        no_pins.pins = None;
        no_pins.unpinned = None;
        let slots = [saved(no_pins), PresetSlot::Empty, PresetSlot::Empty];
        assert_eq!(parse_presets(&presets_text(&slots, "")).0, slots);
    }

    #[test]
    fn old_preset_without_desktop_keys_still_loads() {
        // a section written before the desktop/top-island keys existed: they stay None,
        // so applying it leaves the desktop and top island alone instead of resetting them
        let mut old = sample();
        old.desktop = None;
        old.top_island = None;
        let slots = [saved(old), PresetSlot::Empty, PresetSlot::Empty];
        let text = presets_text(&slots, "");
        assert!(!text.contains("desktop-") && !text.contains("top-island-"));
        assert_eq!(parse_presets(&text).0, slots);
    }

    #[test]
    fn corrupt_sections_are_named_not_repaired() {
        let good = presets_text(&[saved(sample()), PresetSlot::Empty, PresetSlot::Empty], "");
        let cases: [(String, &str); 8] = [
            ("[1]\nstyle=glow\n".into(), "incomplete"),
            (good.replace("style=glow", "style=nope"), "style"),
            (good.replace("bar-size=2", "bar-size=9"), "bar-size"),
            (good.replace("island-size=125", "island-size=33"), "island-size"),
            (good.replace("align-left=1", "align-left=yes"), "align-left"),
            (good.replace("colors=112233", "colors=zz"), "colors"),
            (format!("{good}future=1\n"), "unknown-key"),
            (good.replace("desktop-groups=1\n", ""), "desktop"),
        ];
        for (text, reason) in cases {
            let (slots, _) = parse_presets(&text);
            match &slots[0] {
                PresetSlot::Corrupt { reason: got, raw } => {
                    assert_eq!(*got, reason, "{text}");
                    assert!(raw.starts_with("[1]\n"), "{raw}");
                }
                other => panic!("expected corrupt ({reason}), got {other:?} for {text}"),
            }
        }
        let (slots, _) = parse_presets(&format!("{good}{good}"));
        assert!(matches!(&slots[0], PresetSlot::Corrupt { reason: "duplicate", .. }));
        let (slots, _) = parse_presets(&format!("{good}garbage\n"));
        assert!(matches!(&slots[0], PresetSlot::Corrupt { reason: "line", .. }));
    }

    #[test]
    fn corrupt_and_unknown_sections_survive_a_rewrite() {
        let text = "[1]\nstyle=nope\n[9]\nstyle=dock\n";
        let (slots, extra) = parse_presets(text);
        assert!(matches!(&slots[0], PresetSlot::Corrupt { .. }));
        assert_eq!(extra, "[9]\nstyle=dock\n");
        // saving slot 2 must not throw the corrupt slot 1 or the unknown section away
        let mut slots = slots;
        slots[1] = saved(sample());
        let rewritten = presets_text(&slots, &extra);
        let (back, back_extra) = parse_presets(&rewritten);
        assert!(matches!(&back[0], PresetSlot::Corrupt { .. }));
        assert_eq!(back[1], saved(sample()));
        assert_eq!(back_extra, extra);
    }
}
