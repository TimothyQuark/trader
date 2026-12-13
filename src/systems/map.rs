//! Stores level terrain, visibility, entity occupancy, and baked starlight.

use bevy::prelude::*;
use rand::{rngs::StdRng, RngExt, SeedableRng};

use crate::components::{
    map::{Position, VisionRange},
    ships::Player,
};

// Starlight constants
const STAR_LIGHT_MIN_RADIUS: f32 = 10.0; // In map tiles
const STAR_LIGHT_MAX_RADIUS: f32 = 16.0;
const STAR_LIGHT_FALLOFF: f32 = 5.0; // Higher values fade more quickly
const STAR_LIGHT_INTENSITY: f32 = 0.12; // Peak contribution in linear RGB

/// Terrain type stored at a map tile.
#[derive(PartialEq, Copy, Clone, Debug)]
pub enum MapTileType {
    Placeholder, // Should never be rendered unless there are problems
    Wall,        // Defines edge of map. Blocker
    Space,       // Empty space. Non blocker
    Wormhole,    // Basically stairs, used to travel to new maps. Non blocker
    Planet,      // Planet entity. Non blocker
    Star(u32),   // Star with a temperature in Kelvin. Blocker
    Moon,        // Moons orbit planets. Non blocker
    Asteroids,   // Space debris. Blocker
}

impl MapTileType {
    pub(crate) fn blocks_movement(self) -> bool {
        match self {
            Self::Placeholder | Self::Wall | Self::Star(_) | Self::Asteroids => true,
            Self::Space | Self::Wormhole | Self::Planet | Self::Moon => false,
        }
    }
}

/// The current level's terrain and per-tile data, stored in row-major order.
#[derive(Clone, Resource)]
pub struct Map {
    pub tiles: Vec<MapTileType>,
    pub width: u32,
    pub height: u32,
    /// Tiles the player has seen at least once on this level.
    pub revealed_tiles: Vec<bool>,
    /// Tiles currently within the player's vision range.
    pub visible_tiles: Vec<bool>,
    pub blocked_tiles: Vec<bool>,
    starlight: Vec<Vec3>, // Baked linear RGB indexed like tiles

    // Each tile has a vec of entities that are ontop of it (can stack non ship entities)
    pub tile_content: Vec<Vec<Entity>>,
}

impl Default for Map {
    /// Creates a 40-by-24 placeholder map for startup.
    fn default() -> Self {
        warn!("Default map initialized (still need to add as a resource)");
        let width: u32 = 40;
        let height: u32 = 24;

        // Placeholder tiles so it is obvious this should not be used
        Self {
            tiles: vec![MapTileType::Placeholder; (width * height) as usize],
            width,
            height,
            revealed_tiles: vec![false; (width * height) as usize],
            visible_tiles: vec![false; (width * height) as usize],
            blocked_tiles: vec![true; (width * height) as usize],
            starlight: vec![Vec3::ZERO; (width * height) as usize],
            tile_content: vec![Vec::new(); (width * height) as usize],
        }
    }
}

impl Map {
    /// Create a new map consisting of only Wall tiles (and then carve out playing area)
    pub fn new(width: u32, height: u32) -> Map {
        let map = Map {
            tiles: vec![MapTileType::Wall; (width * height) as usize],
            width,
            height,
            revealed_tiles: vec![false; (width * height) as usize],
            visible_tiles: vec![false; (width * height) as usize],
            blocked_tiles: vec![true; (width * height) as usize],
            starlight: vec![Vec3::ZERO; (width * height) as usize],
            tile_content: vec![Vec::new(); (width * height) as usize],
        };
        warn!("New Map created with dimensions {}x{}", width, height);

        map
    }

    /// Total number of tiles in map
    pub fn total_tiles(&self) -> u32 {
        // TODO: Replace all manual calculations in my code with this function
        return self.width * self.height;
    }

    /// Converts in-bounds map coordinates to a tile index without checking bounds.
    pub fn xy_idx(&self, x: i32, y: i32) -> usize {
        ((y * self.width as i32) + x) as usize
    }

    /// Converts index in tile vec to XY coordinate
    /// returns (x,y)
    pub fn idx_xy(&self, idx: usize) -> (u32, u32) {
        let x = idx as u32 % self.width;
        let y = (idx as u32 - x) / self.width;
        // let y = idx / self.width;

        (x, y)
    }

    /// Bakes the combined light from all stars after terrain placement is complete.
    /// Note: the rendering of the tiles also needs to be updated in terminal.rs
    pub fn bake_starlight(&mut self) {
        let mut rng = StdRng::from_rng(&mut rand::rng());

        self.starlight.fill(Vec3::ZERO);
        for (star_idx, tile) in self.tiles.iter().enumerate() {
            let MapTileType::Star(temperature) = *tile else {
                continue;
            };
            let tint = star_light_tint(temperature);
            let (star_x, star_y) = self.idx_xy(star_idx);

            // Slight variation in radius is interesting
            // Alternative: add some rng to calculation of remaining in below loop for 'jaggedness'
            let radius = rng.random_range(STAR_LIGHT_MIN_RADIUS..=STAR_LIGHT_MAX_RADIUS);

            for (idx, tile) in self.tiles.iter().enumerate() {
                if !matches!(
                    tile,
                    MapTileType::Space
                        | MapTileType::Planet
                        | MapTileType::Star(_)
                        | MapTileType::Moon
                        | MapTileType::Asteroids
                ) {
                    continue;
                }
                let (x, y) = self.idx_xy(idx);
                let distance = (x.abs_diff(star_x) as f32).hypot(y.abs_diff(star_y) as f32);
                let remaining = (1.0 - distance / radius).max(0.0);
                let strength = STAR_LIGHT_INTENSITY * remaining.powf(STAR_LIGHT_FALLOFF);
                self.starlight[idx] += tint * strength;
            }
        }

        for light in &mut self.starlight {
            *light = light.min(Vec3::ONE);
        }
    }

    /// Returns the baked light color at a tile index.
    pub fn starlight_color(&self, idx: usize) -> Color {
        let light = self.starlight[idx];
        Color::linear_rgb(light.x, light.y, light.z)
    }

    /// Resets the blocked-tile flags from terrain alone; map indexing adds entity blockers.
    pub fn populate_blocked(&mut self) {
        for (blocked, tile) in self.blocked_tiles.iter_mut().zip(&self.tiles) {
            *blocked = tile.blocks_movement();
        }
    }

    /// Clear the tile_content list, which holds references to which entities
    /// are on top of every map tile
    pub fn clear_content_index(&mut self) {
        for content in self.tile_content.iter_mut() {
            content.clear();
        }
    }
}

/// Interpolate a stylized linear RGB palette from red through yellow to blue as temperature rises.
fn star_light_tint(temperature: u32) -> Vec3 {
    const RED_KELVIN: f32 = 3000.0;
    const YELLOW_KELVIN: f32 = 5800.0;
    const BLUE_KELVIN: f32 = 10_000.0;

    let temperature = temperature as f32;
    let red = Vec3::new(1.0, 0.23, 0.055);
    let yellow = Vec3::new(1.0, 0.77, 0.32);
    let blue = Vec3::new(0.36, 0.62, 1.0);

    if temperature <= YELLOW_KELVIN {
        let fraction = (temperature - RED_KELVIN) / (YELLOW_KELVIN - RED_KELVIN);
        red.lerp(yellow, fraction.max(0.0))
    } else {
        let fraction = (temperature - YELLOW_KELVIN) / (BLUE_KELVIN - YELLOW_KELVIN);
        yellow.lerp(blue, fraction.min(1.0))
    }
}

/// System that initializes a default map on app start
pub fn init_map(mut commands: Commands) {
    let map = Map::default();
    commands.insert_resource(map);
}

/// Refreshes current sight and remembers newly seen terrain for this level.
pub fn update_player_visibility(
    mut map: ResMut<Map>,
    player: Query<(&Position, &VisionRange), With<Player>>,
) {
    debug!("---------- Updating player visibility ----------");
    let Ok((origin, range)) = player.single() else {
        map.visible_tiles.fill(false);
        return;
    };

    for idx in 0..map.tiles.len() {
        let (x, y) = map.idx_xy(idx);
        let tile = Position {
            x: x as i32,
            y: y as i32,
        };
        let visible = range.contains(origin, &tile);
        map.visible_tiles[idx] = visible;
        map.revealed_tiles[idx] |= visible;
    }
}

/// Determines the correct wall glyph to be used for a wall tile,
/// based on which neighboring wall tiles the player has discovered.
pub fn wall_glyph(map: &Map, x: i32, y: i32) -> u8 {
    // Walls on edge of map will default to basic wall, because their neighbors
    // are out of bounds of map_tiles vec. That's why my map looks so boring
    if x < 1 || x > map.width as i32 - 2 || y < 1 || y > map.height as i32 - 2 {
        return 35;
    }

    let mut mask: u8 = 0;
    let is_known_wall = |x, y| {
        let idx = map.xy_idx(x, y);
        map.revealed_tiles[idx] && map.tiles[idx] == MapTileType::Wall
    };

    if is_known_wall(x, y - 1) {
        mask += 1;
    }
    if is_known_wall(x, y + 1) {
        mask += 2;
    }
    if is_known_wall(x - 1, y) {
        mask += 4;
    }
    if is_known_wall(x + 1, y) {
        mask += 8;
    }

    // The code from bracket tutorial has errors in the code, have fixed them
    match mask {
        0 => 9,    // Pillar because we can't see neighbors
        1 => 186,  // Wall only to the north
        2 => 186,  // Wall only to the south
        3 => 186,  // Wall to the north and south
        4 => 205,  // Wall only to the west
        5 => 187,  // Wall to the north and west
        6 => 188,  // Wall to the south and west
        7 => 185,  // Wall to the north, south and west
        8 => 205,  // Wall only to the east
        9 => 201,  // Wall to the north and east
        10 => 200, // Wall to the south and east
        11 => 204, // Wall to the north, south and east
        12 => 205, // Wall to the east and west
        13 => 203, // Wall to the east, west, and south
        14 => 202, // Wall to the east, west, and north
        15 => 206, // ╬ Wall on all sides
        _ => 0,    // We missed one?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_visibility_tracks_current_sight_and_memory_per_map() {
        let mut map = Map::new(6, 3);
        map.tiles.fill(MapTileType::Space);
        let wall = map.xy_idx(1, 0);
        map.tiles[wall] = MapTileType::Wall;
        map.populate_blocked();

        let mut app = App::new();
        app.insert_resource(map)
            .add_systems(Update, update_player_visibility);
        let origin = Position { x: 0, y: 0 };
        let player = app
            .world_mut()
            .spawn((Player, origin.clone(), VisionRange { radius: 2 }))
            .id();

        app.update();
        let map = app.world().resource::<Map>();
        let behind_wall = map.xy_idx(2, 0);
        let outside_circle = map.xy_idx(2, 1);
        assert_eq!(map.visible_tiles.iter().filter(|&&tile| tile).count(), 6);
        assert!(map.visible_tiles[behind_wall]);
        assert!(!map.visible_tiles[outside_circle]);
        assert_eq!(map.revealed_tiles, map.visible_tiles);

        *app.world_mut().get_mut::<Position>(player).unwrap() = Position { x: 5, y: 0 };
        app.update();
        let map = app.world().resource::<Map>();
        assert!(!map.visible_tiles[behind_wall]);
        assert!(map.revealed_tiles[behind_wall]);
        assert!(!map.revealed_tiles[outside_circle]);

        *app.world_mut().get_mut::<Position>(player).unwrap() = origin;
        app.update();
        assert!(app.world().resource::<Map>().visible_tiles[behind_wall]);

        app.world_mut().insert_resource(Map::new(6, 3));
        let map = app.world().resource::<Map>();
        assert!(map.visible_tiles.iter().all(|&tile| !tile));
        assert!(map.revealed_tiles.iter().all(|&tile| !tile));
    }

    #[test]
    fn starlight_lights_terrain_and_fades_to_black() {
        let max_radius = STAR_LIGHT_MAX_RADIUS.ceil() as usize;
        let mut map = Map::new(max_radius as u32 + 2, 1);
        map.tiles.fill(MapTileType::Space);
        map.tiles[0] = MapTileType::Star(5800);
        map.tiles[2] = MapTileType::Asteroids;
        map.tiles[4] = MapTileType::Planet;
        map.tiles[5] = MapTileType::Wall;
        map.bake_starlight();

        // Check star tile itself correct tint
        assert_eq!(
            map.starlight[0],
            star_light_tint(5800) * STAR_LIGHT_INTENSITY
        );

        // Check light fades with distance
        assert!(map.starlight[0].x > map.starlight[1].x);
        assert!(map.starlight[1].x > map.starlight[2].x);
        assert!(map.starlight[2].x > map.starlight[3].x);
        assert!(map.starlight[3].x > map.starlight[4].x);
        assert!(map.starlight[4].x > 0.0);

        // Check past max_radius no light
        for idx in [5, max_radius, max_radius + 1] {
            assert_eq!(map.starlight_color(idx), Color::BLACK);
        }

        // Delete star and check new bake all black
        map.tiles[0] = MapTileType::Space;
        map.bake_starlight();
        assert_eq!(map.starlight_color(1), Color::BLACK);
        assert_eq!(map.starlight_color(4), Color::BLACK);
    }

    #[test]
    fn overlapping_stars_add_their_temperature_tints_in_linear_rgb() {
        // The midpoint sees both stars at distance 8. Each edge sees only its nearer
        // star at that same distance, so all samples share a single bake's random radii.
        let mut map = Map::new(33, 1);
        map.tiles.fill(MapTileType::Space);
        map.tiles[8] = MapTileType::Star(3000);
        map.tiles[24] = MapTileType::Star(10_000);
        map.bake_starlight();

        let warm = map.starlight[0];
        let cool = map.starlight[32];
        assert!(warm.x > warm.z);
        assert!(cool.z > cool.x);
        assert_eq!(map.starlight[16], warm + cool);
    }
}
