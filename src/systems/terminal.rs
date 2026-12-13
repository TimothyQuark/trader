//! Renders the map with a CP437 sprite grid and draws player stats and the game log.

use bevy::{color::palettes::css, prelude::*, sprite::Anchor};

use super::{
    map::{wall_glyph, Map, MapTileType},
    time::GameTime,
};
use crate::{
    catalog::item_catalog::ItemCatalog,
    components::{
        common::GameName,
        inventory::Inventory,
        map::Position,
        rendering::{
            BackgroundTile, BottomSidebar, BottomSidebarLine, ForegroundTile, Renderable,
            RightSidebar, RightSidebarLine, TerminalTile, TopSidebar,
        },
        ships::{Player, ShipStats},
    },
    resources::RunProgress,
    text::{char_to_cp437, default_textstyle},
};

// Layer order for different entities. Tiles at the back, text at the front

const BACKGROUND_LAYER: f32 = 1.0;
const FOREGROUND_LAYER: f32 = 2.0;
pub const TEXT_LAYER: f32 = 3.0; // Use in other systems, kept here for organization

const REMEMBERED_BRIGHTNESS: f32 = 0.25; // Dim remembered but not visible tiles (remaining % of original brightness)

/// Resource that holds log entries of the game, which are printed to the bottom of the screen
#[derive(Resource, Default)]
pub struct GameLog {
    entries: Vec<String>,
}

impl GameLog {
    /// Appends a player-facing message tagged with the current game tick.
    pub fn new_log(&mut self, entry: String, time: u64) {
        // Format turn number with 5 digits, padding with spaces on the left
        let s = format!("Turn {:>5}:  {entry}", time);
        self.entries.push(s);
    }

    /// Make entries accessible for test assertions.
    #[cfg(test)]
    pub(crate) fn entries(&self) -> &[String] {
        &self.entries
    }
}

/// Holds the terminal layout, tile layers, queued highlights, and sidebar text.
#[derive(Resource)]
pub struct Terminal {
    // TODO: Tile is currently a square, change to be a rectangle
    pub tile_size: u32,
    screen_width: u32,
    screen_height: u32,
    pub terminal_width: u32,
    pub terminal_height: u32,

    // Tile layers. Each tile has ASCII code and color,
    // and its index is used to figure out where to render it
    // If None, then this tile is black (i.e. not rendered)
    pub foreground_tiles: Vec<(usize, Option<Color>)>, // Vec<(SpriteIndex, Color)
    pub background_tiles: Vec<(usize, Option<Color>)>, // Vec<(SpriteIndex, Color)

    // External systems can tell the Terminal to highlight tiles the next frame
    // Note this can be used to highlight tiles outside the map
    highlight_tiles: Vec<(usize, Color)>, // (terminal_idx, Color)

    // In number of tiles. Fully dimensions the terminal
    // TODO: Make private, accessible only with function. Also add calculation
    // for right_sidebar_width, not attribute but still useful.
    pub top_sidebar_height: u32,
    pub bottom_sidebar_height: u32,
    pub right_sidebar_width: u32,

    top_sidebar_text: String,
    bottom_sidebar_text: Vec<String>,
    right_sidebar_text: Vec<String>,
}

impl Default for Terminal {
    /// Returns default Terminal resource.
    ///
    /// Tile size: 20 pixels\
    /// Screen width: 1080 pixels\
    /// Screen height: 720 pixels\
    /// Top Sidebar: 1 tile
    /// Bottom Sidebar: 11 tiles
    /// Right Sidebar: 14 tiles
    fn default() -> Self {
        let tile_size = 20;
        let screen_width = 1080;
        let screen_height = 720;

        let terminal_width = screen_width / tile_size;
        let terminal_height = screen_height / tile_size;

        let top_sidebar_height = 1;
        let bottom_sidebar_height = 11;
        let right_sidebar_width = 14;

        Self {
            tile_size,
            screen_width,
            screen_height,
            terminal_width,
            terminal_height,
            foreground_tiles: vec![
                (0, Some(css::BLUE.into()));
                (screen_width / tile_size * screen_height / tile_size) as usize
            ],
            background_tiles: vec![
                (0, Some(css::PINK.into()));
                (screen_width / tile_size * screen_height / tile_size) as usize
            ],
            top_sidebar_height,
            bottom_sidebar_height,
            right_sidebar_width,

            top_sidebar_text: "This is default text".to_string(),
            bottom_sidebar_text: vec![String::new(); bottom_sidebar_height as usize],
            right_sidebar_text: vec![
                "Right sidebar text (From Terminal)\n".to_string();
                (terminal_height - bottom_sidebar_height - top_sidebar_height)
                    as usize
            ],
            highlight_tiles: vec![],
        }
    }
}

impl Terminal {
    #![allow(dead_code)]
    /// Create Terminal resource with custom settings
    fn new(tile_size: u32, screen_width: u32, screen_height: u32) -> Self {
        // TODO: Other terminal settings should be customizable from here
        let terminal_width = screen_width / tile_size;
        let terminal_height = screen_height / tile_size;

        Self {
            tile_size,
            screen_width,
            screen_height,
            terminal_width,
            terminal_height,
            foreground_tiles: vec![
                (0, Some(css::BLUE.into()));
                (screen_width / tile_size * screen_height / tile_size) as usize
            ],
            background_tiles: vec![
                (0, Some(css::PINK.into()));
                (screen_width / tile_size * screen_height / tile_size) as usize
            ],
            top_sidebar_text: "This is default text".to_string(),
            ..Default::default()
        }
    }
    /// Returns screen dimensions, in pixels.
    ///
    /// (screen_width, screen_height)
    pub fn get_screen_dim(&self) -> (u32, u32) {
        (self.screen_width, self.screen_height)
    }

    /// Returns terminal dimensions, in tiles
    ///
    /// (terminal_width, terminal_height)
    pub fn get_terminal_dim(&self) -> (u32, u32) {
        (self.terminal_width, self.terminal_height)
    }

    /// Converts XY coordinate to index of terminal_tile
    pub fn xy_idx(&self, x: u32, y: u32) -> usize {
        ((y * self.terminal_width) + x) as usize
    }

    /// Converts terminal_tile index in tile vec to XY coordinate
    /// returns (x,y)
    pub fn idx_xy(&self, idx: u32) -> (u32, u32) {
        let x = idx % self.terminal_width;
        let y = (idx - x) / self.terminal_width;
        (x, y)
    }

    /// Converts map coordinates to terminal coordinates.\
    /// Note that this may return terminal coordinates that are out of bounds
    ///
    /// Returns: (term_x_idx, term_y_idx)
    pub fn map_coord_to_term_coord(&self, map_x_idx: u32, map_y_idx: u32) -> (u32, u32) {
        let term_y_idx = map_y_idx + self.bottom_sidebar_height;
        let term_x_idx = map_x_idx;
        (term_x_idx, term_y_idx)
    }

    fn map_view_size(&self) -> (u32, u32) {
        (
            self.terminal_width - self.right_sidebar_width,
            self.terminal_height - self.top_sidebar_height - self.bottom_sidebar_height,
        )
    }

    /// Returns the map tile at a terminal cell, excluding sidebars and unused cells.
    pub(crate) fn map_tile_at(&self, map: &Map, x: u32, y: u32) -> Option<usize> {
        let y = y.checked_sub(self.bottom_sidebar_height)?;
        let (width, height) = self.map_view_size();
        if x >= width.min(map.width) || y >= height.min(map.height) {
            return None;
        }
        Some(map.xy_idx(x as i32, y as i32))
    }

    /// Tell the Terminal to highlight terminal tiles in next frame\
    /// Arguments: Slice[terminal_idx, Color]
    pub fn highlight_tiles(&mut self, tiles: &[(usize, Color)]) {
        self.highlight_tiles.extend(tiles);
    }
}

/// Spawns the foreground and background sprite grids and the sidebar text entities.
pub fn init_terminal(
    mut commands: Commands,
    assets: Res<AssetServer>,
    terminal: Res<Terminal>,
    mut texture_atlas_layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    // Note that this system does not actually create the terminal resource,
    // that is done in the main app.

    warn!("---------- Initializing the terminal ----------");
    info!("Terminal dimensions: {:?}", terminal.get_screen_dim());

    // Load the default tile sheet
    // Load sprite sheet into a texture atlas
    let texture_handle = assets.load("fonts/Bm437_Verite_8x8.png");
    let texture_atlas_layout =
        TextureAtlasLayout::from_grid(UVec2::new(20, 20), 16, 16, None, None);
    let texture_atlas_layout_handle = texture_atlas_layouts.add(texture_atlas_layout);

    let default_text_style = default_textstyle(&assets);

    // Spawn the Terminal Tile entities, which will be used to draw terminal contents
    // (terminal_tiles) to the screen
    // Bevy uses coordinate system where center of screen is (0,0), also
    // sprite translation is center of sprite. Need lots of awful
    // coordinate shifting
    let x_min: i32 = (-1 * terminal.screen_width as i32 / 2) + terminal.tile_size as i32 / 2;
    let x_max: i32 = (terminal.screen_width as i32) / 2;
    let y_min: i32 = (-1 * terminal.screen_height as i32 / 2) + terminal.tile_size as i32 / 2;
    let y_max: i32 = (terminal.screen_height as i32) / 2;

    let mut idx: usize = 0;
    // Order of these loops matters because it sets idx
    for y in (y_min..y_max).step_by(terminal.tile_size as usize) {
        for x in (x_min..x_max).step_by(terminal.tile_size as usize) {
            // println!("x:{}, y: {}", x, y);

            // Spawn foreground glyph tiles
            commands.spawn((
                Sprite {
                    color: css::PINK.into(),
                    ..Sprite::from_atlas_image(
                        texture_handle.clone(), // Cloning the handle is cheap
                        TextureAtlas {
                            layout: texture_atlas_layout_handle.clone(), // Cloning the handle is cheap
                            index: 3,                                    // Debug sprite
                        },
                    )
                },
                Transform {
                    // Translation is middle of sprite, hence iterator uses stuff like tile_size / 2.0 etc
                    translation: Vec3::new(x as f32, y as f32, FOREGROUND_LAYER),
                    scale: Vec3::splat(1.0),
                    ..Default::default()
                },
                TerminalTile { idx },
                ForegroundTile,
                Name::new("ForegroundTile"),
            ));

            // Spawn background glyph tiles
            commands.spawn((
                Sprite {
                    color: css::GREEN.into(),
                    ..Sprite::from_atlas_image(
                        texture_handle.clone(), // Cloning the handle is cheap
                        TextureAtlas {
                            layout: texture_atlas_layout_handle.clone(), // Cloning the handle is cheap
                            index: 10,                                   // Debug sprite
                        },
                    )
                },
                Transform {
                    // Translation is middle of sprite, hence iterator uses stuff like tile_size / 2.0 etc
                    translation: Vec3::new(x as f32, y as f32, BACKGROUND_LAYER),
                    scale: Vec3::splat(1.0),
                    ..Default::default()
                },
                TerminalTile { idx },
                BackgroundTile,
                Name::new("BackgroundTile"),
            ));

            idx += 1;
        }
    }

    // Spawn top sidebar text
    commands
        .spawn((
            Text2d::new("You should not be seeing this text"),
            default_text_style.clone(),
            TextColor(Color::WHITE),
            Transform {
                translation: Vec3::new(
                    x_min as f32 - (terminal.tile_size / 2) as f32,
                    y_max as f32 - (terminal.tile_size / 2) as f32,
                    TEXT_LAYER,
                ),
                scale: Vec3::ONE,
                ..Default::default()
            },
            Anchor::CENTER_LEFT,
        ))
        .insert(TopSidebar)
        .insert(Name::new("TopSideBar"));

    // Spawn bottom sidebar text with child entities for each line
    let bottom_sidebar_entity = commands
        .spawn((
            BottomSidebar,
            Transform {
                translation: Vec3::new(
                    x_min as f32 - (terminal.tile_size as f32 / 2.0),
                    y_min as f32 - (terminal.tile_size as f32 / 2.0),
                    TEXT_LAYER,
                ),
                scale: Vec3::ONE,
                ..Default::default()
            },
            Visibility::default(),
            Name::new("BottomSidebar"),
        ))
        .id();

    // Create child text entities for each line
    for line_idx in 0..terminal.bottom_sidebar_height as usize {
        let child_entity = commands
            .spawn((
                Text2d::new("------------------------------------- Add log text here (Should not see this text)"),
                default_text_style.clone(),
                TextColor(Color::WHITE),
                Transform {
                    translation: Vec3::new(
                        0.0,
                        (terminal.bottom_sidebar_height as f32 - line_idx as f32 - 1.0)
                            * terminal.tile_size as f32,
                        0.0,
                    ),
                    scale: Vec3::ONE,
                    ..Default::default()
                },
                Anchor::BOTTOM_LEFT,
                BottomSidebarLine { line_idx },
                Name::new(format!("BottomSidebarLine_{}", line_idx)),
            ))
            .id();
        commands
            .entity(bottom_sidebar_entity)
            .add_child(child_entity);
    }

    // Spawn right sidebar text with child entities for each line
    let num_right_lines = (terminal.terminal_height
        - terminal.top_sidebar_height
        - terminal.bottom_sidebar_height) as usize;
    let right_sidebar_entity = commands
        .spawn((
            RightSidebar,
            Transform {
                // Start one line below the top sidebar so they do not overlap
                translation: Vec3::new(
                    x_max as f32 - (terminal.right_sidebar_width * terminal.tile_size) as f32,
                    y_max as f32 - (terminal.top_sidebar_height * terminal.tile_size) as f32,
                    TEXT_LAYER,
                ),
                scale: Vec3::ONE,
                ..Default::default()
            },
            Visibility::default(),
            Name::new("RightSidebar"),
        ))
        .id();

    // Create child text entities for each line
    for line_idx in 0..num_right_lines {
        let child_entity = commands
            .spawn((
                Text2d::new("Line on the right side (Should not see this text)\n"),
                default_text_style.clone(),
                TextColor(Color::WHITE),
                Transform {
                    translation: Vec3::new(
                        0.0,
                        -(line_idx as f32) * terminal.tile_size as f32,
                        0.0,
                    ),
                    scale: Vec3::ONE,
                    ..Default::default()
                },
                Anchor::TOP_LEFT,
                RightSidebarLine { line_idx },
                Name::new(format!("RightSidebarLine_{}", line_idx)),
            ))
            .id();
        commands
            .entity(right_sidebar_entity)
            .add_child(child_entity);
    }
}

fn terrain_appearance(map: &Map, idx: usize, x: u32, y: u32) -> (usize, Color, Color) {
    let (glyph, foreground, background) = match map.tiles[idx] {
        MapTileType::Space => (' ', Color::WHITE, map.starlight_color(idx)),
        MapTileType::Wall => {
            return (
                wall_glyph(map, x as i32, y as i32) as usize,
                css::BLUE.into(),
                Color::BLACK,
            );
        }
        MapTileType::Placeholder => ('↓', css::GREEN.into(), Color::BLACK),
        MapTileType::Planet => ('O', css::SEA_GREEN.into(), map.starlight_color(idx)),
        MapTileType::Moon => ('o', css::GREEN.into(), map.starlight_color(idx)),
        MapTileType::Wormhole => ('Ω', css::PURPLE.into(), Color::BLACK),
        MapTileType::Star(_) => ('$', css::YELLOW.into(), map.starlight_color(idx)),
        MapTileType::Asteroids => (
            'A',
            Srgba::hex("#918A80").expect("valid asteroid color").into(),
            map.starlight_color(idx),
        ),
    };
    (char_to_cp437(glyph), foreground, background)
}

fn dim_remembered_color(color: Color) -> Color {
    let linear = color.to_linear();
    Color::linear_rgba(
        linear.red * REMEMBERED_BRIGHTNESS,
        linear.green * REMEMBERED_BRIGHTNESS,
        linear.blue * REMEMBERED_BRIGHTNESS,
        linear.alpha,
    )
}

/// Composites terrain, entities, and highlights in that order, then updates sprites and text.
pub fn render_terminal(
    // mut commands: Commands,
    map: Res<Map>,
    mut terminal: ResMut<Terminal>,
    r_query: Query<(&Renderable, &Position), With<Renderable>>,
    // QuerySet limited to 4 QueryState
    mut p: ParamSet<(
        Query<(
            &mut Sprite,
            &TerminalTile,
            Option<&ForegroundTile>,
            Option<&BackgroundTile>,
        )>,
        Query<&mut Text2d, With<TopSidebar>>,
        Query<(&mut Text2d, &RightSidebarLine)>,
        Query<(&mut Text2d, &BottomSidebarLine)>,
    )>,
) {
    trace!("---------- Rendering terminal ----------");

    // Update text of the top sidebar
    p.p1().single_mut().unwrap().0 = terminal.top_sidebar_text.clone();

    // Update text of the right sidebar child lines
    for (mut text, line) in p.p2().iter_mut() {
        if line.line_idx < terminal.right_sidebar_text.len() {
            text.0 = terminal.right_sidebar_text[line.line_idx].clone();
        }
    }

    // Update text of the bottom sidebar child lines
    for (mut text, line) in p.p3().iter_mut() {
        if line.line_idx < terminal.bottom_sidebar_text.len() {
            text.0 = terminal.bottom_sidebar_text[line.line_idx].clone();
        }
    }

    // Reset both layers so unseen or unused cells cannot retain old glyphs or highlights.
    let (view_width, view_height) = terminal.map_view_size();
    let space_glyph = char_to_cp437(' ');
    let background_glyph = char_to_cp437('█');
    let bottom = terminal.bottom_sidebar_height;
    for y in bottom..bottom + view_height {
        let start = terminal.xy_idx(0, y);
        let end = start + view_width as usize;
        terminal.foreground_tiles[start..end].fill((space_glyph, Some(Color::WHITE)));
        terminal.background_tiles[start..end].fill((background_glyph, Some(Color::BLACK)));
    }

    let map_width = map.width.min(view_width);
    let map_height = map.height.min(view_height);
    for y in 0..map_height {
        for x in 0..map_width {
            let map_idx = map.xy_idx(x as i32, y as i32);
            if !map.revealed_tiles[map_idx] {
                continue;
            }
            let (glyph, mut foreground, mut background) = terrain_appearance(&map, map_idx, x, y);
            if !map.visible_tiles[map_idx] {
                foreground = dim_remembered_color(foreground);
                background = dim_remembered_color(background);
            }
            let (term_x, term_y) = terminal.map_coord_to_term_coord(x, y);
            let terminal_idx = terminal.xy_idx(term_x, term_y);
            terminal.foreground_tiles[terminal_idx] = (glyph, Some(foreground));
            terminal.background_tiles[terminal_idx] = (background_glyph, Some(background));
        }
    }

    /*
    Iterate through Entities that should be drawn (have Renderable and Position components).
    This would include entities such as the player, other ships etc.
    Sort Renderable entities by their render order. The lower the render order, the
    higher the priority (Player has priority 0)
     */
    let mut data: Vec<_> = r_query
        .iter()
        .filter_map(|(renderable, position)| {
            let (x, y) = (position.x as u32, position.y as u32);
            if x >= map_width
                || y >= map_height
                || !map.visible_tiles[map.xy_idx(position.x, position.y)]
            {
                return None;
            }
            let (term_x, term_y) = terminal.map_coord_to_term_coord(x, y);
            Some((renderable, terminal.xy_idx(term_x, term_y)))
        })
        .collect();
    data.sort_by(|a, b| b.0.render_order.cmp(&a.0.render_order));
    for (renderable, terminal_idx) in data {
        // Update foreground tiles. Overwrites what the map rendered
        terminal.foreground_tiles[terminal_idx].0 = char_to_cp437(renderable.glyph);
        terminal.foreground_tiles[terminal_idx].1 = Some(renderable.fg);
        // A foreground-only glyph lets the tile background show through.
        if let Some(bg) = renderable.bg {
            terminal.background_tiles[terminal_idx].0 = background_glyph;
            terminal.background_tiles[terminal_idx].1 = Some(bg);
        }
    }

    // Check if there are any tiles that should be highlighted. Clear after rendering for a single frame
    for highlight_idx in 0..terminal.highlight_tiles.len() {
        let (idx, color) = terminal.highlight_tiles[highlight_idx];
        let (x, y) = terminal.idx_xy(idx as u32);
        if terminal
            .map_tile_at(&map, x, y)
            .is_some_and(|map_idx| !map.visible_tiles[map_idx])
        {
            continue;
        }
        terminal.background_tiles[idx] = (background_glyph, Some(color));
    }
    terminal.highlight_tiles.clear();

    // All tile layers have been updated, now use their contents to update the terminal tiles
    // Render the glyphs and colors of the terminal tiles
    for (mut sprite, tile, fg, bg) in p.p0().iter_mut() {
        // Tile to update is foreground
        if let Some(_) = fg {
            if let Some(ref mut atlas) = sprite.texture_atlas {
                atlas.index = terminal.foreground_tiles[tile.idx].0;
            }
            sprite.color = terminal.foreground_tiles[tile.idx].1.unwrap();
        }
        // Tile to update is background
        else if let Some(_) = bg {
            if let Some(ref mut atlas) = sprite.texture_atlas {
                atlas.index = terminal.background_tiles[tile.idx].0;
            }
            if let Some(color) = terminal.background_tiles[tile.idx].1 {
                sprite.color = color;
            } else {
                // Do not render background, i.e. black tile
                // Sprite index has already been set to 219 previously
                sprite.color = Color::BLACK;
            }
            // println!("Rendering bg tile: index {}, color {:?}", sprite.color);
        } else {
            panic!("TerminalTile found that is missing an identification of its render layer");
        }
    }
}

/// Formats run progress, ship stats, and recent log entries into sidebar text.
pub fn update_sidebars(
    mut terminal: ResMut<Terminal>,
    time: Res<GameTime>,
    mut log: ResMut<GameLog>,
    progress: Res<RunProgress>,
    items: Res<ItemCatalog>,
    query: Query<(&ShipStats, &GameName, &Inventory), With<Player>>,
) {
    // Player info
    let Ok((ship_stats, name, cargo)) = query.single() else {
        panic!("Found more than one player???");
    };

    // Update top sidebar
    terminal.top_sidebar_text = format!(
        "Turn: {:<6} Depth: {:<4}      Credits: ☼{}",
        time.tick, progress.depth, cargo.credits,
    );

    // Update right sidebar
    for (idx, line) in &mut terminal.right_sidebar_text.iter_mut().enumerate() {
        line.clear();
        line.push_str("  ");
        match idx {
            0 => line.push_str(&format!("{}'s Stats\n", name.name)),
            1 => *line += "\n",
            2 => line.push_str(&format!(
                "Health: {}/{}\n",
                ship_stats.curr_health, ship_stats.max_health
            )),
            3 => line.push_str(&format!("Fuel: {}\n", ship_stats.fuel)),
            4 => line.push_str(&format!("Flying Speed: {}\n", ship_stats.speed)),
            5 => line.push_str(&format!(
                "Storage: {}/{}\n",
                cargo.used_weight(&items),
                cargo.capacity
            )),
            6 => *line += "\n",
            7 => line.push_str(&format!("Armor: {}\n", ship_stats.armor)),
            8 => line.push_str(&format!(
                "Shields: {}/{}\n",
                ship_stats.curr_shields, ship_stats.max_shields
            )), // TODO: Show as fraction
            9 => line.push_str(&format!("Gatling Firerate: {}\n", ship_stats.melee_speed)),
            10 => line.push_str(&format!("Gatling Damage: {}\n", ship_stats.melee_dmg)),
            11 => line.push_str(&format!("Laser Firerate: {}\n", ship_stats.ranged_speed)),
            12 => line.push_str(&format!("Laser Damage: {}\n", ship_stats.ranged_dmg)),
            _ => {}
        }
    }

    // Update bottom sidebar using GameLog
    // let last = (terminal.bottom_sidebar_height - 1) as usize;
    // TODO: Make log start from top of sidebar. Probably need to switch out the loops, iterate
    // over terminal.bottom_sidebar_text instead of log.entries

    // Hacky way to populate game log first time
    if log.entries.len() == 0 {
        log.new_log(String::from("Welcome to Space Trader"), time.tick);
        log.new_log(
            String::from("You can find more info in the README on Github"),
            time.tick,
        );
    }
    'outer: for (idx, s) in log.entries.iter().rev().enumerate() {
        if idx >= terminal.bottom_sidebar_height as usize {
            break 'outer;
        }
        terminal.bottom_sidebar_text[idx] = s.to_string();
    }
}

#[cfg(test)]
mod tests {
    use bevy::asset::AssetPlugin;

    use super::*;
    use crate::{
        catalog::{
            item_catalog::{test_item_catalog, REPAIR_KIT_ID},
            ship_chassis::test_catalog,
        },
        components::rendering::{MainCamera, MouseTooltip},
        systems::{hover_tooltip::map_tooltip, player::init_player},
    };

    #[test]
    fn terminal_keeps_starlight_under_ships_and_applies_highlights_last() {
        let mut map = Map::new(5, 1);
        map.tiles.copy_from_slice(&[
            MapTileType::Star(5800),
            MapTileType::Space,
            MapTileType::Asteroids,
            MapTileType::Planet,
            MapTileType::Wormhole,
        ]);
        map.bake_starlight();
        map.revealed_tiles.fill(true);
        map.visible_tiles.fill(true);
        let starlight = map.starlight_color(1);
        assert_ne!(starlight, Color::BLACK);

        let terminal = Terminal::default();
        let (x, y) = terminal.map_coord_to_term_coord(1, 0);
        let lit_idx = terminal.xy_idx(x, y);
        let mut app = App::new();
        app.insert_resource(map)
            .insert_resource(terminal)
            .add_systems(Update, render_terminal);
        let world = app.world_mut();
        world.spawn((Text2d::default(), TopSidebar));
        let lit_tile = world
            .spawn((
                Sprite::default(),
                TerminalTile { idx: lit_idx },
                BackgroundTile,
            ))
            .id();
        let unlit_tile = world
            .spawn((
                Sprite::default(),
                TerminalTile { idx: lit_idx + 3 },
                BackgroundTile,
            ))
            .id();
        let ship = world
            .spawn((
                Renderable {
                    glyph: '@',
                    fg: Color::WHITE,
                    bg: None,
                    render_order: 0,
                },
                Position { x: 1, y: 0 },
            ))
            .id();

        app.update();
        assert_eq!(
            app.world().get::<Sprite>(lit_tile).unwrap().color,
            starlight
        );
        assert_eq!(
            app.world().get::<Sprite>(unlit_tile).unwrap().color,
            Color::BLACK
        );
        let terminal = app.world().resource::<Terminal>();
        let map = app.world().resource::<Map>();
        for (map_idx, terminal_idx, glyph, foreground) in [
            (0, lit_idx - 1, '$', css::YELLOW),
            (2, lit_idx + 1, 'A', Srgba::hex("#918A80").unwrap()),
            (3, lit_idx + 2, 'O', css::SEA_GREEN),
        ] {
            let background = map.starlight_color(map_idx);
            assert_ne!(background, Color::BLACK);
            assert_eq!(
                terminal.background_tiles[terminal_idx],
                (char_to_cp437('█'), Some(background))
            );
            assert_eq!(
                terminal.foreground_tiles[terminal_idx],
                (char_to_cp437(glyph), Some(foreground.into()))
            );
        }

        let world = app.world_mut();
        world.get_mut::<Renderable>(ship).unwrap().bg = Some(css::BLUE.into());
        world
            .resource_mut::<Terminal>()
            .highlight_tiles(&[(lit_idx, css::PINK.into())]);
        app.update();
        assert_eq!(
            app.world().get::<Sprite>(lit_tile).unwrap().color,
            css::PINK.into()
        );
        app.update();
        assert_eq!(
            app.world().get::<Sprite>(lit_tile).unwrap().color,
            css::BLUE.into()
        );
    }

    #[test]
    fn fog_masks_unseen_cells_and_removes_entities_and_hover_when_sight_is_lost() {
        let terminal = Terminal::default();
        let (width, height) = terminal.get_screen_dim();
        let (x, y) = terminal.map_coord_to_term_coord(1, 0);
        let remembered_cell = terminal.xy_idx(x, y);
        let unseen_cell = terminal.xy_idx(x + 1, y);
        let tile_size = terminal.tile_size as f32;
        let mut window = Window {
            resolution: (width, height).into(),
            ..default()
        };
        window.set_cursor_position(Some(Vec2::new(
            (x as f32 + 0.5) * tile_size,
            ((terminal.terminal_height - y - 1) as f32 + 0.5) * tile_size,
        )));

        let mut map = Map::new(3, 1);
        map.tiles.copy_from_slice(&[
            MapTileType::Star(5800),
            MapTileType::Planet,
            MapTileType::Asteroids,
        ]);
        map.bake_starlight();
        let remembered_light = map.starlight_color(1);
        assert_ne!(map.starlight_color(2), Color::BLACK);
        map.revealed_tiles[1] = true;
        map.visible_tiles[1] = true;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_asset_loader::<bevy::text::FontLoader>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(terminal)
            .add_systems(Update, (map_tooltip, render_terminal).chain());
        let world = app.world_mut();
        world.spawn(window);
        world.spawn((MainCamera, Camera::default(), GlobalTransform::IDENTITY));
        world.spawn((Text2d::default(), TopSidebar));
        let ship = world
            .spawn((
                Position { x: 1, y: 0 },
                GameName {
                    name: "Pirate".to_owned(),
                    l_name: None,
                },
                Renderable {
                    glyph: 'p',
                    fg: Color::WHITE,
                    bg: Some(css::BLUE.into()),
                    render_order: 0,
                },
            ))
            .id();
        map.tile_content[1].push(ship);
        world.insert_resource(map);

        app.update();
        let world = app.world_mut();
        let terminal = world.resource::<Terminal>();
        assert_eq!(
            terminal.foreground_tiles[remembered_cell].0,
            char_to_cp437('p')
        );
        assert_eq!(
            terminal.background_tiles[remembered_cell].1,
            Some(css::PINK.into())
        );
        assert_eq!(terminal.foreground_tiles[unseen_cell].0, char_to_cp437(' '));
        assert_eq!(terminal.background_tiles[unseen_cell].1, Some(Color::BLACK));
        let mut tooltips = world.query_filtered::<&Text2d, With<MouseTooltip>>();
        assert_eq!(tooltips.single(world).unwrap().0, "Pirate");

        world.resource_mut::<Map>().visible_tiles[1] = false;
        world
            .resource_mut::<Terminal>()
            .highlight_tiles(&[(remembered_cell, css::PINK.into())]);
        app.update();

        let world = app.world();
        let terminal = world.resource::<Terminal>();
        assert_eq!(
            terminal.foreground_tiles[remembered_cell],
            (
                char_to_cp437('O'),
                Some(dim_remembered_color(css::SEA_GREEN.into()))
            )
        );
        assert_eq!(
            terminal.background_tiles[remembered_cell].1,
            Some(dim_remembered_color(remembered_light))
        );
        assert!(tooltips.iter(world).next().is_none());
    }

    #[test]
    fn sidebar_shows_current_real_cargo_and_hold_capacity() {
        let mut app = App::new();
        app.init_resource::<Terminal>()
            .init_resource::<GameLog>()
            .init_resource::<RunProgress>()
            .insert_resource(test_catalog(1000))
            .insert_resource(test_item_catalog())
            .insert_resource(GameTime { tick: 0 })
            .add_systems(Startup, init_player)
            .add_systems(Update, update_sidebars);
        app.update();

        let world = app.world_mut();
        let mut cargo = world
            .query_filtered::<&mut Inventory, With<Player>>()
            .single_mut(world)
            .unwrap();
        *cargo = Inventory::with_capacity(200);
        cargo.add("item_scrap", 3);
        cargo.add_hidden(REPAIR_KIT_ID, 1);
        app.update();
        assert_eq!(
            app.world().resource::<Terminal>().right_sidebar_text[5].trim(),
            "Storage: 30/200"
        );
    }
}
