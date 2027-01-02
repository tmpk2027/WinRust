//! The new names of a batch rename, all worked out and checked before the first file is touched.
use super::has_invalid_name_chars;
use std::{collections::HashSet, path::{Path, PathBuf}};

pub(super) struct Item { pub path: PathBuf, pub dir: bool }

/// Letter case of the name without its extension.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Case { #[default] Keep, Lower, Upper, Title }

impl Case {
    pub fn next(self) -> Self { match self { Case::Keep => Case::Lower, Case::Lower => Case::Upper, Case::Upper => Case::Title, Case::Title => Case::Keep } }
    fn apply(self, stem: &str) -> String {
        match self {
            Case::Keep => stem.into(),
            Case::Lower => stem.to_lowercase(),
            Case::Upper => stem.to_uppercase(),
            Case::Title => { // every word: first letter up, the rest down ("my PHOTO-2" -> "My Photo-2")
                let mut word = false;
                stem.chars().flat_map(|c| {
                    let first = c.is_alphanumeric() && !word;
                    word = c.is_alphanumeric();
                    if first { c.to_uppercase().collect() } else if word { c.to_lowercase().collect() } else { vec![c] }
                }).collect()
            }
        }
    }
}

/// " (1)", " (2)"... at the end of the name, or padded: start 7, 3 digits -> " (007)", " (008)".
#[derive(Clone, Copy)]
pub(super) struct Numbering { pub start: u32, pub pad: usize }

/// Every rule at once, applied in this order: base name, find and replace, case, prefix and suffix,
/// numbering, extension. An empty field (or `Case::Keep`, no numbering) leaves that part alone;
/// `ext: Some("")` takes the extension off, `Some("txt")` puts that one on (folders keep theirs).
#[derive(Default)]
pub(super) struct Rules<'a> {
    pub base: &'a str, // replaces the name without its extension; empty keeps each item's own
    pub find: &'a str, pub with: &'a str, // plain text, in the name without its extension
    pub prefix: &'a str, pub suffix: &'a str,
    pub case: Case,
    pub ext: Option<&'a str>,
    pub number: Option<Numbering>,
}

impl Rules<'_> {
    fn idle(&self) -> bool {
        self.base.trim().is_empty() && self.find.is_empty() && self.prefix.is_empty() && self.suffix.is_empty()
            && self.case == Case::Keep && self.ext.is_none() && self.number.is_none()
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Problem {
    Bad { old: String, new: String }, // not a name Windows can use
    Twice(String), // two items would get this name
    Taken(String), // something that is not renamed has this name
    Nested(String), // inside a folder that is renamed too: its path changes under it
}

/// (old, new) of the items whose name changes, and the first reason not to go on.
#[derive(Default)]
pub(super) struct Plan { pub pairs: Vec<(PathBuf, PathBuf)>, pub problem: Option<Problem> }

pub(super) fn name_of(p: &Path) -> String { p.file_name().unwrap_or_default().to_string_lossy().into_owned() }

/// One key for all spellings that are the same file to Windows: it folds letter by letter ("ß" is not "ss").
pub(super) fn key(p: &Path) -> String {
    p.to_string_lossy().chars().map(|c| {
        let mut up = c.to_uppercase();
        match (up.next(), up.next()) { (Some(u), None) => u, _ => c }
    }).collect()
}

/// (name, extension with its dot); a folder and ".gitignore" have none.
pub(super) fn split(name: &str, dir: bool) -> (&str, &str) {
    match name.rfind('.') { Some(dot) if !dir && dot > 0 => name.split_at(dot), _ => (name, "") }
}

/// Windows refuses such a name, or silently makes another one of it ("a." is "a", "NUL.txt" is no file at all).
fn bad_name(name: &str) -> bool {
    let device = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let numbered = |d: &str| ["COM", "LPT"].iter().any(|p| d.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n.contains(|c| "123456789¹²³".contains(c))));
    name.is_empty() || name.ends_with(['.', ' ']) || has_invalid_name_chars(name) || name.encode_utf16().count() > 255
        || ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&device.as_str()) || numbered(&device)
}

/// `taken`: the `key` of everything in the items' folders, the items too.
pub(super) fn plan(items: &[Item], rules: &Rules, taken: &HashSet<String>) -> Plan {
    let mut out = Plan::default();
    if rules.idle() { return out; } // nothing typed yet
    let mut bad = None;
    let mut results = Vec::with_capacity(items.len());
    for (i, it) in items.iter().enumerate() {
        let old = name_of(&it.path);
        let (stem, ext) = split(&old, it.dir);
        let mut stem = if rules.base.trim().is_empty() { stem.to_string() } else { rules.base.trim().to_string() };
        if !rules.find.is_empty() { stem = stem.replace(rules.find, rules.with); }
        stem = format!("{}{}{}", rules.prefix, rules.case.apply(&stem), rules.suffix);
        if let Some(n) = rules.number { stem = format!("{stem} ({:0pad$})", u64::from(n.start) + i as u64, pad = n.pad); }
        let ext = match (it.dir, rules.ext) {
            (false, Some("")) => String::new(),
            (false, Some(e)) => format!(".{e}"),
            _ => ext.to_string(),
        };
        let new = format!("{stem}{ext}");
        if new == old { results.push(it.path.clone()); continue; }
        // an old name like "a." (made by another system) would reach the file "a" instead
        if bad.is_none() && (stem.trim().is_empty() || bad_name(&new) || bad_name(&old)) { bad = Some(Problem::Bad { old, new: new.clone() }); }
        let to = it.path.with_file_name(new);
        results.push(to.clone());
        out.pairs.push((it.path.clone(), to));
    }
    let moving: HashSet<String> = out.pairs.iter().map(|(from, _)| key(from)).collect();
    let nested = || out.pairs.iter().find(|(from, _)| from.ancestors().skip(1).any(|p| moving.contains(&key(p)))).map(|(from, _)| Problem::Nested(name_of(from)));
    let twice = || { let mut seen = HashSet::new(); results.iter().find(|p| !seen.insert(key(p))).map(|p| Problem::Twice(name_of(p))) };
    let in_use = || out.pairs.iter().map(|(_, to)| (to, key(to))).find(|(_, k)| taken.contains(k) && !moving.contains(k)).map(|(to, _)| Problem::Taken(name_of(to)));
    out.problem = bad.or_else(nested).or_else(twice).or_else(in_use);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> Vec<Item> { names.iter().map(|n| Item { path: Path::new("d").join(n), dir: false }).collect() }
    fn run(items: &[Item], rules: Rules, others: &[&str]) -> Plan {
        let taken = items.iter().map(|i| key(&i.path)).chain(others.iter().map(|n| key(&Path::new("d").join(n)))).collect();
        plan(items, &rules, &taken)
    }
    fn names(p: &Plan) -> Vec<String> { p.pairs.iter().map(|(_, to)| name_of(to)).collect() }
    fn number(base: &str) -> Rules<'_> { Rules { base, number: Some(Numbering { start: 1, pad: 0 }), ..Default::default() } }
    fn replace<'a>(find: &'a str, with: &'a str) -> Rules<'a> { Rules { find, with, ..Default::default() } }

    #[test]
    fn numbers_follow_the_list_and_keep_every_extension() {
        let mut items = files(&["z.jpg", "a.tar.gz", "README", ".gitignore"]);
        items.push(Item { path: "d/v1.2".into(), dir: true });
        let p = run(&items, number("trip"), &[]);
        assert_eq!(names(&p), ["trip (1).jpg", "trip (2).gz", "trip (3)", "trip (4)", "trip (5)"]);
        assert_eq!(p.problem, None);
    }

    #[test]
    fn find_and_replace_leaves_extensions_and_other_names_alone() {
        let p = run(&files(&["txt a.txt", "b.txt", "a txt.TXT"]), replace("txt", "doc"), &[]);
        assert_eq!(p.pairs, [("d/txt a.txt".into(), "d/doc a.txt".into()), ("d/a txt.TXT".into(), PathBuf::from("d/a doc.TXT"))]);
        assert_eq!(p.problem, None);
        assert_eq!(names(&run(&files(&["a.b.txt"]), replace(".", "_"), &[])), ["a_b.txt"]); // plain text, no pattern
    }

    #[test]
    fn nothing_typed_or_nothing_found_is_an_empty_plan() {
        for rules in [Rules::default(), replace("", "x"), replace("q", "x"), Rules { with: "x", ..Default::default() }] {
            let p = run(&files(&["a.txt", "b.txt"]), rules, &[]);
            assert!(p.pairs.is_empty() && p.problem.is_none());
        }
    }

    #[test]
    fn every_rule_at_once_in_order() {
        // base, then replace in it, case, prefix/suffix around it, padded numbering, new extension
        let rules = Rules { base: "my photo", find: "photo", with: "PIC", case: Case::Title, prefix: "2027-", suffix: "_raw",
            ext: Some("jpg"), number: Some(Numbering { start: 7, pad: 3 }) };
        let p = run(&files(&["a.PNG", "b"]), rules, &[]);
        assert_eq!(names(&p), ["2027-My Pic_raw (007).jpg", "2027-My Pic_raw (008).jpg"]);
        assert_eq!(p.problem, None);
        // without a base the same rules work on each item's own name
        let own = Rules { find: "IMG_", with: "", case: Case::Lower, prefix: "trip-", suffix: "-edit", ext: Some("webp"),
            number: Some(Numbering { start: 0, pad: 2 }), ..Default::default() };
        assert_eq!(names(&run(&files(&["IMG_Cat.JPG", "IMG_DOG.png"]), own, &[])), ["trip-cat-edit (00).webp", "trip-dog-edit (01).webp"]);
    }

    #[test]
    fn case_prefix_suffix_and_extension_alone() {
        let items = files(&["my PHOTO-2.JPG", "already.txt"]);
        assert_eq!(names(&run(&items, Rules { case: Case::Title, ..Default::default() }, &[])), ["My Photo-2.JPG", "Already.txt"]);
        assert_eq!(names(&run(&items, Rules { case: Case::Upper, ..Default::default() }, &[])), ["MY PHOTO-2.JPG", "ALREADY.txt"]);
        assert_eq!(names(&run(&items, Rules { prefix: "x-", suffix: "-y", ..Default::default() }, &[])), ["x-my PHOTO-2-y.JPG", "x-already-y.txt"]);
        assert_eq!(names(&run(&items, Rules { ext: Some(""), ..Default::default() }, &[])), ["my PHOTO-2", "already"]);
        assert_eq!(names(&run(&items, Rules { ext: Some("tar.gz"), ..Default::default() }, &[])), ["my PHOTO-2.tar.gz", "already.tar.gz"]);
        // a folder and a dotfile: the extension rule leaves the folder, a dotfile only gains one
        let mut mixed = files(&[".gitignore"]);
        mixed.push(Item { path: "d/v1.2".into(), dir: true });
        assert_eq!(names(&run(&mixed, Rules { ext: Some("txt"), ..Default::default() }, &[])), [".gitignore.txt"]);
        assert!(run(&mixed, Rules { ext: Some(""), ..Default::default() }, &[]).pairs.is_empty());
        // numbering wider than the padding is not cut, and a prefix can rescue an emptied name
        let wide = Rules { number: Some(Numbering { start: 999, pad: 2 }), ..Default::default() };
        assert_eq!(names(&run(&files(&["a", "b"]), wide, &[])), ["a (999)", "b (1000)"]);
        assert_eq!(names(&run(&files(&["x.txt"]), Rules { find: "x", prefix: "p", ..Default::default() }, &[])), ["p.txt"]);
    }

    #[test]
    fn names_windows_cannot_use_are_refused() {
        for with in ["a/b", "a:b", "a?", "", " "] {
            assert!(matches!(run(&files(&["x.txt", "y.txt"]), replace("x", with), &[]).problem, Some(Problem::Bad { .. })), "{with:?}");
        }
        for with in ["con", "NUL", "Com1", "lpt²", "aux"] {
            assert!(matches!(run(&files(&["x.txt", "y.txt"]), replace("x", with), &[]).problem, Some(Problem::Bad { .. })), "{with:?}");
        }
        for (old, with) in [("ax", "."), ("ax", " "), ("ax", "..")] { // no extension after them: Windows would drop them
            assert!(matches!(run(&files(&[old, "y"]), replace("x", with), &[]).problem, Some(Problem::Bad { .. })), "{with:?}");
        }
        for rules in [Rules { prefix: "a/", ..Default::default() }, Rules { suffix: "?", ..Default::default() },
            Rules { ext: Some("t/x"), ..Default::default() }, Rules { ext: Some("txt "), ..Default::default() }] {
            assert!(matches!(run(&files(&["x.txt", "y.txt"]), rules, &[]).problem, Some(Problem::Bad { .. })));
        }
        for name in ["concert", "com", "com10", "nul1", "a.con", ".net"] { assert!(!bad_name(name), "{name}"); }
        assert!(bad_name("con .txt") && bad_name(&"n".repeat(256)) && !bad_name(&"n".repeat(255)));
        // the old name reaches another file: "a." is "a" to Windows
        assert!(matches!(run(&files(&["a.", "b"]), number("n"), &[]).problem, Some(Problem::Bad { .. })));
    }

    #[test]
    fn two_equal_results_are_refused_whatever_their_case() {
        assert_eq!(run(&files(&["a1.txt", "A.TXT"]), replace("1", ""), &[]).problem, Some(Problem::Twice("A.TXT".into())));
        assert_eq!(run(&files(&["xé.txt", "É.txt"]), replace("x", ""), &[]).problem, Some(Problem::Twice("É.txt".into())));
        assert_eq!(run(&files(&["1ß.txt", "ss.txt"]), replace("1", ""), &[]).problem, None);
        // a base name without numbering, and a prefix onto a taken name, are refused the same way
        assert!(matches!(run(&files(&["a.txt", "b.txt"]), Rules { base: "same", ..Default::default() }, &[]).problem, Some(Problem::Twice(_))));
        assert_eq!(run(&files(&["a.txt", "b.txt"]), Rules { prefix: "x", ..Default::default() }, &["XA.TXT"]).problem, Some(Problem::Taken("xa.txt".into())));
    }

    #[test]
    fn a_name_in_use_is_refused_unless_its_owner_is_renamed_too() {
        assert_eq!(run(&files(&["a.txt", "b.txt"]), number("n"), &["N (2).txt"]).problem, Some(Problem::Taken("n (2).txt".into())));
        let swap = run(&files(&["n (2).txt", "n (1).txt"]), number("n"), &["other.txt"]);
        assert_eq!((names(&swap), swap.problem), (vec!["n (1).txt".to_string(), "n (2).txt".into()], None));
        let case = run(&files(&["photo.txt", "b.txt"]), replace("photo", "Photo"), &[]);
        assert_eq!((names(&case), case.problem), (vec!["Photo.txt".to_string()], None));
    }

    #[test]
    fn the_same_name_in_two_folders_is_no_conflict_but_a_renamed_folder_and_its_file_are() {
        let item = |p: &str, dir| Item { path: p.into(), dir };
        let apart = [item("d/one/xa", false), item("d/two/xa", false)];
        assert_eq!(plan(&apart, &replace("x", ""), &HashSet::new()).problem, None);
        let nested = [item("d/x", true), item("d/x/xa", false)];
        assert_eq!(plan(&nested, &replace("x", "y"), &HashSet::new()).problem, Some(Problem::Nested("xa".into())));
        assert_eq!(plan(&nested, &replace("a", "b"), &HashSet::new()).problem, None); // the folder keeps its name
    }
}
