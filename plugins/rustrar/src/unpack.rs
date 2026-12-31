//! Listing and extracting. One reader per format behind `list`/`extract`; every reader
//! writes through `Sink`, so the path, overwrite and link rules live in exactly one place.
use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
};

use crate::{Entry, Format, Report, safe};

/// Where extracted things go, and the rules they obey: inside `out`, never over an
/// existing file (a free `name (2)` is taken instead), links counted and left out.
pub(crate) struct Sink {
    out: PathBuf,
    pub report: Report,
}

impl Sink {
    pub(crate) fn new(out: &Path) -> Result<Sink, String> {
        fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        Ok(Sink { out: out.to_path_buf(), report: Report::default() })
    }

    pub(crate) fn dir(&mut self, name: &str) -> Result<(), String> {
        if let Some(path) = safe::safe_join(&self.out, name)? {
            fs::create_dir_all(&path).map_err(|e| format!("{name}: {e}"))?;
            self.report.dirs += 1;
        }
        Ok(())
    }

    pub(crate) fn file(&mut self, name: &str, data: &mut dyn Read) -> Result<(), String> {
        let Some(path) = safe::safe_join(&self.out, name)? else { return Ok(()) };
        let path = safe::unused(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{name}: {e}"))?;
        }
        let mut file = File::create_new(&path).map_err(|e| format!("{name}: {e}"))?;
        self.report.bytes += io::copy(data, &mut file).map_err(|e| format!("{name}: {e}"))?;
        file.flush().map_err(|e| format!("{name}: {e}"))?;
        self.report.files += 1;
        Ok(())
    }

    pub(crate) fn link(&mut self) {
        self.report.skipped_links += 1;
    }
}

fn format_of(archive: &Path) -> Result<Format, String> {
    Format::of(archive).ok_or_else(|| format!(
        "{}: not an archive rustrar opens (zip, 7z, rar, tar, tar.gz, tar.bz2, tar.xz, tar.zst)",
        archive.display()))
}

pub fn list(archive: &Path) -> Result<Vec<Entry>, String> {
    match format_of(archive)? {
        Format::Zip => list_zip(archive),
        Format::SevenZ => sevenz_rust2::Archive::open(archive)
            .map(|a| a.files.iter().map(|f| Entry { name: f.name.clone(), size: f.size, is_dir: f.is_directory }).collect())
            .map_err(|e| password_hint(&e.to_string())),
        f if f.needs_system_libarchive() => crate::sysarchive::list(archive),
        f => {
            let mut entries = Vec::new();
            read_tar(archive, f, &mut |head, _| {
                entries.push(Entry { name: head.name.clone(), size: head.size, is_dir: head.kind == b'5' });
                Ok(())
            })?;
            Ok(entries)
        }
    }
}

pub fn extract(archive: &Path, out: &Path) -> Result<Report, String> {
    let format = format_of(archive)?;
    let mut sink = Sink::new(out)?;
    match format {
        Format::Zip => extract_zip(archive, &mut sink)?,
        Format::SevenZ => extract_7z(archive, &mut sink)?,
        f if f.needs_system_libarchive() => crate::sysarchive::extract(archive, &mut sink)?,
        f => read_tar(archive, f, &mut |head, data| match head.kind {
            b'5' => sink.dir(&head.name),
            b'0' | 0 => sink.file(&head.name, data),
            b'1' | b'2' => { sink.link(); Ok(()) }
            _ => Ok(()), // devices, fifos and the like are not written
        })?,
    }
    Ok(sink.report)
}

/// A password archive fails inside the readers; say so plainly instead of leaking their words.
fn password_hint(error: &str) -> String {
    let low = error.to_ascii_lowercase();
    if low.contains("password") || low.contains("encrypt") {
        "this archive is password-protected; rustrar does not open password archives in this version".into()
    } else {
        error.to_string()
    }
}

fn list_zip(archive: &Path) -> Result<Vec<Entry>, String> {
    let mut zip = open_zip(archive)?;
    let mut entries = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let file = zip.by_index(i).map_err(|e| password_hint(&e.to_string()))?;
        entries.push(Entry { name: file.name().map_err(|e| e.to_string())?.into_owned(), size: file.size(), is_dir: file.is_dir() });
    }
    Ok(entries)
}

fn open_zip(archive: &Path) -> Result<zip::ZipArchive<BufReader<File>>, String> {
    let file = File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    zip::ZipArchive::new(BufReader::new(file)).map_err(|e| password_hint(&e.to_string()))
}

fn extract_zip(archive: &Path, sink: &mut Sink) -> Result<(), String> {
    let mut zip = open_zip(archive)?;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| password_hint(&e.to_string()))?;
        let name = file.name().map_err(|e| e.to_string())?.into_owned();
        if file.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            sink.link();
        } else if file.is_dir() {
            sink.dir(&name)?;
        } else {
            sink.file(&name, &mut file)?;
        }
    }
    Ok(())
}

fn extract_7z(archive: &Path, sink: &mut Sink) -> Result<(), String> {
    // The callback borrows the sink mutably; a failure inside is kept and re-raised after,
    // because the library's own error type cannot carry our message.
    let mut failure: Option<String> = None;
    let out = sink.out.clone();
    let result = sevenz_rust2::decompress_file_with_extract_fn(archive, &out, |entry, data, _| {
        let step = if entry.is_directory() { sink.dir(entry.name()) } else { sink.file(entry.name(), data) };
        match step {
            Ok(()) => Ok(true),
            Err(e) => {
                failure = Some(e);
                Ok(false)
            }
        }
    });
    if let Some(e) = failure {
        return Err(e);
    }
    result.map_err(|e| password_hint(&e.to_string()))
}

fn read_tar(archive: &Path, format: Format, each: &mut dyn FnMut(&crate::tar::Head, &mut dyn Read) -> Result<(), String>) -> Result<(), String> {
    let file = File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    let buffered = BufReader::with_capacity(1 << 18, file);
    match format {
        Format::Tar => crate::tar::read(&mut { buffered }, each),
        Format::TarGz => crate::tar::read(&mut flate2::read::GzDecoder::new(buffered), each),
        Format::TarBz2 => crate::tar::read(&mut bzip2::read::BzDecoder::new(buffered), each),
        _ => unreachable!("read_tar called for {format:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rustrar-unpack-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("dir/sub")).unwrap();
        fs::write(d.join("dir/a.txt"), b"alpha").unwrap();
        fs::write(d.join("dir/sub/b.txt"), b"beta").unwrap();
        d
    }

    #[test]
    fn pack_then_extract_round_trips_every_creatable_format() {
        let d = fixture("round");
        for ending in ["zip", "7z", "tar", "tar.gz"] {
            let dest = d.join(format!("out.{ending}"));
            crate::pack::pack(&dest, &[d.join("dir")]).unwrap();
            let out = d.join(format!("back-{ending}"));
            let report = extract(&dest, &out).unwrap();
            assert_eq!(report.files, 2, "{ending}");
            assert_eq!(fs::read(out.join("dir/a.txt")).unwrap(), b"alpha", "{ending}");
            assert_eq!(fs::read(out.join("dir/sub/b.txt")).unwrap(), b"beta", "{ending}");
            // extracting again never overwrites: free names are taken
            let again = extract(&dest, &out).unwrap();
            assert_eq!(again.files, 2, "{ending}");
            assert!(out.join("dir/a (2).txt").exists(), "{ending}");
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn tar_bz2_extracts_even_though_rustrar_does_not_create_it() {
        let d = fixture("bz2");
        let dest = d.join("out.tar.bz2");
        {
            let items = crate::safe::collect(&[d.join("dir")], &dest).unwrap();
            let mut enc = bzip2::write::BzEncoder::new(File::create(&dest).unwrap(), bzip2::Compression::default());
            crate::tar::write(&items, &mut enc).unwrap();
            enc.finish().unwrap();
        }
        let report = extract(&dest, &d.join("back")).unwrap();
        assert_eq!(report.files, 2);
        assert_eq!(fs::read(d.join("back/dir/a.txt")).unwrap(), b"alpha");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_zip_slip_entry_is_refused_and_nothing_lands_outside() {
        let d = fixture("slip");
        let dest = d.join("evil.zip");
        {
            let mut zip = zip::ZipWriter::new(File::create(&dest).unwrap());
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("../evil.txt", opts).unwrap();
            zip.write_all(b"evil").unwrap();
            zip.finish().unwrap();
        }
        assert!(extract(&dest, &d.join("out")).is_err());
        assert!(!d.join("evil.txt").exists());
        assert!(list(&d.join("nope.iso")).is_err());
        let _ = fs::remove_dir_all(&d);
    }
}
