use std::collections::HashMap;

use bevy::prelude::*;

use bevy::color::palettes::basic;
use bevy::color::palettes::css;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

use crate::components::common::DeleteOnNewLevel;
use crate::components::ships::ShipStats;
use crate::components::timers::WaitTimer;
use crate::components::{
    common::GameName,
    inventory::{Debris, Inventory, ItemKind},
    map::{BlockTile, Position},
    rendering::Renderable,
    ships::{Pirate, Ship},
};
use crate::geometry::Rect;
use crate::systems::map::{Map, MapTileType};

// Max number of spawns before modification, should eventually be broken down
// into items and ships and  clearly map to map depth
// const MAX_SPAWNS: i32 = 7;
const MAX_SPAWN: i32 = 10;

pub struct RandomEntry {
    name: String,
    weight: i32,
}

impl RandomEntry {
    pub fn new<S: ToString>(name: S, weight: i32) -> RandomEntry {
        RandomEntry {
            name: name.to_string(),
            weight,
        }
    }
}

pub struct RandomTable {
    entries: Vec<RandomEntry>,
    total_weight: i32,
}

impl RandomTable {
    pub fn new() -> RandomTable {
        RandomTable {
            entries: Vec::new(),
            total_weight: 0,
        }
    }

    pub fn add<S: ToString>(mut self, name: S, weight: i32) -> RandomTable {
        if weight > 0 {
            self.total_weight += weight;
            self.entries
                .push(RandomEntry::new(name.to_string(), weight));
        }
        self
    }

    pub fn roll(&self, rng: &mut StdRng) -> String {
        if self.total_weight == 0 {
            return "None".to_string();
        }
        let mut roll = rng.random_range(1..self.total_weight);
        let mut index: usize = 0;

        while roll > 0 {
            if roll < self.entries[index].weight {
                return self.entries[index].name.clone();
            }

            roll -= self.entries[index].weight;
            index += 1;
        }

        "None".to_string()
    }
}

fn room_table(map_depth: i32) -> RandomTable {
    RandomTable::new()
        .add("Small Pirate", 10)
        .add("Big Pirate", 2 + map_depth)
        .add("Debris", 1)
}

/// Spawn a room, including attached entities
pub fn spawn_room(commands: &mut Commands, room: &Rect, map: &Map, map_depth: i32) {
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
    spawn_region(commands, &possible_targets, &map, map_depth);
}

/// Spawn entities inside a region
pub fn spawn_region(commands: &mut Commands, area: &[usize], map: &Map, map_depth: i32) {
    let spawn_table = room_table(map_depth);
    let mut spawn_points: HashMap<usize, String> = HashMap::new();
    let mut areas: Vec<usize> = Vec::from(area);

    let mut rng = StdRng::from_rng(&mut rand::rng());
    let num_spawns = i32::min(
        areas.len() as i32,
        rng.random_range(1..MAX_SPAWN) + (map_depth - 1) - 3,
    );
    if num_spawns == 0 {
        return;
    }

    // Spawn entities listed in spawn_table (currently only really pirates and debris)
    for _ in 0..num_spawns {
        let array_index = if areas.len() == 1 {
            0usize
        } else {
            (rng.random_range(1..areas.len()) - 1) as usize
        };

        let map_idx = areas[array_index];
        spawn_points.insert(map_idx, spawn_table.roll(&mut rng));
        areas.remove(array_index);
    }

    for spawn in spawn_points.iter() {
        spawn_random_entity(commands, &spawn, &map);
    }
}

fn spawn_random_entity(commands: &mut Commands, spawn: &(&usize, &String), map: &Map) {
    let x = (*spawn.0 as u32 % map.width) as i32;
    let y = (*spawn.0 as u32 / map.width) as i32;

    match spawn.1.as_ref() {
        "Small Pirate" => spawn_small_pirate(commands, x, y),
        "Big Pirate" => spawn_big_pirate(commands, x, y),
        "Debris" => spawn_debris(commands, x, y, Inventory::default()), // Spawned debris is empty, in future spawn rare items
        "None" => {}
        _ => {
            panic!("Attempting to spawn unknown entity: {}", spawn.1);
        }
    }

    // println!("Spawned a {}", spawn.1);
}

fn pirate(commands: &mut Commands, x: i32, y: i32, variant: Pirate) {
    let mut rng = StdRng::from_rng(&mut rand::rng());

    let (glyph, name) = match variant {
        Pirate::Small => ('p', "Small Pirate"),
        Pirate::Big => ('P', "Big Pirate"),
    };

    // Randomly roll inventory
    let mut cargo = roll_pirate_cargo(&mut rng);

    // Populate hidden inventory
    match variant {
        Pirate::Small => {}
        Pirate::Big => {
            cargo.add_hidden(ItemKind::RepairKit, 1);
        }
    }

    commands
        .spawn_empty()
        .insert(DeleteOnNewLevel)
        .insert(Position { x, y })
        .insert(Renderable {
            glyph,
            fg: basic::RED.into(),
            bg: None,
            render_order: 2,
        })
        .insert(variant)
        .insert(Ship)
        .insert(GameName {
            name: name.to_string(),
            l_name: None,
        })
        .insert(BlockTile {})
        .insert(WaitTimer { turns: 0 })
        .insert(Name::new(name.to_string()))
        .insert(ShipStats {
            fuel: 100,
            speed: 2,
            max_health: 3,
            curr_health: 3,
            health_regen: 0,
            armor: 2,
            max_shields: 4,
            curr_shields: 4,
            shield_regen: 0,
            melee_speed: 4,
            melee_dmg: 1,
            ranged_speed: 20,
            ranged_dmg: 1,
        })
        .insert(cargo); // Inventory
}

fn spawn_small_pirate(commands: &mut Commands, x: i32, y: i32) {
    // TODO: Give pirates small random values to their stats, i.e. change function arguments of pirate
    // to accept range of values
    pirate(commands, x, y, Pirate::Small);
}

fn spawn_big_pirate(commands: &mut Commands, x: i32, y: i32) {
    pirate(commands, x, y, Pirate::Big);
}

fn roll_pirate_cargo(rng: &mut StdRng) -> Inventory {
    let mut cargo = Inventory::with_capacity(50);

    if rng.random_bool(0.40) {
        cargo.add(ItemKind::Spices, rng.random_range(1..=3));
    }
    if rng.random_bool(0.25) {
        cargo.add(ItemKind::Plastics, rng.random_range(1..=2));
    }

    cargo
}

// Debris that has been searched and is empty is marked as such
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
            render_order: 3,
        },
        GameName {
            name: name.to_owned(),
            l_name: Some(long_name.to_owned()),
        },
        Name::new(name),
    )
}

// Spawn debris at given location. Public since other systems can spawn debris
pub fn spawn_debris(commands: &mut Commands, x: i32, y: i32, inventory: Inventory) {
    commands.queue(move |world: &mut World| {
        let mut piles = world.query_filtered::<(Entity, &Position, &mut Inventory), With<Debris>>();

        for (entity, pos, mut existing_inventory) in piles.iter_mut(world) {
            if pos.x == x && pos.y == y {
                existing_inventory.merge(inventory);

                println!(
                    "Merged debris together instead of new debris at {}, {}",
                    x, y
                );
                println!("{:#?}", existing_inventory);
                if !existing_inventory.stacks().is_empty() {
                    world.entity_mut(entity).insert(debris_appearance(false));
                }
                return;
            }
        }

        println!("Spawned new debris at {}, {}", x, y);
        println!("{:#?}", inventory);

        world.spawn((
            Debris,
            DeleteOnNewLevel,
            Position { x, y },
            debris_appearance(false),
            inventory,
        ));
    });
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
