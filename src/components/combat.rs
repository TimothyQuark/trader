//! Attack intents and pending damage passed between combat systems.

use bevy::prelude::*;

use super::{
    common::GameName,
    ships::{Ship, ShipStats},
};

/// Component that identifies if an entity wants to attack another entity
#[derive(Component)]
pub struct WantsToMelee {
    pub target: Entity,
}

/// Damage recorded against a ship for the damage system to apply.
#[derive(Component)]
pub struct SufferDamage {
    amount: Vec<u32>, // Do not directly add to this vector, use new_damage instead
}

impl SufferDamage {
    /// Appends a hit to the victim's pending damage or queues a new damage component.
    pub fn new_damage(
        commands: &mut Commands,
        query: &mut Query<(&ShipStats, Option<&mut SufferDamage>, &GameName), With<Ship>>,
        victim: Entity,
        dmg: u32,
    ) {
        // info!("Entity {} is taking damage!", victim.index());

        // Check for entity, panic if not found
        if let Ok((_, opt, _)) = query.get_mut(victim) {
            // Check if entity has SufferDamage component
            if let Some(mut suffering) = opt {
                debug!("Entity {} is taking dmg again this turn!", victim.index());
                suffering.amount.push(dmg);
            } else {
                debug!(
                    "Entity {} is taking dmg for first time this turn",
                    victim.index()
                );
                commands
                    .entity(victim)
                    .insert(SufferDamage { amount: vec![dmg] });
            }
        } else {
            // TODO: should this really be a panic?
            error!(
                "Entity {} suffering damage, but does not exist!",
                victim.index()
            );
            panic!(
                "Entity {} suffering damage, but does not exist!",
                victim.index()
            )
        }
    }

    /// Returns the total damage recorded on this component.
    pub fn sum_dmg(&self) -> u32 {
        return self.amount.iter().sum::<u32>();
    }
}

/// Reserved component for recording pending healing amounts.
#[allow(dead_code)]
#[derive(Component)]
pub struct HealDamage {
    amount: Vec<u32>, // Do not directly add to this vector, use new_damage instead
}
