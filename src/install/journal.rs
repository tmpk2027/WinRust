//! A plugin's change journal on disk (format: common/src/journal.rs).
//! Split by scope for per-user installs: HKCU entries live in the user's
//! journal under `%LOCALAPPDATA%\Programs\WinRust\journal`; HKLM/service
//! entries live only in the legacy administrator journal under Program Files.
//! A user-writable journal must never drive an elevated HKLM/service restore,
//! so playback ignores system entries found in the user file, and a standard
//! user leaves the system journal in place with a plain optional-admin note.
use crate::*;
pub(crate) use i18n::journal::{Entry, svc_mode};

mod ops;

pub(crate) struct Journal {
    user: PathBuf,
    system: PathBuf,
}

pub(crate) fn svc_key(name: &str) -> String {
    format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{name}")
}

fn is_system(e: &Entry) -> bool {
    match e {
        Entry::Svc { .. } => true,
        Entry::Reg { key, .. } => !key.to_ascii_uppercase().starts_with(r"HKCU\") && !key.to_ascii_uppercase().starts_with(r"HKEY_CURRENT_USER\"),
    }
}

fn ensure_file(path: &Path, entries: &[Entry]) -> Result<(), String> {
    // A corrupt journal (a cut-short write, an antivirus edit) used to abort
    // every install and uninstall of the component forever, with the same
    // error on every retry. Quarantine it next to itself and start a fresh
    // one: the old values in it are lost, said plainly as a warning, but the
    // component installs and removes again.
    if path.is_file() && ops::entries_at(path).is_err() {
        let bad = path.with_extension(format!("bad-{}", std::process::id()));
        if fs::rename(path, &bad).is_ok() {
            soft(&path.display().to_string(), Err(tf!("журнал изменений повреждён и отложен в {}: прежние значения из него не восстановятся", "the change journal was corrupt and was set aside as {}: its old values will not be restored", zh: "改动日志已损坏，已移到 {}：里面的旧值无法恢复", tw: "異動日誌已損壞，已移到 {}：裡面的舊值無法復原", bad.display())));
        }
    }
    match fs::metadata(path) {
        Ok(_) => ops::entries_at(path).map(|_| ()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            let text: String = entries.iter().filter_map(Entry::line).map(|l| l + "\n").collect();
            match fs::OpenOptions::new().write(true).create_new(true).open(path) {
                Ok(mut f) => f.write_all(text.as_bytes()).and_then(|_| f.sync_all())
                    .map_err(|e| format!("{}: {e}", path.display())),
                // another installer created it in between: that copy counts
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => ops::entries_at(path).map(|_| ()),
                Err(e) => Err(format!("{}: {e}", path.display())),
            }
        }
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// A value as the journal stores it: (type, data), DWORD data in decimal. None = no such value.
pub(crate) fn reg_get(key: &str, name: &str) -> Result<Option<(String, String)>, String> {
    let path = i18n::reg::user_path(key);
    let o = match out("reg", &["query", key, "/v", name]) {
        Ok(o) => o,
        Err(e) if i18n::reg::exists(&path, Some(name)) => return Err(e),
        Err(_) => return Ok(None),
    };
    let bad = || format!("reg query {key} /v {name}: {}", o.trim());
    let (ty, d) = i18n::reg::value(&o).ok_or_else(bad)?;
    let d = if ty == "REG_DWORD" { i18n::reg::dword(&o).ok_or_else(bad)?.to_string() } else { i18n::reg::get_text(&path, name).unwrap_or_else(|| d.to_string()) };
    Ok(Some((ty.to_string(), d)))
}

impl Journal {
    pub(crate) fn open(plugin: &str, legacy: impl FnOnce() -> Vec<Entry>) -> Result<Journal, String> {
        let j = Journal {
            user: winrust_common::install::home().join("journal").join(format!("{plugin}.txt")),
            system: legacy_base().join(r"WinRust\journal").join(format!("{plugin}.txt")),
        };
        let need_legacy = !j.user.is_file() || (elevated() && !j.system.is_file());
        let entries = if need_legacy { legacy() } else { Vec::new() };
        let user_entries: Vec<Entry> = entries.iter().filter(|e| !is_system(e)).cloned().collect();
        ensure_file(&j.user, &user_entries)?;
        if elevated() {
            let system_entries: Vec<Entry> = entries.iter().filter(|e| is_system(e)).cloned().collect();
            ensure_file(&j.system, &system_entries)?;
        } else if j.system.is_file() {
            let _ = ops::entries_at(&j.system); // readable check only; never replayed unelevated
        }
        Ok(j)
    }

    fn file_for(&self, e: &Entry) -> Result<&Path, String> {
        if is_system(e) {
            if !elevated() {
                return Err(t!("системное изменение пропущено без прав администратора (необязательно: запустите WinRust от имени администратора, чтобы выполнить и это)",
                    "system change skipped without administrator rights (optional: run WinRust as administrator to do this part too)",
                    ja: "管理者権限がないためシステム変更をスキップしました（任意: この部分も行う場合は管理者として実行してください）",
                    pt: "alteração do sistema ignorada sem direitos de administrador (opcional: execute o WinRust como administrador para fazer esta parte também)",
                    zh: "没有管理员权限，已跳过系统级改动（可选：以管理员身份运行 WinRust 可连这部分一起做）",
                    es: "cambio del sistema omitido sin derechos de administrador (opcional: ejecuta WinRust como administrador para hacer también esta parte)",
                    de: "Systemänderung ohne Administratorrechte übersprungen (optional: WinRust als Administrator ausführen, um auch diesen Teil zu erledigen)",
                    fr: "modification système ignorée sans droits d’administrateur (facultatif : lancez WinRust en tant qu’administrateur pour faire aussi cette partie)",
                    tr: "sistem değişikliği yönetici hakkı olmadan atlandı (isteğe bağlı: bu kısmı da yapmak için WinRust'u yönetici olarak çalıştırın)",
                    tw: "沒有系統管理員權限，已略過系統級改動（可選：以系統管理員身分執行 WinRust 可連這部分一起做）",
                    uk: "системну зміну пропущено без прав адміністратора (необов’язково: запустіть WinRust від імені адміністратора, щоб виконати і це)").into());
            }
            Ok(&self.system)
        } else {
            Ok(&self.user)
        }
    }

    pub(crate) fn set_reg(&self, key: &str, name: &str, ty: &str, data: &str) -> Result<(), String> {
        let entry = Entry::Reg { key: key.into(), name: name.into(), old: reg_get(key, name)? };
        let file = self.file_for(&entry)?.to_path_buf();
        ops::record_and_apply(&file, entry, || run("reg", &["add", key, "/v", name, "/t", ty, "/d", data, "/f"]))
    }

    pub(crate) fn set_svc(&self, name: &str, mode: &str) -> Result<(), String> {
        let k = svc_key(name);
        let old = svc_mode(reg_dword(&k, "Start"), reg_dword(&k, "DelayedAutostart")).ok_or(tf!("служба {name}: неизвестный тип запуска", "service {name}: unknown start type", ja: "サービス {name}: 開始の種類が不明です", pt: "serviço {name}: tipo de início desconhecido", zh: "服务 {name}：未知的启动类型", es: "servicio {name}: tipo de inicio desconocido", de: "Dienst {name}: unbekannter Starttyp", fr: "service {name} : type de démarrage inconnu", tr: "servis {name}: bilinemeyen başlangıç tipi", tw: "服務 {name}：未知的啟動類型", uk: "служба {name}: невідомий тип запуску"))?;
        let entry = Entry::Svc { name: name.into(), mode: old.into() };
        let file = self.file_for(&entry)?.to_path_buf();
        ops::record_and_apply(&file, entry, || run("sc.exe", &["config", name, "start=", mode]))
    }

    fn play(&self) -> Result<(), String> {
        // user entries first (newest first inside), then system entries when elevated
        let user_entries = if self.user.is_file() { ops::entries_at(&self.user).unwrap_or_default() } else { Vec::new() };
        let mut errs = Vec::new();
        for e in user_entries.iter().rev().filter(|e| !is_system(e)) {
            if let Err(err) = restore(e) { errs.push(err); }
        }
        if self.system.is_file() {
            if elevated() {
                for e in ops::entries_at(&self.system).unwrap_or_default().iter().rev().filter(|e| is_system(e)) {
                    if let Err(err) = restore(e) { errs.push(err); }
                }
            } else {
                let _ = optional_admin("Windows Search / system settings restore");
            }
        }
        if errs.is_empty() { Ok(()) } else { Err(errs.join("; ")) }
    }

    /// Puts everything back while the plugin stays installed; journals stay, emptied where restored.
    pub(crate) fn give_back(&self) -> Result<(), String> {
        self.play()?;
        let _ = fs::write(&self.user, "");
        if elevated() && self.system.is_file() {
            let _ = fs::write(&self.system, "");
        }
        Ok(())
    }

    /// Puts everything back for an uninstall. The system journal is deleted
    /// only by an elevated run; a standard user leaves it for optional cleanup.
    pub(crate) fn undo(&self) -> Result<(), String> {
        self.play()?;
        let _ = fs::remove_file(&self.user);
        if let Some(d) = self.user.parent() { let _ = fs::remove_dir(d); }
        if elevated() {
            let _ = fs::remove_file(&self.system);
            if let Some(d) = self.system.parent() { let _ = fs::remove_dir(d); }
        }
        Ok(())
    }
}

fn restore(e: &Entry) -> Result<(), String> {
    ops::restore_with(e, run, reg_get, soft)
}
