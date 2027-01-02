//! Shared glass surface helpers and layout output types for Dock, Tray, Context Menu, and Switcher.

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};

use crate::render::{
    BackdropBlur, PixelBuffer, draw_floating_pill_liquid_glass_gpu_overlay,
    draw_floating_pill_liquid_glass_with_backdrop, draw_soft_shadow,
};
use crate::window::BackdropClipShape;

/// Common render output returned by floating bar shells (Dock and System Tray).
pub struct BarRenderOutput {
    pub main_clip: Option<(BackdropClipShape, f32)>,
    pub target_clip: Option<(BackdropClipShape, f32)>,
    pub hit_rgn: Option<(i32, i32, i32, i32)>,
    pub dirty_rect: Option<(u32, u32, u32, u32)>,
    pub is_animating_geom: bool,
}

/// Renders a floating pill glass surface using either the GPU HostBackdropBlur overlay or
/// the CPU optical-blur fallback with soft drop shadow.
#[allow(clippy::too_many_arguments)]
pub fn draw_glass_pill(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    opacity: f32,
    theme_progress: f32,
    shadow_y_offset: f32,
    shadow_blur: f32,
    shadow_opacity: f32,
    has_gpu_backdrop: bool,
    backdrop: &BackdropBlur,
) {
    if has_gpu_backdrop {
        draw_floating_pill_liquid_glass_gpu_overlay(buf, x, y, w, h, r, opacity, theme_progress);
    } else {
        draw_soft_shadow(
            buf,
            x,
            y + shadow_y_offset,
            w,
            h,
            r,
            shadow_blur,
            shadow_opacity * opacity,
        );
        draw_floating_pill_liquid_glass_with_backdrop(
            buf,
            x,
            y,
            w,
            h,
            r,
            opacity,
            theme_progress,
            backdrop,
        );
    }
}

/// Returns the full monitor rectangle containing `pt`.
pub fn query_monitor_rect(pt: POINT) -> RECT {
    // SAFETY: Standard Win32 monitor query using properly initialized `MONITORINFO`.
    unsafe {
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !hmon.is_invalid() {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                return mi.rcMonitor;
            }
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}
