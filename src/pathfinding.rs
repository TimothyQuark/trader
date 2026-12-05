//! Unregistered pathfinding stub. Pirate movement calls A* directly in `systems::pirate_ai`.

use pathfinding::prelude::astar;

use crate::components::map::Position;
