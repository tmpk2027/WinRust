//! Everything-style query syntax, parsed from the already-lowercase terms: plain words are ANDed, `a|b` is OR,
//! `!term` is NOT, `*`/`?` glob the whole name, and `ext:`/`path:`/`file:`/`folder:`/`size:`/`dm:`/`sort:` filter
//! or order the hits. An unknown `xxx:` prefix (or a value that does not parse) stays a plain word, so old searches
//! keep working. Pure logic: the caller supplies local time, this file only decides what matches.
use crate::search::contains_ci;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Sort {
    SizeDesc,
    SizeAsc,
    DmDesc,
    DmAsc,
    NameAsc,
    NameDesc,
}

impl Sort {
    pub(crate) fn needs_meta(self) -> bool {
        !matches!(self, Sort::NameAsc | Sort::NameDesc)
    }
}

#[derive(Default, Debug)]
pub(crate) struct Query {
    groups: Vec<Vec<String>>,     // each group: one of its alternatives must be in the name
    nots: Vec<Vec<String>>,       // no alternative of a group may be in the name
    exts: Vec<Vec<String>>,       // the extension must be in every set
    not_exts: Vec<Vec<String>>,
    pub(crate) paths: Vec<String>,
    pub(crate) not_paths: Vec<String>,
    pub(crate) kind: Option<bool>, // Some(true) = folders only, Some(false) = files only
    sizes: Vec<(u64, u64)>,        // inclusive byte ranges
    dms: Vec<(i64, i64)>,          // modified-time ranges, local naive seconds, [lo, hi)
    pub(crate) sort: Option<Sort>,
    pub(crate) plain: bool, // only old-style terms: the caller keeps its original fast path untouched
    pub(crate) rank_term: String,
}

impl Query {
    /// `now_local` is local wall-clock time as naive Unix seconds (UTC seconds plus the zone offset).
    pub(crate) fn parse(terms: &[String], now_local: i64) -> Query {
        let mut q = Query { plain: true, ..Query::default() };
        for term in join_or(terms) {
            q.add(&term, now_local);
        }
        q.rank_term = q.groups.iter().flatten().map(|a| literal(a)).filter(|a| !a.is_empty())
            .max_by_key(|a| a.len()).unwrap_or_default();
        q
    }

    fn add(&mut self, term: &str, now_local: i64) {
        let (neg, body) = match term.strip_prefix('!').filter(|b| !b.is_empty()) {
            Some(b) => (true, b),
            None => (false, term),
        };
        if neg {
            self.plain = false;
        }
        let Some((key, value)) = body.split_once(':') else {
            return self.name_group(body, neg);
        };
        let handled = match (key, neg) {
            ("ext", _) if !value.is_empty() => {
                let set: Vec<String> = value.split([';', ',']).map(|e| e.trim_start_matches('.').to_string()).filter(|e| !e.is_empty()).collect();
                if set.is_empty() { false } else { if neg { &mut self.not_exts } else { &mut self.exts }.push(set); true }
            }
            ("path", _) if !value.is_empty() => {
                if neg { &mut self.not_paths } else { &mut self.paths }.push(value.replace('/', "\\"));
                true
            }
            ("file" | "folder", false) => {
                self.kind = Some(key == "folder");
                if !value.is_empty() { self.name_group(value, false); }
                true
            }
            ("size", false) => parse_size(value).is_some_and(|r| { self.sizes.push(r); true }),
            ("dm", false) => parse_dm(value, now_local).is_some_and(|r| { self.dms.push(r); true }),
            ("sort", false) => match value {
                "size" | "size-desc" => { self.sort = Some(Sort::SizeDesc); true }
                "size-asc" => { self.sort = Some(Sort::SizeAsc); true }
                "dm" | "dm-desc" | "date" => { self.sort = Some(Sort::DmDesc); true }
                "dm-asc" | "date-asc" => { self.sort = Some(Sort::DmAsc); true }
                "name" | "name-asc" => { self.sort = Some(Sort::NameAsc); true }
                "name-desc" => { self.sort = Some(Sort::NameDesc); true }
                _ => false,
            },
            _ => false,
        };
        if handled {
            self.plain = false;
        } else {
            self.name_group(body, neg); // unknown prefix or bad value: a plain word, as before
        }
    }

    fn name_group(&mut self, body: &str, neg: bool) {
        let alts: Vec<String> = body.split('|').filter(|a| !a.is_empty()).map(String::from).collect();
        if alts.is_empty() {
            return;
        }
        // Old semantics only: a plain word, or one leading `*` anchoring a suffix (`*.txt`).
        let old_style = alts.len() == 1 && !alts[0].contains('?') && match alts[0].strip_prefix('*') {
            Some(rest) => !rest.is_empty() && !rest.contains('*'),
            None => !alts[0].contains('*'),
        };
        if neg || !old_style {
            self.plain = false;
        }
        if neg { &mut self.nots } else { &mut self.groups }.push(alts);
    }

    /// Name and extension only; `path:` is checked by the caller once a name hit is known.
    pub(crate) fn name_matches(&self, name: &str) -> bool {
        let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
        self.groups.iter().all(|g| g.iter().any(|a| pat_matches(name, a)))
            && self.nots.iter().all(|g| !g.iter().any(|a| pat_matches(name, a)))
            && self.exts.iter().all(|set| set.iter().any(|e| ext.eq_ignore_ascii_case(e)))
            && self.not_exts.iter().all(|set| !set.iter().any(|e| ext.eq_ignore_ascii_case(e)))
    }

    pub(crate) fn needs_meta(&self) -> bool {
        self.kind.is_some() || !self.sizes.is_empty() || !self.dms.is_empty()
    }

    /// `mtime_local` is the modified time in the same naive local seconds `parse` was given.
    pub(crate) fn meta_ok(&self, is_dir: bool, size: u64, mtime_local: i64) -> bool {
        self.kind.is_none_or(|folder| folder == is_dir)
            && self.sizes.iter().all(|&(lo, hi)| (lo..=hi).contains(&size))
            && self.dms.iter().all(|&(lo, hi)| (lo..hi).contains(&mtime_local))
    }
}

/// `a | b` typed with spaces means the same as `a|b`.
fn join_or(terms: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(terms.len());
    let mut joining = false;
    for t in terms {
        if t == "|" {
            joining = !out.is_empty();
        } else if joining {
            if let Some(last) = out.last_mut() {
                last.push('|');
                last.push_str(t);
            }
            joining = false;
        } else {
            out.push(t.clone());
        }
    }
    out
}

/// The longest literal run of a pattern: what ranking should look for in a name (`rep*` ranks by `rep`).
fn literal(pat: &str) -> String {
    pat.split(['*', '?']).max_by_key(|s| s.len()).unwrap_or_default().to_string()
}

fn pat_matches(name: &str, pat: &str) -> bool {
    if !pat.contains(['*', '?']) {
        return contains_ci(name, pat);
    }
    if name.is_ascii() {
        // a non-ASCII literal in the pattern can never match an ASCII name
        !pat.bytes().any(|b| b >= 0x80) && glob(name.as_bytes(), pat.as_bytes(), |a, b| a.eq_ignore_ascii_case(&b))
    } else {
        let h: Vec<u32> = name.to_lowercase().chars().map(u32::from).collect();
        let p: Vec<u32> = pat.chars().map(u32::from).collect();
        glob(&h, &p, |a, b| a == b)
    }
}

/// Whole-string glob: `*` any run (empty too), `?` exactly one unit. Iterative, with one backtrack point.
fn glob<T: Copy>(h: &[T], p: &[T], eq: impl Fn(T, T) -> bool) -> bool where u32: From<T> {
    let (star, ques) = (b'*' as u32, b'?' as u32); // u32::from would infer T here
    let (mut hi, mut pi, mut back, mut retry) = (0usize, 0usize, usize::MAX, 0usize);
    while hi < h.len() {
        if pi < p.len() && (u32::from(p[pi]) == ques || eq(h[hi], p[pi])) {
            hi += 1;
            pi += 1;
        } else if pi < p.len() && u32::from(p[pi]) == star {
            back = pi;
            retry = hi;
            pi += 1;
        } else if back != usize::MAX {
            pi = back + 1;
            retry += 1;
            hi = retry;
        } else {
            return false;
        }
    }
    while pi < p.len() && u32::from(p[pi]) == star {
        pi += 1;
    }
    pi == p.len()
}

/// `>10mb`, `<1kb`, `1mb..100mb`, `empty`, or a bare `10mb` (that whole megabyte bucket; `=10mb` is exact).
fn parse_size(v: &str) -> Option<(u64, u64)> {
    if v == "empty" {
        return Some((0, 0));
    }
    if let Some((a, b)) = v.split_once("..") {
        let (lo, _) = size_value(a)?;
        let (hi, _) = size_value(b)?;
        return Some((lo.min(hi), lo.max(hi)));
    }
    for (op, rest) in [(">=", v.strip_prefix(">=")), ("<=", v.strip_prefix("<=")), (">", v.strip_prefix('>')),
        ("<", v.strip_prefix('<')), ("=", v.strip_prefix('='))] {
        if let Some(rest) = rest {
            let (n, _) = size_value(rest)?;
            return Some(match op {
                ">=" => (n, u64::MAX),
                ">" => (n.saturating_add(1), u64::MAX),
                "<=" => (0, n),
                "<" => (0, n.saturating_sub(1)),
                _ => (n, n),
            });
        }
    }
    let (n, unit) = size_value(v)?;
    Some((n, n.saturating_add(unit - 1)))
}

fn size_value(v: &str) -> Option<(u64, u64)> {
    let cut = v.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(v.len());
    let (num, unit) = v.split_at(cut);
    let unit = match unit {
        "" | "b" => 1,
        "k" | "kb" => 1 << 10,
        "m" | "mb" => 1 << 20,
        "g" | "gb" => 1 << 30,
        "t" | "tb" => 1 << 40,
        _ => return None,
    };
    let n: f64 = num.parse().ok()?;
    (n.is_finite() && n >= 0.0).then(|| ((n * unit as f64).round() as u64, unit))
}

/// `today`, `yesterday`, `last7days`, `2026-01-01`, `2026-01-01..2026-12-31`, `>2026-01-01`, `<2026-01-01`.
fn parse_dm(v: &str, now_local: i64) -> Option<(i64, i64)> {
    const DAY: i64 = 86_400;
    let today = now_local.div_euclid(DAY) * DAY;
    match v {
        "today" => return Some((today, today + DAY)),
        "yesterday" => return Some((today - DAY, today)),
        "last7days" | "lastweek" => return Some((today - 6 * DAY, today + DAY)),
        "last30days" | "lastmonth" => return Some((today - 29 * DAY, today + DAY)),
        _ => {}
    }
    if let Some((a, b)) = v.split_once("..") {
        let (lo, hi) = (parse_date(a)?, parse_date(b)?);
        return Some((lo.min(hi), lo.max(hi) + DAY));
    }
    for (op, rest) in [(">=", v.strip_prefix(">=")), ("<=", v.strip_prefix("<=")), (">", v.strip_prefix('>')), ("<", v.strip_prefix('<'))] {
        if let Some(rest) = rest {
            let d = parse_date(rest)?;
            return Some(match op {
                ">=" => (d, i64::MAX),
                ">" => (d + DAY, i64::MAX),
                "<=" => (i64::MIN, d + DAY),
                _ => (i64::MIN, d),
            });
        }
    }
    let d = parse_date(v)?;
    Some((d, d + DAY))
}

/// `2026-01-01` (or with `/`) as naive local seconds at that midnight.
fn parse_date(v: &str) -> Option<i64> {
    let mut it = v.split(['-', '/']);
    let (y, m, d) = (it.next()?.parse::<i64>().ok()?, it.next()?.parse::<u32>().ok()?, it.next()?.parse::<u32>().ok()?);
    if it.next().is_some() || !(1970..=2100).contains(&y) || !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
        return None;
    }
    Some(days_from_civil(y, m, d) * 86_400)
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        _ => 28,
    }
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub(crate) fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + d as i64 - 1 - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> Query {
        // 2026-12-27 12:00 local, naive
        let now = days_from_civil(2026, 12, 27) * 86_400 + 43_200;
        Query::parse(&s.split_whitespace().map(String::from).collect::<Vec<_>>(), now)
    }

    #[test]
    fn plain_terms_stay_plain_and_syntax_does_not() {
        for s in ["report", "report txt", "*.mp3", "hello!", "calc:1"] {
            assert!(q(s).plain, "{s}");
        }
        for s in ["a|b", "!tmp", "rep*", "rep?rt", "ext:txt", "size:>1mb", "dm:today", "file:", "sort:size", "path:docs"] {
            assert!(!q(s).plain, "{s}");
        }
        assert!(q("size:banana").plain && q("sort:banana").plain && q("dm:banana").plain, "bad values fall back to words");
    }

    #[test]
    fn or_not_and_glob_match_names() {
        assert!(q("cat|dog").name_matches("hotdog.txt") && q("cat|dog").name_matches("Cat.png"));
        assert!(!q("cat|dog").name_matches("bird.txt"));
        assert!(q("cat | dog").name_matches("dog.txt"), "spaced OR");
        assert!(q("report !final").name_matches("report draft.txt"));
        assert!(!q("report !final").name_matches("Report Final.txt"));
        assert!(q("rep*txt").name_matches("Report.TXT") && !q("rep*txt").name_matches("report.txt.bak"));
        assert!(q("rep?rt").name_matches("report") && !q("rep?rt").name_matches("reprt"));
        assert!(q("*.mp3").name_matches("Song.MP3") && !q("*.mp3").name_matches("song.mp3.txt"));
        assert!(q("报告*").name_matches("报告2026.txt") && q("报告?").name_matches("报告A"));
        assert_eq!(q("ext:txt report").rank_term, "report");
        assert_eq!(q("rep*").rank_term, "rep");
    }

    #[test]
    fn ext_and_kind_and_path_parse() {
        let query = q("ext:txt;md,log");
        assert!(query.name_matches("a.TXT") && query.name_matches("b.md") && !query.name_matches("c.png"));
        assert!(!q("!ext:txt").name_matches("a.txt") && q("!ext:txt").name_matches("a.png"));
        assert_eq!(q("file:").kind, Some(false));
        assert_eq!(q("folder:docs").kind, Some(true));
        assert!(q("folder:docs").name_matches("my docs"));
        assert_eq!(q("path:users/docs !path:temp").paths, ["users\\docs"]);
        assert_eq!(q("path:users/docs !path:temp").not_paths, ["temp"]);
    }

    #[test]
    fn size_ranges() {
        let big = q("size:>10mb");
        assert!(big.meta_ok(false, 11 << 20, 0) && !big.meta_ok(false, 10 << 20, 0));
        assert!(q("size:<1kb").meta_ok(false, 1023, 0) && !q("size:<1kb").meta_ok(false, 1024, 0));
        let mid = q("size:1mb..100mb");
        assert!(mid.meta_ok(false, 50 << 20, 0) && !mid.meta_ok(false, 101 << 20, 0));
        assert!(q("size:empty").meta_ok(false, 0, 0) && !q("size:empty").meta_ok(false, 1, 0));
        assert!(q("size:10mb").meta_ok(false, (10 << 20) + 5, 0), "bare size is that bucket");
        assert!(!q("size:=10mb").meta_ok(false, (10 << 20) + 5, 0));
        assert!(q("size:>=1.5gb").meta_ok(false, 2 << 30, 0));
    }

    #[test]
    fn dm_ranges() {
        let at = |y, m, d| days_from_civil(y, m, d) * 86_400 + 3600;
        assert!(q("dm:today").meta_ok(false, 0, at(2026, 12, 27)));
        assert!(!q("dm:today").meta_ok(false, 0, at(2026, 12, 26)));
        assert!(q("dm:yesterday").meta_ok(false, 0, at(2026, 12, 26)));
        assert!(q("dm:last7days").meta_ok(false, 0, at(2026, 12, 21)));
        assert!(!q("dm:last7days").meta_ok(false, 0, at(2026, 12, 20)));
        let year = q("dm:2026-01-01..2026-12-31");
        assert!(year.meta_ok(false, 0, at(2026, 12, 31)) && !year.meta_ok(false, 0, at(2027, 1, 1)));
        assert!(q("dm:2026-01-01").meta_ok(false, 0, at(2026, 1, 1)));
        assert!(!q("dm:>2026-01-01").meta_ok(false, 0, at(2026, 1, 1)));
        assert!(q("dm:<2026-01-01").meta_ok(false, 0, at(2025, 12, 31)));
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 12, 27), 20_814);
    }

    #[test]
    fn sort_parses_and_needs_meta_only_for_size_and_date() {
        assert_eq!(q("sort:size").sort, Some(Sort::SizeDesc));
        assert_eq!(q("sort:size-asc").sort, Some(Sort::SizeAsc));
        assert_eq!(q("sort:dm").sort, Some(Sort::DmDesc));
        assert_eq!(q("sort:name").sort, Some(Sort::NameAsc));
        assert!(Sort::SizeDesc.needs_meta() && !Sort::NameAsc.needs_meta());
        assert!(q("file:").needs_meta() && !q("ext:txt").needs_meta());
    }
}
