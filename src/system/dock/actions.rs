//! Lock-free app activation, window switching/closing, and Win+X power actions.
use super::*;
// =========================================================================
// Lock-Free App Launch, Focus, Minimized/Elevated Restore & Start / Win+X
// =========================================================================

pub fn spawn_activate_or_launch_dock_item(item: DockItem) {
    std::thread::spawn(move || {
        if item.hwnds.is_empty() {
            shell_open_target(&item.target_path, &item.args, "open");
            return;
        }
        let target_raw = if item.is_focused && item.hwnds.len() > 1 {
            item.hwnds[1]
        } else {
            item.hwnds[0]
        };
        let hwnd = HWND(target_raw as *mut _);
        let was_iconic = unsafe { IsIconic(hwnd).as_bool() };
        unsafe {
            if item.is_focused && item.hwnds.len() == 1 && !was_iconic {
                let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
                return;
            }
            if was_iconic {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            }
            SwitchToThisWindow(hwnd, true);
            let _ = SetForegroundWindow(hwnd);
            let _ = BringWindowToTop(hwnd);
        }
        if was_iconic {
            std::thread::sleep(std::time::Duration::from_millis(45));
            if unsafe { IsIconic(hwnd).as_bool() } {
                // UIPI blocks non-elevated ShowWindow/SwitchToThisWindow on elevated windows (e.g. Task Manager).
                // Invoke the target via ShellExecuteW so its single-instance activator restores/focuses itself.
                if !item.target_path.is_empty() {
                    shell_open_target(&item.target_path, &item.args, "open");
                } else if !item.resolved_exe.is_empty() {
                    shell_open_target(&item.resolved_exe, "", "open");
                }
            }
        }
    });
}

pub fn spawn_new_dock_instance(target_path: String, args: String) {
    std::thread::spawn(move || {
        shell_open_target(&target_path, &args, "open");
    });
}

pub fn spawn_activate_specific_window(
    hwnd_raw: isize,
    target_path: String,
    args: String,
    resolved_exe: String,
) {
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd_raw as *mut _);
        let was_iconic = unsafe { IsIconic(hwnd).as_bool() };
        unsafe {
            if was_iconic {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            }
            SwitchToThisWindow(hwnd, true);
            let _ = SetForegroundWindow(hwnd);
            let _ = BringWindowToTop(hwnd);
        }
        if was_iconic {
            std::thread::sleep(std::time::Duration::from_millis(45));
            if unsafe { IsIconic(hwnd).as_bool() } {
                if !target_path.is_empty() {
                    shell_open_target(&target_path, &args, "open");
                } else if !resolved_exe.is_empty() {
                    shell_open_target(&resolved_exe, "", "open");
                }
            }
        }
    });
}

pub fn spawn_close_specific_window(hwnd_raw: isize) {
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    });
}

pub fn spawn_close_dock_windows(hwnds: Vec<isize>) {
    std::thread::spawn(move || {
        for raw in hwnds {
            let hwnd = HWND(raw as *mut _);
            unsafe {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    });
}

pub(super) fn send_key_combo(keys: &[VIRTUAL_KEY]) -> u32 {
    if keys.is_empty() {
        return 0;
    }
    let mut inputs = Vec::with_capacity(keys.len() * 2);
    for &vk in keys {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    ..Default::default()
                },
            },
        });
    }
    for &vk in keys.iter().rev() {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        });
    }
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) }
}

pub fn spawn_open_start_menu() {
    std::thread::spawn(|| {
        if send_key_combo(&[VK_LWIN]) == 0 {
            if let Some(tb) = find_taskbar_hwnd() {
                unsafe {
                    let _ =
                        PostMessageW(tb, WM_SYSCOMMAND, WPARAM(SC_TASKLIST as usize), LPARAM(0));
                }
            }
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinXAction {
    InstalledApps,
    MobilityCenter,
    PowerOptions,
    EventViewer,
    System,
    DeviceManager,
    NetworkConnections,
    DiskManagement,
    ComputerManagement,
    Terminal,
    TerminalAdmin,
    TaskManager,
    Settings,
    FileExplorer,
    Search,
    Run,
    SignOut,
    Sleep,
    Shutdown,
    Restart,
    Desktop,
}

pub(super) fn system32_tool(tool: &str) -> String {
    let sys_root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("windir"))
        .unwrap_or_default();
    if sys_root.is_empty() {
        tool.to_string()
    } else {
        PathBuf::from(sys_root)
            .join("System32")
            .join(tool)
            .to_string_lossy()
            .to_string()
    }
}

pub(super) fn resolve_terminal_exe() -> String {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let wt = PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps")
            .join("wt.exe");
        if wt.exists() {
            return wt.to_string_lossy().to_string();
        }
    }
    system32_tool("WindowsPowerShell\\v1.0\\powershell.exe")
}

pub fn spawn_winx_action(action: WinXAction) {
    std::thread::spawn(move || match action {
        WinXAction::InstalledApps => shell_open_target("ms-settings:appsfeatures", "", "open"),
        WinXAction::MobilityCenter => shell_open_target(&system32_tool("mblctr.exe"), "", "open"),
        WinXAction::PowerOptions => shell_open_target("ms-settings:powersleep", "", "open"),
        WinXAction::EventViewer => shell_open_target(&system32_tool("eventvwr.msc"), "", "open"),
        WinXAction::System => shell_open_target("ms-settings:about", "", "open"),
        WinXAction::DeviceManager => shell_open_target(&system32_tool("devmgmt.msc"), "", "open"),
        WinXAction::NetworkConnections => shell_open_target(&system32_tool("ncpa.cpl"), "", "open"),
        WinXAction::DiskManagement => shell_open_target(&system32_tool("diskmgmt.msc"), "", "open"),
        WinXAction::ComputerManagement => {
            shell_open_target(&system32_tool("compmgmt.msc"), "", "open")
        }
        WinXAction::Terminal => shell_open_target(&resolve_terminal_exe(), "", "open"),
        WinXAction::TerminalAdmin => shell_open_target(&resolve_terminal_exe(), "", "runas"),
        WinXAction::TaskManager => shell_open_target(&system32_tool("Taskmgr.exe"), "", "open"),
        WinXAction::Settings => shell_open_target("ms-settings:", "", "open"),
        WinXAction::FileExplorer => {
            let sys_root = std::env::var("SystemRoot")
                .or_else(|_| std::env::var("windir"))
                .unwrap_or_default();
            let exe = if sys_root.is_empty() {
                "explorer.exe".to_string()
            } else {
                PathBuf::from(sys_root)
                    .join("explorer.exe")
                    .to_string_lossy()
                    .to_string()
            };
            shell_open_target(&exe, "", "open");
        }
        WinXAction::Search => {
            let _ = send_key_combo(&[VK_LWIN, VK_S]);
        }
        WinXAction::Run => {
            let _ = send_key_combo(&[VK_LWIN, VK_R]);
        }
        WinXAction::SignOut => shell_open_target(&system32_tool("shutdown.exe"), "/l", "open"),
        WinXAction::Sleep => unsafe {
            let _ = SetSuspendState(0, 0, 0);
        },
        WinXAction::Shutdown => {
            shell_open_target(&system32_tool("shutdown.exe"), "/s /t 0", "open")
        }
        WinXAction::Restart => shell_open_target(&system32_tool("shutdown.exe"), "/r /t 0", "open"),
        WinXAction::Desktop => {
            let _ = send_key_combo(&[VK_LWIN, VK_D]);
        }
    });
}
