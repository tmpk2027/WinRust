//! Clipboard trash ("regret bin"): a removed or cleared entry lands here first instead of
//! vanishing, so it can be restored, purged for good, or emptied all at once. Newest first,
//! capped at `MAX_TRASH`. Texts persist in `%APPDATA%\topbar-clip-trash.txt` (JSON array,
//! newest first, same deal as the pins in `persist.rs`); images and over-long texts are
//! kept for this run only, exactly like pinned images.

use super::*;

const FILE: &str = "topbar-clip-trash.txt";
pub(super) const MAX_TRASH: usize = 50;
const MAX_TRASH_TEXT_BYTES: usize = 64 * 1024;
/// Far above `MAX_TRASH` full-size texts even with JSON escaping; a bigger file is not ours.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

thread_local! {
    pub(super) static TRASH: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

static LOADED: AtomicBool = AtomicBool::new(false);
/// The trash file existed but could not be read or parsed: never overwrite it this run.
static BLOCKED: AtomicBool = AtomicBool::new(false);

/// Is the panel showing the trash instead of the history?
pub(super) fn showing() -> bool {
    PANEL.with_borrow(|p| p.as_ref().is_some_and(|s| s.trash_view))
}

/// The list the panel is showing right now: history, or trash while its view is open.
pub(super) fn with_list<R>(f: impl FnOnce(&[Entry]) -> R) -> R {
    if showing() {
        return TRASH.with_borrow(|v| f(v));
    }
    let (filter, query) = PANEL.with_borrow(|p| p.as_ref().map_or((0, String::new()), |s| (s.filter, s.query.clone())));
    if filter == 0 && query.trim().is_empty() {
        HIST.with_borrow(|v| f(v))
    } else {
        // a filtered/searched view: clones for painting/layout only; actions map back through real_index
        let view: Vec<Entry> = HIST.with_borrow(|v| v.iter().filter(|e| in_filter(e, filter) && super::search::matches(e, &query)).cloned().collect());
        f(&view)
    }
}

/// The history index behind view index `idx` of the Ctrl+Tab filter (identity unfiltered / in the trash).
pub(super) fn real_index(idx: usize) -> usize {
    if showing() {
        return idx;
    }
    let (filter, query) = PANEL.with_borrow(|p| p.as_ref().map_or((0, String::new()), |s| (s.filter, s.query.clone())));
    if filter == 0 && query.trim().is_empty() {
        return idx;
    }
    HIST.with_borrow(|v| v.iter().enumerate().filter(|(_, e)| in_filter(e, filter) && super::search::matches(e, &query)).nth(idx).map_or(idx, |(i, _)| i))
}

pub(super) fn count() -> usize {
    TRASH.with_borrow(Vec::len)
}

/// Puts one deleted entry at the front of the trash. The same content already in there is
/// replaced, not doubled; past the cap the oldest entries fall off for good.
pub(super) fn bury(trash: &mut Vec<Entry>, entry: Entry) {
    trash.retain(|e| e.content != entry.content);
    trash.insert(0, entry);
    trash.truncate(MAX_TRASH);
    // Bound total image bytes like the history does, oldest images first.
    let mut total: usize = trash.iter().map(Entry::image_bytes).sum();
    while total > MAX_TOTAL_IMAGE_BYTES {
        if let Some(pos) = trash.iter().rposition(|e| matches!(e.content, Content::Image { .. })) {
            total -= trash[pos].image_bytes();
            trash.remove(pos);
        } else {
            break;
        }
    }
}

/// Buries everything "clear all" took out, keeping the newest of them at the front.
pub(super) fn bury_all(trash: &mut Vec<Entry>, removed: Vec<Entry>) {
    for entry in removed.into_iter().rev() {
        bury(trash, entry);
    }
}

/// Moves trash entry `idx` back into the history as the newest card (a restored pin goes
/// back on top, pin and protection as they were when deleted). If the same content is
/// already in the history, the trash copy just goes away and the flags merge into it.
pub(super) fn restore_into(hist: &mut Vec<Entry>, trash: &mut Vec<Entry>, idx: usize) -> bool {
    if idx >= trash.len() {
        return false;
    }
    let mut entry = trash.remove(idx);
    if let Some(old) = hist.iter_mut().find(|e| e.content == entry.content) {
        old.pinned |= entry.pinned;
        old.protected |= entry.protected;
        super::store::by_recency(hist);
        return true;
    }
    entry.order = hist.iter().map(|e| e.order).max().unwrap_or_default() + 1;
    hist.push(entry);
    super::store::by_recency(hist);
    super::store::trim(hist);
    true
}

/// Delete one history card into the trash. Returns false when `idx` is past the end.
pub(super) fn remove_to_trash(hist: &mut Vec<Entry>, idx: usize) -> bool {
    if idx >= hist.len() {
        return false;
    }
    let entry = hist.remove(idx);
    TRASH.with_borrow_mut(|t| bury(t, entry));
    save();
    true
}

/// "Clear all": ordinary history goes to the trash; pinned/protected cards stay, as before.
pub(super) fn clear_to_trash(hist: &mut Vec<Entry>) {
    let removed: Vec<Entry> = hist.extract_if(.., |e| !e.kept()).collect();
    if removed.is_empty() {
        return;
    }
    TRASH.with_borrow_mut(|t| bury_all(t, removed));
    save();
}

/// Restore trash entry `idx` into the history and save both files (a restored pin persists).
pub(super) fn restore(idx: usize) {
    let done = HIST.with_borrow_mut(|h| TRASH.with_borrow_mut(|t| restore_into(h, t, idx)));
    if done {
        save();
        HIST.with_borrow(|h| super::persist::save(h));
    }
}

/// Delete trash entry `idx` for good.
pub(super) fn purge(idx: usize) {
    TRASH.with_borrow_mut(|t| {
        if idx < t.len() {
            t.remove(idx);
        }
    });
    save();
}

/// Empty the whole trash for good.
pub(super) fn empty() {
    TRASH.with_borrow_mut(Vec::clear);
    save();
}

/// Loads the saved trash texts once, from `init`. Newest first, as saved.
pub(super) fn load_into() {
    if LOADED.swap(true, Ordering::SeqCst) {
        return;
    }
    let texts = load();
    if texts.is_empty() {
        return;
    }
    TRASH.with_borrow_mut(|t| {
        let n = texts.len() as u64;
        *t = texts.into_iter().enumerate().map(|(i, s)| Entry {
            content: Content::Text(s),
            pinned: false,
            protected: false,
            order: n - i as u64,
        }).collect();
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
/// `None` when the text is not a JSON array of strings at all (an empty file is no trash).
fn decode(text: &str) -> Option<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Some(Vec::new());
    }
    let raw: Vec<String> = serde_json::from_str(text).ok()?;
    let mut out: Vec<String> = Vec::new();
    for s in raw {
        if s.trim().is_empty() || s.len() > MAX_TRASH_TEXT_BYTES || out.contains(&s) {
            continue;
        }
        out.push(s);
        if out.len() == MAX_TRASH {
            break;
        }
    }
    Some(out)
}

/// What `save` writes: trash texts newest first, capped. Images and over-long texts stay
/// in the trash for this run only.
fn trash_texts(t: &[Entry]) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for e in t {
        if let Content::Text(s) = &e.content {
            if s.len() <= MAX_TRASH_TEXT_BYTES && !out.contains(&s.as_str()) {
                out.push(s);
                if out.len() == MAX_TRASH {
                    break;
                }
            }
        }
    }
    out
}

/// Writes the trash after every change. Atomic (temp file + rename), failures silent:
/// the trash still works for this run, it just does not survive it.
pub(super) fn save() {
    if BLOCKED.load(Ordering::SeqCst) {
        return;
    }
    TRASH.with_borrow(|t| {
        if let Ok(json) = serde_json::to_string_pretty(&trash_texts(t)) {
            let _ = winrust_common::style::write_atomic_bytes(&crate::appdata_file(FILE), (json + "\n").as_bytes());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Entry {
        Entry { content: Content::Text(s.into()), pinned: false, protected: false, order: 0 }
    }

    fn texts(v: &[Entry]) -> Vec<&str> {
        v.iter().map(|e| match &e.content { Content::Text(s) => s.as_str(), _ => "" }).collect()
    }

    #[test]
    fn bury_is_newest_first_deduped_and_capped() {
        let mut t = vec![];
        bury(&mut t, text("a"));
        bury(&mut t, text("b"));
        bury(&mut t, text("a"));
        assert_eq!(texts(&t), ["a", "b"]);
        for i in 0..MAX_TRASH + 10 {
            bury(&mut t, text(&i.to_string()));
        }
        assert_eq!(t.len(), MAX_TRASH);
        assert_eq!(texts(&t)[0], (MAX_TRASH + 9).to_string());
    }

    #[test]
    fn clear_buries_newest_first_and_restore_brings_it_back() {
        let mut hist = vec![];
        for s in ["one", "two", "three"] {
            super::store::push(&mut hist, Content::Text(s.into()));
        }
        let mut trash = vec![];
        let removed: Vec<Entry> = hist.extract_if(.., |e| !e.kept()).collect();
        bury_all(&mut trash, removed);
        assert!(hist.is_empty());
        assert_eq!(texts(&trash), ["three", "two", "one"]);
        assert!(restore_into(&mut hist, &mut trash, 1));
        assert_eq!(texts(&hist), ["two"]);
        assert_eq!(texts(&trash), ["three", "one"]);
        assert!(!restore_into(&mut hist, &mut trash, 9));
    }

    #[test]
    fn restore_merges_flags_instead_of_duplicating() {
        let mut hist = vec![text("x")];
        let mut pinned = text("x");
        pinned.pinned = true;
        let mut trash = vec![pinned];
        assert!(restore_into(&mut hist, &mut trash, 0));
        assert_eq!(hist.len(), 1);
        assert!(hist[0].pinned);
        assert!(trash.is_empty());
    }

    #[test]
    fn trash_texts_round_trip_and_broken_files_are_no_trash() {
        let t = vec![text("new\nline"), text("old")];
        let json = serde_json::to_string_pretty(&trash_texts(&t)).unwrap();
        assert_eq!(decode(&json).unwrap(), ["new\nline", "old"]);
        for s in ["", "[]", "\u{feff}[]"] {
            assert_eq!(decode(s), Some(Vec::new()), "{s:?}");
        }
        for s in ["not json", "{\"a\":1}", "[1]", "[\"ok\""] {
            assert_eq!(decode(s), None, "{s:?}");
        }
        let big = "x".repeat(MAX_TRASH_TEXT_BYTES + 1);
        let json = serde_json::to_string(&vec!["a", " ", "a", big.as_str(), "b"]).unwrap();
        assert_eq!(decode(&json).unwrap(), ["a", "b"]);
    }
}
