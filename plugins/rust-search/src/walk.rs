//! Directory-walk fallback for a standard user, who cannot open the volume
//! for the NTFS MFT / USN journal. The index it builds is explicitly
//! `limited`: folders the user cannot read are missing, reparse points are
//! listed but not descended into, and changes are picked up only by the
//! periodic refresh in `maintain_walk` — never presented as a complete,
//! live MFT index (`Index::complete` stays false, so folder listings reply
//! `NAMED`, not `NAMED_ALL`, and the client walks the folder itself).
use crate::*;
use std::path::{Path, PathBuf};

/// How often a walk index is rebuilt, and how soon a snapshot loaded at
/// start is re-walked (it may be from a previous logon).
pub(crate) const WALK_REFRESH: Duration = Duration::from_secs(300); // parallel low-priority walk: fresher results, no foreground stutter
pub(crate) const WALK_STALE_FIRST: Duration = Duration::from_secs(60);

pub(crate) struct Walked {
    pub(crate) idx: Index,
    pub(crate) skipped: u64, // folders (or entries) that could not be read
}

/// Walks a whole drive. The verbatim prefix keeps paths past MAX_PATH
/// readable; names in the index are plain names either way.
pub(crate) fn walk_drive(drive: char) -> Result<Walked, String> {
    walk_root(&PathBuf::from(format!(r"\\?\{drive}:\")))
        .map_err(|e| winrust_common::tf!("не удалось обойти {drive}:\\ ({e})", "cannot walk {drive}:\\ ({e})", zh: "无法遍历 {drive}:\\（{e}）", ja: "{drive}:\\ を走査できません（{e}）", pt: "Não foi possível percorrer {drive}:\\ ({e})", cs: "Nelze projít {drive}:\\ ({e})", de: "{drive}:\\ kann nicht durchsucht werden ({e})", fr: "Impossible de parcourir {drive}:\\ ({e})", tr: "{drive}:\\ taranamadı ({e})", ko: "{drive}:\\를 탐색할 수 없습니다({e})", tw: "無法遍歷 {drive}:\\（{e}）", uk: "не вдалося обійти {drive}:\\ ({e})", es: "no se puede recorrer {drive}:\\ ({e})"))
}

/// Every readable name below `root`, with synthetic record numbers (parent
/// 0 = the root itself, as in an MFT index). An unreadable root is an
/// error; unreadable folders below it are counted in `skipped`.
pub(crate) fn walk_root(root: &Path) -> io::Result<Walked> {
    // Parallel, below-normal priority: a whole-drive walk must be fast without
    // making the foreground stutter. Workers share a directory stack; each
    // directory's entries are inserted under one index lock.
    use std::sync::{Condvar, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}};
    let idx = Mutex::new({ let mut i = Index::new(); i.limited = true; i });
    let stack = Mutex::new(vec![(root.to_path_buf(), 0u32)]);
    let wake = Condvar::new();
    let active = AtomicU64::new(0);
    let next = AtomicU64::new(1);
    let skipped = AtomicU64::new(0);
    let root_err = Mutex::new(None::<io::Error>);
    let done = AtomicBool::new(false);
    let workers = thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                unsafe {
                    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                loop {
                    let job = {
                        let mut st = stack.lock().unwrap();
                        loop {
                            if let Some(j) = st.pop() { break Some(j); }
                            if done.load(Relaxed) || active.load(Relaxed) == 0 { break None; }
                            st = wake.wait_timeout(st, Duration::from_millis(50)).unwrap().0;
                        }
                    };
                    let Some((dir, parent)) = job else { return };
                    active.fetch_add(1, Relaxed);
                    match fs::read_dir(&dir) {
                        Ok(entries) => {
                            let mut batch: Vec<(u64, String)> = Vec::new();
                            let mut subdirs: Vec<(PathBuf, u32)> = Vec::new();
                            for entry in entries {
                                let Ok(entry) = entry else { skipped.fetch_add(1, Relaxed); continue };
                                let name = entry.file_name().to_string_lossy().into_owned();
                                if name.is_empty() { skipped.fetch_add(1, Relaxed); continue; }
                                let rec = next.fetch_add(1, Relaxed);
                                if rec as usize >= MAX_REC { skipped.fetch_add(1, Relaxed); continue; }
                                match entry.file_type() {
                                    // reparse points listed, not followed (loops/duplicates)
                                    Ok(ft) if ft.is_dir() && !ft.is_symlink() => subdirs.push((entry.path(), rec as u32)),
                                    Ok(_) => {}
                                    Err(_) => { skipped.fetch_add(1, Relaxed); }
                                }
                                batch.push((rec, name));
                            }
                            if !batch.is_empty() {
                                let mut g = idx.lock().unwrap();
                                for (rec, name) in &batch { g.insert(*rec, u64::from(parent), name); }
                            }
                            if !subdirs.is_empty() {
                                stack.lock().unwrap().extend(subdirs);
                                wake.notify_all();
                            }
                        }
                        Err(e) => {
                            if parent == 0 { *root_err.lock().unwrap() = Some(e); done.store(true, Relaxed); }
                            else { skipped.fetch_add(1, Relaxed); }
                        }
                    }
                    active.fetch_sub(1, Relaxed);
                    wake.notify_all();
                }
            });
        }
    });
    if let Some(e) = root_err.into_inner().unwrap() { return Err(e); }
    let mut idx = idx.into_inner().unwrap();
    idx.shrink();
    Ok(Walked { idx, skipped: skipped.load(Relaxed) })
}

/// The one log line that says, in the user's language, that this drive is
/// served from a limited walk index and why.
pub(crate) fn limited_log(drive: char, reason: &str, n: usize, skipped: u64) -> String {
    winrust_common::tf!("MFT/USN недоступны ({reason}); ограниченный индекс обходом папок для {drive}: {n} записей, недоступных папок: {skipped}. Это не полный индекс NTFS MFT; обновление — периодически.", "MFT/USN unavailable ({reason}); limited directory-walk index for {drive}: {n} entries, {skipped} unreadable folders. This is not a complete NTFS MFT index; it refreshes periodically.", zh: "MFT/USN 不可用（{reason}）；{drive}: 使用受限的目录遍历索引，共 {n} 条，{skipped} 个文件夹无法读取。这不是完整的 NTFS MFT 索引，会定期刷新。", ja: "MFT/USN を使用できません（{reason}）。{drive}: は制限付きのフォルダ走査索引です（{n} 件、読めないフォルダ {skipped}）。完全な NTFS MFT 索引ではなく、定期的に更新されます。", pt: "MFT/USN indisponível ({reason}); índice limitado por varredura de pastas em {drive}: {n} entradas, {skipped} pastas ilegíveis. Não é um índice NTFS MFT completo; é atualizado periodicamente.", cs: "MFT/USN není dostupné ({reason}); omezený index procházením složek pro {drive}: {n} položek, {skipped} nečitelných složek. Není to úplný index NTFS MFT; obnovuje se pravidelně.", de: "MFT/USN nicht verfügbar ({reason}); eingeschränkter Index durch Ordnerdurchlauf für {drive}: {n} Einträge, {skipped} unlesbare Ordner. Kein vollständiger NTFS-MFT-Index; wird regelmäßig aktualisiert.", fr: "MFT/USN indisponible ({reason}) ; index limité par parcours des dossiers pour {drive}: {n} entrées, {skipped} dossiers illisibles. Ce n’est pas un index NTFS MFT complet ; il est actualisé périodiquement.", tr: "MFT/USN kullanılamıyor ({reason}); {drive}: için sınırlı klasör tarama dizini: {n} kayıt, {skipped} okunamayan klasör. Bu, eksiksiz bir NTFS MFT dizini değildir; düzenli aralıklarla yenilenir.", ko: "MFT/USN을 사용할 수 없습니다({reason}). {drive}:는 제한된 폴더 탐색 색인입니다. 항목 {n}개, 읽을 수 없는 폴더 {skipped}개. 완전한 NTFS MFT 색인이 아니며 주기적으로 새로 고쳐집니다.", tw: "MFT/USN 無法使用（{reason}）；{drive}: 使用受限的目錄遍歷索引，共 {n} 筆，{skipped} 個資料夾無法讀取。這不是完整的 NTFS MFT 索引，會定期重新整理。", uk: "MFT/USN недоступні ({reason}); обмежений індекс обходом папок для {drive}: {n} записів, недоступних папок: {skipped}. Це не повний індекс NTFS MFT; оновлення — періодично.", es: "MFT/USN no disponible ({reason}); índice limitado por recorrido de carpetas para {drive}: {n} entradas, {skipped} carpetas ilegibles. No es un índice NTFS MFT completo; se actualiza periódicamente.")
}

/// `%LOCALAPPDATA%\rs-search`: snapshots, serve logs and status files of the
/// per-user service. The signed-in user's own folder (via `common::install`,
/// so an optionally elevated installer still aims at that user), never
/// Program Files or the SYSTEM profile.
pub(crate) fn cache_dir() -> Option<PathBuf> {
    winrust_common::install::local_app_data().map(|d| d.join("rs-search"))
        .or_else(|| env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("rs-search")))
}

pub(crate) fn index_path(drive: char) -> Option<PathBuf> {
    cache_dir().map(|d| d.join(format!("index-{drive}.bin")))
}

/// Machine-readable state next to the snapshot, so the installer and the
/// user can see whether a drive is served from the MFT or from the limited
/// walk fallback, and how much of it could not be read.
pub(crate) fn write_status(drive: char, mode: Mode, entries: usize) {
    let Some(dir) = cache_dir() else { return };
    let (name, limited, skipped) = match mode {
        Mode::Mft => ("mft", false, 0),
        Mode::Walk { skipped } => ("walk", true, skipped),
    };
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if fs::create_dir_all(&dir).is_ok() {
        let _ = fs::write(dir.join(format!("status-{drive}.txt")), format!("drive={drive}:\nmode={name}\nlimited={limited}\nentries={entries}\nskipped_folders={skipped}\nupdated_unix={t}\n"));
    }
}

/// A walk snapshot from a previous run (jid 0), as a head start only: it is
/// stale by definition and `maintain_walk` re-walks soon after the start.
pub(crate) fn load_walk_saved(drive: char) -> Option<(Index, u64)> {
    let (mut idx, jid, _) = Index::read_from(&fs::read(index_path(drive)?).ok()?)?;
    if jid != 0 {
        return None;
    }
    idx.limited = true;
    idx.current = false;
    // the unreadable-folder count of that walk, from its status file
    let skipped = cache_dir()
        .and_then(|d| fs::read_to_string(d.join(format!("status-{drive}.txt"))).ok())
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("skipped_folders=")?.parse().ok()))
        .unwrap_or(0);
    Some((idx, skipped))
}

/// The MFT index for a start: a saved snapshot resumed through the journal
/// when it still fits, else a fresh scan. The journal cursor is read BEFORE
/// scanning so no change is missed. Err when the volume cannot be opened
/// (a standard user), which the caller turns into the walk fallback.
pub(crate) fn mft_start(drive: char) -> Result<(Index, u64, i64, bool), String> {
    let h = open_volume(drive)?;
    let r = journal(h).and_then(|j| match load_saved(drive, &j) {
        Some((idx, usn)) => Ok((idx, j.UsnJournalID, usn, true)),
        None => scan(drive, h).map(|idx| (idx, j.UsnJournalID, j.NextUsn, false)),
    });
    unsafe { CloseHandle(h) };
    r
}

/// One index of a drive for a one-shot query: the MFT when readable, else a
/// limited walk (logged as such, never passed off as the full index).
pub(crate) fn scan_or_walk(drive: char) -> Result<Index, String> {
    match open_volume(drive).and_then(|h| {
        let r = scan(drive, h);
        unsafe { CloseHandle(h) };
        r
    }) {
        Ok(idx) => Ok(idx),
        Err(reason) => {
            let w = walk_drive(drive)?;
            eprintln!("{}", limited_log(drive, &reason, w.idx.len(), w.skipped));
            Ok(w.idx)
        }
    }
}

/// Keeps a walk index fresh for as long as the process lives: re-walk on a
/// timer, and upgrade to the real MFT/USN index if the volume becomes
/// readable (the process was restarted elevated, rights were granted).
/// A failed re-walk keeps the previous index rather than serving nothing.
pub(crate) fn maintain_walk(drive: char, sh: &Arc<Mutex<Shared>>, first_delay: Duration) {
    let mut delay = first_delay;
    loop {
        thread::sleep(delay);
        delay = WALK_REFRESH;
        // still a standard user on Err: walk again below
        if let Ok((idx, j)) = rebuild_mft(drive) {
            let n = idx.len();
            *lock(sh) = Shared { idx, jid: j.UsnJournalID, usn: j.NextUsn, saved: None, mode: Mode::Mft };
            write_status(drive, Mode::Mft, n);
            eprintln!("{}", winrust_common::t!("индекс создан заново", "index rebuilt", zh: "索引已重建", ja: "索引を再構築しました", pt: "Índice recriado", cs: "Index byl znovu vytvořen", de: "Index neu erstellt", fr: "Index reconstruit", tr: "Dizin yeniden oluşturuldu", ko: "색인 다시 만들기 완료", tw: "已重建索引", uk: "індекс перебудовано", es: "índice reconstruido"));
            maintain(drive, sh.clone());
            return;
        }
        match walk_drive(drive) {
            Ok(w) => {
                let (n, skipped) = (w.idx.len(), w.skipped);
                *lock(sh) = Shared { idx: w.idx, jid: 0, usn: 0, saved: None, mode: Mode::Walk { skipped } };
                save(drive, sh);
                write_status(drive, Mode::Walk { skipped }, n);
                eprintln!("{}", winrust_common::tf!("ограниченный индекс для {drive}: обновлён: {n} записей, недоступных папок: {skipped}", "limited index for {drive}: refreshed: {n} entries, {skipped} unreadable folders", zh: "{drive}: 的受限索引已刷新：共 {n} 条，{skipped} 个文件夹无法读取", ja: "{drive}: の制限付き索引を更新しました：{n} 件、読めないフォルダ {skipped}", pt: "Índice limitado de {drive}: atualizado: {n} entradas, {skipped} pastas ilegíveis", cs: "Omezený index pro {drive}: obnoven: {n} položek, {skipped} nečitelných složek", de: "Eingeschränkter Index für {drive}: aktualisiert: {n} Einträge, {skipped} unlesbare Ordner", fr: "Index limité de {drive}: actualisé : {n} entrées, {skipped} dossiers illisibles", tr: "{drive}: sınırlı dizini yenilendi: {n} kayıt, {skipped} okunamayan klasör", ko: "{drive}: 제한된 색인을 새로 고쳤습니다. 항목 {n}개, 읽을 수 없는 폴더 {skipped}개", tw: "{drive}: 的受限索引已重新整理：共 {n} 筆，{skipped} 個資料夾無法讀取", uk: "обмежений індекс для {drive}: оновлено: {n} записів, недоступних папок: {skipped}", es: "índice limitado de {drive}: actualizado: {n} entradas, {skipped} carpetas ilegibles"));
            }
            Err(e) => eprintln!("{e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walk_builds_a_limited_index_with_real_paths() {
        let root = std::env::temp_dir().join(format!("rs-walk-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Docs").join("Deep")).unwrap();
        fs::write(root.join("Docs").join("Report.TXT"), b"x").unwrap();
        fs::write(root.join("Docs").join("Deep").join("hosts"), b"x").unwrap();
        fs::write(root.join("top.txt"), b"x").unwrap();
        let w = walk_root(&root).unwrap();
        assert!(w.idx.limited && !w.idx.complete(), "a walk index must never claim completeness");
        assert_eq!(w.skipped, 0);
        assert_eq!(w.idx.len(), 5); // Docs, Deep, Report.TXT, hosts, top.txt
        let (paths, total) = query(&w.idx, 'C', &["hosts".into()], &[]);
        assert_eq!((total, paths), (1, vec![r"C:\Docs\Deep\hosts".to_string()]));
        // a walk snapshot is marked jid 0, so an MFT start never resumes from it
        let mut bytes = Vec::new();
        w.idx.write_to(&mut bytes, 0, 0).unwrap();
        let (back, jid, _) = Index::read_from(&bytes).unwrap();
        assert_eq!((jid, back.len()), (0, 5));
        let _ = fs::remove_dir_all(&root);
        assert!(walk_root(&root).is_err(), "an unreadable root is an error, not an empty index");
    }
}
