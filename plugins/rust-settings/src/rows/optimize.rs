//! System slimming and one-click optimization (System page). The slimming
//! feature is its own section: four switchable groups (promoted/preinstalled
//! content, telemetry/ad ID/tracking, Copilot/Recall/Click to Do, Bing web
//! search and Edge AI) that one click disables and one click restores, each
//! group also on its own switch, plus the classic full right-click menu
//! (on by default). Below it the broader Win11Debloat-style one-click
//! optimization stays. The work itself is the reversible `debloat.exe`
//! (old values journaled, `--undo` restores them) plus `purge.exe` for
//! removing already-installed preinstalled apps, which no click can
//! restore (Store/winget only) and so stays a separate confirmed action.
//! Only fixed argument arrays to our own installed exes, never a shell string.
use super::*;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
const NEW_CONSOLE: u32 = 0x0000_0010; // CREATE_NEW_CONSOLE
pub(crate) fn exe(rel: &str) -> Option<PathBuf> {
    let p = winrust_common::install::component_path(rel);
    p.is_file().then_some(p)
}
/// This row's own undo journal (the background group only): the base group's
/// journal is another feature's record and must not read as this row applied.
fn applied() -> bool { journal("undo-background.txt") }
fn state_text() -> String {
    if exe(r"debloat\debloat.exe").is_none() {
        t!("未安装", "Not installed", zh: "未安装", tw: "未安裝", uk: "Не встановлено").into()
    } else if applied() {
        t!("已优化，可恢复", "Optimized, can restore", zh: "已优化，可恢复", tw: "已最佳化，可還原", uk: "Оптимізовано, можна відновити").into()
    } else {
        t!("未优化", "Not optimized", zh: "未优化", tw: "未最佳化", uk: "Не оптимізовано").into()
    }
}
/// The four slimming groups, in row order: debloat group name, undo file.
const GROUPS: [(&str, &str); 4] = [
    ("promo", "undo-promo.txt"),
    ("telemetry", "undo-telemetry.txt"),
    ("ai", "undo-ai.txt"),
    ("bing", "undo-bing.txt"),
];
pub(crate) fn journal(file: &str) -> bool {
    let user = winrust_common::install::local_data_dir().map(|d| d.join("debloat").join(file));
    let system = PathBuf::from(winrust_common::launch::program_data_dir()).join("winrust-debloat").join(file);
    [user, Some(system)].into_iter().flatten().any(|p| std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() > 0))
}
/// A group reads as disabled only when every item of it really is (rows/slim_state.rs).
use super::slim_state::group_on;
fn slim_on(i: usize) -> Option<bool> { exe(r"debloat\debloat.exe").map(|_| group_on(i)) }
fn promo_on() -> Option<bool> { slim_on(0) } fn telemetry_on() -> Option<bool> { slim_on(1) }
fn ai_on() -> Option<bool> { slim_on(2) } fn bing_on() -> Option<bool> { slim_on(3) }
fn slim_state_text() -> String {
    if exe(r"debloat\debloat.exe").is_none() {
        return t!("未安装", "Not installed", zh: "未安装", tw: "未安裝", uk: "Не встановлено").into();
    }
    let states: Vec<_> = (0..4).map(super::slim_state::state).collect();
    let n = states.iter().filter(|(done, total, _)| done == total).count();
    let partial = states.iter().filter(|(done, total, _)| *done > 0 && done < total).count();
    if partial > 0 {
        tf!("已禁用 {n}/4，{partial} 组部分完成", "{n}/4 disabled, {partial} partly", zh: "已禁用 {n}/4，{partial} 组部分完成", tw: "已停用 {n}/4，{partial} 組部分完成", uk: "Вимкнено {n}/4, {partial} частково")
    } else {
        tf!("已禁用 {n}/4", "{n}/4 disabled", zh: "已禁用 {n}/4", tw: "已停用 {n}/4", uk: "Вимкнено {n}/4")
    }
}
/// Classic full right-click menu: on by default; only opting out leaves
/// the short-menu marker rust-explorer reads.
fn short_menu_marker() -> Option<PathBuf> {
    std::env::var_os("APPDATA").filter(|v| !v.is_empty()).map(|v| PathBuf::from(v).join(r"rust-explorer\short-menu"))
}
fn classic_on() -> Option<bool> {
    // both sides, not just our marker: WinRust's menu (marker absent) and
    // native Explorer's CLSID override (empty default value) must agree
    short_menu_marker().map(|m| classic_state(!m.exists(), native_classic()) == Classic::On)
}
fn native_classic() -> bool { winrust_common::reg::get_text(&format!(r"HKCU\{CLASSIC_KEY}"), "").as_deref() == Some("") }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Classic { On, Off, Mismatch }
fn classic_state(own_on: bool, native_on: bool) -> Classic {
    match (own_on, native_on) { (true, true) => Classic::On, (false, false) => Classic::Off, _ => Classic::Mismatch }
}

const CLASSIC_KEY: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32";

pub(crate) fn rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    let hint = |label: String, value: String, cmd: Cmd, text: &str| Row::Hint(Box::new(Row::Item(label, value, cmd)), text.into());
    let switch = |row: Row, text: &str| Row::Hint(Box::new(row), text.into());
    let mut rows = vec![
        head(t!("系统精简", "System slimming", zh: "系统精简", tw: "系統精簡", uk: "Спрощення системи")),
        hint(
            t!("一键禁用（前四项）", "Disable all four in one click", zh: "一键禁用（前四项）", tw: "一鍵停用（前四項）", uk: "Вимкнути всі чотири в один клік").into(),
            slim_state_text(),
            Cmd::Optimize(4),
            t!("预装推广、遥测追踪、Copilot/Recall/Click to Do、Bing 与 Edge AI 一起禁用；旧值先记录，可一键恢复；点击后默认请求管理员权限，点「是」后自动继续。已装的预装应用卸载在下面单独确认，不混进一键", "Disables promoted/preinstalled content, telemetry and tracking, Copilot/Recall/Click to Do, and Bing with Edge AI together; old values are journaled, one click restores them; clicking requests administrator rights by default and continues after Yes. Removing already-installed apps is confirmed separately below, never folded into one click", zh: "预装推广、遥测追踪、Copilot/Recall/Click to Do、Bing 与 Edge AI 一起禁用；旧值先记录，可一键恢复；点击后默认请求管理员权限，点「是」后自动继续。已装的预装应用卸载在下面单独确认，不混进一键", tw: "預裝推廣、遙測追蹤、Copilot/Recall/Click to Do、Bing 與 Edge AI 一起停用；舊值先記錄，可一鍵還原，系統項目彈一次系統管理員確認。已裝的預裝應用程式解除安裝在下面單獨確認，不混進一鍵", uk: "Вимикає рекламний/попередньо встановлений контент, телеметрію і стеження, Copilot/Recall/Click to Do та Bing з Edge AI разом; старі значення записуються, один клік відновлює, системні пункти раз запитають права адміністратора. Видалення вже встановлених програм підтверджується окремо нижче"),
        ),
        hint(
            t!("一键恢复（前四项）", "Restore all four in one click", zh: "一键恢复（前四项）", tw: "一鍵還原（前四項）", uk: "Відновити всі чотири в один клік").into(),
            String::new(),
            Cmd::Optimize(5),
            t!("把前四项恢复成禁用前的样子（已卸载的预装应用只能从商店装回，不在这里）", "Puts the four groups back as they were before disabling (removed preinstalled apps come back only from the Store, not here)", zh: "把前四项恢复成禁用前的样子（已卸载的预装应用只能从商店装回，不在这里）", tw: "把前四項還原成停用前的樣子（已解除安裝的預裝應用程式只能從商店裝回，不在這裡）", uk: "Повертає чотири групи як було до вимкнення (видалені програми повертаються лише зі Store)"),
        ),
        switch(Row::Switch(t!("1 预装应用和推广插件", "1 Preinstalled and promoted content", zh: "1 预装应用和推广插件", tw: "1 預裝應用程式和推廣外掛", uk: "1 Попередньо встановлений і рекламний контент").into(), promo_on, Op::Slim(0)),
            t!("开关开=已禁用：不再静默预装、不再推开始/设置/锁屏/资源管理器广告和小组件新闻；关=恢复", "On = disabled: no silent preinstalls, no Start/Settings/lock-screen/Explorer ads or Widgets news; off = restored", zh: "开关开=已禁用：不再静默预装、不再推开始/设置/锁屏/资源管理器广告和小组件新闻；关=恢复", tw: "開關開=已停用：不再靜默預裝、不再推開始/設定/鎖定畫面/檔案總管廣告和小工具新聞；關=還原", uk: "Увімкнено = вимкнено: без тихих попередніх установок, реклами в Пуску/параметрах/на екрані блокування/Провіднику та новин віджетів; вимкнено = відновлено"),
        ),
        switch(Row::Switch(t!("2 遥测、广告 ID 和个性化追踪", "2 Telemetry, advertising ID and tracking", zh: "2 遥测、广告 ID 和个性化追踪", tw: "2 遙測、廣告 ID 和個人化追蹤", uk: "2 Телеметрія, рекламний ID і стеження").into(), telemetry_on, Op::Slim(1)),
            t!("开关开=已禁用：遥测服务和计划任务停、广告 ID 关、个性化提示和活动历史上传关；关=恢复", "On = disabled: telemetry services and tasks stop, advertising ID off, tailored tips and activity-history upload off; off = restored", zh: "开关开=已禁用：遥测服务和计划任务停、广告 ID 关、个性化提示和活动历史上传关；关=恢复", tw: "開關開=已停用：遙測服務和排程工作停、廣告 ID 關、個人化提示和活動歷程上傳關；關=還原", uk: "Увімкнено = вимкнено: служби і завдання телеметрії зупинено, рекламний ID вимкнено, персоналізовані поради і надсилання історії дій вимкнено; вимкнено = відновлено"),
        ),
        switch(Row::Switch(t!("3 Copilot、Recall、Click to Do", "3 Copilot, Recall, Click to Do", zh: "3 Copilot、Recall、Click to Do", tw: "3 Copilot、Recall、Click to Do", uk: "3 Copilot, Recall, Click to Do").into(), ai_on, Op::Slim(2)),
            t!("开关开=已禁用：Copilot 策略关、Recall 不截屏且不能开启、Click to Do 关、任务栏按钮和 AI Fabric 服务停；关=恢复。Copilot 应用本体卸载走下面预装清单", "On = disabled: Copilot policy off, Recall takes no snapshots and cannot be enabled, Click to Do off, taskbar button and AI Fabric service stop; off = restored. Removing the Copilot app itself is in the preinstalled list below", zh: "开关开=已禁用：Copilot 策略关、Recall 不截屏且不能开启、Click to Do 关、任务栏按钮和 AI Fabric 服务停；关=恢复。Copilot 应用本体卸载走下面预装清单", tw: "開關開=已停用：Copilot 原則關、Recall 不截圖且不能開啟、Click to Do 關、工作列按鈕和 AI Fabric 服務停；關=還原。Copilot 應用程式本體解除安裝走下面預裝清單", uk: "Увімкнено = вимкнено: Copilot вимкнено політикою, Recall не робить знімків і не вмикається, Click to Do вимкнено, кнопку панелі завдань і службу AI Fabric зупинено; вимкнено = відновлено. Сам застосунок Copilot видаляється у списку нижче"),
        ),
        switch(Row::Switch(t!("4 Bing 网页搜索和 Edge 内嵌 AI", "4 Bing web search and Edge AI", zh: "4 Bing 网页搜索和 Edge 内嵌 AI", tw: "4 Bing 網頁搜尋和 Edge 內嵌 AI", uk: "4 Веб-пошук Bing і вбудований ШІ Edge").into(), bing_on, Op::Slim(3)),
            t!("开关开=已禁用：Windows 搜索没有 Bing 网页结果，Edge 侧栏/Copilot 入口和读页面关；关=恢复。Edge 策略会显示由组织管理，个人配置可能需重启 Edge", "On = disabled: no Bing web results in Windows Search, Edge sidebar/Copilot entry points and page-context access off; off = restored. Edge policies show as managed by your organization; personal profiles may need an Edge restart", zh: "开关开=已禁用：Windows 搜索没有 Bing 网页结果，Edge 侧栏/Copilot 入口和读页面关；关=恢复。Edge 策略会显示由组织管理，个人配置可能需重启 Edge", tw: "開關開=已停用：Windows 搜尋沒有 Bing 網頁結果，Edge 側欄/Copilot 入口和讀頁面關；關=還原。Edge 原則會顯示由組織管理，個人設定檔可能需重新啟動 Edge", uk: "Увімкнено = вимкнено: без веб-результатів Bing у пошуку Windows, бічну панель Edge/входи Copilot і доступ до контексту сторінок вимкнено; вимкнено = відновлено. Політики Edge покажуться як керовані організацією; особистим профілям може знадобитися перезапуск Edge"),
        ),
        switch(Row::Switch(t!("5 右键默认显示全部选项（经典菜单）", "5 Right-click shows all options (classic menu)", zh: "5 右键默认显示全部选项（经典菜单）", tw: "5 右鍵預設顯示全部選項（經典功能表）", uk: "5 Правий клік показує всі пункти (класичне меню)").into(), classic_on, Op::Slim(4)),
            t!("默认开：WinRust 资源管理器和桌面右键直接出完整菜单，原生资源管理器也不再先出简版再点显示更多选项；关=回到简版短菜单。开关同时看 WinRust 和原生两边，两边不一致时显示关、点一次先修复成一致。原生那边可能要重启资源管理器或重新登录才生效", "On by default: both the WinRust and native sides are read; if they disagree the switch shows off and one click repairs them to agree. WinRust Explorer and the desktop open the full menu at once, and native Explorer skips the compact menu with Show more options; off = back to the short menu. The native side may need an Explorer restart or sign-in", zh: "默认开：WinRust 资源管理器和桌面右键直接出完整菜单，原生资源管理器也不再先出简版再点显示更多选项；关=回到简版短菜单。原生那边可能要重启资源管理器或重新登录才生效", tw: "預設開：WinRust 檔案總管和桌面右鍵直接出完整功能表，原生檔案總管也不再先出簡版再點顯示其他選項；關=回到簡版短功能表。開關同時看 WinRust 和原生兩邊，兩邊不一致時顯示關、點一次先修復成一致。原生那邊可能要重新啟動檔案總管或重新登入才生效", uk: "Увімкнено за замовчуванням: Провідник WinRust і стіл одразу відкривають повне меню, а рідний Провідник пропускає компактне меню з «Показати більше параметрів»; вимкнено = коротке меню. Рідній стороні може знадобитися перезапуск Провідника чи вхід"),
        ),
    ];
    rows.extend(super::perf::rows()); rows.extend([head(t!("一键优化", "One-click optimization", zh: "一键优化", tw: "一鍵最佳化", uk: "Оптимізація в один клік")),
        hint(
            t!("一键优化（后台应用、更新分享、启动延迟）", "Optimize now (background apps, update sharing, startup delay)", zh: "一键优化（后台应用、更新分享、启动延迟）", tw: "一鍵最佳化（背景應用程式、更新分享、啟動延遲）", uk: "Оптимізувати (фонові програми, спільні оновлення, затримка запуску)").into(),
            state_text(),
            Cmd::Optimize(0),
            t!("只做这四样：商店应用不后台运行、Windows 更新不分享给其他电脑、开机启动延迟取消、Defender 计划扫描低优先级。广告追踪、Copilot、Recall 在上面「系统精简」里，不在这行。旧值先记录，可一键恢复；点击后默认请求管理员权限", "Only these four: Store apps do not run in the background, Windows Update is not shared with other PCs, startup delay removed, Defender scheduled scans at low priority. Ads, tracking, Copilot and Recall are in System slimming above, not here. Old values are journaled first; clicking requests administrator rights by default", zh: "只做这四样：商店应用不后台运行、Windows 更新不分享给其他电脑、开机启动延迟取消、Defender 计划扫描低优先级。广告追踪、Copilot、Recall 在上面「系统精简」里，不在这行。旧值先记录，可一键恢复；点击后默认请求管理员权限", tw: "只做這四樣：商店應用程式不背景執行、Windows 更新不分享給其他電腦、開機啟動延遲取消、Defender 排程掃描低優先順序。廣告追蹤、Copilot、Recall 在上面「系統精簡」裡，不在這行。舊值先記錄，可一鍵還原；點擊後預設請求系統管理員權限", uk: "Лише ці чотири: програми Store не працюють у фоні, оновлення Windows не роздаються іншим ПК, затримку запуску прибрано, планові сканування Defender з низьким пріоритетом. Реклама, стеження, Copilot і Recall — у «Спрощенні системи» вище, не тут. Старі значення записуються; клацання запитує права адміністратора"),
        ),
        hint(
            t!("恢复一键优化", "Restore before optimization", zh: "恢复一键优化", tw: "還原一鍵最佳化", uk: "Відновити до оптимізації").into(),
            String::new(),
            Cmd::Optimize(1),
            t!("把上面一键优化那四样恢复成优化前的样子（不动系统精简的四组）", "Puts the four one-click items above back as they were (the four slimming groups are untouched)", zh: "把上面一键优化那四样恢复成优化前的样子（不动系统精简的四组）", tw: "把上面一鍵最佳化那四樣還原成最佳化前的樣子（不動系統精簡的四組）", uk: "Повертає чотири пункти оптимізації вище як було (чотири групи спрощення не чіпаються)"),
        ),
        hint(
            t!("查看将卸载的预装软件…", "See preinstalled apps to remove…", zh: "查看将卸载的预装软件…", tw: "查看將解除安裝的預裝軟體…", uk: "Подивитися попередньо встановлені програми…").into(),
            String::new(),
            Cmd::Optimize(2),
            t!("只列清单，不删除任何东西", "Lists them only, removes nothing", zh: "只列清单，不删除任何东西", tw: "只列清單，不刪除任何東西", uk: "Лише список, нічого не видаляє")),
        hint(
            t!("卸载预装垃圾软件", "Remove preinstalled junk apps", zh: "卸载预装垃圾软件", tw: "解除安裝預裝垃圾軟體", uk: "Видалити попередньо встановлений мотлох").into(),
            t!("点两次确认", "Click twice to confirm", zh: "点两次确认", tw: "點兩次確認", uk: "Клацніть двічі для підтвердження").into(),
            Cmd::Optimize(3),
            t!("卸载系统预装的推广应用（不含 OneDrive 和 Edge，不动商店、设置和运行库）；卸掉的只能从商店或 winget 装回", "Removes preinstalled promotional apps (not OneDrive or Edge; Store, Settings and runtimes stay); removed apps come back only from the Store or winget", zh: "卸载系统预装的推广应用（不含 OneDrive 和 Edge，不动商店、设置和运行库）；卸掉的只能从商店或 winget 装回", tw: "解除安裝系統預裝的推廣應用程式（不含 OneDrive 和 Edge，不動商店、設定和執行階段）；卸掉的只能從商店或 winget 裝回", uk: "Видаляє попередньо встановлені рекламні програми (без OneDrive і Edge; Store, параметри та середовища лишаються); повернути можна лише зі Store або winget"),
        ),
    ]); rows
}

/// (exe relative path, fixed arguments, console window?) for each action.
fn plan(action: u8) -> Option<(&'static str, &'static [&'static str], bool)> {
    Some(match action {
        0 => (r"debloat\debloat.exe", &["--apply", "background"], false),
        1 => (r"debloat\debloat.exe", &["--undo", "background"], false),
        2 => (r"purge\purge.exe", &[], true),
        3 => (r"purge\purge.exe", &["--apply"], false),
        4 => (r"debloat\debloat.exe", &["--apply", "promo", "telemetry", "ai", "bing"], false),
        5 => (r"debloat\debloat.exe", &["--undo", "promo", "telemetry", "ai", "bing"], false),
        6 => (r"debloat\debloat.exe", &["--apply", "perf"], false), 7 => (r"debloat\debloat.exe", &["--undo", "perf"], false),
        8 => (r"debloat\debloat.exe", &["--clean"], false), // CPU/memory/GPU cleanup
        10 => (r"debloat\debloat.exe", &["--apply", "promo"], false),
        11 => (r"debloat\debloat.exe", &["--apply", "telemetry"], false),
        12 => (r"debloat\debloat.exe", &["--apply", "ai"], false),
        13 => (r"debloat\debloat.exe", &["--apply", "bing"], false),
        20 => (r"debloat\debloat.exe", &["--undo", "promo"], false),
        21 => (r"debloat\debloat.exe", &["--undo", "telemetry"], false),
        22 => (r"debloat\debloat.exe", &["--undo", "ai"], false),
        23 => (r"debloat\debloat.exe", &["--undo", "bing"], false),
        _ => return None,
    })
}

/// Read-back verdict after debloat exits 0 (exit code alone is not success):
/// undo with a sentinel left (broader optimization/outside) is partial, never "restored".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verdict { Full, Partial }
fn verdict(action: u8, on: [bool; 4], journaled: [bool; 4], bg: bool, perf: bool) -> Verdict {
    let full = match action {
        4 => on.iter().all(|&v| v), 5 => on.iter().all(|&v| !v),
        10..=13 => on[(action - 10) as usize],
        20..=23 => !on[(action - 20) as usize] && !journaled[(action - 20) as usize],
        0 => bg, 1 => !bg, 6 => perf, 7 => !perf, _ => true, // purge: no journal to read back
    };
    if full { Verdict::Full } else { Verdict::Partial }
}
/// Runs one action in a thread and reports the real outcome; a missing exe or
/// a failed run is said out loud, never shown as success.
pub(crate) fn run(action: u8, note: fn(String)) {
    let Some((rel, args, console)) = plan(action) else { return };
    let Some(path) = exe(rel) else {
        note(t!("找不到优化组件，请重新安装 WinRust", "Optimization component not found, reinstall WinRust", zh: "找不到优化组件，请重新安装 WinRust", tw: "找不到最佳化元件，請重新安裝 WinRust", uk: "Компонент оптимізації не знайдено, перевстановіть WinRust").into());
        return;
    };
    if console {
        let ok = std::process::Command::new(&path).creation_flags(NEW_CONSOLE).spawn().is_ok();
        if !ok {
            note(t!("打不开预装软件清单", "Could not open the preinstalled apps list", zh: "打不开预装软件清单", tw: "打不開預裝軟體清單", uk: "Не вдалося відкрити список програм").into());
        }
        return;
    }
    // Clicking asks for administrator rights by default (one UAC prompt,
    // then it continues on its own); already elevated, it just runs.
    let admin = winrust_common::proc::elevated();
    note(if !admin {
        t!("正在请求管理员权限，请在系统弹窗点「是」，随后自动继续…", "Requesting administrator rights: choose Yes in the system prompt and it continues on its own…", zh: "正在请求管理员权限，请在系统弹窗点「是」，随后自动继续…", tw: "正在請求系統管理員權限，請在系統彈窗點「是」，隨後自動繼續…", uk: "Запит прав адміністратора: натисніть «Так» у системному вікні, далі все продовжиться саме…").into()
    } else if matches!(action, 4 | 10..=13) {
        t!("正在禁用…", "Disabling…", zh: "正在禁用…", tw: "正在停用…", uk: "Вимкнення…").into()
    } else if action == 8 {
        t!("正在清理…", "Cleaning…", zh: "正在清理…", tw: "正在清理…", uk: "Очищення…").into()
    } else if matches!(action, 5 | 20..=23) {
        t!("正在恢复…", "Restoring…", zh: "正在恢复…", tw: "正在還原…", uk: "Відновлення…").into()
    } else {
        t!("正在优化…", "Optimizing…", zh: "正在优化…", tw: "正在最佳化…", uk: "Оптимізація…").into()
    });
    std::thread::spawn(move || {
        let outcome = super::elevate::execute(&path, args, admin);
        let ok = outcome == super::elevate::Outcome::Done(0);
        let partial = ok && verdict(action, [0, 1, 2, 3].map(group_on), [0, 1, 2, 3].map(|i| journal(GROUPS[i].1)), applied(), journal("undo-perf.txt")) == Verdict::Partial;
        // name the items that did not take (apply) or are still held off (undo), per item
        let groups: &[usize] = match action { 4 | 5 => &[0, 1, 2, 3], 10..=13 => &[(action - 10) as usize], 20..=23 => &[(action - 20) as usize], _ => &[] };
        let named: Vec<String> = groups.iter().flat_map(|&i| {
            let undo = matches!(action, 5 | 20..=23);
            super::slim_state::items(i).into_iter().filter(|(_, done)| *done == undo).map(|(label, _)| label).collect::<Vec<_>>()
        }).collect();
        let named = super::slim_state::name_missing(&named);
        note(if partial {
            if matches!(action, 1 | 5 | 7 | 20..=23) {
                tf!("记录已恢复，但这些还被关着（外部或别的组）：{named}；开关状态以实际为准", "The record is restored, but these are still held off (outside or by another group): {named}; the switch shows the real state", zh: "记录已恢复，但这些还被关着（外部或别的组）：{named}；开关状态以实际为准", tw: "記錄已還原，但這些還被關著（外部或別的組）：{named}；開關狀態以實際為準", uk: "Запис відновлено, але це досі вимкнено (зовні або іншою групою): {named}; перемикач показує справжній стан")
            } else if named.is_empty() {
                t!("没全部完成：回读发现还有项目没禁用成功，开关状态以实际为准", "Not fully done: read-back shows some items did not disable; the switch shows the real state", zh: "没全部完成：回读发现还有项目没禁用成功，开关状态以实际为准", tw: "沒全部完成：回讀發現還有項目沒停用成功，開關狀態以實際為準", uk: "Не все виконано: зворотне читання показує, що частина пунктів не вимкнулася; перемикач показує справжній стан").into()
            } else {
                tf!("没全部完成，这些没禁用成功：{named}；开关状态以实际为准，再点一次会补全", "Not fully done; these did not disable: {named}; the switch shows the real state, click again to complete", zh: "没全部完成，这些没禁用成功：{named}；开关状态以实际为准，再点一次会补全", tw: "沒全部完成，這些沒停用成功：{named}；開關狀態以實際為準，再點一次會補全", uk: "Не все виконано; не вимкнулося: {named}; перемикач показує справжній стан, клацніть ще раз, щоб завершити")
            }
        } else if ok {
            match action {
                1 => t!("已恢复优化前的设置", "Restored the settings from before optimization", zh: "已恢复优化前的设置", tw: "已還原最佳化前的設定", uk: "Налаштування до оптимізації відновлено").into(),
                4 | 10..=13 => t!("已禁用，部分项目重启或重新登录后生效", "Disabled; some items apply after a restart or sign-in", zh: "已禁用，部分项目重启或重新登录后生效", tw: "已停用，部分項目重新啟動或重新登入後生效", uk: "Вимкнено; частина пунктів діє після перезапуску чи входу").into(),
                6 => t!("CPU / 内存 / GPU 优化完成，待机缓存已释放；部分项目重启后生效", "CPU / memory / GPU optimization done, standby cache released; some items apply after a restart", zh: "CPU / 内存 / GPU 优化完成，待机缓存已释放；部分项目重启后生效", tw: "CPU / 記憶體 / GPU 最佳化完成，待機快取已釋放；部分項目重新啟動後生效", uk: "Оптимізацію CPU / пам'яті / GPU завершено, резервний кеш звільнено; частина пунктів діє після перезапуску").into(),
                8 => t!("清理完成：待机缓存已释放，GPU 着色器缓存已清理（首次启动游戏可能略卡）", "Cleanup done: standby cache released and GPU shader caches cleared (first game launch may stutter a little)", zh: "清理完成：待机缓存已释放，GPU 着色器缓存已清理（首次启动游戏可能略卡）", tw: "清理完成：待機快取已釋放，GPU 著色器快取已清理（首次啟動遊戲可能略卡）", uk: "Очищення завершено: резервний кеш звільнено, кеші шейдерів GPU очищено (перший запуск гри може трохи гальмувати)").into(),
                7 => t!("已恢复成优化前的样子，部分项目重启后生效", "Restored to how it was before optimizing; some items apply after a restart", zh: "已恢复成优化前的样子，部分项目重启后生效", tw: "已還原成最佳化前的樣子，部分項目重新啟動後生效", uk: "Відновлено як було до оптимізації; частина пунктів діє після перезапуску").into(),
                5 | 20..=23 => t!("已恢复成禁用前的样子", "Restored to how it was before disabling", zh: "已恢复成禁用前的样子", tw: "已還原成停用前的樣子", uk: "Відновлено як було до вимкнення").into(),
                3 => t!("预装垃圾软件已卸载", "Preinstalled junk apps removed", zh: "预装垃圾软件已卸载", tw: "預裝垃圾軟體已解除安裝", uk: "Попередньо встановлений мотлох видалено").into(),
                _ => t!("一键优化完成，部分项目重启或重新登录后生效", "Optimization done; some items apply after a restart or sign-in", zh: "一键优化完成，部分项目重启或重新登录后生效", tw: "一鍵最佳化完成，部分項目重新啟動或重新登入後生效", uk: "Оптимізацію завершено; частина пунктів діє після перезапуску чи входу").into(),
            }
        } else if outcome == super::elevate::Outcome::Cancelled {
            t!("已取消管理员确认，这次没有执行；再点一次会重新请求权限", "Administrator prompt cancelled, nothing was run; click again to request rights again", zh: "已取消管理员确认，这次没有执行；再点一次会重新请求权限", tw: "已取消系統管理員確認，這次沒有執行；再點一次會重新請求權限", uk: "Запит адміністратора скасовано, нічого не виконано; клацніть ще раз, щоб запитати знову").into()
        } else {
            t!("没完成，系统拒绝或优化组件出错，设置没有假装成功", "Did not finish (Windows refused or the optimization component failed); nothing is faked as done", zh: "没完成，系统拒绝或优化组件出错，设置没有假装成功", tw: "沒完成，系統拒絕或最佳化元件出錯，設定沒有假裝成功", uk: "Не завершено (Windows відмовила або компонент оптимізації дав збій); успіх не підроблено").into()
        });
    });
}

/// A slimming switch click: groups 0..=3 apply or undo that one debloat
/// group; 4 flips the classic full right-click menu (marker for our own
/// Explorer plus the native Explorer CLSID override, written or removed
/// whole so turning it off really brings the compact menu back).
pub(crate) fn toggle(id: u8, note: fn(String)) {
    match id {
        0..=3 => {
            let i = id as usize;
            let (done, total, _) = super::slim_state::state(i);
            match super::slim_state::click(done, total, journal(GROUPS[i].1)) {
                super::slim_state::Click::Undo => run(20 + id, note),
                // partly or not disabled (with or without a record): complete the
                // group; only newly changed items join the undo record
                super::slim_state::Click::Apply => run(10 + id, note),
                super::slim_state::Click::External => {
                    note(t!("这组每一项都已是禁用状态，但不是本开关关的（外部设置），这里没有恢复记录，所以点它不能恢复；要改回请在 Windows 设置/组策略里改，或先在对应功能里恢复", "Every item of this group is already disabled, but not by this switch (outside settings), so there is no restore record here and clicking cannot restore it; change it back in Windows Settings/group policy, or restore it in the matching feature first", zh: "这组每一项都已是禁用状态，但不是本开关关的（外部设置），这里没有恢复记录，所以点它不能恢复；要改回请在 Windows 设置/组策略里改，或先在对应功能里恢复", tw: "這組每一項都已是停用狀態，但不是本開關關的（外部設定），這裡沒有還原記錄，所以點它不能還原；要改回請在 Windows 設定/群組原則裡改，或先在對應功能裡還原", uk: "Кожен пункт цієї групи вже вимкнено, але не цим перемикачем (зовнішні налаштування), тож запису відновлення тут немає і клацання не відновить; повертайте в налаштуваннях Windows/групових політиках").into());
                }
            }
        }
        4 => {
            let Some(marker) = short_menu_marker() else {
                note(t!("找不到用户配置目录，经典右键菜单没改成", "User profile folder not found; the classic menu was not changed", zh: "找不到用户配置目录，经典右键菜单没改成", tw: "找不到使用者設定資料夾，經典右鍵功能表沒改成", uk: "Папку профілю не знайдено; класичне меню не змінено").into());
                return;
            };
            let own_on = !marker.exists();
            let repair = classic_state(own_on, native_classic()) == Classic::Mismatch;
            let turning_off = if repair { !own_on } else { own_on };
            let saved = if turning_off {
                marker.parent().map(std::fs::create_dir_all).transpose().is_ok()
                    && std::fs::write(&marker, "1").is_ok()
            } else {
                std::fs::remove_file(&marker).is_ok() || !marker.exists()
            };
            let native = if turning_off {
                winrust_common::reg::delete_tree(&format!(r"HKCU\{}", CLASSIC_KEY.trim_end_matches(r"\InprocServer32")))
            } else {
                winrust_common::reg::set_text(&format!(r"HKCU\{CLASSIC_KEY}"), "", "")
            };
            // read both sides back: marker for our Explorer, CLSID for native
            let native_back = winrust_common::reg::get_text(&format!(r"HKCU\{CLASSIC_KEY}"), "");
            let verified = marker.exists() == turning_off && if turning_off { native_back.is_none() } else { native_back.as_deref() == Some("") };
            note(if saved && native && verified && repair {
                t!("两边不一致已修复：WinRust 菜单和原生右键现在一致了，原生那边可能要重启资源管理器或重新登录", "The two sides disagreed and are repaired: WinRust's menu and the native right-click now agree; the native side may need an Explorer restart or sign-in", zh: "两边不一致已修复：WinRust 菜单和原生右键现在一致了，原生那边可能要重启资源管理器或重新登录", tw: "兩邊不一致已修復：WinRust 功能表和原生右鍵現在一致了，原生那邊可能要重新啟動檔案總管或重新登入", uk: "Сторони не збігалися й виправлені: меню WinRust і рідний правий клік тепер збігаються; рідній стороні може знадобитися перезапуск Провідника чи вхід").into()
            } else if saved && native && verified {
                if turning_off {
                    t!("已回到简版右键菜单，原生那边可能要重启资源管理器或重新登录", "Back to the short right-click menu; the native side may need an Explorer restart or sign-in", zh: "已回到简版右键菜单，原生那边可能要重启资源管理器或重新登录", tw: "已回到簡版右鍵功能表，原生那邊可能要重新啟動檔案總管或重新登入", uk: "Повернуто коротке меню правого кліка; рідній стороні може знадобитися перезапуск Провідника чи вхід").into()
                } else {
                    t!("右键默认显示全部选项，原生那边可能要重启资源管理器或重新登录", "Right-click now shows all options by default; the native side may need an Explorer restart or sign-in", zh: "右键默认显示全部选项，原生那边可能要重启资源管理器或重新登录", tw: "右鍵預設顯示全部選項，原生那邊可能要重新啟動檔案總管或重新登入", uk: "Правий клік тепер показує всі пункти; рідній стороні може знадобитися перезапуск Провідника чи вхід").into()
                }
            } else {
                t!("经典右键菜单没改成，设置没有假装成功", "The classic right-click menu was not changed; nothing is faked as done", zh: "经典右键菜单没改成，设置没有假装成功", tw: "經典右鍵功能表沒改成，設定沒有假裝成功", uk: "Класичне меню правого кліка не змінено; успіх не підроблено").into()
            });
        }
        _ => {}
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_are_fixed_and_reversible_first() {
        assert_eq!(plan(0).map(|p| p.1), Some(&["--apply", "background"][..]));
        assert_eq!(plan(1).map(|p| p.1), Some(&["--undo", "background"][..]));
        assert_eq!(plan(2).map(|p| (p.1.len(), p.2)), Some((0, true)), "preview removes nothing");
        assert_eq!(plan(3).map(|p| p.1), Some(&["--apply"][..]));
        assert_eq!(plan(4).map(|p| p.1), Some(&["--apply", "promo", "telemetry", "ai", "bing"][..]));
        assert_eq!(plan(5).map(|p| p.1), Some(&["--undo", "promo", "telemetry", "ai", "bing"][..]));
        for i in 0..4u8 {
            assert_eq!(plan(10 + i).map(|p| p.1[0]), Some("--apply"));
            assert_eq!(plan(20 + i).map(|p| p.1[0]), Some("--undo"));
            assert_eq!(plan(10 + i).map(|p| p.1[1]), plan(20 + i).map(|p| p.1[1]));
        }
        assert_eq!(plan(6).map(|p| p.1), Some(&["--apply", "perf"][..]));
        assert_eq!(plan(7).map(|p| p.1), Some(&["--undo", "perf"][..]));
        assert_eq!(plan(8).map(|p| p.1), Some(&["--clean"][..]));
        assert!(plan(9).is_none() && plan(14).is_none() && plan(24).is_none());
        // app removal never carries the OneDrive/Edge opt-ins
        assert!(!plan(3).unwrap().1.iter().any(|a| a.contains("onedrive") || a.contains("edge")));
    }

    #[test]
    fn classic_menu_reads_both_sides() {
        assert_eq!(classic_state(true, true), Classic::On);
        assert_eq!(classic_state(false, false), Classic::Off);
        assert_eq!(classic_state(true, false), Classic::Mismatch); // new user: native not written yet
        assert_eq!(classic_state(false, true), Classic::Mismatch);
    }

    #[test]
    fn verdict_never_calls_a_leftover_sentinel_restored() {
        assert_eq!(verdict(20, [true, false, false, false], [false; 4], false, false), Verdict::Partial);
        assert_eq!(verdict(20, [false; 4], [false; 4], false, false), Verdict::Full);
        assert_eq!(verdict(5, [false, true, false, false], [false; 4], false, false), Verdict::Partial);
        assert_eq!(verdict(4, [true; 4], [true; 4], false, false), Verdict::Full);
        assert_eq!(verdict(11, [false; 4], [false; 4], false, false), Verdict::Partial);
        assert_eq!(verdict(1, [false; 4], [false; 4], true, false), Verdict::Partial);
        assert_eq!(verdict(6, [false; 4], [false; 4], false, true), Verdict::Full);
        assert_eq!(verdict(6, [false; 4], [false; 4], false, false), Verdict::Partial);
        assert_eq!(verdict(7, [false; 4], [false; 4], false, true), Verdict::Partial);
    }

    #[test]
    fn rows_have_four_slim_switches_and_classic_menu() {
        let ids: Vec<u8> = rows()
            .iter()
            .filter_map(|r| match r {
                Row::Hint(inner, _) => match inner.as_ref() {
                    Row::Switch(_, _, Op::Slim(id)) => Some(*id),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(ids, [0, 1, 2, 3, 4]);
        // the switch reads both sides: on only when marker and native CLSID agree on
        assert_eq!(classic_on(), short_menu_marker().map(|m| classic_state(!m.exists(), native_classic()) == Classic::On));
    }

    #[test]
    fn rows_cover_apply_restore_preview_remove() {
        let cmds: Vec<u8> = rows()
            .iter()
            .filter_map(|r| match r {
                Row::Hint(inner, _) => match inner.as_ref() {
                    Row::Item(_, _, Cmd::Optimize(a)) => Some(*a),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(cmds, [4, 5, 6, 8, 7, 0, 1, 2, 3]);
    }
}
