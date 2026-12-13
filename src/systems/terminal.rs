//! Renders the map with a CP437 sprite grid and draws player stats and the game log.

use std::{collections::HashSet, f32::consts::TAU, time::Duration};

use bevy::{color::palettes::css, prelude::*, sprite::Anchor, time::Real};

use super::{
    map::{wall_glyph, Map, MapTileType},
    time::GameTime,
};
use crate::{
    catalog::item_catalog::ItemCatalog,
    components::{
        combat::{PlayerAutofire, Projectile, RangedCharge},
        common::GameName,
        inventory::Inventory,
        map::Position,
        rendering::{
            AnimationTile, BackgroundTile, BottomSidebar, BottomSidebarLine, ForegroundTile,
            ImpactFlash, ImpactKind, MuzzleFlash, ProjectileTile, ProjectileTrail, Renderable,
            RightSidebar, RightSidebarLine, TargetHighlight, TerminalTile, TopSidebar,
        },
        ships::{Player, Ship, ShipStats},
    },
    resources::RunProgress,
    text::{char_to_cp437, default_textstyle},
};

// Layer order for different entities. Tiles at the back, text at the front

const BACKGROUND_LAYER: f32 = 1.0;
const ANIMATION_LAYER: f32 = 2.0;
const PROJECTILE_IMPACT_LAYER: f32 = 2.9;
const PROJECTILE_LAYER: f32 = 3.0;
const FOREGROUND_LAYER: f32 = 4.0;
pub const TEXT_LAYER: f32 = 5.0;

const REMEMBERED_BRIGHTNESS: f32 = 0.25; // Dim remembered but not visible tiles (remaining % of original brightness)
const PROJECTILE_PULSE_HZ: f32 = 4.0;
const PROJECTILE_LANE_OFFSET: f32 = 0.22; // Fraction of a tile
const TRAIL_FADE_LENGTH: Duration = Duration::from_millis(180);
const TRAIL_OPACITY: [f32; ProjectileTrail::MAX_TILES] = [0.85, 0.58, 0.34]; // Nearest to farthest
const MUZZLE_FLASH_LENGTH: Duration = Duration::from_millis(500);
const MUZZLE_FLASH_OPACITY: f32 = 0.8;
const IMPACT_PULSE_HZ: f32 = 6.0;
const IMPACT_COLOR_INTERVAL: Duration = Duration::from_secs(1);
const TARGET_HIGHLIGHT_COLOR: Color = Color::srgba(1.0, 0.78, 0.15, 0.42);

#[derive(Clone, Copy)]
struct ProjectileMark {
    shot: Entity,
    direction: Vec2,
    glyph: usize,
    color: Color,
}

#[derive(Clone, Default)]
struct ProjectileCell {
    marks: [Option<ProjectileMark>; 2],
    impact: Option<Color>,
}

impl ProjectileCell {
    /// Keep the first mark and leave the other slot for an opposing direction.
    /// The caller records heads before trails so a trail cannot replace a head.
    fn add_mark(&mut self, mark: ProjectileMark) {
        match self.marks[0] {
            None => self.marks[0] = Some(mark),
            Some(first) if first.direction.dot(mark.direction) < 0.0 => {
                self.marks[1].get_or_insert(mark);
            }
            _ => {}
        }
    }
}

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
    animation_tiles: Vec<Option<Color>>,
    projectile_tiles: Vec<ProjectileCell>,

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
    /// Creates the fixed 1920 × 1080 game layout with an 80 × 40 map.
    fn default() -> Self {
        const TILE_SIZE: u32 = 20;
        const SCREEN_WIDTH: u32 = 1920;
        const SCREEN_HEIGHT: u32 = 1080;
        const TOP_SIDEBAR_HEIGHT: u32 = 1;
        const BOTTOM_SIDEBAR_HEIGHT: u32 = 13;
        const RIGHT_SIDEBAR_WIDTH: u32 = 16;

        let terminal_width = SCREEN_WIDTH / TILE_SIZE;
        let terminal_height = SCREEN_HEIGHT / TILE_SIZE;
        let cells = (terminal_width * terminal_height) as usize;

        Self {
            tile_size: TILE_SIZE,
            screen_width: SCREEN_WIDTH,
            screen_height: SCREEN_HEIGHT,
            terminal_width,
            terminal_height,
            foreground_tiles: vec![(0, None); cells],
            background_tiles: vec![(0, None); cells],
            animation_tiles: vec![None; cells],
            projectile_tiles: vec![ProjectileCell::default(); cells],
            top_sidebar_height: TOP_SIDEBAR_HEIGHT,
            bottom_sidebar_height: BOTTOM_SIDEBAR_HEIGHT,
            right_sidebar_width: RIGHT_SIDEBAR_WIDTH,

            top_sidebar_text: "This is default text".to_string(),
            bottom_sidebar_text: vec![String::new(); BOTTOM_SIDEBAR_HEIGHT as usize],
            right_sidebar_text: vec![
                String::new();
                (terminal_height - BOTTOM_SIDEBAR_HEIGHT - TOP_SIDEBAR_HEIGHT)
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
            animation_tiles: vec![None; (terminal_width * terminal_height) as usize],
            projectile_tiles: vec![
                ProjectileCell::default();
                (terminal_width * terminal_height) as usize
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

    pub(crate) fn map_view_size(&self) -> (u32, u32) {
        (
            self.terminal_width - self.right_sidebar_width,
            self.terminal_height - self.top_sidebar_height - self.bottom_sidebar_height,
        )
    }

    /// Converts a point on the centered terminal to a cell, counting rows from the bottom.
    pub(crate) fn world_to_cell(&self, position: Vec2) -> Option<(u32, u32)> {
        let size = Vec2::new(self.screen_width as f32, self.screen_height as f32);
        let position = position + size / 2.0;
        if !(position.cmpge(Vec2::ZERO) & position.cmplt(size)).all() {
            return None;
        }
        let cell = (position / self.tile_size as f32).as_uvec2();
        Some((cell.x, cell.y))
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

    fn visible_cell(&self, map: &Map, position: &Position) -> Option<usize> {
        let (x, y) = (position.x as u32, position.y as u32);
        let (view_width, view_height) = self.map_view_size();
        if x >= view_width.min(map.width)
            || y >= view_height.min(map.height)
            || !map.visible_tiles[map.xy_idx(position.x, position.y)]
        {
            return None;
        }
        let (x, y) = self.map_coord_to_term_coord(x, y);
        Some(self.xy_idx(x, y))
    }

    /// Tints the given terminal cells on the animation layer for one frame.
    pub fn highlight_tiles(&mut self, tiles: &[(usize, Color)]) {
        self.highlight_tiles.extend(tiles);
    }
}

/// Spawns the terminal sprite layers and the sidebar text entities.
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
    let (map_width, map_height) = terminal.map_view_size();
    let map_rows = terminal.bottom_sidebar_height..terminal.bottom_sidebar_height + map_height;
    let tile_size = Vec2::splat(terminal.tile_size as f32);

    let mut idx: usize = 0;
    // Order of these loops matters because it sets idx
    for y in (y_min..y_max).step_by(terminal.tile_size as usize) {
        for x in (x_min..x_max).step_by(terminal.tile_size as usize) {
            let (column, row) = terminal.idx_xy(idx as u32);
            let in_map = column < map_width && map_rows.contains(&row);
            let tile_sprite = |layer, sprite| {
                (
                    sprite,
                    Transform::from_xyz(x as f32, y as f32, layer),
                    TerminalTile { idx },
                    Visibility::Hidden,
                )
            };
            let glyph_sprite = |glyph| Sprite {
                color: Color::NONE,
                ..Sprite::from_atlas_image(
                    texture_handle.clone(),
                    TextureAtlas {
                        layout: texture_atlas_layout_handle.clone(),
                        index: char_to_cp437(glyph),
                    },
                )
            };
            // Solid fills must not sample neighboring glyphs when the viewport scales.
            let solid_sprite = || Sprite::from_color(Color::NONE, tile_size);
            commands.spawn((
                tile_sprite(ANIMATION_LAYER, solid_sprite()),
                AnimationTile,
                Name::new("AnimationTile"),
            ));
            if in_map {
                commands.spawn((
                    tile_sprite(FOREGROUND_LAYER, glyph_sprite(' ')),
                    ForegroundTile,
                    Name::new("ForegroundTile"),
                ));
                commands.spawn((
                    tile_sprite(BACKGROUND_LAYER, solid_sprite()),
                    BackgroundTile,
                    Name::new("BackgroundTile"),
                ));
                for lane in 0..2 {
                    commands.spawn((
                        tile_sprite(PROJECTILE_LAYER, glyph_sprite('•')),
                        ProjectileTile::Flight(lane),
                        Name::new("ProjectileTile"),
                    ));
                }
                commands.spawn((
                    tile_sprite(PROJECTILE_IMPACT_LAYER, glyph_sprite('○')),
                    ProjectileTile::Impact,
                    Name::new("ProjectileImpactTile"),
                ));
            }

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

fn pulse(seconds: f32, frequency: f32) -> f32 {
    // Keep pulses visible at their dimmest.
    0.65 + 0.35 * (seconds * frequency * TAU).cos()
}

fn fade_remaining(now: Duration, started_at: Duration, length: Duration) -> Option<f32> {
    let elapsed = now.saturating_sub(started_at);
    (elapsed < length).then(|| 1.0 - elapsed.as_secs_f32() / length.as_secs_f32())
}

/// Clears the previous turn's impact markers when the player commits an action.
pub(crate) fn clear_impact_flashes(
    mut commands: Commands,
    flashes: Query<Entity, With<ImpactFlash>>,
) {
    debug!("---------- Clearing Impact Flashes ----------");

    for entity in &flashes {
        commands.entity(entity).despawn();
    }
}

/// Composites the map and its effects, then updates terminal sprites and text.
pub fn render_terminal(
    mut commands: Commands,
    map: Res<Map>,
    real_time: Res<Time<Real>>,
    mut terminal: ResMut<Terminal>,
    r_query: Query<(&Renderable, &Position), With<Renderable>>,
    projectiles: Query<(Entity, &Position, &ProjectileTrail), With<Projectile>>,
    trails: Query<(Entity, &ProjectileTrail)>,
    muzzle_flashes: Query<(Entity, &MuzzleFlash)>,
    flashes: Query<(Entity, &ImpactFlash)>,
    highlights: Query<(Entity, &TargetHighlight)>,
    ships: Query<(&Position, &ShipStats), With<Ship>>,
    mut split_shots: Local<HashSet<Entity>>,
    mut p: ParamSet<(
        Query<(
            &mut Sprite,
            &mut Visibility,
            &TerminalTile,
            Option<&ForegroundTile>,
            Option<&BackgroundTile>,
            Has<AnimationTile>,
            Option<&ProjectileTile>,
            &mut Anchor,
        )>,
        Query<&mut Text2d, With<TopSidebar>>,
        Query<(&mut Text2d, &RightSidebarLine)>,
        Query<(&mut Text2d, &BottomSidebarLine)>,
    )>,
) {
    trace!("---------- Rendering terminal ----------");

    // Avoid re-running Bevy's text layout when the displayed text hasn't changed.
    let mut top_sidebar = p.p1();
    let mut top_text = top_sidebar.single_mut().unwrap();
    if top_text.0 != terminal.top_sidebar_text {
        top_text.0.clone_from(&terminal.top_sidebar_text);
    }

    // Update text of the right sidebar child lines
    for (mut text, line) in p.p2().iter_mut() {
        if let Some(value) = terminal.right_sidebar_text.get(line.line_idx) {
            if text.0 != *value {
                text.0.clone_from(value);
            }
        }
    }

    // Update text of the bottom sidebar child lines
    for (mut text, line) in p.p3().iter_mut() {
        if let Some(value) = terminal.bottom_sidebar_text.get(line.line_idx) {
            if text.0 != *value {
                text.0.clone_from(value);
            }
        }
    }

    // Reset the layers so unseen or unused cells cannot retain previous effects.
    terminal.animation_tiles.fill(None);
    terminal.projectile_tiles.fill(ProjectileCell::default());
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
            terminal
                .visible_cell(&map, position)
                .map(|idx| (renderable, idx))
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

    let now = real_time.elapsed();
    // Reserve room for heads before drawing trails, even when they share a cell.
    let shot_brightness = pulse(real_time.elapsed_secs(), PROJECTILE_PULSE_HZ);
    let shot_glyph = char_to_cp437('•');
    for (shot, position, trail) in &projectiles {
        if let Some(idx) = terminal.visible_cell(&map, position) {
            let color = Color::linear_rgb(
                trail.color.red * shot_brightness,
                trail.color.green * shot_brightness,
                trail.color.blue * shot_brightness,
            );
            terminal.projectile_tiles[idx].add_mark(ProjectileMark {
                shot,
                direction: trail.direction,
                glyph: shot_glyph,
                color,
            });
        }
    }

    let trail_glyph = char_to_cp437('·');
    for (entity, trail) in &trails {
        let fade = trail.fade_started_at.map_or(Some(1.0), |started_at| {
            fade_remaining(now, started_at, TRAIL_FADE_LENGTH)
        });
        let Some(fade) = fade else {
            commands.entity(entity).despawn();
            continue;
        };
        for (position, opacity) in trail.tiles.iter().zip(TRAIL_OPACITY) {
            if let Some(idx) = terminal.visible_cell(&map, position) {
                let color = trail.color.with_alpha(opacity * fade);
                terminal.projectile_tiles[idx].add_mark(ProjectileMark {
                    shot: entity,
                    direction: trail.direction,
                    glyph: trail_glyph,
                    color: color.into(),
                });
            }
        }
    }

    // If two shots overlap anywhere, offset their whole visible tracks together.
    split_shots.clear();
    for cell in &terminal.projectile_tiles {
        if let [Some(first), Some(second)] = cell.marks {
            split_shots.extend([first.shot, second.shot]);
        }
    }

    // Impact rings render beneath the flight glyphs; the newest impact sequence wins.
    let mut flashes: Vec<_> = flashes.iter().collect();
    flashes.sort_unstable_by_key(|&(entity, flash)| (flash.started_at, entity));
    for (_, flash) in flashes {
        if let Some(idx) = terminal
            .visible_cell(&map, &flash.position)
            .filter(|_| !flash.impacts.is_empty())
        {
            let elapsed = now.saturating_sub(flash.started_at);
            let phase = elapsed.as_millis() / IMPACT_COLOR_INTERVAL.as_millis();
            let index = (phase % flash.impacts.len() as u128) as usize;
            let kind = flash.impacts[index];
            let brightness = pulse(elapsed.as_secs_f32(), IMPACT_PULSE_HZ);
            let color = match kind {
                ImpactKind::Shield => Color::linear_rgb(0.15 * brightness, brightness, brightness),
                ImpactKind::Hull => {
                    Color::linear_rgb(brightness, 0.35 * brightness, 0.05 * brightness)
                }
            };
            terminal.projectile_tiles[idx].impact = Some(color);
        }
    }

    for (entity, highlight) in &highlights {
        let target = ships
            .get(highlight.target)
            .ok()
            .filter(|(_, stats)| stats.curr_health > 0);
        let Some((position, _)) = target.filter(|_| now < highlight.expires_at) else {
            commands.entity(entity).remove::<TargetHighlight>();
            continue;
        };
        if let Some(idx) = terminal.visible_cell(&map, position) {
            terminal.animation_tiles[idx] = Some(TARGET_HIGHLIGHT_COLOR);
        }
    }

    for (entity, flash) in &muzzle_flashes {
        let Some(fade) = fade_remaining(now, flash.started_at, MUZZLE_FLASH_LENGTH) else {
            commands.entity(entity).despawn();
            continue;
        };
        if let Some(idx) = terminal.visible_cell(&map, &flash.position) {
            terminal.animation_tiles[idx] =
                Some(flash.color.with_alpha(MUZZLE_FLASH_OPACITY * fade).into());
        }
    }

    // One-frame requests (such as hover) take precedence over timed highlights.
    for highlight_idx in 0..terminal.highlight_tiles.len() {
        let (idx, color) = terminal.highlight_tiles[highlight_idx];
        if idx >= terminal.animation_tiles.len() {
            continue;
        }
        let (x, y) = terminal.idx_xy(idx as u32);
        if terminal
            .map_tile_at(&map, x, y)
            .is_some_and(|map_idx| !map.visible_tiles[map_idx])
        {
            continue;
        }
        terminal.animation_tiles[idx] = Some(color);
    }
    terminal.highlight_tiles.clear();

    let impact_glyph = char_to_cp437('○');
    for (mut sprite, mut visibility, tile, fg, bg, animation, projectile, mut anchor) in
        p.p0().iter_mut()
    {
        let idx = tile.idx;
        let (glyph, color) = if fg.is_some() {
            let (glyph, color) = terminal.foreground_tiles[idx];
            (glyph, color.unwrap_or(Color::NONE))
        } else if bg.is_some() {
            let (glyph, color) = terminal.background_tiles[idx];
            (glyph, color.unwrap_or(Color::BLACK))
        } else if animation {
            (
                background_glyph,
                terminal.animation_tiles[idx].unwrap_or(Color::NONE),
            )
        } else if let Some(projectile) = projectile {
            let cell = &terminal.projectile_tiles[idx];
            match projectile {
                ProjectileTile::Flight(lane) => {
                    let mark = cell.marks[*lane];
                    let offset = mark.filter(|mark| split_shots.contains(&mark.shot)).map_or(
                        Anchor::CENTER,
                        |mark| {
                            // The anchor moves opposite the glyph, toward the left of travel.
                            Anchor(
                                Vec2::new(-mark.direction.y, mark.direction.x)
                                    * PROJECTILE_LANE_OFFSET,
                            )
                        },
                    );
                    if *anchor != offset {
                        *anchor = offset;
                    }
                    mark.map_or((space_glyph, Color::NONE), |mark| (mark.glyph, mark.color))
                }
                ProjectileTile::Impact => (impact_glyph, cell.impact.unwrap_or(Color::NONE)),
            }
        } else {
            panic!("TerminalTile found that is missing an identification of its render layer");
        };
        // The camera clears to black. Blank glyphs and transparent effects also
        // don't need to be extracted, sorted, or drawn.
        let hidden =
            glyph == space_glyph || color.alpha() == 0.0 || (bg.is_some() && color == Color::BLACK);
        visibility.set_if_neq(if hidden {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });

        if sprite.color != color {
            sprite.color = color;
        }
        if sprite
            .texture_atlas
            .as_ref()
            .is_some_and(|atlas| atlas.index != glyph)
        {
            sprite.texture_atlas.as_mut().unwrap().index = glyph;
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
    query: Query<
        (
            &ShipStats,
            &GameName,
            &Inventory,
            Option<&PlayerAutofire>,
            Option<&RangedCharge>,
        ),
        With<Player>,
    >,
    targets: Query<(&GameName, &ShipStats), With<Ship>>,
) {
    // Player info
    let Ok((ship_stats, name, cargo, autofire, charge)) = query.single() else {
        panic!("Found more than one player???");
    };

    // Update top sidebar
    terminal.top_sidebar_text = format!(
        "Turn: {:<6} Depth: {:<4}      Credits: ☼{}",
        time.tick, progress.depth, cargo.credits,
    );

    let enabled = autofire.is_none_or(|settings| settings.enabled);
    let target_name = |entity| {
        targets
            .get(entity)
            .ok()
            .filter(|(_, stats)| stats.curr_health > 0)
            .map(|(name, _)| name.name.as_str())
    };
    let priority_name = autofire
        .and_then(|settings| settings.priority)
        .and_then(target_name);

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
            11 => line.push_str(&format!(
                "Laser Charge: {} ticks\n",
                ship_stats.ranged_speed
            )),
            12 => line.push_str(&format!("Laser Damage: {}\n", ship_stats.ranged_dmg)),
            13 if ship_stats.ranged_range == 0 => line.push_str("Autofire: Unarmed\n"),
            13 => line.push_str(if enabled {
                "Autofire: ON [F]\n"
            } else {
                "Autofire: OFF [F]\n"
            }),
            14 if ship_stats.ranged_range > 0 => {
                line.push_str(&format!(
                    "Priority [X]: {}\n",
                    priority_name.unwrap_or("Auto")
                ));
            }
            15 if enabled && ship_stats.ranged_range > 0 => {
                if let Some(charge) = charge {
                    let remaining = charge.ready_tick.saturating_sub(time.tick);
                    line.push_str(&format!("Charging: {remaining} ticks\n"));
                } else {
                    line.push_str("Charge: Idle\n");
                }
            }
            16 if enabled => {
                if let Some(name) = charge.and_then(|charge| target_name(charge.target)) {
                    line.push_str(&format!("Firing at: {name}\n"));
                }
            }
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
    use bevy::{
        asset::AssetPlugin,
        camera::{CameraProjection, RenderTargetInfo},
        window::{PrimaryWindow, WindowResolution},
    };

    use super::*;
    use crate::{
        catalog::{
            item_catalog::{test_item_catalog, REPAIR_KIT_ID},
            ship_chassis::test_catalog,
        },
        components::rendering::{MainCamera, MouseTooltip},
        geometry::GridRay,
        systems::{camera::fit_camera_viewport, hover_tooltip::map_tooltip, player::init_player},
    };

    #[test]
    fn terminal_uses_the_atlas_only_for_glyphs() {
        let terminal = Terminal::default();
        let size = Vec2::splat(terminal.tile_size as f32);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<Font>()
            .init_asset::<TextureAtlasLayout>()
            .insert_resource(terminal)
            .add_systems(Startup, init_terminal);
        app.update();

        let world = app.world_mut();
        let mut fills =
            world.query_filtered::<&Sprite, Or<(With<BackgroundTile>, With<AnimationTile>)>>();
        assert!(fills.iter(world).next().is_some());
        assert!(fills
            .iter(world)
            .all(|sprite| { sprite.texture_atlas.is_none() && sprite.custom_size == Some(size) }));
        let mut glyphs = world.query_filtered::<&Sprite, With<ForegroundTile>>();
        assert!(glyphs.iter(world).next().unwrap().texture_atlas.is_some());
    }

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
            .init_resource::<Time<Real>>()
            .add_systems(Update, render_terminal);
        let world = app.world_mut();
        let sidebar = world.spawn((Text2d::default(), TopSidebar)).id();
        let lit_tile = world
            .spawn((
                Sprite::default(),
                TerminalTile { idx: lit_idx },
                BackgroundTile,
            ))
            .id();
        let lit_animation = world
            .spawn((
                Sprite::default(),
                TerminalTile { idx: lit_idx },
                AnimationTile,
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
            app.world().get::<Visibility>(lit_tile),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            app.world().get::<Visibility>(unlit_tile),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            app.world().get::<Visibility>(lit_animation),
            Some(&Visibility::Hidden)
        );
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
            app.world().get::<Sprite>(lit_animation).unwrap().color,
            css::PINK.into()
        );
        assert_eq!(
            app.world().get::<Visibility>(lit_animation),
            Some(&Visibility::Inherited)
        );
        let world = app.world();
        let sprite_changed_at = world
            .entity(lit_tile)
            .get_ref::<Sprite>()
            .unwrap()
            .last_changed();
        let text_changed_at = world
            .entity(sidebar)
            .get_ref::<Text2d>()
            .unwrap()
            .last_changed();
        app.update();
        let world = app.world();
        assert_eq!(
            world.get::<Visibility>(lit_animation),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            world
                .entity(lit_tile)
                .get_ref::<Sprite>()
                .unwrap()
                .last_changed(),
            sprite_changed_at
        );
        assert_eq!(
            world
                .entity(sidebar)
                .get_ref::<Text2d>()
                .unwrap()
                .last_changed(),
            text_changed_at
        );
        assert_eq!(
            app.world().get::<Sprite>(lit_tile).unwrap().color,
            css::BLUE.into()
        );
        app.update();
        assert_eq!(
            app.world().get::<Sprite>(lit_animation).unwrap().color,
            Color::NONE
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
        let window_size = UVec2::new(3440, 1440);
        let scale_factor = 2.0;
        let mut window = Window {
            resolution: WindowResolution::new(window_size.x, window_size.y)
                .with_scale_factor_override(scale_factor),
            ..default()
        };
        // A 2560 × 1440 viewport centered on an ultrawide display with HiDPI scaling.
        let logical_viewport_scale = (1440.0 / height as f32) / scale_factor;
        window.set_cursor_position(Some(Vec2::new(
            220.0 + (x as f32 + 0.5) * tile_size * logical_viewport_scale,
            ((terminal.terminal_height - y - 1) as f32 + 0.5) * tile_size * logical_viewport_scale,
        )));
        let mut camera = Camera::default();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: window_size,
            scale_factor,
        });
        let mut projection = OrthographicProjection::default_2d();
        projection.update(width as f32, height as f32);
        camera.computed.clip_from_view = projection.get_clip_from_view();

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
            .add_systems(
                Update,
                (fit_camera_viewport, map_tooltip, render_terminal).chain(),
            );
        let world = app.world_mut();
        let window = world.spawn((window, PrimaryWindow)).id();
        let camera = world
            .spawn((MainCamera, camera, GlobalTransform::IDENTITY))
            .id();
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
        let viewport = world
            .get::<Camera>(camera)
            .unwrap()
            .viewport
            .as_ref()
            .unwrap();
        assert_eq!(viewport.physical_size, UVec2::new(2560, 1440));
        assert_eq!(viewport.physical_position, UVec2::new(440, 0));
        let terminal = world.resource::<Terminal>();
        assert_eq!(
            terminal.foreground_tiles[remembered_cell].0,
            char_to_cp437('p')
        );
        assert_eq!(
            terminal.animation_tiles[remembered_cell],
            Some(css::PINK.into())
        );
        assert_eq!(terminal.foreground_tiles[unseen_cell].0, char_to_cp437(' '));
        assert_eq!(terminal.background_tiles[unseen_cell].1, Some(Color::BLACK));
        let mut tooltips = world.query_filtered::<&Text2d, With<MouseTooltip>>();
        assert_eq!(tooltips.single(world).unwrap().0, "Pirate");

        let cursor = world.get::<Window>(window).unwrap().cursor_position();
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(Some(Vec2::new(200.0, 100.0)));
        app.update();
        assert!(tooltips.iter(app.world()).next().is_none());
        let world = app.world_mut();
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(cursor);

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
        assert_eq!(terminal.animation_tiles[remembered_cell], None);
        assert!(tooltips.iter(world).next().is_none());
    }

    #[test]
    fn combat_effects_share_cells_with_ships_and_animate_in_real_time() {
        let mut map = Map::new(3, 1);
        map.tiles.fill(MapTileType::Space);
        map.revealed_tiles.fill(true);
        map.visible_tiles.fill(true);
        let terminal = Terminal::default();
        let (x, y) = terminal.map_coord_to_term_coord(1, 0);
        let cell = terminal.xy_idx(x, y);
        let mut app = App::new();
        app.insert_resource(map)
            .insert_resource(terminal)
            .init_resource::<Time<Real>>()
            .add_systems(Update, render_terminal);
        let world = app.world_mut();
        world.spawn((Text2d::default(), TopSidebar));
        let (_, stats, _, _) = test_catalog(1000)
            .get(crate::catalog::ship_chassis::INITIAL_PLAYER_CHASSIS)
            .unwrap()
            .spawn_components();
        let position = Position { x: 1, y: 0 };
        let target = world
            .spawn((
                Ship,
                stats,
                position.clone(),
                Renderable {
                    glyph: 'p',
                    fg: Color::WHITE,
                    bg: None,
                    render_order: 0,
                },
            ))
            .id();
        let observer = world
            .spawn(TargetHighlight {
                target,
                expires_at: Duration::from_secs(3),
            })
            .id();
        let origin = Position { x: 0, y: 0 };
        let shot_color = LinearRgba::rgb(0.13, 0.55, 1.0);
        let mut trail = ProjectileTrail::new(shot_color, &origin, &position);
        trail.record(origin.clone());
        let muzzle = world
            .spawn(MuzzleFlash {
                position: origin.clone(),
                color: shot_color,
                started_at: Duration::ZERO,
            })
            .id();
        let projectile = world
            .spawn((
                position.clone(),
                Projectile {
                    target,
                    shooter_name: "Test ship".to_owned(),
                    ray: GridRay::toward(&origin, &position),
                    remaining_range: 2,
                    tiles_per_tick: 1,
                    damage: 1,
                },
                trail,
            ))
            .id();

        app.update();
        let terminal = app.world().resource::<Terminal>();
        let bright = terminal.projectile_tiles[cell].marks[0].unwrap();
        assert_eq!(bright.glyph, char_to_cp437('•'));
        assert_eq!(bright.color.to_linear(), shot_color);
        assert_eq!(
            terminal.projectile_tiles[cell - 1].marks[0].unwrap().glyph,
            char_to_cp437('·')
        );
        assert_eq!(
            terminal.animation_tiles[cell - 1],
            Some(shot_color.with_alpha(MUZZLE_FLASH_OPACITY).into())
        );
        assert_eq!(terminal.foreground_tiles[cell].0, char_to_cp437('p'));
        assert_eq!(terminal.animation_tiles[cell], Some(TARGET_HIGHLIGHT_COLOR));

        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_millis(125));
        app.world_mut().get_mut::<Position>(target).unwrap().x = 2;
        app.world_mut().resource_mut::<Map>().visible_tiles[0] = false;
        app.update();
        let terminal = app.world().resource::<Terminal>();
        let dim = terminal.projectile_tiles[cell].marks[0]
            .unwrap()
            .color
            .to_linear();
        assert!(dim.red > 0.0);
        assert!(dim.red < bright.color.to_linear().red);
        assert!(terminal.projectile_tiles[cell - 1].marks[0].is_none());
        assert_eq!(terminal.animation_tiles[cell - 1], None);
        assert_eq!(terminal.animation_tiles[cell], None);
        assert_eq!(
            terminal.animation_tiles[cell + 1],
            Some(TARGET_HIGHLIGHT_COLOR)
        );

        let world = app.world_mut();
        let started_at = world.resource::<Time<Real>>().elapsed();
        let flash = world
            .spawn(ImpactFlash {
                position,
                started_at,
                impacts: vec![ImpactKind::Shield, ImpactKind::Hull],
            })
            .id();
        app.update();
        let tile = &app.world().resource::<Terminal>().projectile_tiles[cell];
        let color = tile.impact.unwrap();
        assert!(color.to_linear().blue > color.to_linear().red);
        assert_eq!(tile.marks[0].unwrap().glyph, char_to_cp437('•'));

        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(IMPACT_COLOR_INTERVAL);
        app.update();
        assert!(app.world().get_entity(muzzle).is_err());
        let color = app.world().resource::<Terminal>().projectile_tiles[cell]
            .impact
            .unwrap();
        assert!(color.to_linear().red > color.to_linear().blue);

        let world = app.world_mut();
        let now = world.resource::<Time<Real>>().elapsed();
        world
            .entity_mut(projectile)
            .remove::<(Projectile, Position)>();
        world
            .get_mut::<ProjectileTrail>(projectile)
            .unwrap()
            .fade_started_at = Some(now);
        world.resource_mut::<Map>().visible_tiles[0] = true;
        app.update();
        assert!(app.world().resource::<Terminal>().projectile_tiles[cell - 1].marks[0].is_some());

        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(3));
        app.update();
        let world = app.world();
        assert!(world.get_entity(flash).is_ok());
        assert!(world.resource::<Terminal>().projectile_tiles[cell]
            .impact
            .is_some());
        assert!(world.get_entity(projectile).is_err());
        assert!(world.get::<TargetHighlight>(observer).is_none());
        assert_eq!(world.resource::<Terminal>().animation_tiles[cell + 1], None);
    }

    #[test]
    fn opposing_projectiles_draw_both_heads_and_keep_their_trails_offset() {
        let mut map = Map::new(3, 1);
        map.tiles.fill(MapTileType::Space);
        map.revealed_tiles.fill(true);
        map.visible_tiles.fill(true);
        let terminal = Terminal::default();
        let (x, y) = terminal.map_coord_to_term_coord(1, 0);
        let center = terminal.xy_idx(x, y);
        let mut app = App::new();
        app.insert_resource(map)
            .insert_resource(terminal)
            .init_resource::<Time<Real>>()
            .add_systems(Update, render_terminal);
        let world = app.world_mut();
        let target = world.spawn((Text2d::default(), TopSidebar)).id();
        let position = Position { x: 1, y: 0 };
        let mut shots = Vec::new();
        for (x, color) in [(0, LinearRgba::BLUE), (2, LinearRgba::rgb(1.0, 0.5, 0.0))] {
            let origin = Position { x, y: 0 };
            let mut trail = ProjectileTrail::new(color, &origin, &position);
            trail.record(origin.clone());
            shots.push(
                world
                    .spawn((
                        Projectile {
                            target,
                            shooter_name: "Test ship".to_owned(),
                            ray: GridRay::toward(&origin, &position),
                            remaining_range: 2,
                            tiles_per_tick: 1,
                            damage: 1,
                        },
                        position.clone(),
                        trail,
                    ))
                    .id(),
            );
        }
        let mut lanes = Vec::new();
        for idx in [center - 1, center, center + 1] {
            lanes.push([0, 1].map(|lane| {
                world
                    .spawn((
                        Sprite::default(),
                        Anchor::CENTER,
                        TerminalTile { idx },
                        ProjectileTile::Flight(lane),
                    ))
                    .id()
            }));
        }

        app.update();
        let world = app.world();
        for (sprite, anchor) in lanes[1].map(|entity| {
            (
                world.get::<Sprite>(entity).unwrap(),
                world.get::<Anchor>(entity).unwrap(),
            )
        }) {
            // Blue travels east (positive anchor moves it down); amber travels west.
            let expected = if sprite.color.to_linear().blue > 0.0 {
                1.0
            } else {
                -1.0
            };
            assert_ne!(sprite.color, Color::NONE);
            assert_eq!(anchor.0, Vec2::new(0.0, expected * PROJECTILE_LANE_OFFSET));
        }
        assert_eq!(
            world.get::<Anchor>(lanes[0][0]).unwrap().0.y,
            PROJECTILE_LANE_OFFSET
        );
        assert_eq!(
            world.get::<Anchor>(lanes[2][0]).unwrap().0.y,
            -PROJECTILE_LANE_OFFSET
        );

        let world = app.world_mut();
        world.get_mut::<Position>(shots[1]).unwrap().x = 0;
        app.update();
        let world = app.world();
        let terminal = world.resource::<Terminal>();
        let [Some(head), Some(trail)] = terminal.projectile_tiles[center - 1].marks else {
            panic!("the westbound head and eastbound trail should both be visible");
        };
        assert_eq!(head.glyph, char_to_cp437('•'));
        assert_eq!(trail.glyph, char_to_cp437('·'));

        app.world_mut().despawn(shots[1]);
        app.update();
        let world = app.world();
        assert_eq!(*world.get::<Anchor>(lanes[1][0]).unwrap(), Anchor::CENTER);
        assert_eq!(world.get::<Sprite>(lanes[1][1]).unwrap().color, Color::NONE);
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
