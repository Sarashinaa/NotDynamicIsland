//! In-Island Liquid Glass self-updater card layout.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_update_card(
        &mut self,
        buf: &mut PixelBuffer,
        text_renderer: &TextRenderer,
        x: f32,
        y: f32,
        w: f32,
        _h: f32,
        card: &UpdateCardState,
        smooth_progress: f32,
        opacity: f32,
        cursor_pos: Option<(f32, f32)>,
        is_light: bool,
    ) {
        let palette = SemanticPalette::new(is_light, opacity);
        let (accent_blue, accent_blue_hover, accent_emerald, accent_red, red_tint, badge_soft_bg) =
            if is_light {
                (
                    Color::rgba(2, 132, 199, 0.98 * opacity),
                    Color::rgba(3, 105, 161, 0.98 * opacity),
                    Color::rgba(22, 163, 74, 0.98 * opacity),
                    Color::rgba(220, 38, 38, 0.96 * opacity),
                    Color::rgba(220, 38, 38, 0.14 * opacity),
                    Color::rgba(2, 132, 199, 0.10 * opacity),
                )
            } else {
                (
                    Color::rgba(14, 165, 233, 0.98 * opacity),
                    Color::rgba(56, 189, 248, 0.98 * opacity),
                    Color::rgba(34, 197, 94, 0.98 * opacity),
                    Color::rgba(248, 113, 113, 0.98 * opacity),
                    Color::rgba(248, 113, 113, 0.18 * opacity),
                    Color::rgba(56, 189, 248, 0.12 * opacity),
                )
            };

        let badge_cx = x + 38.0;
        let badge_cy = y + 42.0;
        let badge_r = 17.5;
        let content_x = x + 68.0;
        let right_edge = x + w - 18.0;
        let content_w = (right_edge - content_x).max(80.0);

        match card {
            UpdateCardState::Available { tag, title, .. } => {
                draw_circle(buf, badge_cx, badge_cy, badge_r, badge_soft_bg);
                draw_download_circle_ring_adaptive(
                    buf,
                    badge_cx,
                    badge_cy,
                    badge_r,
                    1.0,
                    palette.track_bg,
                    accent_blue,
                    accent_blue,
                );

                let ver_label = format!("v{} \u{2192} {}", CURRENT_VERSION, tag);
                let (tw, _) = text_renderer.measure_text(&ver_label, 9.5, true);
                let pill_w = (tw + 14.0).min(156.0);
                let pill_h = 18.0;
                let pill_x = right_edge - pill_w;
                let pill_y = y + 21.0;
                draw_rounded_rect(buf, pill_x, pill_y, pill_w, pill_h, 9.0, palette.btn_bg);
                draw_rounded_rect_stroke(
                    buf,
                    pill_x,
                    pill_y,
                    pill_w,
                    pill_h,
                    9.0,
                    1.0,
                    palette.card_stroke,
                );
                let max_ver_w = (pill_w - 10.0).max(20.0);
                let ver_draw_w = tw.min(max_ver_w);
                text_renderer.draw_text_truncated(
                    buf,
                    &ver_label,
                    pill_x + (pill_w - ver_draw_w) * 0.5,
                    pill_y + 12.5,
                    9.5,
                    max_ver_w,
                    palette.primary_fg,
                    true,
                );

                let title_max_w = (pill_x - content_x - 8.0).max(80.0);
                text_renderer.draw_text_truncated(
                    buf,
                    "Update Available",
                    content_x,
                    y + 35.0,
                    13.0,
                    title_max_w,
                    palette.primary_fg,
                    true,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    title,
                    content_x,
                    y + 55.0,
                    10.5,
                    content_w,
                    palette.secondary_fg,
                    false,
                );
            }
            UpdateCardState::Downloading {
                tag,
                downloaded_bytes,
                total_bytes,
                percent,
            } => {
                let ring_prog = smooth_progress
                    .max((*percent as f32 / 100.0).min(0.04))
                    .clamp(0.04, 1.0);
                draw_circle(buf, badge_cx, badge_cy, badge_r, badge_soft_bg);
                draw_download_circle_ring_adaptive(
                    buf,
                    badge_cx,
                    badge_cy,
                    badge_r,
                    ring_prog,
                    palette.track_bg,
                    accent_blue,
                    palette.primary_fg,
                );

                let pct_str = format!("{}%", percent);
                let (pw, _) = text_renderer.measure_text(&pct_str, 12.5, true);
                text_renderer.draw_text(
                    buf,
                    &pct_str,
                    right_edge - pw,
                    y + 35.0,
                    12.5,
                    accent_blue,
                    true,
                );

                let heading = format!("Downloading {}...", tag);
                let title_max_w = (right_edge - pw - content_x - 8.0).max(80.0);
                text_renderer.draw_text_truncated(
                    buf,
                    &heading,
                    content_x,
                    y + 35.0,
                    13.0,
                    title_max_w,
                    palette.primary_fg,
                    true,
                );

                let subtitle = if let Some(tot) = total_bytes {
                    format!(
                        "{} of {} \u{00B7} GitHub Releases",
                        format_bytes_human(*downloaded_bytes),
                        format_bytes_human(*tot)
                    )
                } else {
                    format!(
                        "{} downloaded \u{00B7} GitHub Releases",
                        format_bytes_human(*downloaded_bytes)
                    )
                };
                text_renderer.draw_text_truncated(
                    buf,
                    &subtitle,
                    content_x,
                    y + 55.0,
                    10.5,
                    content_w,
                    palette.secondary_fg,
                    false,
                );
            }
            UpdateCardState::Verifying { tag } => {
                draw_circle(buf, badge_cx, badge_cy, badge_r, badge_soft_bg);
                draw_ring_meter(
                    buf,
                    badge_cx,
                    badge_cy,
                    badge_r,
                    2.5,
                    1.0,
                    palette.track_bg,
                    accent_blue,
                );
                draw_checkmark_icon(buf, badge_cx, badge_cy, 13.0, accent_blue);

                let (pw, _) = text_renderer.measure_text("100%", 12.5, true);
                text_renderer.draw_text(
                    buf,
                    "100%",
                    right_edge - pw,
                    y + 35.0,
                    12.5,
                    accent_blue,
                    true,
                );

                let heading = format!("Verifying {}...", tag);
                let title_max_w = (right_edge - pw - content_x - 8.0).max(80.0);
                text_renderer.draw_text_truncated(
                    buf,
                    &heading,
                    content_x,
                    y + 35.0,
                    13.0,
                    title_max_w,
                    palette.primary_fg,
                    true,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    "Checking SHA-256 checksum & PE signature...",
                    content_x,
                    y + 55.0,
                    10.5,
                    content_w,
                    palette.secondary_fg,
                    false,
                );
            }
            UpdateCardState::Installing { tag } => {
                let emerald_soft = if is_light {
                    Color::rgba(22, 163, 74, 0.11 * opacity)
                } else {
                    Color::rgba(34, 197, 94, 0.14 * opacity)
                };
                draw_circle(buf, badge_cx, badge_cy, badge_r, emerald_soft);
                draw_ring_meter(
                    buf,
                    badge_cx,
                    badge_cy,
                    badge_r,
                    2.5,
                    1.0,
                    palette.track_bg,
                    accent_emerald,
                );
                draw_checkmark_icon(buf, badge_cx, badge_cy, 13.0, accent_emerald);

                let (rw, _) = text_renderer.measure_text("Ready", 12.0, true);
                text_renderer.draw_text(
                    buf,
                    "Ready",
                    right_edge - rw,
                    y + 35.0,
                    12.0,
                    accent_emerald,
                    true,
                );

                let heading = format!("Installing {}...", tag);
                let title_max_w = (right_edge - rw - content_x - 8.0).max(80.0);
                text_renderer.draw_text_truncated(
                    buf,
                    &heading,
                    content_x,
                    y + 35.0,
                    13.0,
                    title_max_w,
                    palette.primary_fg,
                    true,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    "Swapping binary atomically & restarting...",
                    content_x,
                    y + 55.0,
                    10.5,
                    content_w,
                    palette.secondary_fg,
                    false,
                );
            }
            UpdateCardState::Failed { tag, error } => {
                draw_circle(buf, badge_cx, badge_cy, badge_r, red_tint);
                draw_ring_meter(
                    buf,
                    badge_cx,
                    badge_cy,
                    badge_r,
                    2.0,
                    1.0,
                    Color::rgba(0, 0, 0, 0.0),
                    accent_red,
                );
                let (ew, _) = text_renderer.measure_text("!", 15.0, true);
                text_renderer.draw_text(
                    buf,
                    "!",
                    badge_cx - ew * 0.5,
                    badge_cy + 5.5,
                    15.0,
                    accent_red,
                    true,
                );

                let (tw, _) = text_renderer.measure_text(tag, 9.5, true);
                let pill_w = (tw + 14.0).clamp(44.0, 96.0);
                let pill_h = 18.0;
                let pill_x = right_edge - pill_w;
                let pill_y = y + 21.0;
                draw_rounded_rect(buf, pill_x, pill_y, pill_w, pill_h, 9.0, red_tint);
                let max_tag_w = (pill_w - 10.0).max(20.0);
                let tag_draw_w = tw.min(max_tag_w);
                text_renderer.draw_text_truncated(
                    buf,
                    tag,
                    pill_x + (pill_w - tag_draw_w) * 0.5,
                    pill_y + 12.5,
                    9.5,
                    max_tag_w,
                    accent_red,
                    true,
                );

                let title_max_w = (pill_x - content_x - 8.0).max(80.0);
                text_renderer.draw_text_truncated(
                    buf,
                    "Update Failed",
                    content_x,
                    y + 35.0,
                    13.0,
                    title_max_w,
                    accent_red,
                    true,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    error,
                    content_x,
                    y + 55.0,
                    10.5,
                    content_w,
                    palette.secondary_fg,
                    false,
                );
            }
        }

        // Hairline divider
        draw_rounded_rect(
            buf,
            x + 18.0,
            y + 68.0,
            w - 36.0,
            1.0,
            0.5,
            palette.divider_col,
        );

        let btn_spec_stroke = Color::rgba(255, 255, 255, 0.22 * opacity);
        let white_btn_fg = Color::rgba(255, 255, 255, 0.98 * opacity);

        match card {
            UpdateCardState::Available { size_bytes, .. } => {
                let meta_text = if let Some(sz) = size_bytes {
                    format!("{} \u{00B7} SHA-256 verified", format_bytes_human(*sz))
                } else {
                    "SHA-256 verified".to_string()
                };
                text_renderer.draw_text_truncated(
                    buf,
                    &meta_text,
                    x + 18.0,
                    y + 95.5,
                    9.5,
                    172.0,
                    palette.muted_fg,
                    false,
                );

                let primary_rect = Rect {
                    x: right_edge - 136.0,
                    y: y + 78.0,
                    w: 136.0,
                    h: 28.0,
                };
                let later_rect = Rect {
                    x: primary_rect.x - 8.0 - 68.0,
                    y: y + 78.0,
                    w: 68.0,
                    h: 28.0,
                };

                let later_hover = cursor_pos
                    .map(|(px, py)| later_rect.contains(px, py))
                    .unwrap_or(false);
                let later_bg = if later_hover {
                    palette.btn_hover_bg
                } else {
                    palette.btn_bg
                };
                draw_rounded_rect(
                    buf,
                    later_rect.x,
                    later_rect.y,
                    later_rect.w,
                    later_rect.h,
                    14.0,
                    later_bg,
                );
                draw_rounded_rect_stroke(
                    buf,
                    later_rect.x,
                    later_rect.y,
                    later_rect.w,
                    later_rect.h,
                    14.0,
                    1.0,
                    palette.card_stroke,
                );
                let (lw, _) = text_renderer.measure_text("Later", 10.5, true);
                text_renderer.draw_text(
                    buf,
                    "Later",
                    later_rect.x + (later_rect.w - lw) * 0.5,
                    later_rect.y + 18.0,
                    10.5,
                    palette.primary_fg,
                    true,
                );

                let primary_hover = cursor_pos
                    .map(|(px, py)| primary_rect.contains(px, py))
                    .unwrap_or(false);
                let primary_bg = if primary_hover {
                    accent_blue_hover
                } else {
                    accent_blue
                };
                draw_rounded_rect(
                    buf,
                    primary_rect.x,
                    primary_rect.y,
                    primary_rect.w,
                    primary_rect.h,
                    14.0,
                    primary_bg,
                );
                draw_rounded_rect_stroke(
                    buf,
                    primary_rect.x,
                    primary_rect.y,
                    primary_rect.w,
                    primary_rect.h,
                    14.0,
                    1.0,
                    btn_spec_stroke,
                );
                let (pw, _) = text_renderer.measure_text("Update & Restart", 10.5, true);
                text_renderer.draw_text(
                    buf,
                    "Update & Restart",
                    primary_rect.x + (primary_rect.w - pw) * 0.5,
                    primary_rect.y + 18.0,
                    10.5,
                    white_btn_fg,
                    true,
                );

                if w > 340.0 {
                    self.click_targets
                        .push((later_rect, ClickAction::DismissUpdateCard));
                    self.click_targets
                        .push((primary_rect, ClickAction::ConfirmInstallUpdate));
                }
            }
            UpdateCardState::Downloading { percent, .. } => {
                let bar_prog = (*percent as f32 / 100.0)
                    .max(smooth_progress)
                    .clamp(0.02, 1.0);
                draw_progress_bar(
                    buf,
                    x + 18.0,
                    y + 79.0,
                    w - 36.0,
                    8.0,
                    bar_prog,
                    palette.track_bg,
                    accent_blue,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    "NotDynamicIsland will restart automatically when ready",
                    x + 18.0,
                    y + 105.0,
                    9.5,
                    w - 36.0,
                    palette.muted_fg,
                    false,
                );
            }
            UpdateCardState::Verifying { .. } => {
                draw_progress_bar(
                    buf,
                    x + 18.0,
                    y + 79.0,
                    w - 36.0,
                    8.0,
                    1.0,
                    palette.track_bg,
                    accent_blue,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    "Authenticating downloaded executable...",
                    x + 18.0,
                    y + 105.0,
                    9.5,
                    w - 36.0,
                    palette.muted_fg,
                    false,
                );
            }
            UpdateCardState::Installing { .. } => {
                draw_progress_bar(
                    buf,
                    x + 18.0,
                    y + 79.0,
                    w - 36.0,
                    8.0,
                    1.0,
                    palette.track_bg,
                    accent_emerald,
                );
                text_renderer.draw_text_truncated(
                    buf,
                    "Launching updated version...",
                    x + 18.0,
                    y + 105.0,
                    9.5,
                    w - 36.0,
                    palette.muted_fg,
                    false,
                );
            }
            UpdateCardState::Failed { .. } => {
                text_renderer.draw_text_truncated(
                    buf,
                    "Current version remains untouched",
                    x + 18.0,
                    y + 95.5,
                    9.5,
                    218.0,
                    palette.muted_fg,
                    false,
                );

                let retry_rect = Rect {
                    x: right_edge - 84.0,
                    y: y + 78.0,
                    w: 84.0,
                    h: 28.0,
                };
                let close_rect = Rect {
                    x: retry_rect.x - 8.0 - 68.0,
                    y: y + 78.0,
                    w: 68.0,
                    h: 28.0,
                };

                let close_hover = cursor_pos
                    .map(|(px, py)| close_rect.contains(px, py))
                    .unwrap_or(false);
                let close_bg = if close_hover {
                    palette.btn_hover_bg
                } else {
                    palette.btn_bg
                };
                draw_rounded_rect(
                    buf,
                    close_rect.x,
                    close_rect.y,
                    close_rect.w,
                    close_rect.h,
                    14.0,
                    close_bg,
                );
                draw_rounded_rect_stroke(
                    buf,
                    close_rect.x,
                    close_rect.y,
                    close_rect.w,
                    close_rect.h,
                    14.0,
                    1.0,
                    palette.card_stroke,
                );
                let (cw, _) = text_renderer.measure_text("Close", 10.5, true);
                text_renderer.draw_text(
                    buf,
                    "Close",
                    close_rect.x + (close_rect.w - cw) * 0.5,
                    close_rect.y + 18.0,
                    10.5,
                    palette.primary_fg,
                    true,
                );

                let retry_hover = cursor_pos
                    .map(|(px, py)| retry_rect.contains(px, py))
                    .unwrap_or(false);
                let retry_bg = if retry_hover {
                    accent_blue_hover
                } else {
                    accent_blue
                };
                draw_rounded_rect(
                    buf,
                    retry_rect.x,
                    retry_rect.y,
                    retry_rect.w,
                    retry_rect.h,
                    14.0,
                    retry_bg,
                );
                draw_rounded_rect_stroke(
                    buf,
                    retry_rect.x,
                    retry_rect.y,
                    retry_rect.w,
                    retry_rect.h,
                    14.0,
                    1.0,
                    btn_spec_stroke,
                );
                let (rw, _) = text_renderer.measure_text("Retry", 10.5, true);
                text_renderer.draw_text(
                    buf,
                    "Retry",
                    retry_rect.x + (retry_rect.w - rw) * 0.5,
                    retry_rect.y + 18.0,
                    10.5,
                    white_btn_fg,
                    true,
                );

                if w > 340.0 {
                    self.click_targets
                        .push((close_rect, ClickAction::DismissUpdateCard));
                    self.click_targets
                        .push((retry_rect, ClickAction::ConfirmInstallUpdate));
                }
            }
        }
    }
}
