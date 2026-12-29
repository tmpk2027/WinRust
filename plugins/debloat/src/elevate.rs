//! One UAC prompt for the system part only: a standard-user run does the
//! per-user items itself, then re-runs this same exe elevated with an
//! internal `--apply-system` / `--undo-system` flag for the system items, so
//! no feature is dropped and nobody has to right-click "run as administrator".
//! The elevated child writes to a result file in the signed-in user's folder;
//! the parent streams it line by line while waiting, so progress and the
//! per-item result stay visible and accurate. No system work, no prompt.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use winrust_common::{t, tf, utf16::wide};

pub(crate) enum ElevateError {
    /// The user said no at the UAC prompt: the system part was not done.
    Cancelled,
    Failed(String),
}

/// This process's user SID, passed to the elevated child so per-user paths
/// and the winget task still name the signed-in user when UAC was answered
/// with a different administrator account.
fn current_sid() -> Option<String> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree},
        Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut len = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
        let mut buf = vec![0u8; len as usize];
        let ok = len > 0
            && GetTokenInformation(token, TokenUser, buf.as_mut_ptr() as *mut _, len, &mut len) != 0;
        CloseHandle(token);
        if !ok {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut text: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 || text.is_null() {
            return None;
        }
        let n = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text as *mut _);
        winrust_common::reg::valid_sid(&sid).then_some(sid)
    }
}

/// The folder the result file lives in: the signed-in user's debloat folder,
/// the same place the per-user undo journal is.
fn result_dir() -> Option<PathBuf> {
    winrust_common::install::local_data_dir().map(|d| d.join("debloat"))
}

/// Child side, before anything is printed: remember whose session this is and
/// send stdout/stderr to the result file the parent is streaming. The path is
/// only honoured inside the signed-in user's own debloat folder and never
/// through a link, so an elevated run cannot be aimed at another file.
pub(crate) fn child_setup(sid: Option<&str>, result_file: Option<&Path>) -> Result<(), String> {
    if let Some(sid) = sid.filter(|s| winrust_common::reg::valid_sid(s)) {
        // SAFETY: single-threaded here, before any worker thread starts.
        unsafe { std::env::set_var(winrust_common::reg::SID_ENV, sid) };
    }
    let Some(path) = result_file else { return Ok(()) };
    let dir = result_dir().ok_or_else(|| "result folder".to_string())?;
    let name_ok = path.file_name().is_some_and(|n| {
        let n = n.to_string_lossy();
        n.starts_with("result-") && n.ends_with(".txt")
    });
    if path.parent() != Some(dir.as_path()) || !name_ok
        || fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err(tf!("неверный файл результата {}", "invalid result file {}", ja: "結果ファイル {} が無効です", pt: "arquivo de resultado inválido {}", zh: "结果文件 {} 无效", es: "archivo de resultado no válido {}", de: "ungültige Ergebnisdatei {}", fr: "fichier de résultat invalide {}", tr: "geçersiz sonuç dosyası {}", tw: "結果檔案 {} 無效", ko: "잘못된 결과 파일 {}", uk: "неприпустимий файл результату {}", path.display()));
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = OpenOptions::new().create(true).append(true).open(path).map_err(|e| e.to_string())?;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
    let handle = file.as_raw_handle();
    unsafe {
        SetStdHandle(STD_OUTPUT_HANDLE, handle);
        SetStdHandle(STD_ERROR_HANDLE, handle);
    }
    // The handle must stay open for the whole run; the OS closes it at exit.
    std::mem::forget(file);
    Ok(())
}

/// Appends the child's final verdict to the result file directly, so the
/// parent can report the outcome even if stdout redirection did not take.
pub(crate) fn child_verdict(result_file: Option<&Path>, ok: bool) {
    if let Some(path) = result_file {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{}", if ok {
                t!("системная часть: готово", "system part: done", ja: "システム部分: 完了", pt: "parte de sistema: pronto", zh: "系统部分：完成", es: "parte de sistema: listo", de: "Systemteil: fertig", fr: "partie système : terminé", tr: "sistem kısmı: tamamlandı", tw: "系統部分：完成", ko: "시스템 부분: 완료", uk: "системна частина: готово")
            } else {
                t!("системная часть: были ошибки (см. выше)", "system part: some items failed (see above)", ja: "システム部分: 一部失敗しました (上記参照)", pt: "parte de sistema: alguns itens falharam (veja acima)", zh: "系统部分：有项目失败（见上）", es: "parte de sistema: algunos elementos fallaron (ver arriba)", de: "Systemteil: einige Einträge fehlgeschlagen (siehe oben)", fr: "partie système : certains éléments ont échoué (voir ci-dessus)", tr: "sistem kısmı: bazı öğeler başarısız (yukarıya bakın)", tw: "系統部分：有項目失敗（見上）", ko: "시스템 부분: 일부 항목 실패(위 참조)", uk: "системна частина: були помилки (див. вище)")
            });
        }
    }
}

/// Re-runs this exe elevated with `args` (the internal system-only flags),
/// waits for it, streams its output as it goes, and returns its exit code.
/// Called only when system work really is waiting: that is the one prompt.
pub(crate) fn run_elevated(args: &[String]) -> Result<u32, ElevateError> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::{
            Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_HIDE,
        },
    };
    let exe = std::env::current_exe().map_err(|e| ElevateError::Failed(e.to_string()))?;
    let dir = result_dir().ok_or_else(|| ElevateError::Failed("result folder".into()))?;
    fs::create_dir_all(&dir).map_err(|e| ElevateError::Failed(e.to_string()))?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let result = dir.join(format!("result-{}-{stamp}.txt", std::process::id()));
    File::create(&result).map_err(|e| ElevateError::Failed(e.to_string()))?;
    let mut full: Vec<String> = args.to_vec();
    if let Some(sid) = current_sid() {
        full.push("--sid".into());
        full.push(sid);
    }
    full.push("--result-file".into());
    full.push(result.display().to_string());
    // Arguments are our own flags, group names and paths: quote what needs it.
    let params = full.iter().map(|a| {
        if a.contains([' ', '"']) { format!("\"{}\"", a.replace('"', "\\\"")) } else { a.clone() }
    }).collect::<Vec<_>>().join(" ");
    println!("{}", t!("Обычные пункты не требуют администратора. Сейчас один раз появится запрос подтверждения администратора — только для системных пунктов, как в оригинале. Отмена означает, что системные пункты не будут выполнены.", "Per-user items need no administrator. One administrator confirmation will now pop up, only for the system items, exactly as in the original. Cancelling leaves the system items undone.", ja: "ユーザー項目に管理者は不要です。システム項目のためだけに、管理者確認が一度表示されます (オリジナルと同じ)。キャンセルするとシステム項目は実行されません。", pt: "Itens do usuário não precisam de administrador. Uma confirmação de administrador aparecerá agora, só para os itens de sistema, como no original. Cancelar deixa os itens de sistema sem fazer.", zh: "普通项不需要管理员。现在会弹出一次管理员确认，只用于系统项，和原版一样。取消则系统项不执行。", es: "Los elementos del usuario no necesitan administrador. Ahora aparecerá una confirmación de administrador, solo para los elementos de sistema, como en el original. Cancelar deja los elementos de sistema sin hacer.", de: "Benutzereinträge brauchen keinen Administrator. Jetzt erscheint einmal eine Administratorbestätigung, nur für die Systemeinträge, wie im Original. Abbrechen lässt die Systemeinträge unerledigt.", fr: "Les éléments utilisateur ne demandent pas d’administrateur. Une confirmation d’administrateur va apparaître, uniquement pour les éléments système, comme dans l’original. Annuler laisse les éléments système non faits.", tr: "Kullanıcı öğeleri yönetici istemez. Şimdi yalnızca sistem öğeleri için, özgünündeki gibi bir kez yönetici onayı çıkacak. İptal etmek sistem öğelerini yapılmamış bırakır.", tw: "普通項目不需系統管理員。現在會彈出一次系統管理員確認，只用於系統項目，和原版一樣。取消則系統項目不執行。", ko: "사용자 항목은 관리자가 필요 없습니다. 이제 시스템 항목만을 위해 원래 버전처럼 관리자 확인이 한 번 나타납니다. 취소하면 시스템 항목은 수행되지 않습니다.", uk: "Користувацькі пункти не потребують адміністратора. Зараз один раз з’явиться підтвердження адміністратора — лише для системних пунктів, як в оригіналі. Скасування означає, що системні пункти не буде виконано."));
    let _ = std::io::stdout().flush();
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params = wide(&params);
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = params.as_ptr();
    sei.nShow = SW_HIDE;
    if unsafe { ShellExecuteExW(&mut sei) } == 0 || sei.hProcess.is_null() {
        let err = unsafe { GetLastError() };
        let _ = fs::remove_file(&result);
        return Err(if err == 1223 { ElevateError::Cancelled } else { ElevateError::Failed(format!("runas: {err}")) });
    }
    // Stream the child's per-item output while it works (100 ms poll), so the
    // window never looks frozen; the exit code is the authoritative verdict.
    let mut shown = 0u64;
    let drain = |shown: &mut u64| {
        if let Ok(mut f) = File::open(&result) {
            if f.seek(SeekFrom::Start(*shown)).is_ok() {
                let mut buf = Vec::new();
                if f.read_to_end(&mut buf).is_ok() && !buf.is_empty() {
                    *shown += buf.len() as u64;
                    print!("{}", String::from_utf8_lossy(&buf));
                    let _ = std::io::stdout().flush();
                }
            }
        }
    };
    let mut code = 1u32;
    unsafe {
        while WaitForSingleObject(sei.hProcess, 100) == 0x102 { // WAIT_TIMEOUT
            drain(&mut shown);
        }
        GetExitCodeProcess(sei.hProcess, &mut code);
        CloseHandle(sei.hProcess);
    }
    drain(&mut shown);
    let _ = fs::remove_file(&result);
    Ok(code)
}
