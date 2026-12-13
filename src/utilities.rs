//! Screen-to-world coordinate conversion for mouse interactions.

use bevy::prelude::*;

/// Projects the window cursor through the main camera into 2D world coordinates.
/// Returns `None` when the cursor is outside the camera viewport.
pub fn convert_cursor_to_world_coords(
    window: &Window,
    camera: &Camera,
    transform: &GlobalTransform,
) -> Option<Vec2> {
    let cursor = window.cursor_position()?;
    if !camera.logical_viewport_rect()?.contains(cursor) {
        return None;
    }
    camera.viewport_to_world_2d(transform, cursor).ok()
}
