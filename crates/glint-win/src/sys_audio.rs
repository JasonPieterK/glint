//! Core Audio: master volume, microphone mute, volume per app and default device.
use crate::{Result, fail};
use std::ffi::c_void;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eCapture, eCommunications,
    eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
};
use windows::core::{GUID, HRESULT, IUnknown, Interface, PCWSTR};

fn devices() -> Result<IMMDeviceEnumerator> {
    // SAFETY: "already initialised" is fine; then a plain COM create.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }
}

fn endpoint(mic: bool) -> Result<IAudioEndpointVolume> {
    let flow = if mic { eCapture } else { eRender };
    // SAFETY: COM calls on interfaces held by value.
    unsafe {
        let device = devices()?
            .GetDefaultAudioEndpoint(flow, eConsole)
            .map_err(|_| fail("No audio device."))?;
        device.Activate(CLSCTX_ALL, None)
    }
}

pub fn set_volume(percent: u8) -> Result<()> {
    let v = endpoint(false)?;
    // SAFETY: the context pointer is null.
    unsafe {
        v.SetMasterVolumeLevelScalar(f32::from(percent.min(100)) / 100.0, std::ptr::null())?;
        v.SetMute(false, std::ptr::null())
    }
}

/// `None` only reads. Returns true when the default microphone is muted.
pub fn mic_mute(mute: Option<bool>) -> Result<bool> {
    let v = endpoint(true)?;
    // SAFETY: the context pointer is null.
    unsafe {
        if let Some(m) = mute {
            v.SetMute(m, std::ptr::null())?;
        }
        Ok(v.GetMute()?.as_bool())
    }
}

/// Set the volume or the mute state of every sound session of one program.
pub fn app_volume(app: &str, percent: Option<u8>, mute: Option<bool>) -> Result<()> {
    let want = app.to_lowercase().replace(' ', "");
    let mut found = false;
    // SAFETY: COM calls on interfaces held by value.
    unsafe {
        let all = devices()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for d in 0..all.GetCount()? {
            let manager: IAudioSessionManager2 = all.Item(d)?.Activate(CLSCTX_ALL, None)?;
            let list = manager.GetSessionEnumerator()?;
            for i in 0..list.GetCount()? {
                let control: IAudioSessionControl2 = list.GetSession(i)?.cast()?;
                let name = crate::apps::process_name(control.GetProcessId().unwrap_or(0));
                let name = name.to_lowercase();
                if !matches_app(&name, &want) {
                    continue;
                }
                let volume: ISimpleAudioVolume = control.cast()?;
                if let Some(p) = percent {
                    volume.SetMasterVolume(f32::from(p.min(100)) / 100.0, std::ptr::null())?;
                }
                if let Some(m) = mute {
                    volume.SetMute(m, std::ptr::null())?;
                }
                found = true;
            }
        }
    }
    if found {
        Ok(())
    } else {
        Err(fail(&format!("{app} is not playing sound.")))
    }
}

fn matches_app(exe: &str, want: &str) -> bool {
    let stem = exe.trim_end_matches(".exe");
    !stem.is_empty() && (stem == want || want == "edge" && stem == "msedge")
}

fn friendly_name(d: &IMMDevice) -> Result<String> {
    // SAFETY: the property value is read as text while it is alive.
    unsafe {
        let value = d
            .OpenPropertyStore(STGM_READ)?
            .GetValue(&PKEY_Device_FriendlyName)?;
        Ok(value.to_string())
    }
}

/// Make the one active device whose name holds `name` the default. Returns its full name.
pub fn set_default_device(mic: bool, name: &str) -> Result<String> {
    let flow = if mic { eCapture } else { eRender };
    let want = name.to_lowercase();
    let mut all = Vec::new();
    // SAFETY: COM calls on interfaces held by value.
    unsafe {
        let list = devices()?.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        for i in 0..list.GetCount()? {
            let d = list.Item(i)?;
            all.push((friendly_name(&d)?, d));
        }
    }
    let hits: Vec<_> = all
        .iter()
        .filter(|(n, _)| n.to_lowercase().contains(&want))
        .collect();
    let [(full, device)] = hits.as_slice() else {
        let names: Vec<&str> = all.iter().map(|(n, _)| n.as_str()).collect();
        return Err(fail(&format!(
            "Say one of these devices: {}.",
            names.join(", ")
        )));
    };
    // SAFETY: GetId gives a CoTaskMem string that is freed after use.
    unsafe {
        let id = device.GetId()?;
        let r = set_default(PCWSTR(id.0));
        CoTaskMemFree(Some(id.0 as *const c_void));
        r?;
    }
    Ok(full.clone())
}

/// IPolicyConfig is the interface the Sound control panel uses. Windows has no public call.
/// SetDefaultEndpoint is method 13 of its table.
unsafe fn set_default(id: PCWSTR) -> Result<()> {
    const CLASS: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    type SetDefault = unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT;
    // SAFETY: the pointer comes from a successful QueryInterface and is released below.
    unsafe {
        let object: IUnknown = CoCreateInstance(&CLASS, None, CLSCTX_ALL)?;
        let mut raw = std::ptr::null_mut();
        object.query(&IID, &mut raw).ok()?;
        let policy = IUnknown::from_raw(raw);
        let table = *(raw as *const *const *const c_void);
        let call: SetDefault = std::mem::transmute(*table.add(13));
        for role in [eConsole, eMultimedia, eCommunications] {
            call(policy.as_raw(), id, role.0).ok()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_names() {
        assert!(matches_app("spotify.exe", "spotify"));
        assert!(matches_app("msedge.exe", "edge"));
        assert!(!matches_app("spotify.exe", "spot"));
        assert!(!matches_app("", ""));
    }
}
