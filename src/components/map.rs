//! Entity positions, movement blockers, and neighboring-tile queries.

use bevy::prelude::*;

use crate::systems::map::{Map, MapTileType};

/// Component that states an entity is a blocker. Note that this is not used
/// for map tiles, which are not entities (Map is a resource)
#[derive(Component)]
pub struct BlockTile {}

/// Circular detection range in map tiles.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisionRange {
    pub radius: u32,
}

impl VisionRange {
    /// Includes the boundary of the circle; terrain and occupancy do not affect it.
    pub fn contains(&self, origin: &Position, target: &Position) -> bool {
        let dx = u128::from(origin.x.abs_diff(target.x));
        let dy = u128::from(origin.y.abs_diff(target.y));
        let radius = u128::from(self.radius);
        dx * dx + dy * dy <= radius * radius
    }
}

/// Component that describes xy position on the Map
#[derive(Component, Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

impl Position {
    /// Distance in steps on an open map with eight-direction movement.
    pub fn step_distance(&self, other: &Position) -> u32 {
        self.x.abs_diff(other.x).max(self.y.abs_diff(other.y))
    }

    /// The eight neighboring positions within the map, regardless of occupancy.
    pub fn adjacent_tiles(&self, map: &Map) -> impl Iterator<Item = Position> {
        let &Position { x, y } = self;
        let (width, height) = (map.width as i32, map.height as i32);

        [
            Position { x: x - 1, y: y + 1 },
            Position { x: x, y: y + 1 },
            Position { x: x + 1, y: y + 1 },
            Position { x: x - 1, y: y },
            Position { x: x + 1, y: y },
            Position { x: x - 1, y: y - 1 },
            Position { x: x, y: y - 1 },
            Position { x: x + 1, y: y - 1 },
        ]
        .into_iter()
        .filter(move |p| (0..width).contains(&p.x) && (0..height).contains(&p.y))
    }

    /// All neighboring tiles filtered for a specific MapTileType
    /// Does not check for out of bounds
    pub fn neighbors(&self, map: &Map, maptile: MapTileType) -> Vec<Position> {
        let &Position { x, y } = self;
        let list = vec![
            Position { x: x - 1, y: y + 1 },
            Position { x: x, y: y + 1 },
            Position { x: x + 1, y: y + 1 },
            Position { x: x - 1, y: y },
            Position { x: x + 1, y: y },
            Position { x: x - 1, y: y - 1 },
            Position { x: x, y: y - 1 },
            Position { x: x + 1, y: y + 1 },
        ]
        .into_iter()
        .filter(|p| map.tiles[map.xy_idx(p.x, p.y)] == maptile)
        .collect();
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vision_range_is_an_inclusive_circle() {
        let origin = Position { x: 10, y: 10 };
        let range = VisionRange { radius: 5 };

        assert!(range.contains(&origin, &origin));
        assert!(range.contains(&origin, &Position { x: 15, y: 10 }));
        assert!(range.contains(&origin, &Position { x: 7, y: 14 }));
        assert!(!range.contains(&origin, &Position { x: 14, y: 14 }));
        assert!(!range.contains(&origin, &Position { x: 16, y: 10 }));
        assert!(!VisionRange { radius: 0 }.contains(&origin, &Position { x: 11, y: 10 }));
    }
}
