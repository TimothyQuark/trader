//! Loads and validates item definitions used by cargo, spawning, and the UI.

use std::{
    borrow::Borrow,
    collections::{hash_map::Entry, HashMap},
    path::Path,
};

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

use super::catalog_file::{Catalog, Validation};
use crate::text::cp437_index;

pub const ITEMS_PATH: &str = "assets/data/items.toml";

// Must exist because player starting item
pub const REPAIR_KIT_ID: &str = "item_repair_kit";

/// Stable item identifier serialized as a plain string.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(String);

impl ItemId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for ItemId {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for ItemId {
    fn from(id: &str) -> Self {
        Self(id.to_owned())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ItemFile {
    items: Vec<ItemDefinition>,
}

/// Display properties, weight, and base value shared by all stacks of an item.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDefinition {
    pub id: ItemId,
    pub singular_name: String,
    pub plural_name: String,
    pub glyph: char,
    pub unit_weight: u32,
    pub base_credits: u32,
}

impl ItemDefinition {
    pub fn name_for(&self, quantity: u32) -> &str {
        if quantity == 1 {
            &self.singular_name
        } else {
            &self.plural_name
        }
    }

    pub fn weight_for(&self, quantity: u32) -> u64 {
        u64::from(self.unit_weight) * u64::from(quantity)
    }

    pub fn base_value_for(&self, quantity: u32) -> u64 {
        u64::from(self.base_credits) * u64::from(quantity)
    }
}

/// Lookup table of validated item definitions, keyed by item ID.
#[derive(Debug, Resource)]
pub struct ItemCatalog(HashMap<ItemId, ItemDefinition>);

impl ItemCatalog {
    /// Reads a TOML item catalog and includes its path in any error.
    pub fn load(path: &Path) -> Result<Self, String> {
        <Self as Catalog>::load(path, ())
    }

    pub fn get(&self, id: &str) -> Option<&ItemDefinition> {
        self.0.get(id)
    }

    /// Returns the definition for a known item ID. Panics if the ID is absent.
    pub fn definition(&self, id: &str) -> &ItemDefinition {
        self.get(id)
            .unwrap_or_else(|| panic!("missing catalog definition for item {id:?}"))
    }

    /// Decodes the catalog and collects definition errors before rejecting it.
    #[cfg(test)]
    pub(crate) fn parse(contents: &str) -> Result<Self, String> {
        <Self as Catalog>::parse(contents, ())
    }
}

impl Catalog for ItemCatalog {
    type File = ItemFile;
    type Context<'a> = ();

    fn from_file(file: Self::File, _: ()) -> Result<Self, String> {
        let mut items = HashMap::with_capacity(file.items.len());
        let mut problems = Validation::default();
        for (index, definition) in file.items.into_iter().enumerate() {
            let id = definition.id.as_str();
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
                    problems.push(format!("duplicate item ID {:?}", entry.key().as_str()));
                }
            }
        }

        if !items.contains_key(REPAIR_KIT_ID) {
            problems.push(format!("missing starting loadout item {REPAIR_KIT_ID:?}"));
        }

        problems.finish("item", Self(items))
    }
}

#[cfg(test)]
pub(crate) use tests::test_item_catalog;

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn test_item_catalog() -> ItemCatalog {
        ItemCatalog::parse(
            r#"
                items = [
                    { id = "item_scrap", singular_name = "Scrap", plural_name = "Scrap", glyph = "*", unit_weight = 10, base_credits = 10 },
                    { id = "item_spices", singular_name = "Spice", plural_name = "Spices", glyph = "~", unit_weight = 1, base_credits = 100 },
                    { id = "item_plastics", singular_name = "Plastic", plural_name = "Plastics", glyph = "=", unit_weight = 5, base_credits = 25 },
                    { id = "item_repair_kit", singular_name = "Repair Kit", plural_name = "Repair Kits", glyph = "+", unit_weight = 25, base_credits = 100 },
                    { id = "item_coil", singular_name = "Alloy Coil", plural_name = "Alloy Coils", glyph = "@", unit_weight = 17, base_credits = 40 },
                    { id = "item_badge", singular_name = "Badge", plural_name = "Badges", glyph = "B", unit_weight = 0, base_credits = 0 },
                ]
            "#,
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
            ("items = [", "invalid TOML"),
            (
                r#"items = [{ id = "new", singular_name = "New", plural_name = "New Items", glyph = "+", base_credits = 0 }]"#,
                "unit_weight",
            ),
            (
                r#"items = [{ id = "new", singular_name = "New", plural_name = "New Items", glyph = "+", unit_weigth = 0, base_credits = 0 }]"#,
                "unit_weigth",
            ),
            (
                r#"items = [{ id = "new", singular_name = "New", plural_name = "New Items", glyph = "+", unit_weight = -1, base_credits = 0 }]"#,
                "unit_weight",
            ),
            (
                r#"items = [{ id = "new", singular_name = "New", plural_name = "New Items", unit_weight = 1, base_credits = 0 }]"#,
                "glyph",
            ),
            (
                r#"items = [{ id = "new", singular_name = "New", plural_name = "New Items", glyph = "++", unit_weight = 1, base_credits = 0 }]"#,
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
            r#"
                items = [
                    { id = "part", singular_name = " ", plural_name = "", glyph = "🚀", unit_weight = 0, base_credits = 0 },
                    { id = "part", singular_name = "Part", plural_name = "Parts", glyph = "*", unit_weight = 0, base_credits = 0 },
                    { id = "", singular_name = "Part", plural_name = "Parts", glyph = "*", unit_weight = 0, base_credits = 0 },
                ]
            "#,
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
    fn item_catalog_resolves_arbitrary_ids() {
        let catalog = ItemCatalog::parse(
            r#"
                items = [
                    { id = "item_repair_kit", singular_name = "Repair Kit", plural_name = "Repair Kits", glyph = "+", unit_weight = 25, base_credits = 100 },
                    { id = "item_parts", singular_name = "Part", plural_name = "Parts", glyph = "*", unit_weight = 2, base_credits = 3 },
                ]
            "#,
        )
        .unwrap();
        let part = catalog.get("item_parts").unwrap();
        assert_eq!(part.glyph, '*');
        assert_eq!((part.unit_weight, part.base_credits), (2, 3));
    }
}
