//! "Extract text (OCR)" on one picture, and "Extract text from clipboard image" on empty
//! space: both hand over to `wintools ocr [file]`, the offline Windows.Media.Ocr window
//! (editable result, Copy button, recognizer language shown). The file manager itself stays
//! out of the OCR business — no engine, no resident thread, nothing running until clicked.
//! Reading is all it does, so the item is offered inside a virtual collection too (unlike
//! the collage, which writes a PNG beside the originals). The global clipboard shortcut
//! already exists in the registry (topbar.ocr, Ctrl+Alt+O); no new shortcut is added here.
use crate::{collage, warn};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};
use winrust_common::t;
use windows_sys::Win32::Foundation::HWND;

pub(crate) fn label() -> &'static str {
    t!("Распознать текст (OCR)", "Extract text (OCR)", ja: "テキストを抽出 (OCR)", pt: "Extrair texto (OCR)", zh: "提取文字（OCR）", es: "Extraer texto (OCR)", de: "Text erkennen (OCR)", fr: "Extraire le texte (OCR)", tr: "Metni çıkar (OCR)", tw: "擷取文字（OCR）", ko: "텍스트 추출 (OCR)", uk: "Розпізнати текст (OCR)")
}

pub(crate) fn clipboard_label() -> &'static str {
    t!("Распознать текст с картинки из буфера обмена", "Extract text from clipboard image", ja: "クリップボードの画像からテキストを抽出", pt: "Extrair texto da imagem da área de transferência", zh: "提取剪贴板图片文字", es: "Extraer texto de la imagen del portapapeles", de: "Text aus Zwischenablage-Bild erkennen", fr: "Extraire le texte de l’image du presse-papiers", tr: "Panodaki resimden metni çıkar", tw: "擷取剪貼簿圖片文字", ko: "클립보드 이미지에서 텍스트 추출", uk: "Розпізнати текст із картинки в буфері обміну")
}

/// One picture file: the same WIC-decodable set the collage offers (webp/heic/avif read when
/// their Windows codec is installed; wintools names the codec when it is missing). Several
/// pictures at once are not offered: one window per picture would bury the folder window.
pub(crate) fn applies(paths: &[PathBuf]) -> bool {
    matches!(paths, [p] if p.is_file()
        && p.file_name().is_some_and(|n| collage::is_picture_name(&n.to_string_lossy())))
}

/// Where wintools may live, best first: the installed component (per-user, legacy, dev bin —
/// `component_path` already searches those), then beside this exe, then the sibling component
/// folder (portable layouts). Pure: tested below.
fn candidates(component: PathBuf, exe_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut out = vec![component];
    if let Some(dir) = exe_dir {
        out.push(dir.join("wintools.exe"));
        out.push(dir.join("..").join("wintools").join("wintools.exe"));
    }
    out.dedup();
    out
}

/// The arguments for wintools: the picture path travels as one OsString, so a Chinese name
/// (or one that is not valid UTF-8) reaches the OCR window exactly as it is on disk.
/// None = the clipboard image. Pure: tested below.
fn args(file: Option<&Path>) -> Vec<OsString> {
    let mut out = vec![OsString::from("ocr")];
    if let Some(p) = file {
        out.push(p.as_os_str().to_os_string());
    }
    out
}

/// Opens the OCR window on `file` (None: the clipboard image). A missing wintools is said
/// out loud with where it was looked for, never a silent no-op.
pub(crate) fn start(h: HWND, file: Option<&Path>) {
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let component = winrust_common::install::component_path(r"wintools\wintools.exe");
    let found = candidates(component, exe_dir.as_deref()).into_iter().find(|p| p.is_file());
    let started = found.is_some_and(|exe| std::process::Command::new(exe).args(args(file)).spawn().is_ok());
    if !started {
        warn(h, t!("wintools не найден (%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe); сначала установите или обновите инструменты WinRust", "wintools was not found (%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe); install or update the WinRust tools first", zh: "未找到 wintools（%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe），请先安装或更新 WinRust 工具", ja: "wintools が見つかりません (%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe)。WinRust ツールをインストールまたは更新してください", pt: "wintools não encontrado (%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe); instale ou atualize as ferramentas WinRust", tw: "找不到 wintools（%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe），請先安裝或更新 WinRust 工具", uk: "wintools не знайдено (%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe); спочатку встановіть або оновіть інструменти WinRust", es: "No se encontró wintools (%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe); instala o actualiza primero las herramientas de WinRust", fr: "wintools introuvable (%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe) ; installez ou mettez à jour les outils WinRust", de: "wintools nicht gefunden (%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe); bitte zuerst die WinRust-Werkzeuge installieren oder aktualisieren", tr: "wintools bulunamadı (%LOCALAPPDATA%\\Programs\\wintools\\wintools.exe); önce WinRust araçlarını kurun veya güncelleyin"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_to_one_picture_file_only() {
        let dir = std::env::temp_dir().join(format!("rx-ocr-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pic = dir.join("截图 2027.png");
        std::fs::write(&pic, b"x").unwrap();
        let txt = dir.join("note.txt");
        std::fs::write(&txt, b"x").unwrap();
        assert!(applies(std::slice::from_ref(&pic)), "one picture, Chinese name");
        assert!(!applies(std::slice::from_ref(&txt)), "not a picture");
        assert!(!applies(&[pic.clone(), pic.clone()]), "several at once: not offered");
        assert!(!applies(&[]));
        assert!(!applies(&[dir.join("missing.jpg")]), "gone from disk: not offered");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn candidates_try_the_component_then_portable_layouts() {
        let component = PathBuf::from(r"C:\Users\me\AppData\Local\Programs\wintools\wintools.exe");
        let exe_dir = Path::new(r"D:\WinRust\rust-explorer");
        assert_eq!(candidates(component.clone(), Some(exe_dir)), [
            component.clone(),
            PathBuf::from(r"D:\WinRust\rust-explorer\wintools.exe"),
            PathBuf::from(r"D:\WinRust\rust-explorer\..\wintools\wintools.exe"),
        ]);
        assert_eq!(candidates(component.clone(), None), [component]);
    }

    #[test]
    fn args_keep_a_chinese_path_as_one_argument() {
        let pic = Path::new(r"C:\Users\me\图片\发票 扫描件.jpg");
        assert_eq!(args(Some(pic)), [OsString::from("ocr"), pic.as_os_str().to_os_string()]);
        assert_eq!(args(None), [OsString::from("ocr")], "no file: the clipboard image");
    }
}
