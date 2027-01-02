//! High-refresh animation loop, frame pacing, GPU backdrop lifecycle, and luminance probing.
use super::*;

pub(super) fn frame_period_ns_for_hz(hz: u32) -> u64 {
    let clamped = if hz == 0 { 60 } else { hz.clamp(30, 360) };
    1_000_000_000u64 / (clamped as u64)
}

/// Computes whether a frame should tick right now and returns the adjusted deadline.
/// Clamps stale deadlines left over from slower cadences (e.g. 30Hz resting wave -> 180Hz hover)
/// so waking to a higher refresh rate never stalls up to 33ms.
pub(super) fn evaluate_frame_schedule(
    now: Instant,
    next_dl: Option<Instant>,
    last_tick: Option<Instant>,
    frame_period: std::time::Duration,
    timer_due: bool,
    wake_now: bool,
) -> (bool, Option<Instant>) {
    match next_dl {
        None => {
            if let Some(prev) = last_tick {
                let min_gap = if wake_now {
                    frame_period / 2
                } else {
                    frame_period
                };
                if now.saturating_duration_since(prev) < min_gap {
                    (false, Some(prev + frame_period))
                } else {
                    (true, None)
                }
            } else {
                (true, None)
            }
        }
        Some(dl) => {
            let clamped_dl = if dl > now + frame_period {
                now + frame_period
            } else {
                dl
            };
            let rate_upgraded = clamped_dl < dl;
            let min_gap_ok = last_tick
                .map(|prev| now.saturating_duration_since(prev) >= frame_period / 2)
                .unwrap_or(true);
            if timer_due || now >= clamped_dl || ((wake_now || rate_upgraded) && min_gap_ok) {
                (true, Some(clamped_dl))
            } else {
                (false, Some(clamped_dl))
            }
        }
    }
}

#[inline]
pub(super) fn mode_shows_live_audio_wave(mode: &IslandMode, is_playing: bool) -> bool {
    is_playing
        && matches!(
            mode,
            IslandMode::Closed
                | IslandMode::Expanded(
                    ExpandedPage::Music
                        | ExpandedPage::Weather
                        | ExpandedPage::ToDo
                        | ExpandedPage::Calendar
                        | ExpandedPage::Timer
                        | ExpandedPage::Tools
                )
        )
}

#[inline]
pub(super) fn compute_physics_dt(
    raw_dt: f32,
    was_animating: bool,
    reset_dt: bool,
    monitor_hz: u32,
) -> f32 {
    let frame_step = (1.0 / (monitor_hz.max(60) as f32)).min(1.0 / 60.0);
    if reset_dt || (!was_animating && raw_dt > 0.05) {
        frame_step
    } else {
        raw_dt.clamp(0.0, 0.05)
    }
}

#[inline]
pub(super) fn refresh_monitor_hz(hwnd: HWND, app: &mut App) {
    let hz = system::display::get_monitor_refresh_rate_for_window(hwnd).max(60);
    app.monitor_hz = hz;
    HIGH_FPS_HZ.store(hz, Ordering::Relaxed);
}

/// Refreshes monitor Hz for Island, Dock, and Tray windows (handles same-monitor Hz / DRR changes).
pub(super) fn refresh_all_monitor_hz(hwnd: HWND) {
    let (dock_hwnd, tray_hwnd) = APP.with(|__cell| {
        __cell
            .try_borrow()
            .ok()
            .and_then(|g| {
                g.as_ref().map(|app| {
                    (
                        app.dock.as_ref().map(|d| d.window.hwnd),
                        app.tray.as_ref().map(|t| t.window.hwnd),
                    )
                })
            })
            .unwrap_or((None, None))
    });
    let island_hz = system::display::get_monitor_refresh_rate_for_window(hwnd).max(60);
    let dock_hz =
        dock_hwnd.map(|h| system::display::get_monitor_refresh_rate_for_window(h).max(60));
    let tray_hz =
        tray_hwnd.map(|h| system::display::get_monitor_refresh_rate_for_window(h).max(60));
    APP.with(|__cell| {
        if let Ok(mut lock) = __cell.try_borrow_mut() {
            if let Some(app) = lock.as_mut() {
                app.monitor_hz = island_hz;
                if let (Some(dock), Some(hz)) = (app.dock.as_mut(), dock_hz) {
                    dock.monitor_hz = hz;
                }
                if let (Some(tray), Some(hz)) = (app.tray.as_mut(), tray_hz) {
                    tray.monitor_hz = hz;
                }
                if app.island_was_kinetic {
                    HIGH_FPS_HZ.store(island_hz, Ordering::Relaxed);
                }
            }
        }
    });
}

pub(super) fn request_async_luminance_probe(app: &mut App, now: Instant, force_notify: bool) {
    let show_shots = app.dock_config.show_in_screenshots;
    let dock_rect = app.dock.as_ref().and_then(|d| {
        if d.window.has_gpu_backdrop() {
            d.ui.luminance_sample_screen_rect(
                d.window.win_x,
                d.window.win_y,
                d.dpi_scale,
                show_shots,
            )
        } else {
            None
        }
    });
    let tray_rect = app.tray.as_ref().and_then(|t| {
        if t.window.has_gpu_backdrop() {
            t.ui.luminance_sample_screen_rect(
                t.window.win_x,
                t.window.win_y,
                t.dpi_scale,
                show_shots,
            )
        } else {
            None
        }
    });
    let cur_x = app.springs.x.current;
    let cur_y = app.springs.y.current;
    let cur_w = app.springs.width.current;
    let cur_h = app.springs.height.current;
    let cur_opacity = app.springs.opacity.current.clamp(0.0, 1.0);
    let sub_rect = app.island_state.sub_notification.as_ref().and_then(|sub| {
        LayoutManager::compute_sub_notification_rect(
            CANVAS_W as f32,
            cur_y + cur_h + 8.0,
            sub,
            app.island_state.sub_notif_spring.current,
            cur_opacity,
        )
        .map(|(sx, sy, sw, sh, _, _)| (sx, sy, sw, sh))
    });
    if let Some(ref probe) = app.luminance_probe {
        probe.request(
            app.window.win_x,
            app.window.win_y,
            app.window.width,
            app.window.height,
            app.dpi_scale,
            (cur_x, cur_y, cur_w, cur_h),
            sub_rect,
            dock_rect,
            tray_rect,
            force_notify,
        );
        app.last_backdrop_capture = now;
    }
}

pub(super) fn capture_backdrop_for_mode(app: &mut App) {
    let now = Instant::now();
    if app.window.has_gpu_backdrop() {
        if app.luminance_probe.is_some() {
            request_async_luminance_probe(app, now, true);
            app.luminance_reprobe_at = Some(now + std::time::Duration::from_millis(140));
            return;
        }
        app.backdrop
            .capture_luminance_only(app.window.win_x, app.window.win_y);
    } else {
        app.backdrop.capture(app.window.win_x, app.window.win_y);
        if let Some(dock) = app.dock.as_mut() {
            if !dock.window.has_gpu_backdrop() {
                dock.dirty = true;
            }
        }
        if let Some(tray) = app.tray.as_mut() {
            if !tray.window.has_gpu_backdrop() {
                tray.dirty = true;
            }
        }
    }
    app.last_backdrop_capture = now;
    app.dirty_frame = true;
}

#[inline]
pub(super) fn set_app_timer(hwnd: HWND, app: &mut App, interval_ms: u32) {
    if app.current_timer_ms != interval_ms {
        app.current_timer_ms = interval_ms;
        unsafe {
            let _ = SetTimer(hwnd, TIMER_ANIMATION_ID, interval_ms, None);
        }
    }
}

pub(super) fn flush_pending_zorder_restore(hwnd: HWND) {
    if !NEEDS_ZORDER_RESTORE.swap(false, Ordering::AcqRel) {
        return;
    }
    if IS_MENU_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: Executed strictly outside UI-thread `APP` borrows to prevent re-entrant deadlocks.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub(super) fn wake_animation(hwnd: HWND, app: &mut App) {
    // Self-healing: defer Z-order/iconic restore until outside the `APP` borrow.
    if !app.is_animating && app.settled_since.is_some() && !IS_MENU_ACTIVE.load(Ordering::Relaxed) {
        NEEDS_ZORDER_RESTORE.store(true, Ordering::Release);
    }
    if app.settled_since.is_some() {
        app.gpu_trimmed = false;
    }
    app.settled_since = None;
    let target_hz = app.monitor_hz.max(60);
    let was_slow = !app.is_animating
        || !app.island_was_kinetic
        || HIGH_FPS_HZ.load(Ordering::Relaxed) < target_hz;
    app.dirty_frame = true;
    app.island_was_kinetic = true;
    HIGH_FPS_HZ.store(target_hz, Ordering::Relaxed);
    HIGH_FPS_ACTIVE.store(true, Ordering::Release);
    if was_slow {
        WAKE_IMMEDIATE.store(true, Ordering::Release);
    }
    let timer_ms = if system::shelf::IS_SHELF_DRAG_OUT_ACTIVE.load(Ordering::Acquire) {
        16
    } else {
        250
    };
    set_app_timer(hwnd, app, timer_ms);
    if !app.is_animating {
        app.is_animating = true;
        app.reset_physics_dt_next = true;
    }
}

/// Returns the target animation refresh rate for the Dock: matches the monitor's native
/// refresh rate (60-360Hz) when GPU HostBackdropBlur is active, and caps at 60Hz on GDI
/// fallback where every frame runs BitBlt + CPU box blur.
#[inline]
pub(super) fn dock_target_hz(monitor_hz: u32, has_gpu_backdrop: bool) -> u32 {
    if has_gpu_backdrop {
        monitor_hz.clamp(60, 360)
    } else {
        60
    }
}

/// Wakes ONLY the Dock / Tray animation cadence (Dock matches monitor Hz on GPU backdrop,
/// GDI fallback and System Tray cap at 60Hz) without dirtiness or Z-order churn on the Notch.
pub(super) fn wake_dock_animation(island_hwnd: HWND, app: &mut App) {
    if app.settled_since.is_some() {
        app.gpu_trimmed = false;
    }
    app.settled_since = None;
    let target_hz = if app.island_was_kinetic {
        app.monitor_hz.max(60)
    } else if app
        .dock
        .as_ref()
        .map(|d| d.dirty || d.ui.is_kinetic())
        .unwrap_or(false)
    {
        app.dock
            .as_ref()
            .map(|d| dock_target_hz(d.monitor_hz, d.window.has_gpu_backdrop()))
            .unwrap_or(60)
    } else if app
        .tray
        .as_ref()
        .map(|t| t.dirty || t.ui.is_kinetic())
        .unwrap_or(false)
    {
        60
    } else {
        app.dock
            .as_ref()
            .map(|d| dock_target_hz(d.monitor_hz, d.window.has_gpu_backdrop()))
            .unwrap_or(60)
    };
    let was_slow = !app.is_animating || HIGH_FPS_HZ.load(Ordering::Relaxed) < target_hz;
    HIGH_FPS_HZ.store(target_hz, Ordering::Relaxed);
    HIGH_FPS_ACTIVE.store(true, Ordering::Release);
    if was_slow {
        WAKE_IMMEDIATE.store(true, Ordering::Release);
    }
    set_app_timer(island_hwnd, app, 250);
    if !app.is_animating {
        app.is_animating = true;
        app.reset_physics_dt_next = true;
    }
}

pub(super) fn schedule_backdrop_heals(app: &mut App, now: Instant, offsets_ms: &[u64]) {
    for &offset in offsets_ms {
        let target = now + std::time::Duration::from_millis(offset);
        let already_near = app.backdrop_heal_deadlines.iter().any(|existing| {
            let diff = if *existing >= target {
                existing.duration_since(target)
            } else {
                target.duration_since(*existing)
            };
            diff < std::time::Duration::from_millis(250)
        });
        if !already_near {
            app.backdrop_heal_deadlines.push(target);
        }
    }
    app.backdrop_heal_deadlines.sort_unstable();
    app.backdrop_heal_deadlines.truncate(4);
}

pub(super) fn refresh_all_gpu_backdrops(island_hwnd: HWND) {
    let sys_trans = window::win32::is_system_transparency_enabled();
    let adv_effects = window::win32::is_advanced_effects_enabled();
    let mut allow_host = true;
    let mut gpu_hwnds = Vec::with_capacity(3);
    APP.with(|__cell| {
        if let Ok(mut lock) = __cell.try_borrow_mut() {
            if let Some(app) = lock.as_mut() {
                app.last_backdrop_effects_allowed = sys_trans && adv_effects;
                allow_host = window::win32::should_use_gpu_host_backdrop(
                    sys_trans,
                    adv_effects,
                    app.island_state.is_energy_saver,
                ) && !app.host_backdrop_black_detected;
                if !allow_host {
                    app.host_backdrop_verify_at = None;
                }
                if app.window.has_gpu_compositor() {
                    gpu_hwnds.push(app.window.hwnd);
                }
                if let Some(ref dock) = app.dock {
                    if dock.window.has_gpu_compositor() {
                        gpu_hwnds.push(dock.window.hwnd);
                    }
                }
                if let Some(ref tray) = app.tray {
                    if tray.window.has_gpu_compositor() {
                        gpu_hwnds.push(tray.window.hwnd);
                    }
                }
            }
        }
    });

    // Re-apply DWM attributes & SWP_FRAMECHANGED OUTSIDE APP.lock() to avoid re-entrant deadlocks.
    for gh in gpu_hwnds {
        if allow_host {
            window::win32::reapply_hwnd_host_backdrop(gh);
        } else {
            window::win32::disable_hwnd_host_backdrop(gh);
        }
    }

    APP.with(|__cell| {
        if let Ok(mut lock) = __cell.try_borrow_mut() {
            if let Some(app) = lock.as_mut() {
                let now = Instant::now();
                let reset_ts = now
                    .checked_sub(std::time::Duration::from_secs(10))
                    .unwrap_or(app.boot_time);
                let show_in_screenshots = app.dock_config.show_in_screenshots;

                let island_was_enabled = app.window.has_gpu_backdrop();
                app.window.set_gpu_host_backdrop_enabled(allow_host);
                if allow_host && island_was_enabled {
                    app.window.refresh_gpu_backdrop_brushes();
                }
                let island_gpu_bd = app.window.has_gpu_backdrop();
                app.layout.use_gpu_backdrop = island_gpu_bd;
                app.backdrop.set_probe_only(
                    island_gpu_bd,
                    app.window.width,
                    app.window.height,
                    app.dpi_scale,
                );
                if !island_gpu_bd {
                    app.backdrop.capture(app.window.win_x, app.window.win_y);
                } else if app.luminance_probe.is_none() && app.window.has_gpu_compositor() {
                    app.luminance_probe = Some(AsyncLuminanceProbe::new(
                        island_hwnd,
                        app.window.width,
                        app.window.height,
                        app.dpi_scale,
                    ));
                }
                app.prev_island_clear_rect = None;
                app.dirty_frame = true;
                app.last_backdrop_capture = reset_ts;
                app.luminance_reprobe_at = Some(now + std::time::Duration::from_millis(80));
                let mut has_dock_or_tray = false;
                if let Some(dock) = app.dock.as_mut() {
                    let dock_was_enabled = dock.window.has_gpu_backdrop();
                    dock.window.set_gpu_host_backdrop_enabled(allow_host);
                    if allow_host && dock_was_enabled {
                        dock.window.refresh_gpu_backdrop_brushes();
                    }
                    let dock_gpu_bd = dock.window.has_gpu_backdrop();
                    if !dock_was_enabled && dock_gpu_bd && show_in_screenshots {
                        app.host_backdrop_verify_at =
                            Some(now + std::time::Duration::from_millis(450));
                    }
                    dock.window.set_exclude_from_capture(!show_in_screenshots);
                    dock.ui.set_gpu_backdrop_mode(
                        dock_gpu_bd,
                        dock.window.width,
                        dock.window.height,
                        dock.dpi_scale,
                    );
                    dock.dirty = true;
                    has_dock_or_tray = true;
                }
                if let Some(tray) = app.tray.as_mut() {
                    let tray_was_enabled = tray.window.has_gpu_backdrop();
                    tray.window.set_gpu_host_backdrop_enabled(allow_host);
                    if allow_host && tray_was_enabled {
                        tray.window.refresh_gpu_backdrop_brushes();
                    }
                    let tray_gpu_bd = tray.window.has_gpu_backdrop();
                    tray.window.set_exclude_from_capture(!show_in_screenshots);
                    tray.ui.set_gpu_backdrop_mode(
                        tray_gpu_bd,
                        tray.window.width,
                        tray.window.height,
                        tray.dpi_scale,
                    );
                    tray.dirty = true;
                    has_dock_or_tray = true;
                }
                wake_animation(island_hwnd, app);
                if has_dock_or_tray {
                    wake_dock_animation(island_hwnd, app);
                }
            }
        }
    });
}

pub(super) fn apply_power_status_update(
    hwnd: HWND,
    app: &mut App,
    status: system::power::PowerState,
) {
    let energy_saver_changed = app.island_state.is_energy_saver != status.is_energy_saver;
    let changed = app.island_state.battery_percent != status.battery_percent
        || app.island_state.is_charging != status.is_charging
        || energy_saver_changed
        || app.tray_has_battery != status.has_battery;
    app.tray_has_battery = status.has_battery;
    if changed {
        app.island_state.set_power_status(
            status.is_charging,
            status.is_energy_saver,
            status.battery_percent,
        );
        if energy_saver_changed {
            app.host_backdrop_black_detected = false;
            schedule_backdrop_heals(app, Instant::now(), &[0, 600]);
        }
        if let Some(t) = app.tray.as_mut() {
            t.dirty = true;
        }
        wake_animation(hwnd, app);
    }
}

/// Maps a pointer X position onto the Music-card volume slider track, returning `(fraction, percent)` in `0.0..=1.0` and `0.0..=100.0`.
#[inline]
pub(super) fn compute_media_volume_drag(cx: f32, cur_x: f32, cur_y: f32, cur_w: f32) -> (f32, f32) {
    let (_, _, track_x, track_w) = LayoutManager::media_volume_rects(cur_x, cur_y, cur_w);
    let frac = if track_w > 0.0 {
        ((cx - track_x) / track_w).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (frac, (frac * 100.0).clamp(0.0, 100.0))
}

/// Marks the hovered island dirty for interactive hover highlights without Z-order, timer, or clock churn.
#[inline]
pub(super) fn request_island_hover_repaint(app: &mut App) {
    app.dirty_frame = true;
    if !HIGH_FPS_ACTIVE.load(Ordering::Acquire) {
        HIGH_FPS_HZ.store(app.monitor_hz.max(60), Ordering::Relaxed);
        HIGH_FPS_ACTIVE.store(true, Ordering::Release);
    }
}

pub(super) fn tick_animation_frame(hwnd: HWND) {
    tick_animation_frame_impl(hwnd, false);
}

pub(super) fn tick_animation_frame_impl(hwnd: HWND, try_only: bool) {
    flush_pending_zorder_restore(hwnd);

    let _ = try_only;
    APP.with(|__cell| {
        if let Ok(mut lock) = __cell.try_borrow_mut() {
            if let Some(app) = lock.as_mut() {
                let now = Instant::now();
                let wall_dt = now
                    .saturating_duration_since(app.last_wall_tick)
                    .as_secs_f32()
                    .min(1.0);
                app.last_wall_tick = now;
                let raw_dt = now.saturating_duration_since(app.last_tick).as_secs_f32();
                app.last_tick = now;
                let reset_dt = std::mem::take(&mut app.reset_physics_dt_next);
                let physics_hz = HIGH_FPS_HZ.load(Ordering::Relaxed).max(60);
                let dt = compute_physics_dt(raw_dt, app.is_animating, reset_dt, physics_hz);
                app.anim_time_secs += wall_dt as f64;
                app.island_state.anim_time = app.anim_time_secs as f32;

                let prev_media_sec = app.island_state.media_info.position_secs;
                let prev_call_sec = app.island_state.active_call.duration_secs;
                let prev_timer_sec = app.island_state.focus_timer.remaining_seconds.ceil() as u32;
                let mut time_display_changed = false;

                // Synchronize displayed integer playback second from monotonic high-res clock
                if app.island_state.media_info.is_playing {
                    let cur_play_secs = app
                        .island_state
                        .get_current_playback_time()
                        .floor()
                        .max(0.0) as u32;
                    let dur = app.island_state.media_info.duration_secs;
                    app.island_state.media_info.position_secs = if dur > 0 {
                        cur_play_secs.min(dur)
                    } else {
                        cur_play_secs
                    };
                }

                // Advance active call timer if running
                if app.island_state.active_call.is_active {
                    app.island_state.active_call.duration_accum += wall_dt;
                    if app.island_state.active_call.duration_accum >= 1.0 {
                        let full_secs = app.island_state.active_call.duration_accum.floor() as u32;
                        app.island_state.active_call.duration_accum -= full_secs as f32;
                        app.island_state.active_call.duration_secs += full_secs;
                    }
                }

                // Advance focus timer simulation if running
                if let Some(crate::system::timer::TimerEvent::Completed(mode)) =
                    app.island_state.focus_timer.tick(now)
                {
                    time_display_changed = true;
                    let msg = match mode {
                        crate::system::timer::TimerMode::Focus => {
                            "Focus session complete! Take a break.".to_string()
                        }
                        crate::system::timer::TimerMode::ShortBreak
                        | crate::system::timer::TimerMode::LongBreak => {
                            "Break finished! Ready to focus.".to_string()
                        }
                        crate::system::timer::TimerMode::Stopwatch => {
                            "Stopwatch stopped.".to_string()
                        }
                    };
                    app.island_state.show_notification(
                        ui::NotificationKind::TimerCompleted { message: msg },
                        4500,
                    );
                    unsafe {
                        let _ = MessageBeep(0x00000040);
                    }
                }

                if (app.island_state.media_info.position_secs != prev_media_sec
                    && matches!(
                        app.island_state.mode,
                        IslandMode::Expanded(ExpandedPage::Music) | IslandMode::Lyrics
                    ))
                    || app.island_state.active_call.duration_secs != prev_call_sec
                    || (app.island_state.focus_timer.is_running
                        && !matches!(
                            app.island_state.focus_timer.mode,
                            crate::system::timer::TimerMode::Stopwatch
                        )
                        && app.island_state.focus_timer.remaining_seconds.ceil() as u32
                            != prev_timer_sec)
                    || time_display_changed
                {
                    app.dirty_frame = true;
                }

                // Check timeout transitions (pause auto-collapse while right-click modal menu is active)
                let timed_out = if IS_MENU_ACTIVE.load(Ordering::Relaxed) {
                    false
                } else {
                    app.island_state.check_timeouts()
                };
                if timed_out {
                    app.settled_since = None;
                }

                let mut need_backdrop_heal = false;
                if !try_only
                    && !app.backdrop_heal_deadlines.is_empty()
                    && app.backdrop_heal_deadlines.iter().any(|&dl| now >= dl)
                {
                    app.backdrop_heal_deadlines.retain(|&dl| dl > now);
                    need_backdrop_heal = true;
                }
                if !try_only {
                    if let Some(recap_at) = app.gdi_dock_recapture_at {
                        if now >= recap_at {
                            app.gdi_dock_recapture_at = None;
                            if let Some(d) = app.dock.as_mut() {
                                if !d.window.has_gpu_backdrop() {
                                    d.dirty = true;
                                }
                            }
                            if let Some(t) = app.tray.as_mut() {
                                if !t.window.has_gpu_backdrop() {
                                    t.dirty = true;
                                }
                            }
                        }
                    }
                    if let Some(verify_at) = app.host_backdrop_verify_at {
                        if now >= verify_at {
                            app.host_backdrop_verify_at = None;
                            if app.dock_config.show_in_screenshots
                                && !app.host_backdrop_black_detected
                            {
                                if let Some(ref dock) = app.dock {
                                    if dock.window.has_gpu_backdrop() {
                                        if let Some(strip_rect) =
                                            dock.ui.glass_top_strip_screen_rect(
                                                dock.window.win_x,
                                                dock.window.win_y,
                                                dock.dpi_scale,
                                            )
                                        {
                                            let side_lum = dock
                                                .ui
                                                .glass_side_strip_screen_rect(
                                                    dock.window.win_x,
                                                    dock.window.win_y,
                                                    dock.dpi_scale,
                                                )
                                                .map(
                                                    render::backdrop::sample_screen_rect_luminance,
                                                );
                                            let above_lum = dock
                                                .ui
                                                .luminance_sample_screen_rect(
                                                    dock.window.win_x,
                                                    dock.window.win_y,
                                                    dock.dpi_scale,
                                                    true,
                                                )
                                                .map(
                                                    render::backdrop::sample_screen_rect_luminance,
                                                );
                                            let post_lum =
                                                render::backdrop::sample_screen_rect_luminance(
                                                    strip_rect,
                                                );
                                            if is_host_backdrop_black_box(
                                                side_lum,
                                                above_lum,
                                                post_lum,
                                                app.island_state.theme_spring.current,
                                            ) {
                                                app.host_backdrop_black_detected = true;
                                                need_backdrop_heal = true;
                                            }
                                        } else if !dock.ui.was_hidden_last_frame
                                            && dock.ui.reveal_spring.current < 0.95
                                        {
                                            app.host_backdrop_verify_at =
                                                Some(now + std::time::Duration::from_millis(250));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Live resting lyrics sync (runs before spring update so lyric transitions trigger fade kinetics on the same frame)
                if matches!(app.island_state.mode, IslandMode::Closed)
                    && app.island_state.media_info.is_playing
                    && app.island_state.show_resting_lyrics
                {
                    let cur_t = app.island_state.get_current_playback_time();
                    if let Some(mc) = app.media_ctrl.as_ref() {
                        if let Some((ver, active_opt)) = mc.get_active_lyric_if_changed(
                            cur_t,
                            app.island_state.show_romaji,
                            app.island_state.resting_lyrics_version,
                            app.island_state.resting_lyric_idx,
                        ) {
                            app.island_state.resting_lyrics_version = ver;
                            match active_opt {
                                Some((idx, line_text)) => {
                                    app.island_state.resting_lyric_idx = Some(idx);
                                    if line_text != app.island_state.resting_lyric_text {
                                        app.island_state.resting_lyric_text = line_text;
                                        app.island_state.resting_lyric_fade.snap_to(0.15);
                                        app.island_state.resting_lyric_fade.set_target(1.0);
                                        let (tw, _) = app.text_renderer.measure_text(
                                            &app.island_state.resting_lyric_text,
                                            11.2,
                                            true,
                                        );
                                        let privacy_pad =
                                            (if app.island_state.privacy.camera_active {
                                                12.0
                                            } else {
                                                0.0
                                            }) + (if app.island_state.privacy.mic_active {
                                                12.0
                                            } else {
                                                0.0
                                            });
                                        let max_pill_w = ((CANVAS_W as f32) - 64.0).min(580.0);
                                        let can_shrink = app
                                            .island_state
                                            .resting_lyric_last_shrink
                                            .map(|t| {
                                                now.duration_since(t)
                                                    >= std::time::Duration::from_millis(1200)
                                            })
                                            .unwrap_or(true);
                                        let next_w = ui::state::compute_resting_lyric_width(
                                            app.island_state.resting_lyric_target_w,
                                            tw + privacy_pad,
                                            max_pill_w,
                                            can_shrink,
                                        );
                                        if (next_w - app.island_state.resting_lyric_target_w).abs()
                                            > 0.5
                                        {
                                            if next_w < app.island_state.resting_lyric_target_w {
                                                app.island_state.resting_lyric_last_shrink =
                                                    Some(now);
                                            }
                                            app.island_state.resting_lyric_target_w = next_w;
                                        }
                                        app.dirty_frame = true;
                                    }
                                }
                                None => {
                                    app.island_state.resting_lyric_idx = None;
                                    if !app.island_state.resting_lyric_text.is_empty() {
                                        app.island_state.resting_lyric_text.clear();
                                        app.island_state.resting_lyric_target_w = 256.0;
                                        app.dirty_frame = true;
                                    }
                                }
                            }
                        }
                    }
                }

                // Step Shelf & resting lyric transition animations
                let is_shelf_items_moving = app.island_state.shelf.step_animations(dt);
                let is_shelf_drop_hover_moving =
                    app.island_state.shelf_drop_hover_spring.update(dt);
                let is_shelf_drop_flash_moving =
                    app.island_state.shelf_drop_flash_spring.update(dt);
                let is_shelf_drag_out_moving = app.island_state.shelf_drag_out_spring.update(dt);
                let is_resting_lyric_fading = app.island_state.resting_lyric_fade.update(dt);
                let is_update_progress_moving = app.island_state.update_progress_spring.update(dt);

                // Compute target geometry anchored at top bezel (y = 0)
                let (tx, ty, tw, th, tr) = app
                    .layout
                    .compute_target_geometry(CANVAS_W as f32, &app.island_state);
                app.springs.set_target(tx, ty, tw, th, tr, 1.0);

                // Advance spring simulation
                let is_spring_moving = app.springs.update(dt);
                let is_theme_moving = app.island_state.theme_spring.update(dt);
                let is_sub_notif_moving = app.island_state.sub_notif_spring.update(dt);
                let is_dock_moving = app.island_state.dock_pos.update(dt);

                let island_scale = app.dpi_scale;

                // Update lock-free atomic hit-testing bounds (client physical pixels)
                let cur_x = app.springs.x.current;
                let cur_y = app.springs.y.current;
                let cur_w = app.springs.width.current;
                let cur_h = app.springs.height.current;
                let cur_r = app.springs.corner_radius.current;
                let r_top = cur_r.min(cur_w * 0.5).min(cur_h * 0.5);
                let hit_margin = 6.0;
                let mut hit_l = cur_x - r_top - hit_margin;
                let mut hit_r = cur_x + cur_w + r_top + hit_margin;
                let mut hit_b = cur_y + cur_h + hit_margin;
                if app.island_state.is_external_drag_over {
                    let target_r = tr.min(tw * 0.5).min(th * 0.5);
                    hit_l = hit_l.min(tx - target_r - hit_margin);
                    hit_r = hit_r.max(tx + tw + target_r + hit_margin);
                    hit_b = hit_b.max(ty + th + hit_margin);
                }
                HIT_MIN_X.store((hit_l * island_scale).floor() as i32, Ordering::Relaxed);
                HIT_MAX_X.store((hit_r * island_scale).ceil() as i32, Ordering::Relaxed);
                HIT_MIN_Y.store(0, Ordering::Relaxed);
                HIT_MAX_Y.store((hit_b * island_scale).ceil() as i32, Ordering::Relaxed);

                if let Some(sub) = &app.island_state.sub_notification {
                    let progress = app.island_state.sub_notif_spring.current;
                    if progress > 0.3 && !sub.is_dismissing {
                        let sub_w = 340.0 + (400.0 - 340.0) * progress.min(1.0);
                        let sub_h = 44.0;
                        let sub_x = (CANVAS_W as f32 - sub_w) * 0.5;
                        let sub_y = (cur_y + cur_h + 8.0) - (1.0 - progress.min(1.0)) * 18.0;
                        SUB_MIN_X.store(
                            ((sub_x - hit_margin) * island_scale).floor() as i32,
                            Ordering::Relaxed,
                        );
                        SUB_MAX_X.store(
                            ((sub_x + sub_w + hit_margin) * island_scale).ceil() as i32,
                            Ordering::Relaxed,
                        );
                        SUB_MIN_Y.store(
                            ((sub_y - hit_margin) * island_scale).floor() as i32,
                            Ordering::Relaxed,
                        );
                        SUB_MAX_Y.store(
                            ((sub_y + sub_h + hit_margin) * island_scale).ceil() as i32,
                            Ordering::Relaxed,
                        );
                    } else {
                        SUB_MIN_X.store(0, Ordering::Relaxed);
                        SUB_MAX_X.store(0, Ordering::Relaxed);
                    }
                } else {
                    SUB_MIN_X.store(0, Ordering::Relaxed);
                    SUB_MAX_X.store(0, Ordering::Relaxed);
                }

                IS_DRAGGING_SLIDER.store(
                    app.island_state.is_dragging_slider
                        || app.island_state.is_dragging_media_volume,
                    Ordering::Relaxed,
                );

                // Get cursor position in logical DIPs for hover states
                let mut cursor_pt = POINT::default();
                let cursor_pos = unsafe {
                    if GetCursorPos(&mut cursor_pt).is_ok() {
                        let _ = ScreenToClient(hwnd, &mut cursor_pt);
                        Some((
                            cursor_pt.x as f32 / island_scale,
                            cursor_pt.y as f32 / island_scale,
                        ))
                    } else {
                        None
                    }
                };

                // Query & lay out synced lyrics only while Lyrics view is active
                let (lyrics, lyric_dist) = if matches!(app.island_state.mode, IslandMode::Lyrics) {
                    let (lyrics_ver, lyrics_arc) = app
                        .media_ctrl
                        .as_ref()
                        .map(|m| m.get_lyrics_arc())
                        .unwrap_or_else(|| {
                            (
                                0,
                                Arc::clone(EMPTY_LYRICS.get_or_init(|| {
                                    Arc::new(system::lyrics::SyncedLyrics::default())
                                })),
                            )
                        });

                    // Smooth lyrics manual scroll & recenter
                    if let Some(until) = app.island_state.lyrics_manual_until {
                        if now >= until {
                            app.island_state.lyrics_manual_until = None;
                        }
                    }
                    if app.island_state.lyrics_manual_until.is_none() {
                        app.island_state.lyrics_manual_scroll += (0.0
                            - app.island_state.lyrics_manual_scroll)
                            * (1.0 - (-6.0 * dt).exp());
                    }

                    // High-resolution active index & bounded spring translation
                    let playback_time = app.island_state.get_current_playback_time();
                    let active_idx = lyrics_arc.get_active_index(playback_time);
                    let (active_y, max_scroll) = app.layout.sync_lyrics_layout(
                        &app.text_renderer,
                        &lyrics_arc,
                        lyrics_ver,
                        304.0,
                        app.island_state.show_romaji,
                        active_idx,
                    );

                    // Strict boundary clamping: cannot scroll above line 0 or below the last line!
                    let bounded_target =
                        (active_y + app.island_state.lyrics_manual_scroll).clamp(0.0, max_scroll);
                    app.island_state.lyrics_manual_scroll = bounded_target - active_y;

                    let target_lyric_y = bounded_target;
                    let lyric_dist = (target_lyric_y - app.island_state.lyrics_scroll_y).abs();
                    app.island_state.lyrics_scroll_y += (target_lyric_y
                        - app.island_state.lyrics_scroll_y)
                        * (1.0 - (-12.0 * dt).exp());
                    (lyrics_arc, lyric_dist)
                } else {
                    (
                        Arc::clone(
                            EMPTY_LYRICS
                                .get_or_init(|| Arc::new(system::lyrics::SyncedLyrics::default())),
                        ),
                        0.0,
                    )
                };

                // Real-time backdrop synchronization:
                // Skip foreground polling & desktop luminance BitBlt during modal Shelf OLE drag-out
                // so dragging items across desktop windows produces zero CPU/DWM stalls.
                let in_modal_shelf_drag =
                    try_only || system::shelf::IS_SHELF_DRAG_OUT_ACTIVE.load(Ordering::Acquire);
                let menu_active_now = IS_MENU_ACTIVE.load(Ordering::Relaxed);
                let mut cur_fg = app.last_foreground_hwnd;
                let mut fg_changed = false;
                let mut reassert_topmost_hwnds: Vec<HWND> = Vec::with_capacity(2);
                if !in_modal_shelf_drag {
                    cur_fg =
                        unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                    fg_changed = cur_fg != app.last_foreground_hwnd;
                    if fg_changed {
                        app.last_foreground_hwnd = cur_fg;
                        app.luminance_reprobe_at =
                            Some(now + std::time::Duration::from_millis(140));
                        if let Some(dock) = app.dock.as_mut() {
                            if !dock.window.has_gpu_backdrop() {
                                dock.dirty = true;
                            }
                        }
                        if let Some(tray) = app.tray.as_mut() {
                            if !tray.window.has_gpu_backdrop() {
                                tray.dirty = true;
                            }
                        }
                    }
                    if fg_changed && !menu_active_now {
                        if let Some(ref dock) = app.dock {
                            reassert_topmost_hwnds.push(dock.window.hwnd);
                        }
                        if let Some(ref tray) = app.tray {
                            if !system::dock::is_tray_overflow_visible() {
                                reassert_topmost_hwnds.push(tray.window.hwnd);
                            }
                        }
                    }
                }

                let is_open_or_hovered =
                    app.island_state.is_hovered || app.island_state.is_pinned_open;
                let is_animating_kinetics = is_spring_moving
                    || is_theme_moving
                    || is_sub_notif_moving
                    || is_dock_moving
                    || is_shelf_items_moving
                    || is_shelf_drop_hover_moving
                    || is_shelf_drop_flash_moving
                    || is_shelf_drag_out_moving
                    || is_resting_lyric_fading
                    || is_update_progress_moving;

                let is_kinetic = is_animating_kinetics
                    || app.island_state.is_dragging_slider
                    || app.island_state.is_dragging_media_volume
                    || app.island_state.pending_shelf_drag.is_some()
                    || app.island_state.is_color_picker_active
                    || lyric_dist > 0.05
                    || app.island_state.lyrics_manual_scroll.abs() > 0.05;

                let switcher_open = ui::dock_switcher::is_open();
                let switcher_hovered = ui::dock_switcher::is_pointer_inside();
                let shows_audio_wave = mode_shows_live_audio_wave(
                    &app.island_state.mode,
                    app.island_state.media_info.is_playing,
                );
                let needs_smooth_ambient = shows_audio_wave
                    || app.island_state.assistant.is_thinking
                    || app.island_state.is_external_drag_over;
                let (ambient_timer_ms, ambient_needs_render): (Option<u32>, bool) =
                    if needs_smooth_ambient {
                        (Some(16), true)
                    } else if app.island_state.media_info.is_playing
                        && matches!(app.island_state.mode, IslandMode::Lyrics)
                    {
                        (Some(50), false)
                    } else if app.island_state.focus_timer.is_running
                        && matches!(
                            app.island_state.focus_timer.mode,
                            crate::system::timer::TimerMode::Stopwatch
                        )
                    {
                        (Some(66), true)
                    } else if app.island_state.todo.is_input_active
                        || app.island_state.calendar.is_input_active
                        || app.island_state.weather_city_input_active
                        || app.island_state.weather_city_searching
                        || app.island_state.assistant.is_input_active
                    {
                        let interval = if app.island_state.active_call.is_active
                            || app.island_state.focus_timer.is_running
                        {
                            200
                        } else {
                            500
                        };
                        (Some(interval), true)
                    } else if app.island_state.active_call.is_active
                        || app.island_state.focus_timer.is_running
                    {
                        (Some(200), false)
                    } else if app.island_state.unhover_deadline.is_some()
                        || app.island_state.sub_notification.is_some()
                        || matches!(app.island_state.mode, IslandMode::Notification(_))
                        || app
                            .dock
                            .as_ref()
                            .and_then(|d| d.ui.hide_grace_deadline)
                            .is_some()
                        || app
                            .tray
                            .as_ref()
                            .and_then(|t| t.ui.hide_grace_deadline)
                            .is_some()
                        || app.dock_switcher_pending.is_some()
                        || app.dock_switcher_close_deadline.is_some()
                        || switcher_open
                        || app.luminance_reprobe_at.is_some()
                        || (app.dock_needs_item_sync && (app.dock.is_some() || app.tray.is_some()))
                    {
                        (Some(60), false)
                    } else if !app.backdrop_heal_deadlines.is_empty()
                        || app.host_backdrop_verify_at.is_some()
                        || app.gdi_dock_recapture_at.is_some()
                        || app.dock_post_action_sync_at.is_some()
                        || app
                            .dock
                            .as_ref()
                            .map(|d| d.ui.auto_hidden && (d.ui.pointer_inside || d.ui.peek_active))
                            .unwrap_or(false)
                        || app
                            .tray
                            .as_ref()
                            .map(|t| t.ui.auto_hidden && (t.ui.pointer_inside || t.ui.peek_active))
                            .unwrap_or(false)
                    {
                        (Some(250), false)
                    } else {
                        (None, false)
                    };

                let is_busy = is_kinetic || ambient_timer_ms.is_some();

                if !is_kinetic && app.island_was_kinetic {
                    app.dirty_frame = true;
                }
                app.island_was_kinetic = is_kinetic;

                let cur_opacity = app.springs.opacity.current.clamp(0.0, 1.0);
                let sub_geom = app.island_state.sub_notification.as_ref().and_then(|sub| {
                    LayoutManager::compute_sub_notification_rect(
                        CANVAS_W as f32,
                        cur_y + cur_h + 8.0,
                        sub,
                        app.island_state.sub_notif_spring.current,
                        cur_opacity,
                    )
                });
                let compute_island_clips = |shape: ui::IslandShape| {
                    let make_clip = |x: f32, y: f32, w: f32, h: f32, r: f32| {
                        if w > 10.0 && h > 10.0 && cur_opacity > 0.01 {
                            let s = match shape {
                                ui::IslandShape::TopNotch => {
                                    BackdropClipShape::TopNotch { x, w, h, r }
                                }
                                ui::IslandShape::FloatingPill => {
                                    BackdropClipShape::FloatingPill { x, y, w, h, r }
                                }
                            };
                            Some((s, cur_opacity))
                        } else {
                            None
                        }
                    };
                    let main_clip = make_clip(cur_x, cur_y, cur_w, cur_h, cur_r)
                        .map(|(sh, a)| (sh.scaled(island_scale), a));
                    let target_main_clip =
                        make_clip(tx, ty, tw, th, tr).map(|(sh, a)| (sh.scaled(island_scale), a));
                    let sub_geom_phys = sub_geom.map(|(sx, sy, sw, sh, sr, sa)| {
                        (
                            sx * island_scale,
                            sy * island_scale,
                            sw * island_scale,
                            sh * island_scale,
                            sr * island_scale,
                            sa,
                        )
                    });
                    (main_clip, target_main_clip, sub_geom_phys)
                };

                if app.window.has_gpu_backdrop() {
                    // GPU HostBackdropBlur path: DWM blurs live 60-240Hz desktop/video natively in GPU.
                    // CPU only runs a coarse 8x luminance probe for Background-Adaptive text contrast
                    // and skips re-rendering / SwapChain uploads completely when idle!
                    let reprobe_due = app.luminance_reprobe_at.map(|t| now >= t).unwrap_or(false);
                    if reprobe_due {
                        app.luminance_reprobe_at = None;
                    }

                    let min_interval = if fg_changed || reprobe_due {
                        std::time::Duration::from_millis(0)
                    } else if is_open_or_hovered || needs_smooth_ambient || is_kinetic {
                        std::time::Duration::from_millis(250)
                    } else {
                        std::time::Duration::from_millis(600)
                    };

                    if !in_modal_shelf_drag
                        && now.duration_since(app.last_backdrop_capture) >= min_interval
                    {
                        if app.luminance_probe.is_some() {
                            request_async_luminance_probe(app, now, fg_changed);
                        } else {
                            app.backdrop
                                .capture_luminance_only(app.window.win_x, app.window.win_y);
                            app.last_backdrop_capture = now;
                            let bg_is_light = app
                                .backdrop
                                .get_region_luminance(cur_x, cur_y, cur_w, cur_h)
                                > 135.0;
                            let sub_is_light = sub_geom
                                .map(|(sx, sy, sw, sh, _, _)| {
                                    app.backdrop.get_region_luminance(sx, sy, sw, sh) > 135.0
                                })
                                .unwrap_or(app.last_sub_is_light);
                            if bg_is_light != app.last_bg_is_light
                                || sub_is_light != app.last_sub_is_light
                            {
                                app.last_bg_is_light = bg_is_light;
                                app.last_sub_is_light = sub_is_light;
                                app.dirty_frame = true;
                            }
                        }
                    }

                    let kinetic_ready = is_kinetic;
                    let gate_ms = ambient_timer_ms.unwrap_or(33).saturating_sub(10).max(16);
                    let ambient_ready = !is_kinetic
                        && (needs_smooth_ambient
                            || (ambient_needs_render
                                && now.duration_since(app.last_gpu_present)
                                    >= std::time::Duration::from_millis(gate_ms as u64)));
                    let should_render =
                        kinetic_ready || ambient_ready || app.dirty_frame || timed_out;

                    if should_render {
                        let can_wave_fast_path = !is_kinetic
                            && !app.dirty_frame
                            && !timed_out
                            && shows_audio_wave
                            && !app.island_state.assistant.is_thinking
                            && !app.island_state.is_external_drag_over;
                        let mut rendered_fast = false;
                        if can_wave_fast_path {
                            if let Some(wave_dirty) = app.layout.redraw_sound_wave_only(
                                &mut app.pixel_buffer,
                                app.island_state.anim_time,
                            ) {
                                app.window.update_layered_surface(
                                    &app.pixel_buffer.data,
                                    Some(wave_dirty),
                                );
                                app.last_gpu_present = now;
                                app.dirty_frame = false;
                                rendered_fast = true;
                            }
                        }

                        if !rendered_fast {
                            let (main_clip, target_main_clip, sub_geom_phys) =
                                compute_island_clips(app.island_state.shape);

                            let dirty_rect = app.window.update_gpu_backdrop_shapes(
                                main_clip,
                                sub_geom_phys,
                                target_main_clip,
                                is_spring_moving || is_sub_notif_moving,
                            );
                            let padded_dirty = dirty_rect.map(|(l, t, r, b)| {
                                (
                                    l.saturating_sub(8),
                                    t.saturating_sub(8),
                                    (r + 8).min(app.pixel_buffer.width as u32),
                                    (b + 16).min(app.pixel_buffer.height as u32),
                                )
                            });
                            if let Some(cur) = padded_dirty {
                                if let Some(prev) = app.prev_island_clear_rect {
                                    app.pixel_buffer.clear_rect(
                                        window::gpu_backdrop::union_dirty_rect(prev, cur),
                                    );
                                } else {
                                    app.pixel_buffer.clear();
                                }
                                app.prev_island_clear_rect = Some(cur);
                            } else if let Some(prev) = app.prev_island_clear_rect.take() {
                                app.pixel_buffer.clear_rect(prev);
                            }
                            app.layout.render(
                                &mut app.pixel_buffer,
                                &app.text_renderer,
                                &app.springs,
                                &app.island_state,
                                &lyrics,
                                cursor_pos,
                                Some(&app.backdrop),
                            );
                            app.window
                                .update_layered_surface(&app.pixel_buffer.data, padded_dirty);
                            app.last_gpu_present = now;
                            app.dirty_frame = false;
                        }
                    }
                } else {
                    // CPU optical blur path: either pure GDI fallback (Windows 10) or DirectComposition
                    // SwapChain with HostBackdropBrush suppressed (Energy Saver / Transparency off on Win11).
                    let has_compositor = app.window.has_gpu_compositor();
                    let min_interval = if fg_changed {
                        std::time::Duration::from_millis(0)
                    } else if is_animating_kinetics {
                        std::time::Duration::from_secs(3600)
                    } else if is_open_or_hovered {
                        std::time::Duration::from_millis(if has_compositor { 150 } else { 33 })
                    } else {
                        std::time::Duration::from_millis(if has_compositor { 500 } else { 120 })
                    };

                    let mut captured_fresh = false;
                    if !in_modal_shelf_drag
                        && now.duration_since(app.last_backdrop_capture) >= min_interval
                    {
                        app.backdrop.capture(app.window.win_x, app.window.win_y);
                        app.last_backdrop_capture = now;
                        captured_fresh = true;
                    }
                    if captured_fresh && (fg_changed || has_compositor) {
                        app.dirty_frame = true;
                    }

                    if is_busy || app.dirty_frame || timed_out || app.is_animating {
                        if has_compositor {
                            let (main_clip, target_main_clip, sub_geom_phys) =
                                compute_island_clips(app.island_state.shape);
                            let _ = app.window.update_gpu_backdrop_shapes(
                                main_clip,
                                sub_geom_phys,
                                target_main_clip,
                                is_spring_moving || is_sub_notif_moving,
                            );
                        }
                        app.pixel_buffer.clear();
                        app.prev_island_clear_rect = None;
                        app.layout.render(
                            &mut app.pixel_buffer,
                            &app.text_renderer,
                            &app.springs,
                            &app.island_state,
                            &lyrics,
                            cursor_pos,
                            Some(&app.backdrop),
                        );
                        app.window
                            .update_layered_surface(&app.pixel_buffer.data, None);
                        app.last_gpu_present = now;
                        app.dirty_frame = false;
                    }
                }

                // One-shot post-boot stabilization trim (~12s)
                if !app.boot_trimmed
                    && now.duration_since(app.boot_time) >= std::time::Duration::from_secs(12)
                {
                    app.boot_trimmed = true;
                    app.window.trim_gpu_memory();
                    if let Some(dock) = &app.dock {
                        dock.window.trim_gpu_memory();
                    }
                    if let Some(tray) = &app.tray {
                        tray.window.trim_gpu_memory();
                    }
                    trim_working_set();
                }

                enum SwitcherTickCmd {
                    None,
                    Close,
                    OpenOrUpdate {
                        item_id: String,
                        app_label: String,
                        anchor_cx: i32,
                        anchor_bottom_y: i32,
                        windows: Vec<system::dock::DockWindowEntry>,
                        app_icon: Option<(Vec<u32>, usize, usize)>,
                        scale_pref: system::display::UiScalePref,
                        theme_progress: f32,
                        shared_gpu: Option<window::GpuSharedContext>,
                        text_renderer: Arc<render::TextRenderer>,
                    },
                }

                // Built-in Toggleable Dock & Separate Bottom-Right System Tray Island:
                // single-pass scan when settled, grace check, wave physics, single SetWindowRgn
                let mut dock_is_kinetic = false;
                let mut tray_is_kinetic = false;
                let mut enforce_taskbars_on_sync = false;
                let mut switcher_cmd = SwitcherTickCmd::None;
                let scale_pref = app.ui_scale_pref;
                if !in_modal_shelf_drag && (app.dock.is_some() || app.tray.is_some()) {
                    let dock_kinetic_now = app
                        .dock
                        .as_ref()
                        .map(|d| d.ui.is_kinetic())
                        .unwrap_or(false);
                    let tray_kinetic_now = app
                        .tray
                        .as_ref()
                        .map(|t| t.ui.is_kinetic())
                        .unwrap_or(false);
                    let is_currently_kinetic = dock_kinetic_now || tray_kinetic_now;
                    if let Some(sync_at) = app.dock_post_action_sync_at {
                        if now >= sync_at {
                            app.dock_post_action_sync_at = None;
                            app.dock_needs_item_sync = true;
                        }
                    }
                    if !in_modal_shelf_drag && !menu_active_now {
                        let mut cur_pt = POINT::default();
                        let have_pt = unsafe { GetCursorPos(&mut cur_pt) }.is_ok();
                        if have_pt {
                            if let Some(dock) = app.dock.as_mut() {
                                if (dock.ui.pointer_inside || dock.ui.peek_active)
                                    && dock.ui.dragging_index.is_none()
                                    && !switcher_hovered
                                    && !dock.ui.is_screen_point_in_hover_zone(
                                        cur_pt.x,
                                        cur_pt.y,
                                        dock.window.win_x,
                                        dock.window.win_y,
                                        dock.dpi_scale,
                                    )
                                {
                                    DOCK_TRACKING_MOUSE.store(false, Ordering::SeqCst);
                                    if dock.ui.clear_hover(&app.dock_config) {
                                        dock.dirty = true;
                                    }
                                }
                            }
                            if let Some(tray) = app.tray.as_mut() {
                                if (tray.ui.pointer_inside || tray.ui.peek_active)
                                    && !tray.ui.is_screen_point_in_hover_zone(
                                        cur_pt.x,
                                        cur_pt.y,
                                        tray.window.win_x,
                                        tray.window.win_y,
                                        tray.dpi_scale,
                                    )
                                {
                                    TRAY_TRACKING_MOUSE.store(false, Ordering::SeqCst);
                                    if tray.ui.clear_hover(app.dock_config.smart_autohide) {
                                        tray.dirty = true;
                                    }
                                }
                            }
                        }
                    }
                    if !menu_active_now {
                        if let Some(dock) = app.dock.as_mut() {
                            if switcher_hovered {
                                if dock.ui.auto_hidden && !dock.ui.peek_active {
                                    dock.ui.peek_active = true;
                                    dock.dirty = true;
                                }
                                dock.ui.hide_grace_deadline = None;
                            } else {
                                if dock.ui.auto_hidden
                                    && dock.ui.peek_active
                                    && !dock.ui.pointer_inside
                                    && dock.ui.hide_grace_deadline.is_none()
                                {
                                    dock.ui.hide_grace_deadline =
                                        Some(now + std::time::Duration::from_millis(180));
                                }
                                if dock.ui.check_hide_grace(now) {
                                    dock.dirty = true;
                                }
                            }
                        }
                        if let Some(tray) = app.tray.as_mut() {
                            if tray.ui.check_hide_grace(now) {
                                tray.dirty = true;
                            }
                        }
                    }
                    if switcher_open {
                        let mut s_pt = POINT::default();
                        let _ = unsafe { GetCursorPos(&mut s_pt) };
                        let in_switcher_or_bridge =
                            ui::dock_switcher::is_cursor_inside_card_or_bridge(s_pt);
                        let open_id = ui::dock_switcher::open_for_item_id();
                        let on_owner_slot = app
                            .dock
                            .as_ref()
                            .map(|d| {
                                d.ui.pointer_inside
                                    && match (d.ui.hovered_target, open_id.as_deref()) {
                                        (Some(ui::DockHitTarget::App(idx)), Some(oid)) => {
                                            d.ui.items
                                                .get(idx)
                                                .map(|it| it.id == oid)
                                                .unwrap_or(false)
                                        }
                                        _ => false,
                                    }
                            })
                            .unwrap_or(false);
                        if !in_switcher_or_bridge && !on_owner_slot {
                            let clicked_outside = unsafe {
                                (windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x01)
                                as i16)
                                < 0
                                || (windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(
                                    0x02,
                                ) as i16)
                                    < 0
                            };
                            if clicked_outside {
                                app.dock_switcher_close_deadline = Some(now);
                            } else if app.dock_switcher_close_deadline.is_none() {
                                app.dock_switcher_close_deadline =
                                    Some(now + std::time::Duration::from_millis(160));
                            }
                        } else {
                            app.dock_switcher_close_deadline = None;
                        }
                    }
                    let dock_scale = app
                        .dock
                        .as_ref()
                        .map(|d| d.dpi_scale)
                        .unwrap_or(island_scale);
                    let is_dragging = app
                        .dock
                        .as_ref()
                        .map(|d| d.ui.dragging_index.is_some())
                        .unwrap_or(false);
                    let need_sync = !is_dragging
                        && ((app.dock_needs_item_sync
                            && now.duration_since(app.dock_last_sync)
                                >= std::time::Duration::from_millis(80))
                            || (!is_kinetic
                                && !is_currently_kinetic
                                && now.duration_since(app.dock_last_sync)
                                    >= std::time::Duration::from_millis(10000)));
                    let mut items_changed = false;
                    if need_sync {
                        app.dock_needs_item_sync = false;
                        app.dock_last_sync = now;
                        enforce_taskbars_on_sync = true;
                        let mut exclude = Vec::with_capacity(3);
                        exclude.push(hwnd.0 as isize);
                        if let Some(ref d) = app.dock {
                            exclude.push(d.window.hwnd.0 as isize);
                        }
                        if let Some(ref t) = app.tray {
                            exclude.push(t.window.hwnd.0 as isize);
                        }
                        let mon_rect = app
                            .dock
                            .as_ref()
                            .map(|d| d.last_mon_rect)
                            .or_else(|| app.tray.as_ref().map(|t| t.last_mon_rect))
                            .unwrap_or_default();
                        let (new_items, hidden) = system::dock::scan_dock_state(
                            &app.dock_config,
                            mon_rect,
                            mon_rect.bottom - (64.0 * dock_scale).round() as i32,
                            app.dock_config.smart_autohide,
                            &exclude,
                        );
                        let base_px = app.dock_config.icon_size_px as f32;
                        let mag = app.dock_config.magnification;
                        if let Some(dock) = app.dock.as_mut() {
                            if dock.ui.items != new_items {
                                dock.ui.sync_items(new_items, base_px, mag);
                                dock.dirty = true;
                                items_changed = true;
                            }
                            let prev_hidden = dock.ui.auto_hidden;
                            if prev_hidden != hidden {
                                dock.ui.set_auto_hidden(hidden);
                                dock.dirty = true;
                            }
                            if !menu_active_now
                                && (prev_hidden != hidden
                                    || system::dock::is_hwnd_behind_foreground(
                                        dock.window.hwnd,
                                        cur_fg,
                                    ))
                                && !reassert_topmost_hwnds.contains(&dock.window.hwnd)
                            {
                                reassert_topmost_hwnds.push(dock.window.hwnd);
                            }
                        }
                        if let Some(tray) = app.tray.as_mut() {
                            let prev_hidden = tray.ui.auto_hidden;
                            if prev_hidden != hidden {
                                tray.ui.set_auto_hidden(hidden);
                                tray.dirty = true;
                            }
                            if !menu_active_now
                                && !system::dock::is_tray_overflow_visible()
                                && (prev_hidden != hidden
                                    || system::dock::is_hwnd_behind_foreground(
                                        tray.window.hwnd,
                                        cur_fg,
                                    ))
                                && !reassert_topmost_hwnds.contains(&tray.window.hwnd)
                            {
                                reassert_topmost_hwnds.push(tray.window.hwnd);
                            }
                        }
                        if app.tray.is_some() {
                            if let Some((level, muted)) = app
                                .volume_listener
                                .as_mut()
                                .and_then(|vl| vl.sync_default_endpoint(false))
                            {
                                if app.island_state.sync_volume_silent(level, muted) {
                                    if let Some(tray) = app.tray.as_mut() {
                                        tray.dirty = true;
                                    }
                                }
                            }
                        }
                    }

                    let theme_progress = app.island_state.theme_spring.current;
                    let dock_cfg_ref = &app.dock_config;
                    if let Some(dock) = app.dock.as_mut() {
                        let step_moved = dock.ui.step_physics(dt, dock_cfg_ref);
                        dock_is_kinetic = step_moved || dock.ui.is_kinetic();
                        let should_render_dock =
                            dock_is_kinetic || dock.dirty || (is_theme_moving && !dock.was_hidden);
                        if should_render_dock {
                            let has_gpu = dock.window.has_gpu_backdrop();
                            let out = dock.ui.render_frame(
                                &mut dock.pixel_buffer,
                                &mut app.dock_icons,
                                &app.text_renderer,
                                dock_cfg_ref,
                                dock.window.win_x,
                                dock.window.win_y,
                                has_gpu,
                                theme_progress,
                                dock_is_kinetic,
                            );
                            dock.was_hidden = dock.ui.was_hidden_last_frame;
                            if let Some((l, t, r, b)) = out.hit_rgn {
                                DOCK_HIT_MIN_X.store(l, Ordering::Relaxed);
                                DOCK_HIT_MAX_X.store(r, Ordering::Relaxed);
                                DOCK_HIT_MIN_Y.store(t, Ordering::Relaxed);
                                DOCK_HIT_MAX_Y.store(b, Ordering::Relaxed);
                            } else {
                                DOCK_HIT_MIN_X.store(0, Ordering::Relaxed);
                                DOCK_HIT_MAX_X.store(0, Ordering::Relaxed);
                                DOCK_HIT_MIN_Y.store(0, Ordering::Relaxed);
                                DOCK_HIT_MAX_Y.store(0, Ordering::Relaxed);
                            }
                            if dock.window.has_gpu_compositor() {
                                dock.window.update_gpu_backdrop_shapes_with_rgn(
                                    out.main_clip,
                                    None,
                                    out.target_clip,
                                    out.is_animating_geom,
                                    Some(out.hit_rgn),
                                );
                            }
                            dock.window
                                .update_layered_surface(&dock.pixel_buffer.data, out.dirty_rect);
                            dock.dirty = false;
                        }
                    }

                    if menu_active_now
                        || app
                            .dock
                            .as_ref()
                            .map(|d| {
                                d.ui.dragging_index.is_some() || d.ui.reveal_spring.current <= 0.25
                            })
                            .unwrap_or(true)
                    {
                        app.dock_switcher_pending = None;
                        app.dock_switcher_close_deadline = None;
                        if ui::dock_switcher::is_open() {
                            switcher_cmd = SwitcherTickCmd::Close;
                        }
                    } else if let Some((idx, start)) = app.dock_switcher_pending {
                        let valid_hover = app
                            .dock
                            .as_ref()
                            .map(|d| {
                                d.ui.hovered_target == Some(ui::DockHitTarget::App(idx))
                                    && d.ui
                                        .items
                                        .get(idx)
                                        .map(|it| it.windows.len() >= 2)
                                        .unwrap_or(false)
                            })
                            .unwrap_or(false);
                        if !valid_hover {
                            app.dock_switcher_pending = None;
                        } else if now.duration_since(start) >= std::time::Duration::from_millis(180)
                        {
                            app.dock_switcher_pending = None;
                            let shared_gpu = app.window.shared_gpu_context();
                            let text_renderer = Arc::clone(&app.text_renderer);
                            let mut found_spec = None;
                            if let Some(dock) = app.dock.as_mut() {
                                if let Some(item) = dock.ui.items.get(idx) {
                                    if let Some((ax, ay)) = dock.ui.hovered_slot_anchor_screen(
                                        dock.window.win_x,
                                        dock.window.win_y,
                                        idx,
                                    ) {
                                        found_spec = Some((
                                            item.id.clone(),
                                            item.label.clone(),
                                            ax,
                                            ay,
                                            item.windows.clone(),
                                            item.icon_key.clone(),
                                        ));
                                        dock.dirty = true;
                                    }
                                }
                            }
                            if let Some((item_id, app_label, ax, ay, windows, icon_key)) =
                                found_spec
                            {
                                switcher_cmd = SwitcherTickCmd::OpenOrUpdate {
                                    item_id,
                                    app_label,
                                    anchor_cx: ax,
                                    anchor_bottom_y: ay,
                                    windows,
                                    app_icon: app.dock_icons.get_cached(&icon_key),
                                    scale_pref,
                                    theme_progress,
                                    shared_gpu,
                                    text_renderer,
                                };
                            }
                        }
                    } else if let Some(dl) = app.dock_switcher_close_deadline {
                        if now >= dl {
                            app.dock_switcher_close_deadline = None;
                            switcher_cmd = SwitcherTickCmd::Close;
                        }
                    } else if items_changed {
                        if let Some(open_id) = ui::dock_switcher::open_for_item_id() {
                            let shared_gpu = app.window.shared_gpu_context();
                            let text_renderer = Arc::clone(&app.text_renderer);
                            let mut refresh_spec = None;
                            let mut should_close = false;
                            if let Some(dock) = app.dock.as_ref() {
                                if let Some((idx, item)) = dock
                                    .ui
                                    .items
                                    .iter()
                                    .enumerate()
                                    .find(|(_, it)| it.id == open_id)
                                {
                                    if item.windows.len() >= 2 {
                                        if let Some((ax, ay)) = dock.ui.hovered_slot_anchor_screen(
                                            dock.window.win_x,
                                            dock.window.win_y,
                                            idx,
                                        ) {
                                            refresh_spec = Some((
                                                item.id.clone(),
                                                item.label.clone(),
                                                ax,
                                                ay,
                                                item.windows.clone(),
                                                item.icon_key.clone(),
                                            ));
                                        }
                                    } else {
                                        should_close = true;
                                    }
                                } else {
                                    should_close = true;
                                }
                            }
                            if should_close {
                                switcher_cmd = SwitcherTickCmd::Close;
                            } else if let Some((item_id, app_label, ax, ay, windows, icon_key)) =
                                refresh_spec
                            {
                                switcher_cmd = SwitcherTickCmd::OpenOrUpdate {
                                    item_id,
                                    app_label,
                                    anchor_cx: ax,
                                    anchor_bottom_y: ay,
                                    windows,
                                    app_icon: app.dock_icons.get_cached(&icon_key),
                                    scale_pref,
                                    theme_progress,
                                    shared_gpu,
                                    text_renderer,
                                };
                            }
                        }
                    }

                    let tray_telemetry = ui::TrayTelemetry {
                        network: app.tray_network,
                        volume_level: app.island_state.volume_level,
                        is_muted: app.island_state.is_muted,
                        battery_percent: app.island_state.battery_percent,
                        is_charging: app.island_state.is_charging,
                        is_energy_saver: app.island_state.is_energy_saver,
                        has_battery: app.tray_has_battery,
                        unread_notifications: app.tray_unread_notifications,
                        use_24h: app.dock_config.tray_use_24h,
                        has_hidden_icons: system::dock::tray_has_hidden_icons(),
                    };
                    let tray_shots = app.dock_config.show_in_screenshots;
                    if let Some(tray) = app.tray.as_mut() {
                        let step_moved = tray.ui.step_physics(dt);
                        tray_is_kinetic = step_moved || tray.ui.is_kinetic();
                        let should_render_tray =
                            tray_is_kinetic || tray.dirty || (is_theme_moving && !tray.was_hidden);
                        if should_render_tray {
                            let has_gpu = tray.window.has_gpu_backdrop();
                            let (time_str, date_str) =
                                ui::tray_ui::current_local_clock_strings(tray_telemetry.use_24h);
                            let out = tray.ui.render_frame(
                                &mut tray.pixel_buffer,
                                &app.text_renderer,
                                &tray_telemetry,
                                time_str,
                                date_str,
                                tray.window.win_x,
                                tray.window.win_y,
                                has_gpu,
                                tray_shots,
                                theme_progress,
                                tray_is_kinetic,
                            );
                            tray.was_hidden = tray.ui.was_hidden_last_frame;
                            if let Some((l, t, r, b)) = out.hit_rgn {
                                TRAY_HIT_MIN_X.store(l, Ordering::Relaxed);
                                TRAY_HIT_MAX_X.store(r, Ordering::Relaxed);
                                TRAY_HIT_MIN_Y.store(t, Ordering::Relaxed);
                                TRAY_HIT_MAX_Y.store(b, Ordering::Relaxed);
                            } else {
                                TRAY_HIT_MIN_X.store(0, Ordering::Relaxed);
                                TRAY_HIT_MAX_X.store(0, Ordering::Relaxed);
                                TRAY_HIT_MIN_Y.store(0, Ordering::Relaxed);
                                TRAY_HIT_MAX_Y.store(0, Ordering::Relaxed);
                            }
                            if tray.window.has_gpu_compositor() {
                                tray.window.update_gpu_backdrop_shapes_with_rgn(
                                    out.main_clip,
                                    None,
                                    out.target_clip,
                                    out.is_animating_geom,
                                    Some(out.hit_rgn),
                                );
                            }
                            tray.window
                                .update_layered_surface(&tray.pixel_buffer.data, out.dirty_rect);
                            tray.dirty = false;
                        }
                    }
                }

                let any_kinetic = is_kinetic || dock_is_kinetic || tray_is_kinetic;
                if !any_kinetic
                    && !is_open_or_hovered
                    && now.duration_since(app.last_trim) > std::time::Duration::from_secs(120)
                {
                    app.last_trim = now;
                    app.window.trim_gpu_memory();
                    if let Some(dock) = &app.dock {
                        dock.window.trim_gpu_memory();
                    }
                    if let Some(tray) = &app.tray {
                        tray.window.trim_gpu_memory();
                    }
                    trim_working_set();
                }

                let use_waitable_timer = any_kinetic || needs_smooth_ambient;
                if !any_kinetic {
                    if app.settled_since.is_none() {
                        app.settled_since = Some(now);
                    } else if let Some(settled_time) = app.settled_since {
                        let settled_for = now - settled_time;
                        let idle_trim = !use_waitable_timer
                            && ambient_timer_ms.is_none()
                            && settled_for >= std::time::Duration::from_millis(500);
                        let closed_trim = matches!(app.island_state.mode, IslandMode::Closed)
                            && settled_for >= std::time::Duration::from_millis(5000);
                        if !app.gpu_trimmed && (idle_trim || closed_trim) {
                            if idle_trim {
                                app.window.release_staging_and_trim();
                                if let Some(dock) = app.dock.as_mut() {
                                    dock.window.release_staging_and_trim();
                                }
                                if let Some(tray) = app.tray.as_mut() {
                                    tray.window.release_staging_and_trim();
                                }
                            } else {
                                app.window.trim_gpu_memory();
                                if let Some(dock) = &app.dock {
                                    dock.window.trim_gpu_memory();
                                }
                                if let Some(tray) = &app.tray {
                                    tray.window.trim_gpu_memory();
                                }
                            }
                            trim_working_set();
                            app.gpu_trimmed = true;
                        }
                    }
                } else {
                    app.settled_since = None;
                    app.gpu_trimmed = false;
                }

                if !use_waitable_timer {
                    HIGH_FPS_ACTIVE.store(false, Ordering::Release);
                    app.is_animating = false;
                    if !is_busy && app.anim_time_secs > 3600.0 {
                        app.anim_time_secs = 0.0;
                        app.island_state.anim_time = 0.0;
                    }
                    let any_dirty_pending = app.dirty_frame
                        || app.dock.as_ref().map(|d| d.dirty).unwrap_or(false)
                        || app.tray.as_ref().map(|t| t.dirty).unwrap_or(false);
                    let next_interval = if any_dirty_pending {
                        16
                    } else if app.window.has_gpu_compositor() {
                        ambient_timer_ms.unwrap_or(if is_open_or_hovered { 250 } else { 650 })
                    } else if let Some(amb) = ambient_timer_ms {
                        amb.min(if is_open_or_hovered { 66 } else { 120 })
                    } else if is_open_or_hovered {
                        33
                    } else {
                        120
                    };
                    set_app_timer(hwnd, app, next_interval);
                } else {
                    let target_hz = if is_kinetic {
                        app.monitor_hz.max(60)
                    } else if dock_is_kinetic {
                        app.dock
                            .as_ref()
                            .map(|d| dock_target_hz(d.monitor_hz, d.window.has_gpu_backdrop()))
                            .unwrap_or(60)
                    } else if tray_is_kinetic {
                        60
                    } else if shows_audio_wave
                        && !app.island_state.assistant.is_thinking
                        && !app.island_state.is_external_drag_over
                    {
                        30
                    } else {
                        app.monitor_hz.max(60)
                    };
                    HIGH_FPS_HZ.store(target_hz, Ordering::Relaxed);
                    HIGH_FPS_ACTIVE.store(true, Ordering::Release);
                    app.is_animating = true;
                    let timer_ms = if menu_active_now {
                        10
                    } else if in_modal_shelf_drag {
                        16
                    } else {
                        250
                    };
                    set_app_timer(hwnd, app, timer_ms);
                }
                drop(lock);
                if need_backdrop_heal {
                    refresh_all_gpu_backdrops(hwnd);
                }
                match switcher_cmd {
                    SwitcherTickCmd::None => {}
                    SwitcherTickCmd::Close => {
                        ui::dock_switcher::close();
                    }
                    SwitcherTickCmd::OpenOrUpdate {
                        item_id,
                        app_label,
                        anchor_cx,
                        anchor_bottom_y,
                        windows,
                        app_icon,
                        scale_pref,
                        theme_progress,
                        shared_gpu,
                        text_renderer,
                    } => {
                        ui::dock_switcher::open_or_update_with_assets(
                            hwnd,
                            item_id,
                            app_label,
                            anchor_cx,
                            anchor_bottom_y,
                            windows,
                            app_icon,
                            scale_pref,
                            theme_progress,
                            shared_gpu,
                            text_renderer,
                        );
                    }
                }
                if !menu_active_now {
                    for thwnd in reassert_topmost_hwnds {
                        unsafe {
                            let _ = SetWindowPos(
                                thwnd,
                                HWND_TOPMOST,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                        }
                    }
                }
                if enforce_taskbars_on_sync {
                    system::dock::enforce_hidden_taskbar_if_enabled();
                }
            }
        }
    });
}
