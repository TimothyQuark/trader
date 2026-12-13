//! Bevy systems for gameplay turns, input, menus, and rendering.

pub mod terminal;

pub mod map;

pub mod player;

pub mod input;

pub mod camera;

pub mod utilities;

pub mod map_indexing;

pub mod time;

pub mod pirate_ai;

pub mod melee;

pub(crate) mod ranged;

pub mod damage_system;

pub mod hover_tooltip;

pub mod regen;

pub mod inventory;

pub mod main_menu;

pub(crate) mod ambush;

#[cfg(test)]
pub(crate) mod test_support;
