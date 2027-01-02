//! WinEvent foreground-scoped hooks and WinRT theme/energy-saver listeners.
use super::*;

static DOCK_WINEVENT_LAST_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn dock_winevent_now_ms() -> u64 {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

type FgWindowGeom = (isize, i32, i32, i32, i32, bool); // (hwnd, left, top, right, bottom, is_zoomed)

#[inline]
pub(super) fn should_emit_fg_location_sync(prev: Option<FgWindowGeom>, curr: FgWindowGeom) -> bool {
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
    Some((
        hwnd.0 as isize,
        rc.left,
        rc.top,
        rc.right,
        rc.bottom,
        zoomed,
    ))
}

#[derive(Default)]
struct FgLocationHookState {
    hook: HWINEVENTHOOK,
    pid: u32,
    tid: u32,
    last_geom: Option<FgWindowGeom>,
}

thread_local! {
    static FG_LOCATION_HOOK: std::cell::RefCell<FgLocationHookState> =
        std::cell::RefCell::new(FgLocationHookState::default());
}

pub(super) fn unhook_fg_location_hook() {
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

pub(super) fn retarget_fg_location_hook(fg_hwnd: HWND) {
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

pub(super) fn post_dock_win_event_sync(min_gap_ms: u64) {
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

pub(super) struct DockWinEventHooks(Vec<HWINEVENTHOOK>);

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

pub(super) fn register_dock_win_event_hooks() -> DockWinEventHooks {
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
    retarget_fg_location_hook(unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow()
    });
    DockWinEventHooks(hooks)
}

pub(super) fn register_ui_settings_effects_listener(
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

pub(super) struct EnergySaverGuard(windows::Foundation::EventRegistrationToken);

impl Drop for EnergySaverGuard {
    fn drop(&mut self) {
        let _ = windows::System::Power::PowerManager::RemoveEnergySaverStatusChanged(self.0);
    }
}

pub(super) fn register_energy_saver_listener(hwnd: HWND) -> Option<EnergySaverGuard> {
    let hwnd_val = hwnd.0 as usize;
    let handler =
        windows::Foundation::EventHandler::<windows_core::IInspectable>::new(move |_, _| {
            // SAFETY: Posts a non-blocking notification to the main island HWND.
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_val as *mut _),
                    WM_APP_POWER_CHANGED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            Ok(())
        });
    windows::System::Power::PowerManager::EnergySaverStatusChanged(&handler)
        .ok()
        .map(EnergySaverGuard)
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
