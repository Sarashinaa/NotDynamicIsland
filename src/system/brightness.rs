//! Event-driven display brightness listener via `RegisterPowerSettingNotification`.

use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::Power::{
    HPOWERNOTIFY, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
};
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE;
use windows::core::GUID;

pub const WM_APP_BRIGHTNESS_CHANGED: u32 = crate::platform::messages::WM_APP_BRIGHTNESS_CHANGED;

// Windows SDK `GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS` (not re-exported in windows 0.58).
pub const GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS: GUID =
    GUID::from_u128(0xaded5e82_b909_4619_9949_f5d71dac0bcb);

pub struct BrightnessListener {
    notify_handle: Option<HPOWERNOTIFY>,
}

impl BrightnessListener {
    pub fn new() -> Self {
        Self {
            notify_handle: None,
        }
    }

    pub fn register(&mut self, hwnd: HWND) {
        if self.notify_handle.is_some() {
            return;
        }
        // SAFETY: Registers a valid window handle for `WM_POWERBROADCAST` notifications;
        // unregistered cleanly in `Drop`.
        unsafe {
            if let Ok(h) = RegisterPowerSettingNotification(
                HANDLE(hwnd.0),
                &GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            ) {
                self.notify_handle = Some(h);
            }
        }
    }
}

impl Drop for BrightnessListener {
    fn drop(&mut self) {
        if let Some(h) = self.notify_handle.take() {
            // SAFETY: Paired with `RegisterPowerSettingNotification` above.
            unsafe {
                let _ = UnregisterPowerSettingNotification(h);
            }
        }
    }
}
