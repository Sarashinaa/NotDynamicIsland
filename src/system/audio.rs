//! WASAPI / Core Audio Event-Driven Volume & Headphone Notification Listener
//! Zero polling: Registered COM callbacks are awakened only when volume or audio endpoints change.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, S_OK, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, AudioSessionDisconnectReason, AudioSessionState,
    AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE, DEVICE_STATE_ACTIVE,
    DEVICE_STATE_DISABLED, DEVICE_STATE_NOTPRESENT, DEVICE_STATE_UNPLUGGED, EDataFlow, ERole,
    IAudioSessionControl, IAudioSessionControl2, IAudioSessionEvents, IAudioSessionEvents_Impl,
    IAudioSessionManager2, IAudioSessionNotification, IAudioSessionNotification_Impl, IMMDevice,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, ISimpleAudioVolume,
    MMDeviceEnumerator, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{GUID, Interface, PCWSTR, implement};

use crate::platform::com::ComGuard;

pub const WM_APP_VOLUME_CHANGED: u32 = crate::platform::messages::WM_APP_VOLUME_CHANGED;
pub const WM_APP_HEADPHONES_CHANGED: u32 = crate::platform::messages::WM_APP_HEADPHONES_CHANGED;
pub const WM_APP_AUDIO_DEVICE_CHANGED: u32 = crate::platform::messages::WM_APP_AUDIO_DEVICE_CHANGED;
pub const WM_APP_MEDIA_VOLUME_CHANGED: u32 = crate::platform::messages::WM_APP_MEDIA_VOLUME_CHANGED;

static PENDING_HEADPHONE_EVENTS: Mutex<VecDeque<(String, u32, bool)>> = Mutex::new(VecDeque::new());

/// Drains queued headphone hot-plug notifications from COM audio callbacks.
pub fn take_pending_headphone_events() -> Vec<(String, u32, bool)> {
    PENDING_HEADPHONE_EVENTS
        .lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default()
}

#[inline]
pub(crate) fn scalar_to_volume_percent(scalar: f32) -> u32 {
    if !scalar.is_finite() {
        return 0;
    }
    (scalar.clamp(0.0, 1.0) * 100.0).round() as u32
}

// PKEY_Device_FriendlyName: {a45c254e-df1c-4efd-8020-67d146a850e0}, 14
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

#[implement(IAudioEndpointVolumeCallback)]
struct AudioVolumeCallback {
    hwnd: isize,
    generation: u64,
    active_gen: Arc<AtomicU64>,
}

impl IAudioEndpointVolumeCallback_Impl for AudioVolumeCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if self.generation != self.active_gen.load(Ordering::Acquire) {
            return Ok(());
        }
        unsafe {
            if !pnotify.is_null() {
                let data = *pnotify;
                let level = scalar_to_volume_percent(data.fMasterVolume);
                let muted = data.bMuted.as_bool();
                let wparam = WPARAM(level as usize);
                let lparam = LPARAM(if muted { 1 } else { 0 });
                let _ = PostMessageW(
                    HWND(self.hwnd as *mut _),
                    WM_APP_VOLUME_CHANGED,
                    wparam,
                    lparam,
                );
            }
        }
        Ok(())
    }
}

fn get_device_id(device: &IMMDevice) -> Option<String> {
    unsafe {
        let pwstr = device.GetId().ok()?;
        let res = if pwstr.is_null() {
            None
        } else {
            pwstr.to_string().ok()
        };
        CoTaskMemFree(Some(pwstr.0 as *const _));
        res
    }
}

fn get_default_render_device(enumerator: &IMMDeviceEnumerator) -> Option<IMMDevice> {
    unsafe {
        enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eConsole))
            .ok()
    }
}

fn get_device_friendly_name(device: &IMMDevice) -> Option<String> {
    unsafe {
        let store = device
            .OpenPropertyStore(windows::Win32::System::Com::STGM_READ)
            .ok()?;
        let val = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME).ok()?;
        let s = val.to_string();
        if !s.is_empty() { Some(s) } else { None }
    }
}

fn is_headphone_or_external(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("headphone")
        || lower.contains("headset")
        || lower.contains("earphone")
        || lower.contains("earbud")
        || lower.contains("buds")
        || lower.contains("airpod")
        || lower.contains("airbud")
        || lower.contains("wh-1000")
        || lower.contains("wf-1000")
        || lower.contains("bose")
        || lower.contains("wireless")
        || lower.contains("bluetooth")
        || lower.contains("audio jack")
}

#[implement(IMMNotificationClient)]
struct AudioEndpointNotificationClient {
    hwnd: isize,
    enumerator: IMMDeviceEnumerator,
    last_headphone_name: std::sync::Mutex<Option<String>>,
    last_event: std::sync::Mutex<Option<(String, bool, std::time::Instant)>>,
}

impl IMMNotificationClient_Impl for AudioEndpointNotificationClient_Impl {
    fn OnDeviceStateChanged(
        &self,
        pwstrdeviceid: &PCWSTR,
        dwnewstate: DEVICE_STATE,
    ) -> windows::core::Result<()> {
        if dwnewstate == DEVICE_STATE_ACTIVE {
            self.handle_device_active(pwstrdeviceid);
            self.post_audio_device_changed();
        } else if dwnewstate == DEVICE_STATE_UNPLUGGED
            || dwnewstate == DEVICE_STATE_NOTPRESENT
            || dwnewstate == DEVICE_STATE_DISABLED
        {
            self.handle_device_disconnected(pwstrdeviceid);
            self.post_audio_device_changed();
        }
        Ok(())
    }

    fn OnDeviceAdded(&self, pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        self.handle_device_active(pwstrdeviceid);
        self.post_audio_device_changed();
        Ok(())
    }

    fn OnDeviceRemoved(&self, pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        self.handle_device_disconnected(pwstrdeviceid);
        self.post_audio_device_changed();
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        pwstrdefaultdeviceid: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && (role == eMultimedia || role == eConsole) {
            self.post_audio_device_changed();
            if pwstrdefaultdeviceid.is_null() {
                self.handle_default_switched_away();
                return Ok(());
            }
            unsafe {
                if let Ok(dev) = self.enumerator.GetDevice(*pwstrdefaultdeviceid) {
                    if let Some(name) = get_device_friendly_name(&dev) {
                        if is_headphone_or_external(&name) {
                            self.notify_headphones(name, true);
                            return Ok(());
                        }
                    }
                }
            }
            // Switched to internal speakers or non-headphone endpoint
            self.handle_default_switched_away();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

impl AudioEndpointNotificationClient {
    fn post_audio_device_changed(&self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(self.hwnd as *mut _),
                    WM_APP_AUDIO_DEVICE_CHANGED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    fn notify_headphones(&self, name: String, connected: bool) {
        let now = std::time::Instant::now();
        if let Ok(mut lock) = self.last_event.lock() {
            if let Some((last_name, last_conn, time)) = &*lock {
                if last_name == &name
                    && *last_conn == connected
                    && now.duration_since(*time).as_millis() < 900
                {
                    return; // deduplicate rapid Windows driver bursts
                }
            }
            *lock = Some((name.clone(), connected, now));
        }

        if connected {
            if let Ok(mut last) = self.last_headphone_name.lock() {
                *last = Some(name.clone());
            }
        } else {
            if let Ok(mut last) = self.last_headphone_name.lock() {
                *last = None;
            }
        }

        // Real Bluetooth headset battery percentage is not exposed via standard IMMDevice properties.
        // Report 0 (unknown) instead of fabricating a placeholder percentage.
        let battery = 0u32;

        if let Ok(mut q) = PENDING_HEADPHONE_EVENTS.lock() {
            if q.len() >= 16 {
                q.pop_front();
            }
            q.push_back((name, battery, connected));
        }
        // SAFETY: `PostMessageW` is thread-safe and carries no raw pointers.
        unsafe {
            let _ = PostMessageW(
                HWND(self.hwnd as *mut _),
                WM_APP_HEADPHONES_CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    fn handle_device_active(&self, device_id: &PCWSTR) {
        if device_id.is_null() {
            return;
        }
        unsafe {
            if let Ok(dev) = self.enumerator.GetDevice(*device_id) {
                if let Some(name) = get_device_friendly_name(&dev) {
                    if is_headphone_or_external(&name) {
                        self.notify_headphones(name, true);
                    }
                }
            }
        }
    }

    fn handle_device_disconnected(&self, device_id: &PCWSTR) {
        let mut name_to_notify = None;
        if !device_id.is_null() {
            unsafe {
                if let Ok(dev) = self.enumerator.GetDevice(*device_id) {
                    if let Some(name) = get_device_friendly_name(&dev) {
                        if is_headphone_or_external(&name) {
                            name_to_notify = Some(name);
                        }
                    }
                }
            }
        }

        if name_to_notify.is_none() {
            if let Ok(last) = self.last_headphone_name.lock() {
                name_to_notify = last.clone();
            }
        }

        if let Some(name) = name_to_notify {
            self.notify_headphones(name, false);
        }
    }

    fn handle_default_switched_away(&self) {
        let last_name = {
            let mut lock = self.last_headphone_name.lock().ok();
            lock.as_mut().and_then(|l| l.take())
        };
        if let Some(name) = last_name {
            self.notify_headphones(name, false);
        }
    }
}

pub struct VolumeListener {
    hwnd: HWND,
    endpoint_volume: Option<IAudioEndpointVolume>,
    volume_callback: Option<IAudioEndpointVolumeCallback>,
    bound_device_id: Option<String>,
    active_gen: Arc<AtomicU64>,
    enumerator: Option<IMMDeviceEnumerator>,
    endpoint_callback: Option<IMMNotificationClient>,
}

impl VolumeListener {
    pub fn new() -> Self {
        Self {
            hwnd: HWND::default(),
            endpoint_volume: None,
            volume_callback: None,
            bound_device_id: None,
            active_gen: Arc::new(AtomicU64::new(0)),
            enumerator: None,
            endpoint_callback: None,
        }
    }

    pub fn start(&mut self, hwnd: HWND) -> windows::core::Result<()> {
        self.hwnd = hwnd;
        // COM/OLE is already initialized in STA on the UI thread; never switch it to MTA.
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;

            // Register endpoint notifications first so hot-plugging/switching works even if no
            // output device is active at launch.
            let notif_impl = AudioEndpointNotificationClient {
                hwnd: hwnd.0 as isize,
                enumerator: enumerator.clone(),
                last_headphone_name: std::sync::Mutex::new(None),
                last_event: std::sync::Mutex::new(None),
            };
            let endpoint_callback: IMMNotificationClient = notif_impl.into();
            let _ = enumerator.RegisterEndpointNotificationCallback(&endpoint_callback);

            self.enumerator = Some(enumerator);
            self.endpoint_callback = Some(endpoint_callback);
            let _ = self.sync_default_endpoint(true);
            println!("[WASAPI] Registered Core Audio volume & headphone notifications.");
            Ok(())
        }
    }

    fn unbind_endpoint(&mut self) {
        self.active_gen.fetch_add(1, Ordering::AcqRel);
        unsafe {
            if let (Some(ep), Some(cb)) = (&self.endpoint_volume, &self.volume_callback) {
                let _ = ep.UnregisterControlChangeNotify(cb);
            }
        }
        self.endpoint_volume = None;
        self.volume_callback = None;
        self.bound_device_id = None;
    }

    /// Re-binds to the current Windows default render endpoint when needed (device switch,
    /// driver reset, or invalidated handle) and returns its live `(volume_percent, is_muted)`.
    pub fn sync_default_endpoint(&mut self, force_rebind: bool) -> Option<(u32, bool)> {
        unsafe {
            if self.enumerator.is_none() {
                if let Ok(enum_dev) = CoCreateInstance::<_, IMMDeviceEnumerator>(
                    &MMDeviceEnumerator,
                    None,
                    CLSCTX_ALL,
                ) {
                    self.enumerator = Some(enum_dev);
                }
            }
            let enumerator = self.enumerator.as_ref()?;
            let Some(device) = get_default_render_device(enumerator) else {
                self.unbind_endpoint();
                return Some((0, true));
            };

            let dev_id = get_device_id(&device);
            let needs_rebind =
                force_rebind || self.endpoint_volume.is_none() || self.bound_device_id != dev_id;

            if !needs_rebind {
                if let Some(vol) = self.get_current_volume() {
                    return Some(vol);
                }
            }

            self.unbind_endpoint();
            let endpoint_volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            let generation_id = self.active_gen.fetch_add(1, Ordering::AcqRel) + 1;
            let cb_impl = AudioVolumeCallback {
                hwnd: self.hwnd.0 as isize,
                generation: generation_id,
                active_gen: Arc::clone(&self.active_gen),
            };
            let volume_callback: IAudioEndpointVolumeCallback = cb_impl.into();
            endpoint_volume
                .RegisterControlChangeNotify(&volume_callback)
                .ok()?;

            self.endpoint_volume = Some(endpoint_volume);
            self.volume_callback = Some(volume_callback);
            self.bound_device_id = dev_id;
            self.get_current_volume()
        }
    }

    pub fn get_current_volume(&self) -> Option<(u32, bool)> {
        let ep = self.endpoint_volume.as_ref()?;
        unsafe {
            let level_f32 = ep.GetMasterVolumeLevelScalar().ok()?;
            let muted = ep.GetMute().ok()?.as_bool();
            let level = scalar_to_volume_percent(level_f32);
            Some((level, muted))
        }
    }
}

impl Drop for VolumeListener {
    fn drop(&mut self) {
        self.unbind_endpoint();
        unsafe {
            if let (Some(enum_dev), Some(cb)) = (&self.enumerator, &self.endpoint_callback) {
                let _ = enum_dev.UnregisterEndpointNotificationCallback(cb);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Per-App Media Volume Controller (Event-Driven WASAPI Session Mixer)
// ---------------------------------------------------------------------------

const MEDIA_VOL_EVENT_CONTEXT: GUID = GUID::from_u128(0x7c9e6679_7425_40de_944b_e07fc1f90ae7);

pub(crate) fn pack_media_volume_message(
    available: bool,
    volume_scalar: f32,
    muted: bool,
) -> (WPARAM, LPARAM) {
    let vol_x10 = if available && volume_scalar.is_finite() {
        (volume_scalar.clamp(0.0, 1.0) * 1000.0).round() as usize
    } else {
        0
    };
    let flags = (if available { 1usize } else { 0 }) | (if muted { 2usize } else { 0 });
    (WPARAM(vol_x10), LPARAM(flags as isize))
}

pub fn unpack_media_volume_message(wparam: WPARAM, lparam: LPARAM) -> (bool, f32, bool) {
    let vol_pct = ((wparam.0 as u32).min(1000) as f32) / 10.0;
    let available = (lparam.0 & 1) != 0;
    let muted = (lparam.0 & 2) != 0;
    (available, vol_pct, muted)
}

#[derive(Clone, Debug)]
pub(crate) struct AudioSessionCandidate {
    pub index: usize,
    pub pid: u32,
    pub exe_lower: String,
    pub session_id_lower: String,
    pub is_active: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MediaAudioTarget {
    pub has_media: bool,
    pub source_app_id: String,
    pub source_pid: Option<u32>,
    pub is_playing: bool,
}

fn known_exe_aliases(aumid_lower: &str) -> &'static [&'static str] {
    if aumid_lower.starts_with("chrome") {
        &["chrome.exe"]
    } else if aumid_lower.starts_with("msedge") {
        &["msedge.exe"]
    } else if aumid_lower.starts_with("brave") {
        &["brave.exe"]
    } else if aumid_lower.starts_with("opera") {
        &["opera.exe"]
    } else if aumid_lower.starts_with("vivaldi") {
        &["vivaldi.exe"]
    } else if aumid_lower.starts_with("firefox") || aumid_lower.starts_with("mozilla") {
        &["firefox.exe"]
    } else if aumid_lower.starts_with("zen") {
        &["zen.exe"]
    } else if aumid_lower.contains("spotify") {
        &["spotify.exe"]
    } else if aumid_lower.contains("applemusic") {
        &["applemusic.exe"]
    } else if aumid_lower.contains("zunemusic") || aumid_lower.contains("windowsmediaplayer") {
        &["microsoft.media.player.exe", "wmplayer.exe", "music.ui.exe"]
    } else if aumid_lower.contains("vlc") {
        &["vlc.exe"]
    } else if aumid_lower.contains("tidal") {
        &["tidal.exe"]
    } else if aumid_lower.contains("foobar") {
        &["foobar2000.exe"]
    } else if aumid_lower.contains("potplayer") {
        &["potplayermini64.exe", "potplayermini.exe", "potplayer.exe"]
    } else if aumid_lower.contains("ytmusic") || aumid_lower.contains("youtube music") {
        &["youtube music.exe", "ytmdesktop.exe", "pear-desktop.exe"]
    } else if aumid_lower.len() == 16 && aumid_lower.bytes().all(|b| b.is_ascii_hexdigit()) {
        &[
            "firefox.exe",
            "zen.exe",
            "floorp.exe",
            "librewolf.exe",
            "waterfox.exe",
        ]
    } else {
        &[]
    }
}

fn extract_stem_token(aumid_lower: &str, exact_exe: &str) -> String {
    let raw = if !exact_exe.is_empty() {
        exact_exe.strip_suffix(".exe").unwrap_or(exact_exe)
    } else {
        aumid_lower
            .split(['.', '!', '\\', '/'])
            .next()
            .unwrap_or("")
    };
    let clean: String = raw
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if clean.len() < 3 || matches!(clean.as_str(), "app" | "exe" | "win") {
        String::new()
    } else {
        clean
    }
}

fn same_app_candidate(
    a: &AudioSessionCandidate,
    b: &AudioSessionCandidate,
    pfn_base: &str,
) -> bool {
    if !a.exe_lower.is_empty() && a.exe_lower == b.exe_lower {
        return true;
    }
    if !pfn_base.is_empty() && b.session_id_lower.contains(pfn_base) {
        return true;
    }
    a.pid != 0 && a.pid == b.pid
}

fn collect_ordered_app_indices(
    candidates: &[AudioSessionCandidate],
    anchor: &AudioSessionCandidate,
    pfn_base: &str,
) -> Vec<usize> {
    let mut active_indices = Vec::new();
    let mut inactive_indices = Vec::new();
    for cand in candidates {
        if same_app_candidate(anchor, cand, pfn_base) {
            if cand.is_active {
                active_indices.push(cand.index);
            } else {
                inactive_indices.push(cand.index);
            }
        }
    }
    active_indices.extend(inactive_indices);
    active_indices
}

/// Selects all WASAPI audio sessions belonging to the currently active media player,
/// ordered with active streams first so index 0 is the canonical state source.
pub(crate) fn select_matching_audio_sessions(
    candidates: &[AudioSessionCandidate],
    target: &MediaAudioTarget,
) -> Vec<usize> {
    if !target.has_media || candidates.is_empty() {
        return Vec::new();
    }

    let aumid_lower = target.source_app_id.trim().to_ascii_lowercase();
    let exact_exe = if aumid_lower.ends_with(".exe") {
        aumid_lower.rsplit(['\\', '/']).next().unwrap_or("")
    } else {
        ""
    };
    let (pfn_full, pfn_base) = if !aumid_lower.is_empty()
        && exact_exe.is_empty()
        && (aumid_lower.contains('!') || aumid_lower.contains('_'))
    {
        let full = aumid_lower.split('!').next().unwrap_or("");
        let base = full.split('_').next().unwrap_or("");
        (
            if full.len() >= 4 { full } else { "" },
            if base.len() >= 4 { base } else { "" },
        )
    } else {
        ("", "")
    };
    let aliases = known_exe_aliases(&aumid_lower);
    let stem_token = extract_stem_token(&aumid_lower, exact_exe);

    let mut best: Option<(usize, i32)> = None;
    for (pos, c) in candidates.iter().enumerate() {
        let base_score = if target.source_pid.is_some() && target.source_pid == Some(c.pid) {
            100
        } else if (!pfn_full.is_empty() && c.session_id_lower.contains(pfn_full))
            || (!pfn_base.is_empty() && c.session_id_lower.contains(pfn_base))
        {
            95
        } else if (!exact_exe.is_empty() && c.exe_lower == exact_exe)
            || aliases.contains(&c.exe_lower.as_str())
        {
            90
        } else {
            let exe_stem = c.exe_lower.strip_suffix(".exe").unwrap_or("");
            if exe_stem.len() >= 3
                && ((!stem_token.is_empty() && exe_stem == stem_token)
                    || aumid_lower.contains(exe_stem))
            {
                80
            } else if stem_token.len() >= 4 && c.session_id_lower.contains(&stem_token) {
                70
            } else {
                0
            }
        };

        if base_score > 0 {
            let total = base_score + if c.is_active { 5 } else { 0 };
            if best.map(|(_, s)| total > s).unwrap_or(true) {
                best = Some((pos, total));
            }
        }
    }

    if let Some((best_pos, score)) = best {
        if score >= 70 {
            return collect_ordered_app_indices(candidates, &candidates[best_pos], pfn_base);
        }
    }

    // Safe fallback when AUMID is empty or unrecognized: only bind if exactly one distinct app is actively playing.
    if target.is_playing {
        let mut active_keys: Vec<(Option<&str>, u32)> = Vec::new();
        let mut first_active: Option<&AudioSessionCandidate> = None;
        for c in candidates.iter().filter(|c| c.is_active) {
            if first_active.is_none() {
                first_active = Some(c);
            }
            let key = if !c.exe_lower.is_empty() {
                (Some(c.exe_lower.as_str()), 0)
            } else {
                (None, c.pid)
            };
            if !active_keys.contains(&key) {
                active_keys.push(key);
            }
        }
        if active_keys.len() == 1 {
            if let Some(anchor) = first_active {
                return collect_ordered_app_indices(candidates, anchor, "");
            }
        }
    }

    Vec::new()
}

fn query_process_exe_lower(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
        path.rsplit(['\\', '/']).next().unwrap_or("").to_string()
    }
}

fn get_session_id_lower(ctrl2: &IAudioSessionControl2) -> String {
    unsafe {
        let Ok(pwstr) = ctrl2.GetSessionIdentifier() else {
            return String::new();
        };
        let s = if pwstr.is_null() {
            String::new()
        } else {
            pwstr
                .to_string()
                .ok()
                .unwrap_or_default()
                .to_ascii_lowercase()
        };
        CoTaskMemFree(Some(pwstr.0 as *const _));
        s
    }
}

enum MediaVolumeCmd {
    SetTarget(MediaAudioTarget),
    Refresh,
    SetVolume { scalar: f32, unmute: bool },
    ToggleMute,
    Shutdown,
}

#[implement(IAudioSessionEvents)]
struct MediaSessionEventsCallback {
    hwnd: isize,
    tx: mpsc::Sender<MediaVolumeCmd>,
    generation: u64,
    active_gen: Arc<AtomicU64>,
    state_dirty: Arc<AtomicBool>,
    is_primary: bool,
}

impl IAudioSessionEvents_Impl for MediaSessionEventsCallback_Impl {
    fn OnDisplayNameChanged(
        &self,
        _newdisplayname: &PCWSTR,
        _eventcontext: *const GUID,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnIconPathChanged(
        &self,
        _newiconpath: &PCWSTR,
        _eventcontext: *const GUID,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnSimpleVolumeChanged(
        &self,
        newvolume: f32,
        newmute: BOOL,
        eventcontext: *const GUID,
    ) -> windows::core::Result<()> {
        if self.generation != self.active_gen.load(Ordering::Acquire) || !self.is_primary {
            return Ok(());
        }
        if !eventcontext.is_null() && unsafe { *eventcontext } == MEDIA_VOL_EVENT_CONTEXT {
            return Ok(());
        }
        self.state_dirty.store(true, Ordering::Release);
        let (wparam, lparam) = pack_media_volume_message(true, newvolume, newmute.as_bool());
        unsafe {
            let _ = PostMessageW(
                HWND(self.hwnd as *mut _),
                WM_APP_MEDIA_VOLUME_CHANGED,
                wparam,
                lparam,
            );
        }
        Ok(())
    }

    fn OnChannelVolumeChanged(
        &self,
        _channelcount: u32,
        _newchannelvolumearray: *const f32,
        _changedchannel: u32,
        _eventcontext: *const GUID,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnGroupingParamChanged(
        &self,
        _newgroupingparam: *const GUID,
        _eventcontext: *const GUID,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnStateChanged(&self, _newstate: AudioSessionState) -> windows::core::Result<()> {
        if self.generation == self.active_gen.load(Ordering::Acquire) {
            let _ = self.tx.send(MediaVolumeCmd::Refresh);
        }
        Ok(())
    }

    fn OnSessionDisconnected(
        &self,
        _disconnectreason: AudioSessionDisconnectReason,
    ) -> windows::core::Result<()> {
        if self.generation == self.active_gen.load(Ordering::Acquire) {
            let _ = self.tx.send(MediaVolumeCmd::Refresh);
        }
        Ok(())
    }
}

#[implement(IAudioSessionNotification)]
struct MediaSessionCreatedCallback {
    tx: mpsc::Sender<MediaVolumeCmd>,
    generation: u64,
    active_gen: Arc<AtomicU64>,
}

impl IAudioSessionNotification_Impl for MediaSessionCreatedCallback_Impl {
    fn OnSessionCreated(
        &self,
        _newsession: Option<&IAudioSessionControl>,
    ) -> windows::core::Result<()> {
        if self.generation == self.active_gen.load(Ordering::Acquire) {
            let _ = self.tx.send(MediaVolumeCmd::Refresh);
        }
        Ok(())
    }
}

struct MediaVolumeWorker {
    hwnd: isize,
    tx: mpsc::Sender<MediaVolumeCmd>,
    enumerator: Option<IMMDeviceEnumerator>,
    bound_device_id: Option<String>,
    session_mgr: Option<IAudioSessionManager2>,
    session_notif: Option<IAudioSessionNotification>,
    mgr_gen: Arc<AtomicU64>,
    bound_sessions: Vec<(
        IAudioSessionControl,
        ISimpleAudioVolume,
        IAudioSessionEvents,
    )>,
    sess_gen: Arc<AtomicU64>,
    external_dirty: Arc<AtomicBool>,
    target: MediaAudioTarget,
    last_posted: Option<(bool, usize, bool)>,
}

impl MediaVolumeWorker {
    fn new(hwnd: isize, tx: mpsc::Sender<MediaVolumeCmd>) -> Self {
        Self {
            hwnd,
            tx,
            enumerator: None,
            bound_device_id: None,
            session_mgr: None,
            session_notif: None,
            mgr_gen: Arc::new(AtomicU64::new(0)),
            bound_sessions: Vec::new(),
            sess_gen: Arc::new(AtomicU64::new(0)),
            external_dirty: Arc::new(AtomicBool::new(false)),
            target: MediaAudioTarget::default(),
            last_posted: None,
        }
    }

    fn unbind_sessions(&mut self) {
        self.sess_gen.fetch_add(1, Ordering::AcqRel);
        unsafe {
            for (ctrl, _vol, events) in self.bound_sessions.drain(..) {
                let _ = ctrl.UnregisterAudioSessionNotification(&events);
            }
        }
    }

    fn unbind_manager(&mut self) {
        self.mgr_gen.fetch_add(1, Ordering::AcqRel);
        unsafe {
            if let (Some(mgr), Some(notif)) = (&self.session_mgr, &self.session_notif) {
                let _ = mgr.UnregisterSessionNotification(notif);
            }
        }
        self.session_mgr = None;
        self.session_notif = None;
        self.bound_device_id = None;
    }

    fn post_state(&mut self, available: bool, scalar: f32, muted: bool) {
        let (wparam, lparam) = pack_media_volume_message(available, scalar, muted);
        let key = (available, wparam.0, muted);
        if !self.external_dirty.swap(false, Ordering::AcqRel) && self.last_posted == Some(key) {
            return;
        }
        self.last_posted = Some(key);
        unsafe {
            let _ = PostMessageW(
                HWND(self.hwnd as *mut _),
                WM_APP_MEDIA_VOLUME_CHANGED,
                wparam,
                lparam,
            );
        }
    }

    fn ensure_session_manager(&mut self) -> Option<&IAudioSessionManager2> {
        unsafe {
            if self.enumerator.is_none() {
                self.enumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
            }
            let enumerator = self.enumerator.as_ref()?;
            let Some(device) = get_default_render_device(enumerator) else {
                self.unbind_sessions();
                self.unbind_manager();
                return None;
            };
            let dev_id = get_device_id(&device);
            if self.session_mgr.is_none() || self.bound_device_id != dev_id {
                self.unbind_sessions();
                self.unbind_manager();
                let mgr: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None).ok()?;
                let gen_id = self.mgr_gen.fetch_add(1, Ordering::AcqRel) + 1;
                let notif_impl = MediaSessionCreatedCallback {
                    tx: self.tx.clone(),
                    generation: gen_id,
                    active_gen: Arc::clone(&self.mgr_gen),
                };
                let notif: IAudioSessionNotification = notif_impl.into();
                let _ = mgr.RegisterSessionNotification(&notif);
                self.session_mgr = Some(mgr);
                self.session_notif = Some(notif);
                self.bound_device_id = dev_id;
            }
            self.session_mgr.as_ref()
        }
    }

    fn rebind(&mut self) {
        self.unbind_sessions();
        if !self.target.has_media {
            self.post_state(false, 0.0, false);
            return;
        }

        let Some(mgr) = self.ensure_session_manager().cloned() else {
            self.post_state(false, 0.0, false);
            return;
        };

        unsafe {
            let Ok(sessions) = mgr.GetSessionEnumerator() else {
                self.post_state(false, 0.0, false);
                return;
            };
            let Ok(count) = sessions.GetCount() else {
                self.post_state(false, 0.0, false);
                return;
            };

            let self_pid = GetCurrentProcessId();
            let mut raw_controls: Vec<IAudioSessionControl> = Vec::with_capacity(count as usize);
            let mut candidates: Vec<AudioSessionCandidate> = Vec::with_capacity(count as usize);

            for idx in 0..count {
                let Ok(ctrl) = sessions.GetSession(idx) else {
                    continue;
                };
                let Ok(state) = ctrl.GetState() else {
                    continue;
                };
                if state == AudioSessionStateExpired {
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

                let exe_lower = query_process_exe_lower(pid);
                let session_id_lower = get_session_id_lower(&ctrl2);
                let cand_index = raw_controls.len();
                raw_controls.push(ctrl);
                candidates.push(AudioSessionCandidate {
                    index: cand_index,
                    pid,
                    exe_lower,
                    session_id_lower,
                    is_active: state == AudioSessionStateActive,
                });
            }

            let selected = select_matching_audio_sessions(&candidates, &self.target);
            if selected.is_empty() {
                self.post_state(false, 0.0, false);
                return;
            }

            let gen_id = self.sess_gen.fetch_add(1, Ordering::AcqRel) + 1;
            let mut primary_state: Option<(f32, bool)> = None;

            for raw_idx in selected {
                let ctrl = raw_controls[raw_idx].clone();
                let Ok(simple_vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                    continue;
                };
                let is_primary = primary_state.is_none();
                if is_primary {
                    let vol = simple_vol.GetMasterVolume().unwrap_or(1.0);
                    let muted = simple_vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    primary_state = Some((vol, muted));
                }
                let cb_impl = MediaSessionEventsCallback {
                    hwnd: self.hwnd,
                    tx: self.tx.clone(),
                    generation: gen_id,
                    active_gen: Arc::clone(&self.sess_gen),
                    state_dirty: Arc::clone(&self.external_dirty),
                    is_primary,
                };
                let events: IAudioSessionEvents = cb_impl.into();
                let _ = ctrl.RegisterAudioSessionNotification(&events);
                self.bound_sessions.push((ctrl, simple_vol, events));
            }

            if let Some((vol, muted)) = primary_state {
                self.post_state(true, vol, muted);
            } else {
                self.post_state(false, 0.0, false);
            }
        }
    }

    fn apply_volume(&mut self, scalar: f32, unmute: bool) {
        if self.bound_sessions.is_empty() && self.target.has_media {
            self.rebind();
        }
        if self.bound_sessions.is_empty() {
            return;
        }
        let clamped = if scalar.is_finite() {
            scalar.clamp(0.0, 1.0)
        } else {
            0.0
        };
        unsafe {
            for (_ctrl, simple_vol, _events) in &self.bound_sessions {
                let _ = simple_vol.SetMasterVolume(clamped, &MEDIA_VOL_EVENT_CONTEXT);
                if unmute {
                    let _ = simple_vol.SetMute(BOOL(0), &MEDIA_VOL_EVENT_CONTEXT);
                }
            }
            let effective_mute = if unmute {
                false
            } else {
                self.bound_sessions
                    .first()
                    .and_then(|(_, sv, _)| sv.GetMute().ok())
                    .map(|b| b.as_bool())
                    .unwrap_or(false)
            };
            let (wparam, _) = pack_media_volume_message(true, clamped, effective_mute);
            self.last_posted = Some((true, wparam.0, effective_mute));
        }
    }

    fn toggle_mute(&mut self) {
        if self.bound_sessions.is_empty() && self.target.has_media {
            self.rebind();
        }
        let Some((_, primary_vol, _)) = self.bound_sessions.first() else {
            return;
        };
        unsafe {
            let cur_mute = primary_vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let new_mute = !cur_mute;
            let cur_vol = primary_vol.GetMasterVolume().unwrap_or(1.0);
            for (_ctrl, simple_vol, _events) in &self.bound_sessions {
                let _ = simple_vol
                    .SetMute(BOOL(if new_mute { 1 } else { 0 }), &MEDIA_VOL_EVENT_CONTEXT);
            }
            self.last_posted = None;
            self.post_state(true, cur_vol, new_mute);
        }
    }
}

pub struct MediaVolumeController {
    tx: mpsc::Sender<MediaVolumeCmd>,
}

impl MediaVolumeController {
    pub fn new(hwnd: HWND) -> Self {
        let (tx, rx) = mpsc::channel::<MediaVolumeCmd>();
        let worker_tx = tx.clone();
        let hwnd_raw = hwnd.0 as isize;
        thread::spawn(move || {
            let _com = ComGuard::init_mta();
            let mut worker = MediaVolumeWorker::new(hwnd_raw, worker_tx);
            let mut pending: Option<MediaVolumeCmd> = None;

            loop {
                let cmd = match pending.take() {
                    Some(c) => c,
                    None => match rx.recv() {
                        Ok(c) => c,
                        Err(_) => break,
                    },
                };

                match cmd {
                    MediaVolumeCmd::Shutdown => break,
                    MediaVolumeCmd::SetTarget(new_target) => {
                        let changed = worker.target != new_target;
                        worker.target = new_target;
                        if changed
                            || (!worker.target.has_media && !worker.bound_sessions.is_empty())
                        {
                            worker.last_posted = None;
                            worker.rebind();
                        } else if worker.target.has_media && worker.bound_sessions.is_empty() {
                            worker.rebind();
                        }
                    }
                    MediaVolumeCmd::Refresh => {
                        while let Ok(next) = rx.try_recv() {
                            match next {
                                MediaVolumeCmd::Refresh => continue,
                                other => {
                                    pending = Some(other);
                                    break;
                                }
                            }
                        }
                        worker.rebind();
                    }
                    MediaVolumeCmd::SetVolume {
                        mut scalar,
                        mut unmute,
                    } => {
                        while let Ok(next) = rx.try_recv() {
                            match next {
                                MediaVolumeCmd::SetVolume {
                                    scalar: next_s,
                                    unmute: next_u,
                                } => {
                                    scalar = next_s;
                                    unmute |= next_u;
                                }
                                other => {
                                    pending = Some(other);
                                    break;
                                }
                            }
                        }
                        worker.apply_volume(scalar, unmute);
                    }
                    MediaVolumeCmd::ToggleMute => {
                        worker.toggle_mute();
                    }
                }
            }

            worker.unbind_sessions();
            worker.unbind_manager();
        });

        Self { tx }
    }

    pub fn set_target(
        &self,
        has_media: bool,
        source_app_id: String,
        source_pid: Option<u32>,
        is_playing: bool,
    ) {
        let _ = self.tx.send(MediaVolumeCmd::SetTarget(MediaAudioTarget {
            has_media,
            source_app_id,
            source_pid,
            is_playing,
        }));
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(MediaVolumeCmd::Refresh);
    }

    pub fn set_volume(&self, scalar: f32, unmute: bool) {
        let _ = self.tx.send(MediaVolumeCmd::SetVolume { scalar, unmute });
    }

    pub fn toggle_mute(&self) {
        let _ = self.tx.send(MediaVolumeCmd::ToggleMute);
    }
}

impl Drop for MediaVolumeController {
    fn drop(&mut self) {
        let _ = self.tx.send(MediaVolumeCmd::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(
        index: usize,
        pid: u32,
        exe_lower: &str,
        session_id_lower: &str,
        is_active: bool,
    ) -> AudioSessionCandidate {
        AudioSessionCandidate {
            index,
            pid,
            exe_lower: exe_lower.to_string(),
            session_id_lower: session_id_lower.to_string(),
            is_active,
        }
    }

    #[test]
    fn test_scalar_to_volume_percent() {
        assert_eq!(scalar_to_volume_percent(0.0), 0);
        assert_eq!(scalar_to_volume_percent(0.16), 16);
        assert_eq!(scalar_to_volume_percent(0.5), 50);
        assert_eq!(scalar_to_volume_percent(1.0), 100);
        assert_eq!(scalar_to_volume_percent(-0.25), 0);
        assert_eq!(scalar_to_volume_percent(1.5), 100);
        assert_eq!(scalar_to_volume_percent(f32::NAN), 0);
        assert_eq!(scalar_to_volume_percent(f32::INFINITY), 0);
    }

    #[test]
    fn test_pack_unpack_media_volume_message() {
        let (wp, lp) = pack_media_volume_message(true, 0.725, false);
        assert_eq!(unpack_media_volume_message(wp, lp), (true, 72.5, false));

        let (wp, lp) = pack_media_volume_message(true, 0.0, true);
        assert_eq!(unpack_media_volume_message(wp, lp), (true, 0.0, true));

        let (wp, lp) = pack_media_volume_message(false, 0.9, true);
        assert_eq!(unpack_media_volume_message(wp, lp), (false, 0.0, true));

        let (wp, lp) = pack_media_volume_message(true, f32::NAN, false);
        assert_eq!(unpack_media_volume_message(wp, lp), (true, 0.0, false));
    }

    #[test]
    fn test_select_matching_audio_sessions_known_players() {
        let candidates = vec![
            cand(0, 1001, "discord.exe", "{0}|discord.exe", true),
            cand(1, 2002, "spotify.exe", "{0}|spotify.exe", false),
            cand(2, 2003, "spotify.exe", "{0}|spotify.exe", true),
            cand(3, 3003, "chrome.exe", "{0}|chrome.exe", false),
            cand(4, 4004, "msedge.exe", "{0}|msedge.exe", false),
            cand(5, 5005, "firefox.exe", "{0}|firefox.exe", true),
            cand(
                6,
                6006,
                "applemusic.exe",
                "{0}|appleinc.applemusicwin_nzyjef4128xke!app",
                true,
            ),
            cand(7, 7007, "vlc.exe", "{0}|vlc.exe", true),
        ];

        // Spotify Win32 AUMID: active session first, includes all spotify.exe sessions
        assert_eq!(
            select_matching_audio_sessions(
                &candidates,
                &MediaAudioTarget {
                    has_media: true,
                    source_app_id: "Spotify.exe".to_string(),
                    source_pid: None,
                    is_playing: true,
                }
            ),
            vec![2, 1]
        );

        // Spotify Store AUMID
        assert_eq!(
            select_matching_audio_sessions(
                &candidates,
                &MediaAudioTarget {
                    has_media: true,
                    source_app_id: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".to_string(),
                    source_pid: None,
                    is_playing: true,
                }
            ),
            vec![2, 1]
        );

        // Chrome AUMID
        assert_eq!(
            select_matching_audio_sessions(
                &candidates,
                &MediaAudioTarget {
                    has_media: true,
                    source_app_id: "Chrome".to_string(),
                    source_pid: None,
                    is_playing: true,
                }
            ),
            vec![3]
        );

        // Edge AUMID
        assert_eq!(
            select_matching_audio_sessions(
                &candidates,
                &MediaAudioTarget {
                    has_media: true,
                    source_app_id: "MSEdge".to_string(),
                    source_pid: None,
                    is_playing: false,
                }
            ),
            vec![4]
        );

        // Firefox 16-char taskbar hex AUMID hash
        assert_eq!(
            select_matching_audio_sessions(
                &candidates,
                &MediaAudioTarget {
                    has_media: true,
                    source_app_id: "308046B0AF4A39CB".to_string(),
                    source_pid: None,
                    is_playing: true,
                }
            ),
            vec![5]
        );

        // Apple Music Store AUMID
        assert_eq!(
            select_matching_audio_sessions(
                &candidates,
                &MediaAudioTarget {
                    has_media: true,
                    source_app_id: "AppleInc.AppleMusicWin_nzyjef4128xke!App".to_string(),
                    source_pid: None,
                    is_playing: true,
                }
            ),
            vec![6]
        );

        // VLC AUMID
        assert_eq!(
            select_matching_audio_sessions(
                &candidates,
                &MediaAudioTarget {
                    has_media: true,
                    source_app_id: "vlc.exe".to_string(),
                    source_pid: None,
                    is_playing: true,
                }
            ),
            vec![7]
        );
    }

    #[test]
    fn test_select_matching_audio_sessions_fallback_rules() {
        let single_active = vec![
            cand(0, 1001, "discord.exe", "{0}|discord.exe", false),
            cand(1, 2002, "customplayer.exe", "{0}|customplayer.exe", false),
            cand(2, 2003, "customplayer.exe", "{0}|customplayer.exe", true),
        ];
        // Unknown AUMID with exactly 1 active app -> matches that app (active first)
        assert_eq!(
            select_matching_audio_sessions(
                &single_active,
                &MediaAudioTarget {
                    has_media: true,
                    source_app_id: "".to_string(),
                    source_pid: None,
                    is_playing: true,
                }
            ),
            vec![2, 1]
        );

        // Multiple unrelated active apps + unknown AUMID -> refuse to guess!
        let two_active = vec![
            cand(0, 1001, "discord.exe", "{0}|discord.exe", true),
            cand(1, 2002, "game.exe", "{0}|game.exe", true),
        ];
        assert!(
            select_matching_audio_sessions(
                &two_active,
                &MediaAudioTarget {
                    has_media: true,
                    source_app_id: "".to_string(),
                    source_pid: None,
                    is_playing: true,
                }
            )
            .is_empty()
        );

        // Not playing -> no blind fallback
        assert!(
            select_matching_audio_sessions(
                &single_active,
                &MediaAudioTarget {
                    has_media: true,
                    source_app_id: "".to_string(),
                    source_pid: None,
                    is_playing: false,
                }
            )
            .is_empty()
        );
    }
}
