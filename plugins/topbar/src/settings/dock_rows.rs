//! Bar settings rows: the Dock / islands / taskbar mode choice and, in Dock mode, the
//! Dock's own position, hiding, magnification, Recycle Bin entry, size and opacity.
//! Every row writes the same shared setting the other sections use (style, side, autohide,
//! bar size, opacity), so the sections can never disagree; the mode itself is read back
//! from the style in effect.

use super::*;

fn saved(ok: bool) {
    if !ok {
        crate::island::toast(t!("Не удалось сохранить настройку", "Could not save the setting", zh: "设置保存失败", tw: "設定儲存失敗", es: "No se pudo guardar el ajuste", uk: "Не вдалося зберегти налаштування"));
    }
    crate::dragbar::forget(); // a dragged spot from the old mode must not skew the new one
    refresh_buttons();
    unsafe { second::invalidate(); relook(true); }
}

pub(super) unsafe fn dock_rows() -> Vec<Row> {
    use i18n::style::{self as st, BarMode};
    let modes: Vec<_> = st::BAR_MODES.into_iter().map(|m| (m, m.title().to_string())).collect();
    let mut v = vec![
        head(t!("Режим панели", "Bar mode", zh: "任务栏模式", tw: "工作列模式", es: "Modo de la barra", uk: "Режим панелі", ja: "バーのモード", pt: "Modo da barra", fr: "Mode de la barre", de: "Leistenmodus", tr: "Çubuk modu", ko: "작업 표시줄 모드")),
        choice(t!("Dock, острова или панель задач", "Dock, islands or taskbar", zh: "Dock、岛或任务栏", tw: "Dock、島或工作列", es: "Dock, islas o barra de tareas", uk: "Dock, острови чи панель завдань", ja: "Dock、島、タスクバー", pt: "Dock, ilhas ou barra de tarefas", fr: "Dock, îlots ou barre des tâches", de: "Dock, Inseln oder Taskleiste", tr: "Dock, adalar veya görev çubuğu", ko: "Dock, 섬 또는 작업 표시줄"), &modes, st::bar_mode(), |m| {
            saved(st::try_set_bar_mode(m).is_ok() && st::bar_mode() == m);
        }).hint(t!("Сразу применяется и запоминается; у каждого режима свой вид, возврат восстанавливает его. Dock: внизу — полка как в macOS, слева или справа — вертикальный Dock", "Applies at once and is remembered; each mode keeps its own look, switching back restores it. Dock: a macOS-style shelf at the bottom, a vertical dock on the left or right", zh: "立即生效并记住；每种模式保留自己的样式，切回来自动恢复。Dock 在底部是 macOS 式货架，在左/右侧是竖排 Dock", tw: "立即生效並記住；每種模式保留自己的樣式，切回來自動恢復。Dock 在底部是 macOS 式貨架，在左/右側是直向 Dock", es: "Se aplica al instante y se recuerda; cada modo guarda su aspecto. Dock: estante estilo macOS abajo, dock vertical a izquierda o derecha", uk: "Застосовується одразу й запам’ятовується; кожен режим має свій вигляд. Dock: внизу — полиця як у macOS, ліворуч чи праворуч — вертикальний Dock")),
    ];
    if st::bar_mode() != BarMode::Dock {
        return v;
    }
    let sides: Vec<_> = st::DOCK_SIDES.into_iter().map(|s| (s, side_name(s).to_string())).collect();
    let sizes: Vec<_> = st::BAR_SIZES.iter().map(|&n| (n, size_name(n).to_string())).collect();
    let opacities: Vec<_> = st::OPACITIES.into_iter().map(|n| (n, pct(n))).collect();
    v.extend([
        head("Dock"),
        choice(t!("Положение Dock", "Dock position", zh: "Dock 位置", tw: "Dock 位置", es: "Posición del Dock", uk: "Положення Dock", ja: "Dock の位置", pt: "Posição do Dock", fr: "Position du Dock", de: "Dock-Position", tr: "Dock konumu", ko: "Dock 위치"), &sides, st::dock_side_of(BarMode::Dock, st::side()), |s| {
            saved(st::try_set_side(s).is_ok() && st::side() == s);
        }),
        choice(t!("Прятать Dock, пока он не нужен", "Hide the Dock until needed", zh: "不用时隐藏 Dock", tw: "不使用時自動隱藏 Dock", es: "Ocultar el Dock hasta que haga falta", uk: "Ховати Dock, доки він не потрібен", ja: "必要なときだけ Dock を表示", pt: "Esconder o Dock até ser necessário", fr: "Masquer le Dock jusqu’à ce qu’il soit nécessaire", de: "Dock ausblenden, bis es gebraucht wird", tr: "Gerekene kadar Dock'u gizle", ko: "필요할 때까지 Dock 숨기기"), &[
            (st::AutoHide::Off, t!("Нет", "Off", zh: "关闭", tw: "關閉", es: "No", uk: "Вимк.", ja: "オフ", pt: "Não", fr: "Non", de: "Aus", tr: "Kapalı", ko: "끔").to_string()),
            (st::AutoHide::Smart, t!("Когда открыто приложение", "When an app is open", zh: "打开应用时", tw: "開啟應用程式時", es: "Con una app abierta", uk: "Коли відкрито застосунок", ja: "アプリを開いたとき", pt: "Com app aberto", fr: "Quand une app est ouverte", de: "Bei offener App", tr: "Uygulama açıkken", ko: "앱이 열렸을 때").to_string()),
            (st::AutoHide::Always, t!("Всегда", "Always", zh: "始终", tw: "一律", es: "Siempre", uk: "Завжди", ja: "常に", pt: "Sempre", fr: "Toujours", de: "Immer", tr: "Her zaman", ko: "항상").to_string()),
        ], st::autohide_mode(), |m| saved(st::try_set_autohide_mode(m).is_ok() && st::autohide_mode() == m)),
        toggle(t!("Увеличивать значки под курсором", "Magnify icons under the pointer", zh: "悬停放大图标", tw: "游標懸停放大圖示", es: "Ampliar los iconos bajo el puntero", uk: "Збільшувати значки під курсором", ja: "ポインターの下のアイコンを拡大", pt: "Ampliar os ícones sob o ponteiro", fr: "Agrandir les icônes sous le pointeur", de: "Symbole unter dem Zeiger vergrößern", tr: "İmlecin altındaki simgeleri büyüt", ko: "포인터 아래 아이콘 확대"), st::dock_magnify_on(), || {
            saved(st::try_set_dock_magnify(!st::dock_magnify_on()).is_ok());
        }).hint(t!("Значок под курсором — в полтора раза, соседи меньше; закреплённые приложения отделены от запущенных разделителем", "The icon under the pointer grows to one and a half times, its neighbours less; pinned apps are separated from running ones by a divider", zh: "光标下的图标放大到 1.5 倍，相邻图标放大较少；固定应用与运行中的应用之间有分隔线", tw: "游標下的圖示放大到 1.5 倍，相鄰圖示放大較少；固定應用程式與執行中的應用程式之間有分隔線", es: "El icono bajo el puntero crece a una vez y media, los vecinos menos; las apps fijadas se separan de las abiertas con un divisor", uk: "Значок під курсором — у півтора раза, сусіди менше; закріплені застосунки відділені від запущених роздільником")),
        toggle(t!("Корзина в Dock", "Recycle Bin in the Dock", zh: "Dock 显示回收站", tw: "Dock 顯示資源回收筒", es: "Papelera en el Dock", uk: "Кошик у Dock", ja: "Dock にごみ箱", pt: "Lixeira no Dock", fr: "Corbeille dans le Dock", de: "Papierkorb im Dock", tr: "Dock'ta Geri Dönüşüm Kutusu", ko: "Dock에 휴지통"), crate::opt(Opt::RecycleBin) != 0, || {
            flip(Opt::RecycleBin);
            saved(true);
        }).hint(t!("Пуск всегда в Dock; корзина — по желанию, рядом с поиском и представлением задач", "Start is always in the Dock; the Recycle Bin is optional, next to Search and Task View", zh: "开始入口一直在 Dock 里；回收站可选，位于搜索和任务视图旁", tw: "開始入口一直在 Dock 裡；資源回收筒可選，位於搜尋和工作檢視旁", es: "Inicio siempre está en el Dock; la Papelera es opcional, junto a Buscar y Vista de tareas", uk: "Пуск завжди в Dock; кошик — за бажанням, поруч із пошуком і поданням завдань")),
        toggle(t!("Динамический остров рядом с Dock", "Dynamic Island alongside the Dock", zh: "灵动岛与 Dock 共存", tw: "靈動島與 Dock 共存", es: "Isla dinámica junto al Dock", uk: "Динамічний острів поруч із Dock"), crate::opt_smooth(Opt::Island), || {
            flip(Opt::Island);
            saved(true);
        }).hint(t!("Внизу Dock, вверху остров: уведомления, громкость и медиа — в острове, приложения — в Dock; одна система, а не две программы", "Dock at the bottom, island at the top: notifications, volume and media in the island, apps in the Dock; one system, not two programs", zh: "底部 Dock、顶部灵动岛：通知/音量/媒体在岛上，应用在 Dock 里，一套系统不是两个程序", tw: "底部 Dock、頂部靈動島：通知/音量/媒體在島上，應用程式在 Dock 裡，一套系統不是兩個程式", es: "Dock abajo, isla arriba: notificaciones, volumen y medios en la isla, apps en el Dock", uk: "Dock внизу, острів угорі: сповіщення, гучність і медіа — в острові, застосунки — в Dock")),
        toggle(t!("Медиа-капсула в Dock", "Media capsule in the Dock", zh: "Dock 媒体小胶囊", tw: "Dock 媒體小膠囊", es: "Cápsula multimedia en el Dock", uk: "Медіа-капсула в Dock"), crate::opt(Opt::MusicWidget) != 0, || {
            flip(Opt::MusicWidget);
            saved(true);
        }).hint(t!("Что играет — маленькой капсулой среди значков Dock, щелчок открывает управление", "What is playing, as a small capsule among the Dock icons; a click opens the controls", zh: "正在播放的内容以小胶囊并入 Dock 图标之间，点击打开控制", tw: "正在播放的內容以小膠囊併入 Dock 圖示之間，點按開啟控制", es: "Lo que suena, como cápsula entre los iconos del Dock; un clic abre los controles", uk: "Що грає — маленькою капсулою серед значків Dock, клацання відкриває керування")),
        choice(t!("Размер Dock", "Dock size", zh: "Dock 大小", tw: "Dock 大小", es: "Tamaño del Dock", uk: "Розмір Dock", ja: "Dock のサイズ", pt: "Tamanho do Dock", fr: "Taille du Dock", de: "Dock-Größe", tr: "Dock boyutu", ko: "Dock 크기"), &sizes, st::bar_size(), |n| {
            saved(st::try_set_bar_size(n).is_ok() && st::bar_size() == n);
        }),
        choice(t!("Непрозрачность Dock", "Dock opacity", zh: "Dock 不透明度", tw: "Dock 不透明度", es: "Opacidad del Dock", uk: "Непрозорість Dock", ja: "Dock の不透明度", pt: "Opacidade do Dock", fr: "Opacité du Dock", de: "Deckkraft des Docks", tr: "Dock opaklığı", ko: "Dock 불투명도"), &opacities, st::bar_opacity(), |n| {
            saved(st::try_set_bar_opacity(n).is_ok() && st::bar_opacity() == n);
        }),
    ]);
    v
}
