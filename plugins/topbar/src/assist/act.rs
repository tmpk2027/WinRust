//! Bar-thread actions for the assist keys: launching wintools, toggling the typing features,
//! and opening their rule files. Everything here runs off the keyboard hook, so file access and
//! process starts are fine; a missing wintools is said out loud instead of failing silently.

use super::*;

/// (valid rules, rejected lines) of each rule file, for the settings hints.
pub(crate) fn rule_counts() -> [(usize, usize); 2] {
    cache().try_read().map_or([(0, 0); 2], |c| [(c.expand.rules.len(), c.expand.rejected), (c.remap.rules.len(), c.remap.rejected)])
}
pub(crate) fn rejected() -> [usize; 2] {
    rule_counts().map(|(_, r)| r)
}

pub(crate) unsafe fn on_action(bar: HWND, wp: usize) {
    match wp {
        ACT_OCR => launch_wintools(bar, "ocr"),
        ACT_TRANSLATE => launch_wintools(bar, "translate"),
        ACT_FLOW => launch_wintools(bar, "flow"),
        ACT_DIALOG => dialog::jump(bar),
        ACT_EXPAND => toggle(bar, Opt::TextExpand),
        ACT_REMAP => toggle(bar, Opt::KeyRemap),
        _ => {}
    }
}

/// wintools beside the other WinRust programs; the per-user plugin bin and a sibling of this exe
/// cover portable installs. Same `ProgramFiles\wintools\wintools.exe` the Start loader checks.
fn wintools_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join(r"wintools\wintools.exe"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join(r"plugin-launcher\bin\wintools.exe"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("wintools.exe"));
            candidates.push(dir.join(r"..\wintools\wintools.exe"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

unsafe fn launch_wintools(bar: HWND, sub: &str) {
    let started = wintools_exe().is_some_and(|exe| Command::new(exe).arg(sub).spawn().is_ok());
    if !started {
        say(bar, t!("wintools не найден (Program Files\\wintools\\wintools.exe); сначала установите или обновите инструменты WinRust", "wintools was not found (Program Files\\wintools\\wintools.exe); install or update the WinRust tools first", zh: "未找到 wintools（Program Files\\wintools\\wintools.exe），请先安装或更新 WinRust 工具", ja: "wintools が見つかりません (Program Files\\wintools\\wintools.exe)。WinRust ツールをインストールまたは更新してください", pt: "wintools não encontrado (Program Files\\wintools\\wintools.exe); instale ou atualize as ferramentas WinRust", tw: "找不到 wintools（Program Files\\wintools\\wintools.exe），請先安裝或更新 WinRust 工具", uk: "wintools не знайдено (Program Files\\wintools\\wintools.exe); спочатку встановіть або оновіть інструменти WinRust", es: "No se encontró wintools (Program Files\\wintools\\wintools.exe); instala o actualiza primero las herramientas de WinRust", fr: "wintools introuvable (Program Files\\wintools\\wintools.exe) ; installez ou mettez à jour les outils WinRust", de: "wintools nicht gefunden (Program Files\\wintools\\wintools.exe); bitte zuerst die WinRust-Werkzeuge installieren oder aktualisieren", tr: "wintools bulunamadı (Program Files\\wintools\\wintools.exe); önce WinRust araçlarını kurun veya güncelleyin").to_string());
    }
}

/// Flip a typing feature from its (unbound by default) shortcut, saying which way it went and
/// warning when its rule file has lines that were refused.
unsafe fn toggle(bar: HWND, o: Opt) {
    let on = opt(o) == 0;
    set_opt(o, on as u32);
    force_sync();
    let name = if matches!(o, Opt::TextExpand) {
        t!("Текстовые сокращения", "Text expansion", zh: "文本扩展", ja: "テキスト展開", pt: "Expansão de texto", tw: "文字擴展", uk: "Текстові скорочення", es: "Expansión de texto", fr: "Expansion de texte", de: "Textbausteine", tr: "Metin genişletme")
    } else {
        t!("Переназначение клавиш", "Key remapping", zh: "键鼠映射（键盘）", ja: "キー再割り当て", pt: "Remapeamento de teclas", tw: "按鍵對應（鍵盤）", uk: "Переназначення клавіш", es: "Reasignación de teclas", fr: "Réassignation des touches", de: "Tastenbelegung", tr: "Tuş eşleme")
    };
    let state = if on {
        t!("включено", "on", zh: "已开启", ja: "オン", pt: "ligado", tw: "已開啟", uk: "увімкнено", es: "activado", fr: "activé", de: "ein", tr: "açık")
    } else {
        t!("выключено", "off", zh: "已关闭", ja: "オフ", pt: "desligado", tw: "已關閉", uk: "вимкнено", es: "desactivado", fr: "désactivé", de: "aus", tr: "kapalı")
    };
    let bad = rejected()[matches!(o, Opt::KeyRemap) as usize];
    let warn = if on && bad > 0 {
        tf!("; строк правил отклонено: {} (опасные или с ошибками)", "; {} rule line(s) were refused (unsafe or malformed)", zh: "；规则文件有 {} 行被拒绝（危险或写错）", ja: "；ルール {} 行が拒否されました（危険または形式エラー）", pt: "; {} linha(s) de regra recusada(s) (inseguras ou malformadas)", tw: "；規則檔案有 {} 行被拒絕（危險或寫錯）", uk: "; рядків правил відхилено: {} (небезпечні або з помилками)", es: "; {} línea(s) de reglas rechazada(s) (inseguras o mal formadas)", fr: " ; {} ligne(s) de règles refusée(s) (dangereuses ou mal formées)", de: "; {} Regelzeile(n) abgelehnt (unsicher oder fehlerhaft)", tr: "; {} kural satırı reddedildi (güvensiz veya hatalı)", bad)
    } else {
        String::new()
    };
    say(bar, format!("{name}: {state}{warn}"));
}

const EXPAND_TEMPLATE: &str = "\
# WinRust 文本扩展规则 / Text expansion rules
# 每行一条：缩写=展开文本。输入缩写后按空格或标点即展开。# 开头是注释。
# One per line: abbrev=expansion. Type the abbrev, then space or punctuation.
# {date} = 今天日期，{time} = 现在时间。改完保存即可，不用重启任务栏。
# {date} and {time} are filled in when it fires. Save and it applies at once.
# 下面是示例，去掉行首的 # 并改成你自己的：
#addr=北京市朝阳区示例路 1 号
#;sig=祝好
#today=今天是 {date} {time}
#em=you@example.com
";

const REMAP_TEMPLATE: &str = "\
# WinRust 键鼠映射规则（键盘）/ Key remapping rules (keyboard)
# 每行一条：原键=新键或组合键。# 开头是注释，改完保存即可，不用重启任务栏。
# One per line: Source=Target or chord. Save and it applies at once.
# 保护：Ctrl/Alt/Shift/Win 不能被映射掉，新键也不能带 Win，防止把自己锁死。
# Ctrl/Alt/Shift/Win can never be mapped away and no target may use Win.
# 下面是示例，去掉行首的 # 并改成你自己的：
#CapsLock=Esc
#F9=Ctrl+C
#F10=Ctrl+V
";

/// Open a rule file in Notepad, creating it with commented examples first when it does not exist.
pub(crate) fn open_rule_file(expand: bool) {
    let (name, template) = if expand { ("expand.txt", EXPAND_TEMPLATE) } else { ("remap.txt", REMAP_TEMPLATE) };
    let done = rule_file(name).is_some_and(|file| {
        if !file.is_file() {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if std::fs::write(&file, template).is_err() {
                return false;
            }
        }
        Command::new(winrust_common::launch::system_program("notepad.exe")).arg(&file).spawn().is_ok()
    });
    if !done {
        // a click that does nothing reads as broken: say so on the bar
        let bar = crate::BAR.load(std::sync::atomic::Ordering::Relaxed) as HWND;
        if !bar.is_null() {
            unsafe { say(bar, tf!("Не удалось открыть {name}", "Could not open {name}", zh: "打不开 {name}", tw: "打不開 {name}", ja: "{name} を開けませんでした", pt: "Não foi possível abrir {name}", uk: "Не вдалося відкрити {name}", es: "No se pudo abrir {name}", fr: "Impossible d’ouvrir {name}", de: "{name} konnte nicht geöffnet werden", tr: "{name} açılamadı")) };
        }
    }
}
