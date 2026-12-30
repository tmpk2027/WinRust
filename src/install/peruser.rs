//! Per-user install paths and the optional-administrator boundary.
use crate::*;

/// Legacy all-users data folder, read/cleaned only for migration.
pub(crate) fn program_data() -> PathBuf {
    PathBuf::from(winrust_common::launch::program_data_dir())
}

/// Where new components go: the signed-in user's `%LOCALAPPDATA%\Programs`.
pub(crate) fn install_base() -> PathBuf { winrust_common::install::install_base() }

/// The old administrator install base (Program Files), for migration/cleanup.
pub(crate) fn legacy_base() -> PathBuf { winrust_common::install::legacy_base() }

pub(crate) fn elevated() -> bool { winrust_common::proc::elevated() }

/// True when an optional system-wide step may run; otherwise records, in plain
/// words, that it was skipped and how to do it. Never blocks the per-user part.
pub(crate) fn optional_admin(what: &str) -> bool {
    if elevated() { return true; }
    WARN.lock().unwrap().push(tf!("{what}: пропущено без прав администратора (необязательно: запустите WinRust от имени администратора, чтобы выполнить и это)",
        "{what}: skipped without administrator rights (optional: run WinRust as administrator to do this part too)",
        ja: "{what}: 管理者権限がないためスキップしました（任意: この部分も行う場合は管理者として実行してください）",
        pt: "{what}: ignorado sem direitos de administrador (opcional: execute o WinRust como administrador para fazer esta parte também)",
        zh: "{what}：没有管理员权限，已跳过（可选：以管理员身份运行 WinRust 可连这部分一起做）",
        es: "{what}: omitido sin derechos de administrador (opcional: ejecuta WinRust como administrador para hacer también esta parte)",
        de: "{what}: ohne Administratorrechte übersprungen (optional: WinRust als Administrator ausführen, um auch diesen Teil zu erledigen)",
        fr: "{what} : ignoré sans droits d’administrateur (facultatif : lancez WinRust en tant qu’administrateur pour faire aussi cette partie)",
        tr: "{what}: yönetici hakkı olmadan atlandı (isteğe bağlı: bu kısmı da yapmak için WinRust'u yönetici olarak çalıştırın)",
        tw: "{what}：沒有系統管理員權限，已略過（可選：以系統管理員身分執行 WinRust 可連這部分一起做）",
        uk: "{what}: пропущено без прав адміністратора (необов’язково: запустіть WinRust від імені адміністратора, щоб виконати і це)"));
    false
}

/// A component file in the per-user install or the legacy administrator one.
pub(crate) fn any_component_file(rel: &str) -> bool {
    winrust_common::install::component_path(rel).is_file()
}

/// When UAC was answered by another administrator, files created in the
/// signed-in user's folders would belong to that admin and the user could not
/// update them later without elevation again: hand them back.
pub(crate) fn ensure_user_access(path: &Path) {
    if !elevated() || !path.exists() { return; }
    let sid = task_sid();
    if sid.is_empty() { return; }
    let d = path.display().to_string();
    let grant = format!("*{sid}:(OI)(CI)F");
    // a refused grant means the next per-user update cannot overwrite these
    // files: say so instead of failing silently then
    soft(&d, run("icacls", &[&d, "/grant", &grant, "/t", "/c", "/q"]));
}

/// Start Menu shortcut in the signed-in user's Start Menu.
pub(crate) fn start_lnk(name: &str) -> PathBuf {
    let base = winrust_common::install::roaming_app_data()
        .or_else(|| winrust_common::install::user_profile_dir().map(|p| p.join(r"AppData\Roaming")))
        .unwrap_or_else(|| PathBuf::from(winrust_common::launch::program_data_dir()));
    base.join(format!(r"Microsoft\Windows\Start Menu\Programs\{name}.lnk"))
}

/// The old all-users Start Menu shortcut, removed on uninstall/migration.
pub(crate) fn legacy_start_lnk(name: &str) -> PathBuf {
    program_data().join(format!(r"Microsoft\Windows\Start Menu\Programs\{name}.lnk"))
}

