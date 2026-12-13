//! Spawns the player ship from its configured chassis and starting loadout.

use bevy::prelude::*;

use crate::{
    catalog::{
        faction_catalog::PLAYER_FACTION_ID,
        item_catalog::REPAIR_KIT_ID,
        ship_chassis::{ShipChassisCatalog, INITIAL_PLAYER_CHASSIS},
    },
    components::{
        combat::PlayerAutofire,
        common::GameName,
        map::Position,
        rendering::Renderable,
        ships::{Faction, Player, Ship},
        timers::{HealthTimer, ShieldTimer, WaitTimer},
    },
};

/// Spawn the player entity
pub fn init_player(mut commands: Commands, catalog: Res<ShipChassisCatalog>) {
    warn!("---------- Player initialized ----------");
    let (chassis, stats, mut cargo, vision_range) = catalog
        .get(INITIAL_PLAYER_CHASSIS)
        .expect("player chassis validated at startup")
        .spawn_components();
    cargo.credits = 100;

    // Player always spawns with a Repair Kit at the start
    cargo.add(REPAIR_KIT_ID, 2);

    // Simple way to create an entity and return an id directly inside the function.
    let player = commands
        .spawn_empty()
        .insert(Player)
        .insert(PlayerAutofire::default())
        .insert(Ship)
        .insert(Faction(PLAYER_FACTION_ID.to_owned()))
        .insert(Name::new("Player")) // Used by Bevy, can see name in WorldDebugger
        .insert(GameName {
            name: String::from("Enterprise"),
            l_name: None,
        })
        .insert(WaitTimer { turns: 0 })
        .insert(Renderable {
            glyph: '@',
            // fg: Color::WHITE,
            fg: Srgba::hex("#5DE2C5")
                .expect("valid player ship color")
                .into(),
            bg: None,
            render_order: 0,
        })
        .insert(Position { x: 0, y: 0 })
        .insert(HealthTimer { turns: 0 })
        .insert(ShieldTimer::default())
        .insert((chassis, stats, cargo, vision_range))
        .id();

    info!("Player ID: {}", player.index());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::{item_catalog::test_item_catalog, ship_chassis::test_catalog},
        components::{
            inventory::Inventory,
            map::VisionRange,
            ships::{ShipChassis, ShipStats},
        },
    };

    #[test]
    fn fresh_player_uses_configured_chassis_and_starts_with_cargo() {
        let mut app = App::new();
        app.insert_resource(test_catalog(175))
            .add_systems(Startup, init_player);
        app.update();

        let world = app.world_mut();
        let (chassis, stats, cargo, faction, vision_range) = world
            .query_filtered::<
                (&ShipChassis, &ShipStats, &Inventory, &Faction, &VisionRange),
                With<Player>,
            >()
            .single(world)
            .unwrap();
        assert_eq!(faction.0, PLAYER_FACTION_ID);
        assert_eq!(chassis.0, INITIAL_PLAYER_CHASSIS);
        assert_eq!(vision_range.radius, 10);
        assert_eq!(stats.fuel, 41);
        assert_eq!((stats.curr_health, stats.max_health), (14, 14));
        assert_eq!((stats.curr_shields, stats.max_shields), (6, 6));
        let [kit] = cargo.stacks() else {
            panic!("expected one starting stack")
        };
        assert_eq!((kit.item.as_str(), kit.quantity), (REPAIR_KIT_ID, 2));
        assert_eq!(cargo.credits, 100);
        assert_eq!(
            (cargo.used_weight(&test_item_catalog()), cargo.capacity),
            (50, 175)
        );
    }
}
