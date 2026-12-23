//! System, radio, media session and status calls. Each function changes or reads the real PC.
//! No function takes text into a shell command line.
use crate::{Result, fail};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR, PCWSTR, w};

/// Run a fixed program with fixed arguments, without a window.
fn run(program: &str, args: &[&str]) -> Result<String> {
    use std::os::windows::process::CommandExt;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let out = std::process::Command::new(format!("{root}\\System32\\{program}"))
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| fail(&e.to_string()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(fail("Windows refused the request."))
    }
}

/// Set the brightness of the built-in screen, or change it by `delta`. Returns the new level.
/// External monitors have no WMI brightness, so they give an error.
pub fn brightness(level: i32, relative: bool) -> Result<u8> {
    // only numbers enter the script
    let target = if relative {
        format!("$c+({level})")
    } else {
        level.to_string()
    };
    let script = format!(
        "$c=(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness|Select-Object -First 1).CurrentBrightness; \
         $n=[Math]::Max(0,[Math]::Min(100,{target})); \
         Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods|Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=1;Brightness=[byte]$n}}|Out-Null; \
         $n"
    );
    crate::ps::run(&script)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .ok_or_else(|| fail("This screen does not let Windows set its brightness."))
}

/// Turn Wi-Fi or Bluetooth on or off, and confirm the new state.
pub fn set_radio(bluetooth: bool, on: bool) -> Result<()> {
    let kind = if bluetooth {
        RadioKind::Bluetooth
    } else {
        RadioKind::WiFi
    };
    if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
        return Err(fail("Windows does not allow access to the radios."));
    }
    let want = if on { RadioState::On } else { RadioState::Off };
    let mut found = false;
    for radio in Radio::GetRadiosAsync()?.join()? {
        if radio.Kind()? != kind {
            continue;
        }
        found = true;
        if radio.SetStateAsync(want)?.join()? != RadioAccessStatus::Allowed
            || radio.State()? != want
        {
            return Err(fail("Windows did not change the radio state."));
        }
    }
    if found {
        Ok(())
    } else {
        Err(fail("This PC has no such radio."))
    }
}

pub fn empty_recycle_bin() -> Result<()> {
    use windows::Win32::UI::Shell::{
        SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW, SHQUERYRBINFO,
        SHQueryRecycleBinW,
    };
    let mut info = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: info is a valid out struct with cbSize set. An empty bin makes the empty call fail.
    unsafe {
        if SHQueryRecycleBinW(PCWSTR::null(), &mut info).is_ok() && info.i64NumItems == 0 {
            return Ok(());
        }
        SHEmptyRecycleBinW(
            None,
            PCWSTR::null(),
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        )
    }
}

pub fn shut_down() -> Result<()> {
    run("shutdown.exe", &["/s", "/t", "0"]).map(drop)
}

pub fn restart() -> Result<()> {
    run("shutdown.exe", &["/r", "/t", "0"]).map(drop)
}

pub fn sign_out() -> Result<()> {
    run("shutdown.exe", &["/l"]).map(drop)
}

pub fn sleep() -> Result<()> {
    use windows::Win32::System::Power::SetSuspendState;
    // SAFETY: no pointers.
    if unsafe { SetSuspendState(0, 0, 0) } != 0 {
        Ok(())
    } else {
        Err(fail("Windows did not start sleep."))
    }
}

/// 0 = best power efficiency, 1 = balanced, 2 = best performance.
pub fn power_mode(mode: u8) -> Result<()> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let guid = windows::core::GUID::from_u128(match mode {
        0 => 0x961cc777_2547_4f9d_8174_7d86181b8a7a,
        2 => 0xded574b5_45a0_4f42_8737_46345c09c238,
        _ => 0,
    });
    // The overlay call is in powrprof.dll but not in the SDK headers.
    type SetOverlay = unsafe extern "system" fn(windows::core::GUID) -> u32;
    let missing = || fail("This Windows version has no power mode setting.");
    // SAFETY: the library stays loaded; the signature matches the export.
    unsafe {
        let lib = LoadLibraryW(w!("powrprof.dll"))?;
        let f = GetProcAddress(lib, PCSTR(c"PowerSetActiveOverlayScheme".as_ptr().cast()))
            .ok_or_else(missing)?;
        let f: SetOverlay = std::mem::transmute(f);
        if f(guid) == 0 {
            Ok(())
        } else {
            Err(fail("Windows did not change the power mode."))
        }
    }
}

pub fn battery() -> Result<String> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: s is a valid out struct.
    unsafe { GetSystemPowerStatus(&mut s)? };
    Ok(battery_text(
        s.BatteryFlag,
        s.BatteryLifePercent,
        s.ACLineStatus,
    ))
}

fn battery_text(flag: u8, percent: u8, ac: u8) -> String {
    if flag & 128 != 0 || percent > 100 {
        return "This PC reports no battery.".into();
    }
    let power = if ac == 1 { "plugged in" } else { "on battery" };
    format!("Battery {percent}%, {power}.")
}

pub fn disk_space() -> Result<String> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: both out pointers are valid.
    unsafe {
        GetDiskFreeSpaceExW(
            &HSTRING::from(format!("{drive}\\")),
            Some(&mut free),
            Some(&mut total),
            None,
        )?;
    }
    let gb = |b: u64| b / (1 << 30);
    Ok(format!(
        "{drive} has {} GB free of {} GB.",
        gb(free),
        gb(total)
    ))
}

/// The local address of the default route. The connect call sends no packet.
pub fn ip_address() -> Result<String> {
    let ip = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("192.0.2.1:9")?;
            s.local_addr()
        })
        .map_err(|_| fail("This PC has no network connection."))?;
    Ok(format!("Local IP address: {}.", ip.ip()))
}

pub fn now(date: bool) -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: no arguments.
    let t = unsafe { GetLocalTime() };
    if !date {
        return format!("It is {:02}:{:02}.", t.wHour, t.wMinute);
    }
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    format!(
        "Today is {}, {} {} {}.",
        DAYS[usize::from(t.wDayOfWeek) % 7],
        t.wDay,
        MONTHS[usize::from(t.wMonth).saturating_sub(1) % 12],
        t.wYear
    )
}

/// The five programs that use the most memory, processes of one program added up.
pub fn top_memory() -> Result<String> {
    use windows::Win32::System::ProcessStatus::{
        EnumProcesses, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut ids = vec![0u32; 4096];
    let mut bytes = 0u32;
    // SAFETY: the buffer size is passed in bytes.
    unsafe { EnumProcesses(ids.as_mut_ptr(), (ids.len() * 4) as u32, &mut bytes)? };
    ids.truncate(bytes as usize / 4);
    let mut used = std::collections::HashMap::<String, usize>::new();
    for pid in ids {
        let mut m = PROCESS_MEMORY_COUNTERS::default();
        // SAFETY: the handle is closed here; m has the size passed in.
        unsafe {
            let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                continue;
            };
            let ok =
                K32GetProcessMemoryInfo(p, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
            let _ = CloseHandle(p);
            if !ok.as_bool() {
                continue;
            }
        }
        let name = crate::apps::process_name(pid);
        if !name.is_empty() {
            *used.entry(name).or_default() += m.WorkingSetSize;
        }
    }
    let mut list: Vec<_> = used.into_iter().collect();
    list.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let top: Vec<String> = list
        .iter()
        .take(5)
        .map(|(name, n)| format!("{} {} MB", name.trim_end_matches(".exe"), n >> 20))
        .collect();
    Ok(format!("Top memory use: {}.", top.join(", ")))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Play,
    Pause,
    Next,
    Previous,
}

fn sessions() -> Result<Sessions> {
    Sessions::RequestAsync()?.join()
}

fn current() -> Result<Session> {
    sessions()?
        .GetCurrentSession()
        .map_err(|_| fail("No app is playing media."))
}

pub fn media(t: Transport) -> Result<()> {
    let s = current()?;
    let done = match t {
        Transport::Play => s.TryPlayAsync()?.join()?,
        Transport::Pause => s.TryPauseAsync()?.join()?,
        Transport::Next => s.TrySkipNextAsync()?.join()?,
        Transport::Previous => s.TrySkipPreviousAsync()?.join()?,
    };
    if done {
        Ok(())
    } else {
        Err(fail("The media app did not accept the request."))
    }
}

/// Pause every app that plays. Returns how many stopped.
pub fn stop_all_media() -> Result<usize> {
    let mut stopped = 0;
    for s in sessions()?.GetSessions()? {
        if s.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing && s.TryPauseAsync()?.join()? {
            stopped += 1;
        }
    }
    Ok(stopped)
}

pub fn now_playing() -> Result<String> {
    let p = current()?.TryGetMediaPropertiesAsync()?.join()?;
    let (title, artist) = (p.Title()?.to_string_lossy(), p.Artist()?.to_string_lossy());
    Ok(match (title.is_empty(), artist.is_empty()) {
        (true, _) => "The media app gives no title.".into(),
        (false, true) => format!("Playing: {title}."),
        (false, false) => format!("Playing: {title} by {artist}."),
    })
}

/// Jump forward or back in the current media.
pub fn seek(seconds: i32) -> Result<()> {
    let s = current()?;
    // positions are in 100 ns ticks
    let now = s.GetTimelineProperties()?.Position()?.duration;
    let to = (now + i64::from(seconds) * 10_000_000).max(0);
    if s.TryChangePlaybackPositionAsync(to)?.join()? {
        Ok(())
    } else {
        Err(fail("The media app does not support seek."))
    }
}

/// Open a search in the Spotify app. The text is percent encoded, so it stays one URI.
pub fn spotify_search(query: &str) -> Result<()> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    let mut uri = String::from("spotify:search:");
    for b in query.bytes() {
        if b.is_ascii_alphanumeric() {
            uri.push(b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    // SAFETY: the strings are valid for the call.
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(uri),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if r.0 as usize > 32 {
        Ok(())
    } else {
        Err(fail("Spotify is not installed."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_words() {
        assert_eq!(battery_text(1, 80, 1), "Battery 80%, plugged in.");
        assert_eq!(battery_text(0, 15, 0), "Battery 15%, on battery.");
        assert_eq!(battery_text(128, 255, 1), "This PC reports no battery.");
    }
}
