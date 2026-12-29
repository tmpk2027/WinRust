//! Always on top (Win+Ctrl+T by default, the PowerToys chord): pins the foreground window
//! above the others, or unpins it. The shortcut is configurable in rust-shortcuts like every
//! other bar action; the hook only posts MSG and the bar thread does the work here. Our own
//! windows and the desktop are never pinned, and a refusal is said out loud on the island
//! instead of failing silently.

use super::*;

pub(crate) const MSG: u32 = WM_APP + 95; // posted by the keyboard hook: toggle always-on-top

/// Whether a foreground window may be pinned: not one of ours, and not the desktop or a
/// taskbar (Explorer's or the secondary one) that happens to hold the foreground.
fn pinnable(own: bool, class: &str) -> bool {
    !own && !matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

unsafe fn class_of(w: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = GetClassNameW(w, buf.as_mut_ptr(), buf.len() as i32);
    if n <= 0 { String::new() } else { String::from_utf16_lossy(&buf[..n as usize]) }
}

pub(crate) unsafe fn toggle() {
    let w = GetForegroundWindow();
    if w.is_null() || IsWindow(w) == 0 {
        crate::island::toast(t!("Нет окна, чтобы закрепить поверх остальных", "No window to keep on top", ja: "最前面に固定するウィンドウがありません", pt: "Nenhuma janela para manter no topo", zh: "没有可置顶的窗口", cs: "Žádné okno k připnutí navrch", es: "No hay ventana que mantener encima", de: "Kein Fenster zum Anheften oben", fr: "Aucune fenêtre à garder au premier plan", tr: "Üstte tutulacak pencere yok", tw: "沒有可置頂的視窗", ko: "맨 위에 고정할 창이 없습니다", uk: "Немає вікна, щоб закріпити поверх інших"));
        return;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(w, &mut pid);
    if !pinnable(pid == std::process::id(), &class_of(w)) || w == GetShellWindow() {
        crate::island::toast(t!("Это окно нельзя закрепить поверх остальных", "This window cannot be kept on top", ja: "このウィンドウは最前面に固定できません", pt: "Esta janela não pode ficar no topo", zh: "这个窗口不能置顶", cs: "Toto okno nelze připnout navrch", es: "Esta ventana no se puede mantener encima", de: "Dieses Fenster kann nicht oben angeheftet werden", fr: "Cette fenêtre ne peut pas rester au premier plan", tr: "Bu pencere üstte tutulamaz", tw: "這個視窗不能置頂", ko: "이 창은 맨 위에 고정할 수 없습니다", uk: "Це вікно не можна закріпити поверх інших"));
        return;
    }
    let topmost = GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
    let ok = SetWindowPos(w, if topmost { HWND_NOTOPMOST } else { HWND_TOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) != 0
        && (GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0) != topmost;
    if !ok {
        crate::island::toast(t!("Не удалось изменить закрепление окна", "Could not change the window's always-on-top state", ja: "ウィンドウの最前面固定を変更できませんでした", pt: "Não foi possível alterar o estado da janela", zh: "没能改变窗口的置顶状态", cs: "Nepodařilo se změnit připnutí okna navrch", es: "No se pudo cambiar el estado de la ventana", de: "Der Zustand des Fensters konnte nicht geändert werden", fr: "Impossible de changer l'état de la fenêtre", tr: "Pencerenin durumu değiştirilemedi", tw: "沒能改變視窗的置頂狀態", ko: "창의 맨 위 고정 상태를 바꾸지 못했습니다", uk: "Не вдалося змінити закріплення вікна"));
        return;
    }
    let title = win_title(w);
    let title: String = if title.trim().is_empty() {
        t!("Окно", "Window", ja: "ウィンドウ", pt: "Janela", zh: "窗口", cs: "Okno", es: "Ventana", de: "Fenster", fr: "Fenêtre", tr: "Pencere", tw: "視窗", ko: "창", uk: "Вікно").into()
    } else {
        title.chars().take(40).collect()
    };
    crate::island::toast(&if topmost {
        tf!("Больше не поверх остальных: {title}", "No longer on top: {title}", ja: "最前面固定を解除: {title}", pt: "Não está mais no topo: {title}", zh: "已取消置顶：{title}", cs: "Už není navrchu: {title}", es: "Ya no está encima: {title}", de: "Nicht mehr oben: {title}", fr: "N'est plus au premier plan : {title}", tr: "Artık üstte değil: {title}", tw: "已取消置頂：{title}", ko: "맨 위 고정 해제: {title}", uk: "Більше не поверх інших: {title}")
    } else {
        tf!("Поверх остальных окон: {title}", "Always on top: {title}", ja: "最前面に固定: {title}", pt: "Sempre no topo: {title}", zh: "已置顶：{title}", cs: "Připnuto navrch: {title}", es: "Siempre encima: {title}", de: "Immer oben: {title}", fr: "Toujours au premier plan : {title}", tr: "Her zaman üstte: {title}", tw: "已置頂：{title}", ko: "맨 위에 고정: {title}", uk: "Поверх інших вікон: {title}")
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_windows_and_the_desktop_are_never_pinned() {
        assert!(pinnable(false, "Chrome_WidgetWin_1"));
        assert!(pinnable(false, ""));
        assert!(!pinnable(true, "Chrome_WidgetWin_1"), "our own window");
        for class in ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
            assert!(!pinnable(false, class), "{class}");
        }
    }
}
