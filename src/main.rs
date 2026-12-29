//! Project Nova: High-Performance Dynamic Island for Windows 11
//! Architecture: 100% Native Rust, Windows Native Heap, CPU Software Renderer, Event-Driven, Zero Polling.
//! Follows design specification in follow_this_design (Resting, Closed, Music, Lyrics, Shelf, To-do, Notifications)

#![windows_subsystem = "windows"]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

mod physics;
mod render;
mod system;
mod ui;
mod window;

use physics::SpringRect;
use render::{AsyncLuminanceProbe, BackdropBlur, PixelBuffer, TextRenderer, WM_APP_LUMINANCE_READY};
use system::{
    enable_eco_qos, trim_working_set, unpack_media_volume_message, AssistantManager,
    BrightnessListener, DisplayManager, DisplayTarget, KeyboardHook, MediaController,
    MediaVolumeController, NetworkConnectionKind, NetworkListener, NotificationListener,
    PowerListener, PrivacyListener, ScreenshotWatcher, ToastNotificationPayload, UpdateManager,
    VolumeListener, WeatherManager, clear_transition_pending, update_display_hook,
    WM_APP_ASSISTANT_REPLY, WM_APP_AUDIO_DEVICE_CHANGED, WM_APP_BRIGHTNESS_CHANGED,
    WM_APP_CALENDAR_UPDATED, WM_APP_CAPSLOCK_CHANGED, WM_APP_DISPLAY_CURSOR_MOVED,
    WM_APP_MEDIA_CHANGED, WM_APP_MEDIA_VOLUME_CHANGED, WM_APP_NETWORK_CHANGED,
    WM_APP_NETWORK_TOPOLOGY_CHANGED, WM_APP_NOTIFICATION_ARRIVED, WM_APP_POWER_CHANGED,
    WM_APP_PRIVACY_CHANGED, WM_APP_SHELF_ITEM_READY, WM_APP_TIME_TICK, WM_APP_TODO_UPDATED,
    WM_APP_TRAY_NETWORK_CHANGED, WM_APP_UPDATE_APPLY_QUIT, WM_APP_UPDATE_STATUS,
    WM_APP_VOLUME_CHANGED, WM_APP_WEATHER_PIN_RESULT, WM_APP_WEATHER_UPDATED,
    WeatherPinOutcome,
};
use system::dock::WM_APP_DOCK_SHELL_SYNC;
use system::updater::{UpdateCardState, UpdateUiEvent};
use ui::{ClickAction, ClipboardKind, ExpandedPage, IslandMode, IslandState, LayoutManager, Rect};
use window::{
    BackdropClipShape, GpuWindowMode, Win32LayeredWindow, CANVAS_H, CANVAS_W, TIMER_ANIMATION_ID,
};

use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, GetClipboardData, IsClipboardFormatAvailable,
    OpenClipboard, RemoveClipboardFormatListener,
};
use windows::Win32::System::Threading::{
    CreateMutexW, CreateWaitableTimerExW, SetWaitableTimer,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsZoomed, MsgWaitForMultipleObjectsEx,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterShellHookWindow, RegisterWindowMessageW,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, WaitMessage,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MOVESIZEEND, HTCLIENT, HTTRANSPARENT, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST,
    MSG, MWMO_INPUTAVAILABLE, OBJID_WINDOW, PM_REMOVE, QS_ALLINPUT, SC_MINIMIZE, SWP_HIDEWINDOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNORMAL, SW_SHOWNOACTIVATE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WINDOWPOS, WM_CHAR, WM_DESTROY, WM_DROPFILES,
    WM_DWMCOLORIZATIONCOLORCHANGED, WM_DWMCOMPOSITIONCHANGED, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WM_PAINT, WM_POWERBROADCAST, WM_QUIT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSCOMMAND, WM_THEMECHANGED, WM_TIMER,
    WM_WINDOWPOSCHANGING,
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
const WM_APP_RELOCATE_SCALE: u32 = 0x802C;
const WM_APP_BACKDROP_STATE_CHANGED: u32 = 0x8032;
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

struct App {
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

unsafe impl Send for App {}

static APP: Mutex<Option<App>> = Mutex::new(None);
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
static DOCK_WINEVENT_LAST_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn dock_winevent_now_ms() -> u64 {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

type FgWindowGeom = (isize, i32, i32, i32, i32, bool); // (hwnd, left, top, right, bottom, is_zoomed)

#[inline]
fn should_emit_fg_location_sync(prev: Option<FgWindowGeom>, curr: FgWindowGeom) -> bool {
    prev.map(|p| p != curr).unwrap_or(true)
}

unsafe fn query_fg_window_geom(hwnd: HWND) -> Option<FgWindowGeom> {
    if hwnd.0.is_null() {
        return None;
    }
    let mut rc = windows::Win32::Foundation::RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
        return None;
    }
    let zoomed = unsafe { IsZoomed(hwnd).as_bool() };
    Some((hwnd.0 as isize, rc.left, rc.top, rc.right, rc.bottom, zoomed))
}

struct FgLocationHookState {
    hook: HWINEVENTHOOK,
    pid: u32,
    tid: u32,
    last_geom: Option<FgWindowGeom>,
}

impl Default for FgLocationHookState {
    fn default() -> Self {
        Self {
            hook: HWINEVENTHOOK::default(),
            pid: 0,
            tid: 0,
            last_geom: None,
        }
    }
}

thread_local! {
    static FG_LOCATION_HOOK: std::cell::RefCell<FgLocationHookState> =
        std::cell::RefCell::new(FgLocationHookState::default());
}

fn unhook_fg_location_hook() {
    let old_hook = FG_LOCATION_HOOK.with(|cell| {
        let mut st = cell.borrow_mut();
        let old = st.hook;
        st.hook = HWINEVENTHOOK::default();
        st.pid = 0;
        st.tid = 0;
        st.last_geom = None;
        old
    });
    if !old_hook.is_invalid() {
        unsafe {
            let _ = UnhookWinEvent(old_hook);
        }
    }
}

fn retarget_fg_location_hook(fg_hwnd: HWND) {
    let mut pid: u32 = 0;
    let tid = if !fg_hwnd.0.is_null() {
        unsafe { GetWindowThreadProcessId(fg_hwnd, Some(&mut pid)) }
    } else {
        0
    };
    let cur_geom = unsafe { query_fg_window_geom(fg_hwnd) };

    if fg_hwnd.0.is_null() || pid == 0 || tid == 0 || pid == std::process::id() {
        unhook_fg_location_hook();
        return;
    }

    let unchanged = FG_LOCATION_HOOK.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.pid == pid && st.tid == tid && !st.hook.is_invalid() {
            st.last_geom = cur_geom;
            true
        } else {
            false
        }
    });
    if unchanged {
        return;
    }

    let old_hook = FG_LOCATION_HOOK.with(|cell| {
        let mut st = cell.borrow_mut();
        let old = st.hook;
        st.hook = HWINEVENTHOOK::default();
        st.pid = 0;
        st.tid = 0;
        st.last_geom = None;
        old
    });
    if !old_hook.is_invalid() {
        unsafe {
            let _ = UnhookWinEvent(old_hook);
        }
    }

    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let new_hook = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(dock_win_event_proc),
            pid,
            tid,
            flags,
        )
    };
    if !new_hook.is_invalid() {
        FG_LOCATION_HOOK.with(|cell| {
            let mut st = cell.borrow_mut();
            st.hook = new_hook;
            st.pid = pid;
            st.tid = tid;
            st.last_geom = cur_geom;
        });
    }
}

fn post_dock_win_event_sync(min_gap_ms: u64) {
    let now_ms = dock_winevent_now_ms();
    let prev_ms = DOCK_WINEVENT_LAST_MS.load(Ordering::Acquire);
    if prev_ms != 0 && now_ms.saturating_sub(prev_ms) < min_gap_ms {
        return;
    }
    DOCK_WINEVENT_LAST_MS.store(now_ms, Ordering::Release);
    let island_raw = ISLAND_MAIN_HWND.load(Ordering::Relaxed);
    if island_raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(island_raw as *mut _),
                WM_APP_DOCK_SHELL_SYNC,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

unsafe extern "system" fn dock_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if hwnd.0.is_null() || id_object != OBJID_WINDOW.0 || id_child != 0 {
        return;
    }
    if event == EVENT_SYSTEM_FOREGROUND {
        retarget_fg_location_hook(hwnd);
        post_dock_win_event_sync(40);
    } else if event == EVENT_OBJECT_LOCATIONCHANGE {
        if hwnd != unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } {
            return;
        }
        let Some(curr_geom) = (unsafe { query_fg_window_geom(hwnd) }) else {
            return;
        };
        let prev_geom = FG_LOCATION_HOOK.with(|cell| cell.borrow().last_geom);
        if !should_emit_fg_location_sync(prev_geom, curr_geom) {
            return;
        }
        FG_LOCATION_HOOK.with(|cell| {
            cell.borrow_mut().last_geom = Some(curr_geom);
        });
        post_dock_win_event_sync(100);
    } else {
        if hwnd == unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } {
            let curr_geom = unsafe { query_fg_window_geom(hwnd) };
            FG_LOCATION_HOOK.with(|cell| {
                cell.borrow_mut().last_geom = curr_geom;
            });
        }
        post_dock_win_event_sync(40);
    }
}

struct DockWinEventHooks(Vec<HWINEVENTHOOK>);

impl Drop for DockWinEventHooks {
    fn drop(&mut self) {
        unhook_fg_location_hook();
        for hook in self.0.drain(..) {
            if !hook.is_invalid() {
                unsafe {
                    let _ = UnhookWinEvent(hook);
                }
            }
        }
    }
}

fn register_dock_win_event_hooks() -> DockWinEventHooks {
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let mut hooks = Vec::with_capacity(2);
    unsafe {
        let h1 = SetWinEventHook(
            EVENT_SYSTEM_MOVESIZEEND,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(dock_win_event_proc),
            0,
            0,
            flags,
        );
        if !h1.is_invalid() {
            hooks.push(h1);
        }
        let h2 = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(dock_win_event_proc),
            0,
            0,
            flags,
        );
        if !h2.is_invalid() {
            hooks.push(h2);
        }
    }
    retarget_fg_location_hook(unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() });
    DockWinEventHooks(hooks)
}
static TRAY_HIT_MIN_X: AtomicI32 = AtomicI32::new(0);
static TRAY_HIT_MAX_X: AtomicI32 = AtomicI32::new(0);
static TRAY_HIT_MIN_Y: AtomicI32 = AtomicI32::new(0);
static TRAY_HIT_MAX_Y: AtomicI32 = AtomicI32::new(0);
static TRAY_TRACKING_MOUSE: AtomicBool = AtomicBool::new(false);
static IS_DRAGGING_SLIDER: AtomicBool = AtomicBool::new(false);
static HIGH_FPS_ACTIVE: AtomicBool = AtomicBool::new(false);
static HIGH_FPS_HZ: AtomicU32 = AtomicU32::new(60);
static ISLAND_DPI_SCALE_X100: AtomicU32 = AtomicU32::new(100);
static DOCK_DPI_SCALE_X100: AtomicU32 = AtomicU32::new(100);
static TRAY_DPI_SCALE_X100: AtomicU32 = AtomicU32::new(100);

#[inline]
fn frame_period_ns_for_hz(hz: u32) -> u64 {
    let clamped = if hz == 0 { 60 } else { hz.clamp(30, 360) };
    1_000_000_000u64 / (clamped as u64)
}

#[inline]
fn mode_shows_live_audio_wave(mode: &IslandMode, is_playing: bool) -> bool {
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
fn compute_physics_dt(raw_dt: f32, was_animating: bool, reset_dt: bool, monitor_hz: u32) -> f32 {
    let frame_step = (1.0 / (monitor_hz.max(60) as f32)).min(1.0 / 60.0);
    if reset_dt || (!was_animating && raw_dt > 0.05) {
        frame_step
    } else {
        raw_dt.clamp(0.0, 0.05)
    }
}

#[inline]
fn refresh_monitor_hz(hwnd: HWND, app: &mut App) {
    let hz = system::display::get_monitor_refresh_rate_for_window(hwnd).max(60);
    app.monitor_hz = hz;
    HIGH_FPS_HZ.store(hz, Ordering::Relaxed);
}

fn request_async_luminance_probe(app: &mut App, now: Instant, force_notify: bool) {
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

fn capture_backdrop_for_mode(app: &mut App) {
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
fn set_app_timer(hwnd: HWND, app: &mut App, interval_ms: u32) {
    if app.current_timer_ms != interval_ms {
        app.current_timer_ms = interval_ms;
        unsafe {
            let _ = SetTimer(hwnd, TIMER_ANIMATION_ID, interval_ms, None);
        }
    }
}

fn wake_animation(hwnd: HWND, app: &mut App) {
    // Self-healing: only assert Z-order/iconic restore when genuinely waking from settled idle
    if !app.is_animating && app.settled_since.is_some() && !IS_MENU_ACTIVE.load(Ordering::Relaxed) {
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
    if app.settled_since.is_some() {
        app.gpu_trimmed = false;
    }
    app.settled_since = None;
    app.dirty_frame = true;
    app.island_was_kinetic = true;
    HIGH_FPS_HZ.store(app.monitor_hz.max(60), Ordering::Relaxed);
    HIGH_FPS_ACTIVE.store(true, Ordering::Release);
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

/// Wakes ONLY the Dock / Tray animation cadence (capped at 60Hz) without dirtiness or Z-order churn on the Notch.
fn wake_dock_animation(island_hwnd: HWND, app: &mut App) {
    if app.settled_since.is_some() {
        app.gpu_trimmed = false;
    }
    app.settled_since = None;
    let target_hz = if app.island_was_kinetic {
        app.monitor_hz.max(60)
    } else {
        app.dock
            .as_ref()
            .map(|d| d.monitor_hz.clamp(60, 60))
            .or_else(|| app.tray.as_ref().map(|t| t.monitor_hz.clamp(60, 60)))
            .unwrap_or(60)
    };
    HIGH_FPS_HZ.store(target_hz, Ordering::Relaxed);
    HIGH_FPS_ACTIVE.store(true, Ordering::Release);
    set_app_timer(island_hwnd, app, 250);
    if !app.is_animating {
        app.is_animating = true;
        app.reset_physics_dt_next = true;
    }
}

fn schedule_backdrop_heals(app: &mut App, now: Instant, offsets_ms: &[u64]) {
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

fn register_ui_settings_effects_listener(
    hwnd: HWND,
) -> Option<windows::UI::ViewManagement::UISettings> {
    let ui = windows::UI::ViewManagement::UISettings::new().ok()?;
    let hwnd_val = hwnd.0 as usize;
    let handler = windows::Foundation::TypedEventHandler::<
        windows::UI::ViewManagement::UISettings,
        windows_core::IInspectable,
    >::new(move |_, _| {
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_val as *mut _),
                WM_APP_BACKDROP_STATE_CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
        }
        Ok(())
    });
    let _ = ui.AdvancedEffectsEnabledChanged(&handler);
    Some(ui)
}

fn register_energy_saver_listener(
    hwnd: HWND,
) -> Option<windows::Foundation::EventRegistrationToken> {
    let hwnd_val = hwnd.0 as usize;
    let handler = windows::Foundation::EventHandler::<windows_core::IInspectable>::new(
        move |_, _| {
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_val as *mut _),
                    WM_APP_POWER_CHANGED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            Ok(())
        },
    );
    windows::System::Power::PowerManager::EnergySaverStatusChanged(&handler).ok()
}

/// Detects the Windows 11 DWM failure mode where `HostBackdropBrush` renders a solid black box
/// behind translucent glass despite a visibly non-black desktop behind/above the bar.
pub(crate) fn is_host_backdrop_black_box(
    side_lum: Option<f32>,
    above_lum: Option<f32>,
    post_lum: f32,
    theme_progress: f32,
) -> bool {
    if let Some(side) = side_lum {
        if side < 28.0 {
            return false;
        }
    }
    if let Some(above) = above_lum {
        if above < 28.0 {
            return false;
        }
    }
    let ref_lum = match (side_lum, above_lum) {
        (Some(p), Some(a)) => p.min(a),
        (Some(p), None) => p,
        (None, Some(a)) => a,
        (None, None) => return false,
    };
    let t = theme_progress.clamp(0.0, 1.0);
    // Frosted Light top tint (0.05 * 255 ≈ 12.75) vs Dark Obsidian top tint (0.18 * 12 ≈ 2.16)
    let max_black = 18.5 + (11.5 - 18.5) * t;
    post_lum < ref_lum * 0.45 && post_lum < max_black
}

fn refresh_all_gpu_backdrops(island_hwnd: HWND) {
    let sys_trans = window::win32::is_system_transparency_enabled();
    let adv_effects = window::win32::is_advanced_effects_enabled();
    let mut allow_host = true;
    let mut gpu_hwnds = Vec::with_capacity(3);
    if let Ok(mut lock) = APP.lock() {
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

    // Re-apply DWM attributes & SWP_FRAMECHANGED OUTSIDE APP.lock() to avoid re-entrant deadlocks.
    for gh in gpu_hwnds {
        if allow_host {
            window::win32::reapply_hwnd_host_backdrop(gh);
        } else {
            window::win32::disable_hwnd_host_backdrop(gh);
        }
    }

    if let Ok(mut lock) = APP.lock() {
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
}

fn apply_power_status_update(hwnd: HWND, app: &mut App, status: system::power::PowerState) {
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
fn compute_media_volume_drag(cx: f32, cur_x: f32, cur_y: f32, cur_w: f32) -> (f32, f32) {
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
fn request_island_hover_repaint(app: &mut App) {
    app.dirty_frame = true;
    if !HIGH_FPS_ACTIVE.load(Ordering::Acquire) {
        HIGH_FPS_HZ.store(app.monitor_hz.max(60), Ordering::Relaxed);
        HIGH_FPS_ACTIVE.store(true, Ordering::Release);
    }
}

fn extract_todo_intent(lower: &str, original: &str) -> Option<String> {
    let mut cleaned_lower = lower.trim();
    for polite in ["tolong ", "bisa ", "coba ", "minta tolong "] {
        if cleaned_lower.starts_with(polite) {
            cleaned_lower = &cleaned_lower[polite.len()..];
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
        if cleaned_lower.starts_with(prefix) {
            let offset = lower.len() - cleaned_lower.len() + prefix.len();
            if offset <= original.len() {
                let mut task = original[offset..].trim().to_string();
                for suffix in [" dong", " ya", " yaa", " pls", " please"] {
                    if task.to_lowercase().ends_with(suffix) {
                        task.truncate(task.len() - suffix.len());
                        task = task.trim().to_string();
                    }
                }
                if !task.is_empty() {
                    let mut chars = task.chars();
                    let capitalized = match chars.next() {
                        None => String::new(),
                        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    };
                    return Some(capitalized);
                }
            }
        }
    }
    None
}

fn extract_timer_intent(lower: &str) -> Option<u32> {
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
            if num >= 1 && num <= 180 {
                return Some(num);
            }
        }
    }
    None
}

fn copy_shelf_item_to_clipboard(item: &system::shelf::ShelfItem, state: &mut IslandState) {
    match &item.kind {
        system::shelf::ShelfItemKind::File(path) => {
            if system::shelf::is_image_file(path) {
                system::shelf::copy_image_file_to_clipboard(path);
                state.show_banner(
                    "Shelf".to_string(),
                    "Gambar Disalin ke Clipboard".to_string(),
                    item.name.clone(),
                );
            } else {
                system::shelf::copy_file_to_clipboard_hdrop(path);
                state.show_banner(
                    "Shelf".to_string(),
                    "File Disalin ke Clipboard".to_string(),
                    item.name.clone(),
                );
            }
        }
        system::shelf::ShelfItemKind::Text(text) => {
            system::shelf::copy_text_to_clipboard(text);
            state.show_banner(
                "Shelf".to_string(),
                "Teks Disalin ke Clipboard".to_string(),
                item.name.clone(),
            );
        }
    }
}

fn commit_weather_city_input(hwnd: HWND, app: &mut App) {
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

fn handle_assistant_local_command(prompt: &str, hwnd: HWND, app: &mut App) -> bool {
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
            _ => format!("Searching \"{}\" on {}", req.query, req.platform.display_name()),
        };
        app.island_state
            .assistant
            .set_thinking_status(status_label);
        system::music::play_music_async(req, Some(hwnd));
        return true;
    }

    // Fast 0ms offline Windows automation with smart typo & alias tolerance
    if let Some(intent) = system::app_launcher::extract_launch_intent(prompt) {
        match intent {
            system::app_launcher::AppLaunchIntent::OpenApp { name, friendly_name } => {
                system::app_launcher::launch_or_activate_app_async(name);
                app.island_state
                    .assistant
                    .set_action_done(format!("Opened {}.", friendly_name), 5);
                return true;
            }
            system::app_launcher::AppLaunchIntent::OpenBrowserProfile { browser, profile } => {
                system::app_launcher::launch_browser_profile_async(browser.clone(), profile.clone());
                app.island_state.assistant.set_action_done(
                    format!("Opened {} (Profile: \"{}\").", browser, profile),
                    5,
                );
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
                        "screenshots" | "screenshot" | "tangkapan layar" => "Screenshots".to_string(),
                        _ => resolved.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()).unwrap_or_else(|| path.clone()),
                    };
                    system::app_launcher::open_explorer_path_async(resolved.to_string_lossy().to_string());
                    app.island_state
                        .assistant
                        .set_action_done(format!("Opened {} folder in File Explorer.", friendly), 5);
                } else {
                    app.island_state.assistant.set_action_error(
                        format!("[!] Folder \"{}\" was not found on this PC.", path),
                        6,
                    );
                }
                return true;
            }
            system::app_launcher::AppLaunchIntent::CreateNewFile { folder, filename } => {
                match system::app_launcher::create_and_open_new_text_file(&folder, Some(&filename)) {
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
        "show dock" | "enable dock" | "open dock" | "tampilkan dock" | "nyalakan dock" | "buka dock"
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
        "hide dock" | "disable dock" | "close dock" | "sembunyikan dock" | "matikan dock" | "tutup dock"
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
            app.island_state.assistant.set_action_done(
                format!("Task added to To-Do List:\n\"{}\"", task),
                5,
            );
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
        app.island_state.assistant.set_action_done(
            format!("Focus Timer started for {} min.", clamped),
            5,
        );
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
        app.island_state
            .assistant
            .set_action_done("Weather location reset to automatic detection.".to_string(), 5);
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
                    app.island_state
                        .assistant
                        .set_action_done("Weather location reset to automatic detection.".to_string(), 5);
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

fn process_assistant_actions(response: &str, app: &mut App) -> String {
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
                system::app_launcher::launch_browser_profile_async(browser.trim().to_string(), profile.trim().to_string());
            } else {
                system::app_launcher::launch_browser_profile_async("brave".to_string(), inner.to_string());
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
    if let Some(start) = clean_text.find("[ACTION:SYSTEM:LOCK]").or_else(|| clean_text.find("[ACTION:LOCK]")) {
        let tag_len = if clean_text[start..].starts_with("[ACTION:SYSTEM:LOCK]") { 20 } else { 13 };
        system::app_launcher::lock_workstation();
        clean_text.replace_range(start..start + tag_len, "");
    }

    clean_text.trim().to_string()
}

unsafe fn read_wide_from_hglobal(hglobal: windows::Win32::Foundation::HGLOBAL) -> Option<String> {
    let byte_len = unsafe { windows::Win32::System::Memory::GlobalSize(hglobal) };
    if byte_len < 2 {
        return None;
    }
    let max_units = (byte_len / 2).min(65536);
    let ptr = unsafe { windows::Win32::System::Memory::GlobalLock(hglobal) } as *const u16;
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while len < max_units && unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
        .trim()
        .to_string();
    let _ = unsafe { windows::Win32::System::Memory::GlobalUnlock(hglobal) };
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

unsafe fn is_clipboard_sensitive(hwnd: HWND) -> bool {
    use std::sync::OnceLock;
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;

    static CF_EXCLUDE: OnceLock<u32> = OnceLock::new();
    static CF_IGNORE: OnceLock<u32> = OnceLock::new();
    static CF_HISTORY: OnceLock<u32> = OnceLock::new();

    let cf_excl = *CF_EXCLUDE.get_or_init(|| unsafe {
        RegisterClipboardFormatW(windows::core::w!("ExcludeClipboardContentFromMonitorProcessing"))
    });
    if cf_excl != 0 && unsafe { IsClipboardFormatAvailable(cf_excl) }.is_ok() {
        return true;
    }

    let cf_ign = *CF_IGNORE.get_or_init(|| unsafe {
        RegisterClipboardFormatW(windows::core::w!("Clipboard Viewer Ignore"))
    });
    if cf_ign != 0 && unsafe { IsClipboardFormatAvailable(cf_ign) }.is_ok() {
        return true;
    }

    let cf_hist = *CF_HISTORY.get_or_init(|| unsafe {
        RegisterClipboardFormatW(windows::core::w!("CanIncludeInClipboardHistory"))
    });
    if cf_hist != 0 && unsafe { IsClipboardFormatAvailable(cf_hist) }.is_ok() {
        if unsafe { OpenClipboard(hwnd) }.is_ok() {
            let mut blocked = false;
            if let Ok(hdata) = unsafe { GetClipboardData(cf_hist) } {
                let hglobal = windows::Win32::Foundation::HGLOBAL(hdata.0);
                if unsafe { windows::Win32::System::Memory::GlobalSize(hglobal) } >= 4 {
                    let ptr = unsafe { windows::Win32::System::Memory::GlobalLock(hglobal) } as *const u32;
                    if !ptr.is_null() {
                        if unsafe { *ptr } == 0 {
                            blocked = true;
                        }
                        let _ = unsafe { windows::Win32::System::Memory::GlobalUnlock(hglobal) };
                    }
                }
            }
            let _ = unsafe { CloseClipboard() };
            if blocked {
                return true;
            }
        }
    }
    false
}

fn read_clipboard_unicode_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd).is_ok() {
            let mut result = None;
            if let Ok(hdata) = GetClipboardData(13) {
                result = read_wide_from_hglobal(windows::Win32::Foundation::HGLOBAL(hdata.0));
            }
            let _ = CloseClipboard();
            result
        } else {
            None
        }
    }
}

/// Brings the application corresponding to `app_name` to the foreground (e.g. WhatsApp, Antigravity, Spotify).
/// This runs asynchronously on a background worker thread to completely decouple from the UI thread,
/// preventing any re-entrant mutex deadlocks or Win32 message stalls.
pub fn activate_application(app_name: &str) {
    system::app_launcher::launch_or_activate_app(app_name);
}

#[inline]
fn island_phys_dims(scale: f32) -> (usize, usize) {
    let s = scale.clamp(0.75, 3.0);
    (
        ((CANVAS_W as f32) * s).round().max(1.0) as usize,
        ((CANVAS_H as f32) * s).round().max(1.0) as usize,
    )
}

#[inline]
fn dock_phys_dims(mon: &system::MonitorInfo, scale: f32) -> (usize, usize) {
    let s = scale.clamp(0.75, 3.0);
    let mon_w = (mon.rect.right - mon.rect.left).max(320) as usize;
    let w = (((ui::DOCK_CANVAS_W as f32) * s).round().max(1.0) as usize).min(mon_w);
    let h = ((ui::DOCK_CANVAS_H as f32) * s).round().max(1.0) as usize;
    (w, h)
}

#[inline]
fn tray_phys_dims(scale: f32) -> (usize, usize) {
    let s = scale.clamp(0.75, 3.0);
    (
        ((ui::TRAY_CANVAS_W as f32) * s).round().max(1.0) as usize,
        ((ui::TRAY_CANVAS_H as f32) * s).round().max(1.0) as usize,
    )
}

#[inline]
fn compute_island_origin(mon: &system::MonitorInfo, phys_w: usize) -> (i32, i32) {
    let mon_w = mon.rect.right - mon.rect.left;
    let x = mon.rect.left + (mon_w - phys_w as i32) / 2;
    let y = mon.rect.top;
    (x, y)
}

#[inline]
fn compute_dock_origin(mon: &system::MonitorInfo, phys_w: usize, phys_h: usize) -> (i32, i32) {
    let mon_w = mon.rect.right - mon.rect.left;
    let x = mon.rect.left + (mon_w - phys_w as i32) / 2;
    let y = mon.rect.bottom - phys_h as i32;
    (x, y)
}

#[inline]
fn compute_tray_origin(mon: &system::MonitorInfo, phys_w: usize, phys_h: usize) -> (i32, i32) {
    let x = mon.rect.right - phys_w as i32;
    let y = mon.rect.bottom - phys_h as i32;
    (x, y)
}

fn relocate_and_scale_island(hwnd: HWND, mon: &system::MonitorInfo) {
    let mut swp_target: Option<(i32, i32, i32, i32)> = None;
    let mut moved_or_resized = false;

    if let Ok(mut lock) = APP.lock() {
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
                    app.pixel_buffer.resize_with_phys_and_scale(phys_w, phys_h, scale);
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

    if let Some((tx, ty, tw, th)) = swp_target {
        unsafe {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, tx, ty, tw, th, SWP_NOACTIVATE);
        }
    }

    if moved_or_resized {
        if let Ok(mut lock) = APP.lock() {
            if let Some(app) = lock.as_mut() {
                refresh_monitor_hz(hwnd, app);
                capture_backdrop_for_mode(app);
                wake_animation(hwnd, app);
            }
        }
    }
}

fn relocate_dock_for_monitor(island_hwnd: HWND, mon: &system::MonitorInfo) {
    let mut dock_move: Option<(HWND, i32, i32, i32, i32)> = None;
    let mut tray_move: Option<(HWND, i32, i32, i32, i32)> = None;

    if let Ok(mut lock) = APP.lock() {
        if let Some(app) = lock.as_mut() {
            let target_scale = system::display::effective_scale_for_monitor(mon, app.ui_scale_pref);
            let (dw, dh) = dock_phys_dims(mon, target_scale);
            let (target_dx, target_dy) = compute_dock_origin(mon, dw, dh);
            let (tw, th) = tray_phys_dims(target_scale);
            let (target_tx, target_ty) = compute_tray_origin(mon, tw, th);

            let mut moved_any = false;
            if let Some(dock) = app.dock.as_mut() {
                dock.last_mon_rect = mon.rect;
                dock.last_work_rect = mon.work_rect;
                let pos_changed = dock.window.win_x != target_dx || dock.window.win_y != target_dy;
                let size_changed = dock.window.width != dw
                    || dock.window.height != dh
                    || (dock.dpi_scale - target_scale).abs() > 0.01;
                if pos_changed || size_changed {
                    dock.window.win_x = target_dx;
                    dock.window.win_y = target_dy;
                    if size_changed {
                        dock.window.resize_buffers(dw, dh, target_scale);
                        dock.pixel_buffer.resize_with_phys_and_scale(dw, dh, target_scale);
                        dock.ui.resize_backdrop(dw, dh, target_scale);
                    }
                    dock.dpi_scale = target_scale;
                    DOCK_DPI_SCALE_X100.store((target_scale * 100.0).round() as u32, Ordering::Relaxed);
                    dock.ui.invalidate_luminance_cache();
                    dock.dirty = true;
                    dock_move = Some((dock.window.hwnd, target_dx, target_dy, dw as i32, dh as i32));
                    moved_any = true;
                }
            }
            if let Some(tray) = app.tray.as_mut() {
                tray.last_mon_rect = mon.rect;
                tray.last_work_rect = mon.work_rect;
                let pos_changed = tray.window.win_x != target_tx || tray.window.win_y != target_ty;
                let size_changed = tray.window.width != tw
                    || tray.window.height != th
                    || (tray.dpi_scale - target_scale).abs() > 0.01;
                if pos_changed || size_changed {
                    tray.window.win_x = target_tx;
                    tray.window.win_y = target_ty;
                    if size_changed {
                        tray.window.resize_buffers(tw, th, target_scale);
                        tray.pixel_buffer.resize_with_phys_and_scale(tw, th, target_scale);
                        tray.ui.resize_backdrop(tw, th, target_scale);
                    }
                    tray.dpi_scale = target_scale;
                    TRAY_DPI_SCALE_X100.store((target_scale * 100.0).round() as u32, Ordering::Relaxed);
                    tray.ui.invalidate_luminance_cache();
                    tray.dirty = true;
                    tray_move = Some((tray.window.hwnd, target_tx, target_ty, tw as i32, th as i32));
                    moved_any = true;
                }
            }
            if moved_any {
                wake_dock_animation(island_hwnd, app);
            }
        }
    }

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
        if let Ok(mut lock) = APP.lock() {
            if let Some(app) = lock.as_mut() {
                if let (Some(dock), Some(d_hz)) = (app.dock.as_mut(), d_hz_opt) {
                    dock.monitor_hz = d_hz;
                }
                if let (Some(tray), Some(t_hz)) = (app.tray.as_mut(), t_hz_opt) {
                    tray.monitor_hz = t_hz;
                }
            }
        }
    }
}

fn sync_dock_runtime(island_hwnd: HWND) {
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

    if let Ok(mut lock) = APP.lock() {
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

    let mon_opt = if let Ok(mut lock) = APP.lock() {
        lock.as_mut().map(|app| {
            app.display_manager.refresh();
            app.display_manager
                .get_target_monitor(Some(cursor_pt))
                .unwrap_or_else(|| fallback_mon.clone())
        })
    } else {
        None
    };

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
        if let Ok(mut lock) = APP.lock() {
            if let Some(app) = lock.as_mut() {
                let mut attached = false;
                if let Some(d) = new_dock {
                    if app.dock_config.enabled && app.dock.is_none() {
                        if d.window.has_gpu_backdrop() {
                            if app.dock_config.show_in_screenshots {
                                app.host_backdrop_verify_at =
                                    Some(Instant::now() + std::time::Duration::from_millis(550));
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
                    if app.dock_config.enabled && app.dock_config.show_system_tray && app.tray.is_none() {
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
        if attached_tray {
            system::dock::request_tray_hidden_icons_probe(island_hwnd, true);
        }
    } else if let Some(mon) = mon_opt {
        relocate_dock_for_monitor(island_hwnd, &mon);
    }
}

#[derive(Clone, Copy)]
enum DockSettingToggle {
    SmartAutoHide,
    Magnification,
    ReimportPins,
    ShowInScreenshots,
    ShowSystemTray,
    TrayUse24h,
}

fn apply_dock_setting_toggle(app: &mut App, toggle: DockSettingToggle) -> bool {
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

fn build_dock_settings_items(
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

fn execute_dock_menu_command(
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
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    match val {
                        3003 => {
                            if let Some(pi) = clicked_item.as_ref().and_then(|i| i.pinned_index) {
                                app.dock_config.unpin_app(pi);
                                app.dock_needs_item_sync = true;
                            }
                        }
                        3006 => {
                            if let Some(ref item) = clicked_item {
                                app.dock_config
                                    .add_pinned_app_from_running(&item.target_path, &item.label);
                                app.dock_needs_item_sync = true;
                            }
                        }
                        3010 => {
                            need_sync_runtime =
                                apply_dock_setting_toggle(app, DockSettingToggle::SmartAutoHide);
                        }
                        3011 => {
                            need_sync_runtime =
                                apply_dock_setting_toggle(app, DockSettingToggle::Magnification);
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
        }
        _ => {}
    }

    if !need_sync_runtime
        && !matches!(cmd_id, 3003 | 3006 | 3010 | 3011 | 3013 | 3014 | 3015 | 3016)
    {
        if let Ok(mut lock) = APP.lock() {
            if let Some(app) = lock.as_mut() {
                app.reset_physics_dt_next = true;
                wake_dock_animation(island_hwnd, app);
            }
        }
    }

    if need_sync_runtime {
        sync_dock_runtime(island_hwnd);
    }
}

fn execute_tray_menu_command(island_hwnd: HWND, cmd_id: u32) {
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
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if app.tray_unread_notifications {
                        app.tray_unread_notifications = false;
                        if let Some(t) = app.tray.as_mut() {
                            t.dirty = true;
                        }
                    }
                }
            }
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                    windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                );
            }
            system::dock::spawn_open_notification_center();
        }
        5012 => {
            let tray_anchor = APP.lock().ok().and_then(|g| {
                g.as_ref().and_then(|app| {
                    app.tray.as_ref().map(|t| {
                        t.ui.hidden_chevron_anchor_screen(
                            t.window.win_x,
                            t.window.win_y,
                            t.dpi_scale,
                        )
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
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    need_sync_runtime =
                        apply_dock_setting_toggle(app, DockSettingToggle::TrayUse24h);
                    app.reset_physics_dt_next = true;
                    wake_dock_animation(island_hwnd, app);
                }
            }
        }
        5021 | 3016 => {
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    need_sync_runtime =
                        apply_dock_setting_toggle(app, DockSettingToggle::ShowSystemTray);
                    app.reset_physics_dt_next = true;
                    wake_dock_animation(island_hwnd, app);
                }
            }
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
        if let Ok(mut lock) = APP.lock() {
            if let Some(app) = lock.as_mut() {
                app.reset_physics_dt_next = true;
                wake_dock_animation(island_hwnd, app);
            }
        }
    }
}

fn maybe_refresh_media_volume(app: &App) {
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

fn execute_island_menu_command(hwnd: HWND, cmd_id: u32) {
    if cmd_id == 1058 {
        let target_enabled = !system::startup::is_auto_start_enabled();
        let res = system::startup::set_auto_start(target_enabled);
        if let Ok(mut lock) = APP.lock() {
            if let Some(app) = lock.as_mut() {
                match res {
                    Ok(()) if target_enabled => {
                        app.island_state.show_banner(
                            "Startup".to_string(),
                            "Run on Startup Enabled".to_string(),
                            "NotDynamicIsland will launch automatically at sign-in.".to_string(),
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
        return;
    }
    if cmd_id == 1099 {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    }
    if cmd_id == 1034 {
        let updater_opt = APP
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|app| app.update_manager.clone()));
        if let Some(updater) = updater_opt {
            updater.trigger_from_menu();
        }
        return;
    }
    if cmd_id == 1036 {
        let mut focus_island = false;
        if let Ok(mut lock) = APP.lock() {
            if let Some(app) = lock.as_mut() {
                app.island_state.select_page(ExpandedPage::Weather);
                app.island_state.start_weather_city_input();
                wake_animation(hwnd, app);
                focus_island = true;
            }
        }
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
    if let Ok(mut lock) = APP.lock() {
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
                    } else if matches!(app.island_state.mode, IslandMode::Expanded(_) | IslandMode::Lyrics) {
                        app.island_state.mode = IslandMode::Closed;
                    } else {
                        app.island_state.mode = IslandMode::Expanded(app.island_state.active_page);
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
                        let snap_lyrics = if matches!(app.island_state.mode, IslandMode::Lyrics) {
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
                        if let Some(path) = system::screenshot::save_island_screenshot(&pixels, w, h)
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
    if need_dock_sync {
        sync_dock_runtime(hwnd);
    }
    if let Some(mon) = relocate_mon {
        relocate_and_scale_island(hwnd, &mon);
        relocate_dock_for_monitor(hwnd, &mon);
    }
}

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
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if let Some(dock) = app.dock.as_mut() {
                        capture = dock.ui.begin_pointer_down(lx, ly);
                    }
                }
            }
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
            let mut open_switcher_spec: Option<(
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
            )> = None;

            if let Ok(mut lock) = APP.lock() {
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
                            if cur_open_id.is_some() && app.dock_switcher_close_deadline.is_none() {
                                app.dock_switcher_close_deadline =
                                    Some(Instant::now() + std::time::Duration::from_millis(200));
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
            if close_switcher {
                ui::dock_switcher::close();
            } else if let Some((iid, lbl, ax, ay, wins, icon_opt, spref, tp, sg, tr)) = open_switcher_spec {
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
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_CAPTURECHANGED => {
            DOCK_TRACKING_MOUSE.store(false, Ordering::SeqCst);
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let ds = DOCK_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let lx = (((lparam.0 & 0xFFFF) as i16) as f32) / ds;
            let ly = ((((lparam.0 >> 16) & 0xFFFF) as i16) as f32) / ds;
            let mut action = ui::DockReleaseAction::None;
            let mut clicked_item: Option<system::dock::DockItem> = None;
            let mut switcher_toggle_spec: Option<(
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
            )> = None;
            let mut close_switcher_now = false;
            if let Ok(mut lock) = APP.lock() {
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
                                        } else if let Some((ax, ay)) = dock
                                            .ui
                                            .hovered_slot_anchor_screen(dock.window.win_x, dock.window.win_y, idx)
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
                        ui::DockReleaseAction::ActivateItem(_) | ui::DockReleaseAction::ClickStart
                    ) {
                        app.dock_post_action_sync_at =
                            Some(Instant::now() + std::time::Duration::from_millis(280));
                    }
                    wake_dock_animation(island_hwnd, app);
                }
            }
            // Release capture AFTER end_pointer_up so synchronous WM_CAPTURECHANGED cannot cancel drag prematurely
            unsafe {
                let _ = ReleaseCapture();
            }
            DOCK_TRACKING_MOUSE.store(false, Ordering::SeqCst);
            if close_switcher_now {
                ui::dock_switcher::close();
            } else if let Some((iid, lbl, ax, ay, wins, icon_opt, spref, tp, sg, tr)) = switcher_toggle_spec {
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
                            let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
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

            let snapshot = if let Ok(lock) = APP.lock() {
                lock.as_ref().map(|app| {
                    let target = app.dock.as_ref().and_then(|dock| {
                        dock.ui
                            .hit_test_target(client_pt.x as f32 / ds, client_pt.y as f32 / ds)
                    });
                    let item = match (target, app.dock.as_ref()) {
                        (Some(ui::DockHitTarget::App(idx)), Some(dock)) => dock.ui.items.get(idx).cloned(),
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
            };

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
                            show_tray,
                            smart_auto,
                            magnify,
                            show_shots,
                            true,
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
                if let Ok(mut lock) = APP.lock() {
                    if let Some(app) = lock.as_mut() {
                        for i in 0..count {
                            let mut buf = vec![0u16; 1024];
                            let len = DragQueryFileW(hdrop, i, Some(&mut buf));
                            if len > 0 {
                                let p = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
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
            if let Ok(mut lock) = APP.lock() {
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
            if tray_hover_changed {
                system::dock::request_tray_hidden_icons_probe(island_hwnd, false);
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            TRAY_TRACKING_MOUSE.store(false, Ordering::SeqCst);
            if let Ok(mut lock) = APP.lock() {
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
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    let zone = app
                        .tray
                        .as_ref()
                        .and_then(|t| t.ui.hit_test_zone(lx, ly));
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
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let ts = TRAY_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let lx = (((lparam.0 & 0xFFFF) as i16) as f32) / ts;
            let ly = ((((lparam.0 >> 16) & 0xFFFF) as i16) as f32) / ts;
            let mut clicked_zone: Option<ui::TrayZone> = None;
            let mut tray_anchor: Option<(i32, i32)> = None;
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    clicked_zone = app
                        .tray
                        .as_ref()
                        .and_then(|t| t.ui.hit_test_zone(lx, ly));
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
            let zone = APP
                .lock()
                .ok()
                .and_then(|g| g.as_ref().and_then(|a| a.tray.as_ref().and_then(|t| t.ui.hit_test_zone(lx, ly))));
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
            let zone = APP.lock().ok().and_then(|g| {
                g.as_ref().and_then(|a| {
                    a.tray
                        .as_ref()
                        .and_then(|t| t.ui.hit_test_zone(pt.x as f32 / ts, pt.y as f32 / ts))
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

            let snapshot = if let Ok(lock) = APP.lock() {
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
            };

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
                        show_tray,
                        smart_auto,
                        magnify,
                        show_shots,
                        true,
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

fn tick_animation_frame(hwnd: HWND) {
    tick_animation_frame_impl(hwnd, false);
}

fn tick_animation_frame_impl(hwnd: HWND, try_only: bool) {
    let lock_res = if try_only {
        APP.try_lock().ok()
    } else {
        APP.lock().ok()
    };
    if let Some(mut lock) = lock_res {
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
            let dt = compute_physics_dt(raw_dt, app.is_animating, reset_dt, app.monitor_hz);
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
                    crate::system::timer::TimerMode::Stopwatch => "Stopwatch stopped.".to_string(),
                };
                app.island_state
                    .show_notification(ui::NotificationKind::TimerCompleted { message: msg }, 4500);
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
            if !try_only && !app.backdrop_heal_deadlines.is_empty() {
                if app.backdrop_heal_deadlines.iter().any(|&dl| now >= dl) {
                    app.backdrop_heal_deadlines.retain(|&dl| dl > now);
                    need_backdrop_heal = true;
                }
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
                        if app.dock_config.show_in_screenshots && !app.host_backdrop_black_detected {
                            if let Some(ref dock) = app.dock {
                                if dock.window.has_gpu_backdrop() {
                                    if let Some(strip_rect) = dock.ui.glass_top_strip_screen_rect(
                                        dock.window.win_x,
                                        dock.window.win_y,
                                        dock.dpi_scale,
                                    ) {
                                        let side_lum = dock
                                            .ui
                                            .glass_side_strip_screen_rect(
                                                dock.window.win_x,
                                                dock.window.win_y,
                                                dock.dpi_scale,
                                            )
                                            .map(render::backdrop::sample_screen_rect_luminance);
                                        let above_lum = dock
                                            .ui
                                            .luminance_sample_screen_rect(
                                                dock.window.win_x,
                                                dock.window.win_y,
                                                dock.dpi_scale,
                                                true,
                                            )
                                            .map(render::backdrop::sample_screen_rect_luminance);
                                        let post_lum = render::backdrop::sample_screen_rect_luminance(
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
                                        (if app.island_state.privacy.camera_active { 12.0 } else { 0.0 })
                                            + (if app.island_state.privacy.mic_active { 12.0 } else { 0.0 });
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
                                            app.island_state.resting_lyric_last_shrink = Some(now);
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
            let is_shelf_drop_hover_moving = app.island_state.shelf_drop_hover_spring.update(dt);
            let is_shelf_drop_flash_moving = app.island_state.shelf_drop_flash_spring.update(dt);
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
                    SUB_MIN_X.store(((sub_x - hit_margin) * island_scale).floor() as i32, Ordering::Relaxed);
                    SUB_MAX_X.store(((sub_x + sub_w + hit_margin) * island_scale).ceil() as i32, Ordering::Relaxed);
                    SUB_MIN_Y.store(((sub_y - hit_margin) * island_scale).floor() as i32, Ordering::Relaxed);
                    SUB_MAX_Y.store(((sub_y + sub_h + hit_margin) * island_scale).ceil() as i32, Ordering::Relaxed);
                } else {
                    SUB_MIN_X.store(0, Ordering::Relaxed);
                    SUB_MAX_X.store(0, Ordering::Relaxed);
                }
            } else {
                SUB_MIN_X.store(0, Ordering::Relaxed);
                SUB_MAX_X.store(0, Ordering::Relaxed);
            }

            IS_DRAGGING_SLIDER.store(
                app.island_state.is_dragging_slider || app.island_state.is_dragging_media_volume,
                Ordering::Relaxed,
            );

            // Get cursor position in logical DIPs for hover states
            let mut cursor_pt = POINT::default();
            let cursor_pos = unsafe {
                if GetCursorPos(&mut cursor_pt).is_ok() {
                    let _ = ScreenToClient(hwnd, &mut cursor_pt);
                    Some((cursor_pt.x as f32 / island_scale, cursor_pt.y as f32 / island_scale))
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
                            Arc::clone(
                                EMPTY_LYRICS
                                    .get_or_init(|| Arc::new(system::lyrics::SyncedLyrics::default())),
                            ),
                        )
                    });

                // Smooth lyrics manual scroll & recenter
                if let Some(until) = app.island_state.lyrics_manual_until {
                    if now >= until {
                        app.island_state.lyrics_manual_until = None;
                    }
                }
                if app.island_state.lyrics_manual_until.is_none() {
                    app.island_state.lyrics_manual_scroll +=
                        (0.0 - app.island_state.lyrics_manual_scroll) * (dt * 6.0).min(1.0);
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
                app.island_state.lyrics_scroll_y +=
                    (target_lyric_y - app.island_state.lyrics_scroll_y) * (dt * 12.0).min(1.0);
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
                cur_fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                fg_changed = cur_fg != app.last_foreground_hwnd;
                if fg_changed {
                    app.last_foreground_hwnd = cur_fg;
                    app.luminance_reprobe_at = Some(now + std::time::Duration::from_millis(140));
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

            let is_open_or_hovered = app.island_state.is_hovered || app.island_state.is_pinned_open;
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
                            ui::IslandShape::TopNotch => BackdropClipShape::TopNotch { x, w, h, r },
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
                let target_main_clip = make_clip(tx, ty, tw, th, tr)
                    .map(|(sh, a)| (sh.scaled(island_scale), a));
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
                let reprobe_due = app
                    .luminance_reprobe_at
                    .map(|t| now >= t)
                    .unwrap_or(false);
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

                if !in_modal_shelf_drag && now.duration_since(app.last_backdrop_capture) >= min_interval {
                    if app.luminance_probe.is_some() {
                        request_async_luminance_probe(app, now, fg_changed);
                    } else {
                        app.backdrop
                            .capture_luminance_only(app.window.win_x, app.window.win_y);
                        app.last_backdrop_capture = now;
                        let bg_is_light =
                            app.backdrop.get_region_luminance(cur_x, cur_y, cur_w, cur_h) > 135.0;
                        let sub_is_light = sub_geom
                            .map(|(sx, sy, sw, sh, _, _)| {
                                app.backdrop.get_region_luminance(sx, sy, sw, sh) > 135.0
                            })
                            .unwrap_or(app.last_sub_is_light);
                        if bg_is_light != app.last_bg_is_light || sub_is_light != app.last_sub_is_light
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
                let should_render = kinetic_ready || ambient_ready || app.dirty_frame || timed_out;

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
                            app.window
                                .update_layered_surface(&app.pixel_buffer.data, Some(wave_dirty));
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
                                app.pixel_buffer
                                    .clear_rect(window::gpu_backdrop::union_dirty_rect(prev, cur));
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
                if !in_modal_shelf_drag && now.duration_since(app.last_backdrop_capture) >= min_interval {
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
                                    (Some(ui::DockHitTarget::App(idx)), Some(oid)) => d
                                        .ui
                                        .items
                                        .get(idx)
                                        .map(|it| it.id == oid)
                                        .unwrap_or(false),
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
                                || system::dock::is_hwnd_behind_foreground(dock.window.hwnd, cur_fg))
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
                                || system::dock::is_hwnd_behind_foreground(tray.window.hwnd, cur_fg))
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
                        .map(|d| d.ui.dragging_index.is_some() || d.ui.reveal_spring.current <= 0.25)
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
                    } else if now.duration_since(start) >= std::time::Duration::from_millis(180) {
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
                        if let Some((item_id, app_label, ax, ay, windows, icon_key)) = found_spec {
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
                } else if dock_is_kinetic || tray_is_kinetic {
                    app.dock
                        .as_ref()
                        .map(|d| d.monitor_hz.clamp(60, 60))
                        .or_else(|| app.tray.as_ref().map(|t| t.monitor_hz.clamp(60, 60)))
                        .unwrap_or(60)
                } else if shows_audio_wave
                    && !app.island_state.assistant.is_thinking
                    && !app.island_state.is_external_drag_over
                {
                    30
                } else {
                    60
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
}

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
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if let Some(ref dock) = app.dock {
                        dock_hwnd_opt = Some(dock.window.hwnd);
                        app.dock_needs_item_sync = true;
                    }
                    if let Some(ref tray) = app.tray {
                        tray_hwnd_opt = Some(tray.window.hwnd);
                        app.dock_needs_item_sync = true;
                    }
                    let cur_fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                    if cur_fg != app.last_foreground_hwnd {
                        app.last_foreground_hwnd = cur_fg;
                        retarget_fg_hwnd = Some(cur_fg);
                        if ui::dock_switcher::is_open() && !ui::dock_switcher::is_pointer_inside() {
                            close_switcher_on_fg = true;
                            app.dock_switcher_pending = None;
                            app.dock_switcher_close_deadline = None;
                        }

                        // In FollowCursor mode: if user focused an app on another monitor, relocate island & dock immediately
                        if app.display_manager.target == DisplayTarget::FollowCursor {
                            let mut cursor_pt = POINT::default();
                            let _ = unsafe { GetCursorPos(&mut cursor_pt) };
                            if let Some(mon) = app.display_manager.get_target_monitor(Some(cursor_pt)) {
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
        if let Ok(mut lock) = APP.lock() {
            if let Some(app) = lock.as_mut() {
                schedule_backdrop_heals(app, Instant::now(), &[1500]);
                wake_animation(hwnd, app);
            }
        }
        system::dock::enforce_hidden_taskbar_if_enabled();
        return LRESULT(0);
    }

    match msg {
        WM_HOTKEY => {
            if (wparam.0 as i32) == HOTKEY_AI_ASSISTANT_ID {
                if let Ok(mut lock) = APP.lock() {
                    if let Some(app) = lock.as_mut() {
                        let is_already_on_assistant = app.island_state.mode == IslandMode::Expanded(ExpandedPage::Assistant);
                        if is_already_on_assistant && app.island_state.is_pinned_open {
                            // Toggle closed if hotkey is pressed while already pinned open
                            app.island_state.is_pinned_open = false;
                            app.island_state.assistant.is_input_active = false;
                            app.island_state.restore_previous_mode();
                        } else {
                            // Expand directly to Groq AI Assistant and auto-focus prompt input
                            app.island_state.select_page(ExpandedPage::Assistant);
                            app.island_state.assistant.is_input_active = true;
                            app.island_state.is_pinned_open = true;
                            app.island_state.unhover_deadline = None;
                            unsafe {
                                let _ = BringWindowToTop(hwnd);
                                let _ = SetForegroundWindow(hwnd);
                                let _ = SetFocus(hwnd);
                            }
                        }
                        wake_animation(hwnd, app);
                    }
                }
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

            if let Ok(mut lock) = APP.lock() {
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
                            if bar_rect.contains(cx, cy) && app.island_state.media_info.duration_secs > 0 {
                                app.island_state.is_dragging_slider = true;
                                let frac = ((cx - progress_x) / progress_w).clamp(0.0, 1.0);
                                let seek_secs = (frac * app.island_state.media_info.duration_secs as f32) as u32;
                                app.island_state.drag_seek_secs = Some(seek_secs);
                                unsafe {
                                    let _ = SetCapture(hwnd);
                                }
                                wake_animation(hwnd, app);
                                return LRESULT(0);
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
                                    return LRESULT(0);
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
                            if bar_rect.contains(cx, cy) && app.island_state.media_info.duration_secs > 0 {
                                app.island_state.is_dragging_slider = true;
                                let frac = ((cx - progress_x) / progress_w).clamp(0.0, 1.0);
                                let seek_secs = (frac * app.island_state.media_info.duration_secs as f32) as u32;
                                app.island_state.drag_seek_secs = Some(seek_secs);
                                unsafe {
                                    let _ = SetCapture(hwnd);
                                }
                                wake_animation(hwnd, app);
                                return LRESULT(0);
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
                            let card_rect = app.layout.get_shelf_card_rect(i, item_count, cur_x, cur_y, cur_w);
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
                        let input_rect = Rect { x: right_x, y: cur_y + 92.0, w: 146.0, h: 26.0 };
                        if !input_rect.contains(cx, cy) {
                            app.island_state.todo.commit_input();
                            wake_animation(hwnd, app);
                        }
                    }
                }
            }
            LRESULT(0)
        }

        WM_CAPTURECHANGED => {
            if let Ok(mut lock) = APP.try_lock() {
                if let Some(app) = lock.as_mut() {
                    app.island_state.pending_shelf_drag = None;
                    app.island_state.is_dragging_slider = false;
                    app.island_state.is_dragging_media_volume = false;
                    app.island_state.drag_media_volume = None;
                    IS_DRAGGING_SLIDER.store(false, Ordering::Relaxed);
                    app.island_state.is_color_picker_active = false;
                }
            }
            LRESULT(0)
        }

        WM_MOUSEMOVE => {
            let s = ISLAND_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let cx = ((lparam.0 & 0xFFFF) as i16 as f32) / s;
            let cy = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / s;

            // Non-blocking try_lock avoids stalling the OS mouse input thread
            let mut shelf_drag_item: Option<system::shelf::ShelfItem> = None;
            if let Ok(mut lock) = APP.try_lock() {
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

            if let Some(item) = shelf_drag_item {
                system::shelf::start_drag_drop(hwnd, &item);
                let mut cur_pt = POINT::default();
                let has_pt = unsafe { GetCursorPos(&mut cur_pt) }.is_ok();
                if has_pt {
                    unsafe {
                        let _ = ScreenToClient(hwnd, &mut cur_pt);
                    }
                }
                if let Ok(mut lock) = APP.lock() {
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
                                && ly <= app.springs.y.current + app.springs.height.current + 6.0;
                            if !inside {
                                app.island_state.on_mouse_leave();
                            }
                        }
                        wake_animation(hwnd, app);
                    }
                }
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let s = ISLAND_DPI_SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
            let cx = ((lparam.0 & 0xFFFF) as i16 as f32) / s;
            let cy = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / s;
            let mut app_to_activate: Option<String> = None;
            let mut open_screenshot_markup: Option<Option<std::path::PathBuf>> = None;
            let mut updater_for_confirm: Option<UpdateManager> = None;

            if let Ok(mut lock) = APP.lock() {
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
                        return LRESULT(0);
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
                        return LRESULT(0);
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
                        return LRESULT(0);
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
                                ui::NotificationKind::ColorPicked { hex: c.hex(), rgb: c.rgb_string() },
                                3500,
                            );
                        }
                        wake_animation(hwnd, app);
                        return LRESULT(0);
                    }

                    let action = app.layout.handle_click(cx, cy);

                    // If assistant input is active and click is not focusing or submitting it, unfocus input
                    if app.island_state.assistant.is_input_active
                        && !matches!(action, Some(ClickAction::AssistantFocusInput | ClickAction::AssistantSubmitPrompt))
                    {
                        app.island_state.assistant.is_input_active = false;
                        wake_animation(hwnd, app);
                    }

                    match action {
                        Some(ClickAction::PrevPage) => {
                            app.island_state.cycle_page(false);
                            if app.island_state.active_page == ExpandedPage::Weather && app.island_state.weather.is_stale() {
                                if let Some(wm) = &app.weather_manager {
                                    wm.trigger_refresh();
                                }
                            }
                            maybe_refresh_media_volume(app);
                            wake_animation(hwnd, app);
                        }
                        Some(ClickAction::NextPage) => {
                            app.island_state.cycle_page(true);
                            if app.island_state.active_page == ExpandedPage::Weather && app.island_state.weather.is_stale() {
                                if let Some(wm) = &app.weather_manager {
                                    wm.trigger_refresh();
                                }
                            }
                            maybe_refresh_media_volume(app);
                            wake_animation(hwnd, app);
                        }
                        Some(ClickAction::SelectPage(page)) => {
                            if page == ExpandedPage::Weather && app.island_state.weather.is_stale() {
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
                                app.island_state.media_app_muted = !app.island_state.media_app_muted;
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
                                    "Fetching live forecast for current location...".to_string(),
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
                            let is_shift = unsafe { (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) as i16) < 0 };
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
                            app.island_state.weather_city_input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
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
                            let is_shift = unsafe { (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) as i16) < 0 };
                            let cur_x = app.springs.x.current;
                            let text_start_x = LayoutManager::assistant_input_text_start_x(cur_x);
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
                            let is_shift = unsafe { (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) as i16) < 0 };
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
                            app.island_state.todo.input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                            unsafe {
                                let _ = SetFocus(hwnd);
                            }
                            wake_animation(hwnd, app);
                        }
                        Some(ClickAction::CalendarFocusInput) => {
                            let is_shift = unsafe { (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) as i16) < 0 };
                            let cur_x = app.springs.x.current;
                            let text_start_x = LayoutManager::calendar_input_text_start_x(cur_x);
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
                            app.island_state.calendar.input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                            unsafe {
                                let _ = SetFocus(hwnd);
                            }
                            wake_animation(hwnd, app);
                        }
                        Some(ClickAction::AssistantSubmitPrompt) => {
                            if let Some(prompt) = app.island_state.assistant.commit_prompt() {
                                if !handle_assistant_local_command(&prompt, hwnd, app) {
                                    let history: Vec<system::assistant::ChatMessage> = if app.island_state.assistant.messages.len() > 1 {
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
                                    "Gemini Assistant".to_string(),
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
                                if matches!(app.island_state.mode, IslandMode::Notification(_)) {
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
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if app.island_state.is_color_picker_active {
                        app.island_state.is_color_picker_active = false;
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        wake_animation(hwnd, app);
                        return LRESULT(0);
                    }
                }
            }

            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                let start_with_windows = system::startup::is_auto_start_enabled();
                let snapshot = if let Ok(lock) = APP.lock() {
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
                };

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
                        rad(2000, "Follow Active Cursor", target == DisplayTarget::FollowCursor),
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
                        rad(2101, "100% (Compact)", scale_pref == UiScalePref::Fixed(100)),
                        rad(2102, "125% (2K Balanced)", scale_pref == UiScalePref::Fixed(125)),
                        rad(2103, "150% (Large)", scale_pref == UiScalePref::Fixed(150)),
                        rad(2104, "175%", scale_pref == UiScalePref::Fixed(175)),
                        rad(2105, "200% (4K Crisp)", scale_pref == UiScalePref::Fixed(200)),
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
                            if let Ok(mut lock) = APP.lock() {
                                if let Some(app) = lock.as_mut() {
                                    app.island_state.shelf.add(file.with_enter_anim());
                                    app.island_state.shelf_drop_flash_spring.snap_to(0.0);
                                    app.island_state.shelf_drop_flash_spring.set_target(1.0);
                                    app.island_state.select_page(ExpandedPage::Shelf);
                                    added_any = true;
                                }
                            }
                        }
                    }
                }
                DragFinish(hdrop);
                if added_any {
                    if let Ok(mut lock) = APP.lock() {
                        if let Some(app) = lock.as_mut() {
                            wake_animation(hwnd, app);
                        }
                    }
                }
            }
            LRESULT(0)
        }

        WM_CHAR => {
            let code = (wparam.0 & 0xFFFF) as u16;
            if let Ok(mut lock) = APP.lock() {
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
                                app.island_state.todo.input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                                wake_animation(hwnd, app);
                            }
                        } else if code == 22 {
                            // Ctrl+V: Paste from clipboard
                            if let Some(clip) = read_clipboard_unicode_text(hwnd) {
                                app.island_state.todo.input.insert_text(&clip);
                                let visible_w = LayoutManager::todo_input_visible_w();
                                app.island_state.todo.input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                                wake_animation(hwnd, app);
                            }
                        } else if code == 8 {
                            // Backspace
                            app.island_state.todo.input.backspace();
                            let visible_w = LayoutManager::todo_input_visible_w();
                            app.island_state.todo.input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                            wake_animation(hwnd, app);
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            if !ch.is_control() {
                                app.island_state.todo.input.insert_char(ch);
                                let visible_w = LayoutManager::todo_input_visible_w();
                                app.island_state.todo.input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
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
                            if let Some(clip) = app.island_state.calendar.input.selected_text() {
                                system::shelf::copy_text_to_clipboard(&clip);
                            }
                            wake_animation(hwnd, app);
                        } else if code == 24 {
                            // Ctrl+X: Cut selected
                            if let Some(clip) = app.island_state.calendar.input.selected_text() {
                                system::shelf::copy_text_to_clipboard(&clip);
                                app.island_state.calendar.input.delete_selection();
                                app.island_state.calendar.input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                                wake_animation(hwnd, app);
                            }
                        } else if code == 22 {
                            // Ctrl+V: Paste from clipboard
                            if let Some(clip) = read_clipboard_unicode_text(hwnd) {
                                app.island_state.calendar.input.insert_text(&clip);
                                app.island_state.calendar.input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                                wake_animation(hwnd, app);
                            }
                        } else if code == 8 {
                            // Backspace
                            app.island_state.calendar.input.backspace();
                            app.island_state.calendar.input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                            wake_animation(hwnd, app);
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            if !ch.is_control() {
                                app.island_state.calendar.input.insert_char(ch);
                                app.island_state.calendar.input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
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
                            if let Some(clip) = app.island_state.weather_city_input.selected_text() {
                                system::shelf::copy_text_to_clipboard(&clip);
                            }
                            wake_animation(hwnd, app);
                        } else if code == 24 {
                            if let Some(clip) = app.island_state.weather_city_input.selected_text() {
                                system::shelf::copy_text_to_clipboard(&clip);
                                app.island_state.weather_city_input.delete_selection();
                                app.island_state.weather_city_error = None;
                                app.island_state.weather_city_input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                                wake_animation(hwnd, app);
                            }
                        } else if code == 22 {
                            if let Some(clip) = read_clipboard_unicode_text(hwnd) {
                                app.island_state.weather_city_input.insert_text(&clip);
                                app.island_state.weather_city_error = None;
                                app.island_state.weather_city_input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                                wake_animation(hwnd, app);
                            }
                        } else if code == 8 {
                            app.island_state.weather_city_input.backspace();
                            app.island_state.weather_city_error = None;
                            app.island_state.weather_city_input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
                            wake_animation(hwnd, app);
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            if !ch.is_control() && !app.island_state.weather_city_searching {
                                app.island_state.weather_city_input.insert_char(ch);
                                app.island_state.weather_city_error = None;
                                app.island_state.weather_city_input.update_scroll(&app.text_renderer, 10.0, false, visible_w, 12.0);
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
                                    let history: Vec<system::assistant::ChatMessage> = if app.island_state.assistant.messages.len() > 1 {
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
                            if let Some(clip) = app.island_state.assistant.input.selected_text() {
                                system::shelf::copy_text_to_clipboard(&clip);
                            }
                            wake_animation(hwnd, app);
                        } else if code == 24 {
                            // Ctrl+X: Cut selected
                            if let Some(clip) = app.island_state.assistant.input.selected_text() {
                                system::shelf::copy_text_to_clipboard(&clip);
                                app.island_state.assistant.input.delete_selection();
                                app.island_state.assistant.input.update_scroll(&app.text_renderer, LayoutManager::ASSISTANT_INPUT_FONT_SIZE, false, visible_w, 16.0);
                                wake_animation(hwnd, app);
                            }
                        } else if code == 22 {
                            // Ctrl+V: Paste from clipboard
                            if let Some(clip) = read_clipboard_unicode_text(hwnd) {
                                app.island_state.assistant.input.insert_text(&clip);
                                app.island_state.assistant.input.update_scroll(&app.text_renderer, LayoutManager::ASSISTANT_INPUT_FONT_SIZE, false, visible_w, 16.0);
                                wake_animation(hwnd, app);
                            }
                        } else if code == 8 {
                            // Backspace
                            app.island_state.assistant.input.backspace();
                            app.island_state.assistant.input.update_scroll(&app.text_renderer, LayoutManager::ASSISTANT_INPUT_FONT_SIZE, false, visible_w, 16.0);
                            wake_animation(hwnd, app);
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            if !ch.is_control() {
                                app.island_state.assistant.input.insert_char(ch);
                                app.island_state.assistant.input.update_scroll(&app.text_renderer, LayoutManager::ASSISTANT_INPUT_FONT_SIZE, false, visible_w, 16.0);
                                wake_animation(hwnd, app);
                            }
                        }
                    }
                }
            }
            LRESULT(0)
        }

        WM_KEYDOWN => {
            let vk = (wparam.0 & 0xFFFF) as u32;
            let is_shift = unsafe { (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) as i16) < 0 };
            let is_ctrl = unsafe { (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) as i16) < 0 };

            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    let cur_w = app.springs.width.current;
                    let is_weather_input = app.island_state.weather_city_input_active;
                    let mut weather_deleted = false;
                    let (active_input, font_size, visible_w, scroll_margin) = if app.island_state.todo.is_input_active {
                        (Some(&mut app.island_state.todo.input), 10.0f32, LayoutManager::todo_input_visible_w(), 12.0f32)
                    } else if app.island_state.calendar.is_input_active {
                        (Some(&mut app.island_state.calendar.input), 10.0f32, LayoutManager::calendar_input_visible_w(cur_w), 12.0f32)
                    } else if is_weather_input {
                        (Some(&mut app.island_state.weather_city_input), 10.0f32, LayoutManager::weather_input_visible_w(), 12.0f32)
                    } else if app.island_state.assistant.is_input_active {
                        (Some(&mut app.island_state.assistant.input), LayoutManager::ASSISTANT_INPUT_FONT_SIZE, LayoutManager::assistant_input_visible_w(cur_w), 16.0f32)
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
                                input.update_scroll(&app.text_renderer, font_size, false, visible_w, scroll_margin);
                                wake_animation(hwnd, app);
                            }
                            0x27 => {
                                // VK_RIGHT
                                if is_ctrl {
                                    input.move_word_right(is_shift);
                                } else {
                                    input.move_right(is_shift);
                                }
                                input.update_scroll(&app.text_renderer, font_size, false, visible_w, scroll_margin);
                                wake_animation(hwnd, app);
                            }
                            0x24 => {
                                // VK_HOME
                                input.move_home(is_shift);
                                input.update_scroll(&app.text_renderer, font_size, false, visible_w, scroll_margin);
                                wake_animation(hwnd, app);
                            }
                            0x23 => {
                                // VK_END
                                input.move_end(is_shift);
                                input.update_scroll(&app.text_renderer, font_size, false, visible_w, scroll_margin);
                                wake_animation(hwnd, app);
                            }
                            0x2E => {
                                // VK_DELETE
                                input.delete();
                                input.update_scroll(&app.text_renderer, font_size, false, visible_w, scroll_margin);
                                weather_deleted = is_weather_input;
                                wake_animation(hwnd, app);
                            }
                            0x1B => {
                                // VK_ESCAPE
                                if app.island_state.is_pinned_open || app.island_state.assistant.is_input_active {
                                    app.island_state.is_pinned_open = false;
                                    app.island_state.assistant.is_input_active = false;
                                    app.island_state.restore_previous_mode();
                                    wake_animation(hwnd, app);
                                }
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
                                UpdateCardState::Available { .. } | UpdateCardState::Failed { .. }
                            )
                        )
                    {
                        app.island_state.dismiss_update_card();
                        wake_animation(hwnd, app);
                    }
                }
            }
            LRESULT(0)
        }

        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let fw_keys = (wparam.0 & 0xFFFF) as u16;
            let is_shift = (fw_keys & 0x0004) != 0
                || unsafe { (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) as i16) < 0 };
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if matches!(app.island_state.mode, IslandMode::Update(_)) {
                        return LRESULT(0);
                    }
                    if matches!(app.island_state.mode, IslandMode::Expanded(ExpandedPage::Weather))
                        && app.island_state.weather_city_input_active
                    {
                        return LRESULT(0);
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
                                if app.island_state.active_page == ExpandedPage::Weather && app.island_state.weather.is_stale() {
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
                    } else if let IslandMode::Expanded(ExpandedPage::ToDo) = app.island_state.mode {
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
                    } else if let IslandMode::Expanded(ExpandedPage::Calendar) = app.island_state.mode {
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
                    } else if let IslandMode::Expanded(ExpandedPage::Assistant) = app.island_state.mode {
                        let input_rect = LayoutManager::assistant_input_rect(cur_x, cur_y, cur_w);
                        let response_rect = LayoutManager::assistant_card_rect(cur_x, cur_y, cur_w);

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
                            let max_s = lines.len().saturating_sub(LayoutManager::ASSISTANT_VISIBLE_LINES);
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
                    } else if let IslandMode::Expanded(ExpandedPage::Music) = app.island_state.mode {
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
            LRESULT(0)
        }

        WM_MOUSEHWHEEL => {
            // Touchpad 2-finger horizontal swipe: clamped navigation ("mentok")
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if matches!(app.island_state.mode, IslandMode::Update(_)) {
                        return LRESULT(0);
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
                        if app.island_state.active_page == ExpandedPage::Weather && app.island_state.weather.is_stale() {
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
                        if app.island_state.active_page == ExpandedPage::Weather && app.island_state.weather.is_stale() {
                            if let Some(wm) = &app.weather_manager {
                                wm.trigger_refresh();
                            }
                        }
                        maybe_refresh_media_volume(app);
                        wake_animation(hwnd, app);
                    }
                }
            }
            LRESULT(0)
        }

        0x0008 | 0x0006 => {
            // WM_KILLFOCUS (0x0008) | WM_ACTIVATE (0x0006): dismiss input & unpin if click occurred outside
            let is_deactivating = msg == 0x0008 || (msg == 0x0006 && (wparam.0 & 0xFFFF) == 0);
            if is_deactivating {
                if let Ok(mut lock) = APP.lock() {
                    if let Some(app) = lock.as_mut() {
                        if app.island_state.todo.is_input_active {
                            app.island_state.todo.commit_input();
                            app.island_state.todo.is_input_active = false;
                        }
                        app.island_state.assistant.is_input_active = false;
                        app.island_state.calendar.is_input_active = false;
                        if app.island_state.weather_city_input_active && !app.island_state.weather_city_searching {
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
                            let in_island = lpx >= cur_x && lpx <= (cur_x + cur_w) && lpy >= min_y && lpy <= (cur_y + cur_h);
                            let in_sub = if let Some(sub) = &app.island_state.sub_notification {
                                let progress = app.island_state.sub_notif_spring.current;
                                if progress > 0.2 && !sub.is_dismissing {
                                    let sub_w = 340.0 + (400.0 - 340.0) * progress.min(1.0);
                                    let sub_h = 44.0;
                                    let sub_x = (CANVAS_W as f32 - sub_w) * 0.5;
                                    let sub_y = (cur_y + cur_h + 8.0) - (1.0 - progress.min(1.0)) * 18.0;
                                    lpx >= sub_x - 4.0 && lpx <= sub_x + sub_w + 4.0 && lpy >= sub_y - 4.0 && lpy <= sub_y + sub_h + 4.0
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
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        WM_APP_TODO_UPDATED => {
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    app.island_state.todo.load();
                    wake_animation(hwnd, app);
                }
            }
            LRESULT(0)
        }

        WM_CLIPBOARDUPDATE => {
            // Ignore if copy was internally triggered by NotDynamicIsland to avoid feedback loops
            if system::shelf::IS_INTERNAL_CLIPBOARD_COPY.swap(false, std::sync::atomic::Ordering::SeqCst) {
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
                            new_text = read_wide_from_hglobal(windows::Win32::Foundation::HGLOBAL(hdata.0));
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
                                let max_bytes = if is_png { 25 * 1024 * 1024 } else { 48 * 1024 * 1024 };
                                if size >= 32 && size <= max_bytes {
                                    let ptr = windows::Win32::System::Memory::GlobalLock(hglobal) as *const u8;
                                    if !ptr.is_null() {
                                        let slice = std::slice::from_raw_parts(ptr, size);
                                        new_image = Some((slice.to_vec(), is_png));
                                        let _ = windows::Win32::System::Memory::GlobalUnlock(hglobal);
                                    }
                                }
                            }
                            let _ = CloseClipboard();
                        }
                    }
                }
            }

            if !new_files.is_empty() {
                if let Ok(mut lock) = APP.lock() {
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
                            app.island_state.show_clipboard_pulse(first_name, count, ClipboardKind::File);
                            wake_animation(hwnd, app);
                        }
                    }
                }
            } else if let Some(text) = new_text {
                if let Ok(mut lock) = APP.lock() {
                    if let Some(app) = lock.as_mut() {
                        let clean_preview = text.replace('\n', " ").replace('\r', " ").trim().to_string();
                        let item = system::shelf::ShelfItem::from_text(text);
                        app.island_state.shelf.add(item);
                        app.island_state.show_clipboard_pulse(clean_preview, 1, ClipboardKind::Text);
                        wake_animation(hwnd, app);
                    }
                }
            } else if let Some((bytes, is_png)) = new_image {
                system::shelf::handle_clipboard_image_async(hwnd, bytes, is_png);
            }
            LRESULT(0)
        }

        WM_APP_VOLUME_CHANGED => {
            let fallback_level = (wparam.0 as u32).min(100);
            let fallback_muted = lparam.0 == 1;
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_APP_AUDIO_DEVICE_CHANGED => {
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_APP_MEDIA_CHANGED => {
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_APP_MEDIA_VOLUME_CHANGED => {
            let (available, vol_pct, muted) = unpack_media_volume_message(wparam, lparam);
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_POWERBROADCAST => {
            // PBT_POWERSETTINGCHANGE = 0x8013
            if wparam.0 == 0x8013 && lparam.0 != 0 {
                let pbs = unsafe { &*(lparam.0 as *const PowerBroadcastSetting) };
                if pbs.power_setting == system::brightness::GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS {
                    let level = if pbs.data_length >= 4 {
                        unsafe { *(pbs.data.as_ptr() as *const u32) }
                    } else if pbs.data_length >= 1 {
                        pbs.data[0] as u32
                    } else {
                        50
                    };
                    if let Ok(mut lock) = APP.lock() {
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
                } else if pbs.power_setting == system::power::GUID_ACDC_POWER_SOURCE
                    || pbs.power_setting == system::power::GUID_POWER_SAVING_STATUS
                    || pbs.power_setting == system::power::GUID_BATTERY_PERCENTAGE_REMAINING
                {
                    let status = PowerListener::query_power_status();
                    if let Ok(mut lock) = APP.lock() {
                        if let Some(app) = lock.as_mut() {
                            apply_power_status_update(hwnd, app, status);
                        }
                    }
                }
            } else {
                let status = PowerListener::query_power_status();
                if let Ok(mut lock) = APP.lock() {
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
            }
            LRESULT(0)
        }

        WM_APP_POWER_CHANGED => {
            let status = PowerListener::query_power_status();
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    apply_power_status_update(hwnd, app, status);
                }
            }
            LRESULT(0)
        }

        WM_APP_BRIGHTNESS_CHANGED => {
            let level = wparam.0 as u32;
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    app.island_state.set_brightness(level);
                    wake_animation(hwnd, app);
                }
            }
            LRESULT(0)
        }

        WM_APP_NOTIFICATION_ARRIVED => {
            let ptr = lparam.0 as *mut ToastNotificationPayload;
            if !ptr.is_null() {
                let payload = unsafe { Box::from_raw(ptr) };
                if let Ok(mut lock) = APP.lock() {
                    if let Some(app) = lock.as_mut() {
                        app.island_state.show_banner(payload.app_name, payload.title, payload.message);
                        if !app.tray_unread_notifications {
                            app.tray_unread_notifications = true;
                            if let Some(t) = app.tray.as_mut() {
                                t.dirty = true;
                            }
                        }
                        wake_animation(hwnd, app);
                    }
                }
            }
            LRESULT(0)
        }

        WM_APP_CAPSLOCK_CHANGED => {
            let enabled = wparam.0 == 1;
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    app.island_state.set_caps_lock(enabled);
                    wake_animation(hwnd, app);
                }
            }
            LRESULT(0)
        }

        system::audio::WM_APP_HEADPHONES_CHANGED => {
            let ptr = lparam.0 as *mut (String, u32, bool);
            if !ptr.is_null() {
                let (name, battery, connected) = unsafe { *Box::from_raw(ptr) };
                if let Ok(mut lock) = APP.lock() {
                    if let Some(app) = lock.as_mut() {
                        app.island_state.set_headphones(name, battery, connected);
                        wake_animation(hwnd, app);
                    }
                }
            }
            LRESULT(0)
        }

        WM_APP_PRIVACY_CHANGED => {
            if let Ok(mut lock) = APP.lock() {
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

                    let resolved_cam_app = if system::privacy::is_browser_app(&status.camera_app) {
                        system::privacy::detect_call_app_from_browser(&status.camera_exe)
                            .unwrap_or_else(|| status.camera_app.clone())
                    } else {
                        status.camera_app.clone()
                    };

                    // Automatic detection of active voice / video call in communication apps (Instagram, WhatsApp, Discord, Meet, etc.)
                    let is_call = (status.mic_active && system::privacy::is_call_app(&resolved_mic_app))
                        || (status.camera_active && system::privacy::is_call_app(&resolved_cam_app));

                    if is_call {
                        let is_video = status.camera_active;
                        let call_name = if status.mic_active && system::privacy::is_call_app(&resolved_mic_app) {
                            resolved_mic_app.clone()
                        } else if status.camera_active && system::privacy::is_call_app(&resolved_cam_app) {
                            resolved_cam_app.clone()
                        } else {
                            "Call".to_string()
                        };
                        app.island_state.set_call_active(true, is_video, call_name);
                    } else if app.island_state.active_call.is_active {
                        app.island_state.set_call_active(false, false, String::new());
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
            LRESULT(0)
        }

        WM_APP_NETWORK_CHANGED => {
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_APP_NETWORK_TOPOLOGY_CHANGED => {
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if let Some(wm) = &app.weather_manager {
                        wm.trigger_refresh();
                    }
                }
            }
            LRESULT(0)
        }

        WM_APP_TIME_TICK => {
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_APP_TRAY_NETWORK_CHANGED => {
            let kind = NetworkConnectionKind::from_u8(wparam.0 as u8);
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_APP_CALENDAR_UPDATED => {
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    app.island_state.calendar.on_sync_completed();
                    wake_animation(hwnd, app);
                }
            }
            LRESULT(0)
        }

        WM_APP_WEATHER_UPDATED => {
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_APP_WEATHER_PIN_RESULT => {
            if let Ok(mut lock) = APP.lock() {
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
                                        Some("City not found — try 'City, Country'".to_string());
                                } else {
                                    app.island_state.show_banner(
                                        "Weather".to_string(),
                                        "City Not Found".to_string(),
                                        format!("Could not find '{}'. Keeping current location.", query),
                                    );
                                }
                                wake_animation(hwnd, app);
                            }
                            Some(WeatherPinOutcome::NetworkError) => {
                                app.island_state.weather_city_searching = false;
                                if app.island_state.weather_city_input_active {
                                    app.island_state.weather_city_error =
                                        Some("Network error — check connection".to_string());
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
            LRESULT(0)
        }

        WM_APP_UPDATE_STATUS => {
            if let Ok(mut lock) = APP.lock() {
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
            LRESULT(0)
        }

        WM_APP_UPDATE_APPLY_QUIT => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }

        WM_APP_ASSISTANT_REPLY => {
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if let Some((resp, err)) = app.assistant_manager.take_reply() {
                        let clean_resp = process_assistant_actions(&resp, app);
                        app.island_state.assistant.on_reply(clean_resp, err);
                        wake_animation(hwnd, app);
                    }
                }
            }
            LRESULT(0)
        }

        system::music::WM_APP_MUSIC_STATUS => {
            let ptr = lparam.0 as *mut system::music::MusicStatusPayload;
            if !ptr.is_null() {
                let payload = unsafe { Box::from_raw(ptr) };
                if let Ok(mut lock) = APP.lock() {
                    if let Some(app) = lock.as_mut() {
                        if payload.is_error {
                            app.island_state.assistant.set_action_error(payload.message, 6);
                        } else {
                            app.island_state.assistant.set_action_done(payload.message, 5);
                        }
                        wake_animation(hwnd, app);
                    }
                }
            }
            LRESULT(0)
        }

        WM_APP_SHELF_ITEM_READY => {
            let pending_items = system::shelf::take_pending_shelf_items();
            let mut obsolete_temps = Vec::new();
            if !pending_items.is_empty() {
                if let Ok(mut lock) = APP.lock() {
                    if let Some(app) = lock.as_mut() {
                        for pending in pending_items {
                            if pending.upgrade_recent_temp {
                                if let Some(old_path) = app.island_state.shelf.upgrade_recent_temp_capture(pending.item) {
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
                                app.island_state.show_clipboard_pulse(preview, 1, ClipboardKind::Screenshot);
                                wake_animation(hwnd, app);
                            }
                        }
                    }
                }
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
            } else if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if app.dock.is_some() || app.tray.is_some() {
                        app.dock_needs_item_sync = true;
                        wake_dock_animation(hwnd, app);
                    }
                }
            }
            LRESULT(0)
        }

        system::dock::WM_APP_TRAY_HIDDEN_STATE => {
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if let Some(t) = app.tray.as_mut() {
                        t.dirty = true;
                    }
                    wake_dock_animation(hwnd, app);
                }
            }
            LRESULT(0)
        }

        ui::glass_menu::WM_APP_GLASS_MENU_DISMISS => {
            ui::glass_menu::close_active_menu();
            IS_MENU_ACTIVE.store(false, Ordering::Relaxed);
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    app.reset_physics_dt_next = true;
                    wake_animation(hwnd, app);
                }
            }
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
            if let Ok(mut lock) = APP.lock() {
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
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    app.dock_needs_item_sync = true;
                    if app.dock.is_some() {
                        wake_dock_animation(hwnd, app);
                    }
                }
            }
            LRESULT(0)
        }

        ui::dock_switcher::WM_APP_DOCK_SWITCHER_LEAVE => {
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if ui::dock_switcher::is_open() && app.dock_switcher_close_deadline.is_none() {
                        app.dock_switcher_close_deadline =
                            Some(Instant::now() + std::time::Duration::from_millis(160));
                    }
                    wake_dock_animation(hwnd, app);
                }
            }
            LRESULT(0)
        }

        WM_APP_RELOCATE_SCALE => {
            let mut cursor_pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut cursor_pt) };
            let mon_opt = if let Ok(mut lock) = APP.lock() {
                lock.as_mut().and_then(|app| {
                    app.display_manager.refresh();
                    app.display_manager.get_target_monitor(Some(cursor_pt))
                })
            } else {
                None
            };
            if let Some(mon) = mon_opt {
                relocate_and_scale_island(hwnd, &mon);
                relocate_dock_for_monitor(hwnd, &mon);
            }
            LRESULT(0)
        }

        WM_APP_LUMINANCE_READY => {
            if let Ok(mut lock) = APP.lock() {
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
                        let sub_geom = app.island_state.sub_notification.as_ref().and_then(|sub| {
                            LayoutManager::compute_sub_notification_rect(
                                CANVAS_W as f32,
                                cur_y + cur_h + 8.0,
                                sub,
                                app.island_state.sub_notif_spring.current,
                                cur_opacity,
                            )
                        });
                        let bg_is_light =
                            app.backdrop.get_region_luminance(cur_x, cur_y, cur_w, cur_h) > 135.0;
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
            LRESULT(0)
        }

        WM_APP_DISPLAY_CURSOR_MOVED => {
            let mut cursor_pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut cursor_pt) };
            let mut target_mon: Option<system::MonitorInfo> = None;

            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    if app.display_manager.target == DisplayTarget::FollowCursor {
                        target_mon = app.display_manager.get_target_monitor(Some(cursor_pt));
                    }
                }
            }
            clear_transition_pending();

            if let Some(mon) = target_mon {
                relocate_and_scale_island(hwnd, &mon);
                relocate_dock_for_monitor(hwnd, &mon);
            }
            system::dock::enforce_hidden_taskbar_if_enabled();
            LRESULT(0)
        }

        WM_APP_BACKDROP_STATE_CHANGED => {
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    app.host_backdrop_black_detected = false;
                }
            }
            refresh_all_gpu_backdrops(hwnd);
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    schedule_backdrop_heals(app, Instant::now(), &[350]);
                    wake_animation(hwnd, app);
                }
            }
            LRESULT(0)
        }

        WM_DWMCOMPOSITIONCHANGED | WM_DWMCOLORIZATIONCOLORCHANGED | WM_THEMECHANGED => {
            if let Ok(mut lock) = APP.lock() {
                if let Some(app) = lock.as_mut() {
                    app.host_backdrop_black_detected = false;
                }
            }
            refresh_all_gpu_backdrops(hwnd);
            LRESULT(0)
        }

        windows::Win32::UI::WindowsAndMessaging::WM_DISPLAYCHANGE => {
            let mut cursor_pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut cursor_pt) };
            let target_mon = if let Ok(mut lock) = APP.try_lock() {
                lock.as_mut().and_then(|app| {
                    app.display_manager.refresh();
                    app.display_manager.get_target_monitor(Some(cursor_pt))
                })
            } else {
                None
            };

            if let Some(mon) = target_mon {
                relocate_and_scale_island(hwnd, &mon);
                relocate_dock_for_monitor(hwnd, &mon);
            } else if let Ok(mut lock) = APP.try_lock() {
                if let Some(app) = lock.as_mut() {
                    refresh_monitor_hz(hwnd, app);
                    capture_backdrop_for_mode(app);
                    wake_animation(hwnd, app);
                }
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
            let dock_mon = if let Ok(mut lock) = APP.try_lock() {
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
            };
            if effects_changed {
                if let Ok(mut lock) = APP.try_lock() {
                    if let Some(app) = lock.as_mut() {
                        app.host_backdrop_black_detected = false;
                    }
                }
                refresh_all_gpu_backdrops(hwnd);
            }
            if let Some(mon) = dock_mon {
                relocate_and_scale_island(hwnd, &mon);
                relocate_dock_for_monitor(hwnd, &mon);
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
                    && APP
                        .try_lock()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|a| {
                                a.last_tick.elapsed() < std::time::Duration::from_millis(180)
                            })
                        })
                        .unwrap_or(false);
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
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(hwnd, HOTKEY_AI_ASSISTANT_ID);
                let _ = RemoveClipboardFormatListener(hwnd);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }

        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn main() {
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
        if let Ok(existing_hwnd) = unsafe { FindWindowW(windows::core::w!("NotDynamicIsland_Class"), None) } {
            if !existing_hwnd.is_invalid() {
                unsafe {
                    let _ = SetForegroundWindow(existing_hwnd);
                }
            }
        }
        return;
    }
    let _mutex = mutex_res.ok();

    // 1. Enable Windows EcoQoS: Execution scheduled on Efficiency Cores & deep C-state timer resolution
    enable_eco_qos();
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
    let initial_mon = display_manager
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
        "Project Nova - Dynamic Island",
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
    HIT_MIN_X.store(((initial_x - r_top - hit_margin) * initial_scale).floor() as i32, Ordering::Relaxed);
    HIT_MAX_X.store(((initial_x + initial_w + r_top + hit_margin) * initial_scale).ceil() as i32, Ordering::Relaxed);
    HIT_MIN_Y.store(0, Ordering::Relaxed);
    HIT_MAX_Y.store(((initial_y + initial_h + hit_margin) * initial_scale).ceil() as i32, Ordering::Relaxed);

    // 6. Initialize renderers
    let text_renderer = Arc::new(TextRenderer::new());
    let pixel_buffer = PixelBuffer::new_with_phys_and_scale(init_phys_w, init_phys_h, initial_scale);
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
            let mut probe = BackdropBlur::new_luminance_probe_scaled(
                init_phys_w,
                init_phys_h,
                initial_scale,
            );
            probe.capture_luminance_only(window.win_x, window.win_y);
            let async_probe = AsyncLuminanceProbe::new(hwnd, init_phys_w, init_phys_h, initial_scale);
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

        let mut lock = APP.lock().unwrap();
        let boot_now = Instant::now();
        let past_sync = boot_now
            .checked_sub(std::time::Duration::from_secs(2))
            .unwrap_or(boot_now);
        let backdrop_heal_deadlines = Vec::new();
        *lock = Some(App {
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

    println!("[Project Nova] Dynamic Island started with follow_this_design specifications.");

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
            CreateWaitableTimerExW(
                None,
                windows::core::PCWSTR::null(),
                0,
                TIMER_ALL_ACCESS.0,
            )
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
                let mut should_tick = false;
                match next_frame_deadline {
                    None => {
                        if let Some(prev) = last_tick_instant {
                            if now.saturating_duration_since(prev) < frame_period {
                                next_frame_deadline = Some(prev + frame_period);
                            } else {
                                should_tick = true;
                            }
                        } else {
                            should_tick = true;
                        }
                    }
                    Some(dl) => {
                        if timer_due || now >= dl {
                            should_tick = true;
                        }
                    }
                }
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
                        let target = next_frame_deadline.unwrap_or_else(|| Instant::now() + frame_period);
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
        let (dropped_dock, dropped_tray, dropped_probe) = if let Ok(mut lock) = APP.lock() {
            (
                lock.as_mut().and_then(|a| a.dock.take()),
                lock.as_mut().and_then(|a| a.tray.take()),
                lock.as_mut().and_then(|a| a.luminance_probe.take()),
            )
        } else {
            (None, None, None)
        };
        drop(dropped_probe);
        drop(dropped_dock);
        drop(dropped_tray);
        system::dock::restore_windows_taskbar_if_modified();
        windows::Win32::System::Ole::OleUninitialize();
    }
    system::shelf::cleanup_temp_shelf_snippet();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_natural_language_todo_extraction() {
        assert_eq!(
            extract_todo_intent("tambahin to-do list beli telur dan susu", "tambahin to-do list beli telur dan susu"),
            Some("Beli telur dan susu".to_string())
        );

        assert_eq!(
            extract_todo_intent("tambah tugas belajar rust", "tambah tugas belajar rust"),
            Some("Belajar rust".to_string())
        );

        assert_eq!(
            extract_todo_intent("tolong ingatkan saya besok pagi ada meeting ya", "tolong ingatkan saya besok pagi ada meeting ya"),
            Some("Besok pagi ada meeting".to_string())
        );

        assert_eq!(
            extract_todo_intent("catat tugas belanja bulanan dong", "catat tugas belanja bulanan dong"),
            Some("Belanja bulanan".to_string())
        );

        assert_eq!(
            extract_todo_intent("todo Beli kopi", "todo Beli kopi"),
            Some("Beli kopi".to_string())
        );

        // General chat should not be matched
        assert_eq!(
            extract_todo_intent("siapa presiden pertama indonesia", "siapa presiden pertama indonesia"),
            None
        );
    }

    #[test]
    fn test_natural_language_timer_extraction() {
        assert_eq!(extract_timer_intent("timer 25"), Some(25));
        assert_eq!(extract_timer_intent("pasang timer 15 menit"), Some(15));
        assert_eq!(extract_timer_intent("tolong setel timer 20 menit dong"), Some(20));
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
            IslandMode::Notification(ui::NotificationKind::Volume { level: 50, muted: false }),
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
        assert!(is_host_backdrop_black_box(Some(55.0), Some(60.8), 12.8, 0.0));
        assert!(is_host_backdrop_black_box(None, Some(60.8), 9.0, 0.0));
        // Dark Obsidian black box over visibly non-black desktop
        assert!(is_host_backdrop_black_box(Some(50.0), Some(52.0), 3.0, 1.0));
        assert!(is_host_backdrop_black_box(Some(50.0), Some(52.0), 9.0, 1.0));

        // Healthy translucent glass must never trip
        assert!(!is_host_backdrop_black_box(Some(55.0), Some(60.8), 52.0, 0.0));
        assert!(!is_host_backdrop_black_box(Some(30.0), Some(30.0), 26.7, 1.0));
        // Very dark wallpaper must never false-positive
        assert!(!is_host_backdrop_black_box(Some(8.0), Some(10.0), 4.0, 0.0));
        assert!(!is_host_backdrop_black_box(Some(60.0), Some(12.0), 9.0, 0.0));
        assert!(!is_host_backdrop_black_box(None, None, 0.0, 0.0));
    }
}
