//! RAR, TAR.XZ and TAR.ZST through the libarchive Windows ships (`archiveint.dll`, the
//! same library its own tar.exe and Explorer use). Reading only: nothing here can write
//! RAR, which is the licence boundary stated in `lib.rs`. Names, paths and writing are
//! ours (`unpack::Sink`), so a hostile entry obeys the same rules as a ZIP entry.
//! Off Windows there is no such library to borrow, and the error says so.

#[cfg(not(windows))]
use std::path::Path;

#[cfg(not(windows))]
use crate::{Entry, unpack::Sink};

#[cfg(not(windows))]
pub(crate) fn list(archive: &Path) -> Result<Vec<Entry>, String> {
    Err(unavailable(archive))
}

#[cfg(not(windows))]
pub(crate) fn extract(archive: &Path, _sink: &mut Sink) -> Result<(), String> {
    Err(unavailable(archive))
}

#[cfg(not(windows))]
fn unavailable(archive: &Path) -> String {
    format!("{}: RAR, TAR.XZ and TAR.ZST are read through the libarchive Windows ships, which this system does not have", archive.display())
}

#[cfg(windows)]
pub(crate) use windows_impl::{extract, list};

#[cfg(windows)]
mod windows_impl {
    use std::{
        ffi::{CStr, c_char, c_int, c_void},
        io::Read,
        path::Path,
        sync::OnceLock,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

    use crate::{Entry, unpack::Sink};

    const EOF: c_int = 1;
    const RETRY: c_int = -10;
    const WARN: c_int = -20; // and below: this entry, or the whole archive, cannot be read
    type Archive = *mut c_void;
    type RawEntry = *mut c_void;

    macro_rules! library {
        ($(fn $name:ident($($ty:ty),*) -> $ret:ty;)*) => {
            struct Lib { $($name: unsafe extern "C" fn($($ty),*) -> $ret,)* }
            impl Lib {
                fn load() -> Option<Lib> {
                    unsafe {
                        let dll = LoadLibraryExW(windows_sys::w!("archiveint.dll"), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
                        if dll.is_null() { return None; }
                        Some(Lib { $($name: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn($($ty),*) -> $ret>(
                            GetProcAddress(dll, concat!(stringify!($name), "\0").as_ptr())?),)* })
                    }
                }
            }
        };
    }

    library! {
        fn archive_read_new() -> Archive;
        fn archive_read_support_filter_all(Archive) -> c_int;
        fn archive_read_support_format_all(Archive) -> c_int;
        fn archive_read_set_options(Archive, *const c_char) -> c_int;
        fn archive_read_open_filename_w(Archive, *const u16, usize) -> c_int;
        fn archive_read_next_header(Archive, *mut RawEntry) -> c_int;
        fn archive_read_data(Archive, *mut c_void, usize) -> isize;
        fn archive_read_free(Archive) -> c_int;
        fn archive_error_string(Archive) -> *const c_char;
        fn archive_entry_pathname_w(RawEntry) -> *const u16;
        fn archive_entry_filetype(RawEntry) -> u16;
        fn archive_entry_size(RawEntry) -> i64;
    }

    fn lib() -> Result<&'static Lib, String> {
        static LIB: OnceLock<Option<Lib>> = OnceLock::new();
        LIB.get_or_init(Lib::load).as_ref()
            .ok_or_else(|| "archiveint.dll (the libarchive Windows ships) was not found, so RAR/TAR.XZ/TAR.ZST cannot be read here".to_string())
    }

    struct Reader(&'static Lib, Archive);

    impl Drop for Reader {
        fn drop(&mut self) {
            unsafe { (self.0.archive_read_free)(self.1) };
        }
    }

    impl Reader {
        fn open(archive: &Path) -> Result<Reader, String> {
            let lib = lib()?;
            unsafe {
                let reader = Reader(lib, (lib.archive_read_new)());
                if reader.1.is_null() {
                    return Err("archiveint.dll could not start a reader".into());
                }
                (lib.archive_read_support_filter_all)(reader.1);
                (lib.archive_read_support_format_all)(reader.1);
                // names without a mark of their own are UTF-8, not the system code page
                (lib.archive_read_set_options)(reader.1, c"hdrcharset=UTF-8".as_ptr());
                let wide: Vec<u16> = archive.to_string_lossy().encode_utf16().chain([0]).collect();
                if (lib.archive_read_open_filename_w)(reader.1, wide.as_ptr(), 1 << 18) < WARN {
                    return Err(format!("{}: {}", archive.display(), reader.error()));
                }
                Ok(reader)
            }
        }

        fn error(&self) -> String {
            let text = unsafe { (self.0.archive_error_string)(self.1) };
            if text.is_null() { "unreadable archive".into() } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() }
        }

        fn next(&self) -> Result<Option<RawEntry>, String> {
            let mut entry = std::ptr::null_mut();
            loop {
                return match unsafe { (self.0.archive_read_next_header)(self.1, &mut entry) } {
                    EOF => Ok(None),
                    RETRY => continue,
                    code if code < WARN => Err(self.error()),
                    _ => Ok(Some(entry)),
                };
            }
        }

        fn name(&self, entry: RawEntry) -> Option<String> {
            let text = unsafe { (self.0.archive_entry_pathname_w)(entry) };
            if text.is_null() {
                return None;
            }
            let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
            // a colon in a name is a drive or a stream to Windows: shown as `_`, as tar.exe does
            Some(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) }).replace(':', "_"))
        }
    }

    /// The entry's data as a reader, so `Sink` streams it like every other format.
    struct Data<'a>(&'a Reader);

    impl Read for Data<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            loop {
                let n = unsafe { (self.0.0.archive_read_data)(self.0.1, buf.as_mut_ptr().cast(), buf.len()) };
                match n {
                    n if n == RETRY as isize => continue,
                    n if n < 0 => return Err(std::io::Error::other(self.0.error())),
                    n => return Ok(n as usize),
                }
            }
        }
    }

    pub(crate) fn list(archive: &Path) -> Result<Vec<Entry>, String> {
        let reader = Reader::open(archive)?;
        let mut entries = Vec::new();
        while let Some(entry) = reader.next()? {
            let kind = unsafe { (reader.0.archive_entry_filetype)(entry) } & 0xF000;
            entries.push(Entry {
                name: reader.name(entry).ok_or("an entry name could not be read")?,
                size: u64::try_from(unsafe { (reader.0.archive_entry_size)(entry) }).unwrap_or(0),
                is_dir: kind == 0x4000,
            });
        }
        Ok(entries)
    }

    pub(crate) fn extract(archive: &Path, sink: &mut Sink) -> Result<(), String> {
        let reader = Reader::open(archive)?;
        while let Some(entry) = reader.next()? {
            let name = reader.name(entry).ok_or("an entry name could not be read")?;
            match unsafe { (reader.0.archive_entry_filetype)(entry) } & 0xF000 {
                0x4000 => sink.dir(&name)?,
                0x8000 | 0 => sink.file(&name, &mut Data(&reader))?,
                _ => sink.link(), // a link or device: counted, never written through
            }
        }
        Ok(())
    }
}
