//! Resolves queued melee attacks and records damage for the next turn phase.

use bevy::prelude::*;

use super::{terminal::GameLog, time::GameTime};
use crate::{
    components::{
        combat::{HitKind, PendingHit, PendingHits, WantsToMelee},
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
    mut hits: ResMut<PendingHits>,
    time: Res<GameTime>,
    attack_q: Query<(Entity, &WantsToMelee, &ShipStats, &GameName)>,
    target_q: Query<(&ShipStats, &GameName), With<Ship>>,
) {
    debug!("---------- Melee Combat running ----------");

    for (attacker, intent, attacker_stats, attacker_name) in &attack_q {
        commands.entity(attacker).remove::<WantsToMelee>();
        if attacker_stats.curr_health <= 0 {
            continue;
        }
        let Ok((target_stats, target_name)) = target_q.get(intent.target) else {
            continue;
        };

        let damage = attacker_stats.melee_dmg.saturating_sub(target_stats.armor);
        if damage == 0 {
            log.new_log(
                format!(
                    "The {} is unable to damage {}",
                    attacker_name.name, target_name.name
                ),
                time.tick,
            );
            continue;
        }

        hits.push(PendingHit {
            source: attacker,
            target: intent.target,
            kind: HitKind::Melee,
            damage,
        });
        log.new_log(
            format!(
                "The {} shoots {} for {} damage",
                attacker_name.name, target_name.name, damage
            ),
            time.tick,
        );
    }

    // Combat done, transition to RunDamage
    next_state.set(AppState::RunDamage);
}
