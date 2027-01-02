#![allow(dead_code)]

//! Procedural Crisp Vector Icons
//! Renders sharp icons without relying on external image files.

use super::buffer::PixelBuffer;
use super::primitives::{Color, draw_circle, draw_rounded_rect, draw_rounded_rect_stroke};

/// Renders a Play triangle
pub fn draw_play_icon(buf: &mut PixelBuffer, x: f32, y: f32, size: f32, color: Color) {
    let s = buf.scale;
    let x = x * s;
    let y = y * s;
    let size = size * s;
    let min_x = x.floor().max(0.0) as usize;
    let max_x = (x + size).ceil().min(buf.width as f32) as usize;
    let min_y = y.floor().max(0.0) as usize;
    let max_y = (y + size).ceil().min(buf.height as f32) as usize;

    let p0 = (x, y);
    let p1 = (x + size, y + size * 0.5);
    let p2 = (x, y + size);

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        for px in min_x..max_x {
            let p_xf = px as f32 + 0.5;

            // Barycentric coordinates point-in-triangle test
            let d1 = (p_xf - p1.0) * (p0.1 - p1.1) - (p0.0 - p1.0) * (p_yf - p1.1);
            let d2 = (p_xf - p2.0) * (p1.1 - p2.1) - (p1.0 - p2.0) * (p_yf - p2.1);
            let d3 = (p_xf - p0.0) * (p2.1 - p0.1) - (p2.0 - p0.0) * (p_yf - p0.1);

            let has_neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
            let has_pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);

            if !(has_neg && has_pos) {
                buf.blend_pixel(px, py, color.r, color.g, color.b, color.a);
            }
        }
    }
}

/// Renders a Pause icon (two vertical bars)
pub fn draw_pause_icon(buf: &mut PixelBuffer, x: f32, y: f32, size: f32, color: Color) {
    let bar_w = (size * 0.28).max(2.0);
    let gap = size * 0.24;
    let r = bar_w * 0.4;
    draw_rounded_rect(buf, x, y, bar_w, size, r, color);
    draw_rounded_rect(buf, x + bar_w + gap, y, bar_w, size, r, color);
}

/// Renders Next Track icon (triangle + bar)
pub fn draw_next_icon(buf: &mut PixelBuffer, x: f32, y: f32, size: f32, color: Color) {
    let tri_size = size * 0.75;
    draw_play_icon(buf, x, y + (size - tri_size) * 0.5, tri_size, color);
    let bar_w = (size * 0.16).max(2.0);
    draw_rounded_rect(buf, x + tri_size + 2.0, y, bar_w, size, 1.0, color);
}

/// Renders Previous Track icon (bar + left triangle)
pub fn draw_prev_icon(buf: &mut PixelBuffer, x: f32, y: f32, size: f32, color: Color) {
    let bar_w = (size * 0.16).max(2.0);
    draw_rounded_rect(buf, x, y, bar_w, size, 1.0, color);
    let tri_size = size * 0.75;

    let s = buf.scale;
    let tri_x = (x + bar_w + 2.0) * s;
    let tri_y = (y + (size - tri_size) * 0.5) * s;
    let tri_size = tri_size * s;

    let min_x = tri_x.floor().max(0.0) as usize;
    let max_x = (tri_x + tri_size).ceil().min(buf.width as f32) as usize;
    let min_y = tri_y.floor().max(0.0) as usize;
    let max_y = (tri_y + tri_size).ceil().min(buf.height as f32) as usize;

    let p0 = (tri_x + tri_size, tri_y);
    let p1 = (tri_x, tri_y + tri_size * 0.5);
    let p2 = (tri_x + tri_size, tri_y + tri_size);

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        for px in min_x..max_x {
            let p_xf = px as f32 + 0.5;
            let d1 = (p_xf - p1.0) * (p0.1 - p1.1) - (p0.0 - p1.0) * (p_yf - p1.1);
            let d2 = (p_xf - p2.0) * (p1.1 - p2.1) - (p1.0 - p2.0) * (p_yf - p2.1);
            let d3 = (p_xf - p0.0) * (p2.1 - p0.1) - (p2.0 - p0.0) * (p_yf - p0.1);
            let has_neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
            let has_pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);
            if !(has_neg && has_pos) {
                buf.blend_pixel(px, py, color.r, color.g, color.b, color.a);
            }
        }
    }
}

/// Renders Speaker Volume Icon
pub fn draw_speaker_icon(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    size: f32,
    muted: bool,
    color: Color,
) {
    // Speaker base box
    let box_w = size * 0.3;
    let box_h = size * 0.45;
    let box_y = y + (size - box_h) * 0.5;
    draw_rounded_rect(buf, x, box_y, box_w, box_h, 1.5, color);

    // Speaker cone trapezoid
    let s = buf.scale;
    let cone_start_x = (x + box_w - 1.0) * s;
    let cone_w = (size * 0.35) * s;
    let y_s = y * s;
    let size_s = size * s;
    let box_y_s = box_y * s;
    let box_h_s = box_h * s;
    let min_x = cone_start_x.floor().max(0.0) as usize;
    let max_x = (cone_start_x + cone_w).ceil().min(buf.width as f32) as usize;
    let min_y = y_s.floor().max(0.0) as usize;
    let max_y = (y_s + size_s).ceil().min(buf.height as f32) as usize;

    for py in min_y..max_y {
        let p_yf = py as f32 + 0.5;
        for px in min_x..max_x {
            let p_xf = px as f32 + 0.5;
            let progress = (p_xf - cone_start_x) / cone_w;
            if (0.0..=1.0).contains(&progress) {
                let top_y = box_y_s + (y_s - box_y_s) * progress;
                let bot_y = (box_y_s + box_h_s) + ((y_s + size_s) - (box_y_s + box_h_s)) * progress;
                if p_yf >= top_y && p_yf <= bot_y {
                    buf.blend_pixel(px, py, color.r, color.g, color.b, color.a);
                }
            }
        }
    }

    if muted {
        // Red cross (muted)
        let cx = x + size * 0.85;
        let cy = y + size * 0.5;
        let s = size * 0.22;
        let r = 1.0;
        let red = Color::rgba(239, 68, 68, color.a);
        for i in 0..10 {
            let t = (i as f32 / 9.0) * 2.0 - 1.0;
            draw_circle(buf, cx + t * s, cy + t * s, r, red);
            draw_circle(buf, cx + t * s, cy - t * s, r, red);
        }
    } else {
        // Sound waves
        let cx = x + size * 0.45;
        let cy = y + size * 0.5;
        for r_ratio in [0.45, 0.7] {
            let r = size * r_ratio;
            for deg in -40..=40 {
                let rad = (deg as f32).to_radians();
                let px = cx + rad.cos() * r;
                let py = cy + rad.sin() * r;
                draw_circle(buf, px, py, 1.0, color);
            }
        }
    }
}

/// Renders Battery Icon
#[allow(clippy::too_many_arguments)]
pub fn draw_battery_icon(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    percentage: u32,
    is_charging: bool,
    _color: Color,
) {
    let r = 3.0;
    // Outer shell
    draw_rounded_rect(buf, x, y, w - 3.0, h, r, Color::rgba(100, 100, 120, 0.4));
    // Terminal bump
    let bump_h = h * 0.4;
    let bump_y = y + (h - bump_h) * 0.5;
    draw_rounded_rect(
        buf,
        x + w - 3.0,
        bump_y,
        3.0,
        bump_h,
        1.0,
        Color::rgba(160, 160, 180, 0.7),
    );

    // Inner fill
    let pad = 2.0;
    let fill_max_w = w - 3.0 - pad * 2.0;
    let fill_w = (fill_max_w * (percentage as f32 / 100.0)).max(2.0);
    let fill_color = if is_charging {
        Color::rgba(52, 211, 153, 0.95) // Emerald
    } else if percentage <= 20 {
        Color::rgba(239, 68, 68, 0.95) // Red
    } else {
        Color::rgba(255, 255, 255, 0.9)
    };

    draw_rounded_rect(
        buf,
        x + pad,
        y + pad,
        fill_w,
        h - pad * 2.0,
        r - 1.0,
        fill_color,
    );

    if is_charging {
        // Draw small lightning bolt in center
        draw_lightning_icon(
            buf,
            x + (w - 3.0) * 0.5 - 4.0,
            y + h * 0.5 - 6.0,
            8.0,
            12.0,
            Color::BLACK,
        );
    }
}

/// Renders a sharp Lightning Bolt
pub fn draw_lightning_icon(buf: &mut PixelBuffer, x: f32, y: f32, w: f32, h: f32, color: Color) {
    let pts = [
        (x + w * 0.6, y),
        (x + w * 0.1, y + h * 0.52),
        (x + w * 0.45, y + h * 0.52),
        (x + w * 0.35, y + h),
        (x + w * 0.9, y + h * 0.45),
        (x + w * 0.55, y + h * 0.45),
    ];

    for i in 0..pts.len() {
        let p_start = pts[i];
        let p_end = pts[(i + 1) % pts.len()];
        let steps = 15;
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let px = p_start.0 + (p_end.0 - p_start.0) * t;
            let py = p_start.1 + (p_end.1 - p_start.1) * t;
            draw_circle(buf, px, py, 1.2, color);
        }
    }
}

/// Renders animated Audio Equalizer Waveform bars
pub fn draw_equalizer_bars(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    anim_time: f32,
    color: Color,
) {
    let num_bars = 4;
    let bar_w = (w / (num_bars as f32 * 1.8)).max(2.5);
    let gap = (w - (num_bars as f32 * bar_w)) / ((num_bars - 1) as f32).max(1.0);

    for i in 0..num_bars {
        let bar_x = x + (i as f32) * (bar_w + gap);
        // Sinusoidal heights simulating musical animation
        let speed = 6.0;
        let phase = i as f32 * 1.6;
        let raw_h = ((anim_time * speed + phase).sin() * 0.5 + 0.5).clamp(0.2, 1.0);
        let bar_h = (h * raw_h).max(3.0);
        let bar_y = y + (h - bar_h);
        draw_rounded_rect(buf, bar_x, bar_y, bar_w, bar_h, bar_w * 0.5, color);
    }
}

/// Renders a Close (X) circle button
pub fn draw_close_button(buf: &mut PixelBuffer, cx: f32, cy: f32, radius: f32, is_hovered: bool) {
    let bg_color = if is_hovered {
        Color::rgba(255, 255, 255, 0.25)
    } else {
        Color::rgba(255, 255, 255, 0.12)
    };
    draw_circle(buf, cx, cy, radius, bg_color);

    let x_size = radius * 0.45;
    let color = Color::rgba(255, 255, 255, 0.85);
    for i in 0..10 {
        let t = (i as f32 / 9.0) * 2.0 - 1.0;
        draw_circle(buf, cx + t * x_size, cy + t * x_size, 0.8, color);
        draw_circle(buf, cx + t * x_size, cy - t * x_size, 0.8, color);
    }
}

/// Renders a File Shelf Icon
pub fn draw_file_icon(buf: &mut PixelBuffer, x: f32, y: f32, size: f32, color: Color) {
    let w = size * 0.75;
    let h = size;
    let corner = size * 0.25;
    let r = 2.0;

    // Body
    draw_rounded_rect(buf, x, y, w, h, r, color);
    // Inner fold contrast
    draw_rounded_rect(
        buf,
        x + w - corner,
        y,
        corner,
        corner,
        1.0,
        Color::rgba(0, 0, 0, 0.3),
    );
}

/// Renders the Mascot Robot Eyes from resting.png
pub fn draw_mascot_eyes(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    anim_time: f32,
    look_dx: f32,
    look_dy: f32,
    opacity: f32,
) {
    if opacity <= 0.01 {
        return;
    }

    // Blink simulation every ~3.5 seconds
    let cycle = anim_time % 3.5;
    let blink_scale = if cycle < 0.15 {
        // Closing and opening
        (1.0 - (cycle / 0.15 * std::f32::consts::PI).sin()).max(0.15)
    } else {
        1.0
    };

    let eye_w: f32 = 6.0;
    let eye_h = 10.0 * blink_scale;
    let eye_gap: f32 = 5.0;
    let r = (eye_w * 0.5).min(eye_h * 0.5);

    let offset_x = look_dx.clamp(-1.5, 1.5);
    let offset_y = look_dy.clamp(-1.5, 1.5);

    let left_x = cx - eye_w - eye_gap * 0.5 + offset_x;
    let right_x = cx + eye_gap * 0.5 + offset_x;
    let eye_y = cy - eye_h * 0.5 + offset_y;

    // Glowing cyan ambient aura
    let glow_color = Color::rgba(56, 189, 248, 0.22 * opacity);
    draw_circle(
        buf,
        left_x + eye_w * 0.5,
        eye_y + eye_h * 0.5,
        8.0,
        glow_color,
    );
    draw_circle(
        buf,
        right_x + eye_w * 0.5,
        eye_y + eye_h * 0.5,
        8.0,
        glow_color,
    );

    // Crisp white robot eyes
    let eye_color = Color::rgba(255, 255, 255, 0.98 * opacity);
    draw_rounded_rect(buf, left_x, eye_y, eye_w, eye_h, r, eye_color);
    draw_rounded_rect(buf, right_x, eye_y, eye_w, eye_h, r, eye_color);
}

/// Renders the Circular Battery Ring with support for Energy Saver & Charging states and backdrop luminance adaptation
#[allow(clippy::too_many_arguments)]
pub fn draw_battery_circle_ring_adaptive(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    radius: f32,
    percent: u32,
    is_charging: bool,
    is_energy_saver: bool,
    opacity: f32,
    is_bright: bool,
) {
    let thickness = 2.5;
    let progress = (percent as f32 / 100.0).clamp(0.05, 1.0);
    let bg_color = if is_bright {
        Color::rgba(0, 0, 0, 0.15 * opacity)
    } else {
        Color::rgba(255, 255, 255, 0.15 * opacity)
    };
    let fg_color = if is_energy_saver {
        // User requirement: #EAA300 when Energy Saver is active
        Color::rgba(234, 163, 0, 0.98 * opacity)
    } else if is_charging {
        Color::rgba(34, 197, 94, 0.95 * opacity) // vibrant green
    } else if percent <= 20 {
        Color::rgba(239, 68, 68, 0.95 * opacity) // red low battery
    } else if percent <= 50 {
        // User requirement: #EAA300 when battery <= 50%
        Color::rgba(234, 163, 0, 0.98 * opacity)
    } else {
        Color::rgba(34, 197, 94, 0.95 * opacity)
    };

    super::primitives::draw_ring_meter(
        buf, cx, cy, radius, thickness, progress, bg_color, fg_color,
    );

    if is_charging {
        let bolt_color = if is_bright {
            Color::rgba(24, 28, 36, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };
        draw_lightning_bolt(buf, cx, cy, radius * 0.8, bolt_color);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_battery_circle_ring(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    radius: f32,
    percent: u32,
    is_charging: bool,
    is_energy_saver: bool,
    opacity: f32,
) {
    draw_battery_circle_ring_adaptive(
        buf,
        cx,
        cy,
        radius,
        percent,
        is_charging,
        is_energy_saver,
        opacity,
        false,
    );
}

/// Renders an adaptive Circular Download Progress Ring with a downward arrow inside.
#[allow(clippy::too_many_arguments)]
pub fn draw_download_circle_ring_adaptive(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    radius: f32,
    progress: f32,
    ring_bg: Color,
    ring_fg: Color,
    arrow_color: Color,
) {
    let thickness = 2.5;
    let clamp_prog = progress.clamp(0.04, 1.0);
    super::primitives::draw_ring_meter(
        buf, cx, cy, radius, thickness, clamp_prog, ring_bg, ring_fg,
    );

    // Downward download arrow inside the ring
    draw_download_arrow(buf, cx, cy, radius * 0.72, arrow_color);
}

/// Renders the Circular Download Progress Ring with an elegant downward arrow inside
#[allow(dead_code)]
pub fn draw_download_circle_ring(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    radius: f32,
    progress: f32,
    opacity: f32,
) {
    let bg_color = Color::rgba(255, 255, 255, 0.15 * opacity);
    // Vibrant electric sky blue
    let fg_color = Color::rgba(56, 189, 248, 0.98 * opacity);
    let arrow_color = Color::rgba(255, 255, 255, 0.95 * opacity);
    draw_download_circle_ring_adaptive(
        buf,
        cx,
        cy,
        radius,
        progress,
        bg_color,
        fg_color,
        arrow_color,
    );
}

/// Renders a crisp anti-aliased checkmark icon centered at `(cx, cy)`.
pub fn draw_checkmark_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let p0 = (cx - size * 0.36, cy + size * 0.02);
    let p1 = (cx - size * 0.08, cy + size * 0.30);
    let p2 = (cx + size * 0.40, cy - size * 0.28);

    let seg1_steps = 6;
    for i in 0..=seg1_steps {
        let t = i as f32 / seg1_steps as f32;
        let px = p0.0 + (p1.0 - p0.0) * t;
        let py = p0.1 + (p1.1 - p0.1) * t;
        draw_circle(buf, px, py, 1.05, color);
    }

    let seg2_steps = 10;
    for i in 0..=seg2_steps {
        let t = i as f32 / seg2_steps as f32;
        let px = p1.0 + (p2.0 - p1.0) * t;
        let py = p1.1 + (p2.1 - p1.1) * t;
        draw_circle(buf, px, py, 1.05, color);
    }
}

/// Renders a sharp, elegant downward arrow inside the download circle
pub fn draw_download_arrow(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let stem_h = size * 0.7;
    let arrow_w = size * 0.6;

    let stem_top = cy - stem_h * 0.5;
    let stem_bot = cy + stem_h * 0.35;
    let steps = 6;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let py = stem_top + t * (stem_bot - stem_top);
        draw_circle(buf, cx, py, 0.9, color);
    }

    let wing_steps = 5;
    for i in 0..=wing_steps {
        let t = i as f32 / wing_steps as f32;
        let lx = (cx - arrow_w) + t * arrow_w;
        let ly = (cy - 0.5) + t * (stem_bot - (cy - 0.5));
        draw_circle(buf, lx, ly, 0.9, color);

        let rx = (cx + arrow_w) - t * arrow_w;
        let ry = (cy - 0.5) + t * (stem_bot - (cy - 0.5));
        draw_circle(buf, rx, ry, 0.9, color);
    }
}

/// Renders a sharp Sun Icon for Display Brightness notification
pub fn draw_sun_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, r: f32, color: Color) {
    // Center circle
    draw_circle(buf, cx, cy, r * 0.52, color);

    // 8 sun rays
    let ray_len = r * 0.35;
    let ray_r = r * 0.72;
    for i in 0..8 {
        let angle = (i as f32) * (std::f32::consts::PI / 4.0);
        let rx1 = cx + angle.cos() * ray_r;
        let ry1 = cy + angle.sin() * ray_r;
        let rx2 = cx + angle.cos() * (ray_r + ray_len);
        let ry2 = cy + angle.sin() * (ray_r + ray_len);
        let mid_x = (rx1 + rx2) * 0.5;
        let mid_y = (ry1 + ry2) * 0.5;
        draw_circle(buf, mid_x, mid_y, 1.2, color);
    }
}

/// Renders a notification Bell icon
pub fn draw_bell_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let top_y = cy - size * 0.45;
    let bot_y = cy + size * 0.25;
    // Bell body
    draw_circle(buf, cx, top_y + 3.0, 3.0, color);
    draw_rounded_rect(
        buf,
        cx - size * 0.35,
        cy - 2.0,
        size * 0.7,
        size * 0.45,
        3.0,
        color,
    );
    // Bell lip
    draw_rounded_rect(
        buf,
        cx - size * 0.48,
        bot_y - 2.0,
        size * 0.96,
        3.0,
        1.5,
        color,
    );
    // Clapper
    draw_circle(buf, cx, bot_y + 2.5, 2.0, color);
}

/// Renders a sharp Lightning Bolt
pub fn draw_lightning_bolt(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    // 5-segment zigzag approximation
    let h = size * 0.5;
    for i in 0..6 {
        let t = i as f32 / 5.0;
        let px = cx - 1.5 + t * 1.5;
        let py = cy - h + t * (h * 0.9);
        draw_circle(buf, px, py, 0.9, color);
    }
    for i in 0..6 {
        let t = i as f32 / 5.0;
        let px = cx + 1.5 - t * 2.0;
        let py = cy - 1.0 + t * (h * 1.1);
        draw_circle(buf, px, py, 0.9, color);
    }
}

/// Renders the Monochrome Sound Wave from closed.png
#[allow(clippy::too_many_arguments)]
pub fn draw_monochrome_sound_wave_ex(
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
    let bar_count = 5;
    let bar_w = 2.4;
    let gap = (w - (bar_count as f32 * bar_w)) / (bar_count as f32 - 1.0);
    let color = if is_bright {
        Color::rgba(24, 28, 36, 0.92 * opacity)
    } else {
        Color::rgba(255, 255, 255, 0.95 * opacity)
    };

    for i in 0..bar_count {
        let bar_x = x + (i as f32) * (bar_w + gap);
        let bar_h = if is_playing {
            let speed = 7.0;
            let phase = i as f32 * 1.4;
            let wave = ((anim_time * speed + phase).sin() * 0.5 + 0.5).clamp(0.25, 1.0);
            (h * wave).max(3.0)
        } else {
            3.0 // quiet idle dot
        };

        let bar_y = y + (h - bar_h) * 0.5;
        draw_rounded_rect(buf, bar_x, bar_y, bar_w, bar_h, bar_w * 0.5, color);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_monochrome_sound_wave(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    is_playing: bool,
    anim_time: f32,
    opacity: f32,
) {
    draw_monochrome_sound_wave_ex(buf, x, y, w, h, is_playing, anim_time, opacity, false);
}

/// Renders Navigation Arrow Circle Button (< or >) from music.png & shelf.png
#[allow(clippy::too_many_arguments)]
pub fn draw_nav_arrow_button_ex(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    radius: f32,
    is_right: bool,
    is_hovered: bool,
    opacity: f32,
    is_light: bool,
) {
    let bg_color = if is_light {
        if is_hovered {
            Color::rgba(0, 0, 0, 0.14 * opacity)
        } else {
            Color::rgba(0, 0, 0, 0.07 * opacity)
        }
    } else {
        if is_hovered {
            Color::rgba(255, 255, 255, 0.28 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.14 * opacity)
        }
    };
    draw_circle(buf, cx, cy, radius, bg_color);

    let arrow_color = if is_light {
        Color::rgba(15, 23, 42, 0.95 * opacity)
    } else {
        Color::rgba(255, 255, 255, 0.95 * opacity)
    };
    let arrow_size = radius * 0.42;

    let dir = if is_right { 1.0 } else { -1.0 };
    for i in 0..7 {
        let t = i as f32 / 6.0;
        let px = cx - dir * arrow_size * 0.5 + dir * t * arrow_size;
        let py_top = cy - (1.0 - t) * arrow_size;
        let py_bot = cy + (1.0 - t) * arrow_size;
        draw_circle(buf, px, py_top, 0.8, arrow_color);
        draw_circle(buf, px, py_bot, 0.8, arrow_color);
    }
}

pub fn draw_nav_arrow_button(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    radius: f32,
    is_right: bool,
    is_hovered: bool,
    opacity: f32,
) {
    draw_nav_arrow_button_ex(buf, cx, cy, radius, is_right, is_hovered, opacity, false);
}

/// Renders Lyrics Speech Bubble Button 💬 from music.png & lyrics.png
#[allow(clippy::too_many_arguments)]
pub fn draw_lyrics_button_ex(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    size: f32,
    is_active: bool,
    is_hovered: bool,
    opacity: f32,
    is_light: bool,
) {
    if is_active || is_hovered {
        let bg = if is_light {
            if is_active {
                if is_hovered {
                    Color::rgba(0, 0, 0, 0.20 * opacity)
                } else {
                    Color::rgba(0, 0, 0, 0.12 * opacity)
                }
            } else {
                Color::rgba(0, 0, 0, 0.07 * opacity)
            }
        } else {
            if is_active {
                if is_hovered {
                    Color::rgba(255, 255, 255, 0.35 * opacity)
                } else {
                    Color::rgba(255, 255, 255, 0.24 * opacity)
                }
            } else {
                Color::rgba(255, 255, 255, 0.14 * opacity)
            }
        };
        draw_circle(buf, cx, cy, size * 0.65, bg);
    }

    let icon_color = if is_light {
        if is_active {
            Color::rgba(15, 23, 42, 1.0 * opacity)
        } else if is_hovered {
            Color::rgba(15, 23, 42, 0.95 * opacity)
        } else {
            Color::rgba(71, 85, 105, 0.75 * opacity)
        }
    } else {
        if is_active {
            Color::rgba(255, 255, 255, 1.0 * opacity)
        } else if is_hovered {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.70 * opacity)
        }
    };

    let w = size * 0.8;
    let h = size * 0.6;
    let x = cx - w * 0.5;
    let y = cy - h * 0.5;
    draw_rounded_rect(buf, x, y, w, h, 3.0, icon_color);

    let inner_dot_color = if is_light {
        Color::rgba(255, 255, 255, 0.95 * opacity)
    } else {
        Color::rgba(0, 0, 0, 0.85 * opacity)
    };
    draw_circle(buf, cx - 3.0, cy, 1.0, inner_dot_color);
    draw_circle(buf, cx, cy, 1.0, inner_dot_color);
    draw_circle(buf, cx + 3.0, cy, 1.0, inner_dot_color);
}

pub fn draw_lyrics_button(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    size: f32,
    is_active: bool,
    is_hovered: bool,
    opacity: f32,
) {
    draw_lyrics_button_ex(buf, cx, cy, size, is_active, is_hovered, opacity, false);
}

/// Renders Romaji toggle button ("RO" badge) right beside lyrics button
#[allow(clippy::too_many_arguments)]
pub fn draw_romaji_button_ex(
    buf: &mut PixelBuffer,
    text_renderer: &super::text::TextRenderer,
    cx: f32,
    cy: f32,
    size: f32,
    is_active: bool,
    is_hovered: bool,
    opacity: f32,
    is_light: bool,
) {
    if is_active || is_hovered {
        let bg = if is_light {
            if is_active {
                if is_hovered {
                    Color::rgba(0, 0, 0, 0.20 * opacity)
                } else {
                    Color::rgba(0, 0, 0, 0.12 * opacity)
                }
            } else {
                Color::rgba(0, 0, 0, 0.07 * opacity)
            }
        } else {
            if is_active {
                if is_hovered {
                    Color::rgba(255, 255, 255, 0.35 * opacity)
                } else {
                    Color::rgba(255, 255, 255, 0.24 * opacity)
                }
            } else {
                Color::rgba(255, 255, 255, 0.14 * opacity)
            }
        };
        draw_circle(buf, cx, cy, size * 0.65, bg);
    } else {
        let default_bg = if is_light {
            Color::rgba(0, 0, 0, 0.06 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.08 * opacity)
        };
        draw_circle(buf, cx, cy, size * 0.65, default_bg);
    }

    let text_color = if is_light {
        if is_active {
            Color::rgba(15, 23, 42, 1.0 * opacity)
        } else if is_hovered {
            Color::rgba(15, 23, 42, 0.95 * opacity)
        } else {
            Color::rgba(71, 85, 105, 0.75 * opacity)
        }
    } else {
        if is_active {
            Color::rgba(255, 255, 255, 1.0 * opacity)
        } else if is_hovered {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.72 * opacity)
        }
    };

    let font_size = 9.0;
    let (tw, th) = text_renderer.measure_text("RO", font_size, true);
    text_renderer.draw_text(
        buf,
        "RO",
        (cx - tw * 0.5).round(),
        (cy + th * 0.35).round(),
        font_size,
        text_color,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_romaji_button(
    buf: &mut PixelBuffer,
    text_renderer: &super::text::TextRenderer,
    cx: f32,
    cy: f32,
    size: f32,
    is_active: bool,
    is_hovered: bool,
    opacity: f32,
) {
    draw_romaji_button_ex(
        buf,
        text_renderer,
        cx,
        cy,
        size,
        is_active,
        is_hovered,
        opacity,
        false,
    );
}

/// Renders To-Do Checkbox (Green Checkmark or Gray Circle) from to-do.png
#[allow(clippy::too_many_arguments)]
pub fn draw_todo_checkbox_ex(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    radius: f32,
    done: bool,
    is_hovered: bool,
    opacity: f32,
    is_light: bool,
) {
    if done {
        // Completed badge: emerald green on light glass, elegant frosted silver on dark glass
        let color = if is_light {
            Color::rgba(34, 197, 94, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.35 * opacity)
        };
        draw_circle(buf, cx, cy, radius, color);

        // Crisp white checkmark glyph scaled proportionally to radius
        let check_color = Color::rgba(255, 255, 255, 0.98 * opacity);
        let k = (radius / 7.0).max(0.45);
        let hw = (0.8 * k).max(0.55);
        crate::render::primitives::draw_aa_segment(
            buf,
            cx - 3.0 * k,
            cy + 0.1 * k,
            cx - 1.0 * k,
            cy + 2.2 * k,
            hw,
            check_color,
        );
        crate::render::primitives::draw_aa_segment(
            buf,
            cx - 1.0 * k,
            cy + 2.2 * k,
            cx + 3.0 * k,
            cy - 2.4 * k,
            hw,
            check_color,
        );
    } else {
        // Inactive circle with border
        let bg = if is_light {
            if is_hovered {
                Color::rgba(0, 0, 0, 0.10 * opacity)
            } else {
                Color::rgba(0, 0, 0, 0.04 * opacity)
            }
        } else {
            if is_hovered {
                Color::rgba(255, 255, 255, 0.18 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.08 * opacity)
            }
        };
        draw_circle(buf, cx, cy, radius, bg);
        let border = if is_light {
            Color::rgba(0, 0, 0, 0.35 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.40 * opacity)
        };
        // Draw thin border ring with full bounding coverage (no clipping on bottom or right)
        let s = buf.scale;
        let cx_s = cx * s;
        let cy_s = cy * s;
        let rad_s = radius * s;
        let pad_s = 1.5 * s;
        let min_x = (cx_s - rad_s - pad_s).floor().max(0.0) as usize;
        let max_x = (cx_s + rad_s + pad_s).ceil().min(buf.width as f32 - 1.0) as usize;
        let min_y = (cy_s - rad_s - pad_s).floor().max(0.0) as usize;
        let max_y = (cy_s + rad_s + pad_s).ceil().min(buf.height as f32 - 1.0) as usize;
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let d = ((px as f32 + 0.5 - cx_s).hypot(py as f32 + 0.5 - cy_s) - rad_s).abs();
                if d < s {
                    buf.blend_pixel(
                        px,
                        py,
                        border.r,
                        border.g,
                        border.b,
                        ((s - d) / s) * border.a,
                    );
                }
            }
        }
    }
}

pub fn draw_todo_checkbox(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    radius: f32,
    done: bool,
    is_hovered: bool,
    opacity: f32,
) {
    draw_todo_checkbox_ex(buf, cx, cy, radius, done, is_hovered, opacity, false);
}

/// Renders Headphones Badge from headphones.png
pub fn draw_headphones_badge(buf: &mut PixelBuffer, cx: f32, cy: f32, radius: f32, opacity: f32) {
    let bg = Color::rgba(30, 41, 59, 0.7 * opacity);
    draw_circle(buf, cx, cy, radius, bg);

    let ring = Color::rgba(56, 189, 248, 0.5 * opacity);
    // Draw outer subtle cyan ring
    let s = buf.scale;
    let cx_s = cx * s;
    let cy_s = cy * s;
    let rad_s = radius * s;
    let min_x = (cx_s - rad_s - s).floor().max(0.0) as usize;
    let max_x = (cx_s + rad_s + s).ceil().min(buf.width as f32 - 1.0) as usize;
    let min_y = (cy_s - rad_s - s).floor().max(0.0) as usize;
    let max_y = (cy_s + rad_s + s).ceil().min(buf.height as f32 - 1.0) as usize;
    for py in min_y..=max_y {
        for px in min_x..=max_x {
            let d =
                ((px as f32 + 0.5 - cx_s).hypot(py as f32 + 0.5 - cy_s) - (rad_s - 1.5 * s)).abs();
            if d < s {
                buf.blend_pixel(px, py, ring.r, ring.g, ring.b, ((s - d) / s) * ring.a);
            }
        }
    }

    // Headphones headband arc & earcups
    let hp_color = Color::rgba(255, 255, 255, 0.95 * opacity);
    let arc_r = radius * 0.5;
    for i in 0..16 {
        let angle = std::f32::consts::PI + (i as f32 / 15.0) * std::f32::consts::PI;
        let px = cx + angle.cos() * arc_r;
        let py = cy - 2.0 + angle.sin() * arc_r;
        draw_circle(buf, px, py, 1.2, hp_color);
    }
    // Left & right earcups
    draw_rounded_rect(buf, cx - arc_r - 2.0, cy - 3.0, 3.5, 7.0, 1.5, hp_color);
    draw_rounded_rect(buf, cx + arc_r - 1.5, cy - 3.0, 3.5, 7.0, 1.5, hp_color);
}

/// Renders Seek Backward Button (↺ 5) for scrubbing -5 seconds
#[allow(clippy::too_many_arguments)]
pub fn draw_seek_backward_button_ex(
    buf: &mut PixelBuffer,
    text_renderer: &super::text::TextRenderer,
    cx: f32,
    cy: f32,
    size: f32,
    is_hovered: bool,
    opacity: f32,
    is_light: bool,
) {
    if is_hovered {
        let hover_bg = if is_light {
            Color::rgba(0, 0, 0, 0.09 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.16 * opacity)
        };
        draw_circle(buf, cx, cy, size * 0.55, hover_bg);
    }

    let color = if is_light {
        Color::rgba(15, 23, 42, if is_hovered { 0.98 } else { 0.88 } * opacity)
    } else {
        Color::rgba(
            255,
            255,
            255,
            if is_hovered { 0.98 } else { 0.88 } * opacity,
        )
    };
    let r = size * 0.36;

    // Draw circular arc leaving top open (-0.35 PI to 1.35 PI)
    let steps = 22;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = -0.35 * std::f32::consts::PI + t * 1.50 * std::f32::consts::PI;
        let px = cx + angle.cos() * r;
        let py = cy + angle.sin() * r;
        draw_circle(buf, px, py, 0.70, color);
    }

    // Arrowhead at top-left pointing down-left
    let arrow_x = cx + (-0.35 * std::f32::consts::PI).cos() * r;
    let arrow_y = cy + (-0.35 * std::f32::consts::PI).sin() * r;
    for i in 0..4 {
        let t = i as f32 * 0.75;
        draw_circle(buf, arrow_x - t * 0.8, arrow_y + t * 0.3, 0.65, color);
        draw_circle(buf, arrow_x + t * 0.3, arrow_y + t * 0.8, 0.65, color);
    }

    // Digit "5" centered in the arc
    text_renderer.draw_text(buf, "5", cx - 2.5, cy + 3.0, 8.5, color, true);
}

pub fn draw_seek_backward_button(
    buf: &mut PixelBuffer,
    text_renderer: &super::text::TextRenderer,
    cx: f32,
    cy: f32,
    size: f32,
    is_hovered: bool,
    opacity: f32,
) {
    draw_seek_backward_button_ex(buf, text_renderer, cx, cy, size, is_hovered, opacity, false);
}

/// Renders Seek Forward Button (↻ 5) for scrubbing +5 seconds
#[allow(clippy::too_many_arguments)]
pub fn draw_seek_forward_button_ex(
    buf: &mut PixelBuffer,
    text_renderer: &super::text::TextRenderer,
    cx: f32,
    cy: f32,
    size: f32,
    is_hovered: bool,
    opacity: f32,
    is_light: bool,
) {
    if is_hovered {
        let hover_bg = if is_light {
            Color::rgba(0, 0, 0, 0.09 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.16 * opacity)
        };
        draw_circle(buf, cx, cy, size * 0.55, hover_bg);
    }

    let color = if is_light {
        Color::rgba(15, 23, 42, if is_hovered { 0.98 } else { 0.88 } * opacity)
    } else {
        Color::rgba(
            255,
            255,
            255,
            if is_hovered { 0.98 } else { 0.88 } * opacity,
        )
    };
    let r = size * 0.36;

    // Draw circular arc leaving top open (flipped horizontally)
    let steps = 22;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = -0.35 * std::f32::consts::PI + t * 1.50 * std::f32::consts::PI;
        let px = cx - angle.cos() * r;
        let py = cy + angle.sin() * r;
        draw_circle(buf, px, py, 0.70, color);
    }

    // Arrowhead at top-right pointing down-right
    let arrow_x = cx - (-0.35 * std::f32::consts::PI).cos() * r;
    let arrow_y = cy + (-0.35 * std::f32::consts::PI).sin() * r;
    for i in 0..4 {
        let t = i as f32 * 0.75;
        draw_circle(buf, arrow_x + t * 0.8, arrow_y + t * 0.3, 0.65, color);
        draw_circle(buf, arrow_x - t * 0.3, arrow_y + t * 0.8, 0.65, color);
    }

    // Digit "5" centered in the arc
    text_renderer.draw_text(buf, "5", cx - 2.5, cy + 3.0, 8.5, color, true);
}

pub fn draw_seek_forward_button(
    buf: &mut PixelBuffer,
    text_renderer: &super::text::TextRenderer,
    cx: f32,
    cy: f32,
    size: f32,
    is_hovered: bool,
    opacity: f32,
) {
    draw_seek_forward_button_ex(buf, text_renderer, cx, cy, size, is_hovered, opacity, false);
}

/// Renders Camera Icon (Apple Style)
pub fn draw_camera_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let w = size;
    let h = size * 0.75;
    let r = size * 0.18;
    // Camera body
    draw_rounded_rect(buf, cx - w * 0.5, cy - h * 0.4, w, h, r, color);
    // Top flash bump
    draw_rounded_rect(
        buf,
        cx - w * 0.25,
        cy - h * 0.4 - 2.0,
        w * 0.25,
        2.5,
        1.0,
        color,
    );
    // Center lens circle cutout (dark center, border color)
    draw_circle(
        buf,
        cx,
        cy + h * 0.1,
        size * 0.24,
        Color::rgba(0, 0, 0, 0.7 * color.a),
    );
    draw_circle(buf, cx, cy + h * 0.1, size * 0.12, color);
}

/// Renders Microphone Icon with optional mute slash (Apple Style)
pub fn draw_microphone_icon(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    size: f32,
    muted: bool,
    color: Color,
) {
    let capsule_w = size * 0.42;
    let capsule_h = size * 0.72;
    let r = capsule_w * 0.5;
    // Center mic capsule
    draw_rounded_rect(
        buf,
        cx - r,
        cy - size * 0.48,
        capsule_w,
        capsule_h,
        r,
        color,
    );

    // U-stand arc around the capsule
    let u_r = size * 0.38;
    for i in 0..12 {
        let t = i as f32 / 11.0;
        let angle = std::f32::consts::PI * t;
        let px = cx + angle.cos() * u_r;
        let py = cy - size * 0.05 + angle.sin() * u_r;
        draw_circle(buf, px, py, 0.7, color);
    }
    // Vertical stem & base stand
    draw_rounded_rect(
        buf,
        cx - 0.75,
        cy + u_r - size * 0.05,
        1.5,
        size * 0.28,
        0.7,
        color,
    );
    draw_rounded_rect(
        buf,
        cx - size * 0.3,
        cy + u_r + size * 0.20,
        size * 0.6,
        1.5,
        0.7,
        color,
    );

    // Red diagonal slash if muted
    if muted {
        let slash_color = Color::rgba(239, 68, 68, color.a);
        for i in 0..20 {
            let t = (i as f32 / 19.0) - 0.5;
            let px = cx + t * size * 0.9;
            let py = cy - t * size * 0.9;
            draw_circle(buf, px, py, 1.0, slash_color);
        }
    }
}

/// Renders Stopwatch / Focus Timer Icon (Apple Style)
pub fn draw_timer_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let r = size * 0.42;
    // Top stem / button
    draw_rounded_rect(buf, cx - 1.0, cy - r - 3.5, 2.0, 3.5, 0.8, color);
    draw_rounded_rect(buf, cx - 3.0, cy - r - 4.5, 6.0, 1.5, 0.7, color);
    // Outer clock ring
    let s = buf.scale;
    let cx_s = cx * s;
    let cy_s = cy * s;
    let r_s = r * s;
    let min_x = (cx_s - r_s - s).floor().max(0.0) as usize;
    let max_x = (cx_s + r_s + s).ceil().min(buf.width as f32 - 1.0) as usize;
    let min_y = (cy_s - r_s - s).floor().max(0.0) as usize;
    let max_y = (cy_s + r_s + s).ceil().min(buf.height as f32 - 1.0) as usize;
    for py in min_y..=max_y {
        for px in min_x..=max_x {
            let d = ((px as f32 + 0.5 - cx_s).hypot(py as f32 + 0.5 - cy_s) - r_s).abs();
            if d < s {
                buf.blend_pixel(px, py, color.r, color.g, color.b, ((s - d) / s) * color.a);
            }
        }
    }
    // Clock hands (needle pointing to 2 o'clock)
    draw_circle(buf, cx, cy, 1.2, color);
    for i in 1..=6 {
        let t = i as f32 * (r * 0.12);
        draw_circle(buf, cx + t * 0.7, cy - t * 0.7, 0.7, color);
        if i <= 4 {
            draw_circle(buf, cx, cy - t * 0.8, 0.7, color);
        }
    }
}

/// Renders Eyedropper / Color Picker Icon
pub fn draw_eyedropper_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let s = size * 0.4;
    // Angled dropper body (45 degrees)
    for i in 0..12 {
        let t = (i as f32 / 11.0) * s * 1.6;
        let px = cx - s * 0.8 + t;
        let py = cy + s * 0.8 - t;
        draw_circle(buf, px, py, 1.2, color);
    }
    // Dropper tip
    draw_circle(buf, cx - s * 0.9, cy + s * 0.9, 0.8, color);
    // Reservoir bulb at top-right
    draw_circle(buf, cx + s * 0.9, cy - s * 0.9, s * 0.45, color);
}

/// Renders Screen Snip / Crop Icon
pub fn draw_snip_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let r = size * 0.38;
    // Top-left corner
    draw_rounded_rect(buf, cx - r, cy - r, r * 1.2, 1.5, 0.7, color);
    draw_rounded_rect(buf, cx - r, cy - r, 1.5, r * 1.2, 0.7, color);
    // Bottom-right corner
    draw_rounded_rect(
        buf,
        cx + r - r * 1.2,
        cy + r - 1.5,
        r * 1.2,
        1.5,
        0.7,
        color,
    );
    draw_rounded_rect(
        buf,
        cx + r - 1.5,
        cy + r - r * 1.2,
        1.5,
        r * 1.2,
        0.7,
        color,
    );
    // Center crosshair
    draw_circle(buf, cx, cy, 1.0, color);
}

/// Renders a sharp, elegant Refresh / Sync Icon (circular arrow)
pub fn draw_refresh_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, r: f32, color: Color) {
    let steps = 18;
    // 270-degree arc from -PI/2 to PI
    for i in 0..steps {
        let angle = -std::f32::consts::FRAC_PI_2
            + (i as f32 / steps as f32) * (std::f32::consts::PI * 1.55);
        let px = cx + angle.cos() * r;
        let py = cy + angle.sin() * r;
        draw_circle(buf, px, py, 0.75, color);
    }
    // Arrow head at top end
    let tip_x = cx + 0.5;
    let tip_y = cy - r;
    for i in 0..4 {
        let t = i as f32 / 3.0;
        draw_circle(buf, tip_x - t * 2.5, tip_y - 1.5 + t * 1.5, 0.75, color);
        draw_circle(buf, tip_x - t * 2.5, tip_y + 1.5 - t * 1.5, 0.75, color);
    }
}

/// Renders a sharp Crescent Moon Icon 🌙 for Dark mode toggle
pub fn draw_moon_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, r: f32, color: Color) {
    let s = buf.scale;
    let cx = cx * s;
    let cy = cy * s;
    let r = r * s;
    let min_x = (cx - r - 1.0).floor().max(0.0) as usize;
    let max_x = (cx + r + 1.0).ceil().min(buf.width as f32) as usize;
    let min_y = (cy - r - 1.0).floor().max(0.0) as usize;
    let max_y = (cy + r + 1.0).ceil().min(buf.height as f32) as usize;

    let cutout_cx = cx + r * 0.44;
    let cutout_cy = cy - r * 0.20;
    let cutout_r = r * 0.82;

    for py in min_y..max_y {
        let pyf = py as f32 + 0.5;
        for px in min_x..max_x {
            let pxf = px as f32 + 0.5;
            let d_main = (pxf - cx).hypot(pyf - cy);
            let d_cut = (pxf - cutout_cx).hypot(pyf - cutout_cy);

            let cov_main = (r - d_main + 0.5).clamp(0.0, 1.0);
            let cov_cut = (d_cut - cutout_r + 0.5).clamp(0.0, 1.0);
            let cov = cov_main * cov_cut;

            if cov > 0.0 {
                buf.blend_pixel(px, py, color.r, color.g, color.b, cov * color.a);
            }
        }
    }
}

/// Renders Apple-style Sun/Moon theme toggle pill with kinetic sliding thumb animation
#[allow(clippy::too_many_arguments)]
pub fn draw_theme_toggle_animated(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    theme_t: f32, // 0.0 = Sun (Light), 1.0 = Moon (Dark)
    is_hovered: bool,
    opacity: f32,
) {
    let r = h * 0.5;
    let t_clamped = theme_t.clamp(0.0, 1.0);

    // Pill capsule background: clean crystal glass in both themes
    let bg_alpha = if is_hovered { 0.22 } else { 0.12 } * opacity;
    let bg_color = Color::rgba(255, 255, 255, bg_alpha);
    let stroke_color = Color::rgba(255, 255, 255, 0.22 * opacity);
    draw_rounded_rect(buf, x, y, w, h, r, bg_color);
    draw_rounded_rect_stroke(buf, x, y, w, h, r, 0.75, stroke_color);

    let thumb_r = r - 1.5;
    let sun_cx = x + r + 0.5;
    let moon_cx = x + w - r - 0.5;
    let cy = y + r;

    // Smooth sliding thumb position driven by mass-spring physics
    let thumb_cx = sun_cx + (moon_cx - sun_cx) * theme_t;

    // Thumb background: blends between bright white jewel (Sun) and frosted dark obsidian (Moon)
    let thumb_alpha = (0.95 - t_clamped * 0.65) * opacity;
    let thumb_bg = Color::rgba(255, 255, 255, thumb_alpha);
    draw_circle(buf, thumb_cx, cy, thumb_r, thumb_bg);

    // Sun icon on left (glows golden when active near t = 0)
    let sun_glow = (1.0 - t_clamped * 1.5).clamp(0.0, 1.0);
    let sun_color = if sun_glow > 0.05 {
        Color::rgba(
            (200.0 + 45.0 * sun_glow).min(255.0) as u8,
            (200.0 - 42.0 * sun_glow) as u8,
            (200.0 - 189.0 * sun_glow) as u8,
            (0.50 + 0.48 * sun_glow) * opacity,
        )
    } else {
        Color::rgba(200, 205, 215, 0.45 * opacity)
    };
    draw_sun_icon(buf, sun_cx, cy, 4.2, sun_color);

    // Moon icon on right (glows crisp white when active near t = 1)
    let moon_glow = ((theme_t - 0.3) / 0.7).clamp(0.0, 1.0);
    let moon_color = Color::rgba(255, 255, 255, (0.45 + 0.53 * moon_glow) * opacity);
    draw_moon_icon(buf, moon_cx, cy, 4.0, moon_color);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_theme_toggle(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    is_dark: bool,
    is_hovered: bool,
    opacity: f32,
) {
    let t = if is_dark { 1.0 } else { 0.0 };
    draw_theme_toggle_animated(buf, x, y, w, h, t, is_hovered, opacity);
}

/// Renders a Clean Vector Clipboard Icon
pub fn draw_clipboard_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let w = size * 0.75;
    let h = size;
    let x0 = cx - w * 0.5;
    let y0 = cy - h * 0.5;

    // Board body outline
    draw_rounded_rect_stroke(buf, x0, y0 + 2.0, w, h - 2.0, 3.0, 1.2, color);

    // Top metal clip
    let clip_w = w * 0.55;
    draw_rounded_rect(buf, cx - clip_w * 0.5, y0, clip_w, 4.0, 1.5, color);

    // Document inner lines
    let inner_w = w - 6.0;
    draw_rounded_rect(buf, x0 + 3.0, y0 + 7.0, inner_w, 1.2, 0.5, color);
    draw_rounded_rect(buf, x0 + 3.0, y0 + 10.5, inner_w * 0.7, 1.2, 0.5, color);
}

/// Renders a delicate Vector Location Pin (Apple style)
pub fn draw_location_pin(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let r = size * 0.42;
    let pin_top_cy = cy - size * 0.18;
    // Upper circular head
    draw_circle(buf, cx, pin_top_cy, r, color);
    // Lower pointy teardrop
    let bottom_y = cy + size * 0.45;
    for i in 0..5 {
        let t = i as f32 / 4.0;
        let py = pin_top_cy + (bottom_y - pin_top_cy) * t;
        let w = r * (1.0 - t * 0.85);
        draw_circle(buf, cx, py, w, color);
    }
    // Inner cutout dot (hollow center)
    draw_circle(
        buf,
        cx,
        pin_top_cy,
        r * 0.38,
        Color::rgba(0, 0, 0, color.a * 0.7),
    );
}

/// Renders a delicate Apple-style Cloud icon (1.6:1 wide aspect ratio)
pub fn draw_cloud_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let base_w = size * 1.15;
    let base_h = size * 0.32;
    let base_y = cy + size * 0.10;
    // Flat/rounded horizontal base
    draw_rounded_rect(
        buf,
        cx - base_w * 0.5,
        base_y,
        base_w,
        base_h,
        base_h * 0.5,
        color,
    );

    // Left puff
    draw_circle(buf, cx - size * 0.30, cy + size * 0.06, size * 0.25, color);
    // Center-left main dome (highest peak)
    draw_circle(buf, cx - size * 0.04, cy - size * 0.10, size * 0.35, color);
    // Center-right secondary dome
    draw_circle(buf, cx + size * 0.22, cy - size * 0.02, size * 0.28, color);
    // Far-right puff
    draw_circle(buf, cx + size * 0.40, cy + size * 0.09, size * 0.21, color);
}

/// Renders a minimalist Rain icon (cloud + angled raindrops)
pub fn draw_rain_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    // Cloud slightly lifted
    draw_cloud_icon(buf, cx, cy - size * 0.15, size * 0.90, color);

    // 3 raindrops
    let drop_len = size * 0.22;
    let drop_r = 0.9;
    let rain_drops = [-size * 0.24, 0.0, size * 0.24];
    for &dx in &rain_drops {
        let x1 = cx + dx;
        let y1 = cy + size * 0.18;
        let x2 = x1 - size * 0.08;
        let y2 = y1 + drop_len;
        for i in 0..5 {
            let t = i as f32 / 4.0;
            let px = x1 + (x2 - x1) * t;
            let py = y1 + (y2 - y1) * t;
            draw_circle(buf, px, py, drop_r, color);
        }
    }
}

/// Renders a Thunderstorm icon (cloud + mini lightning bolt)
pub fn draw_thunder_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    draw_cloud_icon(buf, cx, cy - size * 0.15, size * 0.90, color);
    draw_lightning_bolt(buf, cx, cy + size * 0.25, size * 0.5, color);
}

/// Renders a Drizzle / Fog icon
pub fn draw_fog_icon(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let line_w = size * 0.8;
    let line_h = 1.4;
    draw_rounded_rect(
        buf,
        cx - line_w * 0.5,
        cy - size * 0.22,
        line_w,
        line_h,
        0.7,
        color,
    );
    draw_rounded_rect(buf, cx - line_w * 0.4, cy, line_w * 0.8, line_h, 0.7, color);
    draw_rounded_rect(
        buf,
        cx - line_w * 0.3,
        cy + size * 0.22,
        line_w * 0.6,
        line_h,
        0.7,
        color,
    );
}

/// Renders a Partly Cloudy icon (Sun/Moon peeking behind wide cloud)
pub fn draw_partly_cloudy_icon(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    size: f32,
    is_day: bool,
    color: Color,
) {
    // Sun or Moon in background (positioned at top-left)
    if is_day {
        draw_sun_icon(buf, cx - size * 0.22, cy - size * 0.20, size * 0.34, color);
    } else {
        draw_moon_icon(buf, cx - size * 0.22, cy - size * 0.20, size * 0.32, color);
    }
    // Wide Cloud in foreground
    draw_cloud_icon(buf, cx + size * 0.06, cy + size * 0.10, size * 0.85, color);
}

/// Main entry point for drawing any weather condition vector icon
pub fn draw_weather_icon(
    buf: &mut PixelBuffer,
    cx: f32,
    cy: f32,
    size: f32,
    condition: crate::system::WeatherCondition,
    is_day: bool,
    color: Color,
) {
    match condition {
        crate::system::WeatherCondition::Clear => {
            if is_day {
                draw_sun_icon(buf, cx, cy, size * 0.48, color);
            } else {
                draw_moon_icon(buf, cx, cy, size * 0.45, color);
            }
        }
        crate::system::WeatherCondition::PartlyCloudy => {
            draw_partly_cloudy_icon(buf, cx, cy, size, is_day, color);
        }
        crate::system::WeatherCondition::Cloudy => {
            draw_cloud_icon(buf, cx, cy, size * 0.95, color);
        }
        crate::system::WeatherCondition::Rain => {
            draw_rain_icon(buf, cx, cy, size, color);
        }
        crate::system::WeatherCondition::Drizzle => {
            draw_rain_icon(buf, cx, cy, size * 0.9, color);
        }
        crate::system::WeatherCondition::Thunderstorm => {
            draw_thunder_icon(buf, cx, cy, size, color);
        }
        crate::system::WeatherCondition::Fog => {
            draw_fog_icon(buf, cx, cy, size, color);
        }
        crate::system::WeatherCondition::Snow => {
            draw_cloud_icon(buf, cx, cy - size * 0.15, size * 0.88, color);
            draw_circle(buf, cx - size * 0.2, cy + size * 0.25, 1.2, color);
            draw_circle(buf, cx, cy + size * 0.32, 1.4, color);
            draw_circle(buf, cx + size * 0.2, cy + size * 0.25, 1.2, color);
        }
    }
}

/// Renders a beautiful 4-pointed Gemini AI sparkle / star icon
pub fn draw_gemini_sparkle(buf: &mut PixelBuffer, cx: f32, cy: f32, r: f32, color: Color) {
    let s = buf.scale;
    let cx = cx * s;
    let cy = cy * s;
    let r = r * s;
    let min_x = (cx - r).floor().max(0.0) as usize;
    let max_x = (cx + r).ceil().min(buf.width as f32 - 1.0) as usize;
    let min_y = (cy - r).floor().max(0.0) as usize;
    let max_y = (cy + r).ceil().min(buf.height as f32 - 1.0) as usize;

    for py in min_y..=max_y {
        let dy = ((py as f32 + 0.5 - cy) / r).abs();
        for px in min_x..=max_x {
            let dx = ((px as f32 + 0.5 - cx) / r).abs();
            // Astroid curve: dx^0.55 + dy^0.55 <= 1.0
            if dx <= 1.0 && dy <= 1.0 {
                let dist = dx.powf(0.55) + dy.powf(0.55);
                if dist <= 1.0 {
                    let alpha = ((1.0 - dist) * 2.5).clamp(0.0, 1.0) * color.a;
                    buf.blend_pixel(px, py, color.r, color.g, color.b, alpha);
                }
            }
        }
    }
}

/// Renders a sleek right-pointing send / paper airplane icon
pub fn draw_send_arrow(buf: &mut PixelBuffer, cx: f32, cy: f32, size: f32, color: Color) {
    let p_tip = (cx + size * 0.52, cy);
    let p_top = (cx - size * 0.44, cy - size * 0.44);
    let p_bot = (cx - size * 0.44, cy + size * 0.44);
    let p_indent = (cx - size * 0.12, cy);

    let steps = 7;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        // Upper wing
        let ux = p_top.0 + t * (p_tip.0 - p_top.0);
        let uy = p_top.1 + t * (p_tip.1 - p_top.1);
        draw_circle(buf, ux, uy, 0.85, color);

        // Lower wing
        let bx = p_bot.0 + t * (p_tip.0 - p_bot.0);
        let by = p_bot.1 + t * (p_tip.1 - p_bot.1);
        draw_circle(buf, bx, by, 0.85, color);

        // Inner upper edge
        let ix1 = p_top.0 + t * (p_indent.0 - p_top.0);
        let iy1 = p_top.1 + t * (p_indent.1 - p_top.1);
        draw_circle(buf, ix1, iy1, 0.8, color);

        // Inner lower edge
        let ix2 = p_bot.0 + t * (p_indent.0 - p_bot.0);
        let iy2 = p_bot.1 + t * (p_indent.1 - p_bot.1);
        draw_circle(buf, ix2, iy2, 0.8, color);
    }
}

/// Returns discrete speaker wave tier: 0 = muted/silent, 1 = low (<50%), 2 = high (>=50%).
#[inline]
pub fn volume_icon_level(volume_percent: f32, muted: bool) -> u8 {
    if muted || !volume_percent.is_finite() || volume_percent <= 0.5 {
        0
    } else if volume_percent < 50.0 {
        1
    } else {
        2
    }
}

fn draw_aa_line_segment(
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
    let min_x = (x0.min(x1) - pad).floor().max(0.0) as usize;
    let max_x = (x0.max(x1) + pad).ceil().min(buf.width as f32) as usize;
    let min_y = (y0.min(y1) - pad).floor().max(0.0) as usize;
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

/// Renders a crisp anti-aliased speaker icon matching the System Tray Island speaker geometry,
/// scaled to `size` DIPs with dynamic 0/1/2 wave arcs and red muted X.
pub fn draw_volume_speaker_icon(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    size: f32,
    volume_percent: f32,
    muted: bool,
    color: Color,
) {
    if color.a <= 0.001 || size <= 0.0 {
        return;
    }
    let k = size / 16.0;
    let box_w = 3.2 * k;
    let box_h = 5.4 * k;
    let box_y = y + (size - box_h) * 0.5;
    draw_rounded_rect(buf, x + 0.8 * k, box_y, box_w, box_h, 1.1 * k, color);

    let s = buf.scale;
    let cone_x0 = (x + 3.4 * k) * s;
    let cone_w = (4.6 * k) * s;
    let y_s = y * s;
    let size_s = size * s;
    let box_y_s = box_y * s;
    let box_h_s = box_h * s;
    let cone_min_x = cone_x0.floor().max(0.0) as usize;
    let cone_max_x = (cone_x0 + cone_w + 1.0).ceil().min(buf.width as f32) as usize;
    let cone_min_y = (y_s + 1.5 * k * s).floor().max(0.0) as usize;
    let cone_max_y = (y_s + size_s - 1.5 * k * s).ceil().min(buf.height as f32) as usize;
    let tip_top = y_s + 2.6 * k * s;
    let tip_bot = y_s + size_s - 2.6 * k * s;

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

    let icon_level = volume_icon_level(volume_percent, muted);
    if icon_level == 0 {
        let rx = x + 12.2 * k;
        let ry = y + 8.0 * k;
        let arm = 2.1 * k;
        let red = Color::rgba(239, 68, 68, color.a);
        draw_aa_line_segment(buf, rx - arm, ry - arm, rx + arm, ry + arm, 0.78 * k, red);
        draw_aa_line_segment(buf, rx - arm, ry + arm, rx + arm, ry - arm, 0.78 * k, red);
    } else {
        let origin_x = (x + 6.4 * k) * s;
        let origin_y = (y + 8.0 * k) * s;
        let show_second = icon_level >= 2;
        let min_x = (origin_x + 2.0 * k * s).floor().max(0.0) as usize;
        let max_x = (origin_x + 9.5 * k * s).ceil().min(buf.width as f32) as usize;
        let min_y = (origin_y - 7.0 * k * s).floor().max(0.0) as usize;
        let max_y = (origin_y + 7.0 * k * s).ceil().min(buf.height as f32) as usize;
        let tan_max = 42.0f32.to_radians().tan();
        let half_w = 0.74f32 * k * s;

        for py in min_y..max_y {
            let dy = ((py as f32 + 0.5) - origin_y).abs();
            for px in min_x..max_x {
                let dx = (px as f32 + 0.5) - origin_x;
                if dx <= 0.8 * k * s || dy > dx * tan_max + k * s {
                    continue;
                }
                let r = dx.hypot(dy);
                let mut min_d = (r - 4.1 * k * s).abs();
                if show_second {
                    min_d = min_d.min((r - 6.9 * k * s).abs());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_volume_icon_level() {
        assert_eq!(volume_icon_level(65.0, true), 0);
        assert_eq!(volume_icon_level(0.0, false), 0);
        assert_eq!(volume_icon_level(0.5, false), 0);
        assert_eq!(volume_icon_level(f32::NAN, false), 0);
        assert_eq!(volume_icon_level(12.0, false), 1);
        assert_eq!(volume_icon_level(49.9, false), 1);
        assert_eq!(volume_icon_level(50.0, false), 2);
        assert_eq!(volume_icon_level(100.0, false), 2);
    }
}
