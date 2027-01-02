//! Layout preset rows on Personalization and the Topbar page: four built-in arrangements
//! (`Op::Look(23..=26)`, apply or copy into an own slot) and three own slots
//! (`Op::Look(20..=22)`, apply / save-over / clear) over `winrust_common::style` presets.
//! A preset packs the style, island alignment/size, top-island sizes, bar position, size
//! and behavior, desktop icons and smart grouping, own colours and the pinned-apps order;
//! applying switches at once and reads back, and a corrupt slot is named, never applied.
use crate::*;
use winrust_common::style::{self as st, PresetSlot, SIDES};

fn builtin_name(i: usize) -> &'static str {
    match i {
        0 => t!("Цветной поток, острова по центру", "Colour glow, centred islands", zh: "彩色流光 · 居中岛", tw: "彩色流光 · 置中島", es: "Brillo de color, islas centradas", uk: "Кольорове сяйво, острови по центру"),
        1 => t!("Док Apple", "Apple dock", zh: "苹果 Dock", tw: "蘋果 Dock", es: "Dock de Apple", uk: "Док Apple"),
        2 => t!("Компактная", "Compact", zh: "紧凑高效", tw: "緊湊高效", es: "Compacto", uk: "Компактна"),
        _ => t!("Крупная и удобная", "Large & comfortable", zh: "大图标舒适", tw: "大圖示舒適", es: "Grande y cómodo", uk: "Велика й зручна"),
    }
}

fn summary(p: &st::LookPreset) -> String {
    let (sides, _) = crate::look::choices(0);
    let side = SIDES.iter().position(|&s| s == p.side).and_then(|i| sides.get(i)).cloned().unwrap_or_default();
    format!("{} · {side}", p.style.title())
}

pub(crate) fn rows() -> Vec<Row> {
    let mut rows = vec![Row::Header(t!("Раскладки", "Layout presets", zh: "布局方案", tw: "版面方案", es: "Diseños guardados", uk: "Розкладки").into())];
    for i in 0..st::BUILTIN_PRESETS {
        let row = match i {
            0 => Row::Cycle(builtin_name(i).into(), crate::look::value::<23>, Op::Look(23)),
            1 => Row::Cycle(builtin_name(i).into(), crate::look::value::<24>, Op::Look(24)),
            2 => Row::Cycle(builtin_name(i).into(), crate::look::value::<25>, Op::Look(25)),
            _ => Row::Cycle(builtin_name(i).into(), crate::look::value::<26>, Op::Look(26)),
        };
        rows.push(if i == 0 {
            Row::Hint(Box::new(row), t!("Встроенные раскладки переключают стиль, острова, панель и рабочий стол одним нажатием; свои цвета и закреплённые программы не трогают. Ниже — свои три слота: сохранить текущую раскладку и возвращаться к ней", "Built-in layouts switch the style, islands, bar and desktop in one tap, without touching your colours or pinned apps. Below are your own three slots: save the current layout and switch back to it", zh: "内置方案一键切换风格、岛、任务栏和桌面图标/分组，不动你的自定义颜色和固定应用。下面 3 个是自己的方案：保存当前布局，随时切回", tw: "內建方案一鍵切換風格、島、工作列和桌面圖示/分組，不動你的自訂色彩和釘選應用程式。下面 3 個是自己的方案：儲存目前版面，隨時切回", es: "Los diseños integrados cambian estilo, islas, barra y escritorio de un toque, sin tocar tus colores ni apps ancladas", uk: "Вбудовані розкладки перемикають стиль, острови, панель і робочий стіл одним натисканням, не чіпаючи власних кольорів і закріплених програм").into())
        } else {
            row
        });
    }
    rows.push(Row::Header(t!("Мои пресеты", "My presets", zh: "我的方案", tw: "我的方案", es: "Mis ajustes guardados", uk: "Мої пресети").into()));
    for slot in 0..st::PRESET_SLOTS {
        let label = match slot {
            0 => t!("Пресет 1", "Preset 1", zh: "方案 1", tw: "方案 1", es: "Ajuste 1", uk: "Пресет 1"),
            1 => t!("Пресет 2", "Preset 2", zh: "方案 2", tw: "方案 2", es: "Ajuste 2", uk: "Пресет 2"),
            _ => t!("Пресет 3", "Preset 3", zh: "方案 3", tw: "方案 3", es: "Ajuste 3", uk: "Пресет 3"),
        };
        rows.push(match slot {
            0 => Row::Cycle(label.into(), crate::look::value::<20>, Op::Look(20)),
            1 => Row::Cycle(label.into(), crate::look::value::<21>, Op::Look(21)),
            _ => Row::Cycle(label.into(), crate::look::value::<22>, Op::Look(22)),
        });
    }
    rows
}

pub(crate) fn value(slot: usize) -> String {
    match st::read_presets() {
        Err(_) => t!("Не удалось прочитать", "Could not read", zh: "读取失败", tw: "讀取失敗", es: "No se pudo leer", uk: "Не вдалося прочитати").into(),
        Ok(slots) => match slots.get(slot) {
            Some(PresetSlot::Saved(p)) => summary(p),
            Some(PresetSlot::Corrupt { .. }) => t!("Повреждён, не применён", "Corrupt, not applied", zh: "已损坏，未应用", tw: "已損壞，未套用", es: "Dañado, no aplicado", uk: "Пошкоджений, не застосовано").into(),
            _ => t!("Пусто", "Empty", zh: "空", tw: "空", es: "Vacío", uk: "Порожньо").into(),
        },
    }
}

pub(crate) fn builtin_value(i: usize) -> String {
    st::builtin_presets().get(i).map(summary).unwrap_or_default()
}

fn read_failed() {
    note(tf!("Не удалось прочитать сохранённые пресеты, ничего не изменено.", "Could not read the saved presets; nothing was changed.", zh: "读不到已保存的方案文件，什么都没改。", tw: "讀不到已儲存的方案檔案，什麼都沒改。", es: "No se pudieron leer los ajustes guardados; no se cambió nada.", uk: "Не вдалося прочитати збережені пресети, нічого не змінено."));
}

/// Applies `p` and reports the read-back honestly: full success only when every value
/// landed and matched, otherwise the keys that did not.
fn apply_and_report(p: &st::LookPreset, name: &str) {
    let has_pins = p.pins.is_some() || p.unpinned.is_some();
    let applied = st::apply_preset(p);
    if applied.failed.is_empty() {
        let mut msg = tf!("«{}» применена и проверена чтением обратно: стиль, острова, панель и рабочий стол переключились.", "“{}” applied and verified by reading back: the style, islands, bar and desktop switched.", zh: "已应用「{}」并回读核对一致：风格、岛、任务栏和桌面都已切换。", tw: "已套用「{}」並回讀核對一致：風格、島、工作列和桌面都已切換。", es: "«{}» aplicado y verificado al leer de vuelta.", uk: "«{}» застосовано й перевірено читанням назад.", name);
        if has_pins {
            msg.push_str(t!(" Порядок закреплённых программ восстановлен по списку; удалённые ярлыки не создаются заново, а новый порядок панель может показать после обновления или перезапуска.", " The pinned-apps order was restored from the list; deleted shortcuts are not recreated, and the bar may show the new order after a refresh or restart.", zh: "固定应用已按保存的清单恢复顺序和隐藏状态；被删掉的固定快捷方式不会重建，新顺序任务栏可能要刷新或重启后才显示。", tw: "釘選應用程式已依儲存的清單還原順序和隱藏狀態；被刪掉的釘選捷徑不會重建，新順序工作列可能要重新整理或重新啟動後才顯示。", es: " El orden de apps ancladas se restauró desde la lista; los accesos borrados no se recrean.", uk: " Порядок закріплених програм відновлено зі списку; видалені ярлики не створюються заново."));
        }
        note(msg);
    } else {
        note(tf!("«{}» применена частично, не записалось или не совпало при чтении обратно: {}. Остальное переключилось; обновите и перезапустите панель WinRust и попробуйте ещё раз.", "“{}” applied only in part; could not write, or the read-back differed: {}. The rest switched; update and restart the WinRust bar, then try again.", zh: "「{}」只应用了一部分，以下没写进去或回读对不上：{}。其余已切换；请更新并重启 WinRust 任务栏后再试。", tw: "「{}」只套用了一部分，以下沒寫進去或回讀對不上：{}。其餘已切換；請更新並重新啟動 WinRust 工作列後再試。", es: "«{}» se aplicó en parte; no se pudo escribir o no coincidió: {}.", uk: "«{}» застосовано частково; не записалося або не збіглося: {}.", name, applied.failed.join(", ")));
    }
}

pub(crate) fn choose_builtin(i: usize, action: usize) {
    let Some(builtin) = st::builtin_presets().get(i).cloned() else { return };
    if action == 0 {
        // A built-in carries no colours or pinned lists: fill them from the current layout
        // so applying it leaves both exactly as they are.
        match st::capture_preset() {
            Ok(now) => {
                let p = st::LookPreset { colors: now.colors, pins: now.pins, unpinned: now.unpinned, ..builtin };
                apply_and_report(&p, builtin_name(i));
            }
            Err(_) => note(tf!("Не удалось прочитать текущие цвета и список закреплённых программ, ничего не изменено.", "Could not read your current colours and pinned-apps list; nothing was changed.", zh: "读不到当前颜色和固定应用清单，什么都没改。", tw: "讀不到目前色彩和釘選應用程式清單，什麼都沒改。", es: "No se pudieron leer tus colores ni apps ancladas; no se cambió nada.", uk: "Не вдалося прочитати поточні кольори й список закріплених програм, нічого не змінено.")),
        }
        return;
    }
    let slot = action - 1;
    if slot >= st::PRESET_SLOTS {
        return;
    }
    let n = slot + 1;
    match st::save_preset(slot, &builtin) {
        Ok(()) => note(tf!("Встроенная раскладка «{}» сохранена в пресет {} (прежний заменён); теперь её можно менять и очищать как свою.", "The built-in layout “{}” is saved as preset {} (replacing the old one); it can now be changed and cleared like your own.", zh: "已把内置方案「{}」保存到方案 {}（覆盖旧的），之后可像自己的方案一样覆盖或清空。", tw: "已把內建方案「{}」儲存到方案 {}（覆蓋舊的），之後可像自己的方案一樣覆蓋或清空。", es: "El diseño «{}» se guardó como ajuste {}.", uk: "Вбудовану розкладку «{}» збережено в пресет {}.", builtin_name(i), n)),
        Err(_) => read_failed(),
    }
}

pub(crate) fn choose(slot: usize, action: usize) {
    let n = slot + 1;
    let name = match slot {
        0 => t!("Пресет 1", "Preset 1", zh: "方案 1", tw: "方案 1", es: "Ajuste 1", uk: "Пресет 1"),
        1 => t!("Пресет 2", "Preset 2", zh: "方案 2", tw: "方案 2", es: "Ajuste 2", uk: "Пресет 2"),
        _ => t!("Пресет 3", "Preset 3", zh: "方案 3", tw: "方案 3", es: "Ajuste 3", uk: "Пресет 3"),
    };
    match action {
        0 => match st::read_presets() {
            Err(_) => read_failed(),
            Ok(slots) => match slots.get(slot) {
                Some(PresetSlot::Saved(p)) => apply_and_report(p, name),
                Some(PresetSlot::Corrupt { reason, .. }) => note(tf!("Пресет {} повреждён (не сходится: {}), поэтому не применён и ничего не изменено. Выберите «Сохранить текущую раскладку», чтобы заменить его, или «Очистить», чтобы удалить.", "Preset {} is corrupt ({} does not check out), so it was not applied and nothing was changed. Choose “Save the current layout” to replace it, or “Clear” to delete it.", zh: "方案 {} 已损坏（{} 对不上），没有应用，什么都没改。可以选「保存当前布局」覆盖它，或选「清空」删掉它。", tw: "方案 {} 已損壞（{} 對不上），沒有套用，什麼都沒改。可以選「儲存目前版面」覆蓋它，或選「清空」刪掉它。", es: "El ajuste {} está dañado ({} no coincide); no se aplicó nada.", uk: "Пресет {} пошкоджений ({} не сходиться), тому не застосовано й нічого не змінено.", n, reason)),
                _ => note(tf!("Пресет {} пуст: сначала выберите «Сохранить текущую раскладку».", "Preset {} is empty: choose “Save the current layout” first.", zh: "方案 {} 是空的：先选「保存当前布局」存一套，再回来应用。", tw: "方案 {} 是空的：先選「儲存目前版面」存一套，再回來套用。", es: "El ajuste {} está vacío: elige primero «Guardar el diseño actual».", uk: "Пресет {} порожній: спочатку виберіть «Зберегти поточну розкладку».", n)),
            },
        },
        1 => {
            let was_corrupt = matches!(st::read_presets().ok().and_then(|s| s.into_iter().nth(slot)), Some(PresetSlot::Corrupt { .. }));
            let saved = st::capture_preset().and_then(|p| st::save_preset(slot, &p));
            note(if saved.is_ok() && was_corrupt {
                tf!("Текущая раскладка сохранена в пресет {}, повреждённый пресет заменён.", "The current layout is saved as preset {}, replacing the corrupt one.", zh: "已把当前布局保存到方案 {}，损坏的旧方案已被覆盖。", tw: "已把目前版面儲存到方案 {}，損壞的舊方案已被覆蓋。", es: "El diseño actual se guardó como ajuste {}, reemplazando el dañado.", uk: "Поточну розкладку збережено в пресет {}, пошкоджений замінено.", n)
            } else if saved.is_ok() {
                tf!("Текущая раскладка сохранена в пресет {} (прежний заменён).", "The current layout is saved as preset {} (replacing the old one).", zh: "已把当前布局保存到方案 {}（覆盖旧的）。", tw: "已把目前版面儲存到方案 {}（覆蓋舊的）。", es: "El diseño actual se guardó como ajuste {} (reemplazando el anterior).", uk: "Поточну розкладку збережено в пресет {} (попередній замінено).", n)
            } else {
                tf!("Не удалось сохранить в пресет {}: список закреплённых программ или файл пресетов недоступен для чтения/записи, прежний пресет не тронут.", "Could not save preset {}: the pinned-apps list or the presets file could not be read or written; the old preset is untouched.", zh: "保存到方案 {} 失败：固定应用清单或方案文件读/写不了，原来的方案没动。", tw: "儲存到方案 {} 失敗：釘選應用程式清單或方案檔案讀/寫不了，原來的方案沒動。", es: "No se pudo guardar el ajuste {}; el anterior no se tocó.", uk: "Не вдалося зберегти в пресет {}; попередній не зачеплено.", n)
            });
        }
        _ => {
            let was_corrupt = matches!(st::read_presets().ok().and_then(|s| s.into_iter().nth(slot)), Some(PresetSlot::Corrupt { .. }));
            match st::clear_preset(slot) {
                Ok(true) if was_corrupt => note(tf!("Повреждённый пресет {} удалён.", "The corrupt preset {} is deleted.", zh: "损坏的方案 {} 已删掉。", tw: "損壞的方案 {} 已刪掉。", es: "El ajuste dañado {} se borró.", uk: "Пошкоджений пресет {} видалено.", n)),
                Ok(true) => note(tf!("Пресет {} очищен.", "Preset {} cleared.", zh: "方案 {} 已清空。", tw: "方案 {} 已清空。", es: "Ajuste {} borrado.", uk: "Пресет {} очищено.", n)),
                Ok(false) => note(tf!("Пресет {} и так пуст.", "Preset {} is already empty.", zh: "方案 {} 本来就是空的。", tw: "方案 {} 本來就是空的。", es: "El ajuste {} ya estaba vacío.", uk: "Пресет {} і так порожній.", n)),
                Err(_) => read_failed(),
            }
        }
    }
}

/// The three things an own slot row offers.
pub(crate) fn actions() -> Vec<String> {
    vec![
        t!("Применить этот пресет", "Apply this preset", zh: "应用这个方案", tw: "套用這個方案", es: "Aplicar este ajuste", uk: "Застосувати цей пресет").into(),
        t!("Сохранить текущую раскладку (заменить)", "Save the current layout (replace)", zh: "保存当前布局（覆盖）", tw: "儲存目前版面（覆蓋）", es: "Guardar el diseño actual (reemplazar)", uk: "Зберегти поточну розкладку (замінити)").into(),
        t!("Очистить этот пресет", "Clear this preset", zh: "清空这个方案", tw: "清空這個方案", es: "Borrar este ajuste", uk: "Очистити цей пресет").into(),
    ]
}

/// Apply a built-in, or copy it into an own slot (built-ins themselves cannot be deleted).
pub(crate) fn builtin_actions() -> Vec<String> {
    vec![
        t!("Применить эту раскладку", "Apply this layout", zh: "应用这套方案", tw: "套用這套方案", es: "Aplicar este diseño", uk: "Застосувати цю розкладку").into(),
        t!("Сохранить в пресет 1", "Save into preset 1", zh: "保存到方案 1", tw: "儲存到方案 1", es: "Guardar en el ajuste 1", uk: "Зберегти в пресет 1").into(),
        t!("Сохранить в пресет 2", "Save into preset 2", zh: "保存到方案 2", tw: "儲存到方案 2", es: "Guardar en el ajuste 2", uk: "Зберегти в пресет 2").into(),
        t!("Сохранить в пресет 3", "Save into preset 3", zh: "保存到方案 3", tw: "儲存到方案 3", es: "Guardar en el ajuste 3", uk: "Зберегти в пресет 3").into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_rows_are_builtins_then_own_slots() {
        let rows = rows();
        assert_eq!(rows.len(), 1 + st::BUILTIN_PRESETS + 1 + st::PRESET_SLOTS);
        for slot in 0..st::PRESET_SLOTS {
            let (actions, cur) = crate::look::choices(20 + slot as u8);
            assert_eq!(actions.len(), 3);
            assert_eq!(cur, None);
        }
        for i in 0..st::BUILTIN_PRESETS {
            let (actions, cur) = crate::look::choices(23 + i as u8);
            assert_eq!(actions.len(), 1 + st::PRESET_SLOTS);
            assert_eq!(cur, None);
            assert!(!builtin_value(i).is_empty());
        }
        assert!(rows.iter().any(|r| find::label(r) == Some("Раскладки")));
        assert!(rows.iter().any(|r| find::label(r) == Some("Мои пресеты")));
    }
}
