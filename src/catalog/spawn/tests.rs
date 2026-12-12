use std::path::Path;

use rand::{distr::Distribution, rngs::StdRng, SeedableRng};

use super::{
    SpawnCatalog, SpawnContext, SpawnTarget, EMPTY_SPACE_TABLE, GRAVEYARD_AMBUSH_TABLE,
    GRAVEYARD_TABLE, SPAWN_SHIPS_PATH, SPAWN_TABLES_PATH,
};
use crate::catalog::{
    faction_catalog::{test_faction_catalog, FactionCatalog, FACTIONS_PATH},
    item_catalog::{test_item_catalog, ItemCatalog, ITEMS_PATH},
    ship_chassis::{test_catalog, ShipChassisCatalog, SHIP_CHASSIS_PATH},
};

const SHIPS: &str = r#"
    [[ships]]
    id = "escort"
    name = "Escort"
    glyph = "e"
    chassis = "chassis_pirate_small"
    faction = "pirates"
"#;

const TABLES: &str = r#"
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
    let tables = SpawnCatalog::load(
        &root.join(SPAWN_SHIPS_PATH),
        &root.join(SPAWN_TABLES_PATH),
        SpawnContext {
            chassis: &chassis,
            items: &items,
            factions: &factions,
        },
    )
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
    assert!(matches!(&station.target, SpawnTarget::Ship(id) if id == "broken_research_station"));
    assert!(matches!(empty.target, SpawnTarget::Nothing));
    assert!(tables
        .table(GRAVEYARD_AMBUSH_TABLE)
        .entries
        .iter()
        .all(|entry| {
            matches!(&entry.target, SpawnTarget::Ship(id) if tables.ship(id).faction.0 == "pirates")
        }));
}

#[test]
fn spawn_table_scales_attempts_and_weights_by_depth() {
    let catalog = SpawnCatalog::parse(
        SHIPS,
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
    let catalog = SpawnCatalog::parse(
        SHIPS,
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
    let explicit = format!("{SHIPS}\nvisible_stacks = []\nhidden_stacks = []\ncargo_rolls = []");
    for contents in [SHIPS, &explicit] {
        let catalog =
            SpawnCatalog::parse(contents, TABLES, &chassis, &items, &test_faction_catalog())
                .unwrap();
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
    let contents = format!(
        r#"
            {SHIPS}
            visible_stacks = [{{ item = "item_scrap", quantity = 1 }}]
            hidden_stacks = [{{ item = "item_plastics", quantity = 2 }}]
            cargo_rolls = [{{ item = "item_spices", chance = 0.0, min_quantity = 1, max_quantity = 3 }}]
        "#
    );
    let error = SpawnCatalog::parse(
        &contents,
        TABLES,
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
fn spawn_ships_reject_invalid_entries_and_references() {
    let chassis = test_catalog(1000);
    let items = test_item_catalog();
    let factions = test_faction_catalog();
    for (contents, expected) in [
        (
            SHIPS.replace("chassis_pirate_small", "no_such_chassis"),
            "unknown chassis \"no_such_chassis\"",
        ),
        (
            SHIPS.replace(r#"faction = "pirates""#, ""),
            "missing field `faction`",
        ),
        (
            SHIPS.replace(r#"faction = "pirates""#, r#"faction = "unregistered""#),
            "ship \"escort\": unknown faction \"unregistered\"",
        ),
        (
            SHIPS.replace(r#"glyph = "e""#, "glyph = \"e\"\nai = \"PursueSomeone\""),
            "PursueSomeone",
        ),
        (SHIPS.replace(r#"glyph = "e""#, r#"glyph = "🚀""#), "unsupported glyph"),
        (
            SHIPS.replace(r#"glyph = "e""#, "glyph = \"e\"\nfg = \"not-a-color\""),
            "invalid foreground color (fg)",
        ),
        (
            SHIPS.replace(
                r#"glyph = "e""#,
                r#"glyph = "e"
                visible_stacks = [{ item = "item_unknown", quantity = 1 }]"#,
            ),
            "visible_stacks references unknown item \"item_unknown\"",
        ),
        (
            SHIPS.replace(
                r#"glyph = "e""#,
                r#"glyph = "e"
                visible_stacks = [{ item = "item_spices", quantity = 4294967292 }]
                hidden_stacks = [{ item = "item_spices", quantity = 1 }]
                cargo_rolls = [{ item = "item_spices", chance = 0.4, min_quantity = 1, max_quantity = 3 }]"#,
            ),
            "combined cargo quantity for \"item_spices\" exceeds",
        ),
        (
            SHIPS.replace(
                r#"glyph = "e""#,
                r#"glyph = "e"
                cargo_rolls = [{ item = "item_scrap", chance = 1.1, min_quantity = 1, max_quantity = 2 }]"#,
            ),
            "cargo_rolls entry 1 chance must be between 0 and 1",
        ),
        (
            SHIPS.replace(
                r#"glyph = "e""#,
                r#"glyph = "e"
                cargo_rolls = [{ item = "item_scrap", chance = 0.5, min_quantity = 3, max_quantity = 2 }]"#,
            ),
            "cargo_rolls entry 1 min_quantity exceeds max_quantity",
        ),
        (format!("{SHIPS}\n{SHIPS}"), "duplicate spawn ship ID \"escort\""),
    ] {
        let error = SpawnCatalog::parse(&contents, TABLES, &chassis, &items, &factions)
            .unwrap_err();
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
            TABLES.replace(
                r#"kind = "ship", id = "escort""#,
                r#"kind = "ship", id = "missing""#,
            ),
            "unknown spawn ship \"missing\"",
        ),
        (
            TABLES.replace(r#"kind = "ship", id = "escort""#, r#"kind = "ship""#),
            "missing field `id`",
        ),
        (
            TABLES.replace(
                r#"kind = "debris""#,
                r#"kind = "debris", ship_id = "escort""#,
            ),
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
            TABLES
                .replace("weight = 1", "weight = 0")
                .replace("weight = 2", "weight = 0"),
            "no positive entry weights",
        ),
        (
            format!("{TABLES}\n{TABLES}"),
            "duplicate spawn table ID \"empty_space\"",
        ),
        (TABLES.replace("offset = -2", "offsat = -2"), "offsat"),
    ] {
        let error = SpawnCatalog::parse(SHIPS, &contents, &chassis, &items, &factions).unwrap_err();
        assert!(error.contains(expected), "expected {expected:?} in {error}");
    }
}

#[test]
fn spawn_catalog_load_errors_identify_the_failing_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let ships = root.join(SPAWN_SHIPS_PATH);
    let tables = root.join(SPAWN_TABLES_PATH);
    let missing_ships = ships.join("missing.toml");
    let missing_tables = tables.join("missing.toml");
    let chassis = ShipChassisCatalog::load(&root.join(SHIP_CHASSIS_PATH)).unwrap();
    let items = ItemCatalog::load(&root.join(ITEMS_PATH)).unwrap();
    let factions = FactionCatalog::load(&root.join(FACTIONS_PATH)).unwrap();

    for (ships_path, tables_path, failed_path, expected) in [
        (
            &missing_ships,
            &tables,
            &missing_ships,
            "could not read file",
        ),
        (
            &ships,
            &missing_tables,
            &missing_tables,
            "could not read file",
        ),
        (&tables, &ships, &tables, "invalid TOML"),
        (&ships, &ships, &ships, "invalid TOML"),
    ] {
        let error = SpawnCatalog::load(
            ships_path,
            tables_path,
            SpawnContext {
                chassis: &chassis,
                items: &items,
                factions: &factions,
            },
        )
        .unwrap_err();
        assert!(
            error.starts_with(&format!("{}: ", failed_path.display())),
            "{error}"
        );
        assert!(error.contains(expected), "{error}");
    }
}
