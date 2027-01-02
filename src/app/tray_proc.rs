//! Win32 window procedure for the detached System Tray Island.
use super::*;

pub unsafe extern "system" fn tray_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let island_hwnd = HWND(ISLAND_MAIN_HWND.load(Ordering::Relaxed) as *mut _);

    match msg {
        WM_NCHITTEST => {
            let sx = ((lparam.0 & 0xFFFF) as i16) as i32;
            let sy = (((lparam.0 >> 16) & 0xFFFF) as i16) as i32;
            let mut pt = POINT { x: sx, y: sy };
            let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
            let lx = pt.x;
            let ly = pt.y;
            let in_bar = lx >= TRAY_HIT_MIN_X.load(Ordering::Relaxed)
                && lx <= TRAY_HIT_MAX_X.load(Ordering::Relaxed)
                && ly >= TRAY_HIT_MIN_Y.load(Ordering::Relaxed)
                && ly <= TRAY_HIT_MAX_Y.load(Ordering::Relaxed);
            if in_bar {
                LRESULT(HTCLIENT as isize)
            } else {
                LRESULT(HTTRANSPARENT as isize)
            }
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

        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE),

        WM_MOUSEMOVE => {
            if !TRAY_TRACKING_MOUSE.swap(true, Ordering::SeqCst) {
                system::dock::enforce_hidden_taskbar_if_enabled();
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            let ts = TRAY_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let lx = (((lparam.0 & 0xFFFF) as i16) as f32) / ts;
            let ly = ((((lparam.0 >> 16) & 0xFFFF) as i16) as f32) / ts;
            let mut tray_hover_changed = false;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let smart = app.dock_config.smart_autohide;
                        let changed = app
                            .tray
                            .as_mut()
                            .map(|t| t.ui.update_pointer_move(lx, ly, smart))
                            .unwrap_or(false);
                        if changed {
                            tray_hover_changed = true;
                            if let Some(t) = app.tray.as_mut() {
                                t.dirty = true;
                            }
                            wake_dock_animation(island_hwnd, app);
                        }
                    }
                }
            });
            if tray_hover_changed {
                system::dock::request_tray_hidden_icons_probe(island_hwnd, false);
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            TRAY_TRACKING_MOUSE.store(false, Ordering::SeqCst);
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let smart = app.dock_config.smart_autohide;
                        let changed = app
                            .tray
                            .as_mut()
                            .map(|t| t.ui.clear_hover(smart))
                            .unwrap_or(false);
                        if changed {
                            if let Some(t) = app.tray.as_mut() {
                                t.dirty = true;
                            }
                            wake_dock_animation(island_hwnd, app);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_LBUTTONDOWN => {
            if ui::glass_menu::is_open() {
                ui::glass_menu::close_active_menu();
                IS_MENU_ACTIVE.store(false, Ordering::Relaxed);
            }
            let ts = TRAY_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let lx = (((lparam.0 & 0xFFFF) as i16) as f32) / ts;
            let ly = ((((lparam.0 >> 16) & 0xFFFF) as i16) as f32) / ts;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let zone = app.tray.as_ref().and_then(|t| t.ui.hit_test_zone(lx, ly));
                        let changed = app
                            .tray
                            .as_mut()
                            .map(|t| t.ui.set_pressed(zone))
                            .unwrap_or(false);
                        if changed {
                            if let Some(t) = app.tray.as_mut() {
                                t.dirty = true;
                            }
                            wake_dock_animation(island_hwnd, app);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let ts = TRAY_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let lx = (((lparam.0 & 0xFFFF) as i16) as f32) / ts;
            let ly = ((((lparam.0 >> 16) & 0xFFFF) as i16) as f32) / ts;
            let mut clicked_zone: Option<ui::TrayZone> = None;
            let mut tray_anchor: Option<(i32, i32)> = None;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        clicked_zone = app.tray.as_ref().and_then(|t| t.ui.hit_test_zone(lx, ly));
                        tray_anchor = app.tray.as_ref().map(|t| {
                            t.ui.hidden_chevron_anchor_screen(
                                t.window.win_x,
                                t.window.win_y,
                                t.dpi_scale,
                            )
                        });
                        let pressed_cleared = app
                            .tray
                            .as_mut()
                            .map(|t| t.ui.set_pressed(None))
                            .unwrap_or(false);
                        let mut unread_cleared = false;
                        if clicked_zone == Some(ui::TrayZone::NotificationCenter)
                            && app.tray_unread_notifications
                        {
                            app.tray_unread_notifications = false;
                            unread_cleared = true;
                        }
                        if pressed_cleared || unread_cleared {
                            if let Some(t) = app.tray.as_mut() {
                                t.dirty = true;
                            }
                            wake_dock_animation(island_hwnd, app);
                        }
                    }
                }
            });

            if let Some(zone) = clicked_zone {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                        windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                    );
                }
                match zone {
                    ui::TrayZone::HiddenIcons => {
                        if system::dock::tray_has_hidden_icons() {
                            system::dock::spawn_toggle_hidden_icons_overflow(
                                tray_anchor,
                                island_hwnd,
                            );
                        } else {
                            system::dock::spawn_toggle_virtual_keyboard(island_hwnd);
                        }
                    }
                    ui::TrayZone::ControlCenter => {
                        system::dock::spawn_open_quick_settings();
                    }
                    ui::TrayZone::NotificationCenter => {
                        system::dock::spawn_open_notification_center();
                    }
                }
            }
            LRESULT(0)
        }

        WM_MBUTTONUP => {
            let ts = TRAY_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let lx = (((lparam.0 & 0xFFFF) as i16) as f32) / ts;
            let ly = ((((lparam.0 >> 16) & 0xFFFF) as i16) as f32) / ts;
            let zone = APP.with(|__cell| {
                __cell.try_borrow().ok().and_then(|g| {
                    g.as_ref()
                        .and_then(|a| a.tray.as_ref().and_then(|t| t.ui.hit_test_zone(lx, ly)))
                })
            });
            if zone == Some(ui::TrayZone::ControlCenter) {
                system::dock::spawn_toggle_volume_mute();
            }
            LRESULT(0)
        }

        WM_MOUSEWHEEL => {
            let sx = ((lparam.0 & 0xFFFF) as i16) as i32;
            let sy = (((lparam.0 >> 16) & 0xFFFF) as i16) as i32;
            let mut pt = POINT { x: sx, y: sy };
            let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
            let ts = TRAY_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let zone = APP.with(|__cell| {
                __cell.try_borrow().ok().and_then(|g| {
                    g.as_ref().and_then(|a| {
                        a.tray
                            .as_ref()
                            .and_then(|t| t.ui.hit_test_zone(pt.x as f32 / ts, pt.y as f32 / ts))
                    })
                })
            });
            if zone == Some(ui::TrayZone::ControlCenter) {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                if delta != 0 {
                    system::dock::spawn_adjust_volume_step(delta > 0);
                }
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
            let mut pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut pt) };
            let mut client_pt = pt;
            let _ = unsafe { ScreenToClient(hwnd, &mut client_pt) };
            let ts = TRAY_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;

            let snapshot = APP.with(|__cell| {
                if let Ok(lock) = __cell.try_borrow() {
                    lock.as_ref().map(|app| {
                        let zone = app.tray.as_ref().and_then(|t| {
                            t.ui.hit_test_zone(client_pt.x as f32 / ts, client_pt.y as f32 / ts)
                        });
                        (
                            zone,
                            app.dock_config.tray_use_24h,
                            app.dock_config.show_system_tray,
                            app.dock_config.smart_autohide,
                            app.dock_config.magnification,
                            app.dock_config.show_in_screenshots,
                            app.ui_scale_pref,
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
                zone,
                use_24h,
                show_tray,
                smart_auto,
                magnify,
                show_shots,
                scale_pref,
                theme_progress,
                shared_gpu,
                text_renderer,
            )) = snapshot
            {
                use ui::glass_menu::GlassMenuItem;
                let action_item = |id: u32, label: &str| GlassMenuItem::Action {
                    id,
                    label: label.to_string(),
                    checked: None,
                    radio: false,
                };
                let chk_item = |id: u32, label: &str, on: bool| GlassMenuItem::Action {
                    id,
                    label: label.to_string(),
                    checked: Some(on),
                    radio: false,
                };

                let hidden_label = if system::dock::tray_has_hidden_icons() {
                    "Show Hidden Icons"
                } else {
                    "Open Touch Keyboard"
                };
                let mut items = Vec::new();
                match zone {
                    Some(ui::TrayZone::HiddenIcons) => {
                        items.push(action_item(5012, hidden_label));
                        items.push(action_item(5007, "System Tray Icon Settings"));
                        items.push(action_item(5008, "Task Manager"));
                    }
                    Some(ui::TrayZone::ControlCenter) => {
                        items.push(action_item(5010, "Open Quick Settings (Win+A)"));
                        items.push(GlassMenuItem::Separator);
                        items.push(action_item(5001, "Network & Internet Settings"));
                        items.push(action_item(5002, "Sound Settings"));
                        items.push(action_item(5004, "Bluetooth & Devices"));
                        items.push(action_item(5003, "Power & Battery Settings"));
                    }
                    Some(ui::TrayZone::NotificationCenter) => {
                        items.push(action_item(5011, "Open Notification Center (Win+N)"));
                        items.push(GlassMenuItem::Separator);
                        items.push(action_item(5005, "Date & Time Settings"));
                        items.push(action_item(5006, "Notification Settings"));
                    }
                    None => {
                        items.push(action_item(5010, "Open Quick Settings (Win+A)"));
                        items.push(action_item(5011, "Open Notification Center (Win+N)"));
                        items.push(action_item(5012, hidden_label));
                    }
                }
                items.push(GlassMenuItem::Separator);
                items.push(chk_item(5020, "24-Hour Clock", use_24h));
                items.push(action_item(5021, "Hide System Tray Island"));
                items.push(GlassMenuItem::Submenu {
                    label: "Dock Settings".to_string(),
                    items: build_dock_settings_items(
                        show_tray, smart_auto, magnify, show_shots, true,
                    ),
                });

                IS_MENU_ACTIVE.store(true, Ordering::Relaxed);
                if !ui::glass_menu::open_context_menu_with_pref(
                    island_hwnd,
                    pt,
                    items,
                    ui::glass_menu::GlassMenuOrigin::Tray,
                    theme_progress,
                    scale_pref,
                    shared_gpu,
                    text_renderer,
                ) {
                    IS_MENU_ACTIVE.store(false, Ordering::Relaxed);
                }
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

        windows::Win32::UI::WindowsAndMessaging::WM_DPICHANGED => {
            unsafe {
                let _ = PostMessageW(island_hwnd, WM_APP_RELOCATE_SCALE, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }

        WM_DESTROY => LRESULT(0), // Never PostQuitMessage when secondary Tray closes

        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub(crate) fn is_modal_drag_animation_needed() -> bool {
    HIGH_FPS_ACTIVE.load(Ordering::Acquire)
}

pub(crate) fn pump_animation_during_modal_drag(hwnd: HWND) {
    tick_animation_frame_impl(hwnd, true);
}
