use crate::catalog::{BLOCK, DEF_PROCS, Group, UPD_TASKS, WINGET_TASK, regs, services, upd_services};
use crate::probe::{Val, defender_paths, elevated, flush_out, has_winget, reg_is_user, reg_val, start_mode, tasks};
use winrust_common::{
    t, tf,
    tweaks::{TELEMETRY_TASKS, bg_regs, ntfs_regs, vbs_regs},
};

/// Marker on a system item in an unelevated dry run: applying it asks once
/// for administrator confirmation, exactly the original feature set.
fn adm(system: bool, admin: bool) -> &'static str {
    if system && !admin {
        t!(" [системный пункт: при применении один запрос подтверждения администратора]", " [system item: applying asks once for administrator confirmation]", ja: " [システム項目: 適用時に管理者確認が一度表示されます]", pt: " [item de sistema: aplicar pede uma confirmação de administrador]", zh: " [系统项：应用时会弹出一次管理员确认]", es: " [elemento de sistema: al aplicar se pide una confirmación de administrador]", de: " [Systemeintrag: beim Anwenden eine Administratorbestätigung]", fr: " [élément système : l’application demande une confirmation d’administrateur]", tr: " [sistem öğesi: uygularken bir kez yönetici onayı istenecek]", tw: " [系統項目：套用時會彈出一次系統管理員確認]", ko: " [시스템 항목: 적용 시 관리자 확인을 한 번 요청]", uk: " [системний пункт: під час застосування один запит підтвердження адміністратора]")
    } else {
        ""
    }
}

pub(crate) fn plan(g: Group) {
    println!("{}", t!("Пробный запуск: ничего не изменяется. Добавьте --apply, чтобы применить (пользовательские пункты не требуют администратора, системные вызовут один запрос подтверждения администратора), или --undo, чтобы откатить.\n", "Dry run: nothing is changed. Add --apply to do it (per-user items need no admin; system items pop up one administrator confirmation), --undo to revert.\n", ja: "ドライ ラン: 何も変更されません。--apply で適用 (ユーザー項目は管理者不要、システム項目は管理者実行時のみ)、--undo で元に戻します。\n", pt: "Simulação: nada é alterado. Adicione --apply para aplicar (itens do usuário não precisam de admin; itens de sistema só como administrador) ou --undo para reverter.\n", zh: "试运行：不会更改任何内容。加上 --apply 即可应用（用户项无需管理员，系统项会弹出一次管理员确认），--undo 则回滚。\n", es: "Simulación: no se cambia nada. Agrega --apply para hacerlo (los elementos del usuario no necesitan administrador; los de sistema solo como administrador), --undo para revertirlo.\n", de: "Testlauf: Es wird nichts geändert. Mit --apply ausführen (Benutzereinträge brauchen keinen Administrator; Systemeinträge nur als Administrator), mit --undo zurücksetzen.\n", fr: "Simulation : aucune modification. Ajoutez --apply pour appliquer (les éléments utilisateur ne demandent pas d’administrateur ; les éléments système seulement en tant qu’administrateur), --undo pour annuler.\n", tr: "Deneme: hiçbir şey değişmez. Uygulamak için --apply ekle (kullanıcı öğeleri yönetici istemez; sistem öğeleri yalnızca yönetici olarak açınca), geri almak için --undo ekle.\n", tw: "模擬執行：不會變更任何項目。請加上 --apply 以套用（使用者項目不需系統管理員，系統項目會彈出一次系統管理員確認），或加上 --undo 以還原。\n", uk: "Пробний запуск: нічого не змінюється. Додайте --apply, щоб застосувати (користувацькі пункти не потребують адміністратора, системні — лише під час запуску від адміністратора), або --undo, щоб скасувати.\n"));
    let admin = elevated();
    if !admin && g.has_system_items() {
        println!("{}", t!("Обычные пункты (HKCU) не требуют администратора. Системные пункты ниже при применении вызовут один запрос подтверждения администратора — программа сама перезапустит себя для них, функциональность как в оригинале.\n", "Per-user (HKCU) items need no administrator. The system items below, when applied, pop up one administrator confirmation — the program re-runs itself for them, same features as the original.\n", ja: "ユーザー項目 (HKCU) に管理者は不要です。以下のシステム項目は適用時に管理者確認が一度表示され、プログラムが自身を再実行します。機能はオリジナルと同じです。\n", pt: "Itens do usuário (HKCU) não precisam de administrador. Os itens de sistema abaixo, ao aplicar, mostram uma confirmação de administrador — o programa se reexecuta para eles, mesmos recursos do original.\n", zh: "普通项（HKCU）不需要管理员。下面的系统项在应用时会弹出一次管理员确认——程序会为它们自动重跑自身，功能和原版一样。\n", es: "Los elementos del usuario (HKCU) no necesitan administrador. Los elementos de sistema de abajo, al aplicar, muestran una confirmación de administrador: el programa se reejecuta para ellos, mismas funciones que el original.\n", de: "Benutzereinträge (HKCU) brauchen keinen Administrator. Die Systemeinträge unten zeigen beim Anwenden eine Administratorbestätigung — das Programm startet sich dafür selbst neu, gleiche Funktionen wie im Original.\n", fr: "Les éléments utilisateur (HKCU) ne demandent pas d’administrateur. Les éléments système ci-dessous, à l’application, affichent une confirmation d’administrateur : le programme se relance pour eux, mêmes fonctions que l’original.\n", tr: "Kullanıcı öğeleri (HKCU) yönetici istemez. Aşağıdaki sistem öğeleri uygulanırken bir kez yönetici onayı çıkar — program onlar için kendini yeniden çalıştırır, özgünündeki aynı özellikler.\n", tw: "普通項目（HKCU）不需系統管理員。下面的系統項目在套用時會彈出一次系統管理員確認——程式會為它們自動重跑自身，功能和原版一樣。\n", ko: "사용자 항목(HKCU)은 관리자가 필요 없습니다. 아래 시스템 항목은 적용 시 관리자 확인이 한 번 나타나며 프로그램이 이를 위해 자체 재실행합니다. 원래 버전과 같은 기능입니다.\n", uk: "Користувацькі пункти (HKCU) не потребують адміністратора. Системні пункти нижче під час застосування викличуть один запит підтвердження адміністратора — програма сама перезапустить себе для них, функціональність як в оригіналі.\n"));
    }
    let (svcs, regs): (Vec<(&str, &str)>, Vec<(&str, &str, u32, &str)>) = match g {
        Group::Base => (services(), regs()),
        Group::Updaters => (upd_services(), vec![]),
        Group::Ntfs => (vec![], ntfs_regs()),
        Group::Background => (vec![], bg_regs()),
        Group::Vbs => (vec![], vbs_regs()),
        Group::Promo => (vec![], crate::slim::promo_regs()),
        Group::Telemetry => (crate::slim::telemetry_services(), crate::slim::telemetry_regs()),
        Group::Ai => (crate::slim::ai_services(), crate::slim::ai_regs()),
        Group::Bing => (vec![], crate::slim::bing_regs()),
        Group::Perf => (vec![], crate::perf::perf_regs()),
        _ => (vec![], vec![]),
    };
    // slow enumeration (schtasks) in the background while services and
    // registry items are listed in the foreground, incrementally
    let task_list = match g {
        Group::Base | Group::Telemetry => Some(std::thread::spawn(|| tasks(TELEMETRY_TASKS))),
        Group::Updaters => Some(std::thread::spawn(|| tasks(UPD_TASKS))),
        _ => None,
    };
    for (svc, why) in svcs {
        match start_mode(svc) {
            None => println!("{}", tf!("  служба {0:<18} отсутствует", "  service {0:<18} not present", ja: "  サービス {0:<18} が見つかりません", pt: "  serviço {0:<18} não existe", zh: "  服务 {0:<18} 不存在", es: "  servicio {0:<18} no existe", de: "  Dienst     {0:<18} nicht vorhanden", fr: "  service {0 :<18} absent", tr: "  hizmet {0:<18} mevcut değil", tw: "  服務    {0:<18} 不存在", uk: "  служба {0:<18} відсутня", svc)),
            Some("disabled") => println!("{}", tf!("  служба {0:<18} уже отключена", "  service {0:<18} already disabled", ja: "  サービス {0:<18} はすでに無効です", pt: "  serviço {0:<18} já está desativado", zh: "  服务 {0:<18} 已禁用", es: "  servicio {0:<18} ya deshabilitado", de: "  Dienst     {0:<18} bereits deaktiviert", fr: "  service {0 :<18} déjà désactivé", tr: "  hizmet {0:<18} zaten kapalı", tw: "  服務    {0:<18} 已停用", uk: "  служба {0:<18} уже вимкнена", svc)),
            Some(m) => println!("{}{}", tf!("  служба {0:<18} {1} -> disabled   ({2})", "  service {0:<18} {1} -> disabled   ({2})", ja: "  サービス {0:<18} {1} -> disabled   ({2})", pt: "  serviço {0:<18} {1} -> disabled   ({2})", zh: "  服务 {0:<18} {1} -> disabled   ({2})", es: "  servicio {0:<18} {1} -> deshabilitado   ({2})", de: "  Dienst     {0:<18} {1} -> disabled   ({2})", fr: "  service {0 :<18} {1} -> désactivé   ({2})", tr: "  hizmet {0:<18} {1} -> kapalı   ({2})", tw: "  服務    {0:<18} {1} -> disabled   ({2})", uk: "  служба {0:<18} {1} -> вимкнено   ({2})", svc, m, why), adm(true, admin)),
        }
    }
    for (key, value, data, why) in regs {
        let val = reg_val(key, value);
        let changes = matches!(val, Val::Missing) || matches!(val, Val::Dword(d) if d != data);
        let state = match val {
            Val::Dword(d) if d == data => t!("уже установлено", "already set", ja: "設定済み", pt: "já definido", zh: "已设置", es: "ya establecido", de: "bereits gesetzt", fr: "déjà configuré", tr: "zaten ayarlı", tw: "已設定", uk: "уже встановлено").to_string(),
            Val::Dword(d) => tf!("{d} -> {data}", "{d} -> {data}", ja: "{d} -> {data}", pt: "{d} -> {data}", zh: "{d} -> {data}", es: "{d} -> {data}", tw: "{d} -> {data}", uk: "{d} -> {data}"),
            Val::Missing => tf!("(нет) -> {data}", "(none) -> {data}", ja: "(なし) -> {data}", pt: "(nenhum) -> {data}", zh: "（无） -> {data}", es: "(nada) -> {data}", de: "(keine) -> {data}", fr: "(aucun) -> {data}", tr: "(yok) -> {data}", tw: "（無） -> {data}", uk: "(немає) -> {data}"),
            Val::Other => t!("не DWORD, не трогаем", "not a DWORD, left alone", ja: "DWORD ではないため変更しません", pt: "não é DWORD, mantido", zh: "不是 DWORD，保持不变", es: "no es un DWORD, se deja como está", de: "kein DWORD, bleibt unverändert", fr: "n’est pas un DWORD, laissé inchangé", tr: "DWORD değil, dokunulmadı", tw: "非 DWORD 類型，保持不變", uk: "не DWORD, не чіпаємо").into(),
        };
        println!("{}{}", tf!("  политика  {0:<34} {1}   ({2})", "  policy  {0:<34} {1}   ({2})", ja: "  ポリシー  {0:<34} {1}   ({2})", pt: "  política  {0:<34} {1}   ({2})", zh: "  策略    {0:<34} {1}   ({2})", es: "  directiva {0:<34} {1}   ({2})", de: "  Richtlinie {0:<34} {1}   ({2})", fr: "  stratégie  {0 :<34} {1}   ({2})", tr: "  ilke    {0:<34} {1}   ({2})", tw: "  原則    {0:<34} {1}   ({2})", uk: "  політика  {0:<34} {1}   ({2})", value, state, why), adm(!reg_is_user(key) && changes, admin));
    }
    flush_out();
    let list = task_list.map(|h| h.join().unwrap_or_default()).unwrap_or_default();
    for t in list {
        println!("{}{}", tf!("  задача  {0}   -> disabled", "  task    {0}   -> disabled", ja: "  タスク  {0}   -> disabled", pt: "  tarefa  {0}   -> disabled", zh: "  任务    {0}   -> disabled", es: "  tarea   {0}   -> deshabilitada", de: "  Aufgabe    {0}   -> disabled", fr: "  tâche    {0}   -> désactivée", tr: "  görev   {0}   -> kapalı", tw: "  工作    {0}   -> disabled", uk: "  завдання  {0}   -> вимкнено", t), adm(true, admin));
    }
    match g {
        Group::Updaters => {
            let winget = if has_winget() {
                t!("еженедельно winget upgrade --all", "weekly winget upgrade --all", ja: "毎週 winget upgrade --all", pt: "semanalmente winget upgrade --all", zh: "每周 winget upgrade --all", es: "winget upgrade --all semanal", de: "wöchentlich winget upgrade --all", fr: "mise à jour hebdomadaire avec winget upgrade --all", tr: "haftalık winget upgrade --all", tw: "每週執行 winget upgrade --all", uk: "щотижнево winget upgrade --all")
            } else {
                t!("пропущено: winget не установлен", "skipped: winget is not installed", ja: "スキップ: winget がインストールされていません", pt: "ignorado: o winget não está instalado", zh: "跳过：未安装 winget", es: "omitido: winget no está instalado", de: "übersprungen: winget ist nicht installiert", fr: "ignoré : winget n’est pas installé", tr: "atlandı: winget yüklü değil", tw: "已略過：未安裝 winget", uk: "пропущено: winget не встановлено")
            };
            println!("{}{}", tf!("  задача  {0}   {1}", "  task    {0}   {1}", ja: "  タスク  {0}   {1}", pt: "  tarefa  {0}   {1}", zh: "  任务    {0}   {1}", es: "  tarea   {0}   {1}", de: "  Aufgabe    {0}   {1}", fr: "  tâche    {0}   {1}", tr: "  görev   {0}   {1}", tw: "  工作    {0}   {1}", uk: "  завдання  {0}   {1}", WINGET_TASK, winget), adm(true, admin));
        }
        Group::Defender => {
            for p in defender_paths() {
                println!("{}{}", tf!("  исключить {0}", "  exclude {0}", ja: "  除外 {0}", pt: "  excluir {0}", zh: "  排除 {0}", es: "  excluir {0}", de: "  Ausschluss {0}", fr: "  exclusion {0}", tr: "  istisna {0}", tw: "  排除 {0}", uk: "  виключити {0}", p), adm(true, admin));
            }
            for p in DEF_PROCS {
                println!("{}{}", tf!("  исключить процесс {0}", "  exclude process {0}", ja: "  除外プロセス {0}", pt: "  excluir processo {0}", zh: "  排除进程 {0}", es: "  excluir proceso {0}", de: "  Ausschluss Prozess {0}", fr: "  exclusion du processus {0}", tr: "  işlem istisnası {0}", tw: "  排除處理程序 {0}", uk: "  виключити процес {0}", p), adm(true, admin));
            }
        }
        Group::Dns => println!("{}{}", tf!("  hosts   {0} рекламных и следящих доменов -> 0.0.0.0", "  hosts   {0} ad/tracker domains -> 0.0.0.0", ja: "  hosts   {0} 個の広告・トラッカー ドメイン -> 0.0.0.0", pt: "  hosts   {0} domínios de anúncios e rastreadores -> 0.0.0.0", zh: "  hosts   {0} 个广告和跟踪域名 -> 0.0.0.0", es: "  hosts   {0} dominios de anuncios/rastreo -> 0.0.0.0", de: "  hosts      {0} Werbe-/Tracker-Domains -> 0.0.0.0", fr: "  hosts   {0} domaines publicitaires/de suivi -> 0.0.0.0", tr: "  hosts   {0} reklam/izleyici alan adı -> 0.0.0.0", tw: "  hosts   {0} 個廣告與追蹤網域 -> 0.0.0.0", uk: "  hosts   {0} рекламних і стежних доменів -> 0.0.0.0", BLOCK.len()), adm(true, admin)),
        _ => {}
    }
}
