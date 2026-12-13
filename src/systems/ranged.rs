//! Charges automatic shots and advances projectiles after ships move.

use bevy::prelude::*;

use super::{map::Map, time::GameTime};
use crate::{
    catalog::faction_catalog::FactionCatalog,
    components::{
        combat::{HitKind, PendingHit, PendingHits, Projectile, RangedCharge},
        common::DeleteOnNewLevel,
        map::{Position, VisionRange},
        ships::{Faction, Player, Ship, ShipAi, ShipStats},
    },
    geometry::GridRay,
};

/// Checks each crossed tile for the designated target, ignoring all other occupants and terrain.
pub(crate) fn advance_projectiles(
    mut commands: Commands,
    map: Res<Map>,
    mut hits: ResMut<PendingHits>,
    mut projectiles: Query<(Entity, &mut Position, &mut Projectile), Without<Ship>>,
    ships: Query<(&Position, &ShipStats), With<Ship>>,
) {
    debug!("---------- Projectile Flight running ----------");

    for (entity, mut position, mut projectile) in &mut projectiles {
        let target_position = ships
            .get(projectile.target)
            .ok()
            .filter(|(_, stats)| stats.curr_health > 0)
            .map(|(position, _)| position);

        for _ in 0..projectile.tiles_per_tick.min(projectile.remaining_range) {
            let next = projectile.ray.next_tile(&position);
            if !(0..map.width as i32).contains(&next.x) || !(0..map.height as i32).contains(&next.y)
            {
                projectile.remaining_range = 0;
                break;
            }

            *position = next;
            projectile.remaining_range -= 1;
            if target_position == Some(&*position) {
                hits.push(PendingHit {
                    source: entity,
                    target: projectile.target,
                    kind: HitKind::Ranged,
                    damage: projectile.damage,
                });
                projectile.remaining_range = 0;
                break;
            }
        }

        if projectile.remaining_range == 0 {
            commands.entity(entity).despawn();
        }
    }
}

/// Starts a charge or launches a ready shot at its target's current tile.
pub(crate) fn update_autofire(
    mut commands: Commands,
    time: Res<GameTime>,
    factions: Res<FactionCatalog>,
    shooters: Query<
        (
            Entity,
            &Position,
            &ShipStats,
            &Faction,
            &VisionRange,
            Has<Player>,
            Option<&ShipAi>,
            Option<&RangedCharge>,
        ),
        With<Ship>,
    >,
    targets: Query<(Entity, &Position, &ShipStats, &Faction), With<Ship>>,
) {
    debug!("---------- Autofire running ----------");

    for (shooter, origin, stats, faction, vision, is_player, ai, charge) in &shooters {
        if stats.curr_health <= 0
            || stats.ranged_range == 0
            || (!is_player && ai != Some(&ShipAi::PursueHostiles))
        {
            continue;
        }

        let target_distance = |position, target_stats: &ShipStats, target_faction: &Faction| {
            let distance = origin.step_distance(position);
            (distance > 0
                && distance <= stats.ranged_range
                && target_stats.curr_health > 0
                && vision.contains(origin, position)
                && factions.is_hostile(&faction.0, &target_faction.0))
            .then_some(distance)
        };

        if let Some(charge) = charge {
            if time.tick < charge.ready_tick {
                continue;
            }

            commands.entity(shooter).remove::<RangedCharge>();
            let Ok((target, aim, target_stats, target_faction)) = targets.get(charge.target) else {
                continue;
            };
            if target_distance(aim, target_stats, target_faction).is_none() {
                continue;
            }

            commands.spawn((
                Projectile {
                    target,
                    ray: GridRay::toward(origin, aim),
                    remaining_range: stats.ranged_range,
                    tiles_per_tick: stats.projectile_tiles_per_tick,
                    damage: stats.ranged_dmg,
                },
                origin.clone(),
                DeleteOnNewLevel,
            ));
        } else if let Some((_, target)) = targets
            .iter()
            .filter_map(|(target, position, stats, faction)| {
                target_distance(position, stats, faction).map(|distance| (distance, target))
            })
            .min_by_key(|&(distance, target)| (distance, target.index()))
        {
            commands.entity(shooter).insert(RangedCharge {
                target,
                ready_tick: time.tick.saturating_add(stats.ranged_speed),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::{
            faction_catalog::test_faction_catalog,
            ship_chassis::{test_catalog, INITIAL_PLAYER_CHASSIS},
        },
        components::{map::BlockTile, timers::WaitTimer},
        register_turn_systems,
        systems::{map::MapTileType, terminal::GameLog},
        AppState,
    };

    fn combat_app() -> App {
        let mut app = App::new();
        let mut map = Map::new(12, 6);
        map.tiles.fill(MapTileType::Space);
        app.insert_resource(map)
            .insert_resource(test_faction_catalog())
            .insert_resource(GameTime { tick: 0 })
            .init_resource::<GameLog>()
            .init_resource::<NextState<AppState>>();
        register_turn_systems(&mut app);
        app
    }

    fn spawn_ship(world: &mut World, position: Position, faction: &str) -> Entity {
        let (_, mut stats, _, vision) = test_catalog(1000)
            .get(INITIAL_PLAYER_CHASSIS)
            .unwrap()
            .spawn_components();
        stats.curr_shields = 0;
        stats.ranged_range = 8;
        stats.ranged_speed = 5;
        stats.projectile_tiles_per_tick = 4;
        stats.ranged_dmg = 2;
        world
            .spawn((Ship, position, stats, vision, Faction(faction.to_owned())))
            .id()
    }

    fn combat_tick(app: &mut App, tick: u64) {
        let world = app.world_mut();
        world.resource_mut::<GameTime>().tick = tick;
        world.run_schedule(OnEnter(AppState::RunCombat));
        world.run_schedule(OnEnter(AppState::RunDamage));
    }

    #[test]
    fn autofire_aims_at_launch_and_hits_through_terrain_and_other_ships() {
        let mut app = combat_app();
        let world = app.world_mut();
        let origin = Position { x: 1, y: 1 };
        let shooter = spawn_ship(world, origin.clone(), "player");
        world
            .entity_mut(shooter)
            .insert((Player, WaitTimer { turns: 7 }));
        let target = spawn_ship(world, Position { x: 4, y: 1 }, "pirates");
        world.get_mut::<ShipStats>(target).unwrap().curr_shields = 1;
        let bystander = spawn_ship(world, Position { x: 3, y: 2 }, "neutral");
        world.entity_mut(bystander).insert(BlockTile {});
        let mut map = world.resource_mut::<Map>();
        let asteroid = map.xy_idx(2, 1);
        map.tiles[asteroid] = MapTileType::Asteroids;

        combat_tick(&mut app, 20);
        let charge = app.world().get::<RangedCharge>(shooter).unwrap();
        assert_eq!((charge.target, charge.ready_tick), (target, 25));
        combat_tick(&mut app, 24);
        let world = app.world_mut();
        assert_eq!(world.query::<&Projectile>().iter(world).count(), 0);
        *world.get_mut::<Position>(target).unwrap() = Position { x: 4, y: 2 };

        combat_tick(&mut app, 25);
        let world = app.world_mut();
        let (position, shot) = world
            .query::<(&Position, &Projectile)>()
            .single(world)
            .unwrap();
        assert_eq!(position, &origin);
        assert_eq!(shot.target, target);
        assert_eq!(world.get::<ShipStats>(target).unwrap().curr_shields, 1);
        assert_eq!(world.get::<WaitTimer>(shooter).unwrap().turns, 7);
        world.despawn(shooter);

        combat_tick(&mut app, 26);
        let world = app.world_mut();
        let stats = world.get::<ShipStats>(target).unwrap();
        assert_eq!(stats.curr_shields, 0);
        assert_eq!(stats.curr_health, stats.max_health);
        let stats = world.get::<ShipStats>(bystander).unwrap();
        assert_eq!(stats.curr_health, stats.max_health);
        assert_eq!(world.query::<&Projectile>().iter(world).count(), 0);
    }

    #[test]
    fn a_dodged_shot_continues_to_its_last_tile_and_can_still_hit_there() {
        for returns_to_path in [false, true] {
            let mut app = combat_app();
            let world = app.world_mut();
            let shooter = spawn_ship(world, Position { x: 1, y: 1 }, "pirates");
            world.entity_mut(shooter).insert(ShipAi::PursueHostiles);
            {
                let mut stats = world.get_mut::<ShipStats>(shooter).unwrap();
                stats.ranged_range = 4;
                stats.projectile_tiles_per_tick = 2;
            }
            let target = spawn_ship(world, Position { x: 3, y: 1 }, "player");

            combat_tick(&mut app, 20);
            combat_tick(&mut app, 25);
            app.world_mut().get_mut::<Position>(target).unwrap().y = 2;
            combat_tick(&mut app, 26);

            let world = app.world_mut();
            let (position, shot) = world
                .query::<(&Position, &Projectile)>()
                .single(world)
                .unwrap();
            assert_eq!(position, &Position { x: 3, y: 1 });
            assert_eq!(shot.remaining_range, 2);
            let stats = world.get::<ShipStats>(target).unwrap();
            assert_eq!(stats.curr_health, stats.max_health);

            let target_position = Position {
                x: 5,
                y: if returns_to_path { 1 } else { 2 },
            };
            *world.get_mut::<Position>(target).unwrap() = target_position;
            combat_tick(&mut app, 27);
            let world = app.world_mut();
            let stats = world.get::<ShipStats>(target).unwrap();
            assert_eq!(
                stats.max_health - stats.curr_health,
                if returns_to_path { 2 } else { 0 }
            );
            assert_eq!(world.query::<&Projectile>().iter(world).count(), 0);
        }
    }

    #[test]
    fn an_invalid_target_cancels_the_charge_instead_of_redirecting_it() {
        let mut app = combat_app();
        let world = app.world_mut();
        let shooter = spawn_ship(world, Position { x: 1, y: 1 }, "player");
        world.entity_mut(shooter).insert(Player);
        let locked = spawn_ship(world, Position { x: 3, y: 1 }, "pirates");
        let other = spawn_ship(world, Position { x: 4, y: 1 }, "pirates");

        combat_tick(&mut app, 20);
        assert_eq!(
            app.world().get::<RangedCharge>(shooter).unwrap().target,
            locked
        );
        app.world_mut().get_mut::<Position>(locked).unwrap().x = 10;

        combat_tick(&mut app, 25);
        let world = app.world_mut();
        assert!(world.get::<RangedCharge>(shooter).is_none());
        assert_eq!(world.query::<&Projectile>().iter(world).count(), 0);

        combat_tick(&mut app, 26);
        assert_eq!(
            app.world().get::<RangedCharge>(shooter).unwrap().target,
            other
        );
    }
}
