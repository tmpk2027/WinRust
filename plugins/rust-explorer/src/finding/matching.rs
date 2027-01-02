//! How a search text matches a name: wildcards and the folder-search syntax.

/// True when the search text asks for wildcard matching: `*` (any run of characters) or `?` (one character).
pub(super) fn has_wildcards(q: &str) -> bool {
    q.contains(['*', '?'])
}

/// Case-insensitive wildcard match for file names: `*` is any run of characters (also none), `?` is exactly one
/// character; every other character is literal. Used when the search text has `*` or `?`, like Windows search.
struct Wildcard {
    pattern: Vec<char>,
    name: Vec<char>,
}

impl Wildcard {
    fn new(pattern: &str) -> Self {
        Self { pattern: pattern.chars().flat_map(char::to_lowercase).collect(), name: Vec::new() }
    }

    fn matches(&mut self, name: &str) -> bool {
        self.name.clear();
        self.name.extend(name.chars().flat_map(char::to_lowercase));
        matches_chars(&self.name, &self.pattern)
    }
}

/// Folder search speaks the same syntax as whole-drive search: space = AND, `a|b` = OR, `!term` excludes,
/// `ext:txt;md`, `file:` / `folder:`, `path:docs`, wildcards; `sort:` is ignored here (the list sorts itself).
/// A name is found by the name shown (a mojibake name repaired) and by its real name alike.
pub(super) fn matcher(q: &str) -> impl FnMut(&str) -> bool {
    let (mut w, q) = (has_wildcards(q).then(|| Wildcard::new(q)), q.to_string());
    move |name| {
        let shown = winrust_common::mojibake::display_name(name);
        match &mut w { Some(w) => w.matches(name) || w.matches(&shown), None => name.to_lowercase().contains(&q) || shown.to_lowercase().contains(&q) }
    }
}
pub(super) fn syntax_match(q: &str, name: &str, is_dir: bool, parent: &str) -> bool {
    let lower = name.to_lowercase();
    let shown = winrust_common::mojibake::display_name(name).to_lowercase();
    let has = |rest: &str| lower.contains(rest) || shown.contains(rest);
    q.split_whitespace().all(|term| {
        let (neg, term) = term.strip_prefix('!').map_or((false, term), |t| (true, t));
        let hit = term.split('|').any(|alt| {
            if let Some(exts) = alt.strip_prefix("ext:") { return !is_dir && exts.split(';').any(|e| lower.rsplit('.').next() == Some(e.trim_start_matches('.')) && lower.contains('.')); }
            if let Some(rest) = alt.strip_prefix("file:") { return !is_dir && (rest.is_empty() || has(rest)); }
            if let Some(rest) = alt.strip_prefix("folder:") { return is_dir && (rest.is_empty() || has(rest)); }
            if let Some(rest) = alt.strip_prefix("path:") { return parent.to_lowercase().contains(rest) || winrust_common::mojibake::display_name(parent).to_lowercase().contains(rest); }
            if alt.starts_with("sort:") { return true; }
            if has_wildcards(alt) { Wildcard::new(alt).matches(name) || Wildcard::new(alt).matches(&shown) } else { has(alt) }
        });
        hit != neg
    })
}

#[cfg(test)]
pub(super) fn wildcard_match(name: &str, pattern: &str) -> bool {
    Wildcard::new(pattern).matches(name)
}

#[test]
fn a_mojibake_name_is_found_by_its_repaired_and_real_names() {
    assert!(syntax_match("游戏", "娓告垙", true, r"D:\") && syntax_match("娓告", "娓告垙", true, r"D:\"));
    assert!(syntax_match("folder:游戏", "娓告垙", true, r"D:\") && !syntax_match("动画", "娓告垙", true, r"D:\"));
    assert!(matcher("游戏")("娓告垙"));
}

#[test]
fn wildcard_reuses_buffer_across_different_length_names() {
    let mut wildcard = Wildcard::new("*??.TXT");
    assert!(wildcard.matches("long-name.txt"));
    assert!(!wildcard.matches("\u{97f3}.txt"));
    assert!(wildcard.matches("\u{130}.txt")); // lowercase expands to i and a combining dot
    assert!(!wildcard.matches("a.txt"));
}

fn matches_chars(n: &[char], p: &[char]) -> bool {
    let (mut ni, mut pi) = (0usize, 0usize);
    let mut star: Option<usize> = None; // the last `*` seen, to retry the rest from the next character
    let mut mark = 0usize;
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            ni += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' { pi += 1; }
    pi == p.len()
}

