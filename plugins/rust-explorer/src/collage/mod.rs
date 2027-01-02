//! "Make a collage…": 2-12 selected pictures joined into one PNG (SnowAir's collage, in
//! the file manager where the pictures already are). Two command-link boxes pick the
//! layout (row / column / grid) and a spacing + background preset, then a progress box
//! on its own thread while WIC decodes, scales and encodes (`wic.rs`, geometry in
//! `plan.rs`). The PNG lands in the pictures' folder under a free name — originals are
//! never overwritten — and every picture that could not be read is named in the result.
//! Merging documents / PDF / PPT export is deliberately not here: this is pictures only.
#![allow(unsafe_op_in_unsafe_fn)]
mod plan;
mod wic;

use plan::{Bg, Layout, STYLES};
use crate::{jobs, sh, task_dialog::{self, FIRST_ID}, w, warn};
use std::{cell::OnceCell, fs, path::{Path, PathBuf}, ptr, sync::mpsc};
use winrust_common::{t, tf};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{Controls::*, Shell::ShellExecuteW, WindowsAndMessaging::{IDCLOSE, SW_SHOWNORMAL, SendMessageW, SetForegroundWindow}},
};

/// The WIC-decodable picture set, shared with the OCR menu item so the two never drift.
pub(crate) fn is_picture_name(name: &str) -> bool { plan::is_picture_name(name) }

pub(crate) fn label() -> &'static str {
    t!("Сделать коллаж…", "Make a collage…", ja: "コラージュを作成…", pt: "Criar uma colagem…", zh: "拼图…", es: "Crear un collage…", de: "Collage erstellen…", fr: "Créer un collage…", tr: "Kolaj oluştur…", tw: "拼圖…", ko: "콜라주 만들기…", uk: "Створити колаж…")
}

/// The command is offered only for 2-12 picture files: one picture is the viewer's job,
/// more than twelve stops being a collage anyone can read.
pub(crate) fn applies(paths: &[PathBuf]) -> bool {
    (plan::MIN_PICTURES..=plan::MAX_PICTURES).contains(&paths.len())
        && paths.iter().all(|p| p.is_file()
            && p.file_name().is_some_and(|n| plan::is_picture_name(&n.to_string_lossy())))
}

/// Returns at once: the boxes come up on their own thread, the folder window keeps working.
pub(crate) fn start(paths: Vec<PathBuf>, dir: PathBuf) {
    std::thread::spawn(move || if let Err(e) = run(paths, dir) { warn(ptr::null_mut(), &e) });
}

fn pick(heading: &str, content: &str, labels: &[String]) -> Result<Option<usize>, String> {
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let (id, _) = task_dialog::choose(ptr::null_mut(), "WinRust Explorer", heading, content, &labels, None, None)?;
    Ok((id >= FIRST_ID).then(|| (id - FIRST_ID) as usize).filter(|&i| i < labels.len()))
}

fn run(paths: Vec<PathBuf>, dir: PathBuf) -> Result<(), String> {
    let n = paths.len();
    let cols = plan::grid_cols(n);
    let layouts = [
        t!("В ряд\nОдна строка, одинаковая высота", "Side by side\nOne row, same height", ja: "横に並べる\n1行、同じ高さ", pt: "Lado a lado\nUma linha, mesma altura", zh: "横排\n一排，高度相同", es: "En fila\nUna fila, misma altura", de: "Nebeneinander\nEine Reihe, gleiche Höhe", fr: "Côte à côte\nUne rangée, même hauteur", tr: "Yan yana\nTek sıra, aynı yükseklik", tw: "橫排\n一排，高度相同", ko: "가로로 나란히\n한 줄, 같은 높이", uk: "Поруч\nОдин ряд, однакова висота").to_string(),
        t!("Столбцом\nОдин столбец, одинаковая ширина", "Stacked\nOne column, same width", ja: "縦に並べる\n1列、同じ幅", pt: "Empilhadas\nUma coluna, mesma largura", zh: "竖排\n一列，宽度相同", es: "En columna\nUna columna, mismo ancho", de: "Übereinander\nEine Spalte, gleiche Breite", fr: "Empilées\nUne colonne, même largeur", tr: "Alt alta\nTek sütun, aynı genişlik", tw: "直排\n一列，寬度相同", ko: "세로로 쌓기\n한 열, 같은 너비", uk: "Стовпцем\nОдин стовпець, однакова ширина").to_string(),
        tf!("Сеткой\n{cols} столбца, картинки обрезаются по ячейкам", "Grid\n{cols} columns, pictures cropped to fit", ja: "グリッド\n{cols} 列、セルに合わせて切り抜き", pt: "Grade\n{cols} colunas, imagens cortadas para caber", zh: "网格\n{cols} 列，图片裁切填满格子", es: "Cuadrícula\n{cols} columnas, imágenes recortadas", de: "Raster\n{cols} Spalten, Bilder passend zugeschnitten", fr: "Grille\n{cols} colonnes, images recadrées", tr: "Izgara\n{cols} sütun, resimler kırpılır", tw: "網格\n{cols} 欄，圖片裁切填滿格子", ko: "격자\n{cols}열, 칸에 맞게 잘림", uk: "Сіткою\n{cols} стовпці, картинки обрізаються"),
    ];
    let heading = tf!("Коллаж из {n} картинок", "Collage of {n} pictures", ja: "{n} 枚の写真のコラージュ", pt: "Colagem de {n} imagens", zh: "用 {n} 张图片拼图", es: "Collage de {n} imágenes", de: "Collage aus {n} Bildern", fr: "Collage de {n} images", tr: "{n} resimden kolaj", tw: "用 {n} 張圖片拼圖", ko: "사진 {n}장의 콜라주", uk: "Колаж із {n} картинок");
    let content = t!("Выберите раскладку. Исходные файлы не изменятся, результат — новый PNG в этой папке.", "Choose a layout. The originals stay untouched; the result is a new PNG in this folder.", ja: "レイアウトを選んでください。元のファイルは変わらず、このフォルダに新しい PNG ができます。", pt: "Escolha um layout. Os originais não mudam; o resultado é um novo PNG nesta pasta.", zh: "选择布局。原图不会被改动，结果是这个文件夹里的一张新 PNG。", es: "Elige un diseño. Los originales no cambian; el resultado es un PNG nuevo en esta carpeta.", de: "Layout wählen. Die Originale bleiben unverändert; das Ergebnis ist ein neues PNG in diesem Ordner.", fr: "Choisissez une disposition. Les originaux ne changent pas ; le résultat est un nouveau PNG dans ce dossier.", tr: "Bir düzen seçin. Asıllar değişmez; sonuç bu klasörde yeni bir PNG olur.", tw: "選擇版面。原圖不會被改動，結果是這個資料夾裡的一張新 PNG。", ko: "레이아웃을 고르세요. 원본은 그대로이고, 결과는 이 폴더의 새 PNG입니다.", uk: "Виберіть розкладку. Оригінали не зміняться, результат — новий PNG у цій папці.");
    let Some(layout) = pick(&heading, content, &layouts)? else { return Ok(()) };
    let layout = [Layout::Row, Layout::Column, Layout::Grid][layout];
    let styles = style_labels();
    debug_assert_eq!(styles.len(), STYLES.len());
    let heading = t!("Промежутки и фон", "Spacing and background", ja: "間隔と背景", pt: "Espaçamento e fundo", zh: "间距和背景", es: "Espaciado y fondo", de: "Abstand und Hintergrund", fr: "Espacement et fond", tr: "Boşluk ve arka plan", tw: "間距和背景", ko: "간격과 배경", uk: "Проміжки і тло");
    let Some(style) = pick(heading, "", &styles)? else { return Ok(()) };
    let (gap, bg) = STYLES[style];
    let (tx, done) = mpsc::channel();
    std::thread::spawn(move || { let _ = tx.send(generate(&paths, &dir, layout, gap, bg)); });
    let dialog = Dialog { done, saved: OnceCell::new(), next: OnceCell::new() };
    task_dialog::show(&dialog.progress().config).map(|_| ())
}

/// The preset names, in `plan::STYLES` order.
fn style_labels() -> Vec<String> {
    [
        t!("Без промежутков, белый фон", "No gap, white background", ja: "間隔なし、白背景", pt: "Sem espaço, fundo branco", zh: "无间距，白底", es: "Sin espacio, fondo blanco", de: "Kein Abstand, weißer Hintergrund", fr: "Sans espace, fond blanc", tr: "Boşluksuz, beyaz arka plan", tw: "無間距，白底", ko: "간격 없음, 흰 배경", uk: "Без проміжків, біле тло"),
        t!("Малые промежутки, белый фон", "Small gap, white background", ja: "小さい間隔、白背景", pt: "Espaço pequeno, fundo branco", zh: "小间距，白底", es: "Espacio pequeño, fondo blanco", de: "Kleiner Abstand, weißer Hintergrund", fr: "Petit espace, fond blanc", tr: "Küçük boşluk, beyaz arka plan", tw: "小間距，白底", ko: "작은 간격, 흰 배경", uk: "Малі проміжки, біле тло"),
        t!("Большие промежутки, белый фон", "Large gap, white background", ja: "大きい間隔、白背景", pt: "Espaço grande, fundo branco", zh: "大间距，白底", es: "Espacio grande, fondo blanco", de: "Großer Abstand, weißer Hintergrund", fr: "Grand espace, fond blanc", tr: "Büyük boşluk, beyaz arka plan", tw: "大間距，白底", ko: "큰 간격, 흰 배경", uk: "Великі проміжки, біле тло"),
        t!("Малые промежутки, чёрный фон", "Small gap, black background", ja: "小さい間隔、黒背景", pt: "Espaço pequeno, fundo preto", zh: "小间距，黑底", es: "Espacio pequeño, fondo negro", de: "Kleiner Abstand, schwarzer Hintergrund", fr: "Petit espace, fond noir", tr: "Küçük boşluk, siyah arka plan", tw: "小間距，黑底", ko: "작은 간격, 검은 배경", uk: "Малі проміжки, чорне тло"),
        t!("Большие промежутки, чёрный фон", "Large gap, black background", ja: "大きい間隔、黒背景", pt: "Espaço grande, fundo preto", zh: "大间距，黑底", es: "Espacio grande, fondo negro", de: "Großer Abstand, schwarzer Hintergrund", fr: "Grand espace, fond noir", tr: "Büyük boşluk, siyah arka plan", tw: "大間距，黑底", ko: "큰 간격, 검은 배경", uk: "Великі проміжки, чорне тло"),
        t!("Малые промежутки, прозрачный фон\nPNG сохранит прозрачность", "Small gap, transparent background\nThe PNG keeps its transparency", ja: "小さい間隔、透明背景\nPNG の透明度を保持", pt: "Espaço pequeno, fundo transparente\nO PNG mantém a transparência", zh: "小间距，透明底\nPNG 会保留透明", es: "Espacio pequeño, fondo transparente\nEl PNG conserva la transparencia", de: "Kleiner Abstand, transparenter Hintergrund\nDas PNG behält die Transparenz", fr: "Petit espace, fond transparent\nLe PNG garde sa transparence", tr: "Küçük boşluk, saydam arka plan\nPNG saydamlığı korur", tw: "小間距，透明底\nPNG 會保留透明", ko: "작은 간격, 투명 배경\nPNG 투명도 유지", uk: "Малі проміжки, прозоре тло\nPNG збереже прозорість"),
    ].iter().map(|s| s.to_string()).collect()
}

struct Outcome { heading: String, content: String, saved: Option<PathBuf> }

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// One skipped picture, named with its reason: failures are said per file, never swallowed.
fn skipped_line(path: &Path, reason: &str) -> String {
    let name = name_of(path);
    tf!("«{name}»: {reason}", "\"{name}\": {reason}", ja: "「{name}」: {reason}", pt: "\"{name}\": {reason}", zh: "「{name}」：{reason}", es: "«{name}»: {reason}", de: "„{name}“: {reason}", fr: "« {name} » : {reason}", tr: "\"{name}\": {reason}", tw: "「{name}」：{reason}", ko: "\"{name}\": {reason}", uk: "«{name}»: {reason}")
}

fn failed(content: String) -> Outcome {
    Outcome {
        heading: t!("Коллаж не получился", "The collage could not be made", ja: "コラージュを作成できませんでした", pt: "Não foi possível criar a colagem", zh: "拼图没能生成", es: "No se pudo crear el collage", de: "Die Collage konnte nicht erstellt werden", fr: "Le collage n’a pas pu être créé", tr: "Kolaj oluşturulamadı", tw: "拼圖沒能產生", ko: "콜라주를 만들지 못했습니다", uk: "Колаж не вдався").to_string(),
        content, saved: None,
    }
}

fn generate(paths: &[PathBuf], dir: &Path, layout: Layout, gap: u32, bg: Bg) -> Outcome {
    let _com = wic::com_guard();
    let (mut pictures, mut skipped) = (Vec::new(), Vec::new());
    for path in paths {
        match wic::dims(path) {
            Ok(size) => pictures.push((path.clone(), size)),
            Err(reason) => skipped.push(skipped_line(path, &reason)),
        }
    }
    // render; a picture that fails here (it sized fine) is dropped and the rest re-planned,
    // so the canvas never keeps an empty hole where it would have been
    let canvas = loop {
        if pictures.len() < plan::MIN_PICTURES {
            let head = t!("Прочитать удалось меньше двух картинок:", "Fewer than two pictures could be read:", ja: "読み取れた写真が2枚未満です:", pt: "Menos de duas imagens puderam ser lidas:", zh: "能读出的图片不到两张：", es: "Se pudieron leer menos de dos imágenes:", de: "Weniger als zwei Bilder konnten gelesen werden:", fr: "Moins de deux images ont pu être lues :", tr: "İkiden az resim okunabildi:", tw: "能讀出的圖片不到兩張：", ko: "읽을 수 있는 사진이 두 장 미만입니다:", uk: "Прочитати вдалося менше двох картинок:");
            return failed(format!("{head}\n{}", skipped.join("\n")));
        }
        let sizes: Vec<(u32, u32)> = pictures.iter().map(|&(_, size)| size).collect();
        let Some(plan) = plan::plan(&sizes, layout, gap) else {
            return failed(skipped.join("\n"));
        };
        let mut canvas = vec![0u8; plan.canvas_w as usize * plan.canvas_h as usize * 4];
        for pixel in canvas.as_chunks_mut::<4>().0 { *pixel = bg.bgra(); }
        let mut failed_at = Vec::new();
        for (i, ((path, _), cell)) in pictures.iter().zip(&plan.cells).enumerate() {
            match wic::render(path, cell.w, cell.h, bg) {
                Ok(pixels) => for y in 0..cell.h as usize {
                    let dst = ((cell.y as usize + y) * plan.canvas_w as usize + cell.x as usize) * 4;
                    canvas[dst..dst + cell.w as usize * 4]
                        .copy_from_slice(&pixels[y * cell.w as usize * 4..(y + 1) * cell.w as usize * 4]);
                },
                Err(reason) => { skipped.push(skipped_line(path, &reason)); failed_at.push(i); }
            }
        }
        if failed_at.is_empty() { break (plan.canvas_w, plan.canvas_h, canvas); }
        for &i in failed_at.iter().rev() { pictures.remove(i); }
    };
    match save(dir, canvas.0, canvas.1, &canvas.2) {
        Ok(path) => {
            let mut content = path.to_string_lossy().into_owned();
            if !skipped.is_empty() {
                let head = t!("Пропущено:", "Skipped:", ja: "スキップ:", pt: "Ignoradas:", zh: "跳过了：", es: "Omitidas:", de: "Übersprungen:", fr: "Ignorées :", tr: "Atlandı:", tw: "跳過了：", ko: "건너뜀:", uk: "Пропущено:");
                content = format!("{content}\n\n{head}\n{}", skipped.join("\n"));
            }
            Outcome {
                heading: t!("Коллаж сохранён", "Collage saved", ja: "コラージュを保存しました", pt: "Colagem salva", zh: "拼图已保存", es: "Collage guardado", de: "Collage gespeichert", fr: "Collage enregistré", tr: "Kolaj kaydedildi", tw: "拼圖已儲存", ko: "콜라주를 저장했습니다", uk: "Колаж збережено").to_string(),
                content, saved: Some(path),
            }
        }
        Err(reason) => failed(reason),
    }
}

/// Into the pictures' folder under a free "Collage.png" name, via a temporary file and a
/// hard link (which refuses an existing name), so nothing already there is overwritten.
/// A folder that will not take it (read-only, a disc) falls back to Pictures, and the
/// result box shows the real path either way.
fn save(dir: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<PathBuf, String> {
    let stem = t!("Коллаж", "Collage", ja: "コラージュ", pt: "Colagem", zh: "拼图", es: "Collage", de: "Collage", fr: "Collage", tr: "Kolaj", tw: "拼圖", ko: "콜라주", uk: "Колаж");
    let mut folders = vec![dir.to_path_buf()];
    if let Some(pictures) = sh::known_dir(&windows::Win32::UI::Shell::FOLDERID_Pictures) {
        if pictures != dir { folders.push(pictures); }
    }
    let mut reasons = Vec::new();
    for folder in &folders {
        let dest = jobs::free_name(folder, &format!("{stem}.png"), false);
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let temp = folder.join(format!(".winrust-collage-{}-{seq}.tmp.png", std::process::id()));
        let attempt = wic::encode_png(&temp, width, height, bgra).and_then(|()| {
            // the free name may have been taken while encoding: link refuses to replace it
            match fs::hard_link(&temp, &dest) {
                Ok(()) => Ok(dest.clone()),
                Err(_) if !dest.exists() => fs::rename(&temp, &dest).map(|()| dest.clone())
                    .map_err(|e| e.to_string()),
                Err(_) => {
                    // taken in the meantime: the next free name, hard link only, never a replace
                    let again = jobs::free_name(folder, &format!("{stem}.png"), false);
                    fs::hard_link(&temp, &again).map(|()| again).map_err(|e| e.to_string())
                }
            }
        });
        let _ = fs::remove_file(&temp);
        match attempt {
            Ok(path) => return Ok(path),
            Err(reason) => reasons.push(format!("{}: {reason}", folder.to_string_lossy())),
        }
    }
    Err(reasons.join("\n"))
}

/// What the box shows. `config` points into the other fields, whose heap blocks stay put.
struct Page { config: TASKDIALOGCONFIG, _texts: Vec<Vec<u16>>, _buttons: Vec<TASKDIALOG_BUTTON> }

struct Dialog {
    done: mpsc::Receiver<Outcome>,
    saved: OnceCell<PathBuf>,
    next: OnceCell<Page>,
}

impl Dialog {
    fn page(&self, heading: &str, content: &str, icon: windows_sys::core::PCWSTR, buttons: &[&str]) -> Page {
        let mut texts = vec![w("WinRust Explorer"), w(heading), w(content)];
        texts.extend(buttons.iter().map(|b| w(b)));
        let buttons: Vec<TASKDIALOG_BUTTON> = texts[3..].iter().zip(FIRST_ID..)
            .map(|(text, id)| TASKDIALOG_BUTTON { nButtonID: id, pszButtonText: text.as_ptr() }).collect();
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION, dwCommonButtons: TDCBF_CLOSE_BUTTON,
            pszWindowTitle: texts[0].as_ptr(), pszMainInstruction: texts[1].as_ptr(),
            pszContent: texts[2].as_ptr(),
            Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: icon },
            cButtons: buttons.len() as u32, pButtons: buttons.as_ptr(),
            nDefaultButton: if buttons.is_empty() { IDCLOSE } else { FIRST_ID },
            pfCallback: Some(on_event), lpCallbackData: self as *const Self as isize,
            cxWidth: 320, ..Default::default()
        };
        Page { config, _texts: texts, _buttons: buttons }
    }

    fn progress(&self) -> Page {
        let heading = t!("Делаем коллаж…", "Making the collage…", ja: "コラージュを作成中…", pt: "Criando a colagem…", zh: "正在拼图…", es: "Creando el collage…", de: "Collage wird erstellt…", fr: "Création du collage…", tr: "Kolaj oluşturuluyor…", tw: "正在拼圖…", ko: "콜라주 만드는 중…", uk: "Робимо колаж…");
        let mut page = self.page(heading, "", ptr::null(), &[]);
        // no close while it works: the box turns into the result by itself
        page.config.dwFlags = TDF_SHOW_MARQUEE_PROGRESS_BAR | TDF_CALLBACK_TIMER;
        page.config.dwCommonButtons = 0;
        page.config.nDefaultButton = 0;
        page
    }

    fn result(&self, outcome: Outcome) -> Page {
        let open = t!("Открыть коллаж", "Open the collage", ja: "コラージュを開く", pt: "Abrir a colagem", zh: "打开拼图", es: "Abrir el collage", de: "Collage öffnen", fr: "Ouvrir le collage", tr: "Kolajı aç", tw: "開啟拼圖", ko: "콜라주 열기", uk: "Відкрити колаж");
        let folder = t!("Открыть его папку", "Open its folder", ja: "フォルダーを開く", pt: "Abrir a pasta", zh: "打开所在文件夹", es: "Abrir su carpeta", de: "Ordner öffnen", fr: "Ouvrir son dossier", tr: "Klasörünü aç", tw: "開啟所在資料夾", ko: "폴더 열기", uk: "Відкрити його папку");
        match outcome.saved {
            Some(path) => { let _ = self.saved.set(path); self.page(&outcome.heading, &outcome.content, TD_INFORMATION_ICON, &[open, folder]) }
            None => self.page(&outcome.heading, &outcome.content, TD_ERROR_ICON, &[]),
        }
    }

    unsafe fn tick(&self, h: HWND) {
        if self.next.get().is_some() { return; }
        // a worker that died without answering must not leave a progress box that cannot close
        let outcome = match self.done.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => failed(
                t!("Внутренняя ошибка при создании коллажа.", "An internal error stopped the collage.", ja: "コラージュ作成中に内部エラーが発生しました。", pt: "Um erro interno interrompeu a colagem.", zh: "拼图时出了内部错误。", es: "Un error interno detuvo el collage.", de: "Ein interner Fehler hat die Collage gestoppt.", fr: "Une erreur interne a arrêté le collage.", tr: "İç hata kolajı durdurdu.", tw: "拼圖時出了內部錯誤。", ko: "콜라주 중 내부 오류가 발생했습니다.", uk: "Внутрішня помилка зупинила колаж.").to_string()),
        };
        let page = self.next.get_or_init(|| self.result(outcome));
        SendMessageW(h, TDM_NAVIGATE_PAGE as u32, 0, &page.config as *const _ as isize);
    }
}

unsafe extern "system" fn on_event(h: HWND, event: u32, button: WPARAM, _: LPARAM, dialog: isize) -> i32 {
    let dialog = &*(dialog as *const Dialog);
    match event as i32 {
        TDN_CREATED => { SetForegroundWindow(h); }
        TDN_TIMER => dialog.tick(h),
        TDN_BUTTON_CLICKED if button == FIRST_ID as usize || button == (FIRST_ID + 1) as usize => {
            if let Some(path) = dialog.saved.get() {
                if button == FIRST_ID as usize {
                    ShellExecuteW(ptr::null_mut(), w("open").as_ptr(), w(&path.to_string_lossy()).as_ptr(),
                                  ptr::null(), ptr::null(), SW_SHOWNORMAL);
                } else {
                    let select = format!("/select,\"{}\"", path.to_string_lossy());
                    ShellExecuteW(ptr::null_mut(), w("open").as_ptr(), w("explorer.exe").as_ptr(),
                                  w(&select).as_ptr(), ptr::null(), SW_SHOWNORMAL);
                }
            }
            return 1; // S_FALSE: the box stays, so both buttons can be used; Close closes it
        }
        _ => {}
    }
    0 // S_OK: the box closes
}
