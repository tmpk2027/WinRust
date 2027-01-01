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
        toggle(t!("Напоминание об отдыхе", "Break reminder", zh: "休息提醒", tw: "休息提醒", es: "Recordatorio de descanso", uk: "Нагадування про відпочинок"), crate::opt(Opt::BreakRemind) != 0, tb(|| flip(Opt::BreakRemind))).hint(t!("после 45 минут активной работы остров напомнит отдохнуть; выключено по умолчанию", "after 45 active minutes the island suggests a break; off by default", zh: "连续活跃 45 分钟后灵动岛提醒休息，默认关", tw: "連續活躍 45 分鐘後靈動島提醒休息，預設關", es: "tras 45 minutos activos la isla sugiere descansar; apagado por defecto", uk: "після 45 активних хвилин острів нагадає відпочити; вимкнено за замовчуванням")),
        toggle(t!("Смена обоев по кругу", "Rotate wallpaper", zh: "壁纸自动轮换", tw: "桌布自動輪換", es: "Rotar fondo de pantalla", uk: "Автоматична зміна шпалер"), crate::opt(Opt::WallpaperRotate) != 0, tb(|| flip(Opt::WallpaperRotate))).hint(t!("каждые 30 минут следующие обои из папки в topbar-wallpaper.txt; выключено по умолчанию", "the next picture from the folder in topbar-wallpaper.txt every 30 minutes; off by default", zh: "每 30 分钟换下一张（文件夹写在 topbar-wallpaper.txt），默认关", tw: "每 30 分鐘換下一張（資料夾寫在 topbar-wallpaper.txt），預設關", es: "la siguiente imagen de la carpeta cada 30 minutos; apagado por defecto", uk: "наступні шпалери з папки кожні 30 хвилин; вимкнено за замовчуванням")),
        toggle(t!("Свёрнутые окна отдельно", "Minimized windows stand alone", zh: "最小化窗口独立按钮", tw: "最小化視窗獨立按鈕", es: "Ventanas minimizadas aparte", uk: "Згорнуті вікна окремо"), crate::opt(Opt::MinThumbs) != 0, tb(|| { flip(Opt::MinThumbs); refresh_buttons(); })).hint(t!("каждое свёрнутое окно — своя кнопка, наведите для живого превью; выключено по умолчанию", "each minimized window gets its own button; hover for its live preview; off by default", zh: "每个最小化窗口一个独立按钮，悬停看实时缩略图，默认关", tw: "每個最小化視窗一個獨立按鈕，懸停看即時縮圖，預設關", es: "cada ventana minimizada tiene su botón; pasa el cursor para la vista previa; apagado por defecto", uk: "кожне згорнуте вікно має свою кнопку; наведіть для живого прев'ю; вимкнено за замовчуванням")),
        toggle(t!("Категории поиска Ctrl+1..4", "Search chips Ctrl+1..4", zh: "搜索分类 Ctrl+1~4", tw: "搜尋分類 Ctrl+1~4", es: "Categorías de búsqueda Ctrl+1..4", uk: "Категорії пошуку Ctrl+1..4"), crate::opt(Opt::SearchChips) != 0, tb(|| flip(Opt::SearchChips))).hint(t!("в поиске: Ctrl+1 всё, Ctrl+2 приложения, Ctrl+3 файлы, Ctrl+4 содержимое; выключено по умолчанию", "in search: Ctrl+1 all, Ctrl+2 apps, Ctrl+3 files, Ctrl+4 contents; off by default", zh: "搜索里 Ctrl+1 全部、Ctrl+2 应用、Ctrl+3 文件、Ctrl+4 内容，默认关", tw: "搜尋裡 Ctrl+1 全部、Ctrl+2 應用程式、Ctrl+3 檔案、Ctrl+4 內容，預設關", es: "en la búsqueda: Ctrl+1 todo, Ctrl+2 apps, Ctrl+3 archivos, Ctrl+4 contenido; apagado por defecto", uk: "у пошуку: Ctrl+1 усе, Ctrl+2 застосунки, Ctrl+3 файли, Ctrl+4 вміст; вимкнено за замовчуванням")),
        toggle(t!("Gmail: непрочитанные", "Gmail unread", zh: "Gmail 未读", tw: "Gmail 未讀", es: "Gmail sin leer", uk: "Gmail непрочитані"), crate::widgets::extras_enabled(0), tb(|| crate::widgets::extras_toggle(0))).hint(t!("нужен свой OAuth-токен в topbar-gmail.txt, нажмите на виджет; без него честно пишет «нужна настройка»", "needs your own OAuth token in topbar-gmail.txt, click the widget; without one it honestly says needs setup", zh: "需在 topbar-gmail.txt 填自己的 OAuth 令牌，点小部件打开；没填会明说需配置", tw: "需在 topbar-gmail.txt 填自己的 OAuth 權杖，按一下小工具開啟；沒填會明說需設定", es: "hace falta tu token OAuth en topbar-gmail.txt; sin él dice que falta configurar", uk: "потрібен власний OAuth-токен у topbar-gmail.txt; без нього чесно пише, що потрібне налаштування")),
        toggle(t!("Золото и серебро", "Gold and silver", zh: "金银价格", tw: "金銀價格", es: "Oro y plata", uk: "Золото і срібло"), crate::widgets::extras_enabled(1), tb(|| crate::widgets::extras_toggle(1))).hint(t!("спот-цены gold-api.com без ключа; валюта — в topbar-metals.txt", "spot prices from gold-api.com, no key; currency lives in topbar-metals.txt", zh: "gold-api.com 现货价，无需密钥；货币写在 topbar-metals.txt", tw: "gold-api.com 現貨價，無需金鑰；貨幣寫在 topbar-metals.txt", es: "precios spot de gold-api.com sin clave; moneda en topbar-metals.txt", uk: "спот-ціни gold-api.com без ключа; валюта — у topbar-metals.txt")),
        toggle(t!("Умный дом", "Smart home", zh: "智能家居", tw: "智慧家居", es: "Hogar inteligente", uk: "Розумний дім"), crate::widgets::extras_enabled(2), tb(|| crate::widgets::extras_toggle(2))).hint(t!("одна сущность Home Assistant; адрес, токен и сущность — в topbar-home.txt", "one Home Assistant entity; url, token and entity live in topbar-home.txt", zh: "显示一个 Home Assistant 实体；地址、令牌、实体写在 topbar-home.txt", tw: "顯示一個 Home Assistant 實體；位址、權杖、實體寫在 topbar-home.txt", es: "una entidad de Home Assistant; url, token y entidad en topbar-home.txt", uk: "одна сутність Home Assistant; адреса, токен і сутність — у topbar-home.txt")),
        toggle(t!("Notion", "Notion", zh: "Notion 条数", tw: "Notion 筆數", es: "Notion", uk: "Notion"), crate::widgets::extras_enabled(3), tb(|| crate::widgets::extras_toggle(3))).hint(t!("страниц в базе Notion; токен интеграции и id базы — в topbar-notion.txt", "pages in a Notion database; integration token and database id live in topbar-notion.txt", zh: "Notion 数据库条数；集成令牌和数据库 id 写在 topbar-notion.txt", tw: "Notion 資料庫筆數；整合權杖和資料庫 id 寫在 topbar-notion.txt", es: "páginas de una base de Notion; token e id en topbar-notion.txt", uk: "сторінок у базі Notion; токен інтеграції й id бази — у topbar-notion.txt")),
        toggle(t!("Каталог виджетов (100+)", "Widget catalog (100+)", zh: "小部件目录（100+ 可选）", tw: "小工具目錄（100+ 可選）", es: "Catálogo de widgets (100+)", uk: "Каталог віджетів (100+)"), crate::widgets::extras_enabled(4), tb(|| crate::widgets::extras_toggle(4))).hint(t!("выберите до четырёх показаний в topbar-widget-catalog.txt, нажмите на виджет", "pick up to four readings in topbar-widget-catalog.txt, click the widget", zh: "在 topbar-widget-catalog.txt 挑最多四项显示，点小部件打开清单", tw: "在 topbar-widget-catalog.txt 挑最多四項顯示，按一下小工具開啟清單", es: "elige hasta cuatro lecturas en topbar-widget-catalog.txt", uk: "виберіть до чотирьох показників у topbar-widget-catalog.txt")),
    ]
}

/// The top island's size and screen: the resting capsule and the expanded panel
/// sized on their own (always settable, defaults keep the old island), plus the
/// LiquidNotch-style Essential/Complete preset and display choice when the
/// optional liquid-island component is installed. Appended to the island section
/// by rows_extra; the settings search finds these rows by label and hint.
pub(super) unsafe fn form_rows() -> Vec<Row> {
    let installed = island::installed();
    let presets = [
        (0u32, t!("Своя", "Custom", zh: "自定义", tw: "自訂", es: "Personalizado", uk: "Власна").to_string()),
        (1, t!("Essential", "Essential", zh: "Essential 精简", tw: "Essential 精簡", es: "Essential", uk: "Essential").to_string()),
        (2, t!("Complete", "Complete", zh: "Complete 完整", tw: "Complete 完整", es: "Complete", uk: "Complete").to_string()),
    ];
    let capsule = island::CAPSULE_SIZES.map(|(id, percent)| (id, format!("{percent}%")));
    let panel = island::PANEL_SIZES.map(|(id, percent)| (id, format!("{percent}%")));
    let modes = [
        (0u32, t!("Монитор панели", "Bar's monitor", zh: "任务栏所在屏", tw: "工作列所在螢幕", es: "Monitor de la barra", uk: "Монітор панелі").to_string()),
        (1, t!("За указателем", "Follow the pointer", zh: "跟随鼠标", tw: "跟隨滑鼠", es: "Seguir el puntero", uk: "За вказівником").to_string()),
        (2, t!("Выбранный экран", "Chosen display", zh: "指定显示器", tw: "指定顯示器", es: "Pantalla elegida", uk: "Обраний екран").to_string()),
    ];
    // the picked display: one chip per monitor, lit only in chosen-display mode; picking one
    // switches to that mode, so the choice is never a dead setting
    let (mut devs, mut mons) = (Vec::new(), Vec::new());
    for (i, (dev, r, _)) in unsafe { crate::barmon::all() }.into_iter().enumerate() {
        devs.push(dev);
        mons.push((i as u32, tf!("Экран {} — {} × {}", "Display {} — {} × {}", zh: "显示器 {} — {} × {}", tw: "顯示器 {} — {} × {}", es: "Pantalla {} — {} × {}", uk: "Екран {} — {} × {}", i + 1, r[2] - r[0], r[3] - r[1])));
    }
    let cur = if crate::opt(Opt::IslandScreenMode) == 2 {
        island::screen_choice().and_then(|c| devs.iter().position(|d| crate::barmon::matches(d, &c))).map_or(u32::MAX, |i| i as u32)
    } else {
        u32::MAX
    };
    let mut v = vec![
        head(t!("Размер и экран верхнего острова", "Top island size & screen", zh: "顶部岛大小与屏幕", tw: "頂部島大小與螢幕", es: "Tamaño y pantalla de la isla superior", uk: "Розмір і екран верхнього острова")),
    ];
    if installed {
        v.push(choice(t!("Пресет острова", "Island preset", zh: "灵动岛预设", tw: "動態島預設", es: "Preajuste de la isla", uk: "Пресет острова"), &presets, crate::opt(Opt::IslandPreset), |v| {
            crate::apply_island_preset(v);
            island::update();
        }).hint(t!("Essential: тонкая черта и уведомления, без статистики, главной панели и кодов; Complete: часы, статистика, главная панель и коды. Ручное изменение любого из этих переключателей возвращает «Своя»", "Essential: a thin line and alerts, no stats, home panel or codes; Complete: clock pill, stats, home panel and codes. Changing any of those switches by hand goes back to Custom", zh: "Essential：细线+提醒，无统计/主页面板/验证码；Complete：时钟胶囊+统计+主页面板+验证码。手动改任一相关开关会自动变回自定义", tw: "Essential：細線+提醒，無統計/主頁面板/驗證碼；Complete：時鐘膠囊+統計+主頁面板+驗證碼。手動改任一相關開關會自動變回自訂", es: "Essential: línea fina y avisos; Complete: reloj, estadísticas, panel y códigos", uk: "Essential: тонка риска й сповіщення; Complete: годинник, статистика, панель і коди")));
    }
    v.push(choice(t!("Размер верхнего острова в покое", "Top island resting size", zh: "顶部岛空闲大小", tw: "頂部島閒置大小", es: "Tamaño de la isla superior en reposo", uk: "Розмір верхнього острова у спокої"), &capsule, crate::opt(Opt::IslandCapsuleSize), |v| {
            crate::set_opt(Opt::IslandCapsuleSize, v);
            island::update();
        }).hint(t!("только капсулы в покое; уведомления и раскрытая панель — своими размерами", "only the resting capsules; alerts and the expanded panel keep their own sizes", zh: "只改顶部岛空闲时的大小；提醒和展开面板各有自己的大小", tw: "只改頂部島閒置時的大小；提醒和展開面板各有自己的大小", es: "solo la isla superior en reposo", uk: "лише верхній острів у спокої")));
    v.push(choice(t!("Размер раскрытого верхнего острова", "Top island expanded size", zh: "顶部岛展开大小", tw: "頂部島展開大小", es: "Tamaño expandido de la isla superior", uk: "Розмір розкритого верхнього острова"), &panel, crate::opt(Opt::IslandPanelSize), |v| {
            crate::set_opt(Opt::IslandPanelSize, v);
            island::update();
        }).hint(t!("только раскрытая панель; наведите указатель на верхний край, чтобы увидеть", "only the expanded panel; rest the pointer on the top edge to see it", zh: "只改顶部岛展开后的大小；把鼠标停在屏幕顶部边缘即可看到", tw: "只改頂部島展開後的大小；把滑鼠停在螢幕頂端邊緣即可看到", es: "solo la isla superior expandida", uk: "лише розкритий верхній острів")));
    if installed {
        v.push(choice(t!("Экран острова", "Island screen", zh: "灵动岛所在屏幕", tw: "動態島所在螢幕", es: "Pantalla de la isla", uk: "Екран острова"), &modes, crate::opt(Opt::IslandScreenMode), |v| {
            crate::set_opt(Opt::IslandScreenMode, v);
            island::update();
        }).hint(t!("«За указателем»: прижмите указатель к верхнему краю другого экрана и подождите — остров переедет туда; выбранный экран отключён — остров временно на мониторе панели", "Follow: push the pointer against another screen's top edge and rest it there, the island moves over; a chosen display that is away leaves the island on the bar's monitor meanwhile", zh: "跟随鼠标：把鼠标推到另一块屏的顶部边缘停一下，岛才迁移过去；指定的显示器不在时，岛暂时回到任务栏所在屏", tw: "跟隨滑鼠：把滑鼠推到另一塊螢幕的頂端邊緣停一下，島才遷移過去；指定的顯示器不在時，島暫時回到工作列所在螢幕", es: "Seguir: empuja el puntero al borde superior de otra pantalla y espera", uk: "За вказівником: притисніть вказівник до верхнього краю іншого екрана й зачекайте")));
    } else {
        v.push(Row::new(t!("Пресеты Essential/Complete, следование за указателем и выбор экрана — необязательный компонент LiquidNotch Island: установите его в WinRust (liquid-island), и эти настройки появятся здесь", "The Essential/Complete presets, follow-the-pointer and the display choice are the optional LiquidNotch Island component: install it in WinRust (liquid-island) and those settings appear here", zh: "Essential/Complete 预设、跟随鼠标和指定显示器属于可选组件 LiquidNotch Island：在 WinRust 里安装 liquid-island 后，这些设置会出现在这里", tw: "Essential/Complete 預設、跟隨滑鼠和指定顯示器屬於可選元件 LiquidNotch Island：在 WinRust 裡安裝 liquid-island 後，這些設定會出現在這裡", es: "Componente opcional LiquidNotch Island: instálalo en WinRust (liquid-island)", uk: "Необов'язковий компонент LiquidNotch Island: встановіть його у WinRust (liquid-island)"), Kind::Note, |_| {}));
    }
    if installed && !mons.is_empty() {
        v.push(choice(t!("Выбранный экран острова", "Chosen island display", zh: "指定灵动岛显示器", tw: "指定動態島顯示器", es: "Pantalla elegida de la isla", uk: "Обраний екран острова"), &mons, cur, move |v| {
            let dev = devs.get(v as usize).cloned().unwrap_or_default();
            if island::set_screen_choice(&dev) {
                crate::set_opt(Opt::IslandScreenMode, 2);
            } else {
                island::toast(t!("Не удалось сохранить выбранный экран: после перезапуска остров вернётся на монитор панели", "Could not save the chosen display: after a restart the island returns to the bar's monitor", zh: "指定显示器保存失败，重启后岛会回到任务栏所在屏", tw: "指定顯示器儲存失敗，重新啟動後島會回到工作列所在螢幕", es: "No se pudo guardar la pantalla elegida", uk: "Не вдалося зберегти обраний екран"));
            }
            island::update();
        }).hint(t!("выбор сразу включает режим «Выбранный экран» и запоминается по самому дисплею, а не по его номеру", "picking one switches to Chosen display at once and is remembered by the display itself, not its number", zh: "选了立刻切到指定显示器模式，并按显示器本身记住、不是按编号", tw: "選了立刻切到指定顯示器模式，並按顯示器本身記住、不是按編號", es: "elegir activa el modo al momento", uk: "вибір одразу вмикає режим обраного екрана")));
    }
    v
}
