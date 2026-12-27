//! Hot corners, mirrored from the bar's own settings (`plugins/topbar/src/settings/hotcorner_rows.rs`):
//! the pointer resting in a screen corner runs an action, one choice per corner plus the dwell time.
//! The same %APPDATA% files topbar reads (`Opt::HotCornerTL/TR/BL/BR/HotCornerDelay`), written through
//! `write_opt`, whose reload message makes topbar re-read every option; its one-second tick then starts
//! or stops the corner poll (`hotcorner::sync`). One shared store, so either settings window edits the
//! same setting and they cannot disagree. Labels and action names match the bar's rows word for word.

use super::sections::{ch, ch_h};
use super::{read_opt, write_opt};
use crate::*;

/// `Op::BarOpt` ids: 28..=31 the corners in topbar's order, 32 the dwell.
pub(super) const FIRST: u8 = 28;
pub(super) const LAST: u8 = FIRST + 4;
const FILES: [&str; 5] = ["topbar-hot-corner-tl.txt", "topbar-hot-corner-tr.txt", "topbar-hot-corner-bl.txt", "topbar-hot-corner-br.txt", "topbar-hot-corner-delay.txt"];
/// Dwell by stored choice, as in topbar's `hotcorner::delay_ms`: 0 normal (the default), 1 short, 2 long, 3 longest.
const DELAY_MS: [u64; 4] = [350, 150, 650, 1100];

fn file(id: u8) -> Option<&'static str> {
    FILES.get(id.checked_sub(FIRST)? as usize).copied()
}

/// The stored action number as a list index: anything past the last action is Off, as `hotcorner::Action::from_opt` reads it.
fn action_index(stored: u32) -> usize {
    if stored <= 6 { stored as usize } else { 0 }
}

fn delay_index(stored: u32) -> usize {
    stored.min(3) as usize
}

fn delay_ms(choice: usize) -> u64 {
    DELAY_MS[choice.min(3)]
}

/// The actions a corner can run, in stored-number order (`hotcorner::Action`): the bar's own short names.
fn actions() -> Vec<String> {
    vec![
        t!("Ничего", "Off", ja: "オフ", pt: "Desligado", zh: "无", es: "Apagado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "無", ko: "끄기", uk: "Вимкнено").into(),
        t!("Рабочий стол", "Desktop", ja: "デスクトップ", pt: "Área de trabalho", zh: "显示桌面", es: "Escritorio", de: "Desktop", fr: "Bureau", tr: "Masaüstü", tw: "顯示桌面", ko: "바탕 화면", uk: "Робочий стіл").into(),
        t!("Задачи", "Task View", ja: "タスク ビュー", pt: "Visão de Tarefas", zh: "任务视图", es: "Vista de tareas", de: "Taskansicht", fr: "Affichage des tâches", tr: "Görev Görünümü", tw: "工作檢視", ko: "작업 보기", uk: "Подання завдань").into(),
        t!("Блокировка", "Lock", ja: "ロック", pt: "Bloquear", zh: "锁屏", es: "Bloquear", de: "Sperren", fr: "Verrouiller", tr: "Kilitle", tw: "鎖定", ko: "잠금", uk: "Блокування").into(),
        t!("Снимок", "Snip", ja: "切り取り", pt: "Recorte", zh: "截图", es: "Recorte", de: "Ausschnitt", fr: "Capture", tr: "Ekran alıntısı", tw: "螢幕擷取", ko: "캡처", uk: "Знімок").into(),
        t!("Пуск", "Start", ja: "スタート", pt: "Iniciar", zh: "开始菜单", es: "Inicio", de: "Start", fr: "Démarrer", tr: "Başlat", tw: "開始功能表", ko: "시작", uk: "Пуск").into(),
        t!("Быстрые настройки", "Quick settings", ja: "クイック設定", pt: "Configurações rápidas", zh: "快捷设置", es: "Ajustes rápidos", de: "Schnelleinstellungen", fr: "Paramètres rapides", tr: "Hızlı ayarlar", tw: "快速設定", ko: "빠른 설정", uk: "Швидкі параметри").into(),
    ]
}

pub(super) fn choices(id: u8) -> (Vec<String>, Option<usize>) {
    let Some(f) = file(id) else { return (vec![], None) };
    if id == LAST {
        let names = (0..4).map(|i| {
            let ms = delay_ms(i);
            tf!("{ms} мс", "{ms} ms", ja: "{ms} ミリ秒", pt: "{ms} ms", zh: "{ms} 毫秒", es: "{ms} ms", de: "{ms} ms", fr: "{ms} ms", tr: "{ms} ms", tw: "{ms} 毫秒", ko: "{ms}밀리초", uk: "{ms} мс")
        }).collect();
        (names, Some(delay_index(read_opt(f))))
    } else {
        (actions(), Some(action_index(read_opt(f))))
    }
}

pub(super) fn choose(id: u8, i: usize) {
    if let Some(f) = file(id) {
        // The list order is the stored number; 0 (Off, or the normal dwell) deletes the file, as topbar's own rows write it.
        write_opt(f, i.min(if id == LAST { 3 } else { 6 }) as u32, 0);
    }
}

pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row::Header(t!("Горячие углы экрана", "Hot corners", ja: "ホットコーナー", pt: "Cantos ativos", zh: "屏幕触发角", es: "Esquinas activas", de: "Aktive Ecken", fr: "Coins actifs", tr: "Etkin köşeler", tw: "螢幕觸發角", ko: "핫 코너", uk: "Гарячі кути екрана").into()),
        ch_h::<28>(t!("Левый верхний угол", "Top-left corner", ja: "左上の角", pt: "Canto superior esquerdo", zh: "左上角", es: "Esquina superior izquierda", de: "Obere linke Ecke", fr: "Coin supérieur gauche", tr: "Sol üst köşe", tw: "左上角", ko: "왼쪽 위 모서리", uk: "Лівий верхній кут"),
            t!("Указатель, задержавшийся в углу, выполняет действие; по умолчанию выключено", "Resting the pointer in the corner runs the action; off by default", ja: "角にポインターを置くと動作を実行します。既定ではオフです", pt: "Manter o ponteiro no canto executa a ação; desligado por padrão", zh: "把鼠标停在角落一小会儿就会执行；默认关闭", es: "Dejar el puntero en la esquina ejecuta la acción; apagado por defecto", de: "Den Zeiger in der Ecke ruhen zu lassen, führt die Aktion aus; standardmäßig aus", fr: "Laisser le pointeur dans le coin exécute l’action ; désactivé par défaut", tr: "İşaretçiyi köşede bekletmek eylemi çalıştırır; varsayılan olarak kapalı", tw: "把滑鼠停在角落一小會兒就會執行；預設關閉", ko: "모서리에 포인터를 올려 두면 동작이 실행됩니다. 기본값은 꺼짐입니다", uk: "Вказівник, що затримався в куті, виконує дію; за замовчуванням вимкнено")),
        ch::<29>(t!("Правый верхний угол", "Top-right corner", ja: "右上の角", pt: "Canto superior direito", zh: "右上角", es: "Esquina superior derecha", de: "Obere rechte Ecke", fr: "Coin supérieur droit", tr: "Sağ üst köşe", tw: "右上角", ko: "오른쪽 위 모서리", uk: "Правий верхній кут")),
        ch::<30>(t!("Левый нижний угол", "Bottom-left corner", ja: "左下の角", pt: "Canto inferior esquerdo", zh: "左下角", es: "Esquina inferior izquierda", de: "Untere linke Ecke", fr: "Coin inférieur gauche", tr: "Sol alt köşe", tw: "左下角", ko: "왼쪽 아래 모서리", uk: "Лівий нижній кут")),
        ch::<31>(t!("Правый нижний угол", "Bottom-right corner", ja: "右下の角", pt: "Canto inferior direito", zh: "右下角", es: "Esquina inferior derecha", de: "Untere rechte Ecke", fr: "Coin inférieur droit", tr: "Sağ alt köşe", tw: "右下角", ko: "오른쪽 아래 모서리", uk: "Правий нижній кут")),
        ch_h::<32>(t!("Сколько держать указатель в углу", "How long to rest in the corner", ja: "角に置く時間", pt: "Tempo no canto", zh: "在角落停留多久才触发", es: "Cuánto esperar en la esquina", de: "Verweilzeit in der Ecke", fr: "Temps d’attente dans le coin", tr: "Köşede bekleme süresi", tw: "在角落停留多久才觸發", ko: "모서리에 머무는 시간", uk: "Скільки тримати вказівник у куті"),
            t!("короче — быстрее, но легче задеть случайно", "shorter is quicker, but easier to trigger by accident", ja: "短いほど速く、誤って触れやすくなります", pt: "mais curto é mais rápido, mas dispara sem querer com mais facilidade", zh: "越短触发越快，也越容易误触", es: "más corto es más rápido, pero se activa sin querer con más facilidad", de: "kürzer ist schneller, löst aber leichter versehentlich aus", fr: "plus court va plus vite, mais se déclenche plus facilement par accident", tr: "kısa süre daha hızlıdır ama yanlışlıkla tetiklenmesi kolaydır", tw: "越短觸發越快，也越容易誤觸", ko: "짧을수록 빠르지만 실수로 실행되기 쉽습니다", uk: "коротше — швидше, але легше зачепити випадково")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_map_to_the_files_topbar_reads() {
        assert_eq!(file(28), Some("topbar-hot-corner-tl.txt"));
        assert_eq!(file(29), Some("topbar-hot-corner-tr.txt"));
        assert_eq!(file(30), Some("topbar-hot-corner-bl.txt"));
        assert_eq!(file(31), Some("topbar-hot-corner-br.txt"));
        assert_eq!(file(32), Some("topbar-hot-corner-delay.txt"));
        assert_eq!(file(27), None);
        assert_eq!(file(33), None);
        assert_eq!(FILES.iter().collect::<std::collections::HashSet<_>>().len(), FILES.len());
    }

    #[test]
    fn stored_values_read_as_topbar_reads_them() {
        // Action numbers round-trip; a hand-edited file past the last action is Off, never a stray index.
        for v in 0..=6 { assert_eq!(action_index(v), v as usize); }
        assert_eq!(action_index(7), 0);
        assert_eq!(action_index(u32::MAX), 0);
        assert_eq!(actions().len(), 7);
        // The dwell clamps to the longest, and the default is a rest, not a pass-through.
        assert_eq!(delay_index(0), 0);
        assert_eq!(delay_index(3), 3);
        assert_eq!(delay_index(u32::MAX), 3);
        assert_eq!(delay_ms(0), 350);
        assert!(delay_ms(1) < delay_ms(0) && delay_ms(0) < delay_ms(2) && delay_ms(2) < delay_ms(3));
        assert_eq!(delay_ms(99), delay_ms(3));
    }

    #[test]
    fn rows_cover_each_corner_and_the_dwell_once() {
        let mut ids = Vec::new();
        for row in rows() {
            let item = if let Row::Hint(inner, _) = row { *inner } else { row };
            match item {
                Row::Cycle(_, _, Op::BarOpt(id)) => ids.push(id),
                Row::Header(_) => {}
                _ => panic!("unexpected row"),
            }
        }
        assert_eq!(ids, vec![28, 29, 30, 31, 32]);
    }
}
