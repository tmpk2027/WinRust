// purge              show what would be removed (nothing is modified)
// purge --apply      REMOVE it, for good. There is no undo: only a log of what went is kept
//                              (%LOCALAPPDATA%\WinRust\purge\removed.txt). A standard user removes only their
//                              own installed apps first (no -AllUsers, no prompt); provisioned/all-users apps,
//                              the telemetry tasks and system-level Edge then make the program re-run itself
//                              elevated once (one UAC prompt) for the system part only. Same features as the
//                              original, nothing dropped for a standard user.
// purge --ask        list, then ask to type YES before removing (what the topbar menu starts, in its own window)
// purge --onedrive   (with --apply) also uninstall OneDrive      purge --edge   (with --apply) also try to uninstall Edge
//
// What Tiny11 cuts out of the image, done on a running system: bundled Store apps (installed and provisioned,
// so new users do not get them back) and the telemetry scheduled tasks. Never touched: the Store,
// Settings, the shell hosts, runtimes and everything in PROTECTED. Reinstalling an app means Store or winget;
// deleted tasks do not come back.
mod apply;
mod elevate;
mod scope;

use apply::{apply, apply_system};
use scope::{found, note_unelevated};
#[cfg(test)]
use scope::{legacy_log_dir, log_dir};
#[cfg(test)]
use scope::listing_script;
use std::{fs, io::{Read, Write}, path::PathBuf, process::{Command, Stdio}, time::{Duration, Instant}};
use winrust_common::{t, tf, tweaks::TELEMETRY_TASKS};

/// Apps to remove: exact package names (case-insensitive), or publisher prefixes ending with '.' ("Disney.", "AmazonVideo.", "king.com.").
/// A publisher or brand word alone is not enough: "Facebook.Muse" and "Contoso.NetflixRemote" are unrelated apps (#2568, #2893).
const JUNK: &[&str] = &[
    "Clipchamp.Clipchamp", "Microsoft.BingNews", "Microsoft.BingWeather", "Microsoft.BingSearch", "Microsoft.Copilot",
    "Microsoft.Windows.Ai.Copilot.Provider", "Microsoft.549981C3F5F10", // Cortana
    "Microsoft.GamingApp", "Microsoft.XboxGameOverlay", "Microsoft.XboxGamingOverlay", "Microsoft.XboxSpeechToTextOverlay", "Microsoft.Xbox.TCUI",
    "Microsoft.GetHelp", "Microsoft.Getstarted", "Microsoft.MicrosoftOfficeHub", "Microsoft.Office.OneNote", "Microsoft.MicrosoftSolitaireCollection",
    "Microsoft.People", "Microsoft.PowerAutomateDesktop", "Microsoft.Todos", "Microsoft.WindowsAlarms", "microsoft.windowscommunicationsapps",
    "Microsoft.WindowsFeedbackHub", "Microsoft.WindowsMaps", "Microsoft.WindowsSoundRecorder", "Microsoft.YourPhone", "Microsoft.ZuneMusic",
    "Microsoft.ZuneVideo", "MicrosoftCorporationII.MicrosoftFamily", "MicrosoftCorporationII.QuickAssist", "MicrosoftTeams", "MSTeams",
    "Microsoft.OutlookForWindows", "Microsoft.Windows.DevHome", "MicrosoftWindows.Client.WebExperience", // Widgets
    "Microsoft.SkypeApp", "Microsoft.MixedReality.Portal", "Microsoft.Microsoft3DViewer", "Microsoft.Print3D", "Microsoft.Wallet",
    "SpotifyAB.SpotifyMusic", "Disney.", "AmazonVideo.", "king.com.",
    "4DF9E0F8.Netflix", "BytedancePte.Ltd.TikTok", "5319275A.Facebook", "Facebook.Facebook", "Facebook.Instagram", "Facebook.InstagramBeta",
    "7EE7776C.LinkedInforWindows", "9E2F88E3.TWITTER", "D5EA27B7.Duolingo-LearnLanguagesforFree", "Duolingo-LearnLanguagesforFree",
];

/// Never removed, whatever JUNK says: removing these breaks Settings, Start, the Store, sign-in or other apps.
const PROTECTED: &[&str] = &[
    "Microsoft.WindowsStore", "Microsoft.StorePurchaseApp", "Microsoft.DesktopAppInstaller", "windows.immersivecontrolpanel",
    "Microsoft.Windows.ShellExperienceHost", "Microsoft.Windows.StartMenuExperienceHost", "MicrosoftWindows.Client.", "Microsoft.Windows.",
    "Microsoft.NET", "Microsoft.VCLibs", "Microsoft.UI.Xaml", "Microsoft.WindowsAppRuntime", "Microsoft.SecHealthUI", "Microsoft.AAD.BrokerPlugin",
    "Microsoft.AccountsControl", "Microsoft.LockApp", "Microsoft.XboxIdentityProvider", "Microsoft.GamingServices", "Microsoft.WindowsTerminal",
    "Microsoft.WindowsCalculator", "Microsoft.Paint", "Microsoft.ScreenSketch", "Microsoft.Windows.Photos", "Microsoft.WindowsNotepad",
];

fn starts(name: &str, list: &[&str]) -> bool {
    let n = name.to_lowercase();
    list.iter().any(|p| n.starts_with(&p.to_lowercase()))
}

/// Removable junk. "Microsoft.Windows." is protected as a whole, except the few items that are JUNK by their full name.
fn is_junk(name: &str) -> bool {
    let keep = starts(name, PROTECTED) && !starts(name, &["Microsoft.Windows.Ai.Copilot.Provider", "Microsoft.Windows.DevHome", "MicrosoftWindows.Client.WebExperience"]);
    let n = name.to_lowercase();
    !keep && JUNK.iter().any(|p| {
        let p = p.to_lowercase();
        if p.ends_with('.') { n.starts_with(&p) } else { n == p }
    })
}

pub(crate) enum Item {
    Appx { full: String, name: String },
    Prov { pkg: String, name: String },
}

fn resolve_program(prog: &str) -> String {
    winrust_common::launch::system_program(prog)
}

/// Per-item output reaches the window (or the result file) at once.
pub(crate) fn flush_out() {
    let _ = std::io::stdout().flush();
}

/// Runs a helper with a hard timeout: a hung PowerShell/schtasks/setup is
/// killed and reported as failed for that item instead of freezing the run.
/// Stdout is drained on a thread so a chatty helper cannot deadlock us.
pub(crate) fn run(prog: &str, args: &[&str], secs: u64) -> (bool, String) {
    let mut child = match Command::new(resolve_program(prog))
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return (false, e.to_string()),
    };
    let mut pipe = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + Duration::from_secs(secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("{}", tf!("ОШИБКА  {prog}: превышено время ожидания ({secs} с), процесс остановлен", "FAILED  {prog}: timed out after {secs} s, process stopped", ja: "失敗  {prog}: {secs} 秒でタイムアウト、プロセスを停止しました", pt: "FALHOU  {prog}: tempo esgotado após {secs} s, processo parado", zh: "失败  {prog}：超时（{secs} 秒），已停止该进程", es: "FALLÓ  {prog}: tiempo agotado tras {secs} s, proceso detenido", de: "FEHLER  {prog}: Zeitüberschreitung nach {secs} s, Prozess gestoppt", fr: "ÉCHEC  {prog} : délai dépassé après {secs} s, processus arrêté", tr: "BAŞARISIZ  {prog}: {secs} sn sonra zaman aşımı, işlem durduruldu", tw: "失敗  {prog}：逾時（{secs} 秒），已停止該處理程序", ko: "실패  {prog}: {secs}초 후 시간 초과, 프로세스 중지됨", uk: "ПОМИЛКА  {prog}: перевищено час очікування ({secs} с), процес зупинено"));
                break None;
            }
            Err(_) => break None,
        }
    };
    let out = reader.join().unwrap_or_default();
    (status.is_some_and(|s| s.success()), String::from_utf8_lossy(&out).into_owned())
}

pub(crate) fn ps(script: &str, secs: u64) -> (bool, String) {
    run("powershell", &["-NoProfile", "-NonInteractive", "-Command", script], secs)
}

/// `appx|FullName|Name|NonRemovable` and `prov|PackageName|DisplayName` lines of the listing script.
fn parse(out: &str) -> Vec<Item> {
    let mut v = vec![];
    for l in out.lines().map(str::trim) {
        let f: Vec<&str> = l.split('|').collect();
        // a name with a quote would break out of the removal command: such a package is left alone
        if f.iter().any(|x| x.contains('\'')) {
            continue;
        }
        match f.as_slice() {
            ["appx", full, name, nonremovable] if *nonremovable != "True" && is_junk(name) => v.push(Item::Appx { full: full.to_string(), name: name.to_string() }),
            ["prov", pkg, name] if is_junk(name) => v.push(Item::Prov { pkg: pkg.to_string(), name: name.to_string() }),
            _ => {}
        }
    }
    v
}

pub(crate) fn task_exists(t: &str) -> bool {
    run("schtasks.exe", &["/Query", "/TN", t], 30).0
}

/// `%ProgramFiles(x86)%` as Windows reports it, not as the launcher environment says.
fn program_files_x86_dir() -> String {
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_ProgramFilesX86, SHGetKnownFolderPath}};
    let mut p: *mut u16 = std::ptr::null_mut();
    if unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFilesX86, 0, std::ptr::null_mut(), &mut p) } != 0 || p.is_null() {
        return r"C:\Program Files (x86)".into();
    }
    let n = unsafe { (0..).take_while(|&i| *p.add(i) != 0).count() };
    let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
    unsafe { CoTaskMemFree(p as *mut _) };
    s
}

fn onedrive_candidates() -> [PathBuf; 2] {
    let root = PathBuf::from(winrust_common::launch::windows_dir());
    [root.join("SysWOW64").join("OneDriveSetup.exe"), root.join("System32").join("OneDriveSetup.exe")]
}

pub(crate) fn onedrive_setup() -> Option<PathBuf> {
    onedrive_candidates().into_iter().find(|p| p.is_file())
}

fn edge_base_dir() -> PathBuf {
    PathBuf::from(program_files_x86_dir()).join(r"Microsoft\Edge\Application")
}

pub(crate) fn edge_setup() -> Option<PathBuf> {
    newest(fs::read_dir(edge_base_dir()).ok()?.flatten().map(|e| e.path()).filter(|d| d.join(r"Installer\setup.exe").is_file())).map(|d| d.join(r"Installer\setup.exe"))
}

/// The folder named by the highest version: by number, since as text "9" comes after "10".
fn newest(dirs: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    dirs.max_by_key(|d| d.file_name().and_then(|n| winrust_common::install::parse_ver(&n.to_string_lossy())))
}

fn plan(od: bool, edge: bool) {
    let admin = winrust_common::proc::elevated();
    // Slow enumeration (Appx listing, task queries, setup search) runs in the
    // background; the actionable per-user list is printed as soon as it lands.
    let found_thread = std::thread::spawn(move || found(admin));
    let tasks_thread = std::thread::spawn(|| TELEMETRY_TASKS.iter().filter(|t| task_exists(t)).copied().collect::<Vec<_>>());
    let od_thread = od.then(|| std::thread::spawn(onedrive_setup));
    let edge_thread = edge.then(|| std::thread::spawn(edge_setup));
    println!("{}", t!("Пробный прогон: ничего не удаляется. --apply УДАЛЯЕТ НАВСЕГДА (отмены нет).\n", "Dry run: nothing is removed. --apply REMOVES it FOR GOOD (no undo).\n", ja: "確認のみ: 何も削除されません。--apply で完全に削除されます (元に戻せません)。\n", pt: "Simulação: nada é removido. --apply REMOVE DEFINITIVAMENTE (não há como desfazer).\n", zh: "试运行：不会移除任何内容。--apply 会永久移除（无法撤销）。\n", es: "Simulación: no se quita nada. --apply lo QUITA PARA SIEMPRE (sin deshacer).\n", de: "Testlauf: Es wird nichts entfernt. --apply ENTFERNT ES DAUERHAFT (kein Rückgängigmachen).\n", fr: "Simulation : rien n’est supprimé. --apply SUPPRIME DÉFINITIVEMENT (sans possibilité d’annulation).\n", tr: "Deneme: hiçbir şey kaldırılmaz. --apply uygulamaları KALICI OLARAK SİLER (geri alınamaz).\n", tw: "試執行：不會移除任何項目。--apply 將永久移除（無法復原）。\n", uk: "Пробний прогін: нічого не видаляється. --apply ВИДАЛЯЄ НАЗАВЖДИ (скасувати неможливо).\n"));
    if !admin {
        note_unelevated();
    }
    match found_thread.join().unwrap_or_else(|_| Err("listing".into())) {
        Ok(items) => {
            for i in &items {
                match i {
                    Item::Appx { name, .. } => println!("{}", tf!("  приложение (установлено)  {name}", "  app (installed)    {name}", ja: "  アプリ (インストール済み)  {name}", pt: "  app (instalado)    {name}", zh: "  应用（已安装）    {name}", es: "  app (instalada)    {name}", de: "  App (installiert)     {name}", fr: "  application (installée)    {name}", tr: "  uygulama (yüklü)      {name}", tw: "  應用程式（已安裝）  {name}", uk: "  програма (встановлено)  {name}")),
                    Item::Prov { name, .. } => println!("{}", tf!("  приложение (подготовлено)  {name}", "  app (provisioned)  {name}", ja: "  アプリ (プロビジョニング済み)  {name}", pt: "  app (provisionado) {name}", zh: "  应用（预置）      {name}", es: "  app (en imagen)    {name}", de: "  App (bereitgestellt)  {name}", fr: "  application (préinstallée)  {name}", tr: "  uygulama (ön yüklü)   {name}", tw: "  應用程式（預載）    {name}", uk: "  програма (підготовлено)  {name}")),
                }
            }
            println!("{}", tf!("  найдено записей приложений: {}", "  {} app entries found", ja: "  アプリのエントリが {} 件見つかりました", pt: "  {} entradas de aplicativos encontradas", zh: "  找到 {} 个应用条目", es: "  {} entradas de aplicaciones encontradas", de: "  {} App-Einträge gefunden", fr: "  {} entrées d’applications trouvées", tr: "  {} uygulama girdisi bulundu", tw: "  找到 {} 個應用程式項目", uk: "  знайдено записів програм: {}", items.len()));
        }
        Err(e) => println!("  {e}"),
    }
    flush_out();
    let tasks: Vec<_> = tasks_thread.join().unwrap_or_default();
    if admin {
        for t in &tasks {
            println!("{}", tf!("  задача             {t}", "  task               {t}", ja: "  タスク             {t}", pt: "  tarefa             {t}", zh: "  任务               {t}", es: "  tarea              {t}", de: "  Aufgabe               {t}", fr: "  tâche              {t}", tr: "  görev                 {t}", tw: "  排程工作            {t}", uk: "  завдання           {t}"));
        }
    } else if !tasks.is_empty() {
        println!("{}", tf!("  задачи телеметрии  {} (системный пункт: при применении один запрос подтверждения администратора)", "  telemetry tasks    {} (system item: applying asks once for administrator confirmation)", ja: "  テレメトリ タスク  {} (システム項目: 適用時に管理者確認が一度表示されます)", pt: "  tarefas telemetria {} (item de sistema: aplicar pede uma confirmação de administrador)", zh: "  遥测任务           {}（系统项：应用时会弹出一次管理员确认）", es: "  tareas telemetría  {} (elemento de sistema: al aplicar se pide una confirmación de administrador)", de: "  Telemetrie-Aufg.   {} (Systemeintrag: beim Anwenden eine Administratorbestätigung)", fr: "  tâches télémétrie  {} (élément système : l’application demande une confirmation d’administrateur)", tr: "  telemetri görevleri {} (sistem öğesi: uygularken bir kez yönetici onayı istenecek)", tw: "  遙測工作           {}（系統項目：套用時會彈出一次系統管理員確認）", ko: "  원격 측정 작업     {} (시스템 항목: 적용 시 관리자 확인을 한 번 요청)", uk: "  завдання телеметрії {} (системний пункт: під час застосування один запит підтвердження адміністратора)", tasks.len()));
    }
    if od {
        println!("{}", tf!("  OneDrive           {}", "  OneDrive           {}", ja: "  OneDrive           {}", pt: "  OneDrive           {}", zh: "  OneDrive           {}", es: "  OneDrive           {}", de: "  OneDrive              {}", tr: "  OneDrive             {}", tw: "  OneDrive            {}", uk: "  OneDrive           {}", od_thread.and_then(|h| h.join().ok()).flatten().map_or(t!("не найден", "not present", ja: "見つかりません", pt: "não encontrado", zh: "未安装", es: "no existe", de: "nicht vorhanden", fr: "absent", tr: "mevcut değil", tw: "未安裝", uk: "не знайдено").to_string(), |p| p.display().to_string())));
    }
    if edge && !admin {
        println!("{}", t!("  Edge               системный пункт: при применении один запрос подтверждения администратора", "  Edge               system item: applying asks once for administrator confirmation", ja: "  Edge               システム項目: 適用時に管理者確認が一度表示されます", pt: "  Edge               item de sistema: aplicar pede uma confirmação de administrador", zh: "  Edge               系统项：应用时会弹出一次管理员确认", es: "  Edge               elemento de sistema: al aplicar se pide una confirmación de administrador", de: "  Edge               Systemeintrag: beim Anwenden eine Administratorbestätigung", fr: "  Edge               élément système : l’application demande une confirmation d’administrateur", tr: "  Edge               sistem öğesi: uygularken bir kez yönetici onayı istenecek", tw: "  Edge               系統項目：套用時會彈出一次系統管理員確認", ko: "  Edge               시스템 항목: 적용 시 관리자 확인을 한 번 요청", uk: "  Edge               системний пункт: під час застосування один запит підтвердження адміністратора"));
    } else if edge {
        println!("{}", tf!("  Edge               {}", "  Edge               {}", ja: "  Edge               {}", pt: "  Edge               {}", zh: "  Edge               {}", es: "  Edge               {}", de: "  Edge                  {}", fr: "  Edge                {}", tr: "  Edge                 {}", tw: "  Edge                {}", uk: "  Edge               {}", edge_thread.and_then(|h| h.join().ok()).flatten().map_or(t!("не найден", "not present", ja: "見つかりません", pt: "não encontrado", zh: "未安装", es: "no existe", de: "nicht vorhanden", fr: "absent", tr: "mevcut değil", tw: "未安裝", uk: "не знайдено").to_string(), |p| p.display().to_string())));
    }
}

fn main() {
    let raw: Vec<String> = winrust_common::launch::args().skip(1).collect();
    // Internal flags of the elevated re-run (not part of the public CLI).
    let (mut sid, mut result_file) = (None, None);
    let mut a: Vec<String> = vec![];
    let mut it = raw.into_iter();
    while let Some(x) = it.next() {
        match x.as_str() {
            "--sid" => sid = it.next(),
            "--result-file" => result_file = it.next().map(PathBuf::from),
            _ => a.push(x),
        }
    }
    if let Err(e) = elevate::child_setup(sid.as_deref(), result_file.as_deref()) {
        eprintln!("{e}");
        std::process::exit(2);
    }
    winrust_common::utf8_console();
    let has = |f: &str| a.iter().any(|x| x == f);
    if has("--apply-system") {
        let r = apply_system(has("--edge"));
        elevate::child_verdict(result_file.as_deref(), r.is_ok());
        if let Err(e) = r {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    let r = if has("--ask") {
        plan(has("--onedrive"), has("--edge"));
        print!("{}", t!("
Это УДАЛИТ эти приложения НАВСЕГДА, отмены нет. Введите YES, чтобы продолжить: ", "
This REMOVES the apps above FOR GOOD, there is no undo. Type YES to continue: ", ja: "
上記のアプリを完全に削除します。元に戻せません。続けるには YES と入力してください: ", pt: "
Isto REMOVE os aplicativos acima DEFINITIVAMENTE, não há como desfazer. Digite YES para continuar: ", zh: "
这将永久删除上面的应用，无法撤销。输入 YES 继续: ", es: "
Esto QUITARÁ las aplicaciones anteriores PARA SIEMPRE; no se puede deshacer. Escribe YES para continuar: ", tw: "
這將永久移除上述應用程式，且無法復原。請輸入 YES 以繼續: ", uk: "
Це НАЗАВЖДИ ВИДАЛИТЬ зазначені вище програми, скасувати дію неможливо. Введіть YES, щоб продовжити: "));
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        let r = if line.trim() == "YES" { apply(has("--onedrive"), has("--edge")) } else { println!("{}", t!("Ничего не удалено.", "Nothing removed.", ja: "何も削除されませんでした。", pt: "Nada foi removido.", zh: "未移除任何内容。", es: "No se quitó nada.", de: "Nichts entfernt.", fr: "Aucun élément supprimé.", tr: "Hiçbir şey kaldırılmadı.", tw: "未移除任何項目。", uk: "Нічого не видалено.")); Ok(()) };
        println!("{}", t!("
Нажмите Enter, чтобы закрыть.", "
Press Enter to close.", ja: "
Enter キーを押すと閉じます。", pt: "
Pressione Enter para fechar.", zh: "
按 Enter 关闭。", es: "
Pulsa Enter para cerrar.", tw: "
請按 Enter 鍵關閉。", uk: "
Натисніть Enter, щоб закрити."));
        let _ = std::io::stdin().read_line(&mut line);
        r
    } else if has("--apply") {
        let r = apply(has("--onedrive"), has("--edge"));
        elevate::child_verdict(result_file.as_deref(), r.is_ok());
        r
    } else {
        plan(has("--onedrive"), has("--edge"));
        Ok(())
    };
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junk_goes_and_the_system_stays() {
        for n in ["Microsoft.BingNews", "Clipchamp.Clipchamp", "Microsoft.ZuneMusic", "MicrosoftTeams", "king.com.CandyCrushSaga", "Microsoft.Windows.DevHome", "MicrosoftWindows.Client.WebExperience", "5319275A.Facebook", "Facebook.Facebook", "Facebook.InstagramBeta", "4DF9E0F8.Netflix", "BytedancePte.Ltd.TikTok", "7EE7776C.LinkedInforWindows", "AmazonVideo.PrimeVideo"] {
            assert!(is_junk(n), "{n}");
        }
        for n in ["Microsoft.WindowsStore", "windows.immersivecontrolpanel", "Microsoft.Windows.ShellExperienceHost", "Microsoft.Windows.StartMenuExperienceHost", "Microsoft.WindowsCalculator", "Microsoft.XboxIdentityProvider", "MicrosoftWindows.Client.CBS", "Microsoft.VCLibs.140.00", "Microsoft.Windows.Photos", "Facebook.Muse", "Contoso.NetflixRemote.Pro"] {
            assert!(!is_junk(n), "{n}");
        }
    }

    #[test]
    fn unelevated_listing_asks_only_for_the_current_user() {
        let user = listing_script(false);
        assert!(!user.contains("-AllUsers") && !user.contains("Provisioned"), "{user}");
        let admin = listing_script(true);
        assert!(admin.contains("-AllUsers") && admin.contains("Get-AppxProvisionedPackage"), "{admin}");
    }

    #[test]
    fn the_newest_edge_is_found_by_number() {
        let pick = |v: &[&str]| newest(v.iter().map(PathBuf::from));
        assert_eq!(pick(&["140.0.3485.54", "140.0.3485.9"]), Some("140.0.3485.54".into()));
        assert_eq!(pick(&["99.0.1.1", "100.0.0.0", "SetupMetrics"]), Some("100.0.0.0".into()));
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn third_party_exact_match_rejects_unrelated_apps() {
        for n in [
            "5319275A.Facebook", "Facebook.Facebook", "Facebook.InstagramBeta", "Facebook.Instagram",
            "4DF9E0F8.Netflix", "BytedancePte.Ltd.TikTok", "7EE7776C.LinkedInforWindows",
            "9E2F88E3.TWITTER", "9e2f88e3.twitter", "D5EA27B7.Duolingo-LearnLanguagesforFree",
            "Duolingo-LearnLanguagesforFree", "MicrosoftTeams", "MSTeams", "Disney.37853FC22B2CE",
        ] {
            assert!(is_junk(n), "{n}");
        }
        for n in [
            "Contoso.NetflixRemote", "Contoso.Netflix", "AnyDev.TwitterClient",
            "ThirdParty.FacebookDownloader", "Corp.LinkedInSync", "App.DuolingoCards",
            "Dev.TikTokHelper", "Other.MicrosoftTeamsHelper", "MicrosoftTeamsHelper",
            "Facebook.Muse", "Contoso.NetflixRemote.Pro", "Microsoft.PeopleExperienceHost",
        ] {
            assert!(!is_junk(n), "{n}");
        }
    }

    #[test]
    fn parses_listing_and_skips_nonremovable_and_quotes() {
        let out = "appx|Microsoft.BingNews_1_x64__8wekyb|Microsoft.BingNews|False\nappx|Microsoft.ZuneMusic_1|Microsoft.ZuneMusic|True\nprov|Clipchamp.Clipchamp_1|Clipchamp.Clipchamp\nprov|X'Y|Microsoft.BingNews\nappx|a|Microsoft.WindowsStore|False\n";
        assert_eq!(parse(out).len(), 2);
    }

    struct EnvGuard {
        key: &'static str,
        old: Option<std::ffi::OsString>,
    }

    impl EnvGuard {
        fn set(key: &'static str, val: &str) -> Self {
            let old = std::env::var_os(key);
            unsafe { std::env::set_var(key, val) };
            Self { key, old }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match &self.old {
                Some(v) => unsafe { std::env::set_var(self.key, v) },
                None => unsafe { std::env::remove_var(self.key) },
            }
        }
    }

    #[test]
    fn trusted_paths_ignore_env_vars() {
        let bogus_root = r"C:\winrust-bogus-systemroot";
        let bogus_x86 = r"C:\winrust-bogus-pfx86";
        let bogus_data = r"C:\winrust-bogus-programdata";
        let _g1 = EnvGuard::set("SystemRoot", bogus_root);
        let _g2 = EnvGuard::set("ProgramFiles(x86)", bogus_x86);
        let _g3 = EnvGuard::set("ProgramData", bogus_data);

        for (prog, suffix) in [
            ("powershell", r"\system32\windowspowershell\v1.0\powershell.exe"),
            ("schtasks.exe", r"\system32\schtasks.exe"),
            ("taskkill", r"\system32\taskkill.exe"),
            ("reg", r"\system32\reg.exe"),
        ] {
            let p = resolve_program(prog);
            assert!(!p.to_ascii_lowercase().starts_with(&bogus_root.to_ascii_lowercase()), "{p}");
            assert!(p.to_ascii_lowercase().ends_with(suffix), "{p}");
            assert!(std::path::Path::new(&p).is_file(), "{p}");
        }
        let full = r"C:\Custom\OneDriveSetup.exe";
        assert_eq!(resolve_program(full), full);

        let od = onedrive_candidates();
        assert!(!od[0].to_string_lossy().to_ascii_lowercase().starts_with(&bogus_root.to_ascii_lowercase()));
        assert!(od[0].to_string_lossy().to_ascii_lowercase().ends_with(r"\syswow64\onedrivesetup.exe"), "{}", od[0].display());
        assert!(od[1].to_string_lossy().to_ascii_lowercase().ends_with(r"\system32\onedrivesetup.exe"), "{}", od[1].display());

        let x86 = program_files_x86_dir();
        assert!(!x86.to_ascii_lowercase().starts_with(&bogus_x86.to_ascii_lowercase()), "{x86}");
        assert!(std::path::Path::new(&x86).is_dir(), "{x86}");
        let edge = edge_base_dir();
        assert!(!edge.to_string_lossy().to_ascii_lowercase().starts_with(&bogus_x86.to_ascii_lowercase()));
        assert!(edge.to_string_lossy().to_ascii_lowercase().ends_with(r"\microsoft\edge\application"), "{}", edge.display());

        let log = log_dir();
        assert!(!log.to_string_lossy().to_ascii_lowercase().starts_with(&bogus_data.to_ascii_lowercase()));
        assert!(log.to_string_lossy().to_ascii_lowercase().ends_with(r"\winrust\purge"), "{}", log.display());
        assert!(legacy_log_dir().to_string_lossy().to_ascii_lowercase().ends_with(r"\winrust-purge"));
    }
}
