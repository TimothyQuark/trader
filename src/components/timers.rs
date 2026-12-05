//! Turn counters for action delays and ship regeneration.

use bevy::prelude::*;

/// Component that stores how many turns until Entity can take a new action
#[derive(Component)]
pub struct WaitTimer {
    pub turns: u64,
}

/// Counts down to the next point of health regeneration.
#[derive(Component)]
pub struct HealthTimer {
    pub turns: u64,
}

/// Stores the delay before the next point of shield regeneration.
#[derive(Component)]
pub struct ShieldTimer {
    pub turns: u64,
}
