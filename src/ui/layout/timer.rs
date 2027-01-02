//! Focus Timer and Stopwatch card layout.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_timer(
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

        // Top Header Row (y: 18.0) - Consistent with Shelf and TodoList
        let cy = y + 18.0;
        text_renderer.draw_text(
            buf,
            "Focus",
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

        // Nav Arrow: < back to Tools
        let prev_btn_rect = Rect {
            x: x + 10.0,
            y: y + 78.0,
            w: 22.0,
            h: 24.0,
        };
        let prev_hover = cursor_pos
            .map(|(px, py)| prev_btn_rect.contains(px, py))
            .unwrap_or(false);
        draw_nav_arrow_button_ex(
            buf,
            x + 20.0,
            y + 90.0,
            10.5,
            false,
            prev_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((prev_btn_rect, ClickAction::PrevPage));

        // Nav Arrow: > forward to Assistant (Groq AI)
        let next_btn_rect = Rect {
            x: x + w - 32.0,
            y: y + 78.0,
            w: 22.0,
            h: 24.0,
        };
        let next_hover = cursor_pos
            .map(|(px, py)| next_btn_rect.contains(px, py))
            .unwrap_or(false);
        draw_nav_arrow_button_ex(
            buf,
            x + w - 21.0,
            y + 90.0,
            10.5,
            true,
            next_hover,
            opacity,
            is_light,
        );
        self.click_targets
            .push((next_btn_rect, ClickAction::NextPage));

        // Mode Selectors Pills (y: 58.0)
        let modes = [
            ("Focus", crate::system::timer::TimerMode::Focus, 52.0),
            ("Break", crate::system::timer::TimerMode::ShortBreak, 50.0),
            (
                "Stopwatch",
                crate::system::timer::TimerMode::Stopwatch,
                74.0,
            ),
        ];
        let mut pill_x = x + 30.0;
        let pill_y = y + 58.0;
        let pill_h = 20.0;

        for (label, mode, pill_w) in modes {
            let is_selected = state.focus_timer.mode == mode;
            let p_rect = Rect {
                x: pill_x,
                y: pill_y,
                w: pill_w,
                h: pill_h,
            };
            let p_hover = cursor_pos
                .map(|(px, py)| p_rect.contains(px, py))
                .unwrap_or(false);

            let bg = if is_selected {
                palette.btn_active_bg
            } else if p_hover {
                palette.btn_hover_bg
            } else {
                palette.btn_bg
            };
            draw_rounded_rect(buf, pill_x, pill_y, pill_w, pill_h, 10.0, bg);

            let text_color = if is_selected {
                palette.primary_fg
            } else {
                palette.secondary_fg
            };
            let (tw, _) = text_renderer.measure_text(label, 10.5, is_selected);
            text_renderer.draw_text(
                buf,
                label,
                pill_x + (pill_w - tw) * 0.5,
                pill_y + 14.0,
                10.5,
                text_color,
                is_selected,
            );

            self.click_targets
                .push((p_rect, ClickAction::SetTimerMode(mode)));
            pill_x += pill_w + 6.0;
        }

        // Center Area: Large Time Display (y: 110.0 baseline, clear 9.6px gap below pills)
        let (time_str, sub_time) = state.focus_timer.formatted_time();
        text_renderer.draw_text(
            buf,
            &time_str,
            x + 32.0,
            y + 110.0,
            28.0,
            palette.primary_fg,
            true,
        );
        if !sub_time.is_empty() {
            let (tw, _) = text_renderer.measure_text(&time_str, 28.0, true);
            text_renderer.draw_text(
                buf,
                &sub_time,
                x + 34.0 + tw,
                y + 110.0,
                14.0,
                palette.secondary_fg,
                true,
            );
        }

        // Subtitle / Status text
        let status_text = if state.focus_timer.is_running {
            if state.focus_timer.mode == crate::system::timer::TimerMode::Stopwatch {
                "Stopwatch recording elapsed time".to_string()
            } else {
                format!(
                    "Session #{} in progress",
                    state.focus_timer.sessions_completed + 1
                )
            }
        } else {
            if state.focus_timer.mode == crate::system::timer::TimerMode::Stopwatch {
                "Ready to track time".to_string()
            } else {
                format!("{} • Ready to focus", state.focus_timer.mode.display_name())
            }
        };
        text_renderer.draw_text(
            buf,
            &status_text,
            x + 34.0,
            y + 126.0,
            10.0,
            palette.muted_fg,
            false,
        );

        // Circular Progress Ring Meter on Right (center: x + w - 68.0, y: 104.0, radius: 20.0)
        let ring_cx = x + w - 68.0;
        let ring_cy = y + 104.0;
        let ring_r = 20.0;
        let prog = state.focus_timer.progress();

        // Background ring
        let s = buf.scale;
        let phys_cx = ring_cx * s;
        let phys_cy = ring_cy * s;
        let phys_r = ring_r * s;
        let half_w = 1.2 * s;
        let r_min_x = (phys_cx - phys_r - 2.0 * s).floor().max(0.0) as usize;
        let r_max_x = (phys_cx + phys_r + 2.0 * s)
            .ceil()
            .min(buf.width as f32 - 1.0) as usize;
        let r_min_y = (phys_cy - phys_r - 2.0 * s).floor().max(0.0) as usize;
        let r_max_y = (phys_cy + phys_r + 2.0 * s)
            .ceil()
            .min(buf.height as f32 - 1.0) as usize;
        let (ring_r_ch, ring_g_ch, ring_b_ch) = if is_light {
            (15, 23, 42)
        } else {
            (255, 255, 255)
        };
        for py in r_min_y..=r_max_y {
            for px in r_min_x..=r_max_x {
                let d =
                    ((px as f32 + 0.5 - phys_cx).hypot(py as f32 + 0.5 - phys_cy) - phys_r).abs();
                if d < half_w {
                    let cov = ((half_w - d) / s).clamp(0.0, 1.2);
                    buf.blend_pixel(
                        px,
                        py,
                        ring_r_ch,
                        ring_g_ch,
                        ring_b_ch,
                        cov * 0.16 * opacity,
                    );
                }
            }
        }
        // Active progress arc
        if prog > 0.005 {
            let steps = (prog * 60.0).ceil() as usize;
            let arc_color = if is_light {
                Color::rgba(15, 23, 42, 0.95 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.95 * opacity)
            };
            for i in 0..=steps {
                let t = i as f32 / 60.0;
                let angle = -0.5 * std::f32::consts::PI + t * 2.0 * std::f32::consts::PI;
                let px = ring_cx + angle.cos() * ring_r;
                let py = ring_cy + angle.sin() * ring_r;
                draw_circle(buf, px, py, 1.4, arc_color);
            }
        }
        // Center icon
        draw_timer_icon(buf, ring_cx, ring_cy, 14.0, palette.primary_fg);

        // Bottom Controls Row (ctrl_y: 148.0)
        let ctrl_y = y + 148.0;

        // [-5m] and [+5m]
        if state.focus_timer.mode != crate::system::timer::TimerMode::Stopwatch {
            let m5_rect = Rect {
                x: x + 30.0,
                y: ctrl_y - 10.0,
                w: 32.0,
                h: 20.0,
            };
            let m5_hover = cursor_pos
                .map(|(px, py)| m5_rect.contains(px, py))
                .unwrap_or(false);
            let m5_bg = if m5_hover {
                palette.btn_hover_bg
            } else {
                palette.btn_bg
            };
            draw_rounded_rect(buf, m5_rect.x, m5_rect.y, m5_rect.w, m5_rect.h, 10.0, m5_bg);
            text_renderer.draw_text(
                buf,
                "-5m",
                m5_rect.x + 5.0,
                ctrl_y + 4.0,
                10.5,
                palette.secondary_fg,
                false,
            );
            self.click_targets
                .push((m5_rect, ClickAction::AdjustTimerMins(-5)));

            let p5_rect = Rect {
                x: x + 68.0,
                y: ctrl_y - 10.0,
                w: 32.0,
                h: 20.0,
            };
            let p5_hover = cursor_pos
                .map(|(px, py)| p5_rect.contains(px, py))
                .unwrap_or(false);
            let p5_bg = if p5_hover {
                palette.btn_hover_bg
            } else {
                palette.btn_bg
            };
            draw_rounded_rect(buf, p5_rect.x, p5_rect.y, p5_rect.w, p5_rect.h, 10.0, p5_bg);
            text_renderer.draw_text(
                buf,
                "+5m",
                p5_rect.x + 5.0,
                ctrl_y + 4.0,
                10.5,
                palette.secondary_fg,
                false,
            );
            self.click_targets
                .push((p5_rect, ClickAction::AdjustTimerMins(5)));
        }

        // Center: Start / Pause Action Button
        let play_w = 78.0;
        let play_h = 20.0;
        let play_x = x + 110.0;
        let play_rect = Rect {
            x: play_x,
            y: ctrl_y - 10.0,
            w: play_w,
            h: play_h,
        };
        let play_hover = cursor_pos
            .map(|(px, py)| play_rect.contains(px, py))
            .unwrap_or(false);
        let play_bg = if state.focus_timer.is_running {
            if play_hover {
                palette.btn_hover_bg
            } else {
                palette.btn_bg
            }
        } else {
            if play_hover {
                palette.btn_active_bg
            } else {
                if is_light {
                    Color::rgba(0, 0, 0, 0.16 * opacity)
                } else {
                    Color::rgba(255, 255, 255, 0.24 * opacity)
                }
            }
        };
        draw_rounded_rect(buf, play_rect.x, play_rect.y, play_w, play_h, 10.0, play_bg);
        let play_text = if state.focus_timer.is_running {
            "Pause"
        } else {
            "Start"
        };
        let (pt_w, _) = text_renderer.measure_text(play_text, 11.0, true);
        text_renderer.draw_text(
            buf,
            play_text,
            play_x + (play_w - pt_w) * 0.5,
            ctrl_y + 4.0,
            11.0,
            palette.primary_fg,
            true,
        );
        self.click_targets
            .push((play_rect, ClickAction::ToggleTimer));

        // Reset Button
        let rst_w = 54.0;
        let rst_x = play_x + play_w + 8.0;
        let rst_rect = Rect {
            x: rst_x,
            y: ctrl_y - 10.0,
            w: rst_w,
            h: play_h,
        };
        let rst_hover = cursor_pos
            .map(|(px, py)| rst_rect.contains(px, py))
            .unwrap_or(false);
        let rst_bg = if rst_hover {
            palette.btn_hover_bg
        } else {
            palette.btn_bg
        };
        draw_rounded_rect(buf, rst_rect.x, rst_rect.y, rst_w, play_h, 10.0, rst_bg);
        text_renderer.draw_text(
            buf,
            "Reset",
            rst_x + 12.0,
            ctrl_y + 4.0,
            10.5,
            palette.secondary_fg,
            false,
        );
        self.click_targets.push((rst_rect, ClickAction::ResetTimer));
    }
}
