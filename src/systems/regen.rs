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
    mut query: Query<(&mut HealthTimer, Option<&mut ShipStats>, Option<&Player>)>,
    mut next_state: ResMut<NextState<AppState>>,
    mut log: ResMut<GameLog>,
    time: Res<GameTime>,
) {
    debug!("---------- Health Regeneration running ----------");

    for (mut timer, ship_stats, player) in query.iter_mut() {
        // Only regen if it is a ship, else panic. In future, more logic for things like stations, aliens etc.
        if let Some(mut stats) = ship_stats {
            if stats.health_regen == 0 {
                continue;
            }
            if timer.turns > 0 {
                timer.turns -= 1;
            } else if stats.curr_health < stats.max_health {
                stats.curr_health += 1;
                timer.turns = stats.health_regen;
                if let Some(_) = player {
                    let s = format!("You heal some health");
                    log.new_log(s, time.tick);
                }
            }
        } else {
            panic!("Trying to heal Entity that is not a ship!");
        }
    }

    // System done, transition to next state
    next_state.set(AppState::IncrementTime);
}
