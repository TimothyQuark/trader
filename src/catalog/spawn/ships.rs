//! Ship templates and their chassis, faction, and cargo validation.

use std::collections::{hash_map::Entry, HashMap};

use bevy::color::{Color, Srgba};
use serde::{de, Deserialize, Deserializer};

use super::SpawnContext;
use crate::{
    catalog::{
        catalog_file::{Catalog, Validation},
        item_catalog::{ItemCatalog, ItemId},
    },
    components::{
        inventory::ItemStack,
        ships::{Faction, ShipAi},
    },
    text::cp437_index,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SpawnShipsFile {
    ships: Vec<SpawnShip>,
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
    fn validate_cargo(&self, items: &ItemCatalog, problems: &mut Validation) {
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

#[derive(Debug)]
pub(super) struct SpawnShips(HashMap<String, SpawnShip>);

impl SpawnShips {
    pub(super) fn get(&self, id: &str) -> Option<&SpawnShip> {
        self.0.get(id)
    }
}

impl Catalog for SpawnShips {
    type File = SpawnShipsFile;
    type Context<'a> = SpawnContext<'a>;

    fn from_file(
        file: Self::File,
        SpawnContext {
            chassis,
            items,
            factions,
        }: Self::Context<'_>,
    ) -> Result<Self, String> {
        let mut ships = HashMap::with_capacity(file.ships.len());
        let mut problems = Validation::default();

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
            match ships.entry(id) {
                Entry::Vacant(entry) => {
                    entry.insert(ship);
                }
                Entry::Occupied(entry) => {
                    problems.push(format!("duplicate spawn ship ID {:?}", entry.key()));
                }
            }
        }

        problems.finish("spawn ship", Self(ships))
    }
}
