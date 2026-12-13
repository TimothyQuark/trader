//! Advances the simulation clock and decides who can act next.

use bevy::prelude::*;

use crate::{
    components::{ships::Player, timers::WaitTimer},
    AppState,
};

/// The current simulation tick, independent of elapsed real time.
#[derive(Resource)]
pub struct GameTime {
    pub tick: u64,
}

/// Counts down action delays and returns control to the player when their ship is ready.
pub fn increment_time(
    mut query: Query<(&mut WaitTimer, Option<&Player>)>,
    mut next_state: ResMut<NextState<AppState>>,
    mut time: ResMut<GameTime>,
) {
    // Increment game time
    time.tick += 1;

    // This is probably the most import log message in game, since it separates turns to see what happened
    warn!("---------------------------------------- GameTime: {} ----------------------------------------", time.tick);

    // println!("Increment Time running");

    for mut t in query.iter_mut() {
        /*
        Note to self: on turn 0, game starts in state AwaitingInput. The player then takes an action,
        and leaves player_input system. Then we increment time by 1. Thus, other entities' first action
        is on turn 1, not turn 0. This is sort of good, because it means the player will always have the first turn
        of the game, nobody else will do ANYTHING on this turn. But may want to change in the future
         */

        // Decrement remaining wait time for each entity
        if t.0.turns > 0 {
            t.0.turns -= 1;
        }

        if let Some(_) = t.1 {
            if t.0.turns == 0 {
                // Player can take action, transition to AwaitingInput state
                trace!("Player can take an action this turn");
                next_state.set(AppState::AwaitingInput);
                trace!("Player AwaitingInput on turn {}", time.tick);
            } else {
                // Player cannot take action, transition to next game state, RunAI
                trace!(
                    "Player does not take action, remaining WaitingTime: {}",
                    t.0.turns
                );
                next_state.set(AppState::RunAI);
            }
        }
    }
}
