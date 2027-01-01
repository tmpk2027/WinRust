//! Graphics preferences (batch 3), at the end of the Display page. Windows
//! keeps the system-wide choices in one REG_SZ, `DirectXUserGlobalSettings`,
//! under HKCU\Software\Microsoft\DirectX\UserGpuPreferences, as
//! `Name=Value;` pairs (verified 2027-01-01, several sources agree):
//! `SwapEffectUpgradeEnable` is Optimizations for windowed games,
//! `AutoHDREnable` is Auto HDR, `VRROptimizeEnable` is variable refresh
//! rate; 1 is on, 0 is off, and a missing pair is the Windows default (on).
//! The same value carries other pairs (for example `DXGIEffects`), so a
//! toggle merges its pair in and never overwrites the rest. Auto HDR needs
//! the windowed-games optimization: turning Auto HDR on turns that on too,
//! and turning the optimization off turns Auto HDR off with it, which the
//! hints say. Every write is read back; a refused write is reported by the
//! caller. Per-app GPU preferences live beside the global value, one value
//! per executable path (`GpuPreference=0/1/2;`); they are listed here as
//! they are, and adding or changing one stays a labelled entry into
//! Windows Settings, where the GPU names are shown.

use super::*;

// Op::SysOpt ids 39..=41: windowed-games optimizations, Auto HDR, VRR.
pub(crate) const WINDOWED_ID: u8 = 39;
pub(crate) const AUTO_HDR_ID: u8 = 40;
pub(crate) const VRR_ID: u8 = 41;

const KEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
const GLOBAL: &str = "DirectXUserGlobalSettings";
const WINDOWED: &str = "SwapEffectUpgradeEnable";
const AUTO_HDR: &str = "AutoHDREnable";
const VRR: &str = "VRROptimizeEnable";

/// The value of one `Name=Value;` pair; None when the pair is absent.
pub(crate) fn pair_value(settings: &str, name: &str) -> Option<String> {
    settings.split(';').filter_map(|seg| seg.split_once('=')).find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim().to_string())
}

/// A global flag: a missing pair is the Windows default (on), only an
/// explicit 0 is off.
pub(crate) fn flag_on(settings: &str, name: &str) -> bool {
    pair_value(settings, name).is_none_or(|v| v != "0")
}

/// `settings` with each `(name, on)` pair set to 1 or 0: other pairs and
/// their order are kept, a repeated target pair is dropped, a missing one
/// is appended, and the result ends with `;` like Windows writes it.
pub(crate) fn merged(settings: &str, changes: &[(&str, bool)]) -> String {
    let mut out: Vec<String> = vec![];
    let mut done: Vec<&str> = vec![];
    for seg in settings.split(';') {
        let seg = seg.trim();
        if seg.is_empty() {
            continue;
        }
        match seg.split_once('=') {
            Some((k, _)) if changes.iter().any(|(name, _)| *name == k.trim()) => {
                let name = k.trim();
                if !done.contains(&name) {
                    let on = changes.iter().find(|(n, _)| *n == name).map(|(_, on)| *on).unwrap_or(false);
                    out.push(format!("{name}={}", u8::from(on)));
                    done.push(name);
                }
            }
            _ => out.push(seg.to_string()),
        }
    }
    for (name, on) in changes {
        if !done.contains(name) {
            out.push(format!("{name}={}", u8::from(*on)));
        }
    }
    format!("{};", out.join(";"))
}

/// What toggling switch `id` writes, given the current global settings:
/// Auto HDR and the windowed-games optimization move together the way
/// Windows moves them. None for an id that is not a graphics switch.
pub(crate) fn changes_for(id: u8, settings: &str) -> Option<Vec<(&'static str, bool)>> {
    match id {
        WINDOWED_ID => {
            let on = !flag_on(settings, WINDOWED);
            // Auto HDR cannot stay on without the optimization
            Some(if on { vec![(WINDOWED, true)] } else { vec![(WINDOWED, false), (AUTO_HDR, false)] })
        }
        AUTO_HDR_ID => {
            let on = !flag_on(settings, AUTO_HDR);
            // Auto HDR needs the optimization, so Windows turns it on too
            Some(if on { vec![(AUTO_HDR, true), (WINDOWED, true)] } else { vec![(AUTO_HDR, false)] })
        }
        VRR_ID => Some(vec![(VRR, !flag_on(settings, VRR))]),
        _ => None,
    }
}

fn global() -> String {
    sys::string_long(HKEY_CURRENT_USER, KEY, GLOBAL).unwrap_or_default()
}
fn windowed_on() -> Option<bool> { Some(flag_on(&global(), WINDOWED)) }
fn auto_hdr_on() -> Option<bool> { Some(flag_on(&global(), AUTO_HDR)) }
fn vrr_on() -> Option<bool> { Some(flag_on(&global(), VRR)) }

/// Flips one graphics switch and reads the write back; false when the
/// write was refused or the value did not change as asked.
pub(crate) fn toggle(id: u8) -> bool {
    let Some(changes) = changes_for(id, &global()) else { return false };
    let next = merged(&global(), &changes);
    sys::set_hkcu_string(KEY, GLOBAL, &next)
        && changes.iter().all(|(name, on)| flag_on(&global(), name) == *on)
}

/// One per-app preference as listed: (executable file name, preference).
/// `GpuPreference` 1 is power saving, 2 is high performance, anything else
/// (including a missing pair) is Windows deciding.
pub(crate) fn pref_of(settings: &str) -> u8 {
    match pair_value(settings, "GpuPreference").as_deref() {
        Some("1") => 1,
        Some("2") => 2,
        _ => 0,
    }
}
fn pref_text(pref: u8) -> String {
    match pref {
        1 => t!("энергосберегающий GPU", "power-saving GPU", zh: "节能 GPU", tw: "節能 GPU", uk: "енергоощадний GPU").into(),
        2 => t!("высокопроизводительный GPU", "high-performance GPU", zh: "高性能 GPU", tw: "高效能 GPU", uk: "високопродуктивний GPU").into(),
        _ => t!("Windows решает сама", "Windows decides", zh: "由 Windows 决定", tw: "由 Windows 決定", uk: "Windows вирішує сама").into(),
    }
}
fn app_rows() -> Vec<Row> {
    let mut apps: Vec<(String, u8)> = sys::value_names(HKEY_CURRENT_USER, KEY)
        .into_iter()
        .filter(|name| name != GLOBAL)
        .map(|path| {
            let pref = pref_of(&sys::string_long(HKEY_CURRENT_USER, KEY, &path).unwrap_or_default());
            let file = path.rsplit(['\\', '/']).next().unwrap_or(&path).to_string();
            (file, pref)
        })
        .collect();
    apps.sort_by_cached_key(|(file, _)| file.to_lowercase());
    if apps.is_empty() {
        return vec![Row::Info(
            t!("Настройки GPU по приложениям", "GPU preferences per app", zh: "按应用的 GPU 偏好", tw: "依應用程式的 GPU 偏好", uk: "Налаштування GPU за програмами").into(),
            t!("нет", "none", zh: "无", tw: "無", uk: "немає").into(),
        )];
    }
    apps.into_iter().take(20).map(|(file, pref)| Row::Info(file, pref_text(pref))).collect()
}

/// The graphics section: the three system-wide switches, the per-app
/// preferences as they stand, then the labelled per-app jump.
pub(crate) fn rows() -> Vec<Row> {
    let mut rows = vec![
        Row::Header(t!("Графика", "Graphics", zh: "图形", tw: "圖形", uk: "Графіка").into()),
        Row::Hint(Box::new(Row::Switch(
            t!("Оптимизации для оконных игр", "Optimizations for windowed games", zh: "窗口化游戏优化", tw: "視窗化遊戲最佳化", uk: "Оптимізації для віконних ігор").into(),
            windowed_on, Op::SysOpt(WINDOWED_ID),
        )), t!(
            "Снижает задержку в играх DirectX 10/11 в окне и без рамки; выключение также выключает Auto HDR. Перезапустите игру.",
            "Lowers latency in DirectX 10/11 games in a window or borderless; turning it off also turns Auto HDR off. Restart the game.",
            zh: "降低 DirectX 10/11 窗口/无边框游戏的延迟；关闭时也会关闭自动 HDR。改后重启游戏。",
            tw: "降低 DirectX 10/11 視窗/無邊框遊戲的延遲；關閉時也會關閉自動 HDR。改後重新啟動遊戲。",
            uk: "Зменшує затримку в іграх DirectX 10/11 у вікні та без рамки; вимкнення також вимикає Auto HDR. Перезапустіть гру."
        ).into()),
        Row::Hint(Box::new(Row::Switch(
            t!("Auto HDR", "Auto HDR", zh: "自动 HDR", tw: "自動 HDR", uk: "Auto HDR").into(),
            auto_hdr_on, Op::SysOpt(AUTO_HDR_ID),
        )), t!(
            "Делает поддерживаемые игры ярче на HDR-дисплее (нужен включённый HDR); включение также включает оптимизации для оконных игр.",
            "Brightens supported games on an HDR display (HDR must be on); turning it on also turns on optimizations for windowed games.",
            zh: "在 HDR 显示器上让支持的游戏更亮（需先开 HDR）；打开时也会打开窗口化游戏优化。",
            tw: "在 HDR 顯示器上讓支援的遊戲更亮（需先開 HDR）；開啟時也會開啟視窗化遊戲最佳化。",
            uk: "Робить підтримувані ігри яскравішими на HDR-дисплеї (потрібен увімкнений HDR); увімкнення також вмикає оптимізації для віконних ігор."
        ).into()),
        Row::Hint(Box::new(Row::Switch(
            t!("Переменная частота обновления", "Variable refresh rate", zh: "可变刷新率", tw: "可變重新整理率", uk: "Змінна частота оновлення").into(),
            vrr_on, Op::SysOpt(VRR_ID),
        )), t!(
            "Для мониторов с FreeSync, G-SYNC или Adaptive-Sync: частота подстраивается под игру, меньше разрывов кадра.",
            "For FreeSync, G-SYNC or Adaptive-Sync monitors: the refresh rate follows the game, with less tearing.",
            zh: "适用于 FreeSync、G-SYNC 或 Adaptive-Sync 显示器：刷新率跟随游戏，减少画面撕裂。",
            tw: "適用於 FreeSync、G-SYNC 或 Adaptive-Sync 顯示器：重新整理率跟隨遊戲，減少畫面撕裂。",
            uk: "Для моніторів із FreeSync, G-SYNC або Adaptive-Sync: частота підлаштовується під гру, менше розривів кадру."
        ).into()),
    ];
    rows.extend(app_rows());
    rows.push(Row::Item(
        t!("GPU для каждого приложения…", "GPU for each app…", zh: "为每个应用选 GPU…", tw: "為每個應用程式選 GPU…", uk: "GPU для кожної програми…").into(),
        t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中", uk: "у параметрах Windows").into(),
        Cmd::NativeSettings("ms-settings:display-advancedgraphics"),
    ));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_pair_is_the_windows_default_on() {
        assert!(flag_on("", WINDOWED));
        assert!(flag_on("DXGIEffects=1028;", AUTO_HDR));
        assert!(flag_on("SwapEffectUpgradeEnable=1;", WINDOWED));
        assert!(!flag_on("SwapEffectUpgradeEnable=0;", WINDOWED));
        assert_eq!(pair_value("AutoHDREnable=0;SwapEffectUpgradeEnable=1;", WINDOWED).as_deref(), Some("1"));
        assert_eq!(pair_value("AutoHDREnable=0;", WINDOWED), None);
    }

    #[test]
    fn merging_keeps_other_pairs_and_drops_repeats() {
        assert_eq!(
            merged("DXGIEffects=1028;SwapEffectUpgradeEnable=1;AutoHDREnable=1;", &[(WINDOWED, false), (AUTO_HDR, false)]),
            "DXGIEffects=1028;SwapEffectUpgradeEnable=0;AutoHDREnable=0;"
        );
        assert_eq!(merged("", &[(VRR, true)]), "VRROptimizeEnable=1;");
        assert_eq!(merged("VRROptimizeEnable=1;VRROptimizeEnable=0;", &[(VRR, false)]), "VRROptimizeEnable=0;");
        assert_eq!(merged("GpuPreference=2", &[(AUTO_HDR, true)]), "GpuPreference=2;AutoHDREnable=1;");
    }

    #[test]
    fn auto_hdr_and_windowed_optimizations_move_together() {
        // both on by default: turning the optimization off takes Auto HDR with it
        assert_eq!(changes_for(WINDOWED_ID, ""), Some(vec![(WINDOWED, false), (AUTO_HDR, false)]));
        assert_eq!(changes_for(WINDOWED_ID, "SwapEffectUpgradeEnable=0;"), Some(vec![(WINDOWED, true)]));
        // turning Auto HDR on turns the optimization on too
        assert_eq!(changes_for(AUTO_HDR_ID, "AutoHDREnable=0;SwapEffectUpgradeEnable=0;"), Some(vec![(AUTO_HDR, true), (WINDOWED, true)]));
        assert_eq!(changes_for(AUTO_HDR_ID, ""), Some(vec![(AUTO_HDR, false)]));
        assert_eq!(changes_for(VRR_ID, "VRROptimizeEnable=0;"), Some(vec![(VRR, true)]));
        assert_eq!(changes_for(38, ""), None);
        assert!(!toggle(38));
    }

    #[test]
    fn per_app_preference_reads_the_gpu_pair() {
        assert_eq!(pref_of("GpuPreference=2;"), 2);
        assert_eq!(pref_of("GpuPreference=1;"), 1);
        assert_eq!(pref_of("GpuPreference=0;"), 0);
        assert_eq!(pref_of("AutoHDREnable=4147;"), 0);
        assert_eq!(pref_of(""), 0);
    }

    #[test]
    fn rows_are_header_three_switches_then_the_jump() {
        let rows = rows();
        assert!(matches!(rows[0], Row::Header(_)));
        for (i, id) in [WINDOWED_ID, AUTO_HDR_ID, VRR_ID].into_iter().enumerate() {
            assert!(matches!(&rows[i + 1], Row::Hint(inner, _) if matches!(**inner, Row::Switch(_, _, Op::SysOpt(got)) if got == id)), "row {}", i + 1);
        }
        assert!(matches!(rows.last(), Some(Row::Item(_, _, Cmd::NativeSettings("ms-settings:display-advancedgraphics")))));
    }
}
