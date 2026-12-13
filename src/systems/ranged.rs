//! Charges automatic shots and advances projectiles after ships move.

use std::{mem, time::Duration};

use bevy::{prelude::*, time::Real};

use super::{map::Map, time::GameTime};
use crate::{
    catalog::faction_catalog::{FactionCatalog, PLAYER_FACTION_ID},
    components::{
        combat::{HitKind, PendingHit, PendingHits, PlayerAutofire, Projectile, RangedCharge},
        common::{DeleteOnNewLevel, GameName},
        map::{Position, VisionRange},
        rendering::{MuzzleFlash, ProjectileTrail, TargetHighlight},
        ships::{Faction, Player, Ship, ShipAi, ShipStats},
    },
    geometry::GridRay,
};

const TARGET_HIGHLIGHT_DURATION: Duration = Duration::from_secs(3);
const PLAYER_SHOT_COLOR: LinearRgba = LinearRgba::rgb(0.13, 0.55, 1.0);
const HOSTILE_SHOT_COLOR: LinearRgba = LinearRgba::rgb(1.0, 0.50, 0.07);

type Targets<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Position,
        &'static ShipStats,
        &'static Faction,
    ),
    With<Ship>,
>;

struct Targeting<'a> {
    origin: &'a Position,
    faction: &'a Faction,
    vision: &'a VisionRange,
    weapon_range: u32,
    factions: &'a FactionCatalog,
}

impl Targeting<'_> {
    fn distance(&self, position: &Position, stats: &ShipStats, faction: &Faction) -> Option<u32> {
        let distance = self.origin.step_distance(position);
        (distance > 0
            && distance <= self.weapon_range
            && stats.curr_health > 0
            && self.vision.contains(self.origin, position)
            && self.factions.is_hostile(&self.faction.0, &faction.0))
        .then_some(distance)
    }

    fn eligible<'a>(&'a self, targets: &'a Targets) -> impl Iterator<Item = (u32, Entity)> + 'a {
        targets
            .iter()
            .filter_map(|(target, position, stats, faction)| {
                self.distance(position, stats, faction)
                    .map(|distance| (distance, target))
            })
    }
}

/// Changes player weapon settings without advancing the turn.
pub(crate) fn autofire_input(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    factions: Res<FactionCatalog>,
    player: Single<
        (
            Entity,
            &Position,
            &ShipStats,
            &Faction,
            &VisionRange,
            &mut PlayerAutofire,
        ),
        With<Player>,
    >,
    targets: Targets,
) {
    let toggle = keys.just_pressed(KeyCode::KeyF);
    let cycle = keys.just_pressed(KeyCode::KeyX);
    if !toggle && !cycle {
        return;
    }
    debug!("---------- Autofire Input running ----------");

    let (player, origin, stats, faction, vision, mut autofire) = player.into_inner();
    if stats.ranged_range == 0 {
        return;
    }

    if toggle {
        autofire.enabled = !autofire.enabled;
        if !autofire.enabled {
            autofire.last_target = None;
            commands
                .entity(player)
                .remove::<(RangedCharge, TargetHighlight)>();
        }
    }

    if cycle {
        let targeting = Targeting {
            origin,
            faction,
            vision,
            weapon_range: stats.ranged_range,
            factions: &factions,
        };
        let mut eligible: Vec<_> = targeting.eligible(&targets).collect();
        eligible.sort_unstable_by_key(|&(distance, target)| (distance, target.index()));
        let next = eligible
            .iter()
            .position(|&(_, target)| Some(target) == autofire.priority)
            .map_or(0, |index| index + 1);
        autofire.priority = eligible.get(next).map(|&(_, target)| target);
    }
}

/// Checks the current and crossed tiles for the designated target, ignoring other occupants and terrain.
pub(crate) fn advance_projectiles(
    mut commands: Commands,
    map: Res<Map>,
    real_time: Res<Time<Real>>,
    mut hits: ResMut<PendingHits>,
    mut projectiles: Query<
        (
            Entity,
            &mut Position,
            &mut Projectile,
            Option<&mut ProjectileTrail>,
        ),
        Without<Ship>,
    >,
    ships: Query<(&Position, &ShipStats), With<Ship>>,
) {
    debug!("---------- Projectile Flight running ----------");

    for (entity, mut position, mut projectile, mut trail) in &mut projectiles {
        let target_position = ships
            .get(projectile.target)
            .ok()
            .filter(|(_, stats)| stats.curr_health > 0)
            .map(|(position, _)| position);

        let steps = projectile.tiles_per_tick.min(projectile.remaining_range);
        for step in 0..=steps {
            // The target may have moved onto the projectile's current tile before flight runs.
            if target_position == Some(&*position) {
                hits.push(PendingHit {
                    source: entity,
                    target: projectile.target,
                    attacker_name: mem::take(&mut projectile.shooter_name),
                    kind: HitKind::Ranged,
                    damage: projectile.damage,
                });
                projectile.remaining_range = 0;
                break;
            }
            if step == steps {
                break;
            }

            let next = projectile.ray.next_tile(&position);
            if !(0..map.width as i32).contains(&next.x) || !(0..map.height as i32).contains(&next.y)
            {
                projectile.remaining_range = 0;
                break;
            }

            if let Some(trail) = trail.as_mut() {
                trail.record(position.clone());
            }
            *position = next;
            projectile.remaining_range -= 1;
        }

        if projectile.remaining_range == 0 {
            if let Some(mut trail) = trail.filter(|trail| !trail.tiles.is_empty()) {
                // Leave a visual afterglow even if the projectile hit on its first flight tick.
                trail.fade_started_at = Some(real_time.elapsed());
                commands.entity(entity).remove::<(Projectile, Position)>();
            } else {
                commands.entity(entity).despawn();
            }
        }
    }
}

/// Starts a charge or launches a ready shot at its target's current tile.
pub(crate) fn update_autofire(
    mut commands: Commands,
    time: Res<GameTime>,
    real_time: Res<Time<Real>>,
    factions: Res<FactionCatalog>,
    mut shooters: Query<
        (
            Entity,
            &Position,
            &ShipStats,
            &Faction,
            Option<&GameName>,
            &VisionRange,
            Has<Player>,
            Option<&ShipAi>,
            Option<&RangedCharge>,
            Option<&mut PlayerAutofire>,
        ),
        With<Ship>,
    >,
    targets: Targets,
    player_faction: Query<&Faction, With<Player>>,
) {
    debug!("---------- Autofire running ----------");

    let player_faction = player_faction
        .single()
        .map_or(PLAYER_FACTION_ID, |faction| faction.0.as_str());

    for (shooter, origin, stats, faction, name, vision, is_player, ai, charge, autofire) in
        &mut shooters
    {
        if stats.curr_health <= 0
            || stats.ranged_range == 0
            || (!is_player && ai != Some(&ShipAi::PursueHostiles))
            || autofire.as_ref().is_some_and(|autofire| !autofire.enabled)
        {
            continue;
        }

        let targeting = Targeting {
            origin,
            faction,
            vision,
            weapon_range: stats.ranged_range,
            factions: &factions,
        };

        if let Some(charge) = charge {
            if time.tick < charge.ready_tick {
                continue;
            }

            commands.entity(shooter).remove::<RangedCharge>();
            let Ok((target, aim, target_stats, target_faction)) = targets.get(charge.target) else {
                continue;
            };
            if targeting
                .distance(aim, target_stats, target_faction)
                .is_none()
            {
                continue;
            }

            let color = if is_player {
                PLAYER_SHOT_COLOR
            } else if factions.is_hostile(player_faction, &faction.0) {
                HOSTILE_SHOT_COLOR
            } else {
                LinearRgba::WHITE
            };
            commands.spawn((
                Projectile {
                    target,
                    shooter_name: name.map_or_else(
                        || format!("Ship {}", shooter.index()),
                        |name| name.name.clone(),
                    ),
                    ray: GridRay::toward(origin, aim),
                    remaining_range: stats.ranged_range,
                    tiles_per_tick: stats.projectile_tiles_per_tick,
                    damage: stats.ranged_dmg,
                },
                ProjectileTrail::new(color, origin, aim),
                origin.clone(),
                DeleteOnNewLevel,
            ));
            commands.spawn((
                MuzzleFlash {
                    position: origin.clone(),
                    color,
                    started_at: real_time.elapsed(),
                },
                DeleteOnNewLevel,
            ));
        } else {
            let priority = autofire.as_ref().and_then(|autofire| autofire.priority);
            let eligible = targeting.eligible(&targets);
            let Some((_, target)) = eligible.min_by_key(|&(distance, target)| {
                (Some(target) != priority, distance, target.index())
            }) else {
                continue;
            };
            commands.entity(shooter).insert(RangedCharge {
                target,
                ready_tick: time.tick.saturating_add(stats.ranged_speed),
            });
            if let Some(mut autofire) =
                autofire.filter(|settings| settings.last_target != Some(target))
            {
                autofire.last_target = Some(target);
                commands.entity(shooter).insert(TargetHighlight {
                    target,
                    expires_at: real_time.elapsed() + TARGET_HIGHLIGHT_DURATION,
                });
            }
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
            .init_resource::<Time<Real>>()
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
        world.entity_mut(shooter).insert((
            Player,
            WaitTimer { turns: 7 },
            GameName {
                name: "Enterprise".to_owned(),
                l_name: None,
            },
        ));
        let target = spawn_ship(world, Position { x: 4, y: 1 }, "pirates");
        world.entity_mut(target).insert(GameName {
            name: "Raider".to_owned(),
            l_name: None,
        });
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
        let (position, shot, trail) = world
            .query::<(&Position, &Projectile, &ProjectileTrail)>()
            .single(world)
            .unwrap();
        assert_eq!(position, &origin);
        assert_eq!(shot.target, target);
        assert_eq!(trail.color, PLAYER_SHOT_COLOR);
        assert!(trail.tiles.is_empty());
        let flash = world.query::<&MuzzleFlash>().single(world).unwrap();
        assert_eq!(flash.position, origin);
        assert_eq!(flash.color, PLAYER_SHOT_COLOR);
        assert_eq!(world.get::<ShipStats>(target).unwrap().curr_shields, 1);
        assert_eq!(world.get::<WaitTimer>(shooter).unwrap().turns, 7);
        world.despawn(shooter);

        combat_tick(&mut app, 26);
        let world = app.world_mut();
        assert!(world
            .resource::<GameLog>()
            .entries()
            .iter()
            .any(|entry| entry.ends_with("Enterprise hit Raider's shields for 1")));
        let stats = world.get::<ShipStats>(target).unwrap();
        assert_eq!(stats.curr_shields, 0);
        assert_eq!(stats.curr_health, stats.max_health);
        let stats = world.get::<ShipStats>(bystander).unwrap();
        assert_eq!(stats.curr_health, stats.max_health);
        assert_eq!(world.query::<&Projectile>().iter(world).count(), 0);
        let trail = world.query::<&ProjectileTrail>().single(world).unwrap();
        assert_eq!(trail.color, PLAYER_SHOT_COLOR);
        assert!(trail.fade_started_at.is_some());
        assert_eq!(
            trail.tiles,
            [
                Position { x: 3, y: 2 },
                Position { x: 2, y: 1 },
                Position { x: 1, y: 1 },
            ]
        );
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
            let (position, shot, trail) = world
                .query::<(&Position, &Projectile, &ProjectileTrail)>()
                .single(world)
                .unwrap();
            assert_eq!(position, &Position { x: 3, y: 1 });
            assert_eq!(shot.remaining_range, 2);
            assert_eq!(trail.color, HOSTILE_SHOT_COLOR);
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
            let trail = world.query::<&ProjectileTrail>().single(world).unwrap();
            assert_eq!(
                trail.tiles,
                [
                    Position { x: 4, y: 1 },
                    Position { x: 3, y: 1 },
                    Position { x: 2, y: 1 },
                ]
            );
        }
    }

    #[test]
    fn a_target_moving_onto_the_projectile_is_hit_but_its_trail_is_harmless() {
        for (target_x, expected_damage) in [(3, 2), (2, 0)] {
            let mut app = combat_app();
            let world = app.world_mut();
            let shooter = spawn_ship(world, Position { x: 1, y: 1 }, "player");
            world.entity_mut(shooter).insert(Player);
            world
                .get_mut::<ShipStats>(shooter)
                .unwrap()
                .projectile_tiles_per_tick = 2;
            let target = spawn_ship(world, Position { x: 5, y: 1 }, "pirates");

            combat_tick(&mut app, 20);
            combat_tick(&mut app, 25);
            combat_tick(&mut app, 26);
            let world = app.world_mut();
            let head = world
                .query_filtered::<&Position, With<Projectile>>()
                .single(world)
                .unwrap();
            assert_eq!(head, &Position { x: 3, y: 1 });
            world.get_mut::<Position>(target).unwrap().x = target_x;

            combat_tick(&mut app, 27);
            let stats = app.world().get::<ShipStats>(target).unwrap();
            assert_eq!(stats.max_health - stats.curr_health, expected_damage);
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

    #[test]
    fn priority_cycles_without_spending_time_and_toggle_preserves_airborne_shots() {
        let mut app = combat_app();
        app.init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, autofire_input);
        let world = app.world_mut();
        let shooter = spawn_ship(world, Position { x: 1, y: 1 }, "player");
        world.entity_mut(shooter).insert((
            Player,
            PlayerAutofire::default(),
            WaitTimer { turns: 0 },
        ));
        let near = spawn_ship(world, Position { x: 4, y: 1 }, "pirates");
        let far = spawn_ship(world, Position { x: 7, y: 1 }, "pirates");

        for expected in [Some(near), Some(far), None, Some(near), Some(far)] {
            press_control(&mut app, KeyCode::KeyX);
            let world = app.world();
            assert_eq!(
                world.get::<PlayerAutofire>(shooter).unwrap().priority,
                expected
            );
            assert_eq!(world.resource::<GameTime>().tick, 0);
            assert_eq!(world.get::<WaitTimer>(shooter).unwrap().turns, 0);
        }

        combat_tick(&mut app, 20);
        assert_eq!(
            app.world().get::<RangedCharge>(shooter).unwrap().target,
            far
        );
        press_control(&mut app, KeyCode::KeyX); // Return to auto for the next charge.
        assert_eq!(
            app.world().get::<RangedCharge>(shooter).unwrap().target,
            far
        );
        combat_tick(&mut app, 25);
        combat_tick(&mut app, 26);
        assert_eq!(
            app.world().get::<RangedCharge>(shooter).unwrap().target,
            near
        );

        press_control(&mut app, KeyCode::KeyF);
        let world = app.world_mut();
        assert!(!world.get::<PlayerAutofire>(shooter).unwrap().enabled);
        assert!(world.get::<RangedCharge>(shooter).is_none());
        assert_eq!(world.query::<&Projectile>().iter(world).count(), 1);
        assert_eq!(world.resource::<GameTime>().tick, 26);
        combat_tick(&mut app, 27);
        assert!(app.world().get::<RangedCharge>(shooter).is_none());
        let far_stats = app.world().get::<ShipStats>(far).unwrap();
        assert_eq!(far_stats.curr_health, far_stats.max_health - 2);
    }

    #[test]
    fn highlight_restarts_only_when_autofire_acquires_a_new_target() {
        let mut app = combat_app();
        let world = app.world_mut();
        let shooter = spawn_ship(world, Position { x: 1, y: 1 }, "player");
        world
            .entity_mut(shooter)
            .insert((Player, PlayerAutofire::default()));
        let first = spawn_ship(world, Position { x: 4, y: 1 }, "pirates");
        let second = spawn_ship(world, Position { x: 7, y: 1 }, "pirates");

        combat_tick(&mut app, 20);
        let highlight = app.world().get::<TargetHighlight>(shooter).unwrap();
        assert_eq!(highlight.target, first);
        assert_eq!(highlight.expires_at, Duration::from_secs(3));
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(1));
        combat_tick(&mut app, 25);
        combat_tick(&mut app, 26);
        assert_eq!(
            app.world()
                .get::<TargetHighlight>(shooter)
                .unwrap()
                .expires_at,
            Duration::from_secs(3)
        );

        app.world_mut().despawn(first);
        combat_tick(&mut app, 31);
        combat_tick(&mut app, 32);
        let highlight = app.world().get::<TargetHighlight>(shooter).unwrap();
        assert_eq!(highlight.target, second);
        assert_eq!(highlight.expires_at, Duration::from_secs(4));
    }

    fn press_control(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(key);
    }
}
