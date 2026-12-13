//! Turn counters for action delays and ship regeneration.

use bevy::prelude::*;

/// Component that stores how many turns until Entity can take a new action
#[derive(Component)]
pub struct WaitTimer {
    pub turns: u64,
}

/// Counts down to the next point of health regeneration.
#[derive(Component, Default)]
pub struct HealthTimer {
    pub turns: u64,
}

/// The first game tick on which the ship can regain a shield point.
#[derive(Component, Default)]
pub struct ShieldTimer {
    pub next_recharge_tick: u64,
}
