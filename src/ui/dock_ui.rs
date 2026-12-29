//! Apple Liquid Glass Dock UI: Spring Slide Reveal, macOS Cosine-Bell Hover Magnification,
//! Drag-to-Reorder Pinned Apps, Native Windows Start Button, Launch Bounce, Adaptive Contrast,
//! Dirty-Rect Clearing, and Pre-Baked Fast Blitting.

use std::time::Instant;

use crate::physics::Spring;
use crate::render::{
    draw_circle, draw_floating_pill_liquid_glass_gpu_overlay,
    draw_floating_pill_liquid_glass_with_backdrop, draw_rounded_rect, draw_rounded_rect_stroke,
    draw_soft_shadow, rounded_rect_sdf, BackdropBlur, Color, PixelBuffer, TextRenderer,
};
use crate::system::dock::{
    resample_icon_premul_area, DockConfig, DockIconCache, DockItem, DockItemKind,
};
use crate::window::{compute_gpu_dirty_rect_for_canvas_scaled, BackdropClipShape};

pub const DOCK_CANVAS_W: usize = 1280;
pub const DOCK_CANVAS_H: usize = 124;
pub const DOCK_BOTTOM_MARGIN_PX: i32 = 8;
pub const DOCK_PEEK_STRIP_H: i32 = 4;

const BAR_PAD_X: f32 = 12.0;
const BAR_BASE_H: f32 = 58.0;
const BAR_RADIUS: f32 = 19.0;
const BASE_GAP: f32 = 8.0;
const SEP_GAP_TOTAL: f32 = 16.0;
const MAX_SCALE_FACTOR: f32 = 1.48;
const MAGNIFY_RADIUS_PX: f32 = 116.0;
const PEEK_STRIP_W: i32 = 460;
const HIDE_GRACE_MS: u64 = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockHitTarget {
    App(usize),
    StartButton,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockReleaseAction {
    None,
    CommittedDrag,
    ActivateItem(usize),
    ClickStart,
}

#[derive(Clone, Debug)]
pub struct DockSlotLayout {
    pub target: DockHitTarget,
    pub has_separator_before: bool,
    pub separator_x: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub base_center_x: f32,
    pub draw_x: f32,
    pub draw_y: f32,
    pub size: f32,
    pub hit_left: f32,
    pub hit_right: f32,
}

#[derive(Clone, Debug)]
pub struct DockLayoutSnapshot {
    pub bar_x: f32,
    pub bar_y: f32,
    pub bar_w: f32,
    pub bar_h: f32,
    pub slots: Vec<DockSlotLayout>,
}

pub struct DockRenderOutput {
    pub main_clip: Option<(BackdropClipShape, f32)>,
    pub target_clip: Option<(BackdropClipShape, f32)>,
    pub hit_rgn: Option<(i32, i32, i32, i32)>,
    pub dirty_rect: Option<(u32, u32, u32, u32)>,
    pub is_animating_geom: bool,
}

pub struct DockUiState {
    pub items: Vec<DockItem>,
    pub item_scales: Vec<f32>,
    pub bounce_start: Vec<Option<Instant>>,
    pub hover_x: Option<f32>,
    pub hovered_target: Option<DockHitTarget>,
    pub pointer_inside: bool,
    pub auto_hidden: bool,
    pub peek_active: bool,
    pub hide_grace_deadline: Option<Instant>,
    pub reveal_spring: Spring,
    pub tooltip_alpha: Spring,
    pub hover_blend: f32,
    pub last_bg_luminance: f32,
    pub backdrop_blur: BackdropBlur,
    pub last_step_moved: bool,
    pub was_hidden_last_frame: bool,
    drag_candidate: Option<(usize, f32)>,
    pub dragging_index: Option<usize>,
    drag_cursor_x: f32,
    drag_reordered: bool,
    last_hover_x: Option<f32>,
    prev_clear_rect: Option<(u32, u32, u32, u32)>,
    last_luminance_sample: Option<Instant>,
    last_layout: Option<DockLayoutSnapshot>,
    start_icon_light: Option<(Vec<u32>, Vec<u32>, usize)>,
    start_icon_dark: Option<(Vec<u32>, Vec<u32>, usize)>,
    logical_w: f32,
    last_scale: f32,
}

impl DockUiState {
    #[allow(dead_code)]
    pub fn new(has_gpu_backdrop: bool, icon_size_px: u32) -> Self {
        Self::new_scaled(has_gpu_backdrop, DOCK_CANVAS_W, DOCK_CANVAS_H, 1.0, icon_size_px)
    }

    pub fn new_scaled(
        has_gpu_backdrop: bool,
        phys_w: usize,
        phys_h: usize,
        dpi_scale: f32,
        _icon_size_px: u32,
    ) -> Self {
        let s = dpi_scale.clamp(0.75, 3.0);
        let backdrop_blur = if has_gpu_backdrop {
            BackdropBlur::new_luminance_probe_scaled(phys_w, phys_h, s)
        } else {
            BackdropBlur::new_scaled(phys_w, phys_h, s)
        };
        Self {
            items: Vec::new(),
            item_scales: vec![1.0], // at least Start button slot
            bounce_start: Vec::new(),
            hover_x: None,
            hovered_target: None,
            pointer_inside: false,
            auto_hidden: false,
            peek_active: false,
            hide_grace_deadline: None,
            reveal_spring: Spring::new(1.0, 260.0, 25.0, 1.0),
            tooltip_alpha: Spring::new(0.0, 320.0, 28.0, 1.0),
            hover_blend: 0.0,
            last_bg_luminance: 72.0,
            backdrop_blur,
            last_step_moved: false,
            was_hidden_last_frame: false,
            drag_candidate: None,
            dragging_index: None,
            drag_cursor_x: 0.0,
            drag_reordered: false,
            last_hover_x: None,
            prev_clear_rect: None,
            last_luminance_sample: None,
            last_layout: None,
            start_icon_light: None,
            start_icon_dark: None,
            logical_w: phys_w as f32 / s,
            last_scale: s,
        }
    }

    pub fn resize_backdrop(&mut self, phys_w: usize, phys_h: usize, dpi_scale: f32) {
        let s = dpi_scale.clamp(0.75, 3.0);
        self.logical_w = phys_w as f32 / s;
        self.last_scale = s;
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
        self.last_scale = s;
        self.backdrop_blur
            .set_probe_only(has_gpu_backdrop, phys_w, phys_h, s);
        self.last_luminance_sample = None;
        self.prev_clear_rect = None;
    }

    pub fn sync_items(&mut self, new_items: Vec<DockItem>, _base_icon_px: f32, _magnification: bool) {
        if self.dragging_index.is_some() {
            // Preserve live drag order while user is actively reordering pinned icons
            return;
        }
        let start_scale = self.item_scales.first().copied().unwrap_or(1.0);
        let mut new_scales = Vec::with_capacity(new_items.len() + 1);
        new_scales.push(start_scale);
        let mut new_bounces = Vec::with_capacity(new_items.len());
        for item in &new_items {
            if let Some(old_pos) = self.items.iter().position(|old| old.id == item.id) {
                new_scales.push(self.item_scales.get(old_pos + 1).copied().unwrap_or(1.0));
                new_bounces.push(self.bounce_start.get(old_pos).copied().flatten());
            } else {
                new_scales.push(1.0);
                new_bounces.push(None);
            }
        }
        self.items = new_items;
        self.item_scales = new_scales;
        self.bounce_start = new_bounces;
    }

    pub fn trigger_bounce(&mut self, index: usize) {
        if let Some(slot) = self.bounce_start.get_mut(index) {
            *slot = Some(Instant::now());
        }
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

    pub fn begin_pointer_down(&mut self, lx: f32, ly: f32) -> bool {
        if let Some(DockHitTarget::App(idx)) = self.hit_test_target(lx, ly) {
            if self
                .items
                .get(idx)
                .map(|i| i.kind == DockItemKind::Pinned)
                .unwrap_or(false)
            {
                self.drag_candidate = Some((idx, lx));
                self.drag_cursor_x = lx;
                self.drag_reordered = false;
                return true;
            }
        }
        false
    }

    fn find_app_slot(lay: &DockLayoutSnapshot, app_idx: usize) -> Option<&DockSlotLayout> {
        lay.slots
            .iter()
            .find(|s| s.target == DockHitTarget::App(app_idx))
    }

    fn swap_pinned_pair(&mut self, cfg: &mut DockConfig, a: usize, b: usize) {
        if let (Some(p_a), Some(p_b)) = (self.items[a].pinned_index, self.items[b].pinned_index) {
            cfg.swap_pinned_in_memory(p_a, p_b);
            self.items[a].pinned_index = Some(p_b);
            self.items[b].pinned_index = Some(p_a);
        }
        self.items.swap(a, b);
        if self.item_scales.len() > 1 + a.max(b) {
            self.item_scales.swap(1 + a, 1 + b);
        }
        if self.bounce_start.len() > a.max(b) {
            self.bounce_start.swap(a, b);
        }
        self.dragging_index = Some(b);
        self.drag_reordered = true;
    }

    pub fn update_pointer_move(
        &mut self,
        lx: f32,
        ly: f32,
        cfg: &mut DockConfig,
    ) -> (bool, bool) {
        if let Some((cand_idx, press_x)) = self.drag_candidate {
            if self.dragging_index.is_none() && (lx - press_x).abs() >= 6.0 {
                self.dragging_index = Some(cand_idx);
                self.hovered_target = None;
                self.hover_x = None;
                self.tooltip_alpha.set_target(0.0);
            }
        }

        if let Some(cur_idx) = self.dragging_index {
            self.drag_cursor_x = lx;
            self.hover_x = None;
            self.hovered_target = None;
            self.pointer_inside = true;
            self.peek_active = true;
            self.hide_grace_deadline = None;

            let mut reordered = false;
            let pinned_count = cfg.pinned_apps.len().min(self.items.len());
            if pinned_count > 1 {
                let left_mid = if cur_idx > 0 {
                    self.last_layout
                        .as_ref()
                        .and_then(|lay| Self::find_app_slot(lay, cur_idx - 1))
                        .map(|s| s.base_center_x)
                } else {
                    None
                };
                let right_mid = if cur_idx + 1 < pinned_count {
                    self.last_layout
                        .as_ref()
                        .and_then(|lay| Self::find_app_slot(lay, cur_idx + 1))
                        .map(|s| s.base_center_x)
                } else {
                    None
                };

                if let Some(mid) = left_mid {
                    if lx < mid {
                        self.swap_pinned_pair(cfg, cur_idx, cur_idx - 1);
                        reordered = true;
                    }
                }
                if !reordered {
                    if let Some(mid) = right_mid {
                        if lx > mid {
                            self.swap_pinned_pair(cfg, cur_idx, cur_idx + 1);
                            reordered = true;
                        }
                    }
                }
            }
            return (true, reordered);
        }

        let changed = self.set_pointer_hover(Some(lx), Some(ly), cfg);
        (changed, false)
    }

    pub fn end_pointer_up(&mut self, lx: f32, ly: f32) -> DockReleaseAction {
        let cand = self.drag_candidate.take();
        if self.dragging_index.take().is_some() {
            let committed = std::mem::take(&mut self.drag_reordered);
            return if committed {
                DockReleaseAction::CommittedDrag
            } else {
                DockReleaseAction::None
            };
        }
        if let Some((_, press_x)) = cand {
            if (lx - press_x).abs() >= 6.0 {
                self.drag_reordered = false;
                return DockReleaseAction::None;
            }
        }

        match self.hit_test_target(lx, ly) {
            Some(DockHitTarget::App(idx)) => DockReleaseAction::ActivateItem(idx),
            Some(DockHitTarget::StartButton) => DockReleaseAction::ClickStart,
            None => DockReleaseAction::None,
        }
    }

    pub fn cancel_drag(&mut self) -> bool {
        self.drag_candidate = None;
        self.dragging_index = None;
        std::mem::take(&mut self.drag_reordered)
    }

    /// Updates cursor hover state; returns `false` on vertical/micro-jitter coords over the same slot so GPU stays 0%.
    pub fn set_pointer_hover(
        &mut self,
        local_x: Option<f32>,
        local_y: Option<f32>,
        cfg: &DockConfig,
    ) -> bool {
        let Some((x, y)) = local_x.zip(local_y) else {
            return self.clear_hover(cfg);
        };

        let reveal = self.reveal_spring.current;
        if self.auto_hidden && reveal <= 0.25 {
            let cx = self.logical_w * 0.5;
            let in_peek = (x - cx).abs() <= PEEK_STRIP_W as f32 * 0.5
                && y >= (DOCK_CANVAS_H as f32 - 12.0);
            if in_peek {
                if self.pointer_inside
                    && self.peek_active
                    && self.last_hover_x.map(|px| (x - px).abs() < 2.0).unwrap_or(false)
                {
                    return false;
                }
                self.last_hover_x = Some(x);
                self.peek_active = true;
                self.pointer_inside = true;
                self.hide_grace_deadline = None;
                self.hover_x = Some(x);
                self.update_reveal_target();
                return true;
            }
        }

        if let Some(ref lay) = self.last_layout {
            let top_hit = (lay.bar_y - 26.0).max(0.0);
            // Extend bottom hit region flush to DOCK_CANVAS_H (no dead gap below bar at screen edge)
            let in_bar = x >= lay.bar_x - 10.0
                && x <= lay.bar_x + lay.bar_w + 10.0
                && y >= top_hit
                && y <= DOCK_CANVAS_H as f32;
            if in_bar && (reveal > 0.15 || self.peek_active) {
                let new_target = Self::slot_at_x(lay, x);
                if self.pointer_inside
                    && new_target == self.hovered_target
                    && self.last_hover_x.map(|px| (x - px).abs() < 2.0).unwrap_or(false)
                {
                    return false;
                }
                self.last_hover_x = Some(x);
                self.pointer_inside = true;
                self.peek_active = true;
                self.hide_grace_deadline = None;
                self.hover_x = Some(x);
                self.hovered_target = new_target;
                self.tooltip_alpha
                    .set_target(if new_target.is_some() { 1.0 } else { 0.0 });
                self.update_reveal_target();
                return true;
            }
        }

        // Keep revealed without jitter if already mid-peek in bottom band
        if self.auto_hidden && self.peek_active && y >= (DOCK_CANVAS_H as f32 - 16.0) {
            if self.pointer_inside
                && self.last_hover_x.map(|px| (x - px).abs() < 2.0).unwrap_or(false)
            {
                return false;
            }
            self.last_hover_x = Some(x);
            self.pointer_inside = true;
            self.hide_grace_deadline = None;
            self.hover_x = Some(x);
            self.update_reveal_target();
            return true;
        }

        self.clear_hover(cfg)
    }

    pub fn clear_hover(&mut self, cfg: &DockConfig) -> bool {
        let was_active =
            self.pointer_inside || self.hovered_target.is_some() || self.last_hover_x.is_some();
        self.last_hover_x = None;
        self.pointer_inside = false;
        self.peek_active = false;
        self.hovered_target = None;
        self.tooltip_alpha.set_target(0.0);
        if cfg.smart_autohide && self.auto_hidden {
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

    fn update_reveal_target(&mut self) {
        let should_show = !self.auto_hidden
            || self.peek_active
            || self.pointer_inside
            || self.hide_grace_deadline.is_some()
            || self.dragging_index.is_some();
        self.reveal_spring
            .set_target(if should_show { 1.0 } else { 0.0 });
    }

    pub fn slot_at_x(layout: &DockLayoutSnapshot, x: f32) -> Option<DockHitTarget> {
        for slot in &layout.slots {
            if x >= slot.hit_left && x <= slot.hit_right {
                return Some(slot.target);
            }
        }
        None
    }

    pub fn hit_test_target(&self, local_x: f32, local_y: f32) -> Option<DockHitTarget> {
        if self.reveal_spring.current <= 0.25 {
            return None;
        }
        let lay = self.last_layout.as_ref()?;
        let top_hit = (lay.bar_y - 24.0).max(0.0);
        if local_y < top_hit || local_y > DOCK_CANVAS_H as f32 {
            return None;
        }
        Self::slot_at_x(lay, local_x)
    }

    pub fn current_bar_y(&self) -> f32 {
        let base_y = DOCK_CANVAS_H as f32 - BAR_BASE_H - DOCK_BOTTOM_MARGIN_PX as f32;
        let hidden_shift = (1.0 - self.reveal_spring.current.clamp(0.0, 1.0))
            * (BAR_BASE_H + DOCK_BOTTOM_MARGIN_PX as f32 + 12.0);
        base_y + hidden_shift
    }

    pub fn step_physics(&mut self, dt: f32, cfg: &DockConfig) -> bool {
        let mut active = false;
        let clamped_dt = dt.min(0.05);

        let target_blend = if cfg.magnification
            && self.pointer_inside
            && self.reveal_spring.current > 0.6
            && self.dragging_index.is_none()
        {
            1.0
        } else {
            0.0
        };
        let blend_alpha = (clamped_dt * 18.0).clamp(0.0, 1.0);
        if (self.hover_blend - target_blend).abs() > 0.006 {
            self.hover_blend += (target_blend - self.hover_blend) * blend_alpha;
            active = true;
        } else {
            self.hover_blend = target_blend;
            if !self.pointer_inside {
                self.hover_x = None;
            }
        }

        let (_, target_scales) = compute_dock_layout_for_width(
            &self.items,
            cfg.icon_size_px as f32,
            cfg.magnification,
            self.hover_x,
            self.hover_blend,
            self.current_bar_y(),
            None,
            self.logical_w,
        );
        let prev_reveal = self.reveal_spring.current;
        if self.reveal_spring.update(clamped_dt) {
            active = true;
        }
        if self.tooltip_alpha.update(clamped_dt) {
            if (self.tooltip_alpha.current - self.tooltip_alpha.target).abs() < 0.015 {
                self.tooltip_alpha.snap_to(self.tooltip_alpha.target);
            } else {
                active = true;
            }
        }

        let snapped_hidden =
            if self.reveal_spring.target <= 0.01 && self.reveal_spring.current <= 0.025 {
                self.reveal_spring.snap_to(0.0);
                self.tooltip_alpha.snap_to(0.0);
                self.hover_blend = 0.0;
                self.hover_x = None;
                if prev_reveal > 0.0 {
                    active = true;
                }
                true
            } else {
                false
            };

        let scale_alpha = (clamped_dt * 22.0).clamp(0.0, 1.0);
        if self.item_scales.len() != target_scales.len() {
            self.item_scales.resize(target_scales.len(), 1.0);
        }
        if snapped_hidden {
            self.item_scales.fill(1.0);
        } else {
            for (i, &tscale) in target_scales.iter().enumerate() {
                if let Some(cur) = self.item_scales.get_mut(i) {
                    if (*cur - tscale).abs() > 0.006 {
                        *cur += (tscale - *cur) * scale_alpha;
                        active = true;
                    } else {
                        *cur = tscale;
                    }
                }
            }
        }

        let now = Instant::now();
        for b in self.bounce_start.iter_mut() {
            if let Some(t0) = *b {
                if now.duration_since(t0).as_secs_f32() >= 0.72 {
                    *b = None;
                } else {
                    active = true;
                }
            }
        }

        self.last_step_moved = active;
        active
    }

    pub fn is_kinetic(&self) -> bool {
        self.last_step_moved
            || !self.reveal_spring.is_settled()
            || !self.tooltip_alpha.is_settled()
            || (self.hover_blend > 0.006 && self.hover_blend < 0.994)
            || self.bounce_start.iter().any(|b| b.is_some())
            || self
                .item_scales
                .iter()
                .any(|&s| (s - 1.0).abs() > 0.008 && !self.pointer_inside)
    }

    fn ensure_start_icon(&mut self, dark_fg: bool, rest_phys_px: u32) {
        let rest_size = rest_phys_px.clamp(16, 128) as usize;
        let slot = if dark_fg {
            &mut self.start_icon_dark
        } else {
            &mut self.start_icon_light
        };
        let needs_hi = slot.is_none();
        if needs_hi {
            let mut hi = PixelBuffer::new(128, 128);
            draw_windows_start_icon(&mut hi, 0.0, 0.0, 128.0, 1.0, dark_fg);
            let rest = resample_icon_premul_area(&hi.data, 128, 128, rest_size, rest_size);
            *slot = Some((hi.data, rest, rest_size));
        } else if let Some((ref hi, ref mut rest, ref mut rsz)) = *slot {
            if *rsz != rest_size {
                *rsz = rest_size;
                *rest = resample_icon_premul_area(hi, 128, 128, rest_size, rest_size);
            }
        }
    }

    pub fn hovered_slot_anchor_screen(
        &self,
        win_x: i32,
        win_y: i32,
        app_idx: usize,
    ) -> Option<(i32, i32)> {
        let lay = self.last_layout.as_ref()?;
        let slot = Self::find_app_slot(lay, app_idx)?;
        let s = self.last_scale;
        let cx = win_x + ((slot.draw_x + slot.size * 0.5) * s).round() as i32;
        let top_y = win_y + (lay.bar_y * s).round() as i32;
        Some((cx, top_y))
    }

    pub fn invalidate_luminance_cache(&mut self) {
        self.last_luminance_sample = None;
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
            let bar_y_clamped = lay.bar_y.min(DOCK_CANVAS_H as f32 - 2.0);
            let sy = win_y + ((bar_y_clamped + 4.0) * s).round() as i32;
            let sh = ((lay.bar_h - 8.0).max(8.0) * s).round() as i32;
            Some((sx, sy, sw, sh))
        }
    }

    /// Computes the pure-glass top interior strip of the Dock (between top specular rim and icons)
    /// for empirical host-backdrop black-box verification when `show_in_screenshots == true`.
    pub fn glass_top_strip_screen_rect(
        &self,
        win_x: i32,
        win_y: i32,
        dpi_scale: f32,
    ) -> Option<(i32, i32, i32, i32)> {
        if self.was_hidden_last_frame || self.reveal_spring.current < 0.95 {
            return None;
        }
        let lay = self.last_layout.as_ref()?;
        if lay.bar_w < 72.0 {
            return None;
        }
        let s = dpi_scale.clamp(0.75, 3.0);
        let sx = win_x + ((lay.bar_x + 24.0) * s).round() as i32;
        let sw = ((lay.bar_w - 48.0).max(8.0) * s).round() as i32;
        let sy = win_y + ((lay.bar_y + 3.5) * s).round() as i32;
        let sh = (2.5 * s).round().max(2.0) as i32;
        Some((sx, sy, sw, sh))
    }

    /// Computes a desktop reference strip immediately outside the Dock pill at the same Y band
    /// (right gap toward Tray, falling back to left of Dock) after the native taskbar has hidden.
    pub fn glass_side_strip_screen_rect(
        &self,
        win_x: i32,
        win_y: i32,
        dpi_scale: f32,
    ) -> Option<(i32, i32, i32, i32)> {
        if self.was_hidden_last_frame || self.reveal_spring.current < 0.95 {
            return None;
        }
        let lay = self.last_layout.as_ref()?;
        let s = dpi_scale.clamp(0.75, 3.0);
        let (lx, lw) = if lay.bar_x + lay.bar_w + 38.0 <= self.logical_w {
            (lay.bar_x + lay.bar_w + 14.0, 24.0)
        } else if lay.bar_x >= 38.0 {
            ((lay.bar_x - 38.0).max(0.0), 24.0)
        } else {
            return None;
        };
        let sx = win_x + (lx * s).round() as i32;
        let sw = (lw * s).round().max(4.0) as i32;
        let sy = win_y + ((lay.bar_y + 4.0) * s).round() as i32;
        let sh = (16.0 * s).round().max(4.0) as i32;
        Some((sx, sy, sw, sh))
    }

    /// Checks whether a screen-space cursor point lies inside the active Dock hover or peek zone.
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
            let cx = self.logical_w * 0.5;
            return (lx - cx).abs() <= PEEK_STRIP_W as f32 * 0.5 + 8.0
                && ly >= DOCK_CANVAS_H as f32 - 14.0
                && ly <= DOCK_CANVAS_H as f32 + 4.0;
        }
        if let Some(ref lay) = self.last_layout {
            return lx >= lay.bar_x - 14.0
                && lx <= lay.bar_x + lay.bar_w + 14.0
                && ly >= (lay.bar_y - 28.0).max(0.0)
                && ly <= DOCK_CANVAS_H as f32 + 4.0;
        }
        false
    }

    /// Updates cached background luminance from an async sample; returns true when text polarity flipped.
    pub fn apply_async_luminance(&mut self, lum: f32) -> bool {
        let prev_dark_fg = self.last_bg_luminance > 135.0;
        let next_dark_fg = lum > 135.0;
        self.last_bg_luminance = lum;
        self.last_luminance_sample = Some(Instant::now());
        prev_dark_fg != next_dark_fg
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_frame(
        &mut self,
        buf: &mut PixelBuffer,
        icons: &mut DockIconCache,
        text_renderer: &TextRenderer,
        cfg: &DockConfig,
        win_x: i32,
        win_y: i32,
        has_gpu_backdrop: bool,
        theme_progress: f32,
        is_kinetic: bool,
    ) -> DockRenderOutput {
        if let Some(prev) = self.prev_clear_rect {
            buf.clear_rect(prev);
        } else {
            buf.clear();
        }

        let s = buf.scale;
        let log_w = buf.logical_width();
        self.logical_w = log_w;
        self.last_scale = s;
        let phys_w_i = buf.width as i32;
        let phys_h_i = buf.height as i32;
        let peek_half_phys = (PEEK_STRIP_W as f32 * 0.5 * s).round() as i32;
        let peek_h_phys = (DOCK_PEEK_STRIP_H as f32 * s).round().max(3.0) as i32;

        let reveal = self.reveal_spring.current.clamp(0.0, 1.0);
        if reveal <= 0.015 {
            self.last_layout = None;
            self.was_hidden_last_frame = true;
            let peek_rgn = if self.auto_hidden {
                let cx = phys_w_i / 2;
                Some((
                    (cx - peek_half_phys).max(0),
                    (phys_h_i - peek_h_phys).max(0),
                    (cx + peek_half_phys).min(phys_w_i),
                    phys_h_i,
                ))
            } else {
                None
            };
            let dirty = self
                .prev_clear_rect
                .take()
                .or(Some((0, 0, buf.width as u32, buf.height as u32)));
            return DockRenderOutput {
                main_clip: None,
                target_clip: None,
                hit_rgn: peek_rgn,
                dirty_rect: dirty,
                is_animating_geom: false,
            };
        }
        self.was_hidden_last_frame = false;

        let bar_y = self.current_bar_y();
        let (layout, _) = compute_dock_layout_for_width(
            &self.items,
            cfg.icon_size_px as f32,
            cfg.magnification,
            self.hover_x,
            self.hover_blend,
            bar_y,
            Some(&self.item_scales),
            log_w,
        );
        self.last_layout = Some(layout.clone());

        let bar_x = layout.bar_x;
        let bar_w = layout.bar_w;
        let bar_h = layout.bar_h;

        // Refresh background luminance periodically when settled so typography/dots contrast cleanly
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
                if cfg.show_in_screenshots {
                    // Sample a strip immediately above the Dock canvas so WDA_NONE never reads the Dock's own glass
                    let strip_off = (24.0 * s).round() as i32;
                    self.backdrop_blur.capture_luminance_only(win_x, win_y - strip_off);
                    self.last_bg_luminance = self
                        .backdrop_blur
                        .get_region_luminance(bar_x, 0.0, bar_w, 24.0);
                } else {
                    self.backdrop_blur.capture_luminance_only(win_x, win_y);
                    self.last_bg_luminance = self.backdrop_blur.get_region_luminance(
                        bar_x,
                        bar_y.min(DOCK_CANVAS_H as f32 - 2.0),
                        bar_w,
                        bar_h,
                    );
                }
            } else {
                self.backdrop_blur.capture(win_x, win_y);
                self.backdrop_blur.apply_optical_blur((9.0 * s).round().max(1.0) as usize);
                self.last_bg_luminance = self.backdrop_blur.get_region_luminance(
                    bar_x,
                    bar_y.min(DOCK_CANVAS_H as f32 - 2.0),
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

        let sep_col = if dark_fg {
            Color::rgba(24, 28, 36, 0.24 * reveal)
        } else {
            Color::rgba(255, 255, 255, 0.26 * reveal)
        };
        let dot_col = if dark_fg {
            Color::rgba(22, 24, 30, 0.88 * reveal)
        } else {
            Color::rgba(255, 255, 255, 0.94 * reveal)
        };
        let active_hover_aura = if dark_fg {
            Color::rgba(0, 0, 0, 0.08 * reveal)
        } else {
            Color::rgba(255, 255, 255, 0.14 * reveal)
        };

        let now = Instant::now();
        let mut min_top_y = bar_y;
        let mut dragged_draw: Option<(usize, f32, f32, f32)> = None;
        let rest_phys_px = (cfg.icon_size_px as f32 * s).round().clamp(16.0, 128.0) as u32;
        self.ensure_start_icon(dark_fg, rest_phys_px);
        let start_cache = if dark_fg {
            &self.start_icon_dark
        } else {
            &self.start_icon_light
        };

        for slot in &layout.slots {
            if slot.has_separator_before {
                let sep_h = 28.0;
                let sep_y = bar_y + (bar_h - sep_h) * 0.5;
                draw_rounded_rect(buf, slot.separator_x, sep_y, 1.5, sep_h, 0.75, sep_col);
            }

            match slot.target {
                DockHitTarget::App(i) => {
                    let bounce_y = self
                        .bounce_start
                        .get(i)
                        .and_then(|o| *o)
                        .map(|t0| {
                            let s = now.duration_since(t0).as_secs_f32() / 0.72;
                            if s >= 1.0 {
                                0.0
                            } else {
                                ((s * std::f32::consts::PI * 2.0).sin().abs())
                                    * (1.0 - s * 0.65)
                                    * 14.0
                            }
                        })
                        .unwrap_or(0.0);

                    let item = &self.items[i];
                    let draw_y = slot.draw_y - bounce_y;
                    min_top_y = min_top_y.min(draw_y);

                    if self.dragging_index == Some(i) {
                        let drag_sz = (slot.size * 1.12).min(cfg.icon_size_px as f32 * 1.18);
                        let lifted_y = (draw_y + slot.size - drag_sz - 7.0).max(2.0);
                        min_top_y = min_top_y.min(lifted_y - 8.0);
                        let dx = (self.drag_cursor_x - drag_sz * 0.5)
                            .clamp(bar_x + 4.0, bar_x + bar_w - drag_sz - 4.0);
                        dragged_draw = Some((i, dx, lifted_y, drag_sz));
                    } else {
                        if self.hovered_target == Some(DockHitTarget::App(i)) {
                            let aura_pad = 3.5;
                            draw_rounded_rect(
                                buf,
                                slot.draw_x - aura_pad,
                                draw_y - aura_pad,
                                slot.size + aura_pad * 2.0,
                                slot.size + aura_pad * 2.0,
                                11.0,
                                active_hover_aura,
                            );
                        }

                        let cached = icons.get_or_load(item, rest_phys_px);
                        let dest_phys = slot.size * s;
                        if (dest_phys - cached.rest_size as f32).abs() < 0.45
                            && !cached.rest_pixels.is_empty()
                        {
                            buf.blend_icon_fast_premul(
                                (slot.draw_x * s).round() as i32,
                                (draw_y * s).round() as i32,
                                &cached.rest_pixels,
                                cached.rest_size,
                                cached.rest_size,
                                reveal,
                            );
                        } else if dest_phys <= 66.0 && cached.mip64_pixels.len() == 64 * 64 {
                            buf.blend_icon_scaled_premul(
                                slot.draw_x,
                                draw_y,
                                slot.size,
                                slot.size,
                                &cached.mip64_pixels,
                                64,
                                64,
                                reveal,
                            );
                        } else {
                            buf.blend_icon_scaled_premul(
                                slot.draw_x,
                                draw_y,
                                slot.size,
                                slot.size,
                                &cached.pixels,
                                cached.width,
                                cached.height,
                                reveal,
                            );
                        }
                    }

                    // Running indicator dot(s) anchored beneath slot
                    if !item.hwnds.is_empty() {
                        let cx = slot.draw_x + slot.size * 0.5;
                        let dot_cy = bar_y + bar_h - 4.8;
                        if item.windows.len() >= 2 {
                            if item.is_focused {
                                draw_rounded_rect(
                                    buf,
                                    cx - 7.5,
                                    dot_cy - 1.6,
                                    9.0,
                                    3.2,
                                    1.6,
                                    dot_col,
                                );
                                draw_circle(buf, cx + 5.5, dot_cy, 1.9, dot_col);
                            } else {
                                draw_circle(buf, cx - 3.6, dot_cy, 1.9, dot_col);
                                draw_circle(buf, cx + 3.6, dot_cy, 1.9, dot_col);
                            }
                        } else if item.is_focused {
                            draw_rounded_rect(
                                buf,
                                cx - 5.0,
                                dot_cy - 1.6,
                                10.0,
                                3.2,
                                1.6,
                                dot_col,
                            );
                        } else {
                            draw_circle(buf, cx, dot_cy, 2.1, dot_col);
                        }
                    }
                }
                DockHitTarget::StartButton => {
                    min_top_y = min_top_y.min(slot.draw_y);
                    if self.hovered_target == Some(DockHitTarget::StartButton) {
                        let aura_pad = 3.5;
                        draw_rounded_rect(
                            buf,
                            slot.draw_x - aura_pad,
                            slot.draw_y - aura_pad,
                            slot.size + aura_pad * 2.0,
                            slot.size + aura_pad * 2.0,
                            11.0,
                            active_hover_aura,
                        );
                    }
                    if let Some((hi, rest, rest_sz)) = start_cache.as_ref() {
                        if ((slot.size * s) - *rest_sz as f32).abs() < 0.45 && !rest.is_empty() {
                            buf.blend_icon_fast_premul(
                                (slot.draw_x * s).round() as i32,
                                (slot.draw_y * s).round() as i32,
                                rest,
                                *rest_sz,
                                *rest_sz,
                                reveal,
                            );
                        } else {
                            buf.blend_icon_scaled_premul(
                                slot.draw_x,
                                slot.draw_y,
                                slot.size,
                                slot.size,
                                hi,
                                128,
                                128,
                                reveal,
                            );
                        }
                    }
                }
            }
        }

        // Draw dragged pinned icon on top of all other items
        if let Some((i, dx, dy, sz)) = dragged_draw {
            if let Some(item) = self.items.get(i) {
                draw_soft_shadow(buf, dx, dy + 2.0, sz, sz, sz * 0.24, 10.0, 0.30 * reveal);
                let cached = icons.get_or_load(item, rest_phys_px);
                if sz * s <= 66.0 && cached.mip64_pixels.len() == 64 * 64 {
                    buf.blend_icon_scaled_premul(
                        dx,
                        dy,
                        sz,
                        sz,
                        &cached.mip64_pixels,
                        64,
                        64,
                        reveal,
                    );
                } else {
                    buf.blend_icon_scaled_premul(
                        dx,
                        dy,
                        sz,
                        sz,
                        &cached.pixels,
                        cached.width,
                        cached.height,
                        reveal,
                    );
                }
            }
        }

        // Crisp Hover Tooltip Pill above hovered slot (suppressed when hover window switcher is showing for it)
        if self.dragging_index.is_none() {
            if let Some(target) = self.hovered_target {
                let switcher_for_target = match target {
                    DockHitTarget::App(idx) => {
                        let open_id = crate::ui::dock_switcher::open_for_item_id();
                        self.items
                            .get(idx)
                            .and_then(|item| open_id.filter(|oid| oid == &item.id))
                            .is_some()
                    }
                    DockHitTarget::StartButton => false,
                };
                let tip_a = if switcher_for_target {
                    0.0
                } else {
                    (self.tooltip_alpha.current * reveal).clamp(0.0, 1.0)
                };
                if tip_a > 0.03 {
                    let slot_opt = layout.slots.iter().find(|s| s.target == target);
                    let label_opt = match target {
                        DockHitTarget::App(idx) => self.items.get(idx).map(|i| i.label.as_str()),
                        DockHitTarget::StartButton => Some("Start"),
                    };
                    if let (Some(slot), Some(label)) = (slot_opt, label_opt) {
                        let font_sz = 11.5;
                        let (tw, _) = text_renderer.measure_text(label, font_sz, true);
                        let tip_w = (tw + 20.0).clamp(48.0, 240.0);
                        let tip_h = 24.0;
                        let tip_x = (slot.draw_x + slot.size * 0.5 - tip_w * 0.5)
                            .clamp(8.0, log_w - tip_w - 8.0);
                        let tip_y = (slot.draw_y - tip_h - 8.0).clamp(2.0, bar_y - tip_h - 4.0);
                        min_top_y = min_top_y.min(tip_y);

                        let (tip_bg, tip_rim, tip_txt) = if dark_fg {
                            (
                                Color::rgba(248, 250, 255, 0.94 * tip_a),
                                Color::rgba(15, 23, 42, 0.16 * tip_a),
                                Color::rgba(18, 22, 28, 0.98 * tip_a),
                            )
                        } else {
                            (
                                Color::rgba(22, 24, 30, 0.92 * tip_a),
                                Color::rgba(255, 255, 255, 0.22 * tip_a),
                                Color::rgba(255, 255, 255, 0.98 * tip_a),
                            )
                        };
                        draw_rounded_rect(buf, tip_x, tip_y, tip_w, tip_h, tip_h * 0.5, tip_bg);
                        draw_rounded_rect_stroke(
                            buf,
                            tip_x,
                            tip_y,
                            tip_w,
                            tip_h,
                            tip_h * 0.5,
                            1.0,
                            tip_rim,
                        );
                        let max_lbl_w = tip_w - 16.0;
                        let draw_w = tw.min(max_lbl_w);
                        let tx = tip_x + (tip_w - draw_w) * 0.5;
                        let ty = tip_y + 15.8;
                        text_renderer.draw_text_truncated(
                            buf,
                            label,
                            tx,
                            ty,
                            font_sz,
                            max_lbl_w,
                            tip_txt,
                            true,
                        );
                    }
                }
            }
        }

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
            let extra_top = ((min_top_y - 6.0) * s).floor().clamp(0.0, buf.height as f32) as u32;
            d.1 = d.1.min(extra_top);
            d.3 = buf.height as u32;
        }
        let upload_dirty = match (self.prev_clear_rect, cur_dirty) {
            (Some(a), Some(b)) => Some(crate::window::gpu_backdrop::union_dirty_rect(a, b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        self.prev_clear_rect = cur_dirty;

        let is_hiding = self.reveal_spring.target <= 0.01 && !self.pointer_inside;
        let hit_rgn = if is_hiding && self.auto_hidden {
            let cx = phys_w_i / 2;
            Some((
                (cx - peek_half_phys).max(0),
                (phys_h_i - peek_h_phys).max(0),
                (cx + peek_half_phys).min(phys_w_i),
                phys_h_i,
            ))
        } else {
            let max_top = phys_h_i - peek_h_phys;
            let rgn_top = ((min_top_y - 6.0) * s).floor().clamp(0.0, max_top as f32) as i32;
            let mut rgn_left = ((bar_x - 10.0) * s).floor().clamp(0.0, phys_w_i as f32) as i32;
            let mut rgn_right =
                ((bar_x + bar_w + 10.0) * s).ceil().clamp(0.0, phys_w_i as f32) as i32;
            if self.auto_hidden && reveal < 0.35 {
                let cx = phys_w_i / 2;
                rgn_left = rgn_left.min((cx - peek_half_phys).max(0));
                rgn_right = rgn_right.max((cx + peek_half_phys).min(phys_w_i));
            }
            Some((rgn_left, rgn_top, rgn_right, phys_h_i))
        };

        DockRenderOutput {
            main_clip,
            target_clip: main_clip,
            hit_rgn,
            dirty_rect: upload_dirty,
            is_animating_geom: is_kinetic,
        }
    }
}

/// Renders an antialiased native Windows 11 Start button tile (glass backing + 4-pane blue emblem).
fn draw_windows_start_icon(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    size: f32,
    opacity: f32,
    dark_bg_contrast: bool,
) {
    if size < 8.0 || opacity <= 0.001 {
        return;
    }
    let tile_bg = if dark_bg_contrast {
        Color::rgba(255, 255, 255, 0.72 * opacity)
    } else {
        Color::rgba(255, 255, 255, 0.16 * opacity)
    };
    let tile_rim = if dark_bg_contrast {
        Color::rgba(15, 23, 42, 0.12 * opacity)
    } else {
        Color::rgba(255, 255, 255, 0.24 * opacity)
    };
    let pad = size * 0.08;
    let tx = x + pad;
    let ty = y + pad;
    let ts = size - pad * 2.0;
    let r = (ts * 0.24).clamp(4.0, 12.0);
    draw_rounded_rect(buf, tx, ty, ts, ts, r, tile_bg);
    draw_rounded_rect_stroke(buf, tx, ty, ts, ts, r, 1.0, tile_rim);

    let grid_pad = ts * 0.24;
    let gx = tx + grid_pad;
    let gy = ty + grid_pad;
    let gs = ts - grid_pad * 2.0;
    let gap = (gs * 0.09).max(1.4);
    let pane = (gs - gap) * 0.5;
    let s = buf.scale;
    let gx_s = gx * s;
    let gy_s = gy * s;
    let gs_s = gs * s;
    let pane_s = pane * s;
    let gap_s = gap * s;
    let min_x = (gx_s - s).floor().max(0.0) as usize;
    let max_x = (gx_s + gs_s + s).ceil().min(buf.width as f32) as usize;
    let min_y = (gy_s - s).floor().max(0.0) as usize;
    let max_y = (gy_s + gs_s + s).ceil().min(buf.height as f32) as usize;

    let panes = [
        (gx_s, gy_s),
        (gx_s + pane_s + gap_s, gy_s),
        (gx_s, gy_s + pane_s + gap_s),
        (gx_s + pane_s + gap_s, gy_s + pane_s + gap_s),
    ];

    for py in min_y..max_y {
        let pyf = py as f32 + 0.5;
        let vt = ((pyf - gy_s) / gs_s).clamp(0.0, 1.0);
        for px in min_x..max_x {
            let pxf = px as f32 + 0.5;
            let ht = ((pxf - gx_s) / gs_s).clamp(0.0, 1.0);
            let mut max_cov = 0.0f32;
            for (px0, py0) in panes {
                let d = rounded_rect_sdf(pxf, pyf, px0, py0, pane_s, pane_s, (pane_s * 0.14).max(1.0));
                max_cov = max_cov.max((0.5 - d).clamp(0.0, 1.0));
            }
            if max_cov > 0.01 {
                // Fluent Windows 11 cyan-to-azure gradient (#67D3FF -> #0078D4)
                let grad = (ht + vt) * 0.5;
                let r_c = (103.0 + (0.0 - 103.0) * grad).round() as u8;
                let g_c = (211.0 + (120.0 - 211.0) * grad).round() as u8;
                let b_c = (255.0 + (212.0 - 255.0) * grad).round() as u8;
                buf.blend_pixel(px, py, r_c, g_c, b_c, max_cov * opacity);
            }
        }
    }
}

/// Computes horizontal Dock layout for far-left Start button + app items with macOS magnification.
#[allow(dead_code)]
pub fn compute_dock_layout(
    items: &[DockItem],
    base_icon_px: f32,
    magnification: bool,
    hover_x: Option<f32>,
    hover_blend: f32,
    bar_y: f32,
    override_scales: Option<&[f32]>,
) -> (DockLayoutSnapshot, Vec<f32>) {
    compute_dock_layout_for_width(
        items,
        base_icon_px,
        magnification,
        hover_x,
        hover_blend,
        bar_y,
        override_scales,
        DOCK_CANVAS_W as f32,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn compute_dock_layout_for_width(
    items: &[DockItem],
    base_icon_px: f32,
    magnification: bool,
    hover_x: Option<f32>,
    hover_blend: f32,
    bar_y: f32,
    override_scales: Option<&[f32]>,
    logical_canvas_w: f32,
) -> (DockLayoutSnapshot, Vec<f32>) {
    let total_slots = items.len() + 1; // far-left Start button + apps
    let max_fit_base =
        ((logical_canvas_w - BAR_PAD_X * 2.0 - 56.0) / total_slots as f32) - BASE_GAP;
    let base = base_icon_px.min(max_fit_base.max(24.0));

    let mut sep_before = vec![false; total_slots];
    if !items.is_empty() {
        sep_before[1] = true; // Clean glass divider right after far-left Start button
    }
    let mut saw_pinned = false;
    let mut inserted_run_sep = false;
    for (i, item) in items.iter().enumerate() {
        match item.kind {
            DockItemKind::Pinned => saw_pinned = true,
            DockItemKind::Running if saw_pinned && !inserted_run_sep => {
                sep_before[i + 1] = true;
                inserted_run_sep = true;
            }
            DockItemKind::Running => {}
        }
    }

    let sep_count = sep_before.iter().filter(|&&b| b).count() as f32;
    let rest_w = total_slots as f32 * base
        + (total_slots.saturating_sub(1)) as f32 * BASE_GAP
        + sep_count * SEP_GAP_TOTAL;
    let rest_start_x = (logical_canvas_w - rest_w) * 0.5;

    let mut rest_centers = Vec::with_capacity(total_slots);
    let mut cursor = rest_start_x;
    for i in 0..total_slots {
        if sep_before[i] {
            cursor += SEP_GAP_TOTAL;
        }
        rest_centers.push(cursor + base * 0.5);
        cursor += base + BASE_GAP;
    }

    let max_scale = if magnification { MAX_SCALE_FACTOR } else { 1.0 };
    let mut target_scales = Vec::with_capacity(total_slots);
    let mut draw_scales = Vec::with_capacity(total_slots);
    for (i, &rcx) in rest_centers.iter().enumerate() {
        let tscale = if let Some(hx) = hover_x {
            let d = (hx - rcx).abs();
            if d < MAGNIFY_RADIUS_PX {
                let bell = 0.5 * (1.0 + (std::f32::consts::PI * d / MAGNIFY_RADIUS_PX).cos());
                1.0 + (max_scale - 1.0) * bell * hover_blend.clamp(0.0, 1.0)
            } else {
                1.0
            }
        } else {
            1.0
        };
        target_scales.push(tscale);
        let eff = override_scales
            .and_then(|s| s.get(i).copied())
            .unwrap_or(tscale);
        draw_scales.push(eff);
    }

    let content_w: f32 = draw_scales.iter().map(|&s| base * s).sum::<f32>()
        + (total_slots.saturating_sub(1)) as f32 * BASE_GAP
        + sep_count * SEP_GAP_TOTAL;
    let bar_w = (content_w + BAR_PAD_X * 2.0).min((logical_canvas_w - 16.0).max(80.0));
    let bar_x = (logical_canvas_w - bar_w) * 0.5;
    let icon_baseline_bottom = bar_y + BAR_BASE_H - 9.0;

    let mut slots = Vec::with_capacity(total_slots);
    let mut x = bar_x + BAR_PAD_X;
    for i in 0..total_slots {
        let sep_x = if sep_before[i] {
            let sx = x + 3.0;
            x += SEP_GAP_TOTAL;
            sx
        } else {
            0.0
        };
        let size = base * draw_scales[i];
        let draw_y = icon_baseline_bottom - size;
        let hit_left = if sep_before[i] {
            x - SEP_GAP_TOTAL * 0.5
        } else {
            x - BASE_GAP * 0.5
        };
        let hit_right = x + size + BASE_GAP * 0.5;
        let target = if i == 0 {
            DockHitTarget::StartButton
        } else {
            DockHitTarget::App(i - 1)
        };

        slots.push(DockSlotLayout {
            target,
            has_separator_before: sep_before[i],
            separator_x: sep_x,
            base_center_x: rest_centers[i],
            draw_x: x,
            draw_y,
            size,
            hit_left,
            hit_right,
        });
        x += size + BASE_GAP;
    }

    (
        DockLayoutSnapshot {
            bar_x,
            bar_y,
            bar_w,
            bar_h: BAR_BASE_H,
            slots,
        },
        target_scales,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_item(id: &str, kind: DockItemKind, pin_idx: Option<usize>) -> DockItem {
        DockItem {
            id: id.to_string(),
            label: id.to_string(),
            kind,
            pinned_index: pin_idx,
            target_path: format!("Apps\\{}.exe", id),
            resolved_exe: format!("apps\\{}.exe", id),
            args: String::new(),
            icon_key: id.to_string(),
            icon_path: String::new(),
            icon_index: 0,
            hwnds: if kind == DockItemKind::Running {
                vec![1]
            } else {
                Vec::new()
            },
            windows: if kind == DockItemKind::Running {
                vec![crate::system::dock::DockWindowEntry {
                    hwnd: 1,
                    title: id.to_string(),
                    is_active: false,
                    is_minimized: false,
                }]
            } else {
                Vec::new()
            },
            is_focused: false,
        }
    }

    #[test]
    fn test_dock_magnification_and_layout() {
        let items = vec![
            mk_item("a", DockItemKind::Pinned, Some(0)),
            mk_item("b", DockItemKind::Pinned, Some(1)),
            mk_item("c", DockItemKind::Pinned, Some(2)),
            mk_item("d", DockItemKind::Running, None),
            mk_item("e", DockItemKind::Running, None),
        ];

        let (rest, _) = compute_dock_layout(&items, 42.0, true, None, 0.0, 60.0, None);
        // 1 far-left Start button slot + 5 app slots
        assert_eq!(rest.slots.len(), 6);
        assert_eq!(rest.slots[0].target, DockHitTarget::StartButton);
        assert!(!rest.slots[0].has_separator_before);
        assert_eq!(rest.slots[1].target, DockHitTarget::App(0));
        assert!(rest.slots[1].has_separator_before);
        assert!(rest.slots[0].draw_x < rest.slots[1].draw_x);
        assert!(!rest.slots[3].has_separator_before);
        assert!(rest.slots[4].has_separator_before);

        // Hover directly over center app "c" (slot index 3)
        let center_x = rest.slots[3].base_center_x;
        let (hovered, _) = compute_dock_layout(&items, 42.0, true, Some(center_x), 1.0, 60.0, None);
        assert!(hovered.bar_w > rest.bar_w);
        assert!(hovered.slots[3].size > hovered.slots[2].size);
        assert!(hovered.slots[2].size > hovered.slots[1].size);
        assert!((hovered.slots[3].size - 42.0 * MAX_SCALE_FACTOR).abs() < 0.25);

        // Stationary hover deduplication & bottom-edge continuity check
        let mut ui_state = DockUiState::new(true, 42);
        let mut cfg = DockConfig::default();
        cfg.smart_autohide = true;
        cfg.pinned_apps = items[..3]
            .iter()
            .map(|i| crate::system::dock::PinnedDockApp {
                name: i.label.clone(),
                target_path: i.target_path.clone(),
                resolved_exe: i.resolved_exe.clone(),
                args: String::new(),
                icon_path: String::new(),
                icon_index: 0,
            })
            .collect();
        ui_state.sync_items(items, 42.0, true);
        ui_state.last_layout = Some(rest.clone());
        assert!(ui_state.set_pointer_hover(Some(center_x), Some(DOCK_CANVAS_H as f32 - 2.0), &cfg));
        assert!(!ui_state.set_pointer_hover(Some(center_x), Some(DOCK_CANVAS_H as f32 - 2.0), &cfg));
        // Vertical movement and <2px jitter over the same icon slot must produce 0 redraws
        assert!(!ui_state.set_pointer_hover(Some(center_x + 1.0), Some(DOCK_CANVAS_H as f32 - 20.0), &cfg));
    }

    #[test]
    fn test_dock_drag_never_activates_and_reorders_cleanly() {
        let items = vec![
            mk_item("a", DockItemKind::Pinned, Some(0)),
            mk_item("b", DockItemKind::Pinned, Some(1)),
            mk_item("c", DockItemKind::Pinned, Some(2)),
        ];
        let mut cfg = DockConfig::default();
        cfg.pinned_apps = items
            .iter()
            .map(|i| crate::system::dock::PinnedDockApp {
                name: i.label.clone(),
                target_path: i.target_path.clone(),
                resolved_exe: i.resolved_exe.clone(),
                args: String::new(),
                icon_path: String::new(),
                icon_index: 0,
            })
            .collect();
        let (rest, _) = compute_dock_layout(&items, 42.0, true, None, 0.0, 60.0, None);
        let mut ui_state = DockUiState::new(true, 42);
        ui_state.sync_items(items, 42.0, true);
        ui_state.last_layout = Some(rest.clone());

        // Case 1: Drag pinned app 0 past pinned app 1's center -> CommittedDrag, never ActivateItem
        let app0_x = rest.slots[1].draw_x + 12.0;
        let app1_past_mid = rest.slots[2].base_center_x + 8.0;
        assert!(ui_state.begin_pointer_down(app0_x, 80.0));
        let (dirty, reordered) = ui_state.update_pointer_move(app1_past_mid, 80.0, &mut cfg);
        assert!(dirty);
        assert!(reordered);
        assert_eq!(cfg.pinned_apps[0].name, "b");
        assert_eq!(cfg.pinned_apps[1].name, "a");
        assert_eq!(
            ui_state.end_pointer_up(app1_past_mid, 80.0),
            DockReleaseAction::CommittedDrag
        );

        // Case 2: Drag >= 6px without crossing neighbor center -> None (NEVER ActivateItem)
        let small_drag_x = app0_x + 9.0;
        assert!(ui_state.begin_pointer_down(app0_x, 80.0));
        let (dirty2, reordered2) = ui_state.update_pointer_move(small_drag_x, 80.0, &mut cfg);
        assert!(dirty2);
        assert!(!reordered2);
        assert_eq!(
            ui_state.end_pointer_up(small_drag_x, 80.0),
            DockReleaseAction::None
        );

        // Case 3: Pure click (< 6px motion) -> ActivateItem(0)
        assert!(ui_state.begin_pointer_down(app0_x, 80.0));
        assert_eq!(
            ui_state.end_pointer_up(app0_x + 1.0, 80.0),
            DockReleaseAction::ActivateItem(0)
        );
    }

    #[test]
    fn test_dock_autohide_settles_quickly_with_tight_peek_rgn() {
        let items = vec![
            mk_item("a", DockItemKind::Pinned, Some(0)),
            mk_item("b", DockItemKind::Pinned, Some(1)),
        ];
        let cfg = DockConfig::default();
        let mut ui_state = DockUiState::new(true, 42);
        ui_state.sync_items(items, 42.0, true);

        ui_state.set_auto_hidden(true);
        for _ in 0..30 {
            ui_state.step_physics(1.0 / 60.0, &cfg);
        }
        assert_eq!(ui_state.reveal_spring.current, 0.0);
        assert!(!ui_state.is_kinetic());

        let mut buf = PixelBuffer::new(DOCK_CANVAS_W, DOCK_CANVAS_H);
        let mut icons = DockIconCache::new();
        let tr = TextRenderer::new();
        let out = ui_state.render_frame(&mut buf, &mut icons, &tr, &cfg, 0, 0, true, 0.0, false);
        assert!(out.main_clip.is_none());
        assert!(!out.is_animating_geom);
        let rgn = out.hit_rgn.expect("peek strip hit region expected");
        assert_eq!(rgn.3 - rgn.1, DOCK_PEEK_STRIP_H);
    }
}
