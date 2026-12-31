//! Which archive a path names. Pure: names only, the file is never opened here.
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Zip,
    SevenZ,
    Tar,
    TarGz,
    TarBz2,
    /// Read through the system libarchive on Windows; never written (proprietary format).
    Rar,
    TarXz,
    TarZst,
}

/// Endings this build can list and extract, longest first so `.tar.gz` wins over `.gz`.
const ENDINGS: &[(&str, Format)] = &[
    (".tar.gz", Format::TarGz),
    (".tar.bz2", Format::TarBz2),
    (".tar.xz", Format::TarXz),
    (".tar.zst", Format::TarZst),
    (".tgz", Format::TarGz),
    (".tbz2", Format::TarBz2),
    (".txz", Format::TarXz),
    (".tzst", Format::TarZst),
    (".zip", Format::Zip),
    (".7z", Format::SevenZ),
    (".tar", Format::Tar),
    (".rar", Format::Rar),
];

/// Extensions registered for "Open with" and the right-click verbs (no dot).
pub const EXTS: &[&str] = &["zip", "7z", "rar", "tar", "tgz", "tbz2", "txz", "tzst"];

impl Format {
    pub fn of(path: &Path) -> Option<Format> {
        let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
        ENDINGS.iter().find(|(end, _)| name.len() > end.len() && name.ends_with(end)).map(|&(_, f)| f)
    }

    /// The formats rustrar writes. RAR is absent on purpose: creating it is not licensed.
    pub fn can_create(self) -> bool {
        matches!(self, Format::Zip | Format::SevenZ | Format::Tar | Format::TarGz)
    }

    /// Read by the libarchive Windows ships, not by code in this crate.
    pub fn needs_system_libarchive(self) -> bool {
        matches!(self, Format::Rar | Format::TarXz | Format::TarZst)
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Zip => "ZIP",
            Format::SevenZ => "7z",
            Format::Tar => "TAR",
            Format::TarGz => "TAR.GZ",
            Format::TarBz2 => "TAR.BZ2",
            Format::Rar => "RAR",
            Format::TarXz => "TAR.XZ",
            Format::TarZst => "TAR.ZST",
        }
    }
}

/// The archive's name without its ending: `a` for `a.tar.gz`, `a.b` for `a.b.zip`.
pub fn stem(path: &Path) -> String {
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let low = name.to_ascii_lowercase();
    for (end, _) in ENDINGS {
        if low.len() > end.len() && low.ends_with(end) {
            return name[..name.len() - end.len()].to_string();
        }
    }
    path.file_stem().map_or(name, |s| s.to_string_lossy().into_owned())
}

/// Why a destination cannot be created, in plain words; `None` when it can.
pub fn create_refusal(dest: &Path) -> Option<String> {
    match Format::of(dest) {
        Some(f) if f.can_create() => None,
        Some(Format::Rar) => Some("RAR cannot be created: the format is proprietary and only WinRAR may write it. Create a .7z or .zip instead; rustrar extracts .rar.".into()),
        Some(f) => Some(format!("rustrar does not create {} archives; it creates .zip, .7z, .tar and .tar.gz.", f.label())),
        None => Some("name the archive .zip, .7z, .tar or .tar.gz — those are the formats rustrar creates.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn endings_are_matched_longest_first_and_case_blind() {
        for (name, want) in [
            ("a.ZIP", Format::Zip), ("a.7z", Format::SevenZ), ("a.rar", Format::Rar),
            ("a.tar", Format::Tar), ("a.tar.gz", Format::TarGz), ("a.tgz", Format::TarGz),
            ("a.tar.bz2", Format::TarBz2), ("a.tbz2", Format::TarBz2),
            ("a.tar.xz", Format::TarXz), ("a.tar.zst", Format::TarZst),
        ] {
            assert_eq!(Format::of(&PathBuf::from(name)), Some(want), "{name}");
        }
        for name in ["a.gz", "a.bz2", "a.iso", "zip", ".zip", "a.zip.bak"] {
            assert_eq!(Format::of(&PathBuf::from(name)), None, "{name}");
        }
    }

    #[test]
    fn rar_is_extract_only_and_the_refusal_says_why() {
        assert!(!Format::Rar.can_create());
        assert!(Format::Rar.needs_system_libarchive());
        let why = create_refusal(&PathBuf::from("x.rar")).unwrap();
        assert!(why.contains("proprietary") && why.contains(".7z"), "{why}");
        assert!(create_refusal(&PathBuf::from("x.zip")).is_none());
        assert!(create_refusal(&PathBuf::from("x.tar.gz")).is_none());
        assert!(create_refusal(&PathBuf::from("x.tar.xz")).is_some());
        assert!(create_refusal(&PathBuf::from("x")).is_some());
    }

    #[test]
    fn stems_drop_the_whole_ending() {
        assert_eq!(stem(&PathBuf::from("a.tar.gz")), "a");
        assert_eq!(stem(&PathBuf::from("a.b.ZIP")), "a.b");
        assert_eq!(stem(&PathBuf::from("plain")), "plain");
    }
}
