//! Generates replacement maps and places the player and encounters on each new level.

use bevy::prelude::*;

// use rand::rngs::SmallRng;
// use rand::{Rng, SeedableRng};

use self::empty_space::EmptySpaceBuilder;
use crate::{
    components::{common::DeleteOnNewLevel, map::Position, ships::Player},
    resources::RunProgress,
    ship_chassis::ShipChassisCatalog,
    spawn_tables::SpawnTables,
    systems::{
        map::{Map, MapTileType},
        terminal::GameLog,
        time::GameTime,
    },
    AppState,
};

mod empty_space;

mod common;
// use common::apply_room_to_map;

/// Clears level-local entities, installs the generated map, and resumes the turn loop.
pub fn build_new_map(
    mut commands: Commands,
    state: Res<State<AppState>>,
    mut next_state: ResMut<NextState<AppState>>,
    mut player_query: Query<&mut Position, With<Player>>,
    d_query: Query<Entity, With<DeleteOnNewLevel>>, // Entities to delete
    mut progress: ResMut<RunProgress>,
    game_time: Res<GameTime>,
    mut game_log: ResMut<GameLog>,
    chassis: Res<ShipChassisCatalog>,
    spawn_tables: Res<SpawnTables>,
) {
    // First, delete all entities that do not carry over to new levels
    for entity in d_query.iter() {
        commands.entity(entity).despawn();
    }

    let new_depth = match state.get() {
        AppState::NewGame => 1,
        AppState::NextLevel => progress.depth + 1,
        _ => unreachable!("map generation requires NewGame or NextLevel"),
    };

    info!("----- Building new map level at depth {} -----", new_depth);

    // If 0 included, empty room can spawn
    // let rng = rng_gen.gen_range(0..=1);
    let rng = 0;
    let mut result: Box<dyn MapBuilder>;

    match rng {
        // 0 so rng will never select this builder
        0 => {
            result = Box::new(EmptySpaceBuilder::new(new_depth));
            result.build_map();
        }

        _ => {
            panic!("Undefined map builder selected: {}", rng);
        }
    }

    // This will rewrite the previous map resource
    let mut new_map = result.get_map();

    // Special log entry for easter egg
    let star_count = new_map
        .tiles
        .iter()
        .filter(|tile| matches!(tile, MapTileType::Star(_)))
        .count();
    if star_count == 3 {
        game_log.new_log(
            "Sensors detect a rare triple-star system!".to_string(),
            game_time.tick,
        );
    }
    new_map.populate_blocked();
    new_map.bake_starlight();
    commands.insert_resource(new_map);

    // Move the player to starting position
    let player_pos = result.get_starting_position();
    player_query.single_mut().unwrap().x = player_pos.x;
    player_query.single_mut().unwrap().y = player_pos.y;

    // Spawn entities on the map
    result.spawn_entities(&mut commands, &chassis, &spawn_tables);

    // depth is incremented when the map has finished building
    progress.depth += 1;

    // Change Game State to IncrementTime. Should be last thing to occur in system
    next_state.set(AppState::IncrementTime);
}

/// Generates terrain, provides a player start, and spawns encounters for a level.
pub trait MapBuilder {
    fn build_map(&mut self);
    fn spawn_entities(
        &mut self,
        commands: &mut Commands,
        chassis: &ShipChassisCatalog,
        spawn_tables: &SpawnTables,
    );
    fn get_map(&self) -> Map;
    fn get_starting_position(&self) -> Position;
    // fn get_snapshot_history(&self) -> Vec<Map>;
    // fn take_snapshot(&mut self);
}
