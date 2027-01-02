//! Primary Win32 window procedure for the NotDynamicIsland notch.
use super::*;

pub unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let shell_msg = SHELL_HOOK_MSG.load(Ordering::Relaxed);
    if shell_msg != 0 && msg == shell_msg {
        let code = wparam.0 as u32;
        // HSHELL_WINDOWACTIVATED (4) | HSHELL_RUDEAPPACTIVATED (0x8004) | HSHELL_WINDOWCREATED (1) | HSHELL_WINDOWDESTROYED (2) | HSHELL_REDRAW (6)
        if code == 4 || code == 0x8004 || code == 1 || code == 2 || code == 6 {
            let mut dock_hwnd_opt: Option<HWND> = None;
            let mut tray_hwnd_opt: Option<HWND> = None;
            let mut island_mon_relocate: Option<system::MonitorInfo> = None;
            let mut dock_mon_relocate: Option<system::MonitorInfo> = None;
            let mut close_switcher_on_fg = false;
            let mut retarget_fg_hwnd: Option<HWND> = None;
            // Re-assert topmost Z-order so Dynamic Island is never pushed behind newly active windows (unless context menu is active)
            if !IS_MENU_ACTIVE.load(Ordering::Relaxed) {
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
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some(ref dock) = app.dock {
                            dock_hwnd_opt = Some(dock.window.hwnd);
                            app.dock_needs_item_sync = true;
                        }
                        if let Some(ref tray) = app.tray {
                            tray_hwnd_opt = Some(tray.window.hwnd);
                            app.dock_needs_item_sync = true;
                        }
                        let cur_fg = unsafe {
                            windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow()
                        };
                        if cur_fg != app.last_foreground_hwnd {
                            app.last_foreground_hwnd = cur_fg;
                            retarget_fg_hwnd = Some(cur_fg);
                            if ui::dock_switcher::is_open()
                                && !ui::dock_switcher::is_pointer_inside()
                            {
                                close_switcher_on_fg = true;
                                app.dock_switcher_pending = None;
                                app.dock_switcher_close_deadline = None;
                            }

                            // In FollowCursor mode: if user focused an app on another monitor, relocate island & dock immediately
                            if app.display_manager.target == DisplayTarget::FollowCursor {
                                let mut cursor_pt = POINT::default();
                                let _ = unsafe { GetCursorPos(&mut cursor_pt) };
                                if let Some(mon) =
                                    app.display_manager.get_target_monitor(Some(cursor_pt))
                                {
                                    island_mon_relocate = Some(mon.clone());
                                    dock_mon_relocate = Some(mon);
                                }
                            }

                            refresh_monitor_hz(hwnd, app);
                            capture_backdrop_for_mode(app);
                            wake_animation(hwnd, app);
                        } else {
                            let now = Instant::now();
                            if app.window.has_gpu_backdrop() && app.luminance_probe.is_some() {
                                if now.duration_since(app.last_backdrop_capture)
                                    >= std::time::Duration::from_millis(80)
                                {
                                    request_async_luminance_probe(app, now, false);
                                }
                                app.luminance_reprobe_at =
                                    Some(now + std::time::Duration::from_millis(140));
                                if !HIGH_FPS_ACTIVE.load(Ordering::Acquire) {
                                    set_app_timer(hwnd, app, 60);
                                }
                            } else {
                                capture_backdrop_for_mode(app);
                            }
                            if app.dock.is_some() || app.tray.is_some() {
                                wake_dock_animation(hwnd, app);
                            }
                        }
                    }
                }
            });
            if let Some(fg) = retarget_fg_hwnd {
                retarget_fg_location_hook(fg);
            }
            if close_switcher_on_fg {
                ui::dock_switcher::close();
            }
            if tray_hwnd_opt.is_some() {
                system::dock::request_tray_hidden_icons_probe(hwnd, false);
            }
            if let Some(mon) = island_mon_relocate {
                relocate_and_scale_island(hwnd, &mon);
            }
            if !IS_MENU_ACTIVE.load(Ordering::Relaxed) && !system::dock::is_tray_overflow_visible()
            {
                for thwnd in [dock_hwnd_opt, tray_hwnd_opt].into_iter().flatten() {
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
            if let Some(mon) = dock_mon_relocate {
                relocate_dock_for_monitor(hwnd, &mon);
            }
        }
        return LRESULT(0);
    }

    let taskbar_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
    if taskbar_msg != 0 && msg == taskbar_msg {
        unsafe {
            let _ = RegisterShellHookWindow(hwnd);
        }
        refresh_all_gpu_backdrops(hwnd);
        APP.with(|__cell| {
            if let Ok(mut lock) = __cell.try_borrow_mut() {
                if let Some(app) = lock.as_mut() {
                    schedule_backdrop_heals(app, Instant::now(), &[1500]);
                    wake_animation(hwnd, app);
                }
            }
        });
        system::dock::enforce_hidden_taskbar_if_enabled();
        return LRESULT(0);
    }

    match msg {
        WM_HOTKEY => {
            if (wparam.0 as i32) == HOTKEY_AI_ASSISTANT_ID {
                let mut should_focus = false;
                with_app(|app| {
                    let is_already_on_assistant =
                        app.island_state.mode == IslandMode::Expanded(ExpandedPage::Assistant);
                    if is_already_on_assistant && app.island_state.is_pinned_open {
                        // Toggle closed if hotkey is pressed while already pinned open
                        app.island_state.is_pinned_open = false;
                        app.island_state.assistant.is_input_active = false;
                        app.island_state.restore_previous_mode();
                    } else {
                        // Expand directly to AI Assistant and auto-focus prompt input
                        app.island_state.select_page(ExpandedPage::Assistant);
                        app.island_state.assistant.is_input_active = true;
                        app.island_state.is_pinned_open = true;
                        app.island_state.unhover_deadline = None;
                        should_focus = true;
                    }
                    wake_animation(hwnd, app);
                });
                if should_focus {
                    // SAFETY: Called strictly outside the UI-thread `APP` borrow.
                    unsafe {
                        let _ = BringWindowToTop(hwnd);
                        let _ = SetForegroundWindow(hwnd);
                        let _ = SetFocus(hwnd);
                    }
                }
                flush_pending_zorder_restore(hwnd);
            }
            LRESULT(0)
        }
        // 1. Defend against "Show Desktop" (Win+D, 3-finger swipe down) minimization
        WM_SYSCOMMAND => {
            if (wparam.0 & 0xFFF0) == SC_MINIMIZE as usize {
                // Top notch is a permanent hardware HUD, refuse shell minimize commands
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        // 2. Defend against Z-order demotion & shell forced hiding
        WM_WINDOWPOSCHANGING => {
            let wp = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
            // Clear SWP_HIDEWINDOW so Windows Explorer cannot force the notch to disappear
            wp.flags &= !SWP_HIDEWINDOW;
            // Only defend if the shell is attempting to demote the notch to the bottom of the Z-stack.
            // Never re-route if a popup menu or other topmost window is legitimately positioned above it!
            if wp.hwndInsertAfter == HWND_BOTTOM || wp.hwndInsertAfter == HWND_NOTOPMOST {
                wp.hwndInsertAfter = HWND_TOPMOST;
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            // Lock-free sub-microsecond hit-testing: completely bypasses APP.lock()
            if IS_DRAGGING_SLIDER.load(Ordering::Relaxed) {
                return LRESULT(HTCLIENT as isize);
            }

            let screen_x = (lparam.0 & 0xFFFF) as i16 as i32;
            let screen_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;

            let mut pt = POINT {
                x: screen_x,
                y: screen_y,
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }

            let min_x = HIT_MIN_X.load(Ordering::Relaxed);
            let max_x = HIT_MAX_X.load(Ordering::Relaxed);
            let min_y = HIT_MIN_Y.load(Ordering::Relaxed);
            let max_y = HIT_MAX_Y.load(Ordering::Relaxed);

            if pt.x >= min_x && pt.x <= max_x && pt.y >= min_y && pt.y <= max_y {
                return LRESULT(HTCLIENT as isize);
            }

            // Check sub-notification pill hit zone if active
            let s_min_x = SUB_MIN_X.load(Ordering::Relaxed);
            let s_max_x = SUB_MAX_X.load(Ordering::Relaxed);
            if s_min_x != s_max_x {
                let s_min_y = SUB_MIN_Y.load(Ordering::Relaxed);
                let s_max_y = SUB_MAX_Y.load(Ordering::Relaxed);
                if pt.x >= s_min_x && pt.x <= s_max_x && pt.y >= s_min_y && pt.y <= s_max_y {
                    return LRESULT(HTCLIENT as isize);
                }
            }

            // Pass clicks through to whatever application is behind the transparent canvas!
            LRESULT(HTTRANSPARENT as isize)
        }

        WM_SETCURSOR => {
            if ((lparam.0 & 0xFFFF) as i16 as isize) == (HTCLIENT as isize) {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::SetCursor(
                        windows::Win32::UI::WindowsAndMessaging::LoadCursorW(
                            None,
                            windows::Win32::UI::WindowsAndMessaging::IDC_ARROW,
                        )
                        .unwrap_or_default(),
                    );
                }
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }

        WM_LBUTTONDOWN => {
            if ui::glass_menu::is_open() {
                ui::glass_menu::close_active_menu();
                IS_MENU_ACTIVE.store(false, Ordering::Relaxed);
            }
            let s = ISLAND_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let cx = ((lparam.0 & 0xFFFF) as i16 as f32) / s;
            let cy = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / s;

            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let cur_x = app.springs.x.current;
                        let cur_y = app.springs.y.current;
                        let cur_w = app.springs.width.current;

                        // 1. Check if user clicked/dragged on the media seek bar
                        match app.island_state.mode {
                            IslandMode::Expanded(ExpandedPage::Music) => {
                                let progress_x = cur_x + 56.0;
                                let progress_w = cur_w - 112.0;
                                let bar_y = cur_y + 108.0;
                                let bar_rect = Rect {
                                    x: progress_x - 8.0,
                                    y: bar_y - 10.0,
                                    w: progress_w + 16.0,
                                    h: 20.0,
                                };
                                if bar_rect.contains(cx, cy)
                                    && app.island_state.media_info.duration_secs > 0
                                {
                                    app.island_state.is_dragging_slider = true;
                                    let frac = ((cx - progress_x) / progress_w).clamp(0.0, 1.0);
                                    let seek_secs = (frac
                                        * app.island_state.media_info.duration_secs as f32)
                                        as u32;
                                    app.island_state.drag_seek_secs = Some(seek_secs);
                                    unsafe {
                                        let _ = SetCapture(hwnd);
                                    }
                                    wake_animation(hwnd, app);
                                    return;
                                }
                                if app.island_state.media_app_vol_available {
                                    let (_, slider_hit_rect, _, _) =
                                        LayoutManager::media_volume_rects(cur_x, cur_y, cur_w);
                                    if slider_hit_rect.contains(cx, cy) {
                                        let (frac, pct) =
                                            compute_media_volume_drag(cx, cur_x, cur_y, cur_w);
                                        app.island_state.is_dragging_media_volume = true;
                                        app.island_state.drag_media_volume = Some(pct);
                                        app.island_state.media_app_volume = pct;
                                        app.island_state.media_app_muted = false;
                                        IS_DRAGGING_SLIDER.store(true, Ordering::Relaxed);
                                        if let Some(mvc) = &app.media_volume_ctrl {
                                            mvc.set_volume(frac, true);
                                        }
                                        unsafe {
                                            let _ = SetCapture(hwnd);
                                        }
                                        wake_animation(hwnd, app);
                                        return;
                                    }
                                }
                            }
                            IslandMode::Lyrics => {
                                let progress_x = cur_x + 50.0;
                                let progress_w = 110.0;
                                let bar_y = cur_y + 78.0;
                                let bar_rect = Rect {
                                    x: progress_x - 6.0,
                                    y: bar_y - 10.0,
                                    w: progress_w + 12.0,
                                    h: 20.0,
                                };
                                if bar_rect.contains(cx, cy)
                                    && app.island_state.media_info.duration_secs > 0
                                {
                                    app.island_state.is_dragging_slider = true;
                                    let frac = ((cx - progress_x) / progress_w).clamp(0.0, 1.0);
                                    let seek_secs = (frac
                                        * app.island_state.media_info.duration_secs as f32)
                                        as u32;
                                    app.island_state.drag_seek_secs = Some(seek_secs);
                                    unsafe {
                                        let _ = SetCapture(hwnd);
                                    }
                                    wake_animation(hwnd, app);
                                    return;
                                }
                            }
                            _ => {}
                        }

                        // 2. Check if user clicked a card on Shelf for drag-and-drop
                        if let IslandMode::Expanded(ExpandedPage::Shelf) = app.island_state.mode {
                            let cur_x = app.springs.x.current;
                            let cur_w = app.springs.width.current;
                            let item_count = app.island_state.shelf.items.len();
                            for i in 0..item_count {
                                let card_rect = app
                                    .layout
                                    .get_shelf_card_rect(i, item_count, cur_x, cur_y, cur_w);
                                let close_rect = Rect {
                                    x: card_rect.x + card_rect.w - 14.0,
                                    y: card_rect.y + 2.0,
                                    w: 12.0,
                                    h: 12.0,
                                };
                                if card_rect.contains(cx, cy) && !close_rect.contains(cx, cy) {
                                    app.island_state.pending_shelf_drag = Some((i, cx, cy));
                                    unsafe {
                                        let _ = SetCapture(hwnd);
                                    }
                                    break;
                                }
                            }
                        }

                        // 3. If ToDo is in input mode and user clicks outside input pill, commit task
                        if app.island_state.todo.is_input_active {
                            let right_x = cur_x + 288.0;
                            let input_rect = Rect {
                                x: right_x,
                                y: cur_y + 92.0,
                                w: 146.0,
                                h: 26.0,
                            };
                            if !input_rect.contains(cx, cy) {
                                app.island_state.todo.commit_input();
                                wake_animation(hwnd, app);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_CAPTURECHANGED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.island_state.pending_shelf_drag = None;
                        app.island_state.is_dragging_slider = false;
                        app.island_state.is_dragging_media_volume = false;
                        app.island_state.drag_media_volume = None;
                        IS_DRAGGING_SLIDER.store(false, Ordering::Relaxed);
                        app.island_state.is_color_picker_active = false;
                    }
                }
            });
            LRESULT(0)
        }

        WM_MOUSEMOVE => {
            let s = ISLAND_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let cx = ((lparam.0 & 0xFFFF) as i16 as f32) / s;
            let cy = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / s;

            // Non-blocking try_lock avoids stalling the OS mouse input thread
            let mut shelf_drag_item: Option<system::shelf::ShelfItem> = None;
            APP.with(|__cell| {
        if let Ok(mut lock) = __cell.try_borrow_mut() {
                if let Some(app) = lock.as_mut() {
                    // Check if pending shelf drag exceeded drag threshold (4px)
                    if let Some((idx, sx, sy)) = app.island_state.pending_shelf_drag {
                        let dist = ((cx - sx).powi(2) + (cy - sy).powi(2)).sqrt();
                        if dist > 4.0 {
                            app.island_state.pending_shelf_drag = None;
                            unsafe {
                                let _ = ReleaseCapture();
                            }
                            if let Some(item) = app.island_state.shelf.items.get(idx).cloned() {
                                app.island_state.dragging_shelf_index = Some(idx);
                                app.island_state.shelf_drag_out_spring.snap_to(0.0);
                                app.island_state.shelf_drag_out_spring.set_target(1.0);
                                wake_animation(hwnd, app);
                                set_app_timer(hwnd, app, 16);
                                shelf_drag_item = Some(item);
                            }
                        }
                    }

                    if shelf_drag_item.is_none() {
                        if app.island_state.is_dragging_slider {
                            let cur_x = app.springs.x.current;
                            let cur_w = app.springs.width.current;
                            let (progress_x, progress_w) = match app.island_state.mode {
                                IslandMode::Lyrics => (cur_x + 50.0, 110.0),
                                _ => (cur_x + 56.0, cur_w - 112.0),
                            };
                            let frac = ((cx - progress_x) / progress_w).clamp(0.0, 1.0);
                            let seek_secs = (frac * app.island_state.media_info.duration_secs as f32) as u32;
                            app.island_state.drag_seek_secs = Some(seek_secs);
                            wake_animation(hwnd, app);
                        } else if app.island_state.is_dragging_media_volume {
                            let cur_x = app.springs.x.current;
                            let cur_y = app.springs.y.current;
                            let cur_w = app.springs.width.current;
                            let (frac, pct) = compute_media_volume_drag(cx, cur_x, cur_y, cur_w);
                            app.island_state.drag_media_volume = Some(pct);
                            app.island_state.media_app_volume = pct;
                            app.island_state.media_app_muted = false;
                            if let Some(mvc) = &app.media_volume_ctrl {
                                mvc.set_volume(frac, true);
                            }
                            wake_animation(hwnd, app);
                        } else if !app.island_state.is_hovered {
                            app.last_hover_cursor = Some((cx, cy));
                            app.last_hover_zone = None;
                            app.island_state.on_mouse_enter();
                            maybe_refresh_media_volume(app);
                            wake_animation(hwnd, app);

                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            unsafe {
                                let _ = TrackMouseEvent(&mut tme);
                            }
                        } else {
                            let new_zone = app.layout.hover_zone_key(cx, cy);
                            let moved_on_slider = matches!(new_zone, Some(z) if z == usize::MAX || z == usize::MAX - 1)
                                && app
                                    .last_hover_cursor
                                    .map(|(lx, ly)| (cx - lx).abs() >= 2.0 || (cy - ly).abs() >= 2.0)
                                    .unwrap_or(true);
                            if new_zone != app.last_hover_zone || moved_on_slider {
                                app.last_hover_zone = new_zone;
                                app.last_hover_cursor = Some((cx, cy));
                                request_island_hover_repaint(app);
                            }
                        }
                    }
                }
            }
    });

            if let Some(item) = shelf_drag_item {
                system::shelf::start_drag_drop(hwnd, &item);
                let mut cur_pt = POINT::default();
                let has_pt = unsafe { GetCursorPos(&mut cur_pt) }.is_ok();
                if has_pt {
                    unsafe {
                        let _ = ScreenToClient(hwnd, &mut cur_pt);
                    }
                }
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            app.island_state.dragging_shelf_index = None;
                            app.island_state.shelf_drag_out_spring.set_target(0.0);
                            app.island_state.pending_shelf_drag = None;
                            if has_pt {
                                let s = app.dpi_scale;
                                let lx = cur_pt.x as f32 / s;
                                let ly = cur_pt.y as f32 / s;
                                let inside = lx >= app.springs.x.current
                                    && lx <= app.springs.x.current + app.springs.width.current
                                    && ly >= 0.0
                                    && ly
                                        <= app.springs.y.current + app.springs.height.current + 6.0;
                                if !inside {
                                    app.island_state.on_mouse_leave();
                                }
                            }
                            wake_animation(hwnd, app);
                        }
                    }
                });
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.last_hover_cursor = None;
                        app.last_hover_zone = None;
                        if !app.island_state.is_dragging_slider
                            && !app.island_state.is_dragging_media_volume
                            && !app.island_state.todo.is_input_active
                            && !app.island_state.weather_city_input_active
                            && !app.island_state.weather_city_searching
                        {
                            app.island_state.assistant.is_input_active = false;
                            app.island_state.on_mouse_leave();
                            wake_animation(hwnd, app);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let s = ISLAND_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let cx = ((lparam.0 & 0xFFFF) as i16 as f32) / s;
            let cy = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / s;
            let mut app_to_activate: Option<String> = None;
            let mut open_screenshot_markup: Option<Option<std::path::PathBuf>> = None;
            let mut updater_for_confirm: Option<UpdateManager> = None;

            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        // If user was pending shelf drag, but released without dragging -> copy to clipboard!
                        if let Some((idx, _, _)) = app.island_state.pending_shelf_drag.take() {
                            unsafe {
                                let _ = ReleaseCapture();
                            }
                            if let Some(item) = app.island_state.shelf.items.get(idx).cloned() {
                                copy_shelf_item_to_clipboard(&item, &mut app.island_state);
                            }
                            wake_animation(hwnd, app);
                            return;
                        }

                        // Check if we were dragging the media slider
                        if app.island_state.is_dragging_slider {
                            unsafe {
                                let _ = ReleaseCapture();
                            }
                            app.island_state.is_dragging_slider = false;
                            if let Some(seek_secs) = app.island_state.drag_seek_secs.take() {
                                if let Some(mc) = &app.media_ctrl {
                                    mc.seek_to(seek_secs);
                                }
                                app.island_state.seek_clock(seek_secs as f64);
                            }
                            wake_animation(hwnd, app);
                            return;
                        }

                        if app.island_state.is_dragging_media_volume {
                            app.island_state.is_dragging_media_volume = false;
                            IS_DRAGGING_SLIDER.store(false, Ordering::Relaxed);
                            unsafe {
                                let _ = ReleaseCapture();
                            }
                            let cur_x = app.springs.x.current;
                            let cur_y = app.springs.y.current;
                            let cur_w = app.springs.width.current;
                            let (frac, pct) = compute_media_volume_drag(cx, cur_x, cur_y, cur_w);
                            app.island_state.drag_media_volume = None;
                            app.island_state.media_app_volume = pct;
                            app.island_state.media_app_muted = false;
                            if let Some(mvc) = &app.media_volume_ctrl {
                                mvc.set_volume(frac, true);
                            }
                            wake_animation(hwnd, app);
                            return;
                        }

                        // Check if eyedropper color picker was active
                        if app.island_state.is_color_picker_active {
                            app.island_state.is_color_picker_active = false;
                            unsafe {
                                let _ = ReleaseCapture();
                            }
                            if let Some(c) = system::color_picker::ScreenColor::pick_at_cursor() {
                                c.copy_to_clipboard();
                                app.island_state.show_notification(
                                    ui::NotificationKind::ColorPicked {
                                        hex: c.hex(),
                                        rgb: c.rgb_string(),
                                    },
                                    3500,
                                );
                            }
                            wake_animation(hwnd, app);
                            return;
                        }

                        let action = app.layout.handle_click(cx, cy);

                        // If assistant input is active and click is not focusing or submitting it, unfocus input
                        if app.island_state.assistant.is_input_active
                            && !matches!(
                                action,
                                Some(
                                    ClickAction::AssistantFocusInput
                                        | ClickAction::AssistantSubmitPrompt
                                )
                            )
                        {
                            app.island_state.assistant.is_input_active = false;
                            wake_animation(hwnd, app);
                        }

                        match action {
                            Some(ClickAction::PrevPage) => {
                                app.island_state.cycle_page(false);
                                if app.island_state.active_page == ExpandedPage::Weather
                                    && app.island_state.weather.is_stale()
                                {
                                    if let Some(wm) = &app.weather_manager {
                                        wm.trigger_refresh();
                                    }
                                }
                                maybe_refresh_media_volume(app);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::NextPage) => {
                                app.island_state.cycle_page(true);
                                if app.island_state.active_page == ExpandedPage::Weather
                                    && app.island_state.weather.is_stale()
                                {
                                    if let Some(wm) = &app.weather_manager {
                                        wm.trigger_refresh();
                                    }
                                }
                                maybe_refresh_media_volume(app);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::SelectPage(page)) => {
                                if page == ExpandedPage::Weather
                                    && app.island_state.weather.is_stale()
                                {
                                    if let Some(wm) = &app.weather_manager {
                                        wm.trigger_refresh();
                                    }
                                }
                                app.island_state.select_page(page);
                                maybe_refresh_media_volume(app);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::ToggleLyrics) => {
                                app.island_state.toggle_lyrics();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::ToggleRomaji) => {
                                app.island_state.show_romaji = !app.island_state.show_romaji;
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::ToggleGlassTheme) => {
                                app.island_state.toggle_glass_theme();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::SeekRelative(delta)) => {
                                let cur_pos = app.island_state.media_info.position_secs;
                                let dur = app.island_state.media_info.duration_secs;
                                let new_pos = if delta < 0 {
                                    cur_pos.saturating_sub((-delta) as u32)
                                } else if dur > 0 {
                                    (cur_pos + delta as u32).min(dur)
                                } else {
                                    cur_pos + delta as u32
                                };
                                if let Some(mc) = &app.media_ctrl {
                                    mc.seek_to(new_pos);
                                }
                                app.island_state.seek_clock(new_pos as f64);
                                app.island_state.reset_lyrics_manual_scroll();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::TogglePlayPause) => {
                                if let Some(mc) = &app.media_ctrl {
                                    mc.toggle_play_pause();
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::SkipNext) => {
                                if let Some(mc) = &app.media_ctrl {
                                    mc.skip_next();
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::SkipPrev) => {
                                if let Some(mc) = &app.media_ctrl {
                                    mc.skip_previous();
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::SeekMedia(secs)) => {
                                if let Some(mc) = &app.media_ctrl {
                                    mc.seek_to(secs);
                                }
                                app.island_state.seek_clock(secs as f64);
                                app.island_state.reset_lyrics_manual_scroll();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::ToggleMediaMute) => {
                                if app.island_state.media_app_vol_available {
                                    app.island_state.media_app_muted =
                                        !app.island_state.media_app_muted;
                                    if let Some(mvc) = &app.media_volume_ctrl {
                                        mvc.toggle_mute();
                                    }
                                    wake_animation(hwnd, app);
                                }
                            }
                            Some(ClickAction::OpenShelfItem(idx)) => {
                                if let Some(item) = app.island_state.shelf.items.get(idx).cloned() {
                                    copy_shelf_item_to_clipboard(&item, &mut app.island_state);
                                    wake_animation(hwnd, app);
                                }
                            }
                            Some(ClickAction::RemoveShelfItem(idx)) => {
                                app.island_state.shelf.remove_at(idx);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::ToggleTodo(id)) => {
                                app.island_state.todo.toggle(id);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::PromptAddTask) => {
                                app.island_state.todo.start_input();
                                unsafe {
                                    let _ = SetFocus(hwnd);
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CommitAddTask) => {
                                app.island_state.todo.commit_input();
                                app.island_state.todo.is_input_active = false;
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CancelAddTask) => {
                                app.island_state.todo.cancel_input();
                                app.island_state.todo.is_input_active = false;
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::ClearDoneTodo) => {
                                app.island_state.todo.clear_done();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::ToggleTimer) => {
                                app.island_state.focus_timer.toggle();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::ResetTimer) => {
                                app.island_state.focus_timer.reset();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::SetTimerMode(mode)) => {
                                app.island_state.focus_timer.set_mode(mode);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::AdjustTimerMins(delta)) => {
                                let cur_mins = app.island_state.focus_timer.total_seconds / 60;
                                let new_mins = if delta < 0 {
                                    cur_mins.saturating_sub((-delta) as u32).max(1)
                                } else {
                                    (cur_mins + delta as u32).min(180)
                                };
                                app.island_state.focus_timer.set_duration_mins(new_mins);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CalendarPrevMonth) => {
                                app.island_state.calendar.prev_month();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CalendarNextMonth) => {
                                app.island_state.calendar.next_month();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CalendarJumpToToday) => {
                                app.island_state.calendar.jump_to_today();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CalendarSelectDay(d)) => {
                                app.island_state.calendar.select_day(d);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CalendarPromptAddEvent) => {
                                app.island_state.calendar.start_input();
                                unsafe {
                                    let _ = SetFocus(hwnd);
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CalendarCommitAddEvent) => {
                                app.island_state.calendar.commit_input();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CalendarCancelAddEvent) => {
                                app.island_state.calendar.cancel_input();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CalendarDeleteEvent(id)) => {
                                app.island_state.calendar.delete_event(id);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CalendarSyncGoogle) => {
                                app.island_state.calendar.trigger_sync(hwnd);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::ToggleMicMute) => {
                                if let Some(muted) = system::privacy::toggle_default_mic_mute() {
                                    app.island_state.privacy.mic_muted = muted;
                                    wake_animation(hwnd, app);
                                }
                            }
                            Some(ClickAction::TriggerSnip) => {
                                system::snip::trigger_screen_snip();
                            }
                            Some(ClickAction::StartColorPicker) => {
                                app.island_state.is_color_picker_active = true;
                                unsafe {
                                    let _ = SetCapture(hwnd);
                                }
                                app.island_state.show_banner(
                                    "Eyedropper".to_string(),
                                    "Color Picker Active".to_string(),
                                    "Click anywhere on screen to copy hex color".to_string(),
                                );
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::RefreshWeather) => {
                                if let Some(wm) = &app.weather_manager {
                                    wm.trigger_refresh();
                                    app.island_state.show_banner(
                                        "Weather".to_string(),
                                        "Refreshing Weather".to_string(),
                                        "Fetching live forecast for current location..."
                                            .to_string(),
                                    );
                                    wake_animation(hwnd, app);
                                }
                            }
                            Some(ClickAction::WeatherPromptCity) => {
                                app.island_state.start_weather_city_input();
                                unsafe {
                                    let _ = SetFocus(hwnd);
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::WeatherFocusCityInput) => {
                                let is_shift = unsafe {
                                    (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10)
                                        as i16)
                                        < 0
                                };
                                let cur_x = app.springs.x.current;
                                let text_start_x = LayoutManager::weather_input_text_start_x(cur_x);
                                app.island_state.weather_city_input.set_cursor_from_x(
                                    cx,
                                    text_start_x,
                                    &app.text_renderer,
                                    10.0,
                                    false,
                                    is_shift,
                                );
                                let visible_w = LayoutManager::weather_input_visible_w();
                                app.island_state.weather_city_input.update_scroll(
                                    &app.text_renderer,
                                    10.0,
                                    false,
                                    visible_w,
                                    12.0,
                                );
                                unsafe {
                                    let _ = SetFocus(hwnd);
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::WeatherCommitCity) => {
                                commit_weather_city_input(hwnd, app);
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::WeatherCancelCity) => {
                                if let Some(wm) = &app.weather_manager {
                                    wm.cancel_pending_pin();
                                }
                                app.island_state.cancel_weather_city_input();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::WeatherUseAutoLocation) => {
                                if let Some(wm) = &app.weather_manager {
                                    wm.cancel_pending_pin();
                                    wm.clear_manual_location();
                                }
                                app.island_state.weather_is_manual = false;
                                app.island_state.cancel_weather_city_input();
                                app.island_state.show_banner(
                                    "Weather".to_string(),
                                    "Auto Location Enabled".to_string(),
                                    "Detecting weather for current location...".to_string(),
                                );
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::AssistantFocusInput) => {
                                app.island_state.assistant.start_input();
                                let is_shift = unsafe {
                                    (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10)
                                        as i16)
                                        < 0
                                };
                                let cur_x = app.springs.x.current;
                                let text_start_x =
                                    LayoutManager::assistant_input_text_start_x(cur_x);
                                app.island_state.assistant.input.set_cursor_from_x(
                                    cx,
                                    text_start_x,
                                    &app.text_renderer,
                                    LayoutManager::ASSISTANT_INPUT_FONT_SIZE,
                                    false,
                                    is_shift,
                                );
                                let cur_w = app.springs.width.current;
                                let visible_w = LayoutManager::assistant_input_visible_w(cur_w);
                                app.island_state.assistant.input.update_scroll(
                                    &app.text_renderer,
                                    LayoutManager::ASSISTANT_INPUT_FONT_SIZE,
                                    false,
                                    visible_w,
                                    16.0,
                                );
                                unsafe {
                                    let _ = SetFocus(hwnd);
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::TodoFocusInput) => {
                                let is_shift = unsafe {
                                    (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10)
                                        as i16)
                                        < 0
                                };
                                let cur_x = app.springs.x.current;
                                let text_start_x = LayoutManager::todo_input_text_start_x(cur_x);
                                app.island_state.todo.input.set_cursor_from_x(
                                    cx,
                                    text_start_x,
                                    &app.text_renderer,
                                    10.0,
                                    false,
                                    is_shift,
                                );
                                let visible_w = LayoutManager::todo_input_visible_w();
                                app.island_state.todo.input.update_scroll(
                                    &app.text_renderer,
                                    10.0,
                                    false,
                                    visible_w,
                                    12.0,
                                );
                                unsafe {
                                    let _ = SetFocus(hwnd);
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::CalendarFocusInput) => {
                                let is_shift = unsafe {
                                    (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10)
                                        as i16)
                                        < 0
                                };
                                let cur_x = app.springs.x.current;
                                let text_start_x =
                                    LayoutManager::calendar_input_text_start_x(cur_x);
                                app.island_state.calendar.input.set_cursor_from_x(
                                    cx,
                                    text_start_x,
                                    &app.text_renderer,
                                    10.0,
                                    false,
                                    is_shift,
                                );
                                let cur_w = app.springs.width.current;
                                let visible_w = LayoutManager::calendar_input_visible_w(cur_w);
                                app.island_state.calendar.input.update_scroll(
                                    &app.text_renderer,
                                    10.0,
                                    false,
                                    visible_w,
                                    12.0,
                                );
                                unsafe {
                                    let _ = SetFocus(hwnd);
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::AssistantSubmitPrompt) => {
                                if let Some(prompt) = app.island_state.assistant.commit_prompt() {
                                    if !handle_assistant_local_command(&prompt, hwnd, app) {
                                        let history: Vec<system::assistant::ChatMessage> =
                                            if app.island_state.assistant.messages.len() > 1 {
                                                let all = &app.island_state.assistant.messages;
                                                let count = all.len() - 1;
                                                let start = count.saturating_sub(6);
                                                all[start..count].to_vec()
                                            } else {
                                                Vec::new()
                                            };
                                        app.assistant_manager.submit_prompt(prompt, history, hwnd);
                                    }
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::AssistantClear) => {
                                app.island_state.assistant.clear();
                                wake_animation(hwnd, app);
                            }
                            Some(ClickAction::AssistantCopyResponse) => {
                                let text = app.island_state.assistant.last_response.clone();
                                if !text.is_empty() {
                                    system::shelf::copy_text_to_clipboard(&text);
                                    app.island_state.show_banner(
                                        "AI Assistant".to_string(),
                                        "Response Copied".to_string(),
                                        "AI response copied to clipboard".to_string(),
                                    );
                                    wake_animation(hwnd, app);
                                }
                            }
                            Some(ClickAction::ActivateApp { app_name }) => {
                                app.island_state.dismiss_sub_notification();
                                if matches!(app.island_state.mode, IslandMode::Notification(_)) {
                                    app.island_state.restore_previous_mode();
                                }
                                wake_animation(hwnd, app);
                                app_to_activate = Some(app_name);
                            }
                            Some(ClickAction::OpenLatestScreenshotMarkup) => {
                                app.island_state.dismiss_sub_notification();
                                if matches!(app.island_state.mode, IslandMode::Notification(_)) {
                                    app.island_state.restore_previous_mode();
                                }
                                let shelf_hint = app.island_state.shelf.latest_image_path();
                                wake_animation(hwnd, app);
                                open_screenshot_markup = Some(shelf_hint);
                            }
                            Some(ClickAction::InstallAvailableUpdate) => {
                                if let Some(card) = app.update_manager.current_available_card() {
                                    app.island_state.show_update_card(card);
                                    wake_animation(hwnd, app);
                                } else {
                                    app.island_state.dismiss_sub_notification();
                                    if matches!(app.island_state.mode, IslandMode::Notification(_))
                                    {
                                        app.island_state.restore_previous_mode();
                                    }
                                    wake_animation(hwnd, app);
                                }
                            }
                            Some(ClickAction::ConfirmInstallUpdate) => {
                                updater_for_confirm = Some(app.update_manager.clone());
                            }
                            Some(ClickAction::DismissUpdateCard) => {
                                app.island_state.dismiss_update_card();
                                wake_animation(hwnd, app);
                            }
                            None => {
                                // If user clicks anywhere on Resting or Closed notch, expand to active page!
                                match app.island_state.mode {
                                    IslandMode::Resting | IslandMode::Closed => {
                                        app.island_state.on_mouse_enter();
                                        maybe_refresh_media_volume(app);
                                        wake_animation(hwnd, app);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            });

            if let Some(app_name) = app_to_activate {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                        windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                    );
                }
                std::thread::spawn(move || {
                    activate_application(&app_name);
                });
            }

            if let Some(shelf_hint) = open_screenshot_markup {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                        windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                    );
                }
                system::snip::open_latest_screenshot_markup_async(shelf_hint);
            }

            if let Some(updater) = updater_for_confirm {
                updater.confirm_install_from_card();
            }

            LRESULT(0)
        }

        WM_RBUTTONDOWN => {
            if ui::glass_menu::is_open() {
                ui::glass_menu::close_active_menu();
                IS_MENU_ACTIVE.store(false, Ordering::Relaxed);
            }
            LRESULT(0)
        }

        WM_RBUTTONUP => {
            let mut cancel_color_picker = false;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if app.island_state.is_color_picker_active {
                            app.island_state.is_color_picker_active = false;
                            wake_animation(hwnd, app);
                            cancel_color_picker = true;
                        }
                    }
                }
            });
            if cancel_color_picker {
                // SAFETY: Released strictly outside the UI-thread `APP` borrow.
                unsafe {
                    let _ = ReleaseCapture();
                }
                return LRESULT(0);
            }

            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                let start_with_windows = system::startup::is_auto_start_enabled();
                let snapshot = APP.with(|__cell| {
                    if let Ok(lock) = __cell.try_borrow() {
                        lock.as_ref().map(|app| {
                            (
                                matches!(
                                    app.island_state.mode,
                                    IslandMode::Expanded(_) | IslandMode::Lyrics
                                ),
                                app.display_manager.target,
                                app.display_manager.monitors.clone(),
                                app.island_state.shape,
                                app.dock_config.enabled,
                                app.dock_config.show_system_tray,
                                app.dock_config.smart_autohide,
                                app.dock_config.magnification,
                                app.dock_config.show_in_screenshots,
                                app.island_state.glass_theme == ui::GlassTheme::DarkObsidian,
                                app.island_state.show_resting_lyrics,
                                app.ui_scale_pref,
                                app.weather_manager
                                    .as_ref()
                                    .map(|wm| wm.is_manual_location())
                                    .unwrap_or(false),
                                app.update_manager.menu_label(),
                                app.island_state.theme_spring.current,
                                app.window.shared_gpu_context(),
                                Arc::clone(&app.text_renderer),
                            )
                        })
                    } else {
                        None
                    }
                });

                if let Some((
                    is_expanded,
                    target,
                    monitors,
                    cur_shape,
                    d_on,
                    d_tray,
                    d_auto,
                    d_mag,
                    d_shots,
                    is_dark,
                    show_resting_lyrics,
                    scale_pref,
                    is_manual_loc,
                    update_menu_label,
                    theme_progress,
                    shared_gpu,
                    text_renderer,
                )) = snapshot
                {
                    use system::display::UiScalePref;
                    use ui::glass_menu::GlassMenuItem;
                    let item = |id: u32, label: &str| GlassMenuItem::Action {
                        id,
                        label: label.to_string(),
                        checked: None,
                        radio: false,
                    };
                    let chk = |id: u32, label: &str, active: bool| GlassMenuItem::Action {
                        id,
                        label: label.to_string(),
                        checked: Some(active),
                        radio: false,
                    };
                    let rad = |id: u32, label: &str, active: bool| GlassMenuItem::Action {
                        id,
                        label: label.to_string(),
                        checked: Some(active),
                        radio: true,
                    };

                    let mut display_items = vec![
                        rad(
                            2000,
                            "Follow Active Cursor",
                            target == DisplayTarget::FollowCursor,
                        ),
                        GlassMenuItem::Separator,
                    ];
                    for mon in &monitors {
                        display_items.push(rad(
                            2000 + mon.index as u32,
                            &mon.name,
                            target == DisplayTarget::Specific(mon.index),
                        ));
                    }

                    let scale_items = vec![
                        rad(2100, "Auto (Recommended)", scale_pref == UiScalePref::Auto),
                        GlassMenuItem::Separator,
                        rad(
                            2101,
                            "100% (Compact)",
                            scale_pref == UiScalePref::Fixed(100),
                        ),
                        rad(
                            2102,
                            "125% (2K Balanced)",
                            scale_pref == UiScalePref::Fixed(125),
                        ),
                        rad(2103, "150% (Large)", scale_pref == UiScalePref::Fixed(150)),
                        rad(2104, "175%", scale_pref == UiScalePref::Fixed(175)),
                        rad(
                            2105,
                            "200% (4K Crisp)",
                            scale_pref == UiScalePref::Fixed(200),
                        ),
                    ];

                    let mut items = vec![
                        item(
                            1000,
                            if is_expanded {
                                "Collapse to Notch"
                            } else {
                                "Expand Dynamic Island"
                            },
                        ),
                        GlassMenuItem::Submenu {
                            label: "Display Target".to_string(),
                            items: display_items,
                        },
                        GlassMenuItem::Submenu {
                            label: "UI Scale".to_string(),
                            items: scale_items,
                        },
                        GlassMenuItem::Submenu {
                            label: "Island Shape".to_string(),
                            items: vec![
                                rad(
                                    1040,
                                    "Top Notch (Bezel Attached)",
                                    cur_shape == ui::IslandShape::TopNotch,
                                ),
                                rad(
                                    1041,
                                    "Floating Pill (Capsule)",
                                    cur_shape == ui::IslandShape::FloatingPill,
                                ),
                            ],
                        },
                        chk(1057, "Resting Live Lyrics", show_resting_lyrics),
                        chk(1058, "Run on Startup", start_with_windows),
                        GlassMenuItem::Submenu {
                            label: "Dock (Bottom Bar)".to_string(),
                            items: vec![
                                chk(1050, "Show Dock (Bottom Bar)", d_on),
                                chk(1056, "Show System Tray Island", d_tray),
                                chk(1051, "Smart Auto-Hide (Maximized Windows)", d_auto),
                                chk(1052, "Hover Magnification", d_mag),
                                chk(1055, "Show Dock in Screenshots", d_shots),
                                GlassMenuItem::Separator,
                                item(1054, "Re-import Taskbar Pins"),
                            ],
                        },
                        item(
                            1030,
                            if is_dark {
                                "Switch to Light Glass"
                            } else {
                                "Switch to Dark Obsidian"
                            },
                        ),
                        item(1032, "Save Screenshot (PNG)"),
                        item(1036, "Pin Weather City..."),
                        item(1033, "Refresh Weather Data"),
                    ];
                    if is_manual_loc {
                        items.push(item(1035, "Use Auto Weather Location"));
                    }
                    items.push(GlassMenuItem::Separator);
                    items.push(item(1034, &update_menu_label));
                    items.push(item(1031, "GitHub Repository"));
                    items.push(GlassMenuItem::Separator);
                    items.push(item(1099, "Exit NotDynamicIsland"));

                    IS_MENU_ACTIVE.store(true, Ordering::Relaxed);
                    if !ui::glass_menu::open_context_menu_with_pref(
                        hwnd,
                        pt,
                        items,
                        ui::glass_menu::GlassMenuOrigin::Island,
                        theme_progress,
                        scale_pref,
                        shared_gpu,
                        text_renderer,
                    ) {
                        IS_MENU_ACTIVE.store(false, Ordering::Relaxed);
                    }
                }
            }
            LRESULT(0)
        }

        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            unsafe {
                let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
                let mut added_any = false;
                for i in 0..count {
                    let mut buf = vec![0u16; 1024];
                    let len = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if len > 0 {
                        let path_str = String::from_utf16_lossy(&buf[..len as usize]);
                        let path = PathBuf::from(path_str);

                        if let Some(file) = system::shelf::ShelfFile::from_path(path) {
                            APP.with(|__cell| {
                                if let Ok(mut lock) = __cell.try_borrow_mut() {
                                    if let Some(app) = lock.as_mut() {
                                        app.island_state.shelf.add(file.with_enter_anim());
                                        app.island_state.shelf_drop_flash_spring.snap_to(0.0);
                                        app.island_state.shelf_drop_flash_spring.set_target(1.0);
                                        app.island_state.select_page(ExpandedPage::Shelf);
                                        added_any = true;
                                    }
                                }
                            });
                        }
                    }
                }
                DragFinish(hdrop);
                if added_any {
                    APP.with(|__cell| {
                        if let Ok(mut lock) = __cell.try_borrow_mut() {
                            if let Some(app) = lock.as_mut() {
                                wake_animation(hwnd, app);
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }

        WM_CHAR => {
            let code = (wparam.0 & 0xFFFF) as u16;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if app.island_state.todo.is_input_active {
                            if code == 13 {
                                // Enter: commit task
                                app.island_state.todo.commit_input();
                                wake_animation(hwnd, app);
                            } else if code == 27 {
                                // Esc: cancel input
                                app.island_state.todo.cancel_input();
                                wake_animation(hwnd, app);
                            } else if code == 1 {
                                // Ctrl+A: Select All
                                app.island_state.todo.input.select_all();
                                wake_animation(hwnd, app);
                            } else if code == 3 {
                                // Ctrl+C: Copy selected
                                if let Some(clip) = app.island_state.todo.input.selected_text() {
                                    system::shelf::copy_text_to_clipboard(&clip);
                                }
                                wake_animation(hwnd, app);
                            } else if code == 24 {
                                // Ctrl+X: Cut selected
                                if let Some(clip) = app.island_state.todo.input.selected_text() {
                                    system::shelf::copy_text_to_clipboard(&clip);
                                    app.island_state.todo.input.delete_selection();
                                    let visible_w = LayoutManager::todo_input_visible_w();
                                    app.island_state.todo.input.update_scroll(
                                        &app.text_renderer,
                                        10.0,
                                        false,
                                        visible_w,
                                        12.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            } else if code == 22 {
                                // Ctrl+V: Paste from clipboard
                                if let Some(clip) = read_clipboard_unicode_text(hwnd) {
                                    app.island_state.todo.input.insert_text(&clip);
                                    let visible_w = LayoutManager::todo_input_visible_w();
                                    app.island_state.todo.input.update_scroll(
                                        &app.text_renderer,
                                        10.0,
                                        false,
                                        visible_w,
                                        12.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            } else if code == 8 {
                                // Backspace
                                app.island_state.todo.input.backspace();
                                let visible_w = LayoutManager::todo_input_visible_w();
                                app.island_state.todo.input.update_scroll(
                                    &app.text_renderer,
                                    10.0,
                                    false,
                                    visible_w,
                                    12.0,
                                );
                                wake_animation(hwnd, app);
                            } else if let Some(ch) = char::from_u32(code as u32) {
                                if !ch.is_control() {
                                    app.island_state.todo.input.insert_char(ch);
                                    let visible_w = LayoutManager::todo_input_visible_w();
                                    app.island_state.todo.input.update_scroll(
                                        &app.text_renderer,
                                        10.0,
                                        false,
                                        visible_w,
                                        12.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            }
                        } else if app.island_state.calendar.is_input_active {
                            let cur_w = app.springs.width.current;
                            let visible_w = LayoutManager::calendar_input_visible_w(cur_w);
                            if code == 13 {
                                // Enter: commit calendar event
                                app.island_state.calendar.commit_input();
                                wake_animation(hwnd, app);
                            } else if code == 27 {
                                // Esc: cancel calendar input
                                app.island_state.calendar.cancel_input();
                                wake_animation(hwnd, app);
                            } else if code == 1 {
                                // Ctrl+A: Select All
                                app.island_state.calendar.input.select_all();
                                wake_animation(hwnd, app);
                            } else if code == 3 {
                                // Ctrl+C: Copy selected
                                if let Some(clip) = app.island_state.calendar.input.selected_text()
                                {
                                    system::shelf::copy_text_to_clipboard(&clip);
                                }
                                wake_animation(hwnd, app);
                            } else if code == 24 {
                                // Ctrl+X: Cut selected
                                if let Some(clip) = app.island_state.calendar.input.selected_text()
                                {
                                    system::shelf::copy_text_to_clipboard(&clip);
                                    app.island_state.calendar.input.delete_selection();
                                    app.island_state.calendar.input.update_scroll(
                                        &app.text_renderer,
                                        10.0,
                                        false,
                                        visible_w,
                                        12.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            } else if code == 22 {
                                // Ctrl+V: Paste from clipboard
                                if let Some(clip) = read_clipboard_unicode_text(hwnd) {
                                    app.island_state.calendar.input.insert_text(&clip);
                                    app.island_state.calendar.input.update_scroll(
                                        &app.text_renderer,
                                        10.0,
                                        false,
                                        visible_w,
                                        12.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            } else if code == 8 {
                                // Backspace
                                app.island_state.calendar.input.backspace();
                                app.island_state.calendar.input.update_scroll(
                                    &app.text_renderer,
                                    10.0,
                                    false,
                                    visible_w,
                                    12.0,
                                );
                                wake_animation(hwnd, app);
                            } else if let Some(ch) = char::from_u32(code as u32) {
                                if !ch.is_control() {
                                    app.island_state.calendar.input.insert_char(ch);
                                    app.island_state.calendar.input.update_scroll(
                                        &app.text_renderer,
                                        10.0,
                                        false,
                                        visible_w,
                                        12.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            }
                        } else if app.island_state.weather_city_input_active {
                            let visible_w = LayoutManager::weather_input_visible_w();
                            if code == 13 {
                                if !app.island_state.weather_city_searching {
                                    commit_weather_city_input(hwnd, app);
                                    wake_animation(hwnd, app);
                                }
                            } else if code == 27 {
                                if let Some(wm) = &app.weather_manager {
                                    wm.cancel_pending_pin();
                                }
                                app.island_state.cancel_weather_city_input();
                                wake_animation(hwnd, app);
                            } else if code == 1 {
                                app.island_state.weather_city_input.select_all();
                                wake_animation(hwnd, app);
                            } else if code == 3 {
                                if let Some(clip) =
                                    app.island_state.weather_city_input.selected_text()
                                {
                                    system::shelf::copy_text_to_clipboard(&clip);
                                }
                                wake_animation(hwnd, app);
                            } else if code == 24 {
                                if let Some(clip) =
                                    app.island_state.weather_city_input.selected_text()
                                {
                                    system::shelf::copy_text_to_clipboard(&clip);
                                    app.island_state.weather_city_input.delete_selection();
                                    app.island_state.weather_city_error = None;
                                    app.island_state.weather_city_input.update_scroll(
                                        &app.text_renderer,
                                        10.0,
                                        false,
                                        visible_w,
                                        12.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            } else if code == 22 {
                                if let Some(clip) = read_clipboard_unicode_text(hwnd) {
                                    app.island_state.weather_city_input.insert_text(&clip);
                                    app.island_state.weather_city_error = None;
                                    app.island_state.weather_city_input.update_scroll(
                                        &app.text_renderer,
                                        10.0,
                                        false,
                                        visible_w,
                                        12.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            } else if code == 8 {
                                app.island_state.weather_city_input.backspace();
                                app.island_state.weather_city_error = None;
                                app.island_state.weather_city_input.update_scroll(
                                    &app.text_renderer,
                                    10.0,
                                    false,
                                    visible_w,
                                    12.0,
                                );
                                wake_animation(hwnd, app);
                            } else if let Some(ch) = char::from_u32(code as u32) {
                                if !ch.is_control() && !app.island_state.weather_city_searching {
                                    app.island_state.weather_city_input.insert_char(ch);
                                    app.island_state.weather_city_error = None;
                                    app.island_state.weather_city_input.update_scroll(
                                        &app.text_renderer,
                                        10.0,
                                        false,
                                        visible_w,
                                        12.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            }
                        } else if app.island_state.assistant.is_input_active {
                            let cur_w = app.springs.width.current;
                            let visible_w = LayoutManager::assistant_input_visible_w(cur_w);
                            if code == 13 {
                                // Enter: commit prompt
                                if let Some(prompt) = app.island_state.assistant.commit_prompt() {
                                    if !handle_assistant_local_command(&prompt, hwnd, app) {
                                        let history: Vec<system::assistant::ChatMessage> =
                                            if app.island_state.assistant.messages.len() > 1 {
                                                let all = &app.island_state.assistant.messages;
                                                let count = all.len() - 1;
                                                let start = count.saturating_sub(6);
                                                all[start..count].to_vec()
                                            } else {
                                                Vec::new()
                                            };
                                        app.assistant_manager.submit_prompt(prompt, history, hwnd);
                                    }
                                }
                                wake_animation(hwnd, app);
                            } else if code == 27 {
                                // Esc: cancel / unfocus input & unpin
                                app.island_state.assistant.is_input_active = false;
                                if app.island_state.is_pinned_open {
                                    app.island_state.is_pinned_open = false;
                                    app.island_state.restore_previous_mode();
                                }
                                wake_animation(hwnd, app);
                            } else if code == 1 {
                                // Ctrl+A: Select All
                                app.island_state.assistant.input.select_all();
                                wake_animation(hwnd, app);
                            } else if code == 3 {
                                // Ctrl+C: Copy selected
                                if let Some(clip) = app.island_state.assistant.input.selected_text()
                                {
                                    system::shelf::copy_text_to_clipboard(&clip);
                                }
                                wake_animation(hwnd, app);
                            } else if code == 24 {
                                // Ctrl+X: Cut selected
                                if let Some(clip) = app.island_state.assistant.input.selected_text()
                                {
                                    system::shelf::copy_text_to_clipboard(&clip);
                                    app.island_state.assistant.input.delete_selection();
                                    app.island_state.assistant.input.update_scroll(
                                        &app.text_renderer,
                                        LayoutManager::ASSISTANT_INPUT_FONT_SIZE,
                                        false,
                                        visible_w,
                                        16.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            } else if code == 22 {
                                // Ctrl+V: Paste from clipboard
                                if let Some(clip) = read_clipboard_unicode_text(hwnd) {
                                    app.island_state.assistant.input.insert_text(&clip);
                                    app.island_state.assistant.input.update_scroll(
                                        &app.text_renderer,
                                        LayoutManager::ASSISTANT_INPUT_FONT_SIZE,
                                        false,
                                        visible_w,
                                        16.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            } else if code == 8 {
                                // Backspace
                                app.island_state.assistant.input.backspace();
                                app.island_state.assistant.input.update_scroll(
                                    &app.text_renderer,
                                    LayoutManager::ASSISTANT_INPUT_FONT_SIZE,
                                    false,
                                    visible_w,
                                    16.0,
                                );
                                wake_animation(hwnd, app);
                            } else if let Some(ch) = char::from_u32(code as u32) {
                                if !ch.is_control() {
                                    app.island_state.assistant.input.insert_char(ch);
                                    app.island_state.assistant.input.update_scroll(
                                        &app.text_renderer,
                                        LayoutManager::ASSISTANT_INPUT_FONT_SIZE,
                                        false,
                                        visible_w,
                                        16.0,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_KEYDOWN => {
            let vk = (wparam.0 & 0xFFFF) as u32;
            let is_shift = unsafe {
                (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) as i16) < 0
            };
            let is_ctrl = unsafe {
                (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) as i16) < 0
            };

            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let cur_w = app.springs.width.current;
                        let is_weather_input = app.island_state.weather_city_input_active;
                        let mut weather_deleted = false;
                        let (active_input, font_size, visible_w, scroll_margin) =
                            if app.island_state.todo.is_input_active {
                                (
                                    Some(&mut app.island_state.todo.input),
                                    10.0f32,
                                    LayoutManager::todo_input_visible_w(),
                                    12.0f32,
                                )
                            } else if app.island_state.calendar.is_input_active {
                                (
                                    Some(&mut app.island_state.calendar.input),
                                    10.0f32,
                                    LayoutManager::calendar_input_visible_w(cur_w),
                                    12.0f32,
                                )
                            } else if is_weather_input {
                                (
                                    Some(&mut app.island_state.weather_city_input),
                                    10.0f32,
                                    LayoutManager::weather_input_visible_w(),
                                    12.0f32,
                                )
                            } else if app.island_state.assistant.is_input_active {
                                (
                                    Some(&mut app.island_state.assistant.input),
                                    LayoutManager::ASSISTANT_INPUT_FONT_SIZE,
                                    LayoutManager::assistant_input_visible_w(cur_w),
                                    16.0f32,
                                )
                            } else {
                                (None, 10.0f32, 100.0f32, 12.0f32)
                            };

                        if let Some(input) = active_input {
                            match vk {
                                0x25 => {
                                    // VK_LEFT
                                    if is_ctrl {
                                        input.move_word_left(is_shift);
                                    } else {
                                        input.move_left(is_shift);
                                    }
                                    input.update_scroll(
                                        &app.text_renderer,
                                        font_size,
                                        false,
                                        visible_w,
                                        scroll_margin,
                                    );
                                    wake_animation(hwnd, app);
                                }
                                0x27 => {
                                    // VK_RIGHT
                                    if is_ctrl {
                                        input.move_word_right(is_shift);
                                    } else {
                                        input.move_right(is_shift);
                                    }
                                    input.update_scroll(
                                        &app.text_renderer,
                                        font_size,
                                        false,
                                        visible_w,
                                        scroll_margin,
                                    );
                                    wake_animation(hwnd, app);
                                }
                                0x24 => {
                                    // VK_HOME
                                    input.move_home(is_shift);
                                    input.update_scroll(
                                        &app.text_renderer,
                                        font_size,
                                        false,
                                        visible_w,
                                        scroll_margin,
                                    );
                                    wake_animation(hwnd, app);
                                }
                                0x23 => {
                                    // VK_END
                                    input.move_end(is_shift);
                                    input.update_scroll(
                                        &app.text_renderer,
                                        font_size,
                                        false,
                                        visible_w,
                                        scroll_margin,
                                    );
                                    wake_animation(hwnd, app);
                                }
                                0x2E => {
                                    // VK_DELETE
                                    input.delete();
                                    input.update_scroll(
                                        &app.text_renderer,
                                        font_size,
                                        false,
                                        visible_w,
                                        scroll_margin,
                                    );
                                    weather_deleted = is_weather_input;
                                    wake_animation(hwnd, app);
                                }
                                0x1B if app.island_state.is_pinned_open
                                    || app.island_state.assistant.is_input_active =>
                                {
                                    // VK_ESCAPE
                                    app.island_state.is_pinned_open = false;
                                    app.island_state.assistant.is_input_active = false;
                                    app.island_state.restore_previous_mode();
                                    wake_animation(hwnd, app);
                                }
                                _ => {}
                            }
                            if weather_deleted {
                                app.island_state.weather_city_error = None;
                            }
                        } else if vk == 0x1B && app.island_state.is_pinned_open {
                            app.island_state.is_pinned_open = false;
                            app.island_state.assistant.is_input_active = false;
                            app.island_state.restore_previous_mode();
                            wake_animation(hwnd, app);
                        } else if vk == 0x1B
                            && matches!(
                                app.island_state.mode,
                                IslandMode::Update(
                                    UpdateCardState::Available { .. }
                                        | UpdateCardState::Failed { .. }
                                )
                            )
                        {
                            app.island_state.dismiss_update_card();
                            wake_animation(hwnd, app);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let fw_keys = (wparam.0 & 0xFFFF) as u16;
            let is_shift = (fw_keys & 0x0004) != 0
                || unsafe {
                    (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) as i16) < 0
                };
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if matches!(app.island_state.mode, IslandMode::Update(_)) {
                            return;
                        }
                        if matches!(
                            app.island_state.mode,
                            IslandMode::Expanded(ExpandedPage::Weather)
                        ) && app.island_state.weather_city_input_active
                        {
                            return;
                        }
                        let s = app.dpi_scale;
                        let cur_x = app.springs.x.current;
                        let cur_y = app.springs.y.current;
                        let cur_w = app.springs.width.current;
                        let mouse_x = pt.x as f32 / s;
                        let mouse_y = pt.y as f32 / s;

                        macro_rules! do_page_nav {
                            ($delta:expr) => {
                                app.island_state.vwheel_accum += $delta as i32;
                                if app.island_state.vwheel_accum.abs() >= 120 {
                                    let forward = app.island_state.vwheel_accum < 0;
                                    app.island_state.vwheel_accum = 0;
                                    if app.island_state.mode == IslandMode::Resting
                                        || app.island_state.mode == IslandMode::Closed
                                    {
                                        app.island_state.on_mouse_enter();
                                    }
                                    app.island_state.navigate_page_clamped(forward);
                                    if app.island_state.active_page == ExpandedPage::Weather
                                        && app.island_state.weather.is_stale()
                                    {
                                        if let Some(wm) = &app.weather_manager {
                                            wm.trigger_refresh();
                                        }
                                    }
                                    maybe_refresh_media_volume(app);
                                    wake_animation(hwnd, app);
                                }
                            };
                        }

                        // Universal Shift + MouseWheel: Always navigate pages horizontally across entire island!
                        if is_shift {
                            do_page_nav!(delta);
                        } else if let IslandMode::Expanded(ExpandedPage::ToDo) =
                            app.island_state.mode
                        {
                            // Smart Cursor Zone: Left side is task list, right side is menu navigation!
                            let is_over_task_list = mouse_x >= cur_x + 28.0
                                && mouse_x <= cur_x + 270.0
                                && mouse_y >= cur_y + 48.0
                                && mouse_y <= cur_y + 152.0;

                            if is_over_task_list {
                                app.island_state.vwheel_accum += delta as i32;
                                if app.island_state.vwheel_accum.abs() >= 60 {
                                    if app.island_state.vwheel_accum > 0 {
                                        app.island_state.todo.scroll_up();
                                    } else {
                                        app.island_state.todo.scroll_down();
                                    }
                                    app.island_state.vwheel_accum = 0;
                                    wake_animation(hwnd, app);
                                }
                            } else {
                                do_page_nav!(delta);
                            }
                        } else if let IslandMode::Expanded(ExpandedPage::Calendar) =
                            app.island_state.mode
                        {
                            // Smart Cursor Zone: Only scroll month when hovered over month grid; otherwise switch pages!
                            let is_over_month_grid = mouse_x >= cur_x + 28.0
                                && mouse_x <= cur_x + 226.0
                                && mouse_y >= cur_y + 48.0
                                && mouse_y <= cur_y + 152.0;

                            if is_over_month_grid {
                                app.island_state.vwheel_accum += delta as i32;
                                if app.island_state.vwheel_accum.abs() >= 80 {
                                    if app.island_state.vwheel_accum > 0 {
                                        app.island_state.calendar.prev_month();
                                    } else {
                                        app.island_state.calendar.next_month();
                                    }
                                    app.island_state.vwheel_accum = 0;
                                    wake_animation(hwnd, app);
                                }
                            } else {
                                do_page_nav!(delta);
                            }
                        } else if let IslandMode::Expanded(ExpandedPage::Assistant) =
                            app.island_state.mode
                        {
                            let input_rect =
                                LayoutManager::assistant_input_rect(cur_x, cur_y, cur_w);
                            let response_rect =
                                LayoutManager::assistant_card_rect(cur_x, cur_y, cur_w);

                            if input_rect.contains(mouse_x, mouse_y) {
                                // Over input field: scroll typed text horizontally
                                if delta > 0 {
                                    app.island_state.assistant.scroll_input_left();
                                } else {
                                    app.island_state.assistant.scroll_input_right();
                                }
                                wake_animation(hwnd, app);
                            } else if response_rect.contains(mouse_x, mouse_y) {
                                let max_text_w = LayoutManager::assistant_response_max_w(cur_w);
                                let lines = LayoutManager::wrap_text_lines(
                                    &app.island_state.assistant.last_response,
                                    max_text_w,
                                    &app.text_renderer,
                                    LayoutManager::ASSISTANT_BODY_FONT_SIZE,
                                    160,
                                );
                                let max_s = lines
                                    .len()
                                    .saturating_sub(LayoutManager::ASSISTANT_VISIBLE_LINES);
                                app.island_state.assistant.max_scroll = max_s;
                                if max_s > 0 {
                                    // Over response card with scrollable text: scroll response lines
                                    app.island_state.vwheel_accum += delta as i32;
                                    if app.island_state.vwheel_accum.abs() >= 45 {
                                        if app.island_state.vwheel_accum > 0 {
                                            app.island_state.assistant.scroll_up();
                                        } else {
                                            app.island_state.assistant.scroll_down();
                                        }
                                        app.island_state.vwheel_accum = 0;
                                        wake_animation(hwnd, app);
                                    }
                                } else {
                                    // Short or empty response: switch pages!
                                    do_page_nav!(delta);
                                }
                            } else {
                                // Outside inner cards (e.g. bottom dock, header, margins): switch pages!
                                do_page_nav!(delta);
                            }
                        } else if let IslandMode::Lyrics = app.island_state.mode {
                            // In Lyrics view: if cursor is on the right side (lyrics pane), scroll lyrics!
                            let div_x = cur_x + 230.0;
                            if mouse_x >= div_x {
                                app.island_state.scroll_lyrics(delta as f32);
                                wake_animation(hwnd, app);
                            } else {
                                do_page_nav!(delta);
                            }
                        } else if let IslandMode::Expanded(ExpandedPage::Music) =
                            app.island_state.mode
                        {
                            if app.island_state.media_app_vol_available {
                                let (mute_rect, vol_rect, _, _) =
                                    LayoutManager::media_volume_rects(cur_x, cur_y, cur_w);
                                if mute_rect.contains(mouse_x, mouse_y)
                                    || vol_rect.contains(mouse_x, mouse_y)
                                {
                                    let step = if delta > 0 { 5.0 } else { -5.0 };
                                    let new_pct = (app.island_state.media_app_volume + step)
                                        .clamp(0.0, 100.0);
                                    let unmute = delta > 0;
                                    app.island_state.media_app_volume = new_pct;
                                    if unmute {
                                        app.island_state.media_app_muted = false;
                                    }
                                    if let Some(mvc) = &app.media_volume_ctrl {
                                        mvc.set_volume(new_pct / 100.0, unmute);
                                    }
                                    wake_animation(hwnd, app);
                                } else {
                                    do_page_nav!(delta);
                                }
                            } else {
                                do_page_nav!(delta);
                            }
                        } else {
                            // On other pages: accumulate until full mouse wheel click (|accum| >= 120) before switching
                            do_page_nav!(delta);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_MOUSEHWHEEL => {
            // Touchpad 2-finger horizontal swipe: clamped navigation ("mentok")
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if matches!(app.island_state.mode, IslandMode::Update(_)) {
                            return;
                        }
                        app.island_state.wheel_accum += delta as i32;
                        if app.island_state.wheel_accum >= 80 {
                            app.island_state.wheel_accum = 0;
                            if app.island_state.mode == IslandMode::Resting
                                || app.island_state.mode == IslandMode::Closed
                            {
                                app.island_state.on_mouse_enter();
                            }
                            // Natural touchpad swipe: positive delta cycles left/prev, clamped
                            app.island_state.navigate_page_clamped(false);
                            if app.island_state.active_page == ExpandedPage::Weather
                                && app.island_state.weather.is_stale()
                            {
                                if let Some(wm) = &app.weather_manager {
                                    wm.trigger_refresh();
                                }
                            }
                            maybe_refresh_media_volume(app);
                            wake_animation(hwnd, app);
                        } else if app.island_state.wheel_accum <= -80 {
                            app.island_state.wheel_accum = 0;
                            if app.island_state.mode == IslandMode::Resting
                                || app.island_state.mode == IslandMode::Closed
                            {
                                app.island_state.on_mouse_enter();
                            }
                            // Negative delta cycles right/next, clamped
                            app.island_state.navigate_page_clamped(true);
                            if app.island_state.active_page == ExpandedPage::Weather
                                && app.island_state.weather.is_stale()
                            {
                                if let Some(wm) = &app.weather_manager {
                                    wm.trigger_refresh();
                                }
                            }
                            maybe_refresh_media_volume(app);
                            wake_animation(hwnd, app);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        0x0008 | 0x0006 => {
            // WM_KILLFOCUS (0x0008) | WM_ACTIVATE (0x0006): dismiss input & unpin if click occurred outside
            let is_deactivating = msg == 0x0008 || (msg == 0x0006 && (wparam.0 & 0xFFFF) == 0);
            if is_deactivating {
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            if app.island_state.todo.is_input_active {
                                app.island_state.todo.commit_input();
                                app.island_state.todo.is_input_active = false;
                            }
                            app.island_state.assistant.is_input_active = false;
                            app.island_state.calendar.is_input_active = false;
                            if app.island_state.weather_city_input_active
                                && !app.island_state.weather_city_searching
                            {
                                app.island_state.cancel_weather_city_input();
                            }
                            let mut pt = POINT::default();
                            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                                unsafe {
                                    let _ = ScreenToClient(hwnd, &mut pt);
                                }
                                let s = app.dpi_scale;
                                let lpx = pt.x as f32 / s;
                                let lpy = pt.y as f32 / s;
                                let cur_x = app.springs.x.current;
                                let cur_y = app.springs.y.current;
                                let cur_w = app.springs.width.current;
                                let cur_h = app.springs.height.current;
                                let min_y = if cur_y > 2.0 { cur_y - 4.0 } else { 0.0 };
                                let in_island = lpx >= cur_x
                                    && lpx <= (cur_x + cur_w)
                                    && lpy >= min_y
                                    && lpy <= (cur_y + cur_h);
                                let in_sub = if let Some(sub) = &app.island_state.sub_notification {
                                    let progress = app.island_state.sub_notif_spring.current;
                                    if progress > 0.2 && !sub.is_dismissing {
                                        let sub_w = 340.0 + (400.0 - 340.0) * progress.min(1.0);
                                        let sub_h = 44.0;
                                        let sub_x = (CANVAS_W as f32 - sub_w) * 0.5;
                                        let sub_y = (cur_y + cur_h + 8.0)
                                            - (1.0 - progress.min(1.0)) * 18.0;
                                        lpx >= sub_x - 4.0
                                            && lpx <= sub_x + sub_w + 4.0
                                            && lpy >= sub_y - 4.0
                                            && lpy <= sub_y + sub_h + 4.0
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                };
                                if !in_island && !in_sub {
                                    app.island_state.is_pinned_open = false;
                                    app.island_state.is_hovered = false;
                                    app.island_state.restore_previous_mode();
                                }
                            }
                            wake_animation(hwnd, app);
                        }
                    }
                });
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        WM_APP_TODO_UPDATED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.island_state.todo.load();
                        wake_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        WM_CLIPBOARDUPDATE => {
            // Ignore if copy was internally triggered by NotDynamicIsland to avoid feedback loops
            if system::shelf::IS_INTERNAL_CLIPBOARD_COPY
                .swap(false, std::sync::atomic::Ordering::SeqCst)
            {
                return LRESULT(0);
            }
            // Honor Windows password manager / privacy clipboard exclusion markers
            if unsafe { is_clipboard_sensitive(hwnd) } {
                return LRESULT(0);
            }

            let mut new_files = Vec::new();
            let mut new_text: Option<String> = None;
            let mut new_image: Option<(Vec<u8>, bool)> = None;

            unsafe {
                if IsClipboardFormatAvailable(15).is_ok() {
                    // CF_HDROP format 15: File(s) copied from Explorer
                    if OpenClipboard(hwnd).is_ok() {
                        if let Ok(hdata) = GetClipboardData(15) {
                            let hdrop = HDROP(hdata.0 as *mut _);
                            let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
                            for i in 0..count {
                                let mut buf = vec![0u16; 1024];
                                let len = DragQueryFileW(hdrop, i, Some(&mut buf));
                                if len > 0 {
                                    let path_str = String::from_utf16_lossy(&buf[..len as usize]);
                                    new_files.push(PathBuf::from(path_str));
                                }
                            }
                        }
                        let _ = CloseClipboard();
                    }
                } else if IsClipboardFormatAvailable(13).is_ok() {
                    // CF_UNICODETEXT format 13: Text copied from WhatsApp, Discord, Browser, Notepad, etc.
                    if OpenClipboard(hwnd).is_ok() {
                        if let Ok(hdata) = GetClipboardData(13) {
                            new_text = read_wide_from_hglobal(windows::Win32::Foundation::HGLOBAL(
                                hdata.0,
                            ));
                        }
                        let _ = CloseClipboard();
                    }
                } else {
                    let cf_png = system::shelf::get_cf_png();
                    let capture_fmt = if cf_png != 0 && IsClipboardFormatAvailable(cf_png).is_ok() {
                        Some((cf_png, true))
                    } else if IsClipboardFormatAvailable(8).is_ok() {
                        // CF_DIB format 8: automatically synthesized by Windows for Snipping Tool / PrintScreen / Copy Image
                        Some((8, false))
                    } else {
                        None
                    };

                    if let Some((fmt, is_png)) = capture_fmt {
                        if OpenClipboard(hwnd).is_ok() {
                            if let Ok(hdata) = GetClipboardData(fmt) {
                                let hglobal = windows::Win32::Foundation::HGLOBAL(hdata.0);
                                let size = windows::Win32::System::Memory::GlobalSize(hglobal);
                                let max_bytes = if is_png {
                                    25 * 1024 * 1024
                                } else {
                                    48 * 1024 * 1024
                                };
                                if size >= 32 && size <= max_bytes {
                                    let ptr = windows::Win32::System::Memory::GlobalLock(hglobal)
                                        as *const u8;
                                    if !ptr.is_null() {
                                        let slice = std::slice::from_raw_parts(ptr, size);
                                        new_image = Some((slice.to_vec(), is_png));
                                        let _ =
                                            windows::Win32::System::Memory::GlobalUnlock(hglobal);
                                    }
                                }
                            }
                            let _ = CloseClipboard();
                        }
                    }
                }
            }

            if !new_files.is_empty() {
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            let mut added = false;
                            let first_name = new_files
                                .first()
                                .and_then(|p| p.file_name())
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| "File".to_string());
                            let count = new_files.len();
                            for path in new_files {
                                if let Some(file) = system::shelf::ShelfItem::from_path(path) {
                                    app.island_state.shelf.add(file);
                                    added = true;
                                }
                            }
                            if added {
                                app.island_state.show_clipboard_pulse(
                                    first_name,
                                    count,
                                    ClipboardKind::File,
                                );
                                wake_animation(hwnd, app);
                            }
                        }
                    }
                });
            } else if let Some(text) = new_text {
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            let clean_preview = text.replace(['\n', '\r'], " ").trim().to_string();
                            let item = system::shelf::ShelfItem::from_text(text);
                            app.island_state.shelf.add(item);
                            app.island_state.show_clipboard_pulse(
                                clean_preview,
                                1,
                                ClipboardKind::Text,
                            );
                            wake_animation(hwnd, app);
                        }
                    }
                });
            } else if let Some((bytes, is_png)) = new_image {
                system::shelf::handle_clipboard_image_async(hwnd, bytes, is_png);
            }
            LRESULT(0)
        }

        WM_APP_VOLUME_CHANGED => {
            let fallback_level = (wparam.0 as u32).min(100);
            let fallback_muted = lparam.0 == 1;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let (level, muted) = app
                            .volume_listener
                            .as_mut()
                            .and_then(|vl| vl.sync_default_endpoint(false))
                            .unwrap_or((fallback_level, fallback_muted));
                        app.island_state.set_volume(level, muted);
                        if let Some(t) = app.tray.as_mut() {
                            t.dirty = true;
                        }
                        wake_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_AUDIO_DEVICE_CHANGED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some((level, muted)) = app
                            .volume_listener
                            .as_mut()
                            .and_then(|vl| vl.sync_default_endpoint(true))
                        {
                            if app.island_state.sync_volume_silent(level, muted) {
                                if let Some(t) = app.tray.as_mut() {
                                    t.dirty = true;
                                }
                                if app.tray.is_some() {
                                    wake_dock_animation(hwnd, app);
                                }
                            }
                        }
                        if let Some(mvc) = &app.media_volume_ctrl {
                            mvc.refresh();
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_MEDIA_CHANGED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some(mc) = &app.media_ctrl {
                            let info = mc.get_info();
                            let has_media = info.has_media;
                            let source_app_id = info.source_app_id.clone();
                            let source_pid = info.source_pid;
                            let is_playing = info.is_playing;
                            app.island_state.update_media(info);
                            if !has_media {
                                app.island_state.media_app_vol_available = false;
                                app.island_state.is_dragging_media_volume = false;
                                app.island_state.drag_media_volume = None;
                            }
                            if let Some(mvc) = &app.media_volume_ctrl {
                                mvc.set_target(has_media, source_app_id, source_pid, is_playing);
                            }
                            wake_animation(hwnd, app);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_MEDIA_VOLUME_CHANGED => {
            let (available, vol_pct, muted) = unpack_media_volume_message(wparam, lparam);
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let prev_avail = app.island_state.media_app_vol_available;
                        let prev_vol = app.island_state.media_app_volume;
                        let prev_muted = app.island_state.media_app_muted;

                        app.island_state.media_app_vol_available = available;
                        if !available {
                            app.island_state.is_dragging_media_volume = false;
                            app.island_state.drag_media_volume = None;
                        } else if !app.island_state.is_dragging_media_volume {
                            app.island_state.media_app_volume = vol_pct;
                            app.island_state.media_app_muted = muted;
                        }

                        let changed = prev_avail != app.island_state.media_app_vol_available
                            || (prev_vol - app.island_state.media_app_volume).abs() > 0.05
                            || prev_muted != app.island_state.media_app_muted;

                        if changed
                            && matches!(
                                app.island_state.mode,
                                IslandMode::Expanded(ExpandedPage::Music)
                            )
                        {
                            wake_animation(hwnd, app);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_POWERBROADCAST => {
            // PBT_POWERSETTINGCHANGE = 0x8013
            if wparam.0 == 0x8013 && lparam.0 != 0 {
                let pbs = unsafe { &*(lparam.0 as *const PowerBroadcastSetting) };
                if pbs.power_setting
                    == system::brightness::GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS
                {
                    let level = if pbs.data_length >= 4 {
                        unsafe { *(pbs.data.as_ptr() as *const u32) }
                    } else if pbs.data_length >= 1 {
                        pbs.data[0] as u32
                    } else {
                        50
                    };
                    APP.with(|__cell| {
                        if let Ok(mut lock) = __cell.try_borrow_mut() {
                            if let Some(app) = lock.as_mut() {
                                if !app.island_state.has_initialized_brightness {
                                    // Silent initial registration broadcast from Windows power manager
                                    app.island_state.brightness_level = level;
                                    app.island_state.has_initialized_brightness = true;
                                } else if level != app.island_state.brightness_level {
                                    app.island_state.set_brightness(level);
                                    wake_animation(hwnd, app);
                                }
                            }
                        }
                    });
                } else if pbs.power_setting == system::power::GUID_ACDC_POWER_SOURCE
                    || pbs.power_setting == system::power::GUID_POWER_SAVING_STATUS
                    || pbs.power_setting == system::power::GUID_BATTERY_PERCENTAGE_REMAINING
                {
                    let status = PowerListener::query_power_status();
                    APP.with(|__cell| {
                        if let Ok(mut lock) = __cell.try_borrow_mut() {
                            if let Some(app) = lock.as_mut() {
                                apply_power_status_update(hwnd, app, status);
                            }
                        }
                    });
                }
            } else {
                let status = PowerListener::query_power_status();
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            apply_power_status_update(hwnd, app, status);

                            // System resume from Sleep / Hibernate:
                            // PBT_APMRESUMEAUTOMATIC (0x0012) or PBT_APMRESUMESUSPEND (0x0007)
                            if wparam.0 == 0x0012 || wparam.0 == 0x0007 {
                                if let Some(wm) = &app.weather_manager {
                                    wm.trigger_refresh();
                                }
                                app.island_state.calendar.trigger_sync(hwnd);
                                schedule_backdrop_heals(app, Instant::now(), &[1500]);
                                wake_animation(hwnd, app);
                                if let Some((level, muted)) = app
                                    .volume_listener
                                    .as_mut()
                                    .and_then(|vl| vl.sync_default_endpoint(true))
                                {
                                    if app.island_state.sync_volume_silent(level, muted) {
                                        if let Some(t) = app.tray.as_mut() {
                                            t.dirty = true;
                                        }
                                        if app.tray.is_some() {
                                            wake_dock_animation(hwnd, app);
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }

        WM_APP_POWER_CHANGED => {
            let status = PowerListener::query_power_status();
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        apply_power_status_update(hwnd, app, status);
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_BRIGHTNESS_CHANGED => {
            let level = wparam.0 as u32;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.island_state.set_brightness(level);
                        wake_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_NOTIFICATION_ARRIVED => {
            let payloads = system::notifications::take_pending_notifications();
            if !payloads.is_empty() {
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            for payload in payloads {
                                app.island_state.show_banner(
                                    payload.app_name,
                                    payload.title,
                                    payload.message,
                                );
                            }
                            if !app.tray_unread_notifications {
                                app.tray_unread_notifications = true;
                                if let Some(t) = app.tray.as_mut() {
                                    t.dirty = true;
                                }
                            }
                            wake_animation(hwnd, app);
                        }
                    }
                });
            }
            LRESULT(0)
        }

        WM_APP_CAPSLOCK_CHANGED => {
            let enabled = wparam.0 == 1;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.island_state.set_caps_lock(enabled);
                        wake_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        system::audio::WM_APP_HEADPHONES_CHANGED => {
            let events = system::audio::take_pending_headphone_events();
            if !events.is_empty() {
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            for (name, battery, connected) in events {
                                app.island_state.set_headphones(name, battery, connected);
                            }
                            wake_animation(hwnd, app);
                        }
                    }
                });
            }
            LRESULT(0)
        }

        WM_APP_PRIVACY_CHANGED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let status = app
                            ._privacy_listener
                            .as_ref()
                            .map(|p| p.get_status())
                            .unwrap_or_default();
                        let prev_cam = app.island_state.privacy.camera_active;
                        let prev_mic = app.island_state.privacy.mic_active;

                        app.island_state.privacy = status.clone();

                        // Resolve app name (including browser web calls scoped strictly to the capturing browser)
                        let resolved_mic_app = if system::privacy::is_browser_app(&status.mic_app) {
                            system::privacy::detect_call_app_from_browser(&status.mic_exe)
                                .unwrap_or_else(|| status.mic_app.clone())
                        } else {
                            status.mic_app.clone()
                        };

                        let resolved_cam_app =
                            if system::privacy::is_browser_app(&status.camera_app) {
                                system::privacy::detect_call_app_from_browser(&status.camera_exe)
                                    .unwrap_or_else(|| status.camera_app.clone())
                            } else {
                                status.camera_app.clone()
                            };

                        // Automatic detection of active voice / video call in communication apps (Instagram, WhatsApp, Discord, Meet, etc.)
                        let is_call = (status.mic_active
                            && system::privacy::is_call_app(&resolved_mic_app))
                            || (status.camera_active
                                && system::privacy::is_call_app(&resolved_cam_app));

                        if is_call {
                            let is_video = status.camera_active;
                            let call_name = if status.mic_active
                                && system::privacy::is_call_app(&resolved_mic_app)
                            {
                                resolved_mic_app.clone()
                            } else if status.camera_active
                                && system::privacy::is_call_app(&resolved_cam_app)
                            {
                                resolved_cam_app.clone()
                            } else {
                                "Call".to_string()
                            };
                            app.island_state.set_call_active(true, is_video, call_name);
                        } else if app.island_state.active_call.is_active {
                            app.island_state
                                .set_call_active(false, false, String::new());
                        }

                        if status.camera_active && !prev_cam {
                            app.island_state.show_notification(
                                ui::NotificationKind::PrivacyAlert {
                                    is_camera: true,
                                    app_name: resolved_cam_app,
                                },
                                3500,
                            );
                        } else if status.mic_active && !prev_mic {
                            app.island_state.show_notification(
                                ui::NotificationKind::PrivacyAlert {
                                    is_camera: false,
                                    app_name: resolved_mic_app,
                                },
                                3500,
                            );
                        }
                        wake_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_NETWORK_CHANGED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some(nl) = &app._network_listener {
                            app.island_state.network_speed = nl.get_speed();
                            wake_animation(hwnd, app);
                        }
                        if let Some(wm) = &app.weather_manager {
                            if app.island_state.weather.is_offline {
                                wm.trigger_refresh();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_NETWORK_TOPOLOGY_CHANGED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some(wm) = &app.weather_manager {
                            wm.trigger_refresh();
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_TIME_TICK => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let cur_minute = unsafe {
                            windows::Win32::System::SystemInformation::GetLocalTime().wMinute
                        };
                        if cur_minute % 20 == 0 {
                            app.island_state.calendar.trigger_sync(hwnd);
                        }
                        app.island_state.calendar.update_today();
                        if let Some(t) = app.tray.as_mut() {
                            t.dirty = true;
                        }
                        wake_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_TRAY_NETWORK_CHANGED => {
            let kind = NetworkConnectionKind::from_u8(wparam.0 as u8);
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if app.tray_network != kind {
                            app.tray_network = kind;
                            if let Some(t) = app.tray.as_mut() {
                                t.dirty = true;
                                wake_dock_animation(hwnd, app);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_CALENDAR_UPDATED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.island_state.calendar.on_sync_completed();
                        wake_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_WEATHER_UPDATED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some(mgr) = app.weather_manager.as_ref() {
                            app.island_state.weather_is_manual = mgr.is_manual_location();
                            if let Some(w) = mgr.get_weather() {
                                app.island_state.weather = w;
                                wake_animation(hwnd, app);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_WEATHER_PIN_RESULT => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some(mgr) = app.weather_manager.as_ref() {
                            match mgr.take_pin_outcome() {
                                Some(WeatherPinOutcome::Success { city }) => {
                                    app.island_state.weather_is_manual = true;
                                    app.island_state.weather.city = city.clone();
                                    app.island_state.cancel_weather_city_input();
                                    app.island_state.show_banner(
                                        "Weather".to_string(),
                                        "Location Pinned".to_string(),
                                        format!("Pinned weather to {}. Fetching forecast...", city),
                                    );
                                    wake_animation(hwnd, app);
                                }
                                Some(WeatherPinOutcome::NotFound { query }) => {
                                    app.island_state.weather_city_searching = false;
                                    if app.island_state.weather_city_input_active {
                                        app.island_state.weather_city_error =
                                            Some("City not found. Try 'City, Country'".to_string());
                                    } else {
                                        app.island_state.show_banner(
                                            "Weather".to_string(),
                                            "City Not Found".to_string(),
                                            format!(
                                                "Could not find '{}'. Keeping current location.",
                                                query
                                            ),
                                        );
                                    }
                                    wake_animation(hwnd, app);
                                }
                                Some(WeatherPinOutcome::NetworkError) => {
                                    app.island_state.weather_city_searching = false;
                                    if app.island_state.weather_city_input_active {
                                        app.island_state.weather_city_error =
                                            Some("Network error. Check connection".to_string());
                                    } else {
                                        app.island_state.show_banner(
                                            "Weather".to_string(),
                                            "Weather Location Error".to_string(),
                                            "Network error while verifying city.".to_string(),
                                        );
                                    }
                                    wake_animation(hwnd, app);
                                }
                                None => {}
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_UPDATE_STATUS => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        match app.update_manager.take_pending_event() {
                            Some(UpdateUiEvent::Banner(ev)) => {
                                app.island_state.show_notification(
                                    ui::NotificationKind::Banner {
                                        app_name: "Update".to_string(),
                                        title: ev.title,
                                        message: ev.message,
                                    },
                                    ev.duration_ms,
                                );
                                wake_animation(hwnd, app);
                            }
                            Some(UpdateUiEvent::Card(card)) => {
                                app.island_state.show_update_card(card);
                                wake_animation(hwnd, app);
                            }
                            None => {}
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_UPDATE_APPLY_QUIT => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }

        WM_APP_ASSISTANT_REPLY => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some((resp, err)) = app.assistant_manager.take_reply() {
                            let clean_resp = process_assistant_actions(&resp, app);
                            app.island_state.assistant.on_reply(clean_resp, err);
                            wake_animation(hwnd, app);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        system::music::WM_APP_MUSIC_STATUS => {
            let payloads = system::music::take_pending_music_statuses();
            if !payloads.is_empty() {
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            for payload in payloads {
                                if payload.is_error {
                                    app.island_state
                                        .assistant
                                        .set_action_error(payload.message, 6);
                                } else {
                                    app.island_state
                                        .assistant
                                        .set_action_done(payload.message, 5);
                                }
                            }
                            wake_animation(hwnd, app);
                        }
                    }
                });
            }
            LRESULT(0)
        }

        WM_APP_SHELF_ITEM_READY => {
            let pending_items = system::shelf::take_pending_shelf_items();
            let mut obsolete_temps = Vec::new();
            if !pending_items.is_empty() {
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            for pending in pending_items {
                                if pending.upgrade_recent_temp {
                                    if let Some(old_path) = app
                                        .island_state
                                        .shelf
                                        .upgrade_recent_temp_capture(pending.item)
                                    {
                                        obsolete_temps.push(old_path);
                                        wake_animation(hwnd, app);
                                    }
                                } else {
                                    let preview = if let Some((w, h)) = pending.dimensions {
                                        format!("{} · {}x{}", pending.item.name, w, h)
                                    } else {
                                        pending.item.name.clone()
                                    };
                                    app.island_state.shelf.add(pending.item.with_enter_anim());
                                    app.island_state.show_clipboard_pulse(
                                        preview,
                                        1,
                                        ClipboardKind::Screenshot,
                                    );
                                    wake_animation(hwnd, app);
                                }
                            }
                        }
                    }
                });
            }
            if !obsolete_temps.is_empty() {
                std::thread::spawn(move || {
                    for old_path in obsolete_temps {
                        let _ = std::fs::remove_file(old_path);
                    }
                });
            }
            LRESULT(0)
        }

        WM_APP_DOCK_SHELL_SYNC => {
            if wparam.0 == 1 {
                sync_dock_runtime(hwnd);
            } else {
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            if app.dock.is_some() || app.tray.is_some() {
                                app.dock_needs_item_sync = true;
                                wake_dock_animation(hwnd, app);
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }

        system::dock::WM_APP_TRAY_HIDDEN_STATE => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some(t) = app.tray.as_mut() {
                            t.dirty = true;
                        }
                        wake_dock_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        ui::glass_menu::WM_APP_GLASS_MENU_DISMISS => {
            ui::glass_menu::close_active_menu();
            IS_MENU_ACTIVE.store(false, Ordering::Relaxed);
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.reset_physics_dt_next = true;
                        wake_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        ui::glass_menu::WM_APP_GLASS_MENU_COMMAND => {
            let cmd_id = wparam.0 as u32;
            let origin = ui::glass_menu::take_origin_and_close();
            IS_MENU_ACTIVE.store(false, Ordering::Relaxed);
            match origin {
                Some(ui::glass_menu::GlassMenuOrigin::Island) => {
                    execute_island_menu_command(hwnd, cmd_id);
                }
                Some(ui::glass_menu::GlassMenuOrigin::Dock { clicked_item }) => {
                    execute_dock_menu_command(hwnd, cmd_id, clicked_item);
                }
                Some(ui::glass_menu::GlassMenuOrigin::Tray) => {
                    execute_tray_menu_command(hwnd, cmd_id);
                }
                None => {}
            }
            LRESULT(0)
        }

        ui::dock_switcher::WM_APP_DOCK_SWITCHER_ACTIVATE => {
            let target_hwnd = wparam.0 as isize;
            ui::dock_switcher::close();
            let mut launch_spec: Option<(String, String, String)> = None;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.dock_switcher_pending = None;
                        app.dock_switcher_close_deadline = None;
                        if let Some(ref dock) = app.dock {
                            launch_spec = dock
                                .ui
                                .items
                                .iter()
                                .find(|it| it.hwnds.contains(&target_hwnd))
                                .map(|it| {
                                    (
                                        it.target_path.clone(),
                                        it.args.clone(),
                                        it.resolved_exe.clone(),
                                    )
                                });
                            app.dock_needs_item_sync = true;
                            wake_dock_animation(hwnd, app);
                        }
                    }
                }
            });
            let (target_path, args, resolved_exe) = launch_spec.unwrap_or_default();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                    windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                );
            }
            system::dock::spawn_activate_specific_window(
                target_hwnd,
                target_path,
                args,
                resolved_exe,
            );
            LRESULT(0)
        }

        ui::dock_switcher::WM_APP_DOCK_SWITCHER_CLOSE_WIN => {
            let target_hwnd = wparam.0 as isize;
            system::dock::spawn_close_specific_window(target_hwnd);
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.dock_needs_item_sync = true;
                        if app.dock.is_some() {
                            wake_dock_animation(hwnd, app);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        ui::dock_switcher::WM_APP_DOCK_SWITCHER_LEAVE => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if ui::dock_switcher::is_open()
                            && app.dock_switcher_close_deadline.is_none()
                        {
                            app.dock_switcher_close_deadline =
                                Some(Instant::now() + std::time::Duration::from_millis(160));
                        }
                        wake_dock_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_RELOCATE_SCALE => {
            let mut cursor_pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut cursor_pt) };
            let mon_opt = APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    lock.as_mut().and_then(|app| {
                        app.display_manager.refresh();
                        app.display_manager.get_target_monitor(Some(cursor_pt))
                    })
                } else {
                    None
                }
            });
            if let Some(mon) = mon_opt {
                relocate_and_scale_island(hwnd, &mon);
                relocate_dock_for_monitor(hwnd, &mon);
            }
            LRESULT(0)
        }

        WM_APP_LUMINANCE_READY => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some(latest) = app
                            .luminance_probe
                            .as_ref()
                            .and_then(|probe| probe.take_latest())
                        {
                            app.backdrop.apply_probe_buffer(
                                latest.island_buf,
                                latest.island_w,
                                latest.island_h,
                                latest.island_dpi_scale,
                            );
                            let cur_x = app.springs.x.current;
                            let cur_y = app.springs.y.current;
                            let cur_w = app.springs.width.current;
                            let cur_h = app.springs.height.current;
                            let cur_opacity = app.springs.opacity.current.clamp(0.0, 1.0);
                            let sub_geom =
                                app.island_state.sub_notification.as_ref().and_then(|sub| {
                                    LayoutManager::compute_sub_notification_rect(
                                        CANVAS_W as f32,
                                        cur_y + cur_h + 8.0,
                                        sub,
                                        app.island_state.sub_notif_spring.current,
                                        cur_opacity,
                                    )
                                });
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
                                if !HIGH_FPS_ACTIVE.load(Ordering::Acquire) {
                                    HIGH_FPS_HZ.store(app.monitor_hz.max(60), Ordering::Relaxed);
                                    HIGH_FPS_ACTIVE.store(true, Ordering::Release);
                                }
                            }
                            let mut wake_dock_or_tray = false;
                            if let Some(dock_lum) = latest.dock_luminance {
                                if let Some(dock) = app.dock.as_mut() {
                                    if dock.ui.apply_async_luminance(dock_lum) {
                                        dock.dirty = true;
                                        wake_dock_or_tray = true;
                                    }
                                }
                            }
                            if let Some(tray_lum) = latest.tray_luminance {
                                if let Some(tray) = app.tray.as_mut() {
                                    if tray.ui.apply_async_luminance(tray_lum) {
                                        tray.dirty = true;
                                        wake_dock_or_tray = true;
                                    }
                                }
                            }
                            if wake_dock_or_tray {
                                wake_dock_animation(hwnd, app);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_APP_DISPLAY_CURSOR_MOVED => {
            let mut cursor_pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut cursor_pt) };
            let mut target_mon: Option<system::MonitorInfo> = None;

            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if app.display_manager.target == DisplayTarget::FollowCursor {
                            target_mon = app.display_manager.get_target_monitor(Some(cursor_pt));
                        }
                    }
                }
            });
            clear_transition_pending();

            if let Some(mon) = target_mon {
                relocate_and_scale_island(hwnd, &mon);
                relocate_dock_for_monitor(hwnd, &mon);
            }
            system::dock::enforce_hidden_taskbar_if_enabled();
            LRESULT(0)
        }

        WM_APP_BACKDROP_STATE_CHANGED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.host_backdrop_black_detected = false;
                    }
                }
            });
            refresh_all_gpu_backdrops(hwnd);
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        schedule_backdrop_heals(app, Instant::now(), &[350]);
                        wake_animation(hwnd, app);
                    }
                }
            });
            LRESULT(0)
        }

        WM_DWMCOMPOSITIONCHANGED | WM_DWMCOLORIZATIONCOLORCHANGED | WM_THEMECHANGED => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.host_backdrop_black_detected = false;
                    }
                }
            });
            refresh_all_gpu_backdrops(hwnd);
            LRESULT(0)
        }

        windows::Win32::UI::WindowsAndMessaging::WM_DISPLAYCHANGE => {
            let mut cursor_pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut cursor_pt) };
            let target_mon = APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    lock.as_mut().and_then(|app| {
                        app.display_manager.refresh();
                        app.display_manager.get_target_monitor(Some(cursor_pt))
                    })
                } else {
                    None
                }
            });

            if let Some(mon) = target_mon {
                relocate_and_scale_island(hwnd, &mon);
                relocate_dock_for_monitor(hwnd, &mon);
                refresh_all_monitor_hz(hwnd);
            } else {
                refresh_all_monitor_hz(hwnd);
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            capture_backdrop_for_mode(app);
                            wake_animation(hwnd, app);
                        }
                    }
                });
            }
            system::dock::enforce_hidden_taskbar_if_enabled();
            LRESULT(0)
        }

        WM_SETTINGCHANGE => {
            system::dock::enforce_hidden_taskbar_if_enabled();
            let cur_effects = window::win32::is_system_transparency_enabled()
                && window::win32::is_advanced_effects_enabled();
            let mut effects_changed = false;
            let mut cursor_pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut cursor_pt) };
            let dock_mon = APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if app.last_backdrop_effects_allowed != cur_effects {
                            app.last_backdrop_effects_allowed = cur_effects;
                            effects_changed = true;
                        }
                        app.display_manager.refresh();
                        app.display_manager.get_target_monitor(Some(cursor_pt))
                    } else {
                        None
                    }
                } else {
                    None
                }
            });
            if effects_changed {
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            app.host_backdrop_black_detected = false;
                        }
                    }
                });
                refresh_all_gpu_backdrops(hwnd);
            }
            if let Some(mon) = dock_mon {
                relocate_and_scale_island(hwnd, &mon);
                relocate_dock_for_monitor(hwnd, &mon);
                refresh_all_monitor_hz(hwnd);
            }
            LRESULT(0)
        }

        windows::Win32::UI::WindowsAndMessaging::WM_DPICHANGED => {
            // Defer relocation/rescaling via PostMessageW so re-entrant SetWindowPos never deadlocks APP.lock()
            unsafe {
                let _ = PostMessageW(hwnd, WM_APP_RELOCATE_SCALE, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }

        WM_ERASEBKGND => LRESULT(1),

        WM_PAINT => {
            unsafe {
                let _ = ValidateRect(hwnd, None);
            }
            LRESULT(0)
        }

        WM_TIMER => {
            if wparam.0 == TIMER_ANIMATION_ID {
                let skip_redundant = HIGH_FPS_ACTIVE.load(Ordering::Acquire)
                    && !IS_MENU_ACTIVE.load(Ordering::Relaxed)
                    && !system::shelf::IS_SHELF_DRAG_OUT_ACTIVE.load(Ordering::Acquire)
                    && APP.with(|__cell| {
                        __cell
                            .try_borrow()
                            .ok()
                            .and_then(|g| {
                                g.as_ref().map(|a| {
                                    a.last_tick.elapsed() < std::time::Duration::from_millis(180)
                                })
                            })
                            .unwrap_or(false)
                    });
                if !skip_redundant {
                    tick_animation_frame(hwnd);
                }
            }
            LRESULT(0)
        }

        0x0010 => {
            // WM_CLOSE: explicitly restore taskbar before tearing down
            system::dock::restore_windows_taskbar_if_modified();
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }

        0x0016 => {
            // WM_ENDSESSION: Windows shutting down or signing out
            if wparam.0 != 0 {
                system::dock::restore_windows_taskbar_if_modified();
            }
            LRESULT(0)
        }

        WM_DESTROY => {
            if window::win32::SKIP_QUIT_ON_FALLBACK_DESTROY.load(Ordering::SeqCst) {
                return LRESULT(0);
            }
            ui::glass_menu::close_active_menu();
            ui::dock_switcher::close();
            system::dock::restore_windows_taskbar_if_modified();
            update_display_hook(HWND::default(), false);
            unsafe {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(
                    hwnd,
                    HOTKEY_AI_ASSISTANT_ID,
                );
                let _ = RemoveClipboardFormatListener(hwnd);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }

        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
