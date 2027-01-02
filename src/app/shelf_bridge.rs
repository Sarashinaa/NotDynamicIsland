//! UI-thread bridge decoupling `system::shelf` OLE callbacks from `app::APP`.
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;

use super::{flush_pending_zorder_restore, wake_animation, with_app};
use crate::system::shelf::ShelfItem;
use crate::ui::state::{ExpandedPage, IslandMode};

pub fn on_drag_enter(hwnd: HWND) {
    with_app(|app| {
        app.island_state.is_external_drag_over = true;
        app.island_state.unhover_deadline = None;
        app.island_state.shelf_drop_hover_spring.set_target(1.0);
        if !matches!(
            app.island_state.mode,
            IslandMode::Expanded(ExpandedPage::Shelf)
        ) {
            app.island_state.select_page(ExpandedPage::Shelf);
        }
        app.dirty_frame = true;
        wake_animation(hwnd, app);
    });
    flush_pending_zorder_restore(hwnd);
}

pub fn on_drag_over(hwnd: HWND) {
    with_app(|app| {
        if !app.island_state.is_external_drag_over {
            app.island_state.is_external_drag_over = true;
            app.island_state.unhover_deadline = None;
            app.island_state.shelf_drop_hover_spring.set_target(1.0);
            app.island_state.select_page(ExpandedPage::Shelf);
            app.dirty_frame = true;
            wake_animation(hwnd, app);
        }
    });
    flush_pending_zorder_restore(hwnd);
}

pub fn on_drag_leave(hwnd: HWND) {
    with_app(|app| {
        app.island_state.is_external_drag_over = false;
        app.island_state.shelf_drop_hover_spring.set_target(0.0);
        if !app.island_state.is_hovered && !app.island_state.is_pinned_open {
            app.island_state.unhover_deadline = Some(Instant::now() + Duration::from_millis(450));
        }
        app.dirty_frame = true;
        wake_animation(hwnd, app);
    });
}

pub fn on_drop_items(
    hwnd: HWND,
    prepared_items: Vec<ShelfItem>,
    added_text_banner: Option<String>,
) {
    let dropped = !prepared_items.is_empty();
    with_app(|app| {
        app.island_state.is_external_drag_over = false;
        app.island_state.shelf_drop_hover_spring.set_target(0.0);
        if dropped {
            for item in prepared_items {
                app.island_state.shelf.add(item);
            }
            app.island_state.shelf_drop_flash_spring.snap_to(1.0);
            app.island_state.shelf_drop_flash_spring.set_target(0.0);
            app.island_state.select_page(ExpandedPage::Shelf);
            if let Some(item_name) = added_text_banner {
                app.island_state.show_banner(
                    "Shelf".to_string(),
                    "Text Added".to_string(),
                    item_name,
                );
            }
            if !app.island_state.is_hovered && !app.island_state.is_pinned_open {
                app.island_state.unhover_deadline =
                    Some(Instant::now() + Duration::from_millis(2200));
            }
        } else if !app.island_state.is_hovered && !app.island_state.is_pinned_open {
            app.island_state.unhover_deadline = Some(Instant::now() + Duration::from_millis(450));
        }
        app.dirty_frame = true;
        wake_animation(hwnd, app);
    });
    flush_pending_zorder_restore(hwnd);
}
