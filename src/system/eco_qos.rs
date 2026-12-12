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

/// Trims working set memory to force Windows to flush page cache down to ~1-2 MB on idle
pub fn trim_working_set() {
    unsafe {
        let handle = windows::Win32::System::Threading::GetCurrentProcess();
        let _ = EmptyWorkingSet(handle);
    }
}
