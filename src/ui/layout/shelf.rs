//! Drop Shelf card layout and drag-and-drop landing zone.
use super::*;

impl LayoutManager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_shelf(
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
            "Shelf",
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

        // Nav Arrows: < to Music, > to ToDo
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

        // Shelf Container Box
        let box_x = x + 44.0;
        let box_y = y + 60.0;
        let box_w = w - 88.0;
        let box_h = 76.0;

        let hover_p = state.shelf_drop_hover_spring.current.clamp(0.0, 1.0);
        let flash_p = state.shelf_drop_flash_spring.current.clamp(0.0, 1.0);

        draw_rounded_rect(buf, box_x, box_y, box_w, box_h, 12.0, palette.card_bg);
        if hover_p > 0.02 {
            draw_rounded_rect(
                buf,
                box_x,
                box_y,
                box_w,
                box_h,
                12.0,
                Color::rgba(56, 189, 248, 0.14 * hover_p * opacity),
            );
            draw_rounded_rect_stroke(
                buf,
                box_x,
                box_y,
                box_w,
                box_h,
                12.0,
                1.5,
                Color::rgba(56, 189, 248, (0.45 + 0.45 * hover_p) * opacity),
            );
        } else {
            draw_rounded_rect_stroke(
                buf,
                box_x,
                box_y,
                box_w,
                box_h,
                12.0,
                1.0,
                palette.card_stroke,
            );
        }
        if flash_p > 0.02 {
            draw_rounded_rect_stroke(
                buf,
                box_x - 1.0,
                box_y - 1.0,
                box_w + 2.0,
                box_h + 2.0,
                13.0,
                1.8,
                Color::rgba(52, 211, 153, 0.78 * flash_p * opacity),
            );
        }

        if state.shelf.items.is_empty() && hover_p <= 0.15 {
            let empty_a = opacity * (1.0 - hover_p / 0.15).clamp(0.0, 1.0);
            let center_box_x = box_x + box_w * 0.5;
            let muted_col = Color::rgba(
                palette.muted_fg.r,
                palette.muted_fg.g,
                palette.muted_fg.b,
                palette.muted_fg.a * empty_a,
            );
            let prim_col = Color::rgba(
                palette.primary_fg.r,
                palette.primary_fg.g,
                palette.primary_fg.b,
                palette.primary_fg.a * empty_a,
            );
            let sec_col = Color::rgba(
                palette.secondary_fg.r,
                palette.secondary_fg.g,
                palette.secondary_fg.b,
                palette.secondary_fg.a * empty_a,
            );
            draw_rounded_rect(
                buf,
                center_box_x - 10.0,
                box_y + 12.0,
                20.0,
                10.0,
                2.0,
                muted_col,
            );
            draw_circle(buf, center_box_x, box_y + 10.0, 2.0, muted_col);

            let empty_title = "Drop files, screenshots, or text";
            let (title_w, _) = text_renderer.measure_text(empty_title, 11.5, true);
            text_renderer.draw_text(
                buf,
                empty_title,
                center_box_x - title_w * 0.5,
                box_y + 40.0,
                11.5,
                prim_col,
                true,
            );
            let empty_sub = "Drag out anytime · click to copy & use";
            let (sub_w, _) = text_renderer.measure_text(empty_sub, 9.5, false);
            text_renderer.draw_text(
                buf,
                empty_sub,
                center_box_x - sub_w * 0.5,
                box_y + 56.0,
                9.5,
                sec_col,
                false,
            );
        } else if !state.shelf.items.is_empty() {
            let existing_factor = (1.0 - hover_p * 0.94).clamp(0.0, 1.0);
            if existing_factor > 0.03 {
                let item_count = state.shelf.items.len();

                for (i, item) in state.shelf.items.iter().enumerate() {
                    let card_rect = self.get_shelf_card_rect(i, item_count, x, y, w);
                    let is_hovered = cursor_pos
                        .map(|(px, py)| card_rect.contains(px, py))
                        .unwrap_or(false);

                    let enter = item.enter_spring.current.clamp(0.0, 1.18);
                    let enter_a = enter.clamp(0.0, 1.0) * existing_factor;
                    let mut anim_scale = (0.78 + 0.22 * enter) * (1.0 - 0.06 * hover_p);
                    // Drop-in glides smoothly down from above like landing into a tray
                    let mut dy_offset = -(1.0 - enter) * 18.0;
                    let drag_dim = if state.dragging_shelf_index == Some(i) {
                        0.50
                    } else {
                        1.0
                    };
                    let mut card_alpha = opacity * enter_a;

                    if state.dragging_shelf_index == Some(i) {
                        let drag_p = state.shelf_drag_out_spring.current.clamp(0.0, 1.0);
                        draw_rounded_rect(
                            buf,
                            card_rect.x,
                            card_rect.y,
                            card_rect.w,
                            card_rect.h,
                            8.0,
                            Color::rgba(56, 189, 248, 0.10 * drag_p * opacity),
                        );
                        draw_rounded_rect_stroke(
                            buf,
                            card_rect.x,
                            card_rect.y,
                            card_rect.w,
                            card_rect.h,
                            8.0,
                            1.2,
                            Color::rgba(56, 189, 248, 0.55 * drag_p * opacity),
                        );
                        anim_scale *= 1.0 - 0.04 * drag_p;
                        dy_offset -= 6.0 * drag_p;
                        card_alpha *= 1.0 - 0.50 * drag_p;
                    }

                    let anim_w = card_rect.w * anim_scale;
                    let anim_h = card_rect.h * anim_scale;
                    let anim_x = card_rect.x + (card_rect.w - anim_w) * 0.5;
                    let anim_y = card_rect.y + (card_rect.h - anim_h) * 0.5 + dy_offset;

                    let card_bg = if is_hovered {
                        Color::rgba(
                            palette.btn_hover_bg.r,
                            palette.btn_hover_bg.g,
                            palette.btn_hover_bg.b,
                            palette.btn_hover_bg.a * enter_a * drag_dim,
                        )
                    } else {
                        Color::rgba(
                            palette.btn_bg.r,
                            palette.btn_bg.g,
                            palette.btn_bg.b,
                            palette.btn_bg.a * enter_a * drag_dim,
                        )
                    };
                    draw_rounded_rect(
                        buf,
                        anim_x,
                        anim_y,
                        anim_w,
                        anim_h,
                        8.0 * anim_scale,
                        card_bg,
                    );

                    let just_added = (1.0 - enter).max(0.0);
                    if just_added > 0.03 {
                        draw_rounded_rect_stroke(
                            buf,
                            anim_x,
                            anim_y,
                            anim_w,
                            anim_h,
                            8.0 * anim_scale,
                            1.5,
                            Color::rgba(52, 211, 153, 0.85 * just_added * opacity),
                        );
                    }

                    if item.icon_width > 0 && item.icon_height > 0 && !item.icon_pixels.is_empty() {
                        let max_icon_w = (anim_w - 10.0).clamp(16.0, 48.0);
                        let max_icon_h = 32.0 * anim_scale;
                        let iw_f = item.icon_width as f32;
                        let ih_f = item.icon_height as f32;
                        let fit = (max_icon_w / iw_f).min(max_icon_h / ih_f).min(2.0);
                        let dw = (iw_f * fit).max(1.0);
                        let dh = (ih_f * fit).max(1.0);
                        let ix = anim_x + (anim_w - dw) * 0.5;
                        let iy = anim_y + 5.0 * anim_scale + (max_icon_h - dh) * 0.5;
                        buf.blend_icon_scaled(
                            ix,
                            iy,
                            dw,
                            dh,
                            &item.icon_pixels,
                            item.icon_width,
                            item.icon_height,
                            card_alpha,
                        );
                    }

                    let name_col = Color::rgba(
                        palette.primary_fg.r,
                        palette.primary_fg.g,
                        palette.primary_fg.b,
                        palette.primary_fg.a * enter_a * drag_dim,
                    );
                    let size_col = Color::rgba(
                        palette.secondary_fg.r,
                        palette.secondary_fg.g,
                        palette.secondary_fg.b,
                        palette.secondary_fg.a * enter_a * drag_dim,
                    );
                    text_renderer.draw_text_truncated(
                        buf,
                        &item.name,
                        anim_x + 4.0,
                        anim_y + 48.0 * anim_scale,
                        9.0,
                        anim_w - 8.0,
                        name_col,
                        true,
                    );
                    text_renderer.draw_text_truncated(
                        buf,
                        &item.size_formatted,
                        anim_x + 4.0,
                        anim_y + 58.0 * anim_scale,
                        8.0,
                        anim_w - 8.0,
                        size_col,
                        false,
                    );

                    // Clicking card copies to clipboard (ready to Ctrl+V into WhatsApp/Discord/Notepad)!
                    if hover_p < 0.25 {
                        self.click_targets
                            .push((card_rect, ClickAction::OpenShelfItem(i)));

                        if is_hovered && state.dragging_shelf_index != Some(i) {
                            let remove_rect = Rect {
                                x: card_rect.x + card_rect.w - 14.0,
                                y: card_rect.y + 2.0,
                                w: 12.0,
                                h: 12.0,
                            };
                            draw_close_button(
                                buf,
                                remove_rect.x + 6.0,
                                remove_rect.y + 6.0,
                                5.5,
                                true,
                            );
                            self.click_targets
                                .push((remove_rect, ClickAction::RemoveShelfItem(i)));
                        }
                    }
                }
            }
        }

        // Dedicated animated drop landing zone shown ONLY while hovering an external drag-in over Notch
        if hover_p > 0.03 {
            let dz_a = hover_p * opacity;
            let pulse = 0.72 + 0.28 * (state.anim_time * 5.0).sin().abs();
            draw_rounded_rect(
                buf,
                box_x + 3.0,
                box_y + 3.0,
                box_w - 6.0,
                box_h - 6.0,
                10.0,
                Color::rgba(14, 165, 233, 0.16 * dz_a),
            );
            draw_rounded_rect_stroke(
                buf,
                box_x + 3.0,
                box_y + 3.0,
                box_w - 6.0,
                box_h - 6.0,
                10.0,
                1.6,
                Color::rgba(56, 189, 248, (0.45 + 0.45 * pulse) * dz_a),
            );

            let cx = box_x + box_w * 0.5;
            let bob = (state.anim_time * 5.5).sin() * 2.8;
            let arrow_col = Color::rgba(56, 189, 248, 0.96 * dz_a);
            let ay = box_y + 16.0 + bob;
            // Downward drop arrow (stem + angled chevron + tray cradle)
            draw_rounded_rect(buf, cx - 1.4, ay - 6.0, 2.8, 11.0, 1.2, arrow_col);
            draw_circle(buf, cx - 3.6, ay + 2.5, 1.5, arrow_col);
            draw_circle(buf, cx + 3.6, ay + 2.5, 1.5, arrow_col);
            draw_circle(buf, cx, ay + 5.2, 1.6, arrow_col);
            draw_rounded_rect(
                buf,
                cx - 9.0,
                box_y + 27.0,
                18.0,
                2.2,
                1.0,
                Color::rgba(56, 189, 248, 0.75 * dz_a),
            );

            let drop_title = "Drop here to add to Shelf";
            let (dtw, _) = text_renderer.measure_text(drop_title, 11.5, true);
            text_renderer.draw_text(
                buf,
                drop_title,
                cx - dtw * 0.5,
                box_y + 46.0,
                11.5,
                Color::rgba(
                    palette.primary_fg.r,
                    palette.primary_fg.g,
                    palette.primary_fg.b,
                    dz_a,
                ),
                true,
            );
            let sub_msg = format!("Release to save · {}/5 items", state.shelf.items.len());
            let (smw, _) = text_renderer.measure_text(&sub_msg, 9.2, false);
            text_renderer.draw_text(
                buf,
                &sub_msg,
                cx - smw * 0.5,
                box_y + 61.0,
                9.2,
                Color::rgba(
                    palette.secondary_fg.r,
                    palette.secondary_fg.g,
                    palette.secondary_fg.b,
                    dz_a,
                ),
                false,
            );
        }
    }
}
