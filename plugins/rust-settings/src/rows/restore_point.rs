//! System Protection restore points (batch 2), on the System page.
//! Creating one is a real own action through the documented WMI
//! `SystemRestore.CreateRestorePoint` method (`root\default`, type
//! MODIFY_SETTINGS = 12, event BEGIN_SYSTEM_CHANGE = 100 — the scriptable
//! equivalent of `SRSetRestorePoint`), run elevated through one UAC prompt
//! into this exe again (`--restore-point`, like `--pause-updates`) in a
//! background thread, because a snapshot can take minutes and must not
//! freeze the window. Success is only claimed after reading the restore
//! points back and finding a new sequence number: Windows silently skips
//! an application-created point when one was already made in the last
//! 24 hours (the native frequency limit), and that skip is said out loud
//! instead of faked — no registry value is changed to bypass it. Turning
//! System Protection on/off, its disk space and actually restoring stay
//! in Windows' own dialogs, labelled as such (restoring restarts the PC
//! and rolls back system files, so it is not reimplemented here).

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// What one creation attempt really did; the helper's exit code carries it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Outcome {
    Created,
    /// Windows answered success but made no new point (the 24-hour rule).
    Skipped,
    Failed,
    /// The elevated helper never started (Win32 error); nothing was tried.
    LaunchFailed(u32),
    /// The helper outlived the wait and may still be creating the point.
    TimedOut,
}

impl Outcome {
    fn code(self) -> i32 {
        match self {
            Outcome::Created => 0,
            Outcome::Failed | Outcome::LaunchFailed(_) | Outcome::TimedOut => 1,
            Outcome::Skipped => 3,
        }
    }
    fn from_code(code: u32) -> Outcome {
        match code {
            0 => Outcome::Created,
            3 => Outcome::Skipped,
            _ => Outcome::Failed,
        }
    }
}

/// The verdict from the sequence numbers read before and after: only a
/// strictly newer point counts as created, whatever the method returned.
fn verdict(before: Option<u32>, after: Option<u32>) -> Outcome {
    match (before, after) {
        (Some(b), Some(a)) if a > b => Outcome::Created,
        (None, Some(_)) => Outcome::Created, // there was no point at all before
        _ => Outcome::Skipped,
    }
}

fn description() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let when = super::pause_updates::format_iso(now)[..16].replace('T', " ");
    tf!("WinRust: точка восстановления вручную {when} UTC", "WinRust manual restore point {when} UTC", zh: "WinRust 手动还原点 {when} UTC", tw: "WinRust 手動還原點 {when} UTC", uk: "WinRust: точка відновлення вручну {when} UTC")
}

// --- WMI (root\default, the documented SystemRestore class) ---

fn connect() -> Option<windows::Win32::System::Wmi::IWbemServices> {
    use windows::{
        Win32::System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE},
            Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
            Wmi::{IWbemLocator, WbemLocator},
        },
        core::BSTR,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let svc = loc.ConnectServer(&BSTR::from(r"root\default"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None).ok()?;
        CoSetProxyBlanket(&svc, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).ok()?;
        Some(svc)
    }
}

fn variant_u32(v: &windows::Win32::System::Variant::VARIANT) -> Option<u32> {
    use windows::Win32::System::Variant::{VARIANT, VARIANT_NOVALUEPROP, VT_EMPTY, VT_I8, VT_NULL, VariantChangeType};
    if matches!(v.vt(), VT_EMPTY | VT_NULL) {
        return None;
    }
    let mut out = VARIANT::default();
    unsafe {
        VariantChangeType(&mut out, v, VARIANT_NOVALUEPROP, VT_I8).ok()?;
        u32::try_from(out.Anonymous.Anonymous.Anonymous.llVal).ok()
    }
}

fn prop_u32(o: &windows::Win32::System::Wmi::IWbemClassObject, name: &str) -> Option<u32> {
    let mut v = windows::Win32::System::Variant::VARIANT::default();
    unsafe { o.Get(&windows::core::HSTRING::from(name), 0, &mut v, None, None).ok()?; }
    variant_u32(&v)
}

/// The newest restore point's sequence number (None: no points yet);
/// the outer None means the list could not be read at all, so a creation
/// could not be verified and must not be claimed.
fn newest(svc: &windows::Win32::System::Wmi::IWbemServices) -> Option<Option<u32>> {
    use windows::{
        Win32::System::Wmi::{IEnumWbemClassObject, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY},
        core::BSTR,
    };
    unsafe {
        let e: IEnumWbemClassObject = svc
            .ExecQuery(&BSTR::from("WQL"), &BSTR::from("SELECT SequenceNumber FROM SystemRestore"), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)
            .ok()?;
        let mut best: Option<u32> = None;
        loop {
            let mut objs: [Option<windows::Win32::System::Wmi::IWbemClassObject>; 16] = Default::default();
            let mut n = 0u32;
            let hr = e.Next(60_000, &mut objs, &mut n);
            for o in objs.iter_mut().take(n as usize).filter_map(Option::take) {
                best = best.max(prop_u32(&o, "SequenceNumber"));
            }
            if hr.is_err() {
                return None;
            }
            if n == 0 {
                return Some(best); // WBEM_S_FALSE: the enumeration is done
            }
        }
    }
}

/// Creates one point and verifies it by reading the list back.
fn create() -> Outcome {
    use windows::{
        Win32::System::{Variant::VARIANT, Wmi::IWbemClassObject},
        core::{BSTR, HSTRING},
    };
    let Some(svc) = connect() else { return Outcome::Failed };
    let Some(before) = newest(&svc) else { return Outcome::Failed };
    let made = (|| unsafe {
        let mut cls: Option<IWbemClassObject> = None;
        svc.GetObject(&BSTR::from("SystemRestore"), Default::default(), None, Some(&mut cls), None).ok()?;
        let mut sig: Option<IWbemClassObject> = None;
        cls?.GetMethod(&HSTRING::from("CreateRestorePoint"), 0, &mut sig, std::ptr::null_mut()).ok()?;
        let args = sig?.SpawnInstance(0).ok()?;
        args.Put(&HSTRING::from("Description"), 0, &VARIANT::from(description().as_str()), 0).ok()?;
        args.Put(&HSTRING::from("RestorePointType"), 0, &VARIANT::from(12u32), 0).ok()?; // MODIFY_SETTINGS
        args.Put(&HSTRING::from("EventType"), 0, &VARIANT::from(100u32), 0).ok()?; // BEGIN_SYSTEM_CHANGE
        let mut out: Option<IWbemClassObject> = None;
        svc.ExecMethod(&BSTR::from("SystemRestore"), &BSTR::from("CreateRestorePoint"), Default::default(), None, &args, Some(&mut out), None).ok()?;
        // S_OK on the COM call is not proof: the method's own ReturnValue decides.
        out.and_then(|o| prop_u32(&o, "ReturnValue"))
    })();
    if made != Some(0) {
        return Outcome::Failed;
    }
    match newest(&svc) {
        Some(after) => verdict(before, after),
        None => Outcome::Failed, // cannot read it back: never claim it
    }
}

/// Entry point for the elevated helper: `rust-settings.exe --restore-point`
/// (a trailing `--sid …` from elevate.rs is accepted and ignored; anything
/// else writes nothing). Exit code: 0 created and verified, 1 failed,
/// 2 invalid arguments, 3 Windows skipped a new point (24-hour rule).
pub(crate) fn run_cli(args: &[String]) -> i32 {
    match args {
        [] => create().code(),
        [a, _] if a == "--sid" => create().code(),
        _ => 2,
    }
}

// --- the rows and the click ---

static BUSY: AtomicBool = AtomicBool::new(false);

/// A click on "Create a restore point now": asks for administrator rights
/// by default (one UAC prompt) and creates in a thread, reporting the
/// verified outcome in the bottom bar. A second click while one is being
/// made says so instead of starting another.
pub(crate) fn run(note: fn(String)) {
    if BUSY.swap(true, Ordering::SeqCst) {
        note(t!("Точка восстановления уже создаётся, дождитесь завершения и не нажимайте повторно.", "A restore point is already being created; wait for it to finish instead of clicking again.", zh: "还原点正在创建，请等它完成，不要重复点击。", tw: "還原點正在建立，請等它完成，不要重複點選。", uk: "Точка відновлення вже створюється, дочекайтеся завершення й не натискайте повторно.").into());
        return;
    }
    let admin = winrust_common::proc::elevated();
    note(if admin {
        t!("Создаётся точка восстановления, это может занять несколько минут; параметрами можно пользоваться дальше.", "Creating a restore point, which can take a few minutes; Settings stays usable meanwhile.", zh: "正在创建还原点，可能需要几分钟；期间可以继续使用设置。", tw: "正在建立還原點，可能需要幾分鐘；期間可以繼續使用設定。", uk: "Створюється точка відновлення, це може тривати кілька хвилин; параметрами можна користуватися далі.").into()
    } else {
        t!("Запрашиваются права администратора: выберите «Да» в системном запросе, дальше создание продолжится само и может занять несколько минут.", "Requesting administrator rights: choose Yes in the system prompt and creation continues on its own, which can take a few minutes.", zh: "正在请求管理员权限，请在系统弹窗点「是」，随后自动创建，可能需要几分钟。", tw: "正在請求系統管理員權限，請在系統彈窗點「是」，隨後自動建立，可能需要幾分鐘。", uk: "Запит прав адміністратора: натисніть «Так» у системному вікні, далі створення продовжиться саме й може тривати кілька хвилин.").into()
    });
    std::thread::spawn(move || {
        let outcome = if admin {
            Some(create())
        } else {
            // no exe path is a launch failure, not a cancellation
            match std::env::current_exe() {
                Err(_) => Some(Outcome::LaunchFailed(2)),
                Ok(exe) => match super::elevate::execute(&exe, &["--restore-point"], false) {
                super::elevate::Outcome::Done(code) => Some(Outcome::from_code(code)),
                super::elevate::Outcome::Cancelled => None,
                // never started / still running is not "creation failed":
                // say which, instead of blaming protection or disk space
                super::elevate::Outcome::LaunchFailed(code) => Some(Outcome::LaunchFailed(code)),
                super::elevate::Outcome::TimedOut => Some(Outcome::TimedOut),
                }
            }
        };
        BUSY.store(false, Ordering::SeqCst);
        note(match outcome {
            Some(Outcome::Created) => t!("Точка восстановления создана, новая запись проверена.", "Restore point created; the new entry was read back and verified.", zh: "还原点已创建，并核对到新记录。", tw: "還原點已建立，並核對到新記錄。", uk: "Точку відновлення створено, новий запис перевірено.").into(),
            Some(Outcome::Skipped) => t!("Windows не создала новую точку: обычно это значит, что одна уже создавалась за последние 24 часа (родное ограничение). Принудительно создать можно кнопкой в параметрах защиты системы ниже.", "Windows made no new point: usually one was already created in the last 24 hours (the native limit). The Create button in System Protection settings below can still force one.", zh: "Windows 没有新建还原点：通常是 24 小时内已经创建过一个（原生限制）。想强制新建可用下面「系统保护设置」里的创建按钮。", tw: "Windows 沒有新建還原點：通常是 24 小時內已經建立過一個（原生限制）。想強制新建可用下面「系統保護設定」裡的建立按鈕。", uk: "Windows не створила нову точку: зазвичай одну вже створювали за останні 24 години (рідне обмеження). Примусово створити можна кнопкою в параметрах захисту системи нижче.").into(),
            Some(Outcome::LaunchFailed(code)) => tf!("Не удалось запустить создание точки восстановления: Windows отказала в запуске помощника (ошибка {}), точка не создана.", "Could not start creating a restore point: Windows refused to launch the helper (error {}), no point was created.", zh: "还原点创建没启动起来：Windows 拒绝启动辅助程序（错误 {}），没有创建还原点。", tw: "還原點建立沒啟動起來：Windows 拒絕啟動輔助程式（錯誤 {}），沒有建立還原點。", uk: "Не вдалося запустити створення точки відновлення: Windows відмовила в запуску помічника (помилка {}), точку не створено.", code),
            Some(Outcome::TimedOut) => t!("Создание точки восстановления не завершилось за 10 минут и может ещё идти в фоне: результат пока неизвестен, проверьте список точек позже, не нажимайте повторно сразу.", "Creating the restore point did not finish within 10 minutes and may still be running in the background: the result is not known yet, check the point list later instead of clicking again at once.", zh: "还原点创建 10 分钟还没结束，可能还在后台运行：结果还不确定，稍后查看还原点列表，不要马上重复点。", tw: "還原點建立 10 分鐘還沒結束，可能還在背景執行：結果還不確定，稍後查看還原點清單，不要馬上重複點。", uk: "Створення точки відновлення не завершилося за 10 хвилин і може ще йти у фоні: результат поки невідомий, перевірте список точок пізніше, не натискайте повторно одразу.").into(),
            Some(Outcome::Failed) => t!("Точку восстановления создать не удалось: проверьте, что защита системы включена (пункт ниже) и хватает места на диске, затем попробуйте ещё раз.", "Could not create a restore point: check that System Protection is on (the entry below) and the disk has room, then try again.", zh: "还原点没创建成功：请确认系统保护已开启（见下面入口）、磁盘空间足够，再重试。", tw: "還原點沒建立成功：請確認系統保護已開啟（見下面入口）、磁碟空間足夠，再重試。", uk: "Не вдалося створити точку відновлення: перевірте, що захист системи увімкнено (пункт нижче) і на диску вистачає місця, потім спробуйте ще раз.").into(),
            None => t!("Запрос прав администратора отменён, точка восстановления не создана; нажмите ещё раз, чтобы запросить снова.", "Administrator prompt cancelled, no restore point was created; click again to request rights again.", zh: "已取消管理员确认，还原点没有创建；再点一次会重新请求权限。", tw: "已取消系統管理員確認，還原點沒有建立；再點一次會重新請求權限。", uk: "Запит прав адміністратора скасовано, точку відновлення не створено; клацніть ще раз, щоб запитати знову.").into(),
        });
    });
}

/// The System Protection section of the System page.
pub(crate) fn rows() -> Vec<Row> {
    let in_tool = || t!("в системном средстве", "in the system tool", zh: "在系统工具中", tw: "在系統工具中", uk: "у системному засобі").into();
    vec![
        Row::Header(t!("Защита системы и точки восстановления", "System Protection & restore points", zh: "系统保护与还原点", tw: "系統保護與還原點", uk: "Захист системи й точки відновлення").into()),
        Row::Hint(
            Box::new(Row::Item(
                t!("Создать точку восстановления сейчас…", "Create a restore point now…", zh: "立即创建还原点…", tw: "立即建立還原點…", uk: "Створити точку відновлення зараз…").into(),
                t!("нужны права администратора", "needs administrator rights", zh: "需要管理员权限", tw: "需要系統管理員權限", uk: "потрібні права адміністратора").into(),
                Cmd::RestorePoint,
            )),
            t!("Нужна включённая защита системы. После нажатия появится один системный запрос, создание идёт в фоне и может занять несколько минут. Windows сама пропускает создание, если точка уже создавалась за последние 24 часа, — об этом будет сказано прямо, ограничение не обходится.", "System Protection must be on. One system prompt appears after the click; creation runs in the background and can take a few minutes. Windows itself skips creating one when a point was already made in the last 24 hours — that is said plainly, the limit is not bypassed.", zh: "需要已开启系统保护。点击后弹一次系统确认，后台创建可能需要几分钟。24 小时内已创建过时 Windows 会跳过新建，会明说，不绕过这个限制。", tw: "需要已開啟系統保護。點選後彈一次系統確認，背景建立可能需要幾分鐘。24 小時內已建立過時 Windows 會跳過新建，會明說，不繞過這個限制。", uk: "Потрібен увімкнений захист системи. Після натискання з'явиться один системний запит, створення йде у фоні й може тривати кілька хвилин. Windows сама пропускає створення, якщо точку вже створювали за останні 24 години, — про це буде сказано прямо, обмеження не обходиться.").into(),
        ),
        Row::Item(
            t!("Параметры защиты системы (вкл/выкл, место на диске)…", "System Protection settings (on/off, disk space)…", zh: "系统保护设置（开启/关闭、磁盘空间）…", tw: "系統保護設定（開啟/關閉、磁碟空間）…", uk: "Параметри захисту системи (увімк/вимк, місце на диску)…").into(),
            in_tool(),
            Cmd::SysTool("protection"),
        ),
        Row::Hint(
            Box::new(Row::Item(
                t!("Восстановление системы (вернуться к точке)…", "System Restore (go back to a point)…", zh: "系统还原（恢复到某个还原点）…", tw: "系統還原（還原到某個還原點）…", uk: "Відновлення системи (повернутися до точки)…").into(),
                in_tool(),
                Cmd::SysTool("restore"),
            )),
            t!("Восстановление перезагружает компьютер и откатывает системные файлы и параметры, поэтому оно оставлено в собственном мастере Windows, а не сделано здесь заново.", "Restoring restarts the PC and rolls back system files and settings, so it stays in Windows' own wizard instead of being reimplemented here.", zh: "还原会重启电脑并回滚系统文件与设置，所以保留在 Windows 自己的向导里，这里不自有实现。", tw: "還原會重新啟動電腦並回復系統檔案與設定，所以保留在 Windows 自己的精靈裡，這裡不自有實作。", uk: "Відновлення перезавантажує комп'ютер і відкочує системні файли й параметри, тому воно лишається у власному майстрі Windows, а не зроблене тут заново.").into(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_sequence_counts_as_created() {
        assert_eq!(verdict(Some(41), Some(42)), Outcome::Created);
        assert_eq!(verdict(None, Some(1)), Outcome::Created, "the first point ever");
        assert_eq!(verdict(Some(41), Some(41)), Outcome::Skipped, "the 24-hour skip reuses the old point");
        assert_eq!(verdict(Some(41), None), Outcome::Skipped);
        assert_eq!(verdict(None, None), Outcome::Skipped);
        assert_eq!(verdict(Some(41), Some(40)), Outcome::Skipped, "pruned points never look new");
    }

    #[test]
    fn exit_codes_round_trip_and_unknown_means_failed() {
        for o in [Outcome::Created, Outcome::Skipped, Outcome::Failed] {
            assert_eq!(Outcome::from_code(o.code() as u32), o);
        }
        assert_eq!(Outcome::from_code(2), Outcome::Failed);
        assert_eq!(Outcome::from_code(99), Outcome::Failed);
    }

    #[test]
    fn rows_offer_create_and_labelled_system_jumps() {
        let rows = rows();
        assert_eq!(rows.len(), 4);
        assert!(matches!(&rows[1], Row::Hint(inner, _) if matches!(**inner, Row::Item(_, _, Cmd::RestorePoint))));
        assert!(matches!(&rows[2], Row::Item(_, _, Cmd::SysTool("protection"))));
        assert!(matches!(&rows[3], Row::Hint(inner, _) if matches!(**inner, Row::Item(_, _, Cmd::SysTool("restore")))));
        let d = description();
        assert!(d.contains("WinRust") && d.contains("UTC") && d.chars().count() < 200, "{d}");
    }

    #[test]
    fn bad_helper_args_create_nothing() {
        assert_eq!(run_cli(&["x".into()]), 2);
        assert_eq!(run_cli(&["--sid".into()]), 2, "a dangling --sid is not a request");
        assert_eq!(run_cli(&["--sid".into(), "S-1-5-21-1".into(), "extra".into()]), 2);
    }
}
