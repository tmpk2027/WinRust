//! The slots file as text: one `[n]` section a slot, `key=value` lines, the pinned-apps
//! lists as `pin=`/`unpin=` lines after their marker.
use super::super::{AutoHide, BarAlign, Corners, Side, Style};
use super::{LookPreset, PRESET_SLOTS};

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

fn preset_text(p: &LookPreset) -> String {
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

pub(super) fn presets_text(slots: &[Option<LookPreset>; PRESET_SLOTS]) -> String {
    let mut s = String::new();
    for (i, slot) in slots.iter().enumerate() {
        if let Some(p) = slot {
            s.push_str(&format!("[{}]\n{}", i + 1, preset_text(p)));
        }
    }
    s
}

/// Parses the slots file. A section counts as a saved preset only when it names a style, so a
/// half-written or hand-emptied section reads as an empty slot; unknown keys are ignored and
/// out-of-range numbers fall back to the same defaults the live settings use.
pub(super) fn parse_presets(text: &str) -> [Option<LookPreset>; PRESET_SLOTS] {
    let mut slots: [Option<LookPreset>; PRESET_SLOTS] = [None, None, None];
    let mut cur: Option<(usize, LookPreset, bool)> = None; // slot, values, style named
    let mut finish = |cur: &mut Option<(usize, LookPreset, bool)>| {
        if let Some((i, p, named)) = cur.take() {
            if named {
                slots[i] = Some(p);
            }
        }
    };
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(n) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')).and_then(|l| l.trim().parse::<usize>().ok()) {
            finish(&mut cur);
            if (1..=PRESET_SLOTS).contains(&n) {
                cur = Some((n - 1, LookPreset::default(), false));
            }
            continue;
        }
        let Some((_, p, named)) = &mut cur else { continue };
        let Some((key, value)) = line.split_once('=') else { continue };
        let num = |v: &str| v.trim().parse::<u8>().ok();
        match key.trim() {
            "style" => {
                p.style = Style::parse(value);
                *named = true;
            }
            "side" => p.side = Side::parse(value),
            "autohide" => p.autohide = match value.trim() { "always" => AutoHide::Always, "smart" => AutoHide::Smart, _ => AutoHide::Off },
            "bar-size" => p.bar_size = num(value).filter(|v| *v <= 3).unwrap_or(1),
            "icon-size" => p.icon_size = num(value).and_then(super::super::bar::valid_icon_size).unwrap_or(60),
            "opacity" => p.opacity = num(value).map_or(100, |v| v.min(100)),
            "align-left" => p.align_left = value.trim() == "1",
            "start-left" => p.start_left = value.trim() == "1",
            "floating" => p.floating = value.trim() == "1",
            "island-align" => p.island_align = match value.trim() { "spread" => BarAlign::Spread, "right" => BarAlign::Right, "left" => BarAlign::Left, _ => BarAlign::Center },
            "island-size" => p.island_size = num(value).filter(|v| super::super::ISLAND_SIZES.contains(v)).unwrap_or(100),
            "corners" => p.corners = match value.trim() { "round" => Corners::Round, "square" => Corners::Square, _ => Corners::Style },
            "icons" => p.icons = num(value).map_or(0, |v| v.min(2)),
            "colors" => {
                p.colors = (value.trim() != "none").then(|| {
                    let mut colors = [u32::MAX; 7];
                    for (i, part) in value.split(',').take(7).enumerate() {
                        colors[i] = u32::from_str_radix(part.trim(), 16).ok().filter(|c| *c <= 0xFF_FFFF).unwrap_or(u32::MAX);
                    }
                    colors
                });
            }
            "pin-order" => p.pins = Some(Vec::new()),
            "pin" => {
                if let Some(pins) = &mut p.pins {
                    pins.push(value.to_string());
                }
            }
            "unpinned-list" => p.unpinned = Some(Vec::new()),
            "unpin" => {
                if let Some(unpinned) = &mut p.unpinned {
                    unpinned.push(value.to_string());
                }
            }
            _ => {}
        }
    }
    finish(&mut cur);
    slots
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
        }
    }

    #[test]
    fn slots_round_trip_and_empty_stays_empty() {
        let slots = [Some(sample()), None, Some(LookPreset::default())];
        assert_eq!(parse_presets(&presets_text(&slots)), slots);
        assert_eq!(parse_presets(""), [None, None, None]);
        // a section without a style is an empty slot, not a default preset
        assert_eq!(parse_presets("[2]\nside=top\n"), [None, None, None]);
        // pins absent and pins present-but-empty are different saves
        let mut no_pins = sample();
        no_pins.pins = None;
        no_pins.unpinned = None;
        let back = parse_presets(&presets_text(&[Some(no_pins.clone()), None, None]));
        assert_eq!(back[0], Some(no_pins));
    }

    #[test]
    fn hand_edits_are_clamped_like_the_live_settings() {
        let text = "[1]\nstyle=glow\nbar-size=9\nicon-size=55\nopacity=250\nisland-size=33\nicons=9\ncolors=zz,123456\nfuture=1\n[9]\nstyle=dock\n";
        let slots = parse_presets(text);
        let p = slots[0].as_ref().expect("slot 1 saved");
        assert_eq!((p.bar_size, p.icon_size, p.opacity, p.island_size, p.icons), (1, 60, 100, 100, 2));
        assert_eq!(p.colors.map(|c| [c[0], c[1], c[2]]), Some([u32::MAX, 0x123456, u32::MAX]));
        assert!(slots[1].is_none() && slots[2].is_none());
    }
}
