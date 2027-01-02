//! Assistant intent handlers, monitor geometry/relocation, and Dock runtime sync.
use super::*;

pub(super) fn extract_todo_intent(_lower: &str, original: &str) -> Option<String> {
    let mut rest = original.trim();
    for polite in ["tolong ", "bisa ", "coba ", "minta tolong "] {
        if let Some(after) = platform::win32::strip_prefix_ascii_ci(rest, polite) {
            rest = after;
        }
    }

    let prefixes = [
        "tambahin to-do list ",
        "tambah to-do list ",
        "tambahin todo list ",
        "tambah todo list ",
        "tambahin to-do ",
        "tambah to-do ",
        "tambahin todo ",
        "tambah todo ",
        "tambahin tugas ",
        "tambah tugas ",
        "catat to-do ",
        "catat todo ",
        "catat tugas ",
        "catat: ",
        "ingetin saya untuk ",
        "ingetin saya ",
        "ingatkan saya untuk ",
        "ingatkan saya ",
        "ingetin ",
        "ingatkan ",
        "add todo ",
        "add task ",
        "todo: ",
        "todo ",
        "to-do ",
    ];

    for prefix in prefixes {
        if let Some(after) = platform::win32::strip_prefix_ascii_ci(rest, prefix) {
            let mut task_slice = after.trim();
            for suffix in [" dong", " ya", " yaa", " pls", " please"] {
                if let Some(before) = platform::win32::strip_suffix_ascii_ci(task_slice, suffix) {
                    task_slice = before.trim();
                }
            }
            if !task_slice.is_empty() {
                let mut chars = task_slice.chars();
                let capitalized = match chars.next() {
                    None => String::new(),
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                };
                return Some(capitalized);
            }
        }
    }
    None
}

pub(super) fn extract_timer_intent(lower: &str) -> Option<u32> {
    if !lower.contains("timer") && !lower.contains("fokus") && !lower.contains("pomodoro") {
        return None;
    }
    let is_command = lower.starts_with("timer")
        || lower.contains("pasang")
        || lower.contains("setel")
        || lower.contains("set ")
        || lower.contains("bikin")
        || lower.contains("buat")
        || lower.contains("mulai")
        || lower.contains("nyalakan");

    if !is_command {
        return None;
    }

    let words: Vec<&str> = lower.split_whitespace().collect();
    for w in words {
        let clean: String = w.chars().filter(|c| c.is_ascii_digit()).collect();
        if let Ok(num) = clean.parse::<u32>() {
            if (1..=180).contains(&num) {
                return Some(num);
            }
        }
    }
    None
}

pub(super) fn copy_shelf_item_to_clipboard(
    item: &system::shelf::ShelfItem,
    state: &mut IslandState,
) {
    match &item.kind {
        system::shelf::ShelfItemKind::File(path) => {
            if system::shelf::is_image_file(path) {
                system::shelf::copy_image_file_to_clipboard(path);
                state.show_banner(
                    "Shelf".to_string(),
                    "Image Copied to Clipboard".to_string(),
                    item.name.clone(),
                );
            } else {
                system::shelf::copy_file_to_clipboard_hdrop(path);
                state.show_banner(
                    "Shelf".to_string(),
                    "File Copied to Clipboard".to_string(),
                    item.name.clone(),
                );
            }
        }
        system::shelf::ShelfItemKind::Text(text) => {
            system::shelf::copy_text_to_clipboard(text);
            state.show_banner(
                "Shelf".to_string(),
                "Text Copied to Clipboard".to_string(),
                item.name.clone(),
            );
        }
    }
}

pub(super) fn commit_weather_city_input(hwnd: HWND, app: &mut App) {
    let raw = app.island_state.weather_city_input.text.trim().to_string();
    if system::weather::is_auto_location_keyword(&raw) {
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
        return;
    }

    match system::weather::validate_city_query(&raw) {
        Ok(cleaned) => {
            app.island_state.weather_city_error = None;
            if let Some(wm) = &app.weather_manager {
                app.island_state.weather_city_searching = true;
                wm.pin_manual_location_async(&cleaned, hwnd);
            } else {
                app.island_state.weather_city_error =
                    Some("Weather service unavailable".to_string());
            }
        }
        Err(msg) => {
            app.island_state.weather_city_error = Some(msg.to_string());
        }
    }
}

pub(super) fn handle_assistant_local_command(prompt: &str, hwnd: HWND, app: &mut App) -> bool {
    handle_assistant_local_command_inner(prompt, hwnd, app)
}

fn handle_assistant_local_command_inner(prompt: &str, hwnd: HWND, app: &mut App) -> bool {
    let lower = prompt.trim().to_lowercase();
    if lower == "clear" || lower == "bersihkan" || lower == "hapus chat" {
        app.island_state.assistant.clear();
        return true;
    }

    // Music player browser/app mode configuration (e.g. "set musik edge app", "set music default")
    if let Some(mode) = system::music::extract_music_player_config_intent(prompt) {
        let saved = system::music::save_music_browser_mode(&mode);
        if saved {
            let reply = match &mode {
                system::music::MusicBrowserMode::Default => {
                    "Music player reset to system default browser.".to_string()
                }
                system::music::MusicBrowserMode::Browser { app_mode: true, .. } => format!(
                    "Music player set to {} (single window, no tab clutter).",
                    mode.display_label()
                ),
                system::music::MusicBrowserMode::Browser {
                    app_mode: false, ..
                } => format!("Music player set to {}.", mode.display_label()),
            };
            app.island_state.assistant.set_action_done(reply, 5);
        } else {
            app.island_state.assistant.set_action_error(
                "[!] Failed to save music player configuration.".to_string(),
                6,
            );
        }
        return true;
    }

    // Music playback command (YouTube Music / YouTube auto-play, or Spotify search).
    // Checked BEFORE app_launcher so "lagu" / "music" does not open Explorer's Music folder.
    if let Some(req) = system::music::extract_play_music_intent(prompt) {
        let status_label = match req.platform {
            system::music::MusicPlatform::Spotify => {
                format!("Opening \"{}\" on Spotify", req.query)
            }
            _ => format!(
                "Searching \"{}\" on {}",
                req.query,
                req.platform.display_name()
            ),
        };
        app.island_state.assistant.set_thinking_status(status_label);
        system::music::play_music_async(req, Some(hwnd));
        return true;
    }

    // Fast 0ms offline Windows automation with smart typo & alias tolerance
    if let Some(intent) = system::app_launcher::extract_launch_intent(prompt) {
        match intent {
            system::app_launcher::AppLaunchIntent::OpenApp {
                name,
                friendly_name,
            } => {
                system::app_launcher::launch_or_activate_app_async(name);
                app.island_state
                    .assistant
                    .set_action_done(format!("Opened {}.", friendly_name), 5);
                return true;
            }
            system::app_launcher::AppLaunchIntent::OpenBrowserProfile { browser, profile } => {
                system::app_launcher::launch_browser_profile_async(
                    browser.clone(),
                    profile.clone(),
                );
                app.island_state
                    .assistant
                    .set_action_done(format!("Opened {} (Profile: \"{}\").", browser, profile), 5);
                return true;
            }
            system::app_launcher::AppLaunchIntent::OpenExplorer { path } => {
                let resolved = system::app_launcher::resolve_folder_path(&path);
                if resolved.exists() {
                    let friendly = match path.to_lowercase().as_str() {
                        "downloads" | "download" | "unduhan" => "Downloads".to_string(),
                        "documents" | "dokumen" => "Documents".to_string(),
                        "desktop" => "Desktop".to_string(),
                        "pictures" | "gambar" => "Pictures".to_string(),
                        "videos" | "video" => "Videos".to_string(),
                        "music" | "musik" => "Music".to_string(),
                        "screenshots" | "screenshot" | "tangkapan layar" => {
                            "Screenshots".to_string()
                        }
                        _ => resolved
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| path.clone()),
                    };
                    system::app_launcher::open_explorer_path_async(
                        resolved.to_string_lossy().to_string(),
                    );
                    app.island_state.assistant.set_action_done(
                        format!("Opened {} folder in File Explorer.", friendly),
                        5,
                    );
                } else {
                    app.island_state.assistant.set_action_error(
                        format!("[!] Folder \"{}\" was not found on this PC.", path),
                        6,
                    );
                }
                return true;
            }
            system::app_launcher::AppLaunchIntent::CreateNewFile { folder, filename } => {
                match system::app_launcher::create_and_open_new_text_file(&folder, Some(&filename))
                {
                    Ok(p) => {
                        app.island_state.assistant.set_action_done(
                            format!("Created and opened file in Notepad:\n\"{}\"", p.display()),
                            5,
                        );
                    }
                    Err(e) => {
                        app.island_state
                            .assistant
                            .set_action_error(format!("[!] Failed to create file: {}", e), 6);
                    }
                }
                return true;
            }
            system::app_launcher::AppLaunchIntent::LockWorkstation => {
                system::app_launcher::lock_workstation();
                app.island_state
                    .assistant
                    .set_action_done("Windows workstation locked.".to_string(), 5);
                return true;
            }
        }
    }

    // Quick Dock Toggle Commands (English & Indonesian)
    if matches!(
        lower.as_str(),
        "show dock"
            | "enable dock"
            | "open dock"
            | "tampilkan dock"
            | "nyalakan dock"
            | "buka dock"
    ) {
        if !app.dock_config.enabled {
            app.dock_config.enabled = true;
            app.dock_config.ensure_default_pins_if_needed();
            app.dock_config.save();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WM_APP_DOCK_SHELL_SYNC,
                    WPARAM(1),
                    LPARAM(0),
                );
            }
        }
        app.island_state
            .assistant
            .set_action_done("Bottom Dock enabled.".to_string(), 5);
        return true;
    }
    if matches!(
        lower.as_str(),
        "hide dock"
            | "disable dock"
            | "close dock"
            | "sembunyikan dock"
            | "matikan dock"
            | "tutup dock"
    ) {
        if app.dock_config.enabled {
            app.dock_config.enabled = false;
            app.dock_config.save();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WM_APP_DOCK_SHELL_SYNC,
                    WPARAM(1),
                    LPARAM(0),
                );
            }
        }
        app.island_state
            .assistant
            .set_action_done("Bottom Dock hidden.".to_string(), 5);
        return true;
    }
    if lower == "toggle dock" {
        let next = !app.dock_config.enabled;
        app.dock_config.enabled = next;
        if next {
            app.dock_config.ensure_default_pins_if_needed();
        }
        app.dock_config.save();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_APP_DOCK_SHELL_SYNC,
                WPARAM(1),
                LPARAM(0),
            );
        }
        app.island_state.assistant.set_action_done(
            if next {
                "Bottom Dock enabled.".to_string()
            } else {
                "Bottom Dock hidden.".to_string()
            },
            5,
        );
        return true;
    }

    // Screenshot / Snip
    if lower == "snip"
        || lower == "screenshot"
        || lower.contains("screenshot")
        || lower.contains("tangkapan layar")
        || lower.starts_with("ambil ss")
        || lower.starts_with("buka snip")
    {
        system::snip::trigger_screen_snip();
        app.island_state
            .assistant
            .set_action_done("Snipping Tool opened.".to_string(), 5);
        return true;
    }

    // Microphone / Mute
    if lower == "mute"
        || lower == "mic"
        || lower == "unmute"
        || lower.contains("matiin mic")
        || lower.contains("matikan mic")
        || lower.contains("matikan mikrofon")
        || lower.contains("buka mic")
        || lower.contains("nyalakan mic")
        || lower.contains("mute mikrofon")
    {
        if let Some(muted) = system::privacy::toggle_default_mic_mute() {
            app.island_state.privacy.mic_muted = muted;
            let status = if muted { "Muted" } else { "Unmuted" };
            app.island_state
                .assistant
                .set_action_done(format!("Microphone {}", status), 5);
            return true;
        }
    }

    // Natural To-Do Intent
    if let Some(task) = extract_todo_intent(&lower, prompt) {
        if !task.is_empty() {
            app.island_state.todo.add(task.clone());
            app.island_state
                .assistant
                .set_action_done(format!("Task added to To-Do List:\n\"{}\"", task), 5);
            return true;
        }
    }

    // Natural Timer Intent
    if let Some(mins) = extract_timer_intent(&lower) {
        let clamped = mins.clamp(1, 180);
        app.island_state.focus_timer.set_duration_mins(clamped);
        if !app.island_state.focus_timer.is_running {
            app.island_state.focus_timer.toggle();
        }
        app.island_state
            .assistant
            .set_action_done(format!("Focus Timer started for {} min.", clamped), 5);
        return true;
    }

    // Weather Location Pin / Auto Reset
    let trimmed_prompt = prompt.trim();
    if lower == "lokasi auto"
        || lower == "reset lokasi"
        || lower == "lokasi otomatis"
        || lower == "auto lokasi"
        || lower == "weather auto"
    {
        if let Some(wm) = &app.weather_manager {
            wm.clear_manual_location();
        }
        app.island_state.show_banner(
            "Weather".to_string(),
            "Auto Location Enabled".to_string(),
            "Detecting weather for current location...".to_string(),
        );
        app.island_state.assistant.set_action_done(
            "Weather location reset to automatic detection.".to_string(),
            5,
        );
        return true;
    }
    for prefix in [
        "set lokasi ",
        "ganti lokasi ",
        "ubah lokasi ",
        "pin lokasi ",
        "lokasi cuaca ",
        "set city ",
        "weather city ",
    ] {
        if trimmed_prompt
            .get(..prefix.len())
            .map(|s| s.eq_ignore_ascii_case(prefix))
            .unwrap_or(false)
        {
            let target = trimmed_prompt[prefix.len()..].trim();
            if !target.is_empty() {
                if system::weather::is_auto_location_keyword(target) {
                    if let Some(wm) = &app.weather_manager {
                        wm.clear_manual_location();
                    }
                    app.island_state.show_banner(
                        "Weather".to_string(),
                        "Auto Location Enabled".to_string(),
                        "Detecting weather for current location...".to_string(),
                    );
                    app.island_state.assistant.set_action_done(
                        "Weather location reset to automatic detection.".to_string(),
                        5,
                    );
                } else {
                    if let Some(wm) = &app.weather_manager {
                        wm.set_manual_location(target);
                    }
                    app.island_state.show_banner(
                        "Weather".to_string(),
                        "Location Pinned".to_string(),
                        format!("Fetching weather for {}...", target),
                    );
                    app.island_state.assistant.set_action_done(
                        format!("Weather location set to {} and refreshing.", target),
                        5,
                    );
                }
                return true;
            }
        }
    }

    // Weather
    if lower == "weather"
        || lower == "cuaca"
        || lower.contains("cek cuaca")
        || lower.contains("cuaca hari ini")
        || lower.contains("suhu hari ini")
        || lower.starts_with("info cuaca")
    {
        if let Some(wm) = &app.weather_manager {
            wm.trigger_refresh();
        }
        let temp = app.island_state.weather.temperature.round() as i32;
        let cond = app.island_state.weather.condition_text();
        let city = &app.island_state.weather.city;
        app.island_state.assistant.set_action_done(
            format!("Current weather: {}°C, {} in {}.", temp, cond, city),
            0,
        );
        return true;
    }

    false
}

pub(super) fn process_assistant_actions(response: &str, app: &mut App) -> String {
    let mut clean_text = response.to_string();

    // 1. [ACTION:TODO:...]
    if let Some(start) = clean_text.find("[ACTION:TODO:") {
        if let Some(end) = clean_text[start..].find(']') {
            let task = clean_text[start + 13..start + end].trim().to_string();
            if !task.is_empty() {
                app.island_state.todo.add(task.clone());
                app.island_state.show_banner(
                    "To-Do List".to_string(),
                    "Task Added".to_string(),
                    task,
                );
            }
            clean_text.replace_range(start..start + end + 1, "");
        }
    }

    // 2. [ACTION:TIMER:...]
    if let Some(start) = clean_text.find("[ACTION:TIMER:") {
        if let Some(end) = clean_text[start..].find(']') {
            let mins_str = clean_text[start + 14..start + end].trim();
            if let Ok(mins) = mins_str.parse::<u32>() {
                let clamped = mins.clamp(1, 180);
                app.island_state.focus_timer.set_duration_mins(clamped);
                if !app.island_state.focus_timer.is_running {
                    app.island_state.focus_timer.toggle();
                }
                app.island_state.show_banner(
                    "Focus Timer".to_string(),
                    "Timer Started".to_string(),
                    format!("{} min", clamped),
                );
            }
            clean_text.replace_range(start..start + end + 1, "");
        }
    }

    // 3. [ACTION:SNIP]
    if let Some(start) = clean_text.find("[ACTION:SNIP]") {
        system::snip::trigger_screen_snip();
        clean_text.replace_range(start..start + 13, "");
    }

    // 4. [ACTION:MUTE]
    if let Some(start) = clean_text.find("[ACTION:MUTE]") {
        if let Some(muted) = system::privacy::toggle_default_mic_mute() {
            app.island_state.privacy.mic_muted = muted;
        }
        clean_text.replace_range(start..start + 13, "");
    }

    // 4b. [ACTION:WEATHER_CITY:city_or_auto]
    if let Some(start) = clean_text.find("[ACTION:WEATHER_CITY:") {
        if let Some(end) = clean_text[start..].find(']') {
            let target = clean_text[start + 21..start + end].trim().to_string();
            if !target.is_empty() {
                if let Some(wm) = &app.weather_manager {
                    if system::weather::is_auto_location_keyword(&target) {
                        wm.clear_manual_location();
                    } else {
                        wm.set_manual_location(&target);
                    }
                }
            }
            clean_text.replace_range(start..start + end + 1, "");
        }
    }

    // 5. [ACTION:WEATHER]
    if let Some(start) = clean_text.find("[ACTION:WEATHER]") {
        if let Some(wm) = &app.weather_manager {
            wm.trigger_refresh();
        }
        clean_text.replace_range(start..start + 16, "");
    }

    // 6. [ACTION:OPEN:app_name]
    if let Some(start) = clean_text.find("[ACTION:OPEN:") {
        if let Some(end) = clean_text[start..].find(']') {
            let target = clean_text[start + 13..start + end].trim().to_string();
            if !target.is_empty() {
                let p = std::path::PathBuf::from(&target);
                if p.exists() || target.contains(":\\") || target.contains(":/") {
                    system::app_launcher::open_explorer_path_async(target);
                } else {
                    system::app_launcher::launch_or_activate_app_async(target);
                }
            }
            clean_text.replace_range(start..start + end + 1, "");
        }
    }

    // 7. [ACTION:BROWSER:browser:profile]
    if let Some(start) = clean_text.find("[ACTION:BROWSER:") {
        if let Some(end) = clean_text[start..].find(']') {
            let inner = clean_text[start + 16..start + end].trim();
            if let Some((browser, profile)) = inner.split_once(':') {
                system::app_launcher::launch_browser_profile_async(
                    browser.trim().to_string(),
                    profile.trim().to_string(),
                );
            } else {
                system::app_launcher::launch_browser_profile_async(
                    "brave".to_string(),
                    inner.to_string(),
                );
            }
            clean_text.replace_range(start..start + end + 1, "");
        }
    }

    // 8. [ACTION:EXPLORER:folder_or_path]
    if let Some(start) = clean_text.find("[ACTION:EXPLORER:") {
        if let Some(end) = clean_text[start..].find(']') {
            let path = clean_text[start + 17..start + end].trim().to_string();
            if !path.is_empty() {
                system::app_launcher::open_explorer_path_async(path);
            }
            clean_text.replace_range(start..start + end + 1, "");
        }
    }

    // 9. [ACTION:FILE_NEW:folder:filename]
    if let Some(start) = clean_text.find("[ACTION:FILE_NEW:") {
        if let Some(end) = clean_text[start..].find(']') {
            let inner = clean_text[start + 17..start + end].trim();
            let (folder, filename) = if let Some((f, n)) = inner.split_once(':') {
                (f.trim(), Some(n.trim()))
            } else {
                (inner, None)
            };
            let _ = system::app_launcher::create_and_open_new_text_file(folder, filename);
            clean_text.replace_range(start..start + end + 1, "");
        }
    }

    // 10. [ACTION:MUSIC_PLAYER:mode]
    if let Some(start) = clean_text.find("[ACTION:MUSIC_PLAYER:") {
        if let Some(end) = clean_text[start..].find(']') {
            let raw_mode = clean_text[start + 21..start + end].trim();
            if let Some(mode) = system::music::MusicBrowserMode::parse_config(raw_mode) {
                let _ = system::music::save_music_browser_mode(&mode);
            }
            clean_text.replace_range(start..start + end + 1, "");
        }
    }

    // 11. [ACTION:PLAY_MUSIC:query] or [ACTION:PLAY_MUSIC:query:platform]
    if let Some(start) = clean_text.find("[ACTION:PLAY_MUSIC:") {
        if let Some(end) = clean_text[start..].find(']') {
            let payload = clean_text[start + 19..start + end].trim();
            if let Some(req) = system::music::parse_action_play_music(payload) {
                system::music::play_music_async(req, None);
            }
            clean_text.replace_range(start..start + end + 1, "");
        }
    }

    // 12. [ACTION:LOCK] or [ACTION:SYSTEM:LOCK]
    if let Some(start) = clean_text
        .find("[ACTION:SYSTEM:LOCK]")
        .or_else(|| clean_text.find("[ACTION:LOCK]"))
    {
        let tag_len = if clean_text[start..].starts_with("[ACTION:SYSTEM:LOCK]") {
            20
        } else {
            13
        };
        system::app_launcher::lock_workstation();
        clean_text.replace_range(start..start + tag_len, "");
    }

    clean_text.trim().to_string()
}

/// Brings the application corresponding to `app_name` to the foreground (e.g. WhatsApp, Antigravity, Spotify).
/// This runs asynchronously on a background worker thread to completely decouple from the UI thread,
/// preventing any re-entrant mutex deadlocks or Win32 message stalls.
pub fn activate_application(app_name: &str) {
    system::app_launcher::launch_or_activate_app(app_name);
}

#[inline]
pub(super) fn island_phys_dims(scale: f32) -> (usize, usize) {
    let s = scale.clamp(0.75, 3.0);
    (
        ((CANVAS_W as f32) * s).round().max(1.0) as usize,
        ((CANVAS_H as f32) * s).round().max(1.0) as usize,
    )
}

#[inline]
pub(super) fn dock_phys_dims(mon: &system::MonitorInfo, scale: f32) -> (usize, usize) {
    let s = scale.clamp(0.75, 3.0);
    let mon_w = (mon.rect.right - mon.rect.left).max(320) as usize;
    let w = (((ui::DOCK_CANVAS_W as f32) * s).round().max(1.0) as usize).min(mon_w);
    let h = ((ui::DOCK_CANVAS_H as f32) * s).round().max(1.0) as usize;
    (w, h)
}

#[inline]
pub(super) fn tray_phys_dims(scale: f32) -> (usize, usize) {
    let s = scale.clamp(0.75, 3.0);
    (
        ((ui::TRAY_CANVAS_W as f32) * s).round().max(1.0) as usize,
        ((ui::TRAY_CANVAS_H as f32) * s).round().max(1.0) as usize,
    )
}

#[inline]
pub(super) fn compute_island_origin(mon: &system::MonitorInfo, phys_w: usize) -> (i32, i32) {
    let mon_w = mon.rect.right - mon.rect.left;
    let x = mon.rect.left + (mon_w - phys_w as i32) / 2;
    let y = mon.rect.top;
    (x, y)
}

#[inline]
pub(super) fn compute_dock_origin(
    mon: &system::MonitorInfo,
    phys_w: usize,
    phys_h: usize,
) -> (i32, i32) {
    let mon_w = mon.rect.right - mon.rect.left;
    let x = mon.rect.left + (mon_w - phys_w as i32) / 2;
    let y = mon.rect.bottom - phys_h as i32;
    (x, y)
}

#[inline]
pub(super) fn compute_tray_origin(
    mon: &system::MonitorInfo,
    phys_w: usize,
    phys_h: usize,
) -> (i32, i32) {
    let x = mon.rect.right - phys_w as i32;
    let y = mon.rect.bottom - phys_h as i32;
    (x, y)
}

pub(super) fn relocate_and_scale_island(hwnd: HWND, mon: &system::MonitorInfo) {
    let mut swp_target: Option<(i32, i32, i32, i32)> = None;
    let mut moved_or_resized = false;

    APP.with(|__cell| {
        if let Ok(mut lock) = __cell.try_borrow_mut() {
            if let Some(app) = lock.as_mut() {
                let scale = system::display::effective_scale_for_monitor(mon, app.ui_scale_pref);
                let (phys_w, phys_h) = island_phys_dims(scale);
                let (target_x, target_y) = compute_island_origin(mon, phys_w);

                let pos_changed = app.window.win_x != target_x || app.window.win_y != target_y;
                let size_changed = app.window.width != phys_w
                    || app.window.height != phys_h
                    || (app.dpi_scale - scale).abs() > 0.01;

                if pos_changed || size_changed {
                    app.window.win_x = target_x;
                    app.window.win_y = target_y;
                    if size_changed {
                        app.window.resize_buffers(phys_w, phys_h, scale);
                        app.pixel_buffer
                            .resize_with_phys_and_scale(phys_w, phys_h, scale);
                        app.backdrop.resize_scaled(phys_w, phys_h, scale);
                        app.prev_island_clear_rect = None;
                    }
                    app.dpi_scale = scale;
                    ISLAND_DPI_SCALE_X100.store((scale * 100.0).round() as u32, Ordering::Relaxed);
                    swp_target = Some((target_x, target_y, phys_w as i32, phys_h as i32));
                    moved_or_resized = true;
                }
            }
        }
    });

    if let Some((tx, ty, tw, th)) = swp_target {
        unsafe {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, tx, ty, tw, th, SWP_NOACTIVATE);
        }
    }

    if moved_or_resized {
        APP.with(|__cell| {
            if let Ok(mut lock) = __cell.try_borrow_mut() {
                if let Some(app) = lock.as_mut() {
                    refresh_monitor_hz(hwnd, app);
                    capture_backdrop_for_mode(app);
                    wake_animation(hwnd, app);
                }
            }
        });
    }
}

pub(super) fn relocate_dock_for_monitor(island_hwnd: HWND, mon: &system::MonitorInfo) {
    let mut dock_move: Option<(HWND, i32, i32, i32, i32)> = None;
    let mut tray_move: Option<(HWND, i32, i32, i32, i32)> = None;

    APP.with(|__cell| {
        if let Ok(mut lock) = __cell.try_borrow_mut() {
            if let Some(app) = lock.as_mut() {
                let target_scale =
                    system::display::effective_scale_for_monitor(mon, app.ui_scale_pref);
                let (dw, dh) = dock_phys_dims(mon, target_scale);
                let (target_dx, target_dy) = compute_dock_origin(mon, dw, dh);
                let (tw, th) = tray_phys_dims(target_scale);
                let (target_tx, target_ty) = compute_tray_origin(mon, tw, th);

                let mut moved_any = false;
                if let Some(dock) = app.dock.as_mut() {
                    dock.last_mon_rect = mon.rect;
                    dock.last_work_rect = mon.work_rect;
                    let pos_changed =
                        dock.window.win_x != target_dx || dock.window.win_y != target_dy;
                    let size_changed = dock.window.width != dw
                        || dock.window.height != dh
                        || (dock.dpi_scale - target_scale).abs() > 0.01;
                    if pos_changed || size_changed {
                        dock.window.win_x = target_dx;
                        dock.window.win_y = target_dy;
                        if size_changed {
                            dock.window.resize_buffers(dw, dh, target_scale);
                            dock.pixel_buffer
                                .resize_with_phys_and_scale(dw, dh, target_scale);
                            dock.ui.resize_backdrop(dw, dh, target_scale);
                        }
                        dock.dpi_scale = target_scale;
                        DOCK_DPI_SCALE_X100
                            .store((target_scale * 100.0).round() as u32, Ordering::Relaxed);
                        dock.ui.invalidate_luminance_cache();
                        dock.dirty = true;
                        dock_move =
                            Some((dock.window.hwnd, target_dx, target_dy, dw as i32, dh as i32));
                        moved_any = true;
                    }
                }
                if let Some(tray) = app.tray.as_mut() {
                    tray.last_mon_rect = mon.rect;
                    tray.last_work_rect = mon.work_rect;
                    let pos_changed =
                        tray.window.win_x != target_tx || tray.window.win_y != target_ty;
                    let size_changed = tray.window.width != tw
                        || tray.window.height != th
                        || (tray.dpi_scale - target_scale).abs() > 0.01;
                    if pos_changed || size_changed {
                        tray.window.win_x = target_tx;
                        tray.window.win_y = target_ty;
                        if size_changed {
                            tray.window.resize_buffers(tw, th, target_scale);
                            tray.pixel_buffer
                                .resize_with_phys_and_scale(tw, th, target_scale);
                            tray.ui.resize_backdrop(tw, th, target_scale);
                        }
                        tray.dpi_scale = target_scale;
                        TRAY_DPI_SCALE_X100
                            .store((target_scale * 100.0).round() as u32, Ordering::Relaxed);
                        tray.ui.invalidate_luminance_cache();
                        tray.dirty = true;
                        tray_move =
                            Some((tray.window.hwnd, target_tx, target_ty, tw as i32, th as i32));
                        moved_any = true;
                    }
                }
                if moved_any {
                    wake_dock_animation(island_hwnd, app);
                }
            }
        }
    });

    let mut d_hz_opt = None;
    if let Some((dhwnd, dx, dy, dw, dh)) = dock_move {
        unsafe {
            let _ = SetWindowPos(dhwnd, HWND_TOPMOST, dx, dy, dw, dh, SWP_NOACTIVATE);
        }
        d_hz_opt = Some(system::display::get_monitor_refresh_rate_for_window(dhwnd).max(60));
    }

    let mut t_hz_opt = None;
    if let Some((thwnd, tx, ty, tw, th)) = tray_move {
        unsafe {
            let _ = SetWindowPos(thwnd, HWND_TOPMOST, tx, ty, tw, th, SWP_NOACTIVATE);
        }
        t_hz_opt = Some(system::display::get_monitor_refresh_rate_for_window(thwnd).max(60));
    }

    if d_hz_opt.is_some() || t_hz_opt.is_some() {
        APP.with(|__cell| {
            if let Ok(mut lock) = __cell.try_borrow_mut() {
                if let Some(app) = lock.as_mut() {
                    if let (Some(dock), Some(d_hz)) = (app.dock.as_mut(), d_hz_opt) {
                        dock.monitor_hz = d_hz;
                    }
                    if let (Some(tray), Some(t_hz)) = (app.tray.as_mut(), t_hz_opt) {
                        tray.monitor_hz = t_hz;
                    }
                }
            }
        });
    }
}

pub(super) fn sync_dock_runtime(island_hwnd: HWND) {
    let mut cursor_pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut cursor_pt) };

    let mut dropped_dock: Option<DockRuntime> = None;
    let mut dropped_tray: Option<TrayRuntime> = None;
    let mut need_dock_create = false;
    let mut need_tray_create = false;
    let mut shared_gpu: Option<window::GpuSharedContext> = None;
    let mut icon_size = 42u32;
    let mut show_in_screenshots = true;
    let mut autohide_taskbar = false;
    let mut ui_scale_pref = system::display::UiScalePref::Auto;

    APP.with(|__cell| {
        if let Ok(mut lock) = __cell.try_borrow_mut() {
            if let Some(app) = lock.as_mut() {
                ui_scale_pref = app.ui_scale_pref;
                let enabled = app.dock_config.enabled;
                let show_tray = enabled && app.dock_config.show_system_tray;
                // Automatically hide all Windows taskbars (primary + secondary monitors) whenever Dock is shown
                autohide_taskbar = enabled;
                if enabled {
                    app.dock_config.ensure_default_pins_if_needed();
                    need_dock_create = app.dock.is_none();
                    need_tray_create = show_tray && app.tray.is_none();
                    if need_dock_create || need_tray_create {
                        shared_gpu = app.window.shared_gpu_compositor_context();
                        icon_size = app.dock_config.icon_size_px;
                        show_in_screenshots = app.dock_config.show_in_screenshots;
                    }
                } else if let Some(old) = app.dock.take() {
                    app.dock_switcher_pending = None;
                    app.dock_switcher_close_deadline = None;
                    dropped_dock = Some(old);
                }
                if !show_tray {
                    if let Some(old_tray) = app.tray.take() {
                        dropped_tray = Some(old_tray);
                    }
                }
            }
        }
    });

    if dropped_dock.is_some() {
        ui::dock_switcher::close();
        drop(dropped_dock);
        DOCK_HIT_MIN_X.store(0, Ordering::Relaxed);
        DOCK_HIT_MAX_X.store(0, Ordering::Relaxed);
        DOCK_HIT_MIN_Y.store(0, Ordering::Relaxed);
        DOCK_HIT_MAX_Y.store(0, Ordering::Relaxed);
        DOCK_TRACKING_MOUSE.store(false, Ordering::Relaxed);
    }
    if dropped_tray.is_some() {
        drop(dropped_tray);
        TRAY_HIT_MIN_X.store(0, Ordering::Relaxed);
        TRAY_HIT_MAX_X.store(0, Ordering::Relaxed);
        TRAY_HIT_MIN_Y.store(0, Ordering::Relaxed);
        TRAY_HIT_MAX_Y.store(0, Ordering::Relaxed);
        TRAY_TRACKING_MOUSE.store(false, Ordering::Relaxed);
    }

    // Apply or restore Windows Taskbar Auto-Hide OUTSIDE APP.lock()
    system::dock::set_windows_taskbar_autohide_async(autohide_taskbar);

    let fallback_mon = system::MonitorInfo {
        hmonitor: 0,
        index: 1,
        is_primary: true,
        rect: windows::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        work_rect: windows::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        },
        dpi: 96,
        name: "Display 1".to_string(),
    };

    let mon_opt = APP.with(|__cell| {
        if let Ok(mut lock) = __cell.try_borrow_mut() {
            lock.as_mut().map(|app| {
                app.display_manager.refresh();
                app.display_manager
                    .get_target_monitor(Some(cursor_pt))
                    .unwrap_or_else(|| fallback_mon.clone())
            })
        } else {
            None
        }
    });

    if need_dock_create || need_tray_create {
        let mon = mon_opt.unwrap_or(fallback_mon);
        let scale = system::display::effective_scale_for_monitor(&mon, ui_scale_pref);
        let make_gpu_mode = || match shared_gpu.as_ref() {
            Some(ctx) => GpuWindowMode::Shared(ctx),
            None => GpuWindowMode::GdiOnly,
        };

        let mut new_dock: Option<DockRuntime> = None;
        if need_dock_create {
            let (dw, dh) = dock_phys_dims(&mon, scale);
            let (dx, dy) = compute_dock_origin(&mon, dw, dh);
            if let Ok(win) = Win32LayeredWindow::create_with_scale(
                "NotDynamicIsland Dock",
                windows::core::w!("NotDynamicIsland_Dock_Class"),
                dock_window_proc,
                dx,
                dy,
                dw,
                dh,
                scale,
                false,
                make_gpu_mode(),
            ) {
                win.set_exclude_from_capture(!show_in_screenshots);
                let d_hz = system::display::get_monitor_refresh_rate_for_window(win.hwnd).max(60);
                let has_gpu = win.has_gpu_backdrop();
                DOCK_DPI_SCALE_X100.store((scale * 100.0).round() as u32, Ordering::Relaxed);
                new_dock = Some(DockRuntime {
                    window: win,
                    ui: ui::DockUiState::new_scaled(has_gpu, dw, dh, scale, icon_size),
                    pixel_buffer: PixelBuffer::new_with_phys_and_scale(dw, dh, scale),
                    dirty: true,
                    was_hidden: false,
                    last_mon_rect: mon.rect,
                    last_work_rect: mon.work_rect,
                    monitor_hz: d_hz,
                    dpi_scale: scale,
                });
            }
        }

        let mut new_tray: Option<TrayRuntime> = None;
        if need_tray_create {
            let (tw, th) = tray_phys_dims(scale);
            let (tx, ty) = compute_tray_origin(&mon, tw, th);
            if let Ok(win) = Win32LayeredWindow::create_with_scale(
                "NotDynamicIsland Tray",
                windows::core::w!("NotDynamicIsland_Tray_Class"),
                tray_window_proc,
                tx,
                ty,
                tw,
                th,
                scale,
                false,
                make_gpu_mode(),
            ) {
                win.set_exclude_from_capture(!show_in_screenshots);
                let t_hz = system::display::get_monitor_refresh_rate_for_window(win.hwnd).max(60);
                let has_gpu = win.has_gpu_backdrop();
                TRAY_DPI_SCALE_X100.store((scale * 100.0).round() as u32, Ordering::Relaxed);
                new_tray = Some(TrayRuntime {
                    window: win,
                    ui: ui::TrayUiState::new_scaled(has_gpu, tw, th, scale),
                    pixel_buffer: PixelBuffer::new_with_phys_and_scale(tw, th, scale),
                    dirty: true,
                    was_hidden: false,
                    last_mon_rect: mon.rect,
                    last_work_rect: mon.work_rect,
                    monitor_hz: t_hz,
                    dpi_scale: scale,
                });
            }
        }

        let mut attached_tray = false;
        APP.with(|__cell| {
            if let Ok(mut lock) = __cell.try_borrow_mut() {
                if let Some(app) = lock.as_mut() {
                    let mut attached = false;
                    if let Some(d) = new_dock {
                        if app.dock_config.enabled && app.dock.is_none() {
                            if d.window.has_gpu_backdrop() {
                                if app.dock_config.show_in_screenshots {
                                    app.host_backdrop_verify_at = Some(
                                        Instant::now() + std::time::Duration::from_millis(550),
                                    );
                                }
                            } else {
                                app.gdi_dock_recapture_at =
                                    Some(Instant::now() + std::time::Duration::from_millis(450));
                            }
                            app.dock = Some(d);
                            attached = true;
                        }
                    }
                    if let Some(t) = new_tray {
                        if app.dock_config.enabled
                            && app.dock_config.show_system_tray
                            && app.tray.is_none()
                        {
                            if !t.window.has_gpu_backdrop() {
                                app.gdi_dock_recapture_at =
                                    Some(Instant::now() + std::time::Duration::from_millis(450));
                            }
                            app.tray = Some(t);
                            attached = true;
                            attached_tray = true;
                        }
                    }
                    if attached {
                        app.dock_needs_item_sync = true;
                        wake_dock_animation(island_hwnd, app);
                    }
                }
            }
        });
        if attached_tray {
            system::dock::request_tray_hidden_icons_probe(island_hwnd, true);
        }
    } else if let Some(mon) = mon_opt {
        relocate_dock_for_monitor(island_hwnd, &mon);
    }
}
