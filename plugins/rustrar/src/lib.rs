//! rustrar engine: create and extract archives. Pure logic, no window and no registry —
//! the binary (`main.rs`, `gui.rs`) and the installer only call into here.
//!
//! Format boundary, on purpose and stated to the user wherever it matters:
//! - create: `.zip`, `.7z`, `.tar`, `.tar.gz`
//! - list/extract: those, plus `.tar.bz2`; `.rar`, `.tar.xz`, `.tar.zst` through the
//!   libarchive Windows ships (`archiveint.dll`), so those three need Windows
//! - never create `.rar`: the RAR format is proprietary and its licence forbids building
//!   a RAR-compatible archiver from the UnRAR sources; RAR is extract-only here
//! - no password archives, no split volumes, no single-file `.gz`/`.bz2` in this version
//!
//! Only the idea was taken from other Rust archive managers (a small native window,
//! right-click verbs, extract-only RAR); no code was copied from them.

pub mod args;
pub mod format;
pub mod pack;
pub mod safe;
pub mod sysarchive;
pub mod tar;
pub mod unpack;

pub use format::Format;

/// One thing inside an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
}

/// What an extraction did. Links are never written through: they are counted, not followed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub skipped_links: u64,
}
