#![allow(dead_code)]

//! 2D Vector Primitives with Analytical Anti-Aliasing (SDF)

use super::buffer::PixelBuffer;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub const BLACK: Self = Self::rgba(0, 0, 0, 1.0);
    pub const WHITE: Self = Self::rgba(255, 255, 255, 1.0);
}

/// Renders a soft ambient drop shadow behind a rounded rectangle
#[allow(clippy::too_many_arguments)]
pub fn draw_soft_shadow(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    shadow_blur: f32,
    shadow_opacity: f32,
) {
    let s = buf.scale;
    let x = x * s;
    let y = y * s;
    let w = w * s;
    let h = h * s;
    let radius = radius * s;
    let shadow_blur = shadow_blur * s;

    if shadow_opacity <= 0.001 || shadow_blur <= 0.0 {
        return;
    }

    let min_x = (x - shadow_blur).floor().max(0.0) as usize;
    let max_x = (x + w + shadow_blur).ceil().min(buf.width as f32) as usize;
    let min_y = (y - shadow_blur).floor().max(0.0) as usize;
    let max_y = (y + h + shadow_blur).ceil().min(buf.height as f32) as usize;

    let hx = w * 0.5;
    let hy = h * 0.5;
    let cx = x + hx;
    let cy = y + hy;
    let r = radius.min(hx).min(hy);
    let inner_min_x = (x + r).ceil().max(min_x as f32).min(max_x as f32) as usize;
    let inner_max_x = (x + w - r).floor().max(min_x as f32).min(max_x as f32) as usize;
    let inner_min_y = (y + r).ceil().max(min_y as f32).min(max_y as f32) as usize;
    let inner_max_y = (y + h - r).floor().max(min_y as f32).min(max_y as f32) as usize;

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        let dy = (p_yf - cy).abs() - (hy - r);
        let skip_interior = py >= inner_min_y && py < inner_max_y && inner_min_x < inner_max_x;

        let mut eval_px = |px: usize| {
            let p_xf = px as f32 + 0.5;
            let dx = (p_xf - cx).abs() - (hx - r);

            let dist = if dx > 0.0 && dy > 0.0 {
                dx.hypot(dy) - r
            } else {
                dx.max(dy) - r
            };
            if dist > 0.0 && dist < shadow_blur {
                // Smooth quadratic falloff
                let t = dist / shadow_blur;
                let falloff = (1.0 - t) * (1.0 - t);
                let a = falloff * shadow_opacity;
                buf.blend_pixel(px, py, 0, 0, 0, a);
            }
        };

        if skip_interior {
            for px in min_x..inner_min_x {
                eval_px(px);
            }
            for px in inner_max_x..max_x {
                eval_px(px);
            }
        } else {
            for px in min_x..max_x {
                eval_px(px);
            }
        }
    }
}

/// Renders an anti-aliased filled rounded rectangle using analytical Signed Distance Fields (SDF)
pub fn draw_rounded_rect(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    color: Color,
) {
    let s = buf.scale;
    let x = x * s;
    let y = y * s;
    let w = w * s;
    let h = h * s;
    let radius = radius * s;

    if color.a <= 0.001 || w <= 0.0 || h <= 0.0 {
        return;
    }

    let min_x = (x - 1.0).floor().max(0.0) as usize;
    let max_x = (x + w + 1.0).ceil().min(buf.width as f32) as usize;
    let min_y = (y - 1.0).floor().max(0.0) as usize;
    let max_y = (y + h + 1.0).ceil().min(buf.height as f32) as usize;

    let hx = w * 0.5;
    let hy = h * 0.5;
    let cx = x + hx;
    let cy = y + hy;
    let r = radius.min(hx).min(hy);

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        let dy = (p_yf - cy).abs() - (hy - r);

        for px in min_x..max_x {
            let p_xf = px as f32 + 0.5;
            let dx = (p_xf - cx).abs() - (hx - r);

            let dist = if dx > 0.0 && dy > 0.0 {
                dx.hypot(dy) - r
            } else {
                dx.max(dy) - r
            };
            // Anti-aliased 1-pixel boundary transition
            let coverage = (0.5 - dist).clamp(0.0, 1.0);
            if coverage > 0.0 {
                buf.blend_pixel(px, py, color.r, color.g, color.b, coverage * color.a);
            }
        }
    }
}

/// Renders an anti-aliased rounded rectangle border stroke
#[allow(clippy::too_many_arguments)]
pub fn draw_rounded_rect_stroke(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    stroke_width: f32,
    color: Color,
) {
    let s = buf.scale;
    let x = x * s;
    let y = y * s;
    let w = w * s;
    let h = h * s;
    let radius = radius * s;
    let stroke_width = stroke_width * s;

    if color.a <= 0.001 || w <= 0.0 || h <= 0.0 || stroke_width <= 0.0 {
        return;
    }

    let margin = stroke_width + 1.0;
    let min_x = (x - margin).floor().max(0.0) as usize;
    let max_x = (x + w + margin).ceil().min(buf.width as f32) as usize;
    let min_y = (y - margin).floor().max(0.0) as usize;
    let max_y = (y + h + margin).ceil().min(buf.height as f32) as usize;

    let hx = w * 0.5;
    let hy = h * 0.5;
    let cx = x + hx;
    let cy = y + hy;
    let r = radius.min(hx).min(hy);
    let half_stroke = stroke_width * 0.5;

    let inner_min_x = (x + r.max(half_stroke) + 1.0)
        .ceil()
        .max(min_x as f32)
        .min(max_x as f32) as usize;
    let inner_max_x = (x + w - r.max(half_stroke) - 1.0)
        .floor()
        .max(min_x as f32)
        .min(max_x as f32) as usize;
    let inner_min_y = (y + r.max(half_stroke) + 1.0)
        .ceil()
        .max(min_y as f32)
        .min(max_y as f32) as usize;
    let inner_max_y = (y + h - r.max(half_stroke) - 1.0)
        .floor()
        .max(min_y as f32)
        .min(max_y as f32) as usize;

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        let dy = (p_yf - cy).abs() - (hy - r);
        let skip_interior = py >= inner_min_y && py < inner_max_y && inner_min_x < inner_max_x;

        let mut eval_px = |px: usize| {
            let p_xf = px as f32 + 0.5;
            let dx = (p_xf - cx).abs() - (hx - r);

            let dist = if dx > 0.0 && dy > 0.0 {
                dx.hypot(dy) - r
            } else {
                dx.max(dy) - r
            };
            // Distance to stroke perimeter
            let coverage = (0.5 - (dist.abs() - half_stroke)).clamp(0.0, 1.0);
            if coverage > 0.0 {
                buf.blend_pixel(px, py, color.r, color.g, color.b, coverage * color.a);
            }
        };

        if skip_interior {
            for px in min_x..inner_min_x {
                eval_px(px);
            }
            for px in inner_max_x..max_x {
                eval_px(px);
            }
        } else {
            for px in min_x..max_x {
                eval_px(px);
            }
        }
    }
}

/// Renders an anti-aliased line segment with analytical SDF distance and rounded endcaps.
pub fn draw_aa_segment(
    buf: &mut PixelBuffer,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    half_width: f32,
    color: Color,
) {
    if color.a <= 0.001 || half_width <= 0.0 {
        return;
    }
    let s = buf.scale;
    let ax = x0 * s;
    let ay = y0 * s;
    let bx = x1 * s;
    let by = y1 * s;
    let hw = half_width * s;
    let pad = hw + 1.5;

    let min_x = (ax.min(bx) - pad).floor().max(0.0) as usize;
    let max_x = (ax.max(bx) + pad).ceil().min(buf.width as f32) as usize;
    let min_y = (ay.min(by) - pad).floor().max(0.0) as usize;
    let max_y = (ay.max(by) + pad).ceil().min(buf.height as f32) as usize;

    let abx = bx - ax;
    let aby = by - ay;
    let ab_len_sq = abx * abx + aby * aby;

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        for px in min_x..max_x {
            let p_xf = px as f32 + 0.5;
            let t = if ab_len_sq > 1e-6 {
                (((p_xf - ax) * abx + (p_yf - ay) * aby) / ab_len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cx = ax + abx * t;
            let cy = ay + aby * t;
            let dist = (p_xf - cx).hypot(p_yf - cy);
            let coverage = (0.5 - (dist - hw)).clamp(0.0, 1.0);
            if coverage > 0.0 {
                buf.blend_pixel(px, py, color.r, color.g, color.b, coverage * color.a);
            }
        }
    }
}

/// Renders an anti-aliased circle
pub fn draw_circle(buf: &mut PixelBuffer, cx: f32, cy: f32, radius: f32, color: Color) {
    let s = buf.scale;
    let cx = cx * s;
    let cy = cy * s;
    let radius = radius * s;

    if color.a <= 0.001 || radius <= 0.0 {
        return;
    }

    let min_x = (cx - radius - 1.5).floor().max(0.0) as usize;
    let max_x = (cx + radius + 1.5).ceil().min(buf.width as f32) as usize;
    let min_y = (cy - radius - 1.5).floor().max(0.0) as usize;
    let max_y = (cy + radius + 1.5).ceil().min(buf.height as f32) as usize;

    for py in min_y..max_y {
        let dy = py as f32 + 0.5 - cy;
        for px in min_x..max_x {
            let dx = px as f32 + 0.5 - cx;
            let dist = dx.hypot(dy) - radius;
            let coverage = (0.5 - dist).clamp(0.0, 1.0);
            if coverage > 0.0 {
                buf.blend_pixel(px, py, color.r, color.g, color.b, coverage * color.a);
            }
        }
    }
}

/// Renders a dynamic pill progress bar (track + filled indicator)
#[allow(clippy::too_many_arguments)]
pub fn draw_progress_bar(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    progress: f32, // 0.0 to 1.0
    track_color: Color,
    fill_color: Color,
) {
    let r = h * 0.5;
    // Draw background track
    draw_rounded_rect(buf, x, y, w, h, r, track_color);

    // Draw active fill
    let fill_w = (w * progress.clamp(0.0, 1.0)).max(h.min(w * progress));
    if fill_w >= 2.0 {
        draw_rounded_rect(buf, x, y, fill_w, h, r, fill_color);
    }
}

/// Exact 2D Rounded Box Signed Distance Function (SDF) with uniform corner radius
#[inline]
pub fn rounded_rect_sdf(p_xf: f32, p_yf: f32, x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let hx = w * 0.5;
    let hy = h * 0.5;
    let cx = x + hx;
    let cy = y + hy;
    let r = radius.min(hx).min(hy);
    let dx = (p_xf - cx).abs() - (hx - r);
    let dy = (p_yf - cy).abs() - (hy - r);
    if dx > 0.0 && dy > 0.0 {
        dx.hypot(dy) - r
    } else {
        dx.max(dy) - r
    }
}

/// High-precision Signed Distance Function (SDF) for top notch with:
/// - Inverted rounded corners flaring outward into the top screen bezel
/// - Standard rounded corners on the bottom two corners
/// - 100% C0 & C1 continuous, zero internal boundaries or line artifacts
#[inline]
pub fn top_notch_sdf(
    p_xf: f32,
    p_yf: f32,
    x: f32,
    w: f32,
    h: f32,
    r_bottom: f32,
    r_top: f32,
) -> f32 {
    let half_w = w * 0.5;
    let cx = x + half_w;
    let px = (p_xf - cx).abs();

    if p_yf <= r_top {
        // Cutout circle center is at (half_w + r_top, r_top) from center
        let cut_cx = half_w + r_top;
        let cut_cy = r_top;
        if px > cut_cx {
            (px - cut_cx).hypot(p_yf)
        } else {
            r_top - (px - cut_cx).hypot(p_yf - cut_cy)
        }
    } else if p_yf <= h - r_bottom {
        // Middle vertical straight wall
        px - half_w
    } else {
        // Bottom section with rounded corners
        let cut_cx = half_w - r_bottom;
        let cut_cy = h - r_bottom;
        if px > cut_cx {
            (px - cut_cx).hypot(p_yf - cut_cy) - r_bottom
        } else {
            p_yf - h
        }
    }
}

/// Renders a top-anchored notch (attached to y = 0, inverted top corners, rounded bottom corners)
pub fn draw_top_notch(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    color: Color,
) {
    let s = buf.scale;
    let x = x * s;
    let w = w * s;
    let h = h * s;
    let bottom_radius = bottom_radius * s;

    if color.a <= 0.001 || w <= 0.0 || h <= 0.0 {
        return;
    }

    let r_bottom = bottom_radius.min(w * 0.5).min(h * 0.5);
    let r_top = r_bottom;

    let min_x = (x - r_top - 1.5).floor().max(0.0) as usize;
    let max_x = (x + w + r_top + 1.5).ceil().min(buf.width as f32) as usize;
    let min_y = 0usize;
    let max_y = (h + 1.5).ceil().min(buf.height as f32) as usize;

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        for px in min_x..max_x {
            let p_xf = px as f32 + 0.5;
            let dist = top_notch_sdf(p_xf, p_yf, x, w, h, r_bottom, r_top);
            let coverage = (0.5 - dist).clamp(0.0, 1.0);
            if coverage > 0.0 {
                buf.blend_pixel(px, py, color.r, color.g, color.b, coverage * color.a);
            }
        }
    }
}

/// Unified Pristine Liquid Glass Shader Core
/// Used for both Liquid Light and Liquid Dark modes:
/// - Crystal-clear transparent substrate (zero muddy gray, zero blur artifacts)
/// - Dual-stroke optical thickness (1px outer vertical gradient, 1.5px inner refraction)
/// - Specular wet-look highlight arc (1.8px at top lip, 75% pure white fading out to edges)
/// - Clean, pristine surface: zero dust, zero bubbles, zero scratches, zero rainbow/pelangi
#[derive(Copy, Clone, PartialEq)]
pub enum GlassShape {
    TopNotch,
    FloatingPill { y: f32 },
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn draw_liquid_glass_rim_and_specular(
    buf: &mut PixelBuffer,
    px: usize,
    py: usize,
    p_xf: f32,
    p_yf: f32,
    cx: f32,
    half_w: f32,
    y_offset: f32,
    vert_t: f32,
    dist: f32,
    coverage: f32,
    opacity: f32,
    t: f32,
) {
    let s = buf.scale;
    let outer_lim = -s;
    let inner_lim = -2.5 * s;
    let inner_mid = -1.75 * s;
    let inner_half = 0.75 * s;
    let spec_h = 2.2 * s;

    // Dual-Stroke Optical Thickness
    if dist > outer_lim && dist <= 0.0 {
        let outer_alpha = (0.38 - vert_t * 0.33) * opacity;
        buf.blend_pixel(px, py, 255, 255, 255, coverage * outer_alpha);
    }

    if dist > inner_lim && dist <= outer_lim {
        let inner_t = (1.0 - (dist - inner_mid).abs() / inner_half).clamp(0.0, 1.0);
        let inner_alpha = inner_t * (0.08 + (1.0 - t) * 0.03) * opacity;
        buf.blend_pixel(px, py, 185, 192, 205, coverage * inner_alpha);
    }

    // Specular Wet-Look Highlight
    if p_yf >= y_offset && p_yf <= y_offset + spec_h && dist <= 0.0 {
        let norm_x = (p_xf - cx).abs() / half_w;
        let fade_x = (1.0 - ((norm_x - 0.38) / 0.45).clamp(0.0, 1.0)).powf(1.5);
        let vert_sheen = (1.0 - ((p_yf - y_offset) / spec_h)).clamp(0.0, 1.0);
        let wet_specular = fade_x * vert_sheen * 0.75 * opacity;
        buf.blend_pixel(px, py, 255, 255, 255, coverage * wet_specular);
    }
}

#[inline]
fn glass_bounds(
    buf: &PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    shape: GlassShape,
) -> (f32, f32, usize, usize, usize, usize) {
    let r_bottom = bottom_radius.min(w * 0.5).min(h * 0.5);
    let r_top = r_bottom;
    match shape {
        GlassShape::TopNotch => (
            0.0,
            r_bottom,
            (x - r_top - 1.0).floor().max(0.0) as usize,
            (x + w + r_top + 1.0).ceil().min(buf.width as f32) as usize,
            0usize,
            (h + 1.0).ceil().min(buf.height as f32) as usize,
        ),
        GlassShape::FloatingPill { y } => (
            y,
            r_bottom,
            (x - 2.0).floor().max(0.0) as usize,
            (x + w + 2.0).ceil().min(buf.width as f32) as usize,
            (y - 2.0).floor().max(0.0) as usize,
            (y + h + 2.0).ceil().min(buf.height as f32) as usize,
        ),
    }
}

/// Core liquid glass shader (fallback when backdrop blur is unavailable)
#[allow(clippy::too_many_arguments)]
pub fn draw_liquid_glass_core(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    opacity: f32,
    theme_progress: f32,
    shape: GlassShape,
) {
    let s = buf.scale;
    let x = x * s;
    let w = w * s;
    let h = h * s;
    let bottom_radius = bottom_radius * s;
    let shape = match shape {
        GlassShape::TopNotch => GlassShape::TopNotch,
        GlassShape::FloatingPill { y } => GlassShape::FloatingPill { y: y * s },
    };

    if opacity <= 0.001 || w <= 0.0 || h <= 0.0 {
        return;
    }

    let (y_offset, r_bottom, min_x, max_x, min_y, max_y) =
        glass_bounds(buf, x, w, h, bottom_radius, shape);
    let r_top = r_bottom;
    let half_w = w * 0.5;
    let cx = x + half_w;
    let t = theme_progress.clamp(0.0, 1.0);

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        let vert_t = ((p_yf - y_offset) / h).clamp(0.0, 1.0);

        let dark_alpha = 0.94 - vert_t * 0.08;
        let light_alpha = 0.88 - vert_t * 0.06;
        let base_alpha = (light_alpha + (dark_alpha - light_alpha) * t) * opacity;

        let base_r = (255.0 + (10.0 - 255.0) * t).round() as u8;
        let base_g = (255.0 + (12.0 - 255.0) * t).round() as u8;
        let base_b = (255.0 + (16.0 - 255.0) * t).round() as u8;

        for px in min_x..max_x {
            let p_xf = px as f32 + 0.5;
            let dist = match shape {
                GlassShape::TopNotch => top_notch_sdf(p_xf, p_yf, x, w, h, r_bottom, r_top),
                GlassShape::FloatingPill { y } => {
                    rounded_rect_sdf(p_xf, p_yf, x, y, w, h, r_bottom)
                }
            };
            let coverage = (0.5 - dist).clamp(0.0, 1.0);
            if coverage > 0.0 {
                // 1. Crystal-clear Liquid Glass Substrate
                buf.blend_pixel(px, py, base_r, base_g, base_b, coverage * base_alpha);
                // 2. Dual-stroke rim & specular highlight
                draw_liquid_glass_rim_and_specular(
                    buf, px, py, p_xf, p_yf, cx, half_w, y_offset, vert_t, dist, coverage, opacity,
                    t,
                );
            }
        }
    }
}

/// Unified Liquid Glass shader with active Lens Diffusion Backdrop (identical math for Notch & Pill)
#[allow(clippy::too_many_arguments)]
pub fn draw_liquid_glass_with_backdrop(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    opacity: f32,
    theme_progress: f32,
    backdrop: &super::backdrop::BackdropBlur,
    shape: GlassShape,
) {
    let s = buf.scale;
    let x = x * s;
    let w = w * s;
    let h = h * s;
    let bottom_radius = bottom_radius * s;
    let shape = match shape {
        GlassShape::TopNotch => GlassShape::TopNotch,
        GlassShape::FloatingPill { y } => GlassShape::FloatingPill { y: y * s },
    };

    if opacity <= 0.001 || w <= 0.0 || h <= 0.0 {
        return;
    }

    let (y_offset, r_bottom, min_x, max_x, min_y, max_y) =
        glass_bounds(buf, x, w, h, bottom_radius, shape);
    let r_top = r_bottom;
    let half_w = w * 0.5;
    let cx = x + half_w;
    let t = theme_progress.clamp(0.0, 1.0);

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        let vert_t = ((p_yf - y_offset) / h).clamp(0.0, 1.0);

        let base_r = (255.0 + (10.0 - 255.0) * t).round();
        let base_g = (255.0 + (12.0 - 255.0) * t).round();
        let base_b = (255.0 + (16.0 - 255.0) * t).round();

        for px in min_x..max_x {
            let p_xf = px as f32 + 0.5;
            let dist = match shape {
                GlassShape::TopNotch => top_notch_sdf(p_xf, p_yf, x, w, h, r_bottom, r_top),
                GlassShape::FloatingPill { y } => {
                    rounded_rect_sdf(p_xf, p_yf, x, y, w, h, r_bottom)
                }
            };
            let coverage = (0.5 - dist).clamp(0.0, 1.0);
            if coverage > 0.0 {
                // 1. Sample optically blurred background
                let (bg_r, bg_g, bg_b) = backdrop.get_blurred_pixel(px, py);

                // Optical glass transmittance:
                let light_tint = 0.05 - vert_t * 0.03;
                let dark_tint = 0.18 - vert_t * 0.08;
                let tint = (light_tint + (dark_tint - light_tint) * t).clamp(0.0, 1.0);

                let comp_r =
                    ((bg_r as f32 * (1.0 - tint) + base_r * tint).min(255.0)).round() as u8;
                let comp_g =
                    ((bg_g as f32 * (1.0 - tint) + base_g * tint).min(255.0)).round() as u8;
                let comp_b =
                    ((bg_b as f32 * (1.0 - tint) + base_b * tint).min(255.0)).round() as u8;

                buf.blend_pixel(px, py, comp_r, comp_g, comp_b, coverage * opacity);
                draw_liquid_glass_rim_and_specular(
                    buf, px, py, p_xf, p_yf, cx, half_w, y_offset, vert_t, dist, coverage, opacity,
                    t,
                );
            }
        }
    }
}

/// Translucent Liquid Glass overlay for Native GPU HostBackdropBlur composition:
/// blends glass tint, outer shadow, dual-stroke refraction rim, and specular highlight
/// with alpha transparency so DWM composites the live 60-240Hz GPU blur underneath cleanly.
#[allow(clippy::too_many_arguments)]
pub fn draw_liquid_glass_gpu_overlay(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    opacity: f32,
    theme_progress: f32,
    shape: GlassShape,
) {
    if opacity <= 0.001 || w <= 0.0 || h <= 0.0 {
        return;
    }

    if let GlassShape::FloatingPill { y } = shape {
        draw_soft_shadow(buf, x, y + 2.0, w, h, bottom_radius, 8.0, 0.16 * opacity);
    }

    let s = buf.scale;
    let x = x * s;
    let w = w * s;
    let h = h * s;
    let bottom_radius = bottom_radius * s;
    let shape = match shape {
        GlassShape::TopNotch => GlassShape::TopNotch,
        GlassShape::FloatingPill { y } => GlassShape::FloatingPill { y: y * s },
    };

    let (y_offset, r_bottom, min_x, max_x, min_y, max_y) =
        glass_bounds(buf, x, w, h, bottom_radius, shape);

    let r_top = r_bottom;
    let half_w = w * 0.5;
    let cx = x + half_w;
    let t = theme_progress.clamp(0.0, 1.0);
    let edge_band = 3.5 * s;
    let flat_top_y = (y_offset + edge_band)
        .ceil()
        .max(min_y as f32)
        .min(max_y as f32) as usize;
    let flat_bot_y = (y_offset + h - edge_band)
        .floor()
        .max(min_y as f32)
        .min(max_y as f32) as usize;

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        let vert_t = ((p_yf - y_offset) / h).clamp(0.0, 1.0);

        let base_r = (255.0 + (10.0 - 255.0) * t).round() as u8;
        let base_g = (255.0 + (12.0 - 255.0) * t).round() as u8;
        let base_b = (255.0 + (16.0 - 255.0) * t).round() as u8;

        let light_tint = 0.05 - vert_t * 0.03;
        let dark_tint = 0.18 - vert_t * 0.08;
        let tint_alpha = (light_tint + (dark_tint - light_tint) * t).clamp(0.0, 1.0) * opacity;

        let eval_edge = |buf: &mut PixelBuffer, px: usize| {
            let p_xf = px as f32 + 0.5;
            let dist = match shape {
                GlassShape::TopNotch => top_notch_sdf(p_xf, p_yf, x, w, h, r_bottom, r_top),
                GlassShape::FloatingPill { y } => {
                    rounded_rect_sdf(p_xf, p_yf, x, y, w, h, r_bottom)
                }
            };
            let coverage = (0.5 - dist).clamp(0.0, 1.0);
            if coverage > 0.0 {
                buf.blend_pixel(px, py, base_r, base_g, base_b, coverage * tint_alpha);
                draw_liquid_glass_rim_and_specular(
                    buf, px, py, p_xf, p_yf, cx, half_w, y_offset, vert_t, dist, coverage, opacity,
                    t,
                );
            }
        };

        if py >= flat_top_y && py < flat_bot_y {
            let need_corner_inset = match shape {
                GlassShape::FloatingPill { .. } => {
                    p_yf < y_offset + r_bottom || p_yf > y_offset + h - r_bottom
                }
                GlassShape::TopNotch => p_yf > y_offset + h - r_bottom,
            };
            let inset = if need_corner_inset {
                r_bottom + s
            } else {
                edge_band
            };
            let flat_l = (x + inset).ceil().clamp(min_x as f32, max_x as f32) as usize;
            let flat_r = (x + w - inset).floor().clamp(min_x as f32, max_x as f32) as usize;
            if flat_l < flat_r {
                for px in min_x..flat_l {
                    eval_edge(buf, px);
                }
                let a = (tint_alpha.clamp(0.0, 1.0) * 255.0) as u32;
                if a > 0 {
                    let sr = (base_r as u32 * a + 127) / 255;
                    let sg = (base_g as u32 * a + 127) / 255;
                    let sb = (base_b as u32 * a + 127) / 255;
                    let row_off = py * buf.width;
                    for px in flat_l..flat_r {
                        buf.blend_premul_at(row_off + px, a, sr, sg, sb);
                    }
                }
                for px in flat_r..max_x {
                    eval_edge(buf, px);
                }
                continue;
            }
        }

        for px in min_x..max_x {
            eval_edge(buf, px);
        }
    }
}

pub fn draw_top_notch_liquid_glass_gpu_overlay(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    opacity: f32,
    theme_progress: f32,
) {
    draw_liquid_glass_gpu_overlay(
        buf,
        x,
        w,
        h,
        bottom_radius,
        opacity,
        theme_progress,
        GlassShape::TopNotch,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_floating_pill_liquid_glass_gpu_overlay(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    opacity: f32,
    theme_progress: f32,
) {
    draw_liquid_glass_gpu_overlay(
        buf,
        x,
        w,
        h,
        radius,
        opacity,
        theme_progress,
        GlassShape::FloatingPill { y },
    );
}

pub fn draw_top_notch_liquid_glass_core(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    opacity: f32,
    theme_progress: f32,
) {
    draw_liquid_glass_core(
        buf,
        x,
        w,
        h,
        bottom_radius,
        opacity,
        theme_progress,
        GlassShape::TopNotch,
    );
}

/// Style 1: Pristine Dark Liquid Glass (Moon mode 🌙)
pub fn draw_top_notch_dark_liquid_glass(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    opacity: f32,
) {
    draw_top_notch_liquid_glass_core(buf, x, w, h, bottom_radius, opacity, 1.0);
}

/// Style 2: Pristine Light Liquid Glass (Sun mode ☀️)
pub fn draw_top_notch_frosted_liquid_glass(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    opacity: f32,
) {
    draw_top_notch_liquid_glass_core(buf, x, w, h, bottom_radius, opacity, 0.0);
}

/// Interpolated Liquid Glass for smooth animated transitions between Light and Dark
pub fn draw_top_notch_liquid_glass_interpolated(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    opacity: f32,
    theme_progress: f32,
) {
    draw_top_notch_liquid_glass_core(buf, x, w, h, bottom_radius, opacity, theme_progress);
}

/// Renders Liquid Glass with active Lens Diffusion Backdrop (Optical blur of desktop behind notch)
#[allow(clippy::too_many_arguments)]
pub fn draw_top_notch_liquid_glass_with_backdrop(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    opacity: f32,
    theme_progress: f32,
    backdrop: &super::backdrop::BackdropBlur,
) {
    draw_liquid_glass_with_backdrop(
        buf,
        x,
        w,
        h,
        bottom_radius,
        opacity,
        theme_progress,
        backdrop,
        GlassShape::TopNotch,
    );
}

/// Renders Liquid Glass for the Floating Pill with active Lens Diffusion Backdrop
#[allow(clippy::too_many_arguments)]
pub fn draw_floating_pill_liquid_glass_with_backdrop(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    opacity: f32,
    theme_progress: f32,
    backdrop: &super::backdrop::BackdropBlur,
) {
    draw_liquid_glass_with_backdrop(
        buf,
        x,
        w,
        h,
        radius,
        opacity,
        theme_progress,
        backdrop,
        GlassShape::FloatingPill { y },
    );
}

/// Fallback interpolated Liquid Glass for Floating Pill when backdrop is unavailable
#[allow(clippy::too_many_arguments)]
pub fn draw_floating_pill_liquid_glass_interpolated(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    opacity: f32,
    theme_progress: f32,
) {
    draw_liquid_glass_core(
        buf,
        x,
        w,
        h,
        radius,
        opacity,
        theme_progress,
        GlassShape::FloatingPill { y },
    );
}

/// Backwards compatibility wrapper for dark liquid glass
pub fn draw_top_notch_liquid_glass(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    opacity: f32,
) {
    draw_top_notch_dark_liquid_glass(buf, x, w, h, bottom_radius, opacity);
}

/// Renders directional soft ambient drop shadow for the top notch
#[allow(clippy::too_many_arguments)]
pub fn draw_top_notch_shadow(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    shadow_blur: f32,
    shadow_offset_y: f32,
    shadow_opacity: f32,
) {
    let s = buf.scale;
    let x = x * s;
    let w = w * s;
    let h = h * s;
    let bottom_radius = bottom_radius * s;
    let shadow_blur = shadow_blur * s;
    let shadow_offset_y = shadow_offset_y * s;

    if shadow_opacity <= 0.001 || shadow_blur <= 0.0 {
        return;
    }

    let r_bottom = bottom_radius.min(w * 0.5).min(h * 0.5);
    let r_top = r_bottom;

    let min_x = (x - r_top - shadow_blur).floor().max(0.0) as usize;
    let max_x = (x + w + r_top + shadow_blur).ceil().min(buf.width as f32) as usize;
    let min_y = 0usize;
    let max_y = (h + shadow_offset_y + shadow_blur)
        .ceil()
        .min(buf.height as f32) as usize;

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        let shadow_yf = p_yf - shadow_offset_y;

        for px in min_x..max_x {
            let p_xf = px as f32 + 0.5;
            let dist = top_notch_sdf(p_xf, shadow_yf, x, w, h, r_bottom, r_top);

            if dist > 0.0 && dist < shadow_blur {
                let t = dist / shadow_blur;
                let falloff = (1.0 - t) * (1.0 - t);
                let a = falloff * shadow_opacity;
                buf.blend_pixel(px, py, 0, 0, 0, a);
            }
        }
    }
}

/// Renders subtle cut-glass refraction stroke around the perimeter of the top notch
pub fn draw_top_notch_stroke(
    buf: &mut PixelBuffer,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
    color: Color,
) {
    if color.a <= 0.001 {
        return;
    }

    let s = buf.scale;
    let x = x * s;
    let w = w * s;
    let h = h * s;
    let bottom_radius = bottom_radius * s;

    let r_bottom = bottom_radius.min(w * 0.5).min(h * 0.5);
    let r_top = r_bottom;

    let min_x = (x - r_top - 1.5).floor().max(0.0) as usize;
    let max_x = (x + w + r_top + 1.5).ceil().min(buf.width as f32) as usize;
    let min_y = 1usize; // Skip y = 0 ceiling flush to screen bezel
    let max_y = (h + 1.5).ceil().min(buf.height as f32) as usize;

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        for px in min_x..max_x {
            let p_xf = px as f32 + 0.5;
            // Skip the top flat edge where notch connects to screen bezel
            if p_yf <= 1.0 * s && p_xf > x - r_top + 1.0 * s && p_xf < x + w + r_top - 1.0 * s {
                continue;
            }

            let dist = top_notch_sdf(p_xf, p_yf, x, w, h, r_bottom, r_top);
            let half_stroke = 0.5 * s;
            let coverage = (0.5 - (dist.abs() - half_stroke)).clamp(0.0, 1.0);
            if coverage > 0.0 {
                let stroke_alpha = if p_yf <= r_top + 2.0 * s {
                    color.a * 1.45
                } else if p_yf >= h - r_bottom {
                    color.a * 0.88
                } else {
                    color.a * 0.50
                };

                buf.blend_pixel(px, py, color.r, color.g, color.b, coverage * stroke_alpha);
            }
        }
    }
}

/// Renders a circular ring meter (background ring + colored arc)
#[allow(clippy::too_many_arguments)]
pub fn draw_ring_meter(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    progress: f32, // 0.0 to 1.0
    bg_color: Color,
    fg_color: Color,
) {
    let s = buf.scale;
    let cx = cx * s;
    let cy = cy * s;
    let radius = radius * s;
    let thickness = thickness * s;
    let half_th = thickness * 0.5;
    let _min_r = radius - half_th;
    let max_r = radius + half_th;

    let min_x = (cx - max_r - 1.0).floor().max(0.0) as usize;
    let max_x = (cx + max_r + 1.0).ceil().min(buf.width as f32) as usize;
    let min_y = (cy - max_r - 1.0).floor().max(0.0) as usize;
    let max_y = (cy + max_r + 1.0).ceil().min(buf.height as f32) as usize;

    let sweep_angle = progress.clamp(0.0, 1.0) * std::f32::consts::TAU;

    for py in min_y..max_y {
        let dy = py as f32 + 0.5 - cy;
        for px in min_x..max_x {
            let dx = px as f32 + 0.5 - cx;
            let dist = dx.hypot(dy);
            let ring_dist = (dist - radius).abs() - half_th;
            let ring_cov = (0.5 - ring_dist).clamp(0.0, 1.0);

            if ring_cov > 0.0 {
                // Angle starting from top (-PI/2) clockwise
                let mut angle = dy.atan2(dx) + std::f32::consts::FRAC_PI_2;
                if angle < 0.0 {
                    angle += std::f32::consts::TAU;
                }

                if angle <= sweep_angle {
                    buf.blend_pixel(
                        px,
                        py,
                        fg_color.r,
                        fg_color.g,
                        fg_color.b,
                        ring_cov * fg_color.a,
                    );
                } else if bg_color.a > 0.0 {
                    buf.blend_pixel(
                        px,
                        py,
                        bg_color.r,
                        bg_color.g,
                        bg_color.b,
                        ring_cov * bg_color.a,
                    );
                }
            }
        }
    }
}
