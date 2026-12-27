//! File-dialog folder jump (Ctrl+Alt+G by default): while an open/save dialog (`#32770`) is in
//! front, a menu of the usual folders plus recently used ones; picking one types its path into
//! the dialog's file-name box and presses Enter, which is how the common dialog navigates.
//! Anywhere else the key says so and does nothing, so it can never type into the wrong window.

use super::*;

fn known_folder(id: &windows::core::GUID) -> Option<String> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath}};
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        (!path.is_empty()).then_some(path)
    }
}

fn folders() -> Vec<(String, String)> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Profile};
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |label: &str, path: Option<String>| {
        if let Some(path) = path.filter(|p| std::path::Path::new(p).is_dir()) {
            if !out.iter().any(|(_, p)| p.eq_ignore_ascii_case(&path)) {
                out.push((label.to_string(), path));
            }
        }
    };
    push(t!("Рабочий стол", "Desktop", ja: "デスクトップ", pt: "Área de trabalho", zh: "桌面", tw: "桌面", uk: "Робочий стіл", es: "Escritorio", fr: "Bureau", de: "Desktop", tr: "Masaüstü"), known_folder(&FOLDERID_Desktop));
    push(t!("Документы", "Documents", ja: "ドキュメント", pt: "Documentos", zh: "文档", tw: "文件", uk: "Документи", es: "Documentos", fr: "Documents", de: "Dokumente", tr: "Belgeler"), known_folder(&FOLDERID_Documents));
    push(t!("Загрузки", "Downloads", ja: "ダウンロード", pt: "Downloads", zh: "下载", tw: "下載", uk: "Завантаження", es: "Descargas", fr: "Téléchargements", de: "Downloads", tr: "İndirilenler"), known_folder(&FOLDERID_Downloads));
    push(t!("Изображения", "Pictures", ja: "ピクチャ", pt: "Imagens", zh: "图片", tw: "圖片", uk: "Зображення", es: "Imágenes", fr: "Images", de: "Bilder", tr: "Resimler"), known_folder(&FOLDERID_Pictures));
    push(t!("Домашняя папка", "Home folder", ja: "ホーム フォルダー", pt: "Pasta pessoal", zh: "主目录", tw: "主目錄", uk: "Домашня тека", es: "Carpeta personal", fr: "Dossier personnel", de: "Persönlicher Ordner", tr: "Ev klasörü"), known_folder(&FOLDERID_Profile));
    out
}

/// Folders from the shell's Recent links, newest first: the places the user actually opened.
unsafe fn recent_folders(known: &[(String, String)]) -> Vec<(String, String)> {
    let Some(dir) = std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Recent")) else {
        return Vec::new();
    };
    let mut links: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
                .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
                .collect()
        })
        .unwrap_or_default();
    links.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<(String, String)> = Vec::new();
    for (_, lnk) in links.into_iter().take(60) {
        if out.len() >= 5 {
            break;
        }
        let target = crate::lnk_path(&wide(&lnk.to_string_lossy()));
        let path = std::path::Path::new(&target);
        if target.is_empty() || !path.is_dir() {
            continue;
        }
        if known.iter().chain(&out).any(|(_, p)| p.eq_ignore_ascii_case(&target)) {
            continue;
        }
        let name = path.file_name().map_or_else(|| target.clone(), |n| n.to_string_lossy().into_owned());
        out.push((format!("{name} — {target}"), target));
    }
    out
}

pub(super) unsafe fn jump(bar: HWND) {
    let dlg = GetForegroundWindow();
    let mut cls = [0u16; 64];
    let n = if dlg.is_null() { 0 } else { GetClassNameW(dlg, cls.as_mut_ptr(), 64).max(0) as usize };
    if String::from_utf16_lossy(&cls[..n]) != "#32770" {
        say(bar, t!("Переход к папке работает в диалоге открытия/сохранения файла: сначала откройте такой диалог", "Folder jump works inside an open/save file dialog: open one first, then press this shortcut", zh: "快跳只在打开/保存文件对话框里用：先打开一个文件对话框，再按这个快捷键", ja: "フォルダー ジャンプはファイルの開く/保存ダイアログ内でのみ使えます。先にダイアログを開いてください", pt: "O salto para pasta funciona dentro do diálogo de abrir/salvar arquivo: abra um primeiro", tw: "快跳只在開啟/儲存檔案對話方塊裡用：先開啟一個檔案對話方塊，再按這個快速鍵", uk: "Перехід до теки працює в діалозі відкриття/збереження файлу: спочатку відкрийте такий діалог", es: "El salto a carpeta funciona dentro del diálogo de abrir/guardar archivo: abre uno primero", fr: "Le saut vers un dossier fonctionne dans la boîte de dialogue d’ouverture/enregistrement : ouvrez-en une d’abord", de: "Der Ordnersprung funktioniert im Datei-Öffnen/Speichern-Dialog: zuerst einen öffnen", tr: "Klasöre gitme, dosya açma/kaydetme iletişim kutusunda çalışır: önce birini açın").to_string());
        return;
    }
    let known = folders();
    let recent = recent_folders(&known);
    let all: Vec<(String, String)> = known.iter().cloned().chain(recent.iter().cloned()).collect();
    if all.is_empty() {
        return;
    }
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    for (i, (label, _)) in all.iter().enumerate() {
        if i == known.len() && !recent.is_empty() {
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        }
        AppendMenuW(menu, MF_STRING, i + 1, wide(&label.replace('&', "&&")).as_ptr());
    }
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    SetForegroundWindow(bar); // a popup menu needs a foreground owner to dismiss on an outside click
    i18n::style::menus(); // the bar's own menu colours, flow included where the style has it
    let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, bar, null()) as usize;
    DestroyMenu(menu);
    SetForegroundWindow(dlg);
    if let Some((_, path)) = id.checked_sub(1).and_then(|i| all.get(i)) {
        go(dlg, path);
    }
}

unsafe extern "system" fn collect_edits(w: HWND, lp: LPARAM) -> i32 {
    let edits = &mut *(lp as *mut Vec<HWND>);
    let mut cls = [0u16; 32];
    let n = GetClassNameW(w, cls.as_mut_ptr(), 32).max(0) as usize;
    if String::from_utf16_lossy(&cls[..n]).eq_ignore_ascii_case("Edit") && IsWindowVisible(w) != 0 {
        edits.push(w);
    }
    1
}

/// Type `path\` into the file-name box and press Enter. The box is the Edit with id 1148 (edt1),
/// possibly nested in its ComboBoxEx32; without one, Alt+N focuses it and the path is typed.
unsafe fn go(dlg: HWND, path: &str) {
    let target = if path.ends_with('\\') { path.to_string() } else { format!("{path}\\") };
    let mut edits: Vec<HWND> = Vec::new();
    EnumChildWindows(dlg, Some(collect_edits), &mut edits as *mut _ as LPARAM);
    // the file-name box is edt1 (1148), nested in its combo; failing that, the widest Edit is it
    // (the search box at the top of a modern dialog is narrower)
    let width = |e: HWND| { let mut r: RECT = zeroed(); GetWindowRect(e, &mut r); r.right - r.left };
    let edit = edits.iter().copied().find(|&e| GetDlgCtrlID(e) == 1148).or_else(|| edits.iter().copied().max_by_key(|&e| width(e)));
    if let Some(edit) = edit {
        SendMessageW(edit, WM_SETTEXT, 0, wide(&target).as_ptr() as LPARAM);
        PostMessageW(edit, WM_KEYDOWN, VK_RETURN as usize, 0);
        PostMessageW(edit, WM_KEYUP, VK_RETURN as usize, 0);
        return;
    }
    let mut v = vec![key_input(VK_MENU, 0, TAG), key_input(b'N' as u16, 0, TAG), key_input(b'N' as u16, KEYEVENTF_KEYUP, TAG), key_input(VK_MENU, KEYEVENTF_KEYUP, TAG)];
    for unit in target.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            let mut i: INPUT = zeroed();
            i.r#type = INPUT_KEYBOARD;
            i.Anonymous.ki.wScan = unit;
            i.Anonymous.ki.dwFlags = flags;
            i.Anonymous.ki.dwExtraInfo = TAG;
            v.push(i);
        }
    }
    v.push(key_input(VK_RETURN, 0, TAG));
    v.push(key_input(VK_RETURN, KEYEVENTF_KEYUP, TAG));
    SendInput(v.len() as u32, v.as_ptr(), size_of::<INPUT>() as i32);
}
