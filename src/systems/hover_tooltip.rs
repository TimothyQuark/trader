//! Highlights the map tile under the cursor and lets clicks cycle through its occupants and terrain.

use bevy::{color::palettes::css, prelude::*};

use super::{
    map::{Map, MapTileType},
    terminal::{Terminal, TEXT_LAYER},
};
use crate::{
    components::{
        common::GameName,
        map::Position,
        rendering::{MainCamera, MouseTooltip, Renderable},
        ships::{Player, ShipStats},
    },
    text::{FONT_PATH, FONT_SIZE},
    utilities::convert_cursor_to_world_coords,
    AppState,
};

/// Map Tooltip should only run if AppState is not in another game menu
pub fn run_map_tooltip(state: Res<State<AppState>>) -> bool {
    match state.get() {
        AppState::MainMenu | AppState::InventoryMenu | AppState::DropCargo | AppState::LoadGame => {
            false
        }
        AppState::NewGame
        | AppState::NextLevel
        | AppState::AwaitingInput
        | AppState::IncrementTime
        | AppState::RunAI
        | AppState::RunCombat
        | AppState::RunDamage
        | AppState::DeleteDead
        | AppState::RunTimers
        | AppState::GameOver => true,
    }
}

/// System which highlights a map tile and presents information about it
pub fn map_tooltip(
    mut current_ent: Local<usize>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    window: Single<&mut Window>,
    mut terminal: ResMut<Terminal>,
    buttons: Res<ButtonInput<MouseButton>>,
    map: Res<Map>,
    query: Query<(&Position, Option<&ShipStats>, &GameName, Option<&Player>), With<Renderable>>,
    h_query: Query<Entity, With<MouseTooltip>>,
    c_query: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
) {
    // Despawn all tooltips, we will recreate them every frame
    // This is wasteful, in future reuse the entities
    for entity in h_query.iter() {
        commands.entity(entity).despawn();
    }

    if let Some(position) = window.cursor_position() {
        trace!("Cursor at position x:{} y:{}", position.x, position.y);
        let pix_x = position.x / terminal.tile_size as f32;
        let pix_y = position.y / terminal.tile_size as f32;
        let mouse_term_x = pix_x.floor() as u32;
        // Invert Y because cursor_position has Y=0 at top, but terminal tiles are indexed from bottom
        let mouse_term_y = (terminal.terminal_height - 1) - (pix_y.floor() as u32);
        trace!("Cursor at position x:{} y:{}", pix_x, pix_y);

        // Iterate through all map tiles, and check if mouse is hovering over a tile
        let mouse_coords = convert_cursor_to_world_coords(window, &c_query).unwrap();
        for (map_idx, _map_tile) in map.tiles.clone().into_iter().enumerate() {
            // Shift map_y_idx up so it is not covered by the game log. Nothing need to
            // be done with map_x_idx for now.
            let (map_x_idx, map_y_idx) = map.idx_xy(map_idx);
            let (term_x_idx, term_y_idx) = terminal.map_coord_to_term_coord(map_x_idx, map_y_idx);

            // Check if inside the map
            if term_x_idx < (terminal.terminal_width - terminal.right_sidebar_width)
                && term_y_idx < terminal.terminal_height - terminal.top_sidebar_height
                && term_y_idx >= terminal.bottom_sidebar_height
            {
                let tile = map.tiles[map_idx];
                let entities = &map.tile_content[map_idx]; // Does not include terrain!
                let terminal_idx = terminal.xy_idx(term_x_idx, term_y_idx);

                // Mouse is over a map tile, highlight and check if there are entities there
                if (mouse_term_x == term_x_idx) & (mouse_term_y == term_y_idx) {
                    trace!(
                        "Found a match! x:{} y:{} is a {:?} tile",
                        term_x_idx,
                        term_y_idx,
                        tile
                    );
                    trace!("Entities found here: {:?}", entities);
                    terminal.highlight_tiles(&[(terminal_idx, css::PINK.into())]);

                    // Entities found, check for mouse click, used to decide which entity to show
                    if entities.len() > 0 {
                        trace!(
                            "current_ent: {}, entities.len: {}",
                            *current_ent,
                            entities.len()
                        );

                        if buttons.just_pressed(MouseButton::Left) {
                            *current_ent += 1;
                        }

                        // If mouse clicked enough, first show map tile type, and then wrap back to first entity
                        if entities.len() == *current_ent {
                            show_tiletype(&mut commands, &assets, tile, mouse_coords);
                        }
                        if entities.len() < *current_ent {
                            // Wrap around back to first entity if mouse clicked too many times
                            *current_ent = 0;
                        }

                        for (idx, e) in entities.iter().enumerate() {
                            if idx == *current_ent {
                                if entities.len() > 1 {
                                    show_entity_info(
                                        *e,
                                        &mut commands,
                                        &assets,
                                        &query,
                                        mouse_coords,
                                        true,
                                    );
                                } else {
                                    show_entity_info(
                                        *e,
                                        &mut commands,
                                        &assets,
                                        &query,
                                        mouse_coords,
                                        false,
                                    );
                                }
                            }
                        }
                    } else {
                        // There are no entities in this tile, reset counter to 0 and show type of tile
                        *current_ent = 0;
                        show_tiletype(&mut commands, &assets, tile, mouse_coords);
                    }
                }
                trace!(
                    "map_idx: {}, map_x_idx: {}, map_y_idx: {}",
                    map_idx,
                    map_x_idx,
                    map_y_idx
                );
                trace!("term_x_idx: {}, term_y_idx: {}", term_x_idx, term_y_idx);
            } else {
                trace!("Cursor not inside map");
            }
        }
    } else {
        // cursor is not inside the window
        // println!("Cursor outside window");
    }
}

/// Displays an occupant's name and any available ship stats beside the cursor.
fn show_entity_info(
    entity: Entity,
    commands: &mut Commands,
    assets: &Res<AssetServer>,
    query: &Query<(&Position, Option<&ShipStats>, &GameName, Option<&Player>), With<Renderable>>,
    world_coords: Vec2,
    multi_entities: bool, // If more than 1 entity, add extra info line
) {
    // TODO: This has not yet been tested yet for multiple entities on a single tile

    // Get entity information
    let Ok((_, ship_stats, name, is_player)) = query.get(entity) else {
        panic!("Trying to show info of an entity that does not exist???");
    };

    // Build information lines
    let mut lines = vec![name.name.clone()];

    if let Some(stats) = ship_stats {
        lines.push(format!(
            "Health: {}/{}",
            stats.curr_health, stats.max_health
        ));
        lines.push(format!(
            "Shields: {}/{}",
            stats.curr_shields, stats.max_shields
        ));
        lines.push(format!("Fuel: {}", stats.fuel));
    }

    if is_player.is_some() {
        lines.push("(Player)".to_string());
    }

    if multi_entities {
        lines.push("(Click for more Info)".to_string());
    }

    let tooltip_text = lines.join("\n");

    // Shift the tooltip so it isn't directly over the entity
    let x = world_coords.x + 10.0;
    let y = world_coords.y + 10.0;

    // Load font
    let font = assets.load(FONT_PATH);

    // Spawn Mousetooltip entity
    commands
        .spawn((
            Text2d::new(tooltip_text),
            TextFont {
                font: font.into(),
                font_size: FontSize::Px(FONT_SIZE),
                ..default()
            },
            TextColor(Color::WHITE),
            Transform {
                translation: Vec3::new(x, y, TEXT_LAYER),
                scale: Vec3::ONE,
                ..Default::default()
            },
            bevy::sprite::Anchor::CENTER_LEFT,
        ))
        .insert(MouseTooltip)
        .insert(Name::new("MouseTooltip"));
}

/// Labels terrain beside the cursor, omitting plain space and walls.
fn show_tiletype(
    commands: &mut Commands,
    assets: &Res<AssetServer>,
    tile: MapTileType,
    world_coords: Vec2,
) {
    // TODO: This has not yet been tested yet for multiple entities on a single tile

    let text: &str = match tile {
        MapTileType::Placeholder => "DEBUG",
        MapTileType::Wall => return, // Don't show anything for wall or space tiles
        MapTileType::Space => return,
        MapTileType::Wormhole => "Wormhole",
        MapTileType::Planet => "Planet",
        MapTileType::Star(_) => "Star",
        MapTileType::Moon => "Moon",
        MapTileType::Asteroid => "Asteroid",
    };

    // Shift the tooltip so it isn't directly over the entity
    let x = world_coords.x + 10.0;
    let y = world_coords.y + 10.0;

    // Load font
    let font = assets.load(FONT_PATH);

    // Spawn Mousetooltip entity
    commands
        .spawn((
            Text2d::new(text),
            TextFont {
                font: font.into(),
                font_size: FontSize::Px(FONT_SIZE),
                ..default()
            },
            TextColor(Color::WHITE),
            Transform {
                translation: Vec3::new(x, y, TEXT_LAYER),
                scale: Vec3::ONE,
                ..Default::default()
            },
            bevy::sprite::Anchor::CENTER_LEFT,
        ))
        .insert(MouseTooltip)
        .insert(Name::new("MouseTooltip"));
}
