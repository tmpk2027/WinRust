//! Copied files (`CF_HDROP`, Explorer's Ctrl+C on files): the paths are kept as one card and
//! pasting the card puts the same file list back, so Explorer pastes (copies) the files again.
//! Parsing and building the `DROPFILES` block are pure and tested on any host.

use super::classify::path_name;

/// More than this in one copy is a folder tree, not a card: the copy is left out, not cut.
pub(super) const MAX_FILES: usize = 100;
const MAX_PATH_UNITS: usize = 4096;
/// `DROPFILES`: pFiles, pt (2 x i32), fNC, fWide.
const HEADER: usize = 20;

/// The paths in a `CF_HDROP` block, or None when it is not one we can trust whole.
pub(super) fn parse_dropfiles(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.len() < HEADER {
        return None;
    }
    let offset = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    let wide = u32::from_le_bytes(bytes[16..20].try_into().ok()?) != 0;
    let rest = bytes.get(offset..)?;
    let mut out: Vec<String> = Vec::new();
    if wide {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        for part in units.split(|&u| u == 0) {
            if part.is_empty() {
                break; // the double null ends the list
            }
            if part.len() > MAX_PATH_UNITS || out.len() == MAX_FILES {
                return None;
            }
            out.push(String::from_utf16_lossy(part));
        }
    } else {
        for part in rest.split(|&b| b == 0) {
            if part.is_empty() {
                break;
            }
            if part.len() > MAX_PATH_UNITS || out.len() == MAX_FILES {
                return None;
            }
            out.push(String::from_utf8_lossy(part).into_owned());
        }
    }
    (!out.is_empty() && out.iter().all(|p| !p.trim().is_empty())).then_some(out)
}

/// A `CF_HDROP` block (wide paths) for `paths`, ready for `SetClipboardData`.
pub(super) fn build_dropfiles(paths: &[String]) -> Vec<u8> {
    let mut out = vec![0u8; HEADER];
    out[0..4].copy_from_slice(&(HEADER as u32).to_le_bytes());
    out[16..20].copy_from_slice(&1u32.to_le_bytes()); // fWide
    for p in paths {
        for u in p.encode_utf16().chain([0]) {
            out.extend_from_slice(&u.to_le_bytes());
        }
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// The card preview: the file names, not the whole paths (the search still sees the paths).
pub(super) fn preview(paths: &[String]) -> String {
    paths.iter().map(|p| path_name(p)).collect::<Vec<_>>().join(", ")
}

/// The card footer: how many files the card pastes.
pub(super) fn footer(paths: &[String]) -> String {
    let n = paths.len();
    winrust_common::tf!("Файлов: {n}", "Files: {n}", zh: "{n} 个文件", tw: "{n} 個檔案")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropfiles_round_trip_wide_paths() {
        let paths = vec![r"C:\Users\me\报告.txt".to_string(), r"D:\work\a b.png".to_string()];
        assert_eq!(parse_dropfiles(&build_dropfiles(&paths)), Some(paths));
        assert_eq!(parse_dropfiles(&build_dropfiles(&[r"\\server\share\f.txt".into()])), Some(vec![r"\\server\share\f.txt".to_string()]));
    }

    #[test]
    fn a_broken_or_oversized_block_is_none() {
        assert_eq!(parse_dropfiles(&[]), None);
        assert_eq!(parse_dropfiles(&[0u8; HEADER]), None, "no paths");
        let mut ansi = vec![0u8; HEADER];
        ansi[0..4].copy_from_slice(&(HEADER as u32).to_le_bytes());
        ansi.extend_from_slice(b"C:\\a.txt\0\0");
        assert_eq!(parse_dropfiles(&ansi), Some(vec![r"C:\a.txt".to_string()]), "the old ANSI spelling");
        let many: Vec<String> = (0..=MAX_FILES).map(|i| format!(r"C:\{i}.txt")).collect();
        assert_eq!(parse_dropfiles(&build_dropfiles(&many)), None, "over the cap: left out, not cut");
    }

    #[test]
    fn preview_shows_names_only() {
        assert_eq!(preview(&[r"C:\a\one.txt".into(), r"D:\b\two.png".into()]), "one.txt, two.png");
    }
}
