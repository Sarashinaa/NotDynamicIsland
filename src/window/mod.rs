pub mod gpu_backdrop;
pub mod win32;

#[allow(unused_imports)]
pub use gpu_backdrop::{BackdropClipShape, GpuSharedContext};
#[allow(unused_imports)]
pub use win32::{
    compute_gpu_dirty_rect_for_canvas, compute_gpu_dirty_rect_for_canvas_scaled, show_hwnd_popup,
    GpuWindowMode, Win32LayeredWindow, CANVAS_H, CANVAS_W, TIMER_ANIMATION_ID,
};
