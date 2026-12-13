//! Restores shields and health when their regeneration timers allow it.

use bevy::prelude::*;

use super::{terminal::GameLog, time::GameTime};
use crate::{
    components::{
        ships::{Player, Ship, ShipStats},
        timers::{HealthTimer, ShieldTimer},
    },
    AppState,
};

/// Restores one shield point when the ship reaches its next recharge tick.
pub fn regen_shields(
    mut ships: Query<(&mut ShipStats, &mut ShieldTimer), With<Ship>>,
    time: Res<GameTime>,
) {
    debug!("---------- Shield Regeneration running ----------");

    for (mut stats, mut timer) in &mut ships {
        if stats.curr_health <= 0
            || stats.shield_regen == 0
            || stats.curr_shields >= stats.max_shields
            || time.tick < timer.next_recharge_tick
        {
            continue;
        }

        stats.curr_shields += 1;
        timer.next_recharge_tick = time.tick.saturating_add(stats.shield_regen);
    }
}

/// Heals damaged ships whose health timer has elapsed, then advances to the next tick.
pub fn regen_health(
    mut ships: Query<(&mut HealthTimer, &mut ShipStats, Has<Player>), With<Ship>>,
    mut next_state: ResMut<NextState<AppState>>,
    mut log: ResMut<GameLog>,
    time: Res<GameTime>,
) {
    debug!("---------- Health Regeneration running ----------");

    for (mut timer, mut stats, is_player) in &mut ships {
        if stats.curr_health <= 0 || stats.health_regen == 0 {
            continue;
        }
        timer.turns = timer.turns.saturating_sub(1);
        if timer.turns == 0 && stats.curr_health < stats.max_health {
            stats.curr_health += 1;
            timer.turns = stats.health_regen;
            if is_player {
                log.new_log("You heal some health".to_owned(), time.tick);
            }
        }
    }

    // System done, transition to next state
    next_state.set(AppState::IncrementTime);
}
