//! Encounter tables, ship references, and depth-adjusted spawn odds.

use std::collections::{hash_map::Entry, HashMap};

use rand::{distr::weighted::WeightedIndex, RngExt};
use serde::Deserialize;

use super::ships::SpawnShips;
use crate::catalog::catalog_file::{Catalog, Validation};

pub const EMPTY_SPACE_TABLE: &str = "empty_space";
pub(crate) const GRAVEYARD_TABLE: &str = "graveyard";
pub(crate) const GRAVEYARD_AMBUSH_TABLE: &str = "graveyard_ambush";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SpawnTablesFile {
    tables: Vec<SpawnTable>,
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

#[derive(Debug)]
pub(super) struct EncounterTables(HashMap<String, SpawnTable>);

impl EncounterTables {
    pub(super) fn get(&self, id: &str) -> Option<&SpawnTable> {
        self.0.get(id)
    }
}

impl Catalog for EncounterTables {
    type File = SpawnTablesFile;
    type Context<'a> = &'a SpawnShips;

    fn from_file(file: Self::File, ships: &SpawnShips) -> Result<Self, String> {
        let mut tables = HashMap::with_capacity(file.tables.len());
        let mut problems = Validation::default();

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
                    if ships.get(ship).is_none() {
                        problems.push(format!("table {id:?}: unknown spawn ship {ship:?}"));
                    }
                }
            }
            match tables.entry(id) {
                Entry::Vacant(entry) => {
                    entry.insert(table);
                }
                Entry::Occupied(entry) => {
                    problems.push(format!("duplicate spawn table ID {:?}", entry.key()));
                }
            }
        }

        for id in [EMPTY_SPACE_TABLE, GRAVEYARD_TABLE, GRAVEYARD_AMBUSH_TABLE] {
            if !tables.contains_key(id) {
                problems.push(format!("missing required spawn table {id:?}"));
            }
        }

        problems.finish("spawn table", Self(tables))
    }
}
