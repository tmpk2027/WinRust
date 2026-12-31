//! What a copied text looks like on its own — a colour, a link, a file path — so the card can
//! show a swatch, the site, or the file name under the preview. Display only: the entry itself
//! is never changed, and only a text that is nothing but the colour/link/path counts (a sentence
//! mentioning one stays plain text). Pure, no Windows calls, so it is tested on any host.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// COLORREF (`r | g << 8 | b << 16`), ready for `crate::fill`. An alpha written in the
    /// text (`#RRGGBBAA`, `rgba(..)`) is dropped: the swatch is opaque.
    Color(u32),
    Link,
    Path,
    Text,
}

/// Longer than this a copy is a document, not a colour/link/path; also keeps every paint cheap.
const MAX_BYTES: usize = 8192;

/// The text with surrounding whitespace and one pair of double quotes removed
/// (Explorer's "Copy as path" quotes what it copies).
fn bare(s: &str) -> &str {
    let t = s.trim();
    match t.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        Some(inner) => inner.trim(),
        None => t,
    }
}

pub(super) fn classify(s: &str) -> Kind {
    let t = bare(s);
    if t.is_empty() || t.len() > MAX_BYTES {
        return Kind::Text;
    }
    // A masked (sensitive) text is never classified: no swatch, host, or file name
    // derived from it may reach the panel, and it joins no category but "all".
    if mask_preview(t).is_some() {
        return Kind::Text;
    }
    if let Some(c) = hex_color(t).or_else(|| rgb_color(t)).or_else(|| hsl_color(t)) {
        return Kind::Color(c);
    }
    if link_parts(t).is_some() {
        Kind::Link
    } else if is_path(t) {
        Kind::Path
    } else {
        Kind::Text
    }
}

fn colorref(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}

/// `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` (alpha dropped).
fn hex_color(t: &str) -> Option<u32> {
    let hex = t.strip_prefix('#')?;
    if !matches!(hex.len(), 3 | 4 | 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some(match hex.len() {
        3 => colorref((v >> 8 & 15) * 17, (v >> 4 & 15) * 17, (v & 15) * 17),
        4 => colorref((v >> 12 & 15) * 17, (v >> 8 & 15) * 17, (v >> 4 & 15) * 17),
        6 => colorref(v >> 16, v >> 8 & 255, v & 255),
        _ => colorref(v >> 24, v >> 16 & 255, v >> 8 & 255),
    })
}

/// `rgb(r, g, b)` / `rgba(r, g, b, a)`, also the space-and-slash spelling `rgb(r g b / a)`.
/// Components are 0–255 or percentages; the alpha, when written, is checked and dropped.
fn rgb_color(t: &str) -> Option<u32> {
    let b = t.as_bytes();
    let inner = if b.get(..4).is_some_and(|p| p.eq_ignore_ascii_case(b"rgb(")) {
        &t[4..]
    } else if b.get(..5).is_some_and(|p| p.eq_ignore_ascii_case(b"rgba(")) {
        &t[5..]
    } else {
        return None;
    };
    let parts: Vec<&str> = inner.strip_suffix(')')?.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let mut rgb = [0u32; 3];
    for (dst, part) in rgb.iter_mut().zip(&parts) {
        *dst = component(part)?;
    }
    if let Some(alpha) = parts.get(3) {
        let (num, pct) = percent(alpha);
        let a: f32 = num.parse().ok()?;
        if !(0.0..=if pct { 100.0 } else { 1.0 }).contains(&a) {
            return None;
        }
    }
    Some(colorref(rgb[0], rgb[1], rgb[2]))
}

/// `hsl(h, s%, l%)` / `hsla(h, s%, l%, a)`, also the space-and-slash spelling.
/// Hue is degrees (a bare number, or `deg`/`grad`/`rad`/`turn`), saturation and
/// lightness must carry `%`; the alpha, when written, is checked and dropped.
fn hsl_color(t: &str) -> Option<u32> {
    let b = t.as_bytes();
    let inner = if b.get(..4).is_some_and(|p| p.eq_ignore_ascii_case(b"hsl(")) {
        &t[4..]
    } else if b.get(..5).is_some_and(|p| p.eq_ignore_ascii_case(b"hsla(")) {
        &t[5..]
    } else {
        return None;
    };
    let parts: Vec<&str> = inner.strip_suffix(')')?.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let hue = hue_degrees(parts[0])?;
    let sat = percent_only(parts[1])?;
    let light = percent_only(parts[2])?;
    if let Some(alpha) = parts.get(3) {
        let (num, pct) = percent(alpha);
        let a: f32 = num.parse().ok()?;
        if !(0.0..=if pct { 100.0 } else { 1.0 }).contains(&a) {
            return None;
        }
    }
    // The CSS hsl -> rgb conversion, channels rounded like a browser's.
    let c = (1.0 - (2.0 * light - 1.0).abs()) * sat;
    let x = c * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let m = light - c / 2.0;
    let (r, g, b) = match hue {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let ch = |v: f32| ((v + m) * 255.0).round() as u32;
    Some(colorref(ch(r), ch(g), ch(b)))
}

/// A hue as degrees in `0..360`: bare/`deg`, `grad` (400 a turn), `rad`, `turn`.
/// Negative and over-full turns wrap, as in CSS.
fn hue_degrees(part: &str) -> Option<f32> {
    let lower = part.to_ascii_lowercase();
    let (num, scale) = if let Some(n) = lower.strip_suffix("grad") {
        (n, 0.9)
    } else if let Some(n) = lower.strip_suffix("turn") {
        (n, 360.0)
    } else if let Some(n) = lower.strip_suffix("deg") {
        (n, 1.0)
    } else if let Some(n) = lower.strip_suffix("rad") {
        (n, 180.0 / std::f32::consts::PI)
    } else {
        (lower.as_str(), 1.0)
    };
    let v: f32 = num.parse().ok()?;
    v.is_finite().then(|| (v * scale).rem_euclid(360.0))
}

/// `50%` as `0.5`; a bare number is not a saturation/lightness.
fn percent_only(part: &str) -> Option<f32> {
    let v: f32 = part.strip_suffix('%')?.parse().ok()?;
    (0.0..=100.0).contains(&v).then_some(v / 100.0)
}

/// The normalized `#RRGGBB` of a colour text, for the card footer and search;
/// None for anything that is not (only) a colour.
pub(super) fn color_hex(s: &str) -> Option<String> {
    match classify(s) {
        Kind::Color(c) => Some(format!("#{:02X}{:02X}{:02X}", c & 255, c >> 8 & 255, c >> 16 & 255)),
        _ => None,
    }
}

fn percent(part: &str) -> (&str, bool) {
    match part.strip_suffix('%') {
        Some(num) => (num, true),
        None => (part, false),
    }
}

fn component(part: &str) -> Option<u32> {
    let (num, pct) = percent(part);
    let v: f32 = num.parse().ok()?;
    if pct {
        (0.0..=100.0).contains(&v).then(|| (v * 255.0 / 100.0).round() as u32)
    } else {
        (0.0..=255.0).contains(&v).then(|| v.round() as u32)
    }
}

/// `(host, came from a bare `www.`)` when `t` is one `http(s)://` or `www.` link and nothing else.
fn link_parts(t: &str) -> Option<(&str, bool)> {
    if t.chars().any(char::is_whitespace) {
        return None;
    }
    let b = t.as_bytes();
    let (rest, www) = if b.get(..7).is_some_and(|p| p.eq_ignore_ascii_case(b"http://")) {
        (&t[7..], false)
    } else if b.get(..8).is_some_and(|p| p.eq_ignore_ascii_case(b"https://")) {
        (&t[8..], false)
    } else if b.get(..4).is_some_and(|p| p.eq_ignore_ascii_case(b"www.")) {
        (&t[4..], true)
    } else {
        return None;
    };
    let hostport = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let hostport = hostport.rsplit('@').next().unwrap_or_default(); // userinfo, if any
    // An IPv6 literal keeps its colons inside brackets; anything else may carry a :port.
    let (host, port) = match hostport.strip_prefix('[').and_then(|h| h.split_once(']')) {
        Some((ip, after)) => (ip, after.strip_prefix(':').or_else(|| after.is_empty().then_some(""))?),
        None => match hostport.split_once(':') {
            Some((host, port)) => (host, port),
            None => (hostport, ""),
        },
    };
    if !port.bytes().all(|b| b.is_ascii_digit()) || host.is_empty() {
        return None;
    }
    if host.contains(':') {
        // Only the bracketed form above can still hold colons: an IPv6 literal.
        return (!www && host.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')).then_some((host, www));
    }
    let labels_ok = host.split('.').all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_'));
    // `www.` alone is not a site, and a bare word after a scheme is not a host either.
    let dotted = host.contains('.') || (!www && host.eq_ignore_ascii_case("localhost"));
    (labels_ok && dotted).then_some((host, www))
}

/// The site a link points at, for the card footer (`www.` and the port left off).
pub(super) fn link_host(s: &str) -> String {
    match link_parts(bare(s)) {
        Some((host, _)) => {
            let host = host.to_lowercase();
            host.strip_prefix("www.").unwrap_or(&host).to_string()
        }
        None => String::new(),
    }
}

/// A drive path (`C:\…`, `C:/…`) or a UNC path (`\\server\share\…`, which also covers the
/// `\\?\C:\…` and `\\.\…` spellings). Relative paths are not claimed: too much plain text
/// looks like one.
fn is_path(t: &str) -> bool {
    // The long-path prefix carries a `?` of its own; what follows it is an ordinary
    // drive path, or `UNC\server\share\…` for a network one.
    if let Some(rest) = t.strip_prefix(r"\\?\") {
        return match rest.strip_prefix(r"UNC\") {
            Some(unc) => is_path(&format!(r"\\{unc}")),
            None => is_path(rest),
        };
    }
    if t.chars().any(|c| matches!(c, '\n' | '\r' | '<' | '>' | '"' | '|' | '?' | '*')) {
        return false;
    }
    let b = t.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/') {
        return true;
    }
    if let Some(rest) = t.strip_prefix(r"\\") {
        let mut parts = rest.split('\\');
        let server = parts.next().unwrap_or_default();
        let share = parts.next().unwrap_or_default();
        return !server.is_empty() && !share.is_empty();
    }
    false
}

/// The last component of a path, for the card footer (a drive root stays `C:`).
pub(super) fn path_name(s: &str) -> String {
    let t = bare(s).trim_end_matches(['\\', '/']);
    t.rsplit(['\\', '/']).next().unwrap_or_default().to_string()
}

/// DeskBox-style sensitive masking for the card preview only: the entry itself is
/// kept verbatim and pastes the original; the preview just never shows a credential,
/// a long digit run (card / phone / id number) or a private key in the clear.
/// Returns the masked preview, or None for ordinary text. Pure.
pub(super) fn mask_preview(s: &str) -> Option<String> {
    let t = s.trim();
    let lower = t.to_lowercase();
    let labelled = ["password", "passwd", "密码", "密碼", "验证码", "驗證碼", "otp", "secret", "api key", "api_key", "access token", "private key", "begin rsa", "begin openssh", "begin ec", "begin pgp"]
        .iter().any(|k| lower.contains(k));
    let bearer = lower.starts_with("bearer ") && t.len() > 16;
    // longest run of digits allowing single spaces/dashes between groups
    let (mut run, mut best, mut last4) = (0usize, 0usize, String::new());
    for c in t.chars() {
        if c.is_ascii_digit() { run += 1; best = best.max(run); last4.push(c); if last4.len() > 4 { last4.remove(0); } }
        else if (c == ' ' || c == '-') && run > 0 { /* group separator: run continues */ }
        else { run = 0; }
    }
    if labelled || bearer {
        return Some("\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}".into());
    }
    if best >= 11 {
        return Some(format!("\u{2022}\u{2022}\u{2022}\u{2022} \u{2022}\u{2022}\u{2022}\u{2022} {last4}"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colours() {
        assert_eq!(classify("#f00"), Kind::Color(colorref(255, 0, 0)));
        assert_eq!(classify("  #0F8 "), Kind::Color(colorref(0, 255, 136)));
        assert_eq!(classify("#1a2B3c"), Kind::Color(colorref(0x1a, 0x2b, 0x3c)));
        assert_eq!(classify("#1a2b3c80"), Kind::Color(colorref(0x1a, 0x2b, 0x3c))); // alpha dropped
        assert_eq!(classify("#f008"), Kind::Color(colorref(255, 0, 0))); // #RGBA
        for s in ["#", "#12", "#12345", "#1234567", "#ggg", "fff", "# fff", "color: #fff;"] {
            assert_eq!(classify(s), Kind::Text, "{s}");
        }
    }

    #[test]
    fn rgb_colours() {
        assert_eq!(classify("rgb(255, 0, 128)"), Kind::Color(colorref(255, 0, 128)));
        assert_eq!(classify("RGBA(10,20,30,0.5)"), Kind::Color(colorref(10, 20, 30)));
        assert_eq!(classify("rgb(100% 0% 50% / 25%)"), Kind::Color(colorref(255, 0, 128)));
        assert_eq!(classify("rgb( 1 , 2 , 3 )"), Kind::Color(colorref(1, 2, 3)));
        for s in ["rgb(256,0,0)", "rgb(-1,0,0)", "rgb(1,2)", "rgb(1,2,3,4,5)", "rgba(1,2,3,2)", "rgb(1,2,3"] {
            assert_eq!(classify(s), Kind::Text, "{s}");
        }
    }

    #[test]
    fn hsl_colours() {
        assert_eq!(classify("hsl(0, 100%, 50%)"), Kind::Color(colorref(255, 0, 0)));
        assert_eq!(classify("HSLA(120, 100%, 25%, 0.5)"), Kind::Color(colorref(0, 128, 0)));
        assert_eq!(classify("hsl(240 100% 50% / 50%)"), Kind::Color(colorref(0, 0, 255)));
        assert_eq!(classify("hsl(0.5turn, 100%, 50%)"), Kind::Color(colorref(0, 255, 255)));
        assert_eq!(classify("hsl(-120deg, 100%, 50%)"), Kind::Color(colorref(0, 0, 255))); // wraps
        assert_eq!(classify("hsl(480, 100%, 50%)"), Kind::Color(colorref(0, 255, 0))); // wraps
        assert_eq!(classify("hsl(0, 0%, 50%)"), Kind::Color(colorref(128, 128, 128)));
        assert_eq!(color_hex("hsl(0,100%,50%)").as_deref(), Some("#FF0000"));
        assert_eq!(color_hex("hello"), None);
        for s in ["hsl(0,100,50)", "hsl(0,101%,50%)", "hsl(0,100%,-1%)", "hsl(x,100%,50%)", "hsla(0,100%,50%,2)", "hsl(0,100%)", "hsl(0,100%,50%,0.5,1)"] {
            assert_eq!(classify(s), Kind::Text, "{s}");
        }
    }

    #[test]
    fn masked_text_is_never_classified() {
        // Even a path/colour-looking sensitive text stays plain: nothing derived
        // from it (swatch, host, file name) may be shown or categorised.
        assert_eq!(classify(r"C:\passwords\vault.txt"), Kind::Text);
        assert_eq!(classify("password: #ff0000"), Kind::Text);
        assert_eq!(color_hex("secret #ff0000"), None);
    }

    #[test]
    fn links() {
        for s in ["https://example.com/path?q=1#top", "http://sub.example.co.uk", "HTTPS://EXAMPLE.COM", "www.example.com/a", "https://localhost:8080/x", "https://192.168.1.1/admin", "https://[::1]:8080/", "https://user@example.com/"] {
            assert_eq!(classify(s), Kind::Link, "{s}");
        }
        for s in ["https://", "https://example", "www.example", "www.", "ftp://example.com", "example.com", "see https://example.com", "https://exa mple.com", "https://example.com:port/"] {
            assert_eq!(classify(s), Kind::Text, "{s}");
        }
        assert_eq!(link_host("https://www.Example.com:8443/a?b"), "example.com");
        assert_eq!(link_host("www.example.com/a"), "example.com");
        assert_eq!(link_host("not a link"), "");
    }

    #[test]
    fn paths() {
        for s in [r"C:\Users\me\file.txt", "D:/work/project", r"\\server\share\file.txt", r"\\?\C:\long\path", "\"C:\\Program Files\\app.exe\""] {
            assert_eq!(classify(s), Kind::Path, "{s}");
        }
        for s in [r"C:file.txt", r"\Users\me", r"relative\path.txt", r"\\server", r"\\server\", "C:", r"C:\bad|name"] {
            assert_eq!(classify(s), Kind::Text, "{s}");
        }
        assert_eq!(path_name(r"C:\Users\me\file.txt"), "file.txt");
        assert_eq!(path_name(r"\\server\share\folder\"), "folder");
        assert_eq!(path_name(r"C:\"), "C:");
    }

    #[test]
    fn plain_text_stays_plain() {
        for s in ["", "   ", "hello world", "line one\nhttps://example.com", "#fff and #000"] {
            assert_eq!(classify(s), Kind::Text, "{s:?}");
        }
        assert_eq!(classify(&"x".repeat(MAX_BYTES + 1)), Kind::Text);
    }
    #[test]
    fn sensitive_previews_are_masked() {
        assert!(mask_preview("password: hunter2").is_some());
        assert!(mask_preview("验证码 123456").is_some());
        assert!(mask_preview("-----BEGIN RSA PRIVATE KEY-----").is_some());
        assert!(mask_preview("Bearer abcdefghijklmnop").is_some());
        let card = mask_preview("6222 0202 0011 2233").unwrap();
        assert!(card.ends_with("2233") && !card.contains("6222"));
        assert!(mask_preview("call me at noon").is_none());
        assert!(mask_preview("order 12345 shipped").is_none());
        assert!(mask_preview("#1a2b3c").is_none());
    }
}
