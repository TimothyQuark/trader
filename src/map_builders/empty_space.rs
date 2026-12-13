//! Generates star systems with orbiting bodies, a player start, and a wormhole exit.

use std::f64::consts::TAU;

use bevy::prelude::*;
use rand::{
    distr::weighted::WeightedIndex, prelude::*, rngs::StdRng, seq::IteratorRandom, RngExt,
    SeedableRng,
};

use super::{common::apply_room_to_map, MapBuilder};
use crate::{
    catalog::{
        item_catalog::ItemCatalog,
        ship_chassis::ShipChassisCatalog,
        spawn::{SpawnCatalog, EMPTY_SPACE_TABLE},
    },
    components::map::Position,
    geometry::Rect,
    spawner::spawn_room,
    systems::map::{Map, MapTileType},
};

const STAR_ORBIT_RADIUS: i32 = 2; // Distance stars orbit from map center
const INNER_PLANET_GAP: i32 = 3; // Min. Distance betwen star orbit and inner planets

/// Open space level, with a chance to spawn asteroids and pirates
/// Player always spawns bottom left, keep this map very generic
pub struct EmptySpaceBuilder {
    map: Map,
    starting_position: Position,
    depth: i32,
    room: Rect,
}

impl MapBuilder for EmptySpaceBuilder {
    fn get_map(&self) -> Map {
        self.map.clone()
    }

    fn get_starting_position(&self) -> Position {
        self.starting_position.clone()
    }

    fn build_map(&mut self) {
        // Star systems have a chance to be binary/ternary
        let mut rng = StdRng::from_rng(&mut rand::rng());
        let star_count = star_count_for_roll(rng.random_range(0..1000));

        info!(star_count);

        self.build(&mut rng, star_count);
    }

    fn spawn_entities(
        &mut self,
        commands: &mut Commands,
        _items: &ItemCatalog,
        chassis: &ShipChassisCatalog,
        spawn_tables: &SpawnCatalog,
    ) {
        spawn_room(
            commands,
            &self.room,
            &self.map,
            self.depth,
            EMPTY_SPACE_TABLE,
            spawn_tables,
            chassis,
        );
    }
}

impl EmptySpaceBuilder {
    pub(super) fn new(new_depth: i32, width: u32, height: u32) -> Self {
        EmptySpaceBuilder {
            map: Map::new(width, height),
            starting_position: Position { x: 0, y: 0 },
            depth: new_depth,
            room: Rect::new(0, 0, 1, 1),
        }
    }

    /// Lays out the terrain for a given star count and chooses the start and exit tiles.
    fn build(&mut self, rng: &mut StdRng, star_count: usize) {
        info!("---------- Building new EmptySpaceBuilder map ----------");

        // Create edge of map (explicit so player knows)
        self.room = Rect::new(1, 1, self.map.width as i32 - 4, self.map.height as i32 - 4);
        apply_room_to_map(&mut self.map, &self.room);

        let center = Position {
            x: self.map.width as i32 / 2,
            y: self.map.height as i32 / 2,
        };
        let star_radius = if star_count == 1 {
            0
        } else {
            STAR_ORBIT_RADIUS
        };
        let orientation = rng.random_range(0.0..TAU);
        for star in 0..star_count {
            let angle = orientation + TAU * star as f64 / star_count as f64;
            let position = orbit_position(&center, star_radius, angle);
            let index = self.map.xy_idx(position.x, position.y);
            self.map.tiles[index] = MapTileType::Star(rng.random_range(3000..=10_000));
        }

        self.place_planets_and_moons(rng, &center, star_radius + INNER_PLANET_GAP);

        // Spawn 1-40 asteroids (50% chance of no asteroids at all, 40% of light, 10% of heavy)
        match rng.random_bool(0.5) {
            true => {
                let num_asteroids = if rng.random_bool(0.8) {
                    rng.random_range(1..=5) // Light asteroids
                } else {
                    rng.random_range(20..=40) // Heavy asteroids
                };

                debug!("Number of asteroids spawned> {}", num_asteroids);

                for _ in 0..num_asteroids {
                    let mut tries = 0; // Try to place asteroid through brute force
                    'outer: while tries < 500 {
                        let asteroid_idx = rng.random_range(0..self.map.total_tiles());
                        let candidate = self.map.tiles[asteroid_idx as usize];
                        if candidate == MapTileType::Space {
                            self.map.tiles[asteroid_idx as usize] = MapTileType::Asteroids;
                            break 'outer;
                        } else {
                            tries += 1;
                        }
                    }
                }
            }
            false => {
                // no asteroids
            }
        }

        // Reserve the first free tile for the player, then pick the exit from the rest.
        let mut free_tiles = self
            .map
            .tiles
            .iter()
            .enumerate()
            .filter_map(|(index, tile)| (*tile == MapTileType::Space).then_some(index));
        let start = free_tiles.next().expect("map has space for the player");
        let exit = free_tiles
            .choose(rng)
            .expect("map has space for the wormhole");
        let (x, y) = self.map.idx_xy(start);
        self.starting_position = Position {
            x: x as i32,
            y: y as i32,
        };
        self.map.tiles[exit] = MapTileType::Wormhole;
    }

    /// Places planets around the system center and moons on neighboring free tiles.
    fn place_planets_and_moons(&mut self, rng: &mut StdRng, center: &Position, min_radius: i32) {
        let num_planets = rng.random_range(0..=10);
        let max_radius = center.x.min(center.y) - 2;
        let radii = (min_radius..max_radius).sample(rng, num_planets);
        let mut planets = Vec::with_capacity(radii.len());

        for radius in radii {
            // Rounding adjacent orbits to the tile grid can put them on the same tile.
            for _ in 0..16 {
                let position = orbit_position(center, radius, rng.random_range(0.0..TAU));
                if !(self.room.x1 + 1..=self.room.x2).contains(&position.x)
                    || !(self.room.y1 + 1..=self.room.y2).contains(&position.y)
                {
                    continue;
                }
                let index = self.map.xy_idx(position.x, position.y);
                if self.map.tiles[index] == MapTileType::Space {
                    self.map.tiles[index] = MapTileType::Planet;
                    planets.push(position);
                    break;
                }
            }
        }

        // Place moons after all planets so a later orbit cannot overwrite a moon.
        let moon_distribution = WeightedIndex::new([6, 3, 1]).unwrap();
        for planet in planets {
            let num_moons = moon_distribution.sample(rng);
            for _ in 0..num_moons {
                let neighbors = planet.neighbors(&self.map, MapTileType::Space);
                let Some(neighbor) = neighbors.iter().choose(rng) else {
                    break;
                };
                let index = self.map.xy_idx(neighbor.x, neighbor.y);
                self.map.tiles[index] = MapTileType::Moon;
            }
        }
    }
}

fn star_count_for_roll(roll: usize) -> usize {
    // 0.1% for ternary, 1% chance for binary, else single star system
    match roll {
        0 => 3,
        1..=10 => 2,
        _ => 1,
    }
}

fn orbit_position(center: &Position, radius: i32, angle: f64) -> Position {
    let (sin, cos) = angle.sin_cos();
    Position {
        x: center.x + (radius as f64 * cos).round() as i32,
        y: center.y + (radius as f64 * sin).round() as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_count_roll_has_exact_odds() {
        // Explicit check for star count probabilities
        let mut outcomes = [0; 3];
        for roll in 0..1000 {
            outcomes[star_count_for_roll(roll) - 1] += 1;
        }

        // Sum to 100%
        // 3 stars: 0.1%
        // 2 stars: 1%
        // 1 star : 98.9%
        assert_eq!(outcomes, [989, 10, 1]);
    }

    #[test]
    fn generated_systems_keep_stars_and_planets_around_the_map_center() {
        for star_count in 1..=3 {
            for seed in 0..32 {
                let mut builder = EmptySpaceBuilder::new(1, 80, 40);
                let mut rng = StdRng::seed_from_u64(seed);
                builder.build(&mut rng, star_count);
                let map = builder.get_map();
                let center_x = map.width as i32 / 2;
                let center_y = map.height as i32 / 2;
                let mut star_offsets = Vec::new();
                let mut wormholes = 0;

                for (index, tile) in map.tiles.iter().enumerate() {
                    let (x, y) = map.idx_xy(index);
                    let offset = (x as i32 - center_x, y as i32 - center_y);
                    match tile {
                        MapTileType::Star(temperature) => {
                            assert!((3000..=10_000).contains(temperature));
                            star_offsets.push(offset);
                        }
                        MapTileType::Planet => {
                            let distance_squared = offset.0.pow(2) + offset.1.pow(2);
                            assert!(distance_squared >= (INNER_PLANET_GAP - 1).pow(2));
                            if star_count > 1 {
                                assert!(distance_squared > (STAR_ORBIT_RADIUS + 1).pow(2));
                            }
                        }
                        MapTileType::Wormhole => wormholes += 1,
                        _ => {}
                    }
                }

                assert_eq!(star_offsets.len(), star_count);
                match star_offsets.as_slice() {
                    [star] => assert_eq!(*star, (0, 0)),
                    [a, b] => assert_eq!(*a, (-b.0, -b.1)),
                    [a, b, c] => {
                        assert_ne!((b.0 - a.0) * (c.1 - a.1), (b.1 - a.1) * (c.0 - a.0));
                        // Rounding three vertices to tiles can shift their average slightly.
                        assert!((a.0 + b.0 + c.0).abs() <= 1);
                        assert!((a.1 + b.1 + c.1).abs() <= 1);
                    }
                    _ => unreachable!(),
                }
                assert_eq!(wormholes, 1);
                let start = builder.get_starting_position();
                assert_eq!(map.tiles[map.xy_idx(start.x, start.y)], MapTileType::Space);
            }
        }
    }
}
