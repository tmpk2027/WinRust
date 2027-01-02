//! Windows Update words and licence terms: the check summary, the
//! required/optional classification, and showing licence terms in full
//! before they can be accepted. (The helper's result detail rides the
//! per-run result file of rows/elevate.rs — a fixed path was read stale
//! when a run never wrote it.)

/// The check result in words: "up to date" only when nothing at all waits — optional
/// updates still listed must not sit under an "up to date" headline.
pub(crate) fn check_note(avail: usize, optional: usize) -> String {
    match (avail, optional) {
        (0, 0) => t!("Обновлений нет: установлены все", "You're up to date", zh: "已安装所有更新", tw: "您的裝置已是最新狀態").into(),
        (0, o) => tf!("Обязательных обновлений нет; необязательных: {}", "No required updates; optional ones waiting: {}", zh: "没有必需更新；有 {} 个可选更新", tw: "沒有必要更新；有 {} 個選用更新", o),
        (n, 0) => tf!("Найдено обновлений: {}", "Updates found: {}", zh: "找到更新：{}", tw: "找到更新：{}", n),
        (n, o) => tf!("Найдено обновлений: {}, необязательных: {}", "Updates found: {}, optional: {}", zh: "找到更新：{}，可选：{}", tw: "找到更新：{}，選用：{}", n, o),
    }
}

/// Optional = Windows would not install it by itself (BrowseOnly, or not
/// AutoSelectOnWebSites). A classification Windows refused to answer is
/// optional too: unknown must never read as required and get installed
/// by a plain "install" click the user never picked it in.
pub(super) fn optional(browse_only: Option<bool>, auto_select: Option<bool>) -> bool {
    browse_only != Some(false) || auto_select != Some(true)
}

/// Shows an update's licence terms; they are accepted only by the user's "Yes".
pub(super) fn agrees(title: &str, terms: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW};
    // a message box cannot scroll: long terms open in full in Notepad first, and the box
    // says so; if the full text cannot be shown, the terms are not accepted unseen
    let cut: String = if terms.chars().count() > 2000 {
        let file = std::env::temp_dir().join("winrust-update-terms.txt");
        if std::fs::write(&file, terms).is_err()
            || std::process::Command::new(winrust_common::launch::system_program("notepad.exe")).arg(&file).spawn().is_err() {
            return false;
        }
        let head: String = terms.chars().take(1200).collect();
        head + t!("\n\n[Полный текст условий открыт в Блокноте — прокрутите его до конца, прежде чем принимать.]", "\n\n[The full terms are open in Notepad — scroll through them before accepting.]", zh: "\n\n[完整条款已在记事本中打开——接受前请滚动看完。]", tw: "\n\n[完整條款已在記事本中開啟——接受前請捲動看完。]")
    } else {
        terms.to_string()
    };
    let text = tf!("{cut}\n\nПринять условия лицензии и установить?", "{cut}\n\nAccept the licence terms and install?", ja: "{cut}\n\nライセンス条項に同意してインストールしますか?", pt: "{cut}\n\nAceitar os termos de licença e instalar?", zh: "{cut}\n\n接受许可条款并安装吗？", es: "{cut}\n\n¿Aceptar los términos de licencia e instalar?", de: "{cut}\n\nLizenzbedingungen akzeptieren und installieren?", fr: "{cut}\n\nAccepter les termes de la licence et installer ?", tr: "{cut}\n\nLisans koşulları kabul edilip yüklensin mi?", tw: "{cut}\n\n接受授權條款並安裝嗎？", uk: "{cut}\n\nПрийняти умови ліцензії та встановити?");
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let flags = MB_YESNO | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_TOPMOST;
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(&text).as_ptr(), wide(title).as_ptr(), flags) == IDYES }
}


#[cfg(test)]
mod tests {
    use super::{check_note, optional};

    #[test]
    fn an_unanswered_classification_is_optional_never_required() {
        assert!(!optional(Some(false), Some(true)), "the one required shape");
        assert!(optional(Some(true), Some(true)), "browse-only");
        assert!(optional(Some(false), Some(false)), "not auto-selected");
        assert!(optional(None, Some(true)), "BrowseOnly unreadable");
        assert!(optional(Some(false), None), "AutoSelect unreadable");
        assert!(optional(None, None));
    }

    #[test]
    fn up_to_date_never_sits_over_waiting_optional_updates() {
        assert!(check_note(0, 0).contains("установлены все"));
        assert!(check_note(0, 3).contains('3'));
        assert!(!check_note(0, 3).contains("установлены все"));
        assert!(check_note(2, 1).contains('2') && check_note(2, 1).contains('1'));
    }
}
