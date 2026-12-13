//! Generates replacement maps and places the player and encounters on each new level.

use std::env;

use bevy::prelude::*;
use rand::RngExt;

// use rand::rngs::SmallRng;
// use rand::{Rng, SeedableRng};

use self::{empty_space::EmptySpaceBuilder, graveyard::GraveyardBuilder};
use crate::{
    catalog::{item_catalog::ItemCatalog, ship_chassis::ShipChassisCatalog, spawn::SpawnCatalog},
    components::{
        combat::{PlayerAutofire, RangedCharge},
        common::DeleteOnNewLevel,
        map::Position,
        rendering::TargetHighlight,
        ships::Player,
    },
    resources::RunProgress,
    systems::{
        ambush::schedule_graveyard_ambush,
        map::{Map, MapTileType},
        terminal::{GameLog, Terminal},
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
    mut player_query: Query<(Entity, &mut Position, Option<&mut PlayerAutofire>), With<Player>>,
    d_query: Query<Entity, With<DeleteOnNewLevel>>, // Entities to delete
    mut progress: ResMut<RunProgress>,
    game_time: Res<GameTime>,
    mut game_log: ResMut<GameLog>,
    items: Res<ItemCatalog>,
    chassis: Res<ShipChassisCatalog>,
    spawn_tables: Res<SpawnCatalog>,
    map_override: Option<Res<MapOverride>>,
    terminal: Res<Terminal>,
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
    let (width, height) = terminal.map_view_size();
    let mut result: Box<dyn MapBuilder> = match kind {
        MapKind::EmptySpace => Box::new(EmptySpaceBuilder::new(new_depth, width, height)),
        MapKind::Graveyard => Box::new(GraveyardBuilder::new(new_depth, width, height)),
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

    // Move the player to starting XY position
    let (player, mut player_position, autofire) = player_query.single_mut().unwrap();
    *player_position = result.get_starting_position();
    commands
        .entity(player)
        .remove::<(RangedCharge, TargetHighlight)>();
    if let Some(mut autofire) = autofire {
        autofire.priority = None;
        autofire.last_target = None;
    }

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
        spawn_tables: &SpawnCatalog,
    );
    fn get_map(&self) -> Map;
    fn get_starting_position(&self) -> Position;
    // fn get_snapshot_history(&self) -> Vec<Map>;
    // fn take_snapshot(&mut self);
}

#[cfg(test)]
mod tests {
    use std::{path::Path, time::Duration};

    use bevy::{state::app::StatesPlugin, time::Real};

    use super::*;
    use crate::{
        catalog::{
            faction_catalog::test_faction_catalog, item_catalog::test_item_catalog,
            ship_chassis::SHIP_CHASSIS_PATH,
        },
        components::{
            combat::Projectile,
            inventory::{Debris, Inventory, WreckSearchState},
            map::{BlockTile, VisionRange},
            rendering::{ImpactFlash, ImpactKind},
            ships::{Faction, Ship, ShipAi, ShipStats},
            timers::WaitTimer,
        },
        geometry::GridRay,
        register_turn_systems,
        systems::ambush::PendingAmbush,
    };

    fn map_test_app() -> (App, Entity) {
        let mut app = App::new();
        let chassis_path = Path::new(env!("CARGO_MANIFEST_DIR")).join(SHIP_CHASSIS_PATH);
        let chassis = ShipChassisCatalog::load(&chassis_path).unwrap();
        let items = test_item_catalog();
        let tables = SpawnCatalog::parse(
            r#"
                [[ships]]
                id = "escort"
                name = "Escort"
                glyph = "e"
                chassis = "chassis_pirate_small"
                faction = "pirates"
                ai = "PursueHostiles"

                [[ships]]
                id = "satellite"
                name = "Satellite"
                glyph = "+"
                chassis = "chassis_satellite"
                faction = "neutral"
                hidden_stacks = [{ item = "item_scrap", quantity = 3 }]
            "#,
            r#"
                [[tables]]
                id = "empty_space"
                attempts = { min = 0, max = 0, offset = 0, per_depth = 0 }
                entries = [{ target = { kind = "nothing" }, weight = 1 }]

                [[tables]]
                id = "graveyard_ambush"
                attempts = { min = 2, max = 2, offset = 0, per_depth = 0 }
                entries = [{ target = { kind = "ship", id = "escort" }, weight = 1 }]

                [[tables]]
                id = "graveyard"
                attempts = { min = 2, max = 2, offset = 0, per_depth = 0 }
                entries = [{ target = { kind = "ship", id = "satellite" }, weight = 1 }]
            "#,
            &chassis,
            &items,
            &test_faction_catalog(),
        )
        .unwrap();
        app.add_plugins(StatesPlugin)
            .init_resource::<Time<Real>>()
            .insert_resource(items)
            .insert_resource(chassis)
            .insert_resource(tables)
            .insert_resource(test_faction_catalog())
            .init_resource::<RunProgress>()
            .init_resource::<GameLog>()
            .init_resource::<Terminal>()
            .insert_resource(GameTime { tick: 0 })
            .insert_resource(MapOverride(MapKind::Graveyard))
            .insert_state(AppState::NewGame);
        register_turn_systems(&mut app);
        let player = app
            .world_mut()
            .spawn((
                Player,
                Position { x: 0, y: 0 },
                WaitTimer { turns: 0 },
                VisionRange { radius: 2 },
            ))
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
    fn impacts_survive_automatic_ticks_and_menus_until_the_player_spends_time() {
        for action_state in [AppState::AwaitingInput, AppState::InventoryMenu] {
            let (mut app, player) = map_test_app();
            let world = app.world_mut();
            let position = world.get::<Position>(player).unwrap().clone();
            world.get_mut::<WaitTimer>(player).unwrap().turns = 2;
            let flash = world
                .spawn(ImpactFlash {
                    position,
                    started_at: Duration::ZERO,
                    impacts: vec![ImpactKind::Shield],
                })
                .id();

            app.update(); // IncrementTime
            app.update(); // RunAI while the player is still waiting
            assert!(app.world().get_entity(flash).is_ok());

            for state in [
                AppState::AwaitingInput,
                AppState::InventoryMenu,
                action_state,
            ] {
                app.world_mut()
                    .resource_mut::<NextState<AppState>>()
                    .set(state);
                app.update();
                assert!(app.world().get_entity(flash).is_ok());
            }

            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(AppState::RunAI);
            app.update();
            assert!(app.world().get_entity(flash).is_err());
        }
    }

    #[test]
    fn changing_levels_clears_projectiles_and_the_players_charge() {
        let (mut app, player) = map_test_app();
        let world = app.world_mut();
        let origin = Position { x: 1, y: 1 };
        let aim = Position { x: 2, y: 1 };
        let projectile = world
            .spawn((
                Projectile {
                    target: player,
                    shooter_name: "Test ship".to_owned(),
                    ray: GridRay::toward(&origin, &aim),
                    remaining_range: 8,
                    tiles_per_tick: 2,
                    damage: 4,
                },
                origin,
                DeleteOnNewLevel,
            ))
            .id();
        world.entity_mut(player).insert(RangedCharge {
            target: projectile,
            ready_tick: 5,
        });

        enter_next_level(&mut app);

        assert!(app.world().get_entity(projectile).is_err());
        assert!(app.world().get::<RangedCharge>(player).is_none());
    }

    #[test]
    fn turn_phases_refresh_index_and_visibility_without_work_during_idle_frames() {
        let (mut app, player) = map_test_app();
        let world = app.world();
        let position = world.get::<Position>(player).unwrap();
        let map = world.resource::<Map>();
        let start = map.xy_idx(position.x, position.y);
        assert!(map.tile_content[start].contains(&player));
        assert!(map.visible_tiles[start]);
        assert_eq!(map.revealed_tiles, map.visible_tiles);
        let initial_visibility = map.visible_tiles.clone();

        app.update(); // IncrementTime
        app.update(); // AwaitingInput
        let world = app.world();
        let tick = world.resource::<GameTime>().tick;
        let map_changed = world.get_resource_ref::<Map>().unwrap().last_changed();

        for _ in 0..3 {
            app.update();
        }

        let world = app.world();
        assert_eq!(
            *world.resource::<State<AppState>>().get(),
            AppState::AwaitingInput
        );
        assert_eq!(world.resource::<GameTime>().tick, tick);
        assert_eq!(
            world.get_resource_ref::<Map>().unwrap().last_changed(),
            map_changed
        );

        // Simulate the movement and state request made by player_input.
        let world = app.world_mut();
        let old_position = world.get::<Position>(player).unwrap().clone();
        let new_position = old_position
            .adjacent_tiles(world.resource::<Map>())
            .next()
            .unwrap();
        *world.get_mut::<Position>(player).unwrap() = new_position.clone();
        world
            .resource_mut::<NextState<AppState>>()
            .set(AppState::RunAI);
        app.update();

        let world = app.world();
        let map = world.resource::<Map>();
        assert!(!map.tile_content[map.xy_idx(old_position.x, old_position.y)].contains(&player));
        assert!(map.tile_content[map.xy_idx(new_position.x, new_position.y)].contains(&player));
        assert_ne!(map.visible_tiles, initial_visibility);
        let range = world.get::<VisionRange>(player).unwrap();
        for (idx, was_visible) in initial_visibility.into_iter().enumerate() {
            let (x, y) = map.idx_xy(idx);
            let position = Position {
                x: x as i32,
                y: y as i32,
            };
            let in_range = range.contains(&new_position, &position);
            assert_eq!(map.visible_tiles[idx], in_range);
            assert_eq!(map.revealed_tiles[idx], in_range || was_visible);
        }
    }

    #[test]
    fn map_override_applies_to_every_level_after_depth_one() {
        let (mut app, player) = map_test_app();

        assert_eq!(app.world().resource::<RunProgress>().depth, 1);
        assert!(app.world().contains_resource::<MapOverride>());
        let first_map = app.world().resource::<Map>();
        assert_eq!((first_map.width, first_map.height), (80, 40));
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
            let position = world.get::<Position>(player).unwrap();
            let map = world.resource::<Map>();
            assert_eq!((map.width, map.height), (80, 40));
            assert!(map.visible_tiles[map.xy_idx(position.x, position.y)]);
            assert_eq!(map.revealed_tiles, map.visible_tiles);
            let ambush = world
                .query_filtered::<Entity, With<PendingAmbush>>()
                .single(world)
                .unwrap();
            if let Some(old) = previous_ambush.replace(ambush) {
                assert!(world.get_entity(old).is_err());
            }
            assert_eq!(
                world.get::<Position>(player),
                Some(&Position { x: 1, y: 20 })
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
        assert!(world.query::<&Faction>().iter(world).next().is_none());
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
        let satellites: Vec<_> = world
            .query_filtered::<(&Position, &Faction, &ShipAi, &ShipStats, &Inventory), (With<Ship>, With<BlockTile>)>()
            .iter(world)
            .map(|(position, faction, ai, stats, cargo)| {
                assert_eq!(faction.0, "neutral");
                assert_eq!(*ai, ShipAi::Passive);
                assert_eq!(stats.speed, 0);
                assert!(stats.armor > stats.melee_dmg);
                let salvage = cargo.surviving_cargo(&mut rand::rng()).unwrap();
                assert_eq!(salvage.quantity("item_scrap"), 3);
                position.clone()
            })
            .collect();
        assert_eq!(satellites.len(), 2);
        assert_ne!(satellites[0], satellites[1]);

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
            .query::<(Entity, &Position, &DeleteOnNewLevel, &Faction, &ShipAi)>()
            .iter(world)
            .filter(|(_, _, _, faction, _)| faction.0 == "pirates")
            .map(|(entity, position, _, _, ai)| {
                assert_eq!(*ai, ShipAi::PursueHostiles);
                (entity, position.clone())
            })
            .collect::<Vec<_>>();
        assert_eq!(pirates.len(), 2);
        assert_ne!(pirates[0].1, pirates[1].1);
        let map = world.resource::<Map>();
        let player_position = world.get::<Position>(player).unwrap();
        for (entity, pirate) in pirates {
            assert_ne!(&pirate, player_position);
            assert!(!satellites.contains(&pirate));
            let idx = map.xy_idx(pirate.x, pirate.y);
            assert_eq!(map.tiles[idx], MapTileType::Space);
            assert!(map.tile_content[idx].contains(&entity));
            assert!(map.blocked_tiles[idx]);
        }
        assert_eq!(world.resource::<GameLog>().entries(), arrival_log);

        app.update();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::IncrementTime);
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<GameTime>().tick, deadline + 1);
        assert_eq!(world.query::<&Faction>().iter(world).count(), 4);

        world.insert_resource(MapOverride(MapKind::EmptySpace));
        enter_next_level(&mut app);
        let world = app.world_mut();
        assert!(world.query::<&Faction>().iter(world).next().is_none());
        assert!(world.query::<&PendingAmbush>().iter(world).next().is_none());
    }
}
