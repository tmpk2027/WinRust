//! Creating archives: ZIP, 7z, TAR, TAR.GZ. One writer per format behind one entry
//! point, so a new format is a new function, not a new branch everywhere.
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};

use crate::{Format, format::create_refusal, safe::{self, Item}};

/// Packs `inputs` into `dest`, which must not exist yet (the caller picks a free name
/// with `safe::unused`). On any failure the half-made archive is removed.
pub fn pack(dest: &Path, inputs: &[PathBuf]) -> Result<u64, String> {
    if let Some(why) = create_refusal(dest) {
        return Err(why);
    }
    if inputs.is_empty() {
        return Err("nothing to pack".into());
    }
    let items = safe::collect(inputs, dest)?;
    let format = Format::of(dest).unwrap();
    let file = File::create_new(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let result = match format {
        Format::Zip => write_zip(file, &items),
        Format::SevenZ => write_7z(dest, file, &items),
        Format::Tar => crate::tar::write(&items, &mut BufWriter::new(file)),
        Format::TarGz => {
            let mut gz = flate2::write::GzEncoder::new(BufWriter::new(file), flate2::Compression::default());
            let bytes = crate::tar::write(&items, &mut gz)?;
            gz.finish().map_err(|e| e.to_string())?;
            Ok(bytes)
        }
        _ => unreachable!("create_refusal let a non-creatable format through"),
    };
    result.inspect_err(|_| _ = std::fs::remove_file(dest))
}

fn write_zip(file: File, items: &[Item]) -> Result<u64, String> {
    let mut zip = zip::ZipWriter::new(BufWriter::with_capacity(1 << 20, file));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    let mut bytes = 0;
    for item in items {
        match item.size {
            None => zip.add_directory(&item.name, options).map_err(|e| e.to_string())?,
            Some(size) => {
                zip.start_file(&item.name, options).map_err(|e| e.to_string())?;
                let mut src = File::open(&item.src).map_err(|e| format!("{}: {e}", item.src.display()))?;
                let copied = io::copy(&mut src, &mut zip).map_err(|e| format!("{}: {e}", item.src.display()))?;
                if copied != size {
                    return Err(format!("{} changed while packing", item.src.display()));
                }
                bytes += size;
            }
        }
    }
    zip.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn write_7z(dest: &Path, file: File, items: &[Item]) -> Result<u64, String> {
    let mut writer = sevenz_rust2::ArchiveWriter::new(BufWriter::with_capacity(1 << 20, file)).map_err(|e| e.to_string())?;
    let mut bytes = 0;
    for item in items {
        match item.size {
            None => {
                writer.push_archive_entry(sevenz_rust2::ArchiveEntry::new_directory(&item.name), None::<&[u8]>)
                    .map_err(|e| e.to_string())?;
            }
            Some(size) => {
                let src = File::open(&item.src).map_err(|e| format!("{}: {e}", item.src.display()))?;
                writer.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(&item.name), Some(src))
                    .map_err(|e| format!("{}: {e}", item.src.display()))?;
                bytes += size;
            }
        }
    }
    writer.finish().map_err(|e| format!("{}: {e}", dest.display()))?.flush().map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// The free sibling name a right-click "compress" uses: `thing.zip`, `thing (2).zip`…
pub fn sibling_dest(input: &Path, ending: &str) -> PathBuf {
    let stem = input.file_name().map_or_else(|| "archive".into(), |n| n.to_string_lossy().into_owned());
    let dir = input.parent().map_or_else(PathBuf::new, Path::to_path_buf);
    safe::unused(dir.join(format!("{stem}.{ending}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rustrar-pack-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("dir/sub")).unwrap();
        fs::write(d.join("dir/a.txt"), b"alpha").unwrap();
        fs::write(d.join("dir/sub/b.bin"), [7u8; 3000]).unwrap();
        fs::write(d.join("loose.txt"), b"loose").unwrap();
        d
    }

    #[test]
    fn every_creatable_format_packs_and_lists_back() {
        let d = fixture("all");
        for ending in ["zip", "7z", "tar", "tar.gz"] {
            let dest = d.join(format!("out.{ending}"));
            let bytes = pack(&dest, &[d.join("dir"), d.join("loose.txt")]).unwrap();
            assert_eq!(bytes, 5 + 3000 + 5, "{ending}");
            let names: Vec<String> = crate::unpack::list(&dest).unwrap().into_iter().map(|e| e.name.trim_end_matches('/').to_string()).collect();
            for want in ["dir", "dir/a.txt", "dir/sub", "dir/sub/b.bin", "loose.txt"] {
                assert!(names.iter().any(|n| n == want), "{ending}: {want} missing from {names:?}");
            }
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn rar_and_existing_destinations_are_refused_without_a_file() {
        let d = fixture("refuse");
        assert!(pack(&d.join("x.rar"), &[d.join("loose.txt")]).is_err());
        assert!(!d.join("x.rar").exists());
        fs::write(d.join("x.zip"), b"old").unwrap();
        assert!(pack(&d.join("x.zip"), &[d.join("loose.txt")]).is_err());
        assert_eq!(fs::read(d.join("x.zip")).unwrap(), b"old");
        assert_eq!(sibling_dest(&d.join("loose.txt"), "zip"), d.join("loose.txt.zip"));
        let _ = fs::remove_dir_all(&d);
    }
}
