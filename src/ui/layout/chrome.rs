//! Shared header bar, top navigation dock, click dispatch, and formatting helpers.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_header_bar(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        state: &IslandState,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + 18.0;
        let bat_cx = x + w * 0.5 - 72.0;
        draw_battery_circle_ring_adaptive(
            buf,
            bat_cx,
            cy,
            6.0,
            state.battery_percent,
            state.is_charging,
            state.is_energy_saver,
            opacity,
            is_light,
        );

        let header_time_color = if is_light {
            Color::rgba(15, 23, 42, 0.96 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        let header_time = get_formatted_header_time();
        text_renderer.draw_text(
            buf,
            &header_time,
            bat_cx + 14.0,
            cy + 4.0,
            11.5,
            header_time_color,
            true,
        );

        let wave_x = x + w - 38.0;
        self.draw_and_record_sound_wave(
            buf,
            wave_x,
            cy - 6.0,
            22.0,
            12.0,
            state.media_info.is_playing,
            state.anim_time,
            opacity,
            is_light,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_top_navigation_dock(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        cx: f32,
        cy: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        const TITLES: [&str; 8] = [
            "Music",
            "Weather",
            "Shelf",
            "Calendar",
            "To-Do",
            "Tools",
            "Timer",
            "Assistant",
        ];

        let inactive_w = 19.0;
        let item_gap = 2.0;
        let total_items = 8;
        let dock_h = 20.0;
        let dock_r = 10.0;

        // Measure ideal active width for each title
        let mut active_widths = [0.0f32; 8];
        for i in 0..8 {
            let (tw, _) = text_renderer.measure_text(TITLES[i], 9.0, true);
            active_widths[i] = (tw + 26.0).max(52.0);
        }

        // Kinetic floating cursor position t driven by dock_pos spring
        let t = state.dock_pos.current;
        let clamped_t = t.clamp(0.0, 7.0);

        // Smooth continuous weights for each tab: 1.0 when active, linearly decaying to 0.0 when distance >= 1.0
        let mut weights = [0.0f32; 8];
        let mut item_widths = [0.0f32; 8];
        let mut total_content_w = 0.0f32;
        for i in 0..8 {
            let dist = (clamped_t - i as f32).abs();
            let p = (1.0 - dist).max(0.0);
            weights[i] = p;
            let w = inactive_w + (active_widths[i] - inactive_w) * p;
            item_widths[i] = w;
            total_content_w += w;
        }

        let total_dock_w = total_content_w + (total_items - 1) as f32 * item_gap + 8.0;
        let dock_x = cx - total_dock_w * 0.5;
        let dock_y = cy - dock_h * 0.5;

        // Semantic Dock styling: Dark charcoal & slate on Frosted Light, Crisp white on Dark Obsidian
        let (dock_bg, dock_stroke, pill_bg, pill_stroke, active_fg, hover_bg, hover_fg, normal_fg) =
            if is_light {
                (
                    Color::rgba(0, 0, 0, 0.06 * opacity),
                    Color::rgba(0, 0, 0, 0.09 * opacity),
                    Color::rgba(0, 0, 0, 0.12 * opacity),
                    Color::rgba(0, 0, 0, 0.18 * opacity),
                    Color::rgba(15, 23, 42, 0.98 * opacity),
                    Color::rgba(0, 0, 0, 0.08 * opacity),
                    Color::rgba(15, 23, 42, 0.92 * opacity),
                    Color::rgba(71, 85, 105, 0.65 * opacity),
                )
            } else {
                (
                    Color::rgba(255, 255, 255, 0.07 * opacity),
                    Color::rgba(255, 255, 255, 0.12 * opacity),
                    Color::rgba(255, 255, 255, 0.22 * opacity),
                    Color::rgba(255, 255, 255, 0.35 * opacity),
                    Color::rgba(255, 255, 255, 0.98 * opacity),
                    Color::rgba(255, 255, 255, 0.12 * opacity),
                    Color::rgba(255, 255, 255, 0.95 * opacity),
                    Color::rgba(255, 255, 255, 0.40 * opacity),
                )
            };

        // Render base dock background track
        draw_rounded_rect(buf, dock_x, dock_y, total_dock_w, dock_h, dock_r, dock_bg);
        draw_rounded_rect_stroke(
            buf,
            dock_x,
            dock_y,
            total_dock_w,
            dock_h,
            dock_r,
            1.0,
            dock_stroke,
        );

        // Compute starting x-position for each tab
        let mut item_xs = [0.0f32; 8];
        let mut cur_x = dock_x + 4.0;
        for i in 0..8 {
            item_xs[i] = cur_x;
            cur_x += item_widths[i] + item_gap;
        }

        // Continuous sliding capsule pill position and width with rubber-band edge overshoot
        let idx_floor = clamped_t.floor() as usize;
        let idx_ceil = (idx_floor + 1).min(7);
        let frac = clamped_t - idx_floor as f32;

        let base_pill_x = item_xs[idx_floor] * (1.0 - frac) + item_xs[idx_ceil] * frac;
        let pill_w = item_widths[idx_floor] * (1.0 - frac) + item_widths[idx_ceil] * frac;
        let overshoot_offset = (t - clamped_t) * (inactive_w + item_gap);
        let pill_x = base_pill_x + overshoot_offset;

        // Render kinetic sliding glass capsule pill
        draw_rounded_rect(
            buf,
            pill_x,
            dock_y + 2.0,
            pill_w,
            dock_h - 4.0,
            8.0,
            pill_bg,
        );
        draw_rounded_rect_stroke(
            buf,
            pill_x,
            dock_y + 2.0,
            pill_w,
            dock_h - 4.0,
            8.0,
            1.0,
            pill_stroke,
        );

        // Render tabs: icons, animated labels, hover states, and click targets
        for i in 0..total_items {
            let page = ExpandedPage::from_index(i);
            let w = item_widths[i];
            let ix = item_xs[i];
            let p = weights[i];

            let item_rect = Rect {
                x: ix,
                y: dock_y + 2.0,
                w,
                h: dock_h - 4.0,
            };

            let is_hover = cursor_pos
                .map(|(px, py)| item_rect.contains(px, py))
                .unwrap_or(false);

            if is_hover && p < 0.25 {
                draw_rounded_rect(
                    buf,
                    item_rect.x,
                    item_rect.y,
                    item_rect.w,
                    item_rect.h,
                    8.0,
                    hover_bg,
                );
            }

            // Smooth color interpolation between normal and active
            let icon_color = if p > 0.02 {
                let r = (normal_fg.r as f32 * (1.0 - p) + active_fg.r as f32 * p).round() as u8;
                let g = (normal_fg.g as f32 * (1.0 - p) + active_fg.g as f32 * p).round() as u8;
                let b = (normal_fg.b as f32 * (1.0 - p) + active_fg.b as f32 * p).round() as u8;
                let a = normal_fg.a * (1.0 - p) + active_fg.a * p;
                Color::rgba(r, g, b, a)
            } else if is_hover {
                hover_fg
            } else {
                normal_fg
            };

            // Micro-icon smoothly glides from centered (inactive) to x+10 (active)
            let icon_cx = ix + (inactive_w * 0.5) * (1.0 - p) + 10.0 * p;
            draw_dock_icon(buf, i, icon_cx, cy, icon_color);

            // Active page label smoothly fades in/out with spring progress
            if p > 0.05 {
                let label_a = (active_fg.a * p).clamp(0.0, 1.0);
                let label_color = Color::rgba(active_fg.r, active_fg.g, active_fg.b, label_a);
                let text_x = ix + 19.0;
                text_renderer.draw_text(buf, TITLES[i], text_x, cy + 3.5, 9.0, label_color, true);
            }

            self.click_targets
                .push((item_rect, ClickAction::SelectPage(page)));
        }
    }

    pub fn handle_click(&self, px: f32, py: f32) -> Option<ClickAction> {
        for (rect, action) in self.click_targets.iter().rev() {
            if rect.contains(px, py) {
                return Some(action.clone());
            }
        }
        None
    }
}

pub(super) fn draw_dock_icon(
    buf: &mut PixelBuffer,
    page_idx: usize,
    cx: f32,
    cy: f32,
    color: Color,
) {
    match page_idx {
        0 => {
            // Music: Clean musical eighth note
            draw_circle(buf, cx - 1.8, cy + 2.2, 1.8, color);
            draw_rounded_rect(buf, cx - 0.7, cy - 3.5, 1.2, 5.5, 0.6, color);
            draw_circle(buf, cx + 0.8, cy - 2.8, 0.65, color);
            draw_circle(buf, cx + 1.8, cy - 1.6, 0.65, color);
        }
        1 => {
            // Weather: Sun
            draw_sun_icon(buf, cx, cy, 3.2, color);
        }
        2 => {
            // Shelf: Folder / File
            draw_file_icon(buf, cx - 3.5, cy - 4.0, 7.5, color);
        }
        3 => {
            // Calendar: Clean calendar icon
            draw_rounded_rect_stroke(buf, cx - 4.5, cy - 3.5, 9.0, 8.5, 1.5, 0.9, color);
            draw_rounded_rect(buf, cx - 3.5, cy - 1.5, 7.0, 1.0, 0.5, color);
            draw_circle(buf, cx - 2.0, cy - 4.2, 0.6, color);
            draw_circle(buf, cx + 2.0, cy - 4.2, 0.6, color);
            draw_circle(buf, cx - 1.8, cy + 1.5, 0.6, color);
            draw_circle(buf, cx + 1.8, cy + 1.5, 0.6, color);
        }
        4 => {
            // To-Do: Checklist checkbox with checkmark
            draw_todo_checkbox(buf, cx, cy, 4.2, true, false, color.a);
        }
        5 => {
            // Tools: Settings / Sliders
            draw_rounded_rect(buf, cx - 4.5, cy - 2.6, 9.0, 1.0, 0.5, color);
            draw_rounded_rect(buf, cx - 4.5, cy + 1.8, 9.0, 1.0, 0.5, color);
            draw_circle(buf, cx - 1.5, cy - 2.2, 1.3, color);
            draw_circle(buf, cx + 1.8, cy + 2.2, 1.3, color);
        }
        6 => {
            // Timer: Stopwatch
            draw_timer_icon(buf, cx, cy, 7.5, color);
        }
        7 => {
            // Assistant: Gemini sparkle
            draw_gemini_sparkle(buf, cx, cy, 3.8, color);
        }
        _ => {}
    }
}

pub(super) fn format_media_display(raw_title: &str, raw_artist: &str) -> (String, String) {
    let mut title = raw_title.trim();
    let artist = raw_artist.trim();

    let mut detected_service: Option<&str> = None;
    let suffixes = [
        (" - Netflix", "Netflix"),
        (" | Netflix", "Netflix"),
        (" - Watch on Netflix", "Netflix"),
        (" | Watch on Netflix", "Netflix"),
        (" - Disney+", "Disney+"),
        (" | Disney+", "Disney+"),
        (" - Prime Video", "Prime Video"),
        (" | Prime Video", "Prime Video"),
        (" - HBO Max", "HBO Max"),
        (" | HBO Max", "HBO Max"),
        (" - Apple TV", "Apple TV"),
        (" | Apple TV", "Apple TV"),
    ];
    for &(suf, service) in &suffixes {
        if let Some(prefix) = crate::platform::win32::strip_suffix_ascii_ci(title, suf) {
            let trimmed = prefix.trim();
            if !trimmed.is_empty() {
                title = trimmed;
                detected_service = Some(service);
                break;
            }
        }
    }

    let artist_str = if !artist.is_empty() {
        artist.to_string()
    } else if let Some(service) = detected_service {
        service.to_string()
    } else {
        "Media Player".to_string()
    };

    (title.to_string(), artist_str)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_album_art_tile(
    buf: &mut PixelBuffer,
    x: f32,
    y: f32,
    size: f32,
    artwork: Option<&[u32]>,
    art_w: usize,
    art_h: usize,
    opacity: f32,
) {
    let r = (size * 0.22).min(8.0);
    if let Some(pixels) = artwork {
        if art_w > 0 && art_h > 0 && pixels.len() >= art_w * art_h {
            let s = buf.scale;
            let px0 = x * s;
            let py0 = y * s;
            let psize = (size * s).max(1.0);
            let pr = r * s;
            let min_x = px0.floor().max(0.0) as usize;
            let max_x = (px0 + psize).ceil().min(buf.width as f32) as usize;
            let min_y = py0.floor().max(0.0) as usize;
            let max_y = (py0 + psize).ceil().min(buf.height as f32) as usize;

            for py in min_y..max_y {
                let p_yf = py as f32 + 0.5;
                let v = ((p_yf - py0) / psize).clamp(0.0, 1.0);
                let fy = v * (art_h - 1) as f32;
                let y0 = (fy.floor() as usize).min(art_h - 1);
                let y1 = (y0 + 1).min(art_h - 1);
                let wy = fy - y0 as f32;

                for px in min_x..max_x {
                    let p_xf = px as f32 + 0.5;
                    let u = ((p_xf - px0) / psize).clamp(0.0, 1.0);
                    let fx = u * (art_w - 1) as f32;
                    let x0 = (fx.floor() as usize).min(art_w - 1);
                    let x1 = (x0 + 1).min(art_w - 1);
                    let wx = fx - x0 as f32;

                    let dx = if p_xf < px0 + pr {
                        px0 + pr - p_xf
                    } else if p_xf > px0 + psize - pr {
                        p_xf - (px0 + psize - pr)
                    } else {
                        0.0
                    };
                    let dy = if p_yf < py0 + pr {
                        py0 + pr - p_yf
                    } else if p_yf > py0 + psize - pr {
                        p_yf - (py0 + psize - pr)
                    } else {
                        0.0
                    };
                    let dist = (dx * dx + dy * dy).sqrt();
                    let coverage = if dx > 0.0 && dy > 0.0 {
                        (pr + 0.5 - dist).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };

                    if coverage > 0.01 {
                        let p00 = pixels[y0 * art_w + x0];
                        let p10 = pixels[y0 * art_w + x1];
                        let p01 = pixels[y1 * art_w + x0];
                        let p11 = pixels[y1 * art_w + x1];

                        let w00 = (1.0 - wx) * (1.0 - wy);
                        let w10 = wx * (1.0 - wy);
                        let w01 = (1.0 - wx) * wy;
                        let w11 = wx * wy;

                        let sa = (((p00 >> 24) & 0xFF) as f32 * w00
                            + ((p10 >> 24) & 0xFF) as f32 * w10
                            + ((p01 >> 24) & 0xFF) as f32 * w01
                            + ((p11 >> 24) & 0xFF) as f32 * w11)
                            / 255.0
                            * opacity
                            * coverage;
                        let sr = (((p00 >> 16) & 0xFF) as f32 * w00
                            + ((p10 >> 16) & 0xFF) as f32 * w10
                            + ((p01 >> 16) & 0xFF) as f32 * w01
                            + ((p11 >> 16) & 0xFF) as f32 * w11)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                        let sg = (((p00 >> 8) & 0xFF) as f32 * w00
                            + ((p10 >> 8) & 0xFF) as f32 * w10
                            + ((p01 >> 8) & 0xFF) as f32 * w01
                            + ((p11 >> 8) & 0xFF) as f32 * w11)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                        let sb = ((p00 & 0xFF) as f32 * w00
                            + (p10 & 0xFF) as f32 * w10
                            + (p01 & 0xFF) as f32 * w01
                            + (p11 & 0xFF) as f32 * w11)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                        buf.blend_pixel(px, py, sr, sg, sb, sa);
                    }
                }
            }
            draw_rounded_rect_stroke(
                buf,
                x,
                y,
                size,
                size,
                r,
                1.0,
                Color::rgba(255, 255, 255, 0.20 * opacity),
            );
            return;
        }
    }

    let fb_r = (size * 0.24).min(10.0);
    draw_rounded_rect(
        buf,
        x,
        y,
        size,
        size,
        fb_r,
        Color::rgba(30, 41, 59, 0.85 * opacity),
    );
    draw_rounded_rect_stroke(
        buf,
        x,
        y,
        size,
        size,
        fb_r,
        1.0,
        Color::rgba(255, 255, 255, 0.15 * opacity),
    );

    let cx = x + size * 0.5;
    let cy = y + size * 0.5;
    draw_circle(
        buf,
        cx,
        cy,
        (size * 0.29).max(3.5),
        Color::rgba(56, 189, 248, 0.9 * opacity),
    );
    draw_circle(
        buf,
        cx,
        cy,
        (size * 0.10).max(1.5),
        Color::rgba(15, 23, 42, 0.95 * opacity),
    );
}

pub(super) fn format_seconds(secs: u32) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{:02}:{:02}", m, s)
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub(super) fn get_formatted_date_parts() -> (String, String) {
    unsafe {
        let st = windows::Win32::System::SystemInformation::GetLocalTime();
        let day_str = DAYS.get(st.wDayOfWeek as usize).copied().unwrap_or("Sun");
        let mon_str = MONTHS
            .get(st.wMonth.saturating_sub(1) as usize)
            .copied()
            .unwrap_or("Jan");
        let date_part = format!("{} {} {} {}", day_str, st.wDay, mon_str, st.wYear);
        let time_part = format!("{:02}:{:02}", st.wHour, st.wMinute);
        (date_part, time_part)
    }
}

pub(super) fn get_formatted_header_time() -> String {
    let (d, t) = get_formatted_date_parts();
    format!("{} {}", d, t)
}
