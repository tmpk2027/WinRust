//! Keys Windows or the bar itself owns outside the shortcut registry.
use super::{MOD_ALT as A, MOD_CONTROL as C, MOD_SHIFT as S, MOD_WIN as W, Shortcut};
use crate::t;

/// A key Windows or the bar itself already owns outside this registry, and what owns it:
/// assigning it here would silently never fire (or fight the system). None of the defaults
/// is one of these; the test below keeps it that way.
pub fn reserved_conflict(s: Shortcut) -> Option<&'static str> {
    let (m, vk) = (s.mods, s.vk);
    let owner = if m == C | S && vk == 0x1B {
        t!("диспетчер задач Windows", "the Windows Task Manager", ja: "Windows タスク マネージャー", pt: "o Gerenciador de Tarefas do Windows", zh: "Windows 任务管理器", es: "el Administrador de tareas de Windows", tw: "Windows 工作管理員", uk: "диспетчер завдань Windows", fr: "le Gestionnaire des tâches de Windows", de: "der Windows-Task-Manager", tr: "Windows Görev Yöneticisi")
    } else if m == C | A && vk == 0x2E {
        t!("экран безопасности Windows", "the Windows security screen", ja: "Windows セキュリティ画面", pt: "a tela de segurança do Windows", zh: "Windows 安全屏幕", es: "la pantalla de seguridad de Windows", tw: "Windows 安全性畫面", uk: "екран безпеки Windows", fr: "l’écran de sécurité de Windows", de: "der Windows-Sicherheitsbildschirm", tr: "Windows güvenlik ekranı")
    } else if (m == A || m == A | S) && vk == 0x09 {
        t!("переключатель окон Windows", "the Windows window switcher", ja: "Windows のウィンドウ切り替え", pt: "o alternador de janelas do Windows", zh: "Windows 窗口切换", es: "el selector de ventanas de Windows", tw: "Windows 視窗切換", uk: "перемикач вікон Windows", fr: "le sélecteur de fenêtres de Windows", de: "der Windows-Fensterwechsler", tr: "Windows pencere değiştiricisi")
    } else if m == W && (0x30..=0x39).contains(&vk) {
        t!("приложения панели задач (Win+1..9)", "the taskbar apps (Win+1..9)", ja: "タスクバーのアプリ (Win+1..9)", pt: "os apps da barra de tarefas (Win+1..9)", zh: "任务栏应用（Win+1..9）", es: "las apps de la barra de tareas (Win+1..9)", tw: "工作列應用程式（Win+1..9）", uk: "програми панелі завдань (Win+1..9)", fr: "les applications de la barre des tâches (Win+1..9)", de: "die Taskleisten-Apps (Win+1..9)", tr: "görev çubuğu uygulamaları (Win+1..9)")
    } else if (m == W || m == W | S || m == W | C) && vk == 0x20 {
        t!("переключение раскладки Windows", "the Windows keyboard layout switch", ja: "Windows のキーボード レイアウト切り替え", pt: "a troca de layout do Windows", zh: "Windows 输入法/键盘布局切换", es: "el cambio de distribución de Windows", tw: "Windows 輸入法/鍵盤配置切換", uk: "перемикання розкладки Windows", fr: "le changement de disposition de Windows", de: "der Windows-Tastaturlayoutwechsel", tr: "Windows klavye düzeni değişimi")
    } else if m == W && vk == 0x4C {
        t!("блокировка Windows", "the Windows lock screen", ja: "Windows のロック", pt: "o bloqueio do Windows", zh: "Windows 锁屏", es: "el bloqueo de Windows", tw: "Windows 鎖定畫面", uk: "блокування Windows", fr: "le verrouillage de Windows", de: "die Windows-Sperre", tr: "Windows kilit ekranı")
    } else {
        return None;
    };
    Some(owner)
}

