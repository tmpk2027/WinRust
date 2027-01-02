//! Steam Wallpaper Engine discovery, Workshop parsing, config polling, and playback control.

use super::{RUN, RUN_NAME, SCREEN, Video, is_video, own, own_dir, screen_text};
use crate::*;
use std::path::{Path, PathBuf};
use winrust_common::live_wallpaper::{Live, displays};

/// Wallpaper Engine's Steam app id.
const APP_ID: &str = "431960";

/// The `"path"  "D:\\SteamLibrary"` lines of libraryfolders.vdf.
pub(super) fn libraries(vdf: &str) -> Vec<String> {
    vdf.lines()
        .filter_map(|l| l.trim().strip_prefix("\"path\"")?.trim().strip_prefix('"')?.strip_suffix('"'))
        .map(|p| p.replace(r"\\", r"\"))
        .collect()
}

fn json(path: &Path) -> Option<windows::Data::Json::JsonObject> {
    let text = std::fs::read_to_string(path).ok()?;
    windows::Data::Json::JsonObject::Parse(&windows::core::HSTRING::from(text.trim_start_matches('\u{feff}'))).ok()
}

/// A wallpaper of Wallpaper Engine's (a Workshop folder or one of the user's own projects): a scene, a web page, a video,
/// played by Wallpaper Engine from its project.json. None for folders without a type (presets, asset packs).
pub(super) fn project(dir: &Path) -> Option<Video> {
    use windows::core::HSTRING;
    let json = json(&dir.join("project.json"))?;
    let get = |k: &str| json.GetNamedString(&HSTRING::from(k)).ok().map(|s| s.to_string());
    get("type").filter(|t| !t.trim().is_empty())?;
    // a file name only: the folder is Workshop content, somebody else's data
    let inside = |k: &str| get(k).filter(|n| Path::new(n).file_name().is_some_and(|f| f == n.as_str())).map(|n| dir.join(n)).filter(|p| p.is_file());
    let title = get("title").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| dir.file_name().unwrap_or_default().to_string_lossy().into_owned());
    Some(Video { title, path: dir.join("project.json").to_string_lossy().into_owned(), preview: inside("preview") })
}


/// Every Steam library folder, lower case.
fn steam_libraries() -> Vec<String> {
    let Some(steam) = sys::string_long(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath") else { return vec![] };
    let steam = steam.replace('/', r"\");
    let mut libs = libraries(&std::fs::read_to_string(format!(r"{steam}\steamapps\libraryfolders.vdf")).unwrap_or_default());
    libs.push(steam);
    libs.iter_mut().for_each(|l| *l = l.to_lowercase());
    libs.sort();
    libs.dedup();
    libs
}

/// Wallpaper Engine's program, when it is installed: wallpaper64.exe, or wallpaper32.exe where that is all there is.
/// Looked for once a run of Settings (it is asked for every row drawn).
pub fn engine() -> Option<PathBuf> {
    thread_local! { static FOUND: std::cell::OnceCell<Option<PathBuf>> = const { std::cell::OnceCell::new() } }
    FOUND.with(|f| f.get_or_init(find_engine).clone())
}

fn find_engine() -> Option<PathBuf> {
    steam_libraries().into_iter().map(|l| PathBuf::from(l).join(r"steamapps\common\wallpaper_engine")).find_map(|dir| {
        ["wallpaper64.exe", "wallpaper32.exe"].into_iter().map(|e| dir.join(e)).find(|p| p.is_file())
    })
}

/// The Workshop subscriptions and the user's own Wallpaper Engine projects.
fn workshop(exe: &Path) -> Vec<Video> {
    let mut dirs: Vec<PathBuf> = steam_libraries().iter().map(|l| PathBuf::from(format!(r"{l}\steamapps\workshop\content\{APP_ID}"))).collect();
    dirs.extend(exe.parent().map(|d| d.join(r"projects\myprojects")));
    let mut v: Vec<Video> = dirs.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).filter_map(|e| project(&e.path())).collect();
    v.sort_by_key(|v| v.title.to_lowercase());
    v
}

/// A path as Wallpaper Engine and Windows write it, made comparable (including canonical `\\?\` paths).
fn norm(p: &str) -> String {
    super::remove::norm_video_path(p)
}

/// Whether Wallpaper Engine's `selected` file is the wallpaper `item`: a project is its whole folder (it names the
/// project.json, scene.pkg or index.html in it), a video of the user's own is the file itself.
pub(super) fn same(item: &str, selected: &str) -> bool {
    let (item, selected) = (norm(item), norm(selected));
    match item.strip_suffix(r"\project.json") {
        Some(dir) => selected.strip_prefix(dir).is_some_and(|rest| rest.starts_with('\\')),
        None => item == selected,
    }
}

/// What Wallpaper Engine shows on each of its monitors (Monitor0, Monitor1, …), from its config.json for this Windows user.
fn engine_selected(exe: &Path) -> Vec<String> {
    thread_local! { static SEEN: std::cell::RefCell<(Option<std::time::Instant>, Vec<String>)> = const { std::cell::RefCell::new((None, Vec::new())) } }
    // drawn for every row of the list: looked at again at most twice a second
    if let Some(v) = SEEN.with_borrow(|(at, v)| at.filter(|a| a.elapsed().as_millis() < 500).map(|_| v.clone())) {
        return v;
    }
    let v: Vec<String> = (|| {
        use windows::core::HSTRING;
        let cfg = json(&exe.parent()?.join("config.json"))?;
        let user = std::env::var("USERNAME").unwrap_or_default();
        let mine = cfg.GetNamedObject(&HSTRING::from(user)).ok()?;
        let picked = mine.GetNamedObject(&"general".into()).ok()?.GetNamedObject(&"wallpaperconfig".into()).ok()?.GetNamedObject(&"selectedwallpapers".into()).ok()?;
        Some((0..16).map_while(|i| picked.GetNamedObject(&HSTRING::from(format!("Monitor{i}"))).ok()).map(|m| m.GetNamedString(&"file".into()).map(|s| s.to_string()).unwrap_or_default()).collect())
    })()
    .unwrap_or_default();
    SEEN.set((Some(std::time::Instant::now()), v.clone()));
    v
}

/// The wallpapers Wallpaper Engine shows on the `screen`th display (all of them for 0).
pub(super) fn engine_shown(exe: &Path, screen: usize) -> Vec<String> {
    let all = engine_selected(exe);
    match screen {
        0 => all,
        n => all.into_iter().nth(n - 1).into_iter().collect(),
    }
}

/// The still picture of a wallpaper Wallpaper Engine plays: its project's preview, a video of the user's own itself.
pub(super) fn engine_preview(file: &str) -> Option<PathBuf> {
    let file = PathBuf::from(file.replace('/', r"\"));
    if is_video(&file) && !file.parent()?.join("project.json").is_file() {
        return Some(file);
    }
    let dir = file.parent()?;
    project(dir).and_then(|p| p.preview).or_else(|| ["preview.jpg", "preview.gif", "preview.png"].iter().map(|n| dir.join(n)).find(|p| p.is_file()))
}

/// Has Wallpaper Engine play `video` on the chosen display, or take its wallpaper away (None).
/// Build before teardown: Wallpaper Engine is started and answers the command first; only then
/// does our own player step aside. A failure keeps the old wallpaper and says so (the bottom
/// bar, from the worker thread) instead of the old silent success. Starting it takes seconds,
/// so the work is on a thread; the immediate errors (missing file) return at once.
pub(super) fn engine_play(exe: &Path, video: Option<&str>) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    if let Some(v) = video {
        if !Path::new(v).is_file() {
            return Err(t!("Файл обоев не найден, прежние обои оставлены", "The wallpaper file was not found; the previous wallpaper was kept", zh: "找不到这个壁纸文件，已保留原来的壁纸", tw: "找不到這個桌布檔案，已保留原來的桌布", uk: "Файл шпалер не знайдено, попередні шпалери залишено").into());
        }
    }
    let monitors: Vec<usize> = match SCREEN.get() {
        0 => (0..displays().len().max(1)).collect(),
        n => vec![n - 1],
    };
    let (exe, video) = (exe.to_path_buf(), video.map(str::to_string));
    std::thread::spawn(move || {
        const NO_WINDOW: u32 = 0x0800_0000;
        let running = || ["wallpaper64.exe", "wallpaper32.exe"].iter().any(|n| !winrust_common::proc::pids(n).is_empty());
        let fail = |msg: String| crate::input::note(msg);
        if !running() && video.is_some() {
            let spawned = std::process::Command::new(&exe).creation_flags(NO_WINDOW).spawn().is_ok();
            let started = spawned && (0..40).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(500));
                running()
            });
            if !started {
                fail(t!("Wallpaper Engine не запустился, прежние обои оставлены", "Wallpaper Engine did not start; the previous wallpaper was kept", zh: "Wallpaper Engine 没启动起来，已保留原来的壁纸", tw: "Wallpaper Engine 沒啟動起來，已保留原來的桌布", uk: "Wallpaper Engine не запустився, попередні шпалери залишено").into());
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(3)); // it answers commands once its window is up
        }
        let mut ok = true;
        // turning off with Wallpaper Engine not running: no command (it would start it), just our player below
        for m in if running() { &monitors[..] } else { &[] } {
            let m = m.to_string();
            let args: Vec<&str> = match &video {
                Some(v) => vec!["-control", "openWallpaper", "-file", v, "-monitor", &m],
                None => vec!["-control", "closeWallpaper", "-monitor", &m],
            };
            ok &= winrust_common::run::status(std::process::Command::new(&exe).args(args).creation_flags(NO_WINDOW), std::time::Duration::from_secs(30)).is_ok_and(|s| s.success());
        }
        if !ok {
            fail(t!("Wallpaper Engine не принял команду, прежние обои оставлены", "Wallpaper Engine did not accept the command; the previous wallpaper was kept", zh: "Wallpaper Engine 没接受这条命令，已保留原来的壁纸", tw: "Wallpaper Engine 沒接受這條命令，已保留原來的桌布", uk: "Wallpaper Engine не прийняв команду, попередні шпалери залишено").into());
            return;
        }
        {
            // only now, with the command accepted, does our own player step aside
            let mut live = Live::load();
            if live.active() {
                live.set_video(None, "");
                if live.save().is_err() {
                    fail(t!("Новые обои включены, но прежний плеер не удалось остановить", "The new wallpaper is on, but the previous player could not be stopped", zh: "新壁纸已启用，但原来的播放器没能停下来", tw: "新桌布已啟用，但原來的播放器沒能停下來", uk: "Нові шпалери ввімкнено, але попередній програвач не вдалося зупинити").into());
                    return;
                }
            }
            if !sys::set_hkcu_string(RUN, RUN_NAME, "") {
                fail(t!("Новые обои включены, но автозапуск прежнего плеера не убрался", "The new wallpaper is on, but the previous player's autostart was not removed", zh: "新壁纸已启用，但原播放器的开机自启没去掉", tw: "新桌布已啟用，但原播放器的開機自啟沒去掉", uk: "Нові шпалери ввімкнено, але автозапуск попереднього програвача не прибрано").into());
            }
        }
    });
    Ok(())
}

/// Stops Wallpaper Engine on any monitor currently displaying `target` (never launches it).
/// Returns whether any monitor matched.
pub(crate) fn engine_stop_if(exe: &Path, target: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    let target_s = target.to_string_lossy();
    let monitors: Vec<usize> = engine_selected(exe)
        .into_iter()
        .enumerate()
        .filter(|(_, shown)| same(&target_s, shown))
        .map(|(i, _)| i)
        .collect();
    if monitors.is_empty() {
        return false;
    }
    const NO_WINDOW: u32 = 0x0800_0000;
    if ["wallpaper64.exe", "wallpaper32.exe"].iter().any(|n| !winrust_common::proc::pids(n).is_empty()) {
        for m in monitors {
            let mut cmd = std::process::Command::new(exe);
            cmd.args(["-control", "closeWallpaper", "-monitor", &m.to_string()])
                .creation_flags(NO_WINDOW);
            let _ = winrust_common::run::status(&mut cmd, std::time::Duration::from_secs(30));
        }
    }
    true
}

/// Wallpaper Engine's own window, to browse the Workshop or change a wallpaper's settings.
pub fn open_engine() {
    if let Some(exe) = engine() {
        winrust_common::launch::executable_args(&exe, &[]);
    }
}


/// With Wallpaper Engine: it plays everything, and its own window has the settings of each wallpaper.
pub(super) fn engine_rows(mut rows: Vec<Row>, exe: &Path) -> Vec<Row> {
    if displays().len() > 1 {
        rows.push(Row::Cycle(t!("Экран", "Display", ja: "ディスプレイ", pt: "Tela", zh: "显示器", es: "Pantalla", de: "Bildschirm", fr: "Écran", tr: "Ekran", tw: "顯示器", ko: "디스플레이", uk: "Екран").into(), screen_text, Op::LiveScreen));
    }
    rows.push(Row::Item(t!("Открыть Wallpaper Engine", "Open Wallpaper Engine", ja: "Wallpaper Engine を開く", pt: "Abrir o Wallpaper Engine", zh: "打开 Wallpaper Engine", es: "Abrir Wallpaper Engine", de: "Wallpaper Engine öffnen", fr: "Ouvrir Wallpaper Engine", tr: "Wallpaper Engine'i aç", tw: "開啟 Wallpaper Engine", ko: "Wallpaper Engine 열기", uk: "Відкрити Wallpaper Engine").into(), String::new(), Cmd::Engine));
    rows.push(Row::Item(t!("Выключить живые обои", "Turn live wallpaper off", ja: "ライブ壁紙をオフにする", pt: "Desativar plano de fundo animado", zh: "关闭动态壁纸", es: "Desactivar el fondo animado", de: "Live-Hintergrund ausschalten", fr: "Désactiver le fond animé", tr: "Canlı duvar kâğıdını kapat", tw: "關閉動態桌布", ko: "라이브 배경 화면 끄기", uk: "Вимкнути живі шпалери").into(), String::new(), Cmd::LiveOff));
    let own = own_dir().map(|d| own(&d)).unwrap_or_default();
    if !own.is_empty() {
        rows.push(Row::Header(t!("Ваши видео", "Your videos", ja: "自分の動画", pt: "Seus vídeos", zh: "你的视频", es: "Tus vídeos", de: "Eigene Videos", fr: "Vos vidéos", tr: "Videolarınız", tw: "你的影片", ko: "내 동영상", uk: "Ваші відео").into()));
        super::grid(&mut rows, own);
    }
    rows.push(Row::Header("Wallpaper Engine".into()));
    super::grid(&mut rows, workshop(exe));
    rows
}
