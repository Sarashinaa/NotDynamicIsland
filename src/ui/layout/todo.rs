//! To-Do list card layout and inline task editor.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_todo(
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

        // Top Header
        let cy = y + 18.0;
        text_renderer.draw_text(
            buf,
            "TodoList",
            x + 16.0,
            cy + 5.0,
            13.0,
            palette.primary_fg,
            true,
        );

        // Center Time & Battery
        draw_battery_circle_ring_adaptive(
            buf,
            x + w * 0.5 - 72.0,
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
            x + w * 0.5 - 58.0,
            cy + 4.0,
            11.5,
            palette.primary_fg,
            true,
        );

        // Right side: Sound wave if media playing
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
            x + w * 0.5,
            indicator_y,
            state,
            opacity,
            cursor_pos,
            is_light,
        );

        // Prev Arrow Button (<) to cycle to Shelf
        let prev_btn_rect = Rect {
            x: x + 12.0,
            y: y + 76.0,
            w: 24.0,
            h: 24.0,
        };
        let prev_hover = cursor_pos
            .map(|(px, py)| prev_btn_rect.contains(px, py))
            .unwrap_or(false);
        draw_nav_arrow_button_ex(
            buf,
            x + 24.0,
            y + 88.0,
            11.0,
            false,
            prev_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((prev_btn_rect, ClickAction::PrevPage));

        // Next Arrow Button (>) to cycle to Calendar
        let next_btn_rect = Rect {
            x: x + w - 36.0,
            y: y + 76.0,
            w: 24.0,
            h: 24.0,
        };
        let next_hover = cursor_pos
            .map(|(px, py)| next_btn_rect.contains(px, py))
            .unwrap_or(false);
        draw_nav_arrow_button_ex(
            buf,
            x + w - 24.0,
            y + 88.0,
            11.0,
            true,
            next_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((next_btn_rect, ClickAction::NextPage));

        // LEFT COLUMN: Scrollable Task List Items with dynamic multi-line wrap
        let list_x = x + 38.0;
        let list_w = 224.0;
        let max_text_w = list_w - 36.0;
        let item_gap = 4.0;
        let max_list_bottom = y + 154.0;

        let mut cur_item_y = y + 60.0;
        let mut rendered_count = 0;

        for item in state.todo.items.iter().skip(state.todo.scroll_offset) {
            let lines = Self::wrap_todo_text(&item.text, max_text_w, text_renderer, 10.5, 3);
            let item_h = match lines.len() {
                0 | 1 => 24.0,
                2 => 38.0,
                _ => 52.0,
            };

            if rendered_count > 0 && cur_item_y + item_h > max_list_bottom {
                break;
            }

            let item_rect = Rect {
                x: list_x,
                y: cur_item_y,
                w: list_w,
                h: item_h,
            };
            let is_hovered = cursor_pos
                .map(|(px, py)| item_rect.contains(px, py))
                .unwrap_or(false);

            let item_bg = if item.done {
                if is_light {
                    Color::rgba(0, 0, 0, 0.02 * opacity)
                } else {
                    Color::rgba(255, 255, 255, 0.04 * opacity)
                }
            } else if is_hovered {
                palette.btn_hover_bg
            } else {
                palette.card_bg
            };
            draw_rounded_rect(
                buf,
                item_rect.x,
                item_rect.y,
                item_rect.w,
                item_rect.h,
                7.0,
                item_bg,
            );

            // Checkbox centered vertically in the pill
            let check_cx = item_rect.x + 14.0;
            let check_cy = item_rect.y + item_h * 0.5;
            draw_todo_checkbox_ex(
                buf, check_cx, check_cy, 6.5, item.done, is_hovered, opacity, is_light,
            );

            // Task text lines
            let text_color = if item.done {
                palette.muted_fg
            } else {
                palette.primary_fg
            };

            for (line_idx, line) in lines.iter().enumerate() {
                let baseline_y = match lines.len() {
                    1 => item_rect.y + 16.0,
                    2 => item_rect.y + 15.5 + (line_idx as f32) * 13.5,
                    _ => item_rect.y + 15.0 + (line_idx as f32) * 13.5,
                };

                if line_idx + 1 == lines.len() {
                    text_renderer.draw_text_truncated(
                        buf,
                        line,
                        item_rect.x + 28.0,
                        baseline_y,
                        10.5,
                        max_text_w,
                        text_color,
                        false,
                    );
                } else {
                    text_renderer.draw_text(
                        buf,
                        line,
                        item_rect.x + 28.0,
                        baseline_y,
                        10.5,
                        text_color,
                        false,
                    );
                }
            }

            self.click_targets
                .push((item_rect, ClickAction::ToggleTodo(item.id)));

            cur_item_y += item_h + item_gap;
            rendered_count += 1;
        }

        // Scrollbar Indicator (on right edge of left task list)
        let total_items = state.todo.items.len();
        if total_items > rendered_count || state.todo.scroll_offset > 0 {
            let sb_x = list_x + list_w + 3.0;
            let sb_y = y + 60.0;
            let sb_h = 88.0;
            let visible_ratio = (rendered_count as f32 / total_items.max(1) as f32).clamp(0.2, 1.0);
            let thumb_h = (sb_h * visible_ratio).max(14.0);
            let max_scroll = total_items.saturating_sub(1).max(1);
            let scroll_frac = (state.todo.scroll_offset as f32 / max_scroll as f32).clamp(0.0, 1.0);
            let thumb_y = sb_y + scroll_frac * (sb_h - thumb_h);
            let thumb_col = if is_light {
                Color::rgba(0, 0, 0, 0.25 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.35 * opacity)
            };
            draw_rounded_rect(buf, sb_x, thumb_y, 3.0, thumb_h, 1.5, thumb_col);
        }

        // VERTICAL DIVIDER LINE between task list and right controls
        let div_x = x + 272.0;
        draw_rounded_rect(buf, div_x, y + 60.0, 1.0, 94.0, 0.5, palette.divider_col);

        // RIGHT COLUMN: Statistics "X/Y Task Done Today" & Action Controls
        let right_x = x + 288.0;
        let (done_cnt, total_cnt) = state.todo.counts();
        let score_str = format!("{}/{}", done_cnt, total_cnt);

        text_renderer.draw_text(
            buf,
            &score_str,
            right_x,
            y + 76.0,
            20.0,
            palette.primary_fg,
            true,
        );
        text_renderer.draw_text(
            buf,
            "Task Done Today",
            right_x,
            y + 96.0,
            10.5,
            palette.secondary_fg,
            false,
        );

        // Interactive Task Input Mode or Action Buttons (+ Add Task & ✎ Clear)
        if state.todo.is_input_active {
            let input_rect = Rect {
                x: right_x,
                y: y + 118.0,
                w: 146.0,
                h: 26.0,
            };
            let (input_bg, input_stroke, input_text_col) = if is_light {
                (
                    Color::rgba(240, 243, 246, 0.95 * opacity),
                    Color::rgba(0, 0, 0, 0.15 * opacity),
                    Color::rgba(15, 23, 42, 0.98 * opacity),
                )
            } else {
                (
                    Color::rgba(18, 22, 28, 0.95 * opacity),
                    Color::rgba(255, 255, 255, 0.35 * opacity),
                    Color::rgba(255, 255, 255, 0.98 * opacity),
                )
            };
            draw_rounded_rect(
                buf,
                input_rect.x,
                input_rect.y,
                input_rect.w,
                input_rect.h,
                6.0,
                input_bg,
            );
            draw_rounded_rect_stroke(
                buf,
                input_rect.x,
                input_rect.y,
                input_rect.w,
                input_rect.h,
                6.0,
                1.0,
                input_stroke,
            );

            let text_rect = Rect {
                x: input_rect.x,
                y: input_rect.y,
                w: input_rect.w - 36.0,
                h: input_rect.h,
            };
            self.click_targets
                .push((text_rect, ClickAction::TodoFocusInput));

            state.todo.input.render(
                buf,
                text_renderer,
                input_rect.x,
                input_rect.y,
                input_rect.w - 36.0,
                input_rect.h,
                10.0,
                input_text_col,
                "Type task...",
                true,
                false,
                opacity,
                state.anim_time,
            );

            // Save button (✓ vector checkmark)
            let ok_rect = Rect {
                x: input_rect.x + input_rect.w - 34.0,
                y: input_rect.y + 2.0,
                w: 16.0,
                h: 22.0,
            };
            let ok_hover = cursor_pos
                .map(|(px, py)| ok_rect.contains(px, py))
                .unwrap_or(false);
            let ok_col = if ok_hover {
                Color::rgba(34, 197, 94, 1.0 * opacity)
            } else {
                Color::rgba(34, 197, 94, 0.70 * opacity)
            };
            let ok_cx = ok_rect.x + 8.0;
            let ok_cy = ok_rect.y + 11.0;
            for i in 0..5 {
                let t = i as f32 / 4.0;
                draw_circle(buf, ok_cx - 3.5 + t * 2.0, ok_cy + t * 2.0, 0.9, ok_col);
            }
            for i in 0..7 {
                let t = i as f32 / 6.0;
                draw_circle(
                    buf,
                    ok_cx - 1.5 + t * 5.0,
                    ok_cy + 2.0 - t * 6.0,
                    0.9,
                    ok_col,
                );
            }
            self.click_targets
                .push((ok_rect, ClickAction::CommitAddTask));

            // Cancel button (✕ vector cross)
            let cancel_rect = Rect {
                x: input_rect.x + input_rect.w - 18.0,
                y: input_rect.y + 2.0,
                w: 16.0,
                h: 22.0,
            };
            let cancel_hover = cursor_pos
                .map(|(px, py)| cancel_rect.contains(px, py))
                .unwrap_or(false);
            let cancel_col = if cancel_hover {
                Color::rgba(239, 68, 68, 1.0 * opacity)
            } else {
                Color::rgba(239, 68, 68, 0.70 * opacity)
            };
            let cancel_cx = cancel_rect.x + 8.0;
            let cancel_cy = cancel_rect.y + 11.0;
            for i in 0..8 {
                let t = (i as f32 / 7.0) * 6.0 - 3.0;
                draw_circle(buf, cancel_cx + t, cancel_cy + t, 0.9, cancel_col);
                draw_circle(buf, cancel_cx + t, cancel_cy - t, 0.9, cancel_col);
            }
            self.click_targets
                .push((cancel_rect, ClickAction::CancelAddTask));
        } else {
            // Buttons: + Add Task & ✎ Clear positioned cleanly at y = 118.0
            let add_btn_rect = Rect {
                x: right_x,
                y: y + 118.0,
                w: 76.0,
                h: 22.0,
            };
            let add_hover = cursor_pos
                .map(|(px, py)| add_btn_rect.contains(px, py))
                .unwrap_or(false);
            let add_bg = if add_hover {
                palette.btn_hover_bg
            } else {
                palette.btn_bg
            };
            draw_rounded_rect(
                buf,
                add_btn_rect.x,
                add_btn_rect.y,
                add_btn_rect.w,
                add_btn_rect.h,
                6.0,
                add_bg,
            );
            text_renderer.draw_text(
                buf,
                "+ Add Task",
                add_btn_rect.x + 8.0,
                add_btn_rect.y + 15.0,
                9.5,
                palette.primary_fg,
                true,
            );
            self.click_targets
                .push((add_btn_rect, ClickAction::PromptAddTask));

            let clear_btn_rect = Rect {
                x: right_x + 82.0,
                y: y + 118.0,
                w: 58.0,
                h: 22.0,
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
                clear_btn_rect.w,
                clear_btn_rect.h,
                6.0,
                clear_bg,
            );
            text_renderer.draw_text(
                buf,
                "✎ Clear",
                clear_btn_rect.x + 8.0,
                clear_btn_rect.y + 15.0,
                9.5,
                palette.secondary_fg,
                false,
            );
            self.click_targets
                .push((clear_btn_rect, ClickAction::ClearDoneTodo));
        }
    }
}
