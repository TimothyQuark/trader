//! Loads encounter tables and ship templates, then computes spawn odds by map depth.

use std::{collections::HashMap, path::Path};

use bevy::{
    color::{Color, Srgba},
    prelude::Resource,
};
use rand::{distr::weighted::WeightedIndex, RngExt};
use serde::{de, Deserialize, Deserializer};

use crate::{
    catalog_file,
    components::{
        inventory::ItemStack,
        ships::{Faction, ShipAi},
    },
    faction_catalog::FactionCatalog,
    item_catalog::{ItemCatalog, ItemId},
    ship_chassis::ShipChassisCatalog,
    text::cp437_index,
};

pub const SPAWN_TABLES_PATH: &str = "assets/data/spawn_tables.toml";
pub const EMPTY_SPACE_TABLE: &str = "empty_space";
pub(crate) const GRAVEYARD_TABLE: &str = "graveyard";
pub(crate) const GRAVEYARD_AMBUSH_TABLE: &str = "graveyard_ambush";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpawnFile {
    ships: Vec<SpawnShip>,
    tables: Vec<SpawnTable>,
}

/// Template for a spawned ship, including its allegiance, behavior, and loadout.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpawnShip {
    id: String,
    pub name: String,
    pub glyph: char,
    #[serde(
        default = "default_ship_foreground",
        deserialize_with = "deserialize_foreground"
    )]
    pub fg: Color,
    pub chassis: String,
    pub faction: Faction,
    #[serde(default)]
    pub ai: ShipAi,
    #[serde(default)]
    pub visible_stacks: Vec<ItemStack>,
    #[serde(default)]
    pub hidden_stacks: Vec<ItemStack>,
    #[serde(default)]
    pub cargo_rolls: Vec<CargoRoll>,
}

fn default_ship_foreground() -> Color {
    Srgba::RED.into()
}

fn deserialize_foreground<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Color, D::Error> {
    let hex = String::deserialize(deserializer)?;
    Srgba::hex(&hex).map(Color::from).map_err(|error| {
        de::Error::custom(format!("invalid foreground color (fg) {hex:?}: {error}"))
    })
}

/// An independent chance to add a random quantity of one item to a ship's cargo.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CargoRoll {
    pub item: ItemId,
    pub chance: f64,
    pub min_quantity: u32,
    pub max_quantity: u32,
}

impl SpawnShip {
    /// Checks item references, roll ranges, and whether a combined salvage stack could overflow.
    fn validate_cargo(&self, items: &ItemCatalog, problems: &mut Vec<String>) {
        let id = &self.id;
        for (index, roll) in self.cargo_rolls.iter().enumerate() {
            let entry = index + 1;
            if !(0.0..=1.0).contains(&roll.chance) {
                problems.push(format!(
                    "ship {id:?}: cargo_rolls entry {entry} chance must be between 0 and 1"
                ));
            }
            if roll.min_quantity > roll.max_quantity {
                problems.push(format!(
                    "ship {id:?}: cargo_rolls entry {entry} min_quantity exceeds max_quantity"
                ));
            }
        }

        // All visible and hidden stacks can end up in the same debris inventory.
        let fixed = self
            .visible_stacks
            .iter()
            .map(|stack| ("visible_stacks", &stack.item, stack.quantity))
            .chain(
                self.hidden_stacks
                    .iter()
                    .map(|stack| ("hidden_stacks", &stack.item, stack.quantity)),
            );
        let rolled = self.cargo_rolls.iter().map(|roll| {
            let quantity = if roll.chance > 0.0 {
                roll.max_quantity
            } else {
                0
            };
            ("cargo_rolls", &roll.item, quantity)
        });
        let mut totals = HashMap::<&str, u32>::new();
        for (field, item, quantity) in fixed.chain(rolled) {
            let item_id = item.as_str();
            if items.get(item_id).is_none() {
                problems.push(format!(
                    "ship {id:?}: {field} references unknown item {item_id:?}"
                ));
            }
            let total = totals.entry(item_id).or_default();
            match total.checked_add(quantity) {
                Some(sum) => *total = sum,
                None => problems.push(format!(
                    "ship {id:?}: combined cargo quantity for {item_id:?} exceeds {}",
                    u32::MAX
                )),
            }
        }
    }
}

/// Result of a spawn roll: a named ship template, debris, or an empty tile.
#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    content = "id",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum SpawnTarget {
    Ship(String),
    Debris,
    Nothing,
}

/// One spawn result with a base weight and an optional increase per level.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpawnEntry {
    pub target: SpawnTarget,
    weight: u32,
    #[serde(default)]
    weight_per_depth: u32,
}

/// Controls the number of spawn-table rolls for a room.
/// See attempt_count for exact implementation
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpawnAttempts {
    min: u32,       // min roll, before offset
    max: u32,       // max roll, before offset
    offset: i32,    // flat modifier to roll attempts
    per_depth: u32, // additional rolls per level beyond the first
    #[serde(default = "uncapped_rolls")]
    max_rolls: u64, // Optional: hard max to number of rolls
}

fn uncapped_rolls() -> u64 {
    u64::MAX
}

/// Number of spawn attempts and the weighted outcomes available for each attempt.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpawnTable {
    pub id: String,
    attempts: SpawnAttempts,
    pub entries: Vec<SpawnEntry>,
}

impl SpawnTable {
    /// Rolls an attempt count, then applies the offset, depth bonus, and configured cap.
    pub fn attempt_count(&self, depth: i32, rng: &mut impl RngExt) -> u64 {
        let attempts = &self.attempts;
        let roll = i64::from(rng.random_range(attempts.min..=attempts.max));
        let increase = i64::from(depth_steps(depth)) * i64::from(attempts.per_depth);
        let adjusted = (roll + i64::from(attempts.offset) + increase).max(0) as u64;
        adjusted.min(attempts.max_rolls)
    }

    /// Returns the depth-adjusted distribution over the table's entry indices.
    pub fn distribution(&self, depth: i32) -> WeightedIndex<u128> {
        let steps = u128::from(depth_steps(depth));
        WeightedIndex::new(
            self.entries
                .iter()
                .map(|entry| u128::from(entry.weight) + u128::from(entry.weight_per_depth) * steps),
        )
        .expect("a validated spawn table has positive total weight")
    }
}

fn depth_steps(depth: i32) -> u32 {
    (depth.max(1) - 1) as u32
}

/// Validated ship templates and encounter tables used by map generation.
#[derive(Debug, Resource)]
pub struct SpawnTables {
    ships: HashMap<String, SpawnShip>,
    tables: HashMap<String, SpawnTable>,
}

impl SpawnTables {
    /// Reads the TOML definitions and checks references against the loaded catalogs.
    pub fn load(
        path: &Path,
        chassis: &ShipChassisCatalog,
        items: &ItemCatalog,
        factions: &FactionCatalog,
    ) -> Result<Self, String> {
        catalog_file::load(path, |contents| {
            Self::parse(contents, chassis, items, factions)
        })
    }

    /// Decodes the file and collects validation errors across ships and tables.
    pub(crate) fn parse(
        contents: &str,
        chassis: &ShipChassisCatalog,
        items: &ItemCatalog,
        factions: &FactionCatalog,
    ) -> Result<Self, String> {
        let file: SpawnFile = catalog_file::parse(contents)?;

        let mut ships = HashMap::with_capacity(file.ships.len());
        let mut tables = HashMap::with_capacity(file.tables.len());
        let mut problems = Vec::new();

        for ship in file.ships {
            let id = ship.id.clone();
            if id.is_empty() || id.trim() != id {
                problems.push(format!("invalid spawn ship ID {id:?}"));
            }
            if ship.name.trim().is_empty() {
                problems.push(format!("ship {id:?}: name must not be blank"));
            }
            if cp437_index(ship.glyph).is_none() {
                problems.push(format!("ship {id:?}: unsupported glyph {:?}", ship.glyph));
            }
            if chassis.get(&ship.chassis).is_none() {
                problems.push(format!("ship {id:?}: unknown chassis {:?}", ship.chassis));
            }
            if !factions.contains(&ship.faction.0) {
                problems.push(format!("ship {id:?}: unknown faction {:?}", ship.faction.0));
            }
            ship.validate_cargo(items, &mut problems);
            if ships.insert(id.clone(), ship).is_some() {
                problems.push(format!("duplicate spawn ship ID {id:?}"));
            }
        }

        for table in file.tables {
            let id = table.id.clone();
            if id.is_empty() || id.trim() != id {
                problems.push(format!("invalid spawn table ID {id:?}"));
            }
            if table.attempts.min > table.attempts.max {
                problems.push(format!("table {id:?}: attempts.min exceeds attempts.max"));
            }
            if !table.entries.iter().any(|entry| entry.weight > 0) {
                problems.push(format!(
                    "table {id:?}: no positive entry weights at depth 1"
                ));
            }
            for entry in &table.entries {
                if let SpawnTarget::Ship(ship) = &entry.target {
                    if !ships.contains_key(ship) {
                        problems.push(format!("table {id:?}: unknown spawn ship {ship:?}"));
                    }
                }
            }
            if tables.insert(id.clone(), table).is_some() {
                problems.push(format!("duplicate spawn table ID {id:?}"));
            }
        }

        for id in [EMPTY_SPACE_TABLE, GRAVEYARD_TABLE, GRAVEYARD_AMBUSH_TABLE] {
            if !tables.contains_key(id) {
                problems.push(format!("missing required spawn table {id:?}"));
            }
        }

        if problems.is_empty() {
            Ok(Self { ships, tables })
        } else {
            Err(format!(
                "spawn table validation failed:\n- {}",
                problems.join("\n- ")
            ))
        }
    }

    pub fn table(&self, id: &str) -> &SpawnTable {
        self.tables
            .get(id)
            .unwrap_or_else(|| panic!("missing validated spawn table {id:?}"))
    }

    pub fn ship(&self, id: &str) -> &SpawnShip {
        self.ships
            .get(id)
            .unwrap_or_else(|| panic!("missing validated spawn ship {id:?}"))
    }
}

#[cfg(test)]
mod tests {
    use rand::{distr::Distribution, rngs::StdRng, SeedableRng};

    use super::*;
    use crate::{
        faction_catalog::{test_faction_catalog, FACTIONS_PATH},
        item_catalog::{test_item_catalog, ITEMS_PATH},
        ship_chassis::{test_catalog, SHIP_CHASSIS_PATH},
    };

    const TABLES: &str = r#"
        [[ships]]
        id = "escort"
        name = "Escort"
        glyph = "e"
        chassis = "chassis_pirate_small"
        faction = "pirates"

        [[tables]]
        id = "empty_space"
        attempts = { min = 1, max = 1, offset = -2, per_depth = 2 }
        entries = [
            { target = { kind = "ship", id = "escort" }, weight = 2, weight_per_depth = 3 },
            { target = { kind = "debris" }, weight = 0 },
            { target = { kind = "nothing" }, weight = 1 },
        ]

        [[tables]]
        id = "graveyard_ambush"
        attempts = { min = 2, max = 3, offset = 0, per_depth = 0 }
        entries = [{ target = { kind = "ship", id = "escort" }, weight = 1 }]

        [[tables]]
        id = "graveyard"
        attempts = { min = 0, max = 0, offset = 0, per_depth = 0 }
        entries = [{ target = { kind = "nothing" }, weight = 1 }]
    "#;

    #[test]
    fn shipped_spawn_tables_match_catalogs_and_keep_satellites_out_of_ambushes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let chassis = ShipChassisCatalog::load(&root.join(SHIP_CHASSIS_PATH)).unwrap();
        let items = ItemCatalog::load(&root.join(ITEMS_PATH)).unwrap();
        let factions = FactionCatalog::load(&root.join(FACTIONS_PATH)).unwrap();
        let tables = SpawnTables::load(&root.join(SPAWN_TABLES_PATH), &chassis, &items, &factions)
            .unwrap_or_else(|error| panic!("{error}"));
        let graveyard = tables.table(GRAVEYARD_TABLE);
        let mut rng = StdRng::seed_from_u64(42);
        for depth in [1, 10] {
            assert_eq!(graveyard.attempt_count(depth, &mut rng), 2);
            let distribution = graveyard.distribution(depth);
            assert_eq!(distribution.weight(0), Some(9));
            assert_eq!(distribution.weight(1), Some(1));
            assert_eq!(distribution.weight(2), Some(10));
        }
        let [satellite, station, empty] = graveyard.entries.as_slice() else {
            panic!("expected exactly three graveyard spawn outcomes");
        };
        assert!(matches!(&satellite.target, SpawnTarget::Ship(id) if id == "satellite"));
        assert!(
            matches!(&station.target, SpawnTarget::Ship(id) if id == "broken_research_station")
        );
        assert!(matches!(empty.target, SpawnTarget::Nothing));
        assert!(tables.table(GRAVEYARD_AMBUSH_TABLE).entries.iter().all(|entry| {
            matches!(&entry.target, SpawnTarget::Ship(id) if tables.ship(id).faction.0 == "pirates")
        }));
    }

    #[test]
    fn spawn_table_scales_attempts_and_weights_by_depth() {
        let catalog = SpawnTables::parse(
            TABLES,
            &test_catalog(1000),
            &test_item_catalog(),
            &test_faction_catalog(),
        )
        .unwrap();
        let table = catalog.table(EMPTY_SPACE_TABLE);
        let mut rng = StdRng::seed_from_u64(42);

        assert_eq!(table.attempt_count(1, &mut rng), 0);
        assert_eq!(table.attempt_count(3, &mut rng), 3);
        assert_eq!(table.distribution(1).weight(0), Some(2));
        let deep = table.distribution(3);
        assert_eq!(deep.weight(0), Some(8));
        assert_eq!(deep.weight(1), Some(0));
        assert_eq!(deep.weight(2), Some(1));
        for _ in 0..50 {
            assert_ne!(deep.sample(&mut rng), 1);
        }
    }

    #[test]
    fn spawn_table_caps_attempts_after_depth_scaling() {
        let capped = TABLES.replace("per_depth = 2 }", "per_depth = 2, max_rolls = 2 }");
        let catalog = SpawnTables::parse(
            &capped,
            &test_catalog(1000),
            &test_item_catalog(),
            &test_faction_catalog(),
        )
        .unwrap();
        let table = catalog.table(EMPTY_SPACE_TABLE);
        let mut rng = StdRng::seed_from_u64(42);

        assert_eq!(table.attempt_count(1, &mut rng), 0);
        assert_eq!(table.attempt_count(2, &mut rng), 1);
        assert_eq!(table.attempt_count(3, &mut rng), 2);
        assert_eq!(table.attempt_count(100, &mut rng), 2);
    }

    #[test]
    fn spawn_ship_cargo_lists_can_be_omitted_or_empty() {
        let chassis = test_catalog(1000);
        let items = test_item_catalog();
        let explicit = TABLES.replacen(
            "[[tables]]",
            "visible_stacks = []\nhidden_stacks = []\ncargo_rolls = []\n\n[[tables]]",
            1,
        );
        for contents in [TABLES, &explicit] {
            let catalog =
                SpawnTables::parse(contents, &chassis, &items, &test_faction_catalog()).unwrap();
            let ship = catalog.ship("escort");
            assert!(ship.visible_stacks.is_empty());
            assert!(ship.hidden_stacks.is_empty());
            assert!(ship.cargo_rolls.is_empty());
        }
    }

    #[test]
    fn spawn_tables_reject_cargo_absent_from_the_item_catalog() {
        let items = ItemCatalog::parse(
            r#"
                [[items]]
                id = "item_repair_kit"
                singular_name = "Repair Kit"
                plural_name = "Repair Kits"
                glyph = "+"
                unit_weight = 25
                base_credits = 100
            "#,
        )
        .unwrap();
        let contents = TABLES.replacen(
            "[[tables]]",
            r#"
                visible_stacks = [{ item = "item_scrap", quantity = 1 }]
                hidden_stacks = [{ item = "item_plastics", quantity = 2 }]
                cargo_rolls = [{ item = "item_spices", chance = 0.0, min_quantity = 1, max_quantity = 3 }]

                [[tables]]
            "#,
            1,
        );
        let error = SpawnTables::parse(
            &contents,
            &test_catalog(1000),
            &items,
            &test_faction_catalog(),
        )
        .unwrap_err();
        for expected in [
            "ship \"escort\": visible_stacks references unknown item \"item_scrap\"",
            "ship \"escort\": hidden_stacks references unknown item \"item_plastics\"",
            "ship \"escort\": cargo_rolls references unknown item \"item_spices\"",
        ] {
            assert!(error.contains(expected), "expected {expected:?} in {error}");
        }
    }

    #[test]
    fn spawn_tables_reject_invalid_entries_and_references() {
        let chassis = test_catalog(1000);
        let items = test_item_catalog();
        let factions = test_faction_catalog();
        for (contents, expected) in [
            (
                TABLES.replace("chassis_pirate_small", "no_such_chassis"),
                "unknown chassis \"no_such_chassis\"",
            ),
            (
                TABLES.replace(r#"faction = "pirates""#, ""),
                "missing field `faction`",
            ),
            (
                TABLES.replace(r#"faction = "pirates""#, r#"faction = "unregistered""#),
                "ship \"escort\": unknown faction \"unregistered\"",
            ),
            (
                TABLES.replace(r#"glyph = "e""#, "glyph = \"e\"\nai = \"PursueSomeone\""),
                "PursueSomeone",
            ),
            (TABLES.replace(r#"glyph = "e""#, r#"glyph = "🚀""#), "unsupported glyph"),
            (
                TABLES.replace(r#"glyph = "e""#, "glyph = \"e\"\nfg = \"not-a-color\""),
                "invalid foreground color (fg)",
            ),
            (
                TABLES.replace(
                    r#"glyph = "e""#,
                    r#"glyph = "e"
                    visible_stacks = [{ item = "item_unknown", quantity = 1 }]"#,
                ),
                "visible_stacks references unknown item \"item_unknown\"",
            ),
            (
                TABLES.replace(
                    r#"glyph = "e""#,
                    r#"glyph = "e"
                    visible_stacks = [{ item = "item_spices", quantity = 4294967292 }]
                    hidden_stacks = [{ item = "item_spices", quantity = 1 }]
                    cargo_rolls = [{ item = "item_spices", chance = 0.4, min_quantity = 1, max_quantity = 3 }]"#,
                ),
                "combined cargo quantity for \"item_spices\" exceeds",
            ),
            (
                TABLES.replace(
                    r#"glyph = "e""#,
                    r#"glyph = "e"
                    cargo_rolls = [{ item = "item_scrap", chance = 1.1, min_quantity = 1, max_quantity = 2 }]"#,
                ),
                "cargo_rolls entry 1 chance must be between 0 and 1",
            ),
            (
                TABLES.replace(
                    r#"glyph = "e""#,
                    r#"glyph = "e"
                    cargo_rolls = [{ item = "item_scrap", chance = 0.5, min_quantity = 3, max_quantity = 2 }]"#,
                ),
                "cargo_rolls entry 1 min_quantity exceeds max_quantity",
            ),
            (
                TABLES.replace(r#"kind = "ship", id = "escort""#, r#"kind = "ship", id = "missing""#),
                "unknown spawn ship \"missing\"",
            ),
            (
                TABLES.replace(r#"kind = "ship", id = "escort""#, r#"kind = "ship""#),
                "missing field `id`",
            ),
            (
                TABLES.replace(r#"kind = "debris""#, r#"kind = "debris", ship_id = "escort""#),
                "ship_id",
            ),
            (
                TABLES.replace("empty_space", "other_room"),
                "missing required spawn table \"empty_space\"",
            ),
            (
                TABLES.replace("graveyard_ambush", "other_room"),
                "missing required spawn table \"graveyard_ambush\"",
            ),
            (
                TABLES.replace("\"graveyard\"", "\"other_room\""),
                "missing required spawn table \"graveyard\"",
            ),
            (
                TABLES.replace("min = 1", "min = 2"),
                "attempts.min exceeds attempts.max",
            ),
            (
                TABLES.replace("weight = 1", "weight = 0").replace("weight = 2", "weight = 0"),
                "no positive entry weights",
            ),
            (
                TABLES.replacen(
                    "[[tables]]",
                    r#"
                        [[ships]]
                        id = "escort"
                        name = "Duplicate"
                        glyph = "d"
                        chassis = "chassis_pirate_small"
                        faction = "neutral"

                        [[tables]]
                    "#,
                    1,
                ),
                "duplicate spawn ship ID \"escort\"",
            ),
            (
                TABLES.replace("offset = -2", "offsat = -2"),
                "offsat",
            ),
        ] {
            let error = SpawnTables::parse(&contents, &chassis, &items, &factions).unwrap_err();
            assert!(error.contains(expected), "expected {expected:?} in {error}");
        }
    }
}
