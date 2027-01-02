pub mod dock_switcher;
pub mod dock_ui;
pub mod glass_menu;
pub mod glass_surface;
pub mod layout;
pub mod state;
pub mod text_input;
pub mod tray_ui;

#[allow(unused_imports)]
pub use dock_ui::{
    DOCK_BOTTOM_MARGIN_PX, DOCK_CANVAS_H, DOCK_CANVAS_W, DockHitTarget, DockReleaseAction,
    DockRenderOutput, DockUiState,
};
pub use layout::{ClickAction, LayoutManager, Rect};
#[allow(unused_imports)]
pub use state::{
    ClipboardKind, ExpandedPage, GlassTheme, IslandMode, IslandShape, IslandState, NotificationKind,
};
pub use text_input::TextInput;
#[allow(unused_imports)]
pub use tray_ui::{
    TRAY_BOTTOM_MARGIN_PX, TRAY_CANVAS_H, TRAY_CANVAS_W, TRAY_RIGHT_MARGIN_PX, TrayRenderOutput,
    TrayTelemetry, TrayUiState, TrayZone,
};
