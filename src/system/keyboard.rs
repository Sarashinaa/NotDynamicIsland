//! Event-driven low-level keyboard hook for Caps Lock status notifications.

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HHOOK, KBDLLHOOKSTRUCT, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WM_KEYUP,
};

pub const WM_APP_CAPSLOCK_CHANGED: u32 = crate::platform::messages::WM_APP_CAPSLOCK_CHANGED;

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

pub struct KeyboardHook {
    active: bool,
}

impl KeyboardHook {
    pub fn new() -> Self {
        Self { active: false }
    }

    pub fn start(&mut self, hwnd: HWND) {
        self.unhook_existing();
        TARGET_HWND.store(hwnd.0 as isize, Ordering::SeqCst);

        // SAFETY: `keyboard_hook_proc` follows the Win32 `LowLevelKeyboardProc` signature.
        unsafe {
            if let Ok(h) = SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(keyboard_hook_proc),
                HMODULE::default(),
                0,
            ) {
                HOOK_HANDLE.store(h.0 as isize, Ordering::SeqCst);
                self.active = true;
            }
        }
    }

    fn unhook_existing(&mut self) {
        let h = HOOK_HANDLE.swap(0, Ordering::SeqCst);
        if h != 0 {
            // SAFETY: Hook handle was previously returned by `SetWindowsHookExW`.
            unsafe {
                let _ = UnhookWindowsHookEx(HHOOK(h as *mut _));
            }
        }
        self.active = false;
    }
}

impl Drop for KeyboardHook {
    fn drop(&mut self) {
        if self.active {
            self.unhook_existing();
        }
    }
}

unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Per Win32 contract, `lparam` points to a valid `KBDLLHOOKSTRUCT` when `code >= 0`.
    if code >= 0 && wparam.0 == WM_KEYUP as usize {
        let kbd = unsafe { *(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if kbd.vkCode == VK_CAPITAL.0 as u32 {
            let state = unsafe { GetKeyState(VK_CAPITAL.0 as i32) };
            let is_on = (state & 0x0001) != 0;

            let target = TARGET_HWND.load(Ordering::SeqCst);
            if target != 0 {
                unsafe {
                    let _ = PostMessageW(
                        HWND(target as *mut _),
                        WM_APP_CAPSLOCK_CHANGED,
                        WPARAM(if is_on { 1 } else { 0 }),
                        LPARAM(0),
                    );
                }
            }
        }
    }

    // SAFETY: Passes unprocessed input cleanly along the hook chain.
    unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) }
}
