//! CPU / memory / GPU one-click cleanup (Settings > System): purge the
//! standby memory list once (cached file data Windows would otherwise
//! repurpose page by page under pressure, which is the CPU-visible
//! stutter) and wipe the GPU shader caches (NVIDIA DXCache/GLCache,
//! AMD DxCache/DxcCache, DirectX D3DSCache — games and apps rebuild
//! them, first launch may stutter a little). Deliberately not done:
//! killing processes or trimming working sets (pages fault straight
//! back in: slower, and unsaved work is at risk), Prefetch deletion
//! (makes launches slower), and any "CPU cache" placebo. Needs
//! administrator rights for the standby purge; the caller elevates.

use std::{fs, path::{Path, PathBuf}};
use winrust_common::{t, tf};

/// Shader-cache folders under the signed-in user's LocalAppData.
const SHADER_CACHES: [&str; 5] = [
    r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"D3DSCache", r"AMD\DxCache", r"AMD\DxcCache",
];

/// The signed-in user's LocalAppData. Cross-account UAC runs as another
/// administrator, whose own profile is the wrong one to clean: the
/// `--sid` the settings app passes names the signed-in user, whose
/// profile folder the ProfileList key records.
fn local_app_data() -> Option<PathBuf> {
    let sid = std::env::var(winrust_common::reg::SID_ENV).ok()
        .filter(|s| winrust_common::reg::valid_sid(s));
    if let Some(sid) = sid {
        let key = format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}");
        if let Some(profile) = winrust_common::reg::get_text(&key, "ProfileImagePath") {
            let local = PathBuf::from(profile).join(r"AppData\Local");
            if local.is_dir() {
                return Some(local);
            }
        }
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_dir())
}

/// Wipes the contents of one cache folder (the folder itself stays).
/// Links are never followed and in-use files are skipped, not forced:
/// returns (bytes removed, entries skipped).
fn wipe_contents(dir: &Path) -> (u64, u32) {
    let (mut bytes, mut skipped) = (0u64, 0u32);
    let Ok(entries) = fs::read_dir(dir) else { return (0, 0) };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else { skipped += 1; continue };
        if meta.file_type().is_symlink() {
            skipped += 1; // never follow a link out of the cache folder
        } else if meta.is_dir() {
            let (b, s) = wipe_contents(&path);
            bytes += b;
            skipped += s;
            if fs::remove_dir(&path).is_err() && path.read_dir().is_ok_and(|mut d| d.next().is_some()) {
                skipped += 1;
            }
        } else if fs::remove_file(&path).is_ok() {
            bytes += meta.len();
        } else {
            skipped += 1; // in use right now: leave it, say so in the count
        }
    }
    (bytes, skipped)
}

fn mb(bytes: u64) -> u64 { bytes / (1024 * 1024) }

/// Did the standby purge really drop the list? Read back after: what is
/// left must be a small fraction of what was there (it rebuilds at once,
/// so exact zero is not the bar), or already small before.
pub(crate) fn standby_dropped(before: Option<u64>, after: Option<u64>) -> bool {
    match (before, after) {
        (Some(b), Some(a)) => a <= b / 4 || a < 64 * 1024 * 1024,
        _ => false, // unreadable is unverified, never success
    }
}

/// The cleanup itself, verified by reading back: the standby list must
/// really have dropped and the shader caches must really be empty (or
/// absent). Anything skipped, left behind or unverifiable is an Err
/// naming it — the exit code alone used to claim "cleanup done" over
/// in-use files and a profile folder that was never found.
pub(crate) fn clean() -> Result<(), String> {
    let before = winrust_common::mem::lists().map(|l| l.standby);
    winrust_common::mem::purge_standby().map_err(|_| {
        t!("释放待机缓存失败：需要管理员权限", "Releasing the standby cache failed: administrator rights are needed", zh: "释放待机缓存失败：需要管理员权限", tw: "釋放待機快取失敗：需要系統管理員權限", uk: "Не вдалося звільнити резервний кеш: потрібні права адміністратора").to_string()
    })?;
    println!("{}", match before {
        Some(b) => { let n = mb(b); tf!("内存：待机缓存已释放（约 {n} MB，缓存会自己慢慢建回来）", "Memory: standby cache released (about {n} MB; it rebuilds itself)", zh: "内存：待机缓存已释放（约 {n} MB，缓存会自己慢慢建回来）", tw: "記憶體：待機快取已釋放（約 {n} MB，快取會自己慢慢建回來）", uk: "Пам'ять: резервний кеш звільнено (близько {n} МБ; він відновиться сам)") },
        None => t!("内存：待机缓存已释放（缓存会自己慢慢建回来）", "Memory: standby cache released (it rebuilds itself)", zh: "内存：待机缓存已释放（缓存会自己慢慢建回来）", tw: "記憶體：待機快取已釋放（快取會自己慢慢建回來）", uk: "Пам'ять: резервний кеш звільнено (він відновиться сам)").to_string(),
    });
    let after = winrust_common::mem::lists().map(|l| l.standby);
    let (mut bytes, mut skipped, mut left) = (0u64, 0u32, 0u64);
    let local = local_app_data();
    if let Some(local) = &local {
        for rel in SHADER_CACHES {
            let dir = local.join(rel);
            if fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
                let (b, s) = wipe_contents(&dir);
                bytes += b;
                skipped += s;
                left += dir_bytes(&dir); // read back: what is really still there
            }
        }
    }
    { let n = mb(bytes); println!("{}", tf!("GPU：着色器缓存已清理约 {n} MB（游戏和应用会自己重建，首次启动可能略卡）", "GPU: about {n} MB of shader cache cleared (games and apps rebuild it; first launch may stutter a little)", zh: "GPU：着色器缓存已清理约 {n} MB（游戏和应用会自己重建，首次启动可能略卡）", tw: "GPU：著色器快取已清理約 {n} MB（遊戲和應用程式會自己重建，首次啟動可能略卡）", uk: "GPU: очищено близько {n} МБ кешу шейдерів (ігри та програми перезберуть його; перший запуск може трохи гальмувати)")); }
    if skipped > 0 {
        { let n = skipped; println!("{}", tf!("有 {n} 项正在使用或为链接，已跳过未强删", "{n} item(s) were in use or links and were skipped, not force-deleted", zh: "有 {n} 项正在使用或为链接，已跳过未强删", tw: "有 {n} 項正在使用或為連結，已略過未強刪", uk: "{n} елемент(и) використовувалися або були посиланнями і пропущені, без примусового видалення")); }
    }
    let mut problems: Vec<String> = vec![];
    if !standby_dropped(before, after) {
        problems.push(t!("待机缓存回读没降下来（或读不到），释放未证实", "the standby cache did not drop on read-back (or could not be read), so the release is unverified", zh: "待机缓存回读没降下来（或读不到），释放未证实", tw: "待機快取回讀沒降下來（或讀不到），釋放未證實", uk: "резервний кеш не зменшився при зворотному читанні (або не читається), звільнення не підтверджено").into());
    }
    if local.is_none() {
        problems.push(t!("找不到登录用户的缓存目录，GPU 着色器缓存没清", "the signed-in user's cache folder was not found, so the GPU shader caches were not cleared", zh: "找不到登录用户的缓存目录，GPU 着色器缓存没清", tw: "找不到登入使用者的快取資料夾，GPU 著色器快取沒清", uk: "папку кешу користувача не знайдено, кеші шейдерів GPU не очищено").into());
    } else if skipped > 0 || left > 0 {
        let n = mb(left);
        problems.push(tf!("着色器缓存还剩约 {n} MB（{skipped} 项正在使用或为链接），关掉游戏/应用后再清一次", "about {n} MB of shader cache is left ({skipped} item(s) in use or links); close the game/app and clean again", zh: "着色器缓存还剩约 {n} MB（{skipped} 项正在使用或为链接），关掉游戏/应用后再清一次", tw: "著色器快取還剩約 {n} MB（{skipped} 項正在使用或為連結），關掉遊戲/應用程式後再清一次", uk: "лишилося близько {n} МБ кешу шейдерів ({skipped} елемент(и) зайняті або посилання); закрийте гру/програму і очистіть ще раз"));
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("；")) }
}

/// Bytes still under `dir` (links not followed): the cleanup read-back.
fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    entries.flatten().map(|e| match fs::symlink_metadata(e.path()) {
        Ok(m) if m.is_dir() && !m.file_type().is_symlink() => dir_bytes(&e.path()),
        Ok(m) if m.is_file() => m.len(),
        _ => 0,
    }).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wipe_removes_contents_keeps_folder_and_skips_links() {
        let dir = std::env::temp_dir().join(format!("winrust-clean-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("a.bin"), [0u8; 100]).unwrap();
        fs::write(dir.join("sub/b.bin"), [0u8; 50]).unwrap();
        let (bytes, skipped) = wipe_contents(&dir);
        assert_eq!((bytes, skipped), (150, 0));
        assert!(dir.is_dir() && fs::read_dir(&dir).unwrap().next().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn standby_release_counts_only_when_read_back_dropped() {
        assert!(super::standby_dropped(Some(4 << 30), Some(100 << 20)));
        assert!(super::standby_dropped(Some(50 << 20), Some(40 << 20)), "already small");
        assert!(!super::standby_dropped(Some(4 << 30), Some(3 << 30)), "barely moved");
        assert!(!super::standby_dropped(None, Some(0)), "unreadable before");
        assert!(!super::standby_dropped(Some(4 << 30), None), "unreadable after");
    }

    #[test]
    fn shader_caches_are_fixed_relative_paths() {
        for rel in SHADER_CACHES {
            assert!(!rel.contains("..") && !rel.starts_with('\\') && !rel.contains(':'), "{rel}");
        }
    }
}
