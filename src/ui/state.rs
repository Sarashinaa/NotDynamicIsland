//! UI State Management for the Dynamic Island
//! Implements exact designs from follow_this_design (Resting, Closed, Music, Lyrics, Shelf, To-do, Notifications)

use std::time::Instant;
use crate::physics::Spring;
use crate::system::calendar::CalendarManager;
use crate::system::media::MediaTrackInfo;
use crate::system::network::NetworkSpeed;
use crate::system::privacy::PrivacyStatus;
use crate::system::shelf::FileShelf;
use crate::system::timer::FocusTimer;
use crate::system::todo::TodoList;
use crate::system::updater::UpdateCardState;
use crate::system::weather::WeatherInfo;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExpandedPage {
    Music = 0,
    Weather = 1,
    Shelf = 2,
    Calendar = 3,
    ToDo = 4,
    Tools = 5,
    Timer = 6,
    Assistant = 7,
}

impl ExpandedPage {
    pub fn to_index(&self) -> usize {
        *self as usize
    }

    pub fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Music,
            1 => Self::Weather,
            2 => Self::Shelf,
            3 => Self::Calendar,
            4 => Self::ToDo,
            5 => Self::Tools,
            6 => Self::Timer,
            _ => Self::Assistant,
        }
    }

    #[allow(dead_code)]
    pub fn next(&self) -> Self {
        match self {
            Self::Music => Self::Weather,
            Self::Weather => Self::Shelf,
            Self::Shelf => Self::Calendar,
            Self::Calendar => Self::ToDo,
            Self::ToDo => Self::Tools,
            Self::Tools => Self::Timer,
            Self::Timer => Self::Assistant,
            Self::Assistant => Self::Music,
        }
    }

    #[allow(dead_code)]
    pub fn prev(&self) -> Self {
        match self {
            Self::Music => Self::Assistant,
            Self::Weather => Self::Music,
            Self::Shelf => Self::Weather,
            Self::Calendar => Self::Shelf,
            Self::ToDo => Self::Calendar,
            Self::Tools => Self::ToDo,
            Self::Timer => Self::Tools,
            Self::Assistant => Self::Timer,
        }
    }

    #[allow(dead_code)]
    pub fn index(&self) -> usize {
        *self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardKind {
    Text,
    File,
    Screenshot,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NotificationKind {
    Charging { percent: u32 },
    ChargerDisconnected { percent: u32 },
    Brightness { level: u32 },
    Headphones { name: String, battery: u32, connected: bool },
    Volume { level: u32, muted: bool },
    CapsLock { enabled: bool },
    Banner { app_name: String, title: String, message: String },
    ColorPicked { hex: String, rgb: String },
    PrivacyAlert { is_camera: bool, app_name: String },
    TimerCompleted { message: String },
    ClipboardCopied { preview: String, item_count: usize, kind: ClipboardKind },
}

#[derive(Clone, Debug, PartialEq)]
pub enum IslandMode {
    Resting,                              // resting.png: robot eyes
    Closed,                               // closed.png: battery + time + sound wave
    Expanded(ExpandedPage),               // music.png / shelf.png / to-do.png
    Lyrics,                               // lyrics.png: side-by-side player & synced lyrics
    Notification(NotificationKind),       // charging.png / headphones.png / volume / capslock / banner
    Update(UpdateCardState),              // in-island Liquid Glass updater card with live progress
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActiveCallInfo {
    pub is_active: bool,
    pub is_video: bool,
    pub app_name: String,
    pub duration_secs: u32,
    pub duration_accum: f32,
}

impl ActiveCallInfo {
    pub fn format_duration(&self) -> String {
        let mins = self.duration_secs / 60;
        let secs = self.duration_secs % 60;
        format!("{:02}:{:02}", mins, secs)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlassTheme {
    DarkObsidian, // Moon 🌙: Apple Dark Liquid Glass
    FrostedLight, // Sun ☀️: Apple Light Frosted Glass
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IslandShape {
    TopNotch,     // Nempel bezel layar atas (y = 0.0)
    FloatingPill, // Kapsul melayang dengan celah dari bezel (y = 8.0)
}

#[derive(Clone, Debug)]
pub struct SubNotification {
    pub kind: NotificationKind,
    pub timeout_at: Instant,
    pub is_dismissing: bool,
}

pub struct IslandState {
    pub mode: IslandMode,
    pub previous_mode: IslandMode,
    pub shape: IslandShape,
    pub timeout_at: Option<Instant>,
    pub sub_notification: Option<SubNotification>,
    pub sub_notif_spring: Spring,
    pub unhover_deadline: Option<Instant>,
    pub active_page: ExpandedPage,
    pub media_info: MediaTrackInfo,
    pub shelf: FileShelf,
    pub todo: TodoList,
    pub active_call: ActiveCallInfo,
    pub is_hovered: bool,
    pub battery_percent: u32,
    pub is_charging: bool,
    pub is_energy_saver: bool,
    pub brightness_level: u32,
    pub has_initialized_brightness: bool,
    pub volume_level: f32,
    pub is_muted: bool,
    pub media_app_volume: f32,
    pub media_app_muted: bool,
    pub media_app_vol_available: bool,
    pub is_dragging_media_volume: bool,
    pub drag_media_volume: Option<f32>,
    pub caps_lock: bool,
    pub anim_time: f32,
    pub media_progress_accum: f32,
    pub playback_anchor_pos: f64,
    pub playback_anchor_time: Instant,
    pub playback_rate: f64,
    pub playback_clock_track_key: String,
    negative_drift_streak: u8,
    pub is_dragging_slider: bool,
    pub drag_seek_secs: Option<u32>,
    pub wheel_accum: i32,
    pub vwheel_accum: i32,
    pub lyrics_scroll_y: f32,
    pub lyrics_manual_scroll: f32,
    pub lyrics_manual_until: Option<Instant>,
    pub show_resting_lyrics: bool,
    pub resting_lyrics_version: u64,
    pub resting_lyric_idx: Option<usize>,
    pub resting_lyric_text: String,
    pub resting_lyric_target_w: f32,
    pub resting_lyric_last_shrink: Option<Instant>,
    pub resting_lyric_fade: Spring,
    pub update_progress_spring: Spring,
    pub pending_shelf_drag: Option<(usize, f32, f32)>,
    pub is_external_drag_over: bool,
    pub shelf_drop_hover_spring: Spring,
    pub shelf_drop_flash_spring: Spring,
    pub dragging_shelf_index: Option<usize>,
    pub shelf_drag_out_spring: Spring,
    pub privacy: PrivacyStatus,
    pub focus_timer: FocusTimer,
    pub calendar: CalendarManager,
    pub network_speed: NetworkSpeed,
    pub weather: WeatherInfo,
    pub weather_is_manual: bool,
    pub weather_city_input: crate::ui::text_input::TextInput,
    pub weather_city_input_active: bool,
    pub weather_city_searching: bool,
    pub weather_city_error: Option<String>,
    pub assistant: crate::system::assistant::AssistantState,
    pub is_color_picker_active: bool,
    pub show_romaji: bool,
    pub glass_theme: GlassTheme,
    pub theme_spring: Spring,
    pub dock_pos: Spring,
    pub is_pinned_open: bool,
    #[allow(dead_code)]
    pub recording_start_time: Option<Instant>,
}

impl IslandState {
    pub fn new() -> Self {
        let (bat, chg, saver) = query_battery_status();
        let saved_theme = Self::load_saved_glass_theme();
        let saved_shape = Self::load_saved_shape();
        let saved_resting_lyrics = Self::load_saved_resting_lyrics();
        let initial_theme_val = match saved_theme {
            GlassTheme::DarkObsidian => 1.0,
            GlassTheme::FrostedLight => 0.0,
        };
        let theme_spring = Spring::new(initial_theme_val, 280.0, 24.0, 1.0);
        let sub_notif_spring = Spring::new(0.0, 320.0, 24.0, 1.0);
        let dock_pos = Spring::new(0.0, 260.0, 24.0, 1.0);
        let resting_lyric_fade = Spring::new(1.0, 320.0, 26.0, 1.0);
        let update_progress_spring = Spring::new(0.0, 260.0, 26.0, 1.0);
        let shelf_drop_hover_spring = Spring::new(0.0, 380.0, 26.0, 1.0);
        let shelf_drop_flash_spring = Spring::new(0.0, 240.0, 20.0, 1.0);
        let shelf_drag_out_spring = Spring::new(0.0, 360.0, 26.0, 1.0);
        Self {
            mode: IslandMode::Resting,
            previous_mode: IslandMode::Resting,
            shape: saved_shape,
            timeout_at: None,
            sub_notification: None,
            sub_notif_spring,
            dock_pos,
            unhover_deadline: None,
            active_page: ExpandedPage::Music,
            media_info: MediaTrackInfo::default(),
            shelf: FileShelf::new(),
            todo: TodoList::new(),
            is_hovered: false,
            battery_percent: bat,
            is_charging: chg,
            is_energy_saver: saver,
            brightness_level: 50,
            has_initialized_brightness: false,
            volume_level: 50.0,
            is_muted: false,
            media_app_volume: 100.0,
            media_app_muted: false,
            media_app_vol_available: false,
            is_dragging_media_volume: false,
            drag_media_volume: None,
            caps_lock: false,
            anim_time: 0.0,
            media_progress_accum: 0.0,
            playback_anchor_pos: 0.0,
            playback_anchor_time: Instant::now(),
            playback_rate: 1.0,
            playback_clock_track_key: String::new(),
            negative_drift_streak: 0,
            is_dragging_slider: false,
            drag_seek_secs: None,
            wheel_accum: 0,
            vwheel_accum: 0,
            lyrics_scroll_y: 0.0,
            lyrics_manual_scroll: 0.0,
            lyrics_manual_until: None,
            show_resting_lyrics: saved_resting_lyrics,
            resting_lyrics_version: 0,
            resting_lyric_idx: None,
            resting_lyric_text: String::new(),
            resting_lyric_target_w: 256.0,
            resting_lyric_last_shrink: None,
            resting_lyric_fade,
            update_progress_spring,
            pending_shelf_drag: None,
            is_external_drag_over: false,
            shelf_drop_hover_spring,
            shelf_drop_flash_spring,
            dragging_shelf_index: None,
            shelf_drag_out_spring,
            privacy: PrivacyStatus::default(),
            focus_timer: FocusTimer::new(),
            calendar: CalendarManager::new(),
            network_speed: NetworkSpeed::default(),
            weather: WeatherInfo::default(),
            weather_is_manual: false,
            weather_city_input: crate::ui::text_input::TextInput::new(80),
            weather_city_input_active: false,
            weather_city_searching: false,
            weather_city_error: None,
            assistant: crate::system::assistant::AssistantState::default(),
            is_color_picker_active: false,
            show_romaji: true,
            glass_theme: saved_theme,
            theme_spring,
            is_pinned_open: false,
            recording_start_time: None,
            active_call: ActiveCallInfo::default(),
        }
    }

    fn get_theme_path() -> std::path::PathBuf {
        let app_data = std::env::var("APPDATA").unwrap_or_default();
        if !app_data.is_empty() {
            let p = std::path::PathBuf::from(app_data).join("NotDynamicIsland");
            let _ = std::fs::create_dir_all(&p);
            p.join("glass_theme.txt")
        } else {
            std::path::PathBuf::from("glass_theme.txt")
        }
    }

    fn load_saved_glass_theme() -> GlassTheme {
        let content = std::fs::read_to_string(Self::get_theme_path()).ok();
        parse_saved_glass_theme(content.as_deref())
    }

    #[inline]
    pub fn is_light_theme(&self) -> bool {
        self.theme_spring.current < 0.5
    }

    pub fn toggle_glass_theme(&mut self) {
        self.glass_theme = match self.glass_theme {
            GlassTheme::DarkObsidian => GlassTheme::FrostedLight,
            GlassTheme::FrostedLight => GlassTheme::DarkObsidian,
        };
        let target = match self.glass_theme {
            GlassTheme::DarkObsidian => 1.0,
            GlassTheme::FrostedLight => 0.0,
        };
        self.theme_spring.set_target(target);
        let val = match self.glass_theme {
            GlassTheme::DarkObsidian => "dark",
            GlassTheme::FrostedLight => "frosted",
        };
        let _ = std::fs::write(Self::get_theme_path(), val);
    }

    fn get_shape_path() -> std::path::PathBuf {
        let app_data = std::env::var("APPDATA").unwrap_or_default();
        if !app_data.is_empty() {
            let p = std::path::PathBuf::from(app_data).join("NotDynamicIsland");
            let _ = std::fs::create_dir_all(&p);
            p.join("island_shape.txt")
        } else {
            std::path::PathBuf::from("island_shape.txt")
        }
    }

    fn load_saved_shape() -> IslandShape {
        let content = std::fs::read_to_string(Self::get_shape_path()).ok();
        parse_saved_shape(content.as_deref())
    }

    pub fn set_shape(&mut self, shape: IslandShape) {
        self.shape = shape;
        let val = match shape {
            IslandShape::TopNotch => "notch",
            IslandShape::FloatingPill => "pill",
        };
        let _ = std::fs::write(Self::get_shape_path(), val);
    }

    fn get_resting_lyrics_path() -> std::path::PathBuf {
        let app_data = std::env::var("APPDATA").unwrap_or_default();
        if !app_data.is_empty() {
            let p = std::path::PathBuf::from(app_data).join("NotDynamicIsland");
            let _ = std::fs::create_dir_all(&p);
            p.join("resting_lyrics.txt")
        } else {
            std::path::PathBuf::from("resting_lyrics.txt")
        }
    }

    fn load_saved_resting_lyrics() -> bool {
        let content = std::fs::read_to_string(Self::get_resting_lyrics_path()).ok();
        parse_resting_lyrics_pref(content.as_deref())
    }

    pub fn toggle_resting_lyrics(&mut self) {
        self.show_resting_lyrics = !self.show_resting_lyrics;
        if !self.show_resting_lyrics {
            self.reset_resting_lyrics();
        }
        let val = if self.show_resting_lyrics { "on" } else { "off" };
        let _ = std::fs::write(Self::get_resting_lyrics_path(), val);
    }

    pub fn reset_resting_lyrics(&mut self) {
        self.resting_lyrics_version = 0;
        self.resting_lyric_idx = None;
        self.resting_lyric_text.clear();
        self.resting_lyric_target_w = 256.0;
        self.resting_lyric_last_shrink = None;
    }

    pub fn set_call_active(&mut self, active: bool, is_video: bool, app_name: String) {
        if active {
            if !self.active_call.is_active || self.active_call.app_name != app_name {
                self.active_call.duration_secs = 0;
                self.active_call.duration_accum = 0.0;
            }
            self.active_call.is_active = true;
            self.active_call.is_video = is_video;
            self.active_call.app_name = if app_name.is_empty() { "Call".to_string() } else { app_name };
            if !self.media_info.is_playing
                && (self.mode == IslandMode::Resting || self.mode == IslandMode::Closed)
            {
                self.mode = IslandMode::Resting;
            }
        } else {
            self.active_call.is_active = false;
            self.active_call.duration_secs = 0;
            self.active_call.duration_accum = 0.0;
        }
    }

    pub fn get_current_playback_time(&self) -> f32 {
        if self.is_dragging_slider {
            if let Some(s) = self.drag_seek_secs {
                return s as f32;
            }
        }
        if !self.media_info.is_playing || !self.media_info.has_media {
            return self.playback_anchor_pos.max(0.0) as f32;
        }
        let elapsed = self.playback_anchor_time.elapsed().as_secs_f64();
        let rate = self.playback_rate.clamp(0.25, 4.0);
        let est = self.playback_anchor_pos + elapsed * rate;
        let dur = if self.media_info.duration_f64 > 0.0 {
            self.media_info.duration_f64
        } else {
            self.media_info.duration_secs as f64
        };
        if dur > 0.0 {
            est.clamp(0.0, dur) as f32
        } else {
            est.max(0.0) as f32
        }
    }

    pub fn seek_clock(&mut self, pos_secs: f64) {
        let clamped = pos_secs.max(0.0);
        self.playback_anchor_pos = clamped;
        self.playback_anchor_time = Instant::now();
        self.media_progress_accum = 0.0;
        self.negative_drift_streak = 0;
        self.media_info.position_f64 = clamped;
        self.media_info.position_secs = clamped.floor() as u32;
    }

    pub fn scroll_lyrics(&mut self, delta: f32) {
        // Delta > 0: scroll up/backward in lyrics; Delta < 0: scroll down/forward
        self.lyrics_manual_scroll -= delta * 0.22;
        self.lyrics_manual_until = Some(Instant::now() + std::time::Duration::from_millis(3500));
    }

    pub fn reset_lyrics_manual_scroll(&mut self) {
        self.lyrics_manual_scroll = 0.0;
        self.lyrics_manual_until = None;
    }

    /// Mouse entered island bounds: automatically expands to current active page
    pub fn on_mouse_enter(&mut self) {
        self.is_hovered = true;
        self.unhover_deadline = None;

        match self.mode {
            IslandMode::Resting | IslandMode::Closed => {
                // Keep active_page in 100% sync with displayed page
                self.mode = IslandMode::Expanded(self.active_page);
            }
            _ => {}
        }
    }

    /// Mouse left island bounds: set grace period before collapsing to Resting or Closed (unless pinned open by shortcut)
    pub fn on_mouse_leave(&mut self) {
        self.is_hovered = false;
        if !self.is_pinned_open {
            // Grace period of 1.0 second before collapsing
            self.unhover_deadline = Some(Instant::now() + std::time::Duration::from_millis(1000));
        }
    }

    pub fn cycle_page(&mut self, forward: bool) {
        self.navigate_page_clamped(forward);
    }

    /// User requirement: Clamped navigation so gesture/scrollwheel stops at the ends ("mentok")
    pub fn navigate_page_clamped(&mut self, forward: bool) {
        self.todo.cancel_input();
        self.calendar.cancel_input();
        self.cancel_weather_city_input();
        let target = match self.active_page {
            ExpandedPage::Music => {
                if forward {
                    ExpandedPage::Weather
                } else {
                    ExpandedPage::Music
                }
            }
            ExpandedPage::Weather => {
                if forward {
                    ExpandedPage::Shelf
                } else {
                    ExpandedPage::Music
                }
            }
            ExpandedPage::Shelf => {
                if forward {
                    ExpandedPage::Calendar
                } else {
                    ExpandedPage::Weather
                }
            }
            ExpandedPage::Calendar => {
                if forward {
                    ExpandedPage::ToDo
                } else {
                    ExpandedPage::Shelf
                }
            }
            ExpandedPage::ToDo => {
                if forward {
                    ExpandedPage::Tools
                } else {
                    ExpandedPage::Calendar
                }
            }
            ExpandedPage::Tools => {
                if forward {
                    ExpandedPage::Timer
                } else {
                    ExpandedPage::ToDo
                }
            }
            ExpandedPage::Timer => {
                if forward {
                    ExpandedPage::Assistant
                } else {
                    ExpandedPage::Tools
                }
            }
            ExpandedPage::Assistant => {
                if forward {
                    ExpandedPage::Assistant // mentok kanan
                } else {
                    ExpandedPage::Timer
                }
            }
        };
        if target != self.active_page {
            self.select_page(target);
        }
    }

    pub fn select_page(&mut self, page: ExpandedPage) {
        self.todo.cancel_input();
        self.calendar.cancel_input();
        self.cancel_weather_city_input();
        self.active_page = page;
        self.mode = IslandMode::Expanded(page);
        self.dock_pos.set_target(page.to_index() as f32);
    }

    pub fn toggle_lyrics(&mut self) {
        match self.mode {
            IslandMode::Lyrics => {
                self.mode = IslandMode::Expanded(ExpandedPage::Music);
                self.dock_pos.set_target(ExpandedPage::Music.to_index() as f32);
            }
            _ => {
                self.active_page = ExpandedPage::Music;
                self.mode = IslandMode::Lyrics;
                self.dock_pos.set_target(ExpandedPage::Music.to_index() as f32);
            }
        }
    }

    pub fn set_power_status(&mut self, is_charging: bool, is_energy_saver: bool, percent: u32) {
        let prev_charging = self.is_charging;
        self.is_charging = is_charging;
        self.is_energy_saver = is_energy_saver;
        self.battery_percent = percent;

        if is_charging && !prev_charging {
            self.show_notification(NotificationKind::Charging { percent }, 3000);
        } else if !is_charging && prev_charging {
            self.show_notification(NotificationKind::ChargerDisconnected { percent }, 3000);
        }
    }

    #[allow(dead_code)]
    pub fn set_charging(&mut self, is_charging: bool, percent: u32) {
        self.set_power_status(is_charging, self.is_energy_saver, percent);
    }

    pub fn set_brightness(&mut self, level: u32) {
        self.brightness_level = level;
        self.show_notification(NotificationKind::Brightness { level }, 2400);
    }

    pub fn show_banner(&mut self, app_name: String, title: String, message: String) {
        self.show_notification(NotificationKind::Banner { app_name, title, message }, 4000);
    }

    pub fn set_headphones(&mut self, name: String, battery: u32, connected: bool) {
        self.show_notification(NotificationKind::Headphones { name, battery, connected }, 3400);
    }

    pub fn set_volume(&mut self, level: u32, muted: bool) {
        let clamped = level.min(100);
        self.volume_level = clamped as f32;
        self.is_muted = muted;
        self.show_notification(NotificationKind::Volume { level: clamped, muted }, 2400);
    }

    pub fn sync_volume_silent(&mut self, level: u32, muted: bool) -> bool {
        let clamped = level.min(100);
        if (self.volume_level.round() as u32) == clamped && self.is_muted == muted {
            return false;
        }
        self.volume_level = clamped as f32;
        self.is_muted = muted;
        true
    }

    pub fn set_caps_lock(&mut self, enabled: bool) {
        self.caps_lock = enabled;
        self.show_notification(NotificationKind::CapsLock { enabled }, 2000);
    }

    #[allow(dead_code)]
    pub fn show_privacy_alert(&mut self, is_camera: bool, app_name: String) {
        self.show_notification(NotificationKind::PrivacyAlert { is_camera, app_name }, 3200);
    }

    #[allow(dead_code)]
    pub fn show_timer_completed(&mut self, message: String) {
        self.show_notification(NotificationKind::TimerCompleted { message }, 5000);
    }

    #[allow(dead_code)]
    pub fn show_color_picked(&mut self, hex: String, rgb: String) {
        self.show_notification(NotificationKind::ColorPicked { hex, rgb }, 3500);
    }

    pub fn show_clipboard_pulse(&mut self, preview: String, item_count: usize, kind: ClipboardKind) {
        self.show_notification(
            NotificationKind::ClipboardCopied {
                preview,
                item_count,
                kind,
            },
            1600,
        );
    }

    pub fn show_notification(&mut self, notif: NotificationKind, duration_ms: u64) {
        let is_user_interacting = self.is_hovered
            || matches!(
                self.mode,
                IslandMode::Expanded(_) | IslandMode::Lyrics | IslandMode::Update(_)
            );

        if is_user_interacting {
            // When user is interacting with the expanded island, float notification underneath as an animated pill!
            self.sub_notification = Some(SubNotification {
                kind: notif,
                timeout_at: Instant::now() + std::time::Duration::from_millis(duration_ms),
                is_dismissing: false,
            });
            self.sub_notif_spring.snap_to(0.0);
            self.sub_notif_spring.set_target(1.0);
        } else {
            if !matches!(self.mode, IslandMode::Notification(_)) {
                self.previous_mode = self.mode.clone();
            }
            self.mode = IslandMode::Notification(notif);
            self.timeout_at = Some(Instant::now() + std::time::Duration::from_millis(duration_ms));
        }
    }

    pub fn dismiss_sub_notification(&mut self) {
        if let Some(sub) = &mut self.sub_notification {
            sub.is_dismissing = true;
            self.sub_notif_spring.set_target(0.0);
        }
    }

    pub fn show_update_card(&mut self, card: UpdateCardState) {
        self.timeout_at = None;
        self.unhover_deadline = None;
        self.dismiss_sub_notification();

        match &card {
            UpdateCardState::Available { .. } => {
                self.update_progress_spring.snap_to(0.0);
            }
            UpdateCardState::Downloading { percent, .. } => {
                let t = (*percent as f32 / 100.0).clamp(0.0, 1.0);
                if matches!(self.mode, IslandMode::Update(UpdateCardState::Downloading { .. })) {
                    self.update_progress_spring.set_target(t);
                } else {
                    self.update_progress_spring.snap_to(t);
                }
            }
            UpdateCardState::Verifying { .. } | UpdateCardState::Installing { .. } => {
                self.update_progress_spring.set_target(1.0);
            }
            UpdateCardState::Failed { .. } => {}
        }

        if !matches!(self.mode, IslandMode::Update(_) | IslandMode::Notification(_)) {
            self.previous_mode = self.mode.clone();
        }
        self.mode = IslandMode::Update(card);
    }

    pub fn dismiss_update_card(&mut self) {
        if !matches!(self.mode, IslandMode::Update(_)) {
            return;
        }
        self.timeout_at = None;
        self.unhover_deadline = None;
        self.is_pinned_open = false;
        if self.media_info.is_playing {
            self.mode = IslandMode::Closed;
        } else {
            self.mode = IslandMode::Resting;
        }
    }

    pub fn restore_previous_mode(&mut self) {
        self.timeout_at = None;
        if self.is_hovered {
            self.mode = IslandMode::Expanded(self.active_page);
        } else if self.media_info.is_playing {
            self.mode = IslandMode::Closed;
        } else {
            self.mode = IslandMode::Resting;
        }
    }

    pub fn update_media(&mut self, info: MediaTrackInfo) {
        let was_playing = self.media_info.is_playing;
        let is_now_playing = info.is_playing;
        let had_media = self.media_info.has_media;
        let has_media_now = info.has_media;

        let new_key = format!("{}\x1f{}", info.title, info.artist);
        let track_changed = new_key != self.playback_clock_track_key || (!had_media && has_media_now);
        let reported_pos = if info.position_f64 > 0.0 {
            info.position_f64
        } else {
            info.position_secs as f64
        };
        let cur_est = self.get_current_playback_time() as f64;
        self.playback_rate = if info.playback_rate > 0.0 {
            info.playback_rate.clamp(0.25, 4.0)
        } else {
            1.0
        };

        if track_changed {
            self.playback_clock_track_key = new_key;
            self.playback_anchor_pos = reported_pos.max(0.0);
            self.playback_anchor_time = Instant::now();
            self.media_progress_accum = 0.0;
            self.negative_drift_streak = 0;
            self.lyrics_manual_scroll = 0.0;
            self.lyrics_manual_until = None;
            self.reset_resting_lyrics();
        } else if !is_now_playing {
            let drift = (reported_pos - cur_est).abs();
            self.playback_anchor_pos = if drift > 1.8 || (!was_playing && drift > 0.6) {
                reported_pos.max(0.0)
            } else {
                cur_est.max(0.0)
            };
            self.playback_anchor_time = Instant::now();
            self.media_progress_accum = 0.0;
            self.negative_drift_streak = 0;
        } else if !was_playing {
            // Resumed from pause: accept authoritative player timestamp symmetrically on meaningful diff
            let drift = (reported_pos - cur_est).abs();
            self.playback_anchor_pos = if drift > 0.35 {
                reported_pos.max(0.0)
            } else {
                cur_est.max(0.0)
            };
            self.playback_anchor_time = Instant::now();
            self.media_progress_accum = 0.0;
            self.negative_drift_streak = 0;
        } else {
            // Continuously playing same track: ignore single-sample polling jitter while correcting
            // persistent backward lead (e.g. startup buffering) or large seeks.
            let drift = reported_pos - cur_est;
            if drift.abs() > 1.8 {
                // Genuine user seek (forward jump or rewind >= ~2s)
                self.playback_anchor_pos = reported_pos.max(0.0);
                self.playback_anchor_time = Instant::now();
                self.media_progress_accum = 0.0;
                self.negative_drift_streak = 0;
            } else if drift > 0.45 {
                // Gently catch up forward without skipping large chunks
                self.playback_anchor_pos = (cur_est + drift * 0.4).max(0.0);
                self.playback_anchor_time = Instant::now();
                self.media_progress_accum = 0.0;
                self.negative_drift_streak = 0;
            } else if drift <= -0.95 {
                // Player timeline lags significantly behind our estimate -> pull back immediately
                self.playback_anchor_pos = reported_pos.max(0.0);
                self.playback_anchor_time = Instant::now();
                self.media_progress_accum = 0.0;
                self.negative_drift_streak = 0;
            } else if drift < -0.35 {
                if self.negative_drift_streak >= 1 {
                    self.playback_anchor_pos = (cur_est + drift * 0.65).max(0.0);
                    self.playback_anchor_time = Instant::now();
                    self.media_progress_accum = 0.0;
                    self.negative_drift_streak = 0;
                } else {
                    self.negative_drift_streak = 1;
                }
            } else {
                self.negative_drift_streak = 0;
            }
        }

        self.media_info = info;

        // If media just started playing and island is in Resting, switch to Closed (or brief notification)
        if (!was_playing || !had_media) && is_now_playing {
            if self.mode == IslandMode::Resting {
                self.mode = IslandMode::Closed;
            }
        } else if (!has_media_now || (!is_now_playing && self.active_call.is_active))
            && self.mode == IslandMode::Closed
        {
            self.mode = IslandMode::Resting;
        }
    }

    pub fn start_weather_city_input(&mut self) {
        self.todo.cancel_input();
        self.calendar.cancel_input();
        self.assistant.is_input_active = false;
        self.weather_city_input.clear();
        self.weather_city_input_active = true;
        self.weather_city_searching = false;
        self.weather_city_error = None;
    }

    pub fn cancel_weather_city_input(&mut self) {
        self.weather_city_input_active = false;
        self.weather_city_searching = false;
        self.weather_city_error = None;
        self.weather_city_input.clear();
    }

    pub fn check_timeouts(&mut self) -> bool {
        let now = Instant::now();
        let mut woke = false;

        // Always allow transient Assistant action confirmations to auto-reset even when pinned open or typing
        if self.assistant.check_status_reset(now) {
            woke = true;
        }

        // Decay Shelf drop-accepted flash rim pulse smoothly after peaking
        if self.shelf_drop_flash_spring.target > 0.5 && self.shelf_drop_flash_spring.current >= 0.85 {
            self.shelf_drop_flash_spring.set_target(0.0);
            woke = true;
        }

        // While user is actively typing, dragging slider, dragging files over/out of Shelf, or island is pinned open by hotkey, pause unhover collapse
        if self.todo.is_input_active
            || self.calendar.is_input_active
            || self.weather_city_input_active
            || self.weather_city_searching
            || self.assistant.is_input_active
            || self.is_dragging_slider
            || self.is_external_drag_over
            || self.dragging_shelf_index.is_some()
            || self.is_pinned_open
        {
            return woke;
        }

        // 0. Check under-island sub-notification timeout
        if let Some(sub) = &mut self.sub_notification {
            if now >= sub.timeout_at && !sub.is_dismissing {
                sub.is_dismissing = true;
                self.sub_notif_spring.set_target(0.0);
                woke = true;
            }
        }
        if let Some(sub) = &self.sub_notification {
            if sub.is_dismissing && self.sub_notif_spring.current <= 0.02 && self.sub_notif_spring.velocity.abs() < 0.05 {
                self.sub_notification = None;
                woke = true;
            }
        }

        // 1. Check transient notification timeout
        if let Some(deadline) = self.timeout_at {
            if now >= deadline {
                self.timeout_at = None;
                // Return to appropriate background state
                if self.is_hovered {
                    self.mode = IslandMode::Expanded(self.active_page);
                } else if self.media_info.is_playing {
                    self.mode = IslandMode::Closed;
                } else {
                    self.mode = IslandMode::Resting;
                }
                return true;
            }
        }

        // 2. Check unhover collapse deadline (never auto-collapse in Video mode so user can watch without interruption!)
        if let Some(deadline) = self.unhover_deadline {
            if !self.is_hovered && now >= deadline {
                self.unhover_deadline = None;
                if matches!(self.mode, IslandMode::Expanded(_) | IslandMode::Lyrics) {
                    if self.media_info.is_playing {
                        self.mode = IslandMode::Closed;
                    } else {
                        self.mode = IslandMode::Resting;
                    }
                    return true;
                }
            }
        }

        woke
    }
}

fn query_battery_status() -> (u32, bool, bool) {
    let ps = crate::system::power::PowerListener::query_power_status();
    (ps.battery_percent, ps.is_charging, ps.is_energy_saver)
}

pub(crate) fn parse_saved_glass_theme(content: Option<&str>) -> GlassTheme {
    if let Some(raw) = content {
        let t = raw.trim();
        if t.eq_ignore_ascii_case("dark") || t.eq_ignore_ascii_case("obsidian") {
            return GlassTheme::DarkObsidian;
        }
    }
    GlassTheme::FrostedLight
}

pub(crate) fn parse_saved_shape(content: Option<&str>) -> IslandShape {
    if let Some(raw) = content {
        let t = raw.trim();
        if t.eq_ignore_ascii_case("notch")
            || t.eq_ignore_ascii_case("top")
            || t.eq_ignore_ascii_case("topnotch")
        {
            return IslandShape::TopNotch;
        }
    }
    IslandShape::FloatingPill
}

pub(crate) fn parse_resting_lyrics_pref(content: Option<&str>) -> bool {
    if let Some(raw) = content {
        let t = raw.trim();
        if t.eq_ignore_ascii_case("off")
            || t.eq_ignore_ascii_case("false")
            || t == "0"
            || t.eq_ignore_ascii_case("no")
        {
            return false;
        }
    }
    true
}

/// Computes target pill width for live resting lyrics with hysteresis so small line-length
/// differences do not constantly resize the notch, while never truncating lines that can fit.
pub fn compute_resting_lyric_width(current_w: f32, text_w: f32, max_pill_w: f32, can_shrink: bool) -> f32 {
    let base_w = 256.0_f32;
    let clamped_max = max_pill_w.max(base_w);
    // Inner text budget in layout.rs is (pill_w - 76px); reserve 88px (12px breathing pad) when growing.
    let desired = (text_w + 88.0).clamp(base_w, clamped_max);
    let cur = current_w.clamp(base_w, clamped_max);

    // Never truncate a line that can fit by growing: expand immediately whenever text_w exceeds
    // the comfortable inner text budget (cur - 78.0), while keeping shrink hysteresis calm.
    if (text_w > cur - 78.0 && desired > cur) || desired > cur + 14.0 {
        desired
    } else if can_shrink && (cur - desired) > 44.0 {
        desired
    } else {
        cur
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_shape_and_theme_for_fresh_install() {
        assert_eq!(parse_saved_shape(None), IslandShape::FloatingPill);
        assert_eq!(parse_saved_shape(Some("")), IslandShape::FloatingPill);
        assert_eq!(parse_saved_shape(Some("pill")), IslandShape::FloatingPill);
        assert_eq!(parse_saved_shape(Some("floating")), IslandShape::FloatingPill);
        assert_eq!(parse_saved_shape(Some("notch")), IslandShape::TopNotch);
        assert_eq!(parse_saved_shape(Some("TOP")), IslandShape::TopNotch);

        assert_eq!(parse_saved_glass_theme(None), GlassTheme::FrostedLight);
        assert_eq!(parse_saved_glass_theme(Some("")), GlassTheme::FrostedLight);
        assert_eq!(parse_saved_glass_theme(Some("frosted")), GlassTheme::FrostedLight);
        assert_eq!(parse_saved_glass_theme(Some("light")), GlassTheme::FrostedLight);
        assert_eq!(parse_saved_glass_theme(Some("dark")), GlassTheme::DarkObsidian);
        assert_eq!(parse_saved_glass_theme(Some("Obsidian")), GlassTheme::DarkObsidian);

        assert!(parse_resting_lyrics_pref(None));
        assert!(parse_resting_lyrics_pref(Some("on")));
        assert!(!parse_resting_lyrics_pref(Some("off\n")));
    }

    #[test]
    fn test_resting_lyric_width_hysteresis() {
        // Line fitting comfortably inside 256px (inner budget 180px) stays at 256px (no jitter)
        assert_eq!(compute_resting_lyric_width(256.0, 172.0, 580.0, true), 256.0);
        // Line slightly overflowing inner budget (184px vs 180px) grows immediately instead of truncating
        let slightly_wide = compute_resting_lyric_width(256.0, 184.0, 580.0, true);
        assert!((slightly_wide - 272.0).abs() < 0.01);
        // Significantly longer line grows to text_w + 88
        let wide = compute_resting_lyric_width(256.0, 300.0, 580.0, true);
        assert!((wide - 388.0).abs() < 0.01);
        // Small shrink stays at 388px to avoid visual jitter
        assert_eq!(compute_resting_lyric_width(wide, 272.0, 580.0, true), wide);
        // Large shrink (> 44px) is blocked while cooldown !can_shrink
        assert_eq!(compute_resting_lyric_width(wide, 150.0, 580.0, false), wide);
        // Large shrink (> 44px) succeeds once cooldown expires
        assert_eq!(compute_resting_lyric_width(wide, 150.0, 580.0, true), 256.0);
    }

    #[test]
    fn test_monotonic_update_media_clock_ignores_small_backward_jitter() {
        let mut s = IslandState::new();
        let base = MediaTrackInfo {
            has_media: true,
            is_playing: true,
            title: "Song A".into(),
            artist: "Artist A".into(),
            position_secs: 20,
            position_f64: 20.4,
            duration_secs: 180,
            duration_f64: 180.0,
            playback_rate: 1.0,
            ..Default::default()
        };
        s.update_media(base.clone());
        // Simulate polling jitter reporting 19.6s (-0.8s lag)
        let mut lag = base.clone();
        lag.position_secs = 19;
        lag.position_f64 = 19.6;
        s.update_media(lag);
        assert!(s.get_current_playback_time() >= 20.39);

        // Genuine backward seek (-5s) snaps back cleanly
        let mut seek_back = base.clone();
        seek_back.position_secs = 14;
        seek_back.position_f64 = 14.0;
        s.update_media(seek_back);
        assert!(s.get_current_playback_time() < 15.0);

        // Track switch resets clock immediately
        let next_track = MediaTrackInfo {
            has_media: true,
            is_playing: true,
            title: "Song B".into(),
            artist: "Artist B".into(),
            position_secs: 0,
            position_f64: 0.2,
            duration_secs: 200,
            duration_f64: 200.0,
            playback_rate: 1.0,
            ..Default::default()
        };
        s.update_media(next_track);
        assert!(s.get_current_playback_time() < 1.0);
    }

    #[test]
    fn test_sync_volume_silent_updates_without_toast() {
        let mut s = IslandState::new();
        s.mode = IslandMode::Resting;
        s.volume_level = 0.0;
        s.is_muted = true;

        assert!(s.sync_volume_silent(16, false));
        assert_eq!(s.volume_level, 16.0);
        assert!(!s.is_muted);
        assert_eq!(s.mode, IslandMode::Resting);

        // No-op when unchanged
        assert!(!s.sync_volume_silent(16, false));

        // Clamps above 100
        assert!(s.sync_volume_silent(140, false));
        assert_eq!(s.volume_level, 100.0);
        assert_eq!(s.mode, IslandMode::Resting);
    }

    #[test]
    fn test_update_media_corrects_persistent_negative_drift() {
        let mut s = IslandState::new();
        let base = MediaTrackInfo {
            has_media: true,
            is_playing: true,
            title: "Song C".into(),
            artist: "Artist C".into(),
            position_secs: 30,
            position_f64: 30.0,
            duration_secs: 180,
            duration_f64: 180.0,
            playback_rate: 1.0,
            ..Default::default()
        };
        s.update_media(base.clone());

        // 1st -0.7s sample held back (jitter immunity)
        let mut behind = base.clone();
        behind.position_f64 = 29.3;
        behind.position_secs = 29;
        s.update_media(behind.clone());
        assert!(s.get_current_playback_time() >= 29.95);

        // 2nd consecutive -0.7s sample pulls clock backward
        s.update_media(behind);
        assert!(s.get_current_playback_time() < 29.75);

        // Large -1.1s lead snaps back immediately
        s.seek_clock(40.0);
        let mut big_lag = base.clone();
        big_lag.position_f64 = 38.9;
        big_lag.position_secs = 38;
        s.update_media(big_lag);
        assert!(s.get_current_playback_time() < 39.1);

        // Resume from pause does not ratchet forward when player reports earlier timestamp
        s.media_info.is_playing = false;
        s.seek_clock(50.0);
        let mut resume = base;
        resume.position_f64 = 49.4;
        resume.position_secs = 49;
        s.update_media(resume);
        assert!(s.get_current_playback_time() < 49.6);
    }

    #[test]
    fn test_active_call_preserves_closed_mode_while_music_playing() {
        let mut s = IslandState::new();
        let playing = MediaTrackInfo {
            has_media: true,
            is_playing: true,
            title: "Song D".into(),
            artist: "Artist D".into(),
            position_secs: 15,
            position_f64: 15.0,
            duration_secs: 180,
            duration_f64: 180.0,
            playback_rate: 1.0,
            ..Default::default()
        };
        s.update_media(playing.clone());
        assert_eq!(s.mode, IslandMode::Closed);

        // Active mic/call while music is playing keeps Closed mode for resting lyrics
        s.set_call_active(true, false, "Discord".into());
        assert!(s.active_call.is_active);
        assert_eq!(s.mode, IslandMode::Closed);

        // Pausing music during call switches cleanly to Call HUD (Resting)
        let mut paused = playing.clone();
        paused.is_playing = false;
        s.update_media(paused);
        assert_eq!(s.mode, IslandMode::Resting);

        // Resuming music during call restores Closed mode for resting lyrics
        s.update_media(playing);
        assert_eq!(s.mode, IslandMode::Closed);
    }

    #[test]
    fn test_update_card_lifecycle_and_sub_notification_preservation() {
        let mut s = IslandState::new();
        s.mode = IslandMode::Resting;
        s.is_hovered = true;

        s.show_update_card(UpdateCardState::Available {
            tag: "v3.0.2".to_string(),
            title: "Liquid Glass Updater".to_string(),
            size_bytes: Some(1_297_920),
        });
        assert!(matches!(
            s.mode,
            IslandMode::Update(UpdateCardState::Available { .. })
        ));
        assert_eq!(s.update_progress_spring.current, 0.0);

        // Incoming notification must float as sub-pill without replacing the Update Card
        s.show_notification(NotificationKind::Volume { level: 60, muted: false }, 2000);
        assert!(matches!(
            s.mode,
            IslandMode::Update(UpdateCardState::Available { .. })
        ));
        assert!(s.sub_notification.is_some());

        // Transitioning into Downloading snaps initial progress, subsequent updates animate via target
        s.show_update_card(UpdateCardState::Downloading {
            tag: "v3.0.2".to_string(),
            downloaded_bytes: 256_000,
            total_bytes: Some(1_000_000),
            percent: 25,
        });
        assert!((s.update_progress_spring.current - 0.25).abs() < 1e-4);

        s.show_update_card(UpdateCardState::Downloading {
            tag: "v3.0.2".to_string(),
            downloaded_bytes: 750_000,
            total_bytes: Some(1_000_000),
            percent: 75,
        });
        assert!((s.update_progress_spring.target - 0.75).abs() < 1e-4);

        // Verifying sets target to 1.0
        s.show_update_card(UpdateCardState::Verifying {
            tag: "v3.0.2".to_string(),
        });
        assert!((s.update_progress_spring.target - 1.0).abs() < 1e-4);

        // Dismissing while hovered collapses cleanly instead of jumping into Expanded
        s.dismiss_update_card();
        assert_eq!(s.mode, IslandMode::Resting);
    }

    #[test]
    fn test_weather_city_input_lifecycle() {
        let mut s = IslandState::new();
        s.mode = IslandMode::Expanded(ExpandedPage::Weather);
        s.active_page = ExpandedPage::Weather;
        s.todo.is_input_active = true;
        s.calendar.is_input_active = true;
        s.assistant.is_input_active = true;

        s.start_weather_city_input();
        assert!(s.weather_city_input_active);
        assert!(!s.weather_city_searching);
        assert!(s.weather_city_error.is_none());
        assert!(!s.todo.is_input_active);
        assert!(!s.calendar.is_input_active);
        assert!(!s.assistant.is_input_active);

        // Must not auto-collapse while typing or waiting for geocoding
        s.is_hovered = false;
        s.unhover_deadline = Some(Instant::now() - std::time::Duration::from_secs(1));
        assert!(!s.check_timeouts());
        assert_eq!(s.mode, IslandMode::Expanded(ExpandedPage::Weather));

        s.weather_city_input.set_text("Tokyo");
        s.weather_city_searching = true;
        assert!(!s.check_timeouts());

        // Switching pages cancels weather city input cleanly
        s.select_page(ExpandedPage::Music);
        assert!(!s.weather_city_input_active);
        assert!(!s.weather_city_searching);
        assert!(s.weather_city_input.is_empty());
    }
}
