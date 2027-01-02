//! Win32 Layered ToolWindow with Hit-Testing Passthrough & Native GPU Backdrop / GDI Double-Buffer Fallback

use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{
    BOOL, COLORREF, E_INVALIDARG, ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection,
    CreateRectRgn, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC, SelectObject,
    SetWindowRgn,
};
use windows::Win32::System::Ole::{IDropTarget, RegisterDragDrop, RevokeDragDrop};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::DragAcceptFiles;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DestroyWindow, HWND_TOPMOST, IDC_ARROW, LoadCursorW,
    LoadIconW, RegisterClassExW, SW_SHOW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowDisplayAffinity,
    SetWindowPos, ShowWindow, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINDOW_EX_STYLE,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::gpu_backdrop::{
    BackdropClipShape, GpuBackdropCompositor, GpuSharedContext, union_dirty_rect,
};

pub const CANVAS_W: usize = 820;
pub const CANVAS_H: usize = 340;
pub const TIMER_ANIMATION_ID: usize = 1;
pub const AC_SRC_OVER: u32 = 0x00;
pub const AC_SRC_ALPHA: u32 = 0x01;

pub(crate) static SKIP_QUIT_ON_FALLBACK_DESTROY: AtomicBool = AtomicBool::new(false);

#[cfg_attr(not(test), allow(dead_code))]
#[inline]
pub(crate) fn is_host_backdrop_unsupported_hr(hr: i32) -> bool {
    hr == E_INVALIDARG.0
}

/// Returns `false` when Windows Settings or tweakers explicitly disable system transparency
/// (`HKCU\...\Personalize\EnableTransparency == 0`); defaults to `true` otherwise.
pub fn is_system_transparency_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return true;
        }
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut raw: u32 = 1;
        let mut byte_len = size_of::<u32>() as u32;
        let res = RegQueryValueExW(
            hkey,
            w!("EnableTransparency"),
            None,
            Some(&mut reg_type),
            Some(&mut raw as *mut u32 as *mut u8),
            Some(&mut byte_len),
        );
        let _ = RegCloseKey(hkey);
        if res == ERROR_SUCCESS && reg_type == REG_DWORD && byte_len == size_of::<u32>() as u32 {
            return raw != 0;
        }
        true
    }
}

/// Queries WinRT `Windows.UI.ViewManagement.UISettings::AdvancedEffectsEnabled()`.
/// Returns `false` when Windows DWM disables transparency/backdrop effects (including Windows 11 24H2+
/// Energy Saver on AC or DC power, Settings > Transparency Effects off, or RDP/accessibility policy).
pub fn is_advanced_effects_enabled() -> bool {
    windows::UI::ViewManagement::UISettings::new()
        .and_then(|ui| ui.AdvancedEffectsEnabled())
        .unwrap_or(true)
}

#[inline]
pub(crate) fn should_use_gpu_host_backdrop(
    transparency_enabled: bool,
    advanced_effects_enabled: bool,
    energy_saver: bool,
) -> bool {
    transparency_enabled && advanced_effects_enabled && !energy_saver
}

pub fn is_system_gpu_host_backdrop_allowed(energy_saver: bool) -> bool {
    should_use_gpu_host_backdrop(
        is_system_transparency_enabled(),
        is_advanced_effects_enabled(),
        energy_saver,
    )
}

/// Re-asserts `DWMWA_USE_HOSTBACKDROPBRUSH` and notifies DWM frame composition non-destructively.
/// Caller must NOT hold global UI locks across `SetWindowPos`.
pub fn reapply_hwnd_host_backdrop(hwnd: HWND) {
    if hwnd.is_invalid() || hwnd.0.is_null() {
        return;
    }
    unsafe {
        let enable = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            &enable as *const _ as *const _,
            size_of::<BOOL>() as u32,
        );
        let _ = SetWindowPos(
            hwnd,
            HWND::default(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Disables `DWMWA_USE_HOSTBACKDROPBRUSH` and notifies DWM frame composition non-destructively.
/// Caller must NOT hold global UI locks across `SetWindowPos`.
pub fn disable_hwnd_host_backdrop(hwnd: HWND) {
    if hwnd.is_invalid() || hwnd.0.is_null() {
        return;
    }
    unsafe {
        let disable = BOOL(0);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            &disable as *const _ as *const _,
            size_of::<BOOL>() as u32,
        );
        let _ = SetWindowPos(
            hwnd,
            HWND::default(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

type SimpleRect = (i32, i32, i32, i32); // (left, top, right, bottom)

#[inline]
fn padded_pill_bounds(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    canvas_w: usize,
    canvas_h: usize,
    scale: f32,
) -> (u32, u32, u32, u32) {
    let s = scale.clamp(0.75, 3.0);
    let l = (x - 10.0 * s).floor().clamp(0.0, canvas_w as f32) as u32;
    let t = (y - 8.0 * s).floor().clamp(0.0, canvas_h as f32) as u32;
    let r = (x + w + 10.0 * s).ceil().clamp(0.0, canvas_w as f32) as u32;
    let b = (y + h + 12.0 * s).ceil().clamp(0.0, canvas_h as f32) as u32;
    (l, t, r, b)
}

pub fn compute_gpu_dirty_rect_for_canvas_scaled(
    main: Option<(BackdropClipShape, f32)>,
    sub: Option<(f32, f32, f32, f32, f32, f32)>,
    canvas_w: usize,
    canvas_h: usize,
    scale: f32,
) -> Option<(u32, u32, u32, u32)> {
    let pad = 2.0 * scale.clamp(0.75, 3.0);
    let main_rect = main
        .map(|(shape, _)| match shape {
            BackdropClipShape::FloatingPill { x, y, w, h, .. } => {
                padded_pill_bounds(x, y, w, h, canvas_w, canvas_h, scale)
            }
            BackdropClipShape::TopNotch { x, w, h, r } => {
                let r_top = r.min(w * 0.5).min(h * 0.5).max(0.0);
                let l = (x - r_top - pad).floor().clamp(0.0, canvas_w as f32) as u32;
                let r_edge = (x + w + r_top + pad).ceil().clamp(0.0, canvas_w as f32) as u32;
                let b = (h + pad).ceil().clamp(0.0, canvas_h as f32) as u32;
                (l, 0, r_edge, b)
            }
        })
        .unwrap_or((0, 0, 0, 0));

    let sub_rect = sub
        .map(|(sx, sy, sw, sh, _, _)| padded_pill_bounds(sx, sy, sw, sh, canvas_w, canvas_h, scale))
        .unwrap_or((0, 0, 0, 0));

    let u = union_dirty_rect(main_rect, sub_rect);
    if u.2 > u.0 && u.3 > u.1 {
        Some(u)
    } else {
        None
    }
}

pub fn compute_gpu_dirty_rect_for_canvas(
    main: Option<(BackdropClipShape, f32)>,
    sub: Option<(f32, f32, f32, f32, f32, f32)>,
    canvas_w: usize,
    canvas_h: usize,
) -> Option<(u32, u32, u32, u32)> {
    compute_gpu_dirty_rect_for_canvas_scaled(main, sub, canvas_w, canvas_h, 1.0)
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn compute_gpu_dirty_rect(
    main: Option<(BackdropClipShape, f32)>,
    sub: Option<(f32, f32, f32, f32, f32, f32)>,
) -> Option<(u32, u32, u32, u32)> {
    compute_gpu_dirty_rect_for_canvas(main, sub, CANVAS_W, CANVAS_H)
}

fn rect_contains(outer: Option<SimpleRect>, inner: Option<SimpleRect>) -> bool {
    match (outer, inner) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some((ol, ot, or, ob)), Some((il, it, ir, ib))) => {
            ol <= il && ot <= it && or >= ir && ob >= ib
        }
    }
}

pub(crate) fn should_expand_animating_rgn(
    last_rgn: Option<SimpleRect>,
    required: Option<SimpleRect>,
) -> bool {
    !rect_contains(last_rgn, required)
}

unsafe fn apply_gpu_window_rgn(hwnd: HWND, rect: Option<SimpleRect>) {
    unsafe {
        let rgn = match rect {
            Some((l, t, r, b)) => CreateRectRgn(l, t, r, b),
            None => CreateRectRgn(0, 0, 0, 0),
        };
        if !rgn.is_invalid() {
            // SetWindowRgn transfers ownership to Windows on success (non-zero return).
            // Only delete the region handle ourselves if SetWindowRgn fails.
            let res = SetWindowRgn(hwnd, rgn, false);
            if res == 0 {
                let _ = DeleteObject(rgn);
            }
        }
    }
}

pub fn show_hwnd_popup(
    hwnd: HWND,
    win_x: i32,
    win_y: i32,
    width: i32,
    height: i32,
    activate: bool,
) {
    unsafe {
        let flags = if activate {
            SWP_NOMOVE | SWP_NOSIZE
        } else {
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
        };
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, win_x, win_y, width, height, flags);
        let _ = ShowWindow(hwnd, if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
        if activate {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
        }
    }
}

pub enum GpuWindowMode<'a> {
    Primary,
    Shared(&'a GpuSharedContext),
    GdiOnly,
}

pub struct Win32LayeredWindow {
    pub hwnd: HWND,
    pub hdc_mem: HDC,
    pub hbitmap: HBITMAP,
    orig_hbitmap: windows::Win32::Graphics::Gdi::HGDIOBJ,
    pub dib_pixels: *mut u32,
    pub win_x: i32,
    pub win_y: i32,
    pub width: usize,
    pub height: usize,
    pub dpi_scale: f32,
    pub gpu: Option<GpuBackdropCompositor>,
    last_rgn_rect: Option<Option<SimpleRect>>,
    has_ole_drop: bool,
}

pub type WndProcFn = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

impl Win32LayeredWindow {
    pub fn has_gpu_compositor(&self) -> bool {
        self.gpu.is_some()
    }

    pub fn has_gpu_backdrop(&self) -> bool {
        self.gpu
            .as_ref()
            .map(|g| g.is_host_backdrop_enabled())
            .unwrap_or(false)
    }

    pub fn shared_gpu_context(&self) -> Option<GpuSharedContext> {
        if self.has_gpu_backdrop() {
            self.gpu.as_ref().map(|g| g.shared_context())
        } else {
            None
        }
    }

    pub fn shared_gpu_compositor_context(&self) -> Option<GpuSharedContext> {
        self.gpu.as_ref().map(|g| g.shared_context())
    }

    pub fn update_gpu_backdrop_shapes(
        &mut self,
        main: Option<(BackdropClipShape, f32)>,
        sub: Option<(f32, f32, f32, f32, f32, f32)>,
        target_main: Option<(BackdropClipShape, f32)>,
        is_animating_geom: bool,
    ) -> Option<(u32, u32, u32, u32)> {
        self.update_gpu_backdrop_shapes_with_rgn(main, sub, target_main, is_animating_geom, None)
    }

    pub fn update_gpu_backdrop_shapes_with_rgn(
        &mut self,
        main: Option<(BackdropClipShape, f32)>,
        sub: Option<(f32, f32, f32, f32, f32, f32)>,
        target_main: Option<(BackdropClipShape, f32)>,
        is_animating_geom: bool,
        explicit_rgn: Option<Option<(i32, i32, i32, i32)>>,
    ) -> Option<(u32, u32, u32, u32)> {
        let gpu = self.gpu.as_mut()?;
        gpu.update_backdrop_shapes(main, sub);

        let s = self.dpi_scale.clamp(0.75, 3.0);
        let cur_dirty =
            compute_gpu_dirty_rect_for_canvas_scaled(main, sub, self.width, self.height, s);
        let cur_rect = cur_dirty.map(|(l, t, r, b)| (l as i32, t as i32, r as i32, b as i32));

        let desired_settled_rgn = explicit_rgn.unwrap_or(cur_rect);

        if is_animating_geom && main.is_some() {
            let peek_thresh = (8.0 * s).ceil() as i32;
            let is_collapsed_peek = explicit_rgn
                .flatten()
                .map(|(_, t, _, b)| (b - t) <= peek_thresh)
                .unwrap_or(false);
            if is_collapsed_peek {
                if self.last_rgn_rect != Some(desired_settled_rgn) {
                    self.last_rgn_rect = Some(desired_settled_rgn);
                    unsafe {
                        apply_gpu_window_rgn(self.hwnd, desired_settled_rgn);
                    }
                }
            } else {
                let pad_x = (20.0 * s).ceil() as i32;
                let pad_y = (16.0 * s).ceil() as i32;
                let (required, expanded) = if let Some(exp) = explicit_rgn {
                    let expanded = exp.map(|(l, t, r, b)| {
                        (
                            (l - pad_x).max(0),
                            (t - pad_y).max(0),
                            (r + pad_x).min(self.width as i32),
                            b.min(self.height as i32),
                        )
                    });
                    (exp, expanded)
                } else {
                    let target_dirty = compute_gpu_dirty_rect_for_canvas_scaled(
                        target_main,
                        sub,
                        self.width,
                        self.height,
                        s,
                    );
                    let combined = match (cur_dirty, target_dirty) {
                        (Some(a), Some(b)) => Some(union_dirty_rect(a, b)),
                        (Some(a), None) | (None, Some(a)) => Some(a),
                        (None, None) => None,
                    };
                    let required =
                        combined.map(|(l, t, r, b)| (l as i32, t as i32, r as i32, b as i32));
                    let expanded = combined.map(|(l, t, r, b)| {
                        (
                            (l as i32 - pad_y).max(0),
                            (t as i32 - pad_y).max(0),
                            (r as i32 + pad_y).min(self.width as i32),
                            (b as i32 + pad_y).min(self.height as i32),
                        )
                    });
                    (required, expanded)
                };
                if should_expand_animating_rgn(self.last_rgn_rect.flatten(), required) {
                    self.last_rgn_rect = Some(expanded);
                    unsafe {
                        apply_gpu_window_rgn(self.hwnd, expanded);
                    }
                }
            }
        } else if self.last_rgn_rect != Some(desired_settled_rgn) {
            self.last_rgn_rect = Some(desired_settled_rgn);
            unsafe {
                apply_gpu_window_rgn(self.hwnd, desired_settled_rgn);
            }
        }

        cur_dirty
    }

    pub fn release_staging_and_trim(&mut self) {
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.release_staging_and_trim();
        }
    }

    pub fn trim_gpu_memory(&self) {
        if let Some(gpu) = &self.gpu {
            gpu.trim_gpu_memory();
        }
    }

    pub fn refresh_gpu_backdrop_brushes(&mut self) {
        self.last_rgn_rect = None;
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.refresh_host_backdrop();
        }
    }

    pub fn set_gpu_host_backdrop_enabled(&mut self, enabled: bool) {
        self.last_rgn_rect = None;
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.set_host_backdrop_enabled(enabled);
        }
    }

    pub fn set_exclude_from_capture(&self, exclude: bool) {
        let effective_exclude = exclude || !self.has_gpu_backdrop();
        unsafe {
            let _ = SetWindowDisplayAffinity(
                self.hwnd,
                if effective_exclude {
                    WDA_EXCLUDEFROMCAPTURE
                } else {
                    WDA_NONE
                },
            );
        }
    }

    #[allow(dead_code)]
    pub fn create(
        title: &str,
        wnd_proc: WndProcFn,
        win_x: i32,
        win_y: i32,
    ) -> Result<Self, windows::core::Error> {
        Self::create_with_size(
            title,
            w!("NotDynamicIsland_Class"),
            wnd_proc,
            win_x,
            win_y,
            CANVAS_W,
            CANVAS_H,
            true,
            GpuWindowMode::Primary,
        )
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn create_with_size(
        title: &str,
        class_name: PCWSTR,
        wnd_proc: WndProcFn,
        win_x: i32,
        win_y: i32,
        width: usize,
        height: usize,
        register_ole_drop: bool,
        gpu_mode: GpuWindowMode<'_>,
    ) -> Result<Self, windows::core::Error> {
        Self::create_internal(
            title,
            class_name,
            wnd_proc,
            win_x,
            win_y,
            width,
            height,
            1.0,
            register_ole_drop,
            gpu_mode,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_with_scale(
        title: &str,
        class_name: PCWSTR,
        wnd_proc: WndProcFn,
        win_x: i32,
        win_y: i32,
        width: usize,
        height: usize,
        dpi_scale: f32,
        register_ole_drop: bool,
        gpu_mode: GpuWindowMode<'_>,
    ) -> Result<Self, windows::core::Error> {
        Self::create_internal(
            title,
            class_name,
            wnd_proc,
            win_x,
            win_y,
            width,
            height,
            dpi_scale,
            register_ole_drop,
            gpu_mode,
            true,
        )
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn create_hidden_with_size(
        title: &str,
        class_name: PCWSTR,
        wnd_proc: WndProcFn,
        win_x: i32,
        win_y: i32,
        width: usize,
        height: usize,
        register_ole_drop: bool,
        gpu_mode: GpuWindowMode<'_>,
    ) -> Result<Self, windows::core::Error> {
        Self::create_internal(
            title,
            class_name,
            wnd_proc,
            win_x,
            win_y,
            width,
            height,
            1.0,
            register_ole_drop,
            gpu_mode,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_hidden_with_scale(
        title: &str,
        class_name: PCWSTR,
        wnd_proc: WndProcFn,
        win_x: i32,
        win_y: i32,
        width: usize,
        height: usize,
        dpi_scale: f32,
        register_ole_drop: bool,
        gpu_mode: GpuWindowMode<'_>,
    ) -> Result<Self, windows::core::Error> {
        Self::create_internal(
            title,
            class_name,
            wnd_proc,
            win_x,
            win_y,
            width,
            height,
            dpi_scale,
            register_ole_drop,
            gpu_mode,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn create_internal(
        title: &str,
        class_name: PCWSTR,
        wnd_proc: WndProcFn,
        win_x: i32,
        win_y: i32,
        width: usize,
        height: usize,
        dpi_scale: f32,
        register_ole_drop: bool,
        gpu_mode: GpuWindowMode<'_>,
        show_immediately: bool,
    ) -> Result<Self, windows::core::Error> {
        let dpi_scale = dpi_scale.clamp(0.75, 3.0);
        let title_w: Vec<u16> = std::ffi::OsStr::new(title)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let hinstance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;

            let hicon = LoadIconW(hinstance, PCWSTR(1 as _)).unwrap_or_default();
            let hcursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

            let wnd_class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance.into(),
                hIcon: hicon,
                hCursor: hcursor,
                hIconSm: hicon,
                lpszClassName: class_name,
                ..Default::default()
            };

            RegisterClassExW(&wnd_class);

            let create_hwnd = |ex_style: WINDOW_EX_STYLE| -> Result<HWND, windows::core::Error> {
                CreateWindowExW(
                    ex_style,
                    class_name,
                    PCWSTR(title_w.as_ptr()),
                    WS_POPUP,
                    win_x,
                    win_y,
                    width as i32,
                    height as i32,
                    HWND::default(),
                    None,
                    hinstance,
                    None,
                )
            };

            let mut gpu_opt = None;
            let mut gpu_hwnd_opt = None;

            let allow_host_backdrop = is_system_gpu_host_backdrop_allowed(
                crate::system::power::PowerListener::query_power_status().is_energy_saver,
            );
            let try_gpu_compositor = !matches!(gpu_mode, GpuWindowMode::GdiOnly);

            if try_gpu_compositor {
                // 1. Try Native GPU Composition path first (WS_EX_NOREDIRECTIONBITMAP + HostBackdropBlur).
                // On Windows 10 (< Build 22000), DWMWA_USE_HOSTBACKDROPBRUSH returns E_INVALIDARG and
                // we immediately fall back to GDI frosted-glass without rendering a black box.
                // When Energy Saver / AdvancedEffectsEnabled == false on Windows 11, keep the GPU
                // SwapChain compositor for seamless live recovery but leave HostBackdropBrush disabled.
                let gpu_hwnd =
                    create_hwnd(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP)?;
                let probe_host_backdrop = BOOL(1);
                let dwm_ok = match DwmSetWindowAttribute(
                    gpu_hwnd,
                    DWMWA_USE_HOSTBACKDROPBRUSH,
                    &probe_host_backdrop as *const _ as *const _,
                    size_of::<BOOL>() as u32,
                ) {
                    Ok(()) => true,
                    Err(err) => {
                        let _ = is_host_backdrop_unsupported_hr(err.code().0);
                        false
                    }
                };
                if dwm_ok {
                    if !allow_host_backdrop {
                        // Reset DWMWA_USE_HOSTBACKDROPBRUSH to 0 BEFORE creating GpuBackdropCompositor
                        // so DWM never binds a black host-backdrop slot on Energy Saver startup.
                        let disable_host_backdrop = BOOL(0);
                        let _ = DwmSetWindowAttribute(
                            gpu_hwnd,
                            DWMWA_USE_HOSTBACKDROPBRUSH,
                            &disable_host_backdrop as *const _ as *const _,
                            size_of::<BOOL>() as u32,
                        );
                    }
                    let blur_sigma = super::gpu_backdrop::GPU_BLUR_STANDARD_DEVIATION * dpi_scale;
                    let comp_res = match gpu_mode {
                        GpuWindowMode::Primary => {
                            GpuBackdropCompositor::new_with_blur_and_host_backdrop(
                                gpu_hwnd,
                                width,
                                height,
                                blur_sigma,
                                allow_host_backdrop,
                            )
                        }
                        GpuWindowMode::Shared(shared) => {
                            GpuBackdropCompositor::new_shared_with_blur_and_host_backdrop(
                                gpu_hwnd,
                                width,
                                height,
                                shared,
                                blur_sigma,
                                allow_host_backdrop,
                            )
                        }
                        GpuWindowMode::GdiOnly => unreachable!(),
                    };
                    if let Ok(gpu) = comp_res {
                        if allow_host_backdrop {
                            let enable_host_backdrop = BOOL(1);
                            let _ = DwmSetWindowAttribute(
                                gpu_hwnd,
                                DWMWA_USE_HOSTBACKDROPBRUSH,
                                &enable_host_backdrop as *const _ as *const _,
                                size_of::<BOOL>() as u32,
                            );
                        }
                        gpu_opt = Some(gpu);
                        gpu_hwnd_opt = Some(gpu_hwnd);
                    }
                }
                if gpu_hwnd_opt.is_none() {
                    SKIP_QUIT_ON_FALLBACK_DESTROY.store(true, Ordering::SeqCst);
                    let _ = DestroyWindow(gpu_hwnd);
                    SKIP_QUIT_ON_FALLBACK_DESTROY.store(false, Ordering::SeqCst);
                }
            }

            let (hwnd, hdc_mem, hbitmap, orig_hbitmap, dib_pixels) =
                if let Some(gpu_hwnd) = gpu_hwnd_opt {
                    (
                        gpu_hwnd,
                        HDC::default(),
                        HBITMAP::default(),
                        windows::Win32::Graphics::Gdi::HGDIOBJ::default(),
                        null_mut(),
                    )
                } else {
                    // 2. Graceful fallback to GDI Layered Window + DIBSection
                    let gdi_hwnd = create_hwnd(WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW)?;
                    let hdc_screen = HDC::default();
                    let hdc_mem = CreateCompatibleDC(hdc_screen);
                    if hdc_mem.is_invalid() {
                        let _ = DestroyWindow(gdi_hwnd);
                        return Err(windows::core::Error::from(E_INVALIDARG));
                    }

                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: width as i32,
                            biHeight: -(height as i32), // top-down DIB
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };

                    let mut dib_ptr: *mut std::ffi::c_void = null_mut();
                    let hbitmap = match CreateDIBSection(
                        hdc_mem,
                        &bmi,
                        DIB_RGB_COLORS,
                        &mut dib_ptr,
                        windows::Win32::Foundation::HANDLE::default(),
                        0,
                    ) {
                        Ok(h) => h,
                        Err(e) => {
                            let _ = DeleteDC(hdc_mem);
                            let _ = DestroyWindow(gdi_hwnd);
                            return Err(e);
                        }
                    };

                    let orig_hbm = SelectObject(hdc_mem, hbitmap);
                    gpu_opt = None;
                    (gdi_hwnd, hdc_mem, hbitmap, orig_hbm, dib_ptr as *mut u32)
                };

            // Allow Drag & Drop of files and text directly to the window
            DragAcceptFiles(hwnd, true);
            let mut has_ole_drop = false;
            if register_ole_drop {
                let drop_target: IDropTarget =
                    crate::system::shelf::IslandDropTarget::new(hwnd).into();
                has_ole_drop = RegisterDragDrop(hwnd, &drop_target).is_ok();
            }

            // Exclude our overlay from screen captures & position topmost
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                win_x,
                win_y,
                width as i32,
                height as i32,
                SWP_NOACTIVATE,
            );
            let initial_rgn_rect = if gpu_opt.is_some() {
                apply_gpu_window_rgn(hwnd, None);
                Some(None)
            } else {
                None
            };
            if show_immediately {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }

            Ok(Self {
                hwnd,
                hdc_mem,
                hbitmap,
                orig_hbitmap,
                dib_pixels,
                win_x,
                win_y,
                width,
                height,
                dpi_scale,
                gpu: gpu_opt,
                last_rgn_rect: initial_rgn_rect,
                has_ole_drop,
            })
        }
    }

    /// Resizes backing GPU SwapChain or GDI DIBSection for dynamic DPI / monitor changes without holding UI locks during SetWindowPos.
    pub fn resize_buffers(&mut self, new_w: usize, new_h: usize, dpi_scale: f32) {
        let nw = new_w.max(1);
        let nh = new_h.max(1);
        let s = dpi_scale.clamp(0.75, 3.0);
        let size_changed = self.width != nw || self.height != nh;
        let scale_changed = (self.dpi_scale - s).abs() > 0.01;
        self.dpi_scale = s;
        if !size_changed && !scale_changed {
            return;
        }
        self.last_rgn_rect = None;

        if let Some(gpu) = self.gpu.as_mut() {
            let blur_sigma = super::gpu_backdrop::GPU_BLUR_STANDARD_DEVIATION * s;
            if gpu.resize(nw, nh, blur_sigma).is_ok() {
                self.width = nw;
                self.height = nh;
            }
            return;
        }

        if size_changed && !self.hdc_mem.is_invalid() {
            unsafe {
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: nw as i32,
                        biHeight: -(nh as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut dib_ptr: *mut std::ffi::c_void = null_mut();
                if let Ok(new_hbm) = CreateDIBSection(
                    self.hdc_mem,
                    &bmi,
                    DIB_RGB_COLORS,
                    &mut dib_ptr,
                    windows::Win32::Foundation::HANDLE::default(),
                    0,
                ) {
                    SelectObject(self.hdc_mem, new_hbm);
                    if !self.hbitmap.is_invalid() {
                        let _ = DeleteObject(self.hbitmap);
                    }
                    self.hbitmap = new_hbm;
                    self.dib_pixels = dib_ptr as *mut u32;
                    self.width = nw;
                    self.height = nh;
                }
            }
        }
    }

    /// Repositions the layered window to new screen coordinates (e.g. across multiple monitors)
    #[allow(dead_code)]
    pub fn move_to(&mut self, new_x: i32, new_y: i32) {
        if self.win_x != new_x || self.win_y != new_y {
            self.win_x = new_x;
            self.win_y = new_y;
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                    self.hwnd,
                    windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST,
                    new_x,
                    new_y,
                    self.width as i32,
                    self.height as i32,
                    windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
                );
            }
        }
    }

    /// Presents the PixelBuffer either via Native GPU SwapChain (dirty-rect optimized) or fallback GDI UpdateLayeredWindow
    pub fn update_layered_surface(&mut self, buffer: &[u32], dirty: Option<(u32, u32, u32, u32)>) {
        if let Some(gpu) = &mut self.gpu {
            gpu.present_ui_buffer(buffer, dirty);
            return;
        }

        if self.dib_pixels.is_null() || buffer.len() != self.width * self.height {
            return;
        }

        unsafe {
            // Copy pixels directly to DIB memory
            std::ptr::copy_nonoverlapping(
                buffer.as_ptr(),
                self.dib_pixels,
                self.width * self.height,
            );

            let pt_dst = POINT {
                x: self.win_x,
                y: self.win_y,
            };
            let size = SIZE {
                cx: self.width as i32,
                cy: self.height as i32,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };

            let _ = windows::Win32::UI::WindowsAndMessaging::UpdateLayeredWindow(
                self.hwnd,
                HDC::default(),
                Some(&pt_dst),
                Some(&size),
                self.hdc_mem,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for Win32LayeredWindow {
    fn drop(&mut self) {
        self.gpu.take();
        unsafe {
            if self.has_ole_drop {
                let _ = RevokeDragDrop(self.hwnd);
            }
            if !self.hdc_mem.is_invalid() && !self.orig_hbitmap.is_invalid() {
                SelectObject(self.hdc_mem, self.orig_hbitmap);
            }
            if !self.hbitmap.is_invalid() {
                let _ = DeleteObject(self.hbitmap);
            }
            if !self.hdc_mem.is_invalid() {
                let _ = DeleteDC(self.hdc_mem);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_gpu_dirty_rect() {
        let pill_rect = compute_gpu_dirty_rect(
            Some((
                BackdropClipShape::FloatingPill {
                    x: 292.0,
                    y: 8.0,
                    w: 236.0,
                    h: 32.0,
                    r: 16.0,
                },
                1.0,
            )),
            None,
        );
        assert_eq!(pill_rect, Some((282, 0, 538, 52)));

        let notch_with_sub_rect = compute_gpu_dirty_rect(
            Some((
                BackdropClipShape::TopNotch {
                    x: 292.0,
                    w: 236.0,
                    h: 32.0,
                    r: 16.0,
                },
                1.0,
            )),
            Some((300.0, 50.0, 220.0, 34.0, 17.0, 1.0)),
        );
        assert_eq!(notch_with_sub_rect, Some((274, 0, 546, 96)));

        assert_eq!(compute_gpu_dirty_rect(None, None), None);
        assert!(rect_contains(
            Some((200, 0, 620, 220)),
            Some((282, 0, 538, 52))
        ));
        assert!(!rect_contains(
            Some((282, 0, 538, 52)),
            Some((274, 0, 546, 96))
        ));
        assert!(rect_contains(None, None));
        assert!(!rect_contains(None, Some((282, 0, 538, 52))));
    }

    #[test]
    fn test_should_expand_animating_rgn() {
        // Shrinking inside an already-larger region must not re-expand SetWindowRgn
        assert!(!should_expand_animating_rgn(
            Some((140, 0, 680, 180)),
            Some((220, 0, 600, 48))
        ));
        // Expanding past the current region must trigger expansion
        assert!(should_expand_animating_rgn(
            Some((260, 0, 560, 52)),
            Some((180, 0, 640, 176))
        ));
        assert!(should_expand_animating_rgn(None, Some((260, 0, 560, 52))));
    }

    #[test]
    fn test_is_host_backdrop_unsupported_hr() {
        assert!(is_host_backdrop_unsupported_hr(E_INVALIDARG.0));
        assert!(!is_host_backdrop_unsupported_hr(0));
    }

    #[test]
    fn test_should_use_gpu_host_backdrop() {
        assert!(should_use_gpu_host_backdrop(true, true, false));
        assert!(!should_use_gpu_host_backdrop(false, true, false));
        assert!(!should_use_gpu_host_backdrop(true, false, false));
        assert!(!should_use_gpu_host_backdrop(false, false, false));
        assert!(!should_use_gpu_host_backdrop(true, true, true));
        assert!(!should_use_gpu_host_backdrop(false, true, true));
        assert!(!should_use_gpu_host_backdrop(true, false, true));
        assert!(!should_use_gpu_host_backdrop(false, false, true));
    }
}
