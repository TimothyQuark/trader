//! Schedules and spawns the graveyard's delayed pirate encounter.

use std::{collections::HashSet, ops::RangeInclusive};

use bevy::prelude::*;
use rand::{seq::IteratorRandom, RngExt};

use super::{
    map::{Map, MapTileType},
    terminal::GameLog,
    time::GameTime,
};
use crate::{
    catalog::{
        ship_chassis::ShipChassisCatalog,
        spawn::{SpawnCatalog, GRAVEYARD_AMBUSH_TABLE},
    },
    components::{common::DeleteOnNewLevel, map::Position, ships::Player},
    resources::RunProgress,
    spawner::spawn_region,
};

const AMBUSH_DELAY_TICKS: RangeInclusive<u64> = 24..=40;
const EDGE_BAND: u32 = 3;
const MIN_PLAYER_DISTANCE: u32 = 5;
const FORMATION_RADIUS: u32 = 5;

/// One pending encounter, removed with the rest of the level's entities.
#[derive(Component)]
pub(crate) struct PendingAmbush {
    pub(crate) deadline: u64,
}

pub(crate) fn schedule_graveyard_ambush(commands: &mut Commands, log: &mut GameLog, tick: u64) {
    let remaining_ticks = rand::rng().random_range(AMBUSH_DELAY_TICKS);
    let deadline = tick + remaining_ticks;
    info!(
        remaining_ticks,
        deadline, "Scheduled graveyard pirate ambush"
    );
    log.new_log(
        "Sensors detect intermittent pirate signals. This graveyard isn't safe.".to_owned(),
        tick,
    );

    // If new levels are generated before the deadline, the ambush will be canceled.
    commands.spawn((PendingAmbush { deadline }, DeleteOnNewLevel));
}

/// Checks the deadline after the simulation clock advances.
pub(crate) fn spawn_due_ambush(
    mut commands: Commands,
    time: Res<GameTime>,
    progress: Res<RunProgress>,
    map: Res<Map>,
    tables: Res<SpawnCatalog>,
    chassis: Res<ShipChassisCatalog>,
    pending: Query<(Entity, &PendingAmbush)>,
    player: Single<&Position, With<Player>>,
    positions: Query<&Position>,
) {
    //
    let Ok((entity, ambush)) = pending.single() else {
        return;
    };
    if time.tick < ambush.deadline {
        return;
    }

    // Read current positions; the per-frame tile index may not have been refreshed yet.
    let occupied: HashSet<_> = positions.iter().map(|pos| (pos.x, pos.y)).collect();
    let tiles = edge_spawn_tiles(&map, &player, &occupied, &mut rand::rng());
    if tiles.is_empty() {
        // No suitable edge tiles were found, so the ambush is canceled.
        error!("Ambush canceled: no suitable edge tiles found");
        return;
    }
    spawn_region(
        &mut commands,
        tiles,
        &map,
        progress.depth,
        tables.table(GRAVEYARD_AMBUSH_TABLE),
        &tables,
        &chassis,
    );
    commands.entity(entity).despawn();
}

/// Chooses a random usable edge, widening the band only when all edges are crowded.
fn edge_spawn_tiles(
    map: &Map,
    player: &Position,
    occupied: &HashSet<(i32, i32)>,
    rng: &mut impl RngExt,
) -> Vec<usize> {
    let candidates: Vec<_> = map
        .tiles
        .iter()
        .enumerate()
        .filter_map(|(index, tile)| {
            if *tile != MapTileType::Space {
                return None;
            }
            let (x, y) = map.idx_xy(index);
            let (x, y) = (x as i32, y as i32);
            let distance = x.abs_diff(player.x).max(y.abs_diff(player.y));

            // Skip tiles that are too close to the player or already occupied.
            if distance < MIN_PLAYER_DISTANCE || occupied.contains(&(x, y)) {
                return None;
            }
            let edge_distances = [x, map.width as i32 - 1 - x, y, map.height as i32 - 1 - y];
            Some((index, edge_distances))
        })
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }

    // Prefer room for the default group size, but allow a smaller group if necessary.
    let desired_tiles = candidates.len().min(3);
    for band in EDGE_BAND..=map.width.max(map.height) {
        let edge = (0..4)
            .map(|side| {
                candidates
                    .iter()
                    .filter(|(_, distances)| distances[side] <= band as i32)
                    .map(|&(index, _)| index)
                    .collect::<Vec<_>>()
            })
            .filter(|tiles| tiles.len() >= desired_tiles)
            .choose(rng);
        if let Some(tiles) = edge {
            let center = *tiles.iter().choose(rng).expect("edge has room for pirates");
            let (center_x, center_y) = map.idx_xy(center);
            let formation: Vec<_> = tiles
                .iter()
                .copied()
                .filter(|&index| {
                    let (x, y) = map.idx_xy(index);
                    x.abs_diff(center_x).max(y.abs_diff(center_y)) <= FORMATION_RADIUS
                })
                .collect();
            return if formation.len() >= desired_tiles {
                formation
            } else {
                tiles
            };
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use rand::{rngs::StdRng, SeedableRng};

    use super::*;

    #[test]
    fn ambush_candidates_use_one_random_edge_and_skip_occupied_tiles() {
        let mut map = Map::new(40, 24);
        for y in 1..23 {
            for x in 1..39 {
                let index = map.xy_idx(x, y);
                map.tiles[index] = MapTileType::Space;
            }
        }
        let wormhole = map.xy_idx(38, 12);
        map.tiles[wormhole] = MapTileType::Wormhole;
        let occupied = HashSet::from([(1, 10), (38, 10), (15, 1), (15, 22)]);
        let player = Position { x: 1, y: 12 };
        let mut rng = StdRng::seed_from_u64(42);
        let mut observed = HashSet::new();
        for _ in 0..64 {
            let tiles = edge_spawn_tiles(&map, &player, &occupied, &mut rng);
            assert!(tiles.len() >= 3);
            let mut sides = [true; 4];
            for index in tiles {
                let (x, y) = map.idx_xy(index);
                let near_edges = [x <= 3, x >= 36, y <= 3, y >= 20];
                for (matches, near_edge) in sides.iter_mut().zip(near_edges) {
                    *matches &= near_edge;
                }
                assert_eq!(map.tiles[index], MapTileType::Space);
                assert!(!occupied.contains(&(x as i32, y as i32)));
                assert!(x.abs_diff(1).max(y.abs_diff(12)) >= 5);
            }
            assert!(sides.iter().any(|&matches| matches));
            observed.extend(
                sides
                    .into_iter()
                    .enumerate()
                    .filter_map(|(side, matches)| matches.then_some(side)),
            );
        }
        assert_eq!(observed.len(), 4);
    }
}
