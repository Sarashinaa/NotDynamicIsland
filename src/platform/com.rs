//! RAII guard for balanced COM apartment initialization.

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
};

pub struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    /// Initializes COM in STA mode on the current thread.
    /// Safe if COM is already initialized in STA (`S_FALSE`) or MTA (`RPC_E_CHANGED_MODE`).
    pub fn init_sta() -> Self {
        // SAFETY: `CoInitializeEx` with `None` reserved parameter is safe on any thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }

    /// Initializes COM in MTA mode on the current thread.
    /// Safe if COM is already initialized in MTA (`S_FALSE`) or STA (`RPC_E_CHANGED_MODE`).
    pub fn init_mta() -> Self {
        // SAFETY: `CoInitializeEx` with `None` reserved parameter is safe on any thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Paired strictly with a successful `CoInitializeEx` call on this thread.
            unsafe { CoUninitialize() };
        }
    }
}
