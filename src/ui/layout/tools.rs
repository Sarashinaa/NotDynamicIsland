//! Quick Tools card layout and shared input/wrap geometry helpers.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_tools(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        _h: f32,
        state: &IslandState,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let center_x = x + w * 0.5;
        let palette = SemanticPalette::new(is_light, opacity);

        // Top Header Row - Consistent with Music, Shelf, Todo, and Focus Timer
        let cy = y + 18.0;
        text_renderer.draw_text(
            buf,
            "Tools",
            x + 16.0,
            cy + 5.0,
            13.0,
            palette.primary_fg,
            true,
        );

        // Center Time & Battery
        draw_battery_circle_ring_adaptive(
            buf,
            center_x - 72.0,
            cy,
            6.0,
            state.battery_percent,
            state.is_charging,
            state.is_energy_saver,
            opacity,
            is_light,
        );
        let header_time = get_formatted_header_time();
        text_renderer.draw_text(
            buf,
            &header_time,
            center_x - 58.0,
            cy + 4.0,
            11.5,
            palette.primary_fg,
            true,
        );

        // Right side: Live sound wave if media is playing
        if state.media_info.is_playing {
            self.draw_and_record_sound_wave(
                buf,
                x + w - 38.0,
                cy - 6.0,
                22.0,
                12.0,
                true,
                state.anim_time,
                opacity,
                is_light,
            );
        }

        // Top Interactive Navbar Dock (positioned directly under Date & Time)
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

        // Nav Arrow (<) back to ToDo
        let prev_btn_rect = Rect {
            x: x + 10.0,
            y: y + 76.0,
            w: 22.0,
            h: 24.0,
        };
        let prev_hover = cursor_pos
            .map(|(px, py)| prev_btn_rect.contains(px, py))
            .unwrap_or(false);
        draw_nav_arrow_button_ex(
            buf,
            x + 21.0,
            y + 88.0,
            10.5,
            false,
            prev_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((prev_btn_rect, ClickAction::PrevPage));

        // Nav Arrow (>) forward to Focus Timer
        let next_btn_rect = Rect {
            x: x + w - 32.0,
            y: y + 76.0,
            w: 22.0,
            h: 24.0,
        };
        let next_hover = cursor_pos
            .map(|(px, py)| next_btn_rect.contains(px, py))
            .unwrap_or(false);
        draw_nav_arrow_button_ex(
            buf,
            x + w - 21.0,
            y + 88.0,
            10.5,
            true,
            next_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((next_btn_rect, ClickAction::NextPage));

        // 3 Apple Control Center Utility Cards
        // Layout: 3 cards centered horizontally with exact symmetric margins to both nav arrows
        let card_w = 106.0;
        let card_h = 74.0;
        let gap = 8.0;
        let start_x = x + 43.0;
        let card_y = y + 60.0;

        // Card 1: Eyedropper (Color Picker)
        {
            let c_x = start_x;
            let c_rect = Rect {
                x: c_x,
                y: card_y,
                w: card_w,
                h: card_h,
            };
            let is_hover = cursor_pos
                .map(|(px, py)| c_rect.contains(px, py))
                .unwrap_or(false);

            let bg = if is_hover {
                palette.btn_hover_bg
            } else {
                palette.card_bg
            };
            let stroke = palette.card_stroke;
            draw_rounded_rect(buf, c_x, card_y, card_w, card_h, 12.0, bg);
            draw_rounded_rect_stroke(buf, c_x, card_y, card_w, card_h, 12.0, 1.0, stroke);

            // Icon Badge - Monochromatic Frosted Glass
            let badge_cx = c_x + 22.0;
            let badge_cy = card_y + 22.0;
            let badge_bg = if is_hover {
                palette.btn_active_bg
            } else {
                palette.btn_bg
            };
            draw_circle(buf, badge_cx, badge_cy, 12.0, badge_bg);
            draw_eyedropper_icon(buf, badge_cx, badge_cy, 13.0, palette.icon_col);

            // Labels
            text_renderer.draw_text(
                buf,
                "Eyedropper",
                c_x + 12.0,
                card_y + 51.0,
                11.0,
                palette.primary_fg,
                true,
            );
            text_renderer.draw_text(
                buf,
                "Pick HEX Color",
                c_x + 12.0,
                card_y + 64.0,
                9.0,
                palette.secondary_fg,
                false,
            );

            self.click_targets
                .push((c_rect, ClickAction::StartColorPicker));
        }

        // Card 2: Screen Snip
        {
            let c_x = start_x + card_w + gap;
            let c_rect = Rect {
                x: c_x,
                y: card_y,
                w: card_w,
                h: card_h,
            };
            let is_hover = cursor_pos
                .map(|(px, py)| c_rect.contains(px, py))
                .unwrap_or(false);

            let bg = if is_hover {
                palette.btn_hover_bg
            } else {
                palette.card_bg
            };
            let stroke = palette.card_stroke;
            draw_rounded_rect(buf, c_x, card_y, card_w, card_h, 12.0, bg);
            draw_rounded_rect_stroke(buf, c_x, card_y, card_w, card_h, 12.0, 1.0, stroke);

            // Icon Badge - Monochromatic Frosted Glass
            let badge_cx = c_x + 22.0;
            let badge_cy = card_y + 22.0;
            let badge_bg = if is_hover {
                palette.btn_active_bg
            } else {
                palette.btn_bg
            };
            draw_circle(buf, badge_cx, badge_cy, 12.0, badge_bg);
            draw_snip_icon(buf, badge_cx, badge_cy, 12.5, palette.icon_col);

            // Labels
            text_renderer.draw_text(
                buf,
                "Screen Snip",
                c_x + 12.0,
                card_y + 51.0,
                11.0,
                palette.primary_fg,
                true,
            );
            text_renderer.draw_text(
                buf,
                "Capture Area",
                c_x + 12.0,
                card_y + 64.0,
                9.0,
                palette.secondary_fg,
                false,
            );

            self.click_targets.push((c_rect, ClickAction::TriggerSnip));
        }

        // Card 3: Mic Mute
        {
            let c_x = start_x + (card_w + gap) * 2.0;
            let c_rect = Rect {
                x: c_x,
                y: card_y,
                w: card_w,
                h: card_h,
            };
            let is_hover = cursor_pos
                .map(|(px, py)| c_rect.contains(px, py))
                .unwrap_or(false);

            let bg = if is_hover {
                palette.btn_hover_bg
            } else {
                palette.card_bg
            };
            let stroke = palette.card_stroke;
            draw_rounded_rect(buf, c_x, card_y, card_w, card_h, 12.0, bg);
            draw_rounded_rect_stroke(buf, c_x, card_y, card_w, card_h, 12.0, 1.0, stroke);

            // Icon Badge - Monochromatic Frosted Glass
            let badge_cx = c_x + 22.0;
            let badge_cy = card_y + 22.0;
            let is_muted = state.privacy.mic_muted;
            let badge_bg = if is_hover {
                palette.btn_active_bg
            } else {
                palette.btn_bg
            };
            draw_circle(buf, badge_cx, badge_cy, 12.0, badge_bg);
            draw_microphone_icon(buf, badge_cx, badge_cy, 12.5, is_muted, palette.icon_col);

            // Labels
            text_renderer.draw_text(
                buf,
                "Microphone",
                c_x + 12.0,
                card_y + 51.0,
                11.0,
                palette.primary_fg,
                true,
            );
            let sub_text = if is_muted { "Muted" } else { "Active / Live" };
            text_renderer.draw_text(
                buf,
                sub_text,
                c_x + 12.0,
                card_y + 64.0,
                9.0,
                palette.secondary_fg,
                false,
            );

            self.click_targets
                .push((c_rect, ClickAction::ToggleMicMute));
        }
    }

    /// Helper function to wrap text within max_w and at most max_lines.
    /// Preserves intentional blank lines between paragraphs and breaks oversized unspaced tokens (URLs/paths).
    pub fn wrap_text_lines(
        text: &str,
        max_w: f32,
        tr: &TextRenderer,
        size: f32,
        max_lines: usize,
    ) -> Vec<String> {
        if max_lines == 0 {
            return Vec::new();
        }
        let mut lines: Vec<String> = Vec::new();
        let mut was_truncated = false;

        'outer: for raw_line in text.lines() {
            if raw_line.trim().is_empty() {
                if !lines.is_empty() && lines.last().map(|s| !s.is_empty()).unwrap_or(false) {
                    if lines.len() >= max_lines {
                        was_truncated = true;
                        break;
                    }
                    lines.push(String::new());
                }
                continue;
            }

            let mut cur_line = String::new();
            for word in raw_line.split_whitespace() {
                let candidate = if cur_line.is_empty() {
                    word.to_string()
                } else {
                    format!("{} {}", cur_line, word)
                };
                let (w, _) = tr.measure_text(&candidate, size, false);
                if w <= max_w {
                    cur_line = candidate;
                    continue;
                }

                if !cur_line.is_empty() {
                    lines.push(std::mem::take(&mut cur_line));
                    if lines.len() >= max_lines {
                        was_truncated = true;
                        break 'outer;
                    }
                }

                // If single word/token fits on a fresh line, keep it whole; otherwise split cleanly by char
                let (word_w, _) = tr.measure_text(word, size, false);
                if word_w <= max_w {
                    cur_line = word.to_string();
                } else {
                    let mut part = String::new();
                    for ch in word.chars() {
                        let mut test_part = part.clone();
                        test_part.push(ch);
                        let (pw, _) = tr.measure_text(&test_part, size, false);
                        if pw > max_w && !part.is_empty() {
                            lines.push(std::mem::take(&mut part));
                            if lines.len() >= max_lines {
                                was_truncated = true;
                                break 'outer;
                            }
                            part.push(ch);
                        } else {
                            part = test_part;
                        }
                    }
                    cur_line = part;
                }
            }

            if !cur_line.is_empty() {
                if lines.len() >= max_lines {
                    was_truncated = true;
                    break;
                }
                lines.push(cur_line);
            }
        }

        if was_truncated {
            if let Some(last) = lines.last_mut() {
                if !last.ends_with("...") {
                    last.push_str("...");
                }
            }
        }
        lines
    }

    /// Formats single-line input text so the cursor and recent typing are always visible.
    /// If text exceeds available width, scrolls smoothly instead of truncating into "..."
    #[allow(dead_code)]
    pub fn format_input_viewport(
        text: &str,
        cursor: &str,
        max_w: f32,
        tr: &TextRenderer,
        size: f32,
        scroll_offset: usize,
    ) -> String {
        let full = format!("{}{}", text, cursor);
        let (full_w, _) = tr.measure_text(&full, size, false);
        if full_w <= max_w {
            return full;
        }

        let chars: Vec<char> = text.chars().collect();
        let total = chars.len();
        let end_idx = total.saturating_sub(scroll_offset);
        let has_more_after = end_idx < total;

        let suffix = if has_more_after { "..." } else { cursor };
        let (suffix_w, _) = tr.measure_text(suffix, size, false);
        let (ellipsis_w, _) = tr.measure_text("...", size, false);

        let mut cur_w = suffix_w;
        let mut candidate_chars = Vec::new();
        let mut start_idx = end_idx;

        for i in (0..end_idx).rev() {
            let ch = chars[i];
            let (cw, _) = tr.measure_text(&ch.to_string(), size, false);
            let needed_prefix = if i > 0 { ellipsis_w } else { 0.0 };
            if cur_w + cw + needed_prefix > max_w {
                break;
            }
            cur_w += cw;
            candidate_chars.push(ch);
            start_idx = i;
        }
        candidate_chars.reverse();
        let visible_slice: String = candidate_chars.into_iter().collect();
        let prefix = if start_idx > 0 { "..." } else { "" };
        format!("{}{}{}", prefix, visible_slice, suffix)
    }

    /// Exact visible width for assistant prompt text input given island width
    #[inline]
    pub fn assistant_input_visible_w(cur_w: f32) -> f32 {
        let card_w = cur_w - 80.0;
        let box_w = card_w - 32.0;
        (box_w - 16.0).max(50.0)
    }

    /// Exact text start X position for assistant text input given island X
    #[inline]
    pub fn assistant_input_text_start_x(cur_x: f32) -> f32 {
        let card_x = cur_x + 40.0;
        card_x + 10.0
    }

    /// Dynamically wraps to-do task text across multiple lines (up to max_lines) based on available width
    pub fn wrap_todo_text(
        text: &str,
        max_w: f32,
        tr: &TextRenderer,
        size: f32,
        max_lines: usize,
    ) -> Vec<String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return vec![String::new()];
        }
        let (full_w, _) = tr.measure_text(trimmed, size, false);
        if full_w <= max_w {
            return vec![trimmed.to_string()];
        }

        let mut lines: Vec<String> = Vec::new();
        let mut cur_line = String::new();
        let words: Vec<&str> = trimmed.split_whitespace().collect();
        let mut has_more = false;

        for (w_idx, word) in words.iter().enumerate() {
            let candidate = if cur_line.is_empty() {
                word.to_string()
            } else {
                format!("{} {}", cur_line, word)
            };

            let (cand_w, _) = tr.measure_text(&candidate, size, false);
            if cand_w <= max_w {
                cur_line = candidate;
            } else {
                if !cur_line.is_empty() {
                    lines.push(cur_line);
                    cur_line = String::new();
                    if lines.len() == max_lines {
                        has_more = true;
                        break;
                    }
                }

                // Check if this single word fits on the new line
                let (word_w, _) = tr.measure_text(word, size, false);
                if word_w <= max_w {
                    cur_line = word.to_string();
                } else {
                    // Word itself exceeds max_w, split it character by character
                    for ch in word.chars() {
                        let mut cand_ch = cur_line.clone();
                        cand_ch.push(ch);
                        let (cw, _) = tr.measure_text(&cand_ch, size, false);
                        if cw <= max_w {
                            cur_line = cand_ch;
                        } else {
                            if !cur_line.is_empty() {
                                lines.push(cur_line);
                                cur_line = String::new();
                                if lines.len() == max_lines {
                                    has_more = true;
                                    break;
                                }
                            }
                            cur_line.push(ch);
                        }
                    }
                    if lines.len() == max_lines {
                        if w_idx + 1 < words.len() {
                            has_more = true;
                        }
                        break;
                    }
                }
            }
        }

        if !cur_line.is_empty() && lines.len() < max_lines {
            lines.push(cur_line);
        }

        // If there were remaining words/chars beyond max_lines, append ellipsis "..." to the last line
        if has_more {
            if let Some(last) = lines.last_mut() {
                let (ell_w, _) = tr.measure_text("...", size, false);
                let target_w = (max_w - ell_w).max(0.0);
                while !last.is_empty() {
                    let (w, _) = tr.measure_text(last, size, false);
                    if w <= target_w {
                        break;
                    }
                    last.pop();
                }
                last.push_str("...");
            }
        }

        lines
    }

    /// Exact visible width for To-Do text input
    #[inline]
    pub fn todo_input_visible_w() -> f32 {
        88.0
    }

    /// Exact text start X position for To-Do text input given island X
    #[inline]
    pub fn todo_input_text_start_x(cur_x: f32) -> f32 {
        cur_x + 296.0
    }

    /// Exact visible width for Calendar event text input given island width
    #[inline]
    pub fn calendar_input_visible_w(cur_w: f32) -> f32 {
        (cur_w - 330.0).max(50.0)
    }

    /// Exact text start X position for Calendar event text input given island X
    #[inline]
    pub fn calendar_input_text_start_x(cur_x: f32) -> f32 {
        cur_x + 252.0
    }

    /// Exact visible width for Weather manual city input
    #[inline]
    pub fn weather_input_visible_w() -> f32 {
        154.0
    }

    /// Exact text start X position for Weather manual city input given island X
    #[inline]
    pub fn weather_input_text_start_x(cur_x: f32) -> f32 {
        cur_x + 162.0
    }
}
