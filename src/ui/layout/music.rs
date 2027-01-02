//! Expanded Music card layout and playback scrubbing.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_music(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let _ = h;
        let palette = SemanticPalette::new(is_light, opacity);

        // Top Header: Battery Ring + Date & Time + Soundwave
        self.render_header_bar(buf, text_renderer, x, y, w, state, opacity, is_light);

        // Sun ☀️ / Moon 🌙 Theme Toggle in top-left vacant area (y: 9.0..27.0, aligned with cy=18.0)
        let theme_rect = Rect {
            x: x + 16.0,
            y: y + 9.0,
            w: 38.0,
            h: 18.0,
        };
        let theme_hover = cursor_pos
            .map(|(px, py)| theme_rect.contains(px, py))
            .unwrap_or(false);
        draw_theme_toggle_animated(
            buf,
            theme_rect.x,
            theme_rect.y,
            theme_rect.w,
            theme_rect.h,
            state.theme_spring.current,
            theme_hover,
            opacity,
        );
        self.click_targets
            .push((theme_rect, ClickAction::ToggleGlassTheme));

        // Top Interactive Navbar Dock (positioned directly under Date & Time)
        let center_x = x + w * 0.5;
        let indicator_y = y + 38.0;
        self.render_top_navigation_dock(
            buf,
            text_renderer,
            center_x,
            indicator_y,
            state,
            opacity,
            cursor_pos,
            is_light,
        );

        // Middle Row: Album Artwork Tile
        let art_size = 42.0;
        let art_x = x + 16.0;
        let art_y = y + 60.0;
        render_album_art_tile(
            buf,
            art_x,
            art_y,
            art_size,
            state.media_info.artwork_pixels.as_deref(),
            state.media_info.artwork_w,
            state.media_info.artwork_h,
            opacity,
        );

        // Track Title & Artist
        let text_x = art_x + art_size + 14.0;
        let text_max_w = w - text_x + x - 48.0;

        let has_track = state.media_info.has_media && !state.media_info.title.is_empty();
        let (title_buf, artist_buf) = if has_track {
            format_media_display(&state.media_info.title, &state.media_info.artist)
        } else {
            ("No Track Playing".to_string(), "Music Player".to_string())
        };
        let title = &title_buf;
        let artist = &artist_buf;

        let title_color = palette.primary_fg;
        let artist_color = palette.secondary_fg;
        let time_text_color = palette.muted_fg;
        let icon_primary_color = palette.icon_col;

        text_renderer.draw_text_truncated(
            buf,
            title,
            text_x,
            art_y + 14.0,
            13.5,
            text_max_w,
            title_color,
            true,
        );
        text_renderer.draw_text_truncated(
            buf,
            artist,
            text_x,
            art_y + 30.0,
            11.5,
            text_max_w,
            artist_color,
            false,
        );

        // Right Nav Arrow Button (>) to cycle to Shelf
        let next_page_btn_x = x + w - 26.0;
        let next_page_btn_y = art_y + 18.0;
        let next_page_rect = Rect {
            x: next_page_btn_x - 12.0,
            y: next_page_btn_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let next_page_hover = cursor_pos
            .map(|(px, py)| next_page_rect.contains(px, py))
            .unwrap_or(false);
        draw_nav_arrow_button_ex(
            buf,
            next_page_btn_x,
            next_page_btn_y,
            11.0,
            true,
            next_page_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((next_page_rect, ClickAction::NextPage));

        // Interactive Progress Bar Row
        let bar_y = y + 114.0;
        let progress_x = x + 56.0;
        let progress_w = w - 112.0;

        let bar_rect = Rect {
            x: progress_x - 6.0,
            y: bar_y - 8.0,
            w: progress_w + 12.0,
            h: 16.0,
        };
        self.progress_bar_rect = Some(bar_rect);
        let is_bar_hovered = cursor_pos
            .map(|(mx, my)| bar_rect.contains(mx, my))
            .unwrap_or(false);
        let is_bar_active = is_bar_hovered || state.is_dragging_slider;

        let effective_secs = if state.is_dragging_slider {
            state
                .drag_seek_secs
                .unwrap_or(state.media_info.position_secs)
        } else {
            state.media_info.position_secs
        };

        let cur_time_str = format_seconds(effective_secs);
        let rem_time_str = if state.media_info.duration_secs > effective_secs {
            format!(
                "-{}",
                format_seconds(state.media_info.duration_secs - effective_secs)
            )
        } else {
            "-00:00".to_string()
        };

        text_renderer.draw_text(
            buf,
            &cur_time_str,
            x + 16.0,
            bar_y + 4.0,
            10.0,
            time_text_color,
            false,
        );

        let progress_val = if state.media_info.duration_secs > 0 {
            (effective_secs as f32 / state.media_info.duration_secs as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        // When hovered or dragged: thicker and brighter with visible circular thumb knob!
        let bar_h = if is_bar_active { 6.0 } else { 3.5 };
        let bar_bg = if is_light {
            if is_bar_active {
                Color::rgba(0, 0, 0, 0.22 * opacity)
            } else {
                Color::rgba(0, 0, 0, 0.12 * opacity)
            }
        } else {
            if is_bar_active {
                Color::rgba(255, 255, 255, 0.28 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.16 * opacity)
            }
        };
        let bar_fill = if is_light {
            if is_bar_active {
                Color::rgba(15, 23, 42, 0.98 * opacity)
            } else {
                Color::rgba(15, 23, 42, 0.88 * opacity)
            }
        } else {
            if is_bar_active {
                Color::rgba(255, 255, 255, 1.0 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.95 * opacity)
            }
        };

        // Render progress bar
        draw_progress_bar(
            buf,
            progress_x,
            bar_y - (bar_h * 0.5),
            progress_w,
            bar_h,
            progress_val,
            bar_bg,
            bar_fill,
        );

        // Prominent circular thumb knob for pulling/dragging the slider
        if (is_bar_active || is_bar_hovered) && state.media_info.duration_secs > 0 {
            let thumb_x = progress_x + progress_val * progress_w;
            let thumb_y = bar_y;
            let (halo_color, knob_color) = if is_light {
                (
                    Color::rgba(15, 23, 42, 0.25 * opacity),
                    Color::rgba(15, 23, 42, 0.98 * opacity),
                )
            } else {
                (
                    Color::rgba(255, 255, 255, 0.38 * opacity),
                    Color::rgba(255, 255, 255, 1.0 * opacity),
                )
            };
            draw_circle(buf, thumb_x, thumb_y, 7.5, halo_color);
            draw_circle(buf, thumb_x, thumb_y, 5.5, knob_color);
        }

        // Progress bar click & seek target
        if let Some((mx, _)) = cursor_pos {
            if bar_rect.contains(mx, bar_y) && state.media_info.duration_secs > 0 {
                let frac = ((mx - progress_x) / progress_w).clamp(0.0, 1.0);
                let seek_secs = (frac * state.media_info.duration_secs as f32) as u32;
                self.click_targets
                    .push((bar_rect, ClickAction::SeekMedia(seek_secs)));
            }
        }

        text_renderer.draw_text(
            buf,
            &rem_time_str,
            x + w - 48.0,
            bar_y + 4.0,
            10.0,
            time_text_color,
            false,
        );

        // Bottom Controls Row: Positioned at ctrl_y = 140px
        let ctrl_y = y + 140.0;

        // Lyrics Button (speech bubble 💬) on left
        let lyrics_rect = Rect {
            x: x + 16.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let lyrics_hover = cursor_pos
            .map(|(px, py)| lyrics_rect.contains(px, py))
            .unwrap_or(false);
        draw_lyrics_button_ex(
            buf,
            x + 28.0,
            ctrl_y,
            18.0,
            false,
            lyrics_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((lyrics_rect, ClickAction::ToggleLyrics));

        // Per-App Media Volume Control (Mute Toggle + Slider) right next to Lyrics button
        let (mute_rect, slider_hit_rect, vtrack_x, vtrack_w) = Self::media_volume_rects(x, y, w);
        let vol_available = state.media_app_vol_available;
        let vol_opacity = if vol_available {
            opacity
        } else {
            opacity * 0.35
        };
        let effective_vol = if state.is_dragging_media_volume {
            state.drag_media_volume.unwrap_or(state.media_app_volume)
        } else {
            state.media_app_volume
        };
        let effective_muted = if state.is_dragging_media_volume {
            false
        } else {
            state.media_app_muted
        };
        let hover_circle = if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.16 * opacity)
        };
        let mute_hover = vol_available
            && cursor_pos
                .map(|(px, py)| mute_rect.contains(px, py))
                .unwrap_or(false);
        if mute_hover {
            draw_circle(
                buf,
                mute_rect.x + mute_rect.w * 0.5,
                ctrl_y,
                10.0,
                hover_circle,
            );
        }
        let vol_icon_color = Color::rgba(
            icon_primary_color.r,
            icon_primary_color.g,
            icon_primary_color.b,
            icon_primary_color.a * if vol_available { 1.0 } else { 0.35 },
        );
        draw_volume_speaker_icon(
            buf,
            mute_rect.x + 2.5,
            ctrl_y - 7.5,
            15.0,
            if vol_available { effective_vol } else { 50.0 },
            vol_available && effective_muted,
            vol_icon_color,
        );
        if vol_available {
            self.click_targets
                .push((mute_rect, ClickAction::ToggleMediaMute));
            self.media_volume_bar_rect = Some(slider_hit_rect);
        }

        let is_vol_hovered = vol_available
            && cursor_pos
                .map(|(mx, my)| slider_hit_rect.contains(mx, my))
                .unwrap_or(false);
        let is_vol_active = vol_available && (is_vol_hovered || state.is_dragging_media_volume);
        let vbar_h = if is_vol_active { 5.5 } else { 3.5 };
        let vbar_bg = if is_light {
            if is_vol_active {
                Color::rgba(0, 0, 0, 0.22 * vol_opacity)
            } else {
                Color::rgba(0, 0, 0, 0.12 * vol_opacity)
            }
        } else {
            if is_vol_active {
                Color::rgba(255, 255, 255, 0.28 * vol_opacity)
            } else {
                Color::rgba(255, 255, 255, 0.16 * vol_opacity)
            }
        };
        let vbar_fill = if is_light {
            if is_vol_active {
                Color::rgba(15, 23, 42, 0.98 * vol_opacity)
            } else {
                Color::rgba(15, 23, 42, 0.88 * vol_opacity)
            }
        } else {
            if is_vol_active {
                Color::rgba(255, 255, 255, 1.0 * vol_opacity)
            } else {
                Color::rgba(255, 255, 255, 0.95 * vol_opacity)
            }
        };
        let v_fill = if !vol_available || effective_muted {
            0.0
        } else {
            (effective_vol / 100.0).clamp(0.0, 1.0)
        };
        draw_progress_bar(
            buf,
            vtrack_x,
            ctrl_y - (vbar_h * 0.5),
            vtrack_w,
            vbar_h,
            v_fill,
            vbar_bg,
            vbar_fill,
        );
        if is_vol_active {
            let vthumb_x = vtrack_x + v_fill * vtrack_w;
            let (halo_color, knob_color) = if is_light {
                (
                    Color::rgba(15, 23, 42, 0.25 * opacity),
                    Color::rgba(15, 23, 42, 0.98 * opacity),
                )
            } else {
                (
                    Color::rgba(255, 255, 255, 0.38 * opacity),
                    Color::rgba(255, 255, 255, 1.0 * opacity),
                )
            };
            draw_circle(buf, vthumb_x, ctrl_y, 6.0, halo_color);
            draw_circle(buf, vthumb_x, ctrl_y, 4.2, knob_color);
        }

        // Center Media Controls: Previous, Play/Pause, Next
        let center_x = x + w * 0.5;

        // Prev Button
        let prev_rect = Rect {
            x: center_x - 48.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let prev_hover = cursor_pos
            .map(|(px, py)| prev_rect.contains(px, py))
            .unwrap_or(false);
        if prev_hover {
            draw_circle(buf, center_x - 36.0, ctrl_y, 12.0, hover_circle);
        }
        draw_prev_icon(buf, center_x - 43.0, ctrl_y - 6.0, 13.0, icon_primary_color);
        self.click_targets.push((prev_rect, ClickAction::SkipPrev));

        // Play/Pause Button
        let play_rect = Rect {
            x: center_x - 14.0,
            y: ctrl_y - 14.0,
            w: 28.0,
            h: 28.0,
        };
        let play_hover = cursor_pos
            .map(|(px, py)| play_rect.contains(px, py))
            .unwrap_or(false);
        let play_bg = if is_light {
            if play_hover {
                Color::rgba(0, 0, 0, 0.18 * opacity)
            } else {
                Color::rgba(0, 0, 0, 0.10 * opacity)
            }
        } else {
            if play_hover {
                Color::rgba(255, 255, 255, 0.28 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.16 * opacity)
            }
        };
        draw_circle(buf, center_x, ctrl_y, 14.0, play_bg);
        if state.media_info.is_playing {
            draw_pause_icon(buf, center_x - 5.0, ctrl_y - 6.0, 12.0, icon_primary_color);
        } else {
            draw_play_icon(buf, center_x - 4.5, ctrl_y - 6.0, 12.0, icon_primary_color);
        }
        self.click_targets
            .push((play_rect, ClickAction::TogglePlayPause));

        // Next Button
        let next_rect = Rect {
            x: center_x + 24.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let next_hover = cursor_pos
            .map(|(px, py)| next_rect.contains(px, py))
            .unwrap_or(false);
        if next_hover {
            draw_circle(buf, center_x + 36.0, ctrl_y, 12.0, hover_circle);
        }
        draw_next_icon(buf, center_x + 29.0, ctrl_y - 6.0, 13.0, icon_primary_color);
        self.click_targets.push((next_rect, ClickAction::SkipNext));

        // Seek Backward 5s Button (↺ 5) on right side (opposite to video button)
        let seek_back_rect = Rect {
            x: x + w - 68.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let seek_back_hover = cursor_pos
            .map(|(px, py)| seek_back_rect.contains(px, py))
            .unwrap_or(false);
        draw_seek_backward_button_ex(
            buf,
            text_renderer,
            x + w - 56.0,
            ctrl_y,
            18.0,
            seek_back_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((seek_back_rect, ClickAction::SeekRelative(-5)));

        // Seek Forward 5s Button (↻ 5) on rightmost edge (opposite to lyrics button)
        let seek_fwd_rect = Rect {
            x: x + w - 40.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let seek_fwd_hover = cursor_pos
            .map(|(px, py)| seek_fwd_rect.contains(px, py))
            .unwrap_or(false);
        draw_seek_forward_button_ex(
            buf,
            text_renderer,
            x + w - 28.0,
            ctrl_y,
            18.0,
            seek_fwd_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((seek_fwd_rect, ClickAction::SeekRelative(5)));
    }
}
