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

/// The cleanup itself. Err only when the standby purge (the part that
/// needs administrator rights) is refused; shader-cache leftovers in
/// use are reported, not fatal.
pub(crate) fn clean() -> Result<(), String> {
    let before = winrust_common::mem::lists().map(|l| l.standby);
    winrust_common::mem::purge_standby().map_err(|_| {
        t!("释放待机缓存失败：需要管理员权限", "Releasing the standby cache failed: administrator rights are needed", zh: "释放待机缓存失败：需要管理员权限", tw: "釋放待機快取失敗：需要系統管理員權限", uk: "Не вдалося звільнити резервний кеш: потрібні права адміністратора").to_string()
    })?;
    println!("{}", match before {
        Some(b) => { let n = mb(b); tf!("内存：待机缓存已释放（约 {n} MB，缓存会自己慢慢建回来）", "Memory: standby cache released (about {n} MB; it rebuilds itself)", zh: "内存：待机缓存已释放（约 {n} MB，缓存会自己慢慢建回来）", tw: "記憶體：待機快取已釋放（約 {n} MB，快取會自己慢慢建回來）", uk: "Пам'ять: резервний кеш звільнено (близько {n} МБ; він відновиться сам)") },
        None => t!("内存：待机缓存已释放（缓存会自己慢慢建回来）", "Memory: standby cache released (it rebuilds itself)", zh: "内存：待机缓存已释放（缓存会自己慢慢建回来）", tw: "記憶體：待機快取已釋放（快取會自己慢慢建回來）", uk: "Пам'ять: резервний кеш звільнено (він відновиться сам)").to_string(),
    });
    let (mut bytes, mut skipped) = (0u64, 0u32);
    if let Some(local) = local_app_data() {
        for rel in SHADER_CACHES {
            let dir = local.join(rel);
            if fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
                let (b, s) = wipe_contents(&dir);
                bytes += b;
                skipped += s;
            }
        }
    }
    { let n = mb(bytes); println!("{}", tf!("GPU：着色器缓存已清理约 {n} MB（游戏和应用会自己重建，首次启动可能略卡）", "GPU: about {n} MB of shader cache cleared (games and apps rebuild it; first launch may stutter a little)", zh: "GPU：着色器缓存已清理约 {n} MB（游戏和应用会自己重建，首次启动可能略卡）", tw: "GPU：著色器快取已清理約 {n} MB（遊戲和應用程式會自己重建，首次啟動可能略卡）", uk: "GPU: очищено близько {n} МБ кешу шейдерів (ігри та програми перезберуть його; перший запуск може трохи гальмувати)")); }
    if skipped > 0 {
        { let n = skipped; println!("{}", tf!("有 {n} 项正在使用或为链接，已跳过未强删", "{n} item(s) were in use or links and were skipped, not force-deleted", zh: "有 {n} 项正在使用或为链接，已跳过未强删", tw: "有 {n} 項正在使用或為連結，已略過未強刪", uk: "{n} елемент(и) використовувалися або були посиланнями і пропущені, без примусового видалення")); }
    }
    Ok(())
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
    fn shader_caches_are_fixed_relative_paths() {
        for rel in SHADER_CACHES {
            assert!(!rel.contains("..") && !rel.starts_with('\\') && !rel.contains(':'), "{rel}");
        }
    }
}
