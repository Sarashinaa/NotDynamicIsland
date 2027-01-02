//! AI Assistant card layout and chat scroll view.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_assistant(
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
        let center_x = x + w * 0.5;
        let palette = SemanticPalette::new(is_light, opacity);

        // Apple Intelligence Glow halo stroke while thinking
        if state.assistant.is_thinking {
            let glow_phase = state.anim_time * 4.0;
            let glow_alpha = (0.35 + 0.20 * glow_phase.sin()).max(0.1) * opacity;
            draw_rounded_rect_stroke(
                buf,
                x + 1.0,
                y + 1.0,
                w - 2.0,
                h - 2.0,
                23.0,
                2.0,
                Color::rgba(96, 165, 250, glow_alpha),
            );
        }

        // Top Header Row
        let cy = y + 18.0;
        let header_title = if state.assistant.is_groq {
            "Groq AI"
        } else {
            "Gemini AI"
        };
        text_renderer.draw_text(
            buf,
            header_title,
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

        // Glass Theme Toggle (top right, x + w - 52.0, w: 38.0, h: 18.0 for smooth, non-stick kinetic slide)
        let theme_rect = Rect {
            x: x + w - 52.0,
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

        // Navigation Arrow: < back to Focus Timer (Assistant is the final page)
        let arrow_y = y + 120.0;
        let prev_btn_rect = Rect {
            x: x + 9.0,
            y: arrow_y - 12.0,
            w: 22.0,
            h: 24.0,
        };
        let prev_hover = cursor_pos
            .map(|(px, py)| prev_btn_rect.contains(px, py))
            .unwrap_or(false);
        draw_nav_arrow_button_ex(
            buf,
            x + 20.0,
            arrow_y,
            10.5,
            false,
            prev_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((prev_btn_rect, ClickAction::PrevPage));

        // Response / Chat Card matching Weather & Tools SemanticPalette Liquid Glass container
        let card_rect = Self::assistant_card_rect(x, y, w);
        let card_x = card_rect.x;
        let card_y = card_rect.y;
        let card_w = card_rect.w;
        let card_h = card_rect.h;

        draw_rounded_rect(buf, card_x, card_y, card_w, card_h, 10.0, palette.card_bg);
        draw_rounded_rect_stroke(
            buf,
            card_x,
            card_y,
            card_w,
            card_h,
            10.0,
            1.0,
            palette.card_stroke,
        );
        draw_rounded_rect(
            buf,
            card_x + 10.0,
            card_y + 24.0,
            card_w - 20.0,
            1.0,
            0.5,
            palette.divider_col,
        );

        // Model / Status Badge in Card Header Strip
        let badge_text = if state.assistant.is_thinking {
            if state.assistant.thinking_label.is_some() {
                "Working..."
            } else {
                "Thinking..."
            }
        } else if state.assistant.is_groq {
            "Groq • Qwen 3.8 (Free LPU)"
        } else {
            "Gemini 3.5 Flash Lite"
        };
        let badge_color = if state.assistant.is_thinking {
            if is_light {
                Color::rgba(37, 99, 235, 0.98 * opacity)
            } else {
                Color::rgba(96, 165, 250, 0.98 * opacity)
            }
        } else if state.assistant.is_groq {
            if is_light {
                Color::rgba(194, 65, 12, 0.98 * opacity)
            } else {
                Color::rgba(251, 146, 60, 0.98 * opacity)
            }
        } else {
            palette.secondary_fg
        };
        draw_gemini_sparkle(buf, card_x + 14.0, card_y + 12.0, 4.0, badge_color);
        text_renderer.draw_text(
            buf,
            badge_text,
            card_x + 23.0,
            card_y + 15.5,
            10.5,
            badge_color,
            true,
        );

        // Precompute response lines so header can display scroll range indicator cleanly without colliding with body text
        let max_text_w = Self::assistant_response_max_w(w);
        let all_lines = if !state.assistant.is_thinking && !state.assistant.last_response.is_empty()
        {
            Self::wrap_text_lines(
                &state.assistant.last_response,
                max_text_w,
                text_renderer,
                Self::ASSISTANT_BODY_FONT_SIZE,
                160,
            )
        } else {
            Vec::new()
        };
        let visible_count = Self::ASSISTANT_VISIBLE_LINES;
        let max_scroll = all_lines.len().saturating_sub(visible_count);
        let scroll_start = state.assistant.scroll_offset.min(max_scroll);
        let scroll_end = (scroll_start + visible_count).min(all_lines.len());

        // Action buttons in top right of card (Scroll Counter + Clear + Copy)
        if !state.assistant.last_response.is_empty() && !state.assistant.is_thinking {
            let copy_btn_w = 42.0;
            let copy_btn_x = card_x + card_w - copy_btn_w - 8.0;
            let copy_btn_rect = Rect {
                x: copy_btn_x,
                y: card_y + 3.0,
                w: copy_btn_w,
                h: 18.0,
            };
            let copy_hover = cursor_pos
                .map(|(px, py)| copy_btn_rect.contains(px, py))
                .unwrap_or(false);
            let copy_bg = if copy_hover {
                palette.btn_hover_bg
            } else {
                palette.btn_bg
            };
            draw_rounded_rect(
                buf,
                copy_btn_rect.x,
                copy_btn_rect.y,
                copy_btn_w,
                18.0,
                5.0,
                copy_bg,
            );
            let (copy_tw, _) = text_renderer.measure_text("Copy", 9.5, true);
            text_renderer.draw_text(
                buf,
                "Copy",
                copy_btn_x + (copy_btn_w - copy_tw) * 0.5,
                card_y + 15.5,
                9.5,
                palette.primary_fg,
                true,
            );
            self.click_targets
                .push((copy_btn_rect, ClickAction::AssistantCopyResponse));

            let clear_btn_w = 40.0;
            let clear_btn_x = copy_btn_x - clear_btn_w - 6.0;
            let clear_btn_rect = Rect {
                x: clear_btn_x,
                y: card_y + 3.0,
                w: clear_btn_w,
                h: 18.0,
            };
            let clear_hover = cursor_pos
                .map(|(px, py)| clear_btn_rect.contains(px, py))
                .unwrap_or(false);
            let clear_bg = if clear_hover {
                palette.btn_hover_bg
            } else {
                palette.btn_bg
            };
            draw_rounded_rect(
                buf,
                clear_btn_rect.x,
                clear_btn_rect.y,
                clear_btn_w,
                18.0,
                5.0,
                clear_bg,
            );
            let (clear_tw, _) = text_renderer.measure_text("Clear", 9.5, true);
            text_renderer.draw_text(
                buf,
                "Clear",
                clear_btn_x + (clear_btn_w - clear_tw) * 0.5,
                card_y + 15.5,
                9.5,
                palette.primary_fg,
                true,
            );
            self.click_targets
                .push((clear_btn_rect, ClickAction::AssistantClear));

            if all_lines.len() > visible_count {
                let ind_text = format!("{}-{}/{}", scroll_start + 1, scroll_end, all_lines.len());
                let (ind_w, _) = text_renderer.measure_text(&ind_text, 9.0, false);
                text_renderer.draw_text(
                    buf,
                    &ind_text,
                    clear_btn_x - ind_w - 8.0,
                    card_y + 15.5,
                    9.0,
                    palette.secondary_fg,
                    false,
                );
            }
        }

        // Response text area with generous 12.0px typography, 18px line leading, and vertical scrollbar
        if state.assistant.is_thinking {
            let dots_count = (state.anim_time * 3.0) as usize % 4;
            let dots = match dots_count {
                1 => ".  ",
                2 => ".. ",
                3 => "...",
                _ => "   ",
            };
            let base = state
                .assistant
                .thinking_label
                .as_deref()
                .unwrap_or("Processing");
            let thinking_msg = format!("{}{}", base, dots);
            let thinking_lines = Self::wrap_text_lines(
                &thinking_msg,
                max_text_w,
                text_renderer,
                Self::ASSISTANT_BODY_FONT_SIZE,
                4,
            );
            for (i, line) in thinking_lines.iter().enumerate() {
                text_renderer.draw_text(
                    buf,
                    line,
                    card_x + 14.0,
                    card_y + 41.0 + (i as f32) * 18.0,
                    Self::ASSISTANT_BODY_FONT_SIZE,
                    palette.primary_fg,
                    false,
                );
            }
        } else if !all_lines.is_empty() {
            let body_fg = if state.assistant.error_message.is_some() {
                if is_light {
                    Color::rgba(220, 38, 38, 0.98 * opacity)
                } else {
                    Color::rgba(252, 165, 165, 0.98 * opacity)
                }
            } else {
                palette.primary_fg
            };
            let visible_slice = &all_lines[scroll_start..scroll_end];
            let start_baseline = card_y + 41.0;
            for (i, line) in visible_slice.iter().enumerate() {
                if !line.is_empty() {
                    let line_y = start_baseline + (i as f32) * 18.0;
                    text_renderer.draw_text(
                        buf,
                        line,
                        card_x + 14.0,
                        line_y,
                        Self::ASSISTANT_BODY_FONT_SIZE,
                        body_fg,
                        false,
                    );
                }
            }

            // Sleek vertical scrollbar when content exceeds 5 lines
            if all_lines.len() > visible_count {
                let track_x = card_x + card_w - 8.0;
                let track_y = card_y + 30.0;
                let track_w = 3.0;
                let track_h = 82.0;
                draw_rounded_rect(
                    buf,
                    track_x,
                    track_y,
                    track_w,
                    track_h,
                    1.5,
                    palette.track_bg,
                );

                let thumb_h = ((visible_count as f32 / all_lines.len() as f32) * track_h)
                    .clamp(16.0, track_h);
                let scroll_frac = if max_scroll > 0 {
                    scroll_start as f32 / max_scroll as f32
                } else {
                    0.0
                };
                let thumb_y = track_y + scroll_frac * (track_h - thumb_h);
                draw_rounded_rect(
                    buf,
                    track_x,
                    thumb_y,
                    track_w,
                    thumb_h,
                    1.5,
                    palette.secondary_fg,
                );
            }
        } else {
            let placeholder_intro = if state.assistant.is_groq {
                "Ask Groq AI anything (Fast & Free LPU)..."
            } else {
                "Ask Gemini AI anything..."
            };
            text_renderer.draw_text(
                buf,
                placeholder_intro,
                card_x + 14.0,
                card_y + 42.0,
                Self::ASSISTANT_BODY_FONT_SIZE,
                palette.primary_fg,
                true,
            );
            let example_hint =
                "Try: \"play song ...\", \"set music edge app\", \"timer 25m\", \"weather\"";
            let hint_lines =
                Self::wrap_text_lines(example_hint, max_text_w, text_renderer, 11.0, 3);
            for (i, line) in hint_lines.iter().enumerate() {
                text_renderer.draw_text(
                    buf,
                    line,
                    card_x + 14.0,
                    card_y + 62.0 + (i as f32) * 16.5,
                    11.0,
                    palette.secondary_fg,
                    false,
                );
            }
        }

        // Prompt Input Field Bar matching Weather & Tools card translucency
        let input_rect = Self::assistant_input_rect(x, y, w);
        let input_y = input_rect.y;
        let input_h = input_rect.h;
        let input_hover = cursor_pos
            .map(|(px, py)| input_rect.contains(px, py))
            .unwrap_or(false);
        let input_bg = if state.assistant.is_input_active || input_hover {
            palette.btn_bg
        } else {
            palette.card_bg
        };
        let (input_stroke, stroke_w) = if state.assistant.is_input_active {
            (Color::rgba(59, 130, 246, 0.85 * opacity), 1.25)
        } else {
            (palette.card_stroke, 1.0)
        };
        draw_rounded_rect(buf, card_x, input_y, card_w, input_h, 8.0, input_bg);
        draw_rounded_rect_stroke(
            buf,
            card_x,
            input_y,
            card_w,
            input_h,
            8.0,
            stroke_w,
            input_stroke,
        );
        self.click_targets
            .push((input_rect, ClickAction::AssistantFocusInput));

        // Text inside input or placeholder using TextInput::render
        let placeholder_text = if state.assistant.is_groq {
            "Ask Groq AI..."
        } else {
            "Ask Gemini..."
        };
        state.assistant.input.render(
            buf,
            text_renderer,
            card_x + 2.0,
            input_y,
            card_w - 32.0,
            input_h,
            Self::ASSISTANT_INPUT_FONT_SIZE,
            palette.primary_fg,
            placeholder_text,
            state.assistant.is_input_active,
            false,
            opacity,
            state.anim_time,
        );

        // Send button on right of input bar
        let send_btn_w = 24.0;
        let send_btn_h = 24.0;
        let send_btn_x = card_x + card_w - send_btn_w - 2.0;
        let send_btn_rect = Rect {
            x: send_btn_x,
            y: input_y + 2.0,
            w: send_btn_w,
            h: send_btn_h,
        };
        let send_hover = cursor_pos
            .map(|(px, py)| send_btn_rect.contains(px, py))
            .unwrap_or(false);
        let send_bg = if send_hover {
            Color::rgba(59, 130, 246, 0.95 * opacity)
        } else {
            Color::rgba(59, 130, 246, 0.78 * opacity)
        };
        draw_rounded_rect(
            buf,
            send_btn_rect.x,
            send_btn_rect.y,
            send_btn_w,
            send_btn_h,
            6.5,
            send_bg,
        );
        let arrow_cx = send_btn_x + send_btn_w * 0.5;
        let arrow_cy = send_btn_rect.y + send_btn_h * 0.5;
        draw_send_arrow(
            buf,
            arrow_cx,
            arrow_cy,
            9.0,
            Color::rgba(255, 255, 255, 0.98 * opacity),
        );
        self.click_targets
            .push((send_btn_rect, ClickAction::AssistantSubmitPrompt));
    }
}
