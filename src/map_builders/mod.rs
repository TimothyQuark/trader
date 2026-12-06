//! Generates replacement maps and places the player and encounters on each new level.

use std::env;

use bevy::prelude::*;
use rand::RngExt;

// use rand::rngs::SmallRng;
// use rand::{Rng, SeedableRng};

use self::{empty_space::EmptySpaceBuilder, graveyard::GraveyardBuilder};
use crate::{
    components::{common::DeleteOnNewLevel, map::Position, ships::Player},
    item_catalog::ItemCatalog,
    resources::RunProgress,
    ship_chassis::ShipChassisCatalog,
    spawn_tables::SpawnTables,
    systems::{
        ambush::schedule_graveyard_ambush,
        map::{Map, MapTileType},
        terminal::GameLog,
        time::GameTime,
    },
    AppState,
};

mod empty_space;
mod graveyard;

mod common;
// use common::apply_room_to_map;

#[derive(Clone, Copy)]
enum MapKind {
    EmptySpace,
    Graveyard,
}

/// Map choice for development, applied to every level after the opening level.
#[derive(Resource)]
pub(crate) struct MapOverride(MapKind);

/// Reads the optional map override once at startup.
pub(crate) fn configure_map_override(app: &mut App) {
    const KEY: &str = "TRADER_NEXT_MAP";
    let kind = match env::var(KEY) {
        Ok(value) => match value.as_str() {
            "empty_space" => MapKind::EmptySpace,
            "graveyard" => MapKind::Graveyard,
            _ => {
                warn!("{KEY} must be empty_space or graveyard; ignoring {value:?}");
                return;
            }
        },
        Err(env::VarError::NotPresent) => return,
        Err(error) => {
            warn!("Could not read {KEY}: {error}");
            return;
        }
    };
    app.insert_resource(MapOverride(kind));
}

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
    items: Res<ItemCatalog>,
    chassis: Res<ShipChassisCatalog>,
    spawn_tables: Res<SpawnTables>,
    map_override: Option<Res<MapOverride>>,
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

    info!(
        "---------- Building new map level at depth {} ----------",
        new_depth
    );

    let kind = if new_depth == 1 {
        MapKind::EmptySpace
    } else if let Some(map_override) = map_override {
        map_override.0
    } else if rand::rng().random_bool(0.25) {
        MapKind::Graveyard
    } else {
        MapKind::EmptySpace
    };
    let mut result: Box<dyn MapBuilder> = match kind {
        MapKind::EmptySpace => Box::new(EmptySpaceBuilder::new(new_depth)),
        MapKind::Graveyard => Box::new(GraveyardBuilder::new()),
    };
    result.build_map();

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
    result.spawn_entities(&mut commands, &items, &chassis, &spawn_tables);
    if matches!(kind, MapKind::Graveyard) {
        schedule_graveyard_ambush(&mut commands, &mut game_log, game_time.tick);
    }

    progress.depth = new_depth;

    // Change Game State to IncrementTime. Should be last thing to occur in system
    next_state.set(AppState::IncrementTime);
}

/// Generates terrain, provides a player start, and spawns encounters for a level.
pub trait MapBuilder {
    fn build_map(&mut self);
    fn spawn_entities(
        &mut self,
        commands: &mut Commands,
        items: &ItemCatalog,
        chassis: &ShipChassisCatalog,
        spawn_tables: &SpawnTables,
    );
    fn get_map(&self) -> Map;
    fn get_starting_position(&self) -> Position;
    // fn get_snapshot_history(&self) -> Vec<Map>;
    // fn take_snapshot(&mut self);
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::{
        components::{
            inventory::{Debris, WreckSearchState},
            ships::Pirate,
            timers::WaitTimer,
        },
        item_catalog::test_item_catalog,
        ship_chassis,
        systems::{
            ambush::{spawn_due_ambush, PendingAmbush},
            time::increment_time,
        },
    };

    fn map_test_app() -> (App, Entity) {
        let mut app = App::new();
        let chassis = ship_chassis::test_catalog(100);
        let items = test_item_catalog();
        let tables = SpawnTables::parse(
            r#"(
                ships: [(id: "escort", name: "Escort", glyph: 'e', chassis: "chassis_pirate_small")],
                tables: [
                    (id: "empty_space", attempts: (min: 0, max: 0, offset: 0, per_depth: 0),
                     entries: [(target: Nothing, weight: 1)]),
                    (id: "graveyard_ambush", attempts: (min: 2, max: 2, offset: 0, per_depth: 0),
                     entries: [(target: Ship("escort"), weight: 1)]),
                ],
            )"#,
            &chassis,
            &items,
        )
        .unwrap();
        app.add_plugins(StatesPlugin)
            .insert_resource(items)
            .insert_resource(chassis)
            .insert_resource(tables)
            .init_resource::<RunProgress>()
            .init_resource::<GameLog>()
            .insert_resource(GameTime { tick: 0 })
            .insert_resource(MapOverride(MapKind::Graveyard))
            .insert_state(AppState::NewGame)
            .add_systems(OnEnter(AppState::NewGame), build_new_map)
            .add_systems(OnEnter(AppState::NextLevel), build_new_map)
            .add_systems(
                Update,
                (increment_time, spawn_due_ambush)
                    .chain()
                    .run_if(in_state(AppState::IncrementTime)),
            );
        let player = app
            .world_mut()
            .spawn((Player, Position { x: 0, y: 0 }, WaitTimer { turns: 0 }))
            .id();
        app.update();
        (app, player)
    }

    fn enter_next_level(app: &mut App) {
        app.update(); // Apply the previous level's transition to IncrementTime.
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::NextLevel);
        app.update();
    }

    #[test]
    fn map_override_applies_to_every_level_after_depth_one() {
        let (mut app, player) = map_test_app();

        assert_eq!(app.world().resource::<RunProgress>().depth, 1);
        assert!(app.world().contains_resource::<MapOverride>());
        let first_map = app.world().resource::<Map>();
        assert!(first_map
            .tiles
            .iter()
            .any(|tile| matches!(tile, MapTileType::Star(_))));

        let mut previous_ambush = None;
        for depth in 2..=4 {
            enter_next_level(&mut app);

            let world = app.world_mut();
            assert_eq!(world.resource::<RunProgress>().depth, depth);
            assert!(world.contains_resource::<MapOverride>());
            let ambush = world
                .query_filtered::<Entity, With<PendingAmbush>>()
                .single(world)
                .unwrap();
            if let Some(old) = previous_ambush.replace(ambush) {
                assert!(world.get_entity(old).is_err());
            }
            assert_eq!(
                world.get::<Position>(player),
                Some(&Position { x: 1, y: 12 })
            );
            assert!(!world
                .resource::<Map>()
                .tiles
                .iter()
                .any(|tile| matches!(tile, MapTileType::Star(_))));
            assert!(world
                .query_filtered::<Entity, (With<Debris>, With<WreckSearchState>)>()
                .iter(world)
                .next()
                .is_some());
        }
    }

    #[test]
    fn leaving_a_graveyard_cancels_the_pending_ambush() {
        let (mut app, _) = map_test_app();
        enter_next_level(&mut app);
        let world = app.world_mut();
        let (ambush, timer) = world
            .query::<(Entity, &PendingAmbush)>()
            .single(world)
            .unwrap();
        let old_deadline = timer.deadline;

        world.insert_resource(MapOverride(MapKind::EmptySpace));
        enter_next_level(&mut app);
        let world = app.world_mut();
        assert_eq!(world.resource::<RunProgress>().depth, 3);
        assert!(world.get_entity(ambush).is_err());
        assert!(world.query::<&PendingAmbush>().iter(world).next().is_none());

        world.resource_mut::<GameTime>().tick = old_deadline - 1;
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<GameTime>().tick, old_deadline);
        assert!(world.query::<&Pirate>().iter(world).next().is_none());
    }

    #[test]
    fn ambush_waits_for_its_tick_and_spawns_only_once() {
        let (mut app, player) = map_test_app();
        enter_next_level(&mut app);
        let world = app.world_mut();
        let (ambush, timer) = world
            .query::<(Entity, &PendingAmbush)>()
            .single(world)
            .unwrap();
        let deadline = timer.deadline;
        let arrival_tick = world.resource::<GameTime>().tick;
        assert!((24..=40).contains(&(deadline - arrival_tick)));
        let arrival_log = world.resource::<GameLog>().entries().to_vec();
        assert!(arrival_log
            .last()
            .unwrap()
            .ends_with("This graveyard isn't safe."));

        world.resource_mut::<GameTime>().tick = deadline - 2;
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<GameTime>().tick, deadline - 1);
        assert!(world.query::<&Pirate>().iter(world).next().is_none());

        world
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InventoryMenu);
        for _ in 0..3 {
            app.update();
        }
        let world = app.world_mut();
        assert_eq!(world.resource::<GameTime>().tick, deadline - 1);
        assert!(world.get_entity(ambush).is_ok());

        world
            .resource_mut::<NextState<AppState>>()
            .set(AppState::IncrementTime);
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<GameTime>().tick, deadline);
        assert!(world.get_entity(ambush).is_err());
        let pirates = world
            .query_filtered::<(&Position, &DeleteOnNewLevel), With<Pirate>>()
            .iter(world)
            .map(|(position, _)| position.clone())
            .collect::<Vec<_>>();
        assert_eq!(pirates.len(), 2);
        assert_ne!(pirates[0], pirates[1]);
        let map = world.resource::<Map>();
        let player_position = world.get::<Position>(player).unwrap();
        for pirate in pirates {
            assert_ne!(&pirate, player_position);
            assert_eq!(
                map.tiles[map.xy_idx(pirate.x, pirate.y)],
                MapTileType::Space
            );
        }
        assert_eq!(world.resource::<GameLog>().entries(), arrival_log);

        app.update();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::IncrementTime);
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<GameTime>().tick, deadline + 1);
        assert_eq!(world.query::<&Pirate>().iter(world).count(), 2);

        world.insert_resource(MapOverride(MapKind::EmptySpace));
        enter_next_level(&mut app);
        let world = app.world_mut();
        assert!(world.query::<&Pirate>().iter(world).next().is_none());
        assert!(world.query::<&PendingAmbush>().iter(world).next().is_none());
    }
}
