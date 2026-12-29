//! Install logic, shared by the window and the command line so both do exactly the same thing:
//! process/registry helpers, the embedded payload, and one file per plugin with its install/uninstall pair.
use crate::*;
mod bounded;
mod clean;
mod explorer;
mod journal;
mod lyrics;
mod put;
mod regfix;
mod rollback;
mod search;
mod session;
mod sid;
mod taskmgr;
mod tools;
mod topbar;
mod trial;
mod wintools_links;
pub(crate) use {bounded::*, clean::*, explorer::*, journal::*, put::*, regfix::*, rollback::*, search::*, session::*, sid::*, taskmgr::*, tools::*, topbar::*, trial::*};

pub(crate) fn out(prog: &str, args: &[&str]) -> Result<String, String> {
    // reg.exe: HKCU means the signed-in user's, not the elevated account's (see session.rs)
    let owned: Vec<String> = if prog == "reg" { i18n::reg::user_args(args) } else { args.iter().map(|a| a.to_string()).collect() };
    out_bounded(prog, &owned, limit_for(prog, args))
}

pub(crate) fn run(prog: &str, args: &[&str]) -> Result<(), String> {
    match out(prog, args) {
        Ok(_) => Ok(()),
        // Some PCs refuse even an elevated admin on the Winlogon/IFEO keys (os error 5) while
        // the same package installs fine elsewhere: retry once (an antivirus scan lets go),
        // then redo an HKLM reg add/delete natively past the hardened ACL (see regfix.rs).
        Err(e) if prog == "reg" && access_denied(&e) => {
            std::thread::sleep(std::time::Duration::from_millis(400));
            match out(prog, args) {
                Ok(_) => Ok(()),
                Err(e2) => reg_fallback(args).unwrap_or(Err(e2)),
            }
        }
        Err(e) => Err(e),
    }
}

// Non-fatal failures of one install: shown as a count in the status line, spelled out in install.log.
pub(crate) static WARN: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(crate) fn soft(what: &str, r: Result<(), String>) {
    if let Err(e) = r {
        WARN.lock().unwrap().push(format!("{what}: {e}"));
    }
}

pub(crate) fn program_data() -> PathBuf {
    PathBuf::from(winrust_common::launch::program_data_dir())
}

/// Start Menu shortcut: search and the bar's Start panel list Start Menu shortcuts only.
pub(crate) fn start_lnk(name: &str) -> PathBuf {
    program_data().join(format!(r"Microsoft\Windows\Start Menu\Programs\{name}.lnk"))
}

pub(crate) fn shortcut(lnk: &Path, target: &Path, args: &str) -> Result<(), String> {
    run("powershell", &["-NoProfile", "-Command", &format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath='{}'; $s.Arguments='{args}'; $s.Save()", lnk.display(), target.display())])
}

pub(crate) fn log(s: &str) {
    let d = program_data().join("plugin-launcher");
    // SYSTEM and admins append here: a folder another user made first must not stay theirs (a link in place of the log
    // would send the lines anywhere). A junction is removed, not followed: its target is somebody else's folder.
    if fs::symlink_metadata(&d).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_dir(&d);
    }
    let _ = fs::create_dir_all(&d);
    static LOCK: std::sync::Once = std::sync::Once::new();
    LOCK.call_once(|| {
        let dir = d.display().to_string();
        let _ = run("icacls", &[&dir, "/setowner", "*S-1-5-32-544", "/Q"]);
        let _ = run("icacls", &[&dir, "/inheritance:r", "/grant:r", "*S-1-5-32-544:(OI)(CI)F", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-545:(OI)(CI)RX", "/Q"]);
    });
    let file = d.join("install.log");
    if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_file(&file);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(file) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = writeln!(f, "[{t}] {s}"); // shortcut: unix seconds, no date formatting; upgrade if the log gets read by humans a lot
    }
}

pub(crate) fn reg_dword(key: &str, name: &str) -> Option<u32> {
    i18n::reg::dword(&out("reg", &["query", key, "/v", name]).ok()?)
}

/// A REG_SZ (or any string-like) value as text.
pub(crate) fn reg_str(key: &str, name: &str) -> Option<String> {
    i18n::reg::value(&out("reg", &["query", key, "/v", name]).ok()?).map(|(_, d)| d.to_string())
}

include!(concat!(env!("OUT_DIR"), "/payload.rs")); // PAYLOAD: the exes listed in payload.txt, embedded by build.rs

/// Update without rebuilding the launcher: from a cargo `target\release` build an exe in the repository's `payload\`
/// wins over the embedded copy (two levels up). Only that layout is trusted: a `payload\` next to the launcher could
/// be a user's Downloads folder, and an installer started from there must never unpack the user's exes into Program
/// Files and SYSTEM tasks.
pub(crate) fn disk_payload() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    let d = exe.parent()?;
    d.ends_with(r"target\release").then(|| d.join(r"..\..\payload")).filter(|p| p.is_dir())
}

/// A fresh unpack folder under Program Files, or why none could be made. It is never %TEMP% (a user-level
/// process must not swap an exe about to be installed as a SYSTEM task) and never a reused name: a leftover
/// `plugin-launcher-tmp-<pid>` from a cut-short run, another account's folder, or an exe still running out of
/// it made the next component fail with "access denied" (os error 5) writing into Program Files' root.
/// Each try makes a brand-new folder (create_dir, so a planted one is refused) under our own WinRust
/// folder first, then Program Files itself; a denied try waits and tries another name.
fn payload_dir() -> Result<PathBuf, String> {
    use std::sync::atomic::AtomicU32;
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let bases = [program_files().join("WinRust"), program_files()];
    let mut last = String::new();
    for try_no in 0..8 {
        let base = &bases[try_no % bases.len()];
        let _ = fs::create_dir_all(base);
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let d = base.join(format!("plugin-launcher-tmp-{}-{}-{stamp}", std::process::id(), NEXT.fetch_add(1, Relaxed)));
        match fs::create_dir(&d) {
            Ok(()) => return Ok(d),
            Err(e) => {
                last = format!("{}: {e}", d.display());
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
    }
    Err(tf!("не удалось создать временную папку в Program Files ({last}): запустите установщик от имени администратора и проверьте, не блокирует ли его антивирус",
        "could not create a temporary folder in Program Files ({last}): run the installer as administrator and check that an antivirus is not blocking it",
        ja: "Program Files に一時フォルダーを作成できませんでした ({last}): 管理者として実行し、ウイルス対策ソフトがブロックしていないか確認してください",
        pt: "não foi possível criar uma pasta temporária em Program Files ({last}): execute o instalador como administrador e verifique se um antivírus não está bloqueando",
        zh: "无法在 Program Files 里创建临时文件夹（{last}）：请以管理员身份运行安装程序，并检查杀毒软件是否拦截",
        es: "no se pudo crear una carpeta temporal en Program Files ({last}): ejecuta el instalador como administrador y comprueba que un antivirus no lo bloquee",
        de: "temporärer Ordner in Program Files konnte nicht erstellt werden ({last}): Installer als Administrator ausführen und prüfen, ob ein Antivirenprogramm blockiert",
        fr: "impossible de créer un dossier temporaire dans Program Files ({last}) : lancez l’installeur en tant qu’administrateur et vérifiez qu’un antivirus ne le bloque pas",
        tr: "Program Files içinde geçici klasör oluşturulamadı ({last}): kurucuyu yönetici olarak çalıştırın ve antivirüsün engellemediğini kontrol edin",
        tw: "無法在 Program Files 中建立暫存資料夾（{last}）：請以系統管理員身分執行安裝程式，並檢查防毒軟體是否攔截",
        uk: "не вдалося створити тимчасову папку в Program Files ({last}): запустіть інсталятор від імені адміністратора і перевірте, чи не блокує його антивірус"))
}

/// Unpacks the `need`ed bundled plugins, runs `f` on them, deletes them. The folder is under Program Files
/// (admin-only writable), not %TEMP%: a user-level process must not be able to swap an exe that is about to
/// be installed as a SYSTEM task. An unpack refused with access denied / sharing (an antivirus scan, a
/// leftover lock) is retried in a fresh folder; `f` itself runs once, so nothing is installed twice.
pub(crate) fn with_payload<T>(need: &[&str], f: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let disk = disk_payload();
    let unpack = |d: &Path, n: &&str| -> Result<(), String> {
        let bytes = PAYLOAD.iter().find(|(m, _)| m == n).ok_or(tf!("нет {n} в сборке", "{n} is missing from the build", ja: "{n} がビルドに含まれていません", pt: "{n} não está na compilação", zh: "构建中缺少 {n}", es: "falta {n} en la compilación", de: "{n} fehlt im Build", fr: "{n} est absent de la compilation", tr: "Derlemede {n} eksik", tw: "組建中缺少 {n}", uk: "{n} відсутній у збірці"))?.1;
        match disk.as_ref().map(|p| p.join(n)).filter(|p| p.is_file()) {
            Some(src) => {
                log(&tf!("{n}: из {}", "{n}: from {}", ja: "{n}: {} から", pt: "{n}: de {}", zh: "{n}：来自 {}", es: "{n}: desde {}", de: "{n}: aus {}", fr: "{n} : depuis {}", tr: "{n}: buradan {}", tw: "{n}：來自 {}", uk: "{n}: з {}", src.display()));
                fs::copy(src, d.join(n)).map(|_| ())
            }
            None => fs::write(d.join(n), bytes),
        }
        .map_err(|e| tf!("распаковка {n}: {e}", "unpacking {n}: {e}", ja: "{n} を展開中: {e}", pt: "descompactando {n}: {e}", zh: "正在解压 {n}：{e}", es: "desempaquetando {n}: {e}", de: "{n} wird entpackt: {e}", fr: "décompression de {n} : {e}", tr: "çıkarılıyor {n}: {e}", tw: "正在解壓縮 {n}：{e}", uk: "розпакування {n}: {e}"))
    };
    let mut last = String::new();
    let mut staged = None;
    for try_no in 0..3 {
        let d = payload_dir()?;
        match need.iter().try_for_each(|n| unpack(&d, n)) {
            Ok(()) => { staged = Some(d); break; }
            Err(e) => {
                last = e;
                let _ = fs::remove_dir_all(&d);
                if try_no < 2 { std::thread::sleep(std::time::Duration::from_millis(400)); }
            }
        }
    }
    let Some(d) = staged else {
        return Err(tf!("{last}. Не удалось распаковать в Program Files: запустите установщик от имени администратора и проверьте антивирус",
        "{last}. Could not unpack into Program Files: run the installer as administrator and check your antivirus",
        ja: "{last}。Program Files に展開できませんでした: 管理者として実行し、ウイルス対策ソフトを確認してください",
        pt: "{last}. Não foi possível descompactar em Program Files: execute como administrador e verifique o antivírus",
        zh: "{last}。无法解压到 Program Files：请以管理员身份运行，并检查杀毒软件是否拦截",
        es: "{last}. No se pudo descomprimir en Program Files: ejecuta como administrador y revisa el antivirus",
        de: "{last}. Entpacken nach Program Files fehlgeschlagen: als Administrator ausführen und Antivirenprogramm prüfen",
        fr: "{last}. Décompression dans Program Files impossible : lancez en tant qu’administrateur et vérifiez l’antivirus",
        tr: "{last}. Program Files içine çıkarılamadı: yönetici olarak çalıştırın ve antivirüsü kontrol edin",
        tw: "{last}。無法解壓縮到 Program Files：請以系統管理員身分執行，並檢查防毒軟體是否攔截",
        uk: "{last}. Не вдалося розпакувати в Program Files: запустіть від імені адміністратора і перевірте антивірус"));
    };
    let r = f(&d);
    for _ in 0..10 { // an exe just run from here may still be closing
        if fs::remove_dir_all(&d).is_ok() || !d.exists() { break; }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if d.exists() { log(&format!("left behind: {}", d.display())); }
    r
}

pub(crate) fn program_files() -> PathBuf {
    PathBuf::from(winrust_common::launch::program_files_dir())
}

// shortcut: Windows makes at most one restore point per 24 h and it needs System Protection on; failures are ignored.
pub(crate) fn checkpoint() -> Result<(), String> {
    // A restore point can take minutes on a busy PC and a stuck System Restore must
    // not hold the whole install (#331, and a 20-minute "installing" report): wait a
    // short while, then let PowerShell finish in the background and install on.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let args: Vec<String> = ["-NoProfile", "-Command", "Checkpoint-Computer -Description 'Plugin Launcher' -RestorePointType MODIFY_SETTINGS"].iter().map(|a| a.to_string()).collect();
        let _ = tx.send(out_bounded("powershell", &args, 180).map(|_| ()));
    });
    match rx.recv_timeout(std::time::Duration::from_secs(15)) {
        Ok(r) => r,
        Err(_) => {
            log("restore point still being created in the background; install continues");
            Ok(())
        }
    }
}

// Shared by the window and the command line, so both do exactly the same thing.
/// Installing writes Program Files, services and HKLM: without admin every step would fail halfway
/// ("access denied" on the unpack folder first), so say so before anything is touched.
pub(crate) fn need_admin() -> Result<(), String> {
    if winrust_common::proc::elevated() { return Ok(()); }
    Err(t!("нет прав администратора: запустите установщик от имени администратора (правой кнопкой — «Запуск от имени администратора»)",
        "not an administrator: run the installer as administrator (right-click, \u{201C}Run as administrator\u{201D})",
        ja: "管理者権限がありません: 管理者として実行してください",
        pt: "sem direitos de administrador: execute o instalador como administrador",
        zh: "没有管理员权限：请右键以管理员身份运行安装程序",
        es: "sin derechos de administrador: ejecuta el instalador como administrador",
        de: "keine Administratorrechte: Installer als Administrator ausführen",
        fr: "pas de droits d’administrateur : lancez l’installeur en tant qu’administrateur",
        tr: "yönetici hakkı yok: kurucuyu yönetici olarak çalıştırın",
        tw: "沒有系統管理員權限：請以系統管理員身分執行安裝程式",
        uk: "немає прав адміністратора: запустіть інсталятор від імені адміністратора").into())
}

pub(crate) fn install_plugin(i: usize) -> Result<String, String> {
    need_admin()?;
    let p = &PLUGINS[i];
    let (inst, uninst) = p.actions.ok_or(t!("установка недоступна", "installation is not available", ja: "インストールは利用できません", pt: "a instalação não está disponível", zh: "安装不可用", es: "la instalación no está disponible", de: "Installation nicht verfügbar", fr: "l’installation n’est pas disponible", tr: "yükleme maalesef mevcut değil", tw: "安裝功能無法使用", uk: "установлення недоступне"))?;
    preflight()?;
    init().inspect_err(|e| log(&tf!("{}: ОШИБКА {e}", "{}: ERROR {e}", ja: "{}: エラー {e}", pt: "{}: ERRO {e}", zh: "{}：错误 {e}", es: "{}: ERROR {e}", de: "{}: FEHLER {e}", fr: "{} : ERREUR {e}", tr: "{}: HATA {e}", tw: "{}：錯誤 {e}", uk: "{}: ПОМИЛКА {e}", p.name)))?; // before anything is written: no user, no install
    let was = (p.installed)(); // already installed = an update: a failure must not remove the working copy
    // WARN is not cleared here: a clean update's removal warnings (clean_old) must survive
    // into this step's warning count instead of vanishing before the status line
    // one per run is enough: Windows keeps at most one a day, and each try starts PowerShell
    static POINT: AtomicBool = AtomicBool::new(false);
    if !POINT.swap(true, Relaxed) {
        soft(t!("точка восстановления не создана", "restore point was not created", ja: "復元ポイントを作成できませんでした", pt: "o ponto de restauração não foi criado", zh: "未创建还原点", es: "no se creó el punto de restauración", de: "Wiederherstellungspunkt wurde nicht erstellt", fr: "le point de restauration n’a pas été créé", tr: "geri yükleme noktası oluşturulmadı", tw: "未建立還原點", uk: "точку відновлення не створено"), checkpoint());
    }
    if let Err(e) = inst().map_err(|e| explain(&e)) {
        log(&tf!("{}: ОШИБКА {e}", "{}: ERROR {e}", ja: "{}: エラー {e}", pt: "{}: ERRO {e}", zh: "{}：错误 {e}", es: "{}: ERROR {e}", de: "{}: FEHLER {e}", fr: "{} : ERREUR {e}", tr: "{}: HATA {e}", tw: "{}：錯誤 {e}", uk: "{}: ПОМИЛКА {e}", p.name));
        if was {
            return Err(e);
        }
        let rollback = match uninst() {
            Ok(()) => t!("автоматический откат завершён", "automatic rollback completed", ja: "自動ロールバックが完了しました", pt: "reversão automática concluída", zh: "自动回滚已完成", es: "reversión automática completada", de: "automatisches Zurücksetzen abgeschlossen", fr: "la restauration automatique est terminée", tr: "otomatik geri yüklersin diye halletik", tw: "自動復原已完成", uk: "автоматичний відкат завершено").to_string(),
            Err(u) => tf!("ошибка автоматического отката: {u}", "automatic rollback failed: {u}", ja: "自動ロールバックに失敗しました: {u}", pt: "a reversão automática falhou: {u}", zh: "自动回滚失败：{u}", es: "falló la reversión automática: {u}", de: "automatisches Zurücksetzen fehlgeschlagen: {u}", fr: "échec de la restauration automatique : {u}", tr: "otomatik yüklersin diye yapacaktık hata aldık: {u}", tw: "自動復原失敗：{u}", uk: "помилка автоматичного відкату: {u}"),
        };
        log(&format!("{}: {rollback}", p.name));
        return Err(format!("{e} ({rollback})"));
    }
    updater_sync(); // install/update: hourly WinRust-update task is removed, never created (a failure is a warning)
    sync_version_markers(); // all payload files current -> About/taskbar show this build, not the old one
    let w = WARN.lock().unwrap().clone();
    log(&format!("{}: {} {}", p.name, if was { t!("обновлён", "updated", ja: "更新済み", pt: "atualizado", zh: "已更新", es: "actualizado", de: "aktualisiert", fr: "mis à jour", tr: "güncellendi", tw: "已更新", uk: "оновлено") } else { t!("установлен", "installed", ja: "インストール済み", pt: "instalado", zh: "已安装", es: "instalado", de: "installiert", fr: "installé", tr: "yüklendi", tw: "已安裝", uk: "установлено") }, w.join(" | ")));
    let note = if w.is_empty() { String::new() } else { tf!(" Предупреждений: {} (см. %ProgramData%\\plugin-launcher\\install.log).", " Warnings: {} (see %ProgramData%\\plugin-launcher\\install.log).", ja: " 警告: {} 件 (%ProgramData%\\plugin-launcher\\install.log を参照)。", pt: " Avisos: {} (veja %ProgramData%\\plugin-launcher\\install.log).", zh: " 警告：{}（见 %ProgramData%\\plugin-launcher\\install.log）。", es: " Advertencias: {} (consulta %ProgramData%\\plugin-launcher\\install.log).", de: " Warnungen: {} (siehe %ProgramData%\\plugin-launcher\\install.log).", fr: " Avertissements : {} (voir %ProgramData%\\plugin-launcher\\install.log).", tr: " Uyarılar: {} (bkz. %ProgramData%\\plugin-launcher\\install.log).", tw: " 警告：{}（請參閱 %ProgramData%\\plugin-launcher\\install.log）。", uk: " Попереджень: {} (див. %ProgramData%\\plugin-launcher\\install.log).", w.len()) };
    Ok(format!("{} {}.{note}", p.name, if was { t!("обновлён", "updated", ja: "更新済み", pt: "atualizado", zh: "已更新", es: "actualizado", de: "aktualisiert", fr: "mis à jour", tr: "güncellendi", tw: "已更新", uk: "оновлено") } else { t!("установлен", "installed", ja: "インストール済み", pt: "instalado", zh: "已安装", es: "instalado", de: "installiert", fr: "installé", tr: "yüklendi", tw: "已安裝", uk: "установлено") }))
}

pub(crate) fn uninstall_plugin(i: usize) -> Result<String, String> {
    need_admin()?;
    let p = &PLUGINS[i];
    let (_, uninst) = p.actions.ok_or(t!("удаление недоступно", "uninstall is not available", ja: "アンインストールは利用できません", pt: "a desinstalação não está disponível", zh: "卸载不可用", es: "la desinstalación no está disponible", de: "Deinstallation nicht verfügbar", fr: "la désinstallation n’est pas disponible", tr: "gerikaldırma'n mümkün değil", tw: "解除安裝功能無法使用", uk: "видалення недоступне"))?;
    WARN.lock().unwrap().clear();
    init_soft();
    uninst().inspect_err(|e| log(&tf!("{}: ОШИБКА удаления {e}", "{}: uninstall ERROR {e}", ja: "{}: アンインストール エラー {e}", pt: "{}: ERRO ao desinstalar {e}", zh: "{}：卸载错误 {e}", es: "{}: ERROR al desinstalar {e}", de: "{}: FEHLER bei der Deinstallation {e}", fr: "{} : ERREUR de désinstallation {e}", tr: "{}: kaldırma HATASI {e}", tw: "{}：解除安裝錯誤 {e}", uk: "{}: ПОМИЛКА видалення {e}", p.name)))?;
    // the component's own uninstall can leave its guardian task, Run entry or shortcut behind;
    // sweep those too and say so plainly instead of reporting a clean removal
    let leftovers = sweep_orphans(&[p.name]);
    if !leftovers.is_empty() {
        log(&format!("{}: leftovers after uninstall: {}", p.name, leftovers.join("; ")));
        WARN.lock().unwrap().extend(leftovers);
    }
    updater_sync();
    sync_version_markers(); // removing the last stale component lets the version advance too
    let w = WARN.lock().unwrap().clone();
    log(&format!("{}: {} {}", p.name, t!("удалён", "removed", ja: "削除済み", pt: "removido", zh: "已移除", es: "quitado", de: "entfernt", fr: "supprimé", tr: "kaldırıldı", tw: "已移除", uk: "видалено"), w.join(" | ")));
    let note = if w.is_empty() { String::new() } else { tf!(" Предупреждений: {} (см. %ProgramData%\\plugin-launcher\\install.log).", " Warnings: {} (see %ProgramData%\\plugin-launcher\\install.log).", ja: " 警告: {} 件 (%ProgramData%\\plugin-launcher\\install.log を参照)。", pt: " Avisos: {} (veja %ProgramData%\\plugin-launcher\\install.log).", zh: " 警告：{}（见 %ProgramData%\\plugin-launcher\\install.log）。", es: " Advertencias: {} (consulta %ProgramData%\\plugin-launcher\\install.log).", de: " Warnungen: {} (siehe %ProgramData%\\plugin-launcher\\install.log).", fr: " Avertissements : {} (voir %ProgramData%\\plugin-launcher\\install.log).", tr: " Uyarılar: {} (bkz. %ProgramData%\\plugin-launcher\\install.log).", tw: " 警告：{}（請參閱 %ProgramData%\\plugin-launcher\\install.log）。", uk: " Попереджень: {} (див. %ProgramData%\\plugin-launcher\\install.log).", w.len()) };
    Ok(tf!("{} удалён.{note}", "{} removed.{note}", ja: "{} を削除しました。{note}", pt: "{} removido.{note}", zh: "{} 已移除。{note}", es: "{} quitado.{note}", de: "{} entfernt.{note}", fr: "{} supprimé.{note}", tr: "{} kaldırıldı.{note}", tw: "{} 已移除。{note}", uk: "{} видалено.{note}", p.name))
}
