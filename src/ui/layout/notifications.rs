//! Transient toast notifications and floating sub-notification pills.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_charging(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        percent: u32,
        is_charging: bool,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;

        let bat_cx = x + 24.0;
        draw_battery_circle_ring_adaptive(
            buf,
            bat_cx,
            cy,
            10.0,
            percent,
            is_charging,
            false,
            opacity,
            is_light,
        );

        let title = if is_charging { "Charging" } else { "Battery" };
        let subtitle = if is_charging {
            "Charger connected"
        } else {
            "Charger disconnected"
        };

        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let subtitle_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.85 * opacity)
        };

        text_renderer.draw_text(buf, title, x + 46.0, cy - 1.0, 13.5, title_color, true);
        text_renderer.draw_text(
            buf,
            subtitle,
            x + 46.0,
            cy + 13.0,
            10.5,
            subtitle_color,
            false,
        );

        let pct_str = format!("{}%", percent);
        text_renderer.draw_text(
            buf,
            &pct_str,
            x + w - 58.0,
            cy + 7.0,
            17.0,
            title_color,
            true,
        );
    }

    /// Notification 5: Display Brightness
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_brightness(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        level: u32,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;

        let fg_color = if is_light {
            Color::rgba(15, 23, 42, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        // Left Sun Icon
        draw_sun_icon(buf, x + 24.0, cy, 8.5, fg_color);

        // Center: Progress Bar
        let bar_x = x + 44.0;
        let bar_w = w - 100.0;
        let progress = (level as f32 / 100.0).clamp(0.0, 1.0);
        let bar_bg = if is_light {
            Color::rgba(0, 0, 0, 0.12 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.16 * opacity)
        };
        draw_progress_bar(buf, bar_x, cy - 3.5, bar_w, 7.0, progress, bar_bg, fg_color);

        // Right: Percentage
        let pct_str = format!("{}%", level);
        text_renderer.draw_text(
            buf,
            &pct_str,
            bar_x + bar_w + 10.0,
            cy + 5.0,
            12.0,
            fg_color,
            true,
        );
    }

    /// Notification 6: Windows Toast Notification Banner
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_banner(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        app_name: &str,
        title: &str,
        message: &str,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;

        // Register clickable banner target: open screenshot markup editor for Snipping Tool,
        // or activate and bring regular application windows to foreground.
        let action = if app_name == "Update" {
            ClickAction::InstallAvailableUpdate
        } else if is_screenshot_app(app_name) {
            ClickAction::OpenLatestScreenshotMarkup
        } else {
            ClickAction::ActivateApp {
                app_name: app_name.to_string(),
            }
        };
        self.click_targets.push((Rect { x, y, w, h }, action));

        let badge_bg = if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.12 * opacity)
        };
        let bell_color = if is_light {
            Color::rgba(15, 23, 42, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        // Left Bell Icon in pill badge
        draw_rounded_rect(buf, x + 14.0, cy - 14.0, 28.0, 28.0, 8.0, badge_bg);
        draw_bell_icon(buf, x + 28.0, cy, 14.0, bell_color);

        // App Tag + Title
        let content_x = x + 50.0;
        let max_content_w = w - 62.0;

        // Top line: App Name pill / label + Bold Title
        let app_label = if app_name.is_empty() {
            "Notification"
        } else {
            app_name
        };
        let app_color = if is_light {
            Color::rgba(2, 132, 199, 0.98 * opacity)
        } else {
            Color::rgba(56, 189, 248, 0.98 * opacity)
        };
        text_renderer.draw_text_truncated(
            buf,
            app_label,
            content_x,
            cy - 3.0,
            10.5,
            75.0,
            app_color,
            true,
        );

        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let app_w = text_renderer
            .measure_text(app_label, 10.5, true)
            .0
            .min(75.0);
        let title_x = content_x + app_w + 8.0;
        let title_max_w = (max_content_w - (title_x - content_x)).max(40.0);
        text_renderer.draw_text_truncated(
            buf,
            title,
            title_x,
            cy - 2.0,
            12.0,
            title_max_w,
            title_color,
            true,
        );

        // Bottom line: Message preview
        let msg_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(203, 213, 225, 0.85 * opacity)
        };
        text_renderer.draw_text_truncated(
            buf,
            message,
            content_x,
            cy + 13.0,
            10.5,
            max_content_w,
            msg_color,
            false,
        );
    }

    /// Liquid Glass in-Island Updater Card (Available / Downloading / Verifying / Installing / Failed)
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_headphones(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        name: &str,
        battery: u32,
        connected: bool,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;

        let bt_cx = x + 24.0;
        let outer_circle_color = if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else if connected {
            Color::rgba(30, 41, 59, 0.8 * opacity)
        } else {
            Color::rgba(45, 25, 25, 0.85 * opacity)
        };
        let dot_color = if connected {
            if is_light {
                Color::rgba(2, 132, 199, 0.98 * opacity)
            } else {
                Color::rgba(56, 189, 248, 0.95 * opacity)
            }
        } else {
            Color::rgba(248, 113, 113, 0.95 * opacity)
        };

        crate::render::draw_circle(buf, bt_cx, cy, 10.0, outer_circle_color);
        crate::render::draw_circle(buf, bt_cx, cy, 3.5, dot_color);

        let disp_name = if name.is_empty() {
            "Headphones"
        } else {
            // Strip technical driver suffixes like " (Realtek High Definition Audio)" if redundant
            if name.starts_with("Headphones (") {
                "Headphones"
            } else if name.starts_with("Speakers/Headphones (") {
                "Wired Headphones"
            } else {
                name
            }
        };

        let sub_str = if connected {
            if battery > 0 {
                format!("Connected · {}%", battery)
            } else {
                "Connected".to_string()
            }
        } else {
            "Disconnected".to_string()
        };

        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let sub_color = if !connected {
            Color::rgba(248, 113, 113, 0.90 * opacity)
        } else if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.85 * opacity)
        };

        text_renderer.draw_text(buf, disp_name, x + 46.0, cy - 1.0, 13.0, title_color, true);
        text_renderer.draw_text(buf, &sub_str, x + 46.0, cy + 13.0, 10.5, sub_color, false);

        draw_headphones_badge(buf, x + w - 28.0, cy, 14.0, opacity);
    }

    /// Notification 3: Volume
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_volume(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        level: u32,
        muted: bool,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;
        let fg_color = if is_light {
            Color::rgba(15, 23, 42, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };
        let show_muted_icon = muted || level == 0;
        let spk_color = if show_muted_icon {
            Color::rgba(239, 68, 68, 0.95 * opacity)
        } else {
            fg_color
        };
        draw_speaker_icon(buf, x + 16.0, cy - 8.0, 16.0, show_muted_icon, spk_color);

        let bar_x = x + 44.0;
        let bar_w = w - 100.0;
        let prog = if muted { 0.0 } else { level as f32 / 100.0 };
        let bar_bg = if is_light {
            Color::rgba(0, 0, 0, 0.12 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.16 * opacity)
        };
        draw_progress_bar(buf, bar_x, cy - 3.5, bar_w, 7.0, prog, bar_bg, fg_color);

        let text = if muted {
            "Mute".to_string()
        } else {
            format!("{}%", level)
        };
        text_renderer.draw_text(
            buf,
            &text,
            bar_x + bar_w + 10.0,
            cy + 5.0,
            12.0,
            fg_color,
            true,
        );
    }

    /// Notification 4: Caps Lock
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_caps_lock(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        _w: f32,
        h: f32,
        enabled: bool,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;
        let badge_bg = if enabled {
            Color::rgba(34, 197, 94, 0.3 * opacity)
        } else if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.12 * opacity)
        };
        let letter_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        draw_rounded_rect(buf, x + 16.0, cy - 11.0, 22.0, 22.0, 6.0, badge_bg);
        text_renderer.draw_text(buf, "A", x + 23.0, cy + 6.0, 13.0, letter_color, true);

        let status = if enabled {
            "Caps Lock ON"
        } else {
            "Caps Lock OFF"
        };
        let color = if enabled {
            if is_light {
                Color::rgba(22, 163, 74, 0.98 * opacity)
            } else {
                Color::rgba(34, 197, 94, 0.98 * opacity)
            }
        } else if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.85 * opacity)
        };
        text_renderer.draw_text(buf, status, x + 48.0, cy + 5.0, 12.5, color, true);
    }

    /// Notification 5: Color Picked Eyedropper Toast
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_color_picked(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hex: &str,
        rgb: &str,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;
        let color = if hex.starts_with('#') && hex.len() == 7 {
            let r = u8::from_str_radix(&hex[1..3], 16).unwrap_or(255);
            let g = u8::from_str_radix(&hex[3..5], 16).unwrap_or(255);
            let b = u8::from_str_radix(&hex[5..7], 16).unwrap_or(255);
            Color::rgba(r, g, b, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };

        // Left Color Swatch Circle with outer border ring drawn behind fill
        let swatch_border = if is_light {
            Color::rgba(0, 0, 0, 0.25 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.4 * opacity)
        };
        draw_circle(buf, x + 24.0, cy, 10.0, swatch_border);
        draw_circle(buf, x + 24.0, cy, 9.0, color);

        // Center: Hex code
        let hex_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        text_renderer.draw_text(buf, hex, x + 44.0, cy - 1.0, 13.5, hex_color, true);

        // Subtitle: Copied to clipboard
        let subtitle_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.90 * opacity)
        };
        text_renderer.draw_text(
            buf,
            "Copied to clipboard",
            x + 44.0,
            cy + 13.0,
            10.0,
            subtitle_color,
            false,
        );

        // Right: RGB values
        let rgb_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(203, 213, 225, 0.85 * opacity)
        };
        let (rgb_w, _) = text_renderer.measure_text(rgb, 10.5, false);
        text_renderer.draw_text(
            buf,
            rgb,
            x + w - 16.0 - rgb_w,
            cy + 4.5,
            10.5,
            rgb_color,
            false,
        );
    }

    /// Notification 6: Privacy Alert (Camera / Mic In-Use)
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_privacy_alert(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        is_camera: bool,
        app_name: &str,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;
        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let app_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.90 * opacity)
        };

        if is_camera {
            let icon_color = if is_light {
                Color::rgba(22, 163, 74, 0.98 * opacity)
            } else {
                Color::rgba(34, 197, 94, 0.98 * opacity)
            };
            draw_camera_icon(buf, x + 24.0, cy, 18.0, icon_color);
            text_renderer.draw_text(
                buf,
                "Camera in use",
                x + 44.0,
                cy - 1.0,
                12.5,
                title_color,
                true,
            );
            text_renderer.draw_text(buf, app_name, x + 44.0, cy + 13.0, 10.5, app_color, false);
        } else {
            let icon_color = if is_light {
                Color::rgba(234, 88, 12, 0.98 * opacity)
            } else {
                Color::rgba(249, 115, 22, 0.98 * opacity)
            };
            draw_microphone_icon(buf, x + 24.0, cy, 18.0, false, icon_color);
            text_renderer.draw_text(
                buf,
                "Microphone in use",
                x + 44.0,
                cy - 1.0,
                12.5,
                title_color,
                true,
            );
            text_renderer.draw_text(buf, app_name, x + 44.0, cy + 13.0, 10.5, app_color, false);

            // Right Quick Mute Pill
            let mute_w = 56.0;
            let mute_h = 24.0;
            let mute_x = x + w - 16.0 - mute_w;
            let mute_rect = Rect {
                x: mute_x,
                y: cy - mute_h * 0.5,
                w: mute_w,
                h: mute_h,
            };
            let mute_bg = if is_light {
                Color::rgba(239, 68, 68, 0.16 * opacity)
            } else {
                Color::rgba(239, 68, 68, 0.28 * opacity)
            };
            let mute_text = if is_light {
                Color::rgba(220, 38, 38, 0.98 * opacity)
            } else {
                Color::rgba(255, 255, 255, 0.98 * opacity)
            };
            draw_rounded_rect(
                buf,
                mute_x,
                cy - mute_h * 0.5,
                mute_w,
                mute_h,
                12.0,
                mute_bg,
            );
            text_renderer.draw_text(buf, "Mute", mute_x + 14.0, cy + 4.5, 11.0, mute_text, true);
            self.click_targets
                .push((mute_rect, ClickAction::ToggleMicMute));
        }
    }

    /// Notification 7: Timer Completed
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_timer_completed(
        &self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        _w: f32,
        h: f32,
        message: &str,
        opacity: f32,
        is_light: bool,
    ) {
        let cy = y + h * 0.5;
        let icon_color = if is_light {
            Color::rgba(217, 119, 6, 0.98 * opacity)
        } else {
            Color::rgba(251, 191, 36, 0.98 * opacity)
        };
        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        let msg_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(148, 163, 184, 0.90 * opacity)
        };
        draw_timer_icon(buf, x + 24.0, cy, 18.0, icon_color);
        text_renderer.draw_text(
            buf,
            "Focus Session Complete",
            x + 44.0,
            cy - 1.0,
            12.5,
            title_color,
            true,
        );
        text_renderer.draw_text(buf, message, x + 44.0, cy + 13.0, 10.5, msg_color, false);
    }

    /// Notification: Smart Clipboard Pulse Toast
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_clipboard_copied(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        preview: &str,
        item_count: usize,
        kind: ClipboardKind,
        opacity: f32,
        is_light: bool,
    ) {
        if matches!(kind, ClipboardKind::Screenshot) {
            self.click_targets
                .push((Rect { x, y, w, h }, ClickAction::OpenLatestScreenshotMarkup));
        }

        let cy = y + h * 0.5;

        // Left Icon badge in sleek frosted glass container
        let badge_bg = if is_light {
            Color::rgba(0, 0, 0, 0.08 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.10 * opacity)
        };
        let badge_stroke = if is_light {
            Color::rgba(0, 0, 0, 0.12 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.15 * opacity)
        };
        draw_rounded_rect(buf, x + 14.0, cy - 13.0, 26.0, 26.0, 7.0, badge_bg);
        draw_rounded_rect_stroke(
            buf,
            x + 14.0,
            cy - 13.0,
            26.0,
            26.0,
            7.0,
            0.75,
            badge_stroke,
        );

        let icon_color = if is_light {
            Color::rgba(15, 23, 42, 0.95 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * opacity)
        };

        let title = match kind {
            ClipboardKind::Screenshot => {
                draw_snip_icon(buf, x + 27.0, cy, 15.0, icon_color);
                "Screenshot Saved to Shelf".to_string()
            }
            ClipboardKind::File => {
                draw_file_icon(buf, x + 19.5, cy - 8.0, 16.0, icon_color);
                if item_count > 1 {
                    format!("Copied {} files", item_count)
                } else {
                    "File Copied".to_string()
                }
            }
            ClipboardKind::Text => {
                draw_clipboard_icon(buf, x + 27.0, cy, 15.0, icon_color);
                "Copied to Clipboard".to_string()
            }
        };

        let title_color = if is_light {
            Color::rgba(15, 23, 42, 0.98 * opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * opacity)
        };
        text_renderer.draw_text(buf, &title, x + 48.0, cy - 1.0, 12.0, title_color, true);

        // Subtitle: Preview of text or filename (clean truncated single-line)
        let display_preview = if preview.chars().count() > 36 {
            let mut s = preview.chars().take(34).collect::<String>();
            s.push_str("...");
            s
        } else {
            preview.to_string()
        };

        let subtitle_color = if is_light {
            Color::rgba(71, 85, 105, 0.90 * opacity)
        } else {
            Color::rgba(200, 205, 215, 0.75 * opacity)
        };
        text_renderer.draw_text(
            buf,
            &display_preview,
            x + 48.0,
            cy + 13.0,
            10.5,
            subtitle_color,
            false,
        );
    }

    /// Floating pill sub-notification displayed underneath expanded island when user is interacting
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_sub_notification(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        target_y: f32,
        sub: &crate::ui::state::SubNotification,
        progress: f32,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        theme_progress: f32,
        backdrop: Option<&BackdropBlur>,
    ) {
        let Some((sub_x, sub_y, sub_w, sub_h, sub_r, sub_opacity)) =
            Self::compute_sub_notification_rect(
                buf.logical_width(),
                target_y,
                sub,
                progress,
                opacity,
            )
        else {
            return;
        };
        let p = progress.clamp(0.0, 1.05);

        // Draw Liquid Glass Pill underneath
        if self.use_gpu_backdrop {
            draw_floating_pill_liquid_glass_gpu_overlay(
                buf,
                sub_x,
                sub_y,
                sub_w,
                sub_h,
                sub_r,
                sub_opacity,
                theme_progress,
            );
        } else if let Some(bd) = backdrop {
            draw_floating_pill_liquid_glass_with_backdrop(
                buf,
                sub_x,
                sub_y,
                sub_w,
                sub_h,
                sub_r,
                sub_opacity,
                theme_progress,
                bd,
            );
        } else {
            draw_floating_pill_liquid_glass_interpolated(
                buf,
                sub_x,
                sub_y,
                sub_w,
                sub_h,
                sub_r,
                sub_opacity,
                theme_progress,
            );
        }

        let cy = sub_y + sub_h * 0.5;
        let pill_rect = Rect {
            x: sub_x,
            y: sub_y,
            w: sub_w,
            h: sub_h,
        };
        let is_hover = cursor_pos
            .map(|(mx, my)| pill_rect.contains(mx, my))
            .unwrap_or(false);
        let sub_lum = backdrop
            .map(|bd| bd.get_region_luminance(sub_x, sub_y, sub_w, sub_h))
            .unwrap_or(0.0);
        let is_sub_light = if backdrop.is_some() {
            sub_lum > 135.0
        } else {
            theme_progress < 0.5
        };

        let badge_bg = if is_sub_light {
            if is_hover {
                Color::rgba(0, 0, 0, 0.12 * sub_opacity)
            } else {
                Color::rgba(0, 0, 0, 0.06 * sub_opacity)
            }
        } else {
            if is_hover {
                Color::rgba(255, 255, 255, 0.22 * sub_opacity)
            } else {
                Color::rgba(255, 255, 255, 0.12 * sub_opacity)
            }
        };

        let sub_icon_color = if is_sub_light {
            Color::rgba(15, 23, 42, 0.95 * sub_opacity)
        } else {
            Color::rgba(255, 255, 255, 0.95 * sub_opacity)
        };

        let sub_title_color = if is_sub_light {
            Color::rgba(15, 23, 42, 0.98 * sub_opacity)
        } else {
            Color::rgba(255, 255, 255, 0.98 * sub_opacity)
        };

        let sub_message_color = if is_sub_light {
            Color::rgba(71, 85, 105, 0.90 * sub_opacity)
        } else {
            Color::rgba(203, 213, 225, 0.88 * sub_opacity)
        };

        match &sub.kind {
            NotificationKind::Banner {
                app_name,
                title,
                message,
            } => {
                draw_circle(buf, sub_x + 24.0, cy, 13.0, badge_bg);
                draw_bell_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);

                let content_x = sub_x + 46.0;
                let app_label = if app_name.is_empty() {
                    "Notification"
                } else {
                    app_name.as_str()
                };
                let app_color = if is_sub_light {
                    Color::rgba(2, 132, 199, 0.98 * sub_opacity)
                } else {
                    Color::rgba(56, 189, 248, 0.98 * sub_opacity)
                };
                text_renderer.draw_text_truncated(
                    buf,
                    app_label,
                    content_x,
                    cy - 3.0,
                    9.5,
                    70.0,
                    app_color,
                    true,
                );

                let title_x = content_x + (app_label.len() as f32 * 6.2).min(70.0) + 8.0;
                let title_max_w = (sub_w - 60.0 - (title_x - sub_x)).max(40.0);
                text_renderer.draw_text_truncated(
                    buf,
                    title,
                    title_x,
                    cy - 3.0,
                    11.0,
                    title_max_w,
                    sub_title_color,
                    true,
                );

                text_renderer.draw_text_truncated(
                    buf,
                    message,
                    content_x,
                    cy + 12.0,
                    9.5,
                    sub_w - 60.0,
                    sub_message_color,
                    false,
                );

                if p > 0.4 && !sub.is_dismissing {
                    let action = if app_name == "Update" {
                        ClickAction::InstallAvailableUpdate
                    } else if is_screenshot_app(app_name) {
                        ClickAction::OpenLatestScreenshotMarkup
                    } else {
                        ClickAction::ActivateApp {
                            app_name: app_name.clone(),
                        }
                    };
                    self.click_targets.push((pill_rect, action));
                }
            }
            NotificationKind::PrivacyAlert {
                is_camera,
                app_name,
            } => {
                draw_circle(buf, sub_x + 24.0, cy, 13.0, badge_bg);
                if *is_camera {
                    draw_camera_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);
                } else {
                    draw_microphone_icon(buf, sub_x + 24.0, cy, 12.0, false, sub_icon_color);
                }

                let content_x = sub_x + 46.0;
                let priv_tag_color = if is_sub_light {
                    Color::rgba(225, 29, 72, 0.98 * sub_opacity)
                } else {
                    Color::rgba(244, 63, 94, 0.98 * sub_opacity)
                };
                text_renderer.draw_text_truncated(
                    buf,
                    "Privacy Alert",
                    content_x,
                    cy - 3.0,
                    10.5,
                    90.0,
                    priv_tag_color,
                    true,
                );
                let desc = format!(
                    "{} is using your {}",
                    app_name,
                    if *is_camera { "Camera" } else { "Microphone" }
                );
                text_renderer.draw_text_truncated(
                    buf,
                    &desc,
                    content_x,
                    cy + 12.0,
                    9.5,
                    sub_w - 60.0,
                    sub_message_color,
                    false,
                );

                if p > 0.4 && !sub.is_dismissing && !is_screenshot_app(app_name) {
                    self.click_targets.push((
                        pill_rect,
                        ClickAction::ActivateApp {
                            app_name: app_name.clone(),
                        },
                    ));
                }
            }
            NotificationKind::TimerCompleted { message } => {
                draw_circle(buf, sub_x + 24.0, cy, 13.0, badge_bg);
                draw_timer_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);
                let content_x = sub_x + 46.0;
                let timer_tag_color = if is_sub_light {
                    Color::rgba(22, 163, 74, 0.98 * sub_opacity)
                } else {
                    Color::rgba(34, 197, 94, 0.98 * sub_opacity)
                };
                text_renderer.draw_text_truncated(
                    buf,
                    "Focus Timer",
                    content_x,
                    cy - 3.0,
                    10.5,
                    90.0,
                    timer_tag_color,
                    true,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    message,
                    content_x,
                    cy + 12.0,
                    9.5,
                    sub_w - 60.0,
                    sub_message_color,
                    false,
                );
            }
            NotificationKind::ClipboardCopied {
                preview,
                item_count,
                kind,
            } => {
                draw_circle(buf, sub_x + 24.0, cy, 13.0, badge_bg);
                let tag = match kind {
                    ClipboardKind::Screenshot => {
                        draw_snip_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);
                        "Screenshot -> Shelf".to_string()
                    }
                    ClipboardKind::File => {
                        draw_file_icon(buf, sub_x + 19.0, cy - 6.0, 12.0, sub_icon_color);
                        if *item_count == 1 {
                            "Copied (1 file)".to_string()
                        } else {
                            format!("Copied ({} files)", item_count)
                        }
                    }
                    ClipboardKind::Text => {
                        draw_clipboard_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);
                        "Copied to Clipboard".to_string()
                    }
                };
                let content_x = sub_x + 46.0;
                let tag_color = if is_sub_light {
                    Color::rgba(2, 132, 199, 0.98 * sub_opacity)
                } else {
                    Color::rgba(56, 189, 248, 0.98 * sub_opacity)
                };
                text_renderer.draw_text_truncated(
                    buf,
                    &tag,
                    content_x,
                    cy - 3.0,
                    10.0,
                    130.0,
                    tag_color,
                    true,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    preview,
                    content_x,
                    cy + 12.0,
                    9.5,
                    sub_w - 60.0,
                    sub_message_color,
                    false,
                );

                if p > 0.4 && !sub.is_dismissing && matches!(kind, ClipboardKind::Screenshot) {
                    self.click_targets
                        .push((pill_rect, ClickAction::OpenLatestScreenshotMarkup));
                }
            }
            _ => {
                draw_circle(buf, sub_x + 24.0, cy, 13.0, badge_bg);
                draw_bell_icon(buf, sub_x + 24.0, cy, 12.0, sub_icon_color);
                text_renderer.draw_text(
                    buf,
                    "Notification",
                    sub_x + 46.0,
                    cy + 4.0,
                    11.0,
                    sub_title_color,
                    true,
                );
            }
        }
    }
}
