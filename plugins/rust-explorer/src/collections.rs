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

/// What reading the file had to leave out (the caps): said out loud, never silently merged away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Dropped { pub(crate) collections: usize, pub(crate) items: usize }

/// How an add ended: the four ways it can fall short are told apart, not one vague "no".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AddOutcome {
    Added(usize),
    AlreadyThere,      // every path was already a reference
    BadName,
    CollectionLimit,   // 64 collections already
    ItemLimit(usize),  // the collection is at 2048; this many did get in first
}

/// How creating a collection ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CreateOutcome { Created, Exists, BadName, CollectionLimit }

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

/// The file's text as collections, and what the caps left out. A foreign or damaged file is an
/// error (the store quarantines it), never an empty list a later save would write over the data.
/// Duplicate names merge into the first, items dedupe. Past 64 collections the extra ones and
/// their items are dropped and counted: their items must not leak into the 64th collection.
fn decode(
    text: &str,
    normalize: impl Fn(&Path) -> Option<PathBuf>,
    same: impl Fn(&Path, &Path) -> bool,
) -> io::Result<(Vec<Collection>, Dropped)> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    match lines.next() {
        Some(HEADER) => {}
        Some(line) if line.starts_with("# WinRust collections") => {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "Unsupported collections file version; update WinRust to read it, the file was left untouched"));
        }
        _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "Not a WinRust collections file")),
    }
    let mut all: Vec<Collection> = Vec::new();
    let mut dropped = Dropped::default();
    let mut current: Option<usize> = None;
    for line in lines {
        if let Some(raw) = line.strip_prefix("C\t") {
            // A name the file cannot hold starts no collection: its items are dropped and
            // counted, never leaked into the collection above it.
            current = match valid_name(raw) {
                None => { dropped.collections += 1; None }
                Some(name) => match all.iter().position(|c| c.name.eq_ignore_ascii_case(&name)) {
                    Some(i) => Some(i),
                    None if all.len() < MAX_COLLECTIONS => { all.push(Collection { name, items: Vec::new() }); Some(all.len() - 1) }
                    None => { dropped.collections += 1; None }
                },
            };
        } else if let Some(path) = line.strip_prefix("I\t") {
            match current {
                Some(i) => if let Some(path) = normalize(Path::new(path)) {
                    let items = &mut all[i].items;
                    if items.iter().any(|p| same(p, &path)) {
                    } else if items.len() < MAX_ITEMS { items.push(path); } else { dropped.items += 1; }
                },
                None => dropped.items += 1,
            }
        }
    }
    Ok((all, dropped))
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
fn add_to(
    all: &mut Vec<Collection>, name: &str, paths: &[PathBuf],
    normalize: impl Fn(&Path) -> Option<PathBuf>, same: impl Fn(&Path, &Path) -> bool,
) -> AddOutcome {
    let Some(name) = valid_name(name) else { return AddOutcome::BadName };
    if find(all, &name).is_none() {
        if all.len() >= MAX_COLLECTIONS { return AddOutcome::CollectionLimit; }
        all.push(Collection { name: name.clone(), items: Vec::new() });
    }
    let items = &mut find(all, &name).expect("just ensured").items;
    let (mut added, mut refused) = (0, false);
    for path in paths {
        let Some(path) = normalize(path) else { continue };
        if items.iter().any(|p| same(p, &path)) { continue; }
        if items.len() >= MAX_ITEMS { refused = true; break; }
        items.push(path);
        added += 1;
    }
    if refused { AddOutcome::ItemLimit(added) }
    else if added == 0 && !paths.is_empty() { AddOutcome::AlreadyThere }
    else { AddOutcome::Added(added) }
}

fn create_in(all: &mut Vec<Collection>, name: &str) -> CreateOutcome {
    let Some(name) = valid_name(name) else { return CreateOutcome::BadName };
    if find(all, &name).is_some() { return CreateOutcome::Exists; }
    if all.len() >= MAX_COLLECTIONS { return CreateOutcome::CollectionLimit; }
    all.push(Collection { name, items: Vec::new() });
    CreateOutcome::Created
}

/// One reference repointed at a new place (the file moved): false when either side is not there.
fn relocate_in(all: &mut [Collection], name: &str, old: &Path, new: &Path, normalize: impl Fn(&Path) -> Option<PathBuf>, same: impl Fn(&Path, &Path) -> bool) -> bool {
    let (Some(c), Some(new)) = (find(all, name), normalize(new)) else { return false };
    if c.items.iter().any(|p| same(p, &new) && !same(p, old)) { return false; }
    match c.items.iter_mut().find(|p| same(p, old)) {
        Some(p) => { *p = new; true }
        None => false,
    }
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
    c.items.sort_by_key(|p| p.file_name().map_or_else(|| p.to_string_lossy().to_lowercase(), |n| winrust_common::mojibake::display_name(&n.to_string_lossy()).to_lowercase()));
    true
}

// ---------- store: the text file, one edit at a time ----------

fn file() -> io::Result<PathBuf> {
    env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"WinRust\collections.txt"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA is not available"))
}

fn quarantine(file: &Path, why: &str) -> io::Error {
    // A damaged file is moved aside untouched and the error names where it went: reading it as
    // empty and writing back on the next edit would erase every collection for good.
    for n in 0..100 {
        let aside = if n == 0 { file.with_extension("txt.bad") } else { file.with_extension(format!("txt.bad-{n}")) };
        if !aside.exists() && fs::rename(file, &aside).is_ok() {
            return io::Error::new(io::ErrorKind::InvalidData, format!("{why}; the damaged file was kept as {}", aside.display()));
        }
    }
    io::Error::new(io::ErrorKind::InvalidData, format!("{why}; the file was left untouched"))
}

fn read(file: &Path) -> io::Result<(Vec<Collection>, Dropped)> {
    let bytes = match fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), Dropped::default())),
        Err(e) => return Err(e),
    };
    let text = match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(_) => return Err(quarantine(file, "collections.txt is not valid UTF-8")),
    };
    decode(&text, crate::pins::normalize, crate::pins::same_path).map_err(|e| {
        // A newer file version is not damage: leave it exactly where it is, or the newer
        // WinRust and this one would fork the data into two files.
        if e.kind() == io::ErrorKind::Unsupported { e } else { quarantine(file, &e.to_string()) }
    })
}

fn write_all(file: &Path, all: &[Collection]) -> io::Result<()> {
    fs::create_dir_all(file.parent().expect("settings directory"))?;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        let mut out = fs::File::create(&temp)?;
        out.write_all(encode(all).as_bytes())?;
        out.sync_all()?;
        drop(out);
        fs::rename(&temp, file) // readers see either the complete old file or the complete new one
    })();
    if result.is_err() { let _ = fs::remove_file(temp); }
    result
}

/// Reads under the shared edit lock (the Quick access lock), lets `change` edit, writes back atomically.
/// A file over the caps is not edited at all: writing back what fits would silently erase the rest.
/// `shrink` edits (delete a collection, remove references) stay possible over the caps, so there is
/// always a way back under them; the whole original is preserved aside first (flushed, then renamed,
/// see `pins::preserve_aside`) and its path is returned for the caller to show. An edit that changes
/// nothing writes nothing: no rewrite, no truncation, no backup.
fn update<R>(change: impl FnOnce(&mut Vec<Collection>) -> R) -> io::Result<R> { Ok(update_inner(change, false)?.0) }

fn update_inner<R>(change: impl FnOnce(&mut Vec<Collection>) -> R, shrink: bool) -> io::Result<(R, Option<PathBuf>)> {
    let file = file()?;
    let _guard = crate::pins::EditLock::acquire()?;
    update_at(&file, change, shrink)
}

fn update_at<R>(file: &Path, change: impl FnOnce(&mut Vec<Collection>) -> R, shrink: bool) -> io::Result<(R, Option<PathBuf>)> {
    let (mut all, dropped) = read(file)?;
    if dropped != Dropped::default() && !shrink {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!(
            "collections.txt holds more than {MAX_COLLECTIONS} collections or {MAX_ITEMS} items in one ({} collection(s) and {} item(s) over); delete a collection or remove references to get back under the limit (the whole original is first kept beside it as {}.over, or .over-1 and so on, and the exact backup path is shown), or trim it by hand first; nothing was changed",
            dropped.collections, dropped.items, file.display())));
    }
    let before = all.clone();
    let out = change(&mut all);
    if all == before { return Ok((out, None)); } // no change: the file stays byte for byte
    let backup = if dropped != Dropped::default() { Some(crate::pins::preserve_aside(file)?) } else { None };
    write_all(file, &all).map_err(|e| kept_as(e, &backup))?;
    Ok((out, backup))
}

/// A failed rewrite after a backup still names where the whole original is.
fn kept_as(e: io::Error, backup: &Option<PathBuf>) -> io::Error { match backup { Some(b) => io::Error::new(e.kind(), format!("{e}; the whole original was kept as {}", b.display())), None => e } }

/// Where collections.txt lives, for warnings that name the file and its `.over` backups.
pub(crate) fn file_path() -> Option<PathBuf> { file().ok() }

pub(crate) fn list() -> io::Result<Vec<Collection>> { Ok(list_checked()?.0) }

/// The collections and what the caps left out, for the menu to say out loud.
pub(crate) fn list_checked() -> io::Result<(Vec<Collection>, Dropped)> { file().and_then(|f| read(&f)) }

pub(crate) fn items(name: &str) -> io::Result<Option<Vec<PathBuf>>> {
    Ok(list()?.into_iter().find(|c| c.name.eq_ignore_ascii_case(name)).map(|c| c.items))
}

pub(crate) fn add(name: &str, paths: &[PathBuf]) -> io::Result<AddOutcome> {
    update(|all| add_to(all, name, paths, crate::pins::normalize, crate::pins::same_path))
}

pub(crate) fn create(name: &str) -> io::Result<CreateOutcome> { update(|all| create_in(all, name)) }

pub(crate) fn rename(old: &str, new: &str) -> io::Result<bool> { update(|all| rename_in(all, old, new)) }

pub(crate) fn delete(name: &str) -> io::Result<(bool, Option<PathBuf>)> {
    update_inner(|all| {
        let before = all.len();
        all.retain(|c| !c.name.eq_ignore_ascii_case(name));
        all.len() != before
    }, true)
}

pub(crate) fn remove_items(name: &str, paths: &[PathBuf]) -> io::Result<(usize, Option<PathBuf>)> {
    update_inner(|all| remove_from(all, name, paths, crate::pins::same_path), true)
}

pub(crate) fn relocate(name: &str, old: &Path, new: &Path) -> io::Result<bool> {
    update(|all| relocate_in(all, name, old, new, crate::pins::normalize, crate::pins::same_path))
}

pub(crate) fn sort(name: &str) -> io::Result<bool> { update(|all| sort_in(all, name)) }

/// Undo/redo of a collection edit: the whole list as it was. References only, as always.
/// Returns the `.over` backup path when an over-caps original was preserved first.
pub(crate) fn restore_all(all: &[Collection]) -> io::Result<Option<PathBuf>> {
    let file = file()?;
    let _guard = crate::pins::EditLock::acquire()?;
    restore_at(&file, all)
}

fn restore_at(file: &Path, all: &[Collection]) -> io::Result<Option<PathBuf>> {
    let (current, dropped) = read(file)?;
    if dropped == Dropped::default() && current == all { return Ok(None); } // already there: no rewrite
    let backup = if dropped != Dropped::default() { Some(crate::pins::preserve_aside(file)?) } else { None };
    write_all(file, all).map_err(|e| kept_as(e, &backup))?;
    Ok(backup)
}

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
        let (all, dropped) = decode(&text, normalize, same).unwrap();
        assert_eq!(all.len(), 1); // the second "work" merged into the first
        assert_eq!(all[0].items.len(), 3);
        assert_eq!(dropped, Dropped { collections: 1, items: 0 }, "the bad-name line is counted, not merged");
        assert_eq!(decode(&encode(&all), normalize, same).unwrap().0, all);
        assert!(decode("hello\n", normalize, same).is_err(), "a foreign file is an error, not empty");
        assert!(decode("", normalize, same).is_err(), "a truncated file is an error, not empty");
        assert!(decode("# WinRust collections v2\n", normalize, same).is_err());
    }

    #[test]
    fn add_remove_rename_never_need_the_files() {
        let mut all = Vec::new();
        assert_eq!(add_to(&mut all, " Docs ", &[r"C:\a\One.txt".into(), r"c:\A\ONE.txt".into()], normalize, same), AddOutcome::Added(1));
        assert_eq!(add_to(&mut all, "docs", &[r"D:\Two.txt".into()], normalize, same), AddOutcome::Added(1));
        assert_eq!(add_to(&mut all, "docs", &[r"D:\Two.txt".into()], normalize, same), AddOutcome::AlreadyThere);
        assert_eq!(remove_from(&mut all, "DOCS", &[PathBuf::from(r"c:\a\one.txt")], same), 1);
        assert_eq!(all[0].items, [PathBuf::from(r"D:\Two.txt")]);
        assert!(rename_in(&mut all, "Docs", "Papers"));
        assert!(!rename_in(&mut all, "Papers", "  "));
        assert_eq!(add_to(&mut all, "x\ty", &[], normalize, same), AddOutcome::BadName);
    }

    #[test]
    fn sorting_is_by_file_name() {
        let mut all = vec![Collection { name: "c".into(), items: vec![r"D:\z\banana.txt".into(), r"C:\a\Apple.txt".into()] }];
        assert!(sort_in(&mut all, "C"));
        assert_eq!(all[0].items[0], PathBuf::from(r"C:\a\Apple.txt"));
    }
    #[test]
    fn over_64_collections_do_not_leak_items_into_the_64th() {
        let mut text = format!("{HEADER}\n");
        for i in 0..65 { text += &format!("C\tCol{i}\nI\tC:\\f{i}.txt\n"); }
        let (all, dropped) = decode(&text, normalize, same).unwrap();
        assert_eq!(all.len(), 64);
        assert_eq!(all[63].items, [PathBuf::from(r"C:\f63.txt")], "the 65th collection's item stays out");
        assert_eq!(dropped, Dropped { collections: 1, items: 1 });
        // exactly 64 is fine, and creating/adding a 65th is its own outcome
        let mut full = all;
        assert_eq!(create_in(&mut full, "One more"), CreateOutcome::CollectionLimit);
        assert_eq!(create_in(&mut full, "Col0"), CreateOutcome::Exists);
        assert_eq!(create_in(&mut full, "  "), CreateOutcome::BadName);
        assert_eq!(add_to(&mut full, "Brand new", &[r"C:\x.txt".into()], normalize, same), AddOutcome::CollectionLimit);
        assert_eq!(add_to(&mut full, "Col0", &[r"C:\y.txt".into()], normalize, same), AddOutcome::Added(1));
    }

    #[test]
    fn item_cap_2048_is_its_own_outcome() {
        let mut text = format!("{HEADER}\nC\tBig\n");
        for i in 0..2049 { text += &format!("I\tC:\\d\\f{i}.txt\n"); }
        let (mut all, dropped) = decode(&text, normalize, same).unwrap();
        assert_eq!(all[0].items.len(), 2048);
        assert_eq!(dropped.items, 1);
        assert_eq!(add_to(&mut all, "Big", &[r"C:\new.txt".into()], normalize, same), AddOutcome::ItemLimit(0));
        all[0].items.pop();
        assert_eq!(add_to(&mut all, "Big", &[r"C:\new.txt".into(), r"C:\new2.txt".into()], normalize, same), AddOutcome::ItemLimit(1));
        assert_eq!(all[0].items.len(), 2048);
    }

    #[test]
    fn bad_name_collection_items_do_not_leak_into_the_previous_one() {
        let text = format!("{HEADER}\nC\tGood\nI\tC:\\a.txt\nC\tBad\tName\nI\tC:\\leak.txt\nC\t\nI\tC:\\leak2.txt\n");
        let (all, dropped) = decode(&text, normalize, same).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].items, [PathBuf::from(r"C:\a.txt")], "items under a bad name stay out");
        assert_eq!(dropped, Dropped { collections: 2, items: 2 });
    }

    #[test]
    fn damaged_file_is_quarantined_and_newer_version_left_untouched() {
        let dir = env::temp_dir().join(format!("winrust-collections-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("collections.txt");
        fs::write(&file, [0xff, 0xfe, b'C', 0x80]).unwrap();
        assert!(read(&file).is_err(), "bad UTF-8 is an error, not an empty list");
        assert!(!file.exists(), "the damaged file moved aside");
        assert_eq!(fs::read(dir.join("collections.txt.bad")).unwrap(), [0xff, 0xfe, b'C', 0x80], "kept byte for byte");
        fs::write(&file, "# WinRust collections v2\nC\tWork\n").unwrap();
        let err = read(&file).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Unsupported);
        assert_eq!(fs::read_to_string(&file).unwrap(), "# WinRust collections v2\nC\tWork\n", "a newer file is not moved or rewritten");
        assert!(!dir.join("collections.txt.bad-1").exists(), "no quarantine copy for a newer version");
        let _ = fs::remove_dir_all(&dir);
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("winrust-collections-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn bad_utf8_through_update_is_quarantined_and_nothing_is_written() {
        let dir = temp_dir("bad-utf8-update");
        let file = dir.join("collections.txt");
        fs::write(&file, [0xff, 0xfe, b'C', 0x80]).unwrap();
        // the shrink path too: an edit must not turn damage into an empty list on disk
        assert!(update_at(&file, |all| { all.clear(); true }, true).is_err());
        assert!(!file.exists(), "no new collections.txt was written over the damage");
        assert_eq!(fs::read(dir.join("collections.txt.bad")).unwrap(), [0xff, 0xfe, b'C', 0x80]);
        assert!(restore_at(&file, &[]).is_ok(), "after quarantine a restore starts clean");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_change_edit_never_rewrites_or_backs_up_the_file() {
        let dir = temp_dir("no-change");
        let file = dir.join("collections.txt");
        // LF endings on purpose: a rewrite would come back CRLF, so equal bytes prove no write
        let mut text = format!("{HEADER}\n");
        for i in 0..65 { text += &format!("C\tCol{i}\nI\tC:\\f{i}.txt\n"); }
        fs::write(&file, &text).unwrap();
        let (deleted, backup) = update_at(&file, |all| {
            let before = all.len();
            all.retain(|c| !c.name.eq_ignore_ascii_case("No such collection"));
            all.len() != before
        }, true).unwrap();
        assert!(!deleted);
        assert_eq!(backup, None, "deleting a collection that is not there makes no backup");
        assert_eq!(fs::read_to_string(&file).unwrap(), text, "the over-caps file is byte for byte untouched");
        assert!(!dir.join("collections.txt.over").exists());
        // and on an ordinary file: removing a reference that is not there
        fs::write(&file, format!("{HEADER}\nC\tWork\nI\tC:\\a.txt\n")).unwrap();
        let (removed, backup) = update_at(&file, |all| remove_from(all, "Work", &[PathBuf::from(r"C:\gone.txt")], same), true).unwrap();
        assert_eq!((removed, backup), (0, None));
        assert_eq!(fs::read_to_string(&file).unwrap(), format!("{HEADER}\nC\tWork\nI\tC:\\a.txt\n"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shrinking_an_over_caps_file_preserves_the_original_and_names_the_backup() {
        let dir = temp_dir("over-shrink");
        let file = dir.join("collections.txt");
        let mut text = format!("{HEADER}\n");
        for i in 0..65 { text += &format!("C\tCol{i}\nI\tC:\\f{i}.txt\n"); }
        fs::write(&file, &text).unwrap();
        fs::write(dir.join("collections.txt.over"), "an older backup").unwrap();
        let (deleted, backup) = update_at(&file, |all| {
            let before = all.len();
            all.retain(|c| !c.name.eq_ignore_ascii_case("Col0"));
            all.len() != before
        }, true).unwrap();
        assert!(deleted);
        assert_eq!(backup, Some(dir.join("collections.txt.over-1")), "the exact backup path comes back for the warning");
        assert_eq!(fs::read_to_string(dir.join("collections.txt.over-1")).unwrap(), text, "the whole original, over-caps part included");
        assert_eq!(fs::read_to_string(dir.join("collections.txt.over")).unwrap(), "an older backup", "older backups stay");
        assert_eq!(read(&file).unwrap().0.len(), 63);
        assert!(fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn relocate_repoints_one_reference() {
        let mut all = vec![Collection { name: "c".into(), items: vec![r"C:\old.txt".into(), r"C:\keep.txt".into()] }];
        assert!(relocate_in(&mut all, "C", Path::new(r"C:\OLD.txt"), Path::new(r"D:\new.txt"), normalize, same));
        assert_eq!(all[0].items[0], PathBuf::from(r"D:\new.txt"));
        assert!(!relocate_in(&mut all, "c", Path::new(r"C:\keep.txt"), Path::new(r"D:\new.txt"), normalize, same), "no duplicate");
        assert!(!relocate_in(&mut all, "c", Path::new(r"C:\gone.txt"), Path::new(r"D:\x.txt"), normalize, same));
    }
}
