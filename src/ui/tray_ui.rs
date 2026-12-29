//! Separate Bottom-Right Apple Liquid Glass System Tray Island
//! Hosts Hidden Icons overflow trigger (^), Control Center indicators (Wi-Fi/Ethernet, Volume, Battery),
//! and Notification Center + Calendar (Time/Date + Bell) in an ultra-low-overhead detached pill.

use std::time::Instant;

use crate::physics::Spring;
use crate::render::{
    draw_circle, draw_floating_pill_liquid_glass_gpu_overlay,
    draw_floating_pill_liquid_glass_with_backdrop, draw_rounded_rect, draw_rounded_rect_stroke,
    draw_soft_shadow, rounded_rect_sdf, BackdropBlur, Color, PixelBuffer, TextRenderer,
};
use crate::system::NetworkConnectionKind;
use crate::window::{compute_gpu_dirty_rect_for_canvas_scaled, BackdropClipShape};

pub const TRAY_CANVAS_W: usize = 360;
pub const TRAY_CANVAS_H: usize = 84;
pub const TRAY_BOTTOM_MARGIN_PX: i32 = 8;
pub const TRAY_RIGHT_MARGIN_PX: i32 = 10;
pub const TRAY_PEEK_STRIP_H: i32 = 4;

const BAR_H: f32 = 58.0;
const BAR_RADIUS: f32 = 19.0;
const CAPSULE_H: f32 = 44.0;
const CAPSULE_R: f32 = 13.0;
const HIDE_GRACE_MS: u64 = 180;
const PEEK_STRIP_W: i32 = 280;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayZone {
    HiddenIcons,
    ControlCenter,
    NotificationCenter,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrayTelemetry {
    pub network: NetworkConnectionKind,
    pub volume_level: f32,
    pub is_muted: bool,
    pub battery_percent: u32,
    pub is_charging: bool,
    pub is_energy_saver: bool,
    pub has_battery: bool,
    pub unread_notifications: bool,
    pub use_24h: bool,
    pub has_hidden_icons: bool,
}

impl Default for TrayTelemetry {
    fn default() -> Self {
        Self {
            network: NetworkConnectionKind::Wifi,
            volume_level: 50.0,
            is_muted: false,
            battery_percent: 100,
            is_charging: false,
            is_energy_saver: false,
            has_battery: true,
            unread_notifications: false,
            use_24h: false,
            has_hidden_icons: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl ZoneRect {
    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Clone, Debug)]
pub struct TrayLayoutSnapshot {
    pub bar_x: f32,
    pub bar_y: f32,
    pub bar_w: f32,
    pub bar_h: f32,
    pub hidden_rect: ZoneRect,
    pub control_rect: ZoneRect,
    pub notif_rect: ZoneRect,
    pub sep1_x: f32,
    pub sep2_x: f32,
    pub clock_right_x: f32,
    pub bell_cx: f32,
    pub time_text: String,
    pub date_text: String,
    pub battery_text: String,
}

pub struct TrayRenderOutput {
    pub main_clip: Option<(BackdropClipShape, f32)>,
    pub target_clip: Option<(BackdropClipShape, f32)>,
    pub hit_rgn: Option<(i32, i32, i32, i32)>,
    pub dirty_rect: Option<(u32, u32, u32, u32)>,
    pub is_animating_geom: bool,
}

pub fn format_tray_clock(
    hour: u16,
    minute: u16,
    month: u16,
    day: u16,
    year: u16,
    use_24h: bool,
) -> (String, String) {
    let time_str = if use_24h {
        format!("{:02}:{:02}", hour % 24, minute % 60)
    } else {
        let h24 = hour % 24;
        let suffix = if h24 >= 12 { "PM" } else { "AM" };
        let h12 = match h24 % 12 {
            0 => 12,
            h => h,
        };
        format!("{}:{:02} {}", h12, minute % 60, suffix)
    };
    let date_str = format!("{}/{}/{}", month, day, year);
    (time_str, date_str)
}

pub fn current_local_clock_strings(use_24h: bool) -> (String, String) {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format_tray_clock(st.wHour, st.wMinute, st.wMonth, st.wDay, st.wYear, use_24h)
}

#[allow(dead_code)]
pub fn compute_tray_layout(
    text_renderer: &TextRenderer,
    telemetry: &TrayTelemetry,
    time_text: String,
    date_text: String,
    bar_y: f32,
) -> TrayLayoutSnapshot {
    compute_tray_layout_for_width(
        text_renderer,
        telemetry,
        time_text,
        date_text,
        bar_y,
        TRAY_CANVAS_W as f32,
    )
}

pub fn compute_tray_layout_for_width(
    text_renderer: &TextRenderer,
    telemetry: &TrayTelemetry,
    time_text: String,
    date_text: String,
    bar_y: f32,
    logical_canvas_w: f32,
) -> TrayLayoutSnapshot {
    let battery_text = format!("{}%", telemetry.battery_percent.min(100));
    let (bat_w, _) = if telemetry.has_battery {
        text_renderer.measure_text(&battery_text, 11.5, false)
    } else {
        (0.0, 0.0)
    };
    let (time_w, _) = text_renderer.measure_text(&time_text, 12.0, true);
    let (date_w, _) = text_renderer.measure_text(&date_text, 10.5, false);

    let outer_pad_x = 7.0;
    let z1_w = 30.0;
    let div_slot_w = 7.0;

    let z2_w = if telemetry.has_battery {
        9.0 + 16.0 + 8.0 + 16.0 + 8.0 + 22.0 + 5.0 + bat_w.ceil().max(26.0) + 9.0
    } else {
        9.0 + 16.0 + 8.0 + 16.0 + 9.0
    };

    let clock_col_w = time_w.max(date_w).ceil().max(52.0);
    let z3_w = 9.0 + clock_col_w + 8.0 + 16.0 + 8.0;

    let raw_bar_w = outer_pad_x * 2.0 + z1_w + div_slot_w + z2_w + div_slot_w + z3_w;
    let bar_w = raw_bar_w.min(logical_canvas_w - 12.0);
    let bar_x = (logical_canvas_w - TRAY_RIGHT_MARGIN_PX as f32 - bar_w).max(6.0);

    let cap_y = bar_y + (BAR_H - CAPSULE_H) * 0.5;
    let z1_x = bar_x + outer_pad_x;
    let div1_slot_x = z1_x + z1_w;
    let sep1_x = div1_slot_x + (div_slot_w - 1.5) * 0.5;

    let z2_x = div1_slot_x + div_slot_w;
    let div2_slot_x = z2_x + z2_w;
    let sep2_x = div2_slot_x + (div_slot_w - 1.5) * 0.5;

    let z3_x = div2_slot_x + div_slot_w;
    let z3_effective_w = (bar_x + bar_w - outer_pad_x - z3_x).max(40.0);
    let clock_right_x = z3_x + z3_effective_w - 8.0 - 16.0 - 8.0;
    let bell_cx = z3_x + z3_effective_w - 8.0 - 8.0;

    TrayLayoutSnapshot {
        bar_x,
        bar_y,
        bar_w,
        bar_h: BAR_H,
        hidden_rect: ZoneRect {
            x: z1_x,
            y: cap_y,
            w: z1_w,
            h: CAPSULE_H,
        },
        control_rect: ZoneRect {
            x: z2_x,
            y: cap_y,
            w: z2_w,
            h: CAPSULE_H,
        },
        notif_rect: ZoneRect {
            x: z3_x,
            y: cap_y,
            w: z3_effective_w,
            h: CAPSULE_H,
        },
        sep1_x,
        sep2_x,
        clock_right_x,
        bell_cx,
        time_text,
        date_text,
        battery_text,
    }
}

pub struct TrayUiState {
    pub hovered_zone: Option<TrayZone>,
    pub pressed_zone: Option<TrayZone>,
    pub pointer_inside: bool,
    pub auto_hidden: bool,
    pub peek_active: bool,
    pub hide_grace_deadline: Option<Instant>,
    pub reveal_spring: Spring,
    pub last_bg_luminance: f32,
    pub backdrop_blur: BackdropBlur,
    pub last_step_moved: bool,
    pub was_hidden_last_frame: bool,
    prev_clear_rect: Option<(u32, u32, u32, u32)>,
    last_luminance_sample: Option<Instant>,
    last_layout: Option<TrayLayoutSnapshot>,
    logical_w: f32,
}

impl TrayUiState {
    #[allow(dead_code)]
    pub fn new(has_gpu_backdrop: bool) -> Self {
        Self::new_scaled(has_gpu_backdrop, TRAY_CANVAS_W, TRAY_CANVAS_H, 1.0)
    }

    pub fn new_scaled(
        has_gpu_backdrop: bool,
        phys_w: usize,
        phys_h: usize,
        dpi_scale: f32,
    ) -> Self {
        let backdrop_blur = if has_gpu_backdrop {
            BackdropBlur::new_luminance_probe_scaled(phys_w, phys_h, dpi_scale)
        } else {
            BackdropBlur::new_scaled(phys_w, phys_h, dpi_scale)
        };
        let s = dpi_scale.clamp(0.75, 3.0);
        Self {
            hovered_zone: None,
            pressed_zone: None,
            pointer_inside: false,
            auto_hidden: false,
            peek_active: false,
            hide_grace_deadline: None,
            reveal_spring: Spring::new(1.0, 260.0, 25.0, 1.0),
            last_bg_luminance: 72.0,
            backdrop_blur,
            last_step_moved: false,
            was_hidden_last_frame: false,
            prev_clear_rect: None,
            last_luminance_sample: None,
            last_layout: None,
            logical_w: phys_w as f32 / s,
        }
    }

    pub fn resize_backdrop(&mut self, phys_w: usize, phys_h: usize, dpi_scale: f32) {
        let s = dpi_scale.clamp(0.75, 3.0);
        self.logical_w = phys_w as f32 / s;
        self.backdrop_blur.resize_scaled(phys_w, phys_h, s);
        self.prev_clear_rect = None;
        self.last_luminance_sample = None;
    }

    pub fn set_gpu_backdrop_mode(
        &mut self,
        has_gpu_backdrop: bool,
        phys_w: usize,
        phys_h: usize,
        dpi_scale: f32,
    ) {
        let s = dpi_scale.clamp(0.75, 3.0);
        self.logical_w = phys_w as f32 / s;
        self.backdrop_blur
            .set_probe_only(has_gpu_backdrop, phys_w, phys_h, s);
        self.last_luminance_sample = None;
        self.prev_clear_rect = None;
    }

    pub fn invalidate_luminance_cache(&mut self) {
        self.last_luminance_sample = None;
    }

    /// Returns screen-space `(chevron_center_x, bar_top_y)` anchored directly to the `^` hidden icons button.
    pub fn hidden_chevron_anchor_screen(
        &self,
        win_x: i32,
        win_y: i32,
        dpi_scale: f32,
    ) -> (i32, i32) {
        let s = dpi_scale.clamp(0.75, 3.0);
        let (cx_logical, top_y_logical) = if let Some(ref layout) = self.last_layout {
            (
                layout.hidden_rect.x + layout.hidden_rect.w * 0.5,
                layout.bar_y,
            )
        } else {
            (
                (self.logical_w - TRAY_RIGHT_MARGIN_PX as f32 - 240.0).max(24.0),
                self.current_bar_y(),
            )
        };
        (
            win_x + (cx_logical * s).round() as i32,
            win_y + (top_y_logical * s).round() as i32,
        )
    }

    /// Computes screen-space sampling rect for off-thread background luminance probing.
    pub fn luminance_sample_screen_rect(
        &self,
        win_x: i32,
        win_y: i32,
        dpi_scale: f32,
        show_in_screenshots: bool,
    ) -> Option<(i32, i32, i32, i32)> {
        if self.was_hidden_last_frame || self.reveal_spring.current <= 0.05 {
            return None;
        }
        let lay = self.last_layout.as_ref()?;
        let s = dpi_scale.clamp(0.75, 3.0);
        let sx = win_x + ((lay.bar_x + 8.0) * s).round() as i32;
        let sw = ((lay.bar_w - 16.0).max(8.0) * s).round() as i32;
        if show_in_screenshots {
            let strip_off = (24.0 * s).round() as i32;
            let sy = win_y - strip_off + (4.0 * s).round() as i32;
            let sh = (16.0 * s).round().max(4.0) as i32;
            Some((sx, sy, sw, sh))
        } else {
            let bar_y_clamped = lay.bar_y.min(TRAY_CANVAS_H as f32 - 2.0);
            let sy = win_y + ((bar_y_clamped + 4.0) * s).round() as i32;
            let sh = ((lay.bar_h - 8.0).max(8.0) * s).round() as i32;
            Some((sx, sy, sw, sh))
        }
    }

    /// Updates cached background luminance from an async sample; returns true when text polarity flipped.
    pub fn apply_async_luminance(&mut self, lum: f32) -> bool {
        let prev_dark_fg = self.last_bg_luminance > 135.0;
        let next_dark_fg = lum > 135.0;
        self.last_bg_luminance = lum;
        self.last_luminance_sample = Some(Instant::now());
        prev_dark_fg != next_dark_fg
    }

    pub fn set_auto_hidden(&mut self, hidden: bool) {
        if self.auto_hidden != hidden {
            self.auto_hidden = hidden;
            if !hidden {
                self.hide_grace_deadline = None;
            }
            self.update_reveal_target();
        }
    }

    pub fn check_hide_grace(&mut self, now: Instant) -> bool {
        if let Some(dl) = self.hide_grace_deadline {
            if now >= dl {
                self.hide_grace_deadline = None;
                self.update_reveal_target();
                return true;
            }
        }
        false
    }

    #[inline]
    pub fn current_bar_y(&self) -> f32 {
        let base_y = TRAY_CANVAS_H as f32 - BAR_H - TRAY_BOTTOM_MARGIN_PX as f32;
        let hidden_shift = (1.0 - self.reveal_spring.current.clamp(0.0, 1.0))
            * (BAR_H + TRAY_BOTTOM_MARGIN_PX as f32 + 12.0);
        base_y + hidden_shift
    }

    fn update_reveal_target(&mut self) {
        let should_show = !self.auto_hidden
            || self.peek_active
            || self.pointer_inside
            || self.hide_grace_deadline.is_some();
        self.reveal_spring
            .set_target(if should_show { 1.0 } else { 0.0 });
    }

    pub fn hit_test_zone(&self, local_x: f32, local_y: f32) -> Option<TrayZone> {
        if self.reveal_spring.current <= 0.25 {
            return None;
        }
        let lay = self.last_layout.as_ref()?;
        if local_y < lay.bar_y - 4.0 || local_y > TRAY_CANVAS_H as f32 {
            return None;
        }
        if lay.hidden_rect.contains(local_x, local_y) {
            Some(TrayZone::HiddenIcons)
        } else if lay.control_rect.contains(local_x, local_y) {
            Some(TrayZone::ControlCenter)
        } else if lay.notif_rect.contains(local_x, local_y) {
            Some(TrayZone::NotificationCenter)
        } else {
            None
        }
    }

    pub fn set_pressed(&mut self, zone: Option<TrayZone>) -> bool {
        if self.pressed_zone != zone {
            self.pressed_zone = zone;
            true
        } else {
            false
        }
    }

    /// Updates cursor hover state; returns `false` on intra-zone movement so CPU/GPU stay at 0%.
    pub fn is_screen_point_in_hover_zone(
        &self,
        screen_x: i32,
        screen_y: i32,
        win_x: i32,
        win_y: i32,
        dpi_scale: f32,
    ) -> bool {
        let s = dpi_scale.clamp(0.75, 3.0);
        let lx = (screen_x - win_x) as f32 / s;
        let ly = (screen_y - win_y) as f32 / s;
        if self.auto_hidden && self.reveal_spring.current <= 0.25 {
            return lx >= (self.logical_w - PEEK_STRIP_W as f32 - 8.0)
                && lx <= self.logical_w + 4.0
                && ly >= TRAY_CANVAS_H as f32 - 14.0
                && ly <= TRAY_CANVAS_H as f32 + 4.0;
        }
        if let Some(ref lay) = self.last_layout {
            return lx >= lay.bar_x - 12.0
                && lx <= self.logical_w + 4.0
                && ly >= (lay.bar_y - 8.0).max(0.0)
                && ly <= TRAY_CANVAS_H as f32 + 4.0;
        }
        false
    }

    pub fn update_pointer_move(&mut self, local_x: f32, local_y: f32, smart_autohide: bool) -> bool {
        let reveal = self.reveal_spring.current;
        let cw = self.logical_w.max(120.0);
        if self.auto_hidden && reveal <= 0.25 {
            let in_peek = local_x >= (cw - PEEK_STRIP_W as f32)
                && local_x <= cw
                && local_y >= (TRAY_CANVAS_H as f32 - 12.0);
            if in_peek {
                let changed = !self.pointer_inside
                    || !self.peek_active
                    || self.hide_grace_deadline.is_some();
                self.pointer_inside = true;
                self.peek_active = true;
                self.hide_grace_deadline = None;
                self.update_reveal_target();
                return changed;
            }
        }

        if let Some(ref lay) = self.last_layout {
            let in_bar = local_x >= lay.bar_x - 8.0
                && local_x <= cw
                && local_y >= (lay.bar_y - 6.0).max(0.0)
                && local_y <= TRAY_CANVAS_H as f32;
            if in_bar && (reveal > 0.15 || self.peek_active) {
                let new_zone = if lay.hidden_rect.contains(local_x, local_y) {
                    Some(TrayZone::HiddenIcons)
                } else if lay.control_rect.contains(local_x, local_y) {
                    Some(TrayZone::ControlCenter)
                } else if lay.notif_rect.contains(local_x, local_y) {
                    Some(TrayZone::NotificationCenter)
                } else {
                    None
                };
                let changed = !self.pointer_inside
                    || !self.peek_active
                    || self.hovered_zone != new_zone
                    || self.hide_grace_deadline.is_some();
                self.pointer_inside = true;
                self.peek_active = true;
                self.hide_grace_deadline = None;
                self.hovered_zone = new_zone;
                self.update_reveal_target();
                return changed;
            }
        }

        if self.auto_hidden && self.peek_active && local_y >= (TRAY_CANVAS_H as f32 - 16.0) {
            let changed = !self.pointer_inside || self.hide_grace_deadline.is_some();
            self.pointer_inside = true;
            self.hide_grace_deadline = None;
            self.update_reveal_target();
            return changed;
        }

        self.clear_hover(smart_autohide)
    }

    pub fn clear_hover(&mut self, smart_autohide: bool) -> bool {
        let was_active =
            self.pointer_inside || self.hovered_zone.is_some() || self.pressed_zone.is_some();
        self.pointer_inside = false;
        self.peek_active = false;
        self.hovered_zone = None;
        self.pressed_zone = None;
        if smart_autohide && self.auto_hidden {
            if self.hide_grace_deadline.is_none() {
                self.hide_grace_deadline =
                    Some(Instant::now() + std::time::Duration::from_millis(HIDE_GRACE_MS));
            }
        } else {
            self.hide_grace_deadline = None;
            self.update_reveal_target();
        }
        was_active
    }

    pub fn step_physics(&mut self, dt: f32) -> bool {
        let clamped_dt = dt.min(0.05);
        let prev = self.reveal_spring.current;
        let mut active = self.reveal_spring.update(clamped_dt);
        if self.reveal_spring.target <= 0.01 && self.reveal_spring.current <= 0.025 {
            self.reveal_spring.snap_to(0.0);
            // Keep active = true for the snap frame so render_frame() clears the surface,
            // sets main_clip = None, and shrinks SetWindowRgn to the 4px peek strip.
            active = prev > 0.0;
        }
        self.last_step_moved = active;
        active
    }

    pub fn is_kinetic(&self) -> bool {
        self.last_step_moved || !self.reveal_spring.is_settled()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_frame(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        telemetry: &TrayTelemetry,
        time_text: String,
        date_text: String,
        win_x: i32,
        win_y: i32,
        has_gpu_backdrop: bool,
        show_in_screenshots: bool,
        theme_progress: f32,
        is_kinetic: bool,
    ) -> TrayRenderOutput {
        if let Some(prev) = self.prev_clear_rect {
            buf.clear_rect(prev);
        } else {
            buf.clear();
        }

        let s = buf.scale;
        let log_w = buf.logical_width();
        self.logical_w = log_w;
        let phys_w_i = buf.width as i32;
        let phys_h_i = buf.height as i32;
        let peek_w_phys = (PEEK_STRIP_W as f32 * s).round() as i32;
        let peek_h_phys = (TRAY_PEEK_STRIP_H as f32 * s).round().max(3.0) as i32;

        let reveal = self.reveal_spring.current.clamp(0.0, 1.0);
        if reveal <= 0.015 {
            self.last_layout = None;
            self.was_hidden_last_frame = true;
            let peek_rgn = if self.auto_hidden {
                Some((
                    (phys_w_i - peek_w_phys).max(0),
                    (phys_h_i - peek_h_phys).max(0),
                    phys_w_i,
                    phys_h_i,
                ))
            } else {
                None
            };
            let dirty = self
                .prev_clear_rect
                .take()
                .or(Some((0, 0, buf.width as u32, buf.height as u32)));
            return TrayRenderOutput {
                main_clip: None,
                target_clip: None,
                hit_rgn: peek_rgn,
                dirty_rect: dirty,
                is_animating_geom: false,
            };
        }
        self.was_hidden_last_frame = false;

        let bar_y = self.current_bar_y();
        let layout = compute_tray_layout_for_width(
            text_renderer,
            telemetry,
            time_text,
            date_text,
            bar_y,
            log_w,
        );
        let bar_x = layout.bar_x;
        let bar_w = layout.bar_w;
        let bar_h = layout.bar_h;
        self.last_layout = Some(layout.clone());

        let should_sample = if !has_gpu_backdrop {
            true
        } else if is_kinetic {
            false
        } else {
            self.last_luminance_sample
                .map(|t| t.elapsed().as_millis() >= 200)
                .unwrap_or(true)
        };
        if should_sample {
            if has_gpu_backdrop {
                if show_in_screenshots {
                    // Sample strip immediately above the Tray canvas so WDA_NONE never reads its own glass
                    let strip_off = (24.0 * s).round() as i32;
                    self.backdrop_blur.capture_luminance_only(win_x, win_y - strip_off);
                    self.last_bg_luminance = self
                        .backdrop_blur
                        .get_region_luminance(bar_x, 0.0, bar_w, 24.0);
                } else {
                    self.backdrop_blur.capture_luminance_only(win_x, win_y);
                    self.last_bg_luminance = self.backdrop_blur.get_region_luminance(
                        bar_x,
                        bar_y.min(TRAY_CANVAS_H as f32 - 2.0),
                        bar_w,
                        bar_h,
                    );
                }
            } else {
                self.backdrop_blur.capture(win_x, win_y);
                self.backdrop_blur.apply_optical_blur((9.0 * s).round().max(1.0) as usize);
                self.last_bg_luminance = self.backdrop_blur.get_region_luminance(
                    bar_x,
                    bar_y.min(TRAY_CANVAS_H as f32 - 2.0),
                    bar_w,
                    bar_h,
                );
            }
            self.last_luminance_sample = Some(Instant::now());
        }

        let dark_fg = self.last_bg_luminance > 135.0;

        if !has_gpu_backdrop {
            draw_soft_shadow(
                buf,
                bar_x,
                bar_y,
                bar_w,
                bar_h,
                BAR_RADIUS,
                14.0,
                0.30 * reveal,
            );
            draw_floating_pill_liquid_glass_with_backdrop(
                buf,
                bar_x,
                bar_y,
                bar_w,
                bar_h,
                BAR_RADIUS,
                reveal,
                theme_progress,
                &self.backdrop_blur,
            );
        } else {
            draw_floating_pill_liquid_glass_gpu_overlay(
                buf,
                bar_x,
                bar_y,
                bar_w,
                bar_h,
                BAR_RADIUS,
                reveal,
                theme_progress,
            );
        }

        let (fg_primary, fg_secondary, sep_col, hover_bg, press_bg) = if dark_fg {
            (
                Color::rgba(18, 22, 30, 0.94 * reveal),
                Color::rgba(30, 41, 59, 0.78 * reveal),
                Color::rgba(24, 28, 36, 0.20 * reveal),
                Color::rgba(15, 23, 42, 0.09 * reveal),
                Color::rgba(15, 23, 42, 0.16 * reveal),
            )
        } else {
            (
                Color::rgba(255, 255, 255, 0.96 * reveal),
                Color::rgba(226, 232, 240, 0.78 * reveal),
                Color::rgba(255, 255, 255, 0.22 * reveal),
                Color::rgba(255, 255, 255, 0.14 * reveal),
                Color::rgba(255, 255, 255, 0.22 * reveal),
            )
        };

        for (zone, zrect) in [
            (TrayZone::HiddenIcons, layout.hidden_rect),
            (TrayZone::ControlCenter, layout.control_rect),
            (TrayZone::NotificationCenter, layout.notif_rect),
        ] {
            if self.pressed_zone == Some(zone) {
                draw_rounded_rect(buf, zrect.x, zrect.y, zrect.w, zrect.h, CAPSULE_R, press_bg);
            } else if self.hovered_zone == Some(zone) {
                draw_rounded_rect(buf, zrect.x, zrect.y, zrect.w, zrect.h, CAPSULE_R, hover_bg);
            }
        }

        let sep_h = 24.0;
        let sep_y = bar_y + (bar_h - sep_h) * 0.5;
        draw_rounded_rect(buf, layout.sep1_x, sep_y, 1.5, sep_h, 0.75, sep_col);
        draw_rounded_rect(buf, layout.sep2_x, sep_y, 1.5, sep_h, 0.75, sep_col);

        let cy = bar_y + bar_h * 0.5;

        // Zone 1: Hidden Icons chevron (^) or Virtual Keyboard icon when overflow is absent
        let chev_dy = if self.pressed_zone == Some(TrayZone::HiddenIcons) {
            0.8
        } else if self.hovered_zone == Some(TrayZone::HiddenIcons) {
            -1.0
        } else {
            0.0
        };
        let chev_cx = layout.hidden_rect.x + layout.hidden_rect.w * 0.5;
        if telemetry.has_hidden_icons {
            draw_chevron_up(buf, chev_cx, cy + chev_dy, fg_primary);
        } else {
            draw_virtual_keyboard_icon(buf, chev_cx, cy + chev_dy, fg_primary);
        }

        // Zone 2: Control Center (Network + Speaker + Battery %)
        let mut cx_cursor = layout.control_rect.x + 9.0;
        match telemetry.network {
            NetworkConnectionKind::Ethernet => {
                draw_ethernet_icon(buf, cx_cursor + 8.0, cy, fg_primary);
            }
            NetworkConnectionKind::Wifi => {
                draw_wifi_icon(buf, cx_cursor + 8.0, cy, false, reveal, fg_primary);
            }
            NetworkConnectionKind::Offline => {
                draw_wifi_icon(buf, cx_cursor + 8.0, cy, true, reveal, fg_primary);
            }
        }
        cx_cursor += 16.0 + 8.0;

        draw_tray_speaker_icon(
            buf,
            cx_cursor,
            cy - 8.0,
            telemetry.volume_level,
            telemetry.is_muted,
            reveal,
            fg_primary,
        );
        cx_cursor += 16.0 + 8.0;

        if telemetry.has_battery {
            draw_tray_battery_icon(
                buf,
                cx_cursor,
                cy - 6.0,
                telemetry.battery_percent,
                telemetry.is_charging,
                telemetry.is_energy_saver,
                dark_fg,
                reveal,
            );
            cx_cursor += 22.0 + 5.0;
            text_renderer.draw_text(
                buf,
                &layout.battery_text,
                cx_cursor,
                cy + 4.0,
                11.5,
                fg_primary,
                false,
            );
        }

        // Zone 3: Notification Center + Calendar (Stacked Time/Date + Bell)
        let (tw, _) = text_renderer.measure_text(&layout.time_text, 12.0, true);
        let (dw, _) = text_renderer.measure_text(&layout.date_text, 10.5, false);
        text_renderer.draw_text(
            buf,
            &layout.time_text,
            layout.clock_right_x - tw,
            bar_y + 25.0,
            12.0,
            fg_primary,
            true,
        );
        text_renderer.draw_text(
            buf,
            &layout.date_text,
            layout.clock_right_x - dw,
            bar_y + 40.5,
            10.5,
            fg_secondary,
            false,
        );
        draw_tray_bell_icon(
            buf,
            layout.bell_cx,
            cy,
            telemetry.unread_notifications,
            fg_primary,
            dark_fg,
            reveal,
        );

        let main_clip = Some((
            BackdropClipShape::FloatingPill {
                x: (bar_x * s).round(),
                y: (bar_y * s).round(),
                w: (bar_w * s).round(),
                h: (bar_h * s).round(),
                r: BAR_RADIUS * s,
            },
            reveal,
        ));
        let mut cur_dirty = compute_gpu_dirty_rect_for_canvas_scaled(
            main_clip,
            None,
            buf.width,
            buf.height,
            s,
        );
        if let Some(ref mut d) = cur_dirty {
            d.3 = buf.height as u32;
        }
        let upload_dirty = match (self.prev_clear_rect, cur_dirty) {
            (Some(a), Some(b)) => Some(crate::window::gpu_backdrop::union_dirty_rect(a, b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        self.prev_clear_rect = cur_dirty;

        let is_hiding = self.reveal_spring.target <= 0.01 && !self.pointer_inside;
        let hit_rgn = if is_hiding {
            if self.auto_hidden {
                Some((
                    (phys_w_i - peek_w_phys).max(0),
                    (phys_h_i - peek_h_phys).max(0),
                    phys_w_i,
                    phys_h_i,
                ))
            } else {
                None
            }
        } else {
            let max_top = phys_h_i - peek_h_phys;
            let rgn_top = ((bar_y - 4.0) * s).floor().clamp(0.0, max_top as f32) as i32;
            let mut rgn_left = ((bar_x - 8.0) * s).floor().clamp(0.0, phys_w_i as f32) as i32;
            if self.auto_hidden && reveal < 0.35 {
                rgn_left = rgn_left.min((phys_w_i - peek_w_phys).max(0));
            }
            Some((rgn_left, rgn_top, phys_w_i, phys_h_i))
        };

        TrayRenderOutput {
            main_clip,
            target_clip: main_clip,
            hit_rgn,
            dirty_rect: upload_dirty,
            is_animating_geom: is_kinetic,
        }
    }
}

/// Analytical anti-aliased line segment SDF with smooth 1px feather.
fn draw_aa_segment(
    buf: &mut PixelBuffer,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    half_w: f32,
    color: Color,
) {
    if color.a <= 0.001 {
        return;
    }
    let s = buf.scale;
    let x0 = x0 * s;
    let y0 = y0 * s;
    let x1 = x1 * s;
    let y1 = y1 * s;
    let half_w = half_w * s;
    let pad = half_w + 1.5;
    let min_x = x0.min(x1).sub_clamped(pad, 0.0) as usize;
    let max_x = (x0.max(x1) + pad).ceil().min(buf.width as f32) as usize;
    let min_y = y0.min(y1).sub_clamped(pad, 0.0) as usize;
    let max_y = (y0.max(y1) + pad).ceil().min(buf.height as f32) as usize;

    let vx = x1 - x0;
    let vy = y1 - y0;
    let v_len_sq = (vx * vx + vy * vy).max(1e-6);

    for py in min_y..max_y {
        let pyf = py as f32 + 0.5;
        for px in min_x..max_x {
            let pxf = px as f32 + 0.5;
            let wx = pxf - x0;
            let wy = pyf - y0;
            let t = ((wx * vx + wy * vy) / v_len_sq).clamp(0.0, 1.0);
            let dx = wx - vx * t;
            let dy = wy - vy * t;
            let dist = dx.hypot(dy) - half_w;
            if dist < 0.75 {
                let cov = (0.75 - dist).clamp(0.0, 1.0);
                buf.blend_pixel(px, py, color.r, color.g, color.b, color.a * cov);
            }
        }
    }
}

trait FloorClamped {
    fn sub_clamped(self, sub: f32, min_val: f32) -> f32;
}

impl FloorClamped for f32 {
    #[inline]
    fn sub_clamped(self, sub: f32, min_val: f32) -> f32 {
        (self - sub).floor().max(min_val)
    }
}

fn draw_chevron_up(buf: &mut PixelBuffer, cx: f32, cy: f32, color: Color) {
    draw_aa_segment(buf, cx - 4.5, cy + 2.2, cx, cy - 2.3, 0.85, color);
    draw_aa_segment(buf, cx, cy - 2.3, cx + 4.5, cy + 2.2, 0.85, color);
}

fn draw_virtual_keyboard_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, color: Color) {
    draw_rounded_rect_stroke(buf, cx - 7.5, cy - 5.0, 15.0, 10.0, 2.0, 1.25, color);
    let key_xs = [-5.1f32, -2.27, 0.57, 3.4];
    for &kx in &key_xs {
        draw_rounded_rect(buf, cx + kx, cy - 2.95, 1.7, 1.5, 0.4, color);
        draw_rounded_rect(buf, cx + kx, cy - 0.7, 1.7, 1.5, 0.4, color);
    }
    draw_rounded_rect(buf, cx - 3.2, cy + 1.65, 6.4, 1.4, 0.45, color);
}

fn draw_wifi_icon(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    offline: bool,
    reveal: f32,
    color: Color,
) {
    let wave_col = if offline {
        Color::rgba(color.r, color.g, color.b, color.a * 0.40)
    } else {
        color
    };
    let origin_y = cy + 5.2;
    draw_circle(buf, cx, origin_y, 1.35, wave_col);

    // 3 concentric upward polar SDF arcs: angle within [-48 deg, +48 deg] from vertical
    let s = buf.scale;
    let cx_s = cx * s;
    let origin_y_s = origin_y * s;
    let min_x = (cx_s - 10.5 * s).floor().max(0.0) as usize;
    let max_x = (cx_s + 10.5 * s).ceil().min(buf.width as f32) as usize;
    let min_y = (origin_y_s - 11.5 * s).floor().max(0.0) as usize;
    let max_y = (origin_y_s - 1.5 * s).ceil().min(buf.height as f32) as usize;

    let tan_max = 48.0f32.to_radians().tan();
    let radii = [3.9f32 * s, 6.9 * s, 9.9 * s];
    let half_w = 0.78f32 * s;

    for py in min_y..max_y {
        let dy = origin_y_s - (py as f32 + 0.5);
        if dy <= 0.5 * s {
            continue;
        }
        for px in min_x..max_x {
            let dx = (px as f32 + 0.5) - cx_s;
            if dx.abs() > dy * tan_max + s {
                continue;
            }
            let r = dx.hypot(dy);
            let mut min_d = 99.0f32;
            for &arc_r in &radii {
                min_d = min_d.min((r - arc_r).abs());
            }
            let d = min_d - half_w;
            if d < 0.75 {
                let mut cov = (0.75 - d).clamp(0.0, 1.0);
                // Feather angular tips cleanly
                let ratio = dx.abs() / dy;
                if ratio > tan_max - 0.14 {
                    cov *= ((tan_max + 0.08 - ratio) / 0.22).clamp(0.0, 1.0);
                }
                if cov > 0.01 {
                    buf.blend_pixel(px, py, wave_col.r, wave_col.g, wave_col.b, wave_col.a * cov);
                }
            }
        }
    }

    if offline {
        draw_aa_segment(
            buf,
            cx - 5.2,
            cy + 4.8,
            cx + 5.2,
            cy - 5.2,
            0.85,
            Color::rgba(239, 68, 68, 0.94 * reveal),
        );
    }
}

fn draw_ethernet_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, color: Color) {
    draw_rounded_rect_stroke(buf, cx - 5.5, cy - 5.0, 11.0, 7.6, 1.8, 1.3, color);
    draw_circle(buf, cx, cy - 1.2, 1.0, color);
    draw_aa_segment(buf, cx, cy + 2.6, cx, cy + 5.0, 0.75, color);
    draw_aa_segment(buf, cx - 3.8, cy + 5.0, cx + 3.8, cy + 5.0, 0.75, color);
}

#[inline]
pub(crate) fn tray_speaker_icon_level(volume_level: f32, muted: bool) -> u8 {
    if muted || volume_level <= 0.5 {
        0
    } else if volume_level < 50.0 {
        1
    } else {
        2
    }
}

fn draw_tray_speaker_icon(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    volume_level: f32,
    muted: bool,
    reveal: f32,
    color: Color,
) {
    let size = 16.0;
    let box_w = 3.2;
    let box_h = 5.4;
    let box_y = y + (size - box_h) * 0.5;
    draw_rounded_rect(buf, x + 0.8, box_y, box_w, box_h, 1.1, color);

    // Speaker flared cone polygon
    let s = buf.scale;
    let cone_x0 = (x + 3.4) * s;
    let cone_w = 4.6 * s;
    let y_s = y * s;
    let size_s = size * s;
    let box_y_s = box_y * s;
    let box_h_s = box_h * s;
    let cone_min_x = cone_x0.floor().max(0.0) as usize;
    let cone_max_x = (cone_x0 + cone_w + 1.0).ceil().min(buf.width as f32) as usize;
    let cone_min_y = (y_s + 1.5 * s).floor().max(0.0) as usize;
    let cone_max_y = (y_s + size_s - 1.5 * s).ceil().min(buf.height as f32) as usize;
    let tip_top = y_s + 2.6 * s;
    let tip_bot = y_s + size_s - 2.6 * s;

    for py in cone_min_y..cone_max_y {
        let pyf = py as f32 + 0.5;
        for px in cone_min_x..cone_max_x {
            let pxf = px as f32 + 0.5;
            let t = ((pxf - cone_x0) / cone_w).clamp(0.0, 1.0);
            if pxf >= cone_x0 - 0.5 && pxf <= cone_x0 + cone_w + 0.5 {
                let top_y = box_y_s + (tip_top - box_y_s) * t;
                let bot_y = (box_y_s + box_h_s) + (tip_bot - (box_y_s + box_h_s)) * t;
                let v_dist = (top_y - pyf).max(pyf - bot_y);
                let h_dist = (cone_x0 - pxf).max(pxf - (cone_x0 + cone_w));
                let dist = v_dist.max(h_dist);
                if dist < 0.7 {
                    let cov = (0.7 - dist).clamp(0.0, 1.0);
                    buf.blend_pixel(px, py, color.r, color.g, color.b, color.a * cov);
                }
            }
        }
    }

    let icon_level = tray_speaker_icon_level(volume_level, muted);
    if icon_level == 0 {
        let rx = x + 12.2;
        let ry = y + 8.0;
        let red = Color::rgba(239, 68, 68, 0.94 * reveal);
        draw_aa_segment(buf, rx - 2.1, ry - 2.1, rx + 2.1, ry + 2.1, 0.78, red);
        draw_aa_segment(buf, rx - 2.1, ry + 2.1, rx + 2.1, ry - 2.1, 0.78, red);
    } else {
        let origin_x = (x + 6.4) * s;
        let origin_y = (y + 8.0) * s;
        let show_second = icon_level >= 2;
        let min_x = (origin_x + 2.0 * s).floor().max(0.0) as usize;
        let max_x = (origin_x + 9.5 * s).ceil().min(buf.width as f32) as usize;
        let min_y = (origin_y - 7.0 * s).floor().max(0.0) as usize;
        let max_y = (origin_y + 7.0 * s).ceil().min(buf.height as f32) as usize;
        let tan_max = 42.0f32.to_radians().tan();
        let half_w = 0.74f32 * s;

        for py in min_y..max_y {
            let dy = ((py as f32 + 0.5) - origin_y).abs();
            for px in min_x..max_x {
                let dx = (px as f32 + 0.5) - origin_x;
                if dx <= 0.8 * s || dy > dx * tan_max + s {
                    continue;
                }
                let r = dx.hypot(dy);
                let mut min_d = (r - 4.1 * s).abs();
                if show_second {
                    min_d = min_d.min((r - 6.9 * s).abs());
                }
                let d = min_d - half_w;
                if d < 0.75 {
                    let mut cov = (0.75 - d).clamp(0.0, 1.0);
                    let ratio = dy / dx;
                    if ratio > tan_max - 0.14 {
                        cov *= ((tan_max + 0.08 - ratio) / 0.22).clamp(0.0, 1.0);
                    }
                    if cov > 0.01 {
                        buf.blend_pixel(px, py, color.r, color.g, color.b, color.a * cov);
                    }
                }
            }
        }
    }
}

/// Windows 11-style dynamic System Tray battery fill colors with adaptive background contrast.
#[inline]
pub(crate) fn tray_battery_fill_color(
    percentage: u32,
    is_charging: bool,
    is_energy_saver: bool,
    dark_fg: bool,
    reveal: f32,
) -> Color {
    if is_charging {
        Color::rgba(34, 197, 94, 0.96 * reveal)
    } else if percentage <= 15 {
        Color::rgba(239, 68, 68, 0.96 * reveal)
    } else if is_energy_saver {
        Color::rgba(234, 163, 0, 0.98 * reveal)
    } else if percentage <= 20 {
        Color::rgba(239, 68, 68, 0.96 * reveal)
    } else if dark_fg {
        Color::rgba(20, 25, 34, 0.90 * reveal)
    } else {
        Color::rgba(255, 255, 255, 0.94 * reveal)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tray_battery_icon(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    percentage: u32,
    is_charging: bool,
    is_energy_saver: bool,
    dark_fg: bool,
    reveal: f32,
) {
    let shell_w = 20.0;
    let h = 12.0;
    let rim_col = if dark_fg {
        Color::rgba(20, 25, 34, 0.72 * reveal)
    } else {
        Color::rgba(255, 255, 255, 0.82 * reveal)
    };
    let track_col = if dark_fg {
        Color::rgba(15, 23, 42, 0.14 * reveal)
    } else {
        Color::rgba(255, 255, 255, 0.14 * reveal)
    };

    draw_rounded_rect(buf, x, y, shell_w, h, 3.2, track_col);
    draw_rounded_rect_stroke(buf, x, y, shell_w, h, 3.2, 1.15, rim_col);
    draw_rounded_rect(buf, x + shell_w + 0.4, y + 3.5, 1.8, 5.0, 0.9, rim_col);

    let pad = 2.1;
    let fill_max_w = shell_w - pad * 2.0;
    let pct = percentage.min(100) as f32 / 100.0;
    let fill_w = if percentage > 0 {
        (fill_max_w * pct).max(2.5)
    } else {
        0.0
    };
    let fill_col =
        tray_battery_fill_color(percentage, is_charging, is_energy_saver, dark_fg, reveal);
    if fill_w > 0.5 {
        draw_rounded_rect(buf, x + pad, y + pad, fill_w, h - pad * 2.0, 1.6, fill_col);
    }

    if is_charging {
        let bolt_col = Color::rgba(15, 23, 42, 0.95 * reveal);
        let bx = x + shell_w * 0.5;
        let by = y + h * 0.5;
        draw_aa_segment(buf, bx + 1.2, by - 3.6, bx - 1.8, by + 0.4, 0.72, bolt_col);
        draw_aa_segment(buf, bx - 1.8, by + 0.4, bx + 1.4, by + 0.4, 0.72, bolt_col);
        draw_aa_segment(buf, bx + 1.4, by + 0.4, bx - 1.0, by + 3.6, 0.72, bolt_col);
    }
}

fn draw_tray_bell_icon(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    has_unread: bool,
    color: Color,
    dark_fg: bool,
    reveal: f32,
) {
    // Top hanger knob + clapper below skirt
    draw_circle(buf, cx, cy - 6.4, 1.05, color);
    draw_circle(buf, cx, cy + 5.7, 1.35, color);

    // Rounded bell body SDF: dome (y in [-5.6, -1.2]) + gently widening skirt (y in [-1.2, +3.2])
    let s = buf.scale;
    let cx_s = cx * s;
    let cy_s = cy * s;
    let min_x = (cx_s - 7.5 * s).floor().max(0.0) as usize;
    let max_x = (cx_s + 7.5 * s).ceil().min(buf.width as f32) as usize;
    let min_y = (cy_s - 6.5 * s).floor().max(0.0) as usize;
    let max_y = (cy_s + 5.0 * s).ceil().min(buf.height as f32) as usize;

    for py in min_y..max_y {
        let pyf = py as f32 + 0.5;
        let dy = (pyf - cy_s) / s;
        if dy < -5.8 || dy > 3.9 {
            continue;
        }
        let half_w = if dy < -1.4 {
            let norm = ((dy - (-1.4)) / 4.2).clamp(-1.0, 0.0);
            4.0 * (1.0 - norm * norm).max(0.0).sqrt()
        } else if dy < 1.8 {
            4.0 + (dy + 1.4) * 0.16
        } else {
            4.51 + (dy - 1.8) * 0.85
        };
        let v_edge = (-5.5 - dy).max(dy - 3.3);
        for px in min_x..max_x {
            let dx = ((px as f32 + 0.5) - cx_s).abs() / s;
            let d = (dx - half_w).max(v_edge) * s;
            if d < 0.75 {
                let cov = (0.75 - d).clamp(0.0, 1.0);
                buf.blend_pixel(px, py, color.r, color.g, color.b, color.a * cov);
            }
        }
    }
    // Crisp horizontal bottom rim
    draw_rounded_rect(buf, cx - 5.9, cy + 2.7, 11.8, 1.45, 0.72, color);

    if has_unread {
        let ring = if dark_fg {
            Color::rgba(248, 250, 255, 0.95 * reveal)
        } else {
            Color::rgba(16, 20, 28, 0.95 * reveal)
        };
        let badge = Color::rgba(56, 189, 248, 0.98 * reveal);
        draw_circle(buf, cx + 4.3, cy - 4.2, 3.3, ring);
        draw_circle(buf, cx + 4.3, cy - 4.2, 2.3, badge);
    }

    // Touch rounded_rect_sdf import explicitly so there are zero unused-import warnings
    let _ = rounded_rect_sdf(cx, cy, cx, cy, 2.0, 2.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_tray_clock_12h_and_24h() {
        assert_eq!(
            format_tray_clock(10, 27, 12, 3, 2026, false),
            ("10:27 AM".to_string(), "12/3/2026".to_string())
        );
        assert_eq!(
            format_tray_clock(0, 5, 1, 9, 2026, false),
            ("12:05 AM".to_string(), "1/9/2026".to_string())
        );
        assert_eq!(
            format_tray_clock(12, 0, 7, 15, 2026, false),
            ("12:00 PM".to_string(), "7/15/2026".to_string())
        );
        assert_eq!(
            format_tray_clock(15, 42, 7, 15, 2026, false),
            ("3:42 PM".to_string(), "7/15/2026".to_string())
        );
        assert_eq!(
            format_tray_clock(0, 5, 1, 9, 2026, true),
            ("00:05".to_string(), "1/9/2026".to_string())
        );
        assert_eq!(
            format_tray_clock(23, 59, 12, 31, 2026, true),
            ("23:59".to_string(), "12/31/2026".to_string())
        );
    }

    #[test]
    fn test_tray_layout_zones_non_overlapping_and_hit_test() {
        let tr = TextRenderer::new();
        for has_battery in [true, false] {
            let tel = TrayTelemetry {
                has_battery,
                battery_percent: 88,
                ..Default::default()
            };
            let lay = compute_tray_layout(
                &tr,
                &tel,
                "10:27 AM".to_string(),
                "12/3/2026".to_string(),
                18.0,
            );
            assert!(lay.bar_x >= 6.0);
            assert!(lay.bar_x + lay.bar_w <= TRAY_CANVAS_W as f32 - TRAY_RIGHT_MARGIN_PX as f32 + 0.1);
            assert!(lay.hidden_rect.x + lay.hidden_rect.w < lay.sep1_x);
            assert!(lay.sep1_x < lay.control_rect.x);
            assert!(lay.control_rect.x + lay.control_rect.w < lay.sep2_x);
            assert!(lay.sep2_x < lay.notif_rect.x);
            assert!(lay.notif_rect.x + lay.notif_rect.w < lay.bar_x + lay.bar_w);

            let mut ui = TrayUiState::new(true);
            ui.last_layout = Some(lay.clone());
            let cy = lay.bar_y + lay.bar_h * 0.5;
            assert_eq!(
                ui.hit_test_zone(lay.hidden_rect.x + lay.hidden_rect.w * 0.5, cy),
                Some(TrayZone::HiddenIcons)
            );
            assert_eq!(
                ui.hit_test_zone(lay.control_rect.x + lay.control_rect.w * 0.5, cy),
                Some(TrayZone::ControlCenter)
            );
            assert_eq!(
                ui.hit_test_zone(lay.notif_rect.x + lay.notif_rect.w * 0.5, cy),
                Some(TrayZone::NotificationCenter)
            );
            assert_eq!(ui.hit_test_zone(lay.sep1_x, cy), None);
        }
    }

    #[test]
    fn test_tray_autohide_snaps_to_peek_strip() {
        let tr = TextRenderer::new();
        let tel = TrayTelemetry::default();
        let mut buf = PixelBuffer::new(TRAY_CANVAS_W, TRAY_CANVAS_H);
        let mut ui = TrayUiState::new(true);
        ui.set_auto_hidden(true);

        // Advance physics until the exact tick reveal_spring snaps to 0.0
        let mut last_active = false;
        for _ in 0..80 {
            last_active = ui.step_physics(0.016);
            if ui.reveal_spring.current == 0.0 {
                break;
            }
        }
        assert_eq!(ui.reveal_spring.current, 0.0);
        // Must stay active for one final frame so render_frame() shrinks SetWindowRgn & clears surface!
        assert!(last_active);

        let out = ui.render_frame(
            &mut buf,
            &tr,
            &tel,
            "10:27 AM".to_string(),
            "12/3/2026".to_string(),
            0,
            0,
            true,
            true,
            1.0,
            false,
        );
        assert!(out.main_clip.is_none());
        assert!(ui.was_hidden_last_frame);
        assert_eq!(
            out.hit_rgn,
            Some((
                TRAY_CANVAS_W as i32 - PEEK_STRIP_W,
                TRAY_CANVAS_H as i32 - TRAY_PEEK_STRIP_H,
                TRAY_CANVAS_W as i32,
                TRAY_CANVAS_H as i32,
            ))
        );

        // Next physics tick once rendered hidden must settle to idle (0% CPU)
        assert!(!ui.step_physics(0.016));
        assert!(!ui.is_kinetic());
    }

    #[test]
    fn test_tray_early_reveal_keeps_non_empty_right_flush_hit_rgn() {
        let tr = TextRenderer::new();
        let tel = TrayTelemetry::default();
        let mut buf = PixelBuffer::new(TRAY_CANVAS_W, TRAY_CANVAS_H);
        let mut ui = TrayUiState::new(true);
        ui.set_auto_hidden(true);
        ui.reveal_spring.snap_to(0.0);

        // Hover bottom-right edge while auto-hidden in fullscreen
        assert!(ui.update_pointer_move(
            TRAY_CANVAS_W as f32 - 2.0,
            TRAY_CANVAS_H as f32 - 1.0,
            true
        ));
        assert!(ui.peek_active);
        ui.reveal_spring.snap_to(0.04);
        ui.reveal_spring.set_target(1.0);

        let out = ui.render_frame(
            &mut buf,
            &tr,
            &tel,
            "10:27 AM".to_string(),
            "12/3/2026".to_string(),
            0,
            0,
            true,
            false,
            1.0,
            true,
        );
        let (l, t, r, b) = out.hit_rgn.expect("hit_rgn must be active during early reveal");
        assert!(b > t, "hit_rgn height must stay positive: top={t}, bottom={b}");
        assert_eq!(r, TRAY_CANVAS_W as i32);
        assert_eq!(b, TRAY_CANVAS_H as i32);
        assert!(l <= TRAY_CANVAS_W as i32 - PEEK_STRIP_W);
    }

    #[test]
    fn test_tray_render_frame_smoke_dark_and_light() {
        let tr = TextRenderer::new();
        let mut buf = PixelBuffer::new(TRAY_CANVAS_W, TRAY_CANVAS_H);
        let mut ui = TrayUiState::new(true);
        ui.hovered_zone = Some(TrayZone::ControlCenter);

        for has_hidden_icons in [true, false] {
            let tel = TrayTelemetry {
                network: NetworkConnectionKind::Wifi,
                volume_level: 72.0,
                is_muted: false,
                battery_percent: 64,
                is_charging: true,
                is_energy_saver: false,
                has_battery: true,
                unread_notifications: true,
                use_24h: false,
                has_hidden_icons,
            };
            for (lum, theme) in [(40.0, 1.0), (220.0, 0.0)] {
                ui.last_bg_luminance = lum;
                ui.last_luminance_sample = Some(Instant::now());
                let out = ui.render_frame(
                    &mut buf,
                    &tr,
                    &tel,
                    "10:27 AM".to_string(),
                    "12/3/2026".to_string(),
                    0,
                    0,
                    true,
                    false,
                    theme,
                    true,
                );
                assert!(out.main_clip.is_some());
                assert!(out.hit_rgn.is_some());
                assert!(buf.data.iter().any(|&px| px != 0));
            }
        }
    }

    #[test]
    fn test_tray_battery_fill_color_system_tray_dynamic() {
        let amber = |c: Color| (c.r, c.g, c.b) == (234, 163, 0);
        let green = |c: Color| (c.r, c.g, c.b) == (34, 197, 94);
        let red = |c: Color| (c.r, c.g, c.b) == (239, 68, 68);
        let dark = |c: Color| (c.r, c.g, c.b) == (20, 25, 34);
        let white = |c: Color| (c.r, c.g, c.b) == (255, 255, 255);

        // Charging takes priority -> vibrant green
        assert!(green(tray_battery_fill_color(15, true, true, false, 1.0)));
        assert!(green(tray_battery_fill_color(48, true, false, true, 1.0)));
        // Critical battery (<= 15%) stays red even when Energy Saver is ON
        assert!(red(tray_battery_fill_color(15, false, true, false, 1.0)));
        assert!(red(tray_battery_fill_color(10, false, false, true, 1.0)));
        // Energy Saver above critical -> amber/gold (#EAA300)
        assert!(amber(tray_battery_fill_color(48, false, true, false, 1.0)));
        assert!(amber(tray_battery_fill_color(80, false, true, true, 1.0)));
        // Low battery (16..=20%) without Energy Saver -> red
        assert!(red(tray_battery_fill_color(20, false, false, false, 1.0)));
        assert!(red(tray_battery_fill_color(16, false, false, true, 1.0)));
        // Normal battery (> 20%) adapts cleanly to background luminance
        assert!(white(tray_battery_fill_color(48, false, false, false, 1.0)));
        assert!(dark(tray_battery_fill_color(48, false, false, true, 1.0)));
        assert!(white(tray_battery_fill_color(80, false, false, false, 1.0)));
        assert!(dark(tray_battery_fill_color(80, false, false, true, 1.0)));
    }

    #[test]
    fn test_tray_speaker_icon_level() {
        assert_eq!(tray_speaker_icon_level(16.0, true), 0);
        assert_eq!(tray_speaker_icon_level(0.0, false), 0);
        assert_eq!(tray_speaker_icon_level(0.4, false), 0);
        assert_eq!(tray_speaker_icon_level(16.0, false), 1);
        assert_eq!(tray_speaker_icon_level(49.9, false), 1);
        assert_eq!(tray_speaker_icon_level(50.0, false), 2);
        assert_eq!(tray_speaker_icon_level(100.0, false), 2);
    }

    #[test]
    fn test_hidden_chevron_anchor_screen() {
        let tr = TextRenderer::new();
        let tel = TrayTelemetry {
            network: NetworkConnectionKind::Wifi,
            volume_level: 50.0,
            is_muted: false,
            battery_percent: 80,
            is_charging: false,
            is_energy_saver: false,
            has_battery: true,
            unread_notifications: false,
            use_24h: false,
            has_hidden_icons: true,
        };
        let mut ui = TrayUiState::new_scaled(true, (TRAY_CANVAS_W as f32 * 1.5) as usize, (TRAY_CANVAS_H as f32 * 1.5) as usize, 1.5);
        let mut buf = PixelBuffer::new_scaled(TRAY_CANVAS_W, TRAY_CANVAS_H, 1.5);
        ui.render_frame(
            &mut buf,
            &tr,
            &tel,
            "1:14 PM".to_string(),
            "12/14/2026".to_string(),
            1000,
            900,
            true,
            false,
            1.0,
            false,
        );
        let lay = ui.last_layout.as_ref().expect("layout snapshot stored").clone();
        let (ax, ay) = ui.hidden_chevron_anchor_screen(1000, 900, 1.5);
        let expected_x = 1000 + ((lay.hidden_rect.x + lay.hidden_rect.w * 0.5) * 1.5).round() as i32;
        let expected_y = 900 + (lay.bar_y * 1.5).round() as i32;
        assert_eq!(ax, expected_x);
        assert_eq!(ay, expected_y);
        // Chevron anchor must stay on the left end of the tray bar, far left of tray's right edge
        let right_edge_x = 1000 + ((TRAY_CANVAS_W as f32 * 1.5) as i32);
        assert!(
            ax < right_edge_x - 180,
            "expected chevron ax={} < right_edge_x - 180 ({})",
            ax,
            right_edge_x - 180
        );
    }
}
