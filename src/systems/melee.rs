//! Resolves queued melee attacks and records damage for the next turn phase.

use bevy::prelude::*;

use super::{terminal::GameLog, time::GameTime};
use crate::{
    components::{
        combat::{SufferDamage, WantsToMelee},
        common::GameName,
        ships::{Ship, ShipStats},
    },
    AppState,
};

/// Applies armor to queued attacks, clears attack intents, and advances to damage processing.
pub fn melee_combat_system(
    mut commands: Commands,
    mut next_state: ResMut<NextState<AppState>>,
    mut log: ResMut<GameLog>,
    time: Res<GameTime>,
    attack_q: Query<(Entity, &WantsToMelee, &ShipStats, &GameName)>,
    mut target_q: Query<(&ShipStats, Option<&mut SufferDamage>, &GameName), With<Ship>>,
) {
    debug!("---------- Melee Combat running ----------");

    // Note that because of how the systems are run, dead units can still attack.
    // This is kind of thematic, as if a ship shoots a gun, then the bullets will still travel
    // even if the ship gets killed

    for (entity, wants_melee, ship_stats, a_name) in attack_q.iter() {
        // Attacker only attacks if their health is positive. This does not prevent ghost attacks, as
        // health of entities is modified in later systems
        if ship_stats.curr_health > 0 {
            // Get target entity's stats

            // You can only get components that are in the Query
            let (t_status, _, t_name) = target_q.get(wants_melee.target).unwrap();
            let t_name_clone = t_name.name.clone();

            info!(
                "Entity {} ({}) wants to attack target {} ({}) for {} melee damage (pre mitigation)",
                a_name.name,
                entity.index(),
                t_name_clone,
                wants_melee.target.index(),
                ship_stats.melee_dmg
            );

            let damage = i32::max(0, ship_stats.melee_dmg as i32 - t_status.armor as i32);

            if damage == 0 {
                info!(
                    "Entity {} ({}) is unable to hurt entity {} ({}) (post mitigation)",
                    a_name.name,
                    entity.index(),
                    t_name_clone,
                    wants_melee.target.index()
                );
                let s = format!("The {} is unable to damage {}", a_name.name, t_name_clone);
                log.new_log(s, time.tick);
            } else {
                // damage_system and the effects of SufferDamage are info logged, this is rarely interesting
                debug!(
                    "Entity {} ({}) will hurt entity {} ({}) ({}/{}) for {} melee damage (post mitigation)",
                    a_name.name,
                    entity.index(),
                    t_name_clone,
                    wants_melee.target.index(),
                    t_status.curr_health,
                    t_status.max_health,
                    damage,
                );

                SufferDamage::new_damage(
                    &mut commands,
                    &mut target_q,
                    wants_melee.target,
                    damage as u32,
                );

                let s = format!(
                    "The {} shoots {} for {} damage",
                    a_name.name, t_name_clone, damage
                );
                log.new_log(s, time.tick);
            }
        } else {
            // Curious if ghost attacks are ever queued

            let (_, _, t_name) = target_q.get(wants_melee.target).unwrap();

            warn!(
                "Entity {} ({}) wants to attack {} ({}) but has no health",
                a_name.name,
                entity.index(),
                t_name.name,
                wants_melee.target.index()
            );
        }

        // Entity no longer wants to melee
        commands.entity(entity).remove::<WantsToMelee>();
    }

    // Combat done, transition to RunDamage
    next_state.set(AppState::RunDamage);
}
