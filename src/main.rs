//! NotDynamicIsland: Native Dynamic Island, Dock, and System Tray for Windows 10 & 11.
//! Pure Rust, Win32, and DirectComposition GPU backdrop blur with 0.0% idle CPU.

#![windows_subsystem = "windows"]

mod app;
mod physics;
mod platform;
mod render;
mod system;
mod ui;
mod window;

pub use app::activate_application;
pub(crate) use app::{is_modal_drag_animation_needed, pump_animation_during_modal_drag};

fn main() {
    app::run();
}
