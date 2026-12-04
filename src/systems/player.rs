use bevy::prelude::*;

use crate::components::{
    common::GameName,
    inventory::{Inventory, ItemKind},
    map::Position,
    rendering::Renderable,
    ships::{Player, Ship, ShipStats},
    timers::{HealthTimer, WaitTimer},
};

/// Spawn the player entity
pub fn init_player(mut commands: Commands) {
    println!("Player initialized");
    let mut cargo = Inventory::default();

    // Player always spawns with a Repair Kit at the start
    cargo.add(ItemKind::RepairKit, 2);

    // Simple way to create an entity and return an id directly inside the function.
    let _player = commands
        .spawn_empty()
        .insert(Player)
        .insert(Ship)
        .insert(Name::new("Player")) // Used by Bevy, can see name in WorldDebugger
        .insert(GameName {
            name: String::from("Enterprise"),
            l_name: None,
        })
        .insert(WaitTimer { turns: 0 })
        .insert(Renderable {
            glyph: '@',
            fg: Color::WHITE,
            bg: None,
            render_order: 0,
        })
        .insert(Position { x: 0, y: 0 })
        .insert(ShipStats {
            fuel: 100,
            speed: 2,
            storage: 1000,
            max_health: 10,
            curr_health: 10,
            health_regen: 10,
            armor: 0,
            max_shields: 5,
            curr_shields: 5,
            shield_regen: 1,
            melee_speed: 2,
            melee_dmg: 4,
            ranged_speed: 5,
            ranged_dmg: 1,
        })
        .insert(HealthTimer { turns: 0 })
        .insert(cargo)
        .id();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_fresh_player_inventory() {
        let mut app = App::new();
        app.add_systems(Startup, init_player);
        app.update();

        let world = app.world_mut();
        let (cargo, stats) = world
            .query_filtered::<(&Inventory, &ShipStats), With<Player>>()
            .single(world)
            .unwrap();
        let [kit] = cargo.stacks() else {
            panic!("expected one starting stack")
        };
        assert_eq!((kit.kind, kit.quantity), (ItemKind::RepairKit, 2));
        assert_eq!((cargo.used_weight(), stats.storage), (50, 1000));
    }
}
