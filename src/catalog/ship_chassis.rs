//! Loads ship chassis definitions and turns them into components for newly spawned ships.

use std::{
    collections::{hash_map::Entry, HashMap},
    path::Path,
};

use bevy::prelude::Resource;
use serde::Deserialize;

use super::catalog_file::{Catalog, Validation};
use crate::components::{
    inventory::Inventory,
    map::VisionRange,
    ships::{ShipChassis, ShipStats},
};

pub const SHIP_CHASSIS_PATH: &str = "assets/data/ship_chassis.toml";

pub const INITIAL_PLAYER_CHASSIS: &str = "chassis_init_player";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChassisFile {
    chassis: Vec<ChassisDefinition>,
}

/// Base stats, vision radius, and cargo capacity for one named ship chassis.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChassisDefinition {
    pub id: String,
    pub cargo_capacity: u32,
    #[serde(default = "default_vision_radius")]
    pub vision_radius: u32,
    pub stats: ChassisStats,
}

fn default_vision_radius() -> u32 {
    8
}

impl ChassisDefinition {
    /// Initializes a fresh ship with full health and shields and an empty cargo hold.
    pub fn spawn_components(&self) -> (ShipChassis, ShipStats, Inventory, VisionRange) {
        let stats = &self.stats;
        (
            ShipChassis(self.id.clone()),
            ShipStats {
                fuel: stats.starting_fuel,
                speed: stats.speed,
                curr_health: stats.max_health,
                max_health: stats.max_health,
                health_regen: stats.health_regen,
                curr_shields: stats.max_shields,
                max_shields: stats.max_shields,
                shield_regen: stats.shield_regen,
                armor: stats.armor,
                melee_speed: stats.melee_speed,
                melee_dmg: stats.melee_dmg,
                ranged_speed: stats.ranged_speed,
                ranged_dmg: stats.ranged_dmg,
                ranged_range: stats.ranged_range,
                projectile_tiles_per_tick: stats.projectile_tiles_per_tick,
            },
            Inventory::with_capacity(self.cargo_capacity),
            VisionRange {
                radius: self.vision_radius,
            },
        )
    }
}

/// Base chassis stats before any modifiers are applied.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChassisStats {
    pub starting_fuel: u32,
    pub speed: u64,
    pub max_health: i32,
    pub health_regen: u64,
    pub armor: u32,
    pub max_shields: i32,
    pub shield_regen: u64,
    pub melee_speed: u64,
    pub melee_dmg: u32,
    pub ranged_speed: u64,
    pub ranged_dmg: u32,
    #[serde(default)]
    pub ranged_range: u32,
    #[serde(default)]
    pub projectile_tiles_per_tick: u32,
}

/// Lookup table of validated chassis definitions, keyed by chassis ID.
#[derive(Debug, Resource)]
pub struct ShipChassisCatalog(HashMap<String, ChassisDefinition>);

impl ShipChassisCatalog {
    /// Reads and validates a catalog without starting a Bevy app.
    pub fn load(path: &Path) -> Result<Self, String> {
        <Self as Catalog>::load(path, ())
    }

    pub fn get(&self, id: &str) -> Option<&ChassisDefinition> {
        self.0.get(id)
    }

    /// Decodes chassis data and checks IDs, stat ranges, and the required player chassis.
    #[cfg(test)]
    fn parse(contents: &str) -> Result<Self, String> {
        <Self as Catalog>::parse(contents, ())
    }
}

impl Catalog for ShipChassisCatalog {
    type File = ChassisFile;
    type Context<'a> = ();

    fn from_file(file: Self::File, _: ()) -> Result<Self, String> {
        let mut chassis = HashMap::with_capacity(file.chassis.len());
        let mut problems = Validation::default();

        for (index, definition) in file.chassis.into_iter().enumerate() {
            let id = &definition.id;
            if id.trim().is_empty() {
                problems.push(format!("chassis entry {} has an empty ID", index + 1));
            } else if id.trim() != id {
                problems.push(format!("chassis ID {id:?} has surrounding whitespace"));
            }
            if definition.stats.max_health <= 0 {
                problems.push(format!(
                    "chassis {id:?}: stats.max_health must be positive (got {})",
                    definition.stats.max_health
                ));
            }
            if definition.stats.max_shields < 0 {
                problems.push(format!(
                    "chassis {id:?}: stats.max_shields must not be negative (got {})",
                    definition.stats.max_shields
                ));
            }
            if definition.stats.ranged_range > 0 {
                if definition.stats.ranged_speed == 0 {
                    problems.push(format!(
                        "chassis {id:?}: stats.ranged_speed must be positive for an armed chassis"
                    ));
                }
                if definition.stats.projectile_tiles_per_tick == 0 {
                    problems.push(format!(
                        "chassis {id:?}: stats.projectile_tiles_per_tick must be positive for an armed chassis"
                    ));
                }
            }

            match chassis.entry(definition.id.clone()) {
                Entry::Vacant(entry) => {
                    entry.insert(definition);
                }
                Entry::Occupied(entry) => {
                    problems.push(format!("duplicate chassis ID {:?}", entry.key()));
                }
            }
        }

        if !chassis.contains_key(INITIAL_PLAYER_CHASSIS) {
            problems.push(format!(
                "missing required chassis {INITIAL_PLAYER_CHASSIS:?}"
            ));
        }

        problems.finish("chassis", Self(chassis))
    }
}

#[cfg(test)]
pub(crate) use tests::test_catalog;

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL_PIRATE_CHASSIS: &str = "chassis_pirate_small";
    const BIG_PIRATE_CHASSIS: &str = "chassis_pirate_big";

    const ENTRY: &str = r#"
        [[chassis]]
        id = "test_chassis"
        cargo_capacity = 75

        [chassis.stats]
        starting_fuel = 100
        speed = 2
        max_health = 3
        health_regen = 0
        armor = 2
        max_shields = 0
        shield_regen = 0
        melee_speed = 4
        melee_dmg = 1
        ranged_speed = 20
        ranged_dmg = 1
    "#;

    fn with_required_entries(extra_entries: &str) -> String {
        let player = ENTRY.replace("test_chassis", INITIAL_PLAYER_CHASSIS);
        format!("{player}\n{extra_entries}")
    }

    /// Returns a test catalog, useful for other tests
    pub(crate) fn test_catalog(player_capacity: u32) -> ShipChassisCatalog {
        let player = ENTRY
            .replace("test_chassis", INITIAL_PLAYER_CHASSIS)
            .replace(
                "cargo_capacity = 75",
                &format!("cargo_capacity = {player_capacity}"),
            )
            .replace("starting_fuel = 100", "starting_fuel = 41")
            .replace("max_health = 3", "max_health = 14")
            .replace("max_shields = 0", "max_shields = 6")
            .replace("[chassis.stats]", "vision_radius = 10\n[chassis.stats]");
        let small = ENTRY.replace("test_chassis", SMALL_PIRATE_CHASSIS);
        let big = ENTRY
            .replace("test_chassis", BIG_PIRATE_CHASSIS)
            .replace("cargo_capacity = 75", "cargo_capacity = 120")
            .replace("max_health = 3", "max_health = 8")
            .replace("[chassis.stats]", "vision_radius = 7\n[chassis.stats]");

        ShipChassisCatalog::parse(&format!("{player}\n{small}\n{big}")).unwrap()
    }

    #[test]
    fn shipped_ship_chassis_catalog_is_valid() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(SHIP_CHASSIS_PATH);
        ShipChassisCatalog::load(&path).unwrap_or_else(|error| panic!("{error}"));
    }

    #[test]
    fn ships_inherit_their_chassis_projectile_speed_and_armor() {
        let light = format!("{ENTRY}\nranged_range = 8\nprojectile_tiles_per_tick = 4");
        let heavy = light
            .replace("test_chassis", "heavy_chassis")
            .replace("armor = 2", "armor = 5")
            .replace("ranged_speed = 20", "ranged_speed = 8")
            .replace(
                "projectile_tiles_per_tick = 4",
                "projectile_tiles_per_tick = 1",
            );
        let catalog =
            ShipChassisCatalog::parse(&with_required_entries(&format!("{light}\n{heavy}")))
                .unwrap();
        for (id, charge, speed, armor) in [("test_chassis", 20, 4, 2), ("heavy_chassis", 8, 1, 5)] {
            let (_, stats, _, _) = catalog.get(id).unwrap().spawn_components();
            assert_eq!(stats.ranged_speed, charge, "{id}");
            assert_eq!(stats.projectile_tiles_per_tick, speed, "{id}");
            assert_eq!(stats.armor, armor, "{id}");
        }
    }

    #[test]
    fn ship_chassis_catalog_accepts_additional_ids() {
        let catalog = ShipChassisCatalog::parse(&with_required_entries(ENTRY)).unwrap();
        let extra = catalog.get("test_chassis").unwrap();
        assert_eq!(extra.cargo_capacity, 75);
        assert_eq!(extra.stats.max_shields, 0);
        let (_, stats, _, _) = extra.spawn_components();
        assert_eq!(stats.ranged_range, 0);
        assert_eq!(stats.projectile_tiles_per_tick, 0);
    }

    #[test]
    fn ship_chassis_catalog_rejects_bad_schema() {
        for (bad_entry, expected) in [
            (ENTRY.replace("max_health = 3", ""), "max_health"),
            (ENTRY.replace("max_health", "max_heath"), "max_heath"),
            (
                ENTRY.replace("cargo_capacity", "cargo_capcity"),
                "cargo_capcity",
            ),
            (
                ENTRY.replace("cargo_capacity = 75", "cargo_capacity = \"heavy\""),
                "cargo_capacity",
            ),
            (
                ENTRY.replace("cargo_capacity = 75", "cargo_capacity = -1"),
                "cargo_capacity",
            ),
            ("[[chassis".to_owned(), "invalid TOML"),
        ] {
            let error = ShipChassisCatalog::parse(&with_required_entries(&bad_entry)).unwrap_err();
            assert!(error.contains(expected), "expected {expected:?} in {error}");
        }

        let error = ShipChassisCatalog::parse("chassis = []\nunknown = 1").unwrap_err();
        assert!(error.contains("unknown"), "{error}");
    }

    #[test]
    fn ship_chassis_catalog_reports_multiple_invalid_entries() {
        let invalid_stats = ENTRY
            .replace("max_health = 3", "max_health = 0")
            .replace("max_shields = 0", "max_shields = -1")
            .replace("ranged_speed = 20", "ranged_speed = 0\nranged_range = 8");
        let blank_id = ENTRY.replace("test_chassis", " ");
        let padded_id = ENTRY.replace("test_chassis", " test_chassis ");
        let contents = format!("{ENTRY}\n{invalid_stats}\n{blank_id}\n{padded_id}");
        let error = ShipChassisCatalog::parse(&contents).unwrap_err();

        for expected in [
            "duplicate chassis ID \"test_chassis\"",
            "chassis \"test_chassis\": stats.max_health",
            "chassis \"test_chassis\": stats.max_shields",
            "chassis \"test_chassis\": stats.ranged_speed",
            "chassis \"test_chassis\": stats.projectile_tiles_per_tick",
            "chassis entry 3 has an empty ID",
            "has surrounding whitespace",
            "missing required chassis \"chassis_init_player\"",
        ] {
            assert!(error.contains(expected), "expected {expected:?} in {error}");
        }
    }

    #[test]
    fn ship_chassis_read_error_includes_path() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(SHIP_CHASSIS_PATH)
            .join("not_a_file.toml");
        let error = ShipChassisCatalog::load(&path).unwrap_err();
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert!(error.contains("could not read file"), "{error}");
    }
}
