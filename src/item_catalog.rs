use std::{
    collections::{hash_map::Entry, HashMap},
    fs,
    path::Path,
};

use bevy::prelude::Resource;
use serde::Deserialize;

use crate::{components::inventory::ItemKind, text::cp437_index};

pub const ITEMS_PATH: &str = "assets/data/items.ron";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemFile {
    items: Vec<ItemDefinition>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDefinition {
    pub id: String,
    pub singular_name: String,
    pub plural_name: String,
    pub glyph: char,
    pub unit_weight: u32,
    pub base_credits: u32,
}

#[derive(Debug, Resource)]
pub struct ItemCatalog(HashMap<String, ItemDefinition>);

impl ItemCatalog {
    pub fn load(path: &Path) -> Result<Self, String> {
        let contents = fs::read_to_string(path)
            .map_err(|error| format!("{}: could not read file: {error}", path.display()))?;
        Self::parse(&contents).map_err(|error| format!("{}: {error}", path.display()))
    }

    pub fn get(&self, id: &str) -> Option<&ItemDefinition> {
        self.0.get(id)
    }

    pub(crate) fn parse(contents: &str) -> Result<Self, String> {
        let file: ItemFile =
            ron::from_str(contents).map_err(|error| format!("invalid RON: {error}"))?;

        let mut items = HashMap::with_capacity(file.items.len());
        let mut problems = Vec::new();
        for (index, definition) in file.items.into_iter().enumerate() {
            let id = &definition.id;
            if id.trim().is_empty() {
                problems.push(format!("item entry {} has an empty ID", index + 1));
            } else if id.trim() != id {
                problems.push(format!("item ID {id:?} has surrounding whitespace"));
            }
            if definition.singular_name.trim().is_empty() {
                problems.push(format!("item {id:?}: singular_name must not be blank"));
            }
            if definition.plural_name.trim().is_empty() {
                problems.push(format!("item {id:?}: plural_name must not be blank"));
            }
            if cp437_index(definition.glyph).is_none() {
                problems.push(format!(
                    "item {id:?}: unsupported glyph {:?}",
                    definition.glyph
                ));
            }

            match items.entry(definition.id.clone()) {
                Entry::Vacant(entry) => {
                    entry.insert(definition);
                }
                Entry::Occupied(entry) => {
                    problems.push(format!("duplicate item ID {:?}", entry.key()));
                }
            }
        }

        let starting_item = ItemKind::RepairKit.catalog_id();
        if !items.contains_key(starting_item) {
            problems.push(format!("missing starting loadout item {starting_item:?}"));
        }

        if problems.is_empty() {
            Ok(Self(items))
        } else {
            Err(format!(
                "item validation failed:\n- {}",
                problems.join("\n- ")
            ))
        }
    }
}

#[cfg(test)]
pub(crate) use tests::test_item_catalog;

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn test_item_catalog() -> ItemCatalog {
        ItemCatalog::parse(
            r#"(
                items: [
                    (id: "item_scrap", singular_name: "Scrap", plural_name: "Scrap", glyph: '*', unit_weight: 10, base_credits: 10),
                    (id: "item_spices", singular_name: "Spice", plural_name: "Spices", glyph: '~', unit_weight: 1, base_credits: 100),
                    (id: "item_plastics", singular_name: "Plastic", plural_name: "Plastics", glyph: '=', unit_weight: 5, base_credits: 25),
                    (id: "item_repair_kit", singular_name: "Repair Kit", plural_name: "Repair Kits", glyph: '+', unit_weight: 25, base_credits: 100),
                ],
            )"#,
        )
        .unwrap()
    }

    #[test]
    fn shipped_item_catalog_is_valid() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(ITEMS_PATH);
        ItemCatalog::load(&path).unwrap_or_else(|error| panic!("{error}"));
    }

    #[test]
    fn item_catalog_rejects_bad_schema() {
        for (source, expected) in [
            ("(items: [", "invalid RON"),
            (
                r#"(items: [(id: "new", singular_name: "New", plural_name: "New Items", glyph: '+', base_credits: 0)])"#,
                "unit_weight",
            ),
            (
                r#"(items: [(id: "new", singular_name: "New", plural_name: "New Items", glyph: '+', unit_weigth: 0, base_credits: 0)])"#,
                "unit_weigth",
            ),
            (
                r#"(items: [(id: "new", singular_name: "New", plural_name: "New Items", glyph: '+', unit_weight: -1, base_credits: 0)])"#,
                "invalid RON",
            ),
            (
                r#"(items: [(id: "new", singular_name: "New", plural_name: "New Items", unit_weight: 1, base_credits: 0)])"#,
                "glyph",
            ),
        ] {
            let error = ItemCatalog::parse(source).unwrap_err();
            assert!(error.contains(expected), "expected {expected:?} in {error}");
        }
    }

    #[test]
    fn item_catalog_reports_multiple_invalid_definitions() {
        let error = ItemCatalog::parse(
            r#"(
                items: [
                    (id: "part", singular_name: " ", plural_name: "", glyph: '🚀', unit_weight: 0, base_credits: 0),
                    (id: "part", singular_name: "Part", plural_name: "Parts", glyph: '*', unit_weight: 0, base_credits: 0),
                    (id: "", singular_name: "Part", plural_name: "Parts", glyph: '*', unit_weight: 0, base_credits: 0),
                ],
            )"#,
        )
        .unwrap_err();
        for expected in [
            "item \"part\": singular_name must not be blank",
            "item \"part\": plural_name must not be blank",
            "item \"part\": unsupported glyph",
            "duplicate item ID \"part\"",
            "item entry 3 has an empty ID",
            "missing starting loadout item \"item_repair_kit\"",
        ] {
            assert!(error.contains(expected), "expected {expected:?} in {error}");
        }
    }

    #[test]
    fn item_catalog_accepts_ids_without_an_item_kind() {
        let catalog = ItemCatalog::parse(
            r#"(
                items: [
                    (id: "item_repair_kit", singular_name: "Repair Kit", plural_name: "Repair Kits", glyph: '+', unit_weight: 25, base_credits: 100),
                    (id: "item_parts", singular_name: "Part", plural_name: "Parts", glyph: '*', unit_weight: 2, base_credits: 3),
                ],
            )"#,
        )
        .unwrap();
        let part = catalog.get("item_parts").unwrap();
        assert_eq!(part.glyph, '*');
        assert_eq!((part.unit_weight, part.base_credits), (2, 3));
    }
}
