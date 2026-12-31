# rustrar

Optional WinRust plugin: an archive manager. Not part of "install everything";
install it on request (`install rustrar`), uninstalling removes its file, shortcut,
right-click verbs and "Open with" entry.

## Format boundary

| Format | Create | List / extract |
| --- | --- | --- |
| ZIP | yes | yes |
| 7z | yes | yes |
| TAR, TAR.GZ | yes | yes |
| TAR.BZ2 | no | yes |
| RAR | **never** | yes, via the libarchive Windows ships (`archiveint.dll`) |
| TAR.XZ, TAR.ZST | no | yes, via the same system libarchive |

RAR creation is not a missing feature to add later: the RAR format is proprietary and
the UnRAR licence forbids using its sources to build a RAR-compatible archiver, so
rustrar extracts RAR and creates ZIP/7z instead. Password archives and split volumes
are not opened in this version, and say so. A right-click compress is invoked once per
selected file, so a multi-selection makes one archive per file; packing several inputs
into one archive is `rustrar --pack out.zip a b` on the command line.

Only the idea was taken from other Rust archive managers (a small native window,
right-click verbs, extract-only RAR); no code was copied. Dependencies and licences:
`zip` (MIT), `sevenz-rust2` (Apache-2.0), `flate2` (MIT OR Apache-2.0),
`bzip2` (MIT OR Apache-2.0). This crate is MIT OR Apache-2.0 like the rest of WinRust.

## Shape (no spaghetti)

- `src/lib.rs` — the engine. Pure logic, no window, no registry, unit-tested alone.
  - `format.rs` — which archive a name means, and the create boundary.
  - `safe.rs` — path rules: nothing leaves the destination, nothing is overwritten,
    links are never followed.
  - `tar.rs` — hand-written ustar reader/writer.
  - `pack.rs` / `unpack.rs` — one writer/reader per format behind one entry point;
    every extraction writes through the single `Sink` in `unpack.rs`.
  - `sysarchive.rs` — the only FFI: RAR/TAR.XZ/TAR.ZST through `archiveint.dll`.
  - `args.rs` — pure command-line parsing; the verbs the installer registers are
    exactly these spellings.
- `src/main.rs` — thin shell: parse, run one job, report it.
- `src/gui.rs` — native Win32 controls only; extraction runs on a thread.

Every file stays under the ADR-0001 300-line ceiling.
