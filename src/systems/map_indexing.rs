//! Rebuilds the tile-to-entity index and movement blockers from entity positions.
//! This system should be called whenever an entity moves, is created, or is destroyed. It should also be called when the map changes.

use bevy::prelude::*;

use super::map::Map;
use crate::components::{
    combat::Projectile,
    map::{BlockTile, Position},
};

/// Refreshes tile occupancy and blockers at turn phase boundaries.
pub fn map_indexing(
    mut map: ResMut<Map>,
    mut query: Query<(Entity, &Position, Option<&BlockTile>), Without<Projectile>>,
) {
    debug!("---------- Map indexing running ----------");

    // Update which tiles are blocked (based on map tiles and entities)
    // populate_blocked will reset blocked_tiles to only consider map tiles
    map.populate_blocked();
    map.clear_content_index();

    for (entity, position, blocker) in query.iter_mut() {
        // println!("id: {}, position: {},{}", entity.id(), position.x, position.y);
        let idx = map.xy_idx(position.x, position.y);

        // If Entity blocks, update blocking list
        if let Some(_) = blocker {
            map.blocked_tiles[idx] = true;
        }

        // Add entity to the relevant map index
        map.tile_content[idx].push(entity);
    }

    // TODO: In the future this system might be called whenever the map is dirty after leaving a system, or after a ship moves. Currently it is explicitly called in scheduling chains in main.rs.
}
