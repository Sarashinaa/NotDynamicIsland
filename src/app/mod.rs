//! Application coordinator, UI-thread state, message loop, and Win32 window procedures.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use std::time::Instant;

use crate::{physics, platform, render, system, ui, window};

use physics::SpringRect;
use render::{
    AsyncLuminanceProbe, BackdropBlur, PixelBuffer, TextRenderer, WM_APP_LUMINANCE_READY,
};
use system::dock::WM_APP_DOCK_SHELL_SYNC;
use system::updater::{UpdateCardState, UpdateUiEvent};
use system::{
    AssistantManager, BrightnessListener, DisplayManager, DisplayTarget, KeyboardHook,
    MediaController, MediaVolumeController, NetworkConnectionKind, NetworkListener,
    NotificationListener, PowerListener, PrivacyListener, ScreenshotWatcher, UpdateManager,
    VolumeListener, WM_APP_ASSISTANT_REPLY, WM_APP_AUDIO_DEVICE_CHANGED, WM_APP_BRIGHTNESS_CHANGED,
    WM_APP_CALENDAR_UPDATED, WM_APP_CAPSLOCK_CHANGED, WM_APP_DISPLAY_CURSOR_MOVED,
    WM_APP_MEDIA_CHANGED, WM_APP_MEDIA_VOLUME_CHANGED, WM_APP_NETWORK_CHANGED,
    WM_APP_NETWORK_TOPOLOGY_CHANGED, WM_APP_NOTIFICATION_ARRIVED, WM_APP_POWER_CHANGED,
    WM_APP_PRIVACY_CHANGED, WM_APP_SHELF_ITEM_READY, WM_APP_TIME_TICK, WM_APP_TODO_UPDATED,
    WM_APP_TRAY_NETWORK_CHANGED, WM_APP_UPDATE_APPLY_QUIT, WM_APP_UPDATE_STATUS,
    WM_APP_VOLUME_CHANGED, WM_APP_WEATHER_PIN_RESULT, WM_APP_WEATHER_UPDATED, WeatherManager,
    WeatherPinOutcome, clear_transition_pending, trim_working_set, unpack_media_volume_message,
    update_display_hook,
};
use ui::{ClickAction, ClipboardKind, ExpandedPage, IslandMode, IslandState, LayoutManager, Rect};
use window::{
    BackdropClipShape, CANVAS_H, CANVAS_W, GpuWindowMode, TIMER_ANIMATION_ID, Win32LayeredWindow,
};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, GetClipboardData, IsClipboardFormatAvailable,
    OpenClipboard, RemoveClipboardFormatListener,
};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateMutexW, CreateWaitableTimerExW, INFINITE,
    SetWaitableTimer, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, DefWindowProcW, DestroyWindow, DispatchMessageW, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MOVESIZEEND, FindWindowW,
    GetCursorPos, GetWindowRect, GetWindowThreadProcessId, HTCLIENT, HTTRANSPARENT, HWND_BOTTOM,
    HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsZoomed, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, OBJID_WINDOW, PM_REMOVE, PeekMessageW, PostMessageW,
    PostQuitMessage, QS_ALLINPUT, RegisterShellHookWindow, RegisterWindowMessageW, SC_MINIMIZE,
    SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, WINDOWPOS,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CHAR, WM_DESTROY, WM_DROPFILES,
    WM_DWMCOLORIZATIONCOLORCHANGED, WM_DWMCOMPOSITIONCHANGED, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WM_PAINT, WM_POWERBROADCAST, WM_QUIT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSCOMMAND, WM_THEMECHANGED, WM_TIMER,
    WM_WINDOWPOSCHANGING, WaitMessage,
};

const WM_MBUTTONUP: u32 = 0x0208;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_MOUSEHWHEEL: u32 = 0x020E;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const WM_HOTKEY: u32 = 0x0312;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_MOUSEACTIVATE: u32 = 0x0021;
const WM_SETTINGCHANGE: u32 = 0x001A;
use crate::platform::messages::{WM_APP_BACKDROP_STATE_CHANGED, WM_APP_RELOCATE_SCALE};
const MA_NOACTIVATE: isize = 3;
const HOTKEY_AI_ASSISTANT_ID: i32 = 1001;

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBeep(uType: u32) -> windows::Win32::Foundation::BOOL;
}

#[repr(C)]
struct PowerBroadcastSetting {
    power_setting: windows::core::GUID,
    data_length: u32,
    data: [u8; 1],
}

struct DockRuntime {
    window: Win32LayeredWindow,
    ui: ui::DockUiState,
    pixel_buffer: PixelBuffer,
    dirty: bool,
    was_hidden: bool,
    last_mon_rect: windows::Win32::Foundation::RECT,
    last_work_rect: windows::Win32::Foundation::RECT,
    monitor_hz: u32,
    dpi_scale: f32,
}

struct TrayRuntime {
    window: Win32LayeredWindow,
    ui: ui::TrayUiState,
    pixel_buffer: PixelBuffer,
    dirty: bool,
    was_hidden: bool,
    last_mon_rect: windows::Win32::Foundation::RECT,
    last_work_rect: windows::Win32::Foundation::RECT,
    monitor_hz: u32,
    dpi_scale: f32,
}

pub(super) struct App {
    window: Win32LayeredWindow,
    springs: SpringRect,
    island_state: IslandState,
    layout: LayoutManager,
    text_renderer: Arc<TextRenderer>,
    pixel_buffer: PixelBuffer,
    backdrop: BackdropBlur,
    luminance_probe: Option<AsyncLuminanceProbe>,
    last_backdrop_capture: Instant,
    luminance_reprobe_at: Option<Instant>,
    last_foreground_hwnd: HWND,
    media_ctrl: Option<MediaController>,
    media_volume_ctrl: Option<MediaVolumeController>,
    volume_listener: Option<VolumeListener>,
    _power_listener: Option<PowerListener>,
    _brightness_listener: Option<BrightnessListener>,
    _notification_listener: Option<NotificationListener>,
    _keyboard_hook: Option<KeyboardHook>,
    _privacy_listener: Option<system::privacy::PrivacyListener>,
    _network_listener: Option<system::network::NetworkListener>,
    _screenshot_watcher: Option<ScreenshotWatcher>,
    weather_manager: Option<WeatherManager>,
    update_manager: UpdateManager,
    assistant_manager: AssistantManager,
    pub display_manager: DisplayManager,
    ui_scale_pref: system::display::UiScalePref,
    dpi_scale: f32,
    dock_config: system::dock::DockConfig,
    dock_icons: system::dock::DockIconCache,
    dock: Option<DockRuntime>,
    tray: Option<TrayRuntime>,
    tray_network: NetworkConnectionKind,
    tray_has_battery: bool,
    tray_unread_notifications: bool,
    dock_needs_item_sync: bool,
    dock_last_sync: Instant,
    dock_post_action_sync_at: Option<Instant>,
    dock_switcher_pending: Option<(usize, Instant)>,
    dock_switcher_close_deadline: Option<Instant>,
    is_animating: bool,
    island_was_kinetic: bool,
    last_tick: Instant,
    last_wall_tick: Instant,
    anim_time_secs: f64,
    reset_physics_dt_next: bool,
    settled_since: Option<Instant>,
    last_trim: Instant,
    dirty_frame: bool,
    last_bg_is_light: bool,
    last_sub_is_light: bool,
    gpu_trimmed: bool,
    current_timer_ms: u32,
    monitor_hz: u32,
    last_gpu_present: Instant,
    prev_island_clear_rect: Option<(u32, u32, u32, u32)>,
    boot_time: Instant,
    boot_trimmed: bool,
    backdrop_heal_deadlines: Vec<Instant>,
    last_backdrop_effects_allowed: bool,
    host_backdrop_black_detected: bool,
    host_backdrop_verify_at: Option<Instant>,
    gdi_dock_recapture_at: Option<Instant>,
    last_hover_cursor: Option<(f32, f32)>,
    last_hover_zone: Option<usize>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

static NEEDS_ZORDER_RESTORE: AtomicBool = AtomicBool::new(false);

pub(super) fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        let app = guard.as_mut()?;
        Some(f(app))
    })
}

pub(super) fn set_app(app: App) {
    APP.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            *guard = Some(app);
        }
    });
}

pub(super) fn take_app() -> Option<App> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()))
}
static EMPTY_LYRICS: std::sync::OnceLock<Arc<system::lyrics::SyncedLyrics>> =
    std::sync::OnceLock::new();
static SHELL_HOOK_MSG: AtomicU32 = AtomicU32::new(0);
static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
static IS_MENU_ACTIVE: AtomicBool = AtomicBool::new(false);
static ISLAND_MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

// Lock-free atomic hit-testing bounds for 0-latency WM_NCHITTEST
static HIT_MIN_X: AtomicI32 = AtomicI32::new(0);
static HIT_MAX_X: AtomicI32 = AtomicI32::new(0);
static HIT_MIN_Y: AtomicI32 = AtomicI32::new(0);
static HIT_MAX_Y: AtomicI32 = AtomicI32::new(0);
static SUB_MIN_X: AtomicI32 = AtomicI32::new(0);
static SUB_MAX_X: AtomicI32 = AtomicI32::new(0);
static SUB_MIN_Y: AtomicI32 = AtomicI32::new(0);
static SUB_MAX_Y: AtomicI32 = AtomicI32::new(0);
static DOCK_HIT_MIN_X: AtomicI32 = AtomicI32::new(0);
static DOCK_HIT_MAX_X: AtomicI32 = AtomicI32::new(0);
static DOCK_HIT_MIN_Y: AtomicI32 = AtomicI32::new(0);
static DOCK_HIT_MAX_Y: AtomicI32 = AtomicI32::new(0);
static DOCK_TRACKING_MOUSE: AtomicBool = AtomicBool::new(false);

static TRAY_HIT_MIN_X: AtomicI32 = AtomicI32::new(0);
static TRAY_HIT_MAX_X: AtomicI32 = AtomicI32::new(0);
static TRAY_HIT_MIN_Y: AtomicI32 = AtomicI32::new(0);
static TRAY_HIT_MAX_Y: AtomicI32 = AtomicI32::new(0);
static TRAY_TRACKING_MOUSE: AtomicBool = AtomicBool::new(false);
static IS_DRAGGING_SLIDER: AtomicBool = AtomicBool::new(false);
static HIGH_FPS_ACTIVE: AtomicBool = AtomicBool::new(false);
static HIGH_FPS_HZ: AtomicU32 = AtomicU32::new(60);
static WAKE_IMMEDIATE: AtomicBool = AtomicBool::new(false);
static ISLAND_DPI_SCALE_X100: AtomicU32 = AtomicU32::new(100);
static DOCK_DPI_SCALE_X100: AtomicU32 = AtomicU32::new(100);
static TRAY_DPI_SCALE_X100: AtomicU32 = AtomicU32::new(100);

pub fn run() {
    if let Some((parent_pid, orig_autohide)) = system::dock::parse_watchdog_args() {
        system::dock::run_taskbar_watchdog(parent_pid, orig_autohide);
        return;
    }
    if let Some(update_args) = system::updater::parse_apply_update_args() {
        system::updater::run_apply_update_helper(update_args);
        return;
    }

    // Install emergency panic handler to restore Windows Taskbar & capture panics into %APPDATA%\NotDynamicIsland\crash.log
    std::panic::set_hook(Box::new(|info| {
        system::dock::restore_windows_taskbar_if_modified();
        let msg = format!("[PANIC] {}\n", info);
        eprintln!("{}", msg);
        let log_path = std::env::var_os("APPDATA")
            .map(|a| {
                let dir = std::path::PathBuf::from(a).join("NotDynamicIsland");
                let _ = std::fs::create_dir_all(&dir);
                dir.join("crash.log")
            })
            .unwrap_or_else(|| std::env::temp_dir().join("not_dynamic_island_crash.log"));
        let _ = std::fs::write(log_path, msg);
    }));

    // High-DPI Per-Monitor V2: Ensures pixel-perfect 1:1 crisp rendering on 100%, 125%, 150%, 200% displays!
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // 0. Single-instance enforcement: prevent multiple instances from overlapping
    let mutex_name = windows::core::w!("Local\\NotDynamicIslandSingleInstanceMutex");
    unsafe {
        windows::Win32::Foundation::SetLastError(windows::Win32::Foundation::WIN32_ERROR(0));
    }
    let mutex_res = unsafe { CreateMutexW(None, true, mutex_name) };
    let last_err = unsafe { GetLastError() };
    if last_err == ERROR_ALREADY_EXISTS {
        println!("[Main] Another instance is already running. Exiting.");
        // App is already running! Wake up existing window and exit immediately.
        if let Ok(existing_hwnd) =
            unsafe { FindWindowW(windows::core::w!("NotDynamicIsland_Class"), None) }
        {
            if !existing_hwnd.is_invalid() {
                unsafe {
                    let _ = SetForegroundWindow(existing_hwnd);
                }
            }
        }
        return;
    }
    let _mutex = mutex_res.ok();

    system::startup::refresh_auto_start_path_if_enabled();

    // 2. Initialize OLE for Drag-and-Drop, Clipboard, Core Audio, and GSMTC
    unsafe {
        let _ = windows::Win32::System::Ole::OleInitialize(None);
    }

    // 3. Create Win32 TopMost Layered ToolWindow anchored to target monitor top bezel
    let ui_scale_pref = system::display::UiScalePref::load();
    let mut display_manager = DisplayManager::new();
    let mut init_pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut init_pt) };
    let initial_mon =
        display_manager
            .get_target_monitor(Some(init_pt))
            .unwrap_or(system::MonitorInfo {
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
            });
    let initial_scale = system::display::effective_scale_for_monitor(&initial_mon, ui_scale_pref);
    let (init_phys_w, init_phys_h) = island_phys_dims(initial_scale);
    let (initial_win_x, initial_win_y) = compute_island_origin(&initial_mon, init_phys_w);

    let window = match Win32LayeredWindow::create_hidden_with_scale(
        "NotDynamicIsland",
        windows::core::w!("NotDynamicIsland_Class"),
        window_proc,
        initial_win_x,
        initial_win_y,
        init_phys_w,
        init_phys_h,
        initial_scale,
        true,
        GpuWindowMode::Primary,
    ) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[Fatal] Failed to create window: {:?}", e);
            return;
        }
    };

    ISLAND_DPI_SCALE_X100.store((initial_scale * 100.0).round() as u32, Ordering::Relaxed);
    let hwnd = window.hwnd;
    ISLAND_MAIN_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    update_display_hook(hwnd, display_manager.target == DisplayTarget::FollowCursor);

    // Register clipboard listener to automatically capture copied files into File Shelf
    unsafe {
        let _ = AddClipboardFormatListener(hwnd);
        // Register global hotkey Ctrl+Shift+Space to summon AI Assistant
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey(
            hwnd,
            HOTKEY_AI_ASSISTANT_ID,
            windows::Win32::UI::Input::KeyboardAndMouse::MOD_CONTROL
                | windows::Win32::UI::Input::KeyboardAndMouse::MOD_SHIFT,
            0x20,
        );
    }

    // 4. Initialize state & saved preferences
    let mut island_state = IslandState::new();
    island_state.calendar.trigger_sync(hwnd);

    // 5. Initialize spring geometry at top center (Resting mode dimensions: 256x32, r:16)
    let initial_w = 256.0;
    let initial_h = 32.0;
    let initial_r = 16.0;
    let initial_x = (CANVAS_W as f32 - initial_w) * 0.5;
    let initial_y = match island_state.shape {
        ui::IslandShape::TopNotch => 0.0,
        ui::IslandShape::FloatingPill => 8.0,
    };
    let springs = SpringRect::new(initial_x, initial_y, initial_w, initial_h, initial_r);

    let r_top = initial_r.min(initial_w * 0.5).min(initial_h * 0.5);
    let hit_margin = 6.0;
    HIT_MIN_X.store(
        ((initial_x - r_top - hit_margin) * initial_scale).floor() as i32,
        Ordering::Relaxed,
    );
    HIT_MAX_X.store(
        ((initial_x + initial_w + r_top + hit_margin) * initial_scale).ceil() as i32,
        Ordering::Relaxed,
    );
    HIT_MIN_Y.store(0, Ordering::Relaxed);
    HIT_MAX_Y.store(
        ((initial_y + initial_h + hit_margin) * initial_scale).ceil() as i32,
        Ordering::Relaxed,
    );

    // 6. Initialize renderers
    let text_renderer = Arc::new(TextRenderer::new());
    let pixel_buffer =
        PixelBuffer::new_with_phys_and_scale(init_phys_w, init_phys_h, initial_scale);
    let mut layout = LayoutManager::new();
    layout.use_gpu_backdrop = window.has_gpu_backdrop();

    // 6. Connect System Listeners
    let mut volume_listener = VolumeListener::new();
    if let Ok(()) = volume_listener.start(hwnd) {
        if let Some((vol, muted)) = volume_listener.get_current_volume() {
            island_state.volume_level = vol as f32;
            island_state.is_muted = muted;
        }
    }

    let media_ctrl = MediaController::new(hwnd);
    media_ctrl.start();
    let media_volume_ctrl = MediaVolumeController::new(hwnd);

    let mut power_listener = PowerListener::new();
    power_listener.start(hwnd);

    let mut brightness_listener = BrightnessListener::new();
    brightness_listener.register(hwnd);

    let mut notification_listener = NotificationListener::new();
    notification_listener.start(hwnd);

    let mut keyboard_hook = KeyboardHook::new();
    keyboard_hook.start(hwnd);

    let mut privacy_listener = PrivacyListener::new();
    privacy_listener.start(hwnd);

    let mut network_listener = NetworkListener::new();
    let initial_network_kind = network_listener.get_connection_kind();
    let initial_has_battery = PowerListener::query_power_status().has_battery;
    network_listener.start(hwnd);

    let mut screenshot_watcher = ScreenshotWatcher::new();
    screenshot_watcher.start(hwnd);

    let weather_manager = WeatherManager::new(hwnd);
    island_state.weather_is_manual = weather_manager.is_manual_location();
    let update_manager = UpdateManager::new(hwnd);
    update_manager.check_on_startup_if_due();
    let assistant_manager = AssistantManager::new();

    let dock_config = system::dock::DockConfig::load();
    let dock_enabled_at_boot = dock_config.enabled;
    let dock_icons = system::dock::DockIconCache::new();

    // 7. Store app state in global container
    {
        let (backdrop, luminance_probe) = if window.has_gpu_backdrop() {
            let mut probe =
                BackdropBlur::new_luminance_probe_scaled(init_phys_w, init_phys_h, initial_scale);
            probe.capture_luminance_only(window.win_x, window.win_y);
            let async_probe =
                AsyncLuminanceProbe::new(hwnd, init_phys_w, init_phys_h, initial_scale);
            (probe, Some(async_probe))
        } else {
            let mut bd = BackdropBlur::new_scaled(init_phys_w, init_phys_h, initial_scale);
            bd.capture(window.win_x, window.win_y);
            (bd, None)
        };
        let initial_bg_is_light =
            backdrop.get_region_luminance(initial_x, initial_y, initial_w, initial_h) > 135.0;
        let cur_fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        let initial_hz = system::display::get_monitor_refresh_rate_for_window(hwnd).max(60);
        HIGH_FPS_HZ.store(initial_hz, Ordering::Relaxed);
        HIGH_FPS_ACTIVE.store(true, Ordering::Release);

        let boot_now = Instant::now();
        let past_sync = boot_now
            .checked_sub(std::time::Duration::from_secs(2))
            .unwrap_or(boot_now);
        let backdrop_heal_deadlines = Vec::new();
        set_app(App {
            window,
            springs,
            island_state,
            layout,
            text_renderer,
            pixel_buffer,
            backdrop,
            luminance_probe,
            last_backdrop_capture: boot_now,
            luminance_reprobe_at: None,
            last_foreground_hwnd: cur_fg,
            media_ctrl: Some(media_ctrl),
            media_volume_ctrl: Some(media_volume_ctrl),
            volume_listener: Some(volume_listener),
            _power_listener: Some(power_listener),
            _brightness_listener: Some(brightness_listener),
            _notification_listener: Some(notification_listener),
            _keyboard_hook: Some(keyboard_hook),
            _privacy_listener: Some(privacy_listener),
            _network_listener: Some(network_listener),
            _screenshot_watcher: Some(screenshot_watcher),
            weather_manager: Some(weather_manager),
            update_manager,
            assistant_manager,
            display_manager,
            ui_scale_pref,
            dpi_scale: initial_scale,
            dock_config,
            dock_icons,
            dock: None,
            tray: None,
            tray_network: initial_network_kind,
            tray_has_battery: initial_has_battery,
            tray_unread_notifications: false,
            dock_needs_item_sync: true,
            dock_last_sync: past_sync,
            dock_post_action_sync_at: None,
            dock_switcher_pending: None,
            dock_switcher_close_deadline: None,
            is_animating: true,
            island_was_kinetic: true,
            last_tick: boot_now,
            last_wall_tick: boot_now,
            anim_time_secs: 0.0,
            reset_physics_dt_next: false,
            settled_since: None,
            last_trim: boot_now,
            dirty_frame: true,
            last_bg_is_light: initial_bg_is_light,
            last_sub_is_light: initial_bg_is_light,
            gpu_trimmed: false,
            current_timer_ms: 250,
            monitor_hz: initial_hz,
            last_gpu_present: past_sync,
            prev_island_clear_rect: None,
            boot_time: boot_now,
            boot_trimmed: false,
            backdrop_heal_deadlines,
            last_backdrop_effects_allowed: window::win32::is_system_transparency_enabled()
                && window::win32::is_advanced_effects_enabled(),
            host_backdrop_black_detected: false,
            host_backdrop_verify_at: None,
            gdi_dock_recapture_at: None,
            last_hover_cursor: None,
            last_hover_zone: None,
        });
    }

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }

    if dock_enabled_at_boot {
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_DOCK_SHELL_SYNC, WPARAM(1), LPARAM(0));
        }
    }

    // 8. Register Shell Hook, TaskbarCreated & WinRT AdvancedEffectsEnabledChanged/EnergySaver listeners
    let _ui_settings_listener = register_ui_settings_effects_listener(hwnd);
    let _energy_saver_token = register_energy_saver_listener(hwnd);
    let _dock_win_event_hooks = register_dock_win_event_hooks();
    unsafe {
        let shell_msg = RegisterWindowMessageW(windows::core::w!("SHELLHOOK"));
        SHELL_HOOK_MSG.store(shell_msg, Ordering::Relaxed);
        let taskbar_msg = RegisterWindowMessageW(windows::core::w!("TaskbarCreated"));
        TASKBAR_CREATED_MSG.store(taskbar_msg, Ordering::Relaxed);
        let _ = RegisterShellHookWindow(hwnd);
    }

    // 9. Start slow fallback watchdog timer (modal menu/drag protection) and high-res waitable frame timer
    unsafe {
        let _ = SetTimer(hwnd, TIMER_ANIMATION_ID, 250, None);
    }

    trim_working_set();

    println!("[NotDynamicIsland] Started.");

    // 10. Event-driven Hybrid Windows Message Loop:
    //     - High-resolution waitable timer (CREATE_WAITABLE_TIMER_HIGH_RESOLUTION) breaks Win32 SetTimer's
    //       10ms USER_TIMER_MINIMUM clamp for locked 60Hz / 120Hz / 144Hz / 180Hz / 240Hz kinetics.
    //     - Drops straight to WaitMessage() -> 0.0% CPU when settled/idle.
    unsafe {
        let h_frame_timer = CreateWaitableTimerExW(
            None,
            windows::core::PCWSTR::null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS.0,
        )
        .or_else(|_| {
            CreateWaitableTimerExW(None, windows::core::PCWSTR::null(), 0, TIMER_ALL_ACCESS.0)
        })
        .ok();

        let mut msg = MSG::default();
        let mut next_frame_deadline: Option<Instant> = None;
        let mut last_tick_instant: Option<Instant> = None;
        let mut timer_due = false;

        let quit_code: i32 = 'main_loop: loop {
            let mut drained = 0u32;
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    break 'main_loop msg.wParam.0 as i32;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                drained += 1;
                if drained >= 16
                    && HIGH_FPS_ACTIVE.load(Ordering::Acquire)
                    && next_frame_deadline
                        .map(|dl| Instant::now() >= dl)
                        .unwrap_or(false)
                {
                    break;
                }
            }

            if HIGH_FPS_ACTIVE.load(Ordering::Acquire) {
                let hz = HIGH_FPS_HZ.load(Ordering::Relaxed);
                let frame_period = std::time::Duration::from_nanos(frame_period_ns_for_hz(hz));
                let now = Instant::now();
                let wake_now = WAKE_IMMEDIATE.swap(false, Ordering::AcqRel);
                let (should_tick, adjusted_dl) = evaluate_frame_schedule(
                    now,
                    next_frame_deadline,
                    last_tick_instant,
                    frame_period,
                    timer_due,
                    wake_now,
                );
                next_frame_deadline = adjusted_dl;
                timer_due = false;

                if should_tick {
                    let next_dl = match next_frame_deadline {
                        Some(dl) if dl + frame_period > now => dl + frame_period,
                        _ => now + frame_period,
                    };
                    next_frame_deadline = Some(next_dl);
                    last_tick_instant = Some(now);
                    tick_animation_frame(hwnd);
                }

                if HIGH_FPS_ACTIVE.load(Ordering::Acquire) {
                    if let Some(ht) = h_frame_timer {
                        let target =
                            next_frame_deadline.unwrap_or_else(|| Instant::now() + frame_period);
                        let after = Instant::now();
                        let rem_ns = target.saturating_duration_since(after).as_nanos() as u64;
                        if rem_ns == 0 {
                            timer_due = true;
                        } else {
                            let due_100ns = -((rem_ns / 100).max(1000) as i64);
                            let _ = SetWaitableTimer(ht, &due_100ns, 0, None, None, false);
                            let wait_res = MsgWaitForMultipleObjectsEx(
                                Some(&[ht]),
                                INFINITE,
                                QS_ALLINPUT,
                                MWMO_INPUTAVAILABLE,
                            );
                            if wait_res == WAIT_OBJECT_0 {
                                timer_due = true;
                            }
                        }
                    } else {
                        let _ = WaitMessage();
                    }
                } else {
                    next_frame_deadline = None;
                    timer_due = false;
                }
            } else {
                next_frame_deadline = None;
                timer_due = false;
                let _ = WaitMessage();
            }
        };

        if let Some(ht) = h_frame_timer {
            let _ = CloseHandle(ht);
        }
        println!("[Main] Message loop exited. exit_code: {}", quit_code);
        ui::glass_menu::close_active_menu();
        ui::dock_switcher::close();
        if let Some(mut app) = take_app() {
            drop(app.luminance_probe.take());
            drop(app.dock.take());
            drop(app.tray.take());
            drop(app);
        }
        system::dock::restore_windows_taskbar_if_modified();
        windows::Win32::System::Ole::OleUninitialize();
    }
    system::shelf::cleanup_temp_shelf_snippet();
}

mod clipboard;
mod commands;
mod dock_proc;
mod frame_tick;
mod hooks;
mod island_proc;
mod menu;
pub mod shelf_bridge;
mod tray_proc;

#[cfg(test)]
mod tests;

use clipboard::*;
pub use commands::activate_application;
use commands::*;
use dock_proc::*;
use frame_tick::*;
use hooks::*;
use island_proc::*;
use menu::*;
use tray_proc::*;
pub(crate) use tray_proc::{is_modal_drag_animation_needed, pump_animation_during_modal_drag};
