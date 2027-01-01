//! Bar settings: per-section reset logic.

use super::*;

pub(super) unsafe fn reset_section(h: HWND, s: usize) {
    use i18n::style as st;
    if bar_settings_locked() && s != 7 {
        RESET_ARMED.set(false);
        InvalidateRect(h, null(), 0);
        return; // the policy forbids changing bar settings: their reset too, as in `activate`
    }
    macro_rules! off {
        ($($o:expr),*) => {{ $(crate::options::reset_opt($o));* }};
    }
    match s {
        0 => {
            st::Theme { name: String::new(), style: st::DEFAULT_STYLE, colors: [u32::MAX; 7], opacity: 100 }.apply();
            st::set_island_align(st::BarAlign::Center); // the island rows live in this section
            st::set_island_size(100);
            off!(Opt::PreviewGlass, Opt::DimIdle, Opt::DimStrength, Opt::DimDelay, Opt::FlatBar);
            relook(true);
            second::invalidate();
        }
        1 => {
            st::save_themes(&[]);
            let _ = st::set_windows_looks(&Default::default());
            relook(true);
        }
        2 => {
            crate::dragbar::forget();
            st::reset_side();
            st::set_bar_size(1);
            st::set_icon_size(60);
            st::set_autohide_mode(st::AutoHide::Off);
            st::set_floating(false);
            off!(Opt::HideDelay, Opt::FitContent, Opt::AppIconPx, Opt::NoIconContrast, Opt::IndicatorStyle, Opt::Attention, Opt::FontPct, Opt::FloatDock, Opt::DockSpace, Opt::Spacing, Opt::TrayIconPx, Opt::SystemIcons, Opt::NoChargeAnim, Opt::SideTitles, Opt::NavigationIconPx, Opt::NoMovableBar, Opt::NoRunGrow, Opt::GenieMin, Opt::LockDockIcons);
            reload_icons();
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        3 => {
            st::set_align_left(!i18n::win11());
            st::set_island_align(st::BarAlign::Center);
            st::set_island_size(100);
            st::set_start_left(false);
            st::set_tray_all(true); // the default: every tray icon on the bar, none folded
            off!(Opt::StartProgram, Opt::StartFirst, Opt::NeverCombine, Opt::NoSearch, Opt::SearchPill, Opt::NoTaskView, Opt::NoStore, Opt::StartGrid, Opt::StartAll, Opt::NoDiscordCount, Opt::Keyboard, Opt::NoLang, Opt::NoNet, Opt::NoSound, Opt::NoGear, Opt::NoStartPins, Opt::RecycleBin, Opt::PowerOrder, Opt::CpuWidget, Opt::MemWidget, Opt::GpuWidget, Opt::NetWidget, Opt::DiskWidget, Opt::WeatherWidget, Opt::TodoWidget, Opt::DayWidget, Opt::CountdownWidget, Opt::AiWidget, Opt::GithubWidget, Opt::ScreenWidget, Opt::WallpaperWidget, Opt::NoteWidget, Opt::MusicWidget, Opt::CompactStats, Opt::NoStartSearch, Opt::StartRecent, Opt::HideStartPower, Opt::ShowTrayDupes, Opt::BreakRemind, Opt::WallpaperRotate, Opt::MinThumbs, Opt::SearchChips, Opt::NoDevBat);
            crate::set_power_shown(true);
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        4 => {
            preferences::reset();
            crate::set_stick(false);
            crate::tiler::stop();
            st::set_alttab_per_monitor(false);
            off!(Opt::OwnMonitor, Opt::MenuClick, Opt::PreviewDelay, Opt::GroupClick, Opt::MidNew, Opt::WheelWindow, Opt::NoDragSnap, Opt::NoKill, Opt::BigAltTab, Opt::NoAltHover, Opt::AltTabPointer, Opt::NoToasts, Opt::NoLowBattery, Opt::SecondNoStart, Opt::SecondNoPins, Opt::SecondNoTray, Opt::SecondNoClock, Opt::SecondNoWidgets, Opt::DragCancel, Opt::NoEmoji, Opt::HotCornerTL, Opt::HotCornerTR, Opt::HotCornerBL, Opt::HotCornerBR, Opt::HotCornerDelay, Opt::TextExpand, Opt::KeyRemap);
            crate::barmon::set_chosen("");
            second::set_enabled(true);
            second::invalidate();
            crate::refresh_windows();
            relook(false);
        }
        5 => {
            off!(Opt::Island, Opt::IslandNotch, Opt::IslandStats, Opt::IslandSpeed, Opt::IslandDelay, Opt::IslandQuiet, Opt::IslandAlertSize, Opt::IslandFullscreen, Opt::IslandAllScreens, Opt::IslandRest, Opt::IslandHomeOff, Opt::IslandCodeOff, Opt::IslandPreset, Opt::IslandCapsuleSize, Opt::IslandPanelSize, Opt::IslandScreenMode);
            let _ = island::set_screen_choice("");
            island::update();
        }
        6 => {
            crate::clip::toolbar::reset();
            off!(Opt::NoSnip, Opt::ShotAlways, Opt::PrtScRegion, Opt::PrtScWindows, Opt::ShotNoClip, Opt::ShotNoFile, Opt::ShotFormat, Opt::ShotQuality, Opt::ShotUpload, Opt::ShotKey, Opt::ShotLens, Opt::ColorRgb, Opt::ShotHint, Opt::RecNoSound, Opt::RecMic);
        }
        7 => {
            // the default is Windows' own display language: the choice file goes away, the reload follows Windows
            // per-user choice file, plus the legacy copy so it is not migrated straight back
            if let Some(f) = winrust_common::install::data_dir().map(|d| d.join("lang.txt")) {
                _ = std::fs::remove_file(f);
            }
            _ = std::fs::remove_file(winrust_common::install::legacy_data_dir().join("lang.txt"));
            i18n::reload_lang();
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        }
        // the Bar menu section: its order, lock and hints, nothing else
        9 => {
            _ = std::fs::remove_file(crate::barmenu::file());
            off!(Opt::LockDockIcons, Opt::NoMenuHints); // reset_opt also deletes the legacy lock file
        }
        10 => {
            clock_format::reset();
            off!(Opt::NoClock);
            relook(true);
        }
        about::SECTION => {} // no settings there
        // the Reset section: everything at once, the way its own row does
        _ => reset_everything(),
    }
    RESET_ARMED.set(false);
    InvalidateRect(h, null(), 0);
}

/// Every bar setting back to its default: the Reset section's row and its corner button.
pub(super) unsafe fn reset_everything() {
    clock_format::reset();
    preferences::reset();
    i18n::style::reset_all();
    crate::OPTS.iter().for_each(|o| crate::options::reset_opt(o.0));
    let _ = island::set_screen_choice("");
    crate::barmon::set_chosen("");
    crate::set_power_shown(true);
    crate::set_stick(false);
    crate::tiler::stop();
    _ = std::fs::remove_file(crate::barmenu::file()); // the menu's order and the lock go back to their own defaults too
    _ = std::fs::remove_file(crate::arrange::lock_file()); // legacy; the Opt itself went with OPTS above
    second::set_enabled(true);
    second::invalidate();
    reset_shown();
    crate::refresh_windows();
    relook(true);
}


