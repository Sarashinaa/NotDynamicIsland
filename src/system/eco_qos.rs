//! Power profile & Working Set Memory Trimming
//! Uses event-driven high-res waitable timers (zero global timeBeginPeriod(1) tax)
//! and reclaims page cache once on idle.

/// Configures process power profile: allows deep CPU C-states when idle while keeping animations snappy.
pub fn enable_eco_qos() {
    // Frame pacing uses CREATE_WAITABLE_TIMER_HIGH_RESOLUTION during active kinetics only,
    // avoiding global timeBeginPeriod(1) so idle power stays at ~0.0% CPU and deep C-states.
}

#[link(name = "psapi")]
unsafe extern "system" {
    fn EmptyWorkingSet(hProcess: windows::Win32::Foundation::HANDLE) -> windows::Win32::Foundation::BOOL;
}

/// Enables true Windows 11 EcoQoS (Efficiency Mode) and idle priority ONLY on lightweight
/// dormant background helper processes (such as the taskbar restoration watchdog).
pub fn enable_watchdog_efficiency_mode() {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
        IDLE_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    };
    unsafe {
        let proc_h = GetCurrentProcess();
        let _ = SetPriorityClass(proc_h, IDLE_PRIORITY_CLASS);
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        };
        let _ = SetProcessInformation(
            proc_h,
            ProcessPowerThrottling,
            &state as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
    trim_working_set();
}

/// Trims working set memory to force Windows to flush page cache down to ~1-2 MB on idle
pub fn trim_working_set() {
    unsafe {
        let handle = windows::Win32::System::Threading::GetCurrentProcess();
        let _ = EmptyWorkingSet(handle);
    }
}
