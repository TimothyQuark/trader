//! Shared state that tracks the player's progress across levels.

use bevy::prelude::*;

/// Store resources used during a run
#[derive(Resource, Default)]
pub struct RunProgress {
    pub depth: i32, // How deep current run has progressed.
}
