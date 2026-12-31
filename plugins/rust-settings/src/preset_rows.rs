//! "My presets" rows on Personalization: three saved looks (`Op::Look(20..=22)`), each row
//! opening apply / save-over / clear over `winrust_common::style` presets.
use crate::*;
use winrust_common::style::{self as st, SIDES};

/// "My presets": three saved looks (`Op::Look(20..=22)`), each row opening apply / save-over /
/// clear. A preset holds the style, island alignment and size, bar edge, auto-hide, sizes,
/// opacity, alignment, corners, icon variant, floating, own colours and the pinned-apps order
/// list; applying writes them all back through the same setters as the rows above.
pub(crate) fn rows() -> Vec<Row> {
    let mut rows = vec![Row::Header(t!("Мои пресеты", "My presets", zh: "我的方案", tw: "我的方案", es: "Mis ajustes guardados", uk: "Мої пресети").into())];
    for slot in 0..st::PRESET_SLOTS {
        let label = match slot {
            0 => t!("Пресет 1", "Preset 1", zh: "方案 1", tw: "方案 1", es: "Ajuste 1", uk: "Пресет 1"),
            1 => t!("Пресет 2", "Preset 2", zh: "方案 2", tw: "方案 2", es: "Ajuste 2", uk: "Пресет 2"),
            _ => t!("Пресет 3", "Preset 3", zh: "方案 3", tw: "方案 3", es: "Ajuste 3", uk: "Пресет 3"),
        };
        let row = match slot {
            0 => Row::Cycle(label.into(), crate::look::value::<20>, Op::Look(20)),
            1 => Row::Cycle(label.into(), crate::look::value::<21>, Op::Look(21)),
            _ => Row::Cycle(label.into(), crate::look::value::<22>, Op::Look(22)),
        };
        rows.push(if slot == 0 {
            Row::Hint(Box::new(row), t!("Сохраняет стиль, острова, положение и поведение панели, свои цвета и порядок закреплённых программ; применение возвращает всё это разом", "Saves the style, islands, bar position and behavior, your colors and the pinned-apps order; applying brings it all back at once", zh: "保存风格、岛对齐与大小、任务栏位置/自动隐藏等外观、自定义颜色和固定应用顺序，随时一键切回", tw: "儲存風格、島對齊與大小、工作列位置/自動隱藏等外觀、自訂色彩和釘選應用程式順序，隨時一鍵切回", es: "Guarda el estilo, las islas, la posición y el comportamiento de la barra, tus colores y el orden de apps ancladas", uk: "Зберігає стиль, острови, положення й поведінку панелі, власні кольори та порядок закріплених програм").into())
        } else {
            row
        });
    }
    rows
}

pub(crate) fn value(slot: usize) -> String {
    match st::read_presets() {
        Err(_) => t!("Не удалось прочитать", "Could not read", zh: "读取失败", tw: "讀取失敗", es: "No se pudo leer", uk: "Не вдалося прочитати").into(),
        Ok(slots) => match slots.get(slot).and_then(|s| s.as_ref()) {
            None => t!("Пусто", "Empty", zh: "空", tw: "空", es: "Vacío", uk: "Порожньо").into(),
            Some(p) => {
                let (sides, _) = crate::look::choices(0);
                let side = SIDES.iter().position(|&s| s == p.side).and_then(|i| sides.get(i)).cloned().unwrap_or_default();
                format!("{} · {side}", p.style.title())
            }
        },
    }
}

pub(crate) fn choose(slot: usize, action: usize) {
    let n = slot + 1;
    let read_failed = || note(tf!("Не удалось прочитать сохранённые пресеты, ничего не изменено.", "Could not read the saved presets; nothing was changed.", zh: "读不到已保存的方案文件，什么都没改。", tw: "讀不到已儲存的方案檔案，什麼都沒改。", es: "No se pudieron leer los ajustes guardados; no se cambió nada.", uk: "Не вдалося прочитати збережені пресети, нічого не змінено."));
    match action {
        0 => match st::read_presets() {
            Err(_) => read_failed(),
            Ok(slots) => match slots.get(slot).and_then(|s| s.as_ref()) {
                None => note(tf!("Пресет {} пуст: сначала выберите «Сохранить текущий вид».", "Preset {} is empty: choose “Save the current look” first.", zh: "方案 {} 是空的：先选「保存当前外观」存一套，再回来应用。", tw: "方案 {} 是空的：先選「儲存目前外觀」存一套，再回來套用。", es: "El ajuste {} está vacío: elige primero «Guardar el aspecto actual».", uk: "Пресет {} порожній: спочатку виберіть «Зберегти поточний вигляд».", n)),
                Some(p) => {
                    let has_pins = p.pins.is_some() || p.unpinned.is_some();
                    let applied = st::apply_preset(p);
                    if applied.failed.is_empty() {
                        let mut msg = tf!("Пресет {} применён: стиль, острова и панель вернулись к сохранённым.", "Preset {} applied: the style, islands and bar are back as saved.", zh: "已应用方案 {}：风格、岛和任务栏都切回保存的样子。", tw: "已套用方案 {}：風格、島和工作列都切回儲存的樣子。", es: "Ajuste {} aplicado: el estilo, las islas y la barra volvieron a lo guardado.", uk: "Пресет {} застосовано: стиль, острови й панель повернулися до збережених.", n);
                        if has_pins {
                            msg.push_str(t!(" Порядок закреплённых программ восстановлен по списку; удалённые ярлыки не создаются заново, а новый порядок панель может показать после обновления или перезапуска.", " The pinned-apps order was restored from the list; deleted shortcuts are not recreated, and the bar may show the new order after a refresh or restart.", zh: "固定应用已按保存的清单恢复顺序和隐藏状态；被删掉的固定快捷方式不会重建，新顺序任务栏可能要刷新或重启后才显示。", tw: "釘選應用程式已依儲存的清單還原順序和隱藏狀態；被刪掉的釘選捷徑不會重建，新順序工作列可能要重新整理或重新啟動後才顯示。", es: " El orden de apps ancladas se restauró desde la lista; los accesos borrados no se recrean.", uk: " Порядок закріплених програм відновлено зі списку; видалені ярлики не створюються заново."));
                        }
                        note(msg);
                    } else {
                        note(tf!("Пресет {} применён частично, не записалось: {}. Обновите и перезапустите панель WinRust и попробуйте ещё раз.", "Preset {} applied only in part; could not write: {}. Update and restart the WinRust bar, then try again.", zh: "方案 {} 只应用了一部分，以下没写进去：{}。请更新并重启 WinRust 任务栏后再试。", tw: "方案 {} 只套用了一部分，以下沒寫進去：{}。請更新並重新啟動 WinRust 工作列後再試。", es: "El ajuste {} se aplicó en parte; no se pudo escribir: {}.", uk: "Пресет {} застосовано частково, не записалося: {}.", n, applied.failed.join(", ")));
                    }
                }
            },
        },
        1 => {
            let saved = st::capture_preset().and_then(|p| st::save_preset(slot, &p));
            note(if saved.is_ok() {
                tf!("Текущий вид сохранён в пресет {} (прежний заменён).", "The current look is saved as preset {} (replacing the old one).", zh: "已把当前外观保存到方案 {}（覆盖旧的）。", tw: "已把目前外觀儲存到方案 {}（覆蓋舊的）。", es: "El aspecto actual se guardó como ajuste {} (reemplazando el anterior).", uk: "Поточний вигляд збережено в пресет {} (попередній замінено).", n)
            } else {
                tf!("Не удалось сохранить в пресет {}: список закреплённых программ или файл пресетов недоступен для чтения/записи, прежний пресет не тронут.", "Could not save preset {}: the pinned-apps list or the presets file could not be read or written; the old preset is untouched.", zh: "保存到方案 {} 失败：固定应用清单或方案文件读/写不了，原来的方案没动。", tw: "儲存到方案 {} 失敗：釘選應用程式清單或方案檔案讀/寫不了，原來的方案沒動。", es: "No se pudo guardar el ajuste {}; el anterior no se tocó.", uk: "Не вдалося зберегти в пресет {}; попередній не зачеплено.", n)
            });
        }
        _ => match st::clear_preset(slot) {
            Ok(true) => note(tf!("Пресет {} очищен.", "Preset {} cleared.", zh: "方案 {} 已清空。", tw: "方案 {} 已清空。", es: "Ajuste {} borrado.", uk: "Пресет {} очищено.", n)),
            Ok(false) => note(tf!("Пресет {} и так пуст.", "Preset {} is already empty.", zh: "方案 {} 本来就是空的。", tw: "方案 {} 本來就是空的。", es: "El ajuste {} ya estaba vacío.", uk: "Пресет {} і так порожній.", n)),
            Err(_) => read_failed(),
        },
    }
}

/// The three things a slot row offers.
pub(crate) fn actions() -> Vec<String> {
    vec![
        t!("Применить этот пресет", "Apply this preset", zh: "应用这个方案", tw: "套用這個方案", es: "Aplicar este ajuste", uk: "Застосувати цей пресет").into(),
        t!("Сохранить текущий вид (заменить)", "Save the current look (replace)", zh: "保存当前外观（覆盖）", tw: "儲存目前外觀（覆蓋）", es: "Guardar el aspecto actual (reemplazar)", uk: "Зберегти поточний вигляд (замінити)").into(),
        t!("Очистить этот пресет", "Clear this preset", zh: "清空这个方案", tw: "清空這個方案", es: "Borrar este ajuste", uk: "Очистити цей пресет").into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_rows_are_three_slots_with_actions() {
        let rows = rows();
        assert_eq!(rows.len(), 1 + st::PRESET_SLOTS);
        for slot in 0..st::PRESET_SLOTS {
            let (actions, cur) = crate::look::choices(20 + slot as u8);
            assert_eq!(actions.len(), 3);
            assert_eq!(cur, None);
        }
        assert!(rows.iter().any(|r| find::label(r) == Some("Мои пресеты")));
    }
}
