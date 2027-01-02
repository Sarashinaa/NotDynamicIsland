//! Synced Lyrics card layout and line wrapping.
use super::*;

impl LayoutManager {
    /// Intelligently wraps a single lyric line into up to two sub-lines if it exceeds max_width.
    /// Prefers splitting at natural punctuation (, ; - ... : CJK) near the middle if both parts fit,
    /// otherwise performs greedy word wrap on whitespace boundaries, with full UTF-8/CJK safety.
    pub(super) fn wrap_lyric_line<'a>(
        text_renderer: &TextRenderer,
        text: &'a str,
        font_size: f32,
        max_w: f32,
        is_bold: bool,
    ) -> (&'a str, Option<&'a str>) {
        let (full_w, _) = text_renderer.measure_text(text, font_size, is_bold);
        if full_w <= max_w {
            return (text, None);
        }

        // 1. Try punctuation-aware split (commas, semicolons, dashes, CJK punctuation)
        let punc_patterns = [", ", "; ", " - ", "\u{2014}", "... ", ": ", "、", "。"];
        for punc in punc_patterns {
            let mut search_from = 0;
            while let Some(rel_pos) = text[search_from..].find(punc) {
                let pos = search_from + rel_pos;
                let split_at = pos + punc.len();
                let ratio = split_at as f32 / text.len().max(1) as f32;
                if (0.25..=0.75).contains(&ratio) && text.is_char_boundary(split_at) {
                    let l1 = text[..split_at].trim();
                    let l2 = text[split_at..].trim();
                    let (w1, _) = text_renderer.measure_text(l1, font_size, is_bold);
                    let (w2, _) = text_renderer.measure_text(l2, font_size, is_bold);
                    if w1 <= max_w && w2 <= max_w {
                        return (l1, Some(l2));
                    }
                }
                search_from = pos + punc.len();
                if search_from >= text.len() {
                    break;
                }
            }
        }

        // 2. Greedy word-by-word wrapping on whitespace boundaries (guaranteed UTF-8 char boundaries)
        let mut best_split = 0;
        for (idx, ch) in text.char_indices() {
            if ch.is_whitespace() {
                let cand = text[..idx].trim();
                if !cand.is_empty() {
                    let (cw, _) = text_renderer.measure_text(cand, font_size, is_bold);
                    if cw <= max_w {
                        best_split = idx;
                    } else {
                        break;
                    }
                }
            }
        }

        if best_split > 0 && best_split < text.len() {
            let l1 = text[..best_split].trim();
            let l2 = text[best_split..].trim();
            if !l2.is_empty() {
                return (l1, Some(l2));
            }
        }

        // 3. Fallback for text with spaces: split at the nearest whitespace before midpoint
        let half_byte = text.len() / 2;
        let mut safe_half = half_byte;
        while safe_half > 0 && !text.is_char_boundary(safe_half) {
            safe_half -= 1;
        }
        if safe_half > 0 {
            if let Some(space_idx) = text[..safe_half].rfind(' ') {
                let l1 = text[..space_idx].trim();
                let l2 = text[space_idx..].trim();
                if !l2.is_empty() {
                    return (l1, Some(l2));
                }
            }
        }

        // 4. Fallback for text without spaces (CJK / Japanese / Chinese lyrics or continuous words):
        // Find largest char boundary where prefix fits within max_w
        let mut best_cjk_split = 0;
        for (idx, _) in text.char_indices() {
            if idx == 0 {
                continue;
            }
            let cand = &text[..idx];
            let (cw, _) = text_renderer.measure_text(cand, font_size, is_bold);
            if cw <= max_w {
                best_cjk_split = idx;
            } else {
                break;
            }
        }

        if best_cjk_split > 0 && best_cjk_split < text.len() {
            let l1 = text[..best_cjk_split].trim();
            let l2 = text[best_cjk_split..].trim();
            if !l2.is_empty() {
                return (l1, Some(l2));
            }
        }

        (text, None)
    }

    /// Mode 4: Lyrics - Compact player on left, live synced lyrics on right with clean fallback
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_lyrics(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        state: &IslandState,
        lyrics: &SyncedLyrics,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let _ = h;
        let left_w = 260.0;
        let art_size = 42.0;
        let art_x = x + 16.0;
        let art_y = y + 18.0;

        // Left: Album Art Tile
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

        // Title & Artist with robust fallback (no hardcoded songs!)
        let text_x = art_x + art_size + 12.0;
        let text_max_w = left_w - (text_x - x) - 8.0;

        let has_track = state.media_info.has_media && !state.media_info.title.is_empty();
        let (title_buf, artist_buf) = if has_track {
            format_media_display(&state.media_info.title, &state.media_info.artist)
        } else {
            ("No Track Playing".to_string(), "Music Player".to_string())
        };
        let title = &title_buf;
        let artist = &artist_buf;

        let palette = SemanticPalette::new(is_light, opacity);
        let (title_col, artist_col, time_col) =
            (palette.primary_fg, palette.secondary_fg, palette.muted_fg);

        text_renderer.draw_text_truncated(
            buf,
            title,
            text_x,
            art_y + 16.0,
            13.0,
            text_max_w,
            title_col,
            true,
        );
        text_renderer.draw_text_truncated(
            buf,
            artist,
            text_x,
            art_y + 30.0,
            11.0,
            text_max_w,
            artist_col,
            false,
        );

        // Progress bar with hover thickness and interactive dragging knob
        let bar_y = y + 78.0;
        let p_x = x + 50.0;
        let p_w = 110.0;

        let bar_rect = Rect {
            x: p_x - 4.0,
            y: bar_y - 8.0,
            w: p_w + 8.0,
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
            x + 14.0,
            bar_y + 4.0,
            9.5,
            time_col,
            false,
        );

        let p_val = if state.media_info.duration_secs > 0 {
            (effective_secs as f32 / state.media_info.duration_secs as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let bar_h = if is_bar_active { 5.5 } else { 3.5 };
        let (bar_bg, bar_fill) = if is_light {
            let bg = if is_bar_active {
                Color::rgba(0, 0, 0, 0.22 * opacity)
            } else {
                Color::rgba(0, 0, 0, 0.12 * opacity)
            };
            let fill = if is_bar_active {
                Color::rgba(15, 23, 42, 0.98 * opacity)
            } else {
                Color::rgba(15, 23, 42, 0.88 * opacity)
            };
            (bg, fill)
        } else {
            let bg = if is_bar_active {
                Color::rgba(255, 255, 255, 0.28 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.16 * opacity)
            };
            let fill = if is_bar_active {
                Color::rgba(255, 255, 255, 1.0 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.95 * opacity)
            };
            (bg, fill)
        };

        draw_progress_bar(
            buf,
            p_x,
            bar_y - (bar_h * 0.5),
            p_w,
            bar_h,
            p_val,
            bar_bg,
            bar_fill,
        );

        if (is_bar_active || is_bar_hovered) && state.media_info.duration_secs > 0 {
            let thumb_x = p_x + p_val * p_w;
            let thumb_y = bar_y;
            let (halo_col, knob_col) = if is_light {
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
            draw_circle(buf, thumb_x, thumb_y, 6.5, halo_col);
            draw_circle(buf, thumb_x, thumb_y, 4.5, knob_col);
        }

        if let Some((mx, _)) = cursor_pos {
            if bar_rect.contains(mx, bar_y) && state.media_info.duration_secs > 0 {
                let frac = ((mx - p_x) / p_w).clamp(0.0, 1.0);
                let seek_secs = (frac * state.media_info.duration_secs as f32) as u32;
                self.click_targets
                    .push((bar_rect, ClickAction::SeekMedia(seek_secs)));
            }
        }

        text_renderer.draw_text(
            buf,
            &rem_time_str,
            p_x + p_w + 6.0,
            bar_y + 4.0,
            9.5,
            time_col,
            false,
        );

        // Controls Row
        let ctrl_y = y + 112.0;

        // Lyrics Button
        let lyr_rect = Rect {
            x: x + 12.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let lyr_hover = cursor_pos
            .map(|(px, py)| lyr_rect.contains(px, py))
            .unwrap_or(false);
        draw_lyrics_button_ex(
            buf,
            x + 24.0,
            ctrl_y,
            18.0,
            true,
            lyr_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((lyr_rect, ClickAction::ToggleLyrics));

        // Romaji Toggle Button (appears when Japanese or Korean lyrics are present)
        if lyrics.has_romaji() {
            let ro_cx = x + 50.0;
            let ro_rect = Rect {
                x: ro_cx - 12.0,
                y: ctrl_y - 12.0,
                w: 24.0,
                h: 24.0,
            };
            let ro_hover = cursor_pos
                .map(|(px, py)| ro_rect.contains(px, py))
                .unwrap_or(false);
            draw_romaji_button_ex(
                buf,
                text_renderer,
                ro_cx,
                ctrl_y,
                18.0,
                state.show_romaji,
                ro_hover,
                opacity,
                is_light,
            );
            self.click_targets
                .push((ro_rect, ClickAction::ToggleRomaji));
        }

        // Playback Controls Cluster centered around pb_center = x + 150.0
        let pb_center = x + 150.0;
        let ctrl_icon_col = palette.icon_col;
        let play_icon_col = palette.icon_col;
        let hover_bg = if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.14 * opacity)
        };

        // Seek Backward (-5s)
        let seek_back_rect = Rect {
            x: pb_center - 68.0,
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
            pb_center - 56.0,
            ctrl_y,
            18.0,
            seek_back_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((seek_back_rect, ClickAction::SeekRelative(-5)));

        // Prev Track
        let prev_rect = Rect {
            x: pb_center - 40.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let prev_hover = cursor_pos
            .map(|(px, py)| prev_rect.contains(px, py))
            .unwrap_or(false);
        if prev_hover {
            draw_circle(buf, pb_center - 28.0, ctrl_y, 11.0, hover_bg);
        }
        draw_prev_icon(buf, pb_center - 34.0, ctrl_y - 5.0, 11.0, ctrl_icon_col);
        self.click_targets.push((prev_rect, ClickAction::SkipPrev));

        // Play/Pause
        let play_rect = Rect {
            x: pb_center - 13.0,
            y: ctrl_y - 13.0,
            w: 26.0,
            h: 26.0,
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
        draw_circle(buf, pb_center, ctrl_y, 13.0, play_bg);
        if state.media_info.is_playing {
            draw_pause_icon(buf, pb_center - 5.0, ctrl_y - 5.0, 11.0, play_icon_col);
        } else {
            draw_play_icon(buf, pb_center - 4.5, ctrl_y - 5.0, 11.0, play_icon_col);
        }
        self.click_targets
            .push((play_rect, ClickAction::TogglePlayPause));

        // Next Track
        let next_rect = Rect {
            x: pb_center + 16.0,
            y: ctrl_y - 12.0,
            w: 24.0,
            h: 24.0,
        };
        let next_hover = cursor_pos
            .map(|(px, py)| next_rect.contains(px, py))
            .unwrap_or(false);
        if next_hover {
            draw_circle(buf, pb_center + 28.0, ctrl_y, 11.0, hover_bg);
        }
        draw_next_icon(buf, pb_center + 23.0, ctrl_y - 5.0, 11.0, ctrl_icon_col);
        self.click_targets.push((next_rect, ClickAction::SkipNext));

        // Seek Forward (+5s)
        let seek_fwd_rect = Rect {
            x: pb_center + 44.0,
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
            pb_center + 56.0,
            ctrl_y,
            18.0,
            seek_fwd_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((seek_fwd_rect, ClickAction::SeekRelative(5)));

        // Right Column: Synced Lyrics Display (clean borderless transition, zero divider line)
        let lyrics_x = x + left_w + 20.0;
        let lyrics_max_w = w - left_w - 36.0;

        let (no_lyr_head, no_lyr_sub) = (palette.primary_fg, palette.secondary_fg);

        if !has_track || lyrics.lines.is_empty() {
            // Clean fallback state when no track is playing or lyrics not found
            text_renderer.draw_text_truncated(
                buf,
                "No lyrics available",
                lyrics_x,
                y + 70.0,
                14.0,
                lyrics_max_w,
                no_lyr_head,
                true,
            );
            text_renderer.draw_text_truncated(
                buf,
                "Play music on Spotify or your browser to view lyrics",
                lyrics_x,
                y + 94.0,
                11.0,
                lyrics_max_w,
                no_lyr_sub,
                false,
            );
            return;
        }

        let playback_time = state.get_current_playback_time();
        let active_idx = lyrics.get_active_index(playback_time);
        let active_lines = if state.show_romaji && lyrics.has_romaji() {
            &lyrics.romaji_lines
        } else {
            &lyrics.lines
        };

        let mut cache = self.lyrics_layout_cache.take();
        {
            let layouts = Self::ensure_cached_lyric_layouts(
                &mut cache,
                text_renderer,
                lyrics,
                self.active_lyrics_version,
                lyrics_max_w,
                state.show_romaji,
            );
            let scroll_y = state.lyrics_scroll_y;
            let line_step = 18.0f32;
            let center_lyric_y = y + 74.0;

            for (i, item) in layouts.iter().enumerate() {
                let line_y = center_lyric_y + (item.y_offset - scroll_y);

                // Safe vertical bounds: culls lines crossing top or bottom border
                if line_y < y + 10.0 || line_y > y + 122.0 {
                    continue;
                }

                let dist = if item.is_wrapped {
                    (line_y + 9.0 - center_lyric_y).abs()
                } else {
                    (line_y - center_lyric_y).abs()
                };
                let is_active = i == active_idx;

                // Opacity fades smoothly to zero near top and bottom borders (Apple Music style)
                let fade = if dist > 44.0 {
                    0.0
                } else {
                    (1.0 - (dist / 44.0).powi(2)).clamp(0.0, 1.0)
                };

                if fade <= 0.01 && !is_active {
                    continue;
                }

                let (font_size, color) = if is_active {
                    (13.5, palette.primary_fg)
                } else {
                    let inactive_col = if is_light {
                        Color::rgba(71, 85, 105, (0.75 * fade) * opacity)
                    } else {
                        Color::rgba(148, 163, 184, (0.75 * fade) * opacity)
                    };
                    (11.0, inactive_col)
                };

                let Some((_, raw_text)) = active_lines.get(i) else {
                    continue;
                };
                let l1 = &raw_text[item.line1.0..item.line1.1];

                match item.line2 {
                    None => {
                        let line_rect = Rect {
                            x: lyrics_x - 8.0,
                            y: line_y - 12.0,
                            w: lyrics_max_w + 16.0,
                            h: 24.0,
                        };
                        self.click_targets
                            .push((line_rect, ClickAction::SeekMedia(item.timestamp as u32)));

                        text_renderer.draw_text_truncated(
                            buf,
                            l1,
                            lyrics_x,
                            line_y + 4.0,
                            font_size,
                            lyrics_max_w,
                            color,
                            is_active,
                        );
                    }
                    Some((l2s, l2e)) => {
                        let l2 = &raw_text[l2s..l2e];
                        let line_rect = Rect {
                            x: lyrics_x - 8.0,
                            y: line_y - 12.0,
                            w: lyrics_max_w + 16.0,
                            h: 38.0,
                        };
                        self.click_targets
                            .push((line_rect, ClickAction::SeekMedia(item.timestamp as u32)));

                        text_renderer.draw_text_truncated(
                            buf,
                            l1,
                            lyrics_x,
                            line_y + 4.0,
                            font_size,
                            lyrics_max_w,
                            color,
                            is_active,
                        );
                        if line_y + 4.0 + line_step <= y + 124.0 {
                            text_renderer.draw_text_truncated(
                                buf,
                                l2,
                                lyrics_x,
                                line_y + 4.0 + line_step,
                                font_size,
                                lyrics_max_w,
                                color,
                                is_active,
                            );
                        }
                    }
                }
            }
        }
        self.lyrics_layout_cache = cache;
    }
}
