#![allow(dead_code)]

//! High-performance CPU 32-bit BGRA Pixel Buffer
//! Designed for zero-overhead Win32 UpdateLayeredWindow per-pixel alpha composition.

#[derive(Clone)]
pub struct PixelBuffer {
    pub width: usize,
    pub height: usize,
    pub scale: f32,
    pub data: Vec<u32>, // 0xAARRGGBB in pre-multiplied format
}

impl PixelBuffer {
    pub fn new(width: usize, height: usize) -> Self {
        let size = width * height;
        Self {
            width,
            height,
            scale: 1.0,
            data: vec![0u32; size],
        }
    }

    pub fn new_with_phys_and_scale(phys_w: usize, phys_h: usize, scale: f32) -> Self {
        let s = scale.clamp(0.75, 3.0);
        let w = phys_w.max(1);
        let h = phys_h.max(1);
        Self {
            width: w,
            height: h,
            scale: s,
            data: vec![0u32; w * h],
        }
    }

    pub fn new_scaled(logical_w: usize, logical_h: usize, scale: f32) -> Self {
        let s = scale.clamp(0.75, 3.0);
        let pw = ((logical_w as f32) * s).round().max(1.0) as usize;
        let ph = ((logical_h as f32) * s).round().max(1.0) as usize;
        Self::new_with_phys_and_scale(pw, ph, s)
    }

    pub fn resize_with_phys_and_scale(&mut self, phys_w: usize, phys_h: usize, scale: f32) {
        self.scale = scale.clamp(0.75, 3.0);
        let w = phys_w.max(1);
        let h = phys_h.max(1);
        if self.width != w || self.height != h {
            self.width = w;
            self.height = h;
            self.data.resize(w * h, 0);
        }
        self.data.fill(0);
    }

    #[inline(always)]
    pub fn logical_width(&self) -> f32 {
        self.width as f32 / self.scale.max(0.5)
    }

    #[inline(always)]
    pub fn logical_height(&self) -> f32 {
        self.height as f32 / self.scale.max(0.5)
    }

    #[inline(always)]
    pub fn clear(&mut self) {
        self.data.fill(0);
    }

    #[inline]
    pub fn clear_rect(&mut self, rect: (u32, u32, u32, u32)) {
        let x0 = (rect.0 as usize).min(self.width);
        let y0 = (rect.1 as usize).min(self.height);
        let x1 = (rect.2 as usize).min(self.width);
        let y1 = (rect.3 as usize).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for py in y0..y1 {
            let row_start = py * self.width;
            self.data[row_start + x0..row_start + x1].fill(0);
        }
    }

    #[inline(always)]
    pub(crate) fn blend_premul_at(&mut self, idx: usize, a: u32, sr: u32, sg: u32, sb: u32) {
        if a == 0 {
            return;
        }
        let dst = self.data[idx];
        if dst == 0 {
            self.data[idx] = (a << 24) | (sr << 16) | (sg << 8) | sb;
            return;
        }
        let da = (dst >> 24) & 0xFF;
        let dr = (dst >> 16) & 0xFF;
        let dg = (dst >> 8) & 0xFF;
        let db = dst & 0xFF;

        let inv_a = 255 - a;
        let out_r = sr + (dr * inv_a + 127) / 255;
        let out_g = sg + (dg * inv_a + 127) / 255;
        let out_b = sb + (db * inv_a + 127) / 255;
        let out_a = a + (da * inv_a + 127) / 255;

        self.data[idx] = (out_a.min(255) << 24)
            | (out_r.min(255) << 16)
            | (out_g.min(255) << 8)
            | out_b.min(255);
    }

    #[inline(always)]
    pub fn width(&self) -> usize {
        self.width
    }

    #[inline(always)]
    pub fn height(&self) -> usize {
        self.height
    }

    #[inline(always)]
    pub fn as_ptr(&self) -> *const u32 {
        self.data.as_ptr()
    }

    /// Blends a pixel in-place with pre-multiplied source-over Porter-Duff formula.
    /// `alpha` is in range 0.0 ..= 1.0.
    #[inline]
    pub fn blend_pixel(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8, alpha: f32) {
        if x >= self.width || y >= self.height || alpha <= 0.001 {
            return;
        }

        let idx = y * self.width + x;
        let a = (alpha.min(1.0) * 255.0) as u32;
        if a == 0 {
            return;
        }

        // Source pre-multiplied components
        let sr = (r as u32 * a + 127) / 255;
        let sg = (g as u32 * a + 127) / 255;
        let sb = (b as u32 * a + 127) / 255;

        self.blend_premul_at(idx, a, sr, sg, sb);
    }

    /// Blends an icon bitmap onto the buffer
    pub fn blend_icon(
        &mut self,
        dest_x: usize,
        dest_y: usize,
        pixels: &[u32],
        icon_w: usize,
        icon_h: usize,
        opacity: f32,
    ) {
        self.blend_icon_fast(
            dest_x as i32,
            dest_y as i32,
            pixels,
            icon_w,
            icon_h,
            opacity,
        );
    }

    /// Pure-integer fast 1:1 icon blit (pre-baked resting icons, zero float math inside pixel loop).
    pub fn blend_icon_fast(
        &mut self,
        dest_x: i32,
        dest_y: i32,
        pixels: &[u32],
        icon_w: usize,
        icon_h: usize,
        opacity: f32,
    ) {
        if opacity <= 0.001 || icon_w == 0 || icon_h == 0 || pixels.len() < icon_w * icon_h {
            return;
        }
        let op_256 = (opacity.clamp(0.0, 1.0) * 256.0).round() as u32;
        if op_256 == 0 {
            return;
        }

        let x0 = dest_x.max(0);
        let y0 = dest_y.max(0);
        let x1 = (dest_x + icon_w as i32).min(self.width as i32);
        let y1 = (dest_y + icon_h as i32).min(self.height as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let start_ix = (x0 - dest_x) as usize;
        let end_ix = (x1 - dest_x) as usize;
        let start_iy = (y0 - dest_y) as usize;
        let end_iy = (y1 - dest_y) as usize;

        for iy in start_iy..end_iy {
            let py = (dest_y + iy as i32) as usize;
            let dst_row = py * self.width;
            let src_row = iy * icon_w;
            for ix in start_ix..end_ix {
                let src = pixels[src_row + ix];
                let sa = (src >> 24) & 0xFF;
                if sa == 0 {
                    continue;
                }
                let a = (sa * op_256 + 128) >> 8;
                if a == 0 {
                    continue;
                }
                let px = (dest_x + ix as i32) as usize;
                let idx = dst_row + px;
                if a == 255 {
                    self.data[idx] = 0xFF00_0000 | (src & 0x00FF_FFFF);
                } else {
                    let sr = (((src >> 16) & 0xFF) * a + 127) / 255;
                    let sg = (((src >> 8) & 0xFF) * a + 127) / 255;
                    let sb = ((src & 0xFF) * a + 127) / 255;
                    self.blend_premul_at(idx, a, sr, sg, sb);
                }
            }
        }
    }

    /// Blends and resamples an ARGB icon bitmap using fixed-point alpha-weighted bilinear filtering.
    #[allow(clippy::too_many_arguments)]
    pub fn blend_icon_scaled(
        &mut self,
        dest_x: f32,
        dest_y: f32,
        dest_w: f32,
        dest_h: f32,
        pixels: &[u32],
        icon_w: usize,
        icon_h: usize,
        opacity: f32,
    ) {
        let s = self.scale;
        let dest_x = dest_x * s;
        let dest_y = dest_y * s;
        let dest_w = dest_w * s;
        let dest_h = dest_h * s;
        if opacity <= 0.001
            || dest_w <= 0.5
            || dest_h <= 0.5
            || icon_w == 0
            || icon_h == 0
            || pixels.len() < icon_w * icon_h
        {
            return;
        }
        let op_256 = (opacity.clamp(0.0, 1.0) * 256.0).round() as u64;
        if op_256 == 0 {
            return;
        }

        let x0 = dest_x.ceil().max(0.0) as usize;
        let y0 = dest_y.ceil().max(0.0) as usize;
        // Include exact fractional pixel centers (p + 0.5 in [dest, dest + len))
        let x0 = x0.min((dest_x - 0.5).ceil().max(0.0) as usize);
        let y0 = y0.min((dest_y - 0.5).ceil().max(0.0) as usize);
        let x1 = (dest_x + dest_w - 0.5).ceil().clamp(0.0, self.width as f32) as usize;
        let y1 = (dest_y + dest_h - 0.5)
            .ceil()
            .clamp(0.0, self.height as f32) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let max_sx = (icon_w - 1) as f32;
        let max_sy = (icon_h - 1) as f32;
        let inv_w = 1.0 / dest_w;
        let inv_h = 1.0 / dest_h;
        let sx_step_f = icon_w as f32 * inv_w;

        for py in y0..y1 {
            let v_norm = (py as f32 + 0.5 - dest_y) * inv_h;
            if !(0.0..1.0).contains(&v_norm) {
                continue;
            }
            let sy = (v_norm * icon_h as f32 - 0.5).clamp(0.0, max_sy);
            let sy0 = sy.floor() as usize;
            let sy1 = (sy0 + 1).min(icon_h - 1);
            let fy_q8 = ((sy - sy0 as f32) * 256.0).round() as u32;
            let inv_fy = 256 - fy_q8;
            let row0 = sy0 * icon_w;
            let row1 = sy1 * icon_w;
            let dst_row = py * self.width;

            let mut sx_f = (x0 as f32 + 0.5 - dest_x) * sx_step_f - 0.5;
            for px in x0..x1 {
                let sx = sx_f.clamp(0.0, max_sx);
                sx_f += sx_step_f;
                let sx0 = sx.floor() as usize;
                let sx1 = (sx0 + 1).min(icon_w - 1);
                let fx_q8 = ((sx - sx0 as f32) * 256.0).round() as u32;
                let inv_fx = 256 - fx_q8;

                let w00 = (inv_fx * inv_fy + 128) >> 8;
                let w10 = (fx_q8 * inv_fy + 128) >> 8;
                let w01 = (inv_fx * fy_q8 + 128) >> 8;
                let w11 = (fx_q8 * fy_q8 + 128) >> 8;

                let c00 = pixels[row0 + sx0];
                let c10 = pixels[row0 + sx1];
                let c01 = pixels[row1 + sx0];
                let c11 = pixels[row1 + sx1];

                let wa00 = ((c00 >> 24) & 0xFF) * w00;
                let wa10 = ((c10 >> 24) & 0xFF) * w10;
                let wa01 = ((c01 >> 24) & 0xFF) * w01;
                let wa11 = ((c11 >> 24) & 0xFF) * w11;
                let a_sum = wa00 + wa10 + wa01 + wa11;
                if a_sum == 0 {
                    continue;
                }

                let a = ((a_sum as u64 * op_256 + 32768) >> 16).min(255) as u32;
                if a == 0 {
                    continue;
                }

                let r_sum = wa00 * ((c00 >> 16) & 0xFF)
                    + wa10 * ((c10 >> 16) & 0xFF)
                    + wa01 * ((c01 >> 16) & 0xFF)
                    + wa11 * ((c11 >> 16) & 0xFF);
                let g_sum = wa00 * ((c00 >> 8) & 0xFF)
                    + wa10 * ((c10 >> 8) & 0xFF)
                    + wa01 * ((c01 >> 8) & 0xFF)
                    + wa11 * ((c11 >> 8) & 0xFF);
                let b_sum = wa00 * (c00 & 0xFF)
                    + wa10 * (c10 & 0xFF)
                    + wa01 * (c01 & 0xFF)
                    + wa11 * (c11 & 0xFF);

                let sr = ((r_sum as u64 * op_256 + 8_355_840) / 16_711_680).min(a as u64) as u32;
                let sg = ((g_sum as u64 * op_256 + 8_355_840) / 16_711_680).min(a as u64) as u32;
                let sb = ((b_sum as u64 * op_256 + 8_355_840) / 16_711_680).min(a as u64) as u32;
                self.blend_premul_at(dst_row + px, a, sr, sg, sb);
            }
        }
    }

    /// Pure-integer fast 1:1 blit for premultiplied ARGB bitmaps (zero divisions, fast path when opacity == 1.0).
    pub fn blend_icon_fast_premul(
        &mut self,
        dest_x: i32,
        dest_y: i32,
        pixels: &[u32],
        icon_w: usize,
        icon_h: usize,
        opacity: f32,
    ) {
        if opacity <= 0.001 || icon_w == 0 || icon_h == 0 || pixels.len() < icon_w * icon_h {
            return;
        }
        let op_256 = (opacity.clamp(0.0, 1.0) * 256.0).round() as u32;
        if op_256 == 0 {
            return;
        }

        let x0 = dest_x.max(0);
        let y0 = dest_y.max(0);
        let x1 = (dest_x + icon_w as i32).min(self.width as i32);
        let y1 = (dest_y + icon_h as i32).min(self.height as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let start_ix = (x0 - dest_x) as usize;
        let end_ix = (x1 - dest_x) as usize;
        let start_iy = (y0 - dest_y) as usize;
        let end_iy = (y1 - dest_y) as usize;

        if op_256 >= 256 {
            for iy in start_iy..end_iy {
                let py = (dest_y + iy as i32) as usize;
                let dst_row = py * self.width;
                let src_row = iy * icon_w;
                for ix in start_ix..end_ix {
                    let src = pixels[src_row + ix];
                    let sa = src >> 24;
                    if sa == 0 {
                        continue;
                    }
                    let px = (dest_x + ix as i32) as usize;
                    let idx = dst_row + px;
                    if sa == 255 {
                        self.data[idx] = src;
                    } else {
                        self.blend_premul_at(
                            idx,
                            sa,
                            (src >> 16) & 0xFF,
                            (src >> 8) & 0xFF,
                            src & 0xFF,
                        );
                    }
                }
            }
        } else {
            for iy in start_iy..end_iy {
                let py = (dest_y + iy as i32) as usize;
                let dst_row = py * self.width;
                let src_row = iy * icon_w;
                for ix in start_ix..end_ix {
                    let src = pixels[src_row + ix];
                    let sa = src >> 24;
                    if sa == 0 {
                        continue;
                    }
                    let a = (sa * op_256 + 128) >> 8;
                    if a == 0 {
                        continue;
                    }
                    let px = (dest_x + ix as i32) as usize;
                    let sr = (((src >> 16) & 0xFF) * op_256 + 128) >> 8;
                    let sg = (((src >> 8) & 0xFF) * op_256 + 128) >> 8;
                    let sb = ((src & 0xFF) * op_256 + 128) >> 8;
                    self.blend_premul_at(dst_row + px, a, sr.min(a), sg.min(a), sb.min(a));
                }
            }
        }
    }

    /// Fixed-point 16.16 bilinear resampler & blender for premultiplied ARGB bitmaps (zero floats/divs in inner loop).
    #[allow(clippy::too_many_arguments)]
    pub fn blend_icon_scaled_premul(
        &mut self,
        dest_x: f32,
        dest_y: f32,
        dest_w: f32,
        dest_h: f32,
        pixels: &[u32],
        icon_w: usize,
        icon_h: usize,
        opacity: f32,
    ) {
        let s = self.scale;
        let dest_x = dest_x * s;
        let dest_y = dest_y * s;
        let dest_w = dest_w * s;
        let dest_h = dest_h * s;
        if opacity <= 0.001
            || dest_w <= 0.5
            || dest_h <= 0.5
            || icon_w == 0
            || icon_h == 0
            || pixels.len() < icon_w * icon_h
        {
            return;
        }
        let op_256 = (opacity.clamp(0.0, 1.0) * 256.0).round() as u32;
        if op_256 == 0 {
            return;
        }

        let x0 = (dest_x.ceil().max(0.0) as usize).min((dest_x - 0.5).ceil().max(0.0) as usize);
        let y0 = (dest_y.ceil().max(0.0) as usize).min((dest_y - 0.5).ceil().max(0.0) as usize);
        let x1 = (dest_x + dest_w - 0.5).ceil().clamp(0.0, self.width as f32) as usize;
        let y1 = (dest_y + dest_h - 0.5)
            .ceil()
            .clamp(0.0, self.height as f32) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let max_sy = (icon_h - 1) as f32;
        let inv_h = 1.0 / dest_h;
        let sx_step_f = icon_w as f32 / dest_w;
        let sx_step_fp = (sx_step_f * 65536.0).round() as i64;
        let max_sx_fp = ((icon_w - 1) as i64) << 16;
        let sx_start_fp = (((x0 as f32 + 0.5 - dest_x) * sx_step_f - 0.5) * 65536.0).round() as i64;
        let full_opacity = op_256 >= 256;

        for py in y0..y1 {
            let v_norm = (py as f32 + 0.5 - dest_y) * inv_h;
            if !(0.0..1.0).contains(&v_norm) {
                continue;
            }
            let sy = (v_norm * icon_h as f32 - 0.5).clamp(0.0, max_sy);
            let sy0 = sy.floor() as usize;
            let sy1 = (sy0 + 1).min(icon_h - 1);
            let fy_q8 = ((sy - sy0 as f32) * 256.0).round() as u32;
            let inv_fy = 256 - fy_q8;
            let row0 = sy0 * icon_w;
            let row1 = sy1 * icon_w;
            let dst_row = py * self.width;

            let mut sx_fp = sx_start_fp;
            for px in x0..x1 {
                let c_fp = sx_fp.clamp(0, max_sx_fp);
                sx_fp += sx_step_fp;
                let sx0 = (c_fp >> 16) as usize;
                let sx1 = (sx0 + 1).min(icon_w - 1);
                let fx_q8 = ((c_fp & 0xFFFF) >> 8) as u32;
                let inv_fx = 256 - fx_q8;

                let c00 = pixels[row0 + sx0];
                let c10 = pixels[row0 + sx1];
                let c01 = pixels[row1 + sx0];
                let c11 = pixels[row1 + sx1];
                if (c00 | c10 | c01 | c11) == 0 {
                    continue;
                }

                let w00 = (inv_fx * inv_fy + 128) >> 8;
                let w10 = (fx_q8 * inv_fy + 128) >> 8;
                let w01 = (inv_fx * fy_q8 + 128) >> 8;
                let w11 = (fx_q8 * fy_q8 + 128) >> 8;

                let a_sum =
                    (c00 >> 24) * w00 + (c10 >> 24) * w10 + (c01 >> 24) * w01 + (c11 >> 24) * w11;
                if a_sum == 0 {
                    continue;
                }

                let r_sum = ((c00 >> 16) & 0xFF) * w00
                    + ((c10 >> 16) & 0xFF) * w10
                    + ((c01 >> 16) & 0xFF) * w01
                    + ((c11 >> 16) & 0xFF) * w11;
                let g_sum = ((c00 >> 8) & 0xFF) * w00
                    + ((c10 >> 8) & 0xFF) * w10
                    + ((c01 >> 8) & 0xFF) * w01
                    + ((c11 >> 8) & 0xFF) * w11;
                let b_sum = (c00 & 0xFF) * w00
                    + (c10 & 0xFF) * w10
                    + (c01 & 0xFF) * w01
                    + (c11 & 0xFF) * w11;

                let mut a = ((a_sum + 128) >> 8).min(255);
                let mut sr = ((r_sum + 128) >> 8).min(a);
                let mut sg = ((g_sum + 128) >> 8).min(a);
                let mut sb = ((b_sum + 128) >> 8).min(a);
                if !full_opacity {
                    a = (a * op_256 + 128) >> 8;
                    if a == 0 {
                        continue;
                    }
                    sr = ((sr * op_256 + 128) >> 8).min(a);
                    sg = ((sg * op_256 + 128) >> 8).min(a);
                    sb = ((sb * op_256 + 128) >> 8).min(a);
                }
                self.blend_premul_at(dst_row + px, a, sr, sg, sb);
            }
        }
    }
}

/// Converts a straight-alpha ARGB slice in-place to premultiplied ARGB (`(a << 24) | (pr << 16) | (pg << 8) | pb`).
pub fn premultiply_argb_inplace(pixels: &mut [u32]) {
    for p in pixels.iter_mut() {
        let c = *p;
        let a = c >> 24;
        if a == 255 {
            continue;
        }
        if a == 0 {
            *p = 0;
            continue;
        }
        let pr = (((c >> 16) & 0xFF) * a + 127) / 255;
        let pg = (((c >> 8) & 0xFF) * a + 127) / 255;
        let pb = ((c & 0xFF) * a + 127) / 255;
        *p = (a << 24) | (pr << 16) | (pg << 8) | pb;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_blend_icon_scaled() {
        let mut buf = PixelBuffer::new(32, 32);
        // 4x4 opaque red bitmap surrounded by transparent pixels in top row
        let mut src = vec![0xFFFF_2010u32; 16];
        for px in src.iter_mut().take(4) {
            *px = 0x0000_0000;
        }
        buf.blend_icon_scaled(4.0, 4.0, 16.0, 16.0, &src, 4, 4, 1.0);
        // Center pixel of destination box should be opaque red without dark edge halo
        let center = buf.data[14 * 32 + 12];
        assert_eq!((center >> 24) & 0xFF, 255);
        assert_eq!((center >> 16) & 0xFF, 255);
        // Outside box stays transparent
        assert_eq!(buf.data[0], 0);
    }

    #[test]
    fn test_clear_rect_and_blend_icon_fast() {
        let mut buf = PixelBuffer::new(16, 16);
        let src = vec![0xFF_336699u32; 16]; // 4x4 opaque
        buf.blend_icon_fast(2, 2, &src, 4, 4, 1.0);
        assert_eq!(buf.data[3 * 16 + 3], 0xFF_336699);
        assert_eq!(buf.data[0], 0);
        buf.clear_rect((2, 2, 6, 6));
        assert_eq!(buf.data[3 * 16 + 3], 0);
    }

    #[test]
    fn test_blend_icon_scaled_premul() {
        let mut buf = PixelBuffer::new(32, 32);
        let mut src = vec![0xFFFF_2010u32; 16];
        for px in src.iter_mut().take(4) {
            *px = 0x0000_0000;
        }
        premultiply_argb_inplace(&mut src);
        buf.blend_icon_scaled_premul(4.0, 4.0, 16.0, 16.0, &src, 4, 4, 1.0);
        let center = buf.data[14 * 32 + 12];
        assert_eq!((center >> 24) & 0xFF, 255);
        assert_eq!((center >> 16) & 0xFF, 255);
        // Semi-transparent transition row has clean premultiplied alpha-weighted edge without dark fringe
        let edge = buf.data[8 * 32 + 12];
        let ea = (edge >> 24) & 0xFF;
        let er = (edge >> 16) & 0xFF;
        assert!(ea > 0 && er <= ea && (er * 255 / ea) >= 245);
        assert_eq!(buf.data[0], 0);

        let mut fast_buf = PixelBuffer::new(16, 16);
        let mut fsrc = vec![0x80_804020u32; 16];
        premultiply_argb_inplace(&mut fsrc);
        fast_buf.blend_icon_fast_premul(2, 2, &fsrc, 4, 4, 1.0);
        let fpx = fast_buf.data[3 * 16 + 3];
        assert_eq!(fpx >> 24, 0x80);
        assert_eq!((fpx >> 16) & 0xFF, 0x40);
    }
}
