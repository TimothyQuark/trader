use std::{
    collections::{hash_map::Entry, HashMap},
    fs,
    path::Path,
};

use bevy::prelude::Resource;
use serde::Deserialize;

pub const SHIP_CHASSIS_PATH: &str = "assets/data/ship_chassis.ron";

const REQUIRED_CHASSIS: [&str; 3] = [
    "chassis_init_player",
    "chassis_pirate_small",
    "chassis_pirate_big",
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChassisFile {
    chassis: Vec<ChassisDefinition>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChassisDefinition {
    pub id: String,
    pub cargo_capacity: u32,
    pub stats: ChassisStats,
}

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
}

#[derive(Debug, Resource)]
pub struct ShipChassisCatalog(HashMap<String, ChassisDefinition>);

impl ShipChassisCatalog {
    /// Reads and validates a catalog without starting a Bevy app.
    pub fn load(path: &Path) -> Result<Self, String> {
        let contents = fs::read_to_string(path)
            .map_err(|error| format!("{}: could not read file: {error}", path.display()))?;
        Self::parse(&contents).map_err(|error| format!("{}: {error}", path.display()))
    }

    pub fn get(&self, id: &str) -> Option<&ChassisDefinition> {
        self.0.get(id)
    }

    fn parse(contents: &str) -> Result<Self, String> {
        let file: ChassisFile =
            ron::from_str(contents).map_err(|error| format!("invalid RON: {error}"))?;

        let mut chassis = HashMap::with_capacity(file.chassis.len());
        let mut problems = Vec::new();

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

            match chassis.entry(definition.id.clone()) {
                Entry::Vacant(entry) => {
                    entry.insert(definition);
                }
                Entry::Occupied(entry) => {
                    problems.push(format!("duplicate chassis ID {:?}", entry.key()));
                }
            }
        }

        for id in REQUIRED_CHASSIS {
            if !chassis.contains_key(id) {
                problems.push(format!("missing required chassis {id:?}"));
            }
        }

        if problems.is_empty() {
            Ok(Self(chassis))
        } else {
            Err(format!(
                "chassis validation failed:\n- {}",
                problems.join("\n- ")
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = r#"(
        id: "test_chassis",
        cargo_capacity: 75,
        stats: (
            starting_fuel: 100,
            speed: 2,
            max_health: 3,
            health_regen: 0,
            armor: 2,
            max_shields: 0,
            shield_regen: 0,
            melee_speed: 4,
            melee_dmg: 1,
            ranged_speed: 20,
            ranged_dmg: 1,
        ),
    )"#;

    fn with_required_entries(extra_entries: &str) -> String {
        let [player, small, big] = REQUIRED_CHASSIS.map(|id| ENTRY.replace("test_chassis", id));
        format!("(chassis: [{player}, {small}, {big}, {extra_entries}])")
    }

    #[test]
    fn shipped_ship_chassis_catalog_is_valid() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(SHIP_CHASSIS_PATH);
        let catalog = ShipChassisCatalog::load(&path).unwrap_or_else(|error| panic!("{error}"));
        for id in REQUIRED_CHASSIS {
            assert!(catalog.get(id).is_some(), "missing shipped chassis {id}");
        }
    }

    #[test]
    fn ship_chassis_catalog_accepts_additional_ids() {
        let catalog = ShipChassisCatalog::parse(&with_required_entries(ENTRY)).unwrap();
        let extra = catalog.get("test_chassis").unwrap();
        assert_eq!(extra.cargo_capacity, 75);
        assert_eq!(extra.stats.max_shields, 0);
    }

    #[test]
    fn ship_chassis_catalog_rejects_bad_schema() {
        for (bad_entry, expected) in [
            (ENTRY.replace("max_health: 3,", ""), "max_health"),
            (ENTRY.replace("max_health", "max_heath"), "max_heath"),
            (
                ENTRY.replace("cargo_capacity", "cargo_capcity"),
                "cargo_capcity",
            ),
            (ENTRY.replace("75", "\"heavy\""), "invalid RON"),
            (ENTRY.replace("75", "-1"), "invalid RON"),
            ("(".to_owned(), "invalid RON"),
        ] {
            let error = ShipChassisCatalog::parse(&with_required_entries(&bad_entry)).unwrap_err();
            assert!(error.contains(expected), "expected {expected:?} in {error}");
        }

        let error = ShipChassisCatalog::parse("(chassis: [], unknown: 1)").unwrap_err();
        assert!(error.contains("unknown"), "{error}");
    }

    #[test]
    fn ship_chassis_catalog_reports_multiple_invalid_entries() {
        let invalid_stats = ENTRY
            .replace("max_health: 3", "max_health: 0")
            .replace("max_shields: 0", "max_shields: -1");
        let blank_id = ENTRY.replace("test_chassis", " ");
        let padded_id = ENTRY.replace("test_chassis", " test_chassis ");
        let contents = format!("(chassis: [{ENTRY}, {invalid_stats}, {blank_id}, {padded_id}])");
        let error = ShipChassisCatalog::parse(&contents).unwrap_err();

        for expected in [
            "duplicate chassis ID \"test_chassis\"",
            "chassis \"test_chassis\": stats.max_health",
            "chassis \"test_chassis\": stats.max_shields",
            "chassis entry 3 has an empty ID",
            "has surrounding whitespace",
            "missing required chassis \"chassis_init_player\"",
            "missing required chassis \"chassis_pirate_small\"",
            "missing required chassis \"chassis_pirate_big\"",
        ] {
            assert!(error.contains(expected), "expected {expected:?} in {error}");
        }
    }

    #[test]
    fn ship_chassis_read_error_includes_path() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(SHIP_CHASSIS_PATH)
            .join("not_a_file.ron");
        let error = ShipChassisCatalog::load(&path).unwrap_err();
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert!(error.contains("could not read file"), "{error}");
    }
}
