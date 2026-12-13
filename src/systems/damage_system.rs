//! Applies pending damage, removes destroyed ships, and drops surviving cargo.

use std::collections::BTreeMap;

use bevy::{prelude::*, time::Real};
use rand::{rngs::StdRng, SeedableRng};

use super::{terminal::GameLog, time::GameTime};
use crate::{
    components::{
        combat::{HitKind, PendingHits, PlayerAutofire},
        common::{DeleteOnNewLevel, GameName},
        inventory::Inventory,
        map::Position,
        rendering::{ImpactFlash, ImpactKind},
        ships::{Player, Ship, ShipStats},
        timers::ShieldTimer,
    },
    spawner::spawn_debris,
    AppState,
};

const SHIELD_RECHARGE_DELAY_TICKS: u64 = 10;

/// Resolves each hit against shields or hull, then advances to death processing.
pub fn damage_system(
    mut commands: Commands,
    mut next_state: ResMut<NextState<AppState>>,
    mut hits: ResMut<PendingHits>,
    mut log: ResMut<GameLog>,
    time: Res<GameTime>,
    real_time: Res<Time<Real>>,
    mut ships: Query<
        (
            &mut ShipStats,
            Option<&mut ShieldTimer>,
            Option<&Position>,
            Option<&GameName>,
        ),
        With<Ship>,
    >,
) {
    debug!("---------- Damage System running! ----------");

    let mut flashes: BTreeMap<Position, Vec<ImpactKind>> = BTreeMap::new();
    for hit in hits.drain() {
        if hit.damage == 0 {
            continue;
        }
        let Ok((mut ship_stats, shield_timer, position, target_name)) = ships.get_mut(hit.target)
        else {
            continue;
        };

        if let Some(mut timer) = shield_timer {
            timer.next_recharge_tick = time.tick.saturating_add(SHIELD_RECHARGE_DELAY_TICKS);
        }

        let (impact, points_lost) = if hit.kind == HitKind::Ranged && ship_stats.curr_shields > 0 {
            let old_shields = ship_stats.curr_shields;
            ship_stats.curr_shields = old_shields.saturating_sub_unsigned(hit.damage).max(0);
            info!(
                "Entity {} shields: {} -> {}",
                hit.target.index(),
                old_shields,
                ship_stats.curr_shields
            );
            // A shield that was up absorbs the whole hit, even when it breaks.
            (ImpactKind::Shield, old_shields - ship_stats.curr_shields)
        } else {
            let old_health = ship_stats.curr_health;
            ship_stats.curr_health = old_health.saturating_sub_unsigned(hit.damage);
            info!(
                "Entity {} has taken {} damage ({}/{}) -> ({}/{})",
                hit.target.index(),
                hit.damage,
                old_health,
                ship_stats.max_health,
                ship_stats.curr_health,
                ship_stats.max_health
            );
            (
                ImpactKind::Hull,
                old_health.max(0) - ship_stats.curr_health.max(0),
            )
        };

        if points_lost > 0 {
            let target = target_name.map_or("unnamed ship", |name| name.name.as_str());
            let part = match impact {
                ImpactKind::Shield => "shields",
                ImpactKind::Hull => "hull",
            };
            log.new_log(
                format!(
                    "{} hit {target}'s {part} for {points_lost}",
                    hit.attacker_name
                ),
                time.tick,
            );
        }

        if let Some(position) = position.filter(|_| hit.kind == HitKind::Ranged) {
            let impacts = flashes.entry(position.clone()).or_default();
            if impacts.last() != Some(&impact) {
                impacts.push(impact);
            }
        }
    }

    for (position, impacts) in flashes {
        commands.spawn((
            ImpactFlash {
                position,
                impacts,
                started_at: real_time.elapsed(),
            },
            DeleteOnNewLevel,
        ));
    }

    // Transition to next state, DeleteDead
    next_state.set(AppState::DeleteDead);
}

/// Despawns destroyed NPC ships and drops salvage, or enters game over if the player died.
pub fn delete_the_dead(
    mut commands: Commands,
    mut next_state: ResMut<NextState<AppState>>,
    mut log: ResMut<GameLog>,
    time: Res<GameTime>,
    mut player_autofire: Query<&mut PlayerAutofire, With<Player>>,
    ship_query: Query<
        (
            Entity,
            &ShipStats,
            &Position,
            Option<&Player>,
            &GameName,
            Option<&Inventory>,
        ),
        With<Ship>,
    >,
) {
    // TODO: A better method is to instead have a component IsDead, that is added to an Entity if a system determines they are dead
    // Other systems will check if this Option exists, and if it does, then the system skips them.
    // When a turn is done, this system will then despawn all dead entities

    debug!("---------- Deleting the Dead! ----------");

    let mut rng = StdRng::from_rng(&mut rand::rng());

    for (entity, ship_stats, pos, player, name, inventory) in ship_query.iter() {
        // Early exit condition
        if ship_stats.curr_health > 0 {
            continue;
        }

        if player.is_some() {
            if ship_stats.curr_health < 1 {
                error!("The player has died! Game over");
                let s = format!("You have died! Game Over");
                log.new_log(s, time.tick);
                next_state.set(AppState::GameOver);
                return;
            }
        }

        // If ship with inventory dies, chance for cargo to survive as debris
        if let Some(inventory) = inventory {
            if let Some(contents) = inventory.surviving_cargo(&mut rng) {
                spawn_debris(&mut commands, pos.x, pos.y, contents);
            }
        }

        log.new_log(format!("The {} has died", name.name), time.tick);

        if let Ok(mut autofire) = player_autofire.single_mut() {
            if autofire.priority == Some(entity) {
                autofire.priority = None;
            }
        }
        commands.entity(entity).despawn();
        info!("{} (entity {}) has died", name.name, entity.index());
    }

    // Transition to next state, IncrementTime
    next_state.set(AppState::RunTimers);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::ship_chassis::{test_catalog, INITIAL_PLAYER_CHASSIS},
        components::{
            combat::{PendingHit, WantsToMelee},
            timers::HealthTimer,
        },
        systems::{
            melee::melee_combat_system,
            regen::{regen_health, regen_shields},
        },
    };

    fn combat_app() -> App {
        let mut app = App::new();
        app.init_resource::<PendingHits>()
            .init_resource::<Time<Real>>()
            .init_resource::<NextState<AppState>>()
            .init_resource::<GameLog>()
            .insert_resource(GameTime { tick: 20 })
            .add_systems(
                Update,
                (
                    melee_combat_system,
                    damage_system,
                    regen_shields,
                    regen_health,
                )
                    .chain(),
            );
        app
    }

    fn spawn_ship(world: &mut World) -> Entity {
        let (_, mut stats, _, _) = test_catalog(1000)
            .get(INITIAL_PLAYER_CHASSIS)
            .unwrap()
            .spawn_components();
        stats.curr_shields = 1;
        stats.armor = 2;
        stats.melee_dmg = 5;
        world
            .spawn((
                Ship,
                stats,
                ShieldTimer::default(),
                GameName {
                    name: "Test ship".to_owned(),
                    l_name: None,
                },
            ))
            .id()
    }

    #[test]
    fn ranged_hits_break_shields_without_spillover_then_damage_hull_in_order() {
        let mut app = combat_app();
        let world = app.world_mut();
        let single_hit_target = spawn_ship(world);
        let two_hit_target = spawn_ship(world);
        let impact_position = Position { x: 2, y: 1 };
        world
            .entity_mut(two_hit_target)
            .insert(impact_position.clone());
        let first = world.spawn_empty().id();
        let second = world.spawn_empty().id();
        let (first, second) = (first.min(second), first.max(second));
        let mut hits = world.resource_mut::<PendingHits>();
        // Queue the later hit first to verify the result is independent of enqueue order.
        for (source, attacker, target, damage) in [
            (second, "Second pirate", two_hit_target, 4),
            (first, "First pirate", single_hit_target, 100),
            (first, "First pirate", two_hit_target, 100),
        ] {
            hits.push(PendingHit {
                source,
                target,
                attacker_name: attacker.to_owned(),
                kind: HitKind::Ranged,
                damage,
            });
        }

        app.update();

        let single = app.world().get::<ShipStats>(single_hit_target).unwrap();
        assert_eq!(single.curr_shields, 0);
        assert_eq!(single.curr_health, single.max_health);
        let double = app.world().get::<ShipStats>(two_hit_target).unwrap();
        assert_eq!(double.curr_shields, 0);
        assert_eq!(double.curr_health, double.max_health - 4);
        let entries = app.world().resource::<GameLog>().entries();
        assert!(entries
            .iter()
            .any(|entry| entry.ends_with("First pirate hit Test ship's shields for 1")));
        assert!(entries
            .iter()
            .any(|entry| entry.ends_with("Second pirate hit Test ship's hull for 4")));
        let world = app.world_mut();
        let flash = world.query::<&ImpactFlash>().single(world).unwrap();
        assert_eq!(flash.position, impact_position);
        assert_eq!(flash.impacts, [ImpactKind::Shield, ImpactKind::Hull]);
    }

    #[test]
    fn simultaneous_melee_hits_each_apply_armor_and_bypass_shields() {
        let mut app = combat_app();
        let world = app.world_mut();
        let target = spawn_ship(world);
        for _ in 0..2 {
            let attacker = spawn_ship(world);
            world.entity_mut(attacker).insert(WantsToMelee { target });
        }

        // An idle update should not apply the same hits again.
        app.update();
        app.update();

        let stats = app.world().get::<ShipStats>(target).unwrap();
        assert_eq!(stats.curr_shields, 1);
        assert_eq!(stats.curr_health, stats.max_health - 6);
        assert_eq!(
            app.world()
                .get::<ShieldTimer>(target)
                .unwrap()
                .next_recharge_tick,
            30
        );
    }

    #[test]
    fn shield_recharge_starts_after_ten_ticks_and_then_uses_the_chassis_interval() {
        let mut app = combat_app();
        let world = app.world_mut();
        let target = spawn_ship(world);
        let source = world.spawn_empty().id();
        {
            let mut stats = world.get_mut::<ShipStats>(target).unwrap();
            stats.shield_regen = 15;
            stats.max_shields = 2;
        }
        world.resource_mut::<PendingHits>().push(PendingHit {
            source,
            target,
            attacker_name: "Pirate".to_owned(),
            kind: HitKind::Ranged,
            damage: 1,
        });

        for (tick, expected_shields) in [(20, 0), (29, 0), (30, 1), (44, 1), (45, 2), (60, 2)] {
            app.world_mut().resource_mut::<GameTime>().tick = tick;
            app.update();
            assert_eq!(
                app.world().get::<ShipStats>(target).unwrap().curr_shields,
                expected_shields,
                "at tick {tick}"
            );
        }
    }

    #[test]
    fn hull_damage_on_the_recharge_tick_postpones_recharge() {
        let mut app = combat_app();
        let world = app.world_mut();
        let target = spawn_ship(world);
        let source = world.spawn_empty().id();
        world.get_mut::<ShipStats>(target).unwrap().shield_regen = 3;

        for tick in [20, 30] {
            let world = app.world_mut();
            world.resource_mut::<GameTime>().tick = tick;
            world.resource_mut::<PendingHits>().push(PendingHit {
                source,
                target,
                attacker_name: "Pirate".to_owned(),
                kind: HitKind::Ranged,
                damage: 1,
            });
            app.update();
            assert_eq!(
                app.world().get::<ShipStats>(target).unwrap().curr_shields,
                0
            );
        }

        for (tick, expected_shields) in [(39, 0), (40, 1), (42, 1), (43, 2)] {
            app.world_mut().resource_mut::<GameTime>().tick = tick;
            app.update();
            assert_eq!(
                app.world().get::<ShipStats>(target).unwrap().curr_shields,
                expected_shields,
                "at tick {tick}"
            );
        }
    }

    #[test]
    fn npc_health_regen_restores_points_at_the_chassis_interval() {
        let mut app = combat_app();
        let world = app.world_mut();
        let npc = spawn_ship(world);
        world.entity_mut(npc).insert(HealthTimer::default());
        {
            let mut stats = world.get_mut::<ShipStats>(npc).unwrap();
            stats.health_regen = 3;
            stats.curr_health -= 2;
        }

        for (tick, missing_health) in [(20, 1), (21, 1), (22, 1), (23, 0), (24, 0)] {
            app.world_mut().resource_mut::<GameTime>().tick = tick;
            app.update();
            let stats = app.world().get::<ShipStats>(npc).unwrap();
            assert_eq!(
                stats.curr_health,
                stats.max_health - missing_health,
                "at tick {tick}"
            );
        }
    }

    #[test]
    fn zero_regen_disables_passive_shield_and_hull_recovery() {
        let mut app = combat_app();
        let world = app.world_mut();
        let target = spawn_ship(world);
        world.entity_mut(target).insert(HealthTimer { turns: 0 });
        {
            let mut stats = world.get_mut::<ShipStats>(target).unwrap();
            stats.curr_shields = 0;
            stats.curr_health -= 1;
            stats.shield_regen = 0;
            stats.health_regen = 0;
        }

        app.update();

        let stats = app.world().get::<ShipStats>(target).unwrap();
        assert_eq!(stats.curr_shields, 0);
        assert_eq!(stats.curr_health, stats.max_health - 1);
    }
}
