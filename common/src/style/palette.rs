//! Built-in style palettes, custom colour overrides, and colour mixing helpers.
use super::{ALL, Cached, Style, broadcast, data_file, mac_light, own, read_file, style, try_set_bar_opacity, windows_looks, write_file};
use std::io;

/// Colours of one style, as COLORREF (0x00BBGGRR) like GDI wants them.
#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: u32,
    pub line: u32,
    pub hover: u32,
    pub active: u32,
    pub accent: u32,
    pub text: u32,
    pub dim: u32,
}

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

/// In the order of `ALL`. Neutral, low-contrast surfaces and one restrained accent (the look of macOS / modern fintech apps).
pub const PALS: [Pal; 9] = [
    // normal: graphite with the Apple system blue
    Pal { bg: rgb(22, 22, 24), line: rgb(46, 46, 50), hover: rgb(36, 36, 40), active: rgb(44, 44, 49), accent: rgb(10, 132, 255), text: rgb(245, 245, 247), dim: rgb(142, 142, 147) },
    // dock: midnight ink with indigo
    Pal { bg: rgb(17, 18, 25), line: rgb(40, 42, 56), hover: rgb(29, 31, 42), active: rgb(37, 40, 54), accent: rgb(124, 134, 255), text: rgb(240, 241, 246), dim: rgb(138, 142, 160) },
    // tiling: dark with amber
    Pal { bg: rgb(16, 17, 20), line: rgb(38, 40, 46), hover: rgb(27, 29, 34), active: rgb(35, 37, 43), accent: rgb(245, 182, 82), text: rgb(224, 226, 231), dim: rgb(129, 134, 146) },
    // white road: warm ivory with gold
    Pal { bg: rgb(247, 245, 240), line: rgb(226, 220, 207), hover: rgb(238, 233, 222), active: rgb(232, 225, 210), accent: rgb(176, 134, 52), text: rgb(28, 26, 22), dim: rgb(110, 103, 92) },
    // Windows 11 dark: charcoal surfaces and the brighter dark-mode system accent
    Pal { bg: rgb(32, 32, 32), line: rgb(59, 59, 59), hover: rgb(42, 42, 42), active: rgb(51, 51, 51), accent: rgb(96, 205, 255), text: rgb(255, 255, 255), dim: rgb(157, 157, 157) },
    // macos: dark vibrancy. Window graphite, separator grey, the system blue, label white and secondary label grey
    Pal { bg: rgb(30, 30, 32), line: rgb(62, 62, 66), hover: rgb(50, 50, 54), active: rgb(64, 64, 68), accent: rgb(10, 132, 255), text: rgb(242, 242, 247), dim: rgb(154, 154, 160) },
    // lagoon: deep sea green, a bright turquoise accent, foam-white text
    Pal { bg: rgb(6, 30, 34), line: rgb(24, 74, 80), hover: rgb(12, 48, 54), active: rgb(18, 62, 69), accent: rgb(45, 212, 191), text: rgb(226, 250, 247), dim: rgb(128, 176, 178) },
    // smooth: dark glass over the wallpaper, teal-violet accent, near-white text
    Pal { bg: rgb(18, 20, 28), line: rgb(72, 78, 98), hover: rgb(42, 46, 62), active: rgb(56, 60, 80), accent: rgb(94, 234, 212), text: rgb(246, 248, 255), dim: rgb(160, 166, 188) },
    // colour glow: deep black cards, silver lines, violet accent (the rim and backdrops carry the flow)
    Pal { bg: rgb(8, 8, 10), line: rgb(64, 66, 72), hover: rgb(30, 30, 34), active: rgb(42, 42, 48), accent: rgb(167, 139, 250), text: rgb(250, 250, 252), dim: rgb(150, 152, 160) },
];

/// Status colours shared by every style (Apple's dark-mode system green, yellow, red).
pub const GOOD: u32 = rgb(48, 209, 88);
pub const WARN: u32 = rgb(255, 214, 10);
pub const BAD: u32 = rgb(255, 69, 58);

/// The contrast theme's own colours (COLOR_WINDOW & friends): in high contrast the user's
/// system colours win over every style and custom colour, as Windows itself does.
fn system_pal() -> &'static Pal {
    use windows_sys::Win32::Graphics::Gdi::GetSysColor;
    // COLOR_WINDOW, COLOR_WINDOWTEXT, COLOR_HIGHLIGHT, COLOR_GRAYTEXT
    let c = [5, 8, 13, 17].map(|i| unsafe { GetSysColor(i) });
    static CACHE: std::sync::Mutex<Vec<([u32; 4], &'static Pal)>> = std::sync::Mutex::new(Vec::new());
    let mut v = CACHE.lock().unwrap();
    if let Some(e) = v.iter().find(|e| e.0 == c) {
        return e.1;
    }
    // hover/active stay the window colour: painters put `text` on them, and only the
    // highlight pair (accent + readable_on) is guaranteed readable as a fill.
    let p: &'static Pal = Box::leak(Box::new(Pal { bg: c[0], line: c[1], hover: c[0], active: c[0], accent: c[2], text: c[1], dim: c[3] }));
    v.push((c, p));
    p
}

pub fn pal() -> &'static Pal {
    if crate::motion::high_contrast() {
        return system_pal();
    }
    let base = if style() == Style::Mac && mac_light() { &MAC_LIGHT } else { &PALS[ALL.iter().position(|&s| s == style()).unwrap_or(0)] };
    let Some(o) = custom_colors() else { return base };
    // one leaked copy per (style, overrides): a handful at most, and pal() has to hand out a reference
    static CACHE: std::sync::Mutex<Vec<(usize, [u32; 7], &'static Pal)>> = std::sync::Mutex::new(Vec::new());
    let key = base as *const Pal as usize;
    let mut v = CACHE.lock().unwrap();
    if let Some(e) = v.iter().find(|e| e.0 == key && e.1 == o) {
        return e.2;
    }
    let p: &'static Pal = Box::leak(Box::new(custom_pal(base, o)));
    v.push((key, o, p));
    p
}

/// The style's palette with the user's colours on top. Lines, hover and pressed colours that were not set follow the
/// background and text colours, so changing just the background still gives a consistent bar.
pub(super) fn custom_pal(base: &Pal, o: [u32; 7]) -> Pal {
    let get = |i: usize, d: u32| if o[i] == u32::MAX { d } else { o[i] };
    let bg = get(0, base.bg);
    let text = get(5, base.text);
    let derive = o[0] != u32::MAX || o[5] != u32::MAX;
    Pal {
        bg,
        line: get(1, if derive { mix(bg, text, 0.12) } else { base.line }),
        hover: get(2, if derive { mix(bg, text, 0.07) } else { base.hover }),
        active: get(3, if derive { mix(bg, text, 0.12) } else { base.active }),
        accent: get(4, base.accent),
        text,
        dim: get(6, if derive { readable_dim(bg, text) } else { base.dim }),
    }
}

/// A derived dim colour that still reads on `bg`: the plain 55% mix fell to 2.5-4.2:1 for
/// mid-tone custom backgrounds, so step toward the text colour until WCAG AA (4.5:1).
/// An explicitly chosen dim colour is the user's and is not second-guessed.
fn readable_dim(bg: u32, text: u32) -> u32 {
    let mut t = 0.55f32;
    loop {
        let dim = mix(bg, text, t);
        if contrast(dim, bg) >= 4.5 || t >= 1.0 {
            return dim;
        }
        t = (t + 0.05).min(1.0);
    }
}

/// Names of the colours the user can set, in the order of `Pal`'s fields (bg, line, hover, active, accent, text, dim).
/// The macOS style's own settings, from %ProgramData%\WinRust\glass.txt (`name=value` lines, written by the Glass
/// The macOS style's light colours (light glass, dark text).
pub const MAC_LIGHT: Pal = Pal { bg: rgb(236, 238, 242), line: rgb(204, 206, 212), hover: rgb(224, 226, 231), active: rgb(212, 215, 221), accent: rgb(0, 122, 255), text: rgb(28, 28, 30), dim: rgb(98, 100, 108) };

pub const COLOR_NAMES: [&str; 7] = ["bg", "line", "hover", "active", "accent", "text", "dim"];

static COLORS: Cached<[u32; 7]> = Cached::new("colors.txt", [u32::MAX; 7]); // COLORREF, u32::MAX = the style's own

pub(super) fn read_colors() -> [u32; 7] {
    parse_colors(&read_file("colors.txt").unwrap_or_default())
}

/// `bg=RRGGBB` pairs, one per line or separated by `;` (colors.txt and the templates); unknown names and junk are skipped.
pub(super) fn parse_colors(text: &str) -> [u32; 7] {
    let mut o = [u32::MAX; 7];
    for l in text.split(['\n', ';']) {
        if let Some((k, v)) = l.split_once('=') {
            if let (Some(i), Ok(v)) = (COLOR_NAMES.iter().position(|n| *n == k.trim()), u32::from_str_radix(v.trim(), 16)) {
                if v <= 0xFFFFFF { o[i] = rgb((v >> 16) as u8, (v >> 8) as u8, v as u8); }
            }
        }
    }
    o
}

pub(super) fn colors_text(c: &[u32; 7], sep: &str) -> String {
    c.iter().enumerate().filter(|(_, v)| **v != u32::MAX).map(|(i, v)| format!("{}={:02X}{:02X}{:02X}{sep}", COLOR_NAMES[i], v & 255, (v >> 8) & 255, (v >> 16) & 255)).collect()
}

/// The user's colours (one per `COLOR_NAMES`, u32::MAX = not set), None when none is set. Re-read once a second.
pub fn custom_colors() -> Option<[u32; 7]> {
    if own::active().is_some() { return None; } // they were picked for the shared style
    if let Some(look) = windows_looks::active() {
        return look.colors.iter().any(|&v| v != u32::MAX).then_some(look.colors);
    }
    let c = COLORS.get(|t| parse_colors(t.unwrap_or_default()));
    c.iter().any(|v| *v != u32::MAX).then_some(c)
}

/// Sets colour `i` (COLORREF; None = back to the style's own) and tells the other WinRust windows to repaint.
pub fn try_set_custom_color(i: usize, c: Option<u32>) -> io::Result<()> {
    let mut cur = read_colors();
    cur[i] = c.unwrap_or(u32::MAX);
    save_colors(cur)
}

pub fn set_custom_color(i: usize, c: Option<u32>) {
    let _ = try_set_custom_color(i, c);
}

/// Back to the style's own colours and opacity.
pub fn try_reset_custom() -> io::Result<()> {
    save_colors([u32::MAX; 7])?;
    try_set_bar_opacity(100)
}

pub fn reset_custom() {
    let _ = try_reset_custom();
}

pub(super) fn save_colors(c: [u32; 7]) -> io::Result<()> {
    let text = colors_text(&c, "\n");
    let f = data_file("colors.txt").ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "ProgramData"))?;
    if !text.is_empty() || f.exists() {
        write_file("colors.txt", &text)?;
    }
    windows_looks::clear();
    COLORS.store(c);
    broadcast();
    Ok(())
}


/// A raised surface (a card, a tile): pure white on the light style, a step up from the background on the dark ones.
pub fn card() -> u32 {
    if crate::motion::high_contrast() {
        pal().bg // the contrast theme's window colour, no invented lift
    } else if style().light() {
        rgb(255, 255, 255)
    } else if style().smooth_family() {
        mix(pal().bg, pal().text, 0.09) // the glass capsule lifts a step more off the deep ground
    } else {
        mix(pal().bg, pal().text, 0.06)
    }
}

/// WCAG contrast ratio (1..21) between two COLORREFs.
pub fn contrast(a: u32, b: u32) -> f32 {
    let lum = |c: u32| {
        let part = |shift: u32| {
            let v = ((c >> shift) & 255) as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(0) + 0.7152 * part(8) + 0.0722 * part(16)
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Ink that reads on `fill`: whichever of white and near-black contrasts more. The old rule
/// (white on the Smooth/Mac/Ruby accents) put white on Smooth's teal at 1.5:1 and on Glow's
/// violet at 2.7:1; the bright accents take dark ink instead, navy/grey fills keep white.
pub fn readable_on(fill: u32) -> u32 {
    if contrast(rgb(255, 255, 255), fill) >= contrast(rgb(10, 10, 12), fill) { rgb(255, 255, 255) } else { rgb(10, 10, 12) }
}

/// Text and glyphs drawn on an accent fill.
pub fn on_accent() -> u32 {
    readable_on(pal().accent)
}

/// `a` moved toward `b` by `t` (0..1), per channel.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t.clamp(0.0, 1.0)).round() as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

/// The White road background over `r`: faceted ivory triangles, a few of them traced in gold.
/// Does nothing in the other styles. Needs GDI+ started (GdiplusStartup) by the program.
pub(super) fn invalidate_colors() {
    COLORS.invalidate();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_on_every_accent_and_dim_text_read_at_wcag_aa() {
        for (style, p) in ALL.into_iter().zip(&PALS).chain([(Style::Mac, &MAC_LIGHT)]) {
            assert!(contrast(readable_on(p.accent), p.accent) >= 4.5, "{} accent ink", style.name());
            let light_bg = contrast(p.bg, rgb(255, 255, 255)) < contrast(p.bg, rgb(0, 0, 0)); // not style.light(): Mac follows the machine setting
            let card = if light_bg { rgb(255, 255, 255) } else { mix(p.bg, p.text, if style.smooth_family() { 0.09 } else { 0.06 }) };
            for (what, ground) in [("bg", p.bg), ("card", card), ("hover", p.hover)] {
                assert!(contrast(p.dim, ground) >= 4.5, "{} dim on {what}: {:.2}", style.name(), contrast(p.dim, ground));
            }
            assert!(contrast(p.text, p.bg) >= 7.0, "{} text", style.name());
        }
        // the two that used to fail hardest: white was 1.5:1 / 2.7:1 on these accents
        assert_eq!(readable_on(rgb(94, 234, 212)), rgb(10, 10, 12));
        assert_eq!(readable_on(rgb(167, 139, 250)), rgb(10, 10, 12));
        assert_eq!(readable_on(rgb(0, 0, 128)), rgb(255, 255, 255));
    }

    #[test]
    fn a_derived_dim_colour_reads_on_any_custom_background() {
        // mid-tone backgrounds are where the plain 55% mix failed AA
        for bg in [rgb(90, 90, 96), rgb(128, 120, 110), rgb(70, 110, 130), rgb(200, 190, 170), rgb(20, 20, 24), rgb(245, 245, 245)] {
            for text in [rgb(255, 255, 255), rgb(0, 0, 0)] {
                if contrast(text, bg) < 4.5 {
                    continue; // the text itself does not read there; no dim can fix that
                }
                let dim = readable_dim(bg, text);
                assert!(contrast(dim, bg) >= 4.5, "dim on {bg:#x} toward {text:#x}: {:.2}", contrast(dim, bg));
            }
        }
        // an explicit dim colour is kept as chosen, a derived one is guarded
        let mut o = [u32::MAX; 7];
        o[0] = rgb(90, 90, 96);
        o[5] = rgb(255, 255, 255);
        assert!(contrast(custom_pal(&PALS[0], o).dim, o[0]) >= 4.5);
        o[6] = rgb(100, 100, 100);
        assert_eq!(custom_pal(&PALS[0], o).dim, rgb(100, 100, 100));
    }
}
