//! Windows Taskbar auto-hide, visibility, and secondary ghost-masking.
use super::*;
// =========================================================================
// Safe Windows Taskbar Replace / Auto-Hide Management
// =========================================================================

pub(super) fn find_taskbar_hwnd() -> Option<HWND> {
    let hwnd = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default() };
    if hwnd == HWND::default() {
        None
    } else {
        Some(hwnd)
    }
}

pub(super) fn collect_all_taskbar_hwnds() -> Vec<HWND> {
    let mut out = Vec::new();
    if let Some(primary) = find_taskbar_hwnd() {
        out.push(primary);
    }
    let mut prev = HWND::default();
    loop {
        let next = unsafe {
            FindWindowExW(
                HWND::default(),
                prev,
                w!("Shell_SecondaryTrayWnd"),
                PCWSTR::null(),
            )
            .unwrap_or_default()
        };
        if next == HWND::default() {
            break;
        }
        out.push(next);
        prev = next;
    }
    out
}

pub(super) fn set_all_taskbars_visible(show: bool) {
    let hwnds = collect_all_taskbar_hwnds();
    let cmd = if show { SW_SHOW } else { SW_HIDE };
    for hwnd in hwnds {
        unsafe {
            if show || IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindowAsync(hwnd, cmd);
            }
        }
    }
}

pub(super) fn find_overflow_hwnd() -> Option<HWND> {
    let xaml = unsafe {
        FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), PCWSTR::null()).unwrap_or_default()
    };
    if xaml != HWND::default() {
        return Some(xaml);
    }
    let legacy =
        unsafe { FindWindowW(w!("NotifyIconOverflowWindow"), PCWSTR::null()).unwrap_or_default() };
    if legacy != HWND::default() {
        Some(legacy)
    } else {
        None
    }
}

pub fn is_tray_overflow_visible() -> bool {
    find_overflow_hwnd()
        .map(|h| unsafe { IsWindowVisible(h).as_bool() })
        .unwrap_or(false)
}

pub(super) fn apply_taskbar_ghost_mask(tb: HWND) {
    if !TASKBAR_GHOST_ACTIVE.swap(true, Ordering::SeqCst) {
        let orig = unsafe { GetWindowLongPtrW(tb, GWL_EXSTYLE) };
        TASKBAR_GHOST_ORIG_EXSTYLE.store(orig, Ordering::SeqCst);
        let masked = orig | (WS_EX_LAYERED.0 as isize) | (WS_EX_TRANSPARENT.0 as isize);
        unsafe {
            let _ = SetWindowLongPtrW(tb, GWL_EXSTYLE, masked);
        }
    }
    unsafe {
        let _ = SetLayeredWindowAttributes(tb, COLORREF(0), 0, LWA_ALPHA);
    }
}

pub(super) fn restore_taskbar_ghost_mask() {
    if TASKBAR_GHOST_ACTIVE.swap(false, Ordering::SeqCst) {
        if let Some(tb) = find_taskbar_hwnd() {
            let orig = TASKBAR_GHOST_ORIG_EXSTYLE.load(Ordering::SeqCst);
            unsafe {
                let _ = SetLayeredWindowAttributes(tb, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetWindowLongPtrW(tb, GWL_EXSTYLE, orig);
                let _ = SetWindowPos(
                    tb,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

pub(super) fn collect_secondary_taskbar_hwnds() -> Vec<HWND> {
    let mut out = Vec::new();
    let mut prev = HWND::default();
    loop {
        let next = unsafe {
            FindWindowExW(
                HWND::default(),
                prev,
                w!("Shell_SecondaryTrayWnd"),
                PCWSTR::null(),
            )
            .unwrap_or_default()
        };
        if next == HWND::default() {
            break;
        }
        out.push(next);
        prev = next;
    }
    out
}

pub(super) fn apply_secondary_taskbar_ghost_masks() {
    let hwnds = collect_secondary_taskbar_hwnds();
    if hwnds.is_empty() {
        return;
    }
    if let Ok(mut list) = SECONDARY_GHOST_MASKS.lock() {
        for hwnd in hwnds {
            let raw = hwnd.0 as isize;
            if !list.iter().any(|(h, _)| *h == raw) {
                let orig = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
                list.push((raw, orig));
                let masked = orig | (WS_EX_LAYERED.0 as isize) | (WS_EX_TRANSPARENT.0 as isize);
                unsafe {
                    let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, masked);
                }
            }
            unsafe {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = ShowWindowAsync(hwnd, SW_HIDE);
                }
            }
        }
    }
}

pub(super) fn restore_secondary_taskbar_ghost_masks() {
    let saved = if let Ok(mut list) = SECONDARY_GHOST_MASKS.lock() {
        std::mem::take(&mut *list)
    } else {
        Vec::new()
    };
    for (raw, orig) in saved {
        let hwnd = HWND(raw as *mut _);
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, orig);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

pub(super) fn hide_secondary_taskbars() {
    for next in collect_secondary_taskbar_hwnds() {
        unsafe {
            if IsWindowVisible(next).as_bool() {
                let _ = ShowWindowAsync(next, SW_HIDE);
            }
        }
    }
}

pub fn enforce_hidden_taskbar_if_enabled() {
    if TASKBAR_SUPPRESS_HIDE.load(Ordering::Acquire) {
        if TASKBAR_HIDDEN_ACTIVE.load(Ordering::Relaxed) {
            hide_secondary_taskbars();
        }
        return;
    }
    if TASKBAR_HIDDEN_ACTIVE.load(Ordering::Relaxed) {
        set_all_taskbars_visible(false);
    }
}

/// Returns `true` when `fg_hwnd` sits strictly above `overlay_hwnd` in the Z-order (up to 48 steps),
/// such as when an already-maximized app promotes a child/fullscreen surface without changing foreground HWND.
pub fn is_hwnd_behind_foreground(overlay_hwnd: HWND, fg_hwnd: HWND) -> bool {
    if overlay_hwnd == HWND::default() || fg_hwnd == HWND::default() || fg_hwnd == overlay_hwnd {
        return false;
    }
    let mut cur = overlay_hwnd;
    for _ in 0..48 {
        let prev = unsafe { GetWindow(cur, GW_HWNDPREV).unwrap_or_default() };
        if prev == HWND::default() {
            break;
        }
        if prev == fg_hwnd {
            return true;
        }
        cur = prev;
    }
    false
}

pub fn set_windows_taskbar_autohide(enable_replace: bool) {
    let Ok(_guard) = TASKBAR_HIDE_MUTEX.lock() else {
        return;
    };
    if enable_replace {
        let Some(hwnd) = find_taskbar_hwnd() else {
            return;
        };
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            ..Default::default()
        };
        let cur_state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) } as u32;
        let was_autohide = (cur_state & ABS_AUTOHIDE) != 0;
        if !TASKBAR_STATE_MODIFIED.load(Ordering::SeqCst) {
            ORIGINAL_TASKBAR_AUTOHIDE.store(was_autohide, Ordering::SeqCst);
            TASKBAR_STATE_MODIFIED.store(true, Ordering::SeqCst);
        }
        if !was_autohide {
            abd.lParam = LPARAM(ABS_AUTOHIDE as isize);
            unsafe {
                let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
            }
        }
        TASKBAR_HIDDEN_ACTIVE.store(true, Ordering::SeqCst);
        ensure_taskbar_watchdog_spawned(ORIGINAL_TASKBAR_AUTOHIDE.load(Ordering::SeqCst));
        set_all_taskbars_visible(false);
        // Explorer asynchronously re-shows secondary taskbars after ABM_SETSTATE; catch bounces cleanly
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(180));
            enforce_hidden_taskbar_if_enabled();
            std::thread::sleep(std::time::Duration::from_millis(420));
            enforce_hidden_taskbar_if_enabled();
        });
    } else {
        drop(_guard);
        restore_windows_taskbar_if_modified();
    }
}

/// Offloads SHAppBarMessage taskbar hiding/restoring off the UI thread so a busy
/// Explorer shell at Windows boot never freezes the Island/Dock message pump.
pub fn set_windows_taskbar_autohide_async(enable_replace: bool) {
    TASKBAR_DESIRED_AUTOHIDE.store(enable_replace, Ordering::SeqCst);
    if TASKBAR_ASYNC_PENDING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    std::thread::spawn(|| {
        loop {
            let mut desired = TASKBAR_DESIRED_AUTOHIDE.load(Ordering::SeqCst);
            if desired {
                // If instant logon launched us before Explorer finished creating Shell_TrayWnd,
                // wait briefly in 250ms steps off the UI thread so taskbar hiding still applies cleanly.
                for _ in 0..36 {
                    if !TASKBAR_DESIRED_AUTOHIDE.load(Ordering::SeqCst) {
                        desired = false;
                        break;
                    }
                    if find_taskbar_hwnd().is_some() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            }
            set_windows_taskbar_autohide(desired);
            TASKBAR_ASYNC_PENDING.store(false, Ordering::Release);
            if TASKBAR_DESIRED_AUTOHIDE.load(Ordering::SeqCst) == desired {
                break;
            }
            if TASKBAR_ASYNC_PENDING
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                break;
            }
        }
    });
}
