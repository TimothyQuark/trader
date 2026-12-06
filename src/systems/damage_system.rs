//! Applies pending damage, removes destroyed ships, and drops surviving cargo.

use bevy::prelude::*;
use rand::{rngs::StdRng, SeedableRng};

use super::{terminal::GameLog, time::GameTime};
use crate::{
    components::{
        combat::SufferDamage,
        common::GameName,
        inventory::Inventory,
        map::Position,
        ships::{Player, Ship, ShipStats},
    },
    spawner::spawn_debris,
    AppState,
};

/// Subtracts pending damage from health and advances to death processing.
pub fn damage_system(
    mut commands: Commands,
    mut next_state: ResMut<NextState<AppState>>,
    mut query: Query<(Entity, &mut ShipStats, &SufferDamage)>,
) {
    debug!("---------- Damage System running! ----------");

    for (entity, mut ship_stats, suffer) in query.iter_mut() {

        let old_health = ship_stats.curr_health;
        ship_stats.curr_health -= suffer.sum_dmg() as i32;

        info!(
            "Entity {} has taken {} damage ({}/{}) -> ({}/{})",
            entity.index(),
            suffer.sum_dmg(),
            old_health,
            ship_stats.max_health,
            ship_stats.curr_health,
            ship_stats.max_health
        );

        // Entity has now taken damage, remove component
        commands.entity(entity).remove::<SufferDamage>();
    }

    // Transition to next state, DeleteDead
    next_state.set(AppState::DeleteDead);
}

/// Despawns destroyed NPC ships and drops salvage, or enters game over if the player died.
pub fn delete_the_dead(
    mut commands: Commands,
    mut next_state: ResMut<NextState<AppState>>,
    mut log: ResMut<GameLog>,
    time: Res<GameTime>,
    ship_query: Query<
        (
            Entity,
            &ShipStats,
            &Position,
            Option<&Player>,
            &GameName,
            Option<&Inventory>,
        ),
        With<Ship>,
    >,
) {
    // TODO: A better method is to instead have a component IsDead, that is added to an Entity if a system determines they are dead
    // Other systems will check if this Option exists, and if it does, then the system skips them.
    // When a turn is done, this system will then despawn all dead entities

    debug!("---------- Deleting the Dead! ----------");

    let mut rng = StdRng::from_rng(&mut rand::rng());

    for (entity, ship_stats, pos, player, name, inventory) in ship_query.iter() {
        // Early exit condition
        if ship_stats.curr_health > 0 {
            continue;
        }

        if player.is_some() {
            if ship_stats.curr_health < 1 {
                error!("The player has died! Game over");
                let s = format!("You have died! Game Over");
                log.new_log(s, time.tick);
                next_state.set(AppState::GameOver);
                return;
            }
        }

        // If ship with inventory dies, chance for cargo to survive as debris
        if let Some(inventory) = inventory {
            if let Some(contents) = inventory.surviving_cargo(&mut rng) {
                spawn_debris(&mut commands, pos.x, pos.y, contents);
            }
        }

        log.new_log(format!("The {} has died", name.name), time.tick);

        commands.entity(entity).despawn();
        info!("{} (entity {}) has died", name.name, entity.index());
    }

    // Transition to next state, IncrementTime
    next_state.set(AppState::RunTimers);
}
