//! Loads faction IDs and directional relationships from game data.

use std::{
    collections::{hash_map::Entry, HashMap, HashSet},
    path::Path,
};

use bevy::prelude::Resource;
use serde::Deserialize;

use super::catalog_file::{Catalog, Validation};

pub const FACTIONS_PATH: &str = "assets/data/factions.toml";
pub const PLAYER_FACTION_ID: &str = "player";

/// The attitude of one faction toward another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Attitude {
    Neutral,
    Hostile,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FactionFile {
    factions: Vec<String>,
    #[serde(default)]
    hostile_to_others: Vec<String>,
    #[serde(default)]
    relationships: Vec<Relationship>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Relationship {
    from: String,
    to: String,
    attitude: Attitude,
}

/// Validated faction definitions and relationship rules.
#[derive(Debug, Resource)]
pub struct FactionCatalog {
    factions: HashSet<String>,
    hostile_to_others: HashSet<String>,
    relationships: HashMap<String, HashMap<String, Attitude>>,
}

impl FactionCatalog {
    /// Loads a TOML catalog and includes its path in any error.
    pub fn load(path: &Path) -> Result<Self, String> {
        <Self as Catalog>::load(path, ())
    }

    pub fn contains(&self, id: &str) -> bool {
        self.factions.contains(id)
    }

    pub fn is_hostile(&self, from: &str, to: &str) -> bool {
        self.attitude(from, to) == Some(Attitude::Hostile)
    }

    /// Resolves an explicit relationship first, then hostility toward other factions,
    /// then neutrality. Returns `None` if either faction ID is unknown.
    pub fn attitude(&self, from: &str, to: &str) -> Option<Attitude> {
        if !self.contains(from) || !self.contains(to) {
            return None;
        }

        if let Some(attitude) = self
            .relationships
            .get(from)
            .and_then(|targets| targets.get(to))
        {
            return Some(*attitude);
        }

        if from != to && self.hostile_to_others.contains(from) {
            Some(Attitude::Hostile)
        } else {
            Some(Attitude::Neutral)
        }
    }

    #[cfg(test)]
    fn parse(contents: &str) -> Result<Self, String> {
        <Self as Catalog>::parse(contents, ())
    }
}

impl Catalog for FactionCatalog {
    type File = FactionFile;
    type Context<'a> = ();

    fn from_file(file: Self::File, _: ()) -> Result<Self, String> {
        let mut factions = HashSet::with_capacity(file.factions.len());
        let mut hostile_to_others = HashSet::new();
        let mut relationships: HashMap<String, HashMap<String, Attitude>> = HashMap::new();
        let mut problems = Validation::default();

        for (index, id) in file.factions.into_iter().enumerate() {
            if id.trim().is_empty() {
                problems.push(format!("faction entry {} has an empty ID", index + 1));
            } else if id.trim() != id {
                problems.push(format!("faction ID {id:?} has surrounding whitespace"));
            }
            if factions.contains(&id) {
                problems.push(format!("duplicate faction ID {id:?}"));
            } else {
                factions.insert(id);
            }
        }
        if !factions.contains(PLAYER_FACTION_ID) {
            problems.push(format!("missing required faction {PLAYER_FACTION_ID:?}"));
        }

        for id in file.hostile_to_others {
            if !factions.contains(&id) {
                problems.push(format!(
                    "hostile_to_others references unknown faction {id:?}"
                ));
            }
            if hostile_to_others.contains(&id) {
                problems.push(format!(
                    "duplicate hostile_to_others rule for faction {id:?}"
                ));
            } else {
                hostile_to_others.insert(id);
            }
        }

        for Relationship { from, to, attitude } in file.relationships {
            if !factions.contains(&from) {
                problems.push(format!(
                    "relationship from {from:?} to {to:?}: unknown source faction {from:?}"
                ));
            }
            if !factions.contains(&to) {
                problems.push(format!(
                    "relationship from {from:?} to {to:?}: unknown target faction {to:?}"
                ));
            }

            match relationships.entry(from.clone()).or_default().entry(to) {
                Entry::Vacant(entry) => {
                    entry.insert(attitude);
                }
                Entry::Occupied(entry) => {
                    problems.push(format!(
                        "duplicate relationship from {from:?} to {:?}",
                        entry.key()
                    ));
                }
            }
        }

        problems.finish(
            "faction",
            Self {
                factions,
                hostile_to_others,
                relationships,
            },
        )
    }
}

#[cfg(test)]
pub(crate) fn test_faction_catalog() -> FactionCatalog {
    FactionCatalog::parse(include_str!("../../assets/data/factions.toml")).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_faction_catalog_resolves_starting_relationships() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FACTIONS_PATH);
        let catalog = FactionCatalog::load(&path).unwrap();

        for other in ["player", "traders", "neutral"] {
            assert_eq!(catalog.attitude("pirates", other), Some(Attitude::Hostile));
        }
        assert_eq!(
            catalog.attitude("pirates", "pirates"),
            Some(Attitude::Neutral)
        );
        assert_eq!(
            catalog.attitude("player", "pirates"),
            Some(Attitude::Hostile)
        );
        assert_eq!(
            catalog.attitude("player", "neutral"),
            Some(Attitude::Neutral)
        );
        assert_eq!(
            catalog.attitude("neutral", "pirates"),
            Some(Attitude::Neutral)
        );
    }

    #[test]
    fn faction_rules_apply_to_new_ids_and_allow_explicit_overrides() {
        let catalog = FactionCatalog::parse(
            r#"
                factions = ["player", "pirates", "new_faction", "protected"]
                hostile_to_others = ["pirates"]
                relationships = [{ from = "pirates", to = "protected", attitude = "Neutral" }]
            "#,
        )
        .unwrap();

        assert_eq!(
            catalog.attitude("pirates", "new_faction"),
            Some(Attitude::Hostile)
        );
        assert_eq!(
            catalog.attitude("new_faction", "pirates"),
            Some(Attitude::Neutral)
        );
        assert_eq!(
            catalog.attitude("pirates", "protected"),
            Some(Attitude::Neutral)
        );
        assert_eq!(catalog.attitude("pirates", "unknown"), None);
        assert_eq!(catalog.attitude("unknown", "pirates"), None);
    }

    #[test]
    fn omitted_relationship_sections_default_to_neutral() {
        let catalog = FactionCatalog::parse(r#"factions = ["player", "other"]"#).unwrap();
        assert_eq!(catalog.attitude("player", "other"), Some(Attitude::Neutral));
    }

    #[test]
    fn faction_catalog_reports_multiple_invalid_entries() {
        let error = FactionCatalog::parse(
            r#"
                factions = ["pirates", "pirates", " ", " player "]
                hostile_to_others = ["pirates", "pirates", "pirtaes"]
                relationships = [
                    { from = "pirtaes", to = "traders", attitude = "Hostile" },
                    { from = "pirates", to = "pirates", attitude = "Neutral" },
                    { from = "pirates", to = "pirates", attitude = "Hostile" },
                ]
            "#,
        )
        .unwrap_err();

        for expected in [
            "missing required faction \"player\"",
            "duplicate faction ID \"pirates\"",
            "faction entry 3 has an empty ID",
            "faction ID \" player \" has surrounding whitespace",
            "duplicate hostile_to_others rule for faction \"pirates\"",
            "hostile_to_others references unknown faction \"pirtaes\"",
            "unknown source faction \"pirtaes\"",
            "unknown target faction \"traders\"",
            "duplicate relationship from \"pirates\" to \"pirates\"",
        ] {
            assert!(error.contains(expected), "expected {expected:?} in {error}");
        }
    }

    #[test]
    fn faction_catalog_rejects_bad_schema() {
        for (source, expected) in [
            ("factions = [", "invalid TOML"),
            ("relationships = []", "factions"),
            ("factions = []\nrelations = []", "relations"),
            (
                r#"
                    factions = ["a"]
                    relationships = [{ from = "a", target = "a", attitude = "Neutral" }]
                "#,
                "target",
            ),
            (
                r#"
                    factions = ["a"]
                    relationships = [{ from = "a", to = "a", attitude = "Hostlie" }]
                "#,
                "Hostlie",
            ),
        ] {
            let error = FactionCatalog::parse(source).unwrap_err();
            assert!(error.contains(expected), "expected {expected:?} in {error}");
        }
    }
}
