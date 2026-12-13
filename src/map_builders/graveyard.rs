//! Generates a starless field of wrecks and asteroid clusters.

use std::ops::{Range, RangeInclusive};

use bevy::prelude::*;
use pathfinding::prelude::astar;
use rand::{rngs::StdRng, seq::IteratorRandom, RngExt, SeedableRng};

use super::{common::apply_room_to_map, MapBuilder};
use crate::{
    catalog::{
        item_catalog::{ItemCatalog, REPAIR_KIT_ID},
        ship_chassis::ShipChassisCatalog,
        spawn::{SpawnCatalog, GRAVEYARD_TABLE},
    },
    components::{inventory::Inventory, map::Position},
    geometry::Rect,
    spawner::{spawn_region, spawn_wreck},
    systems::map::{Map, MapTileType},
};

// Sectors used to spawn asteroid clusters
const SECTORS_PER_AXIS: i32 = 4;

// Keep the maximum at or below the number of sectors (16).
const ASTEROID_CLUSTER_COUNT: RangeInclusive<usize> = 2..=8;
// Horizontal and vertical radii in tiles, before clipping to the map.
const ASTEROID_RADIUS_X: RangeInclusive<i32> = 4..=8;
const ASTEROID_RADIUS_Y: RangeInclusive<i32> = 4..=6;
// Chance to fill each tile inside a cluster, except its always-filled center.
const ASTEROID_FILL_CHANCE: f64 = 0.6;

// Weighted A* to find path to wormhole, else clear asteroids in the way
const ASTEROID_ROUTE_COST: u32 = 6;
const ROUTE_OVERLAP_COST: u32 = 8;

const WRECK_SALVAGE_CHANCE: f64 = 0.65;

const WRECK_CLUSTER_COUNT: usize = 5; // Number of wreck clusters per map
const WRECK_COUNT: RangeInclusive<usize> = 2..=8; // Wrecks per cluster

pub(super) struct GraveyardBuilder {
    map: Map,
    depth: i32,
    wreck_sites: Vec<usize>,
}

impl GraveyardBuilder {
    pub(super) fn new(depth: i32, width: u32, height: u32) -> Self {
        Self {
            map: Map::new(width, height),
            depth,
            wreck_sites: Vec::new(),
        }
    }

    fn build(&mut self, rng: &mut impl RngExt, cluster_count: usize) {
        info!("---------- Building new GraveyardBuilder map ----------");

        info!(asteroid_cluster_count = cluster_count,);

        let right = self.map.width as i32 - 1;
        let top = self.map.height as i32 - 1;
        self.map.tiles.fill(MapTileType::Wall);
        apply_room_to_map(&mut self.map, &Rect::new(0, 0, right - 1, top - 1));

        // Asteroids can fill any interior tile. The start and exit are opened afterward.
        let columns = 1..right;
        let rows = 1..top;
        for (center_x, center_y) in cluster_centers(rng, cluster_count, &columns, &rows) {
            let radius_x = rng.random_range(ASTEROID_RADIUS_X);
            let radius_y = rng.random_range(ASTEROID_RADIUS_Y);
            let radius_squared = (radius_x * radius_y).pow(2);

            // Sectors choose centers; clusters can spread across sector boundaries.
            for y in (center_y - radius_y).max(rows.start)..(center_y + radius_y + 1).min(rows.end)
            {
                for x in (center_x - radius_x).max(columns.start)
                    ..(center_x + radius_x + 1).min(columns.end)
                {
                    let dx = x - center_x;
                    let dy = y - center_y;
                    let distance_squared = (dx * radius_y).pow(2) + (dy * radius_x).pow(2);
                    // Keep the center and leave random gaps throughout the rest of the field.
                    if distance_squared <= radius_squared
                        && ((dx, dy) == (0, 0) || rng.random_bool(ASTEROID_FILL_CHANCE))
                    {
                        let index = self.map.xy_idx(x, y);
                        self.map.tiles[index] = MapTileType::Asteroids;
                    }
                }
            }
        }

        let start_position = self.get_starting_position();
        let start = self.map.xy_idx(start_position.x, start_position.y);
        let exit = self.map.xy_idx(right - 1, rng.random_range(1..top));
        self.map.tiles[start] = MapTileType::Space;
        self.map.tiles[exit] = MapTileType::Wormhole;

        self.ensure_exit_routes(start, exit);
        self.place_wrecks(rng, start);
    }

    /// Leaves connected layouts intact; otherwise sketches two routes before carving either.
    fn ensure_exit_routes(&mut self, start: usize, exit: usize) {
        // If a route already exists, no need to clear asteroids.
        if find_route(&self.map, start, exit, None, &[]).is_some() {
            return;
        }

        // If no route exists, clear asteroids along two different paths
        // The outer wall is the only permanent barrier in this builder's terrain.
        let first = find_route(&self.map, start, exit, Some(ASTEROID_ROUTE_COST), &[])
            .expect("graveyard interior can be crossed by clearing asteroids");
        let second = find_route(&self.map, start, exit, Some(ASTEROID_ROUTE_COST), &first)
            .expect("overlap costs do not block the first graveyard route");

        for index in first.into_iter().chain(second) {
            if self.map.tiles[index] == MapTileType::Asteroids {
                self.map.tiles[index] = MapTileType::Space;
            }
        }
        debug_assert!(find_route(&self.map, start, exit, None, &[]).is_some());
    }

    /// Picks small groups of wreck sites on open terrain, irrespective of reachability.
    fn place_wrecks(&mut self, rng: &mut impl RngExt, start: usize) {
        self.wreck_sites.clear();
        let open_tiles: Vec<_> = self
            .map
            .tiles
            .iter()
            .enumerate()
            .filter_map(|(index, tile)| {
                (*tile == MapTileType::Space && index != start).then_some(index)
            })
            .collect();

        for center in open_tiles.iter().copied().sample(rng, WRECK_CLUSTER_COUNT) {
            let (center_x, center_y) = self.map.idx_xy(center);
            let wreck_count = rng.random_range(WRECK_COUNT);
            let sites = open_tiles
                .iter()
                .copied()
                .filter(|&index| {
                    let (x, y) = self.map.idx_xy(index);
                    x.abs_diff(center_x) <= 2
                        && y.abs_diff(center_y) <= 2
                        && !self.wreck_sites.contains(&index)
                })
                .sample(rng, wreck_count);
            self.wreck_sites.extend(sites);
        }

        info!(total_wreck_sites = self.wreck_sites.len());
    }

    /// Keeps one complete route open even when several encounters block tiles.
    fn encounter_tiles(&self) -> Vec<usize> {
        let player = self.get_starting_position();
        let start = self.map.xy_idx(player.x, player.y);
        let exit = self
            .map
            .tiles
            .iter()
            .position(|&tile| tile == MapTileType::Wormhole)
            .expect("graveyard has a wormhole");
        let escape_route = find_route(&self.map, start, exit, None, &[])
            .expect("graveyard generation ensures an escape route");

        self.map
            .tiles
            .iter()
            .enumerate()
            .filter_map(|(index, tile)| {
                (*tile == MapTileType::Space
                    && !escape_route.contains(&index)
                    && !self.wreck_sites.contains(&index))
                .then_some(index)
            })
            .collect()
    }
}

/// Finds an eight-direction route, optionally allowing asteroids at a higher cost.
fn find_route(
    map: &Map,
    start: usize,
    exit: usize,
    asteroid_cost: Option<u32>,
    previous_route: &[usize],
) -> Option<Vec<usize>> {
    let (exit_x, exit_y) = map.idx_xy(exit);
    let width = map.width as i32;
    let height = map.height as i32;
    astar(
        &start,
        |&index| {
            let (x, y) = map.idx_xy(index);
            let (x, y) = (x as i32, y as i32);
            [
                (x - 1, y - 1),
                (x, y - 1),
                (x + 1, y - 1),
                (x - 1, y),
                (x + 1, y),
                (x - 1, y + 1),
                (x, y + 1),
                (x + 1, y + 1),
            ]
            .into_iter()
            .filter_map(move |(x, y)| {
                if !(0..width).contains(&x) || !(0..height).contains(&y) {
                    return None;
                }
                let next = map.xy_idx(x, y);
                let cost = match map.tiles[next] {
                    MapTileType::Space | MapTileType::Wormhole => 1,
                    MapTileType::Asteroids => asteroid_cost?,
                    _ => return None,
                };
                let overlap = if next != exit && previous_route.contains(&next) {
                    ROUTE_OVERLAP_COST
                } else {
                    0
                };
                Some((next, cost + overlap))
            })
        },
        |&index| {
            let (x, y) = map.idx_xy(index);
            x.abs_diff(exit_x).max(y.abs_diff(exit_y))
        },
        |&index| index == exit,
    )
    .map(|(path, _)| path)
}

/// Picks one random center from each of up to 16 distinct sectors of the asteroid field.
fn cluster_centers(
    rng: &mut impl RngExt,
    count: usize,
    columns: &Range<i32>,
    rows: &Range<i32>,
) -> Vec<(i32, i32)> {
    let width = columns.end - columns.start;
    let height = rows.end - rows.start;

    (0..SECTORS_PER_AXIS * SECTORS_PER_AXIS)
        .sample(rng, count)
        .into_iter()
        .map(|sector| {
            let column = sector % SECTORS_PER_AXIS;
            let row = sector / SECTORS_PER_AXIS;
            let left = columns.start + column * width / SECTORS_PER_AXIS;
            let right = columns.start + (column + 1) * width / SECTORS_PER_AXIS;
            let bottom = rows.start + row * height / SECTORS_PER_AXIS;
            let top = rows.start + (row + 1) * height / SECTORS_PER_AXIS;
            (rng.random_range(left..right), rng.random_range(bottom..top))
        })
        .collect()
}

impl MapBuilder for GraveyardBuilder {
    fn build_map(&mut self) {
        let mut rng = StdRng::from_rng(&mut rand::rng());

        let cluster_count = rng.random_range(ASTEROID_CLUSTER_COUNT);
        self.build(&mut rng, cluster_count);
    }

    fn spawn_entities(
        &mut self,
        commands: &mut Commands,
        items: &ItemCatalog,
        chassis: &ShipChassisCatalog,
        spawn_tables: &SpawnCatalog,
    ) {
        let mut rng = rand::rng();
        for &index in &self.wreck_sites {
            let (x, y) = self.map.idx_xy(index);
            let mut cargo = Inventory::default();
            if rng.random_bool(WRECK_SALVAGE_CHANCE) {
                if let Some(scrap) = items.get("item_scrap") {
                    cargo.add(scrap.id.as_str(), rng.random_range(1..=4));
                } else {
                    cargo.add(REPAIR_KIT_ID, 1);
                }
            }
            spawn_wreck(commands, x as i32, y as i32, cargo);
        }
        spawn_region(
            commands,
            self.encounter_tiles(),
            &self.map,
            self.depth,
            spawn_tables.table(GRAVEYARD_TABLE),
            spawn_tables,
            chassis,
        );
    }

    fn get_map(&self) -> Map {
        self.map.clone()
    }

    fn get_starting_position(&self) -> Position {
        Position {
            x: 1,
            y: self.map.height as i32 / 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use pathfinding::prelude::bfs;

    use super::*;

    #[test]
    fn encounter_tiles_leave_the_only_escape_route_and_wrecks_open() {
        let mut builder = GraveyardBuilder::new(2, 40, 24);
        builder.map.tiles.fill(MapTileType::Wall);
        let start = builder.get_starting_position();
        let exit = builder.map.xy_idx(8, start.y);
        for x in start.x..8 {
            let index = builder.map.xy_idx(x, start.y);
            builder.map.tiles[index] = MapTileType::Space;
        }
        builder.map.tiles[exit] = MapTileType::Wormhole;

        let wreck = builder.map.xy_idx(3, start.y + 1);
        builder.map.tiles[wreck] = MapTileType::Space;
        builder.wreck_sites.push(wreck);
        let satellite_site = builder.map.xy_idx(5, start.y + 1);
        builder.map.tiles[satellite_site] = MapTileType::Space;

        assert_eq!(builder.encounter_tiles(), vec![satellite_site]);
    }

    #[test]
    fn graveyards_have_the_requested_clusters_and_a_reachable_exit() {
        let mut builder = GraveyardBuilder::new(2, 40, 24);
        let mut observed_sectors = HashSet::new();
        let mut asteroids_on_edges = [false; 3];
        for cluster_count in 0..=*ASTEROID_CLUSTER_COUNT.end() {
            for seed in 0..32 {
                builder.build(&mut StdRng::seed_from_u64(seed), cluster_count);
                let mut map = builder.get_map();
                map.populate_blocked();
                let start = builder.get_starting_position();
                let width = map.width as i32;
                let height = map.height as i32;
                assert_eq!((start.x, start.y), (1, height / 2));
                let start_index = map.xy_idx(start.x, start.y);
                assert_eq!(map.tiles[start_index], MapTileType::Space);

                let mut exit = None;
                let expected_centers = cluster_centers(
                    &mut StdRng::seed_from_u64(seed),
                    cluster_count,
                    &(1..width - 1),
                    &(1..height - 1),
                );
                assert_eq!(expected_centers.len(), cluster_count);
                let mut selected_sectors = HashSet::new();
                for (x, y) in expected_centers {
                    let sector = (
                        [10, 20, 29].partition_point(|&edge| x >= edge),
                        [6, 12, 17].partition_point(|&edge| y >= edge),
                    );
                    assert!(selected_sectors.insert(sector));
                    observed_sectors.insert(sector);
                }

                for (index, tile) in map.tiles.iter().enumerate() {
                    let (x, y) = map.idx_xy(index);
                    if x == 0 || x == map.width - 1 || y == 0 || y == map.height - 1 {
                        assert_eq!(*tile, MapTileType::Wall);
                        continue;
                    }
                    match tile {
                        MapTileType::Wormhole => {
                            assert_eq!(x, map.width - 2);
                            assert!((1..map.height - 1).contains(&y));
                            assert!(exit.replace((x as i32, y as i32)).is_none());
                        }
                        MapTileType::Asteroids => {
                            assert!(cluster_count > 0);
                            asteroids_on_edges[0] |= x == 1;
                            asteroids_on_edges[1] |= x == map.width - 2;
                            asteroids_on_edges[2] |= y == 1;
                        }
                        MapTileType::Space | MapTileType::Wall => {}
                        other => panic!("unexpected graveyard terrain: {other:?}"),
                    }
                }
                let exit = exit.expect("graveyard has a wormhole");
                assert!(bfs(
                    &(start.x, start.y),
                    |&(x, y)| {
                        let mut neighbors = Vec::new();
                        for next_y in (y - 1).max(0)..=(y + 1).min(height - 1) {
                            for next_x in (x - 1).max(0)..=(x + 1).min(width - 1) {
                                if (next_x, next_y) != (x, y)
                                    && !map.blocked_tiles[map.xy_idx(next_x, next_y)]
                                {
                                    neighbors.push((next_x, next_y));
                                }
                            }
                        }
                        neighbors
                    },
                    |&tile| tile == exit,
                )
                .is_some());

                let mut wrecks = HashSet::new();
                assert!(!builder.wreck_sites.is_empty());
                for &index in &builder.wreck_sites {
                    assert_eq!(map.tiles[index], MapTileType::Space);
                    assert_ne!(index, start_index);
                    assert!(wrecks.insert(index));
                }
            }
        }
        assert_eq!(observed_sectors.len(), 16);
        assert_eq!(asteroids_on_edges, [true; 3]);
    }

    #[test]
    fn blocked_exit_gets_two_routes_without_clearing_an_entire_asteroid_barrier() {
        let mut builder = GraveyardBuilder::new(2, 40, 24);
        let map = &mut builder.map;
        let barrier_x = map.width as i32 / 2;
        let top = map.height as i32 - 1;
        let right = map.width as i32 - 1;
        apply_room_to_map(map, &Rect::new(0, 0, right - 1, top - 1));
        let barrier: Vec<_> = (1..top).map(|y| map.xy_idx(barrier_x, y)).collect();
        for &index in &barrier {
            map.tiles[index] = MapTileType::Asteroids;
        }
        let start = map.xy_idx(1, top / 2);
        let exit = map.xy_idx(right - 1, top / 2);
        map.tiles[exit] = MapTileType::Wormhole;
        assert!(find_route(map, start, exit, None, &[]).is_none());

        builder.ensure_exit_routes(start, exit);
        let map = &mut builder.map;
        let gaps: Vec<_> = barrier
            .into_iter()
            .filter(|&index| map.tiles[index] == MapTileType::Space)
            .collect();
        assert_eq!(gaps.len(), 2);
        assert_eq!(map.tiles[exit], MapTileType::Wormhole);
        let repaired = map.tiles.clone();
        builder.ensure_exit_routes(start, exit);
        assert_eq!(builder.map.tiles, repaired);

        // Either gap is enough to get through the barrier on this map.
        for gap in gaps {
            builder.map.tiles[gap] = MapTileType::Asteroids;
            assert!(find_route(&builder.map, start, exit, None, &[]).is_some());
            builder.map.tiles[gap] = MapTileType::Space;
        }
    }
}
