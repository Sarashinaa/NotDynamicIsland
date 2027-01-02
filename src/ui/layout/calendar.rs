//! Calendar month grid and daily agenda layout.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_calendar(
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

        // Top Header Row (cy = 18.0)
        let cy = y + 18.0;
        text_renderer.draw_text(
            buf,
            "Calendar",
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
            center_x,
            indicator_y,
            state,
            opacity,
            cursor_pos,
            is_light,
        );

        // Nav Arrows: < to To-Do, > to Focus Timer
        let prev_btn_rect = Rect {
            x: x + 10.0,
            y: y + 76.0,
            w: 20.0,
            h: 24.0,
        };
        let prev_hover = cursor_pos
            .map(|(px, py)| prev_btn_rect.contains(px, py))
            .unwrap_or(false);
        draw_nav_arrow_button_ex(
            buf,
            x + 18.0,
            y + 88.0,
            10.0,
            false,
            prev_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((prev_btn_rect, ClickAction::PrevPage));

        let next_btn_rect = Rect {
            x: x + w - 28.0,
            y: y + 76.0,
            w: 20.0,
            h: 24.0,
        };
        let next_hover = cursor_pos
            .map(|(px, py)| next_btn_rect.contains(px, py))
            .unwrap_or(false);
        draw_nav_arrow_button_ex(
            buf,
            x + w - 18.0,
            y + 88.0,
            10.0,
            true,
            next_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((next_btn_rect, ClickAction::NextPage));

        // LEFT PANE: Mini Interactive Month Grid
        let left_x = x + 34.0;
        let left_w = 188.0;

        // Header Row: Month & Year on left, [<] [>] [Today] on right
        let m_header_y = y + 60.0;

        // Month Title (e.g. OCTOBER 2026)
        let m_name = crate::system::calendar::month_name(state.calendar.view_month);
        let m_title = format!("{} {}", m_name, state.calendar.view_year);
        text_renderer.draw_text(
            buf,
            &m_title,
            left_x + 2.0,
            m_header_y + 11.0,
            9.5,
            palette.primary_fg,
            true,
        );

        // Prev Month [<]
        let pm_rect = Rect {
            x: left_x + left_w - 70.0,
            y: m_header_y,
            w: 16.0,
            h: 15.0,
        };
        let pm_hover = cursor_pos
            .map(|(px, py)| pm_rect.contains(px, py))
            .unwrap_or(false);
        let pm_bg = if pm_hover {
            palette.btn_hover_bg
        } else {
            palette.btn_bg
        };
        draw_rounded_rect(buf, pm_rect.x, pm_rect.y, pm_rect.w, pm_rect.h, 3.5, pm_bg);
        text_renderer.draw_text(
            buf,
            "<",
            pm_rect.x + 4.5,
            m_header_y + 11.0,
            9.0,
            palette.primary_fg,
            true,
        );
        self.click_targets
            .push((pm_rect, ClickAction::CalendarPrevMonth));

        // Next Month [>]
        let nm_rect = Rect {
            x: left_x + left_w - 51.0,
            y: m_header_y,
            w: 16.0,
            h: 15.0,
        };
        let nm_hover = cursor_pos
            .map(|(px, py)| nm_rect.contains(px, py))
            .unwrap_or(false);
        let nm_bg = if nm_hover {
            palette.btn_hover_bg
        } else {
            palette.btn_bg
        };
        draw_rounded_rect(buf, nm_rect.x, nm_rect.y, nm_rect.w, nm_rect.h, 3.5, nm_bg);
        text_renderer.draw_text(
            buf,
            ">",
            nm_rect.x + 5.0,
            m_header_y + 11.0,
            9.0,
            palette.primary_fg,
            true,
        );
        self.click_targets
            .push((nm_rect, ClickAction::CalendarNextMonth));

        // [Today] Pill button
        let today_btn_rect = Rect {
            x: left_x + left_w - 32.0,
            y: m_header_y,
            w: 32.0,
            h: 15.0,
        };
        let today_hover = cursor_pos
            .map(|(px, py)| today_btn_rect.contains(px, py))
            .unwrap_or(false);
        let today_bg = if today_hover {
            palette.btn_hover_bg
        } else {
            palette.btn_bg
        };
        draw_rounded_rect(
            buf,
            today_btn_rect.x,
            today_btn_rect.y,
            today_btn_rect.w,
            today_btn_rect.h,
            4.0,
            today_bg,
        );
        text_renderer.draw_text(
            buf,
            "Today",
            today_btn_rect.x + 4.0,
            today_btn_rect.y + 11.0,
            8.5,
            palette.secondary_fg,
            false,
        );
        self.click_targets
            .push((today_btn_rect, ClickAction::CalendarJumpToToday));

        // Day of Week Header row: Su Mo Tu We Th Fr Sa
        let dow_y = y + 80.0;
        let col_w = left_w / 7.0;
        let dows = ["S", "M", "T", "W", "T", "F", "S"];
        for (i, d_str) in dows.iter().enumerate() {
            let cx = left_x + (i as f32 + 0.5) * col_w;
            let (dw, _) = text_renderer.measure_text(d_str, 8.5, false);
            text_renderer.draw_text(
                buf,
                d_str,
                cx - dw * 0.5,
                dow_y,
                8.5,
                palette.muted_fg,
                false,
            );
        }

        // Days Grid: 1..=days_in_month
        let start_dow = crate::system::calendar::day_of_week(
            state.calendar.view_year,
            state.calendar.view_month,
            1,
        );
        let total_days = crate::system::calendar::days_in_month(
            state.calendar.view_year,
            state.calendar.view_month,
        );
        let grid_start_y = y + 92.0;
        let row_h = 10.5;

        for d in 1..=total_days {
            let offset = (start_dow + d - 1) as usize;
            let col = offset % 7;
            let row = offset / 7;
            let cx = left_x + (col as f32 + 0.5) * col_w;
            let cy = grid_start_y + (row as f32) * row_h;

            let is_today = state.calendar.today_year == state.calendar.view_year
                && state.calendar.today_month == state.calendar.view_month
                && state.calendar.today_day == d;
            let is_selected = state.calendar.selected_day == d;
            let has_event = state.calendar.has_events_on_day(
                state.calendar.view_year,
                state.calendar.view_month,
                d,
            );

            let day_rect = Rect {
                x: cx - col_w * 0.5,
                y: cy - 2.0,
                w: col_w,
                h: row_h,
            };
            let is_hovered = cursor_pos
                .map(|(px, py)| day_rect.contains(px, py))
                .unwrap_or(false);

            if is_selected {
                draw_rounded_rect(
                    buf,
                    cx - 8.0,
                    cy - 1.0,
                    16.0,
                    12.0,
                    3.5,
                    palette.btn_active_bg,
                );
            } else if is_hovered {
                draw_rounded_rect(
                    buf,
                    cx - 8.0,
                    cy - 1.0,
                    16.0,
                    12.0,
                    3.5,
                    palette.btn_hover_bg,
                );
            }

            if is_today {
                draw_rounded_rect_stroke(
                    buf,
                    cx - 8.0,
                    cy - 1.0,
                    16.0,
                    12.0,
                    3.5,
                    1.0,
                    Color::rgba(34, 197, 94, 0.95 * opacity),
                );
            }

            let num_str = d.to_string();
            let (nw, _) = text_renderer.measure_text(&num_str, 8.5, is_today || is_selected);
            let num_col = if is_selected {
                palette.primary_fg
            } else if is_today {
                Color::rgba(34, 197, 94, 0.98 * opacity)
            } else {
                palette.secondary_fg
            };
            text_renderer.draw_text(
                buf,
                &num_str,
                cx - nw * 0.5,
                cy + 8.0,
                8.5,
                num_col,
                is_today || is_selected,
            );

            if has_event {
                // Tiny event dot below number
                draw_circle(
                    buf,
                    cx,
                    cy + 10.0,
                    0.9,
                    Color::rgba(56, 189, 248, 0.95 * opacity),
                );
            }

            self.click_targets
                .push((day_rect, ClickAction::CalendarSelectDay(d)));
        }

        // VERTICAL DIVIDER LINE between panes
        let div_x = left_x + left_w + 10.0;
        draw_rounded_rect(buf, div_x, y + 60.0, 1.0, 98.0, 0.5, palette.divider_col);

        // RIGHT PANE: Daily Agenda & Events
        let right_x = div_x + 12.0;
        let right_w = x + w - 34.0 - right_x;

        // Header: Day, Date Month (e.g. Sat, 31 Oct) + [+] [↻]
        let dow_sel = crate::system::calendar::day_of_week(
            state.calendar.view_year,
            state.calendar.view_month,
            state.calendar.selected_day,
        );
        let dow_name = crate::system::calendar::day_name_short(dow_sel);
        let m_sel_name = crate::system::calendar::month_short(state.calendar.view_month);
        let header_str = format!(
            "{}, {} {}",
            dow_name, state.calendar.selected_day, m_sel_name
        );
        text_renderer.draw_text(
            buf,
            &header_str,
            right_x,
            y + 68.0,
            11.5,
            palette.primary_fg,
            true,
        );

        // Action Buttons: [+] Add Event & [↻] Sync
        let sync_btn_rect = Rect {
            x: right_x + right_w - 22.0,
            y: y + 58.0,
            w: 20.0,
            h: 18.0,
        };
        let sync_hover = cursor_pos
            .map(|(px, py)| sync_btn_rect.contains(px, py))
            .unwrap_or(false);
        let sync_bg = if sync_hover {
            palette.btn_hover_bg
        } else {
            palette.btn_bg
        };
        draw_rounded_rect(
            buf,
            sync_btn_rect.x,
            sync_btn_rect.y,
            sync_btn_rect.w,
            sync_btn_rect.h,
            4.0,
            sync_bg,
        );
        let sync_col = if sync_hover {
            palette.primary_fg
        } else {
            palette.secondary_fg
        };
        draw_refresh_icon(
            buf,
            sync_btn_rect.x + 10.0,
            sync_btn_rect.y + 9.0,
            4.5,
            sync_col,
        );
        self.click_targets
            .push((sync_btn_rect, ClickAction::CalendarSyncGoogle));

        let add_btn_rect = Rect {
            x: right_x + right_w - 46.0,
            y: y + 58.0,
            w: 20.0,
            h: 18.0,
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
            4.0,
            add_bg,
        );
        text_renderer.draw_text(
            buf,
            "+",
            add_btn_rect.x + 6.0,
            add_btn_rect.y + 13.5,
            12.0,
            palette.primary_fg,
            true,
        );
        self.click_targets
            .push((add_btn_rect, ClickAction::CalendarPromptAddEvent));

        // Agenda Items or Inline Input
        if state.calendar.is_input_active {
            // Render Input Box
            let input_rect = Rect {
                x: right_x,
                y: y + 80.0,
                w: right_w,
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
                .push((text_rect, ClickAction::CalendarFocusInput));

            state.calendar.input.render(
                buf,
                text_renderer,
                input_rect.x,
                input_rect.y,
                input_rect.w - 36.0,
                input_rect.h,
                10.0,
                input_text_col,
                "e.g. 14:00 Review",
                true,
                false,
                opacity,
                state.anim_time,
            );

            // Save ✓ & Cancel ×
            let ok_rect = Rect {
                x: input_rect.x + input_rect.w - 34.0,
                y: input_rect.y + 2.0,
                w: 15.0,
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
            text_renderer.draw_text(
                buf,
                "✓",
                ok_rect.x + 2.0,
                ok_rect.y + 16.0,
                12.0,
                ok_col,
                true,
            );
            self.click_targets
                .push((ok_rect, ClickAction::CalendarCommitAddEvent));

            let cancel_rect = Rect {
                x: input_rect.x + input_rect.w - 17.0,
                y: input_rect.y + 2.0,
                w: 15.0,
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
            text_renderer.draw_text(
                buf,
                "×",
                cancel_rect.x + 2.0,
                cancel_rect.y + 16.0,
                13.0,
                cancel_col,
                true,
            );
            self.click_targets
                .push((cancel_rect, ClickAction::CalendarCancelAddEvent));
        } else {
            let events = state.calendar.get_events_for_selected();
            if events.is_empty() {
                // Empty state
                text_renderer.draw_text(
                    buf,
                    "No events scheduled",
                    right_x,
                    y + 98.0,
                    10.5,
                    palette.secondary_fg,
                    false,
                );
                text_renderer.draw_text(
                    buf,
                    "Free all day • Enjoy! ✨",
                    right_x,
                    y + 114.0,
                    9.5,
                    palette.muted_fg,
                    false,
                );
            } else {
                // List up to 3 events
                let item_h = 22.0;
                let start_item_y = y + 80.0;
                let visible_count = events.len().min(3);
                for (i, e) in events.iter().enumerate().take(visible_count) {
                    let iy = start_item_y + (i as f32) * (item_h + 3.0);
                    let item_rect = Rect {
                        x: right_x,
                        y: iy,
                        w: right_w,
                        h: item_h,
                    };
                    let is_hover = cursor_pos
                        .map(|(px, py)| item_rect.contains(px, py))
                        .unwrap_or(false);

                    let bg = if is_hover {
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
                        5.0,
                        bg,
                    );

                    // Color Strip
                    let bar_col = match e.color_idx {
                        1 => Color::rgba(34, 197, 94, 0.95 * opacity), // Emerald
                        2 => Color::rgba(234, 163, 0, 0.95 * opacity), // Amber
                        3 => Color::rgba(168, 85, 247, 0.95 * opacity), // Purple
                        4 => Color::rgba(244, 63, 94, 0.95 * opacity), // Rose
                        _ => Color::rgba(56, 189, 248, 0.95 * opacity), // Sky Blue
                    };
                    draw_rounded_rect(
                        buf,
                        item_rect.x + 3.0,
                        item_rect.y + 3.0,
                        2.5,
                        item_h - 6.0,
                        1.0,
                        bar_col,
                    );

                    // Time Text
                    text_renderer.draw_text(
                        buf,
                        &e.time_str,
                        item_rect.x + 9.0,
                        item_rect.y + 15.0,
                        9.0,
                        palette.secondary_fg,
                        true,
                    );
                    let (time_w, _) = text_renderer.measure_text(&e.time_str, 9.0, true);

                    // Title Text
                    let title_x = item_rect.x + 13.0 + time_w;
                    let max_title_w =
                        right_w - (title_x - item_rect.x) - if e.is_gcal { 34.0 } else { 16.0 };
                    text_renderer.draw_text_truncated(
                        buf,
                        &e.title,
                        title_x,
                        item_rect.y + 15.0,
                        9.5,
                        max_title_w,
                        palette.primary_fg,
                        false,
                    );

                    if e.is_gcal {
                        let gcal_tag = "GCal";
                        let (gt_w, _) = text_renderer.measure_text(gcal_tag, 8.0, false);
                        let gt_x = item_rect.x + item_rect.w - gt_w - 6.0;
                        draw_rounded_rect(
                            buf,
                            gt_x - 3.0,
                            item_rect.y + 4.0,
                            gt_w + 6.0,
                            14.0,
                            3.0,
                            Color::rgba(56, 189, 248, 0.18 * opacity),
                        );
                        text_renderer.draw_text(
                            buf,
                            gcal_tag,
                            gt_x,
                            item_rect.y + 14.0,
                            8.0,
                            Color::rgba(56, 189, 248, 0.95 * opacity),
                            false,
                        );
                    } else if is_hover {
                        // Delete X button on hover
                        let del_rect = Rect {
                            x: item_rect.x + item_rect.w - 14.0,
                            y: item_rect.y + 2.0,
                            w: 12.0,
                            h: 18.0,
                        };
                        text_renderer.draw_text(
                            buf,
                            "×",
                            del_rect.x,
                            del_rect.y + 13.0,
                            11.0,
                            Color::rgba(239, 68, 68, 0.85 * opacity),
                            false,
                        );
                        self.click_targets
                            .push((del_rect, ClickAction::CalendarDeleteEvent(e.id)));
                    }
                }
            }
        }

        // Bottom Status Text: Google Calendar Sync / Offline status with vector dot
        let dot_color = if state.calendar.gcal_url.is_empty() {
            palette.secondary_fg
        } else if state.calendar.is_syncing {
            Color::rgba(234, 163, 0, 0.95 * opacity)
        } else {
            Color::rgba(34, 197, 94, 0.95 * opacity)
        };
        draw_circle(buf, right_x + 4.0, y + 162.0, 2.5, dot_color);
        let status_text = if state.calendar.gcal_url.is_empty() {
            "Local (set Google link in calendar_sync.txt)"
        } else {
            &state.calendar.sync_status
        };
        text_renderer.draw_text(
            buf,
            status_text,
            right_x + 11.0,
            y + 165.5,
            8.5,
            palette.muted_fg,
            false,
        );
    }
}
