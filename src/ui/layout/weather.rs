//! Weather card layout and inline city pin editor.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_weather(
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

        // Sun / Moon Theme Toggle in top-left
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
        let indicator_y = y + 38.0;
        let center_x = x + w * 0.5;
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

        // Navigation Arrows:
        // Left Nav Arrow (<) back to Music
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

        // Right Nav Arrow (>) forward to File Shelf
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

        // Left Side: Hero Weather Section (Icon + Big Temp + Condition) + Interactive Location Pin Pill
        let hero_card_rect = Rect {
            x: x + 35.0,
            y: y + 60.0,
            w: 107.0,
            h: 58.0,
        };
        let hero_hover = cursor_pos
            .map(|(px, py)| hero_card_rect.contains(px, py))
            .unwrap_or(false);
        if hero_hover {
            draw_rounded_rect(
                buf,
                hero_card_rect.x,
                hero_card_rect.y,
                hero_card_rect.w,
                hero_card_rect.h,
                10.0,
                palette.card_bg,
            );
            draw_rounded_rect_stroke(
                buf,
                hero_card_rect.x,
                hero_card_rect.y,
                hero_card_rect.w,
                hero_card_rect.h,
                10.0,
                1.0,
                palette.card_stroke,
            );
        }
        self.click_targets
            .push((hero_card_rect, ClickAction::RefreshWeather));

        let hero_cx = x + 59.0;
        let hero_cy = y + 80.0;
        draw_weather_icon(
            buf,
            hero_cx,
            hero_cy,
            34.0,
            state.weather.condition(),
            state.weather.is_day,
            palette.icon_col,
        );

        let temp_str = state.weather.format_temp_compact();
        text_renderer.draw_text(
            buf,
            &temp_str,
            x + 89.0,
            y + 90.0,
            27.0,
            palette.primary_fg,
            true,
        );

        // Weather Condition Text (e.g. "Partly Cloudy", "Overcast")
        let cond_text = state.weather.condition_text();
        text_renderer.draw_text_truncated(
            buf,
            cond_text,
            x + 40.0,
            y + 111.0,
            11.0,
            98.0,
            palette.secondary_fg,
            true,
        );

        // Interactive Location Pin Pill (click to open inline Pin Weather City editor)
        let accent_blue = if is_light {
            Color::rgba(2, 132, 199, 0.96 * opacity)
        } else {
            Color::rgba(56, 189, 248, 0.96 * opacity)
        };
        let accent_blue_soft = if is_light {
            Color::rgba(2, 132, 199, 0.14 * opacity)
        } else {
            Color::rgba(56, 189, 248, 0.16 * opacity)
        };
        let accent_blue_stroke = if is_light {
            Color::rgba(2, 132, 199, 0.45 * opacity)
        } else {
            Color::rgba(56, 189, 248, 0.50 * opacity)
        };
        let accent_red = if is_light {
            Color::rgba(220, 38, 38, 0.96 * opacity)
        } else {
            Color::rgba(248, 113, 113, 0.98 * opacity)
        };
        let loc_pill_rect = Rect {
            x: x + 35.0,
            y: y + 121.0,
            w: 107.0,
            h: 22.0,
        };
        let loc_hover = cursor_pos
            .map(|(px, py)| loc_pill_rect.contains(px, py))
            .unwrap_or(false);
        let loc_bg = if loc_hover || state.weather_city_input_active {
            palette.btn_hover_bg
        } else {
            palette.btn_bg
        };
        let loc_stroke = if state.weather_is_manual || state.weather_city_input_active {
            accent_blue_stroke
        } else {
            palette.card_stroke
        };
        draw_rounded_rect(
            buf,
            loc_pill_rect.x,
            loc_pill_rect.y,
            loc_pill_rect.w,
            loc_pill_rect.h,
            11.0,
            loc_bg,
        );
        draw_rounded_rect_stroke(
            buf,
            loc_pill_rect.x,
            loc_pill_rect.y,
            loc_pill_rect.w,
            loc_pill_rect.h,
            11.0,
            1.0,
            loc_stroke,
        );

        let city_text = if !state.weather.is_loaded {
            "Set City".to_string()
        } else if state.weather.is_offline {
            format!("{} (Off)", state.weather.city)
        } else {
            state.weather.city.clone()
        };
        let pin_col = if state.weather_is_manual || state.weather_city_input_active {
            accent_blue
        } else {
            palette.secondary_fg
        };
        let city_fg = if loc_hover || state.weather_city_input_active {
            palette.primary_fg
        } else {
            palette.secondary_fg
        };
        draw_location_pin(buf, x + 45.5, y + 132.0, 8.5, pin_col);
        text_renderer.draw_text_truncated(
            buf,
            &city_text,
            x + 54.0,
            y + 135.5,
            10.0,
            82.0,
            city_fg,
            state.weather_is_manual || state.weather_city_input_active,
        );
        self.click_targets.push((
            loc_pill_rect,
            if state.weather_city_input_active {
                ClickAction::WeatherCancelCity
            } else {
                ClickAction::WeatherPromptCity
            },
        ));

        // Right Pane: Inline Pin Weather City Editor OR 4 Frosted Glass Metric Pills (2x2 Grid)
        let grid_x = x + 148.0;
        let glass_card_bg = palette.card_bg;
        let glass_card_border = palette.card_stroke;

        if state.weather_city_input_active {
            let panel_y = y + 60.0;
            let panel_w = 220.0;
            let panel_h = 83.0;
            draw_rounded_rect(buf, grid_x, panel_y, panel_w, panel_h, 10.0, glass_card_bg);
            draw_rounded_rect_stroke(
                buf,
                grid_x,
                panel_y,
                panel_w,
                panel_h,
                10.0,
                1.0,
                glass_card_border,
            );

            // Header row: title + Auto reset pill
            let (title_text, title_col) = if state.weather_city_searching {
                ("Searching city...", accent_blue)
            } else {
                ("Pin Weather City", palette.primary_fg)
            };
            text_renderer.draw_text(buf, title_text, x + 157.0, y + 76.5, 9.5, title_col, true);

            let auto_rect = Rect {
                x: x + 318.0,
                y: y + 65.0,
                w: 42.0,
                h: 16.0,
            };
            let auto_hover = cursor_pos
                .map(|(px, py)| auto_rect.contains(px, py))
                .unwrap_or(false);
            let auto_bg = if state.weather_is_manual {
                if auto_hover {
                    accent_blue_soft
                } else {
                    Color::rgba(accent_blue.r, accent_blue.g, accent_blue.b, 0.14 * opacity)
                }
            } else if auto_hover {
                palette.btn_hover_bg
            } else {
                palette.btn_bg
            };
            let auto_stroke = if state.weather_is_manual {
                accent_blue_stroke
            } else {
                palette.card_stroke
            };
            let auto_fg = if state.weather_is_manual {
                accent_blue
            } else {
                palette.secondary_fg
            };
            draw_rounded_rect(
                buf,
                auto_rect.x,
                auto_rect.y,
                auto_rect.w,
                auto_rect.h,
                8.0,
                auto_bg,
            );
            draw_rounded_rect_stroke(
                buf,
                auto_rect.x,
                auto_rect.y,
                auto_rect.w,
                auto_rect.h,
                8.0,
                1.0,
                auto_stroke,
            );
            let (aw, _) = text_renderer.measure_text("Auto", 8.5, true);
            text_renderer.draw_text(
                buf,
                "Auto",
                auto_rect.x + (auto_rect.w - aw) * 0.5,
                auto_rect.y + 11.2,
                8.5,
                auto_fg,
                true,
            );
            self.click_targets
                .push((auto_rect, ClickAction::WeatherUseAutoLocation));

            // Unified TextInput box
            let input_rect = Rect {
                x: x + 156.0,
                y: y + 85.0,
                w: 204.0,
                h: 26.0,
            };
            let (input_bg, input_text_col) = if is_light {
                (
                    Color::rgba(240, 243, 246, 0.96 * opacity),
                    Color::rgba(15, 23, 42, 0.98 * opacity),
                )
            } else {
                (
                    Color::rgba(18, 22, 28, 0.96 * opacity),
                    Color::rgba(255, 255, 255, 0.98 * opacity),
                )
            };
            let input_stroke = if state.weather_city_error.is_some() {
                accent_red
            } else {
                Color::rgba(accent_blue.r, accent_blue.g, accent_blue.b, 0.55 * opacity)
            };
            draw_rounded_rect(
                buf,
                input_rect.x,
                input_rect.y,
                input_rect.w,
                input_rect.h,
                7.0,
                input_bg,
            );
            draw_rounded_rect_stroke(
                buf,
                input_rect.x,
                input_rect.y,
                input_rect.w,
                input_rect.h,
                7.0,
                1.0,
                input_stroke,
            );

            let text_rect = Rect {
                x: input_rect.x,
                y: input_rect.y,
                w: input_rect.w - 38.0,
                h: input_rect.h,
            };
            self.click_targets
                .push((text_rect, ClickAction::WeatherFocusCityInput));

            state.weather_city_input.render(
                buf,
                text_renderer,
                input_rect.x,
                input_rect.y,
                input_rect.w - 38.0,
                input_rect.h,
                10.0,
                input_text_col,
                "City or City, Country",
                !state.weather_city_searching,
                false,
                opacity,
                state.anim_time,
            );

            // Inline ✓ Save & × Cancel
            let ok_rect = Rect {
                x: input_rect.x + input_rect.w - 36.0,
                y: input_rect.y + 2.0,
                w: 16.0,
                h: 22.0,
            };
            let ok_hover = cursor_pos
                .map(|(px, py)| ok_rect.contains(px, py))
                .unwrap_or(false);
            let ok_col = if state.weather_city_searching {
                palette.muted_fg
            } else if ok_hover {
                Color::rgba(34, 197, 94, 1.0 * opacity)
            } else {
                Color::rgba(34, 197, 94, 0.78 * opacity)
            };
            text_renderer.draw_text(
                buf,
                "✓",
                ok_rect.x + 2.5,
                ok_rect.y + 15.5,
                12.0,
                ok_col,
                true,
            );
            if !state.weather_city_searching {
                self.click_targets
                    .push((ok_rect, ClickAction::WeatherCommitCity));
            }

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
                accent_red
            } else {
                palette.muted_fg
            };
            text_renderer.draw_text(
                buf,
                "×",
                cancel_rect.x + 2.5,
                cancel_rect.y + 15.5,
                13.0,
                cancel_col,
                true,
            );
            self.click_targets
                .push((cancel_rect, ClickAction::WeatherCancelCity));

            // Footer status / validation error / hint
            if state.weather_city_searching {
                text_renderer.draw_text_truncated(
                    buf,
                    "Verifying via Open-Meteo / OSM...",
                    x + 157.0,
                    y + 129.0,
                    9.0,
                    202.0,
                    accent_blue,
                    false,
                );
            } else if let Some(err) = state.weather_city_error.as_deref() {
                text_renderer.draw_text_truncated(
                    buf,
                    err,
                    x + 157.0,
                    y + 129.0,
                    9.0,
                    202.0,
                    accent_red,
                    true,
                );
            } else if state.weather_is_manual {
                text_renderer.draw_text_truncated(
                    buf,
                    "Pinned \u{00B7} Enter to save, Auto to reset",
                    x + 157.0,
                    y + 129.0,
                    8.5,
                    202.0,
                    palette.muted_fg,
                    false,
                );
            } else {
                text_renderer.draw_text_truncated(
                    buf,
                    "e.g. Tokyo, Seoul, or Bandung, ID",
                    x + 157.0,
                    y + 129.0,
                    8.5,
                    202.0,
                    palette.muted_fg,
                    false,
                );
            }
            return;
        }

        let col_w = 106.0;
        let col_gap = 8.0;
        let row_h = 36.0;
        let row1_y = y + 60.0;
        let row2_y = y + 102.0;

        // Pill 1: High / Low
        let p1_x = grid_x;
        let p1_y = row1_y;
        draw_rounded_rect(buf, p1_x, p1_y, col_w, row_h, 8.0, glass_card_bg);
        draw_rounded_rect_stroke(buf, p1_x, p1_y, col_w, row_h, 8.0, 1.0, glass_card_border);
        text_renderer.draw_text(
            buf,
            "RANGE",
            p1_x + 10.0,
            p1_y + 12.0,
            8.5,
            palette.muted_fg,
            true,
        );
        let hl_str = if !state.weather.is_loaded {
            "-- / --".to_string()
        } else {
            format!(
                "{:.0}° / {:.0}°",
                state.weather.temp_max.round(),
                state.weather.temp_min.round()
            )
        };
        text_renderer.draw_text(
            buf,
            &hl_str,
            p1_x + 10.0,
            p1_y + 26.0,
            11.0,
            palette.primary_fg,
            true,
        );

        // Pill 2: Feels Like
        let p2_x = grid_x + col_w + col_gap;
        let p2_y = row1_y;
        draw_rounded_rect(buf, p2_x, p2_y, col_w, row_h, 8.0, glass_card_bg);
        draw_rounded_rect_stroke(buf, p2_x, p2_y, col_w, row_h, 8.0, 1.0, glass_card_border);
        text_renderer.draw_text(
            buf,
            "FEELS LIKE",
            p2_x + 10.0,
            p2_y + 12.0,
            8.5,
            palette.muted_fg,
            true,
        );
        let feels_str = if !state.weather.is_loaded {
            "--".to_string()
        } else {
            format!("{:.0}°C", state.weather.apparent_temperature.round())
        };
        text_renderer.draw_text(
            buf,
            &feels_str,
            p2_x + 10.0,
            p2_y + 26.0,
            11.0,
            palette.primary_fg,
            true,
        );

        // Pill 3: Humidity
        let p3_x = grid_x;
        let p3_y = row2_y;
        draw_rounded_rect(buf, p3_x, p3_y, col_w, row_h, 8.0, glass_card_bg);
        draw_rounded_rect_stroke(buf, p3_x, p3_y, col_w, row_h, 8.0, 1.0, glass_card_border);
        text_renderer.draw_text(
            buf,
            "HUMIDITY",
            p3_x + 10.0,
            p3_y + 12.0,
            8.5,
            palette.muted_fg,
            true,
        );
        let hum_str = if !state.weather.is_loaded {
            "--%".to_string()
        } else {
            format!("{}%", state.weather.relative_humidity)
        };
        text_renderer.draw_text(
            buf,
            &hum_str,
            p3_x + 10.0,
            p3_y + 26.0,
            11.0,
            palette.primary_fg,
            true,
        );

        // Pill 4: Wind Speed
        let p4_x = grid_x + col_w + col_gap;
        let p4_y = row2_y;
        draw_rounded_rect(buf, p4_x, p4_y, col_w, row_h, 8.0, glass_card_bg);
        draw_rounded_rect_stroke(buf, p4_x, p4_y, col_w, row_h, 8.0, 1.0, glass_card_border);
        text_renderer.draw_text(
            buf,
            "WIND",
            p4_x + 10.0,
            p4_y + 12.0,
            8.5,
            palette.muted_fg,
            true,
        );
        let wind_str = if !state.weather.is_loaded {
            "--".to_string()
        } else {
            format!("{:.1} km/h", state.weather.wind_speed)
        };
        text_renderer.draw_text(
            buf,
            &wind_str,
            p4_x + 10.0,
            p4_y + 26.0,
            11.0,
            palette.primary_fg,
            true,
        );
    }
}
