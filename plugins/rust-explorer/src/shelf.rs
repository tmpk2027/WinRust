//! The shelf: a holding area for files picked in different folders, pasted together later.
//! The idea is the cross-directory selection of terminal managers and the "Shelf" of newer
//! Explorer alternatives; the code is our own.
//!
//! Layers, kept apart on purpose: the pure list logic (`join`, `decode`) knows nothing of
//! Windows or files — path spelling rules are injected, so it is unit-tested with fakes;
//! the store below it owns the text file; the menu adapter lives in `menus/shelf_menu.rs`.
//! The list sits beside the Quick access list, survives restarts and is shared by windows.
use std::{env, fs, io::{self, Write}, path::{Path, PathBuf}};

const HEADER: &str = "# WinRust shelf v1";
/// More than this is a backup job, not a shelf; the cap keeps the file and the paste sane.
const MAX: usize = 512;

// ---------- pure logic: no Windows, no filesystem ----------

/// `paths` joined onto the shelf, duplicates (in any spelling) and overflow dropped.
/// Returns how many were newly added.
fn join(
    shelf: &mut Vec<PathBuf>,
    paths: &[PathBuf],
    normalize: impl Fn(&Path) -> Option<PathBuf>,
    same: impl Fn(&Path, &Path) -> bool,
) -> usize {
    let mut added = 0;
    for path in paths {
        let Some(path) = normalize(path) else { continue };
        if shelf.len() >= MAX { break; }
        if !shelf.iter().any(|p| same(p, &path)) { shelf.push(path); added += 1; }
    }
    added
}

/// The shelf file's text as a list, and whether rewriting it would lose something: a foreign
/// file (reads empty), lines that are not usable paths, or more than the cap holds. A lossy
/// file is preserved aside before any rewrite (see `update_at`); a newer version is refused
/// rather than silently mangled.
fn decode(
    text: &str,
    normalize: impl Fn(&Path) -> Option<PathBuf>,
    same: impl Fn(&Path, &Path) -> bool,
) -> io::Result<(Vec<PathBuf>, bool)> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    match lines.next() {
        Some(HEADER) => {}
        Some(line) if line.starts_with("# WinRust shelf") => {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Unsupported shelf file version"));
        }
        _ => return Ok((Vec::new(), !text.trim().is_empty())),
    }
    let rest: Vec<PathBuf> = lines.filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect();
    let mut lossy = rest.iter().any(|path| normalize(path).is_none());
    let mut paths: Vec<PathBuf> = Vec::new();
    join(&mut paths, &rest, &normalize, &same);
    // whatever the cap left out (and is not a duplicate of what fits) would be erased by a rewrite
    lossy |= paths.len() >= MAX && rest.iter().filter_map(|path| normalize(path))
        .any(|path| !paths.iter().any(|p| same(p, &path)));
    Ok((paths, lossy))
}

// ---------- store: the text file, one edit at a time ----------

fn file() -> io::Result<PathBuf> {
    env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"WinRust\rust-explorer-shelf.txt"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA is not available"))
}

fn read(file: &Path) -> io::Result<(Vec<PathBuf>, bool)> {
    match fs::read_to_string(file) {
        Ok(text) => decode(&text, crate::pins::normalize, crate::pins::same_path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((Vec::new(), false)),
        Err(e) => Err(e),
    }
}

fn write_list(file: &Path, paths: &[PathBuf]) -> io::Result<()> {
    fs::create_dir_all(file.parent().expect("settings directory"))?;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        let mut out = fs::File::create(&temp)?;
        writeln!(out, "{HEADER}")?;
        for path in paths { writeln!(out, "{}", path.display())?; }
        out.sync_all()?;
        drop(out);
        fs::rename(&temp, file) // readers see either the complete old list or the complete new one
    })();
    if result.is_err() { let _ = fs::remove_file(temp); }
    result
}

/// Reads the list under the shared edit lock (the Quick access lock: one settings writer
/// at a time), lets `change` edit it, writes it back atomically. An edit that changes
/// nothing writes nothing; a rewrite that would drop what could not be read in (foreign,
/// unusable or over the cap) first preserves the whole original aside, flushed then
/// renamed, and returns that backup path for the caller to show.
fn update<R>(change: impl FnOnce(&mut Vec<PathBuf>) -> R) -> io::Result<(R, Option<PathBuf>)> {
    let file = file()?;
    let _guard = crate::pins::EditLock::acquire()?;
    update_at(&file, change)
}

fn update_at<R>(file: &Path, change: impl FnOnce(&mut Vec<PathBuf>) -> R) -> io::Result<(R, Option<PathBuf>)> {
    let (mut paths, lossy) = read(file)?;
    let before = paths.clone();
    let out = change(&mut paths);
    if paths == before { return Ok((out, None)); }
    let backup = if lossy { Some(crate::pins::preserve_aside(file)?) } else { None };
    write_list(file, &paths).map_err(|e| match &backup {
        Some(b) => io::Error::new(e.kind(), format!("{e}; the whole original was kept as {}", b.display())),
        None => e,
    })?;
    Ok((out, backup))
}

pub(crate) fn add(paths: &[PathBuf]) -> io::Result<(usize, Option<PathBuf>)> {
    update(|shelf| join(shelf, paths, crate::pins::normalize, crate::pins::same_path))
}

pub(crate) fn clear() -> io::Result<Option<PathBuf>> { Ok(update(|shelf| shelf.clear())?.1) }

/// How many items the shelf holds, for menu labels. A broken file reads as empty.
pub(crate) fn count() -> usize { file().and_then(|f| read(&f)).map_or(0, |(p, _)| p.len()) }

/// The items that still exist, gone ones dropped from the file: a shelf kept for days
/// must not paste ghosts or fail the whole paste for one of them.
pub(crate) fn live() -> io::Result<(Vec<PathBuf>, Option<PathBuf>)> {
    update(|shelf| {
        shelf.retain(|p| fs::symlink_metadata(p).is_ok());
        shelf.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fakes for the injected spelling rules: absolute = has a drive or a UNC root,
    // slashes unified; same = case-insensitive. No Windows call in these tests.
    fn normalize(path: &Path) -> Option<PathBuf> {
        let text = path.to_str()?.replace('/', "\\");
        (text.contains(":\\") || text.starts_with("\\\\")).then(|| PathBuf::from(text.trim_end_matches('\\')))
    }
    fn same(a: &Path, b: &Path) -> bool { a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) }

    #[test]
    fn joining_dedupes_any_spelling_and_keeps_order() {
        let mut shelf = vec![PathBuf::from(r"C:\a\One.txt")];
        let added = join(&mut shelf, &[r"c:/A/one.txt".into(), r"D:\b\Two.txt".into(), r"relative.txt".into(), r"D:\B\two.txt".into()], normalize, same);
        assert_eq!(added, 1);
        assert_eq!(shelf, [PathBuf::from(r"C:\a\One.txt"), r"D:\b\Two.txt".into()]);
    }

    #[test]
    fn the_file_round_trips_and_a_foreign_file_reads_empty() {
        let text = format!("{HEADER}\nC:\\a\\One.txt\n\\\\server\\share\\Two.txt\nc:\\A\\one.txt\n");
        assert_eq!(decode(&text, normalize, same).unwrap(), (vec![PathBuf::from(r"C:\a\One.txt"), r"\\server\share\Two.txt".into()], false));
        assert_eq!(decode("hello\nC:\\a\\One.txt\n", normalize, same).unwrap(), (Vec::new(), true), "a foreign file is lossy to rewrite");
        assert!(decode("# WinRust shelf v2\n", normalize, same).is_err());
        assert_eq!(decode("", normalize, same).unwrap(), (Vec::new(), false));
    }

    #[test]
    fn the_shelf_is_capped() {
        let mut shelf = Vec::new();
        let many: Vec<PathBuf> = (0..MAX + 10).map(|i| PathBuf::from(format!(r"C:\shelf\{i}.txt"))).collect();
        assert_eq!(join(&mut shelf, &many, normalize, same), MAX);
        assert_eq!(shelf.len(), MAX);
        let text = format!("{HEADER}\n{}", many.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"));
        let (decoded, lossy) = decode(&text, normalize, same).unwrap();
        assert_eq!(decoded.len(), MAX);
        assert!(lossy, "over the cap is lossy to rewrite");
    }

    #[test]
    fn no_change_never_rewrites_and_a_foreign_file_is_preserved_first() {
        let dir = env::temp_dir().join(format!("winrust-shelf-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("rust-explorer-shelf.txt");
        fs::write(&file, format!("{HEADER}\nC:\\a.txt\n")).unwrap();
        let (added, backup) = update_at(&file, |shelf| join(shelf, &[PathBuf::from(r"C:\a.txt")], normalize, same)).unwrap();
        assert_eq!((added, backup), (0, None), "adding what is already there changes nothing");
        assert_eq!(fs::read_to_string(&file).unwrap(), format!("{HEADER}\nC:\\a.txt\n"), "byte for byte untouched");
        fs::write(&file, "hello\n").unwrap();
        let (_, backup) = update_at(&file, |shelf| shelf.push(PathBuf::from(r"C:\b.txt"))).unwrap();
        assert_eq!(backup, Some(dir.join("rust-explorer-shelf.txt.over")));
        assert_eq!(fs::read_to_string(dir.join("rust-explorer-shelf.txt.over")).unwrap(), "hello\n", "the foreign original is kept whole");
        assert!(fs::read_to_string(&file).unwrap().contains(r"C:\b.txt"));
        let _ = fs::remove_dir_all(&dir);
    }
}
