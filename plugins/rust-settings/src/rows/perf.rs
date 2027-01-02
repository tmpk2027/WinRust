//! CPU / memory / GPU one-click optimization section (System page):
//! one click applies the debloat `perf` group, one click restores it.
//! Clicking requests administrator rights by default (optimize::run).

use super::optimize::{exe, journal};
use super::*;

/// CPU/memory/GPU group state read back item by item — never its undo
/// journal's existence or one sentinel value.
fn perf_state_text() -> String {
    if exe(r"debloat\debloat.exe").is_none() {
        return t!("未安装", "Not installed", zh: "未安装", tw: "未安裝", uk: "Не встановлено").into();
    }
    let (done, total, _) = super::slim_state::summarize(&super::slim_state::perf_items());
    if done == total {
        if journal("undo-perf.txt") {
            t!("已优化，可恢复", "Optimized, can restore", zh: "已优化，可恢复", tw: "已最佳化，可還原", uk: "Оптимізовано, можна відновити").into()
        } else {
            t!("已优化（外部设置，无恢复记录）", "Optimized (outside settings, no restore record)", zh: "已优化（外部设置，无恢复记录）", tw: "已最佳化（外部設定，無還原記錄）", uk: "Оптимізовано (зовнішні налаштування, без запису відновлення)").into()
        }
    } else if done > 0 {
        tf!("部分优化 {done}/{total}", "Partly optimized {done}/{total}", zh: "部分优化 {done}/{total}", tw: "部分最佳化 {done}/{total}", uk: "Частково оптимізовано {done}/{total}")
    } else {
        t!("未优化", "Not optimized", zh: "未优化", tw: "未最佳化", uk: "Не оптимізовано").into()
    }
}

pub(crate) fn rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    let hint = |label: String, value: String, cmd: Cmd, text: &str| {
        Row::Hint(Box::new(Row::Item(label, value, cmd)), text.into())
    };
    vec![
        head(t!("CPU / 内存 / GPU 一键优化", "CPU / memory / GPU one-click optimization", zh: "CPU / 内存 / GPU 一键优化", tw: "CPU / 記憶體 / GPU 一鍵最佳化", uk: "Оптимізація CPU / пам'яті / GPU в один клік")),
        hint(
            t!("一键优化 CPU、内存和 GPU", "Optimize CPU, memory and GPU in one click", zh: "一键优化 CPU、内存和 GPU", tw: "一鍵最佳化 CPU、記憶體和 GPU", uk: "Оптимізувати CPU, пам'ять і GPU в один клік").into(),
            perf_state_text(),
            Cmd::Optimize(6),
            t!("CPU：前台应用优先、后台不被电源节流压慢；内存：系统服务合并进程、商店应用不占后台，并立即释放待机缓存；GPU：硬件调度开、游戏模式开、后台录制关、多平面叠加关治闪烁卡顿。旧值先记录，可一键恢复；点击后默认请求管理员权限，点「是」后自动继续。部分项目重启生效，笔记本耗电会略增", "CPU: foreground app first, background work not slowed by power throttling. Memory: system services share processes, Store apps stay out of the background, standby cache released at once. GPU: hardware scheduling and Game Mode on, background capture and multi-plane overlay off against flicker and stutter. Old values are journaled, one click restores them; clicking requests administrator rights by default and continues after Yes. Some items apply after a restart; laptops use a little more power", zh: "CPU：前台应用优先、后台不被电源节流压慢；内存：系统服务合并进程、商店应用不占后台，并立即释放待机缓存；GPU：硬件调度开、游戏模式开、后台录制关、多平面叠加关治闪烁卡顿。旧值先记录，可一键恢复；点击后默认请求管理员权限，点「是」后自动继续。部分项目重启生效，笔记本耗电会略增", tw: "CPU：前景應用程式優先、背景不被電源節流壓慢；記憶體：系統服務合併處理程序、Store 應用程式不佔背景，並立即釋放待機快取；GPU：硬體排程開、遊戲模式開、背景錄製關、多平面疊加關治閃爍卡頓。舊值先記錄，可一鍵還原；點擊後預設請求系統管理員權限，點「是」後自動繼續。部分項目重新啟動生效，筆電耗電會略增", uk: "CPU: активна програма першою, фонову роботу не сповільнює енергообмеження. Пам'ять: системні служби ділять процеси, програми Store не сидять у фоні, резервний кеш звільняється одразу. GPU: апаратне планування та ігровий режим увімкнено, фоновий запис і багатоплощинне накладання вимкнено проти мерехтіння й ривків. Старі значення записуються, один клік відновлює; клік за замовчуванням просить права адміністратора і продовжує після «Так». Частина пунктів діє після перезапуску; ноутбуки споживають трохи більше"),
        ),
        hint(
            t!("一键清理 CPU / 内存 / GPU", "Clean CPU / memory / GPU in one click", zh: "一键清理 CPU / 内存 / GPU", tw: "一鍵清理 CPU / 記憶體 / GPU", uk: "Очистити CPU / пам'ять / GPU в один клік").into(),
            String::new(),
            Cmd::Optimize(8),
            t!("内存：立即释放待机缓存，免得系统要用内存时逐页回收造成卡顿；GPU：清理 NVIDIA/AMD/DirectX 着色器缓存，游戏和应用会自己重建、首次启动可能略卡；CPU 不杀进程、不修剪工作集（那样只会更卡），正在使用的缓存文件跳过不强删。点击后默认请求管理员权限，点「是」后自动继续", "Memory: releases the standby cache at once, so Windows does not repurpose pages one by one under pressure. GPU: clears the NVIDIA/AMD/DirectX shader caches; games and apps rebuild them and the first launch may stutter a little. CPU: no processes are killed and no working sets trimmed (that only makes it slower); cache files in use are skipped, never force-deleted. Clicking requests administrator rights by default and continues after Yes", zh: "内存：立即释放待机缓存，免得系统要用内存时逐页回收造成卡顿；GPU：清理 NVIDIA/AMD/DirectX 着色器缓存，游戏和应用会自己重建、首次启动可能略卡；CPU 不杀进程、不修剪工作集（那样只会更卡），正在使用的缓存文件跳过不强删。点击后默认请求管理员权限，点「是」后自动继续", tw: "記憶體：立即釋放待機快取，免得系統要用記憶體時逐頁回收造成卡頓；GPU：清理 NVIDIA/AMD/DirectX 著色器快取，遊戲和應用程式會自己重建、首次啟動可能略卡；CPU 不殺處理程序、不修剪工作集（那樣只會更卡），正在使用的快取檔案略過不強刪。點擊後預設請求系統管理員權限，點「是」後自動繼續", uk: "Пам'ять: одразу звільняє резервний кеш, щоб Windows не перепризначала сторінки по одній під навантаженням. GPU: очищає кеші шейдерів NVIDIA/AMD/DirectX; ігри та програми перезберуть їх, перший запуск може трохи гальмувати. CPU: процеси не вбиваються, робочі набори не обрізаються (від цього лише повільніше); зайняті файли кешу пропускаються. Клік за замовчуванням просить права адміністратора і продовжує після «Так»"),
        ),
        hint(
            t!("恢复 CPU / 内存 / GPU 优化", "Restore CPU / memory / GPU optimization", zh: "恢复 CPU / 内存 / GPU 优化", tw: "還原 CPU / 記憶體 / GPU 最佳化", uk: "Відновити оптимізацію CPU / пам'яті / GPU").into(),
            String::new(),
            Cmd::Optimize(7),
            t!("把上面每一项恢复成优化前的样子（释放掉的待机缓存会自己慢慢建回来，不用恢复）；点击后默认请求管理员权限", "Puts every item above back as it was (the released standby cache rebuilds itself, nothing to restore there); clicking requests administrator rights by default", zh: "把上面每一项恢复成优化前的样子（释放掉的待机缓存会自己慢慢建回来，不用恢复）；点击后默认请求管理员权限", tw: "把上面每一項還原成最佳化前的樣子（釋放掉的待機快取會自己慢慢建回來，不用還原）；點擊後預設請求系統管理員權限", uk: "Повертає кожен пункт вище як було (звільнений резервний кеш відновиться сам); клік за замовчуванням просить права адміністратора"),
        ),
    ]
}
