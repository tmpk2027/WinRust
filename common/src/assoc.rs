//! File types and Windows programs that WinRust registers as handlers and redirects: shared by the installer (wintools and
//! Photo Viewer) and by the Default apps page of rust-settings, so the lists cannot drift apart.

/// Windows' programs that wintools stands in for. mmc.exe: only eventvwr/devmgmt/diskmgmt.msc, the rest passes through.
pub const WT_REPLACES: [&str; 5] = ["notepad.exe", "calc.exe", "regedit.exe", "mmc.exe", "wmplayer.exe"];

/// (ProgID, name in "Open with" and RegisteredApplications, wintools command, what it is, extensions).
pub const WT_TYPES: [(&str, &str, &str, &str, &[&str]); 2] = [
    ("WinRustText", "WinRust Notepad", "notepad", "Text file", &["txt", "log", "ini", "cfg", "md", "env"]),
    ("WinRustMedia", "WinRust Player", "player", "Media file", &["mp3", "wav", "wma", "m4a", "aac", "flac", "ogg", "opus", "mp4", "m4v", "mkv", "avi", "wmv", "mov", "webm", "3gp"]),
];

/// RustRAR's archive types, in step with `EXTS` in plugins/rustrar/src/format.rs.
/// Compound endings (.tar.gz) are not registered: Windows keys associations by one
/// extension, and claiming `.gz` would take single-file gzip away from its owner.
pub const RR_EXTS: [&str; 8] = ["zip", "7z", "rar", "tar", "tgz", "tbz2", "txz", "tzst"];
pub const RR_PROG: &str = "WinRustArchive";
pub const RR_APP: &str = "WinRust RustRAR";

/// Photo Viewer's types, in step with photoview's EXTS.
pub const PV_EXTS: [&str; 11] = ["jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp", "heic", "avif"];
pub const PV_PROG: &str = "WinRustPhoto";
pub const PV_APP: &str = "WinRust Photo Viewer";
