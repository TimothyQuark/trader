//! Attack intents and pending damage passed between combat systems.

use bevy::prelude::*;

use crate::geometry::GridRay;

/// Component that identifies if an entity wants to attack another entity
#[derive(Component)]
pub struct WantsToMelee {
    pub target: Entity,
}

/// Player preferences and the last target acquired by autofire.
#[derive(Component)]
pub(crate) struct PlayerAutofire {
    pub enabled: bool,
    pub priority: Option<Entity>,
    pub last_target: Option<Entity>,
}

impl Default for PlayerAutofire {
    fn default() -> Self {
        Self {
            enabled: true,
            priority: None,
            last_target: None,
        }
    }
}

/// A ship's current autofire target and the tick when its shot is ready.
#[derive(Component)]
pub(crate) struct RangedCharge {
    pub target: Entity,
    pub ready_tick: u64,
}

/// A launched shot that can hit only its designated target.
#[derive(Component)]
pub(crate) struct Projectile {
    pub target: Entity,
    pub shooter_name: String,
    pub ray: GridRay,
    pub remaining_range: u32,
    pub tiles_per_tick: u32,
    pub damage: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HitKind {
    Melee,
    Ranged,
}

/// One hit queued for the damage phase. Melee damage is already reduced by armor.
pub struct PendingHit {
    /// The attacker for melee hits or the projectile for ranged hits.
    pub source: Entity,
    pub target: Entity,
    pub attacker_name: String,
    pub kind: HitKind,
    pub damage: u32,
}

/// All hits queued during the current combat phase.
#[derive(Resource, Default)]
pub struct PendingHits(Vec<PendingHit>);

impl PendingHits {
    pub fn push(&mut self, hit: PendingHit) {
        self.0.push(hit);
    }

    /// Order hits independently of producer and query iteration order.
    pub fn drain(&mut self) -> impl Iterator<Item = PendingHit> + '_ {
        self.0.sort_by_key(|hit| (hit.target, hit.source));
        self.0.drain(..)
    }
}

/// Reserved component for recording pending healing amounts.
#[allow(dead_code)]
#[derive(Component)]
pub struct HealDamage {
    amount: Vec<u32>,
}
