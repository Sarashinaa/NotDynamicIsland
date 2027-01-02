//! Context menu builders and command dispatchers for Island, Dock, and Tray.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum DockSettingToggle {
    SmartAutoHide,
    Magnification,
    ReimportPins,
    ShowInScreenshots,
    ShowSystemTray,
    TrayUse24h,
}

pub(super) fn apply_dock_setting_toggle(app: &mut App, toggle: DockSettingToggle) -> bool {
    match toggle {
        DockSettingToggle::SmartAutoHide => {
            app.dock_config.smart_autohide = !app.dock_config.smart_autohide;
            app.dock_config.save();
            let smart = app.dock_config.smart_autohide;
            if let Some(d) = app.dock.as_mut() {
                if !smart {
                    d.ui.set_auto_hidden(false);
                }
                d.dirty = true;
            }
            if let Some(t) = app.tray.as_mut() {
                if !smart {
                    t.ui.set_auto_hidden(false);
                }
                t.dirty = true;
            }
            app.dock_needs_item_sync = true;
            false
        }
        DockSettingToggle::Magnification => {
            app.dock_config.magnification = !app.dock_config.magnification;
            app.dock_config.save();
            if let Some(d) = app.dock.as_mut() {
                d.dirty = true;
            }
            false
        }
        DockSettingToggle::ReimportPins => {
            app.dock_config.reimport_windows_pins();
            app.dock_icons.clear();
            app.dock_needs_item_sync = true;
            false
        }
        DockSettingToggle::ShowInScreenshots => {
            app.dock_config.show_in_screenshots = !app.dock_config.show_in_screenshots;
            app.dock_config.save();
            let show = app.dock_config.show_in_screenshots;
            if let Some(d) = app.dock.as_mut() {
                d.window.set_exclude_from_capture(!show);
                d.ui.invalidate_luminance_cache();
                d.dirty = true;
            }
            if let Some(t) = app.tray.as_mut() {
                t.window.set_exclude_from_capture(!show);
                t.ui.invalidate_luminance_cache();
                t.dirty = true;
            }
            false
        }
        DockSettingToggle::ShowSystemTray => {
            app.dock_config.show_system_tray = !app.dock_config.show_system_tray;
            app.dock_config.save();
            true
        }
        DockSettingToggle::TrayUse24h => {
            app.dock_config.tray_use_24h = !app.dock_config.tray_use_24h;
            app.dock_config.save();
            if let Some(t) = app.tray.as_mut() {
                t.dirty = true;
            }
            false
        }
    }
}

pub(super) fn build_dock_settings_items(
    show_tray: bool,
    smart_auto: bool,
    magnify: bool,
    show_shots: bool,
    include_hide_dock: bool,
) -> Vec<ui::glass_menu::GlassMenuItem> {
    use ui::glass_menu::GlassMenuItem;
    let mut items = vec![
        GlassMenuItem::Action {
            id: 3016,
            label: "Show System Tray Island".to_string(),
            checked: Some(show_tray),
            radio: false,
        },
        GlassMenuItem::Action {
            id: 3010,
            label: "Smart Auto-Hide".to_string(),
            checked: Some(smart_auto),
            radio: false,
        },
        GlassMenuItem::Action {
            id: 3011,
            label: "Hover Magnification".to_string(),
            checked: Some(magnify),
            radio: false,
        },
        GlassMenuItem::Action {
            id: 3015,
            label: "Show Dock in Screenshots".to_string(),
            checked: Some(show_shots),
            radio: false,
        },
        GlassMenuItem::Separator,
        GlassMenuItem::Action {
            id: 3013,
            label: "Re-import Taskbar Pins".to_string(),
            checked: None,
            radio: false,
        },
    ];
    if include_hide_dock {
        items.push(GlassMenuItem::Action {
            id: 3014,
            label: "Hide Dock".to_string(),
            checked: None,
            radio: false,
        });
    }
    items
}

pub(super) fn execute_dock_menu_command(
    island_hwnd: HWND,
    cmd_id: u32,
    clicked_item: Option<system::dock::DockItem>,
) {
    let mut need_sync_runtime = false;
    match cmd_id {
        3001 => {
            if let Some(item) = clicked_item {
                system::dock::spawn_new_dock_instance(item.target_path, item.args);
            }
        }
        3002 => {
            if let Some(item) = clicked_item {
                system::dock::spawn_close_dock_windows(item.hwnds);
            }
        }
        4001..=4021 => {
            use system::dock::WinXAction;
            let act = match cmd_id {
                4001 => WinXAction::InstalledApps,
                4002 => WinXAction::MobilityCenter,
                4003 => WinXAction::PowerOptions,
                4004 => WinXAction::EventViewer,
                4005 => WinXAction::System,
                4006 => WinXAction::DeviceManager,
                4007 => WinXAction::NetworkConnections,
                4008 => WinXAction::DiskManagement,
                4009 => WinXAction::ComputerManagement,
                4010 => WinXAction::Terminal,
                4011 => WinXAction::TerminalAdmin,
                4012 => WinXAction::TaskManager,
                4013 => WinXAction::Settings,
                4014 => WinXAction::FileExplorer,
                4015 => WinXAction::Search,
                4016 => WinXAction::Run,
                4017 => WinXAction::SignOut,
                4018 => WinXAction::Sleep,
                4019 => WinXAction::Shutdown,
                4020 => WinXAction::Restart,
                _ => WinXAction::Desktop,
            };
            system::dock::spawn_winx_action(act);
        }
        val @ (3003 | 3006 | 3010 | 3011 | 3013 | 3014 | 3015 | 3016) => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        match val {
                            3003 => {
                                if let Some(pi) = clicked_item.as_ref().and_then(|i| i.pinned_index)
                                {
                                    app.dock_config.unpin_app(pi);
                                    app.dock_needs_item_sync = true;
                                }
                            }
                            3006 => {
                                if let Some(ref item) = clicked_item {
                                    app.dock_config.add_pinned_app_from_running(
                                        &item.target_path,
                                        &item.label,
                                    );
                                    app.dock_needs_item_sync = true;
                                }
                            }
                            3010 => {
                                need_sync_runtime = apply_dock_setting_toggle(
                                    app,
                                    DockSettingToggle::SmartAutoHide,
                                );
                            }
                            3011 => {
                                need_sync_runtime = apply_dock_setting_toggle(
                                    app,
                                    DockSettingToggle::Magnification,
                                );
                            }
                            3013 => {
                                need_sync_runtime =
                                    apply_dock_setting_toggle(app, DockSettingToggle::ReimportPins);
                            }
                            3014 => {
                                app.dock_config.enabled = false;
                                app.dock_config.save();
                                need_sync_runtime = true;
                            }
                            3015 => {
                                need_sync_runtime = apply_dock_setting_toggle(
                                    app,
                                    DockSettingToggle::ShowInScreenshots,
                                );
                            }
                            3016 => {
                                need_sync_runtime = apply_dock_setting_toggle(
                                    app,
                                    DockSettingToggle::ShowSystemTray,
                                );
                            }
                            _ => {}
                        }
                        app.reset_physics_dt_next = true;
                        wake_dock_animation(island_hwnd, app);
                    }
                }
            });
        }
        _ => {}
    }

    if !need_sync_runtime
        && !matches!(
            cmd_id,
            3003 | 3006 | 3010 | 3011 | 3013 | 3014 | 3015 | 3016
        )
    {
        APP.with(|__cell| {
            if let Ok(mut lock) = __cell.try_borrow_mut() {
                if let Some(app) = lock.as_mut() {
                    app.reset_physics_dt_next = true;
                    wake_dock_animation(island_hwnd, app);
                }
            }
        });
    }

    if need_sync_runtime {
        sync_dock_runtime(island_hwnd);
    }
}

pub(super) fn execute_tray_menu_command(island_hwnd: HWND, cmd_id: u32) {
    let mut need_sync_runtime = false;
    match cmd_id {
        5001..=5008 => {
            use system::dock::TraySettingsAction;
            let act = match cmd_id {
                5001 => TraySettingsAction::Network,
                5002 => TraySettingsAction::Sound,
                5003 => TraySettingsAction::Power,
                5004 => TraySettingsAction::Bluetooth,
                5005 => TraySettingsAction::DateAndTime,
                5006 => TraySettingsAction::Notifications,
                5007 => TraySettingsAction::TaskbarOverflow,
                _ => TraySettingsAction::TaskManager,
            };
            system::dock::spawn_tray_settings_action(act);
        }
        5010 => {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                    windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                );
            }
            system::dock::spawn_open_quick_settings();
        }
        5011 => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        if app.tray_unread_notifications {
                            app.tray_unread_notifications = false;
                            if let Some(t) = app.tray.as_mut() {
                                t.dirty = true;
                            }
                        }
                    }
                }
            });
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                    windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                );
            }
            system::dock::spawn_open_notification_center();
        }
        5012 => {
            let tray_anchor = APP.with(|__cell| {
                __cell.try_borrow().ok().and_then(|g| {
                    g.as_ref().and_then(|app| {
                        app.tray.as_ref().map(|t| {
                            t.ui.hidden_chevron_anchor_screen(
                                t.window.win_x,
                                t.window.win_y,
                                t.dpi_scale,
                            )
                        })
                    })
                })
            });
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                    windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                );
            }
            if system::dock::tray_has_hidden_icons() {
                system::dock::spawn_toggle_hidden_icons_overflow(tray_anchor, island_hwnd);
            } else {
                system::dock::spawn_toggle_virtual_keyboard(island_hwnd);
            }
        }
        5020 => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        need_sync_runtime =
                            apply_dock_setting_toggle(app, DockSettingToggle::TrayUse24h);
                        app.reset_physics_dt_next = true;
                        wake_dock_animation(island_hwnd, app);
                    }
                }
            });
        }
        5021 | 3016 => {
            APP.with(|__cell| {
                if let Ok(mut lock) = __cell.try_borrow_mut() {
                    if let Some(app) = lock.as_mut() {
                        need_sync_runtime =
                            apply_dock_setting_toggle(app, DockSettingToggle::ShowSystemTray);
                        app.reset_physics_dt_next = true;
                        wake_dock_animation(island_hwnd, app);
                    }
                }
            });
        }
        3010 | 3011 | 3013 | 3014 | 3015 => {
            execute_dock_menu_command(island_hwnd, cmd_id, None);
            return;
        }
        _ => {}
    }

    if need_sync_runtime {
        sync_dock_runtime(island_hwnd);
    } else if !matches!(cmd_id, 5020 | 5021 | 3016) {
        APP.with(|__cell| {
            if let Ok(mut lock) = __cell.try_borrow_mut() {
                if let Some(app) = lock.as_mut() {
                    app.reset_physics_dt_next = true;
                    wake_dock_animation(island_hwnd, app);
                }
            }
        });
    }
}

pub(super) fn maybe_refresh_media_volume(app: &App) {
    if matches!(
        app.island_state.mode,
        IslandMode::Expanded(ExpandedPage::Music)
    ) && app.island_state.media_info.has_media
        && !app.island_state.media_app_vol_available
    {
        if let Some(mvc) = &app.media_volume_ctrl {
            mvc.refresh();
        }
    }
}

pub(super) fn execute_island_menu_command(hwnd: HWND, cmd_id: u32) {
    if cmd_id == 1058 {
        let target_enabled = !system::startup::is_auto_start_enabled();
        let res = system::startup::set_auto_start(target_enabled);
        APP.with(|__cell| {
            if let Ok(mut lock) = __cell.try_borrow_mut() {
                if let Some(app) = lock.as_mut() {
                    match res {
                        Ok(()) if target_enabled => {
                            app.island_state.show_banner(
                                "Startup".to_string(),
                                "Run on Startup Enabled".to_string(),
                                "NotDynamicIsland will launch automatically at sign-in."
                                    .to_string(),
                            );
                        }
                        Ok(()) => {
                            app.island_state.show_banner(
                                "Startup".to_string(),
                                "Run on Startup Disabled".to_string(),
                                "Removed NotDynamicIsland from Windows startup.".to_string(),
                            );
                        }
                        Err(err) => {
                            app.island_state.show_banner(
                                "Startup".to_string(),
                                "Startup Setting Unchanged".to_string(),
                                err,
                            );
                        }
                    }
                    wake_animation(hwnd, app);
                }
            }
        });
        return;
    }
    if cmd_id == 1099 {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    }
    if cmd_id == 1034 {
        let updater_opt = APP.with(|__cell| {
            __cell
                .try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|app| app.update_manager.clone()))
        });
        if let Some(updater) = updater_opt {
            updater.trigger_from_menu();
        }
        return;
    }
    if cmd_id == 1036 {
        let mut focus_island = false;
        APP.with(|__cell| {
            if let Ok(mut lock) = __cell.try_borrow_mut() {
                if let Some(app) = lock.as_mut() {
                    app.island_state.select_page(ExpandedPage::Weather);
                    app.island_state.start_weather_city_input();
                    wake_animation(hwnd, app);
                    focus_island = true;
                }
            }
        });
        if focus_island {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(hwnd);
            }
        }
        return;
    }
    if cmd_id == 1031 {
        // Non-blocking browser launch detached from the UI thread and outside of APP lock
        std::thread::spawn(|| unsafe {
            let _ = windows::Win32::UI::Shell::ShellExecuteW(
                windows::Win32::Foundation::HWND::default(),
                windows::core::w!("open"),
                windows::core::w!("https://github.com/Sarashinaa/NotDynamicIsland"),
                None,
                None,
                SW_SHOWNORMAL,
            );
        });
        return;
    }

    let mut need_dock_sync = false;
    let mut relocate_mon: Option<system::MonitorInfo> = None;
    APP.with(|__cell| {
        if let Ok(mut lock) = __cell.try_borrow_mut() {
            if let Some(app) = lock.as_mut() {
                match cmd_id {
                    1000 => {
                        if matches!(
                            app.island_state.mode,
                            IslandMode::Update(
                                UpdateCardState::Downloading { .. }
                                    | UpdateCardState::Verifying { .. }
                                    | UpdateCardState::Installing { .. }
                            )
                        ) {
                            // Keep active update progress card visible
                        } else if matches!(app.island_state.mode, IslandMode::Update(_)) {
                            app.island_state.dismiss_update_card();
                        } else if matches!(
                            app.island_state.mode,
                            IslandMode::Expanded(_) | IslandMode::Lyrics
                        ) {
                            app.island_state.mode = IslandMode::Closed;
                        } else {
                            app.island_state.mode =
                                IslandMode::Expanded(app.island_state.active_page);
                            maybe_refresh_media_volume(app);
                        }
                    }
                    1030 => {
                        app.island_state.toggle_glass_theme();
                    }
                    1032 => {
                        let s = app.dpi_scale;
                        let w = app.pixel_buffer.width;
                        let h = app.pixel_buffer.height;
                        let pixels = if app.window.has_gpu_backdrop() {
                            // GPU HostBackdrop lives in DWM, not pixel_buffer; composite via optical GDI backdrop for PNG export
                            let mut snap_bd = BackdropBlur::new_scaled(w, h, s);
                            snap_bd.capture(app.window.win_x, app.window.win_y);
                            let mut snap_buf = PixelBuffer::new_with_phys_and_scale(w, h, s);
                            let snap_lyrics = if matches!(app.island_state.mode, IslandMode::Lyrics)
                            {
                                app.media_ctrl
                                    .as_ref()
                                    .map(|m| m.get_lyrics())
                                    .unwrap_or_default()
                            } else {
                                system::lyrics::SyncedLyrics::default()
                            };
                            app.layout.use_gpu_backdrop = false;
                            app.layout.render(
                                &mut snap_buf,
                                &app.text_renderer,
                                &app.springs,
                                &app.island_state,
                                &snap_lyrics,
                                None,
                                Some(&snap_bd),
                            );
                            app.layout.use_gpu_backdrop = true;
                            snap_buf.data
                        } else {
                            app.pixel_buffer.data.clone()
                        };
                        let hwnd_val = hwnd.0 as usize;
                        std::thread::spawn(move || {
                            if let Some(path) =
                                system::screenshot::save_island_screenshot(&pixels, w, h)
                            {
                                system::shelf::enqueue_shelf_image_file(
                                    HWND(hwnd_val as *mut _),
                                    path,
                                    false,
                                );
                            }
                        });
                    }
                    1033 => {
                        if let Some(wm) = &app.weather_manager {
                            wm.trigger_refresh();
                            app.island_state.show_banner(
                                "Weather".to_string(),
                                "Refreshing Weather".to_string(),
                                "Fetching live forecast for current location...".to_string(),
                            );
                        }
                    }
                    1035 => {
                        if let Some(wm) = &app.weather_manager {
                            wm.clear_manual_location();
                            app.island_state.weather_is_manual = false;
                            app.island_state.cancel_weather_city_input();
                            app.island_state.show_banner(
                                "Weather".to_string(),
                                "Auto Location Enabled".to_string(),
                                "Detecting weather for current location...".to_string(),
                            );
                        }
                    }
                    1040 => {
                        app.island_state.set_shape(ui::IslandShape::TopNotch);
                        app.settled_since = None;
                    }
                    1041 => {
                        app.island_state.set_shape(ui::IslandShape::FloatingPill);
                        app.settled_since = None;
                    }
                    1050 => {
                        app.dock_config.enabled = !app.dock_config.enabled;
                        if app.dock_config.enabled {
                            app.dock_config.ensure_default_pins_if_needed();
                        }
                        app.dock_config.save();
                        need_dock_sync = true;
                    }
                    1051 => {
                        need_dock_sync =
                            apply_dock_setting_toggle(app, DockSettingToggle::SmartAutoHide);
                    }
                    1052 => {
                        need_dock_sync =
                            apply_dock_setting_toggle(app, DockSettingToggle::Magnification);
                    }
                    1054 => {
                        need_dock_sync =
                            apply_dock_setting_toggle(app, DockSettingToggle::ReimportPins);
                    }
                    1055 => {
                        need_dock_sync =
                            apply_dock_setting_toggle(app, DockSettingToggle::ShowInScreenshots);
                    }
                    1056 => {
                        need_dock_sync =
                            apply_dock_setting_toggle(app, DockSettingToggle::ShowSystemTray);
                    }
                    1057 => {
                        app.island_state.toggle_resting_lyrics();
                        app.dirty_frame = true;
                    }
                    2000 => {
                        app.display_manager.set_target(DisplayTarget::FollowCursor);
                        update_display_hook(hwnd, true);
                        let mut cursor_pt = POINT::default();
                        let _ = unsafe { GetCursorPos(&mut cursor_pt) };
                        relocate_mon = app.display_manager.get_target_monitor(Some(cursor_pt));
                    }
                    val if val > 2000 && val <= 2099 => {
                        let target_idx = (val - 2000) as usize;
                        app.display_manager
                            .set_target(DisplayTarget::Specific(target_idx));
                        update_display_hook(hwnd, false);
                        relocate_mon = app.display_manager.get_target_monitor(None);
                    }
                    val @ (2100..=2105) => {
                        use system::display::UiScalePref;
                        let next_pref = match val {
                            2101 => UiScalePref::Fixed(100),
                            2102 => UiScalePref::Fixed(125),
                            2103 => UiScalePref::Fixed(150),
                            2104 => UiScalePref::Fixed(175),
                            2105 => UiScalePref::Fixed(200),
                            _ => UiScalePref::Auto,
                        };
                        app.ui_scale_pref = next_pref;
                        next_pref.save();
                        let mut cursor_pt = POINT::default();
                        let _ = unsafe { GetCursorPos(&mut cursor_pt) };
                        relocate_mon = app.display_manager.get_target_monitor(Some(cursor_pt));
                    }
                    _ => {}
                }
                app.reset_physics_dt_next = true;
                wake_animation(hwnd, app);
            }
        }
    });
    if need_dock_sync {
        sync_dock_runtime(hwnd);
    }
    if let Some(mon) = relocate_mon {
        relocate_and_scale_island(hwnd, &mon);
        relocate_dock_for_monitor(hwnd, &mon);
    }
}
