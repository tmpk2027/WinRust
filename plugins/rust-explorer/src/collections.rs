//! Virtual collections: named lists of files and folders that stay where they are.
//! A collection holds only references (full paths) in `%APPDATA%\WinRust\collections.txt`;
//! adding, removing, renaming or deleting a collection never moves or deletes the originals.
//! The pure list logic is injected with the path-spelling rules, like the shelf, and unit-tested;
//! the store owns the text file, the menus live in `menus/collections_menu.rs`, and the list
//! itself is shown the way search hits are (full paths in the rows).
use std::{env, fs, io::{self, Write}, path::{Path, PathBuf}};

const HEADER: &str = "# WinRust collections v1";
const MAX_COLLECTIONS: usize = 64;
const MAX_ITEMS: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Collection { pub(crate) name: String, pub(crate) items: Vec<PathBuf> }

// ---------- pure logic: no Windows, no filesystem ----------

/// A name the file can hold and the list can show: trimmed, one line, no tab, not too long.
pub(crate) fn valid_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty() && name.chars().count() <= 64 && !name.contains(['\t', '\n', '\r']))
        .then(|| name.to_string())
}

fn find<'a>(all: &'a mut [Collection], name: &str) -> Option<&'a mut Collection> {
    all.iter_mut().find(|c| c.name.eq_ignore_ascii_case(name))
}

/// The file's text as collections. A foreign file reads empty; a newer version is refused
/// rather than silently mangled. Duplicate names merge into the first, items dedupe.
fn decode(
    text: &str,
    normalize: impl Fn(&Path) -> Option<PathBuf>,
    same: impl Fn(&Path, &Path) -> bool,
) -> io::Result<Vec<Collection>> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    match lines.next() {
        Some(HEADER) => {}
        Some(line) if line.starts_with("# WinRust collections") => {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Unsupported collections file version"));
        }
        _ => return Ok(Vec::new()),
    }
    let mut all: Vec<Collection> = Vec::new();
    let mut current: Option<usize> = None;
    for line in lines {
        if let Some(name) = line.strip_prefix("C\t").and_then(valid_name) {
            current = Some(match all.iter().position(|c| c.name.eq_ignore_ascii_case(&name)) {
                Some(i) => i,
                None if all.len() < MAX_COLLECTIONS => { all.push(Collection { name, items: Vec::new() }); all.len() - 1 }
                None => continue,
            });
        } else if let (Some(i), Some(path)) = (current, line.strip_prefix("I\t")) {
            if let Some(path) = normalize(Path::new(path)) {
                let items = &mut all[i].items;
                if items.len() < MAX_ITEMS && !items.iter().any(|p| same(p, &path)) { items.push(path); }
            }
        }
    }
    Ok(all)
}

fn encode(all: &[Collection]) -> String {
    let mut out = format!("{HEADER}\r\n");
    for c in all {
        out.push_str(&format!("C\t{}\r\n", c.name));
        for p in &c.items { out.push_str(&format!("I\t{}\r\n", p.display())); }
    }
    out
}

/// `paths` joined onto collection `name` (created when missing), duplicates dropped.
/// Returns how many were newly added; None when the name is unusable or the caps are hit.
fn add_to(
    all: &mut Vec<Collection>, name: &str, paths: &[PathBuf],
    normalize: impl Fn(&Path) -> Option<PathBuf>, same: impl Fn(&Path, &Path) -> bool,
) -> Option<usize> {
    let name = valid_name(name)?;
    if find(all, &name).is_none() {
        if all.len() >= MAX_COLLECTIONS { return None; }
        all.push(Collection { name: name.clone(), items: Vec::new() });
    }
    let items = &mut find(all, &name)?.items;
    let mut added = 0;
    for path in paths {
        let Some(path) = normalize(path) else { continue };
        if items.len() >= MAX_ITEMS { break; }
        if !items.iter().any(|p| same(p, &path)) { items.push(path); added += 1; }
    }
    Some(added)
}

/// Only the references go; the files themselves are never touched.
fn remove_from(all: &mut [Collection], name: &str, paths: &[PathBuf], same: impl Fn(&Path, &Path) -> bool) -> usize {
    let Some(c) = find(all, name) else { return 0 };
    let before = c.items.len();
    c.items.retain(|p| !paths.iter().any(|x| same(p, x)));
    before - c.items.len()
}

fn rename_in(all: &mut [Collection], old: &str, new: &str) -> bool {
    let Some(new) = valid_name(new) else { return false };
    if all.iter().any(|c| c.name.eq_ignore_ascii_case(&new) && !c.name.eq_ignore_ascii_case(old)) { return false; }
    match find(all, old) { Some(c) => { c.name = new; true } None => false }
}

/// The items in name order, saved: the order the collection opens in until a column sort.
fn sort_in(all: &mut [Collection], name: &str) -> bool {
    let Some(c) = find(all, name) else { return false };
    c.items.sort_by_key(|p| p.file_name().map_or_else(|| p.to_string_lossy().to_lowercase(), |n| n.to_string_lossy().to_lowercase()));
    true
}

// ---------- store: the text file, one edit at a time ----------

fn file() -> io::Result<PathBuf> {
    env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"WinRust\collections.txt"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA is not available"))
}

fn read(file: &Path) -> io::Result<Vec<Collection>> {
    match fs::read_to_string(file) {
        Ok(text) => decode(&text, crate::pins::normalize, crate::pins::same_path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn write_all(file: &Path, all: &[Collection]) -> io::Result<()> {
    fs::create_dir_all(file.parent().expect("settings directory"))?;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        let mut out = fs::File::create(&temp)?;
        out.write_all(encode(all).as_bytes())?;
        drop(out);
        fs::rename(&temp, file) // readers see either the complete old file or the complete new one
    })();
    if result.is_err() { let _ = fs::remove_file(temp); }
    result
}

/// Reads under the shared edit lock (the Quick access lock), lets `change` edit, writes back atomically.
fn update<R>(change: impl FnOnce(&mut Vec<Collection>) -> R) -> io::Result<R> {
    let file = file()?;
    let _guard = crate::pins::EditLock::acquire()?;
    let mut all = read(&file)?;
    let out = change(&mut all);
    write_all(&file, &all)?;
    Ok(out)
}

pub(crate) fn list() -> io::Result<Vec<Collection>> { file().and_then(|f| read(&f)) }

pub(crate) fn items(name: &str) -> io::Result<Option<Vec<PathBuf>>> {
    Ok(list()?.into_iter().find(|c| c.name.eq_ignore_ascii_case(name)).map(|c| c.items))
}

pub(crate) fn add(name: &str, paths: &[PathBuf]) -> io::Result<Option<usize>> {
    update(|all| add_to(all, name, paths, crate::pins::normalize, crate::pins::same_path))
}

pub(crate) fn create(name: &str) -> io::Result<bool> {
    update(|all| match valid_name(name) {
        Some(name) if find(all, &name).is_none() && all.len() < MAX_COLLECTIONS => {
            all.push(Collection { name, items: Vec::new() }); true
        }
        _ => false,
    })
}

pub(crate) fn rename(old: &str, new: &str) -> io::Result<bool> { update(|all| rename_in(all, old, new)) }

pub(crate) fn delete(name: &str) -> io::Result<bool> {
    update(|all| {
        let before = all.len();
        all.retain(|c| !c.name.eq_ignore_ascii_case(name));
        all.len() != before
    })
}

pub(crate) fn remove_items(name: &str, paths: &[PathBuf]) -> io::Result<usize> {
    update(|all| remove_from(all, name, paths, crate::pins::same_path))
}

pub(crate) fn sort(name: &str) -> io::Result<bool> { update(|all| sort_in(all, name)) }

#[cfg(test)]
mod tests {
    use super::*;

    fn normalize(path: &Path) -> Option<PathBuf> {
        let text = path.to_str()?.replace('/', "\\");
        (text.contains(":\\") || text.starts_with("\\\\")).then(|| PathBuf::from(text.trim_end_matches('\\')))
    }
    fn same(a: &Path, b: &Path) -> bool { a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) }

    #[test]
    fn collections_round_trip_and_dedupe() {
        let text = format!("{HEADER}\nC\tWork\nI\tC:\\a\\One.txt\nI\tc:/A/one.txt\nI\tD:\\b\\Two.txt\nC\twork\nI\tE:\\c.txt\nC\tBad\tName\n");
        let all = decode(&text, normalize, same).unwrap();
        assert_eq!(all.len(), 1); // the second "work" merged into the first
        assert_eq!(all[0].items.len(), 3);
        assert_eq!(decode(&encode(&all), normalize, same).unwrap(), all);
        assert!(decode("hello\n", normalize, same).unwrap().is_empty());
        assert!(decode("# WinRust collections v2\n", normalize, same).is_err());
    }

    #[test]
    fn add_remove_rename_never_need_the_files() {
        let mut all = Vec::new();
        assert_eq!(add_to(&mut all, " Docs ", &[r"C:\a\One.txt".into(), r"c:\A\ONE.txt".into()], normalize, same), Some(1));
        assert_eq!(add_to(&mut all, "docs", &[r"D:\Two.txt".into()], normalize, same), Some(1));
        assert_eq!(remove_from(&mut all, "DOCS", &[PathBuf::from(r"c:\a\one.txt")], same), 1);
        assert_eq!(all[0].items, [PathBuf::from(r"D:\Two.txt")]);
        assert!(rename_in(&mut all, "Docs", "Papers"));
        assert!(!rename_in(&mut all, "Papers", "  "));
        assert_eq!(add_to(&mut all, "x\ty", &[], normalize, same), None);
    }

    #[test]
    fn sorting_is_by_file_name() {
        let mut all = vec![Collection { name: "c".into(), items: vec![r"D:\z\banana.txt".into(), r"C:\a\Apple.txt".into()] }];
        assert!(sort_in(&mut all, "C"));
        assert_eq!(all[0].items[0], PathBuf::from(r"C:\a\Apple.txt"));
    }
}
