//! Core Audio endpoint selection shared by Settings and the bar. The caller initializes COM.
#![allow(non_snake_case)] // the method names of the COM interface below
use std::ffi::c_void;
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::{
            DEVICE_STATE_ACTIVE, EDataFlow, IMMDevice, IMMDeviceEnumerator,
            MMDeviceEnumerator, eCapture, eCommunications, eConsole, eMultimedia, eRender,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ},
    },
    core::{GUID, HRESULT, PCWSTR},
};

fn enumerator() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
}

pub fn default_device(mic: bool) -> Option<IMMDevice> {
    unsafe { enumerator()?.GetDefaultAudioEndpoint(if mic { eCapture } else { eRender }, eConsole).ok() }
}

pub struct Dev {
    pub id: String,
    pub name: String,
    pub default: bool,
}

pub fn dev_id(d: &IMMDevice) -> Option<String> {
    unsafe {
        let p = d.GetId().ok()?;
        let id = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        id
    }
}

pub fn dev_name(d: &IMMDevice) -> String {
    unsafe {
        let name = d.OpenPropertyStore(STGM_READ).ok().and_then(|s| s.GetValue(&PKEY_Device_FriendlyName).ok()).map(|v| v.to_string()).filter(|s| !s.is_empty());
        name.unwrap_or_else(|| dev_id(d).unwrap_or_default())
    }
}

/// The active playback (or recording) devices; the one Windows uses by default is flagged.
pub fn devices(mic: bool) -> Vec<Dev> {
    let Some(e) = enumerator() else { return vec![] };
    let flow: EDataFlow = if mic { eCapture } else { eRender };
    let cur = unsafe { e.GetDefaultAudioEndpoint(flow, eConsole).ok() }.and_then(|d| dev_id(&d));
    let Ok(col) = (unsafe { e.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }) else { return vec![] };
    (0..unsafe { col.GetCount() }.unwrap_or(0)).filter_map(|i| unsafe { col.Item(i).ok() }).filter_map(|d| dev_id(&d).map(|id| Dev { default: Some(&id) == cur.as_ref(), name: dev_name(&d), id })).collect()
}

/// The default device's name ("—" without one).
pub fn default_name(mic: bool) -> String {
    default_device(mic).map_or("—".into(), |d| dev_name(&d))
}

// The system's own switch of the default device. It has no documented API: this is the COM class Windows' sound panel and every
// third-party switcher use (PolicyConfigClient); only the one method SetDefaultEndpoint is called, the rest are placeholders
// that keep the vtable in place.
#[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows::core::IUnknown {
    fn GetMixFormat(&self, dev: PCWSTR, fmt: *mut *mut c_void) -> HRESULT;
    fn GetDeviceFormat(&self, dev: PCWSTR, default: i32, fmt: *mut *mut c_void) -> HRESULT;
    fn ResetDeviceFormat(&self, dev: PCWSTR) -> HRESULT;
    fn SetDeviceFormat(&self, dev: PCWSTR, a: *mut c_void, b: *mut c_void) -> HRESULT;
    fn GetProcessingPeriod(&self, dev: PCWSTR, default: i32, a: *mut i64, b: *mut i64) -> HRESULT;
    fn SetProcessingPeriod(&self, dev: PCWSTR, a: *mut i64) -> HRESULT;
    fn GetShareMode(&self, dev: PCWSTR, m: *mut c_void) -> HRESULT;
    fn SetShareMode(&self, dev: PCWSTR, m: *mut c_void) -> HRESULT;
    fn GetPropertyValue(&self, dev: PCWSTR, fx: i32, key: *const c_void, v: *mut c_void) -> HRESULT;
    fn SetPropertyValue(&self, dev: PCWSTR, fx: i32, key: *const c_void, v: *mut c_void) -> HRESULT;
    fn SetDefaultEndpoint(&self, dev: PCWSTR, role: i32) -> HRESULT;
    fn SetEndpointVisibility(&self, dev: PCWSTR, visible: i32) -> HRESULT;
}

const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Makes `id` (from `devices`) the default for every role (apps, media, calls).
pub fn set_default(id: &str) -> bool {
    unsafe {
        let Ok(pc) = CoCreateInstance::<_, IPolicyConfig>(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) else { return false };
        let w: Vec<u16> = id.encode_utf16().chain([0]).collect();
        [eConsole, eMultimedia, eCommunications].iter().all(|r| pc.SetDefaultEndpoint(PCWSTR(w.as_ptr()), r.0).is_ok())
    }
}

/// One app's playback session on the default output: its process, volume 0..1 and mute.
pub struct AppVol {
    pub pid: u32,
    pub volume: f32,
    pub muted: bool,
}

fn sessions() -> Vec<(u32, windows::Win32::Media::Audio::ISimpleAudioVolume)> {
    use windows::Win32::Media::Audio::{IAudioSessionControl2, IAudioSessionManager2, ISimpleAudioVolume};
    use windows::core::Interface;
    let Some(dev) = default_device(false) else { return vec![] };
    let Ok(mgr) = (unsafe { dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }) else { return vec![] };
    let Ok(en) = (unsafe { mgr.GetSessionEnumerator() }) else { return vec![] };
    let n = unsafe { en.GetCount() }.unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..n {
        let Ok(s) = (unsafe { en.GetSession(i) }) else { continue };
        let Ok(c2) = s.cast::<IAudioSessionControl2>() else { continue };
        let pid = unsafe { c2.GetProcessId() }.unwrap_or(0);
        if pid == 0 || pid == std::process::id() {
            continue; // the system sounds session and our own
        }
        if let Ok(v) = s.cast::<ISimpleAudioVolume>() {
            out.push((pid, v));
        }
    }
    out
}

/// Every app playing (or ready to play) on the default output, one row per process.
pub fn app_volumes() -> Vec<AppVol> {
    let mut out: Vec<AppVol> = Vec::new();
    for (pid, v) in sessions() {
        if out.iter().any(|a: &AppVol| a.pid == pid) {
            continue;
        }
        out.push(AppVol {
            pid,
            volume: unsafe { v.GetMasterVolume() }.unwrap_or(1.0).clamp(0.0, 1.0),
            muted: unsafe { v.GetMute() }.map(|b| b.as_bool()).unwrap_or(false),
        });
    }
    out
}

/// Sets one app's volume (0..1) on the default output; false when it has no session there.
pub fn set_app_volume(pid: u32, volume: f32) -> bool {
    let mut any = false;
    for (p, v) in sessions() {
        if p == pid {
            any |= unsafe { v.SetMasterVolume(volume.clamp(0.0, 1.0), std::ptr::null()) }.is_ok();
        }
    }
    any
}
