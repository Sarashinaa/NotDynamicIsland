//! Real-time Backdrop Lens Diffusion (Optical Background Blur)
//! Captures desktop behind the layered window and applies an in-house fast optical blur
//! with zero noise, zero frosted gray haze, and strict sub-pixel SDF curve masking.

use std::mem::size_of;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, COLORONCOLOR, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HDC, ReleaseDC, SRCCOPY,
    SelectObject, SetStretchBltMode, StretchBlt,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_APP_LUMINANCE_READY: u32 = crate::platform::messages::WM_APP_LUMINANCE_READY;

pub struct BackdropBlur {
    pub raw_buffer: Vec<u32>,
    pub blurred_buffer: Vec<u32>,
    pub temp_buffer: Vec<u32>,
    pub width: usize,
    pub height: usize,
    pub scale: usize,
    pub dpi_scale: f32,
    probe_only: bool,
    hdc_mem: HDC,
    hbitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    orig_hbitmap: windows::Win32::Graphics::Gdi::HGDIOBJ,
}

// SAFETY: `BackdropBlur` owns an exclusive memory DC and DIB section that are never shared
// concurrently; moving it to a worker thread transfers sole ownership of those GDI handles.
unsafe impl Send for BackdropBlur {}

impl BackdropBlur {
    fn create_with_scale(
        full_width: usize,
        full_height: usize,
        scale: usize,
        probe_only: bool,
        dpi_scale: f32,
    ) -> Self {
        let width = (full_width / scale).max(1);
        let height = (full_height / scale).max(1);
        let size = width * height;
        unsafe {
            let hdc_screen = GetDC(HWND::default());
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            let hbitmap = CreateCompatibleBitmap(hdc_screen, width as i32, height as i32);
            let orig_hbitmap = SelectObject(hdc_mem, hbitmap);
            ReleaseDC(HWND::default(), hdc_screen);

            Self {
                raw_buffer: if probe_only {
                    Vec::new()
                } else {
                    vec![0; size]
                },
                blurred_buffer: vec![0; size],
                temp_buffer: if probe_only {
                    Vec::new()
                } else {
                    vec![0; size]
                },
                width,
                height,
                scale,
                dpi_scale: dpi_scale.clamp(0.75, 3.0),
                probe_only,
                hdc_mem,
                hbitmap,
                orig_hbitmap,
            }
        }
    }

    #[allow(dead_code)]
    pub fn new(full_width: usize, full_height: usize) -> Self {
        Self::create_with_scale(full_width, full_height, 2, false, 1.0)
    }

    /// Lightweight 8x-downsampled backdrop probe (~12-40 KB) used purely for ITU-R BT.601 luminance contrast
    /// when Native GPU Composition handles optical blur directly on GPU.
    #[allow(dead_code)]
    pub fn new_luminance_probe(full_width: usize, full_height: usize) -> Self {
        Self::create_with_scale(full_width, full_height, 8, true, 1.0)
    }

    pub fn new_scaled(phys_width: usize, phys_height: usize, dpi_scale: f32) -> Self {
        Self::create_with_scale(phys_width, phys_height, 2, false, dpi_scale)
    }

    pub fn new_luminance_probe_scaled(
        phys_width: usize,
        phys_height: usize,
        dpi_scale: f32,
    ) -> Self {
        Self::create_with_scale(phys_width, phys_height, 8, true, dpi_scale)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_probe_only(&self) -> bool {
        self.probe_only
    }

    pub fn set_probe_only(
        &mut self,
        probe_only: bool,
        phys_width: usize,
        phys_height: usize,
        dpi_scale: f32,
    ) {
        self.dpi_scale = dpi_scale.clamp(0.75, 3.0);
        if self.probe_only == probe_only {
            self.resize_scaled(phys_width, phys_height, self.dpi_scale);
            return;
        }
        self.probe_only = probe_only;
        self.scale = if probe_only { 8 } else { 2 };
        let new_w = (phys_width / self.scale).max(1);
        let new_h = (phys_height / self.scale).max(1);
        let size = new_w * new_h;
        if !self.hdc_mem.is_invalid() {
            unsafe {
                let hdc_screen = GetDC(HWND::default());
                let new_hbm = CreateCompatibleBitmap(hdc_screen, new_w as i32, new_h as i32);
                ReleaseDC(HWND::default(), hdc_screen);
                if !new_hbm.is_invalid() {
                    let _ = SelectObject(self.hdc_mem, new_hbm);
                    if !self.hbitmap.is_invalid() {
                        let _ = DeleteObject(self.hbitmap);
                    }
                    self.hbitmap = new_hbm;
                }
            }
        }
        self.width = new_w;
        self.height = new_h;
        if probe_only {
            self.raw_buffer.clear();
            self.raw_buffer.shrink_to_fit();
            self.temp_buffer.clear();
            self.temp_buffer.shrink_to_fit();
        } else {
            self.raw_buffer.resize(size, 0);
            self.temp_buffer.resize(size, 0);
        }
        self.blurred_buffer.resize(size, 0);
        self.blurred_buffer.fill(0);
    }

    pub fn resize_scaled(&mut self, phys_width: usize, phys_height: usize, dpi_scale: f32) {
        self.dpi_scale = dpi_scale.clamp(0.75, 3.0);
        let new_w = (phys_width / self.scale).max(1);
        let new_h = (phys_height / self.scale).max(1);
        if new_w == self.width && new_h == self.height {
            return;
        }
        let size = new_w * new_h;
        unsafe {
            let hdc_screen = GetDC(HWND::default());
            let new_hbm = CreateCompatibleBitmap(hdc_screen, new_w as i32, new_h as i32);
            ReleaseDC(HWND::default(), hdc_screen);
            if !new_hbm.is_invalid() {
                let _ = SelectObject(self.hdc_mem, new_hbm);
                if !self.hbitmap.is_invalid() {
                    let _ = DeleteObject(self.hbitmap);
                }
                self.hbitmap = new_hbm;
            }
        }
        self.width = new_w;
        self.height = new_h;
        if self.probe_only {
            self.raw_buffer.clear();
            self.temp_buffer.clear();
        } else {
            self.raw_buffer.resize(size, 0);
            self.temp_buffer.resize(size, 0);
        }
        self.blurred_buffer.resize(size, 0);
        self.blurred_buffer.fill(0);
    }

    fn blit_screen_to_buf(&self, screen_x: i32, screen_y: i32, dst: &mut [u32]) {
        if dst.len() < self.width * self.height {
            return;
        }
        unsafe {
            let hdc_screen = GetDC(HWND::default());
            let _ = SetStretchBltMode(self.hdc_mem, COLORONCOLOR);
            let _ = StretchBlt(
                self.hdc_mem,
                0,
                0,
                self.width as i32,
                self.height as i32,
                hdc_screen,
                screen_x,
                screen_y,
                (self.width * self.scale) as i32,
                (self.height * self.scale) as i32,
                SRCCOPY,
            );
            ReleaseDC(HWND::default(), hdc_screen);

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: self.width as i32,
                    biHeight: -(self.height as i32), // Top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            GetDIBits(
                self.hdc_mem,
                self.hbitmap,
                0,
                self.height as u32,
                Some(dst.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
        }
    }

    /// Captures the desktop region directly behind (x, y) with hardware-assisted 2x downsampling and CPU optical blur
    pub fn capture(&mut self, screen_x: i32, screen_y: i32) {
        let len = self.width * self.height;
        if self.raw_buffer.len() < len {
            self.raw_buffer.resize(len, 0);
        }
        if self.temp_buffer.len() < len {
            self.temp_buffer.resize(len, 0);
        }
        if self.blurred_buffer.len() < len {
            self.blurred_buffer.resize(len, 0);
        }
        let w = self.width;
        let h = self.height;
        let mut raw = std::mem::take(&mut self.raw_buffer);
        self.blit_screen_to_buf(screen_x, screen_y, &mut raw[..w * h]);
        self.raw_buffer = raw;

        // Apply 2-stage optical blur (radius 4*dpi_scale on 2x downscaled buffer equals radius 8*dpi_scale at full resolution)
        let r = (4.0 * self.dpi_scale).round().max(1.0) as usize;
        self.apply_optical_blur(r);
    }

    /// Captures a coarse 8x downsampled region directly into `blurred_buffer` with zero CPU blur passes.
    pub fn capture_luminance_only(&mut self, screen_x: i32, screen_y: i32) {
        let len = self.width * self.height;
        if self.blurred_buffer.len() < len {
            self.blurred_buffer.resize(len, 0);
        }
        let mut buf = std::mem::take(&mut self.blurred_buffer);
        self.blit_screen_to_buf(screen_x, screen_y, &mut buf[..len]);
        self.blurred_buffer = buf;
    }

    pub fn apply_probe_buffer(
        &mut self,
        buf: Vec<u32>,
        width: usize,
        height: usize,
        dpi_scale: f32,
    ) {
        self.blurred_buffer = buf;
        self.width = width;
        self.height = height;
        self.dpi_scale = dpi_scale.clamp(0.75, 3.0);
    }

    /// Fast optical lens diffusion: 2-stage cascaded box blur approximating Gaussian filter (O(N) per pixel)
    pub fn apply_optical_blur(&mut self, radius: usize) {
        let w = self.width;
        let h = self.height;
        let r = radius.max(1);

        // Stage 1: raw_buffer -> temp_buffer (H) -> blurred_buffer (V)
        Self::box_blur_h(&self.raw_buffer, &mut self.temp_buffer, w, h, r);
        Self::box_blur_v(&self.temp_buffer, &mut self.blurred_buffer, w, h, r);

        // Stage 2: blurred_buffer -> temp_buffer (H) -> blurred_buffer (V)
        // Two cascaded box blurs yield a smooth quadratic B-spline blur (silky glass diffusion)
        Self::box_blur_h(&self.blurred_buffer, &mut self.temp_buffer, w, h, r);
        Self::box_blur_v(&self.temp_buffer, &mut self.blurred_buffer, w, h, r);
    }

    #[inline(always)]
    fn box_blur_h(src: &[u32], dst: &mut [u32], w: usize, h: usize, r: usize) {
        let div = (2 * r + 1) as u32;
        for y in 0..h {
            let row_offset = y * w;
            let first_pixel = src[row_offset];
            let f_r = (first_pixel >> 16) & 0xFF;
            let f_g = (first_pixel >> 8) & 0xFF;
            let f_b = first_pixel & 0xFF;

            let mut sum_r = f_r * (r as u32 + 1);
            let mut sum_g = f_g * (r as u32 + 1);
            let mut sum_b = f_b * (r as u32 + 1);

            for x in 1..=r.min(w - 1) {
                let px = src[row_offset + x];
                sum_r += (px >> 16) & 0xFF;
                sum_g += (px >> 8) & 0xFF;
                sum_b += px & 0xFF;
            }

            for x in 0..w {
                let avg_r = sum_r / div;
                let avg_g = sum_g / div;
                let avg_b = sum_b / div;
                dst[row_offset + x] = (0xFF << 24) | (avg_r << 16) | (avg_g << 8) | avg_b;

                let left_idx = x.saturating_sub(r);
                let right_idx = (x + r + 1).min(w - 1);

                let left_px = src[row_offset + left_idx];
                let right_px = src[row_offset + right_idx];

                sum_r = sum_r + ((right_px >> 16) & 0xFF) - ((left_px >> 16) & 0xFF);
                sum_g = sum_g + ((right_px >> 8) & 0xFF) - ((left_px >> 8) & 0xFF);
                sum_b = sum_b + (right_px & 0xFF) - (left_px & 0xFF);
            }
        }
    }

    #[inline(always)]
    fn box_blur_v(src: &[u32], dst: &mut [u32], w: usize, h: usize, r: usize) {
        let div = (2 * r + 1) as u32;
        for x in 0..w {
            let first_pixel = src[x];
            let f_r = (first_pixel >> 16) & 0xFF;
            let f_g = (first_pixel >> 8) & 0xFF;
            let f_b = first_pixel & 0xFF;

            let mut sum_r = f_r * (r as u32 + 1);
            let mut sum_g = f_g * (r as u32 + 1);
            let mut sum_b = f_b * (r as u32 + 1);

            for y in 1..=r.min(h - 1) {
                let px = src[y * w + x];
                sum_r += (px >> 16) & 0xFF;
                sum_g += (px >> 8) & 0xFF;
                sum_b += px & 0xFF;
            }

            for y in 0..h {
                let avg_r = sum_r / div;
                let avg_g = sum_g / div;
                let avg_b = sum_b / div;
                dst[y * w + x] = (0xFF << 24) | (avg_r << 16) | (avg_g << 8) | avg_b;

                let top_idx = y.saturating_sub(r);
                let bottom_idx = (y + r + 1).min(h - 1);

                let top_px = src[top_idx * w + x];
                let bottom_px = src[bottom_idx * w + x];

                sum_r = sum_r + ((bottom_px >> 16) & 0xFF) - ((top_px >> 16) & 0xFF);
                sum_g = sum_g + ((bottom_px >> 8) & 0xFF) - ((top_px >> 8) & 0xFF);
                sum_b = sum_b + (bottom_px & 0xFF) - (top_px & 0xFF);
            }
        }
    }

    #[inline(always)]
    pub fn get_blurred_pixel(&self, x: usize, y: usize) -> (u8, u8, u8) {
        if self.width == 0 || self.height == 0 {
            return (0, 0, 0);
        }
        let down_x = (if self.scale > 1 { x / self.scale } else { x }).min(self.width - 1);
        let down_y = (if self.scale > 1 { y / self.scale } else { y }).min(self.height - 1);
        let px = self.blurred_buffer[down_y * self.width + down_x];
        (
            ((px >> 16) & 0xFF) as u8,
            ((px >> 8) & 0xFF) as u8,
            (px & 0xFF) as u8,
        )
    }

    /// Computes the average perceived luminance (ITU-R BT.601) of the desktop backdrop in the given bounding box.
    /// Returns 0.0 to 255.0. Luminance > 135.0 indicates bright background requiring dark charcoal text.
    pub fn get_region_luminance(&self, x: f32, y: f32, w: f32, h: f32) -> f32 {
        if self.width == 0 || self.height == 0 || w <= 0.0 || h <= 0.0 {
            return 0.0;
        }

        let s = self.dpi_scale;
        let x = x * s;
        let y = y * s;
        let w = w * s;
        let h = h * s;
        let inset_x = 8.0 * s;
        let inset_y = 4.0 * s;
        let start_x = (x + inset_x).max(0.0) as usize;
        let end_x = (x + w - inset_x).max(start_x as f32) as usize;
        let start_y = (y + inset_y).max(0.0) as usize;
        let end_y = (y + h - inset_y).max(start_y as f32) as usize;

        let span_x = end_x.saturating_sub(start_x);
        let span_y = end_y.saturating_sub(start_y);
        let step_x = (span_x / 16).max(2);
        let step_y = (span_y / 4).max(1);

        let mut total_lum = 0.0f32;
        let mut count = 0usize;

        for sy in (start_y..=end_y).step_by(step_y) {
            for sx in (start_x..=end_x).step_by(step_x) {
                let (r, g, b) = self.get_blurred_pixel(sx, sy);
                let lum = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);
                total_lum += lum;
                count += 1;
            }
        }

        if count > 0 {
            total_lum / (count as f32)
        } else {
            0.0
        }
    }
}

#[inline]
pub(crate) fn average_bt601_luminance(pixels: &[u32]) -> f32 {
    if pixels.is_empty() {
        return 0.0;
    }
    let mut total = 0.0f32;
    for &px in pixels {
        let r = ((px >> 16) & 0xFF) as f32;
        let g = ((px >> 8) & 0xFF) as f32;
        let b = (px & 0xFF) as f32;
        total += 0.299 * r + 0.587 * g + 0.114 * b;
    }
    total / (pixels.len() as f32)
}

impl Drop for BackdropBlur {
    fn drop(&mut self) {
        // SAFETY: Deselect our bitmap before deleting it and the compatible DC.
        unsafe {
            if !self.hdc_mem.is_invalid() && !self.orig_hbitmap.is_invalid() {
                SelectObject(self.hdc_mem, self.orig_hbitmap);
            }
            if !self.hbitmap.is_invalid() {
                let _ = DeleteObject(self.hbitmap);
            }
            if !self.hdc_mem.is_invalid() {
                let _ = DeleteDC(self.hdc_mem);
            }
        }
    }
}

pub struct LuminanceProbeResult {
    pub island_buf: Vec<u32>,
    pub island_w: usize,
    pub island_h: usize,
    pub island_dpi_scale: f32,
    pub dock_luminance: Option<f32>,
    pub tray_luminance: Option<f32>,
}

struct ProbeRequest {
    screen_x: i32,
    screen_y: i32,
    phys_w: usize,
    phys_h: usize,
    dpi_scale: f32,
    island_rect: (f32, f32, f32, f32),
    sub_rect: Option<(f32, f32, f32, f32)>,
    dock_rect: Option<(i32, i32, i32, i32)>,
    tray_rect: Option<(i32, i32, i32, i32)>,
    force_notify: bool,
}

#[inline]
pub(crate) fn compute_probe_polarity(
    probe: &BackdropBlur,
    island_rect: (f32, f32, f32, f32),
    sub_rect: Option<(f32, f32, f32, f32)>,
    dock_lum: Option<f32>,
    tray_lum: Option<f32>,
    prev_sub_light: bool,
) -> (bool, bool, Option<bool>, Option<bool>) {
    let (ix, iy, iw, ih) = island_rect;
    let island_light = probe.get_region_luminance(ix, iy, iw, ih) > 135.0;
    let sub_light = sub_rect
        .map(|(sx, sy, sw, sh)| probe.get_region_luminance(sx, sy, sw, sh) > 135.0)
        .unwrap_or(prev_sub_light);
    (
        island_light,
        sub_light,
        dock_lum.map(|l| l > 135.0),
        tray_lum.map(|l| l > 135.0),
    )
}

struct ProbeShared {
    pending: Option<ProbeRequest>,
    latest: Option<LuminanceProbeResult>,
    stop: bool,
}

struct MiniLumSampler {
    hdc_mem: HDC,
    hbitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    orig_hbitmap: windows::Win32::Graphics::Gdi::HGDIOBJ,
    buf: Vec<u32>,
}

impl MiniLumSampler {
    const W: usize = 16;
    const H: usize = 4;

    fn new() -> Self {
        unsafe {
            let hdc_screen = GetDC(HWND::default());
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            let hbitmap = CreateCompatibleBitmap(hdc_screen, Self::W as i32, Self::H as i32);
            let orig_hbitmap = SelectObject(hdc_mem, hbitmap);
            ReleaseDC(HWND::default(), hdc_screen);
            Self {
                hdc_mem,
                hbitmap,
                orig_hbitmap,
                buf: vec![0u32; Self::W * Self::H],
            }
        }
    }

    fn sample_rect(&mut self, rect: (i32, i32, i32, i32)) -> f32 {
        let (sx, sy, sw, sh) = rect;
        if sw <= 0 || sh <= 0 || self.hdc_mem.is_invalid() || self.hbitmap.is_invalid() {
            return 0.0;
        }
        unsafe {
            let hdc_screen = GetDC(HWND::default());
            let _ = SetStretchBltMode(self.hdc_mem, COLORONCOLOR);
            let _ = StretchBlt(
                self.hdc_mem,
                0,
                0,
                Self::W as i32,
                Self::H as i32,
                hdc_screen,
                sx,
                sy,
                sw,
                sh,
                SRCCOPY,
            );
            ReleaseDC(HWND::default(), hdc_screen);

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: Self::W as i32,
                    biHeight: -(Self::H as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            GetDIBits(
                self.hdc_mem,
                self.hbitmap,
                0,
                Self::H as u32,
                Some(self.buf.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
        }
        average_bt601_luminance(&self.buf)
    }
}

impl Drop for MiniLumSampler {
    fn drop(&mut self) {
        // SAFETY: Deselect our bitmap before deleting it and the compatible DC.
        unsafe {
            if !self.hdc_mem.is_invalid() && !self.orig_hbitmap.is_invalid() {
                SelectObject(self.hdc_mem, self.orig_hbitmap);
            }
            if !self.hbitmap.is_invalid() {
                let _ = DeleteObject(self.hbitmap);
            }
            if !self.hdc_mem.is_invalid() {
                let _ = DeleteDC(self.hdc_mem);
            }
        }
    }
}

pub fn sample_screen_rect_luminance(rect: (i32, i32, i32, i32)) -> f32 {
    let mut sampler = MiniLumSampler::new();
    sampler.sample_rect(rect)
}

/// Off-thread 8x-downsampled desktop luminance probe so GPU mode never stalls the Win32 UI loop
/// on synchronous `StretchBlt` / `GetDIBits` readbacks.
pub struct AsyncLuminanceProbe {
    shared: Arc<(Mutex<ProbeShared>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl AsyncLuminanceProbe {
    pub fn new(hwnd: HWND, phys_w: usize, phys_h: usize, dpi_scale: f32) -> Self {
        let hwnd_raw = hwnd.0 as isize;
        let shared = Arc::new((
            Mutex::new(ProbeShared {
                pending: None,
                latest: None,
                stop: false,
            }),
            Condvar::new(),
        ));
        let shared_bg = Arc::clone(&shared);
        let worker = std::thread::Builder::new()
            .name("ndi-lum-probe".into())
            .spawn(move || {
                let mut probe = BackdropBlur::new_luminance_probe_scaled(phys_w, phys_h, dpi_scale);
                let mut mini_sampler = MiniLumSampler::new();
                let mut last_polarity: Option<(bool, bool, Option<bool>, Option<bool>)> = None;
                let (lock, cvar) = &*shared_bg;
                loop {
                    let req = {
                        let Ok(mut guard) = lock.lock() else {
                            break;
                        };
                        while guard.pending.is_none() && !guard.stop {
                            guard = match cvar.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if guard.stop {
                            break;
                        }
                        guard.pending.take()
                    };

                    if let Some(req) = req {
                        probe.resize_scaled(req.phys_w, req.phys_h, req.dpi_scale);
                        probe.capture_luminance_only(req.screen_x, req.screen_y);
                        let dock_luminance = req.dock_rect.map(|r| mini_sampler.sample_rect(r));
                        let tray_luminance = req.tray_rect.map(|r| mini_sampler.sample_rect(r));
                        let prev_sub = last_polarity.map(|p| p.1).unwrap_or(false);
                        let next_pol = compute_probe_polarity(
                            &probe,
                            req.island_rect,
                            req.sub_rect,
                            dock_luminance,
                            tray_luminance,
                            prev_sub,
                        );
                        if req.force_notify || last_polarity != Some(next_pol) {
                            last_polarity = Some(next_pol);
                            let payload = LuminanceProbeResult {
                                island_buf: probe.blurred_buffer.clone(),
                                island_w: probe.width,
                                island_h: probe.height,
                                island_dpi_scale: probe.dpi_scale,
                                dock_luminance,
                                tray_luminance,
                            };
                            if let Ok(mut guard) = lock.lock() {
                                guard.latest = Some(payload);
                            }
                            if hwnd_raw != 0 {
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(hwnd_raw as *mut _),
                                        WM_APP_LUMINANCE_READY,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                    }
                }
            })
            .ok();

        Self { shared, worker }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn request(
        &self,
        screen_x: i32,
        screen_y: i32,
        phys_w: usize,
        phys_h: usize,
        dpi_scale: f32,
        island_rect: (f32, f32, f32, f32),
        sub_rect: Option<(f32, f32, f32, f32)>,
        dock_rect: Option<(i32, i32, i32, i32)>,
        tray_rect: Option<(i32, i32, i32, i32)>,
        force_notify: bool,
    ) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            let merged_force = force_notify
                || guard
                    .pending
                    .as_ref()
                    .map(|p| p.force_notify)
                    .unwrap_or(false);
            guard.pending = Some(ProbeRequest {
                screen_x,
                screen_y,
                phys_w,
                phys_h,
                dpi_scale,
                island_rect,
                sub_rect,
                dock_rect,
                tray_rect,
                force_notify: merged_force,
            });
            cvar.notify_one();
        }
    }

    pub fn take_latest(&self) -> Option<LuminanceProbeResult> {
        let (lock, _) = &*self.shared;
        lock.lock().ok().and_then(|mut g| g.latest.take())
    }
}

impl Drop for AsyncLuminanceProbe {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.stop = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::buffer::PixelBuffer;
    use crate::render::primitives::*;
    use crate::render::text::TextRenderer;
    use std::fs::File;
    use std::io::Write;

    fn save_bmp(path: &str, buf: &PixelBuffer) {
        let w = buf.width as u32;
        let h = buf.height as u32;
        let file_size = 54 + (w * h * 4);
        let mut header = [0u8; 54];
        header[0] = b'B';
        header[1] = b'M';
        header[2..6].copy_from_slice(&file_size.to_le_bytes());
        header[10..14].copy_from_slice(&54u32.to_le_bytes());
        header[14..18].copy_from_slice(&40u32.to_le_bytes());
        header[18..22].copy_from_slice(&(w as i32).to_le_bytes());
        header[22..26].copy_from_slice(&(-(h as i32)).to_le_bytes()); // Top-down
        header[26..28].copy_from_slice(&1u16.to_le_bytes());
        header[28..30].copy_from_slice(&32u16.to_le_bytes());
        header[30..34].copy_from_slice(&0u32.to_le_bytes());
        header[34..38].copy_from_slice(&(w * h * 4).to_le_bytes());

        let mut f = File::create(path).unwrap();
        f.write_all(&header).unwrap();
        let slice: &[u8] = unsafe {
            std::slice::from_raw_parts(buf.data.as_ptr() as *const u8, buf.data.len() * 4)
        };
        f.write_all(slice).unwrap();
    }

    #[test]
    #[ignore = "Manual BMP visual comparison dump"]
    fn test_render_lens_diffusion_comparison() {
        let w = 820;
        let h = 340;

        // 1. Create a simulated desktop background with wallpaper gradient + distracting text
        let mut bg = PixelBuffer::new(w, h);
        for y in 0..h {
            let t = y as f32 / h as f32;
            let r = (20.0 + t * 30.0) as u32;
            let g = (40.0 + t * 50.0) as u32;
            let b = (90.0 + t * 80.0) as u32;
            for x in 0..w {
                bg.data[y * w + x] = (0xFF << 24) | (r << 16) | (g << 8) | b;
            }
        }

        let tr = TextRenderer::new();
        // High-contrast white and yellow text that would normally clash behind the notch
        tr.draw_text(
            &mut bg,
            "CONFIDENTIAL REPORT 2026: FINANCIAL ARCHITECTURE",
            60.0,
            45.0,
            22.0,
            Color::WHITE,
            true,
        );
        tr.draw_text(
            &mut bg,
            "Quarterly Earnings Overview & Executive Strategy Planning Document",
            80.0,
            85.0,
            20.0,
            Color::rgba(255, 230, 120, 1.0),
            false,
        );
        tr.draw_text(
            &mut bg,
            "All departments must submit their reports by end of this week",
            100.0,
            125.0,
            19.0,
            Color::WHITE,
            false,
        );
        tr.draw_text(
            &mut bg,
            "System benchmark metrics: Latency < 1ms, Memory footprint 6.2 MB",
            70.0,
            165.0,
            21.0,
            Color::rgba(140, 220, 255, 1.0),
            true,
        );
        tr.draw_text(
            &mut bg,
            "Do not share this link with unauthorized external parties",
            90.0,
            205.0,
            18.0,
            Color::WHITE,
            false,
        );

        // 2. Prepare BackdropBlur with this background
        let mut bd = BackdropBlur {
            raw_buffer: bg.data.clone(),
            blurred_buffer: vec![0; w * h],
            temp_buffer: vec![0; w * h],
            width: w,
            height: h,
            scale: 1,
            dpi_scale: 1.0,
            probe_only: false,
            hdc_mem: windows::Win32::Graphics::Gdi::HDC::default(),
            hbitmap: windows::Win32::Graphics::Gdi::HBITMAP::default(),
            orig_hbitmap: windows::Win32::Graphics::Gdi::HGDIOBJ::default(),
        };
        bd.apply_optical_blur(8);

        // 3. Render 3 test images:
        // A) Current Light Mode (Without blur)
        let mut img_light_noblur = bg.clone();
        let mut notch_buf = PixelBuffer::new(w, h);
        draw_top_notch_liquid_glass_core(&mut notch_buf, 110.0, 600.0, 220.0, 36.0, 1.0, 0.0);
        tr.draw_text(
            &mut notch_buf,
            "Happily ever after",
            200.0,
            60.0,
            24.0,
            Color::WHITE,
            true,
        );
        tr.draw_text(
            &mut notch_buf,
            "Sample Artist",
            200.0,
            95.0,
            16.0,
            Color::rgba(255, 255, 255, 0.7),
            false,
        );
        tr.draw_text(
            &mut notch_buf,
            "kazoe kirenai hoshikuzu no naka",
            430.0,
            80.0,
            18.0,
            Color::WHITE,
            false,
        );
        // Composite onto bg
        for py in 0..h {
            for px in 0..w {
                let p = notch_buf.data[py * w + px];
                let a = ((p >> 24) & 0xFF) as f32 / 255.0;
                if a > 0.0 {
                    img_light_noblur.blend_pixel(
                        px,
                        py,
                        ((p >> 16) & 0xFF) as u8,
                        ((p >> 8) & 0xFF) as u8,
                        (p & 0xFF) as u8,
                        a,
                    );
                }
            }
        }
        let out_dir = std::env::temp_dir();
        save_bmp(
            &out_dir.join("compare_light_NO_blur.bmp").to_string_lossy(),
            &img_light_noblur,
        );

        // B) Experimental Light Mode (WITH Lens Diffusion Blur)
        let mut img_light_blur = bg.clone();
        let mut notch_blur_buf = PixelBuffer::new(w, h);
        draw_top_notch_liquid_glass_with_backdrop(
            &mut notch_blur_buf,
            110.0,
            600.0,
            220.0,
            36.0,
            1.0,
            0.0,
            &bd,
        );
        tr.draw_text(
            &mut notch_blur_buf,
            "Happily ever after",
            200.0,
            60.0,
            24.0,
            Color::WHITE,
            true,
        );
        tr.draw_text(
            &mut notch_blur_buf,
            "Sample Artist",
            200.0,
            95.0,
            16.0,
            Color::rgba(255, 255, 255, 0.7),
            false,
        );
        tr.draw_text(
            &mut notch_blur_buf,
            "kazoe kirenai hoshikuzu no naka",
            430.0,
            80.0,
            18.0,
            Color::WHITE,
            false,
        );
        for py in 0..h {
            for px in 0..w {
                let p = notch_blur_buf.data[py * w + px];
                let a = ((p >> 24) & 0xFF) as f32 / 255.0;
                if a > 0.0 {
                    img_light_blur.blend_pixel(
                        px,
                        py,
                        ((p >> 16) & 0xFF) as u8,
                        ((p >> 8) & 0xFF) as u8,
                        (p & 0xFF) as u8,
                        a,
                    );
                }
            }
        }
        save_bmp(
            &out_dir
                .join("compare_light_WITH_blur.bmp")
                .to_string_lossy(),
            &img_light_blur,
        );

        // C) Experimental Dark Mode (WITH Lens Diffusion Blur)
        let mut img_dark_blur = bg.clone();
        let mut notch_dark_buf = PixelBuffer::new(w, h);
        draw_top_notch_liquid_glass_with_backdrop(
            &mut notch_dark_buf,
            110.0,
            600.0,
            220.0,
            36.0,
            1.0,
            1.0,
            &bd,
        );
        tr.draw_text(
            &mut notch_dark_buf,
            "Happily ever after",
            200.0,
            60.0,
            24.0,
            Color::WHITE,
            true,
        );
        tr.draw_text(
            &mut notch_dark_buf,
            "Sample Artist",
            200.0,
            95.0,
            16.0,
            Color::rgba(255, 255, 255, 0.7),
            false,
        );
        tr.draw_text(
            &mut notch_dark_buf,
            "kazoe kirenai hoshikuzu no naka",
            430.0,
            80.0,
            18.0,
            Color::WHITE,
            false,
        );
        for py in 0..h {
            for px in 0..w {
                let p = notch_dark_buf.data[py * w + px];
                let a = ((p >> 24) & 0xFF) as f32 / 255.0;
                if a > 0.0 {
                    img_dark_blur.blend_pixel(
                        px,
                        py,
                        ((p >> 16) & 0xFF) as u8,
                        ((p >> 8) & 0xFF) as u8,
                        (p & 0xFF) as u8,
                        a,
                    );
                }
            }
        }
        save_bmp(
            &out_dir.join("compare_dark_WITH_blur.bmp").to_string_lossy(),
            &img_dark_blur,
        );
    }

    #[test]
    fn test_get_region_luminance() {
        let mut bd = BackdropBlur::new(200, 100);
        // Fill raw_buffer with pure white (0xFFFFFFFF)
        bd.raw_buffer.fill(0xFFFFFFFF);
        bd.apply_optical_blur(2);
        let lum_white = bd.get_region_luminance(10.0, 10.0, 80.0, 30.0);
        assert!(
            lum_white > 250.0,
            "White luminance must be near 255, got {}",
            lum_white
        );

        // Fill raw_buffer with pure black (0xFF000000)
        bd.raw_buffer.fill(0xFF000000);
        bd.apply_optical_blur(2);
        let lum_black = bd.get_region_luminance(10.0, 10.0, 80.0, 30.0);
        assert!(
            lum_black < 5.0,
            "Black luminance must be near 0, got {}",
            lum_black
        );
    }

    #[test]
    fn test_luminance_probe_scale_and_region() {
        let mut probe = BackdropBlur::new_luminance_probe(820, 340);
        assert_eq!(probe.scale, 8);
        assert_eq!(probe.width, 102);
        assert_eq!(probe.height, 42);
        assert!(probe.raw_buffer.is_empty());
        assert_eq!(probe.blurred_buffer.len(), 102 * 42);

        probe.blurred_buffer.fill(0xFFFFFFFF);
        let lum_bright = probe.get_region_luminance(200.0, 8.0, 420.0, 140.0);
        assert!(
            lum_bright > 250.0,
            "Bright luminance must exceed 250, got {}",
            lum_bright
        );

        probe.blurred_buffer.fill(0xFF101010);
        let lum_dark = probe.get_region_luminance(200.0, 8.0, 420.0, 140.0);
        assert!(
            lum_dark < 20.0,
            "Dark luminance must be below 20, got {}",
            lum_dark
        );
    }

    #[test]
    fn test_apply_probe_buffer_updates_luminance() {
        let mut probe = BackdropBlur::new_luminance_probe(820, 340);
        let len = probe.width * probe.height;

        probe.apply_probe_buffer(vec![0xFFFFFFFF; len], probe.width, probe.height, 1.0);
        assert!(probe.get_region_luminance(200.0, 8.0, 420.0, 140.0) > 250.0);

        probe.apply_probe_buffer(vec![0xFF080808; len], probe.width, probe.height, 1.0);
        assert!(probe.get_region_luminance(200.0, 8.0, 420.0, 140.0) < 15.0);
    }

    #[test]
    fn test_average_bt601_luminance() {
        assert!(average_bt601_luminance(&[0xFFFFFFFF; 16]) > 250.0);
        assert!(average_bt601_luminance(&[0xFF000000; 16]) < 5.0);
        assert_eq!(average_bt601_luminance(&[]), 0.0);
        // Pure green has BT.601 weight 0.587 * 255 = 149.685 > 135.0
        let green_lum = average_bt601_luminance(&[0xFF00FF00; 4]);
        assert!(green_lum > 145.0 && green_lum < 155.0);
    }

    #[test]
    fn test_compute_probe_polarity_change_detection() {
        let mut probe = BackdropBlur::new_luminance_probe(820, 340);
        let len = probe.width * probe.height;
        probe.apply_probe_buffer(vec![0xFF101010; len], probe.width, probe.height, 1.0);
        let p1 = compute_probe_polarity(
            &probe,
            (200.0, 8.0, 420.0, 140.0),
            None,
            Some(50.0),
            Some(180.0),
            false,
        );
        assert_eq!(p1, (false, false, Some(false), Some(true)));

        // Subtle luminance change on same side of 135.0 yields identical polarity
        probe.apply_probe_buffer(vec![0xFF404040; len], probe.width, probe.height, 1.0);
        let p2 = compute_probe_polarity(
            &probe,
            (200.0, 8.0, 420.0, 140.0),
            None,
            Some(110.0),
            Some(220.0),
            false,
        );
        assert_eq!(p1, p2);

        // Crossing 135.0 flips island polarity cleanly
        probe.apply_probe_buffer(vec![0xFFF0F0F0; len], probe.width, probe.height, 1.0);
        let p3 = compute_probe_polarity(
            &probe,
            (200.0, 8.0, 420.0, 140.0),
            Some((210.0, 150.0, 380.0, 44.0)),
            Some(110.0),
            Some(220.0),
            false,
        );
        assert_eq!(p3, (true, true, Some(false), Some(true)));
    }

    #[test]
    fn test_backdrop_set_probe_only_roundtrip() {
        let mut bd = BackdropBlur::new_luminance_probe_scaled(820, 340, 1.0);
        assert!(bd.is_probe_only());
        assert_eq!(bd.scale, 8);
        assert!(bd.raw_buffer.is_empty());

        bd.set_probe_only(false, 820, 340, 1.0);
        assert!(!bd.is_probe_only());
        assert_eq!(bd.scale, 2);
        assert_eq!(bd.width, 410);
        assert_eq!(bd.height, 170);
        assert_eq!(bd.raw_buffer.len(), 410 * 170);
        assert_eq!(bd.temp_buffer.len(), 410 * 170);
        assert_eq!(bd.blurred_buffer.len(), 410 * 170);

        bd.set_probe_only(true, 820, 340, 1.0);
        assert!(bd.is_probe_only());
        assert_eq!(bd.scale, 8);
        assert_eq!(bd.width, 102);
        assert_eq!(bd.height, 42);
        assert!(bd.raw_buffer.is_empty());
        assert!(bd.temp_buffer.is_empty());
        assert_eq!(bd.blurred_buffer.len(), 102 * 42);
    }
}
