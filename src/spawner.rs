//! Places encounters from spawn tables and creates or merges debris piles.

use bevy::{color::palettes::css, prelude::*};
use rand::{distr::Distribution, rngs::StdRng, RngExt, SeedableRng};

use crate::{
    catalog::{
        ship_chassis::ShipChassisCatalog,
        spawn::{SpawnCatalog, SpawnShip, SpawnTable, SpawnTarget},
    },
    components::{
        common::{DeleteOnNewLevel, GameName},
        inventory::{Debris, Inventory, WreckSearchState},
        map::{BlockTile, Position},
        rendering::Renderable,
        ships::Ship,
        timers::{HealthTimer, ShieldTimer, WaitTimer},
    },
    geometry::Rect,
    systems::map::{Map, MapTileType},
};

/// Finds open tiles inside a room and applies the selected encounter table.
pub fn spawn_room(
    commands: &mut Commands,
    room: &Rect,
    map: &Map,
    map_depth: i32,
    table_id: &str,
    spawn_tables: &SpawnCatalog,
    chassis: &ShipChassisCatalog,
) {
    let mut possible_targets: Vec<usize> = Vec::new();

    for y in room.y1 + 1..room.y2 {
        for x in room.x1 + 1..room.x2 {
            let idx = map.xy_idx(x, y);
            if map.tiles[idx] == MapTileType::Space {
                possible_targets.push(idx);
            }
        }
    }

    // Each room spawns its own entities
    spawn_region(
        commands,
        possible_targets,
        map,
        map_depth,
        spawn_tables.table(table_id),
        spawn_tables,
        chassis,
    );
}

/// Rolls encounter outcomes at distinct candidate tiles, up to the number available.
pub(crate) fn spawn_region(
    commands: &mut Commands,
    mut areas: Vec<usize>,
    map: &Map,
    map_depth: i32,
    table: &SpawnTable,
    spawn_tables: &SpawnCatalog,
    chassis: &ShipChassisCatalog,
) {
    info!(map_depth, table = %table.id, "Spawning region");

    let mut rng = StdRng::from_rng(&mut rand::rng());
    let num_spawns = table
        .attempt_count(map_depth, &mut rng)
        .min(areas.len() as u64) as usize;

    if num_spawns == 0 {
        return;
    }

    let distribution = table.distribution(map_depth);
    for _ in 0..num_spawns {
        let map_idx = areas.swap_remove(rng.random_range(0..areas.len()));
        let entry = &table.entries[distribution.sample(&mut rng)];
        spawn_encounter(commands, map_idx, &entry.target, map, spawn_tables, chassis);
    }
}

fn spawn_encounter(
    commands: &mut Commands,
    map_idx: usize,
    target: &SpawnTarget,
    map: &Map,
    spawn_tables: &SpawnCatalog,
    chassis: &ShipChassisCatalog,
) {
    let (x, y) = map.idx_xy(map_idx);
    let (x, y) = (x as i32, y as i32);

    match target {
        SpawnTarget::Ship(id) => {
            spawn_ship(commands, x, y, spawn_tables.ship(id), chassis);
        }
        SpawnTarget::Debris => spawn_debris(commands, x, y, Inventory::default()),
        SpawnTarget::Nothing => {}
    }
}

/// Spawns a ship with the template's faction, behavior, and fixed and rolled cargo.
fn spawn_ship(
    commands: &mut Commands,
    x: i32,
    y: i32,
    ship: &SpawnShip,
    chassis: &ShipChassisCatalog,
) {
    let mut rng = StdRng::from_rng(&mut rand::rng());

    let (chassis, stats, mut cargo, vision_range) = chassis
        .get(&ship.chassis)
        .unwrap_or_else(|| panic!("missing validated ship chassis {:?}", ship.chassis))
        .spawn_components();
    for roll in &ship.cargo_rolls {
        if rng.random_bool(roll.chance) {
            let quantity = rng.random_range(roll.min_quantity..=roll.max_quantity);
            cargo.add(roll.item.as_str(), quantity);
        }
    }

    for stack in &ship.visible_stacks {
        cargo.add(stack.item.as_str(), stack.quantity);
    }
    for stack in &ship.hidden_stacks {
        cargo.add_hidden(stack.item.as_str(), stack.quantity);
    }

    commands
        .spawn_empty()
        .insert(DeleteOnNewLevel)
        .insert(Position { x, y })
        .insert(Renderable {
            glyph: ship.glyph,
            fg: ship.fg,
            bg: None,
            render_order: 2,
        })
        .insert((Ship, ship.faction.clone(), ship.ai))
        .insert(GameName {
            name: ship.name.clone(),
            l_name: None,
        })
        .insert(BlockTile {})
        .insert(WaitTimer { turns: 0 })
        .insert((HealthTimer::default(), ShieldTimer::default()))
        .insert(Name::new(ship.name.clone()))
        .insert((chassis, stats, cargo, vision_range));
}

/// Returns the glyph, color, and names for ordinary or looted debris.
pub fn debris_appearance(looted: bool) -> (Renderable, GameName, Name) {
    let (name, long_name, color) = if looted {
        ("Looted Debris", "Looted Space Debris", css::GRAY)
    } else {
        ("Debris", "Space Debris", css::GOLD)
    };
    (
        Renderable {
            glyph: 'º',
            fg: color.into(),
            bg: None,
            render_order: 4, // Draw wrecks above debris on shared tiles.
        },
        GameName {
            name: name.to_owned(),
            l_name: Some(long_name.to_owned()),
        },
        Name::new(name),
    )
}

/// Wrecks have the same appearance until they are searched and found empty or emptied.
pub(crate) fn wreck_appearance(empty: bool) -> (Renderable, GameName, Name) {
    let (glyph, name, color) = if empty {
        ('╫', "Empty Wreck", css::DIM_GRAY)
        // ('╫', "Empty Wreck", Srgba::hex("#9C725B").unwrap())
    } else {
        // ('╬', "Ship Wreck", css::LIGHT_SLATE_GREY)
        ('╬', "Ship Wreck", css::LIGHT_STEEL_BLUE)
        // ('╬', "Ship Wreck", Srgba::hex("#372B52").unwrap())
    };
    (
        Renderable {
            glyph,
            fg: color.into(),
            bg: None,
            render_order: 3,
        },
        GameName {
            name: name.to_owned(),
            l_name: None,
        },
        Name::new(name),
    )
}

/// Spawns a distinct wreck with undiscovered cargo, even if a debris pile shares its tile.
pub(crate) fn spawn_wreck(commands: &mut Commands, x: i32, y: i32, inventory: Inventory) -> Entity {
    commands
        .spawn((
            Debris,
            WreckSearchState::Unsearched,
            DeleteOnNewLevel,
            Position { x, y },
            wreck_appearance(false),
            inventory,
        ))
        .id()
}

/// Spawn debris pile at given tile, merging the cargo if a pile is already there.
pub fn spawn_debris(commands: &mut Commands, x: i32, y: i32, inventory: Inventory) {
    commands.queue(move |world: &mut World| {
        let mut piles = world.query_filtered::<
            (Entity, &Position, &mut Inventory),
            (With<Debris>, Without<WreckSearchState>),
        >();

        for (entity, pos, mut existing_inventory) in piles.iter_mut(world) {
            if pos.x == x && pos.y == y {
                existing_inventory.merge(inventory);

                debug!(x, y, merged_inventory = ?*existing_inventory, "Merged debris");
                if !existing_inventory.stacks().is_empty() {
                    world.entity_mut(entity).insert(debris_appearance(false));
                }
                return;
            }
        }

        debug!(x, y, ?inventory, "Spawned new debris at");

        world.spawn((
            Debris,
            DeleteOnNewLevel,
            Position { x, y },
            debris_appearance(false),
            inventory,
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::{
            faction_catalog::test_faction_catalog,
            item_catalog::{test_item_catalog, REPAIR_KIT_ID},
            ship_chassis::test_catalog,
        },
        components::{
            map::VisionRange,
            ships::{Faction, ShipAi, ShipChassis, ShipStats},
        },
    };

    #[test]
    fn rooms_spawn_their_configured_ships_with_distinct_chassis() {
        let mut app = App::new();
        let chassis = test_catalog(1000);

        let tables = SpawnCatalog::parse(
            r##"
                [[ships]]
                id = "escort"
                name = "Test Escort"
                glyph = "e"
                chassis = "chassis_pirate_small"
                faction = "traders"

                [[ships]]
                id = "raider"
                name = "Test Raider"
                glyph = "r"
                chassis = "chassis_pirate_big"
                faction = "pirates"
                ai = "PursueHostiles"
                fg = "#00FF00"
                visible_stacks = [{ item = "item_scrap", quantity = 2 }]
                hidden_stacks = [{ item = "item_repair_kit", quantity = 3 }]
                cargo_rolls = [
                    { item = "item_coil", chance = 1.0, min_quantity = 4, max_quantity = 4 },
                    { item = "item_plastics", chance = 0.0, min_quantity = 5, max_quantity = 5 },
                ]
            "##,
            r#"
                [[tables]]
                id = "empty_space"
                attempts = { min = 1, max = 1, offset = 0, per_depth = 0 }
                entries = [{ target = { kind = "ship", id = "escort" }, weight = 1 }]

                [[tables]]
                id = "second_room"
                attempts = { min = 1, max = 1, offset = 0, per_depth = 0 }
                entries = [{ target = { kind = "ship", id = "raider" }, weight = 1 }]

                [[tables]]
                id = "graveyard_ambush"
                attempts = { min = 2, max = 3, offset = 0, per_depth = 0 }
                entries = [{ target = { kind = "ship", id = "escort" }, weight = 1 }]

                [[tables]]
                id = "graveyard"
                attempts = { min = 0, max = 0, offset = 0, per_depth = 0 }
                entries = [{ target = { kind = "nothing" }, weight = 1 }]
            "#,
            &chassis,
            &test_item_catalog(),
            &test_faction_catalog(),
        )
        .unwrap();
        app.insert_resource(chassis)
            .insert_resource(tables)
            .add_systems(
                Startup,
                |mut commands: Commands,
                 chassis: Res<ShipChassisCatalog>,
                 tables: Res<SpawnCatalog>| {
                    let mut map = Map::new(6, 3);
                    map.tiles.fill(MapTileType::Space);
                    for (left, table) in [(0, "empty_space"), (3, "second_room")] {
                        let room = Rect::new(left, 0, 2, 2);
                        spawn_room(&mut commands, &room, &map, 1, table, &tables, &chassis);
                    }
                },
            );
        app.update();

        let world = app.world_mut();
        let mut spawned = world.query_filtered::<(
            &Position,
            &GameName,
            &Renderable,
            &ShipChassis,
            &ShipStats,
            &Inventory,
            &Faction,
            &ShipAi,
            &VisionRange,
        ), (With<Ship>, With<HealthTimer>, With<ShieldTimer>)>();
        let mut ships: Vec<_> = spawned.iter(world).collect();
        ships.sort_by_key(|(position, ..)| position.x);
        assert_eq!(ships.len(), 2);
        let (_, _, escort_renderable, _, _, escort_cargo, escort_faction, escort_ai, escort_vision) =
            ships[0];
        let (_, _, raider_renderable, _, _, raider_cargo, raider_faction, raider_ai, raider_vision) =
            ships[1];
        assert_eq!(escort_vision.radius, 8);
        assert_eq!(raider_vision.radius, 7);
        assert_eq!(
            (escort_faction.0.as_str(), *escort_ai),
            ("traders", ShipAi::Passive)
        );
        assert_eq!(
            (raider_faction.0.as_str(), *raider_ai),
            ("pirates", ShipAi::PursueHostiles)
        );
        assert_eq!(escort_renderable.fg, Color::srgb(1.0, 0.0, 0.0));
        assert_eq!(raider_renderable.fg, Color::srgb(0.0, 1.0, 0.0));
        assert!(escort_cargo.stacks().is_empty());
        assert_eq!(raider_cargo.quantity("item_scrap"), 2);
        assert_eq!(raider_cargo.quantity(REPAIR_KIT_ID), 0);
        assert_eq!(raider_cargo.quantity("item_coil"), 4);
        assert_eq!(raider_cargo.quantity("item_plastics"), 0);
        let surviving = raider_cargo
            .surviving_cargo(&mut StdRng::seed_from_u64(42))
            .expect("hidden cargo is guaranteed to survive");
        assert_eq!(surviving.quantity(REPAIR_KIT_ID), 3);

        for (
            (position, name, renderable, chassis, stats, cargo, ..),
            (x, expected_name, glyph, id, health, capacity),
        ) in ships.into_iter().zip([
            (1, "Test Escort", 'e', "chassis_pirate_small", 3, 75),
            (4, "Test Raider", 'r', "chassis_pirate_big", 8, 120),
        ]) {
            assert_eq!((position.x, position.y), (x, 1));
            assert_eq!(name.name, expected_name);
            assert_eq!(renderable.glyph, glyph);
            assert_eq!(renderable.bg, None);
            assert_eq!(renderable.render_order, 2);
            assert_eq!(chassis.0, id);
            assert_eq!((stats.curr_health, stats.max_health), (health, health));
            assert_eq!(cargo.capacity, capacity);
        }
    }
}

// fn health_potion(commands: &mut Commands, x: i32, y: i32) {
//     // ecs.create_entity()
//     //     .with(Position { x, y })
//     //     .with(Renderable {
//     //         glyph: rltk::to_cp437('¡'),
//     //         fg: RGB::named(rltk::MAGENTA),
//     //         bg: RGB::named(rltk::BLACK),
//     //         render_order: 2,
//     //     })
//     //     .with(Name {
//     //         name: "Health Potion".to_string(),
//     //     })
//     //     .with(Item {})
//     //     .with(Consumable {})
//     //     .with(ProvidesHealing { heal_amount: 8 })
//     //     .marked::<SimpleMarker<SerializeMe>>()
//     //     .build();

//     commands
//         .spawn()
//         .insert(Position { x, y })
//         .insert(Renderable {
//             glyph: '¡',
//             fg: Color::YELLOW,
//             bg: Color::BLACK,
//             render_order: 1,
//         })
//         .insert(Name {
//             name: "Health Potion".to_string(),
//             l_name: Some("Rejuvenating Potion of Good Health".to_string()),
//         });
// }
