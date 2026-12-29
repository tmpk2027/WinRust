use crate::*;

pub(crate) const TASK: &str = "rs-search";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

pub(crate) fn ps(script: &str) -> Result<String, String> {
    let o = std::process::Command::new(winrust_common::launch::system_program("powershell"))
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| winrust_common::tf!("не удалось запустить PowerShell: {e}", "cannot run powershell: {e}", zh: "无法启动 PowerShell：{e}", ja: "PowerShell を起動できません：{e}", pt: "Falha ao iniciar o PowerShell: {e}", cs: "Nelze spustit PowerShell: {e}", de: "PowerShell konnte nicht gestartet werden: {e}", fr: "Impossible de lancer PowerShell : {e}", tr: "PowerShell başlatılamadı: {e}", ko: "PowerShell을 실행할 수 없습니다: {e}", tw: "無法執行 PowerShell：{e}", uk: "не вдалося запустити powershell: {e}", es: "no se puede ejecutar powershell: {e}"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).into_owned())
    }
}

/// Escapes a value for a PowerShell single-quoted literal (`'...'`), including Unicode single-quote
/// characters that PowerShell also parses as string delimiters.
fn ps_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        out.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
    }
    out
}

pub(crate) fn whoami_script(whoami: &str) -> String {
    format!("& '{}' /user /fo csv /nh", ps_escape(whoami))
}

/// `%LOCALAPPDATA%\Programs\rs-search`: a standard user installs, updates and
/// removes it without administrator rights.
pub(crate) fn install_dir() -> std::path::PathBuf {
    winrust_common::install::component_dir("rs-search")
}

/// The pre-per-user layout, recognised only so install/uninstall can say
/// honestly when a legacy SYSTEM task or folder is left behind.
pub(crate) fn legacy_install_dir() -> std::path::PathBuf {
    PathBuf::from(winrust_common::launch::program_files_dir()).join("rs-search")
}

pub(crate) fn legacy_cache_dir() -> std::path::PathBuf {
    PathBuf::from(winrust_common::launch::windows_dir()).join(r"System32\config\systemprofile\AppData\Local\rs-search")
}

/// Task names are machine-global, so the per-user task carries the user's
/// SID: two users on one PC each keep their own `rs-search-<sid>-C`, and
/// neither overwrites the other's. The legacy SYSTEM task was `rs-search-C`.
fn current_sid() -> Result<String, String> {
    // the installer passes the signed-in user's SID when UAC was answered with another administrator
    if let Some(sid) = env::var(winrust_common::reg::SID_ENV).ok().filter(|s| winrust_common::reg::valid_sid(s)) {
        return Ok(sid);
    }
    let who = ps(&whoami_script(&winrust_common::launch::system_program("whoami")))?;
    let sid = who.trim().rsplit('"').nth(1).unwrap_or("").to_string(); // "DOM\user","S-1-5-..."
    if winrust_common::reg::valid_sid(&sid) {
        Ok(sid)
    } else {
        Err(winrust_common::tf!("не удалось определить ваш SID по данным: {who}", "cannot determine your SID from: {who}", zh: "无法从以下信息确定用户 SID：{who}", ja: "SID を特定できません：{who}", pt: "Não foi possível identificar seu SID em: {who}", cs: "Nelze určit SID uživatele z: {who}", de: "Benutzer-SID konnte nicht ermittelt werden: {who}", fr: "Impossible de déterminer votre SID à partir de : {who}", tr: "SID belirlenemedi: {who}", ko: "사용자 SID를 확인할 수 없습니다: {who}", tw: "無法從以下內容判斷你的 SID：{who}", uk: "не вдалося визначити ваш SID із: {who}", es: "no se puede determinar tu SID a partir de: {who}"))
    }
}

/// Registers and starts one logon task per drive, as the current user with a
/// limited (LeastPrivilege) token — no SYSTEM task, no boot trigger. A drive
/// whose task (the user's own, or the legacy SYSTEM one) was disabled in
/// Task Scheduler stays disabled and is not started. Prints one line per
/// drive: `task C` started, `off C` kept disabled, `legacy C` a legacy
/// SYSTEM task for that drive still exists (it may keep serving the drive;
/// only an optional administrator run can remove it).
pub(crate) fn task_script(drives: &[char], exe: &str, sid: &str) -> String {
    assert!(drives.iter().all(char::is_ascii_alphabetic), "invalid drive letters: {drives:?}");
    assert!(winrust_common::reg::valid_sid(sid), "invalid SID: {sid}");
    let list = drives.iter().map(|d| format!("'{d}'")).collect::<Vec<_>>().join(",");
    let exe = ps_escape(exe);
    format!(
        "$sid = '{sid}'; \
         try {{ $user = (New-Object System.Security.Principal.SecurityIdentifier($sid)).Translate([System.Security.Principal.NTAccount]).Value }} catch {{ $user = $sid }}; \
         $off = @(Get-ScheduledTask -TaskName '{TASK}-*' -ErrorAction SilentlyContinue | Where-Object State -eq 'Disabled' | ForEach-Object TaskName); \
         $legacy = @(Get-ScheduledTask -TaskName '{TASK}-?' -ErrorAction SilentlyContinue | ForEach-Object TaskName); \
         $t = New-ScheduledTaskTrigger -AtLogOn -User $user; \
         $p = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited; \
         $s = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1); \
         foreach ($d in {list}) {{ \
           $n = \"{TASK}-$sid-$d\"; $old = \"{TASK}-$d\"; \
           $a = New-ScheduledTaskAction -Execute '{exe}' -Argument \"-d $d --serve\"; \
           Register-ScheduledTask -TaskName $n -Action $a -Trigger $t -Principal $p -Settings $s -Force | Out-Null; \
           if (($off -contains $n) -or ($off -contains $old)) {{ Disable-ScheduledTask -TaskName $n | Out-Null; \"off $d\" }} \
           elseif ($legacy -contains $old) {{ \"legacy $d\" }} \
           else {{ Start-ScheduledTask -TaskName $n; \"task $d\" }} \
         }}"
    )
}


/// Optional administrator finish: the original full-speed mode. A copy in
/// Program Files (admin-protected, so a user-writable exe never runs as
/// SYSTEM) serves each drive from a SYSTEM boot task and reads the real
/// MFT/USN live index. The per-user walk tasks are removed so the two
/// never serve the same drive at once.
fn system_task_script(drives: &[char], exe: &str, sid: &str) -> String {
    assert!(drives.iter().all(char::is_ascii_alphabetic) && winrust_common::reg::valid_sid(sid));
    let list = drives.iter().map(|d| format!("'{d}'")).collect::<Vec<_>>().join(",");
    format!(
        "$sid = '{sid}'; \
         $off = @(Get-ScheduledTask -TaskName '{TASK}-*' -ErrorAction SilentlyContinue | Where-Object State -eq 'Disabled' | ForEach-Object TaskName); \
         Get-ScheduledTask -TaskName '{TASK}-{sid}-*' -ErrorAction SilentlyContinue | ForEach-Object {{ Stop-ScheduledTask -InputObject $_ -ErrorAction SilentlyContinue; Unregister-ScheduledTask -InputObject $_ -Confirm:$false -ErrorAction SilentlyContinue }}; \
         $t = New-ScheduledTaskTrigger -AtStartup; \
         $p = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest; \
         $s = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1); \
         foreach ($d in {list}) {{ \
           $n = \"{TASK}-$d\"; \
           $a = New-ScheduledTaskAction -Execute '{}' -Argument \"-d $d --serve --allow $sid\"; \
           Register-ScheduledTask -TaskName $n -Action $a -Trigger $t -Principal $p -Settings $s -Force | Out-Null; \
           if (($off -contains $n) -or ($off -contains \"{TASK}-$sid-$d\")) {{ Disable-ScheduledTask -TaskName $n | Out-Null; \"off $d\" }} \
           else {{ Start-ScheduledTask -TaskName $n; \"task $d\" }} \
         }}",
        ps_escape(exe)
    )
}

/// Stops this user's serve tasks (and tries the legacy ones: as a standard
/// user that silently does nothing, which the caller then reports), and ends
/// a serve process still holding the installed exe so it can be replaced.
/// Never ends the calling process itself.
fn stop_script(sid: &str, exe: &str) -> String {
    format!(
        "Get-ScheduledTask -TaskName '{TASK}-{sid}-*' -ErrorAction SilentlyContinue | Stop-ScheduledTask -ErrorAction SilentlyContinue; \
         Get-ScheduledTask -TaskName '{TASK}-?' -ErrorAction SilentlyContinue | Stop-ScheduledTask -ErrorAction SilentlyContinue; \
         Get-Process -Name rs -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq '{}' -and $_.Id -ne {} }} | Stop-Process -Force -ErrorAction SilentlyContinue; \
         Start-Sleep 1",
        ps_escape(exe),
        std::process::id()
    )
}

/// Installs for the current user: copies `rs.exe` (and a sibling
/// `rs-launcher.exe`, when present) into `%LOCALAPPDATA%\Programs\rs-search`
/// and registers the per-user logon tasks. Nothing is written to Program
/// Files and no SYSTEM task is created, so no administrator is needed. A
/// legacy SYSTEM task that a standard user cannot remove is reported, not
/// silently left serving.
pub(crate) fn install() -> Result<(), String> {
    let sid = current_sid()?;
    let drives = fixed_ntfs_drives();
    if drives.is_empty() {
        return Err(winrust_common::t!("не найдены локальные диски NTFS", "no fixed NTFS drives found", zh: "未找到使用 NTFS 的固定磁盘", ja: "NTFS の固定ドライブが見つかりません", pt: "Nenhuma unidade fixa NTFS encontrada", cs: "Nenalezen žádný pevný disk NTFS", de: "Keine lokalen NTFS-Laufwerke gefunden", fr: "Aucun lecteur fixe NTFS trouvé", tr: "Sabit NTFS sürücüsü bulunamadı", ko: "NTFS 고정 드라이브를 찾을 수 없습니다", tw: "找不到使用 NTFS 的固定式磁碟機", uk: "не знайдено фіксованих дисків NTFS", es: "no se encontraron unidades NTFS fijas").into());
    }
    let dir = install_dir();
    let dst = dir.join("rs.exe");
    let me = env::current_exe().map_err(|e| e.to_string())?;
    let _ = ps(&stop_script(&sid, &dst.display().to_string()));
    std::fs::create_dir_all(&dir).map_err(|e| winrust_common::tf!("{}: {e}", "{}: {e}", zh: "{}：{e}", ja: "{}: {e}", pt: "{}: {e}", cs: "{}: {e}", de: "{}: {e}", fr: "{} : {e}", tr: "{}: {e}", ko: "{}: {e}", tw: "{}：{e}", uk: "{}: {e}", es: "{}: {e}", dir.display()))?;
    let copy = |from: &PathBuf, to: &PathBuf| -> Result<(), String> {
        if from.canonicalize().ok() == to.canonicalize().ok() {
            return Ok(());
        }
        std::fs::copy(from, to).map(|_| ()).map_err(|e| winrust_common::tf!("ошибка копирования в {}: {e}", "copy to {}: {e}", zh: "复制到 {} 失败：{e}", ja: "{} へコピーできません：{e}", pt: "Erro ao copiar para {}: {e}", cs: "Chyba při kopírování do {}: {e}", de: "Fehler beim Kopieren nach {}: {e}", fr: "Échec de la copie vers {} : {e}", tr: "{} konumuna kopyalanamadı: {e}", ko: "{}에 복사하지 못했습니다: {e}", tw: "無法複製到 {}：{e}", uk: "копіювання до {}: {e}", es: "copiar a {}: {e}", to.display()))
    };
    copy(&me, &dst)?;
    if let Some(launcher) = me.parent().map(|d| d.join("rs-launcher.exe")).filter(|p| p.is_file()) {
        // best effort: a running launcher locks its exe; the installer replaces it on its own pass
        if let Err(e) = copy(&launcher, &dir.join("rs-launcher.exe")) {
            eprintln!("{e}");
        }
    }
    let out = if winrust_common::proc::elevated() {
        let sys_dir = legacy_install_dir();
        std::fs::create_dir_all(&sys_dir).map_err(|e| e.to_string())?;
        let sys_dst = sys_dir.join("rs.exe");
        let _ = ps(&stop_script(&sid, &sys_dst.display().to_string()));
        copy(&dst, &sys_dst)?;
        ps(&system_task_script(&drives, &sys_dst.display().to_string(), &sid))?
    } else {
        ps(&task_script(&drives, &dst.display().to_string(), &sid))?
    };
    let pick = |tag: &str| out.lines().filter_map(|l| l.trim().strip_prefix(tag)).map(|d| format!("{d}:")).collect::<Vec<_>>();
    let (off, legacy) = (pick("off "), pick("legacy "));
    let names: Vec<String> = drives.iter().map(|d| format!("{d}:")).filter(|d| !off.contains(d) && !legacy.contains(d)).collect();
    println!("{}", winrust_common::tf!("установлено в {} для {}; запуск при входе от имени текущего пользователя. Поиск: rs <запрос>", "installed to {} for {}; runs at logon as the current user. Query with: rs <term>", zh: "已安装到 {}，为 {} 设置登录时以当前用户身份启动。查询命令：rs <关键词>", ja: "{} にインストールしました（{}）。ログオン時に現在のユーザーとして実行します。検索: rs <検索語>", pt: "Instalado em {} para {}. Inicia no logon como o usuário atual. Pesquisa: rs <termo>", cs: "Nainstalováno do {} pro {}. Spouští se při přihlášení jako aktuální uživatel. Hledání: rs <výraz>", de: "Unter {} für {} installiert. Startet bei der Anmeldung als aktueller Benutzer. Suche: rs <Suchbegriff>", fr: "Installation dans {} pour {} effectuée. Démarrage à l’ouverture de session en tant qu’utilisateur actuel. Recherche : rs <terme>", tr: "{} konumuna {} için kuruldu. Oturum açılışında geçerli kullanıcı olarak çalışır. Arama: rs <terim>", ko: "{}에 설치했습니다({}). 로그인 시 현재 사용자로 실행됩니다. 검색: rs <검색어>", tw: "已安裝至 {}（{}），會在登入時以目前使用者身分啟動。查詢方式：rs <關鍵字>", uk: "встановлено до {} для {}; запускається під час входу від імені поточного користувача. Запит: rs <term>", es: "instalado en {} para {}; se ejecuta al iniciar sesión como el usuario actual. Consulta con: rs <term>", dst.display(), names.join(" ")));
    if !off.is_empty() {
        println!("{}", winrust_common::tf!("оставлены отключёнными: {}", "kept disabled: {}", zh: "保持禁用：{}", ja: "無効のまま：{}", pt: "Permanecem desativados: {}", cs: "Zůstává vypnuto: {}", de: "Weiterhin deaktiviert: {}", fr: "Désactivation maintenue : {}", tr: "Devre dışı tutuldu: {}", ko: "비활성 상태 유지: {}", tw: "維持停用：{}", uk: "залишено вимкненим: {}", es: "se mantiene desactivado: {}", off.join(" ")));
    }
    if !legacy.is_empty() && !winrust_common::proc::elevated() {
        println!("{}", winrust_common::tf!("старая задача SYSTEM для {} осталась: без прав администратора её не убрать, и она может продолжать обслуживать диск. Необязательно: один раз запустите --install или --uninstall от имени администратора, чтобы её удалить; задача текущего пользователя уже зарегистрирована.", "the old SYSTEM task for {} is still there: a standard user cannot remove it and it may keep serving that drive. Optional: run --install or --uninstall once as administrator to remove it; the per-user task is already registered.", zh: "{} 的旧 SYSTEM 任务仍在：普通用户无法删除，它可能继续为该磁盘提供服务。可选：以管理员身份运行一次 --install 或 --uninstall 将其删除；当前用户的任务已注册。", ja: "{} の旧 SYSTEM タスクが残っています。通常ユーザーは削除できず、そのドライブの提供を続ける場合があります。任意で、管理者として --install または --uninstall を一度実行して削除してください。現在のユーザーのタスクは登録済みです。", pt: "A antiga tarefa SYSTEM de {} continua presente: um usuário padrão não pode removê-la e ela pode continuar atendendo essa unidade. Opcional: execute --install ou --uninstall uma vez como administrador para removê-la; a tarefa do usuário já está registrada.", cs: "Stará úloha SYSTEM pro {} tu stále je: běžný uživatel ji nemůže odebrat a může dál obsluhovat disk. Volitelně: spusťte jednou --install nebo --uninstall jako správce; úloha aktuálního uživatele už je zaregistrovaná.", de: "Die alte SYSTEM-Aufgabe für {} ist noch vorhanden: Ein Standardbenutzer kann sie nicht entfernen, und sie kann das Laufwerk weiter bedienen. Optional: einmal --install oder --uninstall als Administrator ausführen, um sie zu entfernen; die Aufgabe des aktuellen Benutzers ist bereits registriert.", fr: "L’ancienne tâche SYSTEM pour {} est toujours là : un utilisateur standard ne peut pas la supprimer et elle peut continuer à servir ce lecteur. Facultatif : exécutez une fois --install ou --uninstall en tant qu’administrateur pour la supprimer ; la tâche de l’utilisateur actuel est déjà enregistrée.", tr: "{} için eski SYSTEM görevi hâlâ duruyor: standart kullanıcı kaldıramaz ve sürücüye hizmet vermeye devam edebilir. İsteğe bağlı: kaldırmak için --install veya --uninstall komutunu bir kez yönetici olarak çalıştırın; geçerli kullanıcının görevi zaten kayıtlı.", ko: "{}의 이전 SYSTEM 작업이 남아 있습니다. 일반 사용자는 제거할 수 없으며 해당 드라이브를 계속 제공할 수 있습니다. 선택 사항: 제거하려면 --install 또는 --uninstall을 관리자 권한으로 한 번 실행하세요. 현재 사용자의 작업은 이미 등록되어 있습니다.", tw: "{} 的舊 SYSTEM 工作仍在：一般使用者無法刪除，它可能繼續為該磁碟機提供服務。可選：以系統管理員身分執行一次 --install 或 --uninstall 將其刪除；目前使用者的工作已註冊。", uk: "стара задача SYSTEM для {} лишилася: звичайний користувач не може її прибрати, і вона може далі обслуговувати диск. Необов’язково: один раз запустіть --install або --uninstall від імені адміністратора, щоб її видалити; задачу поточного користувача вже зареєстровано.", es: "la antigua tarea SYSTEM para {} sigue ahí: un usuario estándar no puede eliminarla y puede seguir sirviendo esa unidad. Opcional: ejecuta --install o --uninstall una vez como administrador para eliminarla; la tarea del usuario actual ya está registrada.", legacy.join(" ")));
    }
    Ok(())
}

/// Removes this user's logon tasks, any `rs-search` Run entries and the
/// index cache (snapshots, logs, status; registry backups are user data and
/// stay). Legacy SYSTEM tasks / Program Files leftovers that a standard
/// user cannot delete are listed as left behind — never reported as cleaned.
pub(crate) fn uninstall() -> Result<(), String> {
    let sid = current_sid().unwrap_or_default();
    let script = format!(
        "Get-ScheduledTask -TaskName '{TASK}-{sid}-*' -ErrorAction SilentlyContinue | ForEach-Object {{ Stop-ScheduledTask -InputObject $_ -ErrorAction SilentlyContinue; Unregister-ScheduledTask -InputObject $_ -Confirm:$false -ErrorAction SilentlyContinue }}; \
         Get-ScheduledTask -TaskName '{TASK}-?' -ErrorAction SilentlyContinue | ForEach-Object {{ Stop-ScheduledTask -InputObject $_ -ErrorAction SilentlyContinue; Unregister-ScheduledTask -InputObject $_ -Confirm:$false -ErrorAction SilentlyContinue }}; \
         Unregister-ScheduledTask -TaskName '{TASK}' -Confirm:$false -ErrorAction SilentlyContinue; \
         Start-Sleep 1; \
         Get-ScheduledTask -TaskName '{TASK}-?' -ErrorAction SilentlyContinue | ForEach-Object {{ \"legacy $($_.TaskName)\" }}; \
         Get-ScheduledTask -TaskName '{TASK}-{sid}-*' -ErrorAction SilentlyContinue | ForEach-Object {{ \"left $($_.TaskName)\" }}"
    );
    let out = ps(&script)?;
    let mut left: Vec<String> = out.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
    for key in [RUN_KEY, APPROVED_KEY] {
        let key = winrust_common::reg::user_path(key);
        winrust_common::reg::delete_value(&key, TASK);
        for d in 'A'..='Z' {
            winrust_common::reg::delete_value(&key, &format!("{TASK}-{d}"));
        }
    }
    if let Some(cache) = cache_dir() {
        if let Ok(entries) = std::fs::read_dir(&cache) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("index-") || name.starts_with("serve-") || name.starts_with("status-") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        let _ = std::fs::remove_dir(&cache); // only when nothing (e.g. registry backups) is left in it
    }
    for dir in [install_dir(), legacy_install_dir(), legacy_cache_dir()] {
        if dir.exists() {
            let _ = std::fs::remove_dir_all(&dir);
            if dir.exists() {
                left.push(dir.display().to_string());
            }
        }
    }
    if left.is_empty() {
        println!("{}", winrust_common::t!("удалено: задачи текущего пользователя, записи Run и кэш индекса", "uninstalled: per-user tasks, Run entries and index cache removed", zh: "已卸载：当前用户的任务、Run 项和索引缓存已删除", ja: "アンインストールしました：現在のユーザーのタスク、Run 項目、索引キャッシュを削除しました", pt: "Desinstalado: tarefas do usuário, itens Run e cache do índice removidos", cs: "Odinstalováno: úlohy aktuálního uživatele, položky Run a mezipaměť indexu odstraněny", de: "Deinstalliert: Aufgaben des aktuellen Benutzers, Run-Einträge und Index-Cache entfernt", fr: "Désinstallé : tâches de l’utilisateur actuel, entrées Run et cache d’index supprimés", tr: "Kaldırıldı: geçerli kullanıcının görevleri, Run girdileri ve dizin önbelleği silindi", ko: "제거됨: 현재 사용자의 작업, Run 항목, 색인 캐시를 삭제했습니다", tw: "已解除安裝：目前使用者的工作、Run 項目與索引快取已刪除", uk: "видалено: задачі поточного користувача, записи Run і кеш індексу", es: "desinstalado: tareas del usuario actual, entradas Run y caché del índice eliminados"));
    } else {
        println!("{}", winrust_common::tf!("удалено для текущего пользователя, но осталось (нужен необязательный запуск от имени администратора): {}", "removed for the current user, but left behind (needs an optional administrator run to remove): {}", zh: "已为当前用户删除，但仍有残留（需要可选的管理员运行才能删除）：{}", ja: "現在のユーザー分は削除しましたが、残っています（削除には任意の管理者実行が必要です）：{}", pt: "Removido para o usuário atual, mas restou (requer execução opcional como administrador): {}", cs: "Pro aktuálního uživatele odstraněno, ale zůstalo (k odebrání je třeba volitelné spuštění jako správce): {}", de: "Für den aktuellen Benutzer entfernt, aber übrig geblieben (zum Entfernen optional als Administrator ausführen): {}", fr: "Supprimé pour l’utilisateur actuel, mais il reste (exécution facultative en tant qu’administrateur requise) : {}", tr: "Geçerli kullanıcı için kaldırıldı, ancak geride kaldı (kaldırmak için isteğe bağlı yönetici çalıştırması gerekir): {}", ko: "현재 사용자 항목은 제거했지만 남아 있습니다(제거하려면 선택적으로 관리자 권한 실행 필요): {}", tw: "已為目前使用者刪除，但仍有殘留（需要可選的系統管理員執行才能刪除）：{}", uk: "видалено для поточного користувача, але лишилося (потрібен необов’язковий запуск від імені адміністратора): {}", es: "eliminado para el usuario actual, pero quedó (requiere una ejecución opcional como administrador): {}", left.join(", ")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_script_is_per_user_limited_logon_not_system_boot() {
        let s = task_script(&['C'], r"C:\Users\O'Brien’s\AppData\Local\Programs\rs-search\rs.exe", "S-1-5-21-1-2-3-1001");
        assert!(s.contains(r"-Execute 'C:\Users\O''Brien’’s\AppData\Local\Programs\rs-search\rs.exe'"), "{s}");
        assert!(s.contains("-AtLogOn") && s.contains("-RunLevel Limited") && s.contains("-LogonType Interactive"), "{s}");
        assert!(!s.contains("AtStartup") && !s.contains("-User SYSTEM") && !s.contains("--allow"), "{s}");
        assert!(s.contains(r#"$n = "rs-search-$sid-$d""#), "{s}");
        assert!(s.contains("$sid = 'S-1-5-21-1-2-3-1001'"), "{s}"); // task name: rs-search-<sid>-<drive>
    }

    #[test]
    fn whoami_script_quotes_full_path_and_escapes_quotes() {
        assert_eq!(whoami_script(r"C:\Windows\System32\whoami.exe"), r"& 'C:\Windows\System32\whoami.exe' /user /fo csv /nh");
        assert_eq!(whoami_script(r"C:\Win's\System32\whoami.exe"), r"& 'C:\Win''s\System32\whoami.exe' /user /fo csv /nh");
    }

    #[test]
    #[should_panic(expected = "invalid drive letters")]
    fn task_script_rejects_non_letter_drive() {
        let _ = task_script(&['C', '\''], r"C:\Users\u\rs.exe", "S-1-5-21-1-2-3-1001");
    }

    #[test]
    #[should_panic(expected = "invalid SID")]
    fn task_script_rejects_invalid_sid() {
        let _ = task_script(&['C'], r"C:\Users\u\rs.exe", "S-1-5-21-1\"; calc");
    }

    #[test]
    fn install_paths_ignore_bogus_environment() {
        let root = std::env::temp_dir().join(format!("rs-install-paths-{}", std::process::id()));
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "install::tests::install_paths_ignore_bogus_environment_child"])
            .env("RS_TEST_BOGUS_PF", root.join("ProgramFiles"))
            .env("RS_TEST_BOGUS_WIN", root.join("Windows"))
            .status()
            .unwrap();
        assert!(status.success(), "child test failed");
    }

    #[test]
    #[ignore = "run by install_paths_ignore_bogus_environment with bogus environment variables"]
    fn install_paths_ignore_bogus_environment_child() {
        let bogus_pf = PathBuf::from(std::env::var_os("RS_TEST_BOGUS_PF").expect("bogus ProgramFiles"));
        let bogus_win = PathBuf::from(std::env::var_os("RS_TEST_BOGUS_WIN").expect("bogus Windows"));
        unsafe {
            std::env::set_var("ProgramFiles", &bogus_pf);
            std::env::set_var("SystemRoot", &bogus_win);
            std::env::set_var("windir", &bogus_win);
            std::env::remove_var("RS_TEST_BOGUS_PF");
            std::env::remove_var("RS_TEST_BOGUS_WIN");
        }
        // the per-user install dir is under LocalAppData\Programs, never Program Files
        assert_eq!(install_dir(), winrust_common::install::component_dir("rs-search"));
        assert!(!install_dir().starts_with(&bogus_pf));
        assert!(install_dir().ends_with(PathBuf::from("Programs").join("rs-search")));
        assert_eq!(legacy_install_dir(), PathBuf::from(winrust_common::launch::program_files_dir()).join("rs-search"));
        assert!(!legacy_install_dir().starts_with(&bogus_pf));
        assert_eq!(legacy_cache_dir(), PathBuf::from(winrust_common::launch::windows_dir()).join(r"System32\config\systemprofile\AppData\Local\rs-search"));
        assert!(!legacy_cache_dir().starts_with(&bogus_win));
        if let Some(cache) = cache_dir() {
            assert!(cache.ends_with("rs-search") && !cache.starts_with(&bogus_win));
        }
    }
}
