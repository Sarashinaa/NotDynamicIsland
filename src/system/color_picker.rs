//! Quick Screen Color Picker (Eyedropper Tool)
//! Captures the pixel color under the screen cursor and copies the hex code directly to clipboard.

use std::ptr::null_mut;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

const CLR_INVALID: u32 = 0xFFFF_FFFF;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl ScreenColor {
    pub fn hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn rgb_string(&self) -> String {
        format!("rgb({}, {}, {})", self.r, self.g, self.b)
    }

    /// Queries the pixel color under the current desktop cursor.
    pub fn pick_at_cursor() -> Option<Self> {
        let mut pt = POINT::default();
        // SAFETY: Valid stack `POINT` for `GetCursorPos` and desktop `GetDC`/`ReleaseDC` pair.
        unsafe {
            if GetCursorPos(&mut pt).is_err() {
                return None;
            }
            let hdc = GetDC(HWND(null_mut()));
            if hdc.0.is_null() {
                return None;
            }
            let color_ref = GetPixel(hdc, pt.x, pt.y);
            let _ = ReleaseDC(HWND(null_mut()), hdc);
            if color_ref.0 == CLR_INVALID {
                return None;
            }
            let r = (color_ref.0 & 0xFF) as u8;
            let g = ((color_ref.0 >> 8) & 0xFF) as u8;
            let b = ((color_ref.0 >> 16) & 0xFF) as u8;
            Some(Self { r, g, b })
        }
    }

    /// Copies this color's hex code to the Windows clipboard.
    pub fn copy_to_clipboard(&self) -> bool {
        let hex_str = self.hex();
        copy_string_to_clipboard(&hex_str)
    }
}

pub fn copy_string_to_clipboard(text: &str) -> bool {
    crate::system::shelf::copy_text_to_clipboard(text)
}
