//! WASAPI / Core Audio Event-Driven Volume & Headphone Notification Listener
//! Zero polling: Registered COM callbacks are awakened only when volume or audio endpoints change.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use windows::core::{implement, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eConsole, eMultimedia, eRender, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
    DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_NOTPRESENT, DEVICE_STATE_UNPLUGGED,
    EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_APP_VOLUME_CHANGED: u32 = 0x8001;
pub const WM_APP_HEADPHONES_CHANGED: u32 = 0x8008;
pub const WM_APP_AUDIO_DEVICE_CHANGED: u32 = 0x802E;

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
                let _ = PostMessageW(HWND(self.hwnd as *mut _), WM_APP_VOLUME_CHANGED, wparam, lparam);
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
        let store = device.OpenPropertyStore(windows::Win32::System::Com::STGM_READ).ok()?;
        let val = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME).ok()?;
        let s = val.to_string();
        if !s.is_empty() {
            Some(s)
        } else {
            None
        }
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
    fn OnDeviceStateChanged(&self, pwstrdeviceid: &PCWSTR, dwnewstate: DEVICE_STATE) -> windows::core::Result<()> {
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
                if last_name == &name && *last_conn == connected && now.duration_since(*time).as_millis() < 900 {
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

        let is_bt = name.to_lowercase().contains("bluetooth")
            || name.to_lowercase().contains("buds")
            || name.to_lowercase().contains("airpod")
            || name.to_lowercase().contains("wireless");
        let battery = if connected && is_bt { 85 } else { 0 };

        let payload = Box::into_raw(Box::new((name, battery, connected))) as isize;
        unsafe {
            let _ = PostMessageW(
                HWND(self.hwnd as *mut _),
                WM_APP_HEADPHONES_CHANGED,
                WPARAM(0),
                LPARAM(payload),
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
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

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
            let needs_rebind = force_rebind
                || self.endpoint_volume.is_none()
                || self.bound_device_id != dev_id;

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
            endpoint_volume.RegisterControlChangeNotify(&volume_callback).ok()?;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
