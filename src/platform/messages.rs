//! Centralized registry for all custom `WM_APP_*` window messages.
//! Keeping every ID here guarantees uniqueness and stays inside Win32's `WM_APP` range.

pub const WM_APP_VOLUME_CHANGED: u32 = 0x8001;
pub const WM_APP_MEDIA_CHANGED: u32 = 0x8002;
pub const WM_APP_POWER_CHANGED: u32 = 0x8003;
pub const WM_APP_CAPSLOCK_CHANGED: u32 = 0x8004;
pub const WM_APP_TODO_UPDATED: u32 = 0x8005;
pub const WM_APP_NOTIFICATION_ARRIVED: u32 = 0x8006;
pub const WM_APP_BRIGHTNESS_CHANGED: u32 = 0x8007;
pub const WM_APP_HEADPHONES_CHANGED: u32 = 0x8008;
pub const WM_APP_PRIVACY_CHANGED: u32 = 0x800A;
pub const WM_APP_NETWORK_CHANGED: u32 = 0x800B;
pub const WM_APP_TIME_TICK: u32 = 0x800E;
pub const WM_APP_CALENDAR_UPDATED: u32 = 0x800F;
pub const WM_APP_WEATHER_UPDATED: u32 = 0x8010;
pub const WM_APP_ASSISTANT_REPLY: u32 = 0x8015;
pub const WM_APP_DISPLAY_CURSOR_MOVED: u32 = 0x8016;
pub const WM_APP_SHELF_ITEM_READY: u32 = 0x8017;
pub const WM_APP_NETWORK_TOPOLOGY_CHANGED: u32 = 0x8018;
pub const WM_APP_MUSIC_STATUS: u32 = 0x8019;
pub const WM_APP_DOCK_SHELL_SYNC: u32 = 0x8025;
pub const WM_APP_GLASS_MENU_COMMAND: u32 = 0x8026;
pub const WM_APP_GLASS_MENU_DISMISS: u32 = 0x8027;
pub const WM_APP_TRAY_NETWORK_CHANGED: u32 = 0x8028;
pub const WM_APP_DOCK_SWITCHER_ACTIVATE: u32 = 0x8029;
pub const WM_APP_DOCK_SWITCHER_CLOSE_WIN: u32 = 0x802A;
pub const WM_APP_DOCK_SWITCHER_LEAVE: u32 = 0x802B;
pub const WM_APP_RELOCATE_SCALE: u32 = 0x802C;
pub const WM_APP_LUMINANCE_READY: u32 = 0x802D;
pub const WM_APP_AUDIO_DEVICE_CHANGED: u32 = 0x802E;
pub const WM_APP_MEDIA_VOLUME_CHANGED: u32 = 0x802F;
pub const WM_APP_UPDATE_STATUS: u32 = 0x8030;
pub const WM_APP_UPDATE_APPLY_QUIT: u32 = 0x8031;
pub const WM_APP_BACKDROP_STATE_CHANGED: u32 = 0x8032;
pub const WM_APP_TRAY_HIDDEN_STATE: u32 = 0x8033;
pub const WM_APP_WEATHER_PIN_RESULT: u32 = 0x8034;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_wm_app_ids_are_unique_and_in_app_range() {
        let ids = [
            WM_APP_VOLUME_CHANGED,
            WM_APP_MEDIA_CHANGED,
            WM_APP_POWER_CHANGED,
            WM_APP_CAPSLOCK_CHANGED,
            WM_APP_TODO_UPDATED,
            WM_APP_NOTIFICATION_ARRIVED,
            WM_APP_BRIGHTNESS_CHANGED,
            WM_APP_HEADPHONES_CHANGED,
            WM_APP_PRIVACY_CHANGED,
            WM_APP_NETWORK_CHANGED,
            WM_APP_TIME_TICK,
            WM_APP_CALENDAR_UPDATED,
            WM_APP_WEATHER_UPDATED,
            WM_APP_ASSISTANT_REPLY,
            WM_APP_DISPLAY_CURSOR_MOVED,
            WM_APP_SHELF_ITEM_READY,
            WM_APP_NETWORK_TOPOLOGY_CHANGED,
            WM_APP_MUSIC_STATUS,
            WM_APP_DOCK_SHELL_SYNC,
            WM_APP_GLASS_MENU_COMMAND,
            WM_APP_GLASS_MENU_DISMISS,
            WM_APP_TRAY_NETWORK_CHANGED,
            WM_APP_DOCK_SWITCHER_ACTIVATE,
            WM_APP_DOCK_SWITCHER_CLOSE_WIN,
            WM_APP_DOCK_SWITCHER_LEAVE,
            WM_APP_RELOCATE_SCALE,
            WM_APP_LUMINANCE_READY,
            WM_APP_AUDIO_DEVICE_CHANGED,
            WM_APP_MEDIA_VOLUME_CHANGED,
            WM_APP_UPDATE_STATUS,
            WM_APP_UPDATE_APPLY_QUIT,
            WM_APP_BACKDROP_STATE_CHANGED,
            WM_APP_TRAY_HIDDEN_STATE,
            WM_APP_WEATHER_PIN_RESULT,
        ];
        let mut seen = HashSet::new();
        for id in ids {
            assert!(
                (0x8000..=0xBFFF).contains(&id),
                "WM_APP ID 0x{id:04X} out of valid range"
            );
            assert!(seen.insert(id), "Duplicate WM_APP ID 0x{id:04X}");
        }
    }
}
