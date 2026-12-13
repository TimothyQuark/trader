//! Loads validated ship templates and encounter tables as one Bevy resource.

use std::path::Path;

use bevy::prelude::Resource;

use super::{
    catalog_file::Catalog, faction_catalog::FactionCatalog, item_catalog::ItemCatalog,
    ship_chassis::ShipChassisCatalog,
};

mod ships;
mod tables;
#[cfg(test)]
mod tests;

use ships::SpawnShips;
use tables::EncounterTables;

pub(crate) use ships::SpawnShip;
pub(crate) use tables::{
    SpawnTable, SpawnTarget, EMPTY_SPACE_TABLE, GRAVEYARD_AMBUSH_TABLE, GRAVEYARD_TABLE,
};

pub const SPAWN_SHIPS_PATH: &str = "assets/data/spawn_ships.toml";
pub const SPAWN_TABLES_PATH: &str = "assets/data/spawn_tables.toml";

/// Validated ship templates and encounter tables used by map generation.
#[derive(Debug, Resource)]
pub struct SpawnCatalog {
    ships: SpawnShips,
    tables: EncounterTables,
}

pub(crate) struct SpawnContext<'a> {
    pub chassis: &'a ShipChassisCatalog,
    pub items: &'a ItemCatalog,
    pub factions: &'a FactionCatalog,
}

impl SpawnCatalog {
    /// Validates ship templates first, then loads the tables that reference them.
    pub(crate) fn load(
        ships_path: &Path,
        tables_path: &Path,
        context: SpawnContext<'_>,
    ) -> Result<Self, String> {
        let ships = SpawnShips::load(ships_path, context)?;
        let tables = EncounterTables::load(tables_path, &ships)?;
        Ok(Self { ships, tables })
    }

    #[cfg(test)]
    pub(crate) fn parse(
        ships_contents: &str,
        tables_contents: &str,
        chassis: &ShipChassisCatalog,
        items: &ItemCatalog,
        factions: &FactionCatalog,
    ) -> Result<Self, String> {
        let ships = SpawnShips::parse(
            ships_contents,
            SpawnContext {
                chassis,
                items,
                factions,
            },
        )?;
        let tables = EncounterTables::parse(tables_contents, &ships)?;
        Ok(Self { ships, tables })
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
