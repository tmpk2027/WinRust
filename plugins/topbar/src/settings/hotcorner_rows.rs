//! Bar settings: the hot corners (the pointer resting in a screen corner runs an action), shown at
//! the end of the Windows section. The chips are drawn by the settings window itself, in its accent
//! colour like every other choice here, so the rows follow the current look (Colour glow included).

use super::*;

/// The actions a corner can run, in stored-number order (hotcorner::Action). Short names: seven
/// chips share the row with its label, and the drawing shrinks them rather than pushing it out.
fn actions() -> [(u32, String); 7] {
    [
        (0, t!("Ничего", "Off", ja: "オフ", pt: "Desligado", zh: "无", es: "Apagado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "無", ko: "끄기", uk: "Вимкнено").to_string()),
        (1, t!("Рабочий стол", "Desktop", ja: "デスクトップ", pt: "Área de trabalho", zh: "显示桌面", es: "Escritorio", de: "Desktop", fr: "Bureau", tr: "Masaüstü", tw: "顯示桌面", ko: "바탕 화면", uk: "Робочий стіл").to_string()),
        (2, t!("Задачи", "Task View", ja: "タスク ビュー", pt: "Visão de Tarefas", zh: "任务视图", es: "Vista de tareas", de: "Taskansicht", fr: "Affichage des tâches", tr: "Görev Görünümü", tw: "工作檢視", ko: "작업 보기", uk: "Подання завдань").to_string()),
        (3, t!("Блокировка", "Lock", ja: "ロック", pt: "Bloquear", zh: "锁屏", es: "Bloquear", de: "Sperren", fr: "Verrouiller", tr: "Kilitle", tw: "鎖定", ko: "잠금", uk: "Блокування").to_string()),
        (4, t!("Снимок", "Snip", ja: "切り取り", pt: "Recorte", zh: "截图", es: "Recorte", de: "Ausschnitt", fr: "Capture", tr: "Ekran alıntısı", tw: "螢幕擷取", ko: "캡처", uk: "Знімок").to_string()),
        (5, t!("Пуск", "Start", ja: "スタート", pt: "Iniciar", zh: "开始菜单", es: "Inicio", de: "Start", fr: "Démarrer", tr: "Başlat", tw: "開始功能表", ko: "시작", uk: "Пуск").to_string()),
        (6, t!("Быстрые настройки", "Quick settings", ja: "クイック設定", pt: "Configurações rápidas", zh: "快捷设置", es: "Ajustes rápidos", de: "Schnelleinstellungen", fr: "Paramètres rapides", tr: "Hızlı ayarlar", tw: "快速設定", ko: "빠른 설정", uk: "Швидкі параметри").to_string()),
    ]
}

pub(super) fn rows() -> Vec<Row> {
    let acts = actions();
    let corners = [
        (Opt::HotCornerTL, t!("Левый верхний угол", "Top-left corner", ja: "左上の角", pt: "Canto superior esquerdo", zh: "左上角", es: "Esquina superior izquierda", de: "Obere linke Ecke", fr: "Coin supérieur gauche", tr: "Sol üst köşe", tw: "左上角", ko: "왼쪽 위 모서리", uk: "Лівий верхній кут")),
        (Opt::HotCornerTR, t!("Правый верхний угол", "Top-right corner", ja: "右上の角", pt: "Canto superior direito", zh: "右上角", es: "Esquina superior derecha", de: "Obere rechte Ecke", fr: "Coin supérieur droit", tr: "Sağ üst köşe", tw: "右上角", ko: "오른쪽 위 모서리", uk: "Правий верхній кут")),
        (Opt::HotCornerBL, t!("Левый нижний угол", "Bottom-left corner", ja: "左下の角", pt: "Canto inferior esquerdo", zh: "左下角", es: "Esquina inferior izquierda", de: "Untere linke Ecke", fr: "Coin inférieur gauche", tr: "Sol alt köşe", tw: "左下角", ko: "왼쪽 아래 모서리", uk: "Лівий нижній кут")),
        (Opt::HotCornerBR, t!("Правый нижний угол", "Bottom-right corner", ja: "右下の角", pt: "Canto inferior direito", zh: "右下角", es: "Esquina inferior derecha", de: "Untere rechte Ecke", fr: "Coin inférieur droit", tr: "Sağ alt köşe", tw: "右下角", ko: "오른쪽 아래 모서리", uk: "Правий нижній кут")),
    ];
    let mut v = vec![
        head(t!("Горячие углы экрана", "Hot corners", ja: "ホットコーナー", pt: "Cantos ativos", zh: "屏幕触发角", es: "Esquinas activas", de: "Aktive Ecken", fr: "Coins actifs", tr: "Etkin köşeler", tw: "螢幕觸發角", ko: "핫 코너", uk: "Гарячі кути екрана")),
        Row::new(t!("Указатель, задержавшийся в углу экрана, выполняет выбранное действие. Действует на каждом мониторе; по умолчанию все углы выключены. Угол не срабатывает поверх полноэкранных приложений и во время перетаскивания.", "Resting the pointer in a screen corner runs the chosen action, on every monitor. All corners are off by default, and a corner never acts over a full-screen app or during a drag.", ja: "画面の角にポインターを置くと、選んだ動作を実行します。すべてのモニターで有効で、既定ではすべてオフです。全画面アプリの上やドラッグ中は動作しません。", pt: "Manter o ponteiro num canto da tela executa a ação escolhida, em todos os monitores. Todos os cantos vêm desligados e um canto nunca age sobre um app em tela cheia nem durante um arrasto.", zh: "把鼠标停在屏幕角落一小会儿，就会执行选好的动作，每个显示器都一样。默认四角全关；全屏应用（游戏、视频）里和拖拽时不会触发。", es: "Dejar el puntero en una esquina de la pantalla ejecuta la acción elegida, en todos los monitores. Todas las esquinas están apagadas por defecto y nunca actúan sobre una app en pantalla completa ni durante un arrastre.", de: "Den Zeiger in einer Bildschirmecke ruhen zu lassen, führt die gewählte Aktion aus, auf jedem Monitor. Alle Ecken sind standardmäßig aus und wirken nie über einer Vollbild-App oder während eines Ziehens.", fr: "Laisser le pointeur dans un coin de l’écran exécute l’action choisie, sur chaque moniteur. Tous les coins sont désactivés par défaut et n’agissent jamais sur une app en plein écran ni pendant un glissement.", tr: "İşaretçiyi ekran köşesinde bekletmek, seçilen eylemi her monitörde çalıştırır. Tüm köşeler varsayılan olarak kapalıdır; tam ekran uygulamada ve sürükleme sırasında çalışmaz.", tw: "把滑鼠停在螢幕角落一小會兒，就會執行選好的動作，每個顯示器都一樣。預設四角全關；全螢幕應用程式（遊戲、影片）裡和拖曳時不會觸發。", ko: "화면 모서리에 포인터를 올려 두면 선택한 동작이 모든 모니터에서 실행됩니다. 기본적으로 모든 모서리가 꺼져 있으며, 전체 화면 앱 위나 드래그 중에는 동작하지 않습니다.", uk: "Вказівник, що затримався в куті екрана, виконує вибрану дію на кожному моніторі. За замовчуванням усі кути вимкнено; кут не діє поверх повноекранних програм і під час перетягування."), Kind::Note, |_| {}),
    ];
    for (o, label) in corners {
        v.push(choice(label, &acts, crate::hotcorner::Action::from_opt(crate::opt(o)) as u32, move |val| {
            crate::set_opt(o, val);
            crate::hotcorner::sync_bar();
        }));
    }
    let delays = [0u32, 1, 2, 3].map(|i| {
        let ms = crate::hotcorner::delay_ms(i);
        (i, tf!("{ms} мс", "{ms} ms", ja: "{ms} ミリ秒", pt: "{ms} ms", zh: "{ms} 毫秒", es: "{ms} ms", de: "{ms} ms", fr: "{ms} ms", tr: "{ms} ms", tw: "{ms} 毫秒", ko: "{ms}밀리초", uk: "{ms} мс"))
    });
    v.push(choice(t!("Сколько держать указатель в углу", "How long to rest in the corner", ja: "角に置く時間", pt: "Tempo no canto", zh: "在角落停留多久才触发", es: "Cuánto esperar en la esquina", de: "Verweilzeit in der Ecke", fr: "Temps d’attente dans le coin", tr: "Köşede bekleme süresi", tw: "在角落停留多久才觸發", ko: "모서리에 머무는 시간", uk: "Скільки тримати вказівник у куті"), &delays, crate::opt(Opt::HotCornerDelay).min(3), |val| crate::set_opt(Opt::HotCornerDelay, val))
        .hint(t!("короче — быстрее, но легче задеть случайно", "shorter is quicker, but easier to trigger by accident", ja: "短いほど速く、誤って触れやすくなります", pt: "mais curto é mais rápido, mas dispara sem querer com mais facilidade", zh: "越短触发越快，也越容易误触", es: "más corto es más rápido, pero se activa sin querer con más facilidad", de: "kürzer ist schneller, löst aber leichter versehentlich aus", fr: "plus court va plus vite, mais se déclenche plus facilement par accident", tr: "kısa süre daha hızlıdır ama yanlışlıkla tetiklenmesi kolaydır", tw: "越短觸發越快，也越容易誤觸", ko: "짧을수록 빠르지만 실수로 실행되기 쉽습니다", uk: "коротше — швидше, але легше зачепити випадково")));
    v
}
