//! Non-Activating Apple Liquid Glass Hover Window Switcher for Dock Multi-Window / Multi-Profile Apps
//! Renders crisp clickable window cards (status dot + title + close button) with 0% idle overhead.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClientRect, LoadCursorW, PostMessageW, SetCursor, HTCLIENT, HTTRANSPARENT,
    IDC_ARROW, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_NCHITTEST, WM_PAINT, WM_SETCURSOR,
};

use crate::render::{
    draw_circle, draw_floating_pill_liquid_glass_gpu_overlay,
    draw_floating_pill_liquid_glass_with_backdrop, draw_rounded_rect, draw_rounded_rect_stroke,
    draw_soft_shadow, BackdropBlur, Color, PixelBuffer, TextRenderer,
};
use crate::system::display::{get_scale_for_point, UiScalePref};
use crate::system::dock::DockWindowEntry;
use crate::window::{BackdropClipShape, GpuSharedContext, GpuWindowMode, Win32LayeredWindow};

pub const WM_APP_DOCK_SWITCHER_ACTIVATE: u32 = 0x8029;
pub const WM_APP_DOCK_SWITCHER_CLOSE_WIN: u32 = 0x802A;
pub const WM_APP_DOCK_SWITCHER_LEAVE: u32 = 0x802B;

const WM_MOUSELEAVE: u32 = 0x02A3;
const MA_NOACTIVATE: isize = 3;

const SHADOW_PAD: i32 = 10;
const CARD_MIN_W: f32 = 280.0;
const CARD_MAX_W: f32 = 380.0;
const CARD_PAD_Y: f32 = 8.0;
const HEADER_H: f32 = 28.0;
const ROW_H: f32 = 38.0;
const CARD_RADIUS: f32 = 14.0;
const MAX_VISIBLE_ROWS: usize = 8;
const MONITOR_MARGIN: i32 = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherRowRect {
    pub index: usize,
    pub y_top: f32,
    pub y_bottom: f32,
    pub close_cx: f32,
    pub close_cy: f32,
    pub close_r: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherLayout {
    pub card_w: f32,
    pub card_h: f32,
    pub canvas_w: usize,
    pub canvas_h: usize,
    pub rows: Vec<SwitcherRowRect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitcherHit {
    Row(usize),
    Close(usize),
}

struct SwitcherSession {
    island_hwnd: isize,
    item_id: String,
    app_label: String,
    anchor_cx: i32,
    anchor_bottom_y: i32,
    scale: f32,
    windows: Vec<DockWindowEntry>,
    app_icon: Option<(Vec<u32>, usize, usize)>,
    layout: SwitcherLayout,
    card_screen_rect: RECT,
    bridge_screen_rect: RECT,
    window: Win32LayeredWindow,
    pixel_buffer: PixelBuffer,
    backdrop: BackdropBlur,
    bg_lum: f32,
    theme_progress: f32,
    text_renderer: Arc<TextRenderer>,
    hovered: Option<SwitcherHit>,
    tracking_mouse: bool,
}

static SWITCHER: Mutex<Option<SwitcherSession>> = Mutex::new(None);
static SWITCHER_HWND: AtomicIsize = AtomicIsize::new(0);
static SWITCHER_POINTER_INSIDE: AtomicBool = AtomicBool::new(false);
static SWITCHER_SCALE_X100: AtomicU32 = AtomicU32::new(100);

pub fn is_open() -> bool {
    SWITCHER_HWND.load(Ordering::Acquire) != 0
}

pub fn is_pointer_inside() -> bool {
    is_open() && SWITCHER_POINTER_INSIDE.load(Ordering::Acquire)
}

pub fn is_cursor_inside_card_or_bridge(pt: POINT) -> bool {
    if !is_open() {
        return false;
    }
    let Ok(guard) = SWITCHER.lock() else {
        return false;
    };
    let Some(sess) = guard.as_ref() else {
        return false;
    };
    let pad = (6.0 * sess.scale).round() as i32;
    let in_card = pt.x >= sess.card_screen_rect.left - pad
        && pt.x <= sess.card_screen_rect.right + pad
        && pt.y >= sess.card_screen_rect.top - pad
        && pt.y <= sess.card_screen_rect.bottom + pad;
    let in_bridge = pt.x >= sess.bridge_screen_rect.left
        && pt.x <= sess.bridge_screen_rect.right
        && pt.y >= sess.bridge_screen_rect.top
        && pt.y <= sess.bridge_screen_rect.bottom;
    in_card || in_bridge
}

pub fn open_for_item_id() -> Option<String> {
    if !is_open() {
        return None;
    }
    SWITCHER
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.item_id.clone()))
}

pub fn close() {
    SWITCHER_HWND.store(0, Ordering::Release);
    SWITCHER_POINTER_INSIDE.store(false, Ordering::Release);
    let sess = SWITCHER.lock().ok().and_then(|mut g| g.take());
    drop(sess);
}

pub fn compute_switcher_layout(
    app_label: &str,
    windows: &[DockWindowEntry],
    text_renderer: &TextRenderer,
) -> SwitcherLayout {
    let shown = windows.len().min(MAX_VISIBLE_ROWS).max(1);
    let badge_txt = if windows.len() == 1 {
        "1 window".to_string()
    } else {
        format!("{} windows", windows.len())
    };
    let (lbl_w, _) = text_renderer.measure_text(app_label, 11.5, true);
    let (badge_w, _) = text_renderer.measure_text(&badge_txt, 9.5, true);
    let mut max_row_w = lbl_w + badge_w + 56.0;
    for w in windows.iter().take(shown) {
        let title = if w.title.is_empty() {
            app_label
        } else {
            w.title.as_str()
        };
        let (tw, _) = text_renderer.measure_text(title, 12.5, true);
        max_row_w = max_row_w.max(tw + 32.0 + 40.0);
    }
    let card_w = max_row_w.clamp(CARD_MIN_W, CARD_MAX_W).ceil();
    let card_h = (CARD_PAD_Y * 2.0 + HEADER_H + 6.0 + shown as f32 * ROW_H).ceil();

    let mut rows = Vec::with_capacity(shown);
    let mut y = CARD_PAD_Y + HEADER_H + 6.0;
    let close_cx = card_w - 20.0;
    for idx in 0..shown {
        rows.push(SwitcherRowRect {
            index: idx,
            y_top: y,
            y_bottom: y + ROW_H,
            close_cx,
            close_cy: y + ROW_H * 0.5,
            close_r: 9.5,
        });
        y += ROW_H;
    }

    SwitcherLayout {
        card_w,
        card_h,
        canvas_w: card_w as usize + (SHADOW_PAD * 2) as usize,
        canvas_h: card_h as usize + (SHADOW_PAD * 2) as usize,
        rows,
    }
}

#[allow(dead_code)]
pub fn place_switcher_card(
    anchor_cx: i32,
    anchor_bottom_y: i32,
    card_w: i32,
    card_h: i32,
    mon_rect: RECT,
) -> (i32, i32) {
    place_switcher_card_with_gap(anchor_cx, anchor_bottom_y, card_w, card_h, 10, mon_rect)
}

pub fn place_switcher_card_with_gap(
    anchor_cx: i32,
    anchor_bottom_y: i32,
    card_w: i32,
    card_h: i32,
    gap: i32,
    mon_rect: RECT,
) -> (i32, i32) {
    let min_x = mon_rect.left + MONITOR_MARGIN;
    let max_x = (mon_rect.right - card_w - MONITOR_MARGIN).max(min_x);
    let x = (anchor_cx - card_w / 2).clamp(min_x, max_x);

    let min_y = mon_rect.top + MONITOR_MARGIN;
    let max_y = (mon_rect.bottom - card_h - MONITOR_MARGIN).max(min_y);
    let y = (anchor_bottom_y - card_h - gap).clamp(min_y, max_y);
    (x, y)
}

pub fn hit_test_switcher(layout: &SwitcherLayout, lx: f32, ly: f32) -> Option<SwitcherHit> {
    let pad = SHADOW_PAD as f32;
    let cx = lx - pad;
    let cy = ly - pad;
    if cx < 0.0 || cx > layout.card_w || cy < 0.0 || cy > layout.card_h {
        return None;
    }
    for row in &layout.rows {
        if cy >= row.y_top && cy < row.y_bottom {
            let dx = cx - row.close_cx;
            let dy = cy - row.close_cy;
            if dx * dx + dy * dy <= (row.close_r + 3.0) * (row.close_r + 3.0) {
                return Some(SwitcherHit::Close(row.index));
            }
            return Some(SwitcherHit::Row(row.index));
        }
    }
    None
}

fn query_monitor_rect(pt: POINT) -> RECT {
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

fn draw_aa_segment(
    buf: &mut PixelBuffer,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    half_w: f32,
    color: Color,
) {
    let s = buf.scale;
    let x0 = x0 * s;
    let y0 = y0 * s;
    let x1 = x1 * s;
    let y1 = y1 * s;
    let half_w = half_w * s;
    let pad = half_w + 1.5;
    let min_x = (x0.min(x1) - pad).floor().max(0.0) as usize;
    let max_x = (x0.max(x1) + pad).ceil().min(buf.width as f32) as usize;
    let min_y = (y0.min(y1) - pad).floor().max(0.0) as usize;
    let max_y = (y0.max(y1) + pad).ceil().min(buf.height as f32) as usize;
    let vx = x1 - x0;
    let vy = y1 - y0;
    let len_sq = (vx * vx + vy * vy).max(1e-6);
    for py in min_y..max_y {
        let pyf = py as f32 + 0.5;
        for px in min_x..max_x {
            let pxf = px as f32 + 0.5;
            let wx = pxf - x0;
            let wy = pyf - y0;
            let t = ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0);
            let dist = (wx - vx * t).hypot(wy - vy * t) - half_w;
            if dist < 0.75 {
                let cov = (0.75 - dist).clamp(0.0, 1.0);
                buf.blend_pixel(px, py, color.r, color.g, color.b, color.a * cov);
            }
        }
    }
}

fn render_switcher(sess: &mut SwitcherSession) {
    let has_gpu = sess.window.has_gpu_backdrop();
    let pad = SHADOW_PAD as f32;
    let card_w = sess.layout.card_w;
    let card_h = sess.layout.card_h;
    let s = sess.scale;

    sess.pixel_buffer.clear();
    if has_gpu {
        draw_floating_pill_liquid_glass_gpu_overlay(
            &mut sess.pixel_buffer,
            pad,
            pad,
            card_w,
            card_h,
            CARD_RADIUS,
            1.0,
            sess.theme_progress,
        );
    } else {
        draw_soft_shadow(
            &mut sess.pixel_buffer,
            pad,
            pad + 2.0,
            card_w,
            card_h,
            CARD_RADIUS,
            10.0,
            0.30,
        );
        draw_floating_pill_liquid_glass_with_backdrop(
            &mut sess.pixel_buffer,
            pad,
            pad,
            card_w,
            card_h,
            CARD_RADIUS,
            1.0,
            sess.theme_progress,
            &sess.backdrop,
        );
    }

    let bg_bright = sess.bg_lum > 135.0;
    let is_light_theme = sess.theme_progress < 0.5;
    let (
        wash_col,
        rim_col,
        fg_primary,
        fg_secondary,
        badge_bg,
        sep_col,
        active_row_bg,
        active_row_rim,
        row_hover_bg,
        close_idle_bg,
        close_idle_x,
        close_hover_bg,
    ) = if is_light_theme {
        if bg_bright {
            (
                Color::rgba(248, 250, 255, 0.74),
                Color::rgba(15, 23, 42, 0.16),
                Color::rgba(15, 20, 30, 0.98),
                Color::rgba(51, 65, 85, 0.88),
                Color::rgba(15, 23, 42, 0.08),
                Color::rgba(15, 23, 42, 0.14),
                Color::rgba(14, 116, 214, 0.12),
                Color::rgba(14, 116, 214, 0.28),
                Color::rgba(15, 23, 42, 0.09),
                Color::rgba(15, 23, 42, 0.07),
                Color::rgba(51, 65, 85, 0.62),
                Color::rgba(239, 68, 68, 0.94),
            )
        } else {
            (
                Color::rgba(18, 22, 32, 0.74),
                Color::rgba(255, 255, 255, 0.22),
                Color::rgba(255, 255, 255, 0.98),
                Color::rgba(215, 224, 238, 0.88),
                Color::rgba(255, 255, 255, 0.12),
                Color::rgba(255, 255, 255, 0.16),
                Color::rgba(56, 189, 248, 0.16),
                Color::rgba(56, 189, 248, 0.34),
                Color::rgba(255, 255, 255, 0.14),
                Color::rgba(255, 255, 255, 0.08),
                Color::rgba(226, 232, 240, 0.65),
                Color::rgba(239, 68, 68, 0.94),
            )
        }
    } else {
        (
            Color::rgba(14, 16, 24, if bg_bright { 0.82 } else { 0.74 }),
            Color::rgba(255, 255, 255, 0.22),
            Color::rgba(255, 255, 255, 0.98),
            Color::rgba(215, 224, 238, 0.88),
            Color::rgba(255, 255, 255, 0.12),
            Color::rgba(255, 255, 255, 0.16),
            Color::rgba(56, 189, 248, 0.17),
            Color::rgba(56, 189, 248, 0.35),
            Color::rgba(255, 255, 255, 0.14),
            Color::rgba(255, 255, 255, 0.08),
            Color::rgba(226, 232, 240, 0.65),
            Color::rgba(239, 68, 68, 0.94),
        )
    };

    // High-legibility frosted wash & crisp specular border
    draw_rounded_rect(
        &mut sess.pixel_buffer,
        pad,
        pad,
        card_w,
        card_h,
        CARD_RADIUS,
        wash_col,
    );
    draw_rounded_rect_stroke(
        &mut sess.pixel_buffer,
        pad,
        pad,
        card_w,
        card_h,
        CARD_RADIUS,
        1.0,
        rim_col,
    );

    // Header: mini app icon + bold app label + window count badge
    let hdr_top = pad + CARD_PAD_Y;
    let badge_txt = if sess.windows.len() == 1 {
        "1 window".to_string()
    } else {
        format!("{} windows", sess.windows.len())
    };
    let (bw, _) = sess.text_renderer.measure_text(&badge_txt, 9.5, true);
    let badge_pill_w = bw + 14.0;
    let badge_pill_h = 18.0;
    let badge_x = pad + card_w - 12.0 - badge_pill_w;
    let badge_y = hdr_top + 4.0;
    draw_rounded_rect(
        &mut sess.pixel_buffer,
        badge_x,
        badge_y,
        badge_pill_w,
        badge_pill_h,
        badge_pill_h * 0.5,
        badge_bg,
    );
    sess.text_renderer.draw_text(
        &mut sess.pixel_buffer,
        &badge_txt,
        badge_x + 7.0,
        badge_y + 12.3,
        9.5,
        fg_secondary,
        true,
    );

    let mut hdr_text_x = pad + 12.0;
    if let Some((ref px, iw, ih)) = sess.app_icon {
        if iw > 0 && ih > 0 && px.len() >= iw * ih {
            sess.pixel_buffer.blend_icon_scaled_premul(
                pad + 12.0,
                hdr_top + 5.0,
                16.0,
                16.0,
                px,
                iw,
                ih,
                1.0,
            );
            hdr_text_x = pad + 34.0;
        }
    }
    let max_hdr_w = (badge_x - hdr_text_x - 8.0).max(40.0);
    sess.text_renderer.draw_text_truncated(
        &mut sess.pixel_buffer,
        &sess.app_label,
        hdr_text_x,
        hdr_top + 17.0,
        11.5,
        max_hdr_w,
        fg_primary,
        true,
    );

    let div_y = pad + CARD_PAD_Y + HEADER_H + 1.5;
    draw_rounded_rect(
        &mut sess.pixel_buffer,
        pad + 10.0,
        div_y,
        card_w - 20.0,
        1.0,
        0.5,
        sep_col,
    );

    let shown = sess.layout.rows.len().min(sess.windows.len());
    for i in 0..shown {
        let row = &sess.layout.rows[i];
        let win = &sess.windows[i];
        let r_top = pad + row.y_top;
        let is_row_hov = matches!(
            sess.hovered,
            Some(SwitcherHit::Row(idx)) | Some(SwitcherHit::Close(idx)) if idx == i
        );
        let is_close_hov = matches!(sess.hovered, Some(SwitcherHit::Close(idx)) if idx == i);

        if is_row_hov {
            draw_rounded_rect(
                &mut sess.pixel_buffer,
                pad + 6.0,
                r_top + 2.0,
                card_w - 12.0,
                ROW_H - 4.0,
                9.0,
                row_hover_bg,
            );
            draw_rounded_rect_stroke(
                &mut sess.pixel_buffer,
                pad + 6.0,
                r_top + 2.0,
                card_w - 12.0,
                ROW_H - 4.0,
                9.0,
                0.75,
                rim_col,
            );
        } else if win.is_active {
            draw_rounded_rect(
                &mut sess.pixel_buffer,
                pad + 6.0,
                r_top + 2.0,
                card_w - 12.0,
                ROW_H - 4.0,
                9.0,
                active_row_bg,
            );
            draw_rounded_rect_stroke(
                &mut sess.pixel_buffer,
                pad + 6.0,
                r_top + 2.0,
                card_w - 12.0,
                ROW_H - 4.0,
                9.0,
                0.75,
                active_row_rim,
            );
        }

        // Active / background / minimized status indicator
        let dot_cx = pad + 18.0;
        let dot_cy = r_top + ROW_H * 0.5;
        if win.is_active {
            draw_circle(
                &mut sess.pixel_buffer,
                dot_cx,
                dot_cy,
                3.8,
                Color::rgba(56, 189, 248, 0.98),
            );
        } else if win.is_minimized {
            draw_rounded_rect(
                &mut sess.pixel_buffer,
                dot_cx - 3.5,
                dot_cy - 1.1,
                7.0,
                2.2,
                1.1,
                fg_secondary,
            );
        } else {
            draw_circle(&mut sess.pixel_buffer, dot_cx, dot_cy, 3.0, fg_secondary);
        }

        let title = if win.title.is_empty() {
            sess.app_label.as_str()
        } else {
            win.title.as_str()
        };
        let max_title_w = (card_w - 30.0 - 40.0).max(40.0);
        sess.text_renderer.draw_text_truncated(
            &mut sess.pixel_buffer,
            title,
            pad + 30.0,
            r_top + 23.2,
            12.5,
            max_title_w,
            fg_primary,
            win.is_active || is_row_hov,
        );

        let ccx = pad + row.close_cx;
        let ccy = pad + row.close_cy;
        if is_close_hov {
            draw_circle(&mut sess.pixel_buffer, ccx, ccy, 9.0, close_hover_bg);
        } else {
            draw_circle(&mut sess.pixel_buffer, ccx, ccy, 9.0, close_idle_bg);
        }
        let x_col = if is_close_hov {
            Color::WHITE
        } else if is_row_hov {
            fg_primary
        } else {
            close_idle_x
        };
        draw_aa_segment(
            &mut sess.pixel_buffer,
            ccx - 3.0,
            ccy - 3.0,
            ccx + 3.0,
            ccy + 3.0,
            0.85,
            x_col,
        );
        draw_aa_segment(
            &mut sess.pixel_buffer,
            ccx - 3.0,
            ccy + 3.0,
            ccx + 3.0,
            ccy - 3.0,
            0.85,
            x_col,
        );
    }

    if has_gpu {
        let clip = Some((
            BackdropClipShape::FloatingPill {
                x: pad,
                y: pad,
                w: card_w,
                h: card_h,
                r: CARD_RADIUS,
            }
            .scaled(s),
            1.0,
        ));
        let full_rgn = Some((0, 0, sess.window.width as i32, sess.window.height as i32));
        sess.window
            .update_gpu_backdrop_shapes_with_rgn(clip, None, clip, false, Some(full_rgn));
    }
    sess.window
        .update_layered_surface(&sess.pixel_buffer.data, None);
}

#[allow(dead_code, clippy::too_many_arguments)]
pub fn open_or_update(
    island_hwnd: HWND,
    item_id: String,
    app_label: String,
    anchor_cx: i32,
    anchor_bottom_y: i32,
    windows: Vec<DockWindowEntry>,
    theme_progress: f32,
    shared_gpu: Option<GpuSharedContext>,
    text_renderer: Arc<TextRenderer>,
) -> bool {
    open_or_update_with_assets(
        island_hwnd,
        item_id,
        app_label,
        anchor_cx,
        anchor_bottom_y,
        windows,
        None,
        UiScalePref::Auto,
        theme_progress,
        shared_gpu,
        text_renderer,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn open_or_update_with_assets(
    island_hwnd: HWND,
    item_id: String,
    app_label: String,
    anchor_cx: i32,
    anchor_bottom_y: i32,
    windows: Vec<DockWindowEntry>,
    app_icon: Option<(Vec<u32>, usize, usize)>,
    scale_pref: UiScalePref,
    theme_progress: f32,
    shared_gpu: Option<GpuSharedContext>,
    text_renderer: Arc<TextRenderer>,
) -> bool {
    if windows.is_empty() {
        close();
        return false;
    }

    if is_open() {
        if let Ok(guard) = SWITCHER.lock() {
            if let Some(sess) = guard.as_ref() {
                if sess.item_id == item_id
                    && sess.windows == windows
                    && (sess.theme_progress - theme_progress).abs() < 0.02
                    && (sess.anchor_cx - anchor_cx).abs() <= 4
                    && (sess.anchor_bottom_y - anchor_bottom_y).abs() <= 4
                {
                    return true;
                }
            }
        }
        close();
    }

    let layout = compute_switcher_layout(&app_label, &windows, &text_renderer);
    let anchor_pt = POINT {
        x: anchor_cx,
        y: anchor_bottom_y,
    };
    let mon_rect = query_monitor_rect(anchor_pt);
    let s = get_scale_for_point(anchor_pt, scale_pref);
    let phys_card_w = (layout.card_w * s).round() as i32;
    let phys_card_h = (layout.card_h * s).round() as i32;
    let gap_phys = (8.0 * s).round() as i32;
    let (card_x, card_y) = place_switcher_card_with_gap(
        anchor_cx,
        anchor_bottom_y,
        phys_card_w,
        phys_card_h,
        gap_phys,
        mon_rect,
    );
    let pad_phys = (SHADOW_PAD as f32 * s).round() as i32;
    let win_x = card_x - pad_phys;
    let win_y = card_y - pad_phys;
    let phys_canvas_w = (layout.canvas_w as f32 * s).round().max(1.0) as usize;
    let phys_canvas_h = (layout.canvas_h as f32 * s).round().max(1.0) as usize;
    let has_gpu = shared_gpu.is_some();

    let mut backdrop = if has_gpu {
        BackdropBlur::new_luminance_probe_scaled(phys_canvas_w, phys_canvas_h, s)
    } else {
        BackdropBlur::new_scaled(phys_canvas_w, phys_canvas_h, s)
    };
    if has_gpu {
        backdrop.capture_luminance_only(win_x, win_y);
    } else {
        backdrop.capture(win_x, win_y);
        backdrop.apply_optical_blur((8.0 * s).round().max(1.0) as usize);
    }
    let pad = SHADOW_PAD as f32;
    let bg_lum = backdrop.get_region_luminance(pad, pad, layout.card_w, layout.card_h);

    let gpu_mode = match shared_gpu.as_ref() {
        Some(ctx) => GpuWindowMode::Shared(ctx),
        None => GpuWindowMode::GdiOnly,
    };

    let Ok(window) = Win32LayeredWindow::create_hidden_with_scale(
        "NotDynamicIsland Dock Switcher",
        w!("NotDynamicIsland_DockSwitcher_Class"),
        dock_switcher_window_proc,
        win_x,
        win_y,
        phys_canvas_w,
        phys_canvas_h,
        s,
        false,
        gpu_mode,
    ) else {
        return false;
    };
    window.set_exclude_from_capture(false);

    let hwnd = window.hwnd;
    let win_w = window.width as i32;
    let win_h = window.height as i32;
    let card_screen_rect = RECT {
        left: card_x,
        top: card_y,
        right: card_x + phys_card_w,
        bottom: card_y + phys_card_h,
    };
    let bridge_half_w = (46.0 * s).round() as i32;
    let bridge_screen_rect = RECT {
        left: (anchor_cx - bridge_half_w).min(card_x),
        top: card_screen_rect.bottom - 2,
        right: (anchor_cx + bridge_half_w).max(card_x + phys_card_w),
        bottom: anchor_bottom_y + (22.0 * s).round() as i32,
    };

    let mut sess = SwitcherSession {
        island_hwnd: island_hwnd.0 as isize,
        item_id,
        app_label,
        anchor_cx,
        anchor_bottom_y,
        scale: s,
        windows,
        app_icon,
        pixel_buffer: PixelBuffer::new_with_phys_and_scale(phys_canvas_w, phys_canvas_h, s),
        layout,
        card_screen_rect,
        bridge_screen_rect,
        window,
        backdrop,
        bg_lum,
        theme_progress,
        text_renderer,
        hovered: None,
        tracking_mouse: false,
    };
    render_switcher(&mut sess);

    SWITCHER_POINTER_INSIDE.store(false, Ordering::Release);
    SWITCHER_SCALE_X100.store((s * 100.0).round() as u32, Ordering::Release);
    SWITCHER_HWND.store(hwnd.0 as isize, Ordering::Release);
    if let Ok(mut guard) = SWITCHER.lock() {
        *guard = Some(sess);
    } else {
        SWITCHER_HWND.store(0, Ordering::Release);
        drop(sess);
        return false;
    }

    crate::window::show_hwnd_popup(hwnd, win_x, win_y, win_w, win_h, false);
    true
}

unsafe extern "system" fn dock_switcher_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if SWITCHER_HWND.load(Ordering::Acquire) != hwnd.0 as isize {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    match msg {
        WM_NCHITTEST => {
            let sx = ((lparam.0 & 0xFFFF) as i16) as i32;
            let sy = (((lparam.0 >> 16) & 0xFFFF) as i16) as i32;
            let mut pt = POINT { x: sx, y: sy };
            let _ = unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt) };
            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let s = SWITCHER_SCALE_X100.load(Ordering::Acquire) as f32 / 100.0;
            let pad_phys = (SHADOW_PAD as f32 * s).round() as i32;
            if pt.x >= pad_phys
                && pt.x < rc.right - pad_phys
                && pt.y >= pad_phys
                && pt.y < rc.bottom - pad_phys
            {
                LRESULT(HTCLIENT as isize)
            } else {
                LRESULT(HTTRANSPARENT as isize)
            }
        }

        WM_SETCURSOR => {
            if ((lparam.0 & 0xFFFF) as i16 as isize) == (HTCLIENT as isize) {
                unsafe {
                    let _ = SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                }
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }

        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE),

        WM_MOUSEMOVE => {
            SWITCHER_POINTER_INSIDE.store(true, Ordering::Release);
            let raw_lx = ((lparam.0 & 0xFFFF) as i16) as f32;
            let raw_ly = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32;
            let mut need_track = false;
            if let Ok(mut guard) = SWITCHER.lock() {
                if let Some(sess) = guard.as_mut() {
                    if !sess.tracking_mouse {
                        sess.tracking_mouse = true;
                        need_track = true;
                    }
                    let lx = raw_lx / sess.scale;
                    let ly = raw_ly / sess.scale;
                    let next_hit = hit_test_switcher(&sess.layout, lx, ly);
                    if sess.hovered != next_hit {
                        sess.hovered = next_hit;
                        render_switcher(sess);
                    }
                }
            }
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            SWITCHER_POINTER_INSIDE.store(false, Ordering::Release);
            let mut notify_island = 0isize;
            if let Ok(mut guard) = SWITCHER.lock() {
                if let Some(sess) = guard.as_mut() {
                    sess.tracking_mouse = false;
                    notify_island = sess.island_hwnd;
                    if sess.hovered.is_some() {
                        sess.hovered = None;
                        render_switcher(sess);
                    }
                }
            }
            if notify_island != 0 {
                unsafe {
                    let _ = PostMessageW(
                        HWND(notify_island as *mut _),
                        WM_APP_DOCK_SWITCHER_LEAVE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let raw_lx = ((lparam.0 & 0xFFFF) as i16) as f32;
            let raw_ly = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32;
            let mut post: Option<(isize, u32, isize)> = None;
            if let Ok(guard) = SWITCHER.lock() {
                if let Some(sess) = guard.as_ref() {
                    let lx = raw_lx / sess.scale;
                    let ly = raw_ly / sess.scale;
                    match hit_test_switcher(&sess.layout, lx, ly) {
                        Some(SwitcherHit::Row(idx)) => {
                            if let Some(w) = sess.windows.get(idx) {
                                post = Some((
                                    sess.island_hwnd,
                                    WM_APP_DOCK_SWITCHER_ACTIVATE,
                                    w.hwnd,
                                ));
                            }
                        }
                        Some(SwitcherHit::Close(idx)) => {
                            if let Some(w) = sess.windows.get(idx) {
                                post = Some((
                                    sess.island_hwnd,
                                    WM_APP_DOCK_SWITCHER_CLOSE_WIN,
                                    w.hwnd,
                                ));
                            }
                        }
                        None => {}
                    }
                }
            }
            if let Some((island_raw, app_msg, target_hwnd)) = post {
                if island_raw != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(island_raw as *mut _),
                            app_msg,
                            WPARAM(target_hwnd as usize),
                            LPARAM(0),
                        );
                    }
                }
            }
            LRESULT(0)
        }

        WM_ERASEBKGND => LRESULT(1),

        WM_PAINT => {
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::ValidateRect(hwnd, None);
            }
            LRESULT(0)
        }

        WM_DESTROY => LRESULT(0),

        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_switcher_layout_and_hit_testing() {
        let tr = TextRenderer::new();
        let wins = vec![
            DockWindowEntry {
                hwnd: 101,
                title: "Main Profile - Browser".to_string(),
                is_active: true,
                is_minimized: false,
            },
            DockWindowEntry {
                hwnd: 202,
                title: "Work Profile - Browser".to_string(),
                is_active: false,
                is_minimized: true,
            },
        ];
        let lay = compute_switcher_layout("Browser", &wins, &tr);
        assert!(lay.card_w >= CARD_MIN_W && lay.card_w <= CARD_MAX_W);
        assert_eq!(lay.rows.len(), 2);

        let pad = SHADOW_PAD as f32;
        assert_eq!(
            hit_test_switcher(&lay, pad + 60.0, pad + lay.rows[0].y_top + 10.0),
            Some(SwitcherHit::Row(0))
        );
        assert_eq!(
            hit_test_switcher(
                &lay,
                pad + lay.rows[1].close_cx,
                pad + lay.rows[1].close_cy
            ),
            Some(SwitcherHit::Close(1))
        );
        assert_eq!(hit_test_switcher(&lay, pad + 60.0, pad + 6.0), None);
    }

    #[test]
    fn test_switcher_placement_clamps_to_monitor() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let (x_l, y) = place_switcher_card(10, 1014, 260, 100, mon);
        assert_eq!(x_l, MONITOR_MARGIN);
        assert_eq!(y, 904);

        let (x_r, _) = place_switcher_card(1910, 1014, 260, 100, mon);
        assert_eq!(x_r, 1920 - 260 - MONITOR_MARGIN);
    }
}
