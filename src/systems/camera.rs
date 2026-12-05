//! Startup system for the camera used by the terminal and map tooltips.

use bevy::prelude::*;

use crate::components::rendering::MainCamera;

/// Spawns the main 2D camera and marks it for cursor projection.
pub fn init_camera(mut commands: Commands) {
    debug!("Initialize camera bundles");

    // Spawn camera and UI Camera bundles
    // MainCamera component added to make finding this entity easier
    commands.spawn((Camera2d, MainCamera));
}
