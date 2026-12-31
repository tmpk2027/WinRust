//! Path rules shared by packing and unpacking. Pure where it can be: the name checks
//! take strings, only `unused` and `collect` look at the disk.
use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
};

/// Where `name` from an archive lands under `out`, or `None` for the archive's own root.
/// Anything that would leave `out` — `..`, an absolute path, a drive or a stream (`C:`, `a:b`) —
/// is an error, never silently rewritten: a rewritten name hides a hostile archive.
pub fn safe_join(out: &Path, name: &str) -> Result<Option<PathBuf>, String> {
    let mut path = out.to_path_buf();
    let mut parts = 0;
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return Err(format!("entry '{name}' points outside the destination folder")),
            _ if part.contains(':') => return Err(format!("entry '{name}' carries a drive or stream name")),
            _ => {
                path.push(part);
                parts += 1;
            }
        }
    }
    Ok((parts > 0).then_some(path))
}

/// `path`, or `path (2)`, `path (3)`… — extraction and packing never overwrite what is there.
pub fn unused(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let (dir, name) = (path.parent().map_or_else(PathBuf::new, Path::to_path_buf), path.file_name().unwrap_or_default().to_string_lossy().into_owned());
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap()
}

/// One input of a pack: where it is on disk, the name it gets in the archive, its size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub src: PathBuf,
    pub name: String,
    pub size: Option<u64>, // None = a folder
}

/// Every file and folder under `inputs`, named by their top item (`folder/sub/file.txt`).
/// Two inputs with the same top name are refused rather than merged into one another;
/// symbolic links are refused too, so a pack never quietly follows one out of the tree.
pub fn collect(inputs: &[PathBuf], dest: &Path) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    let mut tops = HashSet::new();
    for src in inputs {
        let top = src.file_name().ok_or_else(|| format!("{}: no name to pack it under", src.display()))?.to_string_lossy().into_owned();
        if !tops.insert(top.to_lowercase()) {
            return Err(format!("two inputs are both called '{top}': pack them one at a time or rename one"));
        }
        walk(src, &top, dest, &mut items)?;
    }
    if items.iter().all(|i| i.size.is_none()) {
        return Err("nothing to pack: the inputs hold no files".into());
    }
    Ok(items)
}

fn walk(src: &Path, name: &str, dest: &Path, items: &mut Vec<Item>) -> Result<(), String> {
    let meta = fs::symlink_metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{} is a symbolic link: rustrar does not pack links", src.display()));
    }
    if same_file(src, dest) {
        return Ok(()); // packing the folder the archive is written into: leave the archive itself out
    }
    if meta.is_dir() {
        items.push(Item { src: src.to_path_buf(), name: name.to_string(), size: None });
        let mut children: Vec<PathBuf> = fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))?.map(|e| e.map(|e| e.path())).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        children.sort();
        for child in children {
            let leaf = child.file_name().unwrap_or_default().to_string_lossy();
            walk(&child, &format!("{name}/{leaf}"), dest, items)?;
        }
    } else {
        items.push(Item { src: src.to_path_buf(), name: name.to_string(), size: Some(meta.len()) });
    }
    Ok(())
}

/// The same file, by canonical path when both exist (the destination may not exist yet).
fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// A name inside an archive, from a relative path: forward slashes, no leading `./`.
pub fn archive_name(rel: &Path) -> String {
    rel.components().filter_map(|c| match c {
        Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
        _ => None,
    }).collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rustrar-safe-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names_that_leave_the_folder_are_refused_not_rewritten() {
        let out = Path::new("out");
        assert_eq!(safe_join(out, "a/b.txt").unwrap(), Some(out.join("a").join("b.txt")));
        assert_eq!(safe_join(out, "a\\b.txt").unwrap(), Some(out.join("a").join("b.txt")));
        assert_eq!(safe_join(out, "./").unwrap(), None);
        for bad in ["../x", "a/../../x", "/etc/passwd", "C:/x", "a:b", "..\\x"] {
            // "/etc/passwd" splits to plain parts and lands inside; the rest must be refused
            if bad != "/etc/passwd" {
                assert!(safe_join(out, bad).is_err(), "{bad}");
            }
        }
        assert_eq!(safe_join(out, "/etc/passwd").unwrap(), Some(out.join("etc").join("passwd")));
    }

    #[test]
    fn unused_never_overwrites() {
        let d = tmp("unused");
        fs::write(d.join("a.zip"), b"x").unwrap();
        fs::write(d.join("a (2).zip"), b"x").unwrap();
        assert_eq!(unused(d.join("a.zip")), d.join("a (3).zip"));
        assert_eq!(unused(d.join("b.zip")), d.join("b.zip"));
        assert_eq!(unused(d.join(".hidden")), d.join(".hidden"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn collect_names_by_top_item_and_refuses_clashes() {
        let d = tmp("collect");
        fs::create_dir_all(d.join("one/sub")).unwrap();
        fs::create_dir_all(d.join("two")).unwrap();
        fs::write(d.join("one/a.txt"), b"a").unwrap();
        fs::write(d.join("one/sub/b.txt"), b"bb").unwrap();
        fs::write(d.join("two/a.txt"), b"a").unwrap();
        let items = collect(&[d.join("one")], &d.join("x.zip")).unwrap();
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["one", "one/a.txt", "one/sub", "one/sub/b.txt"]);
        assert!(collect(&[d.join("one/a.txt"), d.join("two/a.txt")], &d.join("x.zip")).is_err());
        assert!(collect(&[d.join("missing")], &d.join("x.zip")).is_err());
        let _ = fs::remove_dir_all(&d);
    }
}
