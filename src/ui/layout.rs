//! Island Layout, Component Rendering, and Interaction Hit-Testing
//! Faithful implementation of follow_this_design with high-precision spacing and scrubbing

use crate::physics::SpringRect;
use crate::render::{
    draw_battery_circle_ring_adaptive, draw_bell_icon, draw_camera_icon, draw_checkmark_icon,
    draw_circle, draw_clipboard_icon, draw_close_button,
    draw_download_circle_ring_adaptive,
    draw_eyedropper_icon, draw_file_icon, draw_gemini_sparkle, draw_headphones_badge, draw_location_pin, draw_lyrics_button_ex,
    draw_microphone_icon, draw_monochrome_sound_wave_ex,
    draw_nav_arrow_button_ex, draw_next_icon,
    draw_pause_icon, draw_play_icon, draw_prev_icon,
    draw_progress_bar, draw_refresh_icon, draw_ring_meter, draw_romaji_button_ex,
    draw_rounded_rect, draw_rounded_rect_stroke,
    draw_seek_backward_button_ex, draw_seek_forward_button_ex, draw_send_arrow,
    draw_snip_icon, draw_speaker_icon, draw_sun_icon, draw_theme_toggle_animated, draw_timer_icon,
    draw_todo_checkbox, draw_todo_checkbox_ex, draw_top_notch_liquid_glass_gpu_overlay,
    draw_top_notch_liquid_glass_interpolated, draw_top_notch_liquid_glass_with_backdrop,
    draw_floating_pill_liquid_glass_gpu_overlay, draw_floating_pill_liquid_glass_interpolated,
    draw_floating_pill_liquid_glass_with_backdrop, draw_volume_speaker_icon,
    draw_weather_icon,
    BackdropBlur, Color, PixelBuffer, TextRenderer,
};
use crate::system::lyrics::SyncedLyrics;
use crate::system::updater::{format_bytes_human, UpdateCardState, CURRENT_VERSION};
use crate::ui::state::{ClipboardKind, ExpandedPage, IslandMode, IslandShape, IslandState, NotificationKind};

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

    fn draw_and_record_sound_wave(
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
                    let extra_w = if state.active_call.is_video { 16.0 } else { 0.0 };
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
                    let max_w = (canvas_w - 64.0).min(580.0).max(256.0);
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
            IslandMode::Notification(NotificationKind::ChargerDisconnected { .. }) => (330.0, 48.0, 22.0),
            IslandMode::Notification(NotificationKind::Brightness { .. }) => (310.0, 44.0, 21.0),
            IslandMode::Notification(NotificationKind::Headphones { .. }) => (340.0, 48.0, 22.0),
            IslandMode::Notification(NotificationKind::Volume { .. }) => (310.0, 44.0, 21.0),
            IslandMode::Notification(NotificationKind::CapsLock { .. }) => (260.0, 42.0, 20.0),
            IslandMode::Notification(NotificationKind::Banner { .. }) => (440.0, 56.0, 24.0),
            IslandMode::Notification(NotificationKind::ColorPicked { .. }) => (320.0, 44.0, 21.0),
            IslandMode::Notification(NotificationKind::PrivacyAlert { .. }) => (340.0, 48.0, 22.0),
            IslandMode::Notification(NotificationKind::TimerCompleted { .. }) => (340.0, 48.0, 22.0),
            IslandMode::Notification(NotificationKind::ClipboardCopied { .. }) => (340.0, 48.0, 22.0),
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
        let bg_lum = backdrop.map(|bd| bd.get_region_luminance(cur_x, cur_y, cur_w, cur_h)).unwrap_or(0.0);
        let is_light = if backdrop.is_some() {
            bg_lum > 135.0
        } else {
            state.is_light_theme()
        };

        // 4. Render component contents based on state
        match &state.mode {
            IslandMode::Resting => {
                self.render_resting(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, opacity, backdrop);
            }
            IslandMode::Closed => {
                self.render_closed(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, opacity, backdrop);
            }
            IslandMode::Expanded(ExpandedPage::Music) => {
                self.render_music(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, opacity, cursor_pos, is_light);
            }
            IslandMode::Expanded(ExpandedPage::Weather) => {
                self.render_weather(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, opacity, cursor_pos, is_light);
            }
            IslandMode::Expanded(ExpandedPage::Shelf) => {
                self.render_shelf(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, opacity, cursor_pos, is_light);
            }
            IslandMode::Expanded(ExpandedPage::ToDo) => {
                self.render_todo(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, opacity, cursor_pos, is_light);
            }
            IslandMode::Expanded(ExpandedPage::Calendar) => {
                self.render_calendar(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, opacity, cursor_pos, is_light);
            }
            IslandMode::Expanded(ExpandedPage::Timer) => {
                self.render_timer(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, opacity, cursor_pos, is_light);
            }
            IslandMode::Expanded(ExpandedPage::Tools) => {
                self.render_tools(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, opacity, cursor_pos, is_light);
            }
            IslandMode::Expanded(ExpandedPage::Assistant) => {
                self.render_assistant(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, opacity, cursor_pos, is_light);
            }
            IslandMode::Lyrics => {
                self.render_lyrics(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, state, lyrics, opacity, cursor_pos, is_light);
            }
            IslandMode::Notification(NotificationKind::Charging { percent }) => {
                self.render_charging(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, *percent, true, opacity, is_light);
            }
            IslandMode::Notification(NotificationKind::ChargerDisconnected { percent }) => {
                self.render_charging(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, *percent, false, opacity, is_light);
            }
            IslandMode::Notification(NotificationKind::Brightness { level }) => {
                self.render_brightness(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, *level, opacity, is_light);
            }
            IslandMode::Notification(NotificationKind::Headphones { name, battery, connected }) => {
                self.render_headphones(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, name, *battery, *connected, opacity, is_light);
            }
            IslandMode::Notification(NotificationKind::Volume { level, muted }) => {
                self.render_volume(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, *level, *muted, opacity, is_light);
            }
            IslandMode::Notification(NotificationKind::CapsLock { enabled }) => {
                self.render_caps_lock(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, *enabled, opacity, is_light);
            }
            IslandMode::Notification(NotificationKind::Banner { app_name, title, message }) => {
                self.render_banner(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, app_name, title, message, opacity, is_light);
            }
            IslandMode::Notification(NotificationKind::ColorPicked { hex, rgb }) => {
                self.render_color_picked(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, hex, rgb, opacity, is_light);
            }
            IslandMode::Notification(NotificationKind::PrivacyAlert { is_camera, app_name }) => {
                self.render_privacy_alert(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, *is_camera, app_name, opacity, is_light);
            }
            IslandMode::Notification(NotificationKind::TimerCompleted { message }) => {
                self.render_timer_completed(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, message, opacity, is_light);
            }
            IslandMode::Notification(NotificationKind::ClipboardCopied { preview, item_count, kind }) => {
                self.render_clipboard_copied(buf, text_renderer, cur_x, cur_y, cur_w, cur_h, preview, *item_count, *kind, opacity, is_light);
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

    /// Mode 1: Resting - Compact notch: Battery ring (left) + Date (center) + Time (right)
    /// If download is active: Download ring (left) + File Name (center) + Download % (right)
    fn render_resting(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        opacity: f32,
        backdrop: Option<&BackdropBlur>,
    ) {
        let cy = y + h * 0.5;

        // Dynamically compute perceived wallpaper/desktop luminance behind the island
        let lum = backdrop.map(|bd| bd.get_region_luminance(x, y, w, h)).unwrap_or(0.0);
        let is_bright = lum > 135.0;

        let primary_text_color = if is_bright {
            Color::rgba(24, 28, 36, 0.96 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let secondary_text_color = if is_bright {
            Color::rgba(51, 65, 85, 0.92 * opacity)
        } else {
            Color::rgba(203, 213, 225, 0.90 * opacity)
        };
        let sep_color = if is_bright {
            Color::rgba(100, 116, 139, 0.85 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.70 * opacity)
        };
        let icon_color = if is_bright {
            Color::rgba(24, 28, 36, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        // Left: Green Battery Ring (adapts background track & charging lightning bolt)
        let bat_cx = x + 18.0;
        draw_battery_circle_ring_adaptive(
            buf,
            bat_cx,
            cy,
            6.0,
            state.battery_percent,
            state.is_charging,
            state.is_energy_saver,
            opacity,
            is_bright,
        );

        if state.active_call.is_active {
            // Feature: Voice / Video Call HUD (Replaces standard resting view during call)
            // 1. Hardware status indicators (Mic + Camera for video call) right next to battery
            let mut icon_x = bat_cx + 16.0;
            let mic_color = if state.privacy.mic_muted {
                Color::rgba(239, 68, 68, 0.98 * opacity)
            } else {
                Color::rgba(249, 115, 22, 0.98 * opacity)
            };
            draw_microphone_icon(buf, icon_x, cy, 10.0, state.privacy.mic_muted, mic_color);
            let mic_rect = Rect { x: icon_x - 7.0, y: cy - 7.0, w: 14.0, h: 14.0 };
            self.click_targets.push((mic_rect, ClickAction::ToggleMicMute));
            icon_x += 13.0;

            if state.active_call.is_video {
                draw_camera_icon(buf, icon_x, cy, 11.0, Color::rgba(34, 197, 94, 0.98 * opacity));
            }

            // 2. Right: Local Time (Bold, right-aligned)
            let (_, time_str) = get_formatted_date_parts();
            let (time_w, _) = text_renderer.measure_text(&time_str, 11.5, true);
            let time_x = x + w - 16.0 - time_w;
            text_renderer.draw_text(
                buf,
                &time_str,
                time_x,
                cy + 4.5,
                11.5,
                primary_text_color,
                true,
            );

            // 3. Center: [Caller / App Name] - [Call Duration MM:SS]
            let center_text = format!("{} - {}", state.active_call.app_name, state.active_call.format_duration());
            let (text_w, _) = text_renderer.measure_text(&center_text, 11.0, true);
            let text_x = x + (w - text_w) * 0.5;
            text_renderer.draw_text(
                buf,
                &center_text,
                text_x,
                cy + 4.0,
                11.0,
                primary_text_color,
                true,
            );
        } else {
            let (date_str, time_str) = get_formatted_date_parts();

            // Rightmost: Privacy Dots (Camera Green Dot, Mic Orange Dot)
            let mut priv_x = x + w - 10.0;
            if state.privacy.camera_active {
                draw_circle(buf, priv_x, cy, 3.0, Color::rgba(34, 197, 94, 0.98 * opacity));
                priv_x -= 8.0;
            }
            if state.privacy.mic_active {
                let mic_color = if state.privacy.mic_muted {
                    Color::rgba(239, 68, 68, 0.98 * opacity)
                } else {
                    Color::rgba(249, 115, 22, 0.98 * opacity)
                };
                draw_circle(buf, priv_x, cy, 3.0, mic_color);
                let mic_rect = Rect { x: priv_x - 6.0, y: cy - 6.0, w: 12.0, h: 12.0 };
                self.click_targets.push((mic_rect, ClickAction::ToggleMicMute));
                priv_x -= 8.0;
            }

            let privacy_width = (x + w - 10.0) - priv_x;

            // Right: Local Time (Bold, right-aligned before privacy dots)
            let (time_w, _) = text_renderer.measure_text(&time_str, 11.5, true);
            let time_x = x + w - 16.0 - privacy_width - time_w;
            text_renderer.draw_text(
                buf,
                &time_str,
                time_x,
                cy + 4.5,
                11.5,
                primary_text_color,
                true,
            );

            // Center: Weather Micro-Badge (Icon + Temp) • Day, Date, Year (or Network Speed)
            let display_str = if state.network_speed.download_bytes_sec >= 3_125_000 {
                format!("↓ {}", state.network_speed.format_download())
            } else {
                date_str
            };

            let temp_str = state.weather.format_temp_compact();
            let (temp_w, _) = text_renderer.measure_text(&temp_str, 10.5, true);
            let icon_sz = 12.0;
            let sep_str = " • ";
            let (sep_w, _) = text_renderer.measure_text(sep_str, 10.5, false);
            let (disp_w, _) = text_renderer.measure_text(&display_str, 10.5, false);

            let total_center_w = icon_sz + 4.0 + temp_w + sep_w + disp_w;
            let left_bound = bat_cx + 12.0;
            let right_bound = time_x - 6.0;
            let start_center_x = left_bound + (right_bound - left_bound - total_center_w) * 0.5;

            // Weather Icon & Temperature
            let weather_icon_x = start_center_x + icon_sz * 0.5;
            draw_weather_icon(
                buf,
                weather_icon_x,
                cy,
                icon_sz,
                state.weather.condition(),
                state.weather.is_day,
                icon_color,
            );

            let temp_x = start_center_x + icon_sz + 4.0;
            text_renderer.draw_text(
                buf,
                &temp_str,
                temp_x,
                cy + 4.0,
                10.5,
                primary_text_color,
                true,
            );

            // Click target to open Weather directly
            let weather_rect = Rect {
                x: start_center_x - 4.0,
                y,
                w: icon_sz + 4.0 + temp_w + 8.0,
                h,
            };
            self.click_targets.push((weather_rect, ClickAction::SelectPage(ExpandedPage::Weather)));

            let sep_x = temp_x + temp_w;
            text_renderer.draw_text(
                buf,
                sep_str,
                sep_x,
                cy + 4.0,
                10.5,
                sep_color,
                false,
            );

            let date_x = sep_x + sep_w;
            text_renderer.draw_text(
                buf,
                &display_str,
                date_x,
                cy + 4.0,
                10.5,
                secondary_text_color,
                false,
            );
        }

        // Clicking expands to active page
        self.click_targets.push((Rect { x, y, w, h }, ClickAction::NextPage));
    }

    /// Mode 2: Closed - Battery ring (left) + Centered Date & Time + Live Sound Wave (right)
    /// If download is active: Download ring (left) + Centered File & % + Live Sound Wave (right)
    fn render_closed(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        opacity: f32,
        backdrop: Option<&BackdropBlur>,
    ) {
        let cy = y + h * 0.5;

        // Dynamically compute perceived wallpaper/desktop luminance behind the island
        let lum = backdrop.map(|bd| bd.get_region_luminance(x, y, w, h)).unwrap_or(0.0);
        let is_bright = lum > 135.0;

        let primary_text_color = if is_bright {
            Color::rgba(24, 28, 36, 0.96 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let sep_color = if is_bright {
            Color::rgba(100, 116, 139, 0.85 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.70 * opacity)
        };
        let icon_color = if is_bright {
            Color::rgba(24, 28, 36, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        // Right: Privacy dots & Live Monochrome Sound Wave
        let mut right_edge = x + w - 38.0;

        if state.privacy.camera_active || state.privacy.mic_active {
            let mut p_x = x + w - 10.0;
            if state.privacy.camera_active {
                draw_circle(buf, p_x, cy, 3.0, Color::rgba(34, 197, 94, 0.98 * opacity));
                p_x -= 8.0;
            }
            if state.privacy.mic_active {
                let mic_color = if state.privacy.mic_muted {
                    Color::rgba(239, 68, 68, 0.98 * opacity)
                } else {
                    Color::rgba(249, 115, 22, 0.98 * opacity)
                };
                draw_circle(buf, p_x, cy, 3.0, mic_color);
                let mic_rect = Rect { x: p_x - 6.0, y: cy - 6.0, w: 12.0, h: 12.0 };
                self.click_targets.push((mic_rect, ClickAction::ToggleMicMute));
                p_x -= 8.0;
            }
            right_edge = p_x - 24.0;
        }

        let wave_x = right_edge;
        let wave_y = cy - 6.0;
        self.draw_and_record_sound_wave(
            buf,
            wave_x,
            wave_y,
            22.0,
            12.0,
            state.media_info.is_playing,
            state.anim_time,
            opacity,
            is_bright,
        );

        // Left: Green Battery Ring
        let bat_cx = x + 18.0;
        draw_battery_circle_ring_adaptive(
            buf,
            bat_cx,
            cy,
            6.0,
            state.battery_percent,
            state.is_charging,
            state.is_energy_saver,
            opacity,
            is_bright,
        );

        let show_live_lyric = state.media_info.is_playing
            && state.show_resting_lyrics
            && !state.resting_lyric_text.is_empty();

        if show_live_lyric {
            let left_bound = bat_cx + 12.0;
            let right_bound = wave_x - 8.0;
            let avail_w = (right_bound - left_bound).max(40.0);
            let fade = state.resting_lyric_fade.current.clamp(0.0, 1.0);
            let y_shift = (1.0 - fade) * 2.5;
            let lyric_col = Color::rgba(
                primary_text_color.r,
                primary_text_color.g,
                primary_text_color.b,
                primary_text_color.a * fade,
            );
            let (tw, _) = text_renderer.measure_text(&state.resting_lyric_text, 11.2, true);
            if tw <= avail_w {
                let draw_x = left_bound + (avail_w - tw) * 0.5;
                text_renderer.draw_text(
                    buf,
                    &state.resting_lyric_text,
                    draw_x,
                    cy + 4.0 + y_shift,
                    11.2,
                    lyric_col,
                    true,
                );
            } else {
                text_renderer.draw_text_truncated(
                    buf,
                    &state.resting_lyric_text,
                    left_bound,
                    cy + 4.0 + y_shift,
                    11.2,
                    avail_w,
                    lyric_col,
                    true,
                );
            }

            self.click_targets
                .push((Rect { x, y, w, h }, ClickAction::NextPage));
            return;
        }

        // Center: Weather Micro-Badge • Day, Date, Year & Time centered between battery & sound wave
        let (date_str, time_str) = get_formatted_date_parts();
        let full_date_time = format!("{} {}", date_str, time_str);
        let temp_str = state.weather.format_temp_compact();
        let (temp_w, _) = text_renderer.measure_text(&temp_str, 10.5, true);
        let icon_sz = 12.0;
        let sep_str = " • ";
        let (sep_w, _) = text_renderer.measure_text(sep_str, 10.5, false);
        let (date_w, _) = text_renderer.measure_text(&full_date_time, 10.5, false);

        let total_center_w = icon_sz + 4.0 + temp_w + sep_w + date_w;
        let left_bound = bat_cx + 12.0;
        let right_bound = wave_x - 8.0;
        let start_center_x = left_bound + (right_bound - left_bound - total_center_w) * 0.5;

        // Weather Icon & Temperature
        let weather_icon_x = start_center_x + icon_sz * 0.5;
        draw_weather_icon(
            buf,
            weather_icon_x,
            cy,
            icon_sz,
            state.weather.condition(),
            state.weather.is_day,
            icon_color,
        );

        let temp_x = start_center_x + icon_sz + 4.0;
        text_renderer.draw_text(
            buf,
            &temp_str,
            temp_x,
            cy + 4.0,
            10.5,
            primary_text_color,
            true,
        );

        // Click target for Weather badge
        let weather_rect = Rect {
            x: start_center_x - 4.0,
            y,
            w: icon_sz + 4.0 + temp_w + 8.0,
            h,
        };
        self.click_targets.push((weather_rect, ClickAction::SelectPage(ExpandedPage::Weather)));

        let sep_x = temp_x + temp_w;
        text_renderer.draw_text(
            buf,
            sep_str,
            sep_x,
            cy + 4.0,
            10.5,
            sep_color,
            false,
        );

        let date_x = sep_x + sep_w;
        text_renderer.draw_text(
            buf,
            &full_date_time,
            date_x,
            cy + 4.0,
            10.5,
            primary_text_color,
            false,
        );

        // Clicking expands to active page
        self.click_targets.push((Rect { x, y, w, h }, ClickAction::NextPage));
    }

    /// Mode 3: Music - Complete media controls, album artwork, interactive seek bar, and page navigation
    fn render_music(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let _ = h;
        let palette = SemanticPalette::new(is_light, opacity);

        // Top Header: Battery Ring + Date & Time + Soundwave
        self.render_header_bar(buf, text_renderer, x, y, w, state, opacity, is_light);

        // Sun ☀️ / Moon 🌙 Theme Toggle in top-left vacant area (y: 9.0..27.0, aligned with cy=18.0)
        let theme_rect = Rect {
            x: x + 16.0,
            y: y + 9.0,
            w: 38.0,
            h: 18.0,
        };
        let theme_hover = cursor_pos
            .map(|(px, py)| theme_rect.contains(px, py))
            .unwrap_or(false);
        draw_theme_toggle_animated(
            buf,
            theme_rect.x,
            theme_rect.y,
            theme_rect.w,
            theme_rect.h,
            state.theme_spring.current,
            theme_hover,
            opacity,
        );
        self.click_targets
            .push((theme_rect, ClickAction::ToggleGlassTheme));

        // Top Interactive Navbar Dock (positioned directly under Date & Time)
        let center_x = x + w * 0.5;
        let indicator_y = y + 38.0;
        self.render_bottom_navigation_dock(buf, text_renderer, center_x, indicator_y, state, opacity, cursor_pos, is_light);

        // Middle Row: Album Artwork Tile
        let art_size = 42.0;
        let art_x = x + 16.0;
        let art_y = y + 60.0;
        render_album_art_tile(
            buf,
            art_x,
            art_y,
            art_size,
            state.media_info.artwork_pixels.as_deref(),
            state.media_info.artwork_w,
            state.media_info.artwork_h,
            opacity,
        );

        // Track Title & Artist
        let text_x = art_x + art_size + 14.0;
        let text_max_w = w - text_x + x - 48.0;

        let has_track = state.media_info.has_media && !state.media_info.title.is_empty();
        let (title_buf, artist_buf) = if has_track {
            format_media_display(&state.media_info.title, &state.media_info.artist)
        } else {
            ("No Track Playing".to_string(), "Music Player".to_string())
        };
        let title = &title_buf;
        let artist = &artist_buf;

        let title_color = palette.primary_fg;
        let artist_color = palette.secondary_fg;
        let time_text_color = palette.muted_fg;
        let icon_primary_color = palette.icon_col;

        text_renderer.draw_text_truncated(
            buf,
            title,
            text_x,
            art_y + 14.0,
            13.5,
            text_max_w,
            title_color,
            true,
        );
        text_renderer.draw_text_truncated(
            buf,
            artist,
            text_x,
            art_y + 30.0,
            11.5,
            text_max_w,
            artist_color,
            false,
        );

        // Right Nav Arrow Button (>) to cycle to Shelf
        let next_page_btn_x = x + w - 26.0;
        let next_page_btn_y = art_y + 18.0;
        let next_page_rect = Rect {
            x: next_page_btn_x - 12.0,
            y: next_page_btn_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let next_page_hover = cursor_pos.map(|(px, py)| next_page_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, next_page_btn_x, next_page_btn_y, 11.0, true, next_page_hover, opacity, is_light);
        self.click_targets.push((next_page_rect, ClickAction::NextPage));

        // Interactive Progress Bar Row
        let bar_y = y + 114.0;
        let progress_x = x + 56.0;
        let progress_w = w - 112.0;

        let bar_rect = Rect {
            x: progress_x - 6.0,
            y: bar_y - 8.0,
            w: progress_w + 12.0,
            h: 16.0,
        };
        self.progress_bar_rect = Some(bar_rect);
        let is_bar_hovered = cursor_pos.map(|(mx, my)| bar_rect.contains(mx, my)).unwrap_or(false);
        let is_bar_active = is_bar_hovered || state.is_dragging_slider;

        let effective_secs = if state.is_dragging_slider {
            state.drag_seek_secs.unwrap_or(state.media_info.position_secs)
        } else {
            state.media_info.position_secs
        };

        let cur_time_str = format_seconds(effective_secs);
        let rem_time_str = if state.media_info.duration_secs > effective_secs {
            format!("-{}", format_seconds(state.media_info.duration_secs - effective_secs))
        } else {
            "-00:00".to_string()
        };

        text_renderer.draw_text(
            buf,
            &cur_time_str,
            x + 16.0,
            bar_y + 4.0,
            10.0,
            time_text_color,
            false,
        );

        let progress_val = if state.media_info.duration_secs > 0 {
            (effective_secs as f32 / state.media_info.duration_secs as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        // When hovered or dragged: thicker and brighter with visible circular thumb knob!
        let bar_h = if is_bar_active { 6.0 } else { 3.5 };
        let bar_bg = if is_light {
            if is_bar_active { Color::rgba(0, 0, 0, 0.22 * opacity) } else { Color::rgba(0, 0, 0, 0.12 * opacity) }
        } else {
            if is_bar_active { Color::rgba(255, 255, 255, 0.28 * opacity) } else { Color::rgba(255, 255, 255, 0.16 * opacity) }
        };
        let bar_fill = if is_light {
            if is_bar_active { Color::rgba(15, 23, 42, 0.98 * opacity) } else { Color::rgba(15, 23, 42, 0.88 * opacity) }
        } else {
            if is_bar_active { Color::rgba(255, 255, 255, 1.0 * opacity) } else { Color::rgba(255, 255, 255, 0.95 * opacity) }
        };

        // Render progress bar
        draw_progress_bar(
            buf,
            progress_x,
            bar_y - (bar_h * 0.5),
            progress_w,
            bar_h,
            progress_val,
            bar_bg,
            bar_fill,
        );

        // Prominent circular thumb knob for pulling/dragging the slider
        if (is_bar_active || is_bar_hovered) && state.media_info.duration_secs > 0 {
            let thumb_x = progress_x + progress_val * progress_w;
            let thumb_y = bar_y;
            let (halo_color, knob_color) = if is_light {
                (Color::rgba(15, 23, 42, 0.25 * opacity), Color::rgba(15, 23, 42, 0.98 * opacity))
            } else {
                (Color::rgba(255, 255, 255, 0.38 * opacity), Color::rgba(255, 255, 255, 1.0 * opacity))
            };
            draw_circle(buf, thumb_x, thumb_y, 7.5, halo_color);
            draw_circle(buf, thumb_x, thumb_y, 5.5, knob_color);
        }

        // Progress bar click & seek target
        if let Some((mx, _)) = cursor_pos {
            if bar_rect.contains(mx, bar_y) && state.media_info.duration_secs > 0 {
                let frac = ((mx - progress_x) / progress_w).clamp(0.0, 1.0);
                let seek_secs = (frac * state.media_info.duration_secs as f32) as u32;
                self.click_targets.push((bar_rect, ClickAction::SeekMedia(seek_secs)));
            }
        }

        text_renderer.draw_text(
            buf,
            &rem_time_str,
            x + w - 48.0,
            bar_y + 4.0,
            10.0,
            time_text_color,
            false,
        );

        // Bottom Controls Row: Positioned at ctrl_y = 140px
        let ctrl_y = y + 140.0;

        // Lyrics Button (speech bubble 💬) on left
        let lyrics_rect = Rect {
            x: x + 16.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let lyrics_hover = cursor_pos.map(|(px, py)| lyrics_rect.contains(px, py)).unwrap_or(false);
        draw_lyrics_button_ex(buf, x + 28.0, ctrl_y, 18.0, false, lyrics_hover, opacity, is_light);
        self.click_targets.push((lyrics_rect, ClickAction::ToggleLyrics));

        // Per-App Media Volume Control (Mute Toggle + Slider) right next to Lyrics button
        let (mute_rect, slider_hit_rect, vtrack_x, vtrack_w) = Self::media_volume_rects(x, y, w);
        let vol_available = state.media_app_vol_available;
        let vol_opacity = if vol_available { opacity } else { opacity * 0.35 };
        let effective_vol = if state.is_dragging_media_volume {
            state.drag_media_volume.unwrap_or(state.media_app_volume)
        } else {
            state.media_app_volume
        };
        let effective_muted = if state.is_dragging_media_volume {
            false
        } else {
            state.media_app_muted
        };
        let hover_circle = if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.16 * opacity)
        };
        let mute_hover = vol_available
            && cursor_pos
                .map(|(px, py)| mute_rect.contains(px, py))
                .unwrap_or(false);
        if mute_hover {
            draw_circle(
                buf,
                mute_rect.x + mute_rect.w * 0.5,
                ctrl_y,
                10.0,
                hover_circle,
            );
        }
        let vol_icon_color = Color::rgba(
            icon_primary_color.r,
            icon_primary_color.g,
            icon_primary_color.b,
            icon_primary_color.a * if vol_available { 1.0 } else { 0.35 },
        );
        draw_volume_speaker_icon(
            buf,
            mute_rect.x + 2.5,
            ctrl_y - 7.5,
            15.0,
            if vol_available { effective_vol } else { 50.0 },
            vol_available && effective_muted,
            vol_icon_color,
        );
        if vol_available {
            self.click_targets.push((mute_rect, ClickAction::ToggleMediaMute));
            self.media_volume_bar_rect = Some(slider_hit_rect);
        }

        let is_vol_hovered = vol_available
            && cursor_pos
                .map(|(mx, my)| slider_hit_rect.contains(mx, my))
                .unwrap_or(false);
        let is_vol_active = vol_available && (is_vol_hovered || state.is_dragging_media_volume);
        let vbar_h = if is_vol_active { 5.5 } else { 3.5 };
        let vbar_bg = if is_light {
            if is_vol_active {
                Color::rgba(0, 0, 0, 0.22 * vol_opacity)
            } else {
                Color::rgba(0, 0, 0, 0.12 * vol_opacity)
            }
        } else {
            if is_vol_active {
                Color::rgba(255, 255, 255, 0.28 * vol_opacity)
            } else {
                Color::rgba(255, 255, 255, 0.16 * vol_opacity)
            }
        };
        let vbar_fill = if is_light {
            if is_vol_active {
                Color::rgba(15, 23, 42, 0.98 * vol_opacity)
            } else {
                Color::rgba(15, 23, 42, 0.88 * vol_opacity)
            }
        } else {
            if is_vol_active {
                Color::rgba(255, 255, 255, 1.0 * vol_opacity)
            } else {
                Color::rgba(255, 255, 255, 0.95 * vol_opacity)
            }
        };
        let v_fill = if !vol_available || effective_muted {
            0.0
        } else {
            (effective_vol / 100.0).clamp(0.0, 1.0)
        };
        draw_progress_bar(
            buf,
            vtrack_x,
            ctrl_y - (vbar_h * 0.5),
            vtrack_w,
            vbar_h,
            v_fill,
            vbar_bg,
            vbar_fill,
        );
        if is_vol_active {
            let vthumb_x = vtrack_x + v_fill * vtrack_w;
            let (halo_color, knob_color) = if is_light {
                (
                    Color::rgba(15, 23, 42, 0.25 * opacity),
                    Color::rgba(15, 23, 42, 0.98 * opacity),
                )
            } else {
                (
                    Color::rgba(255, 255, 255, 0.38 * opacity),
                    Color::rgba(255, 255, 255, 1.0 * opacity),
                )
            };
            draw_circle(buf, vthumb_x, ctrl_y, 6.0, halo_color);
            draw_circle(buf, vthumb_x, ctrl_y, 4.2, knob_color);
        }

        // Center Media Controls: Previous, Play/Pause, Next
        let center_x = x + w * 0.5;

        // Prev Button
        let prev_rect = Rect {
            x: center_x - 48.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let prev_hover = cursor_pos.map(|(px, py)| prev_rect.contains(px, py)).unwrap_or(false);
        if prev_hover {
            draw_circle(buf, center_x - 36.0, ctrl_y, 12.0, hover_circle);
        }
        draw_prev_icon(buf, center_x - 43.0, ctrl_y - 6.0, 13.0, icon_primary_color);
        self.click_targets.push((prev_rect, ClickAction::SkipPrev));

        // Play/Pause Button
        let play_rect = Rect {
            x: center_x - 14.0,
            y: ctrl_y - 14.0,
            w: 28.0,
            h: 28.0,
        };
        let play_hover = cursor_pos.map(|(px, py)| play_rect.contains(px, py)).unwrap_or(false);
        let play_bg = if is_light {
            if play_hover {
                Color::rgba(0, 0, 0, 0.18 * opacity)
            } else {
                Color::rgba(0, 0, 0, 0.10 * opacity)
            }
        } else {
            if play_hover {
                Color::rgba(255, 255, 255, 0.28 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.16 * opacity)
            }
        };
        draw_circle(buf, center_x, ctrl_y, 14.0, play_bg);
        if state.media_info.is_playing {
            draw_pause_icon(buf, center_x - 5.0, ctrl_y - 6.0, 12.0, icon_primary_color);
        } else {
            draw_play_icon(buf, center_x - 4.5, ctrl_y - 6.0, 12.0, icon_primary_color);
        }
        self.click_targets.push((play_rect, ClickAction::TogglePlayPause));

        // Next Button
        let next_rect = Rect {
            x: center_x + 24.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let next_hover = cursor_pos.map(|(px, py)| next_rect.contains(px, py)).unwrap_or(false);
        if next_hover {
            draw_circle(buf, center_x + 36.0, ctrl_y, 12.0, hover_circle);
        }
        draw_next_icon(buf, center_x + 29.0, ctrl_y - 6.0, 13.0, icon_primary_color);
        self.click_targets.push((next_rect, ClickAction::SkipNext));

        // Seek Backward 5s Button (↺ 5) on right side (opposite to video button)
        let seek_back_rect = Rect {
            x: x + w - 68.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let seek_back_hover = cursor_pos.map(|(px, py)| seek_back_rect.contains(px, py)).unwrap_or(false);
        draw_seek_backward_button_ex(buf, text_renderer, x + w - 56.0, ctrl_y, 18.0, seek_back_hover, opacity, is_light);
        self.click_targets.push((seek_back_rect, ClickAction::SeekRelative(-5)));

        // Seek Forward 5s Button (↻ 5) on rightmost edge (opposite to lyrics button)
        let seek_fwd_rect = Rect {
            x: x + w - 40.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let seek_fwd_hover = cursor_pos.map(|(px, py)| seek_fwd_rect.contains(px, py)).unwrap_or(false);
        draw_seek_forward_button_ex(buf, text_renderer, x + w - 28.0, ctrl_y, 18.0, seek_fwd_hover, opacity, is_light);
        self.click_targets.push((seek_fwd_rect, ClickAction::SeekRelative(5)));
    }

/// Intelligently wraps a single lyric line into up to two sub-lines if it exceeds max_width.
/// Prefers splitting at natural punctuation (, ; - — ... : 、 。) near the middle if both parts fit,
/// otherwise performs greedy word wrap on whitespace boundaries, with full UTF-8/CJK safety.
fn wrap_lyric_line<'a>(
    text_renderer: &TextRenderer,
    text: &'a str,
    font_size: f32,
    max_w: f32,
    is_bold: bool,
) -> (&'a str, Option<&'a str>) {
    let (full_w, _) = text_renderer.measure_text(text, font_size, is_bold);
    if full_w <= max_w {
        return (text, None);
    }

    // 1. Try punctuation-aware split (commas, semicolons, dashes, CJK punctuation)
    let punc_patterns = [", ", "; ", " - ", "—", "... ", ": ", "、", "。"];
    for punc in punc_patterns {
        let mut search_from = 0;
        while let Some(rel_pos) = text[search_from..].find(punc) {
            let pos = search_from + rel_pos;
            let split_at = pos + punc.len();
            let ratio = split_at as f32 / text.len().max(1) as f32;
            if (0.25..=0.75).contains(&ratio) && text.is_char_boundary(split_at) {
                let l1 = text[..split_at].trim();
                let l2 = text[split_at..].trim();
                let (w1, _) = text_renderer.measure_text(l1, font_size, is_bold);
                let (w2, _) = text_renderer.measure_text(l2, font_size, is_bold);
                if w1 <= max_w && w2 <= max_w {
                    return (l1, Some(l2));
                }
            }
            search_from = pos + punc.len();
            if search_from >= text.len() {
                break;
            }
        }
    }

    // 2. Greedy word-by-word wrapping on whitespace boundaries (guaranteed UTF-8 char boundaries)
    let mut best_split = 0;
    for (idx, ch) in text.char_indices() {
        if ch.is_whitespace() {
            let cand = text[..idx].trim();
            if !cand.is_empty() {
                let (cw, _) = text_renderer.measure_text(cand, font_size, is_bold);
                if cw <= max_w {
                    best_split = idx;
                } else {
                    break;
                }
            }
        }
    }

    if best_split > 0 && best_split < text.len() {
        let l1 = text[..best_split].trim();
        let l2 = text[best_split..].trim();
        if !l2.is_empty() {
            return (l1, Some(l2));
        }
    }

    // 3. Fallback for text with spaces: split at the nearest whitespace before midpoint
    let half_byte = text.len() / 2;
    let mut safe_half = half_byte;
    while safe_half > 0 && !text.is_char_boundary(safe_half) {
        safe_half -= 1;
    }
    if safe_half > 0 {
        if let Some(space_idx) = text[..safe_half].rfind(' ') {
            let l1 = text[..space_idx].trim();
            let l2 = text[space_idx..].trim();
            if !l2.is_empty() {
                return (l1, Some(l2));
            }
        }
    }

    // 4. Fallback for text without spaces (CJK / Japanese / Chinese lyrics or continuous words):
    // Find largest char boundary where prefix fits within max_w
    let mut best_cjk_split = 0;
    for (idx, _) in text.char_indices() {
        if idx == 0 {
            continue;
        }
        let cand = &text[..idx];
        let (cw, _) = text_renderer.measure_text(cand, font_size, is_bold);
        if cw <= max_w {
            best_cjk_split = idx;
        } else {
            break;
        }
    }

    if best_cjk_split > 0 && best_cjk_split < text.len() {
        let l1 = text[..best_cjk_split].trim();
        let l2 = text[best_cjk_split..].trim();
        if !l2.is_empty() {
            return (l1, Some(l2));
        }
    }

    (text, None)
}

    /// Mode 4: Lyrics - Compact player on left, live synced lyrics on right with clean fallback
    fn render_lyrics(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        lyrics: &SyncedLyrics,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let _ = h;
        let left_w = 260.0;
        let art_size = 42.0;
        let art_x = x + 16.0;
        let art_y = y + 18.0;

        // Left: Album Art Tile
        render_album_art_tile(
            buf,
            art_x,
            art_y,
            art_size,
            state.media_info.artwork_pixels.as_deref(),
            state.media_info.artwork_w,
            state.media_info.artwork_h,
            opacity,
        );

        // Title & Artist with robust fallback (no hardcoded songs!)
        let text_x = art_x + art_size + 12.0;
        let text_max_w = left_w - (text_x - x) - 8.0;

        let has_track = state.media_info.has_media && !state.media_info.title.is_empty();
        let (title_buf, artist_buf) = if has_track {
            format_media_display(&state.media_info.title, &state.media_info.artist)
        } else {
            ("No Track Playing".to_string(), "Music Player".to_string())
        };
        let title = &title_buf;
        let artist = &artist_buf;

        let palette = SemanticPalette::new(is_light, opacity);
        let (title_col, artist_col, time_col) = (
            palette.primary_fg,
            palette.secondary_fg,
            palette.muted_fg,
        );

        text_renderer.draw_text_truncated(
            buf,
            title,
            text_x,
            art_y + 16.0,
            13.0,
            text_max_w,
            title_col,
            true,
        );
        text_renderer.draw_text_truncated(
            buf,
            artist,
            text_x,
            art_y + 30.0,
            11.0,
            text_max_w,
            artist_col,
            false,
        );

        // Progress bar with hover thickness and interactive dragging knob
        let bar_y = y + 78.0;
        let p_x = x + 50.0;
        let p_w = 110.0;

        let bar_rect = Rect {
            x: p_x - 4.0,
            y: bar_y - 8.0,
            w: p_w + 8.0,
            h: 16.0,
        };
        self.progress_bar_rect = Some(bar_rect);
        let is_bar_hovered = cursor_pos.map(|(mx, my)| bar_rect.contains(mx, my)).unwrap_or(false);
        let is_bar_active = is_bar_hovered || state.is_dragging_slider;

        let effective_secs = if state.is_dragging_slider {
            state.drag_seek_secs.unwrap_or(state.media_info.position_secs)
        } else {
            state.media_info.position_secs
        };

        let cur_time_str = format_seconds(effective_secs);
        let rem_time_str = if state.media_info.duration_secs > effective_secs {
            format!("-{}", format_seconds(state.media_info.duration_secs - effective_secs))
        } else {
            "-00:00".to_string()
        };

        text_renderer.draw_text(buf, &cur_time_str, x + 14.0, bar_y + 4.0, 9.5, time_col, false);

        let p_val = if state.media_info.duration_secs > 0 {
            (effective_secs as f32 / state.media_info.duration_secs as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let bar_h = if is_bar_active { 5.5 } else { 3.5 };
        let (bar_bg, bar_fill) = if is_light {
            let bg = if is_bar_active {
                Color::rgba(0, 0, 0, 0.22 * opacity)
            } else {
                Color::rgba(0, 0, 0, 0.12 * opacity)
            };
            let fill = if is_bar_active {
                Color::rgba(15, 23, 42, 0.98 * opacity)
            } else {
                Color::rgba(15, 23, 42, 0.88 * opacity)
            };
            (bg, fill)
        } else {
            let bg = if is_bar_active {
                Color::rgba(255, 255, 255, 0.28 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.16 * opacity)
            };
            let fill = if is_bar_active {
                Color::rgba(255, 255, 255, 1.0 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.95 * opacity)
            };
            (bg, fill)
        };

        draw_progress_bar(buf, p_x, bar_y - (bar_h * 0.5), p_w, bar_h, p_val, bar_bg, bar_fill);

        if (is_bar_active || is_bar_hovered) && state.media_info.duration_secs > 0 {
            let thumb_x = p_x + p_val * p_w;
            let thumb_y = bar_y;
            let (halo_col, knob_col) = if is_light {
                (Color::rgba(15, 23, 42, 0.25 * opacity), Color::rgba(15, 23, 42, 0.98 * opacity))
            } else {
                (Color::rgba(255, 255, 255, 0.38 * opacity), Color::rgba(255, 255, 255, 1.0 * opacity))
            };
            draw_circle(buf, thumb_x, thumb_y, 6.5, halo_col);
            draw_circle(buf, thumb_x, thumb_y, 4.5, knob_col);
        }

        if let Some((mx, _)) = cursor_pos {
            if bar_rect.contains(mx, bar_y) && state.media_info.duration_secs > 0 {
                let frac = ((mx - p_x) / p_w).clamp(0.0, 1.0);
                let seek_secs = (frac * state.media_info.duration_secs as f32) as u32;
                self.click_targets.push((bar_rect, ClickAction::SeekMedia(seek_secs)));
            }
        }

        text_renderer.draw_text(buf, &rem_time_str, p_x + p_w + 6.0, bar_y + 4.0, 9.5, time_col, false);

        // Controls Row
        let ctrl_y = y + 112.0;

        // Lyrics Button
        let lyr_rect = Rect { x: x + 12.0, y: ctrl_y - 12.0, w: 24.0, h: 24.0 };
        let lyr_hover = cursor_pos.map(|(px, py)| lyr_rect.contains(px, py)).unwrap_or(false);
        draw_lyrics_button_ex(buf, x + 24.0, ctrl_y, 18.0, true, lyr_hover, opacity, is_light);
        self.click_targets.push((lyr_rect, ClickAction::ToggleLyrics));

        // Romaji Toggle Button (appears when Japanese or Korean lyrics are present)
        if lyrics.has_romaji() {
            let ro_cx = x + 50.0;
            let ro_rect = Rect { x: ro_cx - 12.0, y: ctrl_y - 12.0, w: 24.0, h: 24.0 };
            let ro_hover = cursor_pos.map(|(px, py)| ro_rect.contains(px, py)).unwrap_or(false);
            draw_romaji_button_ex(buf, text_renderer, ro_cx, ctrl_y, 18.0, state.show_romaji, ro_hover, opacity, is_light);
            self.click_targets.push((ro_rect, ClickAction::ToggleRomaji));
        }

        // Playback Controls Cluster centered around pb_center = x + 150.0
        let pb_center = x + 150.0;
        let ctrl_icon_col = palette.icon_col;
        let play_icon_col = palette.icon_col;
        let hover_bg = if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.14 * opacity)
        };

        // Seek Backward (-5s)
        let seek_back_rect = Rect { x: pb_center - 68.0, y: ctrl_y - 12.0, w: 24.0, h: 24.0 };
        let seek_back_hover = cursor_pos.map(|(px, py)| seek_back_rect.contains(px, py)).unwrap_or(false);
        draw_seek_backward_button_ex(buf, text_renderer, pb_center - 56.0, ctrl_y, 18.0, seek_back_hover, opacity, is_light);
        self.click_targets.push((seek_back_rect, ClickAction::SeekRelative(-5)));

        // Prev Track
        let prev_rect = Rect { x: pb_center - 40.0, y: ctrl_y - 12.0, w: 24.0, h: 24.0 };
        let prev_hover = cursor_pos.map(|(px, py)| prev_rect.contains(px, py)).unwrap_or(false);
        if prev_hover {
            draw_circle(buf, pb_center - 28.0, ctrl_y, 11.0, hover_bg);
        }
        draw_prev_icon(buf, pb_center - 34.0, ctrl_y - 5.0, 11.0, ctrl_icon_col);
        self.click_targets.push((prev_rect, ClickAction::SkipPrev));

        // Play/Pause
        let play_rect = Rect { x: pb_center - 13.0, y: ctrl_y - 13.0, w: 26.0, h: 26.0 };
        let play_hover = cursor_pos.map(|(px, py)| play_rect.contains(px, py)).unwrap_or(false);
        let play_bg = if is_light {
            if play_hover {
                Color::rgba(0, 0, 0, 0.18 * opacity)
            } else {
                Color::rgba(0, 0, 0, 0.10 * opacity)
            }
        } else {
            if play_hover {
                Color::rgba(255, 255, 255, 0.28 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.16 * opacity)
            }
        };
        draw_circle(buf, pb_center, ctrl_y, 13.0, play_bg);
        if state.media_info.is_playing {
            draw_pause_icon(buf, pb_center - 5.0, ctrl_y - 5.0, 11.0, play_icon_col);
        } else {
            draw_play_icon(buf, pb_center - 4.5, ctrl_y - 5.0, 11.0, play_icon_col);
        }
        self.click_targets.push((play_rect, ClickAction::TogglePlayPause));

        // Next Track
        let next_rect = Rect { x: pb_center + 16.0, y: ctrl_y - 12.0, w: 24.0, h: 24.0 };
        let next_hover = cursor_pos.map(|(px, py)| next_rect.contains(px, py)).unwrap_or(false);
        if next_hover {
            draw_circle(buf, pb_center + 28.0, ctrl_y, 11.0, hover_bg);
        }
        draw_next_icon(buf, pb_center + 23.0, ctrl_y - 5.0, 11.0, ctrl_icon_col);
        self.click_targets.push((next_rect, ClickAction::SkipNext));

        // Seek Forward (+5s)
        let seek_fwd_rect = Rect { x: pb_center + 44.0, y: ctrl_y - 12.0, w: 24.0, h: 24.0 };
        let seek_fwd_hover = cursor_pos.map(|(px, py)| seek_fwd_rect.contains(px, py)).unwrap_or(false);
        draw_seek_forward_button_ex(buf, text_renderer, pb_center + 56.0, ctrl_y, 18.0, seek_fwd_hover, opacity, is_light);
        self.click_targets.push((seek_fwd_rect, ClickAction::SeekRelative(5)));

        // Right Column: Synced Lyrics Display (clean borderless transition, zero divider line)
        let lyrics_x = x + left_w + 20.0;
        let lyrics_max_w = w - left_w - 36.0;

        let (no_lyr_head, no_lyr_sub) = (
            palette.primary_fg,
            palette.secondary_fg,
        );

        if !has_track || lyrics.lines.is_empty() {
            // Clean fallback state when no track is playing or lyrics not found
            text_renderer.draw_text_truncated(
                buf,
                "No lyrics available",
                lyrics_x,
                y + 70.0,
                14.0,
                lyrics_max_w,
                no_lyr_head,
                true,
            );
            text_renderer.draw_text_truncated(
                buf,
                "Play music on Spotify or your browser to view lyrics",
                lyrics_x,
                y + 94.0,
                11.0,
                lyrics_max_w,
                no_lyr_sub,
                false,
            );
            return;
        }

        let playback_time = state.get_current_playback_time();
        let active_idx = lyrics.get_active_index(playback_time);
        let active_lines = if state.show_romaji && lyrics.has_romaji() {
            &lyrics.romaji_lines
        } else {
            &lyrics.lines
        };

        let mut cache = self.lyrics_layout_cache.take();
        {
            let layouts = Self::ensure_cached_lyric_layouts(
                &mut cache,
                text_renderer,
                lyrics,
                self.active_lyrics_version,
                lyrics_max_w,
                state.show_romaji,
            );
            let scroll_y = state.lyrics_scroll_y;
            let line_step = 18.0f32;
            let center_lyric_y = y + 74.0;

            for (i, item) in layouts.iter().enumerate() {
                let line_y = center_lyric_y + (item.y_offset - scroll_y);

                // Safe vertical bounds: culls lines crossing top or bottom border
                if line_y < y + 10.0 || line_y > y + 122.0 {
                    continue;
                }

                let dist = if item.is_wrapped {
                    (line_y + 9.0 - center_lyric_y).abs()
                } else {
                    (line_y - center_lyric_y).abs()
                };
                let is_active = i == active_idx;

                // Opacity fades smoothly to zero near top and bottom borders (Apple Music style)
                let fade = if dist > 44.0 {
                    0.0
                } else {
                    (1.0 - (dist / 44.0).powi(2)).clamp(0.0, 1.0)
                };

                if fade <= 0.01 && !is_active {
                    continue;
                }

                let (font_size, color) = if is_active {
                    (13.5, palette.primary_fg)
                } else {
                    let inactive_col = if is_light {
                        Color::rgba(71, 85, 105, (0.75 * fade) * opacity)
                    } else {
                        Color::rgba(148, 163, 184, (0.75 * fade) * opacity)
                    };
                    (11.0, inactive_col)
                };

                let Some((_, raw_text)) = active_lines.get(i) else {
                    continue;
                };
                let l1 = &raw_text[item.line1.0..item.line1.1];

                match item.line2 {
                    None => {
                        let line_rect = Rect {
                            x: lyrics_x - 8.0,
                            y: line_y - 12.0,
                            w: lyrics_max_w + 16.0,
                            h: 24.0,
                        };
                        self.click_targets.push((line_rect, ClickAction::SeekMedia(item.timestamp as u32)));

                        text_renderer.draw_text_truncated(
                            buf,
                            l1,
                            lyrics_x,
                            line_y + 4.0,
                            font_size,
                            lyrics_max_w,
                            color,
                            is_active,
                        );
                    }
                    Some((l2s, l2e)) => {
                        let l2 = &raw_text[l2s..l2e];
                        let line_rect = Rect {
                            x: lyrics_x - 8.0,
                            y: line_y - 12.0,
                            w: lyrics_max_w + 16.0,
                            h: 38.0,
                        };
                        self.click_targets.push((line_rect, ClickAction::SeekMedia(item.timestamp as u32)));

                        text_renderer.draw_text_truncated(
                            buf,
                            l1,
                            lyrics_x,
                            line_y + 4.0,
                            font_size,
                            lyrics_max_w,
                            color,
                            is_active,
                        );
                        if line_y + 4.0 + line_step <= y + 124.0 {
                            text_renderer.draw_text_truncated(
                                buf,
                                l2,
                                lyrics_x,
                                line_y + 4.0 + line_step,
                                font_size,
                                lyrics_max_w,
                                color,
                                is_active,
                            );
                        }
                    }
                }
            }
        }
        self.lyrics_layout_cache = cache;
    }

    /// Mode: Weather - Clean Apple Weather widget with live conditions, temperatures, and metrics
    fn render_weather(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let _ = h;
        let palette = SemanticPalette::new(is_light, opacity);

        // Top Header: Battery Ring + Date & Time + Soundwave
        self.render_header_bar(buf, text_renderer, x, y, w, state, opacity, is_light);

        // Sun / Moon Theme Toggle in top-left
        let theme_rect = Rect {
            x: x + 16.0,
            y: y + 9.0,
            w: 38.0,
            h: 18.0,
        };
        let theme_hover = cursor_pos
            .map(|(px, py)| theme_rect.contains(px, py))
            .unwrap_or(false);
        draw_theme_toggle_animated(
            buf,
            theme_rect.x,
            theme_rect.y,
            theme_rect.w,
            theme_rect.h,
            state.theme_spring.current,
            theme_hover,
            opacity,
        );
        self.click_targets
            .push((theme_rect, ClickAction::ToggleGlassTheme));

        // Top Interactive Navbar Dock (positioned directly under Date & Time)
        let indicator_y = y + 38.0;
        let center_x = x + w * 0.5;
        self.render_bottom_navigation_dock(buf, text_renderer, center_x, indicator_y, state, opacity, cursor_pos, is_light);

        // Navigation Arrows:
        // Left Nav Arrow (<) back to Music
        let prev_btn_rect = Rect { x: x + 10.0, y: y + 76.0, w: 22.0, h: 24.0 };
        let prev_hover = cursor_pos.map(|(px, py)| prev_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + 21.0, y + 88.0, 10.5, false, prev_hover, opacity, is_light);
        self.click_targets.push((prev_btn_rect, ClickAction::PrevPage));

        // Right Nav Arrow (>) forward to File Shelf
        let next_btn_rect = Rect { x: x + w - 32.0, y: y + 76.0, w: 22.0, h: 24.0 };
        let next_hover = cursor_pos.map(|(px, py)| next_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + w - 21.0, y + 88.0, 10.5, true, next_hover, opacity, is_light);
        self.click_targets.push((next_btn_rect, ClickAction::NextPage));

        // Left Side: Hero Weather Section (Icon + Big Temp + Condition) + Interactive Location Pin Pill
        let hero_card_rect = Rect {
            x: x + 35.0,
            y: y + 60.0,
            w: 107.0,
            h: 58.0,
        };
        let hero_hover = cursor_pos.map(|(px, py)| hero_card_rect.contains(px, py)).unwrap_or(false);
        if hero_hover {
            draw_rounded_rect(
                buf,
                hero_card_rect.x,
                hero_card_rect.y,
                hero_card_rect.w,
                hero_card_rect.h,
                10.0,
                palette.card_bg,
            );
            draw_rounded_rect_stroke(
                buf,
                hero_card_rect.x,
                hero_card_rect.y,
                hero_card_rect.w,
                hero_card_rect.h,
                10.0,
                1.0,
                palette.card_stroke,
            );
        }
        self.click_targets.push((hero_card_rect, ClickAction::RefreshWeather));

        let hero_cx = x + 59.0;
        let hero_cy = y + 80.0;
        draw_weather_icon(
            buf,
            hero_cx,
            hero_cy,
            34.0,
            state.weather.condition(),
            state.weather.is_day,
            palette.icon_col,
        );

        let temp_str = state.weather.format_temp_compact();
        text_renderer.draw_text(
            buf,
            &temp_str,
            x + 89.0,
            y + 90.0,
            27.0,
            palette.primary_fg,
            true,
        );

        // Weather Condition Text (e.g. "Partly Cloudy", "Overcast")
        let cond_text = state.weather.condition_text();
        text_renderer.draw_text_truncated(
            buf,
            cond_text,
            x + 40.0,
            y + 111.0,
            11.0,
            98.0,
            palette.secondary_fg,
            true,
        );

        // Interactive Location Pin Pill (click to open inline Pin Weather City editor)
        let accent_blue = if is_light {
            Color::rgba(2, 132, 199, 0.96 * opacity)
        } else {
            Color::rgba(56, 189, 248, 0.96 * opacity)
        };
        let accent_blue_soft = if is_light {
            Color::rgba(2, 132, 199, 0.14 * opacity)
        } else {
            Color::rgba(56, 189, 248, 0.16 * opacity)
        };
        let accent_blue_stroke = if is_light {
            Color::rgba(2, 132, 199, 0.45 * opacity)
        } else {
            Color::rgba(56, 189, 248, 0.50 * opacity)
        };
        let accent_red = if is_light {
            Color::rgba(220, 38, 38, 0.96 * opacity)
        } else {
            Color::rgba(248, 113, 113, 0.98 * opacity)
        };
        let loc_pill_rect = Rect {
            x: x + 35.0,
            y: y + 121.0,
            w: 107.0,
            h: 22.0,
        };
        let loc_hover = cursor_pos
            .map(|(px, py)| loc_pill_rect.contains(px, py))
            .unwrap_or(false);
        let loc_bg = if loc_hover || state.weather_city_input_active {
            palette.btn_hover_bg
        } else {
            palette.btn_bg
        };
        let loc_stroke = if state.weather_is_manual || state.weather_city_input_active {
            accent_blue_stroke
        } else {
            palette.card_stroke
        };
        draw_rounded_rect(
            buf,
            loc_pill_rect.x,
            loc_pill_rect.y,
            loc_pill_rect.w,
            loc_pill_rect.h,
            11.0,
            loc_bg,
        );
        draw_rounded_rect_stroke(
            buf,
            loc_pill_rect.x,
            loc_pill_rect.y,
            loc_pill_rect.w,
            loc_pill_rect.h,
            11.0,
            1.0,
            loc_stroke,
        );

        let city_text = if !state.weather.is_loaded {
            "Set City".to_string()
        } else if state.weather.is_offline {
            format!("{} (Off)", state.weather.city)
        } else {
            state.weather.city.clone()
        };
        let pin_col = if state.weather_is_manual || state.weather_city_input_active {
            accent_blue
        } else {
            palette.secondary_fg
        };
        let city_fg = if loc_hover || state.weather_city_input_active {
            palette.primary_fg
        } else {
            palette.secondary_fg
        };
        draw_location_pin(buf, x + 45.5, y + 132.0, 8.5, pin_col);
        text_renderer.draw_text_truncated(
            buf,
            &city_text,
            x + 54.0,
            y + 135.5,
            10.0,
            82.0,
            city_fg,
            state.weather_is_manual || state.weather_city_input_active,
        );
        self.click_targets.push((
            loc_pill_rect,
            if state.weather_city_input_active {
                ClickAction::WeatherCancelCity
            } else {
                ClickAction::WeatherPromptCity
            },
        ));

        // Right Pane: Inline Pin Weather City Editor OR 4 Frosted Glass Metric Pills (2x2 Grid)
        let grid_x = x + 148.0;
        let glass_card_bg = palette.card_bg;
        let glass_card_border = palette.card_stroke;

        if state.weather_city_input_active {
            let panel_y = y + 60.0;
            let panel_w = 220.0;
            let panel_h = 83.0;
            draw_rounded_rect(buf, grid_x, panel_y, panel_w, panel_h, 10.0, glass_card_bg);
            draw_rounded_rect_stroke(
                buf,
                grid_x,
                panel_y,
                panel_w,
                panel_h,
                10.0,
                1.0,
                glass_card_border,
            );

            // Header row: title + Auto reset pill
            let (title_text, title_col) = if state.weather_city_searching {
                ("Searching city...", accent_blue)
            } else {
                ("Pin Weather City", palette.primary_fg)
            };
            text_renderer.draw_text(
                buf,
                title_text,
                x + 157.0,
                y + 76.5,
                9.5,
                title_col,
                true,
            );

            let auto_rect = Rect {
                x: x + 318.0,
                y: y + 65.0,
                w: 42.0,
                h: 16.0,
            };
            let auto_hover = cursor_pos
                .map(|(px, py)| auto_rect.contains(px, py))
                .unwrap_or(false);
            let auto_bg = if state.weather_is_manual {
                if auto_hover {
                    accent_blue_soft
                } else {
                    Color::rgba(accent_blue.r, accent_blue.g, accent_blue.b, 0.14 * opacity)
                }
            } else if auto_hover {
                palette.btn_hover_bg
            } else {
                palette.btn_bg
            };
            let auto_stroke = if state.weather_is_manual {
                accent_blue_stroke
            } else {
                palette.card_stroke
            };
            let auto_fg = if state.weather_is_manual {
                accent_blue
            } else {
                palette.secondary_fg
            };
            draw_rounded_rect(
                buf,
                auto_rect.x,
                auto_rect.y,
                auto_rect.w,
                auto_rect.h,
                8.0,
                auto_bg,
            );
            draw_rounded_rect_stroke(
                buf,
                auto_rect.x,
                auto_rect.y,
                auto_rect.w,
                auto_rect.h,
                8.0,
                1.0,
                auto_stroke,
            );
            let (aw, _) = text_renderer.measure_text("Auto", 8.5, true);
            text_renderer.draw_text(
                buf,
                "Auto",
                auto_rect.x + (auto_rect.w - aw) * 0.5,
                auto_rect.y + 11.2,
                8.5,
                auto_fg,
                true,
            );
            self.click_targets
                .push((auto_rect, ClickAction::WeatherUseAutoLocation));

            // Unified TextInput box
            let input_rect = Rect {
                x: x + 156.0,
                y: y + 85.0,
                w: 204.0,
                h: 26.0,
            };
            let (input_bg, input_text_col) = if is_light {
                (
                    Color::rgba(240, 243, 246, 0.96 * opacity),
                    Color::rgba(15, 23, 42, 0.98 * opacity),
                )
            } else {
                (
                    Color::rgba(18, 22, 28, 0.96 * opacity),
                    Color::rgba(255, 255, 255, 0.98 * opacity),
                )
            };
            let input_stroke = if state.weather_city_error.is_some() {
                accent_red
            } else {
                Color::rgba(accent_blue.r, accent_blue.g, accent_blue.b, 0.55 * opacity)
            };
            draw_rounded_rect(
                buf,
                input_rect.x,
                input_rect.y,
                input_rect.w,
                input_rect.h,
                7.0,
                input_bg,
            );
            draw_rounded_rect_stroke(
                buf,
                input_rect.x,
                input_rect.y,
                input_rect.w,
                input_rect.h,
                7.0,
                1.0,
                input_stroke,
            );

            let text_rect = Rect {
                x: input_rect.x,
                y: input_rect.y,
                w: input_rect.w - 38.0,
                h: input_rect.h,
            };
            self.click_targets
                .push((text_rect, ClickAction::WeatherFocusCityInput));

            state.weather_city_input.render(
                buf,
                text_renderer,
                input_rect.x,
                input_rect.y,
                input_rect.w - 38.0,
                input_rect.h,
                10.0,
                input_text_col,
                "City or City, Country",
                !state.weather_city_searching,
                false,
                opacity,
                state.anim_time,
            );

            // Inline ✓ Save & × Cancel
            let ok_rect = Rect {
                x: input_rect.x + input_rect.w - 36.0,
                y: input_rect.y + 2.0,
                w: 16.0,
                h: 22.0,
            };
            let ok_hover = cursor_pos
                .map(|(px, py)| ok_rect.contains(px, py))
                .unwrap_or(false);
            let ok_col = if state.weather_city_searching {
                palette.muted_fg
            } else if ok_hover {
                Color::rgba(34, 197, 94, 1.0 * opacity)
            } else {
                Color::rgba(34, 197, 94, 0.78 * opacity)
            };
            text_renderer.draw_text(
                buf,
                "✓",
                ok_rect.x + 2.5,
                ok_rect.y + 15.5,
                12.0,
                ok_col,
                true,
            );
            if !state.weather_city_searching {
                self.click_targets
                    .push((ok_rect, ClickAction::WeatherCommitCity));
            }

            let cancel_rect = Rect {
                x: input_rect.x + input_rect.w - 18.0,
                y: input_rect.y + 2.0,
                w: 16.0,
                h: 22.0,
            };
            let cancel_hover = cursor_pos
                .map(|(px, py)| cancel_rect.contains(px, py))
                .unwrap_or(false);
            let cancel_col = if cancel_hover {
                accent_red
            } else {
                palette.muted_fg
            };
            text_renderer.draw_text(
                buf,
                "×",
                cancel_rect.x + 2.5,
                cancel_rect.y + 15.5,
                13.0,
                cancel_col,
                true,
            );
            self.click_targets
                .push((cancel_rect, ClickAction::WeatherCancelCity));

            // Footer status / validation error / hint
            if state.weather_city_searching {
                text_renderer.draw_text_truncated(
                    buf,
                    "Verifying via Open-Meteo / OSM...",
                    x + 157.0,
                    y + 129.0,
                    9.0,
                    202.0,
                    accent_blue,
                    false,
                );
            } else if let Some(err) = state.weather_city_error.as_deref() {
                text_renderer.draw_text_truncated(
                    buf,
                    err,
                    x + 157.0,
                    y + 129.0,
                    9.0,
                    202.0,
                    accent_red,
                    true,
                );
            } else if state.weather_is_manual {
                text_renderer.draw_text_truncated(
                    buf,
                    "Pinned \u{00B7} Enter to save, Auto to reset",
                    x + 157.0,
                    y + 129.0,
                    8.5,
                    202.0,
                    palette.muted_fg,
                    false,
                );
            } else {
                text_renderer.draw_text_truncated(
                    buf,
                    "e.g. Tokyo, Seoul, or Bandung, ID",
                    x + 157.0,
                    y + 129.0,
                    8.5,
                    202.0,
                    palette.muted_fg,
                    false,
                );
            }
            return;
        }

        let col_w = 106.0;
        let col_gap = 8.0;
        let row_h = 36.0;
        let row1_y = y + 60.0;
        let row2_y = y + 102.0;

        // Pill 1: High / Low
        let p1_x = grid_x;
        let p1_y = row1_y;
        draw_rounded_rect(buf, p1_x, p1_y, col_w, row_h, 8.0, glass_card_bg);
        draw_rounded_rect_stroke(buf, p1_x, p1_y, col_w, row_h, 8.0, 1.0, glass_card_border);
        text_renderer.draw_text(buf, "RANGE", p1_x + 10.0, p1_y + 12.0, 8.5, palette.muted_fg, true);
        let hl_str = if !state.weather.is_loaded {
            "-- / --".to_string()
        } else {
            format!("{:.0}° / {:.0}°", state.weather.temp_max.round(), state.weather.temp_min.round())
        };
        text_renderer.draw_text(buf, &hl_str, p1_x + 10.0, p1_y + 26.0, 11.0, palette.primary_fg, true);

        // Pill 2: Feels Like
        let p2_x = grid_x + col_w + col_gap;
        let p2_y = row1_y;
        draw_rounded_rect(buf, p2_x, p2_y, col_w, row_h, 8.0, glass_card_bg);
        draw_rounded_rect_stroke(buf, p2_x, p2_y, col_w, row_h, 8.0, 1.0, glass_card_border);
        text_renderer.draw_text(buf, "FEELS LIKE", p2_x + 10.0, p2_y + 12.0, 8.5, palette.muted_fg, true);
        let feels_str = if !state.weather.is_loaded {
            "--".to_string()
        } else {
            format!("{:.0}°C", state.weather.apparent_temperature.round())
        };
        text_renderer.draw_text(buf, &feels_str, p2_x + 10.0, p2_y + 26.0, 11.0, palette.primary_fg, true);

        // Pill 3: Humidity
        let p3_x = grid_x;
        let p3_y = row2_y;
        draw_rounded_rect(buf, p3_x, p3_y, col_w, row_h, 8.0, glass_card_bg);
        draw_rounded_rect_stroke(buf, p3_x, p3_y, col_w, row_h, 8.0, 1.0, glass_card_border);
        text_renderer.draw_text(buf, "HUMIDITY", p3_x + 10.0, p3_y + 12.0, 8.5, palette.muted_fg, true);
        let hum_str = if !state.weather.is_loaded {
            "--%".to_string()
        } else {
            format!("{}%", state.weather.relative_humidity)
        };
        text_renderer.draw_text(buf, &hum_str, p3_x + 10.0, p3_y + 26.0, 11.0, palette.primary_fg, true);

        // Pill 4: Wind Speed
        let p4_x = grid_x + col_w + col_gap;
        let p4_y = row2_y;
        draw_rounded_rect(buf, p4_x, p4_y, col_w, row_h, 8.0, glass_card_bg);
        draw_rounded_rect_stroke(buf, p4_x, p4_y, col_w, row_h, 8.0, 1.0, glass_card_border);
        text_renderer.draw_text(buf, "WIND", p4_x + 10.0, p4_y + 12.0, 8.5, palette.muted_fg, true);
        let wind_str = if !state.weather.is_loaded {
            "--".to_string()
        } else {
            format!("{:.1} km/h", state.weather.wind_speed)
        };
        text_renderer.draw_text(buf, &wind_str, p4_x + 10.0, p4_y + 26.0, 11.0, palette.primary_fg, true);
    }

    /// Mode 5: Shelf - Drag-and-drop file shelf, copy to clipboard, launch file
    fn render_shelf(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let _ = h;
        let palette = SemanticPalette::new(is_light, opacity);

        // Top Header
        let cy = y + 18.0;
        text_renderer.draw_text(buf, "Shelf", x + 16.0, cy + 5.0, 13.0, palette.primary_fg, true);

        // Center Time & Battery
        draw_battery_circle_ring_adaptive(buf, x + w * 0.5 - 72.0, cy, 6.0, state.battery_percent, state.is_charging, state.is_energy_saver, opacity, is_light);
        let header_time = get_formatted_header_time();
        text_renderer.draw_text(buf, &header_time, x + w * 0.5 - 58.0, cy + 4.0, 11.5, palette.primary_fg, true);

        // Top Interactive Navbar Dock (positioned directly under Date & Time)
        let indicator_y = y + 38.0;
        self.render_bottom_navigation_dock(buf, text_renderer, x + w * 0.5, indicator_y, state, opacity, cursor_pos, is_light);

        // Nav Arrows: < to Music, > to ToDo
        let prev_btn_rect = Rect { x: x + 12.0, y: y + 76.0, w: 24.0, h: 24.0 };
        let prev_hover = cursor_pos.map(|(px, py)| prev_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + 24.0, y + 88.0, 11.0, false, prev_hover, opacity, is_light);
        self.click_targets.push((prev_btn_rect, ClickAction::PrevPage));

        let next_btn_rect = Rect { x: x + w - 36.0, y: y + 76.0, w: 24.0, h: 24.0 };
        let next_hover = cursor_pos.map(|(px, py)| next_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + w - 24.0, y + 88.0, 11.0, true, next_hover, opacity, is_light);
        self.click_targets.push((next_btn_rect, ClickAction::NextPage));

        // Shelf Container Box
        let box_x = x + 44.0;
        let box_y = y + 60.0;
        let box_w = w - 88.0;
        let box_h = 76.0;

        let hover_p = state.shelf_drop_hover_spring.current.clamp(0.0, 1.0);
        let flash_p = state.shelf_drop_flash_spring.current.clamp(0.0, 1.0);

        draw_rounded_rect(buf, box_x, box_y, box_w, box_h, 12.0, palette.card_bg);
        if hover_p > 0.02 {
            draw_rounded_rect(
                buf,
                box_x,
                box_y,
                box_w,
                box_h,
                12.0,
                Color::rgba(56, 189, 248, 0.14 * hover_p * opacity),
            );
            draw_rounded_rect_stroke(
                buf,
                box_x,
                box_y,
                box_w,
                box_h,
                12.0,
                1.5,
                Color::rgba(56, 189, 248, (0.45 + 0.45 * hover_p) * opacity),
            );
        } else {
            draw_rounded_rect_stroke(buf, box_x, box_y, box_w, box_h, 12.0, 1.0, palette.card_stroke);
        }
        if flash_p > 0.02 {
            draw_rounded_rect_stroke(
                buf,
                box_x - 1.0,
                box_y - 1.0,
                box_w + 2.0,
                box_h + 2.0,
                13.0,
                1.8,
                Color::rgba(52, 211, 153, 0.78 * flash_p * opacity),
            );
        }

        if state.shelf.items.is_empty() && hover_p <= 0.15 {
            let empty_a = opacity * (1.0 - hover_p / 0.15).clamp(0.0, 1.0);
            let center_box_x = box_x + box_w * 0.5;
            let muted_col = Color::rgba(
                palette.muted_fg.r,
                palette.muted_fg.g,
                palette.muted_fg.b,
                palette.muted_fg.a * empty_a,
            );
            let prim_col = Color::rgba(
                palette.primary_fg.r,
                palette.primary_fg.g,
                palette.primary_fg.b,
                palette.primary_fg.a * empty_a,
            );
            let sec_col = Color::rgba(
                palette.secondary_fg.r,
                palette.secondary_fg.g,
                palette.secondary_fg.b,
                palette.secondary_fg.a * empty_a,
            );
            draw_rounded_rect(buf, center_box_x - 10.0, box_y + 12.0, 20.0, 10.0, 2.0, muted_col);
            draw_circle(buf, center_box_x, box_y + 10.0, 2.0, muted_col);

            let empty_title = "Drop files, screenshots, or text";
            let (title_w, _) = text_renderer.measure_text(empty_title, 11.5, true);
            text_renderer.draw_text(
                buf,
                empty_title,
                center_box_x - title_w * 0.5,
                box_y + 40.0,
                11.5,
                prim_col,
                true,
            );
            let empty_sub = "Drag out anytime · click to copy & use";
            let (sub_w, _) = text_renderer.measure_text(empty_sub, 9.5, false);
            text_renderer.draw_text(
                buf,
                empty_sub,
                center_box_x - sub_w * 0.5,
                box_y + 56.0,
                9.5,
                sec_col,
                false,
            );
        } else if !state.shelf.items.is_empty() {
            let existing_factor = (1.0 - hover_p * 0.94).clamp(0.0, 1.0);
            if existing_factor > 0.03 {
                let item_count = state.shelf.items.len();

                for (i, item) in state.shelf.items.iter().enumerate() {
                    let card_rect = self.get_shelf_card_rect(i, item_count, x, y, w);
                    let is_hovered = cursor_pos.map(|(px, py)| card_rect.contains(px, py)).unwrap_or(false);

                    let enter = item.enter_spring.current.clamp(0.0, 1.18);
                    let enter_a = enter.clamp(0.0, 1.0) * existing_factor;
                    let mut anim_scale = (0.78 + 0.22 * enter) * (1.0 - 0.06 * hover_p);
                    // Drop-in glides smoothly down from above like landing into a tray
                    let mut dy_offset = -(1.0 - enter) * 18.0;
                    let drag_dim = if state.dragging_shelf_index == Some(i) { 0.50 } else { 1.0 };
                    let mut card_alpha = opacity * enter_a;

                    if state.dragging_shelf_index == Some(i) {
                        let drag_p = state.shelf_drag_out_spring.current.clamp(0.0, 1.0);
                        draw_rounded_rect(
                            buf,
                            card_rect.x,
                            card_rect.y,
                            card_rect.w,
                            card_rect.h,
                            8.0,
                            Color::rgba(56, 189, 248, 0.10 * drag_p * opacity),
                        );
                        draw_rounded_rect_stroke(
                            buf,
                            card_rect.x,
                            card_rect.y,
                            card_rect.w,
                            card_rect.h,
                            8.0,
                            1.2,
                            Color::rgba(56, 189, 248, 0.55 * drag_p * opacity),
                        );
                        anim_scale *= 1.0 - 0.04 * drag_p;
                        dy_offset -= 6.0 * drag_p;
                        card_alpha *= 1.0 - 0.50 * drag_p;
                    }

                    let anim_w = card_rect.w * anim_scale;
                    let anim_h = card_rect.h * anim_scale;
                    let anim_x = card_rect.x + (card_rect.w - anim_w) * 0.5;
                    let anim_y = card_rect.y + (card_rect.h - anim_h) * 0.5 + dy_offset;

                    let card_bg = if is_hovered {
                        Color::rgba(
                            palette.btn_hover_bg.r,
                            palette.btn_hover_bg.g,
                            palette.btn_hover_bg.b,
                            palette.btn_hover_bg.a * enter_a * drag_dim,
                        )
                    } else {
                        Color::rgba(
                            palette.btn_bg.r,
                            palette.btn_bg.g,
                            palette.btn_bg.b,
                            palette.btn_bg.a * enter_a * drag_dim,
                        )
                    };
                    draw_rounded_rect(buf, anim_x, anim_y, anim_w, anim_h, 8.0 * anim_scale, card_bg);

                    let just_added = (1.0 - enter).max(0.0);
                    if just_added > 0.03 {
                        draw_rounded_rect_stroke(
                            buf,
                            anim_x,
                            anim_y,
                            anim_w,
                            anim_h,
                            8.0 * anim_scale,
                            1.5,
                            Color::rgba(52, 211, 153, 0.85 * just_added * opacity),
                        );
                    }

                    if item.icon_width > 0 && item.icon_height > 0 && !item.icon_pixels.is_empty() {
                        let max_icon_w = (anim_w - 10.0).min(48.0).max(16.0);
                        let max_icon_h = 32.0 * anim_scale;
                        let iw_f = item.icon_width as f32;
                        let ih_f = item.icon_height as f32;
                        let fit = (max_icon_w / iw_f).min(max_icon_h / ih_f).min(2.0);
                        let dw = (iw_f * fit).max(1.0);
                        let dh = (ih_f * fit).max(1.0);
                        let ix = anim_x + (anim_w - dw) * 0.5;
                        let iy = anim_y + 5.0 * anim_scale + (max_icon_h - dh) * 0.5;
                        buf.blend_icon_scaled(
                            ix,
                            iy,
                            dw,
                            dh,
                            &item.icon_pixels,
                            item.icon_width,
                            item.icon_height,
                            card_alpha,
                        );
                    }

                    let name_col = Color::rgba(
                        palette.primary_fg.r,
                        palette.primary_fg.g,
                        palette.primary_fg.b,
                        palette.primary_fg.a * enter_a * drag_dim,
                    );
                    let size_col = Color::rgba(
                        palette.secondary_fg.r,
                        palette.secondary_fg.g,
                        palette.secondary_fg.b,
                        palette.secondary_fg.a * enter_a * drag_dim,
                    );
                    text_renderer.draw_text_truncated(
                        buf,
                        &item.name,
                        anim_x + 4.0,
                        anim_y + 48.0 * anim_scale,
                        9.0,
                        anim_w - 8.0,
                        name_col,
                        true,
                    );
                    text_renderer.draw_text_truncated(
                        buf,
                        &item.size_formatted,
                        anim_x + 4.0,
                        anim_y + 58.0 * anim_scale,
                        8.0,
                        anim_w - 8.0,
                        size_col,
                        false,
                    );

                    // Clicking card copies to clipboard (ready to Ctrl+V into WhatsApp/Discord/Notepad)!
                    if hover_p < 0.25 {
                        self.click_targets.push((card_rect, ClickAction::OpenShelfItem(i)));

                        if is_hovered && state.dragging_shelf_index != Some(i) {
                            let remove_rect = Rect {
                                x: card_rect.x + card_rect.w - 14.0,
                                y: card_rect.y + 2.0,
                                w: 12.0,
                                h: 12.0,
                            };
                            draw_close_button(buf, remove_rect.x + 6.0, remove_rect.y + 6.0, 5.5, true);
                            self.click_targets.push((remove_rect, ClickAction::RemoveShelfItem(i)));
                        }
                    }
                }
            }
        }

        // Dedicated animated drop landing zone shown ONLY while hovering an external drag-in over Notch
        if hover_p > 0.03 {
            let dz_a = hover_p * opacity;
            let pulse = 0.72 + 0.28 * (state.anim_time * 5.0).sin().abs();
            draw_rounded_rect(
                buf,
                box_x + 3.0,
                box_y + 3.0,
                box_w - 6.0,
                box_h - 6.0,
                10.0,
                Color::rgba(14, 165, 233, 0.16 * dz_a),
            );
            draw_rounded_rect_stroke(
                buf,
                box_x + 3.0,
                box_y + 3.0,
                box_w - 6.0,
                box_h - 6.0,
                10.0,
                1.6,
                Color::rgba(56, 189, 248, (0.45 + 0.45 * pulse) * dz_a),
            );

            let cx = box_x + box_w * 0.5;
            let bob = (state.anim_time * 5.5).sin() * 2.8;
            let arrow_col = Color::rgba(56, 189, 248, 0.96 * dz_a);
            let ay = box_y + 16.0 + bob;
            // Downward drop arrow (stem + angled chevron + tray cradle)
            draw_rounded_rect(buf, cx - 1.4, ay - 6.0, 2.8, 11.0, 1.2, arrow_col);
            draw_circle(buf, cx - 3.6, ay + 2.5, 1.5, arrow_col);
            draw_circle(buf, cx + 3.6, ay + 2.5, 1.5, arrow_col);
            draw_circle(buf, cx, ay + 5.2, 1.6, arrow_col);
            draw_rounded_rect(buf, cx - 9.0, box_y + 27.0, 18.0, 2.2, 1.0, Color::rgba(56, 189, 248, 0.75 * dz_a));

            let drop_title = "Drop here to add to Shelf";
            let (dtw, _) = text_renderer.measure_text(drop_title, 11.5, true);
            text_renderer.draw_text(
                buf,
                drop_title,
                cx - dtw * 0.5,
                box_y + 46.0,
                11.5,
                Color::rgba(palette.primary_fg.r, palette.primary_fg.g, palette.primary_fg.b, dz_a),
                true,
            );
            let sub_msg = format!("Release to save · {}/5 items", state.shelf.items.len());
            let (smw, _) = text_renderer.measure_text(&sub_msg, 9.2, false);
            text_renderer.draw_text(
                buf,
                &sub_msg,
                cx - smw * 0.5,
                box_y + 61.0,
                9.2,
                Color::rgba(palette.secondary_fg.r, palette.secondary_fg.g, palette.secondary_fg.b, dz_a),
                false,
            );
        }
    }

    /// Mode 6: To-do - Clean typography spacing, task statistics, scrollable task items
    fn render_todo(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let _ = h;
        let palette = SemanticPalette::new(is_light, opacity);

        // Top Header
        let cy = y + 18.0;
        text_renderer.draw_text(buf, "TodoList", x + 16.0, cy + 5.0, 13.0, palette.primary_fg, true);

        // Center Time & Battery
        draw_battery_circle_ring_adaptive(buf, x + w * 0.5 - 72.0, cy, 6.0, state.battery_percent, state.is_charging, state.is_energy_saver, opacity, is_light);
        let header_time = get_formatted_header_time();
        text_renderer.draw_text(buf, &header_time, x + w * 0.5 - 58.0, cy + 4.0, 11.5, palette.primary_fg, true);

        // Right side: Sound wave if media playing
        if state.media_info.is_playing {
            self.draw_and_record_sound_wave(buf, x + w - 38.0, cy - 6.0, 22.0, 12.0, true, state.anim_time, opacity, is_light);
        }

        // Top Interactive Navbar Dock (positioned directly under Date & Time)
        let indicator_y = y + 38.0;
        self.render_bottom_navigation_dock(buf, text_renderer, x + w * 0.5, indicator_y, state, opacity, cursor_pos, is_light);

        // Prev Arrow Button (<) to cycle to Shelf
        let prev_btn_rect = Rect { x: x + 12.0, y: y + 76.0, w: 24.0, h: 24.0 };
        let prev_hover = cursor_pos.map(|(px, py)| prev_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + 24.0, y + 88.0, 11.0, false, prev_hover, opacity, is_light);
        self.click_targets.push((prev_btn_rect, ClickAction::PrevPage));

        // Next Arrow Button (>) to cycle to Calendar
        let next_btn_rect = Rect { x: x + w - 36.0, y: y + 76.0, w: 24.0, h: 24.0 };
        let next_hover = cursor_pos.map(|(px, py)| next_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + w - 24.0, y + 88.0, 11.0, true, next_hover, opacity, is_light);
        self.click_targets.push((next_btn_rect, ClickAction::NextPage));

        // LEFT COLUMN: Scrollable Task List Items with dynamic multi-line wrap
        let list_x = x + 38.0;
        let list_w = 224.0;
        let max_text_w = list_w - 36.0;
        let item_gap = 4.0;
        let max_list_bottom = y + 154.0;

        let mut cur_item_y = y + 60.0;
        let mut rendered_count = 0;

        for item in state.todo.items.iter().skip(state.todo.scroll_offset) {
            let lines = Self::wrap_todo_text(&item.text, max_text_w, text_renderer, 10.5, 3);
            let item_h = match lines.len() {
                0 | 1 => 24.0,
                2 => 38.0,
                _ => 52.0,
            };

            if rendered_count > 0 && cur_item_y + item_h > max_list_bottom {
                break;
            }

            let item_rect = Rect {
                x: list_x,
                y: cur_item_y,
                w: list_w,
                h: item_h,
            };
            let is_hovered = cursor_pos.map(|(px, py)| item_rect.contains(px, py)).unwrap_or(false);

            let item_bg = if item.done {
                if is_light {
                    Color::rgba(0, 0, 0, 0.02 * opacity)
                } else {
                    Color::rgba(255, 255, 255, 0.04 * opacity)
                }
            } else if is_hovered {
                palette.btn_hover_bg
            } else {
                palette.card_bg
            };
            draw_rounded_rect(buf, item_rect.x, item_rect.y, item_rect.w, item_rect.h, 7.0, item_bg);

            // Checkbox centered vertically in the pill
            let check_cx = item_rect.x + 14.0;
            let check_cy = item_rect.y + item_h * 0.5;
            draw_todo_checkbox_ex(buf, check_cx, check_cy, 6.5, item.done, is_hovered, opacity, is_light);

            // Task text lines
            let text_color = if item.done {
                palette.muted_fg
            } else {
                palette.primary_fg
            };

            for (line_idx, line) in lines.iter().enumerate() {
                let baseline_y = match lines.len() {
                    1 => item_rect.y + 16.0,
                    2 => item_rect.y + 15.5 + (line_idx as f32) * 13.5,
                    _ => item_rect.y + 15.0 + (line_idx as f32) * 13.5,
                };

                if line_idx + 1 == lines.len() {
                    text_renderer.draw_text_truncated(
                        buf,
                        line,
                        item_rect.x + 28.0,
                        baseline_y,
                        10.5,
                        max_text_w,
                        text_color,
                        false,
                    );
                } else {
                    text_renderer.draw_text(
                        buf,
                        line,
                        item_rect.x + 28.0,
                        baseline_y,
                        10.5,
                        text_color,
                        false,
                    );
                }
            }

            self.click_targets.push((item_rect, ClickAction::ToggleTodo(item.id)));

            cur_item_y += item_h + item_gap;
            rendered_count += 1;
        }

        // Scrollbar Indicator (on right edge of left task list)
        let total_items = state.todo.items.len();
        if total_items > rendered_count || state.todo.scroll_offset > 0 {
            let sb_x = list_x + list_w + 3.0;
            let sb_y = y + 54.0;
            let sb_h = 88.0;
            let visible_ratio = (rendered_count as f32 / total_items.max(1) as f32).clamp(0.2, 1.0);
            let thumb_h = (sb_h * visible_ratio).max(14.0);
            let max_scroll = total_items.saturating_sub(1).max(1);
            let scroll_frac = (state.todo.scroll_offset as f32 / max_scroll as f32).clamp(0.0, 1.0);
            let thumb_y = sb_y + scroll_frac * (sb_h - thumb_h);
            let thumb_col = if is_light { Color::rgba(0, 0, 0, 0.25 * opacity) } else { Color::rgba(255, 255, 255, 0.35 * opacity) };
            draw_rounded_rect(buf, sb_x, thumb_y, 3.0, thumb_h, 1.5, thumb_col);
        }

        // VERTICAL DIVIDER LINE between task list and right controls
        let div_x = x + 272.0;
        draw_rounded_rect(buf, div_x, y + 60.0, 1.0, 94.0, 0.5, palette.divider_col);

        // RIGHT COLUMN: Statistics "X/Y Task Done Today" & Action Controls
        let right_x = x + 288.0;
        let (done_cnt, total_cnt) = state.todo.counts();
        let score_str = format!("{}/{}", done_cnt, total_cnt);

        text_renderer.draw_text(
            buf,
            &score_str,
            right_x,
            y + 76.0,
            20.0,
            palette.primary_fg,
            true,
        );
        text_renderer.draw_text(
            buf,
            "Task Done Today",
            right_x,
            y + 96.0,
            10.5,
            palette.secondary_fg,
            false,
        );

        // Interactive Task Input Mode or Action Buttons (+ Add Task & ✎ Clear)
        if state.todo.is_input_active {
            let input_rect = Rect { x: right_x, y: y + 118.0, w: 146.0, h: 26.0 };
            let (input_bg, input_stroke, input_text_col) = if is_light {
                (
                    Color::rgba(240, 243, 246, 0.95 * opacity),
                    Color::rgba(0, 0, 0, 0.15 * opacity),
                    Color::rgba(15, 23, 42, 0.98 * opacity),
                )
            } else {
                (
                    Color::rgba(18, 22, 28, 0.95 * opacity),
                    Color::rgba(255, 255, 255, 0.35 * opacity),
                    Color::rgba(255, 255, 255, 0.98 * opacity),
                )
            };
            draw_rounded_rect(buf, input_rect.x, input_rect.y, input_rect.w, input_rect.h, 6.0, input_bg);
            draw_rounded_rect_stroke(buf, input_rect.x, input_rect.y, input_rect.w, input_rect.h, 6.0, 1.0, input_stroke);

            let text_rect = Rect { x: input_rect.x, y: input_rect.y, w: input_rect.w - 36.0, h: input_rect.h };
            self.click_targets.push((text_rect, ClickAction::TodoFocusInput));

            state.todo.input.render(
                buf,
                text_renderer,
                input_rect.x,
                input_rect.y,
                input_rect.w - 36.0,
                input_rect.h,
                10.0,
                input_text_col,
                "Type task...",
                true,
                false,
                opacity,
                state.anim_time,
            );

            // Save button (✓ vector checkmark)
            let ok_rect = Rect { x: input_rect.x + input_rect.w - 34.0, y: input_rect.y + 2.0, w: 16.0, h: 22.0 };
            let ok_hover = cursor_pos.map(|(px, py)| ok_rect.contains(px, py)).unwrap_or(false);
            let ok_col = if ok_hover { Color::rgba(34, 197, 94, 1.0 * opacity) } else { Color::rgba(34, 197, 94, 0.70 * opacity) };
            let ok_cx = ok_rect.x + 8.0;
            let ok_cy = ok_rect.y + 11.0;
            for i in 0..5 {
                let t = i as f32 / 4.0;
                draw_circle(buf, ok_cx - 3.5 + t * 2.0, ok_cy + t * 2.0, 0.9, ok_col);
            }
            for i in 0..7 {
                let t = i as f32 / 6.0;
                draw_circle(buf, ok_cx - 1.5 + t * 5.0, ok_cy + 2.0 - t * 6.0, 0.9, ok_col);
            }
            self.click_targets.push((ok_rect, ClickAction::CommitAddTask));

            // Cancel button (✕ vector cross)
            let cancel_rect = Rect { x: input_rect.x + input_rect.w - 18.0, y: input_rect.y + 2.0, w: 16.0, h: 22.0 };
            let cancel_hover = cursor_pos.map(|(px, py)| cancel_rect.contains(px, py)).unwrap_or(false);
            let cancel_col = if cancel_hover { Color::rgba(239, 68, 68, 1.0 * opacity) } else { Color::rgba(239, 68, 68, 0.70 * opacity) };
            let cancel_cx = cancel_rect.x + 8.0;
            let cancel_cy = cancel_rect.y + 11.0;
            for i in 0..8 {
                let t = (i as f32 / 7.0) * 6.0 - 3.0;
                draw_circle(buf, cancel_cx + t, cancel_cy + t, 0.9, cancel_col);
                draw_circle(buf, cancel_cx + t, cancel_cy - t, 0.9, cancel_col);
            }
            self.click_targets.push((cancel_rect, ClickAction::CancelAddTask));
        } else {
            // Buttons: + Add Task & ✎ Clear positioned cleanly at y = 118.0
            let add_btn_rect = Rect { x: right_x, y: y + 118.0, w: 76.0, h: 22.0 };
            let add_hover = cursor_pos.map(|(px, py)| add_btn_rect.contains(px, py)).unwrap_or(false);
            let add_bg = if add_hover { palette.btn_hover_bg } else { palette.btn_bg };
            draw_rounded_rect(buf, add_btn_rect.x, add_btn_rect.y, add_btn_rect.w, add_btn_rect.h, 6.0, add_bg);
            text_renderer.draw_text(buf, "+ Add Task", add_btn_rect.x + 8.0, add_btn_rect.y + 15.0, 9.5, palette.primary_fg, true);
            self.click_targets.push((add_btn_rect, ClickAction::PromptAddTask));

            let clear_btn_rect = Rect { x: right_x + 82.0, y: y + 118.0, w: 58.0, h: 22.0 };
            let clear_hover = cursor_pos.map(|(px, py)| clear_btn_rect.contains(px, py)).unwrap_or(false);
            let clear_bg = if clear_hover { palette.btn_hover_bg } else { palette.btn_bg };
            draw_rounded_rect(buf, clear_btn_rect.x, clear_btn_rect.y, clear_btn_rect.w, clear_btn_rect.h, 6.0, clear_bg);
            text_renderer.draw_text(buf, "✎ Clear", clear_btn_rect.x + 8.0, clear_btn_rect.y + 15.0, 9.5, palette.secondary_fg, false);
            self.click_targets.push((clear_btn_rect, ClickAction::ClearDoneTodo));
        }
    }

    /// Mode: Calendar & Agenda (Page 3 / 4th Page) - Interactive Month Grid & Google Calendar Sync
    fn render_calendar(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        _h: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let center_x = x + w * 0.5;
        let palette = SemanticPalette::new(is_light, opacity);

        // Top Header Row (cy = 18.0)
        let cy = y + 18.0;
        text_renderer.draw_text(
            buf,
            "Calendar",
            x + 16.0,
            cy + 5.0,
            13.0,
            palette.primary_fg,
            true,
        );

        // Center Time & Battery
        draw_battery_circle_ring_adaptive(
            buf,
            center_x - 72.0,
            cy,
            6.0,
            state.battery_percent,
            state.is_charging,
            state.is_energy_saver,
            opacity,
            is_light,
        );
        let header_time = get_formatted_header_time();
        text_renderer.draw_text(
            buf,
            &header_time,
            center_x - 58.0,
            cy + 4.0,
            11.5,
            palette.primary_fg,
            true,
        );

        // Right side: Sound wave if media playing
        if state.media_info.is_playing {
            self.draw_and_record_sound_wave(buf, x + w - 38.0, cy - 6.0, 22.0, 12.0, true, state.anim_time, opacity, is_light);
        }

        // Top Interactive Navbar Dock (positioned directly under Date & Time)
        let indicator_y = y + 38.0;
        self.render_bottom_navigation_dock(buf, text_renderer, center_x, indicator_y, state, opacity, cursor_pos, is_light);

        // Nav Arrows: < to To-Do, > to Focus Timer
        let prev_btn_rect = Rect { x: x + 10.0, y: y + 76.0, w: 20.0, h: 24.0 };
        let prev_hover = cursor_pos.map(|(px, py)| prev_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + 18.0, y + 88.0, 10.0, false, prev_hover, opacity, is_light);
        self.click_targets.push((prev_btn_rect, ClickAction::PrevPage));

        let next_btn_rect = Rect { x: x + w - 28.0, y: y + 76.0, w: 20.0, h: 24.0 };
        let next_hover = cursor_pos.map(|(px, py)| next_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + w - 18.0, y + 88.0, 10.0, true, next_hover, opacity, is_light);
        self.click_targets.push((next_btn_rect, ClickAction::NextPage));

        // LEFT PANE: Mini Interactive Month Grid
        let left_x = x + 34.0;
        let left_w = 188.0;

        // Header Row: Month & Year on left, [<] [>] [Today] on right
        let m_header_y = y + 60.0;

        // Month Title (e.g. OCTOBER 2026)
        let m_name = crate::system::calendar::month_name(state.calendar.view_month);
        let m_title = format!("{} {}", m_name, state.calendar.view_year);
        text_renderer.draw_text(buf, &m_title, left_x + 2.0, m_header_y + 11.0, 9.5, palette.primary_fg, true);

        // Prev Month [<]
        let pm_rect = Rect { x: left_x + left_w - 70.0, y: m_header_y, w: 16.0, h: 15.0 };
        let pm_hover = cursor_pos.map(|(px, py)| pm_rect.contains(px, py)).unwrap_or(false);
        let pm_bg = if pm_hover { palette.btn_hover_bg } else { palette.btn_bg };
        draw_rounded_rect(buf, pm_rect.x, pm_rect.y, pm_rect.w, pm_rect.h, 3.5, pm_bg);
        text_renderer.draw_text(buf, "<", pm_rect.x + 4.5, m_header_y + 11.0, 9.0, palette.primary_fg, true);
        self.click_targets.push((pm_rect, ClickAction::CalendarPrevMonth));

        // Next Month [>]
        let nm_rect = Rect { x: left_x + left_w - 51.0, y: m_header_y, w: 16.0, h: 15.0 };
        let nm_hover = cursor_pos.map(|(px, py)| nm_rect.contains(px, py)).unwrap_or(false);
        let nm_bg = if nm_hover { palette.btn_hover_bg } else { palette.btn_bg };
        draw_rounded_rect(buf, nm_rect.x, nm_rect.y, nm_rect.w, nm_rect.h, 3.5, nm_bg);
        text_renderer.draw_text(buf, ">", nm_rect.x + 5.0, m_header_y + 11.0, 9.0, palette.primary_fg, true);
        self.click_targets.push((nm_rect, ClickAction::CalendarNextMonth));

        // [Today] Pill button
        let today_btn_rect = Rect { x: left_x + left_w - 32.0, y: m_header_y, w: 32.0, h: 15.0 };
        let today_hover = cursor_pos.map(|(px, py)| today_btn_rect.contains(px, py)).unwrap_or(false);
        let today_bg = if today_hover { palette.btn_hover_bg } else { palette.btn_bg };
        draw_rounded_rect(buf, today_btn_rect.x, today_btn_rect.y, today_btn_rect.w, today_btn_rect.h, 4.0, today_bg);
        text_renderer.draw_text(buf, "Today", today_btn_rect.x + 4.0, today_btn_rect.y + 11.0, 8.5, palette.secondary_fg, false);
        self.click_targets.push((today_btn_rect, ClickAction::CalendarJumpToToday));

        // Day of Week Header row: Su Mo Tu We Th Fr Sa
        let dow_y = y + 80.0;
        let col_w = left_w / 7.0;
        let dows = ["S", "M", "T", "W", "T", "F", "S"];
        for (i, d_str) in dows.iter().enumerate() {
            let cx = left_x + (i as f32 + 0.5) * col_w;
            let (dw, _) = text_renderer.measure_text(d_str, 8.5, false);
            text_renderer.draw_text(buf, d_str, cx - dw * 0.5, dow_y, 8.5, palette.muted_fg, false);
        }

        // Days Grid: 1..=days_in_month
        let start_dow = crate::system::calendar::day_of_week(state.calendar.view_year, state.calendar.view_month, 1);
        let total_days = crate::system::calendar::days_in_month(state.calendar.view_year, state.calendar.view_month);
        let grid_start_y = y + 92.0;
        let row_h = 10.5;

        for d in 1..=total_days {
            let offset = (start_dow + d - 1) as usize;
            let col = offset % 7;
            let row = offset / 7;
            let cx = left_x + (col as f32 + 0.5) * col_w;
            let cy = grid_start_y + (row as f32) * row_h;

            let is_today = state.calendar.today_year == state.calendar.view_year
                && state.calendar.today_month == state.calendar.view_month
                && state.calendar.today_day == d;
            let is_selected = state.calendar.selected_day == d;
            let has_event = state.calendar.has_events_on_day(state.calendar.view_year, state.calendar.view_month, d);

            let day_rect = Rect { x: cx - col_w * 0.5, y: cy - 2.0, w: col_w, h: row_h };
            let is_hovered = cursor_pos.map(|(px, py)| day_rect.contains(px, py)).unwrap_or(false);

            if is_selected {
                draw_rounded_rect(buf, cx - 8.0, cy - 1.0, 16.0, 12.0, 3.5, palette.btn_active_bg);
            } else if is_hovered {
                draw_rounded_rect(buf, cx - 8.0, cy - 1.0, 16.0, 12.0, 3.5, palette.btn_hover_bg);
            }

            if is_today {
                draw_rounded_rect_stroke(buf, cx - 8.0, cy - 1.0, 16.0, 12.0, 3.5, 1.0, Color::rgba(34, 197, 94, 0.95 * opacity));
            }

            let num_str = d.to_string();
            let (nw, _) = text_renderer.measure_text(&num_str, 8.5, is_today || is_selected);
            let num_col = if is_selected {
                palette.primary_fg
            } else if is_today {
                Color::rgba(34, 197, 94, 0.98 * opacity)
            } else {
                palette.secondary_fg
            };
            text_renderer.draw_text(buf, &num_str, cx - nw * 0.5, cy + 8.0, 8.5, num_col, is_today || is_selected);

            if has_event {
                // Tiny event dot below number
                draw_circle(buf, cx, cy + 10.0, 0.9, Color::rgba(56, 189, 248, 0.95 * opacity));
            }

            self.click_targets.push((day_rect, ClickAction::CalendarSelectDay(d)));
        }

        // VERTICAL DIVIDER LINE between panes
        let div_x = left_x + left_w + 10.0;
        draw_rounded_rect(buf, div_x, y + 60.0, 1.0, 98.0, 0.5, palette.divider_col);

        // RIGHT PANE: Daily Agenda & Events
        let right_x = div_x + 12.0;
        let right_w = x + w - 34.0 - right_x;

        // Header: Day, Date Month (e.g. Sat, 31 Oct) + [+] [↻]
        let dow_sel = crate::system::calendar::day_of_week(state.calendar.view_year, state.calendar.view_month, state.calendar.selected_day);
        let dow_name = crate::system::calendar::day_name_short(dow_sel);
        let m_sel_name = crate::system::calendar::month_short(state.calendar.view_month);
        let header_str = format!("{}, {} {}", dow_name, state.calendar.selected_day, m_sel_name);
        text_renderer.draw_text(buf, &header_str, right_x, y + 68.0, 11.5, palette.primary_fg, true);

        // Action Buttons: [+] Add Event & [↻] Sync
        let sync_btn_rect = Rect { x: right_x + right_w - 22.0, y: y + 58.0, w: 20.0, h: 18.0 };
        let sync_hover = cursor_pos.map(|(px, py)| sync_btn_rect.contains(px, py)).unwrap_or(false);
        let sync_bg = if sync_hover { palette.btn_hover_bg } else { palette.btn_bg };
        draw_rounded_rect(buf, sync_btn_rect.x, sync_btn_rect.y, sync_btn_rect.w, sync_btn_rect.h, 4.0, sync_bg);
        let sync_col = if sync_hover { palette.primary_fg } else { palette.secondary_fg };
        draw_refresh_icon(buf, sync_btn_rect.x + 10.0, sync_btn_rect.y + 9.0, 4.5, sync_col);
        self.click_targets.push((sync_btn_rect, ClickAction::CalendarSyncGoogle));

        let add_btn_rect = Rect { x: right_x + right_w - 46.0, y: y + 58.0, w: 20.0, h: 18.0 };
        let add_hover = cursor_pos.map(|(px, py)| add_btn_rect.contains(px, py)).unwrap_or(false);
        let add_bg = if add_hover { palette.btn_hover_bg } else { palette.btn_bg };
        draw_rounded_rect(buf, add_btn_rect.x, add_btn_rect.y, add_btn_rect.w, add_btn_rect.h, 4.0, add_bg);
        text_renderer.draw_text(buf, "+", add_btn_rect.x + 6.0, add_btn_rect.y + 13.5, 12.0, palette.primary_fg, true);
        self.click_targets.push((add_btn_rect, ClickAction::CalendarPromptAddEvent));

        // Agenda Items or Inline Input
        if state.calendar.is_input_active {
            // Render Input Box
            let input_rect = Rect { x: right_x, y: y + 80.0, w: right_w, h: 26.0 };
            let (input_bg, input_stroke, input_text_col) = if is_light {
                (
                    Color::rgba(240, 243, 246, 0.95 * opacity),
                    Color::rgba(0, 0, 0, 0.15 * opacity),
                    Color::rgba(15, 23, 42, 0.98 * opacity),
                )
            } else {
                (
                    Color::rgba(18, 22, 28, 0.95 * opacity),
                    Color::rgba(255, 255, 255, 0.35 * opacity),
                    Color::rgba(255, 255, 255, 0.98 * opacity),
                )
            };
            draw_rounded_rect(buf, input_rect.x, input_rect.y, input_rect.w, input_rect.h, 6.0, input_bg);
            draw_rounded_rect_stroke(buf, input_rect.x, input_rect.y, input_rect.w, input_rect.h, 6.0, 1.0, input_stroke);

            let text_rect = Rect { x: input_rect.x, y: input_rect.y, w: input_rect.w - 36.0, h: input_rect.h };
            self.click_targets.push((text_rect, ClickAction::CalendarFocusInput));

            state.calendar.input.render(
                buf,
                text_renderer,
                input_rect.x,
                input_rect.y,
                input_rect.w - 36.0,
                input_rect.h,
                10.0,
                input_text_col,
                "e.g. 14:00 Review",
                true,
                false,
                opacity,
                state.anim_time,
            );

            // Save ✓ & Cancel ×
            let ok_rect = Rect { x: input_rect.x + input_rect.w - 34.0, y: input_rect.y + 2.0, w: 15.0, h: 22.0 };
            let ok_hover = cursor_pos.map(|(px, py)| ok_rect.contains(px, py)).unwrap_or(false);
            let ok_col = if ok_hover { Color::rgba(34, 197, 94, 1.0 * opacity) } else { Color::rgba(34, 197, 94, 0.70 * opacity) };
            text_renderer.draw_text(buf, "✓", ok_rect.x + 2.0, ok_rect.y + 16.0, 12.0, ok_col, true);
            self.click_targets.push((ok_rect, ClickAction::CalendarCommitAddEvent));

            let cancel_rect = Rect { x: input_rect.x + input_rect.w - 17.0, y: input_rect.y + 2.0, w: 15.0, h: 22.0 };
            let cancel_hover = cursor_pos.map(|(px, py)| cancel_rect.contains(px, py)).unwrap_or(false);
            let cancel_col = if cancel_hover { Color::rgba(239, 68, 68, 1.0 * opacity) } else { Color::rgba(239, 68, 68, 0.70 * opacity) };
            text_renderer.draw_text(buf, "×", cancel_rect.x + 2.0, cancel_rect.y + 16.0, 13.0, cancel_col, true);
            self.click_targets.push((cancel_rect, ClickAction::CalendarCancelAddEvent));
        } else {
            let events = state.calendar.get_events_for_selected();
            if events.is_empty() {
                // Empty state
                text_renderer.draw_text(buf, "No events scheduled", right_x, y + 98.0, 10.5, palette.secondary_fg, false);
                text_renderer.draw_text(buf, "Free all day • Enjoy! ✨", right_x, y + 114.0, 9.5, palette.muted_fg, false);
            } else {
                // List up to 3 events
                let item_h = 22.0;
                let start_item_y = y + 80.0;
                let visible_count = events.len().min(3);
                for i in 0..visible_count {
                    let e = events[i];
                    let iy = start_item_y + (i as f32) * (item_h + 3.0);
                    let item_rect = Rect { x: right_x, y: iy, w: right_w, h: item_h };
                    let is_hover = cursor_pos.map(|(px, py)| item_rect.contains(px, py)).unwrap_or(false);

                    let bg = if is_hover { palette.btn_hover_bg } else { palette.card_bg };
                    draw_rounded_rect(buf, item_rect.x, item_rect.y, item_rect.w, item_rect.h, 5.0, bg);

                    // Color Strip
                    let bar_col = match e.color_idx {
                        1 => Color::rgba(34, 197, 94, 0.95 * opacity),  // Emerald
                        2 => Color::rgba(234, 163, 0, 0.95 * opacity),   // Amber
                        3 => Color::rgba(168, 85, 247, 0.95 * opacity),  // Purple
                        4 => Color::rgba(244, 63, 94, 0.95 * opacity),   // Rose
                        _ => Color::rgba(56, 189, 248, 0.95 * opacity),  // Sky Blue
                    };
                    draw_rounded_rect(buf, item_rect.x + 3.0, item_rect.y + 3.0, 2.5, item_h - 6.0, 1.0, bar_col);

                    // Time Text
                    text_renderer.draw_text(buf, &e.time_str, item_rect.x + 9.0, item_rect.y + 15.0, 9.0, palette.secondary_fg, true);
                    let (time_w, _) = text_renderer.measure_text(&e.time_str, 9.0, true);

                    // Title Text
                    let title_x = item_rect.x + 13.0 + time_w;
                    let max_title_w = right_w - (title_x - item_rect.x) - if e.is_gcal { 34.0 } else { 16.0 };
                    text_renderer.draw_text_truncated(buf, &e.title, title_x, item_rect.y + 15.0, 9.5, max_title_w, palette.primary_fg, false);

                    if e.is_gcal {
                        let gcal_tag = "GCal";
                        let (gt_w, _) = text_renderer.measure_text(gcal_tag, 8.0, false);
                        let gt_x = item_rect.x + item_rect.w - gt_w - 6.0;
                        draw_rounded_rect(buf, gt_x - 3.0, item_rect.y + 4.0, gt_w + 6.0, 14.0, 3.0, Color::rgba(56, 189, 248, 0.18 * opacity));
                        text_renderer.draw_text(buf, gcal_tag, gt_x, item_rect.y + 14.0, 8.0, Color::rgba(56, 189, 248, 0.95 * opacity), false);
                    } else if is_hover {
                        // Delete X button on hover
                        let del_rect = Rect { x: item_rect.x + item_rect.w - 14.0, y: item_rect.y + 2.0, w: 12.0, h: 18.0 };
                        text_renderer.draw_text(buf, "×", del_rect.x, del_rect.y + 13.0, 11.0, Color::rgba(239, 68, 68, 0.85 * opacity), false);
                        self.click_targets.push((del_rect, ClickAction::CalendarDeleteEvent(e.id)));
                    }
                }
            }
        }

        // Bottom Status Text: Google Calendar Sync / Offline status with vector dot
        let dot_color = if state.calendar.gcal_url.is_empty() {
            palette.secondary_fg
        } else if state.calendar.is_syncing {
            Color::rgba(234, 163, 0, 0.95 * opacity)
        } else {
            Color::rgba(34, 197, 94, 0.95 * opacity)
        };
        draw_circle(buf, right_x + 4.0, y + 162.0, 2.5, dot_color);
        let status_text = if state.calendar.gcal_url.is_empty() {
            "Local (set Google link in calendar_sync.txt)"
        } else {
            &state.calendar.sync_status
        };
        text_renderer.draw_text(buf, status_text, right_x + 11.0, y + 165.5, 8.5, palette.muted_fg, false);
    }

    /// Mode 7: Focus Timer & Stopwatch (Page 3)
    fn render_timer(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        _h: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let center_x = x + w * 0.5;
        let palette = SemanticPalette::new(is_light, opacity);

        // Top Header Row (y: 18.0) - Consistent with Shelf and TodoList
        let cy = y + 18.0;
        text_renderer.draw_text(buf, "Focus", x + 16.0, cy + 5.0, 13.0, palette.primary_fg, true);

        // Center Time & Battery
        draw_battery_circle_ring_adaptive(buf, center_x - 72.0, cy, 6.0, state.battery_percent, state.is_charging, state.is_energy_saver, opacity, is_light);
        let header_time = get_formatted_header_time();
        text_renderer.draw_text(buf, &header_time, center_x - 58.0, cy + 4.0, 11.5, palette.primary_fg, true);

        // Right side: Live sound wave if media is playing
        if state.media_info.is_playing {
            self.draw_and_record_sound_wave(buf, x + w - 38.0, cy - 6.0, 22.0, 12.0, true, state.anim_time, opacity, is_light);
        }

        // Top Interactive Navbar Dock (positioned directly under Date & Time)
        let indicator_y = y + 38.0;
        self.render_bottom_navigation_dock(buf, text_renderer, center_x, indicator_y, state, opacity, cursor_pos, is_light);

        // Nav Arrow: < back to Tools
        let prev_btn_rect = Rect { x: x + 10.0, y: y + 78.0, w: 22.0, h: 24.0 };
        let prev_hover = cursor_pos.map(|(px, py)| prev_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + 20.0, y + 90.0, 10.5, false, prev_hover, opacity, is_light);
        self.click_targets.push((prev_btn_rect, ClickAction::PrevPage));

        // Nav Arrow: > forward to Assistant (Groq AI)
        let next_btn_rect = Rect { x: x + w - 32.0, y: y + 78.0, w: 22.0, h: 24.0 };
        let next_hover = cursor_pos.map(|(px, py)| next_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + w - 21.0, y + 90.0, 10.5, true, next_hover, opacity, is_light);
        self.click_targets.push((next_btn_rect, ClickAction::NextPage));

        // Mode Selectors Pills (y: 58.0)
        let modes = [
            ("Focus", crate::system::timer::TimerMode::Focus, 52.0),
            ("Break", crate::system::timer::TimerMode::ShortBreak, 50.0),
            ("Stopwatch", crate::system::timer::TimerMode::Stopwatch, 74.0),
        ];
        let mut pill_x = x + 30.0;
        let pill_y = y + 58.0;
        let pill_h = 20.0;

        for (label, mode, pill_w) in modes {
            let is_selected = state.focus_timer.mode == mode;
            let p_rect = Rect { x: pill_x, y: pill_y, w: pill_w, h: pill_h };
            let p_hover = cursor_pos.map(|(px, py)| p_rect.contains(px, py)).unwrap_or(false);

            let bg = if is_selected {
                palette.btn_active_bg
            } else if p_hover {
                palette.btn_hover_bg
            } else {
                palette.btn_bg
            };
            draw_rounded_rect(buf, pill_x, pill_y, pill_w, pill_h, 10.0, bg);

            let text_color = if is_selected {
                palette.primary_fg
            } else {
                palette.secondary_fg
            };
            let (tw, _) = text_renderer.measure_text(label, 10.5, is_selected);
            text_renderer.draw_text(buf, label, pill_x + (pill_w - tw) * 0.5, pill_y + 14.0, 10.5, text_color, is_selected);

            self.click_targets.push((p_rect, ClickAction::SetTimerMode(mode)));
            pill_x += pill_w + 6.0;
        }

        // Center Area: Large Time Display (y: 110.0 baseline, clear 9.6px gap below pills)
        let (time_str, sub_time) = state.focus_timer.formatted_time();
        text_renderer.draw_text(buf, &time_str, x + 32.0, y + 110.0, 28.0, palette.primary_fg, true);
        if !sub_time.is_empty() {
            let (tw, _) = text_renderer.measure_text(&time_str, 28.0, true);
            text_renderer.draw_text(buf, &sub_time, x + 34.0 + tw, y + 110.0, 14.0, palette.secondary_fg, true);
        }

        // Subtitle / Status text
        let status_text = if state.focus_timer.is_running {
            if state.focus_timer.mode == crate::system::timer::TimerMode::Stopwatch {
                "Stopwatch recording elapsed time".to_string()
            } else {
                format!("Session #{} in progress", state.focus_timer.sessions_completed + 1)
            }
        } else {
            if state.focus_timer.mode == crate::system::timer::TimerMode::Stopwatch {
                "Ready to track time".to_string()
            } else {
                format!("{} • Ready to focus", state.focus_timer.mode.display_name())
            }
        };
        text_renderer.draw_text(buf, &status_text, x + 34.0, y + 126.0, 10.0, palette.muted_fg, false);

        // Circular Progress Ring Meter on Right (center: x + w - 68.0, y: 104.0, radius: 20.0)
        let ring_cx = x + w - 68.0;
        let ring_cy = y + 104.0;
        let ring_r = 20.0;
        let prog = state.focus_timer.progress();

        // Background ring
        let s = buf.scale;
        let phys_cx = ring_cx * s;
        let phys_cy = ring_cy * s;
        let phys_r = ring_r * s;
        let half_w = 1.2 * s;
        let r_min_x = (phys_cx - phys_r - 2.0 * s).floor().max(0.0) as usize;
        let r_max_x = (phys_cx + phys_r + 2.0 * s).ceil().min(buf.width as f32 - 1.0) as usize;
        let r_min_y = (phys_cy - phys_r - 2.0 * s).floor().max(0.0) as usize;
        let r_max_y = (phys_cy + phys_r + 2.0 * s).ceil().min(buf.height as f32 - 1.0) as usize;
        let (ring_r_ch, ring_g_ch, ring_b_ch) = if is_light { (15, 23, 42) } else { (255, 255, 255) };
        for py in r_min_y..=r_max_y {
            for px in r_min_x..=r_max_x {
                let d = ((px as f32 + 0.5 - phys_cx).hypot(py as f32 + 0.5 - phys_cy) - phys_r).abs();
                if d < half_w {
                    let cov = ((half_w - d) / s).clamp(0.0, 1.2);
                    buf.blend_pixel(px, py, ring_r_ch, ring_g_ch, ring_b_ch, cov * 0.16 * opacity);
                }
            }
        }
        // Active progress arc
        if prog > 0.005 {
            let steps = (prog * 60.0).ceil() as usize;
            let arc_color = if is_light {
                Color::rgba(15, 23, 42, 0.95 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.95 * opacity)
            };
            for i in 0..=steps {
                let t = i as f32 / 60.0;
                let angle = -0.5 * std::f32::consts::PI + t * 2.0 * std::f32::consts::PI;
                let px = ring_cx + angle.cos() * ring_r;
                let py = ring_cy + angle.sin() * ring_r;
                draw_circle(buf, px, py, 1.4, arc_color);
            }
        }
        // Center icon
        draw_timer_icon(buf, ring_cx, ring_cy, 14.0, palette.primary_fg);

        // Bottom Controls Row (ctrl_y: 148.0)
        let ctrl_y = y + 148.0;

        // [-5m] and [+5m]
        if state.focus_timer.mode != crate::system::timer::TimerMode::Stopwatch {
            let m5_rect = Rect { x: x + 30.0, y: ctrl_y - 10.0, w: 32.0, h: 20.0 };
            let m5_hover = cursor_pos.map(|(px, py)| m5_rect.contains(px, py)).unwrap_or(false);
            let m5_bg = if m5_hover { palette.btn_hover_bg } else { palette.btn_bg };
            draw_rounded_rect(buf, m5_rect.x, m5_rect.y, m5_rect.w, m5_rect.h, 10.0, m5_bg);
            text_renderer.draw_text(buf, "-5m", m5_rect.x + 5.0, ctrl_y + 4.0, 10.5, palette.secondary_fg, false);
            self.click_targets.push((m5_rect, ClickAction::AdjustTimerMins(-5)));

            let p5_rect = Rect { x: x + 68.0, y: ctrl_y - 10.0, w: 32.0, h: 20.0 };
            let p5_hover = cursor_pos.map(|(px, py)| p5_rect.contains(px, py)).unwrap_or(false);
            let p5_bg = if p5_hover { palette.btn_hover_bg } else { palette.btn_bg };
            draw_rounded_rect(buf, p5_rect.x, p5_rect.y, p5_rect.w, p5_rect.h, 10.0, p5_bg);
            text_renderer.draw_text(buf, "+5m", p5_rect.x + 5.0, ctrl_y + 4.0, 10.5, palette.secondary_fg, false);
            self.click_targets.push((p5_rect, ClickAction::AdjustTimerMins(5)));
        }

        // Center: Start / Pause Action Button
        let play_w = 78.0;
        let play_h = 20.0;
        let play_x = x + 110.0;
        let play_rect = Rect { x: play_x, y: ctrl_y - 10.0, w: play_w, h: play_h };
        let play_hover = cursor_pos.map(|(px, py)| play_rect.contains(px, py)).unwrap_or(false);
        let play_bg = if state.focus_timer.is_running {
            if play_hover { palette.btn_hover_bg } else { palette.btn_bg }
        } else {
            if play_hover { palette.btn_active_bg } else { if is_light { Color::rgba(0, 0, 0, 0.16 * opacity) } else { Color::rgba(255, 255, 255, 0.24 * opacity) } }
        };
        draw_rounded_rect(buf, play_rect.x, play_rect.y, play_w, play_h, 10.0, play_bg);
        let play_text = if state.focus_timer.is_running { "Pause" } else { "Start" };
        let (pt_w, _) = text_renderer.measure_text(play_text, 11.0, true);
        text_renderer.draw_text(buf, play_text, play_x + (play_w - pt_w) * 0.5, ctrl_y + 4.0, 11.0, palette.primary_fg, true);
        self.click_targets.push((play_rect, ClickAction::ToggleTimer));

        // Reset Button
        let rst_w = 54.0;
        let rst_x = play_x + play_w + 8.0;
        let rst_rect = Rect { x: rst_x, y: ctrl_y - 10.0, w: rst_w, h: play_h };
        let rst_hover = cursor_pos.map(|(px, py)| rst_rect.contains(px, py)).unwrap_or(false);
        let rst_bg = if rst_hover { palette.btn_hover_bg } else { palette.btn_bg };
        draw_rounded_rect(buf, rst_rect.x, rst_rect.y, rst_w, play_h, 10.0, rst_bg);
        text_renderer.draw_text(buf, "Reset", rst_x + 12.0, ctrl_y + 4.0, 10.5, palette.secondary_fg, false);
        self.click_targets.push((rst_rect, ClickAction::ResetTimer));
    }

    /// Mode 8: Tools & Utilities (Page 4 / 5th Page) - Apple Control Center cards for Eyedropper, Screen Snip, and Mic Mute
    fn render_tools(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        _h: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let center_x = x + w * 0.5;
        let palette = SemanticPalette::new(is_light, opacity);

        // Top Header Row - Consistent with Music, Shelf, Todo, and Focus Timer
        let cy = y + 18.0;
        text_renderer.draw_text(
            buf,
            "Tools",
            x + 16.0,
            cy + 5.0,
            13.0,
            palette.primary_fg,
            true,
        );

        // Center Time & Battery
        draw_battery_circle_ring_adaptive(
            buf,
            center_x - 72.0,
            cy,
            6.0,
            state.battery_percent,
            state.is_charging,
            state.is_energy_saver,
            opacity,
            is_light,
        );
        let header_time = get_formatted_header_time();
        text_renderer.draw_text(
            buf,
            &header_time,
            center_x - 58.0,
            cy + 4.0,
            11.5,
            palette.primary_fg,
            true,
        );

        // Right side: Live sound wave if media is playing
        if state.media_info.is_playing {
            self.draw_and_record_sound_wave(
                buf,
                x + w - 38.0,
                cy - 6.0,
                22.0,
                12.0,
                true,
                state.anim_time,
                opacity,
                is_light,
            );
        }

        // Top Interactive Navbar Dock (positioned directly under Date & Time)
        let indicator_y = y + 38.0;
        self.render_bottom_navigation_dock(buf, text_renderer, center_x, indicator_y, state, opacity, cursor_pos, is_light);

        // Nav Arrow (<) back to ToDo
        let prev_btn_rect = Rect { x: x + 10.0, y: y + 76.0, w: 22.0, h: 24.0 };
        let prev_hover = cursor_pos.map(|(px, py)| prev_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + 21.0, y + 88.0, 10.5, false, prev_hover, opacity, is_light);
        self.click_targets.push((prev_btn_rect, ClickAction::PrevPage));

        // Nav Arrow (>) forward to Focus Timer
        let next_btn_rect = Rect { x: x + w - 32.0, y: y + 76.0, w: 22.0, h: 24.0 };
        let next_hover = cursor_pos.map(|(px, py)| next_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + w - 21.0, y + 88.0, 10.5, true, next_hover, opacity, is_light);
        self.click_targets.push((next_btn_rect, ClickAction::NextPage));

        // 3 Apple Control Center Utility Cards
        // Layout: 3 cards centered horizontally with exact symmetric margins to both nav arrows
        let card_w = 106.0;
        let card_h = 74.0;
        let gap = 8.0;
        let start_x = x + 43.0;
        let card_y = y + 60.0;

        // Card 1: Eyedropper (Color Picker)
        {
            let c_x = start_x;
            let c_rect = Rect { x: c_x, y: card_y, w: card_w, h: card_h };
            let is_hover = cursor_pos.map(|(px, py)| c_rect.contains(px, py)).unwrap_or(false);

            let bg = if is_hover {
                palette.btn_hover_bg
            } else {
                palette.card_bg
            };
            let stroke = palette.card_stroke;
            draw_rounded_rect(buf, c_x, card_y, card_w, card_h, 12.0, bg);
            draw_rounded_rect_stroke(buf, c_x, card_y, card_w, card_h, 12.0, 1.0, stroke);

            // Icon Badge - Monochromatic Frosted Glass
            let badge_cx = c_x + 22.0;
            let badge_cy = card_y + 22.0;
            let badge_bg = if is_hover {
                palette.btn_active_bg
            } else {
                palette.btn_bg
            };
            draw_circle(buf, badge_cx, badge_cy, 12.0, badge_bg);
            draw_eyedropper_icon(buf, badge_cx, badge_cy, 13.0, palette.icon_col);

            // Labels
            text_renderer.draw_text(
                buf,
                "Eyedropper",
                c_x + 12.0,
                card_y + 51.0,
                11.0,
                palette.primary_fg,
                true,
            );
            text_renderer.draw_text(
                buf,
                "Pick HEX Color",
                c_x + 12.0,
                card_y + 64.0,
                9.0,
                palette.secondary_fg,
                false,
            );

            self.click_targets.push((c_rect, ClickAction::StartColorPicker));
        }

        // Card 2: Screen Snip
        {
            let c_x = start_x + card_w + gap;
            let c_rect = Rect { x: c_x, y: card_y, w: card_w, h: card_h };
            let is_hover = cursor_pos.map(|(px, py)| c_rect.contains(px, py)).unwrap_or(false);

            let bg = if is_hover {
                palette.btn_hover_bg
            } else {
                palette.card_bg
            };
            let stroke = palette.card_stroke;
            draw_rounded_rect(buf, c_x, card_y, card_w, card_h, 12.0, bg);
            draw_rounded_rect_stroke(buf, c_x, card_y, card_w, card_h, 12.0, 1.0, stroke);

            // Icon Badge - Monochromatic Frosted Glass
            let badge_cx = c_x + 22.0;
            let badge_cy = card_y + 22.0;
            let badge_bg = if is_hover {
                palette.btn_active_bg
            } else {
                palette.btn_bg
            };
            draw_circle(buf, badge_cx, badge_cy, 12.0, badge_bg);
            draw_snip_icon(buf, badge_cx, badge_cy, 12.5, palette.icon_col);

            // Labels
            text_renderer.draw_text(
                buf,
                "Screen Snip",
                c_x + 12.0,
                card_y + 51.0,
                11.0,
                palette.primary_fg,
                true,
            );
            text_renderer.draw_text(
                buf,
                "Capture Area",
                c_x + 12.0,
                card_y + 64.0,
                9.0,
                palette.secondary_fg,
                false,
            );

            self.click_targets.push((c_rect, ClickAction::TriggerSnip));
        }

        // Card 3: Mic Mute
        {
            let c_x = start_x + (card_w + gap) * 2.0;
            let c_rect = Rect { x: c_x, y: card_y, w: card_w, h: card_h };
            let is_hover = cursor_pos.map(|(px, py)| c_rect.contains(px, py)).unwrap_or(false);

            let bg = if is_hover {
                palette.btn_hover_bg
            } else {
                palette.card_bg
            };
            let stroke = palette.card_stroke;
            draw_rounded_rect(buf, c_x, card_y, card_w, card_h, 12.0, bg);
            draw_rounded_rect_stroke(buf, c_x, card_y, card_w, card_h, 12.0, 1.0, stroke);

            // Icon Badge - Monochromatic Frosted Glass
            let badge_cx = c_x + 22.0;
            let badge_cy = card_y + 22.0;
            let is_muted = state.privacy.mic_muted;
            let badge_bg = if is_hover {
                palette.btn_active_bg
            } else {
                palette.btn_bg
            };
            draw_circle(buf, badge_cx, badge_cy, 12.0, badge_bg);
            draw_microphone_icon(buf, badge_cx, badge_cy, 12.5, is_muted, palette.icon_col);

            // Labels
            text_renderer.draw_text(
                buf,
                "Microphone",
                c_x + 12.0,
                card_y + 51.0,
                11.0,
                palette.primary_fg,
                true,
            );
            let sub_text = if is_muted {
                "Muted"
            } else {
                "Active / Live"
            };
            text_renderer.draw_text(
                buf,
                sub_text,
                c_x + 12.0,
                card_y + 64.0,
                9.0,
                palette.secondary_fg,
                false,
            );

            self.click_targets.push((c_rect, ClickAction::ToggleMicMute));
        }
    }

    /// Helper function to wrap text within max_w and at most max_lines.
    /// Preserves intentional blank lines between paragraphs and breaks oversized unspaced tokens (URLs/paths).
    pub fn wrap_text_lines(text: &str, max_w: f32, tr: &TextRenderer, size: f32, max_lines: usize) -> Vec<String> {
        if max_lines == 0 {
            return Vec::new();
        }
        let mut lines: Vec<String> = Vec::new();
        let mut was_truncated = false;

        'outer: for raw_line in text.lines() {
            if raw_line.trim().is_empty() {
                if !lines.is_empty() && lines.last().map(|s| !s.is_empty()).unwrap_or(false) {
                    if lines.len() >= max_lines {
                        was_truncated = true;
                        break;
                    }
                    lines.push(String::new());
                }
                continue;
            }

            let mut cur_line = String::new();
            for word in raw_line.split_whitespace() {
                let candidate = if cur_line.is_empty() {
                    word.to_string()
                } else {
                    format!("{} {}", cur_line, word)
                };
                let (w, _) = tr.measure_text(&candidate, size, false);
                if w <= max_w {
                    cur_line = candidate;
                    continue;
                }

                if !cur_line.is_empty() {
                    lines.push(std::mem::take(&mut cur_line));
                    if lines.len() >= max_lines {
                        was_truncated = true;
                        break 'outer;
                    }
                }

                // If single word/token fits on a fresh line, keep it whole; otherwise split cleanly by char
                let (word_w, _) = tr.measure_text(word, size, false);
                if word_w <= max_w {
                    cur_line = word.to_string();
                } else {
                    let mut part = String::new();
                    for ch in word.chars() {
                        let mut test_part = part.clone();
                        test_part.push(ch);
                        let (pw, _) = tr.measure_text(&test_part, size, false);
                        if pw > max_w && !part.is_empty() {
                            lines.push(std::mem::take(&mut part));
                            if lines.len() >= max_lines {
                                was_truncated = true;
                                break 'outer;
                            }
                            part.push(ch);
                        } else {
                            part = test_part;
                        }
                    }
                    cur_line = part;
                }
            }

            if !cur_line.is_empty() {
                if lines.len() >= max_lines {
                    was_truncated = true;
                    break;
                }
                lines.push(cur_line);
            }
        }

        if was_truncated {
            if let Some(last) = lines.last_mut() {
                if !last.ends_with("...") {
                    last.push_str("...");
                }
            }
        }
        lines
    }

    /// Formats single-line input text so the cursor and recent typing are always visible.
    /// If text exceeds available width, scrolls smoothly instead of truncating into "..."
    #[allow(dead_code)]
    pub fn format_input_viewport(
        text: &str,
        cursor: &str,
        max_w: f32,
        tr: &TextRenderer,
        size: f32,
        scroll_offset: usize,
    ) -> String {
        let full = format!("{}{}", text, cursor);
        let (full_w, _) = tr.measure_text(&full, size, false);
        if full_w <= max_w {
            return full;
        }

        let chars: Vec<char> = text.chars().collect();
        let total = chars.len();
        let end_idx = total.saturating_sub(scroll_offset);
        let has_more_after = end_idx < total;

        let suffix = if has_more_after { "..." } else { cursor };
        let (suffix_w, _) = tr.measure_text(suffix, size, false);
        let (ellipsis_w, _) = tr.measure_text("...", size, false);

        let mut cur_w = suffix_w;
        let mut candidate_chars = Vec::new();
        let mut start_idx = end_idx;

        for i in (0..end_idx).rev() {
            let ch = chars[i];
            let (cw, _) = tr.measure_text(&ch.to_string(), size, false);
            let needed_prefix = if i > 0 { ellipsis_w } else { 0.0 };
            if cur_w + cw + needed_prefix > max_w {
                break;
            }
            cur_w += cw;
            candidate_chars.push(ch);
            start_idx = i;
        }
        candidate_chars.reverse();
        let visible_slice: String = candidate_chars.into_iter().collect();
        let prefix = if start_idx > 0 { "..." } else { "" };
        format!("{}{}{}", prefix, visible_slice, suffix)
    }

    /// Exact visible width for assistant prompt text input given island width
    #[inline]
    pub fn assistant_input_visible_w(cur_w: f32) -> f32 {
        let card_w = cur_w - 80.0;
        let box_w = card_w - 32.0;
        (box_w - 16.0).max(50.0)
    }

    /// Exact text start X position for assistant text input given island X
    #[inline]
    pub fn assistant_input_text_start_x(cur_x: f32) -> f32 {
        let card_x = cur_x + 40.0;
        card_x + 10.0
    }

    /// Dynamically wraps to-do task text across multiple lines (up to max_lines) based on available width
    pub fn wrap_todo_text(
        text: &str,
        max_w: f32,
        tr: &TextRenderer,
        size: f32,
        max_lines: usize,
    ) -> Vec<String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return vec![String::new()];
        }
        let (full_w, _) = tr.measure_text(trimmed, size, false);
        if full_w <= max_w {
            return vec![trimmed.to_string()];
        }

        let mut lines: Vec<String> = Vec::new();
        let mut cur_line = String::new();
        let words: Vec<&str> = trimmed.split_whitespace().collect();
        let mut has_more = false;

        for (w_idx, word) in words.iter().enumerate() {
            let candidate = if cur_line.is_empty() {
                word.to_string()
            } else {
                format!("{} {}", cur_line, word)
            };

            let (cand_w, _) = tr.measure_text(&candidate, size, false);
            if cand_w <= max_w {
                cur_line = candidate;
            } else {
                if !cur_line.is_empty() {
                    lines.push(cur_line);
                    cur_line = String::new();
                    if lines.len() == max_lines {
                        has_more = true;
                        break;
                    }
                }

                // Check if this single word fits on the new line
                let (word_w, _) = tr.measure_text(word, size, false);
                if word_w <= max_w {
                    cur_line = word.to_string();
                } else {
                    // Word itself exceeds max_w, split it character by character
                    for ch in word.chars() {
                        let mut cand_ch = cur_line.clone();
                        cand_ch.push(ch);
                        let (cw, _) = tr.measure_text(&cand_ch, size, false);
                        if cw <= max_w {
                            cur_line = cand_ch;
                        } else {
                            if !cur_line.is_empty() {
                                lines.push(cur_line);
                                cur_line = String::new();
                                if lines.len() == max_lines {
                                    has_more = true;
                                    break;
                                }
                            }
                            cur_line.push(ch);
                        }
                    }
                    if lines.len() == max_lines {
                        if w_idx + 1 < words.len() {
                            has_more = true;
                        }
                        break;
                    }
                }
            }
        }

        if !cur_line.is_empty() && lines.len() < max_lines {
            lines.push(cur_line);
        }

        // If there were remaining words/chars beyond max_lines, append ellipsis "..." to the last line
        if has_more {
            if let Some(last) = lines.last_mut() {
                let (ell_w, _) = tr.measure_text("...", size, false);
                let target_w = (max_w - ell_w).max(0.0);
                while !last.is_empty() {
                    let (w, _) = tr.measure_text(last, size, false);
                    if w <= target_w {
                        break;
                    }
                    last.pop();
                }
                last.push_str("...");
            }
        }

        lines
    }

    /// Exact visible width for To-Do text input
    #[inline]
    pub fn todo_input_visible_w() -> f32 {
        88.0
    }

    /// Exact text start X position for To-Do text input given island X
    #[inline]
    pub fn todo_input_text_start_x(cur_x: f32) -> f32 {
        cur_x + 296.0
    }

    /// Exact visible width for Calendar event text input given island width
    #[inline]
    pub fn calendar_input_visible_w(cur_w: f32) -> f32 {
        (cur_w - 330.0).max(50.0)
    }

    /// Exact text start X position for Calendar event text input given island X
    #[inline]
    pub fn calendar_input_text_start_x(cur_x: f32) -> f32 {
        cur_x + 252.0
    }

    /// Exact visible width for Weather manual city input
    #[inline]
    pub fn weather_input_visible_w() -> f32 {
        154.0
    }

    /// Exact text start X position for Weather manual city input given island X
    #[inline]
    pub fn weather_input_text_start_x(cur_x: f32) -> f32 {
        cur_x + 162.0
    }

    /// Mode: Gemini AI Assistant (Page 8) - Native AI desktop assistant powered by Antigravity
    fn render_assistant(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let center_x = x + w * 0.5;
        let palette = SemanticPalette::new(is_light, opacity);

        // Apple Intelligence Glow halo stroke while thinking
        if state.assistant.is_thinking {
            let glow_phase = state.anim_time * 4.0;
            let glow_alpha = (0.35 + 0.20 * glow_phase.sin()).max(0.1) * opacity;
            draw_rounded_rect_stroke(buf, x + 1.0, y + 1.0, w - 2.0, h - 2.0, 23.0, 2.0, Color::rgba(96, 165, 250, glow_alpha));
        }

        // Top Header Row
        let cy = y + 18.0;
        let header_title = if state.assistant.is_groq {
            "Groq AI"
        } else {
            "Gemini AI"
        };
        text_renderer.draw_text(
            buf,
            header_title,
            x + 16.0,
            cy + 5.0,
            13.0,
            palette.primary_fg,
            true,
        );

        // Center Time & Battery
        draw_battery_circle_ring_adaptive(
            buf,
            center_x - 72.0,
            cy,
            6.0,
            state.battery_percent,
            state.is_charging,
            state.is_energy_saver,
            opacity,
            is_light,
        );
        let header_time = get_formatted_header_time();
        text_renderer.draw_text(
            buf,
            &header_time,
            center_x - 58.0,
            cy + 4.0,
            11.5,
            palette.primary_fg,
            true,
        );

        // Glass Theme Toggle (top right, x + w - 52.0, w: 38.0, h: 18.0 for smooth, non-stick kinetic slide)
        let theme_rect = Rect { x: x + w - 52.0, y: y + 9.0, w: 38.0, h: 18.0 };
        let theme_hover = cursor_pos.map(|(px, py)| theme_rect.contains(px, py)).unwrap_or(false);
        draw_theme_toggle_animated(buf, theme_rect.x, theme_rect.y, theme_rect.w, theme_rect.h, state.theme_spring.current, theme_hover, opacity);
        self.click_targets.push((theme_rect, ClickAction::ToggleGlassTheme));

        // Top Interactive Navbar Dock (positioned directly under Date & Time)
        let indicator_y = y + 38.0;
        self.render_bottom_navigation_dock(buf, text_renderer, center_x, indicator_y, state, opacity, cursor_pos, is_light);

        // Navigation Arrow: < back to Focus Timer (Assistant is the final page)
        let arrow_y = y + 120.0;
        let prev_btn_rect = Rect { x: x + 9.0, y: arrow_y - 12.0, w: 22.0, h: 24.0 };
        let prev_hover = cursor_pos.map(|(px, py)| prev_btn_rect.contains(px, py)).unwrap_or(false);
        draw_nav_arrow_button_ex(buf, x + 20.0, arrow_y, 10.5, false, prev_hover, opacity, is_light);
        self.click_targets.push((prev_btn_rect, ClickAction::PrevPage));

        // Response / Chat Card matching Weather & Tools SemanticPalette Liquid Glass container
        let card_rect = Self::assistant_card_rect(x, y, w);
        let card_x = card_rect.x;
        let card_y = card_rect.y;
        let card_w = card_rect.w;
        let card_h = card_rect.h;

        draw_rounded_rect(buf, card_x, card_y, card_w, card_h, 10.0, palette.card_bg);
        draw_rounded_rect_stroke(buf, card_x, card_y, card_w, card_h, 10.0, 1.0, palette.card_stroke);
        draw_rounded_rect(buf, card_x + 10.0, card_y + 24.0, card_w - 20.0, 1.0, 0.5, palette.divider_col);

        // Model / Status Badge in Card Header Strip
        let badge_text = if state.assistant.is_thinking {
            if state.assistant.thinking_label.is_some() {
                "Working..."
            } else {
                "Thinking..."
            }
        } else if state.assistant.is_groq {
            "Groq • Qwen 3.8 (Free LPU)"
        } else {
            "Gemini 3.5 Flash Lite"
        };
        let badge_color = if state.assistant.is_thinking {
            if is_light { Color::rgba(37, 99, 235, 0.98 * opacity) } else { Color::rgba(96, 165, 250, 0.98 * opacity) }
        } else if state.assistant.is_groq {
            if is_light { Color::rgba(194, 65, 12, 0.98 * opacity) } else { Color::rgba(251, 146, 60, 0.98 * opacity) }
        } else {
            palette.secondary_fg
        };
        draw_gemini_sparkle(buf, card_x + 14.0, card_y + 12.0, 4.0, badge_color);
        text_renderer.draw_text(buf, badge_text, card_x + 23.0, card_y + 15.5, 10.5, badge_color, true);

        // Precompute response lines so header can display scroll range indicator cleanly without colliding with body text
        let max_text_w = Self::assistant_response_max_w(w);
        let all_lines = if !state.assistant.is_thinking && !state.assistant.last_response.is_empty() {
            Self::wrap_text_lines(
                &state.assistant.last_response,
                max_text_w,
                text_renderer,
                Self::ASSISTANT_BODY_FONT_SIZE,
                160,
            )
        } else {
            Vec::new()
        };
        let visible_count = Self::ASSISTANT_VISIBLE_LINES;
        let max_scroll = all_lines.len().saturating_sub(visible_count);
        let scroll_start = state.assistant.scroll_offset.min(max_scroll);
        let scroll_end = (scroll_start + visible_count).min(all_lines.len());

        // Action buttons in top right of card (Scroll Counter + Clear + Copy)
        if !state.assistant.last_response.is_empty() && !state.assistant.is_thinking {
            let copy_btn_w = 42.0;
            let copy_btn_x = card_x + card_w - copy_btn_w - 8.0;
            let copy_btn_rect = Rect { x: copy_btn_x, y: card_y + 3.0, w: copy_btn_w, h: 18.0 };
            let copy_hover = cursor_pos.map(|(px, py)| copy_btn_rect.contains(px, py)).unwrap_or(false);
            let copy_bg = if copy_hover { palette.btn_hover_bg } else { palette.btn_bg };
            draw_rounded_rect(buf, copy_btn_rect.x, copy_btn_rect.y, copy_btn_w, 18.0, 5.0, copy_bg);
            let (copy_tw, _) = text_renderer.measure_text("Copy", 9.5, true);
            text_renderer.draw_text(buf, "Copy", copy_btn_x + (copy_btn_w - copy_tw) * 0.5, card_y + 15.5, 9.5, palette.primary_fg, true);
            self.click_targets.push((copy_btn_rect, ClickAction::AssistantCopyResponse));

            let clear_btn_w = 40.0;
            let clear_btn_x = copy_btn_x - clear_btn_w - 6.0;
            let clear_btn_rect = Rect { x: clear_btn_x, y: card_y + 3.0, w: clear_btn_w, h: 18.0 };
            let clear_hover = cursor_pos.map(|(px, py)| clear_btn_rect.contains(px, py)).unwrap_or(false);
            let clear_bg = if clear_hover { palette.btn_hover_bg } else { palette.btn_bg };
            draw_rounded_rect(buf, clear_btn_rect.x, clear_btn_rect.y, clear_btn_w, 18.0, 5.0, clear_bg);
            let (clear_tw, _) = text_renderer.measure_text("Clear", 9.5, true);
            text_renderer.draw_text(buf, "Clear", clear_btn_x + (clear_btn_w - clear_tw) * 0.5, card_y + 15.5, 9.5, palette.primary_fg, true);
            self.click_targets.push((clear_btn_rect, ClickAction::AssistantClear));

            if all_lines.len() > visible_count {
                let ind_text = format!("{}-{}/{}", scroll_start + 1, scroll_end, all_lines.len());
                let (ind_w, _) = text_renderer.measure_text(&ind_text, 9.0, false);
                text_renderer.draw_text(
                    buf,
                    &ind_text,
                    clear_btn_x - ind_w - 8.0,
                    card_y + 15.5,
                    9.0,
                    palette.secondary_fg,
                    false,
                );
            }
        }

        // Response text area with generous 12.0px typography, 18px line leading, and vertical scrollbar
        if state.assistant.is_thinking {
            let dots_count = (state.anim_time * 3.0) as usize % 4;
            let dots = match dots_count {
                1 => ".  ",
                2 => ".. ",
                3 => "...",
                _ => "   ",
            };
            let base = state
                .assistant
                .thinking_label
                .as_deref()
                .unwrap_or("Processing");
            let thinking_msg = format!("{}{}", base, dots);
            let thinking_lines = Self::wrap_text_lines(
                &thinking_msg,
                max_text_w,
                text_renderer,
                Self::ASSISTANT_BODY_FONT_SIZE,
                4,
            );
            for (i, line) in thinking_lines.iter().enumerate() {
                text_renderer.draw_text(
                    buf,
                    line,
                    card_x + 14.0,
                    card_y + 41.0 + (i as f32) * 18.0,
                    Self::ASSISTANT_BODY_FONT_SIZE,
                    palette.primary_fg,
                    false,
                );
            }
        } else if !all_lines.is_empty() {
            let body_fg = if state.assistant.error_message.is_some() {
                if is_light { Color::rgba(220, 38, 38, 0.98 * opacity) } else { Color::rgba(252, 165, 165, 0.98 * opacity) }
            } else {
                palette.primary_fg
            };
            let visible_slice = &all_lines[scroll_start..scroll_end];
            let start_baseline = card_y + 41.0;
            for (i, line) in visible_slice.iter().enumerate() {
                if !line.is_empty() {
                    let line_y = start_baseline + (i as f32) * 18.0;
                    text_renderer.draw_text(
                        buf,
                        line,
                        card_x + 14.0,
                        line_y,
                        Self::ASSISTANT_BODY_FONT_SIZE,
                        body_fg,
                        false,
                    );
                }
            }

            // Sleek vertical scrollbar when content exceeds 5 lines
            if all_lines.len() > visible_count {
                let track_x = card_x + card_w - 8.0;
                let track_y = card_y + 30.0;
                let track_w = 3.0;
                let track_h = 82.0;
                draw_rounded_rect(buf, track_x, track_y, track_w, track_h, 1.5, palette.track_bg);

                let thumb_h = ((visible_count as f32 / all_lines.len() as f32) * track_h).clamp(16.0, track_h);
                let scroll_frac = if max_scroll > 0 {
                    scroll_start as f32 / max_scroll as f32
                } else {
                    0.0
                };
                let thumb_y = track_y + scroll_frac * (track_h - thumb_h);
                draw_rounded_rect(buf, track_x, thumb_y, track_w, thumb_h, 1.5, palette.secondary_fg);
            }
        } else {
            let placeholder_intro = if state.assistant.is_groq {
                "Ask Groq AI anything (Fast & Free LPU)..."
            } else {
                "Ask Gemini AI anything..."
            };
            text_renderer.draw_text(buf, placeholder_intro, card_x + 14.0, card_y + 42.0, Self::ASSISTANT_BODY_FONT_SIZE, palette.primary_fg, true);
            let example_hint = "Try: \"play song ...\", \"set music edge app\", \"timer 25m\", \"weather\"";
            let hint_lines = Self::wrap_text_lines(example_hint, max_text_w, text_renderer, 11.0, 3);
            for (i, line) in hint_lines.iter().enumerate() {
                text_renderer.draw_text(buf, line, card_x + 14.0, card_y + 62.0 + (i as f32) * 16.5, 11.0, palette.secondary_fg, false);
            }
        }

        // Prompt Input Field Bar matching Weather & Tools card translucency
        let input_rect = Self::assistant_input_rect(x, y, w);
        let input_y = input_rect.y;
        let input_h = input_rect.h;
        let input_hover = cursor_pos.map(|(px, py)| input_rect.contains(px, py)).unwrap_or(false);
        let input_bg = if state.assistant.is_input_active || input_hover {
            palette.btn_bg
        } else {
            palette.card_bg
        };
        let (input_stroke, stroke_w) = if state.assistant.is_input_active {
            (Color::rgba(59, 130, 246, 0.85 * opacity), 1.25)
        } else {
            (palette.card_stroke, 1.0)
        };
        draw_rounded_rect(buf, card_x, input_y, card_w, input_h, 8.0, input_bg);
        draw_rounded_rect_stroke(buf, card_x, input_y, card_w, input_h, 8.0, stroke_w, input_stroke);
        self.click_targets.push((input_rect, ClickAction::AssistantFocusInput));

        // Text inside input or placeholder using TextInput::render
        let placeholder_text = if state.assistant.is_groq {
            "Ask Groq AI..."
        } else {
            "Ask Gemini..."
        };
        state.assistant.input.render(
            buf,
            text_renderer,
            card_x + 2.0,
            input_y,
            card_w - 32.0,
            input_h,
            Self::ASSISTANT_INPUT_FONT_SIZE,
            palette.primary_fg,
            placeholder_text,
            state.assistant.is_input_active,
            false,
            opacity,
            state.anim_time,
        );

        // Send button on right of input bar
        let send_btn_w = 24.0;
        let send_btn_h = 24.0;
        let send_btn_x = card_x + card_w - send_btn_w - 2.0;
        let send_btn_rect = Rect { x: send_btn_x, y: input_y + 2.0, w: send_btn_w, h: send_btn_h };
        let send_hover = cursor_pos.map(|(px, py)| send_btn_rect.contains(px, py)).unwrap_or(false);
        let send_bg = if send_hover { Color::rgba(59, 130, 246, 0.95 * opacity) } else { Color::rgba(59, 130, 246, 0.78 * opacity) };
        draw_rounded_rect(buf, send_btn_rect.x, send_btn_rect.y, send_btn_w, send_btn_h, 6.5, send_bg);
        let arrow_cx = send_btn_x + send_btn_w * 0.5;
        let arrow_cy = send_btn_rect.y + send_btn_h * 0.5;
        draw_send_arrow(buf, arrow_cx, arrow_cy, 9.0, Color::rgba(255, 255, 255, 0.98 * opacity));
        self.click_targets.push((send_btn_rect, ClickAction::AssistantSubmitPrompt));
    }
    fn render_charging(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        percent: u32,
        is_charging: bool,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;

        let bat_cx = x + 24.0;
        draw_battery_circle_ring_adaptive(buf, bat_cx, cy, 10.0, percent, is_charging, false, opacity, is_light);

        let title = if is_charging { "Charging" } else { "Battery" };
        let subtitle = if is_charging { "Charger connected" } else { "Charger disconnected" };

        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let subtitle_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.85 * opacity)
        };

        text_renderer.draw_text(
            buf,
            title,
            x + 46.0,
            cy - 1.0,
            13.5,
            title_color,
            true,
        );
        text_renderer.draw_text(
            buf,
            subtitle,
            x + 46.0,
            cy + 13.0,
            10.5,
            subtitle_color,
            false,
        );

        let pct_str = format!("{}%", percent);
        text_renderer.draw_text(
            buf,
            &pct_str,
            x + w - 58.0,
            cy + 7.0,
            17.0,
            title_color,
            true,
        );
    }

    /// Notification 5: Display Brightness
    fn render_brightness(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        level: u32,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;

        let fg_color = if is_light {
            Color::rgba(15, 23, 42, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        // Left Sun Icon
        draw_sun_icon(buf, x + 24.0, cy, 8.5, fg_color);

        // Center: Progress Bar
        let bar_x = x + 44.0;
        let bar_w = w - 100.0;
        let progress = (level as f32 / 100.0).clamp(0.0, 1.0);
        let bar_bg = if is_light {
            Color::rgba(0, 0, 0, 0.12 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.16 * opacity)
        };
        draw_progress_bar(
            buf,
            bar_x,
            cy - 3.5,
            bar_w,
            7.0,
            progress,
            bar_bg,
            fg_color,
        );

        // Right: Percentage
        let pct_str = format!("{}%", level);
        text_renderer.draw_text(
            buf,
            &pct_str,
            bar_x + bar_w + 10.0,
            cy + 5.0,
            12.0,
            fg_color,
            true,
        );
    }

    /// Notification 6: Windows Toast Notification Banner
    fn render_banner(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        app_name: &str,
        title: &str,
        message: &str,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;

        // Register clickable banner target: open screenshot markup editor for Snipping Tool,
        // or activate and bring regular application windows to foreground.
        let action = if app_name == "Update" {
            ClickAction::InstallAvailableUpdate
        } else if is_screenshot_app(app_name) {
            ClickAction::OpenLatestScreenshotMarkup
        } else {
            ClickAction::ActivateApp {
                app_name: app_name.to_string(),
            }
        };
        self.click_targets.push((Rect { x, y, w, h }, action));

        let badge_bg = if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.12 * opacity)
        };
        let bell_color = if is_light {
            Color::rgba(15, 23, 42, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        // Left Bell Icon in pill badge
        draw_rounded_rect(buf, x + 14.0, cy - 14.0, 28.0, 28.0, 8.0, badge_bg);
        draw_bell_icon(buf, x + 28.0, cy, 14.0, bell_color);

        // App Tag + Title
        let content_x = x + 50.0;
        let max_content_w = w - 62.0;

        // Top line: App Name pill / label + Bold Title
        let app_label = if app_name.is_empty() { "Notification" } else { app_name };
        let app_color = if is_light {
            Color::rgba(2, 132, 199, 0.98 * opacity)
        } else {
            Color::rgba(56, 189, 248, 0.98 * opacity)
        };
        text_renderer.draw_text_truncated(
            buf,
            app_label,
            content_x,
            cy - 3.0,
            10.5,
            75.0,
            app_color,
            true,
        );

        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let title_x = content_x + (app_label.len() as f32 * 6.5).min(75.0) + 8.0;
        let title_max_w = (max_content_w - (title_x - content_x)).max(40.0);
        text_renderer.draw_text_truncated(
            buf,
            title,
            title_x,
            cy - 2.0,
            12.0,
            title_max_w,
            title_color,
            true,
        );

        // Bottom line: Message preview
        let msg_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(203, 213, 225, 0.85 * opacity)
        };
        text_renderer.draw_text_truncated(
            buf,
            message,
            content_x,
            cy + 13.0,
            10.5,
            max_content_w,
            msg_color,
            false,
        );
    }

    /// Liquid Glass in-Island Updater Card (Available / Downloading / Verifying / Installing / Failed)
    #[allow(clippy::too_many_arguments)]
    fn render_update_card(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        _h: f32,
        card: &UpdateCardState,
        smooth_progress: f32,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let palette = SemanticPalette::new(is_light, opacity);
        let (accent_blue, accent_blue_hover, accent_emerald, accent_red, red_tint, badge_soft_bg) =
            if is_light {
                (
                    Color::rgba(2, 132, 199, 0.98 * opacity),
                    Color::rgba(3, 105, 161, 0.98 * opacity),
                    Color::rgba(22, 163, 74, 0.98 * opacity),
                    Color::rgba(220, 38, 38, 0.96 * opacity),
                    Color::rgba(220, 38, 38, 0.14 * opacity),
                    Color::rgba(2, 132, 199, 0.10 * opacity),
                )
            } else {
                (
                    Color::rgba(14, 165, 233, 0.98 * opacity),
                    Color::rgba(56, 189, 248, 0.98 * opacity),
                    Color::rgba(34, 197, 94, 0.98 * opacity),
                    Color::rgba(248, 113, 113, 0.98 * opacity),
                    Color::rgba(248, 113, 113, 0.18 * opacity),
                    Color::rgba(56, 189, 248, 0.12 * opacity),
                )
            };

        let badge_cx = x + 38.0;
        let badge_cy = y + 42.0;
        let badge_r = 17.5;
        let content_x = x + 68.0;
        let right_edge = x + w - 18.0;
        let content_w = (right_edge - content_x).max(80.0);

        match card {
            UpdateCardState::Available { tag, title, .. } => {
                draw_circle(buf, badge_cx, badge_cy, badge_r, badge_soft_bg);
                draw_download_circle_ring_adaptive(
                    buf,
                    badge_cx,
                    badge_cy,
                    badge_r,
                    1.0,
                    palette.track_bg,
                    accent_blue,
                    accent_blue,
                );

                let ver_label = format!("v{} \u{2192} {}", CURRENT_VERSION, tag);
                let (tw, _) = text_renderer.measure_text(&ver_label, 9.5, true);
                let pill_w = (tw + 14.0).min(156.0);
                let pill_h = 18.0;
                let pill_x = right_edge - pill_w;
                let pill_y = y + 21.0;
                draw_rounded_rect(buf, pill_x, pill_y, pill_w, pill_h, 9.0, palette.btn_bg);
                draw_rounded_rect_stroke(
                    buf,
                    pill_x,
                    pill_y,
                    pill_w,
                    pill_h,
                    9.0,
                    1.0,
                    palette.card_stroke,
                );
                let max_ver_w = (pill_w - 10.0).max(20.0);
                let ver_draw_w = tw.min(max_ver_w);
                text_renderer.draw_text_truncated(
                    buf,
                    &ver_label,
                    pill_x + (pill_w - ver_draw_w) * 0.5,
                    pill_y + 12.5,
                    9.5,
                    max_ver_w,
                    palette.primary_fg,
                    true,
                );

                let title_max_w = (pill_x - content_x - 8.0).max(80.0);
                text_renderer.draw_text_truncated(
                    buf,
                    "Update Available",
                    content_x,
                    y + 35.0,
                    13.0,
                    title_max_w,
                    palette.primary_fg,
                    true,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    title,
                    content_x,
                    y + 55.0,
                    10.5,
                    content_w,
                    palette.secondary_fg,
                    false,
                );
            }
            UpdateCardState::Downloading {
                tag,
                downloaded_bytes,
                total_bytes,
                percent,
            } => {
                let ring_prog = smooth_progress
                    .max((*percent as f32 / 100.0).min(0.04))
                    .clamp(0.04, 1.0);
                draw_circle(buf, badge_cx, badge_cy, badge_r, badge_soft_bg);
                draw_download_circle_ring_adaptive(
                    buf,
                    badge_cx,
                    badge_cy,
                    badge_r,
                    ring_prog,
                    palette.track_bg,
                    accent_blue,
                    palette.primary_fg,
                );

                let pct_str = format!("{}%", percent);
                let (pw, _) = text_renderer.measure_text(&pct_str, 12.5, true);
                text_renderer.draw_text(
                    buf,
                    &pct_str,
                    right_edge - pw,
                    y + 35.0,
                    12.5,
                    accent_blue,
                    true,
                );

                let heading = format!("Downloading {}...", tag);
                let title_max_w = (right_edge - pw - content_x - 8.0).max(80.0);
                text_renderer.draw_text_truncated(
                    buf,
                    &heading,
                    content_x,
                    y + 35.0,
                    13.0,
                    title_max_w,
                    palette.primary_fg,
                    true,
                );

                let subtitle = if let Some(tot) = total_bytes {
                    format!(
                        "{} of {} \u{00B7} GitHub Releases",
                        format_bytes_human(*downloaded_bytes),
                        format_bytes_human(*tot)
                    )
                } else {
                    format!(
                        "{} downloaded \u{00B7} GitHub Releases",
                        format_bytes_human(*downloaded_bytes)
                    )
                };
                text_renderer.draw_text_truncated(
                    buf,
                    &subtitle,
                    content_x,
                    y + 55.0,
                    10.5,
                    content_w,
                    palette.secondary_fg,
                    false,
                );
            }
            UpdateCardState::Verifying { tag } => {
                draw_circle(buf, badge_cx, badge_cy, badge_r, badge_soft_bg);
                draw_ring_meter(
                    buf,
                    badge_cx,
                    badge_cy,
                    badge_r,
                    2.5,
                    1.0,
                    palette.track_bg,
                    accent_blue,
                );
                draw_checkmark_icon(buf, badge_cx, badge_cy, 13.0, accent_blue);

                let (pw, _) = text_renderer.measure_text("100%", 12.5, true);
                text_renderer.draw_text(
                    buf,
                    "100%",
                    right_edge - pw,
                    y + 35.0,
                    12.5,
                    accent_blue,
                    true,
                );

                let heading = format!("Verifying {}...", tag);
                let title_max_w = (right_edge - pw - content_x - 8.0).max(80.0);
                text_renderer.draw_text_truncated(
                    buf,
                    &heading,
                    content_x,
                    y + 35.0,
                    13.0,
                    title_max_w,
                    palette.primary_fg,
                    true,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    "Checking SHA-256 checksum & PE signature...",
                    content_x,
                    y + 55.0,
                    10.5,
                    content_w,
                    palette.secondary_fg,
                    false,
                );
            }
            UpdateCardState::Installing { tag } => {
                let emerald_soft = if is_light {
                    Color::rgba(22, 163, 74, 0.11 * opacity)
                } else {
                    Color::rgba(34, 197, 94, 0.14 * opacity)
                };
                draw_circle(buf, badge_cx, badge_cy, badge_r, emerald_soft);
                draw_ring_meter(
                    buf,
                    badge_cx,
                    badge_cy,
                    badge_r,
                    2.5,
                    1.0,
                    palette.track_bg,
                    accent_emerald,
                );
                draw_checkmark_icon(buf, badge_cx, badge_cy, 13.0, accent_emerald);

                let (rw, _) = text_renderer.measure_text("Ready", 12.0, true);
                text_renderer.draw_text(
                    buf,
                    "Ready",
                    right_edge - rw,
                    y + 35.0,
                    12.0,
                    accent_emerald,
                    true,
                );

                let heading = format!("Installing {}...", tag);
                let title_max_w = (right_edge - rw - content_x - 8.0).max(80.0);
                text_renderer.draw_text_truncated(
                    buf,
                    &heading,
                    content_x,
                    y + 35.0,
                    13.0,
                    title_max_w,
                    palette.primary_fg,
                    true,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    "Swapping binary atomically & restarting...",
                    content_x,
                    y + 55.0,
                    10.5,
                    content_w,
                    palette.secondary_fg,
                    false,
                );
            }
            UpdateCardState::Failed { tag, error } => {
                draw_circle(buf, badge_cx, badge_cy, badge_r, red_tint);
                draw_ring_meter(
                    buf,
                    badge_cx,
                    badge_cy,
                    badge_r,
                    2.0,
                    1.0,
                    Color::rgba(0, 0, 0, 0.0),
                    accent_red,
                );
                let (ew, _) = text_renderer.measure_text("!", 15.0, true);
                text_renderer.draw_text(
                    buf,
                    "!",
                    badge_cx - ew * 0.5,
                    badge_cy + 5.5,
                    15.0,
                    accent_red,
                    true,
                );

                let (tw, _) = text_renderer.measure_text(tag, 9.5, true);
                let pill_w = (tw + 14.0).clamp(44.0, 96.0);
                let pill_h = 18.0;
                let pill_x = right_edge - pill_w;
                let pill_y = y + 21.0;
                draw_rounded_rect(buf, pill_x, pill_y, pill_w, pill_h, 9.0, red_tint);
                let max_tag_w = (pill_w - 10.0).max(20.0);
                let tag_draw_w = tw.min(max_tag_w);
                text_renderer.draw_text_truncated(
                    buf,
                    tag,
                    pill_x + (pill_w - tag_draw_w) * 0.5,
                    pill_y + 12.5,
                    9.5,
                    max_tag_w,
                    accent_red,
                    true,
                );

                let title_max_w = (pill_x - content_x - 8.0).max(80.0);
                text_renderer.draw_text_truncated(
                    buf,
                    "Update Failed",
                    content_x,
                    y + 35.0,
                    13.0,
                    title_max_w,
                    accent_red,
                    true,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    error,
                    content_x,
                    y + 55.0,
                    10.5,
                    content_w,
                    palette.secondary_fg,
                    false,
                );
            }
        }

        // Hairline divider
        draw_rounded_rect(
            buf,
            x + 18.0,
            y + 68.0,
            w - 36.0,
            1.0,
            0.5,
            palette.divider_col,
        );

        let btn_spec_stroke = Color::rgba(255, 255, 255, 0.22 * opacity);
        let white_btn_fg = Color::rgba(255, 255, 255, 0.98 * opacity);

        match card {
            UpdateCardState::Available { size_bytes, .. } => {
                let meta_text = if let Some(sz) = size_bytes {
                    format!("{} \u{00B7} SHA-256 verified", format_bytes_human(*sz))
                } else {
                    "SHA-256 verified".to_string()
                };
                text_renderer.draw_text_truncated(
                    buf,
                    &meta_text,
                    x + 18.0,
                    y + 95.5,
                    9.5,
                    172.0,
                    palette.muted_fg,
                    false,
                );

                let primary_rect = Rect {
                    x: right_edge - 136.0,
                    y: y + 78.0,
                    w: 136.0,
                    h: 28.0,
                };
                let later_rect = Rect {
                    x: primary_rect.x - 8.0 - 68.0,
                    y: y + 78.0,
                    w: 68.0,
                    h: 28.0,
                };

                let later_hover = cursor_pos
                    .map(|(px, py)| later_rect.contains(px, py))
                    .unwrap_or(false);
                let later_bg = if later_hover {
                    palette.btn_hover_bg
                } else {
                    palette.btn_bg
                };
                draw_rounded_rect(
                    buf,
                    later_rect.x,
                    later_rect.y,
                    later_rect.w,
                    later_rect.h,
                    14.0,
                    later_bg,
                );
                draw_rounded_rect_stroke(
                    buf,
                    later_rect.x,
                    later_rect.y,
                    later_rect.w,
                    later_rect.h,
                    14.0,
                    1.0,
                    palette.card_stroke,
                );
                let (lw, _) = text_renderer.measure_text("Later", 10.5, true);
                text_renderer.draw_text(
                    buf,
                    "Later",
                    later_rect.x + (later_rect.w - lw) * 0.5,
                    later_rect.y + 18.0,
                    10.5,
                    palette.primary_fg,
                    true,
                );

                let primary_hover = cursor_pos
                    .map(|(px, py)| primary_rect.contains(px, py))
                    .unwrap_or(false);
                let primary_bg = if primary_hover {
                    accent_blue_hover
                } else {
                    accent_blue
                };
                draw_rounded_rect(
                    buf,
                    primary_rect.x,
                    primary_rect.y,
                    primary_rect.w,
                    primary_rect.h,
                    14.0,
                    primary_bg,
                );
                draw_rounded_rect_stroke(
                    buf,
                    primary_rect.x,
                    primary_rect.y,
                    primary_rect.w,
                    primary_rect.h,
                    14.0,
                    1.0,
                    btn_spec_stroke,
                );
                let (pw, _) = text_renderer.measure_text("Update & Restart", 10.5, true);
                text_renderer.draw_text(
                    buf,
                    "Update & Restart",
                    primary_rect.x + (primary_rect.w - pw) * 0.5,
                    primary_rect.y + 18.0,
                    10.5,
                    white_btn_fg,
                    true,
                );

                if w > 340.0 {
                    self.click_targets
                        .push((later_rect, ClickAction::DismissUpdateCard));
                    self.click_targets
                        .push((primary_rect, ClickAction::ConfirmInstallUpdate));
                }
            }
            UpdateCardState::Downloading { percent, .. } => {
                let bar_prog = (*percent as f32 / 100.0)
                    .max(smooth_progress)
                    .clamp(0.02, 1.0);
                draw_progress_bar(
                    buf,
                    x + 18.0,
                    y + 79.0,
                    w - 36.0,
                    8.0,
                    bar_prog,
                    palette.track_bg,
                    accent_blue,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    "NotDynamicIsland will restart automatically when ready",
                    x + 18.0,
                    y + 105.0,
                    9.5,
                    w - 36.0,
                    palette.muted_fg,
                    false,
                );
            }
            UpdateCardState::Verifying { .. } => {
                draw_progress_bar(
                    buf,
                    x + 18.0,
                    y + 79.0,
                    w - 36.0,
                    8.0,
                    1.0,
                    palette.track_bg,
                    accent_blue,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    "Authenticating downloaded executable...",
                    x + 18.0,
                    y + 105.0,
                    9.5,
                    w - 36.0,
                    palette.muted_fg,
                    false,
                );
            }
            UpdateCardState::Installing { .. } => {
                draw_progress_bar(
                    buf,
                    x + 18.0,
                    y + 79.0,
                    w - 36.0,
                    8.0,
                    1.0,
                    palette.track_bg,
                    accent_emerald,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    "Launching updated version...",
                    x + 18.0,
                    y + 105.0,
                    9.5,
                    w - 36.0,
                    palette.muted_fg,
                    false,
                );
            }
            UpdateCardState::Failed { .. } => {
                text_renderer.draw_text_truncated(
                    buf,
                    "Current version remains untouched",
                    x + 18.0,
                    y + 95.5,
                    9.5,
                    218.0,
                    palette.muted_fg,
                    false,
                );

                let retry_rect = Rect {
                    x: right_edge - 84.0,
                    y: y + 78.0,
                    w: 84.0,
                    h: 28.0,
                };
                let close_rect = Rect {
                    x: retry_rect.x - 8.0 - 68.0,
                    y: y + 78.0,
                    w: 68.0,
                    h: 28.0,
                };

                let close_hover = cursor_pos
                    .map(|(px, py)| close_rect.contains(px, py))
                    .unwrap_or(false);
                let close_bg = if close_hover {
                    palette.btn_hover_bg
                } else {
                    palette.btn_bg
                };
                draw_rounded_rect(
                    buf,
                    close_rect.x,
                    close_rect.y,
                    close_rect.w,
                    close_rect.h,
                    14.0,
                    close_bg,
                );
                draw_rounded_rect_stroke(
                    buf,
                    close_rect.x,
                    close_rect.y,
                    close_rect.w,
                    close_rect.h,
                    14.0,
                    1.0,
                    palette.card_stroke,
                );
                let (cw, _) = text_renderer.measure_text("Close", 10.5, true);
                text_renderer.draw_text(
                    buf,
                    "Close",
                    close_rect.x + (close_rect.w - cw) * 0.5,
                    close_rect.y + 18.0,
                    10.5,
                    palette.primary_fg,
                    true,
                );

                let retry_hover = cursor_pos
                    .map(|(px, py)| retry_rect.contains(px, py))
                    .unwrap_or(false);
                let retry_bg = if retry_hover {
                    accent_blue_hover
                } else {
                    accent_blue
                };
                draw_rounded_rect(
                    buf,
                    retry_rect.x,
                    retry_rect.y,
                    retry_rect.w,
                    retry_rect.h,
                    14.0,
                    retry_bg,
                );
                draw_rounded_rect_stroke(
                    buf,
                    retry_rect.x,
                    retry_rect.y,
                    retry_rect.w,
                    retry_rect.h,
                    14.0,
                    1.0,
                    btn_spec_stroke,
                );
                let (rw, _) = text_renderer.measure_text("Retry", 10.5, true);
                text_renderer.draw_text(
                    buf,
                    "Retry",
                    retry_rect.x + (retry_rect.w - rw) * 0.5,
                    retry_rect.y + 18.0,
                    10.5,
                    white_btn_fg,
                    true,
                );

                if w > 340.0 {
                    self.click_targets
                        .push((close_rect, ClickAction::DismissUpdateCard));
                    self.click_targets
                        .push((retry_rect, ClickAction::ConfirmInstallUpdate));
                }
            }
        }
    }

    /// Notification 2: Headphones Connected / Disconnected
    fn render_headphones(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        name: &str,
        battery: u32,
        connected: bool,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;

        let bt_cx = x + 24.0;
        let outer_circle_color = if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else if connected {
            Color::rgba(30, 41, 59, 0.8 * opacity)
        } else {
            Color::rgba(45, 25, 25, 0.85 * opacity)
        };
        let dot_color = if connected {
            if is_light {
                Color::rgba(2, 132, 199, 0.98 * opacity)
            } else {
                Color::rgba(56, 189, 248, 0.95 * opacity)
            }
        } else {
            Color::rgba(248, 113, 113, 0.95 * opacity)
        };

        super::super::render::draw_circle(buf, bt_cx, cy, 10.0, outer_circle_color);
        super::super::render::draw_circle(buf, bt_cx, cy, 3.5, dot_color);

        let disp_name = if name.is_empty() {
            "Headphones"
        } else {
            // Strip technical driver suffixes like " (Realtek High Definition Audio)" if redundant
            if name.starts_with("Headphones (") {
                "Headphones"
            } else if name.starts_with("Speakers/Headphones (") {
                "Wired Headphones"
            } else {
                name
            }
        };

        let sub_str = if connected {
            if battery > 0 {
                format!("Connected · {}%", battery)
            } else {
                "Connected".to_string()
            }
        } else {
            "Disconnected".to_string()
        };

        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let sub_color = if !connected {
            Color::rgba(248, 113, 113, 0.90 * opacity)
        } else if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.85 * opacity)
        };

        text_renderer.draw_text(
            buf,
            disp_name,
            x + 46.0,
            cy - 1.0,
            13.0,
            title_color,
            true,
        );
        text_renderer.draw_text(
            buf,
            &sub_str,
            x + 46.0,
            cy + 13.0,
            10.5,
            sub_color,
            false,
        );

        draw_headphones_badge(buf, x + w - 28.0, cy, 14.0, opacity);
    }

    /// Notification 3: Volume
    fn render_volume(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        level: u32,
        muted: bool,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;
        let fg_color = if is_light {
            Color::rgba(15, 23, 42, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };
        let show_muted_icon = muted || level == 0;
        let spk_color = if show_muted_icon {
            Color::rgba(239, 68, 68, 0.95 * opacity)
        } else {
            fg_color
        };
        draw_speaker_icon(buf, x + 16.0, cy - 8.0, 16.0, show_muted_icon, spk_color);

        let bar_x = x + 44.0;
        let bar_w = w - 100.0;
        let prog = if muted { 0.0 } else { level as f32 / 100.0 };
        let bar_bg = if is_light {
            Color::rgba(0, 0, 0, 0.12 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.16 * opacity)
        };
        draw_progress_bar(
            buf,
            bar_x,
            cy - 3.5,
            bar_w,
            7.0,
            prog,
            bar_bg,
            fg_color,
        );

        let text = if muted { "Mute".to_string() } else { format!("{}%", level) };
        text_renderer.draw_text(buf, &text, bar_x + bar_w + 10.0, cy + 5.0, 12.0, fg_color, true);
    }

    /// Notification 4: Caps Lock
    fn render_caps_lock(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        _w: f32,
        h: f32,
        enabled: bool,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;
        let badge_bg = if enabled {
            Color::rgba(34, 197, 94, 0.3 * opacity)
        } else if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.12 * opacity)
        };
        let letter_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        draw_rounded_rect(buf, x + 16.0, cy - 11.0, 22.0, 22.0, 6.0, badge_bg);
        text_renderer.draw_text(buf, "A", x + 23.0, cy + 6.0, 13.0, letter_color, true);

        let status = if enabled { "Caps Lock ON" } else { "Caps Lock OFF" };
        let color = if enabled {
            if is_light { Color::rgba(22, 163, 74, 0.98 * opacity) } else { Color::rgba(34, 197, 94, 0.98 * opacity) }
        } else if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.85 * opacity)
        };
        text_renderer.draw_text(buf, status, x + 48.0, cy + 5.0, 12.5, color, true);
    }

    /// Notification 5: Color Picked Eyedropper Toast
    fn render_color_picked(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hex: &str,
        rgb: &str,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;
        let color = if hex.starts_with('#') && hex.len() == 7 {
            let r = u8::from_str_radix(&hex[1..3], 16).unwrap_or(255);
            let g = u8::from_str_radix(&hex[3..5], 16).unwrap_or(255);
            let b = u8::from_str_radix(&hex[5..7], 16).unwrap_or(255);
            Color::rgba(r, g, b, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };

        // Left Color Swatch Circle with border
        draw_circle(buf, x + 24.0, cy, 9.0, color);
        let swatch_border = if is_light {
            Color::rgba(0, 0, 0, 0.25 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.4 * opacity)
        };
        draw_circle(buf, x + 24.0, cy, 10.0, swatch_border);

        // Center: Hex code
        let hex_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        text_renderer.draw_text(
            buf,
            hex,
            x + 44.0,
            cy - 1.0,
            13.5,
            hex_color,
            true,
        );

        // Subtitle: Copied to clipboard
        let subtitle_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.90 * opacity)
        };
        text_renderer.draw_text(
            buf,
            "Copied to clipboard",
            x + 44.0,
            cy + 13.0,
            10.0,
            subtitle_color,
            false,
        );

        // Right: RGB values
        let rgb_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(203, 213, 225, 0.85 * opacity)
        };
        let (rgb_w, _) = text_renderer.measure_text(rgb, 10.5, false);
        text_renderer.draw_text(
            buf,
            rgb,
            x + w - 16.0 - rgb_w,
            cy + 4.5,
            10.5,
            rgb_color,
            false,
        );
    }

    /// Notification 6: Privacy Alert (Camera / Mic In-Use)
    fn render_privacy_alert(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        is_camera: bool,
        app_name: &str,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;
        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let app_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.90 * opacity)
        };

        if is_camera {
            let icon_color = if is_light {
                Color::rgba(22, 163, 74, 0.98 * opacity)
            } else {
                Color::rgba(34, 197, 94, 0.98 * opacity)
            };
            draw_camera_icon(buf, x + 24.0, cy, 18.0, icon_color);
            text_renderer.draw_text(buf, "Camera in use", x + 44.0, cy - 1.0, 12.5, title_color, true);
            text_renderer.draw_text(buf, app_name, x + 44.0, cy + 13.0, 10.5, app_color, false);
        } else {
            let icon_color = if is_light {
                Color::rgba(234, 88, 12, 0.98 * opacity)
            } else {
                Color::rgba(249, 115, 22, 0.98 * opacity)
            };
            draw_microphone_icon(buf, x + 24.0, cy, 18.0, false, icon_color);
            text_renderer.draw_text(buf, "Microphone in use", x + 44.0, cy - 1.0, 12.5, title_color, true);
            text_renderer.draw_text(buf, app_name, x + 44.0, cy + 13.0, 10.5, app_color, false);

            // Right Quick Mute Pill
            let mute_w = 56.0;
            let mute_h = 24.0;
            let mute_x = x + w - 16.0 - mute_w;
            let mute_rect = Rect { x: mute_x, y: cy - mute_h * 0.5, w: mute_w, h: mute_h };
            let mute_bg = if is_light {
                Color::rgba(239, 68, 68, 0.16 * opacity)
            } else {
                Color::rgba(239, 68, 68, 0.28 * opacity)
            };
            let mute_text = if is_light {
                Color::rgba(220, 38, 38, 0.98 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.98 * opacity)
            };
            draw_rounded_rect(buf, mute_x, cy - mute_h * 0.5, mute_w, mute_h, 12.0, mute_bg);
            text_renderer.draw_text(buf, "Mute", mute_x + 14.0, cy + 4.5, 11.0, mute_text, true);
            self.click_targets.push((mute_rect, ClickAction::ToggleMicMute));
        }
    }

    /// Notification 7: Timer Completed
    fn render_timer_completed(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        _w: f32,
        h: f32,
        message: &str,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;
        let icon_color = if is_light {
            Color::rgba(217, 119, 6, 0.98 * opacity)
        } else {
            Color::rgba(251, 191, 36, 0.98 * opacity)
        };
        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let msg_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.90 * opacity)
        };
        draw_timer_icon(buf, x + 24.0, cy, 18.0, icon_color);
        text_renderer.draw_text(buf, "Focus Session Complete", x + 44.0, cy - 1.0, 12.5, title_color, true);
        text_renderer.draw_text(buf, message, x + 44.0, cy + 13.0, 10.5, msg_color, false);
    }

    /// Notification: Smart Clipboard Pulse Toast
    fn render_clipboard_copied(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        preview: &str,
        item_count: usize,
        kind: ClipboardKind,
        opacity: f32,
        is_light: bool,
    ) {
        if matches!(kind, ClipboardKind::Screenshot) {
            self.click_targets
                .push((Rect { x, y, w, h }, ClickAction::OpenLatestScreenshotMarkup));
        }

        let cy = y + h * 0.5;

        // Left Icon badge in sleek frosted glass container
        let badge_bg = if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.10 * opacity)
        };
        let badge_stroke = if is_light {
            Color::rgba(0, 0, 0, 0.12 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.15 * opacity)
        };
        draw_rounded_rect(buf, x + 14.0, cy - 13.0, 26.0, 26.0, 7.0, badge_bg);
        draw_rounded_rect_stroke(buf, x + 14.0, cy - 13.0, 26.0, 26.0, 7.0, 0.75, badge_stroke);

        let icon_color = if is_light {
            Color::rgba(15, 23, 42, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        let title = match kind {
            ClipboardKind::Screenshot => {
                draw_snip_icon(buf, x + 27.0, cy, 15.0, icon_color);
                "Screenshot Saved to Shelf".to_string()
            }
            ClipboardKind::File => {
                draw_file_icon(buf, x + 19.5, cy - 8.0, 16.0, icon_color);
                if item_count > 1 {
                    format!("Copied {} files", item_count)
                } else {
                    "File Copied".to_string()
                }
            }
            ClipboardKind::Text => {
                draw_clipboard_icon(buf, x + 27.0, cy, 15.0, icon_color);
                "Copied to Clipboard".to_string()
            }
        };

        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        text_renderer.draw_text(
            buf,
            &title,
            x + 48.0,
            cy - 1.0,
            12.0,
            title_color,
            true,
        );

        // Subtitle: Preview of text or filename (clean truncated single-line)
        let display_preview = if preview.chars().count() > 36 {
            let mut s = preview.chars().take(34).collect::<String>();
            s.push_str("...");
            s
        } else {
            preview.to_string()
        };

        let subtitle_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(200, 205, 215, 0.75 * opacity)
        };
        text_renderer.draw_text(
            buf,
            &display_preview,
            x + 48.0,
            cy + 13.0,
            10.5,
            subtitle_color,
            false,
        );
    }

    /// Floating pill sub-notification displayed underneath expanded island when user is interacting
    fn render_sub_notification(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        target_y: f32,
        sub: &crate::ui::state::SubNotification,
        progress: f32,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        theme_progress: f32,
        backdrop: Option<&BackdropBlur>,
    ) {
        let Some((sub_x, sub_y, sub_w, sub_h, sub_r, sub_opacity)) =
            Self::compute_sub_notification_rect(buf.logical_width(), target_y, sub, progress, opacity)
        else {
            return;
        };
        let p = progress.clamp(0.0, 1.05);

        // Draw Liquid Glass Pill underneath
        if self.use_gpu_backdrop {
            draw_floating_pill_liquid_glass_gpu_overlay(
                buf,
                sub_x,
                sub_y,
                sub_w,
                sub_h,
                sub_r,
                sub_opacity,
                theme_progress,
            );
        } else if let Some(bd) = backdrop {
            draw_floating_pill_liquid_glass_with_backdrop(
                buf,
                sub_x,
                sub_y,
                sub_w,
                sub_h,
                sub_r,
                sub_opacity,
                theme_progress,
                bd,
            );
        } else {
            draw_floating_pill_liquid_glass_interpolated(
                buf,
                sub_x,
                sub_y,
                sub_w,
                sub_h,
                sub_r,
                sub_opacity,
                theme_progress,
            );
        }

        let cy = sub_y + sub_h * 0.5;
        let pill_rect = Rect { x: sub_x, y: sub_y, w: sub_w, h: sub_h };
        let is_hover = cursor_pos.map(|(mx, my)| pill_rect.contains(mx, my)).unwrap_or(false);
        let sub_lum = backdrop.map(|bd| bd.get_region_luminance(sub_x, sub_y, sub_w, sub_h)).unwrap_or(0.0);
        let is_sub_light = if backdrop.is_some() {
            sub_lum > 135.0
        } else {
            theme_progress < 0.5
        };

        let badge_bg = if is_sub_light {
            if is_hover {
                Color::rgba(0, 0, 0, 0.12 * sub_opacity)
            } else {
                Color::rgba(0, 0, 0, 0.06 * sub_opacity)
            }
        } else {
            if is_hover {
                Color::rgba(255, 255, 255, 0.22 * sub_opacity)
            } else {
                Color::rgba(255, 255, 255, 0.12 * sub_opacity)
            }
        };

        let sub_icon_color = if is_sub_light {
            Color::rgba(15, 23, 42, 0.95 * sub_opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * sub_opacity)
        };

        let sub_title_color = if is_sub_light {
            Color::rgba(15, 23, 42, 0.98 * sub_opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * sub_opacity)
        };

        let sub_message_color = if is_sub_light {
            Color::rgba(71, 85, 105, 0.90 * sub_opacity)
        } else {
            Color::rgba(203, 213, 225, 0.88 * sub_opacity)
        };

        match &sub.kind {
            NotificationKind::Banner { app_name, title, message } => {
                draw_circle(buf, sub_x + 24.0, cy, 13.0, badge_bg);
                draw_bell_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);

                let content_x = sub_x + 46.0;
                let app_label = if app_name.is_empty() { "Notification" } else { app_name.as_str() };
                let app_color = if is_sub_light {
                    Color::rgba(2, 132, 199, 0.98 * sub_opacity)
                } else {
                    Color::rgba(56, 189, 248, 0.98 * sub_opacity)
                };
                text_renderer.draw_text_truncated(
                    buf,
                    app_label,
                    content_x,
                    cy - 3.0,
                    9.5,
                    70.0,
                    app_color,
                    true,
                );

                let title_x = content_x + (app_label.len() as f32 * 6.2).min(70.0) + 8.0;
                let title_max_w = (sub_w - 60.0 - (title_x - sub_x)).max(40.0);
                text_renderer.draw_text_truncated(
                    buf,
                    title,
                    title_x,
                    cy - 3.0,
                    11.0,
                    title_max_w,
                    sub_title_color,
                    true,
                );

                text_renderer.draw_text_truncated(
                    buf,
                    message,
                    content_x,
                    cy + 12.0,
                    9.5,
                    sub_w - 60.0,
                    sub_message_color,
                    false,
                );

                if p > 0.4 && !sub.is_dismissing {
                    let action = if app_name == "Update" {
                        ClickAction::InstallAvailableUpdate
                    } else if is_screenshot_app(app_name) {
                        ClickAction::OpenLatestScreenshotMarkup
                    } else {
                        ClickAction::ActivateApp {
                            app_name: app_name.clone(),
                        }
                    };
                    self.click_targets.push((pill_rect, action));
                }
            }
            NotificationKind::PrivacyAlert { is_camera, app_name } => {
                draw_circle(buf, sub_x + 24.0, cy, 13.0, badge_bg);
                if *is_camera {
                    draw_camera_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);
                } else {
                    draw_microphone_icon(buf, sub_x + 24.0, cy, 12.0, false, sub_icon_color);
                }

                let content_x = sub_x + 46.0;
                let priv_tag_color = if is_sub_light {
                    Color::rgba(225, 29, 72, 0.98 * sub_opacity)
                } else {
                    Color::rgba(244, 63, 94, 0.98 * sub_opacity)
                };
                text_renderer.draw_text_truncated(buf, "Privacy Alert", content_x, cy - 3.0, 10.5, 90.0, priv_tag_color, true);
                let desc = format!("{} sedang mengakses {}", app_name, if *is_camera { "Kamera" } else { "Mikrofon" });
                text_renderer.draw_text_truncated(buf, &desc, content_x, cy + 12.0, 9.5, sub_w - 60.0, sub_message_color, false);

                if p > 0.4 && !sub.is_dismissing && !is_screenshot_app(app_name) {
                    self.click_targets.push((pill_rect, ClickAction::ActivateApp { app_name: app_name.clone() }));
                }
            }
            NotificationKind::TimerCompleted { message } => {
                draw_circle(buf, sub_x + 24.0, cy, 13.0, badge_bg);
                draw_timer_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);
                let content_x = sub_x + 46.0;
                let timer_tag_color = if is_sub_light {
                    Color::rgba(22, 163, 74, 0.98 * sub_opacity)
                } else {
                    Color::rgba(34, 197, 94, 0.98 * sub_opacity)
                };
                text_renderer.draw_text_truncated(buf, "Focus Timer", content_x, cy - 3.0, 10.5, 90.0, timer_tag_color, true);
                text_renderer.draw_text_truncated(buf, message, content_x, cy + 12.0, 9.5, sub_w - 60.0, sub_message_color, false);
            }
            NotificationKind::ClipboardCopied { preview, item_count, kind } => {
                draw_circle(buf, sub_x + 24.0, cy, 13.0, badge_bg);
                let tag = match kind {
                    ClipboardKind::Screenshot => {
                        draw_snip_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);
                        "Screenshot -> Shelf".to_string()
                    }
                    ClipboardKind::File => {
                        draw_file_icon(buf, sub_x + 19.0, cy - 6.0, 12.0, sub_icon_color);
                        if *item_count == 1 {
                            "Copied (1 file)".to_string()
                        } else {
                            format!("Copied ({} files)", item_count)
                        }
                    }
                    ClipboardKind::Text => {
                        draw_clipboard_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);
                        "Copied to Clipboard".to_string()
                    }
                };
                let content_x = sub_x + 46.0;
                let tag_color = if is_sub_light {
                    Color::rgba(2, 132, 199, 0.98 * sub_opacity)
                } else {
                    Color::rgba(56, 189, 248, 0.98 * sub_opacity)
                };
                text_renderer.draw_text_truncated(buf, &tag, content_x, cy - 3.0, 10.0, 130.0, tag_color, true);
                text_renderer.draw_text_truncated(buf, preview, content_x, cy + 12.0, 9.5, sub_w - 60.0, sub_message_color, false);

                if p > 0.4 && !sub.is_dismissing && matches!(kind, ClipboardKind::Screenshot) {
                    self.click_targets
                        .push((pill_rect, ClickAction::OpenLatestScreenshotMarkup));
                }
            }
            _ => {
                draw_circle(buf, sub_x + 24.0, cy, 13.0, badge_bg);
                draw_bell_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);
                text_renderer.draw_text(buf, "Notification", sub_x + 46.0, cy + 4.0, 11.0, sub_title_color, true);
            }
        }
    }

    fn render_header_bar(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        state: &IslandState,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + 18.0;
        let bat_cx = x + w * 0.5 - 72.0;
        draw_battery_circle_ring_adaptive(buf, bat_cx, cy, 6.0, state.battery_percent, state.is_charging, state.is_energy_saver, opacity, is_light);

        let header_time_color = if is_light {
            Color::rgba(15, 23, 42, 0.96 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        let header_time = get_formatted_header_time();
        text_renderer.draw_text(
            buf,
            &header_time,
            bat_cx + 14.0,
            cy + 4.0,
            11.5,
            header_time_color,
            true,
        );

        let wave_x = x + w - 38.0;
        self.draw_and_record_sound_wave(buf, wave_x, cy - 6.0, 22.0, 12.0, state.media_info.is_playing, state.anim_time, opacity, is_light);
    }

    fn render_bottom_navigation_dock(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        cx: f32,
        cy: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        const TITLES: [&str; 8] = [
            "Music",
            "Weather",
            "Shelf",
            "Calendar",
            "To-Do",
            "Tools",
            "Timer",
            "Assistant",
        ];

        let inactive_w = 19.0;
        let item_gap = 2.0;
        let total_items = 8;
        let dock_h = 20.0;
        let dock_r = 10.0;

        // Measure ideal active width for each title
        let mut active_widths = [0.0f32; 8];
        for i in 0..8 {
            let (tw, _) = text_renderer.measure_text(TITLES[i], 9.0, true);
            active_widths[i] = (tw + 26.0).max(52.0);
        }

        // Kinetic floating cursor position t driven by dock_pos spring
        let t = state.dock_pos.current;
        let clamped_t = t.clamp(0.0, 7.0);

        // Smooth continuous weights for each tab: 1.0 when active, linearly decaying to 0.0 when distance >= 1.0
        let mut weights = [0.0f32; 8];
        let mut item_widths = [0.0f32; 8];
        let mut total_content_w = 0.0f32;
        for i in 0..8 {
            let dist = (clamped_t - i as f32).abs();
            let p = (1.0 - dist).max(0.0);
            weights[i] = p;
            let w = inactive_w + (active_widths[i] - inactive_w) * p;
            item_widths[i] = w;
            total_content_w += w;
        }

        let total_dock_w = total_content_w + (total_items - 1) as f32 * item_gap + 8.0;
        let dock_x = cx - total_dock_w * 0.5;
        let dock_y = cy - dock_h * 0.5;

        // Semantic Dock styling: Dark charcoal & slate on Frosted Light, Crisp white on Dark Obsidian
        let (dock_bg, dock_stroke, pill_bg, pill_stroke, active_fg, hover_bg, hover_fg, normal_fg) = if is_light {
            (
                Color::rgba(0, 0, 0, 0.06 * opacity),
                Color::rgba(0, 0, 0, 0.09 * opacity),
                Color::rgba(0, 0, 0, 0.12 * opacity),
                Color::rgba(0, 0, 0, 0.18 * opacity),
                Color::rgba(15, 23, 42, 0.98 * opacity),
                Color::rgba(0, 0, 0, 0.08 * opacity),
                Color::rgba(15, 23, 42, 0.92 * opacity),
                Color::rgba(71, 85, 105, 0.65 * opacity),
            )
        } else {
            (
                Color::rgba(255, 255, 255, 0.07 * opacity),
                Color::rgba(255, 255, 255, 0.12 * opacity),
                Color::rgba(255, 255, 255, 0.22 * opacity),
                Color::rgba(255, 255, 255, 0.35 * opacity),
                Color::rgba(255, 255, 255, 0.98 * opacity),
                Color::rgba(255, 255, 255, 0.12 * opacity),
                Color::rgba(255, 255, 255, 0.95 * opacity),
                Color::rgba(255, 255, 255, 0.40 * opacity),
            )
        };

        // Render base dock background track
        draw_rounded_rect(buf, dock_x, dock_y, total_dock_w, dock_h, dock_r, dock_bg);
        draw_rounded_rect_stroke(buf, dock_x, dock_y, total_dock_w, dock_h, dock_r, 1.0, dock_stroke);

        // Compute starting x-position for each tab
        let mut item_xs = [0.0f32; 8];
        let mut cur_x = dock_x + 4.0;
        for i in 0..8 {
            item_xs[i] = cur_x;
            cur_x += item_widths[i] + item_gap;
        }

        // Continuous sliding capsule pill position and width with rubber-band edge overshoot
        let idx_floor = clamped_t.floor() as usize;
        let idx_ceil = (idx_floor + 1).min(7);
        let frac = clamped_t - idx_floor as f32;

        let base_pill_x = item_xs[idx_floor] * (1.0 - frac) + item_xs[idx_ceil] * frac;
        let pill_w = item_widths[idx_floor] * (1.0 - frac) + item_widths[idx_ceil] * frac;
        let overshoot_offset = (t - clamped_t) * (inactive_w + item_gap);
        let pill_x = base_pill_x + overshoot_offset;

        // Render kinetic sliding glass capsule pill
        draw_rounded_rect(buf, pill_x, dock_y + 2.0, pill_w, dock_h - 4.0, 8.0, pill_bg);
        draw_rounded_rect_stroke(buf, pill_x, dock_y + 2.0, pill_w, dock_h - 4.0, 8.0, 1.0, pill_stroke);

        // Render tabs: icons, animated labels, hover states, and click targets
        for i in 0..total_items {
            let page = ExpandedPage::from_index(i);
            let w = item_widths[i];
            let ix = item_xs[i];
            let p = weights[i];

            let item_rect = Rect {
                x: ix,
                y: dock_y + 2.0,
                w,
                h: dock_h - 4.0,
            };

            let is_hover = cursor_pos
                .map(|(px, py)| item_rect.contains(px, py))
                .unwrap_or(false);

            if is_hover && p < 0.25 {
                draw_rounded_rect(buf, item_rect.x, item_rect.y, item_rect.w, item_rect.h, 8.0, hover_bg);
            }

            // Smooth color interpolation between normal and active
            let icon_color = if p > 0.02 {
                let r = (normal_fg.r as f32 * (1.0 - p) + active_fg.r as f32 * p).round() as u8;
                let g = (normal_fg.g as f32 * (1.0 - p) + active_fg.g as f32 * p).round() as u8;
                let b = (normal_fg.b as f32 * (1.0 - p) + active_fg.b as f32 * p).round() as u8;
                let a = normal_fg.a * (1.0 - p) + active_fg.a * p;
                Color::rgba(r, g, b, a)
            } else if is_hover {
                hover_fg
            } else {
                normal_fg
            };

            // Micro-icon smoothly glides from centered (inactive) to x+10 (active)
            let icon_cx = ix + (inactive_w * 0.5) * (1.0 - p) + 10.0 * p;
            draw_dock_icon(buf, i, icon_cx, cy, icon_color);

            // Active page label smoothly fades in/out with spring progress
            if p > 0.05 {
                let label_a = (active_fg.a * p).clamp(0.0, 1.0);
                let label_color = Color::rgba(active_fg.r, active_fg.g, active_fg.b, label_a);
                let text_x = ix + 19.0;
                text_renderer.draw_text(buf, TITLES[i], text_x, cy + 3.5, 9.0, label_color, true);
            }

            self.click_targets.push((item_rect, ClickAction::SelectPage(page)));
        }
    }

    pub fn handle_click(&self, px: f32, py: f32) -> Option<ClickAction> {
        for (rect, action) in self.click_targets.iter().rev() {
            if rect.contains(px, py) {
                return Some(action.clone());
            }
        }
        None
    }
}

fn draw_dock_icon(buf: &mut PixelBuffer, page_idx: usize, cx: f32, cy: f32, color: Color) {
    match page_idx {
        0 => {
            // Music: Clean musical eighth note
            draw_circle(buf, cx - 1.8, cy + 2.2, 1.8, color);
            draw_rounded_rect(buf, cx - 0.7, cy - 3.5, 1.2, 5.5, 0.6, color);
            draw_circle(buf, cx + 0.8, cy - 2.8, 0.65, color);
            draw_circle(buf, cx + 1.8, cy - 1.6, 0.65, color);
        }
        1 => {
            // Weather: Sun
            draw_sun_icon(buf, cx, cy, 3.2, color);
        }
        2 => {
            // Shelf: Folder / File
            draw_file_icon(buf, cx - 3.5, cy - 4.0, 7.5, color);
        }
        3 => {
            // Calendar: Clean calendar icon
            draw_rounded_rect_stroke(buf, cx - 4.5, cy - 3.5, 9.0, 8.5, 1.5, 0.9, color);
            draw_rounded_rect(buf, cx - 3.5, cy - 1.5, 7.0, 1.0, 0.5, color);
            draw_circle(buf, cx - 2.0, cy - 4.2, 0.6, color);
            draw_circle(buf, cx + 2.0, cy - 4.2, 0.6, color);
            draw_circle(buf, cx - 1.8, cy + 1.5, 0.6, color);
            draw_circle(buf, cx + 1.8, cy + 1.5, 0.6, color);
        }
        4 => {
            // To-Do: Checklist checkbox with checkmark
            draw_todo_checkbox(buf, cx, cy, 4.2, true, false, color.a);
        }
        5 => {
            // Tools: Settings / Sliders
            draw_rounded_rect(buf, cx - 4.5, cy - 2.6, 9.0, 1.0, 0.5, color);
            draw_rounded_rect(buf, cx - 4.5, cy + 1.8, 9.0, 1.0, 0.5, color);
            draw_circle(buf, cx - 1.5, cy - 2.2, 1.3, color);
            draw_circle(buf, cx + 1.8, cy + 2.2, 1.3, color);
        }
        6 => {
            // Timer: Stopwatch
            draw_timer_icon(buf, cx, cy, 7.5, color);
        }
        7 => {
            // Assistant: Gemini sparkle
            draw_gemini_sparkle(buf, cx, cy, 3.8, color);
        }
        _ => {}
    }
}

fn format_media_display(raw_title: &str, raw_artist: &str) -> (String, String) {
    let mut title = raw_title.trim();
    let artist = raw_artist.trim();

    let mut is_streaming_service = false;
    let suffixes = [
        " - Netflix", " | Netflix", " - Watch on Netflix", " | Watch on Netflix",
        " - Disney+", " | Disney+", " - Prime Video", " | Prime Video",
        " - HBO Max", " | HBO Max", " - Apple TV", " | Apple TV",
    ];
    for suf in &suffixes {
        let lower_title = title.to_lowercase();
        let lower_suf = suf.to_lowercase();
        if lower_title.ends_with(&lower_suf) {
            let mut cut = title.len().saturating_sub(suf.len());
            while cut > 0 && !title.is_char_boundary(cut) {
                cut -= 1;
            }
            if cut > 0 {
                title = title[..cut].trim();
                is_streaming_service = true;
            }
        }
    }

    let artist_str = if !artist.is_empty() {
        artist.to_string()
    } else if is_streaming_service {
        "Netflix".to_string()
    } else {
        "Media Player".to_string()
    };

    (title.to_string(), artist_str)
}

fn render_album_art_tile(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    size: f32,
    artwork: Option<&[u32]>,
    art_w: usize,
    art_h: usize,
    opacity: f32,
) {
    let r = (size * 0.22).min(8.0);
    if let Some(pixels) = artwork {
        if art_w > 0 && art_h > 0 && pixels.len() >= art_w * art_h {
            let s = buf.scale;
            let px0 = x * s;
            let py0 = y * s;
            let psize = (size * s).max(1.0);
            let pr = r * s;
            let min_x = px0.floor().max(0.0) as usize;
            let max_x = (px0 + psize).ceil().min(buf.width as f32) as usize;
            let min_y = py0.floor().max(0.0) as usize;
            let max_y = (py0 + psize).ceil().min(buf.height as f32) as usize;

            for py in min_y..max_y {
                let p_yf = py as f32 + 0.5;
                let v = ((p_yf - py0) / psize).clamp(0.0, 1.0);
                let fy = v * (art_h - 1) as f32;
                let y0 = (fy.floor() as usize).min(art_h - 1);
                let y1 = (y0 + 1).min(art_h - 1);
                let wy = fy - y0 as f32;

                for px in min_x..max_x {
                    let p_xf = px as f32 + 0.5;
                    let u = ((p_xf - px0) / psize).clamp(0.0, 1.0);
                    let fx = u * (art_w - 1) as f32;
                    let x0 = (fx.floor() as usize).min(art_w - 1);
                    let x1 = (x0 + 1).min(art_w - 1);
                    let wx = fx - x0 as f32;

                    let dx = if p_xf < px0 + pr {
                        px0 + pr - p_xf
                    } else if p_xf > px0 + psize - pr {
                        p_xf - (px0 + psize - pr)
                    } else {
                        0.0
                    };
                    let dy = if p_yf < py0 + pr {
                        py0 + pr - p_yf
                    } else if p_yf > py0 + psize - pr {
                        p_yf - (py0 + psize - pr)
                    } else {
                        0.0
                    };
                    let dist = (dx * dx + dy * dy).sqrt();
                    let coverage = if dx > 0.0 && dy > 0.0 {
                        (pr + 0.5 - dist).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };

                    if coverage > 0.01 {
                        let p00 = pixels[y0 * art_w + x0];
                        let p10 = pixels[y0 * art_w + x1];
                        let p01 = pixels[y1 * art_w + x0];
                        let p11 = pixels[y1 * art_w + x1];

                        let w00 = (1.0 - wx) * (1.0 - wy);
                        let w10 = wx * (1.0 - wy);
                        let w01 = (1.0 - wx) * wy;
                        let w11 = wx * wy;

                        let sa = (((p00 >> 24) & 0xFF) as f32 * w00
                            + ((p10 >> 24) & 0xFF) as f32 * w10
                            + ((p01 >> 24) & 0xFF) as f32 * w01
                            + ((p11 >> 24) & 0xFF) as f32 * w11)
                            / 255.0
                            * opacity
                            * coverage;
                        let sr = (((p00 >> 16) & 0xFF) as f32 * w00
                            + ((p10 >> 16) & 0xFF) as f32 * w10
                            + ((p01 >> 16) & 0xFF) as f32 * w01
                            + ((p11 >> 16) & 0xFF) as f32 * w11)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                        let sg = (((p00 >> 8) & 0xFF) as f32 * w00
                            + ((p10 >> 8) & 0xFF) as f32 * w10
                            + ((p01 >> 8) & 0xFF) as f32 * w01
                            + ((p11 >> 8) & 0xFF) as f32 * w11)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                        let sb = ((p00 & 0xFF) as f32 * w00
                            + (p10 & 0xFF) as f32 * w10
                            + (p01 & 0xFF) as f32 * w01
                            + (p11 & 0xFF) as f32 * w11)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                        buf.blend_pixel(px, py, sr, sg, sb, sa);
                    }
                }
            }
            draw_rounded_rect_stroke(buf, x, y, size, size, r, 1.0, Color::rgba(255, 255, 255, 0.20 * opacity));
            return;
        }
    }

    let fb_r = (size * 0.24).min(10.0);
    draw_rounded_rect(buf, x, y, size, size, fb_r, Color::rgba(30, 41, 59, 0.85 * opacity));
    draw_rounded_rect_stroke(buf, x, y, size, size, fb_r, 1.0, Color::rgba(255, 255, 255, 0.15 * opacity));

    let cx = x + size * 0.5;
    let cy = y + size * 0.5;
    draw_circle(buf, cx, cy, (size * 0.29).max(3.5), Color::rgba(56, 189, 248, 0.9 * opacity));
    draw_circle(buf, cx, cy, (size * 0.10).max(1.5), Color::rgba(15, 23, 42, 0.95 * opacity));
}

fn format_seconds(secs: u32) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{:02}:{:02}", m, s)
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn get_formatted_date_parts() -> (String, String) {
    unsafe {
        let st = windows::Win32::System::SystemInformation::GetLocalTime();
        let day_str = DAYS.get(st.wDayOfWeek as usize).copied().unwrap_or("Sun");
        let mon_str = MONTHS
            .get(st.wMonth.saturating_sub(1) as usize)
            .copied()
            .unwrap_or("Jan");
        let date_part = format!("{} {} {} {}", day_str, st.wDay, mon_str, st.wYear);
        let time_part = format!("{:02}:{:02}", st.wHour, st.wMinute);
        (date_part, time_part)
    }
}

fn get_formatted_header_time() -> String {
    let (d, t) = get_formatted_date_parts();
    format!("{} {}", d, t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::state::GlassTheme;

    #[test]
    fn test_target_geometry() {
        let lm = LayoutManager::new();
        let mut state = IslandState::new();

        state.mode = IslandMode::Lyrics;
        let (_, _, w_lyr, h_lyr, r_lyr) = lm.compute_target_geometry(820.0, &state);
        assert_eq!((w_lyr, h_lyr, r_lyr), (600.0, 150.0, 24.0));
    }

    #[test]
    fn test_seek_relative_targets_registered() {
        let mut lm = LayoutManager::new();
        let tr = TextRenderer::new();
        let mut buf = PixelBuffer::new(820, 340);
        let mut state = IslandState::new();

        // 1. Music mode
        state.mode = IslandMode::Expanded(ExpandedPage::Music);
        let (x, y, w, h, _) = lm.compute_target_geometry(820.0, &state);
        lm.click_targets.clear();
        lm.render_music(&mut buf, &tr, x, y, w, h, &state, 1.0, None, false);
        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::SeekRelative(-5)));
        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::SeekRelative(5)));

        // 2. Lyrics mode
        state.mode = IslandMode::Lyrics;
        let (x, y, w, h, _) = lm.compute_target_geometry(820.0, &state);
        lm.click_targets.clear();
        let lyrics = SyncedLyrics::default();
        lm.render_lyrics(&mut buf, &tr, x, y, w, h, &state, &lyrics, 1.0, None, false);
        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::SeekRelative(-5)));
        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::SeekRelative(5)));
    }

    #[test]
    fn test_render_all_modes_visual() {
        use std::io::Write;

        let save_bmp = |buf: &PixelBuffer, path: &str| {
            let w = buf.width as u32;
            let h = buf.height as u32;
            let row_padded = ((w * 3 + 3) / 4) * 4;
            let file_size = 54 + row_padded * h;
            let mut file = std::fs::File::create(path).unwrap();
            let mut header = vec![0u8; 54];
            header[0] = b'B'; header[1] = b'M';
            header[2..6].copy_from_slice(&file_size.to_le_bytes());
            header[10..14].copy_from_slice(&54u32.to_le_bytes());
            header[14..18].copy_from_slice(&40u32.to_le_bytes());
            header[18..22].copy_from_slice(&(w as i32).to_le_bytes());
            header[22..26].copy_from_slice(&(h as i32).to_le_bytes());
            header[26..28].copy_from_slice(&1u16.to_le_bytes());
            header[28..30].copy_from_slice(&24u16.to_le_bytes());
            header[34..38].copy_from_slice(&(row_padded * h).to_le_bytes());
            file.write_all(&header).unwrap();

            let mut row = vec![0u8; row_padded as usize];
            for y in 0..h {
                let py = (h - 1 - y) as usize;
                for x in 0..w {
                    let px = x as usize;
                    let p = buf.data[py * buf.width + px];
                    let a = ((p >> 24) & 0xFF) as f32 / 255.0;
                    let r = (((p >> 16) & 0xFF) as f32).min(255.0);
                    let g = (((p >> 8) & 0xFF) as f32).min(255.0);
                    let b = ((p & 0xFF) as f32).min(255.0);

                    // Composite over wallpaper background (slate dark atmosphere) so transparent glass is seen realistically
                    let bg_r = 36.0 + (py as f32 / h as f32) * 14.0;
                    let bg_g = 42.0 + (py as f32 / h as f32) * 16.0;
                    let bg_b = 48.0 + (py as f32 / h as f32) * 20.0;
                    let out_r = (r + bg_r * (1.0 - a)).clamp(0.0, 255.0) as u8;
                    let out_g = (g + bg_g * (1.0 - a)).clamp(0.0, 255.0) as u8;
                    let out_b = (b + bg_b * (1.0 - a)).clamp(0.0, 255.0) as u8;

                    row[px * 3] = out_b;
                    row[px * 3 + 1] = out_g;
                    row[px * 3 + 2] = out_r;
                }
                file.write_all(&row).unwrap();
            }
        };

        let mut lm = LayoutManager::new();
        let tr = TextRenderer::new();
        let scratch_dir = std::env::temp_dir().to_string_lossy().to_string();

        // 1. Closed Mode (Resting notch with inverted corners)
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Closed;
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_closed.bmp", scratch_dir));
        }

        // 1b. Music Mode
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.glass_theme = GlassTheme::DarkObsidian;
            state.theme_spring.snap_to(1.0);
            state.mode = IslandMode::Expanded(ExpandedPage::Music);
            state.media_info.title = "NMIXX - DASH".to_string();
            state.media_info.artist = "NMIXX".to_string();
            state.media_info.duration_secs = 180;
            state.media_info.position_secs = 45;
            state.media_info.is_playing = true;
            state.media_info.has_media = true;
            state.lyrics_scroll_y = 28.0;
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_music.bmp", scratch_dir));
        }

        // 1c. Music Mode (Frosted Light Glass)
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.glass_theme = GlassTheme::FrostedLight;
            state.theme_spring.snap_to(0.0);
            state.mode = IslandMode::Expanded(ExpandedPage::Music);
            state.media_info.title = "NMIXX - DASH".to_string();
            state.media_info.artist = "NMIXX".to_string();
            state.media_info.duration_secs = 180;
            state.media_info.position_secs = 45;
            state.media_info.is_playing = true;
            state.media_info.has_media = true;
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_music_frosted.bmp", scratch_dir));
        }

        // 1d. Closed Mode (Frosted Light Glass)
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.glass_theme = GlassTheme::FrostedLight;
            state.theme_spring.snap_to(0.0);
            state.mode = IslandMode::Closed;
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_closed_frosted.bmp", scratch_dir));
        }

        // 2. Lyrics Mode (No divider line, seek buttons)
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Lyrics;
            state.media_info.title = "NMIXX - DASH".to_string();
            state.media_info.artist = "NMIXX".to_string();
            state.media_info.duration_secs = 180;
            state.media_info.position_secs = 45;
            state.media_info.is_playing = true;
            state.media_info.has_media = true;
            let mut lyrics = SyncedLyrics::default();
            lyrics.lines = vec![
                (35.0, "Inside someone like you now".to_string()),
                (45.0, "But had I known or I'd been shown back when how long It'd take me".to_string()),
                (55.0, "To break the charms that brought me harm that all but would erase me".to_string()),
                (65.0, "I never would no thought I could".to_string()),
            ];
            let layouts = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 304.0, state.show_romaji);
            state.lyrics_scroll_y = LayoutManager::get_lyric_target_y(&layouts, 1);
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_lyrics.bmp", scratch_dir));
        }

        // 2b. Lyrics Mode (Frosted Light)
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.glass_theme = GlassTheme::FrostedLight;
            state.theme_spring.snap_to(0.0);
            state.mode = IslandMode::Lyrics;
            state.media_info.title = "NMIXX - DASH".to_string();
            state.media_info.artist = "NMIXX".to_string();
            state.media_info.duration_secs = 180;
            state.media_info.position_secs = 45;
            state.media_info.is_playing = true;
            state.media_info.has_media = true;
            let mut lyrics = SyncedLyrics::default();
            lyrics.lines = vec![
                (35.0, "Inside someone like you now".to_string()),
                (45.0, "But had I known or I'd been shown back when how long It'd take me".to_string()),
                (55.0, "To break the charms that brought me harm that all but would erase me".to_string()),
                (65.0, "I never would no thought I could".to_string()),
            ];
            let layouts = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 304.0, state.show_romaji);
            state.lyrics_scroll_y = LayoutManager::get_lyric_target_y(&layouts, 1);
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_lyrics_frosted.bmp", scratch_dir));
        }

        // 3. To-Do Mode with active input & long text
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.todo.items.clear();
            state.mode = IslandMode::Expanded(ExpandedPage::ToDo);
            state.todo.is_input_active = true;
            state.todo.input.set_text("Beli buah segar di pasar pagi dan sayur bayam");
            state.anim_time = 0.1; // Cursor visible (0.1 * 2.5 = 0.25 < 0.5)
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_todo.bmp", scratch_dir));
        }

        // 4. Brightness Notification Mode (Apple monochrome white progress bar)
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Notification(NotificationKind::Brightness { level: 65 });
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_brightness.bmp", scratch_dir));
        }

        // 5. Volume Notification Mode (Apple pure white progress bar)
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Notification(NotificationKind::Volume { level: 80, muted: false });
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_volume.bmp", scratch_dir));
        }

        // 6. Focus Timer Mode
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Expanded(ExpandedPage::Timer);
            state.focus_timer.remaining_seconds = (23 * 60 + 45) as f32;
            state.focus_timer.is_running = true;
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_timer.bmp", scratch_dir));

            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::PrevPage));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::NextPage), "Timer must have NextPage arrow forward to Assistant");
        }

        // 7. Resting Notch with Active Privacy Indicators + Network Speed
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Resting;
            state.privacy.camera_active = true;
            state.privacy.mic_active = true;
            state.network_speed.download_bytes_sec = 4_840_000; // 4.8 MB/s (> 25 Mbps threshold)
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_resting_privacy.bmp", scratch_dir));
        }

        // 8. Color Picked Notification Toast
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Notification(NotificationKind::ColorPicked {
                hex: "#0A84FF".to_string(),
                rgb: "10, 132, 255".to_string(),
            });
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_color_picked.bmp", scratch_dir));
        }

        // 9. Tools & Control Center Page (5th Page)
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Expanded(ExpandedPage::Tools);
            state.privacy.mic_muted = false;
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_tools.bmp", scratch_dir));

            // Verify click targets registered for all 3 cards
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::StartColorPicker));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::TriggerSnip));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::ToggleMicMute));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::PrevPage));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::NextPage));
            assert_eq!(lm.click_targets.iter().filter(|(_, a)| matches!(a, ClickAction::SelectPage(_))).count(), 8);
        }

        // 9b. Calendar & Agenda Page
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Expanded(ExpandedPage::Calendar);
            state.calendar.view_year = 2026;
            state.calendar.view_month = 10;
            state.calendar.selected_day = 31;
            state.calendar.today_year = 2026;
            state.calendar.today_month = 10;
            state.calendar.today_day = 31;
            state.calendar.events.clear();
            state.calendar.events.push(crate::system::calendar::CalendarEvent {
                id: 1,
                title: "Daily Standup & Sync".to_string(),
                year: 2026,
                month: 10,
                day: 31,
                time_str: "09:30".to_string(),
                color_idx: 0,
                is_gcal: false,
            });
            state.calendar.events.push(crate::system::calendar::CalendarEvent {
                id: 2,
                title: "Review Design Nova".to_string(),
                year: 2026,
                month: 10,
                day: 31,
                time_str: "14:00".to_string(),
                color_idx: 1,
                is_gcal: true,
            });
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_calendar.bmp", scratch_dir));

            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::CalendarPrevMonth));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::CalendarNextMonth));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::CalendarJumpToToday));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::CalendarPromptAddEvent));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::CalendarSyncGoogle));
            assert_eq!(lm.click_targets.iter().filter(|(_, a)| matches!(a, ClickAction::SelectPage(_))).count(), 8);
        }

        // 9c. Live Weather Page
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Expanded(ExpandedPage::Weather);
            state.weather.temperature = 26.0;
            state.weather.apparent_temperature = 33.0;
            state.weather.city = "Tokyo".to_string();
            state.weather.weather_code = 3; // Overcast
            state.weather.is_day = false;
            state.weather.temp_max = 29.0;
            state.weather.temp_min = 23.0;
            state.weather.relative_humidity = 96;
            state.weather.wind_speed = 1.7;

            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_weather.bmp", scratch_dir));

            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::PrevPage));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::NextPage));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::RefreshWeather));
            assert_eq!(lm.click_targets.iter().filter(|(_, a)| matches!(a, ClickAction::SelectPage(_))).count(), 8);
        }

        // 9d. Gemini AI Assistant Page
        {
            let mut buf = PixelBuffer::new(820, 260);
            let mut state = IslandState::new();
            state.mode = IslandMode::Expanded(ExpandedPage::Assistant);
            state.assistant.last_response = "Hello! I'm your Gemini AI desktop assistant, ready to help with coding, productivity, or quick actions right from the Dynamic Island.".to_string();

            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_assistant.bmp", scratch_dir));

            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::PrevPage));
            assert!(!lm.click_targets.iter().any(|(_, a)| *a == ClickAction::NextPage), "Assistant is final page, must not have NextPage");
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::ToggleGlassTheme));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::AssistantFocusInput));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::AssistantSubmitPrompt));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::AssistantCopyResponse));
            assert_eq!(lm.click_targets.iter().filter(|(_, a)| matches!(a, ClickAction::SelectPage(_))).count(), 8);
        }

        // 9d. Groq AI Assistant Page with Select All (Ctrl+A) Highlight Active
        {
            let mut buf = PixelBuffer::new(820, 260);
            let mut state = IslandState::new();
            state.mode = IslandMode::Expanded(ExpandedPage::Assistant);
            state.assistant.is_input_active = true;
            state.assistant.input.set_text("Change monitor refresh rate to 144Hz");
            state.assistant.input.select_all();

            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_assistant_selection.bmp", scratch_dir));
        }

        // 9e. Groq AI Assistant Page (Frosted Light)
        {
            let mut buf = PixelBuffer::new(820, 260);
            let mut state = IslandState::new();
            state.glass_theme = GlassTheme::FrostedLight;
            state.theme_spring.snap_to(0.0);
            state.mode = IslandMode::Expanded(ExpandedPage::Assistant);
            state.assistant.last_response = "Hello! I'm your desktop assistant powered by Groq Cloud LPU — fast and responsive!".to_string();

            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_assistant_frosted.bmp", scratch_dir));
        }

        // 10. Voice Call HUD in Resting Mode
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Resting;
            state.set_call_active(true, false, "WhatsApp".to_string());
            state.active_call.duration_secs = 205; // 03:25
            state.privacy.mic_active = true;
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_call_voice.bmp", scratch_dir));
            assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::ToggleMicMute));
        }

        // 11. Video Call HUD in Resting Mode
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Resting;
            state.set_call_active(true, true, "Discord".to_string());
            state.active_call.duration_secs = 105; // 01:45
            state.privacy.mic_active = true;
            state.privacy.camera_active = true;
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;
            let lyrics = SyncedLyrics::default();
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            save_bmp(&buf, &format!(r"{}\render_call_video.bmp", scratch_dir));
        }

        // 12. Multibyte CJK & Japanese Lyrics Wrapping UTF-8 Safety
        {
            let japanese_lyric = "Romanceの神様 どうもありがとう";
            let (l1, l2) = LayoutManager::wrap_lyric_line(&tr, japanese_lyric, 13.0, 150.0, true);
            assert!(!l1.is_empty());
            assert!(l2.is_some());

            // Continuous Japanese string with no spaces
            let continuous_cjk = "私のお気に入りの曲を聴きながら散歩する午後";
            let (c1, c2) = LayoutManager::wrap_lyric_line(&tr, continuous_cjk, 13.0, 120.0, true);
            assert!(!c1.is_empty());
            assert!(c2.is_some());
        }

        // 13. Romaji Toggle Functionality & Button Hit-Target
        {
            let mut lyrics = SyncedLyrics::default();
            lyrics.has_cjk = true;
            lyrics.lines = vec![
                (10.0, "Romanceの神様".to_string()),
                (20.0, "どうもありがとう".to_string()),
            ];
            lyrics.romaji_lines = vec![
                (10.0, "Romance no kamisama".to_string()),
                (20.0, "doumo arigatou".to_string()),
            ];

            assert!(lyrics.has_romaji());

            // With show_romaji = true
            let layouts_ro = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 300.0, true);
            assert_eq!(layouts_ro[0].line1, "Romance no kamisama");

            // With show_romaji = false
            let layouts_orig = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 300.0, false);
            assert_eq!(layouts_orig[0].line1, "Romanceの神様");

            // Test render registers ToggleRomaji click target
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Lyrics;
            state.media_info.has_media = true;
            state.media_info.title = "Romance".to_string();
            let mut lm_test = LayoutManager::new();
            lm_test.render_lyrics(&mut buf, &tr, 110.0, 0.0, 600.0, 150.0, &state, &lyrics, 1.0, None, false);
            assert!(lm_test.click_targets.iter().any(|(_, a)| *a == ClickAction::ToggleRomaji));
        }

        // 14. To-Do Navigation Arrows (both < PrevPage and > NextPage)
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Expanded(ExpandedPage::ToDo);
            let (tx, ty, tw, th, _tr_val) = lm.compute_target_geometry(820.0, &state);
            assert_eq!(tw, 480.0);

            let mut lm_todo = LayoutManager::new();
            lm_todo.render_todo(&mut buf, &tr, tx, ty, tw, th, &state, 1.0, None, false);

            // Must have PrevPage and NextPage click targets
            let has_prev = lm_todo.click_targets.iter().any(|(_, a)| *a == ClickAction::PrevPage);
            let has_next = lm_todo.click_targets.iter().any(|(_, a)| *a == ClickAction::NextPage);
            assert!(has_prev, "ToDo must have PrevPage arrow (<)");
            assert!(has_next, "ToDo must have NextPage arrow (>)");

            // Verify next button is on the far right edge of the island
            let next_target = lm_todo.click_targets.iter().find(|(_, a)| *a == ClickAction::NextPage).unwrap();
            assert!(next_target.0.x >= tx + tw - 40.0);
        }

        // 15. Sun/Moon Glass Theme Toggle & No Outside Blur Bands
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.glass_theme = GlassTheme::DarkObsidian;
            state.mode = IslandMode::Expanded(ExpandedPage::Music);
            let (tx, ty, tw, th, _tr_val) = lm.compute_target_geometry(820.0, &state);

            let mut lm_music = LayoutManager::new();
            lm_music.render_music(&mut buf, &tr, tx, ty, tw, th, &state, 1.0, None, false);

            // ToggleGlassTheme target must be registered at the top-left
            let theme_target = lm_music
                .click_targets
                .iter()
                .find(|(_, a)| *a == ClickAction::ToggleGlassTheme);
            assert!(theme_target.is_some(), "Music mode must register ToggleGlassTheme");
            let (rect, _) = theme_target.unwrap();
            assert_eq!(rect.x, tx + 16.0);
            assert_eq!(rect.y, ty + 9.0);
            assert_eq!(rect.w, 38.0);
            assert_eq!(rect.h, 18.0);

            // Verify toggling state works
            let orig_theme = state.glass_theme;
            state.toggle_glass_theme();
            assert_ne!(state.glass_theme, orig_theme);
            state.toggle_glass_theme();
            assert_eq!(state.glass_theme, orig_theme);
        }

        // 16. Assistant Input Viewport Horizontal Scrolling
        {
            let tr = TextRenderer::new();
            let short = "Hi there";
            let res = LayoutManager::format_input_viewport(short, "|", 200.0, &tr, 10.5, 0);
            assert_eq!(res, "Hi there|");

            let long = "Bagaimana cara mengubah refresh rate monitor menjadi 144Hz di Windows 11";
            // Normal typing (scroll_offset = 0): cursor "|" MUST be at the end, and suffix visible!
            let at_cursor = LayoutManager::format_input_viewport(long, "|", 150.0, &tr, 10.5, 0);
            assert!(at_cursor.ends_with("Windows 11|") || at_cursor.ends_with("144Hz di Windows 11|"));
            assert!(at_cursor.starts_with("..."));

            // Scrolled left (scroll_offset = 40): earlier part of text is visible
            let scrolled = LayoutManager::format_input_viewport(long, "|", 150.0, &tr, 10.5, 40);
            assert!(scrolled.contains("Bagaimana") || scrolled.contains("cara"));
        }

        // 17. To-Do Multi-Line Text Wrapping & Dynamic Height
        {
            let tr = TextRenderer::new();
            let short = "Beli kopi";
            let short_lines = LayoutManager::wrap_todo_text(short, 194.0, &tr, 10.5, 3);
            assert_eq!(short_lines.len(), 1);
            assert_eq!(short_lines[0], "Beli kopi");

            let long = "Ingatkan pengguna untuk tidak membicarakan hal ini ke orang lain yang tidak berkepentingan";
            let long_lines = LayoutManager::wrap_todo_text(long, 194.0, &tr, 10.5, 3);
            assert!(long_lines.len() >= 2);
            assert!(long_lines.len() <= 3);

            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Expanded(ExpandedPage::ToDo);
            state.todo.items = vec![
                crate::system::todo::TodoItem {
                    id: 1,
                    text: long.to_string(),
                    done: false,
                },
            ];
            let (tx, ty, tw, th, _tr_val) = lm.compute_target_geometry(820.0, &state);
            assert_eq!(th, 168.0);

            let mut lm_todo = LayoutManager::new();
            lm_todo.render_todo(&mut buf, &tr, tx, ty, tw, th, &state, 1.0, None, false);

            // Find item target and verify its height expanded beyond 24px
            let item_target = lm_todo.click_targets.iter().find(|(_, a)| *a == ClickAction::ToggleTodo(1)).unwrap();
            assert!(item_target.0.h >= 38.0, "Multi-line task must expand downwards");
        }

        // 18. IslandShape: TopNotch vs FloatingPill Target Geometry
        {
            let mut state = IslandState::new();
            state.shape = IslandShape::TopNotch;
            let (_, ty_notch, _, _, _) = lm.compute_target_geometry(820.0, &state);
            assert_eq!(ty_notch, 0.0);

            state.shape = IslandShape::FloatingPill;
            let (_, ty_pill, _, _, _) = lm.compute_target_geometry(820.0, &state);
            assert_eq!(ty_pill, 8.0);
        }

        // 19. Screenshot Notifications open Snipping Tool markup; regular notifications activate their app
        {
            let mut buf = PixelBuffer::new(820, 200);
            let mut state = IslandState::new();
            state.mode = IslandMode::Notification(NotificationKind::Banner {
                app_name: "Snipping Tool".to_string(),
                title: "Screenshot captured".to_string(),
                message: "Select here to markup and share".to_string(),
            });
            let mut lm_snip = LayoutManager::new();
            let springs = SpringRect::new(200.0, 0.0, 300.0, 48.0, 20.0);
            let lyrics = SyncedLyrics::default();
            lm_snip.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            assert!(
                !lm_snip.click_targets.iter().any(|(_, a)| matches!(a, ClickAction::ActivateApp { .. })),
                "Screenshot notifications must not trigger generic ActivateApp"
            );
            assert!(
                lm_snip.click_targets.iter().any(|(_, a)| *a == ClickAction::OpenLatestScreenshotMarkup),
                "Screenshot banner must trigger OpenLatestScreenshotMarkup"
            );

            // Clipboard Screenshot pulse must also trigger OpenLatestScreenshotMarkup
            state.mode = IslandMode::Notification(NotificationKind::ClipboardCopied {
                preview: "Screenshot.png".to_string(),
                item_count: 1,
                kind: ClipboardKind::Screenshot,
            });
            let mut lm_clip_snip = LayoutManager::new();
            lm_clip_snip.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            assert!(
                lm_clip_snip.click_targets.iter().any(|(_, a)| *a == ClickAction::OpenLatestScreenshotMarkup),
                "Screenshot ClipboardCopied pulse must trigger OpenLatestScreenshotMarkup"
            );

            // Plain text clipboard pulse must NOT trigger OpenLatestScreenshotMarkup
            state.mode = IslandMode::Notification(NotificationKind::ClipboardCopied {
                preview: "Hello".to_string(),
                item_count: 1,
                kind: ClipboardKind::Text,
            });
            let mut lm_clip_txt = LayoutManager::new();
            lm_clip_txt.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            assert!(
                !lm_clip_txt.click_targets.iter().any(|(_, a)| *a == ClickAction::OpenLatestScreenshotMarkup),
                "Text ClipboardCopied pulse must not trigger OpenLatestScreenshotMarkup"
            );

            // Regular app notification (e.g. WhatsApp) MUST be clickable via ActivateApp
            state.mode = IslandMode::Notification(NotificationKind::Banner {
                app_name: "WhatsApp".to_string(),
                title: "John".to_string(),
                message: "Hello".to_string(),
            });
            let mut lm_wa = LayoutManager::new();
            lm_wa.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            assert!(
                lm_wa.click_targets.iter().any(|(_, a)| matches!(a, ClickAction::ActivateApp { app_name } if app_name == "WhatsApp")),
                "WhatsApp notification must be clickable"
            );

            // Update banner must register InstallAvailableUpdate instead of ActivateApp
            state.mode = IslandMode::Notification(NotificationKind::Banner {
                app_name: "Update".to_string(),
                title: "Update Available".to_string(),
                message: "v3.1 is ready".to_string(),
            });
            let mut lm_upd = LayoutManager::new();
            lm_upd.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
            assert!(
                lm_upd.click_targets.iter().any(|(_, a)| *a == ClickAction::InstallAvailableUpdate),
                "Update banner must trigger InstallAvailableUpdate"
            );
            assert!(
                !lm_upd.click_targets.iter().any(|(_, a)| matches!(a, ClickAction::ActivateApp { .. })),
                "Update banner must not trigger generic ActivateApp"
            );
        }

        // 20. Assistant Word Wrapping (long unspaced URLs/paths + paragraph breaks + no bogus ellipsis)
        {
            let long_url = "https://example.com/very/long/path/without/spaces/segment_one/segment_two/segment_three/file.png";
            let wrapped = LayoutManager::wrap_text_lines(long_url, 200.0, &tr, 12.0, 20);
            assert!(wrapped.len() >= 2, "Unspaced URL must wrap across lines");
            for line in &wrapped {
                let (lw, _) = tr.measure_text(line, 12.0, false);
                assert!(lw <= 202.0, "Wrapped line '{}' ({}px) exceeded max_w", line, lw);
            }
            assert!(!wrapped.last().unwrap().ends_with("..."), "Non-truncated wrap must not append ellipsis");

            let with_para = "Paragraf satu.\n\nParagraf dua.";
            let para_lines = LayoutManager::wrap_text_lines(with_para, 300.0, &tr, 12.0, 20);
            assert_eq!(para_lines, vec!["Paragraf satu.", "", "Paragraf dua."]);
        }

        // 21. Assistant Readability Contrast over Bright White & Mid-Tone Backdrops
        {
            for bg_pixel in [0xFFFFFFFFu32, 0xFF708090u32] {
                let mut buf = PixelBuffer::new(820, 260);
                let mut state = IslandState::new();
                state.mode = IslandMode::Expanded(ExpandedPage::Assistant);
                state.assistant.last_response = "Sample high-contrast AI reply text for readability verification across bright and mid-tone backdrops.".to_string();

                let mut bd = BackdropBlur::new(820, 240);
                bd.raw_buffer.fill(bg_pixel);
                bd.apply_optical_blur(2);

                let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
                let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
                springs.x.current = tx;
                springs.y.current = ty;
                springs.width.current = tw;
                springs.height.current = th;
                springs.corner_radius.current = tr_val;
                springs.opacity.current = 1.0;

                let lyrics = SyncedLyrics::default();
                let mut lm_ai = LayoutManager::new();
                lm_ai.render(&mut buf, &tr, &springs, &state, &lyrics, None, Some(&bd));

                let card_rect = LayoutManager::assistant_card_rect(tx, ty, tw);
                let mut min_lum = 255.0f32;
                let mut max_lum = 0.0f32;
                let y_start = (card_rect.y + 30.0) as usize;
                let y_end = (card_rect.y + 60.0) as usize;
                let x_start = (card_rect.x + 14.0) as usize;
                let x_end = (card_rect.x + 220.0) as usize;
                for py in y_start..y_end {
                    for px in x_start..x_end {
                        let p = buf.data[py * buf.width + px];
                        let r = ((p >> 16) & 0xFF) as f32;
                        let g = ((p >> 8) & 0xFF) as f32;
                        let b = (p & 0xFF) as f32;
                        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
                        min_lum = min_lum.min(lum);
                        max_lum = max_lum.max(lum);
                    }
                }
                assert!(
                    (max_lum - min_lum) > 120.0,
                    "Insufficient contrast range ({:.1}..{:.1}) in Assistant body for bg {:#010X}",
                    min_lum, max_lum, bg_pixel
                );
            }
        }
    }

    #[test]
    fn test_cached_lyric_layouts_match_and_invalidate() {
        let tr = TextRenderer::new();
        let mut lm = LayoutManager::new();
        let lyrics = SyncedLyrics {
            track_title: "Cache Test".to_string(),
            lines: vec![
                (0.0, "Short line".to_string()),
                (3.0, "This is a much longer lyric line that should wrap neatly across two lines inside the 304px lyrics column".to_string()),
                (7.0, "Final line".to_string()),
            ],
            romaji_lines: vec![
                (0.0, "Romaji short".to_string()),
                (3.0, "Romaji much longer wrapped line that wraps neatly across two lines inside the lyrics column".to_string()),
                (7.0, "Romaji final".to_string()),
            ],
            has_cjk: true,
        };

        let ref_orig = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 304.0, false);
        for (idx, item) in ref_orig.iter().enumerate() {
            let (ay, max_s) = lm.sync_lyrics_layout(&tr, &lyrics, 10, 304.0, false, idx);
            assert!((ay - LayoutManager::get_lyric_target_y(&ref_orig, idx)).abs() < 0.01);
            assert!((max_s - ref_orig.last().unwrap().y_offset).abs() < 0.01);
            let cached_item = &lm.lyrics_layout_cache.as_ref().unwrap().entries[idx];
            assert_eq!(cached_item.is_wrapped, item.is_wrapped);
            assert_eq!(
                &lyrics.lines[idx].1[cached_item.line1.0..cached_item.line1.1],
                item.line1
            );
        }

        // Switching romaji or version invalidates and recomputes accurately
        let ref_ro = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 304.0, true);
        let (ay_ro, _) = lm.sync_lyrics_layout(&tr, &lyrics, 11, 304.0, true, 1);
        assert!((ay_ro - LayoutManager::get_lyric_target_y(&ref_ro, 1)).abs() < 0.01);
    }

    #[test]
    fn test_redraw_sound_wave_only_preserves_surrounding_pixels() {
        let mut lm = LayoutManager::new();
        let mut buf = PixelBuffer::new(200, 60);
        // Fill uniform sentinel background across whole canvas
        buf.data.fill(0xFF12_3456);

        lm.draw_and_record_sound_wave(&mut buf, 140.0, 16.0, 22.0, 12.0, true, 0.25, 1.0, false);
        let dirty = lm
            .redraw_sound_wave_only(&mut buf, 1.15)
            .expect("wave micro region must be cached");
        assert!(dirty.2 <= 166 && dirty.0 >= 136);
        assert!(dirty.3 <= 32 && dirty.1 >= 12);

        // Surrounding pixels outside `dirty` must remain 100% untouched
        for y in 0..buf.height {
            for x in 0..buf.width {
                let inside = x >= dirty.0 as usize
                    && x < dirty.2 as usize
                    && y >= dirty.1 as usize
                    && y < dirty.3 as usize;
                if !inside {
                    assert_eq!(buf.data[y * buf.width + x], 0xFF12_3456);
                }
            }
        }
        // Inside wave box should have rendered white bar pixels
        let mut has_bar = false;
        for y in (dirty.1 as usize)..(dirty.3 as usize) {
            for x in (dirty.0 as usize)..(dirty.2 as usize) {
                if buf.data[y * buf.width + x] != 0xFF12_3456 {
                    has_bar = true;
                    break;
                }
            }
        }
        assert!(has_bar);
    }

    #[test]
    fn test_hover_zone_key_deduplication() {
        let mut lm = LayoutManager::new();
        lm.click_targets.push((
            Rect {
                x: 20.0,
                y: 20.0,
                w: 40.0,
                h: 24.0,
            },
            ClickAction::PrevPage,
        ));
        lm.click_targets.push((
            Rect {
                x: 100.0,
                y: 20.0,
                w: 40.0,
                h: 24.0,
            },
            ClickAction::NextPage,
        ));
        lm.progress_bar_rect = Some(Rect {
            x: 50.0,
            y: 100.0,
            w: 180.0,
            h: 16.0,
        });
        lm.media_volume_bar_rect = Some(Rect {
            x: 67.0,
            y: 130.0,
            w: 74.0,
            h: 20.0,
        });

        assert_eq!(lm.hover_zone_key(30.0, 30.0), Some(0));
        assert_eq!(lm.hover_zone_key(120.0, 30.0), Some(1));
        assert_eq!(lm.hover_zone_key(10.0, 10.0), None);
        assert_eq!(lm.hover_zone_key(120.0, 108.0), Some(usize::MAX));
        assert_eq!(lm.hover_zone_key(90.0, 140.0), Some(usize::MAX - 1));
    }

    #[test]
    fn test_media_volume_rects_non_overlapping() {
        let cur_x = 100.0;
        let cur_y = 0.0;
        let cur_w = 392.0;
        let (mute_rect, slider_rect, track_x, track_w) =
            LayoutManager::media_volume_rects(cur_x, cur_y, cur_w);

        let lyrics_right = cur_x + 16.0 + 24.0;
        let prev_left = cur_x + cur_w * 0.5 - 48.0;

        assert!(mute_rect.x > lyrics_right);
        assert!(slider_rect.x > mute_rect.x + mute_rect.w);
        assert!(slider_rect.x + slider_rect.w < prev_left);
        assert!(track_x >= slider_rect.x);
        assert!(track_x + track_w <= slider_rect.x + slider_rect.w);
    }

    #[test]
    fn test_render_update_card_states_and_hit_targets() {
        let tr = TextRenderer::new();
        let lyrics = SyncedLyrics::default();
        let states = [
            UpdateCardState::Available {
                tag: "v3.0.2".to_string(),
                title: "Liquid Glass Updater Card".to_string(),
                size_bytes: Some(1_297_920),
            },
            UpdateCardState::Downloading {
                tag: "v3.0.2".to_string(),
                downloaded_bytes: 512_000,
                total_bytes: Some(1_297_920),
                percent: 39,
            },
            UpdateCardState::Verifying {
                tag: "v3.0.2".to_string(),
            },
            UpdateCardState::Installing {
                tag: "v3.0.2".to_string(),
            },
            UpdateCardState::Failed {
                tag: "v3.0.2".to_string(),
                error: "Network timeout while downloading".to_string(),
            },
        ];

        for bg_pixel in [0xFF101828u32, 0xFFF8FAFCu32] {
            let mut bd = BackdropBlur::new(820, 240);
            bd.raw_buffer.fill(bg_pixel);
            bd.apply_optical_blur(2);

            for card in &states {
                let mut state = IslandState::new();
                state.show_update_card(card.clone());
                let mut lm = LayoutManager::new();
                let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
                assert_eq!((tw, th, tr_val), (432.0, 124.0, 24.0));

                let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
                springs.x.current = tx;
                springs.y.current = ty;
                springs.width.current = tw;
                springs.height.current = th;
                springs.corner_radius.current = tr_val;
                springs.opacity.current = 1.0;

                let mut buf = PixelBuffer::new(820, 200);
                lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, Some(&bd));

                assert!(
                    buf.data.iter().any(|&px| px != 0),
                    "Update card must render visible pixels"
                );

                match card {
                    UpdateCardState::Available { .. } | UpdateCardState::Failed { .. } => {
                        assert_eq!(lm.click_targets.len(), 2);
                        let (r0, a0) = &lm.click_targets[0];
                        let (r1, a1) = &lm.click_targets[1];
                        assert_eq!(*a0, ClickAction::DismissUpdateCard);
                        assert_eq!(*a1, ClickAction::ConfirmInstallUpdate);
                        assert!(r0.x >= tx && r0.y >= ty && r0.x + r0.w <= tx + tw && r0.y + r0.h <= ty + th);
                        assert!(r1.x >= tx && r1.y >= ty && r1.x + r1.w <= tx + tw && r1.y + r1.h <= ty + th);
                        assert!(r0.x + r0.w < r1.x, "Buttons must not overlap");
                    }
                    UpdateCardState::Downloading { .. }
                    | UpdateCardState::Verifying { .. }
                    | UpdateCardState::Installing { .. } => {
                        assert!(
                            lm.click_targets.is_empty(),
                            "Active transfer/install states must not expose action buttons"
                        );
                    }
                }
            }
        }

        if let Some(out_path) = std::env::var_os("NDI_UPDATE_CARD_PREVIEW_BMP") {
            let preview_states = [
                (
                    UpdateCardState::Available {
                        tag: "v3.0.2".to_string(),
                        title: "Liquid Glass Updater Card & Live Progress Bar".to_string(),
                        size_bytes: Some(1_308_672),
                    },
                    0.0f32,
                ),
                (
                    UpdateCardState::Downloading {
                        tag: "v3.0.2".to_string(),
                        downloaded_bytes: 811_008,
                        total_bytes: Some(1_308_672),
                        percent: 62,
                    },
                    0.62f32,
                ),
                (
                    UpdateCardState::Verifying {
                        tag: "v3.0.2".to_string(),
                    },
                    1.0f32,
                ),
                (
                    UpdateCardState::Installing {
                        tag: "v3.0.2".to_string(),
                    },
                    1.0f32,
                ),
                (
                    UpdateCardState::Failed {
                        tag: "v3.0.2".to_string(),
                        error: "Network timeout while contacting GitHub Releases".to_string(),
                    },
                    0.0f32,
                ),
            ];

            let sample_bg = |col: usize, u: f32, v: f32| -> u32 {
                if col == 0 {
                    // Rich midnight gradient with subtle diagonal teal/indigo glow
                    let base_r = 14.0 + (32.0 - 14.0) * (0.45 * u + 0.55 * v);
                    let base_g = 22.0 + (46.0 - 22.0) * (0.45 * u + 0.55 * v);
                    let base_b = 38.0 + (74.0 - 38.0) * (0.45 * u + 0.55 * v);
                    let dx1 = (u - 0.28) * 1.6;
                    let dy1 = v - 0.35;
                    let g1 = (-(dx1 * dx1 + dy1 * dy1) * 3.8).exp();
                    let dx2 = (u - 0.78) * 1.5;
                    let dy2 = v - 0.72;
                    let g2 = (-(dx2 * dx2 + dy2 * dy2) * 3.2).exp();
                    let r = (base_r + g1 * 18.0 + g2 * 44.0).clamp(0.0, 255.0) as u32;
                    let g = (base_g + g1 * 64.0 + g2 * 30.0).clamp(0.0, 255.0) as u32;
                    let b = (base_b + g1 * 88.0 + g2 * 96.0).clamp(0.0, 255.0) as u32;
                    0xFF00_0000 | (r << 16) | (g << 8) | b
                } else {
                    // Bright daylight sky/cloud gradient with subtle warm cream/blue tint
                    let base_r = 226.0 + (248.0 - 226.0) * (0.4 * u + 0.6 * v);
                    let base_g = 238.0 + (250.0 - 238.0) * (0.4 * u + 0.6 * v);
                    let base_b = 250.0 + (252.0 - 250.0) * (0.4 * u + 0.6 * v);
                    let dx1 = (u - 0.24) * 1.5;
                    let dy1 = v - 0.30;
                    let g1 = (-(dx1 * dx1 + dy1 * dy1) * 3.5).exp();
                    let dx2 = (u - 0.80) * 1.4;
                    let dy2 = v - 0.76;
                    let g2 = (-(dx2 * dx2 + dy2 * dy2) * 3.2).exp();
                    let r = (base_r - g1 * 28.0 + g2 * 10.0).clamp(0.0, 255.0) as u32;
                    let g = (base_g - g1 * 6.0 + g2 * 2.0).clamp(0.0, 255.0) as u32;
                    let b = (base_b + g1 * 10.0 - g2 * 16.0).clamp(0.0, 255.0) as u32;
                    0xFF00_0000 | (r << 16) | (g << 8) | b
                }
            };

            let tile_lw = 472usize;
            let tile_lh = 148usize;
            let scale = 2.0f32;
            let tile_pw = (tile_lw as f32 * scale) as usize; // 944
            let tile_ph = (tile_lh as f32 * scale) as usize; // 296
            let gap = 12usize;
            let cols = 2usize;
            let rows = preview_states.len();
            let sheet_w = cols * tile_pw + (cols + 1) * gap;
            let sheet_h = rows * tile_ph + (rows + 1) * gap;
            let mut sheet = vec![0xFF1F_2937u32; sheet_w * sheet_h];

            for (row, (card, prog)) in preview_states.iter().enumerate() {
                for col in 0..cols {
                    let mut bd = BackdropBlur::new_scaled(tile_pw, tile_ph, scale);
                    let bdw = bd.width;
                    let bdh = bd.height;
                    for by in 0..bdh {
                        let v = by as f32 / (bdh.saturating_sub(1).max(1) as f32);
                        for bx in 0..bdw {
                            let u = bx as f32 / (bdw.saturating_sub(1).max(1) as f32);
                            bd.raw_buffer[by * bdw + bx] = sample_bg(col, u, v);
                        }
                    }
                    bd.apply_optical_blur(6);

                    let mut state = IslandState::new();
                    state.shape = IslandShape::FloatingPill;
                    if col == 0 {
                        state.glass_theme = crate::ui::state::GlassTheme::DarkObsidian;
                        state.theme_spring.snap_to(1.0);
                    } else {
                        state.glass_theme = crate::ui::state::GlassTheme::FrostedLight;
                        state.theme_spring.snap_to(0.0);
                    }
                    state.show_update_card(card.clone());
                    state.update_progress_spring.snap_to(*prog);

                    let mut lm = LayoutManager::new();
                    let (tx, _ty, tw, th, tr_val) =
                        lm.compute_target_geometry(tile_lw as f32, &state);
                    let ty = (tile_lh as f32 - th) * 0.5;
                    let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
                    springs.x.current = tx;
                    springs.y.current = ty;
                    springs.width.current = tw;
                    springs.height.current = th;
                    springs.corner_radius.current = tr_val;
                    springs.opacity.current = 1.0;

                    let mut buf = PixelBuffer::new_scaled(tile_lw, tile_lh, scale);
                    lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, Some(&bd));

                    let ox = gap + col * (tile_pw + gap);
                    let oy = gap + row * (tile_ph + gap);
                    for py in 0..tile_ph {
                        let v = py as f32 / (tile_ph.saturating_sub(1).max(1) as f32);
                        for px in 0..tile_pw {
                            let u = px as f32 / (tile_pw.saturating_sub(1).max(1) as f32);
                            let bg = sample_bg(col, u, v);
                            let src = buf.data[py * tile_pw + px];
                            let sa = (src >> 24) & 0xFF;
                            let out = if sa == 255 {
                                src
                            } else if sa == 0 {
                                bg
                            } else {
                                let inv_a = 255 - sa;
                                let sr = (src >> 16) & 0xFF;
                                let sg = (src >> 8) & 0xFF;
                                let sb = src & 0xFF;
                                let br = (bg >> 16) & 0xFF;
                                let bg_c = (bg >> 8) & 0xFF;
                                let bb = bg & 0xFF;
                                let r = (sr + (br * inv_a) / 255).min(255);
                                let g = (sg + (bg_c * inv_a) / 255).min(255);
                                let b = (sb + (bb * inv_a) / 255).min(255);
                                0xFF00_0000 | (r << 16) | (g << 8) | b
                            };
                            sheet[(oy + py) * sheet_w + (ox + px)] = out;
                        }
                    }
                }
            }

            // Write 32-bit uncompressed top-down BMP
            let w_u32 = sheet_w as u32;
            let h_u32 = sheet_h as u32;
            let file_size = 54 + w_u32 * h_u32 * 4;
            let mut bytes = Vec::with_capacity(file_size as usize);
            bytes.extend_from_slice(b"BM");
            bytes.extend_from_slice(&file_size.to_le_bytes());
            bytes.extend_from_slice(&0u32.to_le_bytes());
            bytes.extend_from_slice(&54u32.to_le_bytes());
            bytes.extend_from_slice(&40u32.to_le_bytes());
            bytes.extend_from_slice(&w_u32.to_le_bytes());
            bytes.extend_from_slice(&(-(sheet_h as i32)).to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&32u16.to_le_bytes());
            bytes.extend_from_slice(&0u32.to_le_bytes());
            bytes.extend_from_slice(&(w_u32 * h_u32 * 4).to_le_bytes());
            bytes.extend_from_slice(&[0u8; 16]);
            for px in sheet {
                bytes.extend_from_slice(&px.to_le_bytes());
            }
            std::fs::write(&out_path, bytes).expect("failed to write preview BMP");
        }
    }

    #[test]
    fn test_render_weather_city_pin_ui_states() {
        let tr = TextRenderer::new();
        let lyrics = SyncedLyrics::default();

        let make_state = |mode_idx: usize, is_light: bool| -> IslandState {
            let mut s = IslandState::new();
            s.shape = IslandShape::FloatingPill;
            s.mode = IslandMode::Expanded(ExpandedPage::Weather);
            s.active_page = ExpandedPage::Weather;
            s.dock_pos.snap_to(ExpandedPage::Weather.to_index() as f32);
            s.weather.is_loaded = true;
            s.weather.is_offline = false;
            s.weather.is_day = is_light;
            s.weather.temperature = 24.0;
            s.weather.apparent_temperature = 26.0;
            s.weather.temp_max = 27.0;
            s.weather.temp_min = 19.0;
            s.weather.relative_humidity = 72;
            s.weather.wind_speed = 9.4;
            s.weather.weather_code = 2;
            s.weather.city = "Harborview".to_string();
            if is_light {
                s.glass_theme = crate::ui::state::GlassTheme::FrostedLight;
                s.theme_spring.snap_to(0.0);
            } else {
                s.glass_theme = crate::ui::state::GlassTheme::DarkObsidian;
                s.theme_spring.snap_to(1.0);
            }
            match mode_idx {
                0 => {}
                1 => {
                    s.start_weather_city_input();
                    s.weather_is_manual = true;
                    s.weather_city_input.set_text("Tokyo, Japan");
                }
                2 => {
                    s.start_weather_city_input();
                    s.weather_city_input.set_text("Wakanda999");
                    s.weather_city_error =
                        Some("City not found — try 'City, Country'".to_string());
                }
                _ => {
                    s.start_weather_city_input();
                    s.weather_city_input.set_text("Seoul");
                    s.weather_city_searching = true;
                }
            }
            s
        };

        for is_light in [false, true] {
            let bg_pixel = if is_light { 0xFFF0_F5FAu32 } else { 0xFF12_1C2Eu32 };
            let mut bd = BackdropBlur::new(820, 240);
            bd.raw_buffer.fill(bg_pixel);
            bd.apply_optical_blur(2);

            for mode_idx in 0..4 {
                let state = make_state(mode_idx, is_light);
                let mut lm = LayoutManager::new();
                let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
                assert_eq!((tw, th, tr_val), (420.0, 160.0, 24.0));
                let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
                springs.x.current = tx;
                springs.y.current = ty;
                springs.width.current = tw;
                springs.height.current = th;
                springs.corner_radius.current = tr_val;
                springs.opacity.current = 1.0;

                let mut buf = PixelBuffer::new(820, 200);
                lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, Some(&bd));
                assert!(buf.data.iter().any(|&px| px != 0));

                match mode_idx {
                    0 => {
                        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::WeatherPromptCity));
                        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::RefreshWeather));
                        assert!(!lm.click_targets.iter().any(|(_, a)| *a == ClickAction::WeatherCommitCity));
                    }
                    1 | 2 => {
                        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::WeatherFocusCityInput));
                        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::WeatherCommitCity));
                        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::WeatherCancelCity));
                        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::WeatherUseAutoLocation));
                        for (r, _) in &lm.click_targets {
                            assert!(
                                r.x >= tx && r.y >= ty && r.x + r.w <= tx + tw && r.y + r.h <= ty + th,
                                "Hit target {:?} escaped weather card bounds ({}, {}, {}, {})",
                                r, tx, ty, tw, th
                            );
                        }
                    }
                    _ => {
                        assert!(!lm.click_targets.iter().any(|(_, a)| *a == ClickAction::WeatherCommitCity));
                        assert!(lm.click_targets.iter().any(|(_, a)| *a == ClickAction::WeatherCancelCity));
                    }
                }
            }
        }

        if let Some(out_path) = std::env::var_os("NDI_WEATHER_PIN_PREVIEW_BMP") {
            let sample_bg = |col: usize, u: f32, v: f32| -> u32 {
                if col == 0 {
                    let base_r = 14.0 + (32.0 - 14.0) * (0.45 * u + 0.55 * v);
                    let base_g = 22.0 + (46.0 - 22.0) * (0.45 * u + 0.55 * v);
                    let base_b = 38.0 + (74.0 - 38.0) * (0.45 * u + 0.55 * v);
                    let dx1 = (u - 0.25) * 1.6;
                    let dy1 = v - 0.35;
                    let g1 = (-(dx1 * dx1 + dy1 * dy1) * 3.8).exp();
                    let dx2 = (u - 0.78) * 1.5;
                    let dy2 = v - 0.72;
                    let g2 = (-(dx2 * dx2 + dy2 * dy2) * 3.2).exp();
                    let r = (base_r + g1 * 18.0 + g2 * 44.0).clamp(0.0, 255.0) as u32;
                    let g = (base_g + g1 * 64.0 + g2 * 30.0).clamp(0.0, 255.0) as u32;
                    let b = (base_b + g1 * 88.0 + g2 * 96.0).clamp(0.0, 255.0) as u32;
                    0xFF00_0000 | (r << 16) | (g << 8) | b
                } else {
                    let base_r = 226.0 + (248.0 - 226.0) * (0.4 * u + 0.6 * v);
                    let base_g = 238.0 + (250.0 - 238.0) * (0.4 * u + 0.6 * v);
                    let base_b = 250.0 + (252.0 - 250.0) * (0.4 * u + 0.6 * v);
                    let dx1 = (u - 0.24) * 1.5;
                    let dy1 = v - 0.30;
                    let g1 = (-(dx1 * dx1 + dy1 * dy1) * 3.5).exp();
                    let r = (base_r - g1 * 28.0).clamp(0.0, 255.0) as u32;
                    let g = (base_g - g1 * 6.0).clamp(0.0, 255.0) as u32;
                    let b = (base_b + g1 * 10.0).clamp(0.0, 255.0) as u32;
                    0xFF00_0000 | (r << 16) | (g << 8) | b
                }
            };

            let tile_lw = 460usize;
            let tile_lh = 184usize;
            let scale = 2.0f32;
            let tile_pw = (tile_lw as f32 * scale) as usize;
            let tile_ph = (tile_lh as f32 * scale) as usize;
            let gap = 12usize;
            let cols = 2usize;
            let rows = 4usize;
            let sheet_w = cols * tile_pw + (cols + 1) * gap;
            let sheet_h = rows * tile_ph + (rows + 1) * gap;
            let mut sheet = vec![0xFF1F_2937u32; sheet_w * sheet_h];

            for row in 0..rows {
                for col in 0..cols {
                    let mut bd = BackdropBlur::new_scaled(tile_pw, tile_ph, scale);
                    let bdw = bd.width;
                    let bdh = bd.height;
                    for by in 0..bdh {
                        let v = by as f32 / (bdh.saturating_sub(1).max(1) as f32);
                        for bx in 0..bdw {
                            let u = bx as f32 / (bdw.saturating_sub(1).max(1) as f32);
                            bd.raw_buffer[by * bdw + bx] = sample_bg(col, u, v);
                        }
                    }
                    bd.apply_optical_blur(6);

                    let state = make_state(row, col == 1);
                    let mut lm = LayoutManager::new();
                    let (tx, _ty, tw, th, tr_val) =
                        lm.compute_target_geometry(tile_lw as f32, &state);
                    let ty = (tile_lh as f32 - th) * 0.5;
                    let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
                    springs.x.current = tx;
                    springs.y.current = ty;
                    springs.width.current = tw;
                    springs.height.current = th;
                    springs.corner_radius.current = tr_val;
                    springs.opacity.current = 1.0;

                    let mut buf = PixelBuffer::new_scaled(tile_lw, tile_lh, scale);
                    lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, Some(&bd));

                    let ox = gap + col * (tile_pw + gap);
                    let oy = gap + row * (tile_ph + gap);
                    for py in 0..tile_ph {
                        let v = py as f32 / (tile_ph.saturating_sub(1).max(1) as f32);
                        for px in 0..tile_pw {
                            let u = px as f32 / (tile_pw.saturating_sub(1).max(1) as f32);
                            let bg = sample_bg(col, u, v);
                            let src = buf.data[py * tile_pw + px];
                            let sa = (src >> 24) & 0xFF;
                            let out = if sa == 255 {
                                src
                            } else if sa == 0 {
                                bg
                            } else {
                                let inv_a = 255 - sa;
                                let sr = (src >> 16) & 0xFF;
                                let sg = (src >> 8) & 0xFF;
                                let sb = src & 0xFF;
                                let br = (bg >> 16) & 0xFF;
                                let bg_c = (bg >> 8) & 0xFF;
                                let bb = bg & 0xFF;
                                let r = (sr + (br * inv_a) / 255).min(255);
                                let g = (sg + (bg_c * inv_a) / 255).min(255);
                                let b = (sb + (bb * inv_a) / 255).min(255);
                                0xFF00_0000 | (r << 16) | (g << 8) | b
                            };
                            sheet[(oy + py) * sheet_w + (ox + px)] = out;
                        }
                    }
                }
            }

            let w_u32 = sheet_w as u32;
            let h_u32 = sheet_h as u32;
            let file_size = 54 + w_u32 * h_u32 * 4;
            let mut bytes = Vec::with_capacity(file_size as usize);
            bytes.extend_from_slice(b"BM");
            bytes.extend_from_slice(&file_size.to_le_bytes());
            bytes.extend_from_slice(&0u32.to_le_bytes());
            bytes.extend_from_slice(&54u32.to_le_bytes());
            bytes.extend_from_slice(&40u32.to_le_bytes());
            bytes.extend_from_slice(&w_u32.to_le_bytes());
            bytes.extend_from_slice(&(-(sheet_h as i32)).to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&32u16.to_le_bytes());
            bytes.extend_from_slice(&0u32.to_le_bytes());
            bytes.extend_from_slice(&(w_u32 * h_u32 * 4).to_le_bytes());
            bytes.extend_from_slice(&[0u8; 16]);
            for px in sheet {
                bytes.extend_from_slice(&px.to_le_bytes());
            }
            std::fs::write(&out_path, bytes).expect("failed to write weather pin preview BMP");
        }
    }
}
