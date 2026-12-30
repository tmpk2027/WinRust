//! Copies an unpacked plugin exe into place. Also a test target (std and the t!/tf! texts only).
use std::{fs, path::Path, thread, time::Duration};
use winrust_common::tf;

/// The unpacked exe is still there. An antivirus may delete it between unpacking and copying; the copy would then fail
/// with "cannot find the file" next to the destination's name, as if the installed program were missing.
pub(crate) fn staged(src: &Path) -> Result<(), String> {
    if src.is_file() {
        return Ok(());
    }
    Err(tf!("{}: распакованного файла нет, возможно, его удалил антивирус", "{}: the unpacked file is gone, an antivirus may have removed it", ja: "{}: 展開したファイルがありません。ウイルス対策ソフトが削除した可能性があります", pt: "{}: o arquivo descompactado sumiu; talvez um antivírus o tenha removido", zh: "{}：解压的文件不见了，可能已被杀毒软件删除", es: "{}: el archivo desempaquetado ya no está; puede que un antivirus lo haya eliminado", de: "{}: Die entpackte Datei fehlt; möglicherweise hat ein Antivirenprogramm sie entfernt", fr: "{} : le fichier décompressé a disparu ; un antivirus l’a peut-être supprimé", tr: "{}: çıkarılan dosya yok; bir antivirüs programı onu silmiş olabilir", tw: "{}：解壓縮的檔案不見了，可能已被防毒軟體刪除", uk: "{}: розпакованого файлу немає, можливо, його видалив антивірус", src.display()))
}

/// Puts the unpacked exe in place without ever corrupting the installed copy: the new
/// bytes are staged next to the destination and verified, the old exe is renamed aside
/// (Windows allows renaming a running exe, which a plain copy-over does not survive:
/// a guardian-respawned or other-account copy made the whole component fail with
/// os error 32/5), then the staged file is renamed in. Any failure puts the old exe
/// back, so an update that cannot finish leaves the working version untouched and
/// can simply be run again. A missing destination folder is made; copying a file
/// onto itself is already done.
pub(crate) fn put(src: &Path, dst: &Path) -> Result<(), String> {
    staged(src)?;
    if let (Ok(a), Ok(b)) = (fs::canonicalize(src), fs::canonicalize(dst)) {
        if a == b { return Ok(()); }
    }
    if dst.is_dir() {
        return Err(format!("{}: is a folder, not a file", dst.display()));
    }
    if let Some(parent) = dst.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let want = fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let stage = dst.with_extension(format!("new-{}", std::process::id()));
    let aside = dst.with_extension(format!("old-{}", std::process::id()));
    let _ = fs::remove_file(&stage);
    let mut r = fs::copy(src, &stage).map(|_| ());
    for _ in 0..30 {
        if !matches!(&r, Err(e) if matches!(e.raw_os_error(), Some(5 | 32))) { break; }
        thread::sleep(Duration::from_millis(200));
        r = fs::copy(src, &stage).map(|_| ());
    }
    if let Err(e) = r {
        let _ = fs::remove_file(&stage);
        return Err(staged(src).err().unwrap_or_else(|| format!("{}: {e}", dst.display())));
    }
    if fs::metadata(&stage).map(|m| m.len()).unwrap_or(u64::MAX) != want {
        let _ = fs::remove_file(&stage);
        return Err(format!("{}: staged copy is incomplete (disk full or antivirus)", dst.display()));
    }
    let had_old = dst.exists();
    if had_old {
        let _ = fs::remove_file(&aside);
        if let Err(e) = rename_retry(dst, &aside) {
            let _ = fs::remove_file(&stage);
            return Err(format!("{}: {e}", dst.display()));
        }
    }
    match rename_retry(&stage, dst) {
        Ok(()) => {
            let _ = fs::remove_file(&aside); // still running: swept on a later run
            Ok(())
        }
        Err(e) => {
            if had_old { let _ = fs::rename(&aside, dst); }
            let _ = fs::remove_file(&stage);
            Err(staged(src).err().unwrap_or_else(|| format!("{}: {e}", dst.display())))
        }
    }
}

/// Renaming a just-killed exe can still be refused for a moment (antivirus scan).
fn rename_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut r = fs::rename(from, to);
    for _ in 0..30 {
        if !matches!(&r, Err(e) if matches!(e.raw_os_error(), Some(5 | 32))) { break; }
        thread::sleep(Duration::from_millis(200));
        r = fs::rename(from, to);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("winrust-put-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn copies_the_unpacked_exe() {
        let d = dir("copy");
        let (src, dst) = (d.join("tmp.exe"), d.join("installed.exe"));
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        put(&src, &dst).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_source_is_named_not_the_installed_copy() {
        let d = dir("gone");
        let (src, dst) = (d.join("plugin-launcher-tmp-1").join("rust-explorer.exe"), d.join("rust-explorer.exe"));
        fs::write(&dst, b"old").unwrap();
        let e = put(&src, &dst).unwrap_err();
        assert!(e.starts_with(&src.display().to_string()), "{e}");
        assert!(!e.contains(&dst.display().to_string()), "{e}");
        assert!(e.contains("антивирус"), "tests run in Russian: {e}");
        assert_eq!(fs::read(&dst).unwrap(), b"old", "the installed copy is left alone");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn staged_accepts_only_a_file() {
        let d = dir("staged");
        assert!(staged(&d).is_err(), "a folder is not an exe");
        fs::write(d.join("a.exe"), b"x").unwrap();
        assert!(staged(&d.join("a.exe")).is_ok());
        let _ = fs::remove_dir_all(&d);
    }
    #[test]
    fn makes_the_destination_folder_and_same_file_is_done() {
        let d = dir("nested");
        let src = d.join("tmp.exe");
        fs::write(&src, b"new").unwrap();
        let dst = d.join("a").join("b").join("installed.exe");
        put(&src, &dst).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new");
        put(&dst, &dst).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new", "copying onto itself must not truncate");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_destination_fails_without_touching_anything() {
        let d = dir("folderdst");
        let src = d.join("tmp.exe");
        fs::write(&src, b"new").unwrap();
        let dst = d.join("installed.exe");
        fs::create_dir_all(&dst).unwrap();
        assert!(put(&src, &dst).is_err());
        assert!(dst.is_dir());
        assert_eq!(fs::read(&src).unwrap(), b"new");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn no_stage_or_aside_files_are_left_behind() {
        let d = dir("clean");
        let (src, dst) = (d.join("tmp.exe"), d.join("installed.exe"));
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        put(&src, &dst).unwrap();
        let names: Vec<String> = fs::read_dir(&d).unwrap().flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        let _ = fs::remove_dir_all(&d);
    }
}
