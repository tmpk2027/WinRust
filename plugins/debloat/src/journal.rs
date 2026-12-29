use crate::probe::{reg_is_user, run};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use winrust_common::tf;

/// The two undo journals. HKCU entries go to the per-user file a standard
/// user can replay; every system entry (service, HKLM, task, Defender, hosts)
/// goes to the administrator-protected file, so an elevated undo never takes
/// system values from a user-writable file. A slot is `None` when this run
/// may not write it (unelevated: no system journal; system-only group: no
/// per-user journal), and recording into it is then a programming error.
pub(crate) struct Log {
    pub(crate) user: Option<(File, PathBuf)>,
    pub(crate) system: Option<(File, PathBuf)>,
}

/// Whether an undo entry line is a system entry (see `undo::entry_is_system`).
fn entry_is_system(entry: &str) -> bool {
    let mut fields = entry.split('|');
    match fields.next() {
        Some("reg") => !reg_is_user(fields.next().unwrap_or("")),
        _ => true,
    }
}

impl Log {
    fn slot(&mut self, system: bool) -> &mut (File, PathBuf) {
        let slot = if system { &mut self.system } else { &mut self.user };
        slot.as_mut().expect("the journal for this scope was opened")
    }

    pub(crate) fn line(&mut self, s: &str) -> Result<(), String> {
        let (f, _) = self.slot(entry_is_system(s));
        writeln!(f, "{s}").and_then(|_| f.flush()).map_err(|e| e.to_string())
    }

    pub(crate) fn len(&mut self, system: bool) -> u64 {
        self.slot(system).0.metadata().map_or(0, |m| m.len())
    }

    /// Takes back the lines after `len`: what they undo did not happen. An empty undo file is removed at the end, so the
    /// group does not show as applied.
    pub(crate) fn cut(&mut self, system: bool, len: u64) {
        let path = self.slot(system).1.clone();
        let _ = OpenOptions::new().write(true).open(path).and_then(|f| f.set_len(len));
    }

    /// Logs an undo entry before `op` runs, and rolls it back if `op` returns `false`.
    pub(crate) fn record(&mut self, entry: &str, op: impl FnOnce() -> bool) -> Result<bool, String> {
        let system = entry_is_system(entry);
        let before = self.len(system);
        self.line(entry)?;
        let ok = op();
        if !ok { self.cut(system, before); }
        Ok(ok)
    }
}

/// Opens one undo journal for appending. `protect` is the system journal:
/// its folder is made administrator-writable only, because an elevated undo
/// replays it. The per-user journal needs no such thing (only HKCU entries
/// are written there, and undo refuses system lines in it).
pub(crate) fn open_journal(path: &Path, protect: bool) -> Result<(File, PathBuf), String> {
    let dir = path.parent().unwrap();
    // a junction put there by another user must not be followed (and re-permissioned below)
    if fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_dir(dir);
    }
    fs::create_dir_all(dir).map_err(|e| if protect {
        tf!("не удалось создать {}: {e} (запустите от администратора)", "cannot create {}: {e} (run as admin)", ja: "{} を作成できません: {e} (管理者として実行してください)", pt: "não foi possível criar {}: {e} (execute como administrador)", zh: "无法创建 {}：{e}（请以管理员身份运行）", es: "no se puede crear {}: {e} (ejecuta como administrador)", de: "{} kann nicht erstellt werden: {e} (als Administrator ausführen)", fr: "impossible de créer {} : {e} (exécutez en tant qu’administrateur)", tr: "{} oluşturulamadı: {e} (yönetici olarak aç)", tw: "無法建立 {}：{e}（請以系統管理員身分執行）", uk: "не вдалося створити {}: {e} (запустіть від адміністратора)", dir.display())
    } else {
        tf!("не удалось создать {}: {e}", "cannot create {}: {e}", ja: "{} を作成できません: {e}", pt: "não foi possível criar {}: {e}", zh: "无法创建 {}：{e}", es: "no se puede crear {}: {e}", de: "{} kann nicht erstellt werden: {e}", fr: "impossible de créer {} : {e}", tr: "{} oluşturulamadı: {e}", tw: "無法建立 {}：{e}", ko: "{}을(를) 만들 수 없습니다: {e}", uk: "не вдалося створити {}: {e}", dir.display())
    })?;
    if protect {
        // only administrators may write here: the undo files are replayed elevated
        let d = dir.display().to_string();
        let _ = run("icacls.exe", &[&d, "/setowner", "*S-1-5-32-544", "/Q"]);
        let _ = run("icacls.exe", &[&d, "/inheritance:r", "/grant:r", "*S-1-5-32-544:(OI)(CI)F", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-545:(OI)(CI)RX", "/Q"]);
    }
    // a planted link must not redirect the appends (e.g. into the other journal)
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_file(path);
    }
    let f = OpenOptions::new().create(true).append(true).open(path)
        .map_err(|e| tf!("{}: {e}", "{}: {e}", ja: "{}: {e}", pt: "{}: {e}", zh: "{}: {e}", es: "{}: {e}", fr: "{} : {e}", tw: "{}：{e}", uk: "{}: {e}", path.display()))?;
    Ok((f, path.to_path_buf()))
}

