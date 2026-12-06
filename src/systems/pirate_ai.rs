//! Gives ready pursuers a turn to approach or attack a reachable hostile ship.

use bevy::prelude::*;
use pathfinding::prelude::astar;

use super::map::Map;
use crate::{
    components::{
        combat::WantsToMelee,
        map::{BlockTile, Position},
        ships::{Faction, Player, Ship, ShipAi, ShipStats},
        timers::WaitTimer,
    },
    faction_catalog::FactionCatalog,
    AppState,
};

const MELEE_RANGE: u32 = 1;

/// Picks a reachable hostile for each ready pursuer, then moves or queues melee.
pub fn pirate_ai(
    mut commands: Commands,
    map: Res<Map>,
    factions: Res<FactionCatalog>,
    mut next_state: ResMut<NextState<AppState>>,
    mut ships: Query<(Entity, &mut Position, &ShipStats, &Faction, Has<Player>), With<Ship>>,
    mut pursuers: Query<(Entity, &mut WaitTimer, &ShipAi), Without<Player>>,
    other_blockers: Query<&Position, (With<BlockTile>, Without<Ship>)>,
) {
    let mut ready: Vec<_> = pursuers
        .iter()
        .filter(|(_, wait, ai)| wait.turns == 0 && **ai == ShipAi::PursueHostiles)
        .map(|(entity, _, _)| entity)
        .collect();
    ready.sort_unstable_by_key(|entity| entity.index());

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

    for entity in ready {
        let Ok((_, position, stats, faction, _)) = ships.get(entity) else {
            continue;
        };
        if stats.curr_health <= 0 {
            continue;
        }

        let hostiles =
            ships
                .iter()
                .filter_map(|(target, position, stats, target_faction, is_player)| {
                    (target != entity
                        && stats.curr_health > 0
                        && factions.is_hostile(&faction.0, &target_faction.0))
                    .then_some((target, position, is_player))
                });
        let Some((target, path)) = nearest_reachable_hostile(&map, &occupied, position, hostiles)
        else {
            continue;
        };

        let (_, mut position, stats, _, _) = ships.get_mut(entity).unwrap();
        let (_, mut wait, _) = pursuers.get_mut(entity).unwrap();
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
    hostiles
        .filter_map(|(entity, target, is_player)| {
            let (path, cost) = astar(
                start,
                |position| {
                    position
                        .adjacent_tiles(map)
                        .filter(|tile| {
                            let index = map.xy_idx(tile.x, tile.y);
                            occupied[index] == 0 && !map.tiles[index].blocks_movement()
                        })
                        .map(|tile| (tile, 1))
                },
                |position| position.step_distance(target).saturating_sub(MELEE_RANGE),
                |position| position.step_distance(target) == MELEE_RANGE,
            )?;
            Some(((cost, !is_player, entity.index()), entity, path))
        })
        .min_by_key(|(priority, ..)| *priority)
        .map(|(_, entity, path)| (entity, path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        faction_catalog::test_faction_catalog,
        ship_chassis::{test_catalog, INITIAL_PLAYER_CHASSIS},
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
        let (_, stats, _) = test_catalog(1000)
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
                WaitTimer { turns: 0 },
            ))
            .id()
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
