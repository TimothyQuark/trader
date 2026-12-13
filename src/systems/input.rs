//! Handles map controls and sends the player to the next turn phase, overlay, or level.

use bevy::prelude::*;

use super::{
    inventory::CargoDraft,
    map::{Map, MapTileType},
    terminal::GameLog,
    time::GameTime,
};
use crate::{
    catalog::{faction_catalog::FactionCatalog, item_catalog::ItemCatalog},
    components::{
        combat::WantsToMelee,
        inventory::{Debris, Inventory, WreckSearchState},
        map::Position,
        ships::{Faction, Player, Ship, ShipStats},
        timers::WaitTimer,
    },
    spawner::{debris_appearance, wreck_appearance},
    AppState,
};

const MOVE_REPEAT_DELAY_SECS: f64 = 0.25; // Delay before repeat move active
const MOVE_REPEAT_INTERVAL_SECS: f64 = 0.1; // Interval between repeat move actions
const WRECK_SEARCH_TICKS: u64 = 3;

/// Tracks which arrow is repeating and when the next move can be attempted.
pub(crate) struct MovementRepeat {
    key: KeyCode,
    next_at: f64,
}

/// Outcome used to decide whether an input costs time or changes the active screen.
#[derive(Debug, PartialEq)]
enum PlayerAction {
    NoAction, // ex: player bumps into wall
    WaitTurn, // Player pressed button to wait in place for single game turn
    Moved,
    MeleeAttack,
    SearchWreck,
    OpenInventoryMenu, // Player enters the inventory menu
    EnterWormhole,     // Player tries to enter wormhole and go to next level
}

/// Quits from the map, including while automatic turns are running.
pub(crate) fn quit_from_map(mut exit: MessageWriter<AppExit>) {
    debug!("---------- Quitting from the map ----------");

    exit.write(AppExit::Success);
}

/// Handles keyboard input while the player can act and charges time for in-world actions.
pub fn player_input(
    mut repeat: Local<Option<MovementRepeat>>,
    mut commands: Commands,
    time: Res<Time>,          // Bevy time
    game_time: Res<GameTime>, // Game time in turns
    keys: Res<ButtonInput<KeyCode>>,
    map: Res<Map>,
    items: Res<ItemCatalog>,
    factions: Res<FactionCatalog>,
    mut next_state: ResMut<NextState<AppState>>,
    mut log: ResMut<GameLog>,
    debris: Query<
        (Entity, &Position, &Inventory, Option<&WreckSearchState>),
        (With<Debris>, Without<Ship>),
    >,
    // mut key_evr: EventReader<KeyboardInput>, // Used for debugging // input::{keyboard::KeyboardInput, ButtonState},
    player: Single<
        (Entity, &mut Position, &mut WaitTimer, &ShipStats, &Faction),
        (With<Player>, With<Ship>),
    >,
    ship_factions: Query<&Faction, (Without<Player>, With<Ship>)>,
) {
    let (player, mut player_position, mut wait, stats, player_faction) = player.into_inner();
    if wait.turns > 0 {
        error!("Player's WaitTime is not 0, but we are taking a player turn!");
        // panic!("Player's WaitTime is not 0, but we are taking a player turn!");
    }

    let now = time.elapsed_secs_f64();
    let fresh_move = movement_input(&keys, |key| keys.just_pressed(key));
    let repeat_key = repeat.as_ref().map(|repeat| repeat.key);
    let held_move = movement_input(&keys, |key| Some(key) == repeat_key && keys.pressed(key))
        .or_else(|| movement_input(&keys, |key| keys.pressed(key)));
    if held_move.map(|(key, _)| key) != repeat_key {
        *repeat = held_move.map(|(key, _)| MovementRepeat {
            key,
            next_at: now + MOVE_REPEAT_DELAY_SECS,
        });
    }

    let mut movement = fresh_move;
    let mut moved = PlayerAction::NoAction;
    if movement.is_none() {
        if keys.just_pressed(KeyCode::Period) {
            moved = PlayerAction::WaitTurn;
        } else if keys.just_pressed(KeyCode::KeyE) {
            trace!("Trying to enter location!");
            moved = try_enter_location(&map, &mut log, &game_time, &player_position);
        } else if keys.just_pressed(KeyCode::KeyI) {
            moved = PlayerAction::OpenInventoryMenu;
        } else if keys.just_pressed(KeyCode::KeyG) {
            let target = debris
                .iter()
                .filter(|(_, position, _, _)| *position == &*player_position)
                .min_by_key(|(_, _, stock, search)| match search {
                    Some(WreckSearchState::Unsearched | WreckSearchState::Searching) => 0,
                    Some(WreckSearchState::Searched) if !stock.stacks().is_empty() => 1,
                    None if !stock.stacks().is_empty() => 2,
                    Some(WreckSearchState::Searched) => 3,
                    None => 4,
                });
            match target {
                Some((entity, _, _, Some(WreckSearchState::Unsearched))) => {
                    commands.entity(entity).insert(WreckSearchState::Searching);
                    moved = PlayerAction::SearchWreck;
                }
                Some((_, _, _, Some(WreckSearchState::Searching))) => {}
                Some((_, _, stock, Some(WreckSearchState::Searched)))
                    if stock.stacks().is_empty() =>
                {
                    log.new_log("The wreck is empty".to_owned(), game_time.tick);
                }
                Some((entity, _, stock, _)) => {
                    if stock.stacks().is_empty() {
                        commands.entity(entity).insert(debris_appearance(true));
                    }
                    commands.spawn((
                        CargoDraft::pickup(entity, stock, &items),
                        DespawnOnExit(AppState::InventoryMenu),
                    ));
                    moved = PlayerAction::OpenInventoryMenu;
                }
                None => log.new_log(
                    "There's nothing to pick up here.".to_owned(),
                    game_time.tick,
                ),
            }
        } else if repeat.as_ref().is_some_and(|repeat| now >= repeat.next_at) {
            movement = held_move;
        }
    }

    if let Some((key, (dx, dy))) = movement {
        let delay = if fresh_move.is_some() {
            MOVE_REPEAT_DELAY_SECS
        } else {
            MOVE_REPEAT_INTERVAL_SECS
        };
        *repeat = Some(MovementRepeat {
            key,
            // Schedule from this attempt so turns spent waiting cannot queue extra moves.
            next_at: now + delay,
        });
        moved = try_move_player(
            (player_position.x + dx, player_position.y + dy),
            &map,
            commands,
            game_time.tick,
            (player, &mut player_position, player_faction),
            &ship_factions,
            &factions,
        );
    }

    match moved {
        PlayerAction::NoAction => {}
        PlayerAction::Moved => wait.turns += stats.speed,
        PlayerAction::MeleeAttack => wait.turns += stats.melee_speed,
        PlayerAction::WaitTurn => wait.turns += 1,
        PlayerAction::SearchWreck => wait.turns += WRECK_SEARCH_TICKS,
        PlayerAction::EnterWormhole => {}
        PlayerAction::OpenInventoryMenu => {}
    }

    // Check what action player undertook
    if moved == PlayerAction::EnterWormhole {
        info!("Player entered wormhole on turn {}", game_time.tick);
        *repeat = None;
        next_state.set(AppState::NextLevel);
    } else if moved == PlayerAction::OpenInventoryMenu {
        *repeat = None;
        next_state.set(AppState::InventoryMenu);
    } else if moved != PlayerAction::NoAction {
        // Player took action, skip TransitionTime and instead go to RunAI
        // trace!("Player took action {:?} on turn {}", moved, game_time.tick);
        next_state.set(AppState::RunAI);
    }
}

/// Reveals the result once the search time has elapsed and the player can act again.
pub(crate) fn complete_wreck_search(
    mut commands: Commands,
    player: Single<&Position, With<Player>>,
    mut wrecks: Query<(Entity, &Position, &Inventory, &mut WreckSearchState)>,
    time: Res<GameTime>,
    mut log: ResMut<GameLog>,
) {
    for (entity, position, stock, mut search) in &mut wrecks {
        if *search != WreckSearchState::Searching {
            continue;
        }
        if position != *player {
            *search = WreckSearchState::Unsearched;
            continue;
        }

        *search = WreckSearchState::Searched;
        let message = if stock.stacks().is_empty() {
            commands.entity(entity).insert(wreck_appearance(true));
            "The wreck is empty"
        } else {
            "You found salvage!"
        };
        log.new_log(message.to_owned(), time.tick);
    }
}

/// Resolves active arrow keys, giving modified diagonals precedence over cardinal moves.
fn movement_input(
    keys: &ButtonInput<KeyCode>,
    active: impl Fn(KeyCode) -> bool,
) -> Option<(KeyCode, (i32, i32))> {
    let diagonal_y = if keys.pressed(KeyCode::ShiftLeft) {
        1
    } else if keys.pressed(KeyCode::ControlLeft) {
        -1
    } else {
        0
    };
    [
        (KeyCode::ArrowRight, (1, diagonal_y)),
        (KeyCode::ArrowLeft, (-1, diagonal_y)),
    ]
    .into_iter()
    .filter(|_| diagonal_y != 0)
    .chain([
        (KeyCode::ArrowDown, (0, -1)),
        (KeyCode::ArrowUp, (0, 1)),
        (KeyCode::ArrowLeft, (-1, 0)),
        (KeyCode::ArrowRight, (1, 0)),
    ])
    .find(|&(key, _)| active(key))
}

/// Moves into an open tile, queues a melee attack against a hostile ship, or rejects the move.
fn try_move_player(
    (x, y): (i32, i32),
    map: &Map,
    mut commands: Commands,
    tick: u64,
    (player, position, faction): (Entity, &mut Position, &Faction),
    ship_factions: &Query<&Faction, (Without<Player>, With<Ship>)>,
    factions: &FactionCatalog,
) -> PlayerAction {
    if !(0..map.width as i32).contains(&x) || !(0..map.height as i32).contains(&y) {
        return PlayerAction::NoAction;
    }

    let destination_idx = map.xy_idx(x, y);
    for &target in &map.tile_content[destination_idx] {
        let Ok(target_faction) = ship_factions.get(target) else {
            continue;
        };
        if factions.is_hostile(&faction.0, &target_faction.0) {
            commands.entity(player).insert(WantsToMelee { target });
            info!(
                "Player wants to melee entity {} on turn {tick}",
                target.index()
            );
            return PlayerAction::MeleeAttack;
        }
    }

    if map.blocked_tiles[destination_idx] {
        trace!("Player bumped into a blocked tile");
        return PlayerAction::NoAction;
    }
    *position = Position { x, y };

    debug!(tick, ?player, ?position, "Player moved");
    PlayerAction::Moved
}

/// Function which checks if player is trying to enter a valid location, returns what kind of location
fn try_enter_location(
    map: &Map,
    log: &mut GameLog,
    game_time: &Res<GameTime>,
    position: &Position,
) -> PlayerAction {
    let destination_idx = map.xy_idx(position.x, position.y);

    // Check what kind of location we are trying to enter, return based on action.
    // Add game log entry to confirm something happened
    let destination_tile = map.tiles[destination_idx];
    match destination_tile {
        MapTileType::Wormhole => {
            log.new_log("You enter the wormhole".to_string(), game_time.tick);
            return PlayerAction::EnterWormhole;
        }
        MapTileType::Placeholder
        | MapTileType::Wall
        | MapTileType::Space
        | MapTileType::Planet
        | MapTileType::Star(_)
        | MapTileType::Moon
        | MapTileType::Asteroids => {}
    }

    log.new_log("You cannot enter here".to_string(), game_time.tick);
    return PlayerAction::NoAction;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::{
            faction_catalog::test_faction_catalog, item_catalog::test_item_catalog,
            ship_chassis::test_catalog,
        },
        components::map::BlockTile,
        systems::{map_indexing::map_indexing, player::init_player},
    };

    #[test]
    fn bumps_attack_hostile_ships_but_neutral_blockers_cost_no_turn() {
        for (faction, hostile) in [("neutral", false), ("pirates", true)] {
            let mut app = App::new();
            let mut map = Map::new(2, 1);
            map.tiles.fill(MapTileType::Space);
            let mut keys = ButtonInput::default();
            keys.press(KeyCode::ArrowRight);
            app.insert_resource(map)
                .insert_resource(keys)
                .insert_resource(GameTime { tick: 0 })
                .insert_resource(test_catalog(1000))
                .insert_resource(test_item_catalog())
                .insert_resource(test_faction_catalog())
                .init_resource::<Time>()
                .init_resource::<GameLog>()
                .init_resource::<NextState<AppState>>()
                .add_systems(Startup, init_player)
                .add_systems(Update, (map_indexing, player_input).chain());

            let target = app
                .world_mut()
                .spawn((
                    Position { x: 1, y: 0 },
                    Ship,
                    BlockTile {},
                    Faction(faction.to_owned()),
                ))
                .id();
            app.update();

            let world = app.world_mut();
            let (position, wait, attack) = world
                .query_filtered::<(&Position, &WaitTimer, Option<&WantsToMelee>), With<Player>>()
                .single(world)
                .unwrap();
            assert_eq!(*position, Position { x: 0, y: 0 });
            assert_eq!(
                attack.map(|attack| attack.target),
                hostile.then_some(target)
            );
            assert_eq!(wait.turns > 0, hostile);
        }
    }
}
