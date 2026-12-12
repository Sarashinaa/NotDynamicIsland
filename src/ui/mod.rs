pub mod dock_switcher;
pub mod dock_ui;
pub mod glass_menu;
pub mod layout;
pub mod state;
pub mod text_input;
pub mod tray_ui;

#[allow(unused_imports)]
pub use dock_ui::{
    DockHitTarget, DockReleaseAction, DockRenderOutput, DockUiState, DOCK_BOTTOM_MARGIN_PX,
    DOCK_CANVAS_H, DOCK_CANVAS_W,
};
pub use layout::{ClickAction, LayoutManager, Rect};
#[allow(unused_imports)]
pub use state::{ClipboardKind, ExpandedPage, GlassTheme, IslandMode, IslandShape, IslandState, NotificationKind};
pub use text_input::TextInput;
#[allow(unused_imports)]
pub use tray_ui::{
    TrayRenderOutput, TrayTelemetry, TrayUiState, TrayZone, TRAY_BOTTOM_MARGIN_PX,
    TRAY_CANVAS_H, TRAY_CANVAS_W, TRAY_RIGHT_MARGIN_PX,
};

