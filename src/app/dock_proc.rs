//! Win32 window procedure for the modular Liquid Glass Dock.
use super::*;

type SwitcherOpenSpec = (
    String,
    String,
    i32,
    i32,
    Vec<system::dock::DockWindowEntry>,
    Option<(Vec<u32>, usize, usize)>,
    system::display::UiScalePref,
    f32,
    Option<window::GpuSharedContext>,
    Arc<TextRenderer>,
);

pub unsafe extern "system" fn dock_window_proc(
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
            let in_bar = lx >= DOCK_HIT_MIN_X.load(Ordering::Relaxed)
                && lx <= DOCK_HIT_MAX_X.load(Ordering::Relaxed)
                && ly >= DOCK_HIT_MIN_Y.load(Ordering::Relaxed)
                && ly <= DOCK_HIT_MAX_Y.load(Ordering::Relaxed);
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

        WM_LBUTTONDOWN => {
            if ui::glass_menu::is_open() {
                ui::glass_menu::close_active_menu();
                IS_MENU_ACTIVE.store(false, Ordering::Relaxed);
            }
            let ds = DOCK_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let lx = (((lparam.0 & 0xFFFF) as i16) as f32) / ds;
            let ly = ((((lparam.0 >> 16) & 0xFFFF) as i16) as f32) / ds;
            let mut capture = false;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some(dock) = app.dock.as_mut() {
                            capture = dock.ui.begin_pointer_down(lx, ly);
                        }
                    }
                }
            });
            if capture {
                unsafe {
                    let _ = SetCapture(hwnd);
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

        WM_MOUSEMOVE => {
            if !DOCK_TRACKING_MOUSE.swap(true, Ordering::SeqCst) {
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
            let ds = DOCK_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let lx = (((lparam.0 & 0xFFFF) as i16) as f32) / ds;
            let ly = ((((lparam.0 >> 16) & 0xFFFF) as i16) as f32) / ds;
            let cur_open_id = ui::dock_switcher::open_for_item_id();
            let mut close_switcher = false;
            let mut open_switcher_spec: Option<SwitcherOpenSpec> = None;

            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let scale_pref = app.ui_scale_pref;
                        let cfg = &mut app.dock_config;
                        let (changed, _) = if let Some(dock) = app.dock.as_mut() {
                            dock.ui.update_pointer_move(lx, ly, cfg)
                        } else {
                            (false, false)
                        };

                        let mut need_wake = changed;
                        let is_dragging = app
                            .dock
                            .as_ref()
                            .map(|d| d.ui.dragging_index.is_some())
                            .unwrap_or(false);
                        if is_dragging {
                            app.dock_switcher_pending = None;
                            app.dock_switcher_close_deadline = None;
                            if cur_open_id.is_some() {
                                close_switcher = true;
                            }
                        } else if let Some(dock) = app.dock.as_ref() {
                            let multi_idx = match dock.ui.hovered_target {
                                Some(ui::DockHitTarget::App(idx))
                                    if dock
                                        .ui
                                        .items
                                        .get(idx)
                                        .map(|i| i.windows.len() >= 2)
                                        .unwrap_or(false) =>
                                {
                                    Some(idx)
                                }
                                _ => None,
                            };
                            if let Some(idx) = multi_idx {
                                let item = &dock.ui.items[idx];
                                if cur_open_id.as_deref() == Some(item.id.as_str()) {
                                    app.dock_switcher_pending = None;
                                    app.dock_switcher_close_deadline = None;
                                } else if cur_open_id.is_some() {
                                    app.dock_switcher_pending = None;
                                    app.dock_switcher_close_deadline = None;
                                    if let Some((ax, ay)) = dock.ui.hovered_slot_anchor_screen(
                                        dock.window.win_x,
                                        dock.window.win_y,
                                        idx,
                                    ) {
                                        open_switcher_spec = Some((
                                            item.id.clone(),
                                            item.label.clone(),
                                            ax,
                                            ay,
                                            item.windows.clone(),
                                            app.dock_icons.get_cached(&item.icon_key),
                                            scale_pref,
                                            app.island_state.theme_spring.current,
                                            app.window.shared_gpu_context(),
                                            Arc::clone(&app.text_renderer),
                                        ));
                                    }
                                } else {
                                    if app.dock_switcher_pending.map(|(i, _)| i) != Some(idx) {
                                        app.dock_switcher_pending = Some((idx, Instant::now()));
                                    }
                                    app.dock_switcher_close_deadline = None;
                                    need_wake = true;
                                }
                            } else {
                                app.dock_switcher_pending = None;
                                if cur_open_id.is_some()
                                    && app.dock_switcher_close_deadline.is_none()
                                {
                                    app.dock_switcher_close_deadline = Some(
                                        Instant::now() + std::time::Duration::from_millis(200),
                                    );
                                    need_wake = true;
                                }
                            }
                        }

                        if changed {
                            if let Some(dock) = app.dock.as_mut() {
                                dock.dirty = true;
                            }
                        }
                        if need_wake {
                            wake_dock_animation(island_hwnd, app);
                        }
                    }
                }
            });
            if close_switcher {
                ui::dock_switcher::close();
            } else if let Some((iid, lbl, ax, ay, wins, icon_opt, spref, tp, sg, tr)) =
                open_switcher_spec
            {
                ui::dock_switcher::open_or_update_with_assets(
                    island_hwnd,
                    iid,
                    lbl,
                    ax,
                    ay,
                    wins,
                    icon_opt,
                    spref,
                    tp,
                    sg,
                    tr,
                );
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            DOCK_TRACKING_MOUSE.store(false, Ordering::SeqCst);
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        app.dock_switcher_pending = None;
                        let switcher_open = ui::dock_switcher::is_open();
                        if switcher_open && app.dock_switcher_close_deadline.is_none() {
                            app.dock_switcher_close_deadline =
                                Some(Instant::now() + std::time::Duration::from_millis(260));
                        }
                        let cfg = &app.dock_config;
                        let changed = if let Some(dock) = app.dock.as_mut() {
                            let c = dock.ui.clear_hover(cfg);
                            if c {
                                dock.dirty = true;
                            }
                            c
                        } else {
                            false
                        };
                        if changed || switcher_open {
                            wake_dock_animation(island_hwnd, app);
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_CAPTURECHANGED => {
            DOCK_TRACKING_MOUSE.store(false, Ordering::SeqCst);
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if let Some(dock) = app.dock.as_mut() {
                            if dock.ui.dragging_index.is_some() {
                                if dock.ui.cancel_drag() {
                                    app.dock_config.save();
                                }
                                dock.dirty = true;
                                wake_dock_animation(island_hwnd, app);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let ds = DOCK_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let lx = (((lparam.0 & 0xFFFF) as i16) as f32) / ds;
            let ly = ((((lparam.0 >> 16) & 0xFFFF) as i16) as f32) / ds;
            let mut action = ui::DockReleaseAction::None;
            let mut clicked_item: Option<system::dock::DockItem> = None;
            let mut switcher_toggle_spec: Option<SwitcherOpenSpec> = None;
            let mut close_switcher_now = false;
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        let scale_pref = app.ui_scale_pref;
                        app.dock_switcher_pending = None;
                        app.dock_switcher_close_deadline = None;
                        if let Some(dock) = app.dock.as_mut() {
                            action = dock.ui.end_pointer_up(lx, ly);
                            match action {
                                ui::DockReleaseAction::CommittedDrag => {
                                    app.dock_config.save();
                                    dock.dirty = true;
                                    close_switcher_now = true;
                                }
                                ui::DockReleaseAction::ActivateItem(idx) => {
                                    let item_opt = dock.ui.items.get(idx).cloned();
                                    if let Some(ref item) = item_opt {
                                        if item.windows.len() >= 2 && item.is_focused {
                                            if ui::dock_switcher::open_for_item_id().as_deref()
                                                == Some(item.id.as_str())
                                            {
                                                close_switcher_now = true;
                                            } else if let Some((ax, ay)) =
                                                dock.ui.hovered_slot_anchor_screen(
                                                    dock.window.win_x,
                                                    dock.window.win_y,
                                                    idx,
                                                )
                                            {
                                                switcher_toggle_spec = Some((
                                                    item.id.clone(),
                                                    item.label.clone(),
                                                    ax,
                                                    ay,
                                                    item.windows.clone(),
                                                    app.dock_icons.get_cached(&item.icon_key),
                                                    scale_pref,
                                                    app.island_state.theme_spring.current,
                                                    app.window.shared_gpu_context(),
                                                    Arc::clone(&app.text_renderer),
                                                ));
                                            }
                                            dock.dirty = true;
                                        } else {
                                            dock.ui.trigger_bounce(idx);
                                            dock.dirty = true;
                                            clicked_item = item_opt;
                                            close_switcher_now = true;
                                        }
                                    }
                                }
                                ui::DockReleaseAction::ClickStart => {
                                    dock.dirty = true;
                                    close_switcher_now = true;
                                }
                                ui::DockReleaseAction::None => {}
                            }
                        }
                        if matches!(
                            action,
                            ui::DockReleaseAction::ActivateItem(_)
                                | ui::DockReleaseAction::ClickStart
                        ) {
                            app.dock_post_action_sync_at =
                                Some(Instant::now() + std::time::Duration::from_millis(280));
                        }
                        wake_dock_animation(island_hwnd, app);
                    }
                }
            });
            // Release capture AFTER end_pointer_up so synchronous WM_CAPTURECHANGED cannot cancel drag prematurely
            unsafe {
                let _ = ReleaseCapture();
            }
            DOCK_TRACKING_MOUSE.store(false, Ordering::SeqCst);
            if close_switcher_now {
                ui::dock_switcher::close();
            } else if let Some((iid, lbl, ax, ay, wins, icon_opt, spref, tp, sg, tr)) =
                switcher_toggle_spec
            {
                ui::dock_switcher::open_or_update_with_assets(
                    island_hwnd,
                    iid,
                    lbl,
                    ax,
                    ay,
                    wins,
                    icon_opt,
                    spref,
                    tp,
                    sg,
                    tr,
                );
            }
            match action {
                ui::DockReleaseAction::ActivateItem(_) => {
                    if let Some(item) = clicked_item {
                        unsafe {
                            let _ =
                                windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                                    windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                                );
                        }
                        system::dock::spawn_activate_or_launch_dock_item(item);
                    }
                }
                ui::DockReleaseAction::ClickStart => {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                            windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                        );
                    }
                    system::dock::spawn_open_start_menu();
                }
                _ => {}
            }
            LRESULT(0)
        }

        WM_RBUTTONUP => {
            ui::dock_switcher::close();
            let mut pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut pt) };
            let mut client_pt = pt;
            let _ = unsafe { ScreenToClient(hwnd, &mut client_pt) };
            let ds = DOCK_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;

            let snapshot = APP.with(|__cell| {
                if let Ok(lock) = __cell.try_borrow() {
                    lock.as_ref().map(|app| {
                        let target = app.dock.as_ref().and_then(|dock| {
                            dock.ui
                                .hit_test_target(client_pt.x as f32 / ds, client_pt.y as f32 / ds)
                        });
                        let item = match (target, app.dock.as_ref()) {
                            (Some(ui::DockHitTarget::App(idx)), Some(dock)) => {
                                dock.ui.items.get(idx).cloned()
                            }
                            _ => None,
                        };
                        (
                            target,
                            item,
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
                hit_target,
                clicked_item,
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
                let items = if matches!(hit_target, Some(ui::DockHitTarget::StartButton)) {
                    vec![
                        action_item(4001, "Installed apps"),
                        action_item(4002, "Mobility Center"),
                        action_item(4003, "Power Options"),
                        action_item(4004, "Event Viewer"),
                        action_item(4005, "System"),
                        action_item(4006, "Device Manager"),
                        action_item(4007, "Network Connections"),
                        action_item(4008, "Disk Management"),
                        action_item(4009, "Computer Management"),
                        action_item(4010, "Terminal"),
                        action_item(4011, "Terminal (Admin)"),
                        GlassMenuItem::Separator,
                        action_item(4012, "Task Manager"),
                        action_item(4013, "Settings"),
                        action_item(4014, "File Explorer"),
                        action_item(4015, "Search"),
                        action_item(4016, "Run"),
                        GlassMenuItem::Separator,
                        GlassMenuItem::Submenu {
                            label: "Shut down or sign out".to_string(),
                            items: vec![
                                action_item(4017, "Sign out"),
                                GlassMenuItem::Separator,
                                action_item(4018, "Sleep"),
                                action_item(4019, "Shut down"),
                                action_item(4020, "Restart"),
                            ],
                        },
                        action_item(4021, "Desktop"),
                    ]
                } else if let Some(ref item) = clicked_item {
                    let mut m = Vec::new();
                    if !item.target_path.is_empty() {
                        m.push(action_item(3001, &format!("Open New {}", item.label)));
                    }
                    if !item.hwnds.is_empty() {
                        m.push(action_item(3002, "Close Window(s)"));
                    }
                    if item.pinned_index.is_some() {
                        m.push(action_item(3003, "Unpin from Dock"));
                    } else if !item.target_path.is_empty() {
                        m.push(action_item(3006, "Pin to Dock"));
                    }
                    m.push(GlassMenuItem::Separator);
                    m.push(GlassMenuItem::Submenu {
                        label: "Dock Settings".to_string(),
                        items: build_dock_settings_items(
                            show_tray, smart_auto, magnify, show_shots, true,
                        ),
                    });
                    m
                } else {
                    build_dock_settings_items(show_tray, smart_auto, magnify, show_shots, true)
                };

                IS_MENU_ACTIVE.store(true, Ordering::Relaxed);
                if !ui::glass_menu::open_context_menu_with_pref(
                    island_hwnd,
                    pt,
                    items,
                    ui::glass_menu::GlassMenuOrigin::Dock { clicked_item },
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

        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            unsafe {
                let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
                let mut added = false;
                APP.with(|__cell| {
                    if let Ok(mut lock) = __cell.try_borrow_mut() {
                        if let Some(app) = lock.as_mut() {
                            for i in 0..count {
                                let mut buf = vec![0u16; 1024];
                                let len = DragQueryFileW(hdrop, i, Some(&mut buf));
                                if len > 0 {
                                    let p = PathBuf::from(String::from_utf16_lossy(
                                        &buf[..len as usize],
                                    ));
                                    if app.dock_config.add_pinned_path(&p) {
                                        added = true;
                                    }
                                }
                            }
                            if added {
                                app.dock_needs_item_sync = true;
                                wake_dock_animation(island_hwnd, app);
                            }
                        }
                    }
                });
                DragFinish(hdrop);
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

        WM_DESTROY => LRESULT(0), // Never PostQuitMessage when secondary Dock closes

        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
