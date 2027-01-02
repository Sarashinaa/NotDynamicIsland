//! Native GPU-Blurred Apple Liquid Glass Context Menu Engine
//! Non-blocking DirectComposition HostBackdropBlur popup menus with nested submenus,
//! ITU-R BT.601 background-adaptive contrast, keyboard navigation, and 0% idle overhead.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClientRect, HTCLIENT, HTTRANSPARENT, IDC_ARROW, LoadCursorW, PostMessageW,
    SetCursor, WM_ACTIVATE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_NCHITTEST, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
};
use windows::core::w;

use crate::render::{
    BackdropBlur, Color, PixelBuffer, TextRenderer, draw_circle, draw_rounded_rect,
    draw_rounded_rect_stroke,
};
use crate::system::display::UiScalePref;
use crate::system::display::get_scale_for_point;
use crate::system::dock::DockItem;
use crate::ui::glass_surface::{draw_glass_pill, query_monitor_rect};
use crate::window::{BackdropClipShape, GpuSharedContext, GpuWindowMode, Win32LayeredWindow};

pub const WM_APP_GLASS_MENU_COMMAND: u32 = crate::platform::messages::WM_APP_GLASS_MENU_COMMAND;
pub const WM_APP_GLASS_MENU_DISMISS: u32 = crate::platform::messages::WM_APP_GLASS_MENU_DISMISS;

const WM_MOUSELEAVE: u32 = 0x02A3;
const MA_NOACTIVATE: isize = 3;

pub const MENU_SHADOW_PAD: i32 = 8;
const CARD_PAD_Y: f32 = 6.0;
const ROW_H: f32 = 26.0;
const SEP_H: f32 = 9.0;
const CARD_RADIUS: f32 = 12.0;
const FONT_SIZE: f32 = 12.5;
const MIN_CARD_W: f32 = 176.0;
const MAX_CARD_W: f32 = 310.0;
const MONITOR_MARGIN: i32 = 8;

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum GlassMenuOrigin {
    Island,
    Dock { clicked_item: Option<DockItem> },
    Tray,
}

#[derive(Clone, Debug)]
pub enum GlassMenuItem {
    Action {
        id: u32,
        label: String,
        checked: Option<bool>,
        radio: bool,
    },
    Submenu {
        label: String,
        items: Vec<GlassMenuItem>,
    },
    Separator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuRowRect {
    pub index: usize,
    pub y_top: f32,
    pub y_bottom: f32,
    pub is_separator: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelLayout {
    pub card_w: f32,
    pub card_h: f32,
    pub canvas_w: usize,
    pub canvas_h: usize,
    pub has_check_gutter: bool,
    pub has_submenu_chevron: bool,
    pub rows: Vec<MenuRowRect>,
}

struct MenuPanel {
    window: Win32LayeredWindow,
    pixel_buffer: PixelBuffer,
    items: Vec<GlassMenuItem>,
    layout: PanelLayout,
    scale: f32,
    card_x: i32,
    card_y: i32,
    hovered_index: Option<usize>,
    tracking_mouse: bool,
    bg_lum: f32,
    backdrop: BackdropBlur,
}

struct GlassMenuSession {
    origin: GlassMenuOrigin,
    theme_progress: f32,
    scale_pref: UiScalePref,
    shared_gpu: Option<GpuSharedContext>,
    text_renderer: Arc<TextRenderer>,
    root: MenuPanel,
    sub: Option<(usize, MenuPanel)>,
    command_dispatched: bool,
}

thread_local! {
    static GLASS_MENU: RefCell<Option<GlassMenuSession>> = const { RefCell::new(None) };
}
static GLASS_MENU_OPENING: AtomicBool = AtomicBool::new(false);
static GLASS_MENU_ROOT_HWND: AtomicIsize = AtomicIsize::new(0);
static GLASS_MENU_SUB_HWND: AtomicIsize = AtomicIsize::new(0);
static GLASS_MENU_ISLAND_HWND: AtomicIsize = AtomicIsize::new(0);
static GLASS_MENU_ROOT_SCALE_X100: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(100);
static GLASS_MENU_SUB_SCALE_X100: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(100);

pub fn is_open() -> bool {
    GLASS_MENU_ROOT_HWND.load(Ordering::Acquire) != 0
}

pub fn close_active_menu() {
    GLASS_MENU_ROOT_HWND.store(0, Ordering::Release);
    GLASS_MENU_SUB_HWND.store(0, Ordering::Release);
    GLASS_MENU_ISLAND_HWND.store(0, Ordering::Release);
    let session = GLASS_MENU.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()));
    drop(session);
}

pub fn take_origin_and_close() -> Option<GlassMenuOrigin> {
    GLASS_MENU_ROOT_HWND.store(0, Ordering::Release);
    GLASS_MENU_SUB_HWND.store(0, Ordering::Release);
    GLASS_MENU_ISLAND_HWND.store(0, Ordering::Release);
    let session = GLASS_MENU.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()));
    session.map(|s| s.origin)
}

pub fn compute_panel_layout(items: &[GlassMenuItem], text_renderer: &TextRenderer) -> PanelLayout {
    let has_check_gutter = items.iter().any(|item| {
        matches!(
            item,
            GlassMenuItem::Action {
                checked: Some(_),
                ..
            }
        )
    });
    let has_submenu_chevron = items
        .iter()
        .any(|item| matches!(item, GlassMenuItem::Submenu { .. }));

    let left_pad = if has_check_gutter { 28.0 } else { 14.0 };
    let right_pad = if has_submenu_chevron { 28.0 } else { 14.0 };

    let mut max_text_w = 0.0f32;
    let mut cur_y = CARD_PAD_Y;
    let mut rows = Vec::with_capacity(items.len());

    for (idx, item) in items.iter().enumerate() {
        match item {
            GlassMenuItem::Separator => {
                rows.push(MenuRowRect {
                    index: idx,
                    y_top: cur_y,
                    y_bottom: cur_y + SEP_H,
                    is_separator: true,
                });
                cur_y += SEP_H;
            }
            GlassMenuItem::Action { label, .. } | GlassMenuItem::Submenu { label, .. } => {
                let (tw, _) = text_renderer.measure_text(label, FONT_SIZE, false);
                max_text_w = max_text_w.max(tw);
                rows.push(MenuRowRect {
                    index: idx,
                    y_top: cur_y,
                    y_bottom: cur_y + ROW_H,
                    is_separator: false,
                });
                cur_y += ROW_H;
            }
        }
    }

    let card_w = (max_text_w + left_pad + right_pad)
        .clamp(MIN_CARD_W, MAX_CARD_W)
        .ceil();
    let card_h = (cur_y + CARD_PAD_Y).ceil();
    let pad2 = (MENU_SHADOW_PAD as usize) * 2;
    let canvas_w = card_w as usize + pad2;
    let canvas_h = card_h as usize + pad2;

    PanelLayout {
        card_w,
        card_h,
        canvas_w,
        canvas_h,
        has_check_gutter,
        has_submenu_chevron,
        rows,
    }
}

pub fn hit_test_row(layout: &PanelLayout, local_x: f32, local_y: f32) -> Option<usize> {
    let pad = MENU_SHADOW_PAD as f32;
    if local_x < pad + 4.0 || local_x > pad + layout.card_w - 4.0 {
        return None;
    }
    for row in &layout.rows {
        if !row.is_separator && local_y >= pad + row.y_top && local_y < pad + row.y_bottom {
            return Some(row.index);
        }
    }
    None
}

pub fn place_root_menu(
    anchor_x: i32,
    anchor_y: i32,
    card_w: i32,
    card_h: i32,
    mon_rect: RECT,
) -> (i32, i32) {
    let min_x = mon_rect.left + MONITOR_MARGIN;
    let max_x = (mon_rect.right - card_w - MONITOR_MARGIN).max(min_x);
    let mut x = anchor_x;
    if x + card_w > mon_rect.right - MONITOR_MARGIN {
        x = anchor_x - card_w;
    }
    x = x.clamp(min_x, max_x);

    let min_y = mon_rect.top + MONITOR_MARGIN;
    let max_y = (mon_rect.bottom - card_h - MONITOR_MARGIN).max(min_y);
    let mut y = anchor_y;
    if y + card_h > mon_rect.bottom - MONITOR_MARGIN {
        y = anchor_y - card_h;
    }
    y = y.clamp(min_y, max_y);

    (x, y)
}

pub fn place_submenu(
    parent_card_x: i32,
    parent_card_w: i32,
    row_screen_y: i32,
    sub_w: i32,
    sub_h: i32,
    mon_rect: RECT,
) -> (i32, i32) {
    let min_x = mon_rect.left + MONITOR_MARGIN;
    let max_x = (mon_rect.right - sub_w - MONITOR_MARGIN).max(min_x);
    let mut x = parent_card_x + parent_card_w - 4;
    if x + sub_w > mon_rect.right - MONITOR_MARGIN {
        x = parent_card_x - sub_w + 4;
    }
    x = x.clamp(min_x, max_x);

    let min_y = mon_rect.top + MONITOR_MARGIN;
    let max_y = (mon_rect.bottom - sub_h - MONITOR_MARGIN).max(min_y);
    let y = (row_screen_y - CARD_PAD_Y as i32).clamp(min_y, max_y);

    (x, y)
}

/// Renders an analytical anti-aliased 2-segment polyline (`p0 -> p1 -> p2`) with zero corner double-blend.
fn draw_aa_polyline_2(
    buf: &mut PixelBuffer,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    thickness: f32,
    color: Color,
) {
    if color.a <= 0.001 || thickness <= 0.0 {
        return;
    }
    let s = buf.scale;
    let p0 = (p0.0 * s, p0.1 * s);
    let p1 = (p1.0 * s, p1.1 * s);
    let p2 = (p2.0 * s, p2.1 * s);
    let half_w = thickness * 0.5 * s;
    let margin = half_w + 1.5;
    let min_x = (p0.0.min(p1.0).min(p2.0) - margin).floor().max(0.0) as usize;
    let max_x = (p0.0.max(p1.0).max(p2.0) + margin)
        .ceil()
        .min(buf.width as f32) as usize;
    let min_y = (p0.1.min(p1.1).min(p2.1) - margin).floor().max(0.0) as usize;
    let max_y = (p0.1.max(p1.1).max(p2.1) + margin)
        .ceil()
        .min(buf.height as f32) as usize;

    let seg_dist = |pxf: f32, pyf: f32, a: (f32, f32), b: (f32, f32)| -> f32 {
        let vx = b.0 - a.0;
        let vy = b.1 - a.1;
        let len_sq = vx * vx + vy * vy;
        if len_sq <= 1e-6 {
            (pxf - a.0).hypot(pyf - a.1)
        } else {
            let t = (((pxf - a.0) * vx + (pyf - a.1) * vy) / len_sq).clamp(0.0, 1.0);
            (pxf - (a.0 + vx * t)).hypot(pyf - (a.1 + vy * t))
        }
    };

    for py in min_y..max_y {
        let pyf = py as f32 + 0.5;
        for px in min_x..max_x {
            let pxf = px as f32 + 0.5;
            let dist = seg_dist(pxf, pyf, p0, p1).min(seg_dist(pxf, pyf, p1, p2));
            let cov = (0.5 - (dist - half_w)).clamp(0.0, 1.0);
            if cov > 0.0 {
                buf.blend_pixel(px, py, color.r, color.g, color.b, cov * color.a);
            }
        }
    }
}

fn render_panel(
    panel: &mut MenuPanel,
    theme_progress: f32,
    text_renderer: &TextRenderer,
    active_parent_row: Option<usize>,
) {
    let has_gpu = panel.window.has_gpu_backdrop();
    let pad = MENU_SHADOW_PAD as f32;
    let card_w = panel.layout.card_w;
    let card_h = panel.layout.card_h;

    panel.pixel_buffer.clear();

    draw_glass_pill(
        &mut panel.pixel_buffer,
        pad,
        pad,
        card_w,
        card_h,
        CARD_RADIUS,
        1.0,
        theme_progress,
        2.0,
        8.0,
        0.30,
        has_gpu,
        &panel.backdrop,
    );

    let bg_bright = panel.bg_lum > 135.0;
    let is_light_theme = theme_progress < 0.5;
    let (wash_col, rim_col, hover_col, fg_col, muted_col, sep_col) = if is_light_theme {
        if bg_bright {
            (
                Color::rgba(250, 252, 255, 0.42),
                Color::rgba(15, 23, 42, 0.14),
                Color::rgba(15, 23, 42, 0.10),
                Color::rgba(16, 20, 28, 0.96),
                Color::rgba(16, 20, 28, 0.65),
                Color::rgba(15, 23, 42, 0.14),
            )
        } else {
            (
                Color::rgba(20, 24, 34, 0.42),
                Color::rgba(255, 255, 255, 0.22),
                Color::rgba(255, 255, 255, 0.16),
                Color::rgba(255, 255, 255, 0.97),
                Color::rgba(255, 255, 255, 0.72),
                Color::rgba(255, 255, 255, 0.16),
            )
        }
    } else {
        (
            Color::rgba(12, 14, 20, if bg_bright { 0.60 } else { 0.46 }),
            Color::rgba(255, 255, 255, 0.20),
            Color::rgba(255, 255, 255, 0.16),
            Color::rgba(255, 255, 255, 0.97),
            Color::rgba(255, 255, 255, 0.72),
            Color::rgba(255, 255, 255, 0.15),
        )
    };

    draw_rounded_rect(
        &mut panel.pixel_buffer,
        pad,
        pad,
        card_w,
        card_h,
        CARD_RADIUS,
        wash_col,
    );
    draw_rounded_rect_stroke(
        &mut panel.pixel_buffer,
        pad,
        pad,
        card_w,
        card_h,
        CARD_RADIUS,
        1.0,
        rim_col,
    );

    let left_pad = if panel.layout.has_check_gutter {
        28.0
    } else {
        14.0
    };
    let right_pad = if panel.layout.has_submenu_chevron {
        28.0
    } else {
        14.0
    };
    let text_x = pad + left_pad;
    let max_text_w = (card_w - left_pad - right_pad).max(32.0);
    let highlighted = panel.hovered_index.or(active_parent_row);

    for (idx, row) in panel.layout.rows.iter().enumerate() {
        let row_top = pad + row.y_top;
        match &panel.items[idx] {
            GlassMenuItem::Separator => {
                let sep_y = row_top + (SEP_H - 1.0) * 0.5;
                draw_rounded_rect(
                    &mut panel.pixel_buffer,
                    pad + 11.0,
                    sep_y,
                    card_w - 22.0,
                    1.0,
                    0.5,
                    sep_col,
                );
            }
            GlassMenuItem::Action {
                label,
                checked,
                radio,
                ..
            } => {
                if highlighted == Some(idx) {
                    draw_rounded_rect(
                        &mut panel.pixel_buffer,
                        pad + 5.0,
                        row_top + 1.0,
                        card_w - 10.0,
                        ROW_H - 2.0,
                        7.0,
                        hover_col,
                    );
                }
                if *checked == Some(true) {
                    if *radio {
                        draw_circle(
                            &mut panel.pixel_buffer,
                            pad + 15.0,
                            row_top + ROW_H * 0.5,
                            3.0,
                            fg_col,
                        );
                    } else {
                        let cy = row_top + ROW_H * 0.5;
                        draw_aa_polyline_2(
                            &mut panel.pixel_buffer,
                            (pad + 11.0, cy + 0.2),
                            (pad + 14.0, cy + 3.4),
                            (pad + 19.8, cy - 3.2),
                            1.5,
                            fg_col,
                        );
                    }
                }
                text_renderer.draw_text_truncated(
                    &mut panel.pixel_buffer,
                    label,
                    text_x,
                    row_top + 17.2,
                    FONT_SIZE,
                    max_text_w,
                    fg_col,
                    false,
                );
            }
            GlassMenuItem::Submenu { label, .. } => {
                if highlighted == Some(idx) {
                    draw_rounded_rect(
                        &mut panel.pixel_buffer,
                        pad + 5.0,
                        row_top + 1.0,
                        card_w - 10.0,
                        ROW_H - 2.0,
                        7.0,
                        hover_col,
                    );
                }
                text_renderer.draw_text_truncated(
                    &mut panel.pixel_buffer,
                    label,
                    text_x,
                    row_top + 17.2,
                    FONT_SIZE,
                    max_text_w,
                    fg_col,
                    false,
                );
                let cx = pad + card_w - 16.0;
                let cy = row_top + ROW_H * 0.5;
                draw_aa_polyline_2(
                    &mut panel.pixel_buffer,
                    (cx - 2.2, cy - 3.8),
                    (cx + 2.0, cy),
                    (cx - 2.2, cy + 3.8),
                    1.4,
                    muted_col,
                );
            }
        }
    }

    if has_gpu {
        let s = panel.scale;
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
        let pad_phys = (pad * s).round() as i32;
        let card_rgn = Some((
            pad_phys,
            pad_phys,
            pad_phys + (card_w * s).round() as i32,
            pad_phys + (card_h * s).round() as i32,
        ));
        panel
            .window
            .update_gpu_backdrop_shapes_with_rgn(clip, None, clip, false, Some(card_rgn));
    }
    panel
        .window
        .update_layered_surface(&panel.pixel_buffer.data, None);
}

#[allow(clippy::too_many_arguments)]
fn create_menu_panel(
    title: &str,
    items: Vec<GlassMenuItem>,
    card_x: i32,
    card_y: i32,
    layout: PanelLayout,
    scale: f32,
    theme_progress: f32,
    shared_gpu: Option<&GpuSharedContext>,
    text_renderer: &TextRenderer,
) -> Option<MenuPanel> {
    let s = scale.clamp(0.75, 2.5);
    let pad_phys = (MENU_SHADOW_PAD as f32 * s).round() as i32;
    let phys_w = (layout.canvas_w as f32 * s).round().max(1.0) as usize;
    let phys_h = (layout.canvas_h as f32 * s).round().max(1.0) as usize;
    let win_x = card_x - pad_phys;
    let win_y = card_y - pad_phys;
    let has_gpu = shared_gpu.is_some();

    // Sample screen pixels BEFORE creating/showing the menu window so WDA_NONE never self-samples
    let mut backdrop = if has_gpu {
        BackdropBlur::new_luminance_probe_scaled(phys_w, phys_h, s)
    } else {
        BackdropBlur::new_scaled(phys_w, phys_h, s)
    };
    if has_gpu {
        backdrop.capture_luminance_only(win_x, win_y);
    } else {
        backdrop.capture(win_x, win_y);
    }
    let pad = MENU_SHADOW_PAD as f32;
    let bg_lum = backdrop.get_region_luminance(pad, pad, layout.card_w, layout.card_h);

    let gpu_mode = match shared_gpu {
        Some(ctx) => GpuWindowMode::Shared(ctx),
        None => GpuWindowMode::GdiOnly,
    };

    let window = Win32LayeredWindow::create_hidden_with_scale(
        title,
        w!("NotDynamicIsland_GlassMenu_Class"),
        glass_menu_window_proc,
        win_x,
        win_y,
        phys_w,
        phys_h,
        s,
        false,
        gpu_mode,
    )
    .ok()?;
    window.set_exclude_from_capture(false);

    let pixel_buffer = PixelBuffer::new_with_phys_and_scale(phys_w, phys_h, s);
    let mut panel = MenuPanel {
        window,
        pixel_buffer,
        items,
        layout,
        scale: s,
        card_x,
        card_y,
        hovered_index: None,
        tracking_mouse: false,
        bg_lum,
        backdrop,
    };
    render_panel(&mut panel, theme_progress, text_renderer, None);
    Some(panel)
}

#[allow(dead_code)]
pub fn open_context_menu(
    island_hwnd: HWND,
    anchor_screen: POINT,
    items: Vec<GlassMenuItem>,
    origin: GlassMenuOrigin,
    theme_progress: f32,
    shared_gpu: Option<GpuSharedContext>,
    text_renderer: Arc<TextRenderer>,
) -> bool {
    open_context_menu_with_pref(
        island_hwnd,
        anchor_screen,
        items,
        origin,
        theme_progress,
        UiScalePref::Auto,
        shared_gpu,
        text_renderer,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn open_context_menu_with_pref(
    island_hwnd: HWND,
    anchor_screen: POINT,
    items: Vec<GlassMenuItem>,
    origin: GlassMenuOrigin,
    theme_progress: f32,
    scale_pref: UiScalePref,
    shared_gpu: Option<GpuSharedContext>,
    text_renderer: Arc<TextRenderer>,
) -> bool {
    if items.is_empty() {
        return false;
    }

    close_active_menu();
    GLASS_MENU_OPENING.store(true, Ordering::Release);

    let layout = compute_panel_layout(&items, &text_renderer);
    let mon_rect = query_monitor_rect(anchor_screen);
    let s = get_scale_for_point(anchor_screen, scale_pref);
    let phys_card_w = (layout.card_w * s).round() as i32;
    let phys_card_h = (layout.card_h * s).round() as i32;
    let (card_x, card_y) = place_root_menu(
        anchor_screen.x,
        anchor_screen.y,
        phys_card_w,
        phys_card_h,
        mon_rect,
    );

    let Some(root) = create_menu_panel(
        "NotDynamicIsland Menu",
        items,
        card_x,
        card_y,
        layout,
        s,
        theme_progress,
        shared_gpu.as_ref(),
        &text_renderer,
    ) else {
        GLASS_MENU_OPENING.store(false, Ordering::Release);
        return false;
    };

    let root_hwnd = root.window.hwnd;
    let root_win_x = root.window.win_x;
    let root_win_y = root.window.win_y;
    let root_win_w = root.window.width as i32;
    let root_win_h = root.window.height as i32;
    let island_raw = island_hwnd.0 as isize;
    GLASS_MENU_ISLAND_HWND.store(island_raw, Ordering::Release);
    GLASS_MENU_ROOT_HWND.store(root_hwnd.0 as isize, Ordering::Release);
    GLASS_MENU_SUB_HWND.store(0, Ordering::Release);
    GLASS_MENU_ROOT_SCALE_X100.store((s * 100.0).round() as u32, Ordering::Release);

    let stored = GLASS_MENU.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            *guard = Some(GlassMenuSession {
                origin,
                theme_progress,
                scale_pref,
                shared_gpu,
                text_renderer,
                root,
                sub: None,
                command_dispatched: false,
            });
            true
        } else {
            false
        }
    });
    if !stored {
        GLASS_MENU_ROOT_HWND.store(0, Ordering::Release);
        GLASS_MENU_ISLAND_HWND.store(0, Ordering::Release);
        GLASS_MENU_OPENING.store(false, Ordering::Release);
        return false;
    }

    // Activate strictly outside borrows so WM_ACTIVATE / WM_SETFOCUS never re-enter GLASS_MENU
    crate::window::show_hwnd_popup(
        root_hwnd, root_win_x, root_win_y, root_win_w, root_win_h, true,
    );
    GLASS_MENU_OPENING.store(false, Ordering::Release);
    true
}

fn open_or_switch_submenu(parent_row_idx: usize) {
    let prep = GLASS_MENU.with(|cell| {
        let Ok(guard) = cell.try_borrow() else {
            return None;
        };
        let sess = guard.as_ref()?;
        if sess.sub.as_ref().map(|(idx, _)| *idx) == Some(parent_row_idx) {
            return None;
        }
        let Some(GlassMenuItem::Submenu { items, .. }) = sess.root.items.get(parent_row_idx) else {
            return None;
        };
        let row_rect = sess.root.layout.rows.get(parent_row_idx)?;
        let sub_items = items.clone();
        let sub_layout = compute_panel_layout(&sub_items, &sess.text_renderer);
        let root_s = sess.root.scale;
        let row_screen_y = sess.root.card_y + (row_rect.y_top * root_s).round() as i32;
        let anchor_pt = POINT {
            x: sess.root.card_x + (sess.root.layout.card_w * 0.5 * root_s) as i32,
            y: row_screen_y,
        };
        let mon_rect = query_monitor_rect(anchor_pt);
        let sub_s = get_scale_for_point(anchor_pt, sess.scale_pref);
        let (sub_x, sub_y) = place_submenu(
            sess.root.card_x,
            (sess.root.layout.card_w * root_s).round() as i32,
            row_screen_y,
            (sub_layout.card_w * sub_s).round() as i32,
            (sub_layout.card_h * sub_s).round() as i32,
            mon_rect,
        );
        Some((
            sub_items,
            sub_layout,
            sub_s,
            sub_x,
            sub_y,
            sess.theme_progress,
            sess.shared_gpu.clone(),
            Arc::clone(&sess.text_renderer),
        ))
    });

    let Some((sub_items, sub_layout, sub_s, sub_x, sub_y, theme_progress, shared_gpu, tr)) = prep
    else {
        return;
    };

    let Some(new_sub) = create_menu_panel(
        "NotDynamicIsland Submenu",
        sub_items,
        sub_x,
        sub_y,
        sub_layout,
        sub_s,
        theme_progress,
        shared_gpu.as_ref(),
        &tr,
    ) else {
        return;
    };

    let new_sub_hwnd = new_sub.window.hwnd;
    let new_sub_raw = new_sub_hwnd.0 as isize;
    let sub_win_x = new_sub.window.win_x;
    let sub_win_y = new_sub.window.win_y;
    let sub_win_w = new_sub.window.width as i32;
    let sub_win_h = new_sub.window.height as i32;
    let (installed, old_sub) = GLASS_MENU.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return (false, Some(new_sub));
        };
        let Some(sess) = guard.as_mut() else {
            GLASS_MENU_SUB_HWND.store(0, Ordering::Release);
            return (false, Some(new_sub));
        };
        if sess.root.hovered_index != Some(parent_row_idx) {
            // Cursor moved away while submenu was preparing
            return (false, Some(new_sub));
        }
        GLASS_MENU_SUB_HWND.store(new_sub_raw, Ordering::Release);
        GLASS_MENU_SUB_SCALE_X100.store((sub_s * 100.0).round() as u32, Ordering::Release);
        let old = sess.sub.replace((parent_row_idx, new_sub)).map(|(_, p)| p);
        render_panel(
            &mut sess.root,
            sess.theme_progress,
            &sess.text_renderer,
            Some(parent_row_idx),
        );
        (true, old)
    });

    if !installed {
        drop(old_sub);
        return;
    }

    // Show new submenu (no-activate so root remains active) and drop old submenu strictly outside borrows
    if GLASS_MENU_SUB_HWND.load(Ordering::Acquire) == new_sub_raw {
        crate::window::show_hwnd_popup(
            new_sub_hwnd,
            sub_win_x,
            sub_win_y,
            sub_win_w,
            sub_win_h,
            false,
        );
    }
    drop(old_sub);
}

fn close_submenu() {
    GLASS_MENU_SUB_HWND.store(0, Ordering::Release);
    let old_sub = GLASS_MENU.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return None;
        };
        if let Some(sess) = guard.as_mut() {
            let old = sess.sub.take();
            if old.is_some() {
                render_panel(
                    &mut sess.root,
                    sess.theme_progress,
                    &sess.text_renderer,
                    None,
                );
            }
            old
        } else {
            None
        }
    });
    drop(old_sub);
}

fn post_dismiss_to_island() {
    let island = GLASS_MENU_ISLAND_HWND.load(Ordering::Acquire);
    if island != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(island as *mut _),
                WM_APP_GLASS_MENU_DISMISS,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn post_command_to_island(id: u32) {
    let island = GLASS_MENU_ISLAND_HWND.load(Ordering::Acquire);
    if island != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(island as *mut _),
                WM_APP_GLASS_MENU_COMMAND,
                WPARAM(id as usize),
                LPARAM(0),
            );
        }
    }
}

fn step_menu_focus(items: &[GlassMenuItem], current: Option<usize>, delta: isize) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let selectable: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| !matches!(item, GlassMenuItem::Separator))
        .map(|(i, _)| i)
        .collect();
    if selectable.is_empty() {
        return None;
    }
    match current.and_then(|c| selectable.iter().position(|&i| i == c)) {
        Some(pos) => {
            let n = selectable.len() as isize;
            let next_pos = (pos as isize + delta).rem_euclid(n) as usize;
            Some(selectable[next_pos])
        }
        None => {
            if delta >= 0 {
                Some(selectable[0])
            } else {
                selectable.last().copied()
            }
        }
    }
}

unsafe extern "system" fn glass_menu_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let raw = hwnd.0 as isize;
    let root_raw = GLASS_MENU_ROOT_HWND.load(Ordering::Acquire);
    let sub_raw = GLASS_MENU_SUB_HWND.load(Ordering::Acquire);
    let is_root = raw != 0 && raw == root_raw;
    let is_sub = raw != 0 && raw == sub_raw;

    match msg {
        WM_NCHITTEST => {
            let sx = ((lparam.0 & 0xFFFF) as i16) as i32;
            let sy = (((lparam.0 >> 16) & 0xFFFF) as i16) as i32;
            let mut pt = POINT { x: sx, y: sy };
            let _ = unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt) };
            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let s_x100 = if is_sub {
                GLASS_MENU_SUB_SCALE_X100.load(Ordering::Acquire)
            } else {
                GLASS_MENU_ROOT_SCALE_X100.load(Ordering::Acquire)
            };
            let pad_phys = ((MENU_SHADOW_PAD as f32) * (s_x100 as f32 / 100.0)).round() as i32;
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

        WM_MOUSEACTIVATE => {
            if is_sub {
                LRESULT(MA_NOACTIVATE)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }

        WM_ACTIVATE => {
            let active_state = (wparam.0 & 0xFFFF) as u32;
            if active_state == 0 && is_root && !GLASS_MENU_OPENING.load(Ordering::Acquire) {
                let next_raw = lparam.0;
                if next_raw == 0 || (next_raw != sub_raw && next_raw != root_raw) {
                    post_dismiss_to_island();
                }
            }
            LRESULT(0)
        }

        WM_MOUSEMOVE => {
            let raw_lx = ((lparam.0 & 0xFFFF) as i16) as f32;
            let raw_ly = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32;
            let mut need_track = false;
            let mut open_sub_row: Option<usize> = None;
            let mut close_sub_now = false;

            GLASS_MENU.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(sess) = guard.as_mut() {
                        let theme_progress = sess.theme_progress;
                        let tr = Arc::clone(&sess.text_renderer);
                        if is_root {
                            let lx = raw_lx / sess.root.scale;
                            let ly = raw_ly / sess.root.scale;
                            if !sess.root.tracking_mouse {
                                sess.root.tracking_mouse = true;
                                need_track = true;
                            }
                            let new_hover = hit_test_row(&sess.root.layout, lx, ly);
                            if sess.root.hovered_index != new_hover {
                                sess.root.hovered_index = new_hover;
                                match new_hover.and_then(|idx| sess.root.items.get(idx)) {
                                    Some(GlassMenuItem::Submenu { .. }) => {
                                        open_sub_row = new_hover;
                                    }
                                    Some(GlassMenuItem::Action { .. }) if sess.sub.is_some() => {
                                        close_sub_now = true;
                                    }
                                    _ => {}
                                }
                                let parent_row = if close_sub_now {
                                    None
                                } else {
                                    sess.sub.as_ref().map(|(i, _)| *i).or(open_sub_row)
                                };
                                render_panel(&mut sess.root, theme_progress, &tr, parent_row);
                            }
                        } else if is_sub {
                            if let Some((parent_row, ref mut sub_panel)) = sess.sub {
                                let lx = raw_lx / sub_panel.scale;
                                let ly = raw_ly / sub_panel.scale;
                                if !sub_panel.tracking_mouse {
                                    sub_panel.tracking_mouse = true;
                                    need_track = true;
                                }
                                let new_hover = hit_test_row(&sub_panel.layout, lx, ly);
                                if sub_panel.hovered_index != new_hover {
                                    sub_panel.hovered_index = new_hover;
                                    render_panel(sub_panel, theme_progress, &tr, None);
                                    let _ = parent_row;
                                }
                            }
                        }
                    }
                }
            });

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
            if close_sub_now {
                close_submenu();
            } else if let Some(row_idx) = open_sub_row {
                open_or_switch_submenu(row_idx);
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            GLASS_MENU.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(sess) = guard.as_mut() {
                        let theme_progress = sess.theme_progress;
                        let tr = Arc::clone(&sess.text_renderer);
                        if is_root {
                            sess.root.tracking_mouse = false;
                            // Preserve root highlight while submenu is open so moving cursor into submenu works seamlessly
                            if sess.sub.is_none() && sess.root.hovered_index.is_some() {
                                sess.root.hovered_index = None;
                                render_panel(&mut sess.root, theme_progress, &tr, None);
                            }
                        } else if is_sub {
                            if let Some((_, ref mut sub_panel)) = sess.sub {
                                sub_panel.tracking_mouse = false;
                                if sub_panel.hovered_index.is_some() {
                                    sub_panel.hovered_index = None;
                                    render_panel(sub_panel, theme_progress, &tr, None);
                                }
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_LBUTTONUP | WM_RBUTTONUP => {
            let raw_lx = ((lparam.0 & 0xFFFF) as i16) as f32;
            let raw_ly = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32;
            let mut cmd_to_post: Option<u32> = None;
            let mut sub_row_to_open: Option<usize> = None;

            GLASS_MENU.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(sess) = guard.as_mut() {
                        if !sess.command_dispatched {
                            let panel_opt = if is_sub {
                                sess.sub.as_mut().map(|(_, p)| p)
                            } else if is_root {
                                Some(&mut sess.root)
                            } else {
                                None
                            };
                            if let Some(panel) = panel_opt {
                                let lx = raw_lx / panel.scale;
                                let ly = raw_ly / panel.scale;
                                if let Some(idx) = hit_test_row(&panel.layout, lx, ly) {
                                    match panel.items.get(idx) {
                                        Some(GlassMenuItem::Action { id, .. }) => {
                                            sess.command_dispatched = true;
                                            cmd_to_post = Some(*id);
                                        }
                                        Some(GlassMenuItem::Submenu { .. }) if is_root => {
                                            panel.hovered_index = Some(idx);
                                            sub_row_to_open = Some(idx);
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                }
            });

            if let Some(id) = cmd_to_post {
                post_command_to_island(id);
            } else if let Some(row_idx) = sub_row_to_open {
                open_or_switch_submenu(row_idx);
            }
            LRESULT(0)
        }

        WM_KEYDOWN if is_root => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                post_dismiss_to_island();
                return LRESULT(0);
            }

            let mut cmd_to_post: Option<u32> = None;
            let mut open_sub_row: Option<usize> = None;
            let mut close_sub_now = false;
            let mut select_first_sub = false;

            GLASS_MENU.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(sess) = guard.as_mut() {
                        let theme_progress = sess.theme_progress;
                        let tr = Arc::clone(&sess.text_renderer);
                        if vk == VK_DOWN.0 || vk == VK_UP.0 {
                            let delta = if vk == VK_DOWN.0 { 1 } else { -1 };
                            if let Some((_, ref mut sub_panel)) = sess.sub {
                                let next = step_menu_focus(
                                    &sub_panel.items,
                                    sub_panel.hovered_index,
                                    delta,
                                );
                                if sub_panel.hovered_index != next {
                                    sub_panel.hovered_index = next;
                                    render_panel(sub_panel, theme_progress, &tr, None);
                                }
                            } else {
                                let next = step_menu_focus(
                                    &sess.root.items,
                                    sess.root.hovered_index,
                                    delta,
                                );
                                if sess.root.hovered_index != next {
                                    sess.root.hovered_index = next;
                                    render_panel(&mut sess.root, theme_progress, &tr, None);
                                }
                            }
                        } else if vk == VK_RIGHT.0 {
                            if sess.sub.is_none() {
                                if let Some(idx) = sess.root.hovered_index {
                                    if matches!(
                                        sess.root.items.get(idx),
                                        Some(GlassMenuItem::Submenu { .. })
                                    ) {
                                        open_sub_row = Some(idx);
                                        select_first_sub = true;
                                    }
                                }
                            }
                        } else if vk == VK_LEFT.0 {
                            if sess.sub.is_some() {
                                close_sub_now = true;
                            }
                        } else if vk == VK_RETURN.0 && !sess.command_dispatched {
                            if let Some((_, ref sub_panel)) = sess.sub {
                                if let Some(idx) = sub_panel.hovered_index {
                                    if let Some(GlassMenuItem::Action { id, .. }) =
                                        sub_panel.items.get(idx)
                                    {
                                        sess.command_dispatched = true;
                                        cmd_to_post = Some(*id);
                                    }
                                }
                            } else if let Some(idx) = sess.root.hovered_index {
                                match sess.root.items.get(idx) {
                                    Some(GlassMenuItem::Action { id, .. }) => {
                                        sess.command_dispatched = true;
                                        cmd_to_post = Some(*id);
                                    }
                                    Some(GlassMenuItem::Submenu { .. }) => {
                                        open_sub_row = Some(idx);
                                        select_first_sub = true;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            });

            if let Some(id) = cmd_to_post {
                post_command_to_island(id);
            } else if close_sub_now {
                close_submenu();
            } else if let Some(row_idx) = open_sub_row {
                open_or_switch_submenu(row_idx);
                if select_first_sub {
                    GLASS_MENU.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(sess) = guard.as_mut() {
                                let theme_progress = sess.theme_progress;
                                let tr = Arc::clone(&sess.text_renderer);
                                if let Some((_, ref mut sub_panel)) = sess.sub {
                                    let first = step_menu_focus(&sub_panel.items, None, 1);
                                    if sub_panel.hovered_index != first {
                                        sub_panel.hovered_index = first;
                                        render_panel(sub_panel, theme_progress, &tr, None);
                                    }
                                }
                            }
                        }
                    });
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
    fn test_glass_menu_monitor_placement_and_flipping() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };

        // 1. Top center downward-right fits normally
        assert_eq!(place_root_menu(960, 42, 210, 260, mon), (960, 42));

        // 2. Bottom dock cursor flips upward cleanly above bottom margin
        let (_, dock_y) = place_root_menu(960, 1055, 220, 200, mon);
        assert_eq!(dock_y, 1055 - 200);

        // 3. Far-right corner flips left & upward
        assert_eq!(
            place_root_menu(1905, 1070, 220, 240, mon),
            (1905 - 220, 1070 - 240)
        );

        // 4. Tight secondary/small monitor clamps inside margins
        let tiny_mon = RECT {
            left: 1920,
            top: 0,
            right: 2120,
            bottom: 300,
        };
        assert_eq!(place_root_menu(2110, 290, 220, 320, tiny_mon), (1928, 8));

        // 5. Submenu opens right when room exists, flips left near right edge, clamps bottom
        assert_eq!(
            place_submenu(500, 220, 140, 200, 180, mon),
            (716, 140 - CARD_PAD_Y as i32)
        );
        assert_eq!(
            place_submenu(1760, 200, 980, 200, 180, mon),
            (1564, 1080 - 180 - MONITOR_MARGIN)
        );
    }

    #[test]
    fn test_glass_menu_layout_and_hit_testing() {
        let items = vec![
            GlassMenuItem::Action {
                id: 1,
                label: "Expand Dynamic Island".to_string(),
                checked: Some(true),
                radio: false,
            },
            GlassMenuItem::Separator,
            GlassMenuItem::Submenu {
                label: "Dock Settings".to_string(),
                items: vec![GlassMenuItem::Action {
                    id: 2,
                    label: "Smart Auto-Hide".to_string(),
                    checked: Some(false),
                    radio: false,
                }],
            },
        ];
        let tr = TextRenderer::new();
        let lay = compute_panel_layout(&items, &tr);
        assert!(lay.has_check_gutter);
        assert!(lay.has_submenu_chevron);
        assert!(lay.card_w >= MIN_CARD_W && lay.card_w <= MAX_CARD_W);
        assert_eq!(lay.rows.len(), 3);
        assert!(!lay.rows[0].is_separator);
        assert!(lay.rows[1].is_separator);
        assert!(!lay.rows[2].is_separator);

        let pad = MENU_SHADOW_PAD as f32;
        assert_eq!(
            hit_test_row(&lay, pad + 30.0, pad + CARD_PAD_Y + 10.0),
            Some(0)
        );
        // Separator row must never hit
        assert_eq!(
            hit_test_row(&lay, pad + 30.0, pad + CARD_PAD_Y + ROW_H + 4.0),
            None
        );
        assert_eq!(
            hit_test_row(&lay, pad + 30.0, pad + CARD_PAD_Y + ROW_H + SEP_H + 10.0),
            Some(2)
        );
        // Outside horizontal card edges must never hit
        assert_eq!(hit_test_row(&lay, 2.0, pad + CARD_PAD_Y + 10.0), None);
    }
}
