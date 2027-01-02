use super::*;
use crate::ui::state::GlassTheme;

#[test]
fn test_target_geometry() {
    let lm = LayoutManager::new();
    let mut state = IslandState::new_for_test();

    state.mode = IslandMode::Lyrics;
    let (_, _, w_lyr, h_lyr, r_lyr) = lm.compute_target_geometry(820.0, &state);
    assert_eq!((w_lyr, h_lyr, r_lyr), (600.0, 150.0, 24.0));
}

#[test]
fn test_seek_relative_targets_registered() {
    let mut lm = LayoutManager::new();
    let tr = TextRenderer::new();
    let mut buf = PixelBuffer::new(820, 340);
    let mut state = IslandState::new_for_test();

    // 1. Music mode
    state.mode = IslandMode::Expanded(ExpandedPage::Music);
    let (x, y, w, h, _) = lm.compute_target_geometry(820.0, &state);
    lm.click_targets.clear();
    lm.render_music(&mut buf, &tr, x, y, w, h, &state, 1.0, None, false);
    assert!(
        lm.click_targets
            .iter()
            .any(|(_, a)| *a == ClickAction::SeekRelative(-5))
    );
    assert!(
        lm.click_targets
            .iter()
            .any(|(_, a)| *a == ClickAction::SeekRelative(5))
    );

    // 2. Lyrics mode
    state.mode = IslandMode::Lyrics;
    let (x, y, w, h, _) = lm.compute_target_geometry(820.0, &state);
    lm.click_targets.clear();
    let lyrics = SyncedLyrics::default();
    lm.render_lyrics(&mut buf, &tr, x, y, w, h, &state, &lyrics, 1.0, None, false);
    assert!(
        lm.click_targets
            .iter()
            .any(|(_, a)| *a == ClickAction::SeekRelative(-5))
    );
    assert!(
        lm.click_targets
            .iter()
            .any(|(_, a)| *a == ClickAction::SeekRelative(5))
    );
}

#[test]
#[ignore = "Manual BMP visual contact sheet dump"]
fn test_render_all_modes_visual() {
    use std::io::Write;

    let save_bmp = |buf: &PixelBuffer, path: &str| {
        let w = buf.width as u32;
        let h = buf.height as u32;
        let row_padded = (w * 3).div_ceil(4) * 4;
        let file_size = 54 + row_padded * h;
        let mut file = std::fs::File::create(path).unwrap();
        let mut header = vec![0u8; 54];
        header[0] = b'B';
        header[1] = b'M';
        header[2..6].copy_from_slice(&file_size.to_le_bytes());
        header[10..14].copy_from_slice(&54u32.to_le_bytes());
        header[14..18].copy_from_slice(&40u32.to_le_bytes());
        header[18..22].copy_from_slice(&(w as i32).to_le_bytes());
        header[22..26].copy_from_slice(&(h as i32).to_le_bytes());
        header[26..28].copy_from_slice(&1u16.to_le_bytes());
        header[28..30].copy_from_slice(&24u16.to_le_bytes());
        header[34..38].copy_from_slice(&(row_padded * h).to_le_bytes());
        file.write_all(&header).unwrap();

        let mut row = vec![0u8; row_padded as usize];
        for y in 0..h {
            let py = (h - 1 - y) as usize;
            for x in 0..w {
                let px = x as usize;
                let p = buf.data[py * buf.width + px];
                let a = ((p >> 24) & 0xFF) as f32 / 255.0;
                let r = (((p >> 16) & 0xFF) as f32).min(255.0);
                let g = (((p >> 8) & 0xFF) as f32).min(255.0);
                let b = ((p & 0xFF) as f32).min(255.0);

                // Composite over wallpaper background (slate dark atmosphere) so transparent glass is seen realistically
                let bg_r = 36.0 + (py as f32 / h as f32) * 14.0;
                let bg_g = 42.0 + (py as f32 / h as f32) * 16.0;
                let bg_b = 48.0 + (py as f32 / h as f32) * 20.0;
                let out_r = (r + bg_r * (1.0 - a)).clamp(0.0, 255.0) as u8;
                let out_g = (g + bg_g * (1.0 - a)).clamp(0.0, 255.0) as u8;
                let out_b = (b + bg_b * (1.0 - a)).clamp(0.0, 255.0) as u8;

                row[px * 3] = out_b;
                row[px * 3 + 1] = out_g;
                row[px * 3 + 2] = out_r;
            }
            file.write_all(&row).unwrap();
        }
    };

    let mut lm = LayoutManager::new();
    let tr = TextRenderer::new();
    let scratch_dir = std::env::temp_dir().to_string_lossy().to_string();

    // 1. Closed Mode (Resting notch with inverted corners)
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Closed;
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_closed.bmp", scratch_dir));
    }

    // 1b. Music Mode
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.glass_theme = GlassTheme::DarkObsidian;
        state.theme_spring.snap_to(1.0);
        state.mode = IslandMode::Expanded(ExpandedPage::Music);
        state.media_info.title = "Midnight Drive".to_string();
        state.media_info.artist = "Linear Echo".to_string();
        state.media_info.duration_secs = 180;
        state.media_info.position_secs = 45;
        state.media_info.is_playing = true;
        state.media_info.has_media = true;
        state.lyrics_scroll_y = 28.0;
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_music.bmp", scratch_dir));
    }

    // 1c. Music Mode (Frosted Light Glass)
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.glass_theme = GlassTheme::FrostedLight;
        state.theme_spring.snap_to(0.0);
        state.mode = IslandMode::Expanded(ExpandedPage::Music);
        state.media_info.title = "Midnight Drive".to_string();
        state.media_info.artist = "Linear Echo".to_string();
        state.media_info.duration_secs = 180;
        state.media_info.position_secs = 45;
        state.media_info.is_playing = true;
        state.media_info.has_media = true;
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_music_frosted.bmp", scratch_dir));
    }

    // 1d. Closed Mode (Frosted Light Glass)
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.glass_theme = GlassTheme::FrostedLight;
        state.theme_spring.snap_to(0.0);
        state.mode = IslandMode::Closed;
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_closed_frosted.bmp", scratch_dir));
    }

    // 2. Lyrics Mode (No divider line, seek buttons)
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Lyrics;
        state.media_info.title = "Midnight Drive".to_string();
        state.media_info.artist = "Linear Echo".to_string();
        state.media_info.duration_secs = 180;
        state.media_info.position_secs = 45;
        state.media_info.is_playing = true;
        state.media_info.has_media = true;
        let lyrics = SyncedLyrics {
            lines: vec![
                (35.0, "Inside someone like you now".to_string()),
                (
                    45.0,
                    "But had I known or I'd been shown back when how long It'd take me".to_string(),
                ),
                (
                    55.0,
                    "To break the charms that brought me harm that all but would erase me"
                        .to_string(),
                ),
                (65.0, "I never would no thought I could".to_string()),
            ],
            ..Default::default()
        };
        let layouts = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 304.0, state.show_romaji);
        state.lyrics_scroll_y = LayoutManager::get_lyric_target_y(&layouts, 1);
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_lyrics.bmp", scratch_dir));
    }

    // 2b. Lyrics Mode (Frosted Light)
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.glass_theme = GlassTheme::FrostedLight;
        state.theme_spring.snap_to(0.0);
        state.mode = IslandMode::Lyrics;
        state.media_info.title = "Midnight Drive".to_string();
        state.media_info.artist = "Linear Echo".to_string();
        state.media_info.duration_secs = 180;
        state.media_info.position_secs = 45;
        state.media_info.is_playing = true;
        state.media_info.has_media = true;
        let lyrics = SyncedLyrics {
            lines: vec![
                (35.0, "Inside someone like you now".to_string()),
                (
                    45.0,
                    "But had I known or I'd been shown back when how long It'd take me".to_string(),
                ),
                (
                    55.0,
                    "To break the charms that brought me harm that all but would erase me"
                        .to_string(),
                ),
                (65.0, "I never would no thought I could".to_string()),
            ],
            ..Default::default()
        };
        let layouts = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 304.0, state.show_romaji);
        state.lyrics_scroll_y = LayoutManager::get_lyric_target_y(&layouts, 1);
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_lyrics_frosted.bmp", scratch_dir));
    }

    // 3. To-Do Mode with active input & long text
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.todo.items.clear();
        state.mode = IslandMode::Expanded(ExpandedPage::ToDo);
        state.todo.is_input_active = true;
        state
            .todo
            .input
            .set_text("Beli buah segar di pasar pagi dan sayur bayam");
        state.anim_time = 0.1; // Cursor visible (0.1 * 2.5 = 0.25 < 0.5)
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_todo.bmp", scratch_dir));
    }

    // 4. Brightness Notification Mode (Apple monochrome white progress bar)
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Notification(NotificationKind::Brightness { level: 65 });
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_brightness.bmp", scratch_dir));
    }

    // 5. Volume Notification Mode (Apple pure white progress bar)
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Notification(NotificationKind::Volume {
            level: 80,
            muted: false,
        });
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_volume.bmp", scratch_dir));
    }

    // 6. Focus Timer Mode
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Expanded(ExpandedPage::Timer);
        state.focus_timer.remaining_seconds = (23 * 60 + 45) as f32;
        state.focus_timer.is_running = true;
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_timer.bmp", scratch_dir));

        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::PrevPage)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::NextPage),
            "Timer must have NextPage arrow forward to Assistant"
        );
    }

    // 7. Resting Notch with Active Privacy Indicators + Network Speed
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Resting;
        state.privacy.camera_active = true;
        state.privacy.mic_active = true;
        state.network_speed.download_bytes_sec = 4_840_000; // 4.8 MB/s (> 25 Mbps threshold)
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(
            &buf,
            &format!(r"{}\render_resting_privacy.bmp", scratch_dir),
        );
    }

    // 8. Color Picked Notification Toast
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Notification(NotificationKind::ColorPicked {
            hex: "#0A84FF".to_string(),
            rgb: "10, 132, 255".to_string(),
        });
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_color_picked.bmp", scratch_dir));
    }

    // 9. Tools & Control Center Page (5th Page)
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Expanded(ExpandedPage::Tools);
        state.privacy.mic_muted = false;
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_tools.bmp", scratch_dir));

        // Verify click targets registered for all 3 cards
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::StartColorPicker)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::TriggerSnip)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::ToggleMicMute)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::PrevPage)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::NextPage)
        );
        assert_eq!(
            lm.click_targets
                .iter()
                .filter(|(_, a)| matches!(a, ClickAction::SelectPage(_)))
                .count(),
            8
        );
    }

    // 9b. Calendar & Agenda Page
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Expanded(ExpandedPage::Calendar);
        state.calendar.view_year = 2026;
        state.calendar.view_month = 10;
        state.calendar.selected_day = 31;
        state.calendar.today_year = 2026;
        state.calendar.today_month = 10;
        state.calendar.today_day = 31;
        state.calendar.events.clear();
        state
            .calendar
            .events
            .push(crate::system::calendar::CalendarEvent {
                id: 1,
                title: "Daily Standup & Sync".to_string(),
                year: 2026,
                month: 10,
                day: 31,
                time_str: "09:30".to_string(),
                color_idx: 0,
                is_gcal: false,
            });
        state
            .calendar
            .events
            .push(crate::system::calendar::CalendarEvent {
                id: 2,
                title: "Review Design Nova".to_string(),
                year: 2026,
                month: 10,
                day: 31,
                time_str: "14:00".to_string(),
                color_idx: 1,
                is_gcal: true,
            });
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_calendar.bmp", scratch_dir));

        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::CalendarPrevMonth)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::CalendarNextMonth)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::CalendarJumpToToday)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::CalendarPromptAddEvent)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::CalendarSyncGoogle)
        );
        assert_eq!(
            lm.click_targets
                .iter()
                .filter(|(_, a)| matches!(a, ClickAction::SelectPage(_)))
                .count(),
            8
        );
    }

    // 9c. Live Weather Page
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Expanded(ExpandedPage::Weather);
        state.weather.temperature = 26.0;
        state.weather.apparent_temperature = 33.0;
        state.weather.city = "Tokyo".to_string();
        state.weather.weather_code = 3; // Overcast
        state.weather.is_day = false;
        state.weather.temp_max = 29.0;
        state.weather.temp_min = 23.0;
        state.weather.relative_humidity = 96;
        state.weather.wind_speed = 1.7;

        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_weather.bmp", scratch_dir));

        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::PrevPage)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::NextPage)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::RefreshWeather)
        );
        assert_eq!(
            lm.click_targets
                .iter()
                .filter(|(_, a)| matches!(a, ClickAction::SelectPage(_)))
                .count(),
            8
        );
    }

    // 9d. Gemini AI Assistant Page
    {
        let mut buf = PixelBuffer::new(820, 260);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Expanded(ExpandedPage::Assistant);
        state.assistant.last_response = "Hello! I'm your Gemini AI desktop assistant, ready to help with coding, productivity, or quick actions right from the Dynamic Island.".to_string();

        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_assistant.bmp", scratch_dir));

        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::PrevPage)
        );
        assert!(
            !lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::NextPage),
            "Assistant is final page, must not have NextPage"
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::ToggleGlassTheme)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::AssistantFocusInput)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::AssistantSubmitPrompt)
        );
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::AssistantCopyResponse)
        );
        assert_eq!(
            lm.click_targets
                .iter()
                .filter(|(_, a)| matches!(a, ClickAction::SelectPage(_)))
                .count(),
            8
        );
    }

    // 9d. Groq AI Assistant Page with Select All (Ctrl+A) Highlight Active
    {
        let mut buf = PixelBuffer::new(820, 260);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Expanded(ExpandedPage::Assistant);
        state.assistant.is_input_active = true;
        state
            .assistant
            .input
            .set_text("Change monitor refresh rate to 144Hz");
        state.assistant.input.select_all();

        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(
            &buf,
            &format!(r"{}\render_assistant_selection.bmp", scratch_dir),
        );
    }

    // 9e. Groq AI Assistant Page (Frosted Light)
    {
        let mut buf = PixelBuffer::new(820, 260);
        let mut state = IslandState::new_for_test();
        state.glass_theme = GlassTheme::FrostedLight;
        state.theme_spring.snap_to(0.0);
        state.mode = IslandMode::Expanded(ExpandedPage::Assistant);
        state.assistant.last_response =
            "Hello! I'm your desktop assistant powered by Groq Cloud LPU: fast and responsive!"
                .to_string();

        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(
            &buf,
            &format!(r"{}\render_assistant_frosted.bmp", scratch_dir),
        );
    }

    // 10. Voice Call HUD in Resting Mode
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Resting;
        state.set_call_active(true, false, "WhatsApp".to_string());
        state.active_call.duration_secs = 205; // 03:25
        state.privacy.mic_active = true;
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_call_voice.bmp", scratch_dir));
        assert!(
            lm.click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::ToggleMicMute)
        );
    }

    // 11. Video Call HUD in Resting Mode
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Resting;
        state.set_call_active(true, true, "Discord".to_string());
        state.active_call.duration_secs = 105; // 01:45
        state.privacy.mic_active = true;
        state.privacy.camera_active = true;
        let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
        let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
        springs.x.current = tx;
        springs.y.current = ty;
        springs.width.current = tw;
        springs.height.current = th;
        springs.corner_radius.current = tr_val;
        springs.opacity.current = 1.0;
        let lyrics = SyncedLyrics::default();
        lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        save_bmp(&buf, &format!(r"{}\render_call_video.bmp", scratch_dir));
    }

    // 12. Multibyte CJK & Japanese Lyrics Wrapping UTF-8 Safety
    {
        let japanese_lyric = "Romanceの神様 どうもありがとう";
        let (l1, l2) = LayoutManager::wrap_lyric_line(&tr, japanese_lyric, 13.0, 150.0, true);
        assert!(!l1.is_empty());
        assert!(l2.is_some());

        // Continuous Japanese string with no spaces
        let continuous_cjk = "私のお気に入りの曲を聴きながら散歩する午後";
        let (c1, c2) = LayoutManager::wrap_lyric_line(&tr, continuous_cjk, 13.0, 120.0, true);
        assert!(!c1.is_empty());
        assert!(c2.is_some());
    }

    // 13. Romaji Toggle Functionality & Button Hit-Target
    {
        let lyrics = SyncedLyrics {
            has_cjk: true,
            lines: vec![
                (10.0, "Romanceの神様".to_string()),
                (20.0, "どうもありがとう".to_string()),
            ],
            romaji_lines: vec![
                (10.0, "Romance no kamisama".to_string()),
                (20.0, "doumo arigatou".to_string()),
            ],
            ..Default::default()
        };

        assert!(lyrics.has_romaji());

        // With show_romaji = true
        let layouts_ro = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 300.0, true);
        assert_eq!(layouts_ro[0].line1, "Romance no kamisama");

        // With show_romaji = false
        let layouts_orig = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 300.0, false);
        assert_eq!(layouts_orig[0].line1, "Romanceの神様");

        // Test render registers ToggleRomaji click target
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Lyrics;
        state.media_info.has_media = true;
        state.media_info.title = "Romance".to_string();
        let mut lm_test = LayoutManager::new();
        lm_test.render_lyrics(
            &mut buf, &tr, 110.0, 0.0, 600.0, 150.0, &state, &lyrics, 1.0, None, false,
        );
        assert!(
            lm_test
                .click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::ToggleRomaji)
        );
    }

    // 14. To-Do Navigation Arrows (both < PrevPage and > NextPage)
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Expanded(ExpandedPage::ToDo);
        let (tx, ty, tw, th, _tr_val) = lm.compute_target_geometry(820.0, &state);
        assert_eq!(tw, 480.0);

        let mut lm_todo = LayoutManager::new();
        lm_todo.render_todo(&mut buf, &tr, tx, ty, tw, th, &state, 1.0, None, false);

        // Must have PrevPage and NextPage click targets
        let has_prev = lm_todo
            .click_targets
            .iter()
            .any(|(_, a)| *a == ClickAction::PrevPage);
        let has_next = lm_todo
            .click_targets
            .iter()
            .any(|(_, a)| *a == ClickAction::NextPage);
        assert!(has_prev, "ToDo must have PrevPage arrow (<)");
        assert!(has_next, "ToDo must have NextPage arrow (>)");

        // Verify next button is on the far right edge of the island
        let next_target = lm_todo
            .click_targets
            .iter()
            .find(|(_, a)| *a == ClickAction::NextPage)
            .unwrap();
        assert!(next_target.0.x >= tx + tw - 40.0);
    }

    // 15. Sun/Moon Glass Theme Toggle & No Outside Blur Bands
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.glass_theme = GlassTheme::DarkObsidian;
        state.mode = IslandMode::Expanded(ExpandedPage::Music);
        let (tx, ty, tw, th, _tr_val) = lm.compute_target_geometry(820.0, &state);

        let mut lm_music = LayoutManager::new();
        lm_music.render_music(&mut buf, &tr, tx, ty, tw, th, &state, 1.0, None, false);

        // ToggleGlassTheme target must be registered at the top-left
        let theme_target = lm_music
            .click_targets
            .iter()
            .find(|(_, a)| *a == ClickAction::ToggleGlassTheme);
        assert!(
            theme_target.is_some(),
            "Music mode must register ToggleGlassTheme"
        );
        let (rect, _) = theme_target.unwrap();
        assert_eq!(rect.x, tx + 16.0);
        assert_eq!(rect.y, ty + 9.0);
        assert_eq!(rect.w, 38.0);
        assert_eq!(rect.h, 18.0);

        // Verify toggling state works
        let orig_theme = state.glass_theme;
        state.toggle_glass_theme();
        assert_ne!(state.glass_theme, orig_theme);
        state.toggle_glass_theme();
        assert_eq!(state.glass_theme, orig_theme);
    }

    // 16. Assistant Input Viewport Horizontal Scrolling
    {
        let tr = TextRenderer::new();
        let short = "Hi there";
        let res = LayoutManager::format_input_viewport(short, "|", 200.0, &tr, 10.5, 0);
        assert_eq!(res, "Hi there|");

        let long = "Bagaimana cara mengubah refresh rate monitor menjadi 144Hz di Windows 11";
        // Normal typing (scroll_offset = 0): cursor "|" MUST be at the end, and suffix visible!
        let at_cursor = LayoutManager::format_input_viewport(long, "|", 150.0, &tr, 10.5, 0);
        assert!(at_cursor.ends_with("Windows 11|") || at_cursor.ends_with("144Hz di Windows 11|"));
        assert!(at_cursor.starts_with("..."));

        // Scrolled left (scroll_offset = 40): earlier part of text is visible
        let scrolled = LayoutManager::format_input_viewport(long, "|", 150.0, &tr, 10.5, 40);
        assert!(scrolled.contains("Bagaimana") || scrolled.contains("cara"));
    }

    // 17. To-Do Multi-Line Text Wrapping & Dynamic Height
    {
        let tr = TextRenderer::new();
        let short = "Beli kopi";
        let short_lines = LayoutManager::wrap_todo_text(short, 194.0, &tr, 10.5, 3);
        assert_eq!(short_lines.len(), 1);
        assert_eq!(short_lines[0], "Beli kopi");

        let long = "Ingatkan pengguna untuk tidak membicarakan hal ini ke orang lain yang tidak berkepentingan";
        let long_lines = LayoutManager::wrap_todo_text(long, 194.0, &tr, 10.5, 3);
        assert!(long_lines.len() >= 2);
        assert!(long_lines.len() <= 3);

        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Expanded(ExpandedPage::ToDo);
        state.todo.items = vec![crate::system::todo::TodoItem {
            id: 1,
            text: long.to_string(),
            done: false,
        }];
        let (tx, ty, tw, th, _tr_val) = lm.compute_target_geometry(820.0, &state);
        assert_eq!(th, 168.0);

        let mut lm_todo = LayoutManager::new();
        lm_todo.render_todo(&mut buf, &tr, tx, ty, tw, th, &state, 1.0, None, false);

        // Find item target and verify its height expanded beyond 24px
        let item_target = lm_todo
            .click_targets
            .iter()
            .find(|(_, a)| *a == ClickAction::ToggleTodo(1))
            .unwrap();
        assert!(
            item_target.0.h >= 38.0,
            "Multi-line task must expand downwards"
        );
    }

    // 18. IslandShape: TopNotch vs FloatingPill Target Geometry
    {
        let mut state = IslandState::new_for_test();
        state.shape = IslandShape::TopNotch;
        let (_, ty_notch, _, _, _) = lm.compute_target_geometry(820.0, &state);
        assert_eq!(ty_notch, 0.0);

        state.shape = IslandShape::FloatingPill;
        let (_, ty_pill, _, _, _) = lm.compute_target_geometry(820.0, &state);
        assert_eq!(ty_pill, 8.0);
    }

    // 19. Screenshot Notifications open Snipping Tool markup; regular notifications activate their app
    {
        let mut buf = PixelBuffer::new(820, 200);
        let mut state = IslandState::new_for_test();
        state.mode = IslandMode::Notification(NotificationKind::Banner {
            app_name: "Snipping Tool".to_string(),
            title: "Screenshot captured".to_string(),
            message: "Select here to markup and share".to_string(),
        });
        let mut lm_snip = LayoutManager::new();
        let springs = SpringRect::new(200.0, 0.0, 300.0, 48.0, 20.0);
        let lyrics = SyncedLyrics::default();
        lm_snip.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        assert!(
            !lm_snip
                .click_targets
                .iter()
                .any(|(_, a)| matches!(a, ClickAction::ActivateApp { .. })),
            "Screenshot notifications must not trigger generic ActivateApp"
        );
        assert!(
            lm_snip
                .click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::OpenLatestScreenshotMarkup),
            "Screenshot banner must trigger OpenLatestScreenshotMarkup"
        );

        // Clipboard Screenshot pulse must also trigger OpenLatestScreenshotMarkup
        state.mode = IslandMode::Notification(NotificationKind::ClipboardCopied {
            preview: "Screenshot.png".to_string(),
            item_count: 1,
            kind: ClipboardKind::Screenshot,
        });
        let mut lm_clip_snip = LayoutManager::new();
        lm_clip_snip.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        assert!(
            lm_clip_snip
                .click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::OpenLatestScreenshotMarkup),
            "Screenshot ClipboardCopied pulse must trigger OpenLatestScreenshotMarkup"
        );

        // Plain text clipboard pulse must NOT trigger OpenLatestScreenshotMarkup
        state.mode = IslandMode::Notification(NotificationKind::ClipboardCopied {
            preview: "Hello".to_string(),
            item_count: 1,
            kind: ClipboardKind::Text,
        });
        let mut lm_clip_txt = LayoutManager::new();
        lm_clip_txt.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        assert!(
            !lm_clip_txt
                .click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::OpenLatestScreenshotMarkup),
            "Text ClipboardCopied pulse must not trigger OpenLatestScreenshotMarkup"
        );

        // Regular app notification (e.g. WhatsApp) MUST be clickable via ActivateApp
        state.mode = IslandMode::Notification(NotificationKind::Banner {
            app_name: "WhatsApp".to_string(),
            title: "John".to_string(),
            message: "Hello".to_string(),
        });
        let mut lm_wa = LayoutManager::new();
        lm_wa.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        assert!(
                lm_wa.click_targets.iter().any(|(_, a)| matches!(a, ClickAction::ActivateApp { app_name } if app_name == "WhatsApp")),
                "WhatsApp notification must be clickable"
            );

        // Update banner must register InstallAvailableUpdate instead of ActivateApp
        state.mode = IslandMode::Notification(NotificationKind::Banner {
            app_name: "Update".to_string(),
            title: "Update Available".to_string(),
            message: "v3.1 is ready".to_string(),
        });
        let mut lm_upd = LayoutManager::new();
        lm_upd.render(&mut buf, &tr, &springs, &state, &lyrics, None, None);
        assert!(
            lm_upd
                .click_targets
                .iter()
                .any(|(_, a)| *a == ClickAction::InstallAvailableUpdate),
            "Update banner must trigger InstallAvailableUpdate"
        );
        assert!(
            !lm_upd
                .click_targets
                .iter()
                .any(|(_, a)| matches!(a, ClickAction::ActivateApp { .. })),
            "Update banner must not trigger generic ActivateApp"
        );
    }

    // 20. Assistant Word Wrapping (long unspaced URLs/paths + paragraph breaks + no bogus ellipsis)
    {
        let long_url = "https://example.com/very/long/path/without/spaces/segment_one/segment_two/segment_three/file.png";
        let wrapped = LayoutManager::wrap_text_lines(long_url, 200.0, &tr, 12.0, 20);
        assert!(wrapped.len() >= 2, "Unspaced URL must wrap across lines");
        for line in &wrapped {
            let (lw, _) = tr.measure_text(line, 12.0, false);
            assert!(
                lw <= 202.0,
                "Wrapped line '{}' ({}px) exceeded max_w",
                line,
                lw
            );
        }
        assert!(
            !wrapped.last().unwrap().ends_with("..."),
            "Non-truncated wrap must not append ellipsis"
        );

        let with_para = "Paragraf satu.\n\nParagraf dua.";
        let para_lines = LayoutManager::wrap_text_lines(with_para, 300.0, &tr, 12.0, 20);
        assert_eq!(para_lines, vec!["Paragraf satu.", "", "Paragraf dua."]);
    }

    // 21. Assistant Readability Contrast over Bright White & Mid-Tone Backdrops
    {
        for bg_pixel in [0xFFFFFFFFu32, 0xFF708090u32] {
            let mut buf = PixelBuffer::new(820, 260);
            let mut state = IslandState::new_for_test();
            state.mode = IslandMode::Expanded(ExpandedPage::Assistant);
            state.assistant.last_response = "Sample high-contrast AI reply text for readability verification across bright and mid-tone backdrops.".to_string();

            let mut bd = BackdropBlur::new(820, 240);
            bd.raw_buffer.fill(bg_pixel);
            bd.apply_optical_blur(2);

            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;

            let lyrics = SyncedLyrics::default();
            let mut lm_ai = LayoutManager::new();
            lm_ai.render(&mut buf, &tr, &springs, &state, &lyrics, None, Some(&bd));

            let card_rect = LayoutManager::assistant_card_rect(tx, ty, tw);
            let mut min_lum = 255.0f32;
            let mut max_lum = 0.0f32;
            let y_start = (card_rect.y + 30.0) as usize;
            let y_end = (card_rect.y + 60.0) as usize;
            let x_start = (card_rect.x + 14.0) as usize;
            let x_end = (card_rect.x + 220.0) as usize;
            for py in y_start..y_end {
                for px in x_start..x_end {
                    let p = buf.data[py * buf.width + px];
                    let r = ((p >> 16) & 0xFF) as f32;
                    let g = ((p >> 8) & 0xFF) as f32;
                    let b = (p & 0xFF) as f32;
                    let lum = 0.299 * r + 0.587 * g + 0.114 * b;
                    min_lum = min_lum.min(lum);
                    max_lum = max_lum.max(lum);
                }
            }
            assert!(
                (max_lum - min_lum) > 120.0,
                "Insufficient contrast range ({:.1}..{:.1}) in Assistant body for bg {:#010X}",
                min_lum,
                max_lum,
                bg_pixel
            );
        }
    }
}

#[test]
fn test_cached_lyric_layouts_match_and_invalidate() {
    let tr = TextRenderer::new();
    let mut lm = LayoutManager::new();
    let lyrics = SyncedLyrics {
            track_title: "Cache Test".to_string(),
            lines: vec![
                (0.0, "Short line".to_string()),
                (3.0, "This is a much longer lyric line that should wrap neatly across two lines inside the 304px lyrics column".to_string()),
                (7.0, "Final line".to_string()),
            ],
            romaji_lines: vec![
                (0.0, "Romaji short".to_string()),
                (3.0, "Romaji much longer wrapped line that wraps neatly across two lines inside the lyrics column".to_string()),
                (7.0, "Romaji final".to_string()),
            ],
            has_cjk: true,
        };

    let ref_orig = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 304.0, false);
    for (idx, item) in ref_orig.iter().enumerate() {
        let (ay, max_s) = lm.sync_lyrics_layout(&tr, &lyrics, 10, 304.0, false, idx);
        assert!((ay - LayoutManager::get_lyric_target_y(&ref_orig, idx)).abs() < 0.01);
        assert!((max_s - ref_orig.last().unwrap().y_offset).abs() < 0.01);
        let cached_item = &lm.lyrics_layout_cache.as_ref().unwrap().entries[idx];
        assert_eq!(cached_item.is_wrapped, item.is_wrapped);
        assert_eq!(
            &lyrics.lines[idx].1[cached_item.line1.0..cached_item.line1.1],
            item.line1
        );
    }

    // Switching romaji or version invalidates and recomputes accurately
    let ref_ro = LayoutManager::compute_lyric_layouts(&tr, &lyrics, 304.0, true);
    let (ay_ro, _) = lm.sync_lyrics_layout(&tr, &lyrics, 11, 304.0, true, 1);
    assert!((ay_ro - LayoutManager::get_lyric_target_y(&ref_ro, 1)).abs() < 0.01);
}

#[test]
fn test_redraw_sound_wave_only_preserves_surrounding_pixels() {
    let mut lm = LayoutManager::new();
    let mut buf = PixelBuffer::new(200, 60);
    // Fill uniform sentinel background across whole canvas
    buf.data.fill(0xFF12_3456);

    lm.draw_and_record_sound_wave(&mut buf, 140.0, 16.0, 22.0, 12.0, true, 0.25, 1.0, false);
    let dirty = lm
        .redraw_sound_wave_only(&mut buf, 1.15)
        .expect("wave micro region must be cached");
    assert!(dirty.2 <= 166 && dirty.0 >= 136);
    assert!(dirty.3 <= 32 && dirty.1 >= 12);

    // Surrounding pixels outside `dirty` must remain 100% untouched
    for y in 0..buf.height {
        for x in 0..buf.width {
            let inside = x >= dirty.0 as usize
                && x < dirty.2 as usize
                && y >= dirty.1 as usize
                && y < dirty.3 as usize;
            if !inside {
                assert_eq!(buf.data[y * buf.width + x], 0xFF12_3456);
            }
        }
    }
    // Inside wave box should have rendered white bar pixels
    let mut has_bar = false;
    for y in (dirty.1 as usize)..(dirty.3 as usize) {
        for x in (dirty.0 as usize)..(dirty.2 as usize) {
            if buf.data[y * buf.width + x] != 0xFF12_3456 {
                has_bar = true;
                break;
            }
        }
    }
    assert!(has_bar);
}

#[test]
fn test_hover_zone_key_deduplication() {
    let mut lm = LayoutManager::new();
    lm.click_targets.push((
        Rect {
            x: 20.0,
            y: 20.0,
            w: 40.0,
            h: 24.0,
        },
        ClickAction::PrevPage,
    ));
    lm.click_targets.push((
        Rect {
            x: 100.0,
            y: 20.0,
            w: 40.0,
            h: 24.0,
        },
        ClickAction::NextPage,
    ));
    lm.progress_bar_rect = Some(Rect {
        x: 50.0,
        y: 100.0,
        w: 180.0,
        h: 16.0,
    });
    lm.media_volume_bar_rect = Some(Rect {
        x: 67.0,
        y: 130.0,
        w: 74.0,
        h: 20.0,
    });

    assert_eq!(lm.hover_zone_key(30.0, 30.0), Some(0));
    assert_eq!(lm.hover_zone_key(120.0, 30.0), Some(1));
    assert_eq!(lm.hover_zone_key(10.0, 10.0), None);
    assert_eq!(lm.hover_zone_key(120.0, 108.0), Some(usize::MAX));
    assert_eq!(lm.hover_zone_key(90.0, 140.0), Some(usize::MAX - 1));
}

#[test]
fn test_media_volume_rects_non_overlapping() {
    let cur_x = 100.0;
    let cur_y = 0.0;
    let cur_w = 392.0;
    let (mute_rect, slider_rect, track_x, track_w) =
        LayoutManager::media_volume_rects(cur_x, cur_y, cur_w);

    let lyrics_right = cur_x + 16.0 + 24.0;
    let prev_left = cur_x + cur_w * 0.5 - 48.0;

    assert!(mute_rect.x > lyrics_right);
    assert!(slider_rect.x > mute_rect.x + mute_rect.w);
    assert!(slider_rect.x + slider_rect.w < prev_left);
    assert!(track_x >= slider_rect.x);
    assert!(track_x + track_w <= slider_rect.x + slider_rect.w);
}

#[test]
fn test_render_update_card_states_and_hit_targets() {
    let tr = TextRenderer::new();
    let lyrics = SyncedLyrics::default();
    let states = [
        UpdateCardState::Available {
            tag: "v3.0.2".to_string(),
            title: "Liquid Glass Updater Card".to_string(),
            size_bytes: Some(1_297_920),
        },
        UpdateCardState::Downloading {
            tag: "v3.0.2".to_string(),
            downloaded_bytes: 512_000,
            total_bytes: Some(1_297_920),
            percent: 39,
        },
        UpdateCardState::Verifying {
            tag: "v3.0.2".to_string(),
        },
        UpdateCardState::Installing {
            tag: "v3.0.2".to_string(),
        },
        UpdateCardState::Failed {
            tag: "v3.0.2".to_string(),
            error: "Network timeout while downloading".to_string(),
        },
    ];

    for bg_pixel in [0xFF101828u32, 0xFFF8FAFCu32] {
        let mut bd = BackdropBlur::new(820, 240);
        bd.raw_buffer.fill(bg_pixel);
        bd.apply_optical_blur(2);

        for card in &states {
            let mut state = IslandState::new_for_test();
            state.show_update_card(card.clone());
            let mut lm = LayoutManager::new();
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            assert_eq!((tw, th, tr_val), (432.0, 124.0, 24.0));

            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;

            let mut buf = PixelBuffer::new(820, 200);
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, Some(&bd));

            assert!(
                buf.data.iter().any(|&px| px != 0),
                "Update card must render visible pixels"
            );

            match card {
                UpdateCardState::Available { .. } | UpdateCardState::Failed { .. } => {
                    assert_eq!(lm.click_targets.len(), 2);
                    let (r0, a0) = &lm.click_targets[0];
                    let (r1, a1) = &lm.click_targets[1];
                    assert_eq!(*a0, ClickAction::DismissUpdateCard);
                    assert_eq!(*a1, ClickAction::ConfirmInstallUpdate);
                    assert!(
                        r0.x >= tx
                            && r0.y >= ty
                            && r0.x + r0.w <= tx + tw
                            && r0.y + r0.h <= ty + th
                    );
                    assert!(
                        r1.x >= tx
                            && r1.y >= ty
                            && r1.x + r1.w <= tx + tw
                            && r1.y + r1.h <= ty + th
                    );
                    assert!(r0.x + r0.w < r1.x, "Buttons must not overlap");
                }
                UpdateCardState::Downloading { .. }
                | UpdateCardState::Verifying { .. }
                | UpdateCardState::Installing { .. } => {
                    assert!(
                        lm.click_targets.is_empty(),
                        "Active transfer/install states must not expose action buttons"
                    );
                }
            }
        }
    }

    if let Some(out_path) = std::env::var_os("NDI_UPDATE_CARD_PREVIEW_BMP") {
        let preview_states = [
            (
                UpdateCardState::Available {
                    tag: "v3.0.2".to_string(),
                    title: "Liquid Glass Updater Card & Live Progress Bar".to_string(),
                    size_bytes: Some(1_308_672),
                },
                0.0f32,
            ),
            (
                UpdateCardState::Downloading {
                    tag: "v3.0.2".to_string(),
                    downloaded_bytes: 811_008,
                    total_bytes: Some(1_308_672),
                    percent: 62,
                },
                0.62f32,
            ),
            (
                UpdateCardState::Verifying {
                    tag: "v3.0.2".to_string(),
                },
                1.0f32,
            ),
            (
                UpdateCardState::Installing {
                    tag: "v3.0.2".to_string(),
                },
                1.0f32,
            ),
            (
                UpdateCardState::Failed {
                    tag: "v3.0.2".to_string(),
                    error: "Network timeout while contacting GitHub Releases".to_string(),
                },
                0.0f32,
            ),
        ];

        let sample_bg = |col: usize, u: f32, v: f32| -> u32 {
            if col == 0 {
                // Rich midnight gradient with subtle diagonal teal/indigo glow
                let base_r = 14.0 + (32.0 - 14.0) * (0.45 * u + 0.55 * v);
                let base_g = 22.0 + (46.0 - 22.0) * (0.45 * u + 0.55 * v);
                let base_b = 38.0 + (74.0 - 38.0) * (0.45 * u + 0.55 * v);
                let dx1 = (u - 0.28) * 1.6;
                let dy1 = v - 0.35;
                let g1 = (-(dx1 * dx1 + dy1 * dy1) * 3.8).exp();
                let dx2 = (u - 0.78) * 1.5;
                let dy2 = v - 0.72;
                let g2 = (-(dx2 * dx2 + dy2 * dy2) * 3.2).exp();
                let r = (base_r + g1 * 18.0 + g2 * 44.0).clamp(0.0, 255.0) as u32;
                let g = (base_g + g1 * 64.0 + g2 * 30.0).clamp(0.0, 255.0) as u32;
                let b = (base_b + g1 * 88.0 + g2 * 96.0).clamp(0.0, 255.0) as u32;
                0xFF00_0000 | (r << 16) | (g << 8) | b
            } else {
                // Bright daylight sky/cloud gradient with subtle warm cream/blue tint
                let base_r = 226.0 + (248.0 - 226.0) * (0.4 * u + 0.6 * v);
                let base_g = 238.0 + (250.0 - 238.0) * (0.4 * u + 0.6 * v);
                let base_b = 250.0 + (252.0 - 250.0) * (0.4 * u + 0.6 * v);
                let dx1 = (u - 0.24) * 1.5;
                let dy1 = v - 0.30;
                let g1 = (-(dx1 * dx1 + dy1 * dy1) * 3.5).exp();
                let dx2 = (u - 0.80) * 1.4;
                let dy2 = v - 0.76;
                let g2 = (-(dx2 * dx2 + dy2 * dy2) * 3.2).exp();
                let r = (base_r - g1 * 28.0 + g2 * 10.0).clamp(0.0, 255.0) as u32;
                let g = (base_g - g1 * 6.0 + g2 * 2.0).clamp(0.0, 255.0) as u32;
                let b = (base_b + g1 * 10.0 - g2 * 16.0).clamp(0.0, 255.0) as u32;
                0xFF00_0000 | (r << 16) | (g << 8) | b
            }
        };

        let tile_lw = 472usize;
        let tile_lh = 148usize;
        let scale = 2.0f32;
        let tile_pw = (tile_lw as f32 * scale) as usize; // 944
        let tile_ph = (tile_lh as f32 * scale) as usize; // 296
        let gap = 12usize;
        let cols = 2usize;
        let rows = preview_states.len();
        let sheet_w = cols * tile_pw + (cols + 1) * gap;
        let sheet_h = rows * tile_ph + (rows + 1) * gap;
        let mut sheet = vec![0xFF1F_2937u32; sheet_w * sheet_h];

        for (row, (card, prog)) in preview_states.iter().enumerate() {
            for col in 0..cols {
                let mut bd = BackdropBlur::new_scaled(tile_pw, tile_ph, scale);
                let bdw = bd.width;
                let bdh = bd.height;
                for by in 0..bdh {
                    let v = by as f32 / (bdh.saturating_sub(1).max(1) as f32);
                    for bx in 0..bdw {
                        let u = bx as f32 / (bdw.saturating_sub(1).max(1) as f32);
                        bd.raw_buffer[by * bdw + bx] = sample_bg(col, u, v);
                    }
                }
                bd.apply_optical_blur(6);

                let mut state = IslandState::new_for_test();
                state.shape = IslandShape::FloatingPill;
                if col == 0 {
                    state.glass_theme = crate::ui::state::GlassTheme::DarkObsidian;
                    state.theme_spring.snap_to(1.0);
                } else {
                    state.glass_theme = crate::ui::state::GlassTheme::FrostedLight;
                    state.theme_spring.snap_to(0.0);
                }
                state.show_update_card(card.clone());
                state.update_progress_spring.snap_to(*prog);

                let mut lm = LayoutManager::new();
                let (tx, _ty, tw, th, tr_val) = lm.compute_target_geometry(tile_lw as f32, &state);
                let ty = (tile_lh as f32 - th) * 0.5;
                let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
                springs.x.current = tx;
                springs.y.current = ty;
                springs.width.current = tw;
                springs.height.current = th;
                springs.corner_radius.current = tr_val;
                springs.opacity.current = 1.0;

                let mut buf = PixelBuffer::new_scaled(tile_lw, tile_lh, scale);
                lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, Some(&bd));

                let ox = gap + col * (tile_pw + gap);
                let oy = gap + row * (tile_ph + gap);
                for py in 0..tile_ph {
                    let v = py as f32 / (tile_ph.saturating_sub(1).max(1) as f32);
                    for px in 0..tile_pw {
                        let u = px as f32 / (tile_pw.saturating_sub(1).max(1) as f32);
                        let bg = sample_bg(col, u, v);
                        let src = buf.data[py * tile_pw + px];
                        let sa = (src >> 24) & 0xFF;
                        let out = if sa == 255 {
                            src
                        } else if sa == 0 {
                            bg
                        } else {
                            let inv_a = 255 - sa;
                            let sr = (src >> 16) & 0xFF;
                            let sg = (src >> 8) & 0xFF;
                            let sb = src & 0xFF;
                            let br = (bg >> 16) & 0xFF;
                            let bg_c = (bg >> 8) & 0xFF;
                            let bb = bg & 0xFF;
                            let r = (sr + (br * inv_a) / 255).min(255);
                            let g = (sg + (bg_c * inv_a) / 255).min(255);
                            let b = (sb + (bb * inv_a) / 255).min(255);
                            0xFF00_0000 | (r << 16) | (g << 8) | b
                        };
                        sheet[(oy + py) * sheet_w + (ox + px)] = out;
                    }
                }
            }
        }

        // Write 32-bit uncompressed top-down BMP
        let w_u32 = sheet_w as u32;
        let h_u32 = sheet_h as u32;
        let file_size = 54 + w_u32 * h_u32 * 4;
        let mut bytes = Vec::with_capacity(file_size as usize);
        bytes.extend_from_slice(b"BM");
        bytes.extend_from_slice(&file_size.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&54u32.to_le_bytes());
        bytes.extend_from_slice(&40u32.to_le_bytes());
        bytes.extend_from_slice(&w_u32.to_le_bytes());
        bytes.extend_from_slice(&(-(sheet_h as i32)).to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&(w_u32 * h_u32 * 4).to_le_bytes());
        bytes.extend_from_slice(&[0u8; 16]);
        for px in sheet {
            bytes.extend_from_slice(&px.to_le_bytes());
        }
        std::fs::write(&out_path, bytes).expect("failed to write preview BMP");
    }
}

#[test]
fn test_render_weather_city_pin_ui_states() {
    let tr = TextRenderer::new();
    let lyrics = SyncedLyrics::default();

    let make_state = |mode_idx: usize, is_light: bool| -> IslandState {
        let mut s = IslandState::new();
        s.shape = IslandShape::FloatingPill;
        s.mode = IslandMode::Expanded(ExpandedPage::Weather);
        s.active_page = ExpandedPage::Weather;
        s.dock_pos.snap_to(ExpandedPage::Weather.to_index() as f32);
        s.weather.is_loaded = true;
        s.weather.is_offline = false;
        s.weather.is_day = is_light;
        s.weather.temperature = 24.0;
        s.weather.apparent_temperature = 26.0;
        s.weather.temp_max = 27.0;
        s.weather.temp_min = 19.0;
        s.weather.relative_humidity = 72;
        s.weather.wind_speed = 9.4;
        s.weather.weather_code = 2;
        s.weather.city = "Harborview".to_string();
        if is_light {
            s.glass_theme = crate::ui::state::GlassTheme::FrostedLight;
            s.theme_spring.snap_to(0.0);
        } else {
            s.glass_theme = crate::ui::state::GlassTheme::DarkObsidian;
            s.theme_spring.snap_to(1.0);
        }
        match mode_idx {
            0 => {}
            1 => {
                s.start_weather_city_input();
                s.weather_is_manual = true;
                s.weather_city_input.set_text("Tokyo, Japan");
            }
            2 => {
                s.start_weather_city_input();
                s.weather_city_input.set_text("Wakanda999");
                s.weather_city_error = Some("City not found. Try 'City, Country'".to_string());
            }
            _ => {
                s.start_weather_city_input();
                s.weather_city_input.set_text("Seoul");
                s.weather_city_searching = true;
            }
        }
        s
    };

    for is_light in [false, true] {
        let bg_pixel = if is_light {
            0xFFF0_F5FAu32
        } else {
            0xFF12_1C2Eu32
        };
        let mut bd = BackdropBlur::new(820, 240);
        bd.raw_buffer.fill(bg_pixel);
        bd.apply_optical_blur(2);

        for mode_idx in 0..4 {
            let state = make_state(mode_idx, is_light);
            let mut lm = LayoutManager::new();
            let (tx, ty, tw, th, tr_val) = lm.compute_target_geometry(820.0, &state);
            assert_eq!((tw, th, tr_val), (420.0, 160.0, 24.0));
            let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
            springs.x.current = tx;
            springs.y.current = ty;
            springs.width.current = tw;
            springs.height.current = th;
            springs.corner_radius.current = tr_val;
            springs.opacity.current = 1.0;

            let mut buf = PixelBuffer::new(820, 200);
            lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, Some(&bd));
            assert!(buf.data.iter().any(|&px| px != 0));

            match mode_idx {
                0 => {
                    assert!(
                        lm.click_targets
                            .iter()
                            .any(|(_, a)| *a == ClickAction::WeatherPromptCity)
                    );
                    assert!(
                        lm.click_targets
                            .iter()
                            .any(|(_, a)| *a == ClickAction::RefreshWeather)
                    );
                    assert!(
                        !lm.click_targets
                            .iter()
                            .any(|(_, a)| *a == ClickAction::WeatherCommitCity)
                    );
                }
                1 | 2 => {
                    assert!(
                        lm.click_targets
                            .iter()
                            .any(|(_, a)| *a == ClickAction::WeatherFocusCityInput)
                    );
                    assert!(
                        lm.click_targets
                            .iter()
                            .any(|(_, a)| *a == ClickAction::WeatherCommitCity)
                    );
                    assert!(
                        lm.click_targets
                            .iter()
                            .any(|(_, a)| *a == ClickAction::WeatherCancelCity)
                    );
                    assert!(
                        lm.click_targets
                            .iter()
                            .any(|(_, a)| *a == ClickAction::WeatherUseAutoLocation)
                    );
                    for (r, _) in &lm.click_targets {
                        assert!(
                            r.x >= tx && r.y >= ty && r.x + r.w <= tx + tw && r.y + r.h <= ty + th,
                            "Hit target {:?} escaped weather card bounds ({}, {}, {}, {})",
                            r,
                            tx,
                            ty,
                            tw,
                            th
                        );
                    }
                }
                _ => {
                    assert!(
                        !lm.click_targets
                            .iter()
                            .any(|(_, a)| *a == ClickAction::WeatherCommitCity)
                    );
                    assert!(
                        lm.click_targets
                            .iter()
                            .any(|(_, a)| *a == ClickAction::WeatherCancelCity)
                    );
                }
            }
        }
    }

    if let Some(out_path) = std::env::var_os("NDI_WEATHER_PIN_PREVIEW_BMP") {
        let sample_bg = |col: usize, u: f32, v: f32| -> u32 {
            if col == 0 {
                let base_r = 14.0 + (32.0 - 14.0) * (0.45 * u + 0.55 * v);
                let base_g = 22.0 + (46.0 - 22.0) * (0.45 * u + 0.55 * v);
                let base_b = 38.0 + (74.0 - 38.0) * (0.45 * u + 0.55 * v);
                let dx1 = (u - 0.25) * 1.6;
                let dy1 = v - 0.35;
                let g1 = (-(dx1 * dx1 + dy1 * dy1) * 3.8).exp();
                let dx2 = (u - 0.78) * 1.5;
                let dy2 = v - 0.72;
                let g2 = (-(dx2 * dx2 + dy2 * dy2) * 3.2).exp();
                let r = (base_r + g1 * 18.0 + g2 * 44.0).clamp(0.0, 255.0) as u32;
                let g = (base_g + g1 * 64.0 + g2 * 30.0).clamp(0.0, 255.0) as u32;
                let b = (base_b + g1 * 88.0 + g2 * 96.0).clamp(0.0, 255.0) as u32;
                0xFF00_0000 | (r << 16) | (g << 8) | b
            } else {
                let base_r = 226.0 + (248.0 - 226.0) * (0.4 * u + 0.6 * v);
                let base_g = 238.0 + (250.0 - 238.0) * (0.4 * u + 0.6 * v);
                let base_b = 250.0 + (252.0 - 250.0) * (0.4 * u + 0.6 * v);
                let dx1 = (u - 0.24) * 1.5;
                let dy1 = v - 0.30;
                let g1 = (-(dx1 * dx1 + dy1 * dy1) * 3.5).exp();
                let r = (base_r - g1 * 28.0).clamp(0.0, 255.0) as u32;
                let g = (base_g - g1 * 6.0).clamp(0.0, 255.0) as u32;
                let b = (base_b + g1 * 10.0).clamp(0.0, 255.0) as u32;
                0xFF00_0000 | (r << 16) | (g << 8) | b
            }
        };

        let tile_lw = 460usize;
        let tile_lh = 184usize;
        let scale = 2.0f32;
        let tile_pw = (tile_lw as f32 * scale) as usize;
        let tile_ph = (tile_lh as f32 * scale) as usize;
        let gap = 12usize;
        let cols = 2usize;
        let rows = 4usize;
        let sheet_w = cols * tile_pw + (cols + 1) * gap;
        let sheet_h = rows * tile_ph + (rows + 1) * gap;
        let mut sheet = vec![0xFF1F_2937u32; sheet_w * sheet_h];

        for row in 0..rows {
            for col in 0..cols {
                let mut bd = BackdropBlur::new_scaled(tile_pw, tile_ph, scale);
                let bdw = bd.width;
                let bdh = bd.height;
                for by in 0..bdh {
                    let v = by as f32 / (bdh.saturating_sub(1).max(1) as f32);
                    for bx in 0..bdw {
                        let u = bx as f32 / (bdw.saturating_sub(1).max(1) as f32);
                        bd.raw_buffer[by * bdw + bx] = sample_bg(col, u, v);
                    }
                }
                bd.apply_optical_blur(6);

                let state = make_state(row, col == 1);
                let mut lm = LayoutManager::new();
                let (tx, _ty, tw, th, tr_val) = lm.compute_target_geometry(tile_lw as f32, &state);
                let ty = (tile_lh as f32 - th) * 0.5;
                let mut springs = SpringRect::new(tx, ty, tw, th, tr_val);
                springs.x.current = tx;
                springs.y.current = ty;
                springs.width.current = tw;
                springs.height.current = th;
                springs.corner_radius.current = tr_val;
                springs.opacity.current = 1.0;

                let mut buf = PixelBuffer::new_scaled(tile_lw, tile_lh, scale);
                lm.render(&mut buf, &tr, &springs, &state, &lyrics, None, Some(&bd));

                let ox = gap + col * (tile_pw + gap);
                let oy = gap + row * (tile_ph + gap);
                for py in 0..tile_ph {
                    let v = py as f32 / (tile_ph.saturating_sub(1).max(1) as f32);
                    for px in 0..tile_pw {
                        let u = px as f32 / (tile_pw.saturating_sub(1).max(1) as f32);
                        let bg = sample_bg(col, u, v);
                        let src = buf.data[py * tile_pw + px];
                        let sa = (src >> 24) & 0xFF;
                        let out = if sa == 255 {
                            src
                        } else if sa == 0 {
                            bg
                        } else {
                            let inv_a = 255 - sa;
                            let sr = (src >> 16) & 0xFF;
                            let sg = (src >> 8) & 0xFF;
                            let sb = src & 0xFF;
                            let br = (bg >> 16) & 0xFF;
                            let bg_c = (bg >> 8) & 0xFF;
                            let bb = bg & 0xFF;
                            let r = (sr + (br * inv_a) / 255).min(255);
                            let g = (sg + (bg_c * inv_a) / 255).min(255);
                            let b = (sb + (bb * inv_a) / 255).min(255);
                            0xFF00_0000 | (r << 16) | (g << 8) | b
                        };
                        sheet[(oy + py) * sheet_w + (ox + px)] = out;
                    }
                }
            }
        }

        let w_u32 = sheet_w as u32;
        let h_u32 = sheet_h as u32;
        let file_size = 54 + w_u32 * h_u32 * 4;
        let mut bytes = Vec::with_capacity(file_size as usize);
        bytes.extend_from_slice(b"BM");
        bytes.extend_from_slice(&file_size.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&54u32.to_le_bytes());
        bytes.extend_from_slice(&40u32.to_le_bytes());
        bytes.extend_from_slice(&w_u32.to_le_bytes());
        bytes.extend_from_slice(&(-(sheet_h as i32)).to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&(w_u32 * h_u32 * 4).to_le_bytes());
        bytes.extend_from_slice(&[0u8; 16]);
        for px in sheet {
            bytes.extend_from_slice(&px.to_le_bytes());
        }
        std::fs::write(&out_path, bytes).expect("failed to write weather pin preview BMP");
    }
}

#[test]
fn test_resting_and_closed_click_targets_not_shadowed() {
    let mut lm = LayoutManager::new();
    let tr = TextRenderer::new();
    let mut buf = PixelBuffer::new(820, 200);
    let mut state = IslandState::new_for_test();
    state.privacy.mic_active = true;
    state.media_info.is_playing = false;

    // Resting mode: mic dot and weather badge must take priority over full-island NextPage
    lm.render_resting(&mut buf, &tr, 282.0, 8.0, 256.0, 32.0, &state, 1.0, None);
    let mic_target = lm
        .click_targets
        .iter()
        .find(|(_, a)| *a == ClickAction::ToggleMicMute)
        .map(|(r, _)| *r)
        .expect("mic click target registered in resting mode");
    assert_eq!(
        lm.handle_click(
            mic_target.x + mic_target.w * 0.5,
            mic_target.y + mic_target.h * 0.5
        ),
        Some(ClickAction::ToggleMicMute)
    );
    let weather_target = lm
        .click_targets
        .iter()
        .find(|(_, a)| *a == ClickAction::SelectPage(ExpandedPage::Weather))
        .map(|(r, _)| *r)
        .expect("weather click target registered in resting mode");
    assert_eq!(
        lm.handle_click(
            weather_target.x + weather_target.w * 0.5,
            weather_target.y + weather_target.h * 0.5
        ),
        Some(ClickAction::SelectPage(ExpandedPage::Weather))
    );

    // Closed mode: same invariant
    lm.click_targets.clear();
    lm.render_closed(&mut buf, &tr, 282.0, 8.0, 256.0, 32.0, &state, 1.0, None);
    let mic_closed = lm
        .click_targets
        .iter()
        .find(|(_, a)| *a == ClickAction::ToggleMicMute)
        .map(|(r, _)| *r)
        .expect("mic click target registered in closed mode");
    assert_eq!(
        lm.handle_click(
            mic_closed.x + mic_closed.w * 0.5,
            mic_closed.y + mic_closed.h * 0.5
        ),
        Some(ClickAction::ToggleMicMute)
    );
    let weather_closed = lm
        .click_targets
        .iter()
        .find(|(_, a)| *a == ClickAction::SelectPage(ExpandedPage::Weather))
        .map(|(r, _)| *r)
        .expect("weather click target registered in closed mode");
    assert_eq!(
        lm.handle_click(
            weather_closed.x + weather_closed.w * 0.5,
            weather_closed.y + weather_closed.h * 0.5
        ),
        Some(ClickAction::SelectPage(ExpandedPage::Weather))
    );
}
