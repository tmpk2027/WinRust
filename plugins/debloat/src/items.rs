use crate::catalog::{BLOCK, DEF_PROCS, HOSTS_BEGIN, UPD_TASKS, WINGET_TASK, upd_services};
use crate::journal::Log;
use crate::probe::{
    Val, defender_exclusions, defender_paths, flush_out, has_winget, hosts_block, hosts_path, ps, psq,
    read_hosts, reg_is_user, reg_set, reg_val, run, start_mode, task_enabled, tasks, write_hosts,
};
use std::{env, io};
use winrust_common::{t, tf};

/// A system item a standard-user run leaves for the one administrator
/// confirmation at the end. Said out loud per item, so the per-user part
/// never pretends to be the whole group and nothing is silently dropped.
pub(crate) fn note_system(name: &str) {
    println!("{}", tf!("системный {name}: будет один запрос подтверждения администратора", "system {name}: one administrator confirmation will be asked", ja: "システム {name}: 管理者確認が一度表示されます", pt: "sistema {name}: uma confirmação de administrador será pedida", zh: "系统项 {name}：将弹出一次管理员确认", es: "sistema {name}: se pedirá una confirmación de administrador", de: "System {name}: eine Administratorbestätigung wird erfragt", fr: "système {name} : une confirmation d’administrateur sera demandée", tr: "sistem {name}: bir kez yönetici onayı istenecek", tw: "系統項目 {name}：將彈出一次系統管理員確認", ko: "시스템 {name}: 관리자 확인을 한 번 요청합니다", uk: "системний {name}: буде один запит підтвердження адміністратора"));
    flush_out();
}

/// The left-margin marker of an apply line: six columns in every language, so the text after it starts in the same column.
fn done(ok: bool) -> &'static str {
    if ok {
        t!("готово", "done  ", ja: "完了  ", pt: "pronto", zh: "完成  ", es: "listo", de: "fertig  ", fr: "terminé  ", tr: "tamamlandı  ", tw: "完成  ", uk: "готово  ")
    } else {
        t!("ОШИБКА", "FAILED", ja: "失敗  ", pt: "FALHOU", zh: "失败  ", es: "FALLÓ", de: "FEHLER", fr: "ÉCHEC", tr: "BAŞARISIZ", tw: "失敗", uk: "ПОМИЛКА")
    }
}

pub(crate) fn apply_services(list: &[(&str, &str)], log: &mut Log, admin: bool) -> Result<(u32, u32), String> {
    apply_services_with(list, log, admin, start_mode, winrust_common::svc::set_start, winrust_common::svc::stop)
}

/// `(failed, skipped)`: without administrator rights every service that would
/// change waits for the one administrator confirmation and is named,
pub(crate) fn apply_services_with(list: &[(&str, &str)], log: &mut Log, admin: bool, mut query: impl FnMut(&str) -> Option<&'static str>, mut set_start: impl FnMut(&str, &str) -> bool, mut stop: impl FnMut(&str) -> bool) -> Result<(u32, u32), String> {
    let (mut failed, mut skipped) = (0, 0);
    for (svc, _) in list {
        match query(svc) {
            None => println!("{}", tf!("пропуск {0}: не найдена", "skip   {0}: not present", ja: "スキップ {0}: 見つかりません", pt: "ignorar {0}: não existe", zh: "跳过   {0}：不存在", es: "omite  {0}: no existe", de: "überspr. {0}: nicht vorhanden", fr: "ignoré   {0} : absent", tr: "atla   {0}: mevcut değil", tw: "略過   {0}：不存在", uk: "пропуск {0}: не знайдено", svc)),
            Some("disabled") => println!("{}", tf!("пропуск {0}: уже отключена", "skip   {0}: already disabled", ja: "スキップ {0}: すでに無効です", pt: "ignorar {0}: já está desativado", zh: "跳过   {0}：已禁用", es: "omite  {0}: ya deshabilitado", de: "überspr. {0}: bereits deaktiviert", fr: "ignoré   {0} : déjà désactivé", tr: "atla   {0}: zaten kapalı", tw: "略過   {0}：已停用", uk: "пропуск {0}: уже вимкнено", svc)),
            Some(_) if !admin => {
                skipped += 1;
                note_system(svc);
            }
            Some(mode) => {
                let ok = log.record(&format!("svc|{svc}|{mode}"), || set_start(svc, "disabled"))?;
                if ok { stop(svc); }
                failed += !ok as u32;
                println!("{}", tf!("{0}  {1}: {2} -> disabled", "{0}  {1}: {2} -> disabled", ja: "{0}  {1}: {2} -> disabled", pt: "{0}  {1}: {2} -> disabled", zh: "{0}  {1}: {2} -> disabled", es: "{0}  {1}: {2} -> deshabilitado", fr: "{0}  {1} : {2} -> désactivé", tr: "{0}  {1}: {2} -> kapalı", tw: "{0}  {1}：{2} -> disabled", uk: "{0}  {1}: {2} -> вимкнено", done(ok), svc, mode));
                flush_out();
            }
        }
    }
    Ok((failed, skipped))
}

/// `(failed, skipped)`: HKCU values apply for a standard user; HKLM values
/// that would change wait for the one administrator confirmation, named.
pub(crate) fn apply_regs(list: &[(&str, &str, u32, &str)], log: &mut Log, admin: bool) -> Result<(u32, u32), String> {
    let (mut failed, mut skipped) = (0, 0);
    for (key, value, data, _) in list {
        let old = match reg_val(key, value) {
            Val::Dword(d) if d == *data => {
                println!("{}", tf!("пропуск {value}: уже {data}", "skip   {value}: already {data}", ja: "スキップ {value}: すでに {data}", pt: "ignorar {value}: já é {data}", zh: "跳过   {value}：已经是 {data}", es: "omite  {value}: ya es {data}", de: "überspr. {value}: bereits {data}", fr: "ignoré   {value} : déjà {data}", tr: "atla   {value}: zaten {data}", tw: "略過   {value}：已經是 {data}", uk: "пропуск {value}: уже {data}"));
                continue;
            }
            Val::Other => {
                println!("{}", tf!("пропуск {value}: не DWORD, не трогаем", "skip   {value}: not a DWORD, left alone", ja: "スキップ {value}: DWORD ではないため変更しません", pt: "ignorar {value}: não é DWORD, mantido", zh: "跳过   {value}：不是 DWORD，保持不变", es: "omite  {value}: no es un DWORD, se deja como está", de: "überspr. {value}: kein DWORD, bleibt unverändert", fr: "ignoré   {value} : n’est pas un DWORD, laissé inchangé", tr: "atla   {value}: DWORD değil, dokunulmadı", tw: "略過   {value}：非 DWORD 類型，保持不變", uk: "пропуск {value}: не DWORD, не чіпаємо"));
                continue;
            }
            Val::Dword(d) => d.to_string(),
            Val::Missing => "-".into(),
        };
        if !admin && !reg_is_user(key) {
            skipped += 1;
            note_system(value);
            continue;
        }
        let ok = log.record(&format!("reg|{key}|{value}|{old}"), || reg_set(key, value, *data))?;
        failed += !ok as u32;
        println!("{}", tf!("{0}  {value} = {data}", "{0}  {value} = {data}", ja: "{0}  {value} = {data}", pt: "{0}  {value} = {data}", zh: "{0}  {value} = {data}", es: "{0}  {value} = {data}", tw: "{0}  {value} = {data}", uk: "{0}  {value} = {data}", done(ok)));
        flush_out();
    }
    Ok((failed, skipped))
}

/// `(failed, skipped)`: scheduled tasks are system items. Enumeration is
/// the slow part (schtasks), so callers prefetch it on a background thread
/// while the fast per-user items are applied, then hand the list here.
pub(crate) fn apply_tasks_found(found: Vec<String>, log: &mut Log, admin: bool) -> Result<(u32, u32), String> {
    let (mut failed, mut skipped) = (0, 0);
    for t in found {
        if task_enabled(&t) != Some(true) {
            println!("{}", tf!("пропуск {t}: уже отключена", "skip   {t}: already disabled", ja: "スキップ {t}: すでに無効です", pt: "ignorar {t}: já está desativada", zh: "跳过   {t}：已禁用", es: "omite  {t}: ya deshabilitada", de: "überspr. {t}: bereits deaktiviert", fr: "ignoré   {t} : déjà désactivée", tr: "atla   {t}: zaten kapalı", tw: "略過   {t}：已停用", uk: "пропуск {t}: уже вимкнено"));
            continue;
        }
        if !admin {
            skipped += 1;
            note_system(&t);
            continue;
        }
        let ok = log.record(&format!("task|{t}"), || run("schtasks.exe", &["/change", "/tn", &t, "/disable"]).0)?;
        failed += !ok as u32;
        println!("{}", tf!("{0}  {t}: отключена", "{0}  {t}: disabled", ja: "{0}  {t}: 無効にしました", pt: "{0}  {t}: desativada", zh: "{0}  {t}：已禁用", es: "{0}  {t}: deshabilitada", de: "{0}  {t}: deaktiviert", fr: "{0}  {t} : désactivée", tr: "{0}  {t}: kapatıldı", tw: "{0}  {t}：已停用", uk: "{0}  {t}: вимкнено", done(ok)));
        flush_out();
    }
    Ok((failed, skipped))
}


pub(crate) fn can_replace_updaters(winget_present: bool) -> Result<(), String> {
    if winget_present {
        Ok(())
    } else {
        Err(tf!("пропуск {WINGET_TASK}: winget не установлен (App Installer из Store); службы обновления не изменены", "skip   {WINGET_TASK}: winget is not installed (App Installer from the Store); updaters left enabled", ja: "スキップ {WINGET_TASK}: winget がインストールされていません (Store のアプリ インストーラー)。更新サービスは変更されませんでした", pt: "ignorar {WINGET_TASK}: o winget não está instalado (Instalador de Aplicativos da Store); atualizadores mantidos ativos", zh: "跳过   {WINGET_TASK}：未安装 winget（商店里的应用安装程序）；更新服务保持启用", es: "omite  {WINGET_TASK}: winget no está instalado (Instalador de aplicación de la Store); actualizadores sin cambios", de: "überspr. {WINGET_TASK}: winget ist nicht installiert (App-Installer aus dem Store); Updater unverändert", fr: "ignoré   {WINGET_TASK} : winget n’est pas installé (Installeur d’applications du Store) ; services de mise à jour conservés", tr: "atla   {WINGET_TASK}: winget yüklü değil (Store'daki App Installer gerekir); güncelleyiciler değiştirilmedi", tw: "略過   {WINGET_TASK}：未安裝 winget（Microsoft Store 的應用程式安裝程式）；更新服務維持啟用", uk: "пропуск {WINGET_TASK}: winget не встановлено (App Installer із Store); служби оновлення залишено увімкненими"))
    }
}

pub(crate) fn apply_updaters(log: &mut Log) -> Result<u32, String> {
    can_replace_updaters(has_winget())?;
    // task enumeration in the background while the winget task is created
    let found = std::thread::spawn(|| tasks(UPD_TASKS));
    // our task first: without it the apps' own updaters have to stay on
    if task_enabled(WINGET_TASK).is_some() {
        println!("{}", tf!("пропуск {WINGET_TASK}: уже есть", "skip   {WINGET_TASK}: already there", ja: "スキップ {WINGET_TASK}: すでにあります", pt: "ignorar {WINGET_TASK}: já existe", zh: "跳过   {WINGET_TASK}：已存在", es: "omite  {WINGET_TASK}: ya existe", de: "überspr. {WINGET_TASK}: bereits vorhanden", fr: "ignoré   {WINGET_TASK} : déjà présent", tr: "atla   {WINGET_TASK}: zaten var", tw: "略過   {WINGET_TASK}：已存在", uk: "пропуск {WINGET_TASK}: уже є"));
    } else {
        // as the signed-in user (winget is a per-user app), elevated so installers do not ask; no window (conhost --headless).
        // Nothing is looked up in folders the user can write (PATH, the WindowsApps alias, their PowerShell modules): a planted
        // winget.cmd there would run as administrator. winget.exe is taken from the installed package itself.
        let user = env::var(winrust_common::reg::SID_ENV).ok().filter(|s| winrust_common::reg::valid_sid(s)).map_or("([Security.Principal.WindowsIdentity]::GetCurrent().Name)".to_string(), |s| psq(&s));
        let system32 = format!(r"{}\System32", winrust_common::launch::windows_dir());
        let upgrade = r"$env:PSModulePath=$PSHOME+'\Modules'; $p=Get-AppxPackage Microsoft.DesktopAppInstaller | Where-Object {$_.PackageFamilyName -eq 'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe'} | Select-Object -First 1; & ($p.InstallLocation+'\winget.exe') upgrade --all --silent --accept-source-agreements --accept-package-agreements --disable-interactivity";
        let conhost = psq(&format!(r"{system32}\conhost.exe"));
        let argument = psq(&format!(r#"--headless {system32}\WindowsPowerShell\v1.0\powershell.exe -NoProfile -NonInteractive -Command "{upgrade}""#));
        let dir = psq(&system32);
        let script = format!(
            "$a=New-ScheduledTaskAction -Execute {conhost} -WorkingDirectory {dir} -Argument {argument}; \
             $t=New-ScheduledTaskTrigger -Weekly -DaysOfWeek Sunday -At 12:00; \
             $s=New-ScheduledTaskSettingsSet -StartWhenAvailable -RunOnlyIfNetworkAvailable -AllowStartIfOnBatteries -ExecutionTimeLimit (New-TimeSpan -Hours 2); \
             $p=New-ScheduledTaskPrincipal -UserId {user} -LogonType Interactive -RunLevel Highest; \
             Register-ScheduledTask -TaskPath '\\WinRust\\' -TaskName 'Update apps' -Action $a -Trigger $t -Settings $s -Principal $p -Force -ErrorAction Stop | Out-Null"
        );
        let ok = log.record(&format!("newtask|{WINGET_TASK}"), || ps(&script).0)?;
        println!("{}", tf!("{0}  {WINGET_TASK}: еженедельно winget upgrade --all (в воскресенье в 12:00 или при следующем запуске)", "{0}  {WINGET_TASK}: weekly winget upgrade --all (Sunday 12:00, or at the next start)", ja: "{0}  {WINGET_TASK}: 毎週 winget upgrade --all (日曜 12:00、または次回起動時)", pt: "{0}  {WINGET_TASK}: winget upgrade --all semanalmente (domingo às 12:00 ou na próxima inicialização)", zh: "{0}  {WINGET_TASK}：每周 winget upgrade --all（周日 12:00，或下次启动时）", es: "{0}  {WINGET_TASK}: winget upgrade --all semanal (domingo 12:00, o en el próximo inicio)", de: "{0}  {WINGET_TASK}: wöchentlich winget upgrade --all (sonntags 12:00 Uhr oder beim nächsten Start)", fr: "{0}  {WINGET_TASK} : mise à jour hebdomadaire avec winget upgrade --all (dimanche à 12 :00, ou au prochain démarrage)", tr: "{0}  {WINGET_TASK}: haftalık winget upgrade --all (Pazar 12.00 veya sonraki açılışta)", tw: "{0}  {WINGET_TASK}：每週執行 winget upgrade --all（週日 12:00，或於下次啟動時）", uk: "{0}  {WINGET_TASK}: щотижнево winget upgrade --all (щонеділі о 12:00 або під час наступного запуску)", done(ok)));
        if !ok { return Ok(1); }
    }
    // elevated only (apply refuses this group otherwise): nothing is skipped
    Ok(apply_services(&upd_services(), log, true)?.0
        + apply_tasks_found(found.join().unwrap_or_default(), log, true)?.0)
}

pub(crate) fn apply_defender(log: &mut Log) -> Result<u32, String> {
    let have = defender_exclusions()?;
    let paths: Vec<String> = defender_paths().into_iter().filter(|p| !have.contains(&p.to_lowercase())).collect();
    let procs: Vec<&str> = DEF_PROCS.iter().copied().filter(|p| !have.contains(&p.to_lowercase())).collect();
    if paths.is_empty() && procs.is_empty() {
        println!("{}", t!("пропуск новых исключений нет", "skip   nothing new to exclude", ja: "スキップ 新しく除外するものはありません", pt: "ignorar nada novo para excluir", zh: "跳过   没有新的排除项", es: "omite  nada nuevo que excluir", de: "überspr. keine neuen Ausschlüsse", fr: "ignoré   rien de nouveau à exclure", tr: "atla   yeni istisna yok", tw: "略過   沒有新的排除項目", uk: "пропуск: нових винятків немає"));
        return Ok(0);
    }
    let before = log.len(true);
    for p in &paths {
        log.line(&format!("mpx|path|{p}"))?;
    }
    for p in &procs {
        log.line(&format!("mpx|proc|{p}"))?;
    }
    let list = |v: &[&str]| v.iter().map(|s| psq(s)).collect::<Vec<_>>().join(",");
    let mut cmd = "Add-MpPreference -ErrorAction Stop".to_string();
    if !paths.is_empty() {
        cmd += &format!(" -ExclusionPath {}", list(&paths.iter().map(String::as_str).collect::<Vec<_>>()));
    }
    if !procs.is_empty() {
        cmd += &format!(" -ExclusionProcess {}", list(&procs));
    }
    let ok = ps(&cmd).0;
    if !ok {
        let _ = ps(&cmd.replacen("Add-", "Remove-", 1)); // in case a part of them got in
        log.cut(true, before);
    }
    for p in paths.iter().map(String::as_str).chain(procs.iter().copied()) {
        println!("{}", tf!("{0}  исключить {1}", "{0}  exclude {1}", ja: "{0}  除外 {1}", pt: "{0}  excluir {1}", zh: "{0}  排除 {1}", es: "{0}  excluir {1}", de: "{0}  Ausschluss {1}", fr: "{0}  exclusion {1}", tr: "{0}  istisna {1}", tw: "{0}  排除 {1}", uk: "{0}  виключити {1}", done(ok), p));
    }
    Ok(!ok as u32)
}

pub(crate) fn apply_dns(log: &mut Log) -> Result<u32, String> {
    let path = hosts_path();
    let text = match read_hosts(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())), // unreadable is not empty: writing would wipe it
    };
    if text.contains(HOSTS_BEGIN) {
        println!("{}", t!("пропуск hosts: блок уже на месте", "skip   hosts: the block is already there", ja: "スキップ hosts: ブロックはすでにあります", pt: "ignorar hosts: o bloco já está lá", zh: "跳过   hosts：该区块已存在", es: "omite  hosts: el bloque ya está", de: "überspr. hosts: Der Block ist bereits vorhanden", fr: "ignoré   hosts : le blocage est déjà en place", tr: "atla   hosts: engelleme zaten var", tw: "略過   hosts：封鎖區塊已存在", uk: "пропуск hosts: блок уже на місці"));
        return Ok(0);
    }
    let before = log.len(true);
    log.line("hosts|block")?;
    let new = format!("{}\r\n\r\n{}", text.trim_end_matches(['\r', '\n']), hosts_block());
    let ok = write_hosts(&path, new.trim_start_matches(['\r', '\n'])).is_ok();
    if !ok && !read_hosts(&path).is_ok_and(|now| now.contains(HOSTS_BEGIN)) {
        log.cut(true, before); // nothing was changed: no phantom undo entry
    }
    let _ = run("ipconfig.exe", &["/flushdns"]);
    println!("{}", tf!("{0}  hosts: заблокировано доменов: {1}", "{0}  hosts: {1} domains blocked", ja: "{0}  hosts: {1} 個のドメインをブロックしました", pt: "{0}  hosts: {1} domínios bloqueados", zh: "{0}  hosts：已拦截 {1} 个域名", es: "{0}  hosts: {1} dominios bloqueados", de: "{0}  hosts: {1} Domains blockiert", fr: "{0}  hosts : {1} domaines bloqués", tr: "{0}  hosts: {1} alan adı engellendi", tw: "{0}  hosts：已封鎖 {1} 個網域", uk: "{0}  hosts: заблоковано доменів: {1}", done(ok), BLOCK.len()));
    Ok(!ok as u32)
}

