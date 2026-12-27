//! Bar settings: the Smooth-style island pills (AI quota, GitHub activity, screen time, wallpaper),
//! at the end of the widgets in the buttons section. Each is off by default; its file is opened by
//! clicking the pill itself, like the weather and to-do pills.

use super::*;

pub(super) unsafe fn rows() -> Vec<Row> {
    let tb = |f: fn()| move || { f(); relook(true); };
    vec![
        toggle(t!("Квота ИИ", "AI quota", zh: "AI 额度", tw: "AI 額度", es: "Cuota de IA", uk: "Квота ШІ"), crate::opt(Opt::AiWidget) != 0, tb(|| { flip(Opt::AiWidget); crate::widgets::poll(); })).hint(t!("строки «имя использовано/всего» — в topbar-ai-quota.txt, нажмите на виджет", "lines of name used/total live in topbar-ai-quota.txt, click the widget", zh: "每行「名称 已用/总量」写在 topbar-ai-quota.txt，点小部件打开", tw: "每行「名稱 已用/總量」寫在 topbar-ai-quota.txt，按一下小工具開啟", es: "líneas nombre usado/total en topbar-ai-quota.txt, clic en el widget", uk: "рядки «ім'я використано/всього» — у topbar-ai-quota.txt, натисніть віджет")),
        toggle(t!("Активность GitHub", "GitHub activity", zh: "GitHub 活动", tw: "GitHub 活動", es: "Actividad de GitHub", uk: "Активність GitHub"), crate::opt(Opt::GithubWidget) != 0, tb(|| { flip(Opt::GithubWidget); crate::widgets::poll(); })).hint(t!("имя пользователя — в topbar-github.txt; публичные события за сегодня", "the user name lives in topbar-github.txt; today's public events", zh: "用户名写在 topbar-github.txt；显示今日公开活动数", tw: "使用者名稱寫在 topbar-github.txt；顯示今日公開活動數", es: "el usuario va en topbar-github.txt; eventos públicos de hoy", uk: "ім'я користувача — у topbar-github.txt; публічні події за сьогодні")),
        toggle(t!("Экранное время", "Screen time", zh: "屏幕时间", tw: "螢幕時間", es: "Tiempo de pantalla", uk: "Екранний час"), crate::opt(Opt::ScreenWidget) != 0, tb(|| { flip(Opt::ScreenWidget); crate::widgets::poll(); })).hint(t!("сегодня по приложениям, только на этом компьютере", "today per app, on this computer only", zh: "今日各应用使用时长，只存在本机", tw: "今日各應用使用時長，只存在本機", es: "hoy por aplicación, solo en este equipo", uk: "сьогодні за застосунками, лише на цьому комп'ютері")),
        toggle(t!("Обои", "Wallpaper", zh: "壁纸", tw: "桌布", es: "Fondo de pantalla", uk: "Шпалери"), crate::opt(Opt::WallpaperWidget) != 0, tb(|| { flip(Opt::WallpaperWidget); crate::widgets::poll(); })).hint(t!("нажмите на виджет — следующие обои из папки в topbar-wallpaper.txt", "click the widget for the next picture from the folder in topbar-wallpaper.txt", zh: "点小部件换下一张，文件夹写在 topbar-wallpaper.txt", tw: "按一下小工具換下一張，資料夾寫在 topbar-wallpaper.txt", es: "clic en el widget para la siguiente imagen de la carpeta en topbar-wallpaper.txt", uk: "натисніть віджет — наступні шпалери з папки у topbar-wallpaper.txt")),
    ]
}
