//! Privacy & Hardware Sensor Monitor (Camera & Microphone In-Use Detection + Quick Mic Mute)
//! Uses live WASAPI audio capture session state as the primary microphone authority
//! and validates Windows CapabilityAccessManager ConsentStore keys against boot time
//! and live running processes to eliminate stale pre-reboot registry false positives.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, S_OK, WPARAM};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, Endpoints::IAudioEndpointVolume,
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
    eCapture, eCommunications,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
};
use windows::core::{Interface, PCWSTR, PWSTR, w};

#[link(name = "psapi")]
unsafe extern "system" {
    fn EnumProcesses(lpidProcess: *mut u32, cb: u32, lpcbNeeded: *mut u32) -> i32;
}

pub const WM_APP_PRIVACY_CHANGED: u32 = crate::platform::messages::WM_APP_PRIVACY_CHANGED;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrivacyStatus {
    pub camera_active: bool,
    pub camera_app: String,
    pub camera_exe: String,
    pub mic_active: bool,
    pub mic_app: String,
    pub mic_exe: String,
    pub mic_muted: bool,
}

impl PrivacyStatus {
    pub fn query() -> Self {
        let (cam_active, cam_app, cam_exe) = check_capability_hardened(w!(
            "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\webcam"
        ));

        let (mic_active, mic_app, mic_exe) = match query_active_wasapi_mic_capture() {
            Some(res) => res,
            None => check_capability_hardened(w!(
                "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone"
            )),
        };

        let mic_muted = if mic_active {
            query_default_mic_muted().unwrap_or(false)
        } else {
            false
        };

        Self {
            camera_active: cam_active,
            camera_app: cam_app,
            camera_exe: cam_exe,
            mic_active,
            mic_app,
            mic_exe,
            mic_muted,
        }
    }
}

fn current_filetime_100ns() -> u64 {
    const EPOCH_DIFF_100NS: u64 = 116_444_736_000_000_000;
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    EPOCH_DIFF_100NS + d.as_secs() * 10_000_000 + (d.subsec_nanos() as u64 / 100)
}

fn system_boot_filetime_100ns() -> u64 {
    let uptime_100ns = unsafe { GetTickCount64() }.saturating_mul(10_000);
    current_filetime_100ns().saturating_sub(uptime_100ns)
}

/// Validates that a CapabilityAccessManager subkey represents a currently active session
/// started after the current OS boot (with 60s clock-skew tolerance), rejecting crashed/pre-reboot entries.
pub(crate) fn is_consent_entry_active(start_time: u64, stop_time: u64, boot_ft: u64) -> bool {
    if stop_time != 0 || start_time == 0 {
        return false;
    }
    const TOLERANCE_100NS: u64 = 60 * 10_000_000;
    start_time >= boot_ft.saturating_sub(TOLERANCE_100NS)
}

fn query_process_image_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let res = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        if res.is_ok() && len > 0 {
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        }
    }
}

#[inline]
fn exe_basename_lower(path_or_name: &str) -> String {
    let base = path_or_name
        .rsplit(['\\', '/', '#'])
        .next()
        .unwrap_or(path_or_name);
    base.to_ascii_lowercase()
}

fn collect_running_process_paths_lower() -> Vec<String> {
    let mut pids = [0u32; 2048];
    let mut bytes_returned = 0u32;
    let ok = unsafe {
        EnumProcesses(
            pids.as_mut_ptr(),
            std::mem::size_of_val(&pids) as u32,
            &mut bytes_returned,
        )
    };
    if ok == 0 || bytes_returned == 0 {
        return Vec::new();
    }
    let count = (bytes_returned as usize / std::mem::size_of::<u32>()).min(pids.len());
    let mut paths = Vec::with_capacity(count.min(256));
    for &pid in &pids[..count] {
        if let Some(p) = query_process_image_path(pid) {
            paths.push(p.to_ascii_lowercase());
        }
    }
    paths
}

fn packaged_known_exes(pkg_prefix_lower: &str) -> &'static [&'static str] {
    if pkg_prefix_lower.contains("windowscamera") {
        &["windowscamera.exe"]
    } else if pkg_prefix_lower.contains("whatsapp") {
        &["whatsapp.exe", "whatsapp.root.exe"]
    } else if pkg_prefix_lower.contains("discord") {
        &["discord.exe"]
    } else if pkg_prefix_lower.contains("instagram") {
        &["instagram.exe"]
    } else if pkg_prefix_lower.contains("teams") {
        &["ms-teams.exe", "teams.exe"]
    } else if pkg_prefix_lower.contains("skype") {
        &["skype.exe", "skypeapp.exe"]
    } else if pkg_prefix_lower.contains("telegram") {
        &["telegram.exe"]
    } else {
        &[]
    }
}

pub(crate) fn consent_subkey_matches_running_processes(
    subkey_name: &str,
    is_nonpackaged: bool,
    running_paths_lower: &[String],
) -> bool {
    if running_paths_lower.is_empty() {
        return false;
    }
    if is_nonpackaged {
        let normalized = subkey_name.replace('#', "\\").to_ascii_lowercase();
        let exe_base = exe_basename_lower(&normalized);
        if exe_base.is_empty() {
            return false;
        }
        let suffix = format!("\\{}", exe_base);
        return running_paths_lower
            .iter()
            .any(|p| p == &normalized || p.ends_with(&suffix));
    }

    let pkg_prefix = subkey_name
        .split('_')
        .next()
        .unwrap_or(subkey_name)
        .to_ascii_lowercase();
    if pkg_prefix.is_empty() {
        return false;
    }
    let pkg_folder_needle = format!("\\{}", pkg_prefix);
    let known_exes = packaged_known_exes(&pkg_prefix);
    running_paths_lower.iter().any(|p| {
        p.contains(&pkg_folder_needle)
            || known_exes
                .iter()
                .any(|exe| p.ends_with(&format!("\\{}", exe)) || p == exe)
    })
}

fn format_exe_basename(exe_lower: &str) -> String {
    let name_without_ext = exe_lower.strip_suffix(".exe").unwrap_or(exe_lower);
    match name_without_ext {
        "chrome" => "Google Chrome".to_string(),
        "brave" => "Brave".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "firefox" => "Firefox".to_string(),
        "opera" => "Opera".to_string(),
        "vivaldi" => "Vivaldi".to_string(),
        "arc" => "Arc".to_string(),
        "discord" => "Discord".to_string(),
        "zoom" => "Zoom".to_string(),
        "obs64" | "obs" => "OBS Studio".to_string(),
        "powerpnt" => "PowerPoint".to_string(),
        "whatsapp" | "whatsapp.root" => "WhatsApp".to_string(),
        "ms-teams" | "teams" => "Teams".to_string(),
        "telegram" => "Telegram".to_string(),
        "windowscamera" => "Camera".to_string(),
        "skype" | "skypeapp" => "Skype".to_string(),
        "slack" => "Slack".to_string(),
        "instagram" => "Instagram".to_string(),
        _ => {
            let mut c = name_without_ext.chars();
            match c.next() {
                None => String::new(),
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            }
        }
    }
}

fn format_app_name_and_exe(raw: &str) -> (String, String) {
    if raw.contains('#') {
        let exe_lower = exe_basename_lower(raw);
        let disp = format_exe_basename(&exe_lower);
        return (disp, exe_lower);
    }

    if raw.contains("WindowsCamera") {
        return ("Camera".to_string(), "windowscamera.exe".to_string());
    }
    if raw.contains("WhatsApp") {
        return ("WhatsApp".to_string(), "whatsapp.exe".to_string());
    }
    if raw.contains("Discord") {
        return ("Discord".to_string(), "discord.exe".to_string());
    }
    if raw.contains("Instagram") {
        return ("Instagram".to_string(), "instagram.exe".to_string());
    }
    if raw.contains("Teams") {
        return ("Teams".to_string(), "ms-teams.exe".to_string());
    }

    let short = raw.split('_').next().unwrap_or(raw).to_string();
    (short, String::new())
}

/// Primary microphone activity check via live WASAPI capture sessions (`eCapture`, `DEVICE_STATE_ACTIVE`).
/// Returns `Some((false, ...))` cleanly when no capture stream is open, completely ignoring stale
/// pre-reboot `CapabilityAccessManager` registry leftovers.
fn query_active_wasapi_mic_capture() -> Option<(bool, String, String)> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let collection = enumerator
            .EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)
            .ok()?;
        let dev_count = collection.GetCount().ok()?;
        let self_pid = GetCurrentProcessId();

        let mut candidates: Vec<(String, String)> = Vec::new();
        let mut saw_unknown_pid_active = false;

        for d_idx in 0..dev_count {
            let Ok(device) = collection.Item(d_idx) else {
                continue;
            };
            let Ok(session_mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(sessions) = session_mgr.GetSessionEnumerator() else {
                continue;
            };
            let Ok(sess_count) = sessions.GetCount() else {
                continue;
            };

            for s_idx in 0..sess_count {
                let Ok(ctrl) = sessions.GetSession(s_idx) else {
                    continue;
                };
                if ctrl.GetState() != Ok(AudioSessionStateActive) {
                    continue;
                }
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                if ctrl2.IsSystemSoundsSession() == S_OK {
                    continue;
                }
                let Ok(pid) = ctrl2.GetProcessId() else {
                    continue;
                };
                if pid == 0 || pid == self_pid {
                    continue;
                }

                if let Some(img_path) = query_process_image_path(pid) {
                    let exe_lower = exe_basename_lower(&img_path);
                    let app_name = format_exe_basename(&exe_lower);
                    candidates.push((app_name, exe_lower));
                } else {
                    saw_unknown_pid_active = true;
                }
            }
        }

        if !candidates.is_empty() {
            // Prefer communication apps or browsers over generic background audio utilities
            if let Some((name, exe)) = candidates
                .iter()
                .find(|(n, _)| is_call_app(n) || is_browser_app(n))
            {
                return Some((true, name.clone(), exe.clone()));
            }
            let (name, exe) = candidates.into_iter().next().unwrap();
            return Some((true, name, exe));
        }

        if saw_unknown_pid_active {
            // Live capture confirmed on an elevated/protected PID; cross-reference hardened registry for friendly name
            let (reg_active, reg_name, reg_exe) = check_capability_hardened(w!(
                "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone"
            ));
            if reg_active && !reg_name.is_empty() {
                return Some((true, reg_name, reg_exe));
            }
            return Some((true, "Microphone".to_string(), String::new()));
        }

        Some((false, String::new(), String::new()))
    }
}

struct ConsentCandidate {
    subkey_name: String,
    is_nonpackaged: bool,
    start_time: u64,
}

fn check_capability_hardened(sub_key: PCWSTR) -> (bool, String, String) {
    unsafe {
        let mut h_root = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub_key, 0, KEY_READ, &mut h_root).is_err() {
            return (false, String::new(), String::new());
        }

        let boot_ft = system_boot_filetime_100ns();
        let mut candidates: Vec<ConsentCandidate> = Vec::new();

        collect_active_candidates(h_root, false, boot_ft, &mut candidates);

        let mut h_nonpackaged = HKEY::default();
        if RegOpenKeyExW(h_root, w!("NonPackaged"), 0, KEY_READ, &mut h_nonpackaged).is_ok() {
            collect_active_candidates(h_nonpackaged, true, boot_ft, &mut candidates);
            let _ = RegCloseKey(h_nonpackaged);
        }

        let _ = RegCloseKey(h_root);

        if candidates.is_empty() {
            return (false, String::new(), String::new());
        }

        // Sort newest-started first so the latest legitimate owner always wins
        candidates.sort_by_key(|a| std::cmp::Reverse(a.start_time));
        let running_paths = collect_running_process_paths_lower();

        for cand in candidates {
            if consent_subkey_matches_running_processes(
                &cand.subkey_name,
                cand.is_nonpackaged,
                &running_paths,
            ) {
                let (app_name, exe_lower) = format_app_name_and_exe(&cand.subkey_name);
                return (true, app_name, exe_lower);
            }
        }

        (false, String::new(), String::new())
    }
}

unsafe fn reg_query_u64(h_key: HKEY, val_name: PCWSTR) -> Option<u64> {
    let mut val: u64 = 0;
    let mut data_len = std::mem::size_of::<u64>() as u32;
    let mut val_type = REG_VALUE_TYPE::default();
    let res = unsafe {
        RegQueryValueExW(
            h_key,
            val_name,
            None,
            Some(&mut val_type),
            Some(&mut val as *mut u64 as *mut u8),
            Some(&mut data_len),
        )
    };
    if res.is_ok() && data_len == std::mem::size_of::<u64>() as u32 {
        Some(val)
    } else {
        None
    }
}

unsafe fn collect_active_candidates(
    h_parent: HKEY,
    is_nonpackaged: bool,
    boot_ft: u64,
    out: &mut Vec<ConsentCandidate>,
) {
    let mut index = 0u32;
    let mut name_buf = [0u16; 512];

    loop {
        let mut name_len = name_buf.len() as u32;
        let enum_res = unsafe {
            RegEnumKeyExW(
                h_parent,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if enum_res.is_err() {
            break;
        }

        let subkey_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if subkey_name == "NonPackaged" {
            index += 1;
            continue;
        }

        let mut h_app = HKEY::default();
        let sub_pcwstr = windows::core::HSTRING::from(&subkey_name);
        let open_res = unsafe {
            RegOpenKeyExW(
                h_parent,
                PCWSTR(sub_pcwstr.as_ptr()),
                0,
                KEY_READ,
                &mut h_app,
            )
        };
        if open_res.is_ok() {
            let stop_time = unsafe { reg_query_u64(h_app, w!("LastUsedTimeStop")) };
            let start_time = unsafe { reg_query_u64(h_app, w!("LastUsedTimeStart")) }.unwrap_or(0);
            unsafe {
                let _ = RegCloseKey(h_app);
            }
            if let Some(stop) = stop_time {
                if is_consent_entry_active(start_time, stop, boot_ft) {
                    out.push(ConsentCandidate {
                        subkey_name,
                        is_nonpackaged,
                        start_time,
                    });
                }
            }
        }

        index += 1;
    }
}

pub fn is_call_app(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    lower.contains("instagram")
        || lower == "ig"
        || lower.contains("whatsapp")
        || lower.contains("discord")
        || lower.contains("zoom")
        || lower.contains("teams")
        || lower.contains("skype")
        || lower.contains("slack")
        || lower.contains("telegram")
        || lower.contains("google meet")
        || lower.contains("webex")
        || lower.contains("wechat")
        || lower == "line"
        || lower == "line desktop"
        || lower == "call"
        || lower == "web call"
        || lower == "voice call"
        || lower == "video call"
        || lower == "panggilan"
}

pub fn is_browser_app(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("brave")
        || lower.contains("chrome")
        || lower.contains("edge")
        || lower.contains("firefox")
        || lower.contains("opera")
        || lower.contains("vivaldi")
        || lower.contains("arc")
}

pub(crate) fn classify_browser_call_title(title: &str) -> Option<&'static str> {
    let lower = title.to_lowercase();
    if lower.contains("instagram") {
        Some("Instagram")
    } else if lower.contains("whatsapp") {
        Some("WhatsApp")
    } else if lower.contains("discord") {
        Some("Discord")
    } else if lower.contains("meet.google")
        || lower.contains("google meet")
        || lower.contains("meet - ")
    {
        Some("Google Meet")
    } else if lower.contains("zoom") {
        Some("Zoom")
    } else if lower.contains("microsoft teams")
        || lower.contains("teams.microsoft")
        || lower.contains("| teams")
    {
        Some("Teams")
    } else if lower.contains("telegram") {
        Some("Telegram")
    } else if lower.contains("webex") {
        Some("Webex")
    } else if lower.contains("slack") {
        Some("Slack")
    } else if lower.contains("voice call")
        || lower.contains("video call")
        || lower.contains("panggilan")
    {
        Some("Web Call")
    } else {
        None
    }
}

fn is_known_browser_exe(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        "chrome.exe"
            | "brave.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "opera.exe"
            | "vivaldi.exe"
            | "arc.exe"
    )
}

/// Discovers active web calls ONLY from windows owned by the capturing browser executable.
pub fn detect_call_app_from_browser(browser_exe_lower: &str) -> Option<String> {
    struct EnumCtx {
        target_exe: String,
        detected: Option<String>,
    }

    unsafe extern "system" fn enum_proc(
        hwnd: HWND,
        lparam: LPARAM,
    ) -> windows::Win32::Foundation::BOOL {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return windows::Win32::Foundation::BOOL(1);
            }
            let ctx = &mut *(lparam.0 as *mut EnumCtx);
            let mut pid = 0u32;
            let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let Some(img_path) = query_process_image_path(pid) else {
                return windows::Win32::Foundation::BOOL(1);
            };
            let win_exe = exe_basename_lower(&img_path);
            let owner_matches = if ctx.target_exe.is_empty() {
                is_known_browser_exe(&win_exe)
            } else {
                win_exe == ctx.target_exe
            };
            if !owner_matches {
                return windows::Win32::Foundation::BOOL(1);
            }

            let mut buf = [0u16; 512];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                if let Some(app_name) = classify_browser_call_title(&title) {
                    ctx.detected = Some(app_name.to_string());
                    return windows::Win32::Foundation::BOOL(0);
                }
            }
        }
        windows::Win32::Foundation::BOOL(1)
    }

    let mut ctx = EnumCtx {
        target_exe: browser_exe_lower.trim().to_ascii_lowercase(),
        detected: None,
    };

    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
    }

    ctx.detected
}

pub fn query_default_mic_muted() -> Option<bool> {
    let _com = crate::platform::com::ComGuard::init_mta();
    // SAFETY: COM apartment initialized by `ComGuard`; all interfaces are RAII-managed.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eCapture, eCommunications)
            .ok()?;
        let endpoint_vol: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        let muted = endpoint_vol.GetMute().ok()?.as_bool();
        Some(muted)
    }
}

pub fn set_default_mic_mute(mute: bool) -> bool {
    let _com = crate::platform::com::ComGuard::init_mta();
    // SAFETY: COM apartment initialized by `ComGuard`; all interfaces are RAII-managed.
    unsafe {
        if let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        {
            if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eCapture, eCommunications) {
                if let Ok(endpoint_vol) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                {
                    return endpoint_vol.SetMute(mute, std::ptr::null()).is_ok();
                }
            }
        }
        false
    }
}

pub fn toggle_default_mic_mute() -> Option<bool> {
    let current = query_default_mic_muted()?;
    let new_state = !current;
    if set_default_mic_mute(new_state) {
        Some(new_state)
    } else {
        None
    }
}

pub struct PrivacyListener {
    running: Arc<AtomicBool>,
    latest: Arc<Mutex<PrivacyStatus>>,
}

impl PrivacyListener {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            latest: Arc::new(Mutex::new(PrivacyStatus::default())),
        }
    }

    pub fn get_status(&self) -> PrivacyStatus {
        self.latest.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn start(&mut self, hwnd: HWND) {
        self.running.store(true, Ordering::SeqCst);
        let running = Arc::clone(&self.running);
        let latest = Arc::clone(&self.latest);
        let hwnd_val = hwnd.0 as usize;

        if thread::Builder::new()
            .name("privacy-monitor".to_string())
            .spawn(move || {
                let _com = crate::platform::com::ComGuard::init_mta();
                let hwnd = HWND(hwnd_val as *mut _);
                let mut prev_status = PrivacyStatus::default();

                while running.load(Ordering::SeqCst) {
                    let cur_status = PrivacyStatus::query();
                    if cur_status != prev_status {
                        prev_status = cur_status.clone();
                        if let Ok(mut guard) = latest.lock() {
                            *guard = cur_status.clone();
                        }
                        let wparam = WPARAM(
                            (if cur_status.camera_active { 1 } else { 0 })
                                | (if cur_status.mic_active { 2 } else { 0 })
                                | (if cur_status.mic_muted { 4 } else { 0 }),
                        );
                        // SAFETY: `PostMessageW` is thread-safe.
                        unsafe {
                            let _ = PostMessageW(hwnd, WM_APP_PRIVACY_CHANGED, wparam, LPARAM(0));
                        }
                    }
                    thread::sleep(Duration::from_millis(1000));
                }
            })
            .is_err()
        {
            self.running.store(false, Ordering::SeqCst);
        }
    }

    #[allow(dead_code)]
    pub fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_consent_entry_active_rejects_pre_reboot_and_stopped() {
        let boot_ft = 133_800_000_000_000_000u64;
        let after_boot = boot_ft + 120 * 10_000_000;
        let way_before_boot = boot_ft - 3_600 * 10_000_000;

        // Valid active entry started after boot with stop == 0
        assert!(is_consent_entry_active(after_boot, 0, boot_ft));
        // Within 60s NTP/skew tolerance at boot
        assert!(is_consent_entry_active(
            boot_ft - 10 * 10_000_000,
            0,
            boot_ft
        ));
        // Crashed/stale entry from before restart with stop == 0
        assert!(!is_consent_entry_active(way_before_boot, 0, boot_ft));
        // Stopped entry or zero start time
        assert!(!is_consent_entry_active(
            after_boot,
            after_boot + 1000,
            boot_ft
        ));
        assert!(!is_consent_entry_active(0, 0, boot_ft));
    }

    #[test]
    fn test_consent_subkey_matches_running_processes() {
        let running = vec![
            r"c:\users\tester\appdata\local\discord\app-1.0\discord.exe".to_string(),
            r"c:\program files\google\chrome\application\chrome.exe".to_string(),
            r"c:\program files\windowsapps\microsoft.windowscamera_2024.0_x64\windowscamera.exe"
                .to_string(),
        ];

        assert!(consent_subkey_matches_running_processes(
            "C:#Users#tester#AppData#Local#Discord#app-1.0#Discord.exe",
            true,
            &running
        ));
        assert!(!consent_subkey_matches_running_processes(
            "C:#Program Files#Zoom#bin#Zoom.exe",
            true,
            &running
        ));
        assert!(consent_subkey_matches_running_processes(
            "Microsoft.WindowsCamera_8wekyb3d8bbwe",
            false,
            &running
        ));
        assert!(!consent_subkey_matches_running_processes(
            "5319275A.WhatsAppDesktop_cv1g1gvanyjgm",
            false,
            &running
        ));
    }

    #[test]
    fn test_is_call_app_no_false_positives() {
        assert!(!is_call_app("Figma"));
        assert!(!is_call_app("Signal"));
        assert!(!is_call_app("Lightroom"));
        assert!(!is_call_app("GigabyteControlCenter"));
        assert!(!is_call_app("CallOfDuty"));
        assert!(!is_call_app("OnlineApp"));
        assert!(!is_call_app("Brave"));
        assert!(!is_call_app(""));

        assert!(is_call_app("Discord"));
        assert!(is_call_app("Google Meet"));
        assert!(is_call_app("WhatsApp"));
        assert!(is_call_app("Instagram"));
        assert!(is_call_app("Zoom"));
        assert!(is_call_app("Teams"));
        assert!(is_call_app("Web Call"));
    }

    #[test]
    fn test_classify_browser_call_title() {
        assert_eq!(
            classify_browser_call_title("Meet - Daily Standup - Brave"),
            Some("Google Meet")
        );
        assert_eq!(
            classify_browser_call_title("Discord | General - Google Chrome"),
            Some("Discord")
        );
        assert_eq!(
            classify_browser_call_title("WhatsApp Web - Edge"),
            Some("WhatsApp")
        );
        assert_eq!(
            classify_browser_call_title("Chat | Microsoft Teams"),
            Some("Teams")
        );
        assert_eq!(
            classify_browser_call_title("Callback in Rust - Docs - Brave"),
            None
        );
        assert_eq!(
            classify_browser_call_title("System call - Wikipedia - Chrome"),
            None
        );
    }
}
