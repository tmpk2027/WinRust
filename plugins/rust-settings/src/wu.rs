//! Windows Update through the Windows Update Agent COM API (documented): look for updates, download and install them.
//! Searching and installing take minutes, so they run in a thread; the window shows `state()`. Installing asks for
//! administrator rights by default (one UAC prompt into this exe again, `--admin wu …`, see rows/admin_opts.rs);
//! already elevated, it installs here directly.
//! Like the Settings app, the updates Windows installs by itself ("Available updates") are kept apart from the optional
//! ones ("Optional updates": drivers, previews and the like), which are installed only when picked one by one (#335).
use std::sync::Mutex;

mod terms;
pub(crate) use terms::check_note;
use terms::agrees;
use windows::{
    Win32::System::{
        Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        UpdateAgent::*,
    },
    core::{BSTR, Interface},
};

/// An update waiting to be installed.
#[derive(Clone)]
pub struct Found {
    pub id: String, // UpdateID: the same update after another search
    pub title: String,
    pub optional: bool,
    pub driver: bool,
}

#[derive(Clone, Default)]
pub struct State {
    pub busy: Option<String>,      // what is going on right now
    pub found: Option<Vec<Found>>, // the updates waiting; None: not looked yet
    pub picked: Vec<String>,       // the optional updates picked to install, by id
    pub note: String,              // the result of the last action
}

static STATE: Mutex<State> = Mutex::new(State { busy: None, found: None, picked: Vec::new(), note: String::new() });

pub fn state() -> State {
    STATE.lock().map(|s| s.clone()).unwrap_or_default()
}

fn with<T>(f: impl FnOnce(&mut State) -> T) {
    if let Ok(mut s) = STATE.lock() {
        f(&mut s);
    }
}

/// Picks an optional update to install, or unpicks it.
pub fn pick(id: &str) {
    with(|s| match s.picked.iter().position(|p| p == id) {
        Some(i) => _ = s.picked.remove(i),
        None => s.picked.push(id.to_string()),
    });
}

fn session() -> windows::core::Result<IUpdateSession> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER)
    }
}

fn search(s: &IUpdateSession) -> windows::core::Result<IUpdateCollection> {
    // no Type filter: drivers and firmware too, as Windows Update itself offers them (#100); they land among the optional ones
    unsafe { s.CreateUpdateSearcher()?.Search(&BSTR::from("IsInstalled=0 and IsHidden=0"))?.Updates() }
}

/// The day (local time) Windows last looked for updates by itself or on request, "2026-12-22".
pub fn last_check() -> Option<String> {
    use windows::Win32::System::Variant::{VT_DATE, VariantTimeToSystemTime};
    unsafe {
        let au: IAutomaticUpdates2 = CoCreateInstance(&AutomaticUpdates, None, CLSCTX_INPROC_SERVER).ok()?;
        let v = au.Results().ok()?.LastSearchSuccessDate().ok()?;
        let v = &v.Anonymous.Anonymous;
        let mut utc = std::mem::zeroed();
        if v.vt != VT_DATE || VariantTimeToSystemTime(v.Anonymous.date, &mut utc) == 0 {
            return None;
        }
        let mut t = std::mem::zeroed();
        windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime(None, &utc, &mut t).ok()?;
        Some(format!("{}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay))
    }
}

/// Optional: Windows would not install it by itself. It is not selected automatically (`AutoSelectOnWebSites`: driver
/// offers, previews) or is offered only to someone who browses for it (`IUpdate3::BrowseOnly`).
fn is_optional(u: &IUpdate) -> bool {
    unsafe {
        let browse_only = u.cast::<IUpdate3>().and_then(|u| u.BrowseOnly()).ok().map(|b| b.as_bool());
        let auto_select = u.AutoSelectOnWebSites().ok().map(|b| b.as_bool());
        terms::optional(browse_only, auto_select)
    }
}

fn describe(u: &IUpdate) -> Option<Found> {
    unsafe {
        Some(Found {
            id: u.Identity().ok()?.UpdateID().ok()?.to_string(),
            title: u.Title().ok()?.to_string(),
            optional: is_optional(u),
            driver: u.Type().is_ok_and(|t| t == utDriver),
        })
    }
}

fn list(c: &IUpdateCollection) -> Vec<Found> {
    unsafe { (0..c.Count().unwrap_or(0)).filter_map(|i| c.get_Item(i).ok()).filter_map(|u| describe(&u)).collect() }
}

/// How many updates Windows would install by itself.
pub fn available(found: &[Found]) -> usize {
    found.iter().filter(|f| !f.optional).count()
}

fn err_text(e: &windows::core::Error) -> String {
    if e.code().0 as u32 == 0x8007_0005 {
        t!("Нужны права администратора", "Administrator rights are needed", ja: "管理者権限が必要です", pt: "São necessários direitos de administrador", zh: "需要管理员权限", es: "Se necesitan permisos de administrador", de: "Administratorrechte sind erforderlich", fr: "Droits d’administrateur requis", tr: "Yönetici izni gerekiyor", tw: "需要系統管理員權限", uk: "Потрібні права адміністратора").into()
    } else {
        e.message()
    }
}

fn start(what: &str, done: impl FnOnce() + Send + 'static, job: impl FnOnce() -> String + Send + 'static) {
    let mut busy = true;
    with(|s| {
        busy = s.busy.is_some();
        if !busy {
            s.busy = Some(what.to_string());
        }
    });
    if busy {
        return;
    }
    std::thread::spawn(move || {
        let note = job();
        with(|s| (s.busy, s.note) = (None, note));
        done();
    });
}

/// Looks for updates.
pub fn check(done: impl FnOnce() + Send + 'static) {
    start(t!("Поиск обновлений…", "Checking for updates…", ja: "更新プログラムを確認しています…", pt: "Verificando atualizações…", zh: "正在检查更新…", es: "Buscando actualizaciones…", de: "Suche nach Updates …", fr: "Recherche de mises à jour…", tr: "Güncellemeler denetleniyor…", tw: "正在檢查更新…", uk: "Пошук оновлень…"), done, || match session().and_then(|s| search(&s)) {
        Ok(c) => {
            let t = list(&c);
            let n = available(&t);
            let note = check_note(n, t.len() - n);
            with(|s| {
                s.picked.retain(|p| t.iter().any(|f| f.optional && &f.id == p)); // a pick survives a new search
                s.found = Some(t);
            });
            note
        }
        Err(e) => tf!("Не удалось проверить: {}", "Could not check: {}", ja: "確認できませんでした: {}", pt: "Não foi possível verificar: {}", zh: "无法检查：{}", es: "No se pudo comprobar: {}", de: "Prüfung nicht möglich: {}", fr: "Impossible de rechercher les mises à jour : {}", tr: "Denetlenemedi: {}", tw: "無法檢查：{}", uk: "Не вдалося перевірити: {}", err_text(&e)),
    });
}

/// Downloads and installs the updates Windows would install by itself (`picked` false), or the optional ones picked.
/// The note, the helper exit code (0 all or nothing, 3 some not, 1 failed) and the ids that really got installed.
fn install_job(picked: bool, ids: &[String]) -> (String, u32, Vec<String>) {
    let wanted = |f: &Found| if picked { f.optional && ids.contains(&f.id) } else { !f.optional };
    let mut done_ids = Vec::new();
    let mut declined: Vec<String> = Vec::new(); // terms refused: named in the result, not silently skipped
    let mut run = || -> windows::core::Result<(String, u32)> {
        unsafe {
            let s = session()?;
            let all = search(&s)?;
            let found: IUpdateCollection = CoCreateInstance(&UpdateCollection, None, CLSCTX_INPROC_SERVER)?;
            for i in 0..all.Count()? {
                let u = all.get_Item(i)?;
                if let Some(f) = describe(&u).filter(|f| wanted(f)) {
                    if !u.EulaAccepted()?.as_bool() {
                        if !agrees(&f.title, &u.EulaText()?.to_string()) {
                            declined.push(f.title.clone());
                            continue;
                        }
                        u.AcceptEula()?;
                    }
                    found.Add(&u)?;
                    done_ids.push(f.id);
                }
            }
            if found.Count()? == 0 {
                return Ok((if declined.is_empty() {
                    t!("Нечего устанавливать", "Nothing to install", zh: "没有要安装的内容", tw: "沒有可安裝的項目").into()
                } else {
                    tf!("Не установлено: условия отклонены ({})", "Not installed: licence terms declined ({})", zh: "未安装：已拒绝许可条款（{}）", tw: "未安裝：已拒絕授權條款（{}）", declined.join("; "))
                }, if declined.is_empty() { 0 } else { 3 }));
            }
            let d = s.CreateUpdateDownloader()?;
            d.SetUpdates(&found)?;
            d.Download()?;
            let inst = s.CreateUpdateInstaller()?;
            inst.SetUpdates(&found)?;
            let r = inst.Install()?;
            // `done_ids` is in the order of `found`: keep only what really got installed
            let asked = done_ids.len();
            let titles: Vec<String> = (0..found.Count()?).filter_map(|i| found.get_Item(i).ok()).filter_map(|u| describe(&u)).map(|f| f.title).collect();
            let mut failed: Vec<String> = Vec::new();
            let mut i = 0;
            done_ids.retain(|_| {
                let res = r.GetUpdateResult(i);
                let ok = matches!(&res, Ok(u) if u.ResultCode().is_ok_and(|c| c == orcSucceeded));
                if !ok {
                    let hr = res.and_then(|u| u.HResult()).map(|h| format!("0x{:08X}", h as u32)).unwrap_or_else(|_| "?".into());
                    failed.push(format!("{} ({hr})", titles.get(i as usize).cloned().unwrap_or_default()));
                }
                i += 1;
                ok
            });
            let reboot = r.RebootRequired().is_ok_and(|b| b.as_bool());
            if !failed.is_empty() || !declined.is_empty() {
                let mut parts = vec![];
                if !failed.is_empty() { parts.push(tf!("Не установлено: {}", "Not installed: {}", zh: "未安装：{}", tw: "未安裝：{}", failed.join("; "))); }
                if !declined.is_empty() { parts.push(tf!("Условия отклонены: {}", "Licence terms declined: {}", zh: "已拒绝许可条款：{}", tw: "已拒絕授權條款：{}", declined.join("; "))); }
                if reboot { parts.push(t!("Нужна перезагрузка", "Restart to finish", zh: "需要重启", tw: "需要重新啟動").into()); }
                return Ok((parts.join(". "), 3));
            }
            let _ = asked;
            Ok((if r.RebootRequired()?.as_bool() { t!("Установлено. Нужна перезагрузка", "Installed. Restart to finish", ja: "インストールしました。完了するには再起動してください", pt: "Instalado. Reinicie para concluir", zh: "安装完成，需要重启", es: "Instaladas. Reinicia para terminar", de: "Installiert. Neustart zum Abschließen", fr: "Installation terminée. Redémarrez pour terminer", tr: "Yüklendi. Tamamlamak için yeniden başlat", tw: "已安裝。請重新啟動以完成更新", uk: "Установлено. Потрібне перезавантаження").into() } else { t!("Обновления установлены", "Updates installed", ja: "更新プログラムをインストールしました", pt: "Atualizações instaladas", zh: "更新已安装", es: "Actualizaciones instaladas", de: "Updates installiert", fr: "Mises à jour installées", tr: "Güncellemeler yüklendi", tw: "更新已安裝", uk: "Оновлення встановлено").into() }, 0))
        }
    };
    match run() {
        Ok((m, code)) => (m, code, done_ids),
        Err(e) => (tf!("Не удалось установить: {}", "Could not install: {}", ja: "インストールできませんでした: {}", pt: "Não foi possível instalar: {}", zh: "无法安装：{}", es: "No se pudo instalar: {}", de: "Installation nicht möglich: {}", fr: "Impossible d’installer les mises à jour : {}", tr: "Yüklenemedi: {}", tw: "無法安裝：{}", uk: "Не вдалося встановити: {}", err_text(&e)), 1, done_ids),
    }
}

/// Entry point for the elevated helper: `rust-settings.exe --admin wu <0|1> [update id…]`.
/// The detail (reboot / declined terms / failure reasons) is written to this
/// run's own result file, never a fixed path a later run could read stale.
pub fn install_cli(picked: bool, ids: &[String], detail: Option<&std::path::Path>) -> i32 {
    let (note, code, _) = install_job(picked, ids);
    if let Some(f) = detail {
        let _ = std::fs::write(f, &note);
    }
    code as i32
}

/// A click on install: administrator rights by default (one UAC prompt
/// into the helper), or directly when already elevated.
pub fn install(picked: bool, done: impl FnOnce() + Send + 'static) {
    let ids = state().picked;
    start(t!("Загрузка и установка обновлений…", "Downloading and installing updates…", ja: "更新プログラムをダウンロードしてインストールしています…", pt: "Baixando e instalando atualizações…", zh: "正在下载并安装更新…", es: "Descargando e instalando actualizaciones…", de: "Updates werden heruntergeladen und installiert …", fr: "Téléchargement et installation des mises à jour…", tr: "Güncellemeler indiriliyor ve yükleniyor…", tw: "正在下載並安裝更新…", uk: "Завантаження та встановлення оновлень…"), done, move || {
        if winrust_common::proc::elevated() {
            let (note, _, done_ids) = install_job(picked, &ids);
            with(|s| {
                if let Some(f) = s.found.as_mut() {
                    f.retain(|f| !done_ids.contains(&f.id));
                }
                s.picked.retain(|p| !done_ids.contains(p));
            });
            return note;
        }
        match crate::rows::admin_opts::install_updates(picked, &ids) {
            (None, _) => t!("Запрос прав администратора отменён, обновления не установлены; нажмите ещё раз, чтобы запросить снова.", "Administrator prompt cancelled, the updates were not installed; click again to request rights again.", zh: "已取消管理员确认，更新没有安装；再点一次会重新请求权限。", tw: "已取消系統管理員確認，更新沒有安裝；再點一次會重新請求權限。", uk: "Запит прав адміністратора скасовано, оновлення не встановлено; натисніть ще раз, щоб запитати знову.").into(),
            (Some(code), detail) => {
                if code != 1 {
                    // read the waiting list again so installed updates leave it
                    if let Ok(c) = session().and_then(|s| search(&s)) {
                        let t = list(&c);
                        with(|s| {
                            s.picked.retain(|p| t.iter().any(|f| f.optional && &f.id == p));
                            s.found = Some(t);
                        });
                    }
                }
                // the helper's own words first (reboot needed, terms declined, failure codes);
                // this run's result file only, so no stale detail can pose as this run's
                detail.filter(|d| !d.trim().is_empty()).unwrap_or_else(|| match code {
                    0 => t!("Обновления установлены (или устанавливать было нечего)", "Updates installed (or there was nothing to install)", zh: "更新已安装（或没有需要安装的更新）", tw: "更新已安裝（或沒有需要安裝的更新）").into(),
                    3 => t!("Часть обновлений не установилась; список обновлён, попробуйте ещё раз.", "Some updates were not installed; the list is refreshed, try again.", zh: "有部分更新没装上；列表已刷新，可以再试一次。", tw: "有部分更新沒裝上；清單已重新整理，可以再試一次。").into(),
                    5 => t!("Не запущено: Windows отказала в запуске помощника, обновления не установлены.", "Never started: Windows refused to launch the helper, the updates were not installed.", zh: "没启动起来：Windows 拒绝启动辅助程序，更新没有安装。", tw: "沒啟動起來：Windows 拒絕啟動輔助程式，更新沒有安裝。").into(),
                    6 => t!("Помощник не завершился за 10 минут и может ещё устанавливать в фоне: результат неизвестен, проверьте список позже.", "The helper did not finish within 10 minutes and may still be installing in the background: the result is unknown, check the list later.", zh: "辅助程序 10 分钟还没结束，可能还在后台安装：结果不确定，稍后查看列表。", tw: "輔助程式 10 分鐘還沒結束，可能還在背景安裝：結果不確定，稍後查看清單。").into(),
                    _ => t!("Не удалось установить обновления даже с правами администратора.", "Could not install the updates even with administrator rights.", zh: "即使有管理员权限更新也没装上，请重试。", tw: "即使有系統管理員權限更新也沒裝上，請重試。").into(),
                })
            }
        }
    });
}

