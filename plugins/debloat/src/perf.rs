//! CPU / memory / GPU one-click performance group (Settings > System):
//! foreground CPU scheduling and no background power throttling, svchost
//! consolidation sized to the installed RAM plus background Store apps
//! kept out of memory, hardware GPU scheduling, Game Mode on, background
//! capture off and multi-plane overlay off (the usual stutter fix).
//! Learned from public optimizer projects (LNTRAM, Wino, ET-Optimizer:
//! same documented values, own implementation, nothing copied). Every
//! value is journaled before it changes, so one click restores them all;
//! applying also purges the standby list once (cached file data, it
//! rebuilds itself, nothing to restore). Deliberately not touched:
//! Spectre/Meltdown mitigations, VBS/HVCI (its own opt-in group),
//! SysMain, timer-resolution and other placebo or security-lowering
//! tweaks, and working-set trimming (faults pages back in: slower).

use crate::slim::Reg;
use winrust_common::t;

const PROFILE: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile";
const GAMEBAR: &str = r"HKCU\Software\Microsoft\GameBar";

/// svchost split threshold matching the installed RAM (KB): below it
/// Windows keeps services consolidated in fewer svchost processes
/// instead of one process per service, which is the memory saving.
fn svchost_threshold_kb(total_ram: u64) -> u32 {
    (total_ram / 1024).clamp(1, u32::MAX as u64) as u32
}

pub(crate) fn perf_regs() -> Vec<Reg> {
    vec![
        // CPU: foreground app gets the time, background work is not
        // power-throttled, multimedia network throttling is lifted.
        (r"HKLM\SYSTEM\CurrentControlSet\Control\Power\PowerThrottling", "PowerThrottlingOff", 1, t!("后台任务不被电源节流压慢", "background work is not slowed by power throttling", zh: "后台任务不被电源节流压慢", tw: "背景工作不被電源節流壓慢", uk: "фонову роботу не сповільнює енергообмеження")),
        (r"HKLM\SYSTEM\CurrentControlSet\Control\PriorityControl", "Win32PrioritySeparation", 38, t!("前台应用优先拿到 CPU 时间", "the foreground app gets CPU time first", zh: "前台应用优先拿到 CPU 时间", tw: "前景應用程式優先拿到 CPU 時間", uk: "активна програма першою отримує час CPU")),
        (PROFILE, "SystemResponsiveness", 10, t!("只给后台多媒体留 10% CPU", "only 10% of CPU reserved for background multimedia", zh: "只给后台多媒体留 10% CPU", tw: "只給背景多媒體留 10% CPU", uk: "лише 10% CPU резервуються для фонової мультимедії")),
        (PROFILE, "NetworkThrottlingIndex", u32::MAX, t!("多媒体运行时网络不被限速", "network is not throttled while multimedia runs", zh: "多媒体运行时网络不被限速", tw: "多媒體執行時網路不被限速", uk: "мережа не обмежується під час мультимедії")),
        // Memory: fewer svchost processes, Store apps out of the
        // background (closed apps then send no notifications).
        (r"HKLM\SYSTEM\CurrentControlSet\Control", "SvcHostSplitThresholdInKB", svchost_threshold_kb(winrust_common::mem::total_ram()), t!("系统服务合并进程，少占内存", "system services share processes and use less memory", zh: "系统服务合并进程，少占内存", tw: "系統服務合併處理程序，少佔記憶體", uk: "системні служби ділять процеси й беруть менше пам'яті")),
        (r"HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications", "GlobalUserDisabled", 1, t!("商店应用不在后台占内存（关闭后不发通知）", "Store apps stay out of the background (closed apps send no notifications)", zh: "商店应用不在后台占内存（关闭后不发通知）", tw: "Store 應用程式不在背景佔記憶體（關閉後不發通知）", uk: "програми Store не сидять у фоні (закриті не надсилають сповіщень)")),
        // GPU / games: hardware scheduling, Game Mode on, no background
        // capture eating GPU time, MPO off against flicker/stutter.
        (r"HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode", 2, t!("硬件加速 GPU 调度开（重启生效，不支持的显卡自动忽略）", "hardware-accelerated GPU scheduling on (after a restart; unsupported GPUs ignore it)", zh: "硬件加速 GPU 调度开（重启生效，不支持的显卡自动忽略）", tw: "硬體加速 GPU 排程開（重新啟動生效，不支援的顯示卡自動忽略）", uk: "апаратне планування GPU увімкнено (після перезапуску; непідтримувані GPU ігнорують)")),
        (GAMEBAR, "AllowAutoGameMode", 1, t!("游戏模式开", "Game Mode on", zh: "游戏模式开", tw: "遊戲模式開", uk: "ігровий режим увімкнено")),
        (GAMEBAR, "AutoGameModeEnabled", 1, t!("游戏模式自动生效", "Game Mode applies automatically", zh: "游戏模式自动生效", tw: "遊戲模式自動生效", uk: "ігровий режим діє автоматично")),
        (r"HKCU\System\GameConfigStore", "GameDVR_Enabled", 0, t!("游戏后台录制关，不占 GPU", "background game recording off, no GPU time spent", zh: "游戏后台录制关，不占 GPU", tw: "遊戲背景錄製關，不佔 GPU", uk: "фоновий запис ігор вимкнено, GPU не витрачається")),
        (r"HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", 0, t!("应用捕获关", "app capture off", zh: "应用捕获关", tw: "應用程式擷取關", uk: "захоплення програм вимкнено")),
        (r"HKLM\SOFTWARE\Microsoft\Windows\Dwm", "OverlayTestMode", 5, t!("多平面叠加关，治闪烁卡顿（异常时一键恢复）", "multi-plane overlay off against flicker and stutter (restore in one click if anything looks wrong)", zh: "多平面叠加关，治闪烁卡顿（异常时一键恢复）", tw: "多平面疊加關，治閃爍卡頓（異常時一鍵還原）", uk: "багатоплощинне накладання вимкнено проти мерехтіння й ривків (відновлення в один клік)")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_matches_ram_and_never_overflows() {
        assert_eq!(svchost_threshold_kb(16 << 30), 16 << 20);
        assert_eq!(svchost_threshold_kb(0), 1);
        assert_eq!(svchost_threshold_kb(u64::MAX), u32::MAX);
    }

    #[test]
    fn perf_group_covers_cpu_memory_gpu_once_each() {
        let regs = perf_regs();
        let mut seen = std::collections::HashSet::new();
        for (key, value, _, _) in &regs {
            assert!(key.starts_with("HKCU\\") || key.starts_with("HKLM\\"), "{key}");
            assert!(seen.insert((key.to_lowercase(), value.to_lowercase())), "duplicate {key} {value}");
        }
        for want in ["PowerThrottlingOff", "Win32PrioritySeparation", "SvcHostSplitThresholdInKB", "HwSchMode", "OverlayTestMode"] {
            assert!(regs.iter().any(|r| r.1 == want), "missing {want}");
        }
    }
}
