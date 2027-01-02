//! Event-driven power and battery source listener using `RegisterPowerSettingNotification`
//! paired with a lightweight 1.5s fallback heartbeat for OEM drivers that delay AC/DC notifications.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;
use windows::System::Power::{EnergySaverStatus, PowerManager};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, HPOWERNOTIFY, RegisterPowerSettingNotification, SYSTEM_POWER_STATUS,
    UnregisterPowerSettingNotification,
};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
pub use windows::Win32::System::SystemServices::{
    GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING, GUID_POWER_SAVING_STATUS,
};
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_WINDOW_HANDLE, PostMessageW};

use crate::platform::win32::read_reg_dword;

pub const WM_APP_POWER_CHANGED: u32 = crate::platform::messages::WM_APP_POWER_CHANGED;

pub struct PowerListener {
    notify_acdc: Option<HPOWERNOTIFY>,
    notify_saver: Option<HPOWERNOTIFY>,
    notify_bat: Option<HPOWERNOTIFY>,
    running: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerState {
    pub is_charging: bool,
    pub is_energy_saver: bool,
    pub battery_percent: u32,
    pub has_battery: bool,
}

impl PowerListener {
    pub fn new() -> Self {
        Self {
            notify_acdc: None,
            notify_saver: None,
            notify_bat: None,
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn start(&mut self, hwnd: HWND) {
        // SAFETY: Registers valid window handle for power setting notifications; dropped in `Drop`.
        unsafe {
            if self.notify_acdc.is_none() {
                if let Ok(h) = RegisterPowerSettingNotification(
                    HANDLE(hwnd.0),
                    &GUID_ACDC_POWER_SOURCE,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                ) {
                    self.notify_acdc = Some(h);
                }
            }
            if self.notify_saver.is_none() {
                if let Ok(h) = RegisterPowerSettingNotification(
                    HANDLE(hwnd.0),
                    &GUID_POWER_SAVING_STATUS,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                ) {
                    self.notify_saver = Some(h);
                }
            }
            if self.notify_bat.is_none() {
                if let Ok(h) = RegisterPowerSettingNotification(
                    HANDLE(hwnd.0),
                    &GUID_BATTERY_PERCENTAGE_REMAINING,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                ) {
                    self.notify_bat = Some(h);
                }
            }
        }

        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let running = Arc::clone(&self.running);
        let hwnd_val = hwnd.0 as usize;

        if thread::Builder::new()
            .name("power-monitor".to_string())
            .spawn(move || {
                let hwnd = HWND(hwnd_val as *mut _);
                let mut last_state = Self::query_power_status();

                while running.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(1500));
                    let cur_state = Self::query_power_status();
                    if cur_state != last_state {
                        last_state = cur_state;
                        // SAFETY: `PostMessageW` is thread-safe.
                        unsafe {
                            let _ = PostMessageW(hwnd, WM_APP_POWER_CHANGED, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            })
            .is_err()
        {
            self.running.store(false, Ordering::SeqCst);
        }
    }

    pub fn query_power_status() -> PowerState {
        let winrt_on = PowerManager::EnergySaverStatus()
            .map(|s| s == EnergySaverStatus::On)
            .unwrap_or(false);
        let reg_state = read_reg_dword(
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Power",
            "EnergySaverState",
        );

        let mut sps = SYSTEM_POWER_STATUS::default();
        // SAFETY: `sps` is valid stack storage for `GetSystemPowerStatus`.
        if unsafe { GetSystemPowerStatus(&mut sps).is_ok() } {
            let is_charging = sps.ACLineStatus == 1;
            let is_energy_saver =
                combine_energy_saver_signals(sps.SystemStatusFlag, winrt_on, reg_state);
            let battery_percent = if sps.BatteryLifePercent <= 100 {
                sps.BatteryLifePercent as u32
            } else {
                100
            };
            let has_battery = sps.BatteryFlag != 128 && sps.BatteryFlag != 255;
            PowerState {
                is_charging,
                is_energy_saver,
                battery_percent,
                has_battery,
            }
        } else {
            PowerState {
                is_charging: true,
                is_energy_saver: combine_energy_saver_signals(0, winrt_on, reg_state),
                battery_percent: 100,
                has_battery: false,
            }
        }
    }
}

impl Drop for PowerListener {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        for slot in [
            &mut self.notify_acdc,
            &mut self.notify_saver,
            &mut self.notify_bat,
        ] {
            if let Some(h) = slot.take() {
                // SAFETY: Paired with `RegisterPowerSettingNotification`.
                unsafe {
                    let _ = UnregisterPowerSettingNotification(h);
                }
            }
        }
    }
}

pub(crate) fn combine_energy_saver_signals(
    sys_status_flag: u8,
    winrt_on: bool,
    reg_state: Option<u32>,
) -> bool {
    sys_status_flag == 1 || winrt_on || reg_state == Some(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_official_power_setting_guids() {
        assert_eq!(
            GUID_POWER_SAVING_STATUS,
            windows::core::GUID::from_u128(0xe00958c0_c213_4ace_ac77_fecced2eeea5)
        );
        assert_eq!(
            GUID_ACDC_POWER_SOURCE,
            windows::core::GUID::from_u128(0x5d3e9a59_e9d5_4b00_a6bd_ff34ff516548)
        );
    }

    #[test]
    fn test_combine_energy_saver_signals() {
        assert!(!combine_energy_saver_signals(0, false, None));
        assert!(!combine_energy_saver_signals(0, false, Some(0)));
        assert!(!combine_energy_saver_signals(0, false, Some(2)));
        assert!(combine_energy_saver_signals(1, false, None));
        assert!(combine_energy_saver_signals(0, true, None));
        assert!(combine_energy_saver_signals(0, false, Some(1)));
        assert!(combine_energy_saver_signals(1, true, Some(1)));
    }
}
