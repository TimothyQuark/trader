//! Ship identity, allegiance, and runtime stats for movement and combat.

use bevy::prelude::*;
use serde::Deserialize;

/// Component that identifies the Player ship
#[derive(Component)]
pub struct Player;

/// The ship's faction ID as defined in the faction catalog.
#[derive(Component, Debug, Clone, Deserialize)]
#[serde(transparent)]
pub struct Faction(pub String);

/// Autonomous behavior selected independently of the ship's faction.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum ShipAi {
    #[default]
    Passive,
    #[serde(alias = "PursuePlayer")]
    PursueHostiles,
}

/// Component that identifies a Ship
#[derive(Component)]
pub struct Ship;

/// Stable ID of the chassis currently fitted to this ship.
#[derive(Component, Debug)]
pub struct ShipChassis(pub String);

/// Component containing ship stats, such as those used for combat
#[derive(Component, Debug)]
pub struct ShipStats {
    // Misc Stats
    pub fuel: u32,
    pub speed: u64, // Movement speed, lower is better. Corresponds to turns in WaitingTime / GameTime ticks

    // Combat Stats
    pub curr_health: i32, // Health can be negative, means entity is dead and should be removed
    pub max_health: i32,  // Maximum health
    pub health_regen: u64, // Number of turns to regenerate one unit of health
    pub curr_shields: i32, // Absorbs ranged attacks, recharges over time
    pub max_shields: i32, // Maximum shields
    pub shield_regen: u64, // Number of turns to regenerate one unit of shield
    pub armor: u32,       // Flat reduction of melee attacks
    pub melee_speed: u64, // Melee weapon speed, lower is better. Corresponds to turns in WaitingTime / GameTime ticks
    pub melee_dmg: u32,
    pub ranged_speed: u64, // Ticks required to charge a shot
    pub ranged_dmg: u32,
    /// Range in tiles; zero means unarmed.
    pub ranged_range: u32,
    /// Tiles traveled per game tick.
    pub projectile_tiles_per_tick: u32,
    // TODO: Modifiers
    /*
    speed_modifier
    shield_regen_rate
     */
}
