//! Pinned texts on disk: the one part of the history that survives a restart.
//! `%APPDATA%\topbar-clip-pins.txt` holds a JSON array of strings, in panel order.
//! Pinned images and everything unpinned stay in memory only, as before.
//!
//! A file that cannot be read or parsed is left exactly as it is — treated as "no pins"
//! for this run, and saves are held off too, so a later pin cannot overwrite whatever
//! might still be recoverable in it. Deleting or fixing the file by hand re-enables saving
//! on the next start.

use super::*;

const FILE: &str = "topbar-clip-pins.txt";
pub(super) const MAX_PINS: usize = 50;
pub(super) const MAX_PIN_BYTES: usize = 64 * 1024;
/// Far above `MAX_PINS` full-size pins even with JSON escaping; a bigger file is not ours.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

static LOADED: AtomicBool = AtomicBool::new(false);
/// The pins file existed but could not be read or parsed: never overwrite it this run.
static BLOCKED: AtomicBool = AtomicBool::new(false);

/// Puts the saved pins at the top of the history, in file order. Called once from `init`;
/// a text already in the history just becomes pinned instead of appearing twice.
pub(super) fn load_into() {
    if LOADED.swap(true, Ordering::SeqCst) {
        return;
    }
    let texts = load();
    if texts.is_empty() {
        return;
    }
    HIST.with_borrow_mut(|v| {
        // Pinned entries sort by descending `order`, so earlier file entries get larger ones,
        // above anything already here.
        let base = v.iter().map(|e| e.order).max().unwrap_or_default();
        let n = texts.len() as u64;
        for (i, s) in texts.into_iter().enumerate() {
            match v.iter_mut().find(|e| matches!(&e.content, Content::Text(t) if t == &s)) {
                Some(e) => e.pinned = true,
                None => v.push(Entry { content: Content::Text(s), pinned: true, protected: false, order: base + (n - i as u64) }),
            }
        }
        super::store::by_recency(v);
    });
}

fn load() -> Vec<String> {
    let path = crate::appdata_file(FILE);
    match std::fs::metadata(&path) {
        Ok(m) if m.len() > MAX_FILE_BYTES => return blocked(),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => return blocked(),
    }
    match std::fs::read_to_string(&path) {
        Ok(text) => decode(&text).unwrap_or_else(blocked),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => blocked(),
    }
}

fn blocked() -> Vec<String> {
    BLOCKED.store(true, Ordering::SeqCst);
    Vec::new()
}

/// The saved list, cleaned up: blanks, repeats, and anything over the caps are dropped.
/// `None` when the text is not a JSON array of strings at all (an empty file is no pins).
fn decode(text: &str) -> Option<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Some(Vec::new());
    }
    let raw: Vec<String> = serde_json::from_str(text).ok()?;
    let mut out: Vec<String> = Vec::new();
    for s in raw {
        // A login code never comes back from disk (Smooth 0.6): an old pins file
        // holding one drops it here, and the next save leaves it out for good.
        if s.trim().is_empty() || s.len() > MAX_PIN_BYTES || out.contains(&s) || crate::island::pure::extract_code(&s).is_some() {
            continue;
        }
        out.push(s);
        if out.len() == MAX_PINS {
            break;
        }
    }
    Some(out)
}

/// What `save` writes: pinned texts in panel order, capped. A pinned text over
/// `MAX_PIN_BYTES` (or past the first `MAX_PINS`) stays pinned for this run only.
fn pinned_texts(v: &[Entry]) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for e in v.iter().filter(|e| e.pinned) {
        if let Content::Text(s) = &e.content {
            // pinned for this run only: a text carrying a login code is never written
            if s.len() <= MAX_PIN_BYTES && !out.contains(&s.as_str()) && crate::island::pure::extract_code(s).is_none() {
                out.push(s);
                if out.len() == MAX_PINS {
                    break;
                }
            }
        }
    }
    out
}

/// Writes the pinned texts after a pin, remove, or clear. Atomic (temp file + rename),
/// so a crash mid-write keeps the previous list. Failures are silent: the pins still
/// work for this run, they just do not survive it.
pub(super) fn save(v: &[Entry]) {
    if BLOCKED.load(Ordering::SeqCst) {
        return;
    }
    if let Ok(json) = serde_json::to_string_pretty(&pinned_texts(v)) {
        let _ = winrust_common::style::write_atomic_bytes(&crate::appdata_file(FILE), (json + "\n").as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::pack::Packed;

    fn entry(content: Content, pinned: bool) -> Entry {
        Entry { content, pinned, protected: false, order: 0 }
    }

    #[test]
    fn pins_round_trip_through_json() {
        let v = vec![
            entry(Content::Text("first\nline".into()), true),
            entry(Content::Text("not pinned".into()), false),
            entry(Content::Image { dib: Packed::new(vec![0; 64]), thumb: vec![], w: 1, h: 1 }, true),
            entry(Content::Text("second".into()), true),
        ];
        let json = serde_json::to_string_pretty(&pinned_texts(&v)).unwrap();
        assert_eq!(decode(&json).unwrap(), ["first\nline", "second"]);
    }

    #[test]
    fn a_login_code_is_never_written_or_read_back() {
        let code = entry(Content::Text("Your verification code is 123456".into()), true);
        let plain = entry(Content::Text("123456".into()), true); // bare digits may be a PIN the user chose to keep
        assert_eq!(pinned_texts(&[code, plain]), ["123456"]);
        let json = serde_json::to_string(&vec!["验证码 654321，请勿泄露", "keep me"]).unwrap();
        assert_eq!(decode(&json).unwrap(), ["keep me"]);
    }

    #[test]
    fn a_broken_file_is_no_pins_not_an_error() {
        for s in ["", "  \n", "[]", "\u{feff}[]"] {
            assert_eq!(decode(s), Some(Vec::new()), "{s:?}");
        }
        for s in ["not json", "{\"a\":1}", "[1, 2]", "[\"ok\", 2]", "[\"ok\""] {
            assert_eq!(decode(s), None, "{s:?}");
        }
    }

    #[test]
    fn decode_drops_blanks_repeats_and_anything_over_the_caps() {
        let big = "x".repeat(MAX_PIN_BYTES + 1);
        let many: Vec<String> = (0..MAX_PINS + 5).map(|i| i.to_string()).collect();
        let json = serde_json::to_string(&many).unwrap();
        assert_eq!(decode(&json).unwrap().len(), MAX_PINS);
        let json = serde_json::to_string(&vec!["a", " ", "a", big.as_str(), "b"]).unwrap();
        assert_eq!(decode(&json).unwrap(), ["a", "b"]);
    }
}
