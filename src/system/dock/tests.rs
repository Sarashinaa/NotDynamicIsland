use super::*;

#[test]
fn test_dock_config_roundtrip() {
    let test_path = std::env::temp_dir().join("test_notdynamicisland_dock_cfg.json");
    let _ = fs::remove_file(&test_path);

    let mut cfg = DockConfig::default();
    assert!(cfg.show_in_screenshots);
    assert!(cfg.show_system_tray);
    assert!(!cfg.tray_use_24h);
    cfg.config_path = test_path.clone();
    cfg.enabled = true;
    cfg.show_system_tray = false;
    cfg.tray_use_24h = true;
    cfg.smart_autohide = false;
    cfg.magnification = true;
    cfg.show_in_screenshots = false;
    cfg.icon_size_px = 46;
    cfg.pinned_apps.push(PinnedDockApp {
        name: "MyBrowser".to_string(),
        target_path: "AppRoot\\MyBrowser\\browser.exe".to_string(),
        resolved_exe: "approot\\mybrowser\\browser.exe".to_string(),
        args: "--profile \"Work\"".to_string(),
        icon_path: "AppRoot\\MyBrowser\\browser.ico".to_string(),
        icon_index: -2,
    });
    cfg.save();

    let loaded = DockConfig::load_from_path(test_path.clone());
    assert!(loaded.enabled);
    assert!(!loaded.show_system_tray);
    assert!(loaded.tray_use_24h);
    assert_eq!(loaded.schema_version, CURRENT_DOCK_SCHEMA_VERSION);
    assert!(!loaded.smart_autohide);
    assert!(loaded.magnification);
    assert!(!loaded.show_in_screenshots);
    assert_eq!(loaded.icon_size_px, 46);
    assert_eq!(loaded.pinned_apps.len(), 1);
    assert_eq!(loaded.pinned_apps[0].name, "MyBrowser");
    assert_eq!(loaded.pinned_apps[0].args, "--profile \"Work\"");
    assert_eq!(loaded.pinned_apps[0].icon_index, -2);

    // Verify explicit `true` serialization as well, and backward-compatible defaults when omitted
    let mut cfg_true = loaded;
    cfg_true.show_in_screenshots = true;
    cfg_true.show_system_tray = true;
    cfg_true.save();
    let reloaded_true = DockConfig::load_from_path(test_path.clone());
    assert!(reloaded_true.show_in_screenshots);
    assert!(reloaded_true.show_system_tray);

    let legacy_json = "{\"schema_version\":2,\"enabled\":true,\"pinned_apps\":[]}";
    let parsed_legacy = DockConfig::parse_json(legacy_json);
    assert!(parsed_legacy.show_in_screenshots);
    assert!(parsed_legacy.show_system_tray);
    assert!(!parsed_legacy.tray_use_24h);

    let _ = fs::remove_file(&test_path);
}

#[test]
fn test_parse_taskband_favorites_pidls() {
    let mut blob = Vec::new();
    // Item 0: tag 0x00, len 6, dummy PIDL
    blob.push(0x00);
    blob.extend_from_slice(&6u32.to_le_bytes());
    blob.extend_from_slice(&[0x04, 0x00, 0x1F, 0x80, 0x00, 0x00]);
    // Item 1: tag 0x00, len 8, dummy PIDL
    blob.push(0x00);
    blob.extend_from_slice(&8u32.to_le_bytes());
    blob.extend_from_slice(&[0x06, 0x00, 0x20, 0x01, 0x02, 0x03, 0x00, 0x00]);
    // Sentinel terminator
    blob.push(0xFF);
    // Trailing bytes after 0xFF must be ignored
    blob.extend_from_slice(&[0x00, 0x04, 0x00, 0x00, 0x00, 1, 2, 3, 4]);

    let parsed = parse_taskband_favorites_pidls(&blob);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].len(), 6);
    assert_eq!(parsed[1].len(), 8);

    // Truncated safety check
    let broken = [0x00, 0x20, 0x00, 0x00, 0x00, 0xAA, 0xBB];
    assert!(parse_taskband_favorites_pidls(&broken).is_empty());
}

#[test]
fn test_dock_merge_dedup_and_active_dots() {
    let pinned = vec![
        PinnedDockApp {
            name: "MyBrowser".to_string(),
            target_path: "Apps\\MyBrowser\\browser.exe".to_string(),
            resolved_exe: "apps\\mybrowser\\browser.exe".to_string(),
            args: String::new(),
            icon_path: String::new(),
            icon_index: 0,
        },
        PinnedDockApp {
            name: "TextPad".to_string(),
            target_path: "Apps\\TextPad\\textpad.exe".to_string(),
            resolved_exe: "apps\\textpad\\textpad.exe".to_string(),
            args: String::new(),
            icon_path: String::new(),
            icon_index: 0,
        },
    ];

    let running = vec![
        RunningAppGroup {
            exe_key: "apps\\mybrowser\\browser.exe".to_string(),
            title: "MyBrowser - Tab".to_string(),
            exe_path: "Apps\\MyBrowser\\browser.exe".to_string(),
            hwnds: vec![101, 102],
            windows: vec![
                DockWindowEntry {
                    hwnd: 101,
                    title: "MyBrowser - Tab 1".to_string(),
                    is_active: true,
                    is_minimized: false,
                },
                DockWindowEntry {
                    hwnd: 102,
                    title: "MyBrowser - Tab 2".to_string(),
                    is_active: false,
                    is_minimized: false,
                },
            ],
            is_active: true,
            aumid: "MyBrowser".to_string(),
            is_pwa: false,
            has_pkg_aumid: false,
        },
        RunningAppGroup {
            exe_key: "apps\\term\\termapp.exe".to_string(),
            title: "TermApp Shell".to_string(),
            exe_path: "Apps\\Term\\termapp.exe".to_string(),
            hwnds: vec![205],
            windows: vec![DockWindowEntry {
                hwnd: 205,
                title: "TermApp Shell".to_string(),
                is_active: false,
                is_minimized: false,
            }],
            is_active: false,
            aumid: String::new(),
            is_pwa: false,
            has_pkg_aumid: false,
        },
    ];

    let items = merge_pinned_and_running(&pinned, &running);
    // Should have 3 items (MyBrowser deduped + TextPad + unpinned TermApp), NOT 4!
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].kind, DockItemKind::Pinned);
    assert_eq!(items[0].hwnds, vec![101, 102]);
    assert_eq!(items[0].windows.len(), 2);
    assert!(items[0].is_focused);

    assert_eq!(items[1].kind, DockItemKind::Pinned);
    assert!(items[1].hwnds.is_empty());
    assert!(!items[1].is_focused);

    assert_eq!(items[2].kind, DockItemKind::Running);
    assert_eq!(items[2].hwnds, vec![205]);
    assert!(!items[2].is_focused);
}

#[test]
fn test_youtube_browser_tab_does_not_match_youtube_pwa_pin() {
    let pinned = vec![
        PinnedDockApp {
            name: "Brave".to_string(),
            target_path: "Apps\\Brave\\brave.exe".to_string(),
            resolved_exe: "apps\\brave\\brave.exe".to_string(),
            args: String::new(),
            icon_path: String::new(),
            icon_index: 0,
        },
        PinnedDockApp {
            name: "YouTube".to_string(),
            target_path: "Apps\\Brave\\brave_proxy.exe".to_string(),
            resolved_exe: "apps\\brave\\brave_proxy.exe".to_string(),
            args: "--profile-directory=Default --app-id=agimnkijcaahngcdmfeangaknmldooml"
                .to_string(),
            icon_path: String::new(),
            icon_index: 0,
        },
        PinnedDockApp {
            name: "VideoApp".to_string(),
            target_path: "shell:AppsFolder\\SampleVendor.VideoApp_12345!App".to_string(),
            resolved_exe: String::new(),
            args: String::new(),
            icon_path: String::new(),
            icon_index: 0,
        },
    ];

    // Case A: Regular Brave window playing YouTube (NOT a PWA)
    let regular_tab_only = vec![RunningAppGroup {
        exe_key: "apps\\brave\\brave.exe".to_string(),
        title: "Music Mix - YouTube - Brave".to_string(),
        exe_path: "Apps\\Brave\\brave.exe".to_string(),
        hwnds: vec![501],
        windows: vec![DockWindowEntry {
            hwnd: 501,
            title: "Music Mix - YouTube - Brave".to_string(),
            is_active: true,
            is_minimized: false,
        }],
        is_active: true,
        aumid: "Brave.UserData.Profile1".to_string(),
        is_pwa: false,
        has_pkg_aumid: false,
    }];

    let items_a = merge_pinned_and_running(&pinned, &regular_tab_only);
    assert_eq!(items_a[0].label, "Brave");
    assert_eq!(items_a[0].hwnds, vec![501]);
    assert!(items_a[0].is_focused);
    assert_eq!(items_a[1].label, "YouTube");
    assert!(items_a[1].hwnds.is_empty());
    assert!(!items_a[1].is_focused);
    assert!(items_a[2].hwnds.is_empty());

    // Case B: Regular Brave YouTube tab + Real standalone YouTube PWA (_crx_)
    let with_pwa = vec![
        regular_tab_only[0].clone(),
        RunningAppGroup {
            exe_key: "apps\\brave\\brave.exe".to_string(),
            title: "YouTube".to_string(),
            exe_path: "Apps\\Brave\\brave.exe".to_string(),
            hwnds: vec![777],
            windows: vec![DockWindowEntry {
                hwnd: 777,
                title: "YouTube".to_string(),
                is_active: false,
                is_minimized: false,
            }],
            is_active: false,
            aumid: "Brave._crx_agimnkijcaahngcdmfeangaknmldooml".to_string(),
            is_pwa: true,
            has_pkg_aumid: false,
        },
    ];
    let items_b = merge_pinned_and_running(&pinned, &with_pwa);
    assert_eq!(items_b[0].hwnds, vec![501]);
    assert_eq!(items_b[1].hwnds, vec![777]);
}

#[test]
fn test_multi_profile_browser_groups_windows_with_titles() {
    let pinned = vec![PinnedDockApp {
        name: "Brave".to_string(),
        target_path: "Apps\\Brave\\brave.exe".to_string(),
        resolved_exe: "apps\\brave\\brave.exe".to_string(),
        args: String::new(),
        icon_path: String::new(),
        icon_index: 0,
    }];
    let running = vec![
        RunningAppGroup {
            exe_key: "apps\\brave\\brave.exe".to_string(),
            title: "Docs - Profile B - Brave".to_string(),
            exe_path: "Apps\\Brave\\brave.exe".to_string(),
            hwnds: vec![201],
            windows: vec![DockWindowEntry {
                hwnd: 201,
                title: "Docs - Profile B - Brave".to_string(),
                is_active: false,
                is_minimized: false,
            }],
            is_active: false,
            aumid: "Brave.UserData.Profile2".to_string(),
            is_pwa: false,
            has_pkg_aumid: false,
        },
        RunningAppGroup {
            exe_key: "apps\\brave\\brave.exe".to_string(),
            title: "Mail - Profile A - Brave".to_string(),
            exe_path: "Apps\\Brave\\brave.exe".to_string(),
            hwnds: vec![101],
            windows: vec![DockWindowEntry {
                hwnd: 101,
                title: "Mail - Profile A - Brave".to_string(),
                is_active: true,
                is_minimized: false,
            }],
            is_active: true,
            aumid: "Brave.UserData.Profile1".to_string(),
            is_pwa: false,
            has_pkg_aumid: false,
        },
    ];

    let items = merge_pinned_and_running(&pinned, &running);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].windows.len(), 2);
    // Active profile window should be sorted first cleanly
    assert_eq!(items[0].windows[0].hwnd, 101);
    assert_eq!(items[0].windows[0].title, "Mail - Profile A - Brave");
    assert_eq!(items[0].windows[1].hwnd, 201);
    assert_eq!(items[0].windows[1].title, "Docs - Profile B - Brave");
}

#[test]
fn test_unpinned_multi_profile_browser_groups_together() {
    let running = vec![
        RunningAppGroup {
            exe_key: "apps\\browser\\browser.exe".to_string(),
            title: "Tab 1 - Profile 1".to_string(),
            exe_path: "Apps\\Browser\\browser.exe".to_string(),
            hwnds: vec![301],
            windows: vec![DockWindowEntry {
                hwnd: 301,
                title: "Tab 1 - Profile 1".to_string(),
                is_active: false,
                is_minimized: false,
            }],
            is_active: false,
            aumid: "Browser.UserData.Profile1".to_string(),
            is_pwa: false,
            has_pkg_aumid: false,
        },
        RunningAppGroup {
            exe_key: "apps\\browser\\browser.exe".to_string(),
            title: "Tab 2 - Profile 2".to_string(),
            exe_path: "Apps\\Browser\\browser.exe".to_string(),
            hwnds: vec![302],
            windows: vec![DockWindowEntry {
                hwnd: 302,
                title: "Tab 2 - Profile 2".to_string(),
                is_active: true,
                is_minimized: false,
            }],
            is_active: true,
            aumid: "Browser.UserData.Profile2".to_string(),
            is_pwa: false,
            has_pkg_aumid: false,
        },
    ];

    let items = merge_pinned_and_running(&[], &running);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, DockItemKind::Running);
    assert_eq!(items[0].windows.len(), 2);
    assert_eq!(items[0].windows[0].hwnd, 302);
    assert_eq!(items[0].windows[1].hwnd, 301);
    assert!(items[0].is_focused);
}

#[test]
fn test_area_downscaler_smooths_diagonal_edges() {
    // Synthetic 256x256 diagonal white wedge in premultiplied ARGB
    let mut src = vec![0u32; 256 * 256];
    for y in 0..256 {
        for x in 0..256 {
            if x >= y && x - y <= 36 {
                src[y * 256 + x] = 0xFFFF_8040;
            }
        }
    }
    for target in [64usize, 42usize] {
        let out = resample_icon_premul_area(&src, 256, 256, target, target);
        assert_eq!(out.len(), target * target);
        let mut has_partial_alpha = false;
        for &px in &out {
            let a = px >> 24;
            let r = (px >> 16) & 0xFF;
            let g = (px >> 8) & 0xFF;
            let b = px & 0xFF;
            assert!(r <= a && g <= a && b <= a);
            if a > 0 && a < 255 {
                has_partial_alpha = true;
            }
        }
        assert!(
            has_partial_alpha,
            "Expected smooth anti-aliased edge pixels for {target}x{target}"
        );
    }
}

#[test]
fn test_compute_overflow_popup_pos() {
    let mon = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    // Centered above chevron anchor
    let (x, y) = compute_overflow_popup_pos(1660, 1020, 180, 90, mon);
    assert_eq!(x, 1570);
    assert_eq!(y, 922);

    // Right-edge clamping inside monitor bounds
    let (x_right, _) = compute_overflow_popup_pos(1905, 1020, 200, 90, mon);
    assert_eq!(x_right, 1712);

    // Left-edge clamping inside monitor bounds
    let (x_left, y_top) = compute_overflow_popup_pos(20, 40, 180, 90, mon);
    assert_eq!(x_left, 8);
    assert_eq!(y_top, 8);
}

#[test]
fn test_scale_overflow_dims_for_dpi() {
    assert_eq!(scale_overflow_dims_for_dpi(160, 80, 96, 96), (160, 80));
    assert_eq!(scale_overflow_dims_for_dpi(160, 80, 96, 120), (200, 100));
    assert_eq!(scale_overflow_dims_for_dpi(160, 80, 96, 144), (240, 120));
    assert_eq!(scale_overflow_dims_for_dpi(240, 120, 144, 96), (160, 80));
}

#[test]
fn test_parse_watchdog_args_from() {
    assert_eq!(
        parse_watchdog_args_from(["--taskbar-watchdog", "12345", "1"]),
        Some((12345, true))
    );
    assert_eq!(
        parse_watchdog_args_from(["--taskbar-watchdog", "42", "0"]),
        Some((42, false))
    );
    assert_eq!(
        parse_watchdog_args_from(["--taskbar-watchdog", "not_a_pid", "1"]),
        None
    );
    assert_eq!(
        parse_watchdog_args_from(["--taskbar-watchdog", "12345"]),
        None
    );
    assert_eq!(parse_watchdog_args_from(["--other", "12345", "1"]), None);
}

#[test]
fn test_is_tray_chevron_uia_element() {
    let names = vec![
        "show hidden icons".to_string(),
        "notification chevron".to_string(),
        "tampilkan ikon tersembunyi".to_string(),
        "versteckte symbole einblenden".to_string(),
    ];
    assert!(is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.NormalButton",
        "Show Hidden Icons",
        &names
    ));
    assert!(is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.NormalButton",
        "Show Hidden Icons Hide",
        &names
    ));
    assert!(is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.NormalButton",
        "Show Hidden Icons Show hidden icons",
        &names
    ));
    assert!(is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.NormalButton",
        "  Tampilkan ikon tersembunyi  ",
        &names
    ));
    assert!(is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.NormalButton",
        "Versteckte Symbole einblenden",
        &names
    ));
    assert!(is_tray_chevron_uia_element(
        "",
        "SystemTray.ChevronIconView",
        "",
        &names
    ));
    assert!(is_tray_chevron_uia_element(
        "NotificationChevron",
        "Button",
        "",
        &names
    ));

    // Non-chevron tray icons must never match
    assert!(!is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.NormalButton",
        "Touch Keyboard",
        &names
    ));
    assert!(!is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.AccentButton",
        "Network ExampleWiFi\nInternet access",
        &names
    ));
    assert!(!is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.OmniButtonCenter",
        "Volume Speakers: 50%",
        &names
    ));
    assert!(!is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.AccentButton",
        "Power Battery status: 80% remaining",
        &names
    ));
    assert!(!is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.OmniButtonLeft",
        "Clock 12:00 PM\n1/1/2026",
        &names
    ));
    assert!(!is_tray_chevron_uia_element(
        "SystemTrayIcon",
        "SystemTray.ShowDesktopButton",
        "Show Desktop",
        &names
    ));
}

#[test]
fn test_is_touch_keyboard_uia_element() {
    let names = vec!["touch keyboard".to_string(), "keyboard sentuh".to_string()];
    assert!(is_touch_keyboard_uia_element(
        "SystemTrayIcon",
        "SystemTray.NormalButton",
        "Touch Keyboard",
        &names
    ));
    assert!(is_touch_keyboard_uia_element(
        "SystemTrayIcon",
        "SystemTray.NormalButton",
        "  Keyboard Sentuh  ",
        &names
    ));
    assert!(is_touch_keyboard_uia_element(
        "SystemTrayIcon",
        "SystemTray.NormalButton",
        "Touch Keyboard Show",
        &names
    ));

    // Chevron and unrelated tray icons must never match
    assert!(!is_touch_keyboard_uia_element(
        "SystemTrayIcon",
        "SystemTray.NormalButton",
        "Show Hidden Icons Hide",
        &names
    ));
    assert!(!is_touch_keyboard_uia_element(
        "NotificationChevron",
        "Button",
        "Touch Keyboard",
        &names
    ));
    assert!(!is_touch_keyboard_uia_element(
        "",
        "SystemTray.ChevronIconView",
        "Touch Keyboard",
        &names
    ));
    assert!(!is_touch_keyboard_uia_element(
        "SystemTrayIcon",
        "SystemTray.AccentButton",
        "Network ExampleWiFi\nInternet access",
        &names
    ));
    assert!(!is_touch_keyboard_uia_element(
        "SystemTrayIcon",
        "SystemTray.OmniButtonCenter",
        "Volume Speakers: 50%",
        &names
    ));
    assert!(!is_touch_keyboard_uia_element(
        "SystemTrayIcon",
        "SystemTray.OmniButtonLeft",
        "Clock 12:00 PM\n1/1/2026",
        &names
    ));
}

#[test]
fn test_is_window_obstructing_dock() {
    let mon = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let trigger_y = 1080 - 64;

    // Maximized window reaching bottom trigger band
    assert!(is_window_obstructing_dock(
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        },
        mon,
        trigger_y,
        true
    ));
    // Borderless fullscreen
    assert!(is_window_obstructing_dock(mon, mon, trigger_y, false));
    // Wide window covering bottom band without IsZoomed
    assert!(is_window_obstructing_dock(
        RECT {
            left: 40,
            top: 80,
            right: 1880,
            bottom: 1030,
        },
        mon,
        trigger_y,
        false
    ));
    // Small centered windowed app
    assert!(!is_window_obstructing_dock(
        RECT {
            left: 300,
            top: 150,
            right: 1400,
            bottom: 900,
        },
        mon,
        trigger_y,
        false
    ));
    // Fullscreen window on a different monitor
    assert!(!is_window_obstructing_dock(
        RECT {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080,
        },
        mon,
        trigger_y,
        true
    ));
}

#[test]
fn test_is_shell_framed_small_icon_and_crop() {
    let size = 256usize;
    // 1. Explorer-framed 48x48 icon: 2px outer dark frame + 1px inner light rim + moat + 48x48 center
    let mut framed = vec![0u32; size * size];
    for y in 0..size {
        for x in 0..size {
            let d_edge = x.min(y).min(size - 1 - x).min(size - 1 - y);
            if d_edge <= 1 {
                framed[y * size + x] = 0x2600_0000;
            } else if d_edge == 2 {
                framed[y * size + x] = 0x4DFF_FFFF;
            } else if (104..152).contains(&x) && (104..152).contains(&y) {
                framed[y * size + x] = 0xFF10_C080;
            }
        }
    }
    assert!(is_shell_framed_small_icon(&framed, size, size));
    let cropped = crop_inner_icon_square(&framed, size, size).expect("expected cropped icon");
    assert_eq!(cropped.width, cropped.height);
    assert!(cropped.width >= 52 && cropped.width <= 60);
    // Outer border of cropped result must be transparent (frame stripped)
    assert_eq!(cropped.pixels[0] >> 24, 0);
    assert_eq!(
        cropped.pixels[(cropped.height / 2) * cropped.width + (cropped.width / 2)],
        0xFF10_C080
    );

    // 2. Unbordered tiny icon (40x40 in top-left corner)
    let mut tiny = vec![0u32; size * size];
    for y in 0..40 {
        for x in 0..40 {
            tiny[y * size + x] = 0xFF33_66FF;
        }
    }
    assert!(is_shell_framed_small_icon(&tiny, size, size));

    // 3. Normal rounded tile (220x220 centered)
    let mut normal = vec![0u32; size * size];
    for y in 18..238 {
        for x in 18..238 {
            normal[y * size + x] = 0xFFFF_AA00;
        }
    }
    assert!(!is_shell_framed_small_icon(&normal, size, size));

    // 4. Full-bleed square tile (256x256)
    let full = vec![0xFF25_D366u32; size * size];
    assert!(!is_shell_framed_small_icon(&full, size, size));

    // 5. Clean 48x48 icon
    let clean48 = vec![0xFF11_2233u32; 48 * 48];
    assert!(!is_shell_framed_small_icon(&clean48, 48, 48));
}

#[test]
fn test_file_explorer_lnk_pin_matches_running_explorer() {
    let pinned = vec![PinnedDockApp {
        name: "File Explorer".to_string(),
        target_path: "Pins\\File Explorer.lnk".to_string(),
        resolved_exe: String::new(),
        args: String::new(),
        icon_path: "SysRoot\\explorer.exe".to_string(),
        icon_index: 0,
    }];
    let running = vec![RunningAppGroup {
        exe_key: "sysroot\\explorer.exe".to_string(),
        title: "Downloads".to_string(),
        exe_path: "SysRoot\\Explorer.EXE".to_string(),
        hwnds: vec![404],
        windows: vec![DockWindowEntry {
            hwnd: 404,
            title: "Downloads".to_string(),
            is_active: true,
            is_minimized: false,
        }],
        is_active: true,
        aumid: String::new(),
        is_pwa: false,
        has_pkg_aumid: false,
    }];

    let items = merge_pinned_and_running(&pinned, &running);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, DockItemKind::Pinned);
    assert_eq!(items[0].hwnds, vec![404]);
    assert!(items[0].is_focused);
}

#[test]
fn test_packaged_app_uses_appsfolder_icon_and_matches_pin() {
    let running = vec![RunningAppGroup {
        exe_key: "programfiles\\windowsapps\\samplevendor.photoviewer_1.0\\viewer.exe".to_string(),
        title: "vacation.png".to_string(),
        exe_path: "ProgramFiles\\WindowsApps\\SampleVendor.PhotoViewer_1.0\\Viewer.exe".to_string(),
        hwnds: vec![512],
        windows: vec![DockWindowEntry {
            hwnd: 512,
            title: "vacation.png".to_string(),
            is_active: false,
            is_minimized: false,
        }],
        is_active: false,
        aumid: "SampleVendor.PhotoViewer_12345!App".to_string(),
        is_pwa: false,
        has_pkg_aumid: true,
    }];

    // Unpinned: resolves icon_path to shell:AppsFolder\<AUMID>
    let unpinned_items = merge_pinned_and_running(&[], &running);
    assert_eq!(unpinned_items.len(), 1);
    assert_eq!(
        unpinned_items[0].icon_path,
        "shell:AppsFolder\\SampleVendor.PhotoViewer_12345!App"
    );
    assert_eq!(
        unpinned_items[0].icon_key,
        "run:appx:samplevendor.photoviewer_12345!app"
    );

    // Pinned: matches running window by exact AUMID even when title is a filename
    let pinned = vec![PinnedDockApp {
        name: "Photo Viewer".to_string(),
        target_path: "shell:AppsFolder\\SampleVendor.PhotoViewer_12345!App".to_string(),
        resolved_exe: String::new(),
        args: String::new(),
        icon_path: "shell:AppsFolder\\SampleVendor.PhotoViewer_12345!App".to_string(),
        icon_index: 0,
    }];
    let pinned_items = merge_pinned_and_running(&pinned, &running);
    assert_eq!(pinned_items.len(), 1);
    assert_eq!(pinned_items[0].kind, DockItemKind::Pinned);
    assert_eq!(pinned_items[0].hwnds, vec![512]);
}

#[test]
fn test_edge_msix_webapp_detected_as_pwa_and_matches_pin() {
    assert!(is_pwa_window(
        "www.example.com-1234abcd_xyz!App",
        "msedge",
        "Example Video"
    ));
    assert!(!is_pwa_window(
        "MSEdge.UserData.Profile1",
        "msedge",
        "Example Video"
    ));
    assert!(!is_pwa_window(
        "www.example.com-1234abcd_xyz!App",
        "msedge",
        "Example - Microsoft Edge"
    ));

    let running = vec![RunningAppGroup {
        exe_key: "programfiles\\browser\\msedge.exe".to_string(),
        title: "Example Video".to_string(),
        exe_path: "ProgramFiles\\Browser\\msedge.exe".to_string(),
        hwnds: vec![618],
        windows: vec![DockWindowEntry {
            hwnd: 618,
            title: "Example Video".to_string(),
            is_active: true,
            is_minimized: false,
        }],
        is_active: true,
        aumid: "www.example.com-1234abcd_xyz!App".to_string(),
        is_pwa: true,
        has_pkg_aumid: false,
    }];

    let unpinned = merge_pinned_and_running(&[], &running);
    assert_eq!(unpinned.len(), 1);
    assert_eq!(
        unpinned[0].icon_path,
        "shell:AppsFolder\\www.example.com-1234abcd_xyz!App"
    );
    assert_eq!(
        unpinned[0].icon_key,
        "run:pwa:www.example.com-1234abcd_xyz!app"
    );

    let pinned = vec![PinnedDockApp {
        name: "Example".to_string(),
        target_path: "shell:AppsFolder\\www.example.com-1234abcd_xyz!App".to_string(),
        resolved_exe: String::new(),
        args: String::new(),
        icon_path: "shell:AppsFolder\\www.example.com-1234abcd_xyz!App".to_string(),
        icon_index: 0,
    }];
    let merged = merge_pinned_and_running(&pinned, &running);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].kind, DockItemKind::Pinned);
    assert_eq!(merged[0].hwnds, vec![618]);
}

#[test]
fn test_add_pinned_app_from_running_allows_appsfolder() {
    let test_path = std::env::temp_dir().join("test_notdynamicisland_pin_appsfolder.json");
    let _ = fs::remove_file(&test_path);

    let mut cfg = DockConfig {
        config_path: test_path.clone(),
        ..Default::default()
    };

    let target = "shell:AppsFolder\\SampleVendor.PhotoViewer_12345!App";
    assert!(cfg.add_pinned_app_from_running(target, "Photo Viewer"));
    assert_eq!(cfg.pinned_apps.len(), 1);
    assert_eq!(cfg.pinned_apps[0].name, "Photo Viewer");
    assert_eq!(cfg.pinned_apps[0].target_path, target);
    assert_eq!(cfg.pinned_apps[0].icon_path, target);

    // Second identical pin must be deduplicated
    assert!(!cfg.add_pinned_app_from_running(target, "Photo Viewer"));
    assert_eq!(cfg.pinned_apps.len(), 1);

    let _ = fs::remove_file(&test_path);
}
