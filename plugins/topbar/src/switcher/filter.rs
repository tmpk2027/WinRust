//! Alt+Tab type-to-filter and number jump: the pure key/match rules (tested below) plus the bar-thread
//! snapshot they drive. The hook thread only decides (`decide`) and posts ALT_KEY; the list state lives
//! here on the bar thread (`ALL`/`QUERY`), while `SW` stays the filtered list it always was, so painting,
//! the mouse, closing a card and confirming need no filter awareness.

use super::*;

thread_local! {
    static ALL: RefCell<Vec<(HWND, String)>> = const { RefCell::new(Vec::new()) }; // every card at open, with its lower-case title/exe haystack
    static QUERY: RefCell<String> = const { RefCell::new(String::new()) }; // what was typed, lower-case
}

/// What the hook does with one key while the switcher is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Act {
    Pass,        // not ours: the shortcuts / the app behind keep it
    Eat,         // swallow, nothing else (the key-up of an owned key)
    Post,        // swallow and post ALT_KEY with the vk (typing, Backspace, Esc-clear, a digit jump)
    Cycle(bool), // Tab / arrows: ALT_TAB, true = backwards
    CloseSel,    // Delete: ALT_UP 2
    Confirm,     // Enter: ALT_UP 0 with the menu mask, as before
    Cancel,      // Esc with no query: ALT_UP 1
    AltUp(bool), // Alt released; true = sticky (something was typed): stay open, only mask the release
}

/// One key while switching: the act, and the query length / sticky flag after it. The hook keeps both in
/// atomics, so a digit knows jump-vs-type from its own count even before the bar has applied the last
/// letter. Ctrl/Win held means the typing keys are not ours (shortcuts, AltGr); the navigation keys the
/// switcher always owned stay owned. `shift` is only Tab's direction.
pub(crate) fn decide(vk: u32, down: bool, qlen: usize, sticky: bool, ctrl_win: bool, shift: bool) -> (Act, usize, bool) {
    if matches!(vk as u16, VK_LMENU | VK_RMENU | VK_MENU) {
        return match (down, sticky) {
            (true, _) => (Act::Pass, qlen, sticky), // Alt pressed again (sticky): the Tab after it cycles
            (false, true) => (Act::AltUp(true), qlen, sticky),
            (false, false) => (Act::AltUp(false), 0, false),
        };
    }
    let typing = typed_char(vk).is_some() || vk == VK_BACK as u32;
    if !down {
        let owned = typing || matches!(vk as u16, VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_DELETE | VK_RETURN | VK_ESCAPE);
        return (if owned && !ctrl_win { Act::Eat } else { Act::Pass }, qlen, sticky);
    }
    match vk as u16 {
        VK_ESCAPE if qlen > 0 => (Act::Post, 0, sticky), // first Esc clears the query, the next one cancels
        VK_ESCAPE => (Act::Cancel, 0, false),
        VK_RETURN => (Act::Confirm, 0, false),
        VK_DELETE => (Act::CloseSel, qlen, sticky),
        VK_LEFT | VK_UP => (Act::Cycle(true), qlen, sticky),
        VK_RIGHT | VK_DOWN => (Act::Cycle(false), qlen, sticky),
        VK_TAB if !ctrl_win => (Act::Cycle(shift), qlen, sticky),
        VK_BACK if !ctrl_win => (Act::Post, qlen.saturating_sub(1), sticky),
        _ if typing && !ctrl_win => {
            // 1-9 with an empty query jump straight to that card (the bar confirms if it exists, and
            // nothing sticks if it does not); anything else typed joins the query and sticks it open
            if qlen == 0 && jump_digit(vk).is_some() { (Act::Post, 0, sticky) } else { (Act::Post, qlen + 1, true) }
        }
        _ => (Act::Pass, qlen, sticky),
    }
}

/// The character a key types into the query: a letter, a digit (top row or numpad) or a space.
fn typed_char(vk: u32) -> Option<char> {
    match vk {
        0x41..=0x5A => char::from_u32(vk + 32),        // A-Z, lowered: titles are matched lower-case
        0x30..=0x39 => char::from_u32(vk),             // top-row digits
        0x60..=0x69 => char::from_u32(vk - 0x30),      // numpad digits
        _ if vk == VK_SPACE as u32 => Some(' '),
        _ => None,
    }
}

/// The card a digit key jumps to, 1-9 on the top row or the numpad (0 only ever types).
fn jump_digit(vk: u32) -> Option<usize> {
    match vk {
        0x31..=0x39 => Some((vk - 0x30) as usize),
        0x61..=0x69 => Some((vk - 0x60) as usize),
        _ => None,
    }
}

/// The windows whose haystack contains the query, in snapshot order; an empty query keeps them all.
fn matching<W: Copy>(all: &[(W, String)], query: &str) -> Vec<W> {
    all.iter().filter(|(_, hay)| hay.contains(query)).map(|&(w, _)| w).collect()
}

/// The selection after a refilter: the first match while typing, else the window that was selected
/// before (Backspace / Esc-clear must not yank the pick away), else the first card.
fn pick<W: PartialEq>(list: &[W], keep: Option<&W>, first: bool) -> usize {
    if first { 0 } else { keep.and_then(|k| list.iter().position(|w| w == k)).unwrap_or(0) }
}

/// The switcher opened on `wins`: snapshot them all with a lower-case title/exe haystack and clear the
/// query. The hook's atomics are left alone: they were reset when the last session closed, or they
/// already count a key typed while this open was still queued, which then applies to the fresh query.
pub(super) unsafe fn snapshot(wins: &[HWND]) {
    QUERY.with_borrow_mut(|q| q.clear());
    ALL.set(wins.iter().map(|&w| {
        let exe = exe_of(w); // lower-case full path, cached
        let name = exe.rsplit('\\').next().unwrap_or("");
        (w, format!("{}\n{}", win_title(w).to_lowercase(), name))
    }).collect());
}

/// The session is over (or never opened): no snapshot, no query, and the hook's counters back to rest.
pub(super) fn clear() {
    ALL.with_borrow_mut(|a| a.clear());
    QUERY.with_borrow_mut(|q| q.clear());
    SW_STICKY.store(false, Relaxed);
    SW_QLEN.store(0, Relaxed);
}

/// A window went away while the switcher is open: out of the snapshot too, so a later refilter
/// cannot bring its card back. The shown list is `sw_remove_window`'s own business.
pub(super) fn forget(w: HWND) {
    ALL.with_borrow_mut(|a| a.retain(|&(x, _)| x != w));
}

pub(super) fn query() -> String {
    QUERY.with_borrow(|q| q.clone())
}

/// The switcher window's size for its cards: with a query typed there is a strip under the cards for
/// the query pill, and width for the pill when no card matches and the grid is empty.
pub(super) fn size(w: i32, h: i32) -> (i32, i32) {
    if QUERY.with_borrow(|q| q.is_empty()) { (w, h) } else { (w.max(sc(320)), h + sc(44)) }
}

/// Rebuild the shown list from the snapshot and the query, then lay the cards out again.
unsafe fn refilter(first: bool) {
    let keep = SW.with_borrow(|(v, i)| v.get(*i).copied());
    let q = query();
    let list = ALL.with_borrow(|a| matching(a, &q));
    let sel = pick(&list, keep.as_ref(), first);
    SW.set((list, sel));
    let sw = SWWND.get();
    sw_layout(sw);
    InvalidateRect(sw, null(), 0);
}

/// ALT_KEY on the bar thread: one typed key the hook posted while switching. A digit with an empty
/// query confirms its card at once, like a click (Alt masked so its release opens no menu); an
/// out-of-range digit does nothing and the switcher stays open. No match is an empty list: Enter and
/// the Alt release then fall back to the origin window in `alt_done`, as a cancel does.
pub(crate) unsafe fn sw_key(wp: usize) {
    let sw = SWWND.get();
    if IsWindowVisible(sw) == 0 {
        return; // queued behind the close that already happened
    }
    let vk = wp as u32;
    if vk == VK_ESCAPE as u32 {
        QUERY.with_borrow_mut(|q| q.clear());
        refilter(false);
        return;
    }
    if vk == VK_BACK as u32 {
        QUERY.with_borrow_mut(|q| { q.pop(); });
        refilter(false);
        return;
    }
    if let Some(n) = jump_digit(vk).filter(|_| QUERY.with_borrow(|q| q.is_empty())) {
        if SW.with_borrow(|(v, _)| n <= v.len()) {
            SW.with_borrow_mut(|(_, i)| *i = n - 1);
            SWITCHING.store(false, Relaxed);
            if GetAsyncKeyState(VK_MENU as i32) < 0 {
                keys(&[0xE8]); // Alt is still down: its release must not open the menu bar of the app we switch to
            }
            alt_done(false);
        }
        return;
    }
    if let Some(c) = typed_char(vk) {
        QUERY.with_borrow_mut(|q| if q.len() < 64 { q.push(c) });
        refilter(true);
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, decide, jump_digit, matching, pick, typed_char};

    // vk codes as numbers: A 0x41, Z 0x5A, 0-9 0x30-0x39, numpad 0x60-0x69, space 0x20, back 0x08,
    // tab 0x09, enter 0x0D, esc 0x1B, left 0x25, delete 0x2E, alt 0x12 / 0xA4
    #[test]
    fn typing_sticks_and_counts() {
        assert_eq!(decide(0x43, true, 0, false, false, false), (Act::Post, 1, true)); // c
        assert_eq!(decide(0x20, true, 0, false, false, false), (Act::Post, 1, true)); // space
        assert_eq!(decide(0x30, true, 0, false, false, false), (Act::Post, 1, true)); // 0 only types
        assert_eq!(decide(0x43, true, 2, true, false, false), (Act::Post, 3, true));
    }

    #[test]
    fn a_digit_jumps_only_with_an_empty_query() {
        assert_eq!(decide(0x33, true, 0, false, false, false), (Act::Post, 0, false)); // 3: jump, no stick
        assert_eq!(decide(0x63, true, 0, false, false, false), (Act::Post, 0, false)); // numpad 3
        assert_eq!(decide(0x33, true, 1, true, false, false), (Act::Post, 2, true)); // typed: joins the query
        assert_eq!(jump_digit(0x39), Some(9));
        assert_eq!(jump_digit(0x69), Some(9));
        assert_eq!(jump_digit(0x30), None);
        assert_eq!(jump_digit(0x60), None);
    }

    #[test]
    fn backspace_and_esc_unwind_the_query_first() {
        assert_eq!(decide(0x08, true, 2, true, false, false), (Act::Post, 1, true));
        assert_eq!(decide(0x08, true, 0, false, false, false), (Act::Post, 0, false)); // eaten, never reaches the app
        assert_eq!(decide(0x1B, true, 2, true, false, false), (Act::Post, 0, true)); // clear, still sticky
        assert_eq!(decide(0x1B, true, 0, true, false, false), (Act::Cancel, 0, false)); // then cancel
        assert_eq!(decide(0x1B, true, 0, false, false, false), (Act::Cancel, 0, false));
    }

    #[test]
    fn alt_release_confirms_only_until_something_was_typed() {
        assert_eq!(decide(0xA4, false, 0, false, false, false), (Act::AltUp(false), 0, false));
        assert_eq!(decide(0xA4, false, 1, true, false, false), (Act::AltUp(true), 1, true));
        assert_eq!(decide(0x12, true, 1, true, false, false), (Act::Pass, 1, true)); // Alt again: Tab cycles next
        assert_eq!(decide(0x0D, true, 1, true, false, false), (Act::Confirm, 0, false)); // Enter always confirms
    }

    #[test]
    fn ctrl_or_win_keeps_the_typing_keys() {
        assert_eq!(decide(0x43, true, 0, false, true, false), (Act::Pass, 0, false)); // Ctrl+C / Win+C / AltGr
        assert_eq!(decide(0x33, true, 0, false, true, false), (Act::Pass, 0, false));
        assert_eq!(decide(0x08, true, 1, true, true, false), (Act::Pass, 1, true));
        assert_eq!(decide(0x09, true, 0, false, true, false), (Act::Pass, 0, false)); // Win+Tab still toggles the grid
        assert_eq!(decide(0x0D, true, 0, false, true, false), (Act::Confirm, 0, false)); // owned keys stay owned
    }

    #[test]
    fn navigation_cycles_and_key_ups_are_eaten() {
        assert_eq!(decide(0x09, true, 0, false, false, false), (Act::Cycle(false), 0, false));
        assert_eq!(decide(0x09, true, 0, false, false, true), (Act::Cycle(true), 0, false));
        assert_eq!(decide(0x25, true, 1, true, false, false), (Act::Cycle(true), 1, true));
        assert_eq!(decide(0x2E, true, 1, true, false, false), (Act::CloseSel, 1, true));
        assert_eq!(decide(0x43, false, 1, true, false, false), (Act::Eat, 1, true));
        assert_eq!(decide(0x43, false, 0, false, true, false), (Act::Pass, 0, false));
        assert_eq!(decide(0x70, true, 0, false, false, false), (Act::Pass, 0, false)); // F1 is not ours
    }

    #[test]
    fn typed_chars_are_lower_case_letters_digits_and_space() {
        assert_eq!(typed_char(0x41), Some('a'));
        assert_eq!(typed_char(0x5A), Some('z'));
        assert_eq!(typed_char(0x35), Some('5'));
        assert_eq!(typed_char(0x65), Some('5'));
        assert_eq!(typed_char(0x60), Some('0'));
        assert_eq!(typed_char(0x20), Some(' '));
        assert_eq!(typed_char(0x09), None);
        assert_eq!(typed_char(0xBD), None); // '-' does not type (yet)
    }

    #[test]
    fn matching_is_a_substring_of_title_or_exe() {
        let all = [(1, "inbox - mail\nthunderbird.exe".to_string()), (2, "notes\nnotepad.exe".to_string()), (3, "mail settings\nmsedge.exe".to_string())];
        assert_eq!(matching(&all, "mail"), [1, 3]);
        assert_eq!(matching(&all, "note"), [2]); // title and exe both hit the same card once
        assert_eq!(matching(&all, "edge"), [3]);
        assert_eq!(matching(&all, ""), [1, 2, 3]);
        assert_eq!(matching(&all, "zzz"), Vec::<i32>::new());
    }

    #[test]
    fn pick_takes_the_first_match_typing_and_keeps_the_pick_unwinding() {
        assert_eq!(pick(&[10, 20, 30], Some(&30), true), 0);
        assert_eq!(pick(&[10, 20, 30], Some(&30), false), 2);
        assert_eq!(pick(&[10, 20, 30], Some(&99), false), 0);
        assert_eq!(pick(&[10, 20, 30], None, false), 0);
        assert_eq!(pick::<i32>(&[], Some(&10), false), 0);
    }
}
