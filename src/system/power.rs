#![allow(dead_code)]

//! Event-Driven Power and Battery Source Listener
//! Uses RegisterPowerSettingNotification to receive WM_POWERBROADCAST on charger events,
//! and runs a lightweight background heartbeat thread to guarantee live battery updates.

use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::core::w;
use windows::System::Power::{EnergySaverStatus, PowerManager};
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, RegisterPowerSettingNotification, HPOWERNOTIFY, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD,
    REG_VALUE_TYPE,
};
pub use windows::Win32::System::SystemServices::{
    GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING, GUID_POWER_SAVING_STATUS,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, DEVICE_NOTIFY_WINDOW_HANDLE};

pub const WM_APP_POWER_CHANGED: u32 = 0x8003;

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
        unsafe {
            let handle_acdc = RegisterPowerSettingNotification(
                HANDLE(hwnd.0),
                &GUID_ACDC_POWER_SOURCE,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
            if let Ok(h) = handle_acdc {
                self.notify_acdc = Some(h);
                println!("[Power] Registered ACDC power setting notification.");
            }

            let handle_saver = RegisterPowerSettingNotification(
                HANDLE(hwnd.0),
                &GUID_POWER_SAVING_STATUS,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
            if let Ok(h) = handle_saver {
                self.notify_saver = Some(h);
                println!("[Power] Registered Energy Saver setting notification.");
            }

            let handle_bat = RegisterPowerSettingNotification(
                HANDLE(hwnd.0),
                &GUID_BATTERY_PERCENTAGE_REMAINING,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
            if let Ok(h) = handle_bat {
                self.notify_bat = Some(h);
                println!("[Power] Registered Battery Percentage setting notification.");
            }
        }

        // Background heartbeat: polls GetSystemPowerStatus every 1.5s to ensure live battery percentage
        // (Windows OS power notifications can be delayed or throttled by OEM power drivers)
        self.running.store(true, Ordering::SeqCst);
        let running = Arc::clone(&self.running);
        let hwnd_val = hwnd.0 as usize;

        thread::Builder::new()
            .name("power-monitor".to_string())
            .spawn(move || {
                let hwnd = HWND(hwnd_val as *mut _);
                let mut last_state = Self::query_power_status();

                while running.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(1500));
                    let cur_state = Self::query_power_status();
                    if cur_state != last_state {
                        last_state = cur_state;
                        unsafe {
                            let _ = PostMessageW(hwnd, WM_APP_POWER_CHANGED, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            })
            .expect("Failed to spawn power monitor thread");
    }

    pub fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }

    pub fn query_power_status() -> PowerState {
        let winrt_on = PowerManager::EnergySaverStatus()
            .map(|s| s == EnergySaverStatus::On)
            .unwrap_or(false);
        let reg_state = read_hklm_energy_saver_state();

        unsafe {
            let mut sps = SYSTEM_POWER_STATUS::default();
            if GetSystemPowerStatus(&mut sps).is_ok() {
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
}

pub(crate) fn combine_energy_saver_signals(
    sys_status_flag: u8,
    winrt_on: bool,
    reg_state: Option<u32>,
) -> bool {
    sys_status_flag == 1 || winrt_on || reg_state == Some(1)
}

fn read_hklm_energy_saver_state() -> Option<u32> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!("SYSTEM\\CurrentControlSet\\Control\\Power"),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut raw: u32 = 0;
        let mut byte_len = size_of::<u32>() as u32;
        let res = RegQueryValueExW(
            hkey,
            w!("EnergySaverState"),
            None,
            Some(&mut reg_type),
            Some(&mut raw as *mut u32 as *mut u8),
            Some(&mut byte_len),
        );
        let _ = RegCloseKey(hkey);
        if res == ERROR_SUCCESS && reg_type == REG_DWORD && byte_len == size_of::<u32>() as u32 {
            Some(raw)
        } else {
            None
        }
    }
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
