//! Startup system for the camera used by the terminal and map tooltips.

use bevy::{
    camera::{ScalingMode, Viewport},
    prelude::*,
    render::view::Msaa,
    window::PrimaryWindow,
};

use super::terminal::Terminal;
use crate::components::rendering::MainCamera;

/// Spawns the main 2D camera and marks it for cursor projection.
pub fn init_camera(mut commands: Commands, terminal: Res<Terminal>) {
    debug!("---------- Initializing the camera ----------");

    let (width, height) = terminal.get_screen_dim();
    commands.spawn((
        Camera2d,
        // The terminal draws axis-aligned sprite quads and textured glyphs.
        Msaa::Off,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed {
                width: width as f32,
                height: height as f32,
            },
            ..OrthographicProjection::default_2d()
        }),
        MainCamera,
    ));
}

/// Fits the fixed terminal layout into the window with centered black bars as needed.
pub(crate) fn fit_camera_viewport(
    window: Single<&Window, With<PrimaryWindow>>,
    mut camera: Single<&mut Camera, With<MainCamera>>,
    terminal: Res<Terminal>,
) {
    debug!("---------- Fitting the camera viewport ----------");

    let window_size = window.resolution.physical_size();
    if window_size.x == 0 || window_size.y == 0 {
        return;
    }

    let (width, height) = terminal.get_screen_dim();
    let scale = (f64::from(window_size.x) / f64::from(width))
        .min(f64::from(window_size.y) / f64::from(height));
    let physical_size = UVec2::new(
        (f64::from(width) * scale).round() as u32,
        (f64::from(height) * scale).round() as u32,
    )
    .max(UVec2::ONE);
    let physical_position = (window_size - physical_size) / 2;

    if !camera.viewport.as_ref().is_some_and(|viewport| {
        viewport.physical_size == physical_size && viewport.physical_position == physical_position
    }) {
        camera.viewport = Some(Viewport {
            physical_size,
            physical_position,
            ..default()
        });
    }
}
