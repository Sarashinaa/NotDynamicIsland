//! Island Layout, Component Rendering, and Interaction Hit-Testing
//! High-precision island layout, spacing, scrubbing, and hit-testing

use crate::physics::SpringRect;
use crate::render::{
    BackdropBlur, Color, PixelBuffer, TextRenderer, draw_battery_circle_ring_adaptive,
    draw_bell_icon, draw_camera_icon, draw_checkmark_icon, draw_circle, draw_clipboard_icon,
    draw_close_button, draw_download_circle_ring_adaptive, draw_eyedropper_icon, draw_file_icon,
    draw_floating_pill_liquid_glass_gpu_overlay, draw_floating_pill_liquid_glass_interpolated,
    draw_floating_pill_liquid_glass_with_backdrop, draw_gemini_sparkle, draw_headphones_badge,
    draw_location_pin, draw_lyrics_button_ex, draw_microphone_icon, draw_monochrome_sound_wave_ex,
    draw_nav_arrow_button_ex, draw_next_icon, draw_pause_icon, draw_play_icon, draw_prev_icon,
    draw_progress_bar, draw_refresh_icon, draw_ring_meter, draw_romaji_button_ex,
    draw_rounded_rect, draw_rounded_rect_stroke, draw_seek_backward_button_ex,
    draw_seek_forward_button_ex, draw_send_arrow, draw_snip_icon, draw_speaker_icon, draw_sun_icon,
    draw_theme_toggle_animated, draw_timer_icon, draw_todo_checkbox, draw_todo_checkbox_ex,
    draw_top_notch_liquid_glass_gpu_overlay, draw_top_notch_liquid_glass_interpolated,
    draw_top_notch_liquid_glass_with_backdrop, draw_volume_speaker_icon, draw_weather_icon,
};
use crate::system::lyrics::SyncedLyrics;
use crate::system::updater::{CURRENT_VERSION, UpdateCardState, format_bytes_human};
use crate::ui::state::{
    ClipboardKind, ExpandedPage, IslandMode, IslandShape, IslandState, NotificationKind,
};

#[derive(Clone, Debug, PartialEq)]
pub enum ClickAction {
    TogglePlayPause,
    SkipNext,
    SkipPrev,
    SeekRelative(i32),
    SeekMedia(u32),
    ToggleMediaMute,
    ToggleLyrics,
    ToggleRomaji,
    ToggleGlassTheme,
    PrevPage,
    NextPage,
    SelectPage(ExpandedPage),
    OpenShelfItem(usize),
    RemoveShelfItem(usize),
    ToggleTodo(u32),
    PromptAddTask,
    CommitAddTask,
    CancelAddTask,
    ClearDoneTodo,
    ToggleTimer,
    ResetTimer,
    SetTimerMode(crate::system::timer::TimerMode),
    AdjustTimerMins(i32),
    ToggleMicMute,
    TriggerSnip,
    StartColorPicker,
    // Calendar actions
    CalendarPrevMonth,
    CalendarNextMonth,
    CalendarJumpToToday,
    CalendarSelectDay(u8),
    CalendarPromptAddEvent,
    CalendarCommitAddEvent,
    CalendarCancelAddEvent,
    CalendarDeleteEvent(u32),
    CalendarSyncGoogle,
    RefreshWeather,
    WeatherPromptCity,
    WeatherFocusCityInput,
    WeatherCommitCity,
    WeatherCancelCity,
    WeatherUseAutoLocation,
    TodoFocusInput,
    CalendarFocusInput,
    AssistantFocusInput,
    AssistantSubmitPrompt,
    AssistantClear,
    AssistantCopyResponse,
    ActivateApp { app_name: String },
    OpenLatestScreenshotMarkup,
    InstallAvailableUpdate,
    ConfirmInstallUpdate,
    DismissUpdateCard,
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

fn is_screenshot_app(app_name: &str) -> bool {
    let lower_app = app_name.to_lowercase();
    lower_app.contains("snip")
        || lower_app.contains("alat pemotong")
        || lower_app.contains("screensketch")
        || lower_app.contains("screenshot")
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct LyricLineLayout<'a> {
    pub timestamp: f32,
    pub y_offset: f32,
    pub is_wrapped: bool,
    pub line1: &'a str,
    pub line2: Option<&'a str>,
}

#[derive(Clone, Debug)]
pub struct CachedLyricLine {
    pub timestamp: f32,
    pub y_offset: f32,
    pub is_wrapped: bool,
    pub line1: (usize, usize),
    pub line2: Option<(usize, usize)>,
}

struct LyricsLayoutCache {
    version: u64,
    show_romaji: bool,
    max_w_q: i32,
    entries: Vec<CachedLyricLine>,
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct SemanticPalette {
    pub is_light: bool,
    pub primary_fg: Color,
    pub secondary_fg: Color,
    pub muted_fg: Color,
    pub card_bg: Color,
    pub card_stroke: Color,
    pub btn_bg: Color,
    pub btn_hover_bg: Color,
    pub btn_active_bg: Color,
    pub icon_col: Color,
    pub track_bg: Color,
    pub track_fill: Color,
    pub divider_col: Color,
}

impl SemanticPalette {
    pub fn new(is_light: bool, opacity: f32) -> Self {
        if is_light {
            Self {
                is_light: true,
                primary_fg: Color::rgba(15, 23, 42, 0.96 * opacity),
                secondary_fg: Color::rgba(71, 85, 105, 0.88 * opacity),
                muted_fg: Color::rgba(100, 116, 139, 0.70 * opacity),
                card_bg: Color::rgba(0, 0, 0, 0.05 * opacity),
                card_stroke: Color::rgba(0, 0, 0, 0.08 * opacity),
                btn_bg: Color::rgba(0, 0, 0, 0.07 * opacity),
                btn_hover_bg: Color::rgba(0, 0, 0, 0.13 * opacity),
                btn_active_bg: Color::rgba(0, 0, 0, 0.20 * opacity),
                icon_col: Color::rgba(15, 23, 42, 0.92 * opacity),
                track_bg: Color::rgba(0, 0, 0, 0.12 * opacity),
                track_fill: Color::rgba(15, 23, 42, 0.92 * opacity),
                divider_col: Color::rgba(0, 0, 0, 0.08 * opacity),
            }
        } else {
            Self {
                is_light: false,
                primary_fg: Color::rgba(255, 255, 255, 0.98 * opacity),
                secondary_fg: Color::rgba(148, 163, 184, 0.85 * opacity),
                muted_fg: Color::rgba(148, 163, 184, 0.60 * opacity),
                card_bg: Color::rgba(255, 255, 255, 0.06 * opacity),
                card_stroke: Color::rgba(255, 255, 255, 0.12 * opacity),
                btn_bg: Color::rgba(255, 255, 255, 0.14 * opacity),
                btn_hover_bg: Color::rgba(255, 255, 255, 0.24 * opacity),
                btn_active_bg: Color::rgba(255, 255, 255, 0.32 * opacity),
                icon_col: Color::rgba(255, 255, 255, 0.95 * opacity),
                track_bg: Color::rgba(255, 255, 255, 0.18 * opacity),
                track_fill: Color::rgba(255, 255, 255, 0.95 * opacity),
                divider_col: Color::rgba(255, 255, 255, 0.08 * opacity),
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct WaveMicroRegion {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
    is_bright: bool,
    phys_rect: (u32, u32, u32, u32),
}

pub struct LayoutManager {
    pub click_targets: Vec<(Rect, ClickAction)>,
    pub use_gpu_backdrop: bool,
    pub active_lyrics_version: u64,
    lyrics_layout_cache: Option<LyricsLayoutCache>,
    last_wave_region: Option<WaveMicroRegion>,
    wave_bg_backup: Vec<u32>,
    progress_bar_rect: Option<Rect>,
    media_volume_bar_rect: Option<Rect>,
}

impl LayoutManager {
    pub const ASSISTANT_BODY_FONT_SIZE: f32 = 12.0;
    pub const ASSISTANT_INPUT_FONT_SIZE: f32 = 11.5;
    pub const ASSISTANT_VISIBLE_LINES: usize = 5;

    pub fn new() -> Self {
        Self {
            click_targets: Vec::new(),
            use_gpu_backdrop: false,
            active_lyrics_version: 0,
            lyrics_layout_cache: None,
            last_wave_region: None,
            wave_bg_backup: Vec::new(),
            progress_bar_rect: None,
            media_volume_bar_rect: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_and_record_sound_wave(
        &mut self,
        buf: &mut PixelBuffer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        is_playing: bool,
        anim_time: f32,
        opacity: f32,
        is_bright: bool,
    ) {
        if is_playing
            && opacity > 0.01
            && buf.width > 0
            && buf.height > 0
            && buf.data.len() >= buf.width * buf.height
        {
            let s = buf.scale.clamp(0.75, 3.0);
            let l = ((x - 2.0) * s).floor().max(0.0) as u32;
            let t = ((y - 2.0) * s).floor().max(0.0) as u32;
            let r = ((x + w + 2.0) * s).ceil().min(buf.width as f32) as u32;
            let b = ((y + h + 2.0) * s).ceil().min(buf.height as f32) as u32;
            if r > l && b > t {
                let rw = (r - l) as usize;
                let rh = (b - t) as usize;
                self.wave_bg_backup.resize(rw * rh, 0);
                for row in 0..rh {
                    let src_off = ((t as usize) + row) * buf.width + (l as usize);
                    let dst_off = row * rw;
                    self.wave_bg_backup[dst_off..dst_off + rw]
                        .copy_from_slice(&buf.data[src_off..src_off + rw]);
                }
                self.last_wave_region = Some(WaveMicroRegion {
                    x,
                    y,
                    w,
                    h,
                    opacity,
                    is_bright,
                    phys_rect: (l, t, r, b),
                });
            }
        }
        draw_monochrome_sound_wave_ex(buf, x, y, w, h, is_playing, anim_time, opacity, is_bright);
    }

    /// Re-renders ONLY the live 5-bar sound wave inside its cached background patch and returns
    /// the tight physical dirty rect so ambient frames skip full backdrop/glass/text passes.
    pub fn redraw_sound_wave_only(
        &self,
        buf: &mut PixelBuffer,
        anim_time: f32,
    ) -> Option<(u32, u32, u32, u32)> {
        let reg = self.last_wave_region?;
        let (l, t, r, b) = reg.phys_rect;
        if r <= l
            || b <= t
            || (r as usize) > buf.width
            || (b as usize) > buf.height
            || buf.data.len() < buf.width * buf.height
        {
            return None;
        }
        let rw = (r - l) as usize;
        let rh = (b - t) as usize;
        if self.wave_bg_backup.len() != rw * rh {
            return None;
        }
        for row in 0..rh {
            let src_off = row * rw;
            let dst_off = ((t as usize) + row) * buf.width + (l as usize);
            buf.data[dst_off..dst_off + rw]
                .copy_from_slice(&self.wave_bg_backup[src_off..src_off + rw]);
        }
        draw_monochrome_sound_wave_ex(
            buf,
            reg.x,
            reg.y,
            reg.w,
            reg.h,
            true,
            anim_time,
            reg.opacity,
            reg.is_bright,
        );
        Some((l, t, r, b))
    }

    /// Returns a stable key for the interactive target under `(px, py)` (`usize::MAX` for media seek bar,
    /// `usize::MAX - 1` for per-app media volume slider).
    pub fn hover_zone_key(&self, px: f32, py: f32) -> Option<usize> {
        if self
            .progress_bar_rect
            .map(|r| r.contains(px, py))
            .unwrap_or(false)
        {
            return Some(usize::MAX);
        }
        if self
            .media_volume_bar_rect
            .map(|r| r.contains(px, py))
            .unwrap_or(false)
        {
            return Some(usize::MAX - 1);
        }
        for (idx, (rect, _)) in self.click_targets.iter().enumerate().rev() {
            if rect.contains(px, py) {
                return Some(idx);
            }
        }
        None
    }

    /// Exact geometry for the Music-card per-app volume control (positioned next to Lyrics button).
    /// Returns `(mute_btn_rect, slider_hit_rect, track_x, track_w)`.
    pub fn media_volume_rects(cur_x: f32, cur_y: f32, cur_w: f32) -> (Rect, Rect, f32, f32) {
        let ctrl_y = cur_y + 140.0;
        let center_x = cur_x + cur_w * 0.5;
        let prev_left = center_x - 48.0;
        let mute_rect = Rect {
            x: cur_x + 46.0,
            y: ctrl_y - 11.0,
            w: 20.0,
            h: 22.0,
        };
        let track_x = cur_x + 70.0;
        let track_w = (prev_left - 12.0 - track_x).clamp(28.0, 68.0);
        let slider_hit_rect = Rect {
            x: track_x - 3.0,
            y: ctrl_y - 10.0,
            w: track_w + 8.0,
            h: 20.0,
        };
        (mute_rect, slider_hit_rect, track_x, track_w)
    }

    /// Computes `(x, y, w, h, corner_radius, opacity)` for the floating sub-notification pill,
    /// returning `None` when dismissed or invisible.
    pub fn compute_sub_notification_rect(
        buf_w: f32,
        target_y: f32,
        sub: &crate::ui::state::SubNotification,
        progress: f32,
        opacity: f32,
    ) -> Option<(f32, f32, f32, f32, f32, f32)> {
        if progress <= 0.01 && sub.is_dismissing {
            return None;
        }
        let p = progress.clamp(0.0, 1.05);
        let sub_w = 340.0 + (400.0 - 340.0) * p.min(1.0);
        let sub_h = 44.0;
        let sub_r = 22.0;
        let sub_x = (buf_w - sub_w) * 0.5;
        let sub_y = target_y - (1.0 - p.min(1.0)) * 18.0;
        let sub_opacity = opacity * p.clamp(0.0, 1.0);
        if sub_opacity <= 0.01 {
            return None;
        }
        Some((sub_x, sub_y, sub_w, sub_h, sub_r, sub_opacity))
    }

    #[inline]
    pub fn assistant_card_rect(cur_x: f32, cur_y: f32, cur_w: f32) -> Rect {
        Rect {
            x: cur_x + 40.0,
            y: cur_y + 60.0,
            w: cur_w - 80.0,
            h: 120.0,
        }
    }

    #[inline]
    pub fn assistant_input_rect(cur_x: f32, cur_y: f32, cur_w: f32) -> Rect {
        Rect {
            x: cur_x + 40.0,
            y: cur_y + 188.0,
            w: cur_w - 80.0,
            h: 28.0,
        }
    }

    #[inline]
    pub fn assistant_response_max_w(cur_w: f32) -> f32 {
        ((cur_w - 80.0) - 34.0).max(120.0)
    }

    /// Pre-computes variable-height offsets for synced lyrics.
    /// Ensures paragraph gaps between any two sentences are mathematically uniform (28.0px),
    /// while wrapped lines within a sentence stay tightly grouped (18.0px line-height).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn compute_lyric_layouts<'a>(
        text_renderer: &TextRenderer,
        lyrics: &'a SyncedLyrics,
        lyrics_max_w: f32,
        show_romaji: bool,
    ) -> Vec<LyricLineLayout<'a>> {
        let active_lines = if show_romaji && lyrics.has_romaji() {
            &lyrics.romaji_lines
        } else {
            &lyrics.lines
        };
        let mut layouts = Vec::with_capacity(active_lines.len());
        let mut cur_y = 0.0f32;
        let line_step = 18.0f32;
        let item_gap = 28.0f32;

        for (timestamp, text) in active_lines {
            let (l1, l2_opt) = Self::wrap_lyric_line(text_renderer, text, 13.0, lyrics_max_w, true);
            let is_wrapped = l2_opt.is_some();
            let y = cur_y;

            if is_wrapped {
                cur_y += line_step + item_gap;
            } else {
                cur_y += item_gap;
            }

            layouts.push(LyricLineLayout {
                timestamp: *timestamp,
                y_offset: y,
                is_wrapped,
                line1: l1,
                line2: l2_opt,
            });
        }

        layouts
    }

    /// Calculates the smooth scroll target Y that centers the active lyric line at 74.0px.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn get_lyric_target_y(layouts: &[LyricLineLayout], active_idx: usize) -> f32 {
        if layouts.is_empty() {
            return 0.0;
        }
        let idx = active_idx.min(layouts.len() - 1);
        let item = &layouts[idx];
        if item.is_wrapped {
            item.y_offset + 9.0
        } else {
            item.y_offset
        }
    }

    #[inline]
    fn subslice_range(base_str: &str, sub: &str) -> (usize, usize) {
        if sub.is_empty() {
            return (0, 0);
        }
        let base = base_str.as_ptr() as usize;
        let ptr = sub.as_ptr() as usize;
        let start = ptr.saturating_sub(base).min(base_str.len());
        let end = (start + sub.len()).min(base_str.len());
        (start, end)
    }

    fn ensure_cached_lyric_layouts<'c>(
        cache: &'c mut Option<LyricsLayoutCache>,
        text_renderer: &TextRenderer,
        lyrics: &SyncedLyrics,
        lyrics_version: u64,
        lyrics_max_w: f32,
        show_romaji: bool,
    ) -> &'c [CachedLyricLine] {
        let max_w_q = (lyrics_max_w * 4.0).round() as i32;
        let effective_romaji = show_romaji && lyrics.has_romaji();
        let hit = lyrics_version != 0
            && cache
                .as_ref()
                .map(|c| {
                    c.version == lyrics_version
                        && c.show_romaji == effective_romaji
                        && c.max_w_q == max_w_q
                })
                .unwrap_or(false);

        if !hit {
            let active_lines = if effective_romaji {
                &lyrics.romaji_lines
            } else {
                &lyrics.lines
            };
            let mut entries = Vec::with_capacity(active_lines.len());
            let mut cur_y = 0.0f32;
            let line_step = 18.0f32;
            let item_gap = 28.0f32;

            for (timestamp, text) in active_lines {
                let (l1, l2_opt) =
                    Self::wrap_lyric_line(text_renderer, text, 13.0, lyrics_max_w, true);
                let is_wrapped = l2_opt.is_some();
                let y = cur_y;
                if is_wrapped {
                    cur_y += line_step + item_gap;
                } else {
                    cur_y += item_gap;
                }
                entries.push(CachedLyricLine {
                    timestamp: *timestamp,
                    y_offset: y,
                    is_wrapped,
                    line1: Self::subslice_range(text, l1),
                    line2: l2_opt.map(|l2| Self::subslice_range(text, l2)),
                });
            }

            *cache = Some(LyricsLayoutCache {
                version: lyrics_version,
                show_romaji: effective_romaji,
                max_w_q,
                entries,
            });
        }

        &cache.as_ref().unwrap().entries
    }

    pub fn sync_lyrics_layout(
        &mut self,
        text_renderer: &TextRenderer,
        lyrics: &SyncedLyrics,
        lyrics_version: u64,
        lyrics_max_w: f32,
        show_romaji: bool,
        active_idx: usize,
    ) -> (f32, f32) {
        self.active_lyrics_version = lyrics_version;
        let layouts = Self::ensure_cached_lyric_layouts(
            &mut self.lyrics_layout_cache,
            text_renderer,
            lyrics,
            lyrics_version,
            lyrics_max_w,
            show_romaji,
        );
        if layouts.is_empty() {
            return (0.0, 0.0);
        }
        let idx = active_idx.min(layouts.len() - 1);
        let item = &layouts[idx];
        let active_y = if item.is_wrapped {
            item.y_offset + 9.0
        } else {
            item.y_offset
        };
        let max_scroll = layouts.last().map(|l| l.y_offset).unwrap_or(0.0);
        (active_y, max_scroll)
    }

    /// Computes target dimensions anchored to the very top edge of the screen (y = 0.0)
    pub fn compute_target_geometry(
        &self,
        canvas_w: f32,
        state: &IslandState,
    ) -> (f32, f32, f32, f32, f32) {
        let (w, h, r) = match &state.mode {
            // Resting: Thinner, compact notch showing green battery ring + date (center) + time (right)
            // If active voice / video call is running: expands to Call HUD pill
            IslandMode::Resting => {
                if state.active_call.is_active {
                    let extra_w = if state.active_call.is_video {
                        16.0
                    } else {
                        0.0
                    };
                    (288.0 + extra_w, 34.0, 17.0)
                } else {
                    (256.0, 32.0, 16.0)
                }
            }
            // Closed: Live synced lyrics pill (if playing + enabled) OR Weather + Date/Time + sound wave
            IslandMode::Closed => {
                if state.media_info.is_playing
                    && state.show_resting_lyrics
                    && !state.resting_lyric_text.is_empty()
                {
                    let max_w = (canvas_w - 64.0).clamp(256.0, 580.0);
                    (state.resting_lyric_target_w.clamp(256.0, max_w), 32.0, 16.0)
                } else {
                    (256.0, 32.0, 16.0)
                }
            }
            // Music: 392x164, generous 12px breathing room between navbar dock and media tile
            IslandMode::Expanded(ExpandedPage::Music) => (392.0, 164.0, 24.0),
            // Weather: Clean Apple Weather layout (420x160, 12px breathing room)
            IslandMode::Expanded(ExpandedPage::Weather) => (420.0, 160.0, 24.0),
            // Shelf: 426x154, 12px breathing room
            IslandMode::Expanded(ExpandedPage::Shelf) => (426.0, 154.0, 24.0),
            // Calendar & Agenda: Dual-pane month grid + daily agenda (456x176, 12px breathing room)
            IslandMode::Expanded(ExpandedPage::Calendar) => (456.0, 176.0, 24.0),
            // To-do: 480x168 with left task list and right stats/controls, 12px breathing room
            IslandMode::Expanded(ExpandedPage::ToDo) => (480.0, 168.0, 24.0),
            // Tools & Control Center: 3 Apple-style utility cards (420x154, 12px breathing room)
            IslandMode::Expanded(ExpandedPage::Tools) => (420.0, 154.0, 24.0),
            // Timer & Focus: Spacious 400x172, 12px breathing room with clean non-overlapping typography
            IslandMode::Expanded(ExpandedPage::Timer) => (400.0, 172.0, 24.0),
            // Assistant: Gemini / Groq AI Assistant prompt and response (520x226, 12px breathing room)
            IslandMode::Expanded(ExpandedPage::Assistant) => (520.0, 226.0, 24.0),
            // Lyrics: Generous width for synchronized scrolling lyrics
            IslandMode::Lyrics => (600.0, 150.0, 24.0),
            // Notifications:
            IslandMode::Notification(NotificationKind::Charging { .. }) => (330.0, 48.0, 22.0),
            IslandMode::Notification(NotificationKind::ChargerDisconnected { .. }) => {
                (330.0, 48.0, 22.0)
            }
            IslandMode::Notification(NotificationKind::Brightness { .. }) => (310.0, 44.0, 21.0),
            IslandMode::Notification(NotificationKind::Headphones { .. }) => (340.0, 48.0, 22.0),
            IslandMode::Notification(NotificationKind::Volume { .. }) => (310.0, 44.0, 21.0),
            IslandMode::Notification(NotificationKind::CapsLock { .. }) => (260.0, 42.0, 20.0),
            IslandMode::Notification(NotificationKind::Banner { .. }) => (440.0, 56.0, 24.0),
            IslandMode::Notification(NotificationKind::ColorPicked { .. }) => (320.0, 44.0, 21.0),
            IslandMode::Notification(NotificationKind::PrivacyAlert { .. }) => (340.0, 48.0, 22.0),
            IslandMode::Notification(NotificationKind::TimerCompleted { .. }) => {
                (340.0, 48.0, 22.0)
            }
            IslandMode::Notification(NotificationKind::ClipboardCopied { .. }) => {
                (340.0, 48.0, 22.0)
            }
            IslandMode::Update(_) => (432.0, 124.0, 24.0),
        };

        let x = (canvas_w - w) * 0.5;
        let y = match state.shape {
            crate::ui::IslandShape::TopNotch => 0.0,
            crate::ui::IslandShape::FloatingPill => 8.0,
        };
        (x, y, w, h, r)
    }

    /// Exact hit test geometry calculation for shelf cards (guaranteed 100% match with render_shelf)
    pub fn get_shelf_card_rect(
        &self,
        index: usize,
        file_count: usize,
        cur_x: f32,
        cur_y: f32,
        cur_w: f32,
    ) -> Rect {
        let box_x = cur_x + 44.0;
        let box_y = cur_y + 60.0;
        let box_w = cur_w - 88.0;
        let box_h = 76.0;
        let card_w = (box_w - 16.0) / (file_count as f32).max(1.0);
        let card_x = box_x + 8.0 + (index as f32) * card_w;
        Rect {
            x: card_x,
            y: box_y + 6.0,
            w: (card_w - 6.0).max(10.0),
            h: box_h - 12.0,
        }
    }

    /// Renders the complete dynamic island frame into pixel buffer
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        springs: &SpringRect,
        state: &IslandState,
        lyrics: &SyncedLyrics,
        cursor_pos: Option<(f32, f32)>,
        backdrop: Option<&BackdropBlur>,
    ) {
        self.click_targets.clear();
        self.last_wave_region = None;
        self.progress_bar_rect = None;
        self.media_volume_bar_rect = None;

        let cur_x = springs.x.current;
        let cur_y = springs.y.current;
        let cur_w = springs.width.current;
        let cur_h = springs.height.current;
        let cur_r = springs.corner_radius.current;
        let opacity = springs.opacity.current.clamp(0.0, 1.0);

        if cur_w <= 10.0 || cur_h <= 10.0 || opacity <= 0.01 {
            return;
        }

        let theme_progress = state.theme_spring.current.clamp(0.0, 1.0);
        match state.shape {
            IslandShape::TopNotch => {
                if self.use_gpu_backdrop {
                    draw_top_notch_liquid_glass_gpu_overlay(
                        buf,
                        cur_x,
                        cur_w,
                        cur_h,
                        cur_r,
                        opacity,
                        theme_progress,
                    );
                } else if let Some(bd) = backdrop {
                    draw_top_notch_liquid_glass_with_backdrop(
                        buf,
                        cur_x,
                        cur_w,
                        cur_h,
                        cur_r,
                        opacity,
                        theme_progress,
                        bd,
                    );
                } else {
                    draw_top_notch_liquid_glass_interpolated(
                        buf,
                        cur_x,
                        cur_w,
                        cur_h,
                        cur_r,
                        opacity,
                        theme_progress,
                    );
                }
            }
            IslandShape::FloatingPill => {
                if self.use_gpu_backdrop {
                    draw_floating_pill_liquid_glass_gpu_overlay(
                        buf,
                        cur_x,
                        cur_y,
                        cur_w,
                        cur_h,
                        cur_r,
                        opacity,
                        theme_progress,
                    );
                } else if let Some(bd) = backdrop {
                    draw_floating_pill_liquid_glass_with_backdrop(
                        buf,
                        cur_x,
                        cur_y,
                        cur_w,
                        cur_h,
                        cur_r,
                        opacity,
                        theme_progress,
                        bd,
                    );
                } else {
                    draw_floating_pill_liquid_glass_interpolated(
                        buf,
                        cur_x,
                        cur_y,
                        cur_w,
                        cur_h,
                        cur_r,
                        opacity,
                        theme_progress,
                    );
                }
            }
        }

        // Background-adaptive color scheme (identical to render_resting and render_closed):
        // Dynamically compute perceived wallpaper/desktop luminance behind the expanded dynamic island.
        // When wallpaper/window behind is bright (>135.0), text & icons become dark charcoal.
        // When wallpaper/window behind is dark (<=135.0), text & icons become light/white.
        let bg_lum = backdrop
            .map(|bd| bd.get_region_luminance(cur_x, cur_y, cur_w, cur_h))
            .unwrap_or(0.0);
        let is_light = if backdrop.is_some() {
            bg_lum > 135.0
        } else {
            state.is_light_theme()
        };

        // 4. Render component contents based on state
        match &state.mode {
            IslandMode::Resting => {
                self.render_resting(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    opacity,
                    backdrop,
                );
            }
            IslandMode::Closed => {
                self.render_closed(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    opacity,
                    backdrop,
                );
            }
            IslandMode::Expanded(ExpandedPage::Music) => {
                self.render_music(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    opacity,
                    cursor_pos,
                    is_light,
                );
            }
            IslandMode::Expanded(ExpandedPage::Weather) => {
                self.render_weather(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    opacity,
                    cursor_pos,
                    is_light,
                );
            }
            IslandMode::Expanded(ExpandedPage::Shelf) => {
                self.render_shelf(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    opacity,
                    cursor_pos,
                    is_light,
                );
            }
            IslandMode::Expanded(ExpandedPage::ToDo) => {
                self.render_todo(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    opacity,
                    cursor_pos,
                    is_light,
                );
            }
            IslandMode::Expanded(ExpandedPage::Calendar) => {
                self.render_calendar(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    opacity,
                    cursor_pos,
                    is_light,
                );
            }
            IslandMode::Expanded(ExpandedPage::Timer) => {
                self.render_timer(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    opacity,
                    cursor_pos,
                    is_light,
                );
            }
            IslandMode::Expanded(ExpandedPage::Tools) => {
                self.render_tools(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    opacity,
                    cursor_pos,
                    is_light,
                );
            }
            IslandMode::Expanded(ExpandedPage::Assistant) => {
                self.render_assistant(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    opacity,
                    cursor_pos,
                    is_light,
                );
            }
            IslandMode::Lyrics => {
                self.render_lyrics(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    state,
                    lyrics,
                    opacity,
                    cursor_pos,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::Charging { percent }) => {
                self.render_charging(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    *percent,
                    true,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::ChargerDisconnected { percent }) => {
                self.render_charging(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    *percent,
                    false,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::Brightness { level }) => {
                self.render_brightness(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    *level,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::Headphones {
                name,
                battery,
                connected,
            }) => {
                self.render_headphones(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    name,
                    *battery,
                    *connected,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::Volume { level, muted }) => {
                self.render_volume(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    *level,
                    *muted,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::CapsLock { enabled }) => {
                self.render_caps_lock(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    *enabled,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::Banner {
                app_name,
                title,
                message,
            }) => {
                self.render_banner(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    app_name,
                    title,
                    message,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::ColorPicked { hex, rgb }) => {
                self.render_color_picked(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    hex,
                    rgb,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::PrivacyAlert {
                is_camera,
                app_name,
            }) => {
                self.render_privacy_alert(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    *is_camera,
                    app_name,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::TimerCompleted { message }) => {
                self.render_timer_completed(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    message,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Notification(NotificationKind::ClipboardCopied {
                preview,
                item_count,
                kind,
            }) => {
                self.render_clipboard_copied(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    preview,
                    *item_count,
                    *kind,
                    opacity,
                    is_light,
                );
            }
            IslandMode::Update(card) => {
                self.render_update_card(
                    buf,
                    text_renderer,
                    cur_x,
                    cur_y,
                    cur_w,
                    cur_h,
                    card,
                    state.update_progress_spring.current,
                    opacity,
                    cursor_pos,
                    is_light,
                );
            }
        }

        // 5. Render sub-notification pill if active while user is interacting with expanded island
        if let Some(sub) = &state.sub_notification {
            self.render_sub_notification(
                buf,
                text_renderer,
                cur_y + cur_h + 8.0,
                sub,
                state.sub_notif_spring.current,
                opacity,
                cursor_pos,
                theme_progress,
                backdrop,
            );
        }
    }
}

mod assistant;
mod calendar;
mod chrome;
mod lyrics;
mod music;
mod notifications;
mod resting;
mod shelf;
mod timer;
mod todo;
mod tools;
mod update_card;
mod weather;

use chrome::*;

#[cfg(test)]
mod tests;
