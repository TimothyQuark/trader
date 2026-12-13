//! Gives ready pursuers a turn to approach or attack a reachable hostile ship in sensor range.

use bevy::prelude::*;
use pathfinding::prelude::astar;

use super::map::Map;
use crate::{
    catalog::faction_catalog::FactionCatalog,
    components::{
        combat::WantsToMelee,
        map::{BlockTile, Position, VisionRange},
        ships::{Faction, Player, Ship, ShipAi, ShipStats},
        timers::WaitTimer,
    },
    AppState,
};

const MELEE_RANGE: u32 = 1;

/// Picks a reachable hostile within each ready pursuer's vision range.
pub fn pirate_ai(
    mut commands: Commands,
    map: Res<Map>,
    factions: Res<FactionCatalog>,
    mut next_state: ResMut<NextState<AppState>>,
    mut ships: Query<(Entity, &mut Position, &ShipStats, &Faction, Has<Player>), With<Ship>>,
    mut pursuers: Query<(Entity, &mut WaitTimer, &ShipAi, &VisionRange), Without<Player>>,
    other_blockers: Query<&Position, (With<BlockTile>, Without<Ship>)>,
) {
    trace!("---------- Running pirate AI ----------");

    let mut ready: Vec<_> = pursuers
        .iter()
        .filter(|(_, wait, ai, _)| wait.turns == 0 && **ai == ShipAi::PursueHostiles)
        .map(|(entity, _, _, range)| (entity, *range))
        .collect();
    ready.sort_unstable_by_key(|(entity, _)| entity.index());

    // Use current entity positions, including ships without BlockTile. As each ship moves,
    // later pursuers will see the new position and can use the space it vacated.
    let mut occupied = vec![0; map.tiles.len()];
    for position in ships
        .iter()
        .map(|(_, position, ..)| position)
        .chain(&other_blockers)
    {
        occupied[map.xy_idx(position.x, position.y)] += 1;
    }

    for (entity, range) in ready {
        let Ok((_, position, stats, faction, _)) = ships.get(entity) else {
            continue;
        };
        if stats.curr_health <= 0 {
            continue;
        }

        let visible_hostiles = ships.iter().filter_map(
            |(target, target_position, stats, target_faction, is_player)| {
                (target != entity
                    && stats.curr_health > 0
                    && range.contains(position, target_position)
                    && factions.is_hostile(&faction.0, &target_faction.0))
                .then_some((target, target_position, is_player))
            },
        );
        let Some((target, path)) =
            nearest_reachable_hostile(&map, &occupied, position, visible_hostiles)
        else {
            continue;
        };

        let (_, target_position, _, _, _) = ships.get(target).unwrap();
        trace!(
            pirate = ?entity,
            from = ?position,
            ?target,
            target_position = ?target_position,
            next = ?path.get(1),
            ?path,
            "Pirate chose a route"
        );

        let (_, mut position, stats, _, _) = ships.get_mut(entity).unwrap();
        let (_, mut wait, _, _) = pursuers.get_mut(entity).unwrap();
        if let Some(step) = path.get(1) {
            occupied[map.xy_idx(position.x, position.y)] -= 1;
            occupied[map.xy_idx(step.x, step.y)] += 1;
            *position = step.clone();
            wait.turns += stats.speed;
        } else {
            commands.entity(entity).insert(WantsToMelee { target });
            wait.turns += stats.melee_speed;
        }
    }

    next_state.set(AppState::RunCombat);
}

/// Ranks targets by movement cost to melee range, then player status, then entity index.
fn nearest_reachable_hostile<'a>(
    map: &Map,
    occupied: &[usize],
    start: &Position,
    hostiles: impl Iterator<Item = (Entity, &'a Position, bool)>,
) -> Option<(Entity, Vec<Position>)> {
    let open_neighbors = |position: &Position| {
        position.adjacent_tiles(map).filter(|tile| {
            let index = map.xy_idx(tile.x, tile.y);
            occupied[index] == 0 && !map.tiles[index].blocks_movement()
        })
    };

    hostiles
        .filter_map(|(entity, target, is_player)| {
            let mut first_steps: Vec<_> = open_neighbors(start).collect();
            first_steps.sort_unstable_by_key(|step| {
                let dx = i64::from(step.x) - i64::from(target.x);
                let dy = i64::from(step.y) - i64::from(target.y);
                (dx * dx + dy * dy, step.x, step.y)
            });

            // Charge the first step's rank once. Even the worst rank costs less than
            // an extra move, so straight-line distance only breaks shortest-path ties.
            let move_cost = first_steps.len().max(1) as u64;
            let (path, cost) = astar(
                start,
                |position| {
                    let is_first_step = position == start;
                    let first_steps = &first_steps;
                    open_neighbors(position).map(move |tile| {
                        let rank = if is_first_step {
                            first_steps.iter().position(|step| *step == tile).unwrap() as u64
                        } else {
                            0
                        };
                        (tile, move_cost + rank)
                    })
                },
                |position| {
                    u64::from(position.step_distance(target).saturating_sub(MELEE_RANGE))
                        * move_cost
                },
                |position| position.step_distance(target) == MELEE_RANGE,
            )?;
            let moves = cost / move_cost;
            Some(((moves, !is_player, entity.index()), entity, path))
        })
        .min_by_key(|(priority, ..)| *priority)
        .map(|(_, entity, path)| (entity, path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::{
            faction_catalog::test_faction_catalog,
            ship_chassis::{test_catalog, INITIAL_PLAYER_CHASSIS},
        },
        systems::map::MapTileType,
    };

    fn ai_app(map: Map) -> App {
        // The AI must use live positions and terrain without relying on the tile index.
        let mut app = App::new();
        app.insert_resource(map)
            .insert_resource(test_faction_catalog())
            .init_resource::<NextState<AppState>>()
            .add_systems(Update, pirate_ai);
        app
    }

    fn ship(app: &mut App, x: i32, y: i32, faction: &str, ai: ShipAi) -> Entity {
        let (_, stats, _, vision_range) = test_catalog(1000)
            .get(INITIAL_PLAYER_CHASSIS)
            .unwrap()
            .spawn_components();
        app.world_mut()
            .spawn((
                Ship,
                Position { x, y },
                Faction(faction.to_owned()),
                ai,
                stats,
                vision_range,
                WaitTimer { turns: 0 },
            ))
            .id()
    }

    #[test]
    fn pirate_pursues_at_the_circle_boundary_and_stops_when_the_target_leaves() {
        let mut map = Map::new(8, 8);
        map.tiles.fill(MapTileType::Space);
        let mut app = ai_app(map);
        let start = Position { x: 1, y: 1 };
        let pirate = ship(&mut app, 1, 1, "pirates", ShipAi::PursueHostiles);
        let target = ship(&mut app, 5, 5, "player", ShipAi::Passive);
        app.world_mut()
            .entity_mut(pirate)
            .insert(VisionRange { radius: 5 });

        // Four tiles away on each axis is outside the circle.
        app.update();
        assert_eq!(app.world().get::<Position>(pirate).unwrap(), &start);
        assert_eq!(app.world().get::<WaitTimer>(pirate).unwrap().turns, 0);

        // The target moves onto the circle at an offset of (3, 4).
        *app.world_mut().get_mut::<Position>(target).unwrap() = Position { x: 4, y: 5 };
        app.update();
        let pursued = Position { x: 2, y: 2 };
        assert_eq!(app.world().get::<Position>(pirate).unwrap(), &pursued);

        let world = app.world_mut();
        *world.get_mut::<Position>(target).unwrap() = Position { x: 7, y: 7 };
        world.get_mut::<WaitTimer>(pirate).unwrap().turns = 0;
        app.update();
        assert_eq!(app.world().get::<Position>(pirate).unwrap(), &pursued);
        assert_eq!(app.world().get::<WaitTimer>(pirate).unwrap().turns, 0);
    }

    #[test]
    fn pirate_ignores_out_of_range_targets_when_ranking_paths() {
        let mut map = Map::new(6, 6);
        map.tiles.fill(MapTileType::Space);
        let mut app = ai_app(map);
        let pirate = ship(&mut app, 1, 1, "pirates", ShipAi::PursueHostiles);
        app.world_mut()
            .entity_mut(pirate)
            .insert(VisionRange { radius: 3 });
        let player = ship(&mut app, 4, 2, "player", ShipAi::Passive);
        app.world_mut().entity_mut(player).insert(Player);
        let satellite = ship(&mut app, 1, 4, "neutral", ShipAi::Passive);
        app.world_mut()
            .entity_mut(satellite)
            .remove::<VisionRange>();

        app.update();

        // Both targets are equally close by movement cost. The player would
        // normally win the tie, but only the satellite is within sensor range.
        assert_eq!(
            app.world().get::<Position>(pirate).unwrap(),
            &Position { x: 1, y: 2 }
        );
    }

    #[test]
    fn walls_do_not_block_detection_but_can_prevent_pursuit() {
        for gap in [false, true] {
            let mut map = Map::new(5, 5);
            map.tiles.fill(MapTileType::Space);
            let wall_height = map.height - u32::from(gap);
            for y in 0..wall_height {
                let wall = map.xy_idx(2, y as i32);
                map.tiles[wall] = MapTileType::Wall;
            }
            let mut app = ai_app(map);
            let start = Position { x: 1, y: 1 };
            let pirate = ship(&mut app, 1, 1, "pirates", ShipAi::PursueHostiles);
            app.world_mut()
                .entity_mut(pirate)
                .insert(VisionRange { radius: 2 });
            ship(&mut app, 3, 1, "player", ShipAi::Passive);

            app.update();

            assert_eq!(app.world().get::<Position>(pirate).unwrap() != &start, gap);
            assert!(app.world().get::<WantsToMelee>(pirate).is_none());
        }
    }

    #[test]
    fn pirate_attacks_a_closer_satellite_and_the_satellite_stays_passive() {
        let mut map = Map::new(8, 3);
        map.tiles.fill(MapTileType::Space);
        let mut app = ai_app(map);
        let pirate = ship(&mut app, 2, 1, "pirates", ShipAi::PursueHostiles);
        let satellite = ship(&mut app, 3, 0, "neutral", ShipAi::Passive);
        app.world_mut().entity_mut(satellite).insert(BlockTile {});
        let player = ship(&mut app, 6, 1, "player", ShipAi::Passive);
        app.world_mut().entity_mut(player).insert(Player);

        app.update();

        let world = app.world();
        assert_eq!(world.get::<WantsToMelee>(pirate).unwrap().target, satellite);
        assert_eq!(
            world.get::<Position>(pirate).unwrap(),
            &Position { x: 2, y: 1 }
        );
        assert_eq!(
            world.get::<Position>(satellite).unwrap(),
            &Position { x: 3, y: 0 }
        );
        assert_eq!(world.get::<WaitTimer>(satellite).unwrap().turns, 0);
        assert!(world.get::<WantsToMelee>(satellite).is_none());
    }

    #[test]
    fn pirate_closes_instead_of_mirroring_the_players_diagonal_move() {
        let mut map = Map::new(40, 24);
        map.tiles.fill(MapTileType::Space);
        let mut app = ai_app(map);
        let pirate = ship(&mut app, 26, 7, "pirates", ShipAi::PursueHostiles);
        let player = ship(&mut app, 32, 3, "player", ShipAi::Passive);
        app.world_mut().entity_mut(player).insert(Player);

        app.update();
        assert_eq!(
            app.world().get::<Position>(pirate).unwrap(),
            &Position { x: 27, y: 6 }
        );

        let world = app.world_mut();
        *world.get_mut::<Position>(player).unwrap() = Position { x: 33, y: 4 };
        world.get_mut::<WaitTimer>(pirate).unwrap().turns = 0;
        app.update();
        assert_eq!(
            app.world().get::<Position>(pirate).unwrap(),
            &Position { x: 28, y: 5 }
        );
    }

    #[test]
    fn movement_uses_path_cost_and_skips_unreachable_targets() {
        for gap in [false, true] {
            let mut map = Map::new(8, 7);
            map.tiles.fill(MapTileType::Space);
            for y in 0..(if gap { 6 } else { 7 }) {
                let wall = map.xy_idx(4, y);
                map.tiles[wall] = MapTileType::Wall;
            }
            let mut app = ai_app(map);
            let pirate = ship(&mut app, 3, 1, "pirates", ShipAi::PursueHostiles);
            let player = ship(&mut app, 0, 1, "player", ShipAi::Passive);
            app.world_mut().entity_mut(player).insert(Player);
            ship(&mut app, 5, 1, "neutral", ShipAi::Passive);

            app.update();
            assert_eq!(app.world().get::<Position>(pirate).unwrap().x, 2);
            assert!(app.world().get::<WantsToMelee>(pirate).is_none());

            app.world_mut().get_mut::<WaitTimer>(pirate).unwrap().turns = 0;
            app.update();
            assert_eq!(app.world().get::<Position>(pirate).unwrap().x, 1);
            assert!(app.world().get::<WantsToMelee>(pirate).is_none());

            app.world_mut().get_mut::<WaitTimer>(pirate).unwrap().turns = 0;
            app.update();
            assert_eq!(
                app.world().get::<WantsToMelee>(pirate).unwrap().target,
                player
            );
            assert_eq!(app.world().get::<Position>(pirate).unwrap().x, 1);
        }
    }

    #[test]
    fn ties_prefer_the_player_then_the_same_entity_regardless_of_query_order() {
        let mut map = Map::new(4, 3);
        map.tiles.fill(MapTileType::Space);
        let mut app = ai_app(map);
        let pirate = ship(&mut app, 1, 1, "pirates", ShipAi::PursueHostiles);
        ship(&mut app, 0, 1, "pirates", ShipAi::Passive);
        let first = ship(&mut app, 1, 0, "neutral", ShipAi::Passive);
        let second = ship(&mut app, 2, 1, "traders", ShipAi::Passive);
        let player = ship(&mut app, 1, 2, "player", ShipAi::Passive);
        app.world_mut().entity_mut(player).insert(Player);

        app.update();
        assert_eq!(
            app.world().get::<WantsToMelee>(pirate).unwrap().target,
            player
        );

        app.world_mut().despawn(player);
        for add_blocker in [true, false] {
            // Change the candidate's archetype without changing its entity ID.
            if add_blocker {
                app.world_mut().entity_mut(first).insert(BlockTile {});
            } else {
                app.world_mut().entity_mut(second).insert(BlockTile {});
            }
            app.world_mut().get_mut::<WaitTimer>(pirate).unwrap().turns = 0;
            app.world_mut().entity_mut(pirate).remove::<WantsToMelee>();
            app.update();
            assert_eq!(
                app.world().get::<WantsToMelee>(pirate).unwrap().target,
                first
            );
        }
    }
}
