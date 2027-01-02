use super::*;

#[test]
fn test_natural_language_todo_extraction() {
    assert_eq!(
        extract_todo_intent(
            "tambahin to-do list beli telur dan susu",
            "tambahin to-do list beli telur dan susu"
        ),
        Some("Beli telur dan susu".to_string())
    );

    assert_eq!(
        extract_todo_intent("tambah tugas belajar rust", "tambah tugas belajar rust"),
        Some("Belajar rust".to_string())
    );

    assert_eq!(
        extract_todo_intent(
            "tolong ingatkan saya besok pagi ada meeting ya",
            "tolong ingatkan saya besok pagi ada meeting ya"
        ),
        Some("Besok pagi ada meeting".to_string())
    );

    assert_eq!(
        extract_todo_intent(
            "catat tugas belanja bulanan dong",
            "catat tugas belanja bulanan dong"
        ),
        Some("Belanja bulanan".to_string())
    );

    assert_eq!(
        extract_todo_intent("todo Beli kopi", "todo Beli kopi"),
        Some("Beli kopi".to_string())
    );

    // General chat should not be matched
    assert_eq!(
        extract_todo_intent(
            "siapa presiden pertama indonesia",
            "siapa presiden pertama indonesia"
        ),
        None
    );
}

#[test]
fn test_natural_language_timer_extraction() {
    assert_eq!(extract_timer_intent("timer 25"), Some(25));
    assert_eq!(extract_timer_intent("pasang timer 15 menit"), Some(15));
    assert_eq!(
        extract_timer_intent("tolong setel timer 20 menit dong"),
        Some(20)
    );
    assert_eq!(extract_timer_intent("bikin timer 5 menit"), Some(5));
    assert_eq!(extract_timer_intent("mulai pomodoro 25 menit"), Some(25));
    assert_eq!(extract_timer_intent("berapa lama membuat kopi?"), None);
}

#[test]
fn test_frame_period_ns_for_hz() {
    assert_eq!(frame_period_ns_for_hz(0), 16_666_666);
    assert_eq!(frame_period_ns_for_hz(30), 33_333_333);
    assert_eq!(frame_period_ns_for_hz(60), 16_666_666);
    assert_eq!(frame_period_ns_for_hz(120), 8_333_333);
    assert_eq!(frame_period_ns_for_hz(144), 6_944_444);
    assert_eq!(frame_period_ns_for_hz(180), 5_555_555);
    assert_eq!(frame_period_ns_for_hz(240), 4_166_666);
}

#[test]
fn test_should_emit_fg_location_sync() {
    let base = (100isize, 0, 0, 1280, 720, false);
    assert!(should_emit_fg_location_sync(None, base));
    assert!(!should_emit_fg_location_sync(Some(base), base));
    assert!(should_emit_fg_location_sync(
        Some(base),
        (200isize, 0, 0, 1280, 720, false)
    ));
    assert!(should_emit_fg_location_sync(
        Some(base),
        (100isize, 0, 0, 1536, 960, false)
    ));
    assert!(should_emit_fg_location_sync(
        Some(base),
        (100isize, 0, 0, 1280, 720, true)
    ));
}

#[test]
fn test_mode_shows_live_audio_wave() {
    let wave_modes = [
        IslandMode::Closed,
        IslandMode::Expanded(ExpandedPage::Music),
        IslandMode::Expanded(ExpandedPage::Weather),
        IslandMode::Expanded(ExpandedPage::ToDo),
        IslandMode::Expanded(ExpandedPage::Calendar),
        IslandMode::Expanded(ExpandedPage::Timer),
        IslandMode::Expanded(ExpandedPage::Tools),
    ];
    for mode in &wave_modes {
        assert!(mode_shows_live_audio_wave(mode, true));
        assert!(!mode_shows_live_audio_wave(mode, false));
    }

    let no_wave_modes = [
        IslandMode::Resting,
        IslandMode::Lyrics,
        IslandMode::Expanded(ExpandedPage::Shelf),
        IslandMode::Expanded(ExpandedPage::Assistant),
        IslandMode::Notification(ui::NotificationKind::Volume {
            level: 50,
            muted: false,
        }),
        IslandMode::Update(UpdateCardState::Available {
            tag: "v3.0.2".to_string(),
            title: "UI Polish".to_string(),
            size_bytes: Some(1_297_920),
        }),
    ];
    for mode in &no_wave_modes {
        assert!(!mode_shows_live_audio_wave(mode, true));
        assert!(!mode_shows_live_audio_wave(mode, false));
    }
}

#[test]
fn test_compute_physics_dt() {
    // Normal active frame within 50ms passes through clamped
    assert!((compute_physics_dt(0.016, true, false, 60) - 0.016).abs() < 1e-5);
    assert!((compute_physics_dt(0.008, true, false, 144) - 0.008).abs() < 1e-5);
    assert!((compute_physics_dt(0.25, true, false, 60) - 0.05).abs() < 1e-5);

    // Waking from long idle gap uses one crisp monitor step
    let dt_144 = compute_physics_dt(2.5, false, false, 144);
    assert!((dt_144 - (1.0 / 144.0)).abs() < 1e-5);

    // Modal dismissal reset uses one crisp monitor step
    let dt_reset = compute_physics_dt(0.04, true, true, 120);
    assert!((dt_reset - (1.0 / 120.0)).abs() < 1e-5);
}

#[test]
fn test_compute_media_volume_drag() {
    let (cur_x, cur_y, cur_w) = (100.0, 0.0, 392.0);
    let (_, _, track_x, track_w) = LayoutManager::media_volume_rects(cur_x, cur_y, cur_w);

    let (frac0, pct0) = compute_media_volume_drag(track_x, cur_x, cur_y, cur_w);
    assert_eq!(frac0, 0.0);
    assert_eq!(pct0, 0.0);

    let (frac_mid, pct_mid) =
        compute_media_volume_drag(track_x + track_w * 0.5, cur_x, cur_y, cur_w);
    assert!((frac_mid - 0.5).abs() < 1e-5);
    assert!((pct_mid - 50.0).abs() < 1e-3);

    let (frac1, pct1) = compute_media_volume_drag(track_x + track_w, cur_x, cur_y, cur_w);
    assert_eq!(frac1, 1.0);
    assert_eq!(pct1, 100.0);

    // Out-of-bounds clicks inside padding clamp cleanly to [0, 100]
    assert_eq!(
        compute_media_volume_drag(track_x - 20.0, cur_x, cur_y, cur_w),
        (0.0, 0.0)
    );
    assert_eq!(
        compute_media_volume_drag(track_x + track_w + 25.0, cur_x, cur_y, cur_w),
        (1.0, 100.0)
    );
}

#[test]
fn test_is_host_backdrop_black_box() {
    // Matches user screenshot: wallpaper lum ~50-61, Frosted Light black box ~9-13
    assert!(is_host_backdrop_black_box(
        Some(55.0),
        Some(60.8),
        12.8,
        0.0
    ));
    assert!(is_host_backdrop_black_box(None, Some(60.8), 9.0, 0.0));
    // Dark Obsidian black box over visibly non-black desktop
    assert!(is_host_backdrop_black_box(Some(50.0), Some(52.0), 3.0, 1.0));
    assert!(is_host_backdrop_black_box(Some(50.0), Some(52.0), 9.0, 1.0));

    // Healthy translucent glass must never trip
    assert!(!is_host_backdrop_black_box(
        Some(55.0),
        Some(60.8),
        52.0,
        0.0
    ));
    assert!(!is_host_backdrop_black_box(
        Some(30.0),
        Some(30.0),
        26.7,
        1.0
    ));
    // Very dark wallpaper must never false-positive
    assert!(!is_host_backdrop_black_box(Some(8.0), Some(10.0), 4.0, 0.0));
    assert!(!is_host_backdrop_black_box(
        Some(60.0),
        Some(12.0),
        9.0,
        0.0
    ));
    assert!(!is_host_backdrop_black_box(None, None, 0.0, 0.0));
}

#[test]
fn test_evaluate_frame_schedule_clamps_stale_30hz_deadline() {
    use std::time::Duration;
    let now = Instant::now();
    let period_180hz = Duration::from_nanos(frame_period_ns_for_hz(180));
    let stale_30hz_dl = now + Duration::from_millis(28);
    let last_tick = now - Duration::from_millis(5);

    let (should_tick, clamped_dl) = evaluate_frame_schedule(
        now,
        Some(stale_30hz_dl),
        Some(last_tick),
        period_180hz,
        false,
        true,
    );
    assert!(
        should_tick,
        "waking from 30Hz to 180Hz must tick immediately"
    );
    assert!(
        clamped_dl.unwrap() <= now + period_180hz,
        "stale 30Hz deadline must be clamped to 180Hz period"
    );

    // Rate upgrade without wake_now flag still clamps and ticks once half-frame elapsed
    let (should_tick_upgrade, clamped_upgrade) = evaluate_frame_schedule(
        now,
        Some(stale_30hz_dl),
        Some(last_tick),
        period_180hz,
        false,
        false,
    );
    assert!(should_tick_upgrade);
    assert!(clamped_upgrade.unwrap() <= now + period_180hz);

    // Normal 180Hz pacing inside deadline with no wake must wait
    let on_time_dl = now + Duration::from_millis(4);
    let recent_tick = now - Duration::from_millis(1);
    let (should_wait, kept_dl) = evaluate_frame_schedule(
        now,
        Some(on_time_dl),
        Some(recent_tick),
        period_180hz,
        false,
        false,
    );
    assert!(!should_wait);
    assert_eq!(kept_dl, Some(on_time_dl));
}

#[test]
fn test_dock_target_hz_gpu_vs_gdi() {
    assert_eq!(dock_target_hz(60, true), 60);
    assert_eq!(dock_target_hz(144, true), 144);
    assert_eq!(dock_target_hz(180, true), 180);
    assert_eq!(dock_target_hz(240, true), 240);
    assert_eq!(dock_target_hz(500, true), 360);
    assert_eq!(dock_target_hz(30, true), 60);

    // GDI / CPU blur fallback stays capped at 60Hz
    assert_eq!(dock_target_hz(60, false), 60);
    assert_eq!(dock_target_hz(144, false), 60);
    assert_eq!(dock_target_hz(180, false), 60);
    assert_eq!(dock_target_hz(240, false), 60);
}
