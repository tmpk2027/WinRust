//! TAR (ustar) written and read by hand: the format is 512-byte headers, and a hand
//! reader keeps the link and path rules in `safe.rs` in charge. Long names ride in the
//! ustar prefix field when writing; GNU `L` and pax `path=` names are honoured when reading.
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    time::UNIX_EPOCH,
};

use crate::safe::Item;

const BLOCK: usize = 512;

fn octal(field: &mut [u8], value: u64) {
    let text = format!("{:0width$o}", value, width = field.len() - 1);
    field[..text.len()].copy_from_slice(text.as_bytes());
    field[text.len()] = 0;
}

fn header(name: &str, size: u64, mode: u32, mtime: u64, kind: u8) -> Result<[u8; BLOCK], String> {
    // ustar splits a long name at a slash: prefix (155) + name (100)
    let (prefix, leaf) = if name.len() <= 100 {
        ("", name)
    } else {
        name.rmatch_indices('/').map(|(i, _)| (&name[..i], &name[i + 1..]))
            .find(|(p, l)| p.len() <= 155 && l.len() <= 100)
            .ok_or_else(|| format!("'{name}' is too long for a TAR name"))?
    };
    let mut h = [0u8; BLOCK];
    h[..leaf.len()].copy_from_slice(leaf.as_bytes());
    octal(&mut h[100..108], mode.into());
    octal(&mut h[108..116], 0);
    octal(&mut h[116..124], 0);
    octal(&mut h[124..136], size);
    octal(&mut h[136..148], mtime);
    h[148..156].fill(b' ');
    h[156] = kind;
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
    let text = format!("{sum:06o}\0 ");
    h[148..156].copy_from_slice(text.as_bytes());
    Ok(h)
}

/// Writes `items` as a TAR stream (the caller wraps it in gzip for `.tar.gz`).
pub fn write<W: Write>(items: &[Item], out: &mut W) -> Result<u64, String> {
    let mut bytes = 0;
    for item in items {
        let mtime = std::fs::metadata(&item.src).and_then(|m| m.modified()).ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        match item.size {
            None => out.write_all(&header(&format!("{}/", item.name), 0, 0o755, mtime, b'5')?).map_err(|e| e.to_string())?,
            Some(size) => {
                out.write_all(&header(&item.name, size, 0o644, mtime, b'0')?).map_err(|e| e.to_string())?;
                let mut file = File::open(&item.src).map_err(|e| format!("{}: {e}", item.src.display()))?;
                let copied = io::copy(&mut file, out).map_err(|e| format!("{}: {e}", item.src.display()))?;
                if copied != size {
                    return Err(format!("{} changed while packing", item.src.display()));
                }
                let pad = (BLOCK as u64 - size % BLOCK as u64) % BLOCK as u64;
                out.write_all(&vec![0u8; pad as usize]).map_err(|e| e.to_string())?;
                bytes += size;
            }
        }
    }
    out.write_all(&[0u8; BLOCK * 2]).map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// One TAR header as the reader hands it over.
pub struct Head {
    pub name: String,
    pub size: u64,
    pub kind: u8, // '0'/'\0' file, '5' folder, '2' symlink, '1' hard link, others: not extracted
}

/// Reads a TAR stream, calling `each` per entry with its data. The callback must consume
/// or skip the data; whatever it leaves is skipped here, so listing is just not reading.
pub fn read<R: Read>(input: &mut R, each: &mut dyn FnMut(&Head, &mut dyn Read) -> Result<(), String>) -> Result<(), String> {
    let mut long_name: Option<String> = None;
    loop {
        let mut h = [0u8; BLOCK];
        match read_full(input, &mut h)? {
            0 => return Ok(()),
            BLOCK => {}
            _ => return Err("truncated TAR archive".into()),
        }
        if h.iter().all(|&b| b == 0) {
            return Ok(());
        }
        verify(&h)?;
        let size = parse_octal(&h[124..136])?;
        let kind = h[156];
        let mut data = Take { inner: input, left: size };
        match kind {
            b'L' => {
                let mut buf = Vec::new();
                data.read_to_end(&mut buf).map_err(|e| e.to_string())?;
                long_name = Some(String::from_utf8_lossy(&buf).trim_end_matches('\0').to_string());
            }
            b'x' | b'g' => {
                let mut buf = Vec::new();
                data.read_to_end(&mut buf).map_err(|e| e.to_string())?;
                if kind == b'x' {
                    long_name = pax_path(&buf).or(long_name);
                }
            }
            _ => {
                let name = long_name.take().unwrap_or_else(|| ustar_name(&h));
                each(&Head { name, size, kind }, &mut data)?;
            }
        }
        skip(&mut data)?;
        skip_padding(input, size)?;
    }
}

struct Take<'a, R: Read> {
    inner: &'a mut R,
    left: u64,
}

impl<R: Read> Read for Take<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let want = usize::try_from(self.left.min(buf.len() as u64)).unwrap_or(buf.len());
        let n = self.inner.read(&mut buf[..want])?;
        self.left -= n as u64;
        Ok(n)
    }
}

fn skip<R: Read>(data: &mut Take<'_, R>) -> Result<(), String> {
    io::copy(data, &mut io::sink()).map_err(|e| e.to_string())?;
    Ok(())
}

fn skip_padding<R: Read>(input: &mut R, size: u64) -> Result<(), String> {
    let pad = (BLOCK as u64 - size % BLOCK as u64) % BLOCK as u64;
    io::copy(&mut input.take(pad), &mut io::sink()).map_err(|e| e.to_string())?;
    Ok(())
}

fn read_full<R: Read>(input: &mut R, buf: &mut [u8]) -> Result<usize, String> {
    let mut got = 0;
    while got < buf.len() {
        match input.read(&mut buf[got..]).map_err(|e| e.to_string())? {
            0 => break,
            n => got += n,
        }
    }
    Ok(got)
}

fn verify(h: &[u8; BLOCK]) -> Result<(), String> {
    let stored = parse_octal(&h[148..156])?;
    let sum: u64 = h.iter().enumerate().map(|(i, &b)| u64::from(if (148..156).contains(&i) { b' ' } else { b })).sum();
    if sum == stored { Ok(()) } else { Err("damaged TAR archive (header checksum)".into()) }
}

fn parse_octal(field: &[u8]) -> Result<u64, String> {
    if field[0] & 0x80 != 0 {
        // base-256 size, for files past 8 GB
        return Ok(field.iter().fold(0u64, |v, &b| (v << 8) | u64::from(b & 0x7f)));
    }
    let text = std::str::from_utf8(field).unwrap_or("").trim_matches(|c| c == '\0' || c == ' ');
    if text.is_empty() { return Ok(0); }
    u64::from_str_radix(text, 8).map_err(|_| "damaged TAR archive (bad number)".to_string())
}

fn ustar_name(h: &[u8; BLOCK]) -> String {
    let text = |f: &[u8]| String::from_utf8_lossy(f).trim_end_matches('\0').to_string();
    let (prefix, name) = (text(&h[345..500]), text(&h[..100]));
    if prefix.is_empty() { name } else { format!("{prefix}/{name}") }
}

fn pax_path(buf: &[u8]) -> Option<String> {
    // records: "<len> path=<name>\n"
    let text = String::from_utf8_lossy(buf);
    text.split('\n').find_map(|rec| rec.split_once(" path=").map(|(_, v)| v.to_string()))
}

/// The destination a TAR pack may not swallow: itself, handled by `safe::collect`.
pub fn is_tar(path: &Path) -> bool {
    matches!(crate::Format::of(path), Some(crate::Format::Tar | crate::Format::TarGz | crate::Format::TarBz2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn headers_round_trip_through_the_reader() {
        let dir = std::env::temp_dir().join(format!("rustrar-tar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.txt"), b"hello tar").unwrap();
        let items = crate::safe::collect(&[dir.join("sub")], &dir.join("x.tar")).unwrap();
        let mut buf = Vec::new();
        assert_eq!(write(&items, &mut buf).unwrap(), 9);
        let mut seen = Vec::new();
        read(&mut Cursor::new(buf), &mut |head, data| {
            let mut body = Vec::new();
            data.read_to_end(&mut body).unwrap();
            seen.push((head.name.clone(), head.kind, body));
            Ok(())
        }).unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].0, "sub/a.txt");
        assert_eq!(seen[1].2, b"hello tar");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_header_is_refused() {
        let mut buf = vec![0u8; BLOCK * 2];
        buf[0] = b'x';
        assert!(read(&mut Cursor::new(buf), &mut |_, _| Ok(())).is_err());
    }
}
