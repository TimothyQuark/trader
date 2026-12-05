//! Generates a starless field of wrecks and asteroid clusters.

use std::ops::{Range, RangeInclusive};

use bevy::prelude::*;
use rand::{rngs::StdRng, seq::IteratorRandom, RngExt, SeedableRng};

use super::{common::apply_room_to_map, MapBuilder};
use crate::{
    components::{inventory::Inventory, map::Position},
    geometry::Rect,
    ship_chassis::ShipChassisCatalog,
    spawn_tables::SpawnTables,
    spawner::spawn_debris,
    systems::map::{Map, MapTileType},
};

const SECTORS_PER_AXIS: i32 = 4;

// Keep the maximum at or below the number of sectors (16).
const ASTEROID_CLUSTER_COUNT: RangeInclusive<usize> = 2..=8;
// Horizontal and vertical radii in tiles, before clipping to the map.
const ASTEROID_RADIUS_X: RangeInclusive<i32> = 4..=8;
const ASTEROID_RADIUS_Y: RangeInclusive<i32> = 4..=8;
// Chance to fill each tile inside a cluster, except its always-filled center.
const ASTEROID_FILL_CHANCE: f64 = 0.7;

pub(super) struct GraveyardBuilder {
    map: Map,
    wreck_sites: Vec<usize>,
}

impl GraveyardBuilder {
    pub(super) fn new() -> Self {
        Self {
            map: Map::new(40, 24),
            wreck_sites: Vec::new(),
        }
    }

    fn build(&mut self, rng: &mut impl RngExt, cluster_count: usize) {
        info!("----- Building new GraveyardBuilder map -----");

        info!(cluster_count,);

        let right = self.map.width as i32 - 1;
        let top = self.map.height as i32 - 1;
        self.map.tiles.fill(MapTileType::Wall);
        apply_room_to_map(&mut self.map, &Rect::new(0, 0, right - 1, top - 1));

        // The inner side columns and bottom row stay clear, connecting the start and exit.
        let columns = 2..right - 1;
        let rows = 2..top;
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
        self.map.tiles[exit] = MapTileType::Wormhole;

        self.place_wrecks(rng, start);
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

        for center in open_tiles.iter().copied().sample(rng, 3) {
            let (center_x, center_y) = self.map.idx_xy(center);
            let wreck_count = rng.random_range(2..=4);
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

        info!(wreck_sites = self.wreck_sites.len());
    }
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
        _chassis: &ShipChassisCatalog,
        _spawn_tables: &SpawnTables,
    ) {
        for &index in &self.wreck_sites {
            let (x, y) = self.map.idx_xy(index);
            spawn_debris(commands, x as i32, y as i32, Inventory::default());
        }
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
    fn graveyards_have_the_requested_clusters_and_a_reachable_exit() {
        let mut builder = GraveyardBuilder::new();
        let mut observed_sectors = HashSet::new();
        for cluster_count in 0..=4 {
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
                    &(2..width - 2),
                    &(2..height - 1),
                );
                assert_eq!(expected_centers.len(), cluster_count);
                let mut selected_sectors = HashSet::new();
                for (x, y) in expected_centers {
                    // The 36 asteroid columns split evenly; the last row spans six tiles.
                    let sector = ((x - 2) / 9, [7, 12, 17].partition_point(|&edge| y >= edge));
                    assert!(selected_sectors.insert(sector));
                    observed_sectors.insert(sector);
                    assert_eq!(map.tiles[map.xy_idx(x, y)], MapTileType::Asteroids);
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
                            assert!((2..map.width - 2).contains(&x));
                            assert!((2..map.height - 1).contains(&y));
                        }
                        MapTileType::Space | MapTileType::Wall => {}
                        other => panic!("unexpected graveyard terrain: {other:?}"),
                    }
                }
                let exit = exit.expect("graveyard has a wormhole");
                assert!(bfs(
                    &(start.x, start.y),
                    |&(x, y)| {
                        [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
                            .into_iter()
                            .filter(|&(x, y)| {
                                (0..width).contains(&x)
                                    && (0..height).contains(&y)
                                    && !map.blocked_tiles[map.xy_idx(x, y)]
                            })
                            .collect::<Vec<_>>()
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
    }
}
