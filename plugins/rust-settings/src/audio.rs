//! Sound (Core Audio): volume and mute of the default playback device or microphone, the list of devices with choosing the
//! default one, and the volume of every app that plays sound. Every call asks for the default device again, so a device change
//! in Windows is followed. All calls come from the UI thread, which initializes COM in `init`.
use std::{cell::RefCell, ptr::null, rc::Rc};

pub mod app_out;
pub use winrust_common::audio::{Dev, default_name, devices, set_default};
use winrust_common::audio::{default_device, dev_id};
use windows::{
    Win32::{
        Media::Audio::{DEVICE_STATE_ACTIVE, Endpoints::IAudioEndpointVolume, IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eRender},
        System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx},
    },
    core::Interface,
};

pub fn init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

/// What a volume slider controls.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Src {
    Out,
    Mic,
    /// One app's sessions (pid 0: system sounds, on the default playback device).
    App(u32),
}

fn endpoint(mic: bool) -> Option<IAudioEndpointVolume> {
    unsafe { default_device(mic)?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok() }
}

// ---- apps ----

fn sessions(d: Option<IMMDevice>) -> Vec<IAudioSessionControl2> {
    unsafe {
        let Some(m) = d.and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok()) else { return vec![] };
        let Ok(list) = m.GetSessionEnumerator() else { return vec![] };
        (0..list.GetCount().unwrap_or(0)).filter_map(|i| list.GetSession(i).ok()).filter_map(|s| s.cast::<IAudioSessionControl2>().ok()).collect()
    }
}

thread_local! {
    static SESSIONS: RefCell<Option<Rc<Vec<IAudioSessionControl2>>>> = const { RefCell::new(None) };
    static OUTPUTS: RefCell<Option<Rc<Vec<Dev>>>> = const { RefCell::new(None) };
}

/// Sessions and devices are read once and shared by all the rows of a pass; this drops them, as something may have changed.
pub fn forget() {
    drop((SESSIONS.take(), OUTPUTS.take()));
}

/// The playback devices, see `forget`.
pub fn outputs() -> Rc<Vec<Dev>> {
    if let Some(v) = OUTPUTS.with_borrow(Clone::clone) {
        return v;
    }
    let v = Rc::new(devices(false)); // outside the borrow: COM can run the window procedure
    OUTPUTS.set(Some(v.clone()));
    v
}

fn all_sessions() -> Rc<Vec<IAudioSessionControl2>> {
    if let Some(v) = SESSIONS.with_borrow(Clone::clone) {
        return v;
    }
    let v = Rc::new(read_sessions());
    SESSIONS.set(Some(v.clone()));
    v
}

/// The sessions of the default playback device, then those of the others: an app can have a device of its own.
fn read_sessions() -> Vec<IAudioSessionControl2> {
    let default = default_device(false);
    let used = default.as_ref().and_then(dev_id);
    let mut v = sessions(default);
    unsafe {
        let Ok(all) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).and_then(|e| e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)) else { return v };
        for d in (0..all.GetCount().unwrap_or(0)).filter_map(|i| all.Item(i).ok()).filter(|d| dev_id(d) != used) {
            v.extend(sessions(Some(d)));
        }
    }
    v
}

/// "chrome.exe" -> "chrome": the name of a process from its image path.
fn proc_name(pid: u32) -> Option<String> {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 520];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) != 0;
        CloseHandle(h);
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        ok.then(|| path.rsplit('\\').next().unwrap_or(&path).trim_end_matches(".exe").to_string())
    }
}

/// The apps with an audio session: (pid, name), one entry per process, by name.
pub fn apps() -> Vec<(u32, String)> {
    let mut out: Vec<(u32, String)> = vec![];
    for s in all_sessions().iter() {
        let pid = unsafe { s.GetProcessId() }.unwrap_or(0);
        let system = unsafe { s.IsSystemSoundsSession() }.0 == 0; // S_OK: it is the system sounds session
        let pid = if system { 0 } else { pid };
        if out.iter().any(|o| o.0 == pid) {
            continue;
        }
        let name = if pid == 0 { t!("Системные звуки", "System sounds", ja: "システム サウンド", pt: "Sons do sistema", zh: "系统声音", es: "Sonidos del sistema", de: "Systemklänge", fr: "Sons système", tr: "Sistem sesleri", tw: "系統音效", uk: "Системні звуки").to_string() } else { proc_name(pid).unwrap_or_else(|| format!("PID {pid}")) };
        out.push((pid, name));
    }
    out.sort_by_key(|a| a.1.to_lowercase());
    out
}

fn app_volumes(pid: u32) -> Vec<ISimpleAudioVolume> {
    let v = if pid == 0 { Rc::new(sessions(default_device(false))) } else { all_sessions() };
    v.iter()
        .filter(|s| {
            let sys = unsafe { s.IsSystemSoundsSession() }.0 == 0;
            if pid == 0 { sys } else { !sys && unsafe { s.GetProcessId() }.ok() == Some(pid) }
        })
        .filter_map(|s| s.cast::<ISimpleAudioVolume>().ok())
        .collect()
}

// ---- volume and mute ----

/// 0.0..=1.0; None when there is no such device (or app).
pub fn volume(src: Src) -> Option<f32> {
    unsafe {
        match src {
            Src::Out | Src::Mic => endpoint(src == Src::Mic)?.GetMasterVolumeLevelScalar().ok(),
            Src::App(pid) => app_volumes(pid).first()?.GetMasterVolume().ok(),
        }
    }
}

/// A written level counts only when the read-back lands within a step of it (drivers quantise).
pub(crate) fn level_landed(want: f32, got: Option<f32>) -> bool {
    got.is_some_and(|g| (g - want).abs() <= 0.02)
}

/// Sets the level and reads it back; false when there is no such device/app, the write was
/// refused, or the level did not move as asked (a silent slider is a fake success).
/// For an app every session is written and read back on its own: one
/// session landing is not the app landing. When some sessions refuse,
/// the ones that moved go back to their old level and the failure note
/// names how many of how many refused (and whether the rollback held).
pub fn set_volume(src: Src, v: f32) -> bool {
    let v = v.clamp(0.0, 1.0);
    match src {
        Src::Out | Src::Mic => {
            endpoint(src == Src::Mic).is_some_and(|e| unsafe { e.SetMasterVolumeLevelScalar(v, null()) }.is_ok())
                && level_landed(v, volume(src))
        }
        Src::App(pid) => set_app_volume(pid, v),
    }
}

fn set_app_volume(pid: u32, v: f32) -> bool {
    let all = app_volumes(pid);
    if all.is_empty() {
        return false;
    }
    // old level per session first: a partial failure rolls back to these
    let old: Vec<Option<f32>> = all.iter().map(|a| unsafe { a.GetMasterVolume() }.ok()).collect();
    let landed: Vec<bool> = all.iter().map(|a| {
        unsafe { a.SetMasterVolume(v, null()) }.is_ok()
            && level_landed(v, unsafe { a.GetMasterVolume() }.ok())
    }).collect();
    if landed.iter().all(|&x| x) {
        return true;
    }
    let refused = landed.iter().filter(|&&x| !x).count();
    let mut rolled = true;
    for (a, (was, &moved)) in all.iter().zip(old.iter().zip(&landed)) {
        if moved {
            rolled &= was.is_some_and(|was| {
                unsafe { a.SetMasterVolume(was, null()) }.is_ok()
                    && level_landed(was, unsafe { a.GetMasterVolume() }.ok())
            });
        }
    }
    crate::note(if rolled {
        tf!("Громкость изменилась не полностью: {} из {} сеансов отказали, изменившиеся возвращены к прежнему уровню", "The volume did not fully change: {} of {} sessions refused it, the ones that moved are back at their old level", zh: "音量没全改成：{} 个会话里 {} 个拒绝了，已改的已恢复原音量", tw: "音量沒全改成：{} 個工作階段裡 {} 個拒絕了，已改的已恢復原音量", uk: "Гучність змінилася не повністю: {} із {} сеансів відмовили, ті, що змінилися, повернуто до попереднього рівня", refused, all.len())
    } else {
        tf!("Громкость изменилась не полностью: {} из {} сеансов отказали, и вернуть прежний уровень тоже удалось не полностью, проверьте вручную", "The volume did not fully change: {} of {} sessions refused it, and restoring the old level did not fully work either, check it by hand", zh: "音量没全改成：{} 个会话里 {} 个拒绝了，恢复原音量也没全成功，请手动检查", tw: "音量沒全改成：{} 個工作階段裡 {} 個拒絕了，恢復原音量也沒全成功，請手動檢查", uk: "Гучність змінилася не повністю: {} із {} сеансів відмовили, і повернути попередній рівень теж вдалося не повністю, перевірте вручну", refused, all.len())
    });
    false
}

pub fn muted(mic: bool) -> Option<bool> {
    unsafe { Some(endpoint(mic)?.GetMute().ok()?.as_bool()) }
}

/// Sets mute and reads it back; false when refused or unchanged.
pub fn set_mute(mic: bool, m: bool) -> bool {
    endpoint(mic).is_some_and(|e| unsafe { e.SetMute(m, null()) }.is_ok()) && muted(mic) == Some(m)
}

#[cfg(test)]
mod tests {
    use super::level_landed;

    #[test]
    fn a_volume_write_counts_only_when_the_read_back_lands() {
        assert!(level_landed(0.5, Some(0.5)));
        assert!(level_landed(0.5, Some(0.51))); // a driver's own step
        assert!(!level_landed(0.5, Some(0.9))); // refused: the old level stayed
        assert!(!level_landed(0.5, None)); // no device to read back
    }
}
