//! Handles map controls and sends the player to the next turn phase, overlay, or level.

use bevy::prelude::*;

use super::{
    inventory::CargoDraft,
    map::{Map, MapTileType},
    terminal::GameLog,
    time::GameTime,
};
use crate::{
    components::{
        combat::WantsToMelee,
        inventory::{Debris, Inventory, WreckSearchState},
        map::Position,
        ships::{Player, Ship, ShipStats},
        timers::WaitTimer,
    },
    item_catalog::ItemCatalog,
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

/// Handles keyboard input while the player can act and charges time for in-world actions.
pub fn player_input(
    mut repeat: Local<Option<MovementRepeat>>,
    mut commands: Commands,
    time: Res<Time>,          // Bevy time
    game_time: Res<GameTime>, // Game time in turns
    keys: Res<ButtonInput<KeyCode>>,
    map: Res<Map>,
    items: Res<ItemCatalog>,
    mut next_state: ResMut<NextState<AppState>>,
    mut log: ResMut<GameLog>,
    debris: Query<
        (Entity, &Position, &Inventory, Option<&WreckSearchState>),
        (With<Debris>, Without<Ship>),
    >,
    // mut key_evr: EventReader<KeyboardInput>, // Used for debugging // input::{keyboard::KeyboardInput, ButtonState},
    mut set: ParamSet<(
        //p0: player, p1: other ships
        Query<(Entity, &mut Position, &mut WaitTimer, &ShipStats), (With<Player>, With<Ship>)>,
        Query<&mut Position, (Without<Player>, With<Ship>)>,
    )>,
) {
    if set.p0().single().unwrap().2.turns > 0 {
        panic!("Player's WaitTime is not 0, but we are taking a player turn!");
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
            moved = try_enter_location(&map, &mut log, &game_time, &mut set);
        } else if keys.just_pressed(KeyCode::KeyI) {
            moved = PlayerAction::OpenInventoryMenu;
        } else if keys.just_pressed(KeyCode::KeyG) {
            let player_query = set.p0();
            let (_, player_position, _, _) = player_query.single().unwrap();
            let target = debris
                .iter()
                .filter(|(_, position, _, _)| *position == player_position)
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
        moved = try_move_player(dx, dy, &map, commands, &game_time, &mut set);
    }

    match moved {
        PlayerAction::NoAction => {}
        PlayerAction::Moved => {
            set.p0().single_mut().unwrap().2.as_mut().turns +=
                set.p0().single_mut().unwrap().3.speed;
        }
        PlayerAction::MeleeAttack => {
            set.p0().single_mut().unwrap().2.as_mut().turns +=
                set.p0().single_mut().unwrap().3.melee_speed;
        }
        PlayerAction::WaitTurn => {
            set.p0().single_mut().unwrap().2.as_mut().turns += 1;
        }
        PlayerAction::SearchWreck => {
            set.p0().single_mut().unwrap().2.as_mut().turns += WRECK_SEARCH_TICKS;
        }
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

/// Moves into an open tile, queues a melee attack against a ship, or rejects the move.
fn try_move_player(
    delta_x: i32,
    delta_y: i32,
    map: &Map,
    mut commands: Commands,
    game_time: &Res<GameTime>, // Game time in turns
    p_set: &mut ParamSet<(
        Query<(Entity, &mut Position, &mut WaitTimer, &ShipStats), (With<Player>, With<Ship>)>,
        Query<&mut Position, (Without<Player>, With<Ship>)>,
    )>,
) -> PlayerAction {
    trace!("Trying to move player");

    // Check if player tries to go out of bounds
    if p_set.p0().single().unwrap().1.x + delta_x < 0
        || p_set.p0().single().unwrap().1.x + delta_x > map.width as i32 - 1
        || p_set.p0().single().unwrap().1.y + delta_y < 0
        || p_set.p0().single().unwrap().1.y + delta_y > map.height as i32 - 1
    {
        return PlayerAction::NoAction;
    }

    let destination_idx = map.xy_idx(
        p_set.p0().single_mut().unwrap().1.as_ref().x + delta_x,
        p_set.p0().single_mut().unwrap().1.as_ref().y + delta_y,
    );

    // Check if player is trying to attack a neighboring tile
    for potential_target in map.tile_content[destination_idx].iter() {
        if let Ok(ship_stats) = p_set.p1().get_mut(*potential_target) {
            trace!(
                "Player attack has found a target. Entity {} has stats {:?}",
                potential_target.index(),
                ship_stats
            );
            if let Ok((player_entity, _, _, _)) = p_set.p0().single() {
                commands.entity(player_entity).insert(WantsToMelee {
                    target: *potential_target,
                });
                info!(
                    "Player wants to melee entity {} on turn {}",
                    potential_target.index(),
                    game_time.tick
                );
            } else {
                panic!(
                    "Player tried to target entity {} but it failed!",
                    potential_target.index()
                );
            }
            // Attack is considered to be a
            return PlayerAction::MeleeAttack;
        } else {
            // The target is not a ship, there are different interactions for this
            // panic!(
            //     "Trying to target an entity {} that is not in the destination tile",
            //     potential_target.index()
            // );
        }
    }

    // Check if destination is blocked
    if !map.blocked_tiles[destination_idx] {
        p_set.p0().single_mut().unwrap().1.x += delta_x;
        p_set.p0().single_mut().unwrap().1.y += delta_y;

        return PlayerAction::Moved;
    } else {
        trace!("Player bumped into a blocked tile");
        return PlayerAction::NoAction;
    }
}

/// Function which checks if player is trying to enter a valid location, returns what kind of location
fn try_enter_location(
    map: &Map,
    log: &mut GameLog,
    game_time: &Res<GameTime>,
    p_set: &mut ParamSet<(
        Query<(Entity, &mut Position, &mut WaitTimer, &ShipStats), (With<Player>, With<Ship>)>,
        Query<&mut Position, (Without<Player>, With<Ship>)>,
    )>,
) -> PlayerAction {
    let destination_idx = map.xy_idx(
        p_set.p0().single_mut().unwrap().1.as_ref().x,
        p_set.p0().single_mut().unwrap().1.as_ref().y,
    );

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
