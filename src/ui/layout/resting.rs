//! Resting, Closed, and ambient wave-only layouts.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_resting(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        opacity: f32,
        backdrop: Option<&BackdropBlur>,
    ) {
        let cy = y + h * 0.5;

        // Register full-island fallback BEFORE specific controls because `handle_click` scans in reverse order.
        self.click_targets
            .push((Rect { x, y, w, h }, ClickAction::NextPage));

        // Dynamically compute perceived wallpaper/desktop luminance behind the island
        let lum = backdrop
            .map(|bd| bd.get_region_luminance(x, y, w, h))
            .unwrap_or(0.0);
        let is_bright = lum > 135.0;

        let primary_text_color = if is_bright {
            Color::rgba(24, 28, 36, 0.96 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let secondary_text_color = if is_bright {
            Color::rgba(51, 65, 85, 0.92 * opacity)
        } else {
            Color::rgba(203, 213, 225, 0.90 * opacity)
        };
        let sep_color = if is_bright {
            Color::rgba(100, 116, 139, 0.85 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.70 * opacity)
        };
        let icon_color = if is_bright {
            Color::rgba(24, 28, 36, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        // Left: Green Battery Ring (adapts background track & charging lightning bolt)
        let bat_cx = x + 18.0;
        draw_battery_circle_ring_adaptive(
            buf,
            bat_cx,
            cy,
            6.0,
            state.battery_percent,
            state.is_charging,
            state.is_energy_saver,
            opacity,
            is_bright,
        );

        if state.active_call.is_active {
            // Feature: Voice / Video Call HUD (Replaces standard resting view during call)
            // 1. Hardware status indicators (Mic + Camera for video call) right next to battery
            let mut icon_x = bat_cx + 16.0;
            let mic_color = if state.privacy.mic_muted {
                Color::rgba(239, 68, 68, 0.98 * opacity)
            } else {
                Color::rgba(249, 115, 22, 0.98 * opacity)
            };
            draw_microphone_icon(buf, icon_x, cy, 10.0, state.privacy.mic_muted, mic_color);
            let mic_rect = Rect {
                x: icon_x - 7.0,
                y: cy - 7.0,
                w: 14.0,
                h: 14.0,
            };
            self.click_targets
                .push((mic_rect, ClickAction::ToggleMicMute));
            icon_x += 13.0;

            if state.active_call.is_video {
                draw_camera_icon(
                    buf,
                    icon_x,
                    cy,
                    11.0,
                    Color::rgba(34, 197, 94, 0.98 * opacity),
                );
            }

            // 2. Right: Local Time (Bold, right-aligned)
            let (_, time_str) = get_formatted_date_parts();
            let (time_w, _) = text_renderer.measure_text(&time_str, 11.5, true);
            let time_x = x + w - 16.0 - time_w;
            text_renderer.draw_text(
                buf,
                &time_str,
                time_x,
                cy + 4.5,
                11.5,
                primary_text_color,
                true,
            );

            // 3. Center: [Caller / App Name] - [Call Duration MM:SS]
            let center_text = format!(
                "{} - {}",
                state.active_call.app_name,
                state.active_call.format_duration()
            );
            let (text_w, _) = text_renderer.measure_text(&center_text, 11.0, true);
            let text_x = x + (w - text_w) * 0.5;
            text_renderer.draw_text(
                buf,
                &center_text,
                text_x,
                cy + 4.0,
                11.0,
                primary_text_color,
                true,
            );
        } else {
            let (date_str, time_str) = get_formatted_date_parts();

            // Rightmost: Privacy Dots (Camera Green Dot, Mic Orange Dot)
            let mut priv_x = x + w - 10.0;
            if state.privacy.camera_active {
                draw_circle(
                    buf,
                    priv_x,
                    cy,
                    3.0,
                    Color::rgba(34, 197, 94, 0.98 * opacity),
                );
                priv_x -= 8.0;
            }
            if state.privacy.mic_active {
                let mic_color = if state.privacy.mic_muted {
                    Color::rgba(239, 68, 68, 0.98 * opacity)
                } else {
                    Color::rgba(249, 115, 22, 0.98 * opacity)
                };
                draw_circle(buf, priv_x, cy, 3.0, mic_color);
                let mic_rect = Rect {
                    x: priv_x - 6.0,
                    y: cy - 6.0,
                    w: 12.0,
                    h: 12.0,
                };
                self.click_targets
                    .push((mic_rect, ClickAction::ToggleMicMute));
                priv_x -= 8.0;
            }

            let privacy_width = (x + w - 10.0) - priv_x;

            // Right: Local Time (Bold, right-aligned before privacy dots)
            let (time_w, _) = text_renderer.measure_text(&time_str, 11.5, true);
            let time_x = x + w - 16.0 - privacy_width - time_w;
            text_renderer.draw_text(
                buf,
                &time_str,
                time_x,
                cy + 4.5,
                11.5,
                primary_text_color,
                true,
            );

            // Center: Weather Micro-Badge (Icon + Temp) • Day, Date, Year (or Network Speed)
            let display_str = if state.network_speed.download_bytes_sec >= 3_125_000 {
                format!("↓ {}", state.network_speed.format_download())
            } else {
                date_str
            };

            let temp_str = state.weather.format_temp_compact();
            let (temp_w, _) = text_renderer.measure_text(&temp_str, 10.5, true);
            let icon_sz = 12.0;
            let sep_str = " • ";
            let (sep_w, _) = text_renderer.measure_text(sep_str, 10.5, false);
            let (disp_w, _) = text_renderer.measure_text(&display_str, 10.5, false);

            let total_center_w = icon_sz + 4.0 + temp_w + sep_w + disp_w;
            let left_bound = bat_cx + 12.0;
            let right_bound = time_x - 6.0;
            let start_center_x = left_bound + (right_bound - left_bound - total_center_w) * 0.5;

            // Weather Icon & Temperature
            let weather_icon_x = start_center_x + icon_sz * 0.5;
            draw_weather_icon(
                buf,
                weather_icon_x,
                cy,
                icon_sz,
                state.weather.condition(),
                state.weather.is_day,
                icon_color,
            );

            let temp_x = start_center_x + icon_sz + 4.0;
            text_renderer.draw_text(
                buf,
                &temp_str,
                temp_x,
                cy + 4.0,
                10.5,
                primary_text_color,
                true,
            );

            // Click target to open Weather directly
            let weather_rect = Rect {
                x: start_center_x - 4.0,
                y,
                w: icon_sz + 4.0 + temp_w + 8.0,
                h,
            };
            self.click_targets
                .push((weather_rect, ClickAction::SelectPage(ExpandedPage::Weather)));

            let sep_x = temp_x + temp_w;
            text_renderer.draw_text(buf, sep_str, sep_x, cy + 4.0, 10.5, sep_color, false);

            let date_x = sep_x + sep_w;
            text_renderer.draw_text(
                buf,
                &display_str,
                date_x,
                cy + 4.0,
                10.5,
                secondary_text_color,
                false,
            );
        }
    }

    /// Mode 2: Closed - Battery ring (left) + Centered Date & Time + Live Sound Wave (right)
    /// If download is active: Download ring (left) + Centered File & % + Live Sound Wave (right)
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_closed(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        opacity: f32,
        backdrop: Option<&BackdropBlur>,
    ) {
        let cy = y + h * 0.5;

        // Register full-island fallback BEFORE mic/weather targets because `handle_click` scans `.rev()`.
        self.click_targets
            .push((Rect { x, y, w, h }, ClickAction::NextPage));

        // Dynamically compute perceived wallpaper/desktop luminance behind the island
        let lum = backdrop
            .map(|bd| bd.get_region_luminance(x, y, w, h))
            .unwrap_or(0.0);
        let is_bright = lum > 135.0;

        let primary_text_color = if is_bright {
            Color::rgba(24, 28, 36, 0.96 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let sep_color = if is_bright {
            Color::rgba(100, 116, 139, 0.85 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.70 * opacity)
        };
        let icon_color = if is_bright {
            Color::rgba(24, 28, 36, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        // Right: Privacy dots & Live Monochrome Sound Wave
        let mut right_edge = x + w - 38.0;

        if state.privacy.camera_active || state.privacy.mic_active {
            let mut p_x = x + w - 10.0;
            if state.privacy.camera_active {
                draw_circle(buf, p_x, cy, 3.0, Color::rgba(34, 197, 94, 0.98 * opacity));
                p_x -= 8.0;
            }
            if state.privacy.mic_active {
                let mic_color = if state.privacy.mic_muted {
                    Color::rgba(239, 68, 68, 0.98 * opacity)
                } else {
                    Color::rgba(249, 115, 22, 0.98 * opacity)
                };
                draw_circle(buf, p_x, cy, 3.0, mic_color);
                let mic_rect = Rect {
                    x: p_x - 6.0,
                    y: cy - 6.0,
                    w: 12.0,
                    h: 12.0,
                };
                self.click_targets
                    .push((mic_rect, ClickAction::ToggleMicMute));
                p_x -= 8.0;
            }
            right_edge = p_x - 24.0;
        }

        let wave_x = right_edge;
        let wave_y = cy - 6.0;
        self.draw_and_record_sound_wave(
            buf,
            wave_x,
            wave_y,
            22.0,
            12.0,
            state.media_info.is_playing,
            state.anim_time,
            opacity,
            is_bright,
        );

        // Left: Green Battery Ring
        let bat_cx = x + 18.0;
        draw_battery_circle_ring_adaptive(
            buf,
            bat_cx,
            cy,
            6.0,
            state.battery_percent,
            state.is_charging,
            state.is_energy_saver,
            opacity,
            is_bright,
        );

        let show_live_lyric = state.media_info.is_playing
            && state.show_resting_lyrics
            && !state.resting_lyric_text.is_empty();

        if show_live_lyric {
            let left_bound = bat_cx + 12.0;
            let right_bound = wave_x - 8.0;
            let avail_w = (right_bound - left_bound).max(40.0);
            let fade = state.resting_lyric_fade.current.clamp(0.0, 1.0);
            let y_shift = (1.0 - fade) * 2.5;
            let lyric_col = Color::rgba(
                primary_text_color.r,
                primary_text_color.g,
                primary_text_color.b,
                primary_text_color.a * fade,
            );
            let (tw, _) = text_renderer.measure_text(&state.resting_lyric_text, 11.2, true);
            if tw <= avail_w {
                let draw_x = left_bound + (avail_w - tw) * 0.5;
                text_renderer.draw_text(
                    buf,
                    &state.resting_lyric_text,
                    draw_x,
                    cy + 4.0 + y_shift,
                    11.2,
                    lyric_col,
                    true,
                );
            } else {
                text_renderer.draw_text_truncated(
                    buf,
                    &state.resting_lyric_text,
                    left_bound,
                    cy + 4.0 + y_shift,
                    11.2,
                    avail_w,
                    lyric_col,
                    true,
                );
            }

            self.click_targets
                .push((Rect { x, y, w, h }, ClickAction::NextPage));
            return;
        }

        // Center: Weather Micro-Badge • Day, Date, Year & Time centered between battery & sound wave
        let (date_str, time_str) = get_formatted_date_parts();
        let full_date_time = format!("{} {}", date_str, time_str);
        let temp_str = state.weather.format_temp_compact();
        let (temp_w, _) = text_renderer.measure_text(&temp_str, 10.5, true);
        let icon_sz = 12.0;
        let sep_str = " • ";
        let (sep_w, _) = text_renderer.measure_text(sep_str, 10.5, false);
        let (date_w, _) = text_renderer.measure_text(&full_date_time, 10.5, false);

        let total_center_w = icon_sz + 4.0 + temp_w + sep_w + date_w;
        let left_bound = bat_cx + 12.0;
        let right_bound = wave_x - 8.0;
        let start_center_x = left_bound + (right_bound - left_bound - total_center_w) * 0.5;

        // Weather Icon & Temperature
        let weather_icon_x = start_center_x + icon_sz * 0.5;
        draw_weather_icon(
            buf,
            weather_icon_x,
            cy,
            icon_sz,
            state.weather.condition(),
            state.weather.is_day,
            icon_color,
        );

        let temp_x = start_center_x + icon_sz + 4.0;
        text_renderer.draw_text(
            buf,
            &temp_str,
            temp_x,
            cy + 4.0,
            10.5,
            primary_text_color,
            true,
        );

        // Click target for Weather badge
        let weather_rect = Rect {
            x: start_center_x - 4.0,
            y,
            w: icon_sz + 4.0 + temp_w + 8.0,
            h,
        };
        self.click_targets
            .push((weather_rect, ClickAction::SelectPage(ExpandedPage::Weather)));

        let sep_x = temp_x + temp_w;
        text_renderer.draw_text(buf, sep_str, sep_x, cy + 4.0, 10.5, sep_color, false);

        let date_x = sep_x + sep_w;
        text_renderer.draw_text(
            buf,
            &full_date_time,
            date_x,
            cy + 4.0,
            10.5,
            primary_text_color,
            false,
        );
    }
}
