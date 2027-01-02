//! Out-of-process taskbar crash-recovery watchdog.
use super::*;
pub(crate) fn parse_watchdog_args_from<I, S>(args: I) -> Option<(u32, bool)>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut it = args.into_iter();
    let flag = it.next()?;
    if flag.as_ref() != "--taskbar-watchdog" {
        return None;
    }
    let pid: u32 = it.next()?.as_ref().parse().ok()?;
    let orig = match it.next()?.as_ref() {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    Some((pid, orig))
}

pub fn parse_watchdog_args() -> Option<(u32, bool)> {
    parse_watchdog_args_from(std::env::args().skip(1))
}

pub(super) fn watchdog_stop_event_name(pid: u32) -> Vec<u16> {
    to_wide_null(&format!(
        "Local\\NotDynamicIslandTaskbarWatchdogStop_{}",
        pid
    ))
}

pub(super) fn ensure_taskbar_watchdog_spawned(orig_autohide: bool) {
    if WATCHDOG_STOP_EVENT.load(Ordering::Acquire) != 0 {
        return;
    }
    let cur_pid = std::process::id();
    let ev_name = watchdog_stop_event_name(cur_pid);
    let Ok(ev_handle) = (unsafe { CreateEventW(None, true, false, PCWSTR(ev_name.as_ptr())) })
    else {
        return;
    };
    if ev_handle.is_invalid() {
        return;
    }
    if WATCHDOG_STOP_EVENT
        .compare_exchange(0, ev_handle.0 as isize, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        unsafe {
            let _ = CloseHandle(ev_handle);
        }
        return;
    }

    let Ok(exe) = std::env::current_exe() else {
        stop_taskbar_watchdog();
        return;
    };
    pub(super) const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    pub(super) const DETACHED_PROCESS: u32 = 0x0000_0008;
    pub(super) const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let spawn_res = std::process::Command::new(exe)
        .arg("--taskbar-watchdog")
        .arg(cur_pid.to_string())
        .arg(if orig_autohide { "1" } else { "0" })
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn();
    if spawn_res.is_err() {
        stop_taskbar_watchdog();
    }
}

pub(super) fn stop_taskbar_watchdog() {
    let raw = WATCHDOG_STOP_EVENT.swap(0, Ordering::AcqRel);
    if raw != 0 {
        let h = HANDLE(raw as *mut _);
        unsafe {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
        }
    }
}

pub(super) fn force_restore_windows_taskbar(orig_autohide: bool) {
    let ghost_bits = (WS_EX_LAYERED.0 as isize) | (WS_EX_TRANSPARENT.0 as isize);
    for hwnd in collect_all_taskbar_hwnds() {
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if (ex & ghost_bits) == ghost_bits {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !ghost_bits);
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
    set_all_taskbars_visible(true);
    if let Some(tb) = find_taskbar_hwnd() {
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: tb,
            lParam: LPARAM(if orig_autohide {
                ABS_AUTOHIDE as isize
            } else {
                0
            }),
            ..Default::default()
        };
        unsafe {
            let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(120));
    set_all_taskbars_visible(true);
}

pub fn run_taskbar_watchdog(parent_pid: u32, orig_autohide: bool) {
    crate::system::eco_qos::enable_watchdog_efficiency_mode();
    // Signal User32 input-idle immediately so spawning this GUI-subsystem watchdog
    // never triggers Windows's 5-7s IDC_APPSTARTING loading cursor.
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);
    }
    let Ok(h_parent) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid) }) else {
        force_restore_windows_taskbar(orig_autohide);
        return;
    };
    let ev_name = watchdog_stop_event_name(parent_pid);
    let h_stop_opt = unsafe { CreateEventW(None, true, false, PCWSTR(ev_name.as_ptr())) }.ok();
    let parent_exited = match h_stop_opt {
        Some(h_stop) if !h_stop.is_invalid() => {
            let wait_res = unsafe { WaitForMultipleObjects(&[h_stop, h_parent], false, INFINITE) };
            unsafe {
                let _ = CloseHandle(h_stop);
            }
            wait_res.0 == WAIT_OBJECT_0.0 + 1
        }
        _ => {
            let wait_res = unsafe { WaitForSingleObject(h_parent, INFINITE) };
            wait_res == WAIT_OBJECT_0
        }
    };
    unsafe {
        let _ = CloseHandle(h_parent);
    }
    if parent_exited {
        force_restore_windows_taskbar(orig_autohide);
    }
}

pub fn restore_windows_taskbar_if_modified() {
    stop_taskbar_watchdog();
    TASKBAR_SUPPRESS_HIDE.store(false, Ordering::SeqCst);
    restore_taskbar_ghost_mask();
    restore_secondary_taskbar_ghost_masks();
    let Ok(_guard) = TASKBAR_HIDE_MUTEX.lock() else {
        return;
    };
    let was_hidden = TASKBAR_HIDDEN_ACTIVE.swap(false, Ordering::SeqCst);
    let was_modified = TASKBAR_STATE_MODIFIED.swap(false, Ordering::SeqCst);
    if was_hidden || was_modified {
        set_all_taskbars_visible(true);
    }
    if was_modified {
        if let Some(hwnd) = find_taskbar_hwnd() {
            let restore_flag = if ORIGINAL_TASKBAR_AUTOHIDE.load(Ordering::SeqCst) {
                ABS_AUTOHIDE as isize
            } else {
                0
            };
            let mut abd = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                lParam: LPARAM(restore_flag),
                ..Default::default()
            };
            unsafe {
                let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
            }
        }
    }
}
