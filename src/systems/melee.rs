use bevy::prelude::*;

use crate::{
    components::{
        combat::{SufferDamage, WantsToMelee},
        common::GameName,
        ships::{Ship, ShipStats},
    },
    AppState,
};

use super::{terminal::GameLog, time::GameTime};

// TODO: Add With statements to ensure safety of Queries
/// System responsible for melee combat (i.e. gatling gun fire which only reaches 1 square)\
/// Once finished, transitions to next AppState
pub fn melee_combat_system(
    mut commands: Commands,
    mut next_state: ResMut<NextState<AppState>>,
    mut log: ResMut<GameLog>,
    time: Res<GameTime>,
    attack_q: Query<(Entity, &WantsToMelee, &ShipStats, &GameName)>,
    mut target_q: Query<(&ShipStats, Option<&mut SufferDamage>, &GameName), With<Ship>>,
) {
    info!("----- Melee Combat running -----");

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

            let damage = i32::max(0, ship_stats.melee_dmg as i32 - t_status.armor as i32);
            let t_name_clone = t_name.name.clone();

            info!(
                "Entity {} ({}) wants to attack target {} ({}) for {} melee damage (pre mitigation)",
                a_name.name,
                entity.index(),
                t_name_clone,
                wants_melee.target.index(),
                ship_stats.melee_dmg
            );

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
                info!(
                    "Entity {} ({}) will hurt entity {} ({}) for {} melee damage (post mitigation)",
                    a_name.name,
                    entity.index(),
                    t_name_clone,
                    wants_melee.target.index(),
                    damage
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
            // Curious if this is ever reached in the game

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
