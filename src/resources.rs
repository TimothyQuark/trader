use bevy::prelude::*;

/// Store resources used during a run
#[derive(Resource, Default)]
pub struct RunProgress {
    pub depth: i32,
}
