//! Components that identify terminal layers, sidebar text, and visible map entities.

use std::{collections::VecDeque, time::Duration};

use bevy::prelude::*;

use super::map::Position;

// Component attached to the 2D camera to make it easily identifiable
#[derive(Component)]
pub struct MainCamera;

/// Component used to identify what to draw to terminal (i.e map tiles)
#[derive(Component)]
pub struct TerminalTile {
    pub idx: usize, // Index of the tile (used to place it correctly on the screen)
}

#[derive(Component)]
pub struct ForegroundTile;

#[derive(Component)]
pub struct BackgroundTile;

#[derive(Component)]
pub(crate) struct AnimationTile;

#[derive(Component)]
pub(crate) enum ProjectileTile {
    Flight(usize),
    Impact,
}

/// Shot color and the last few tiles the projectile left, nearest first.
#[derive(Component)]
pub(crate) struct ProjectileTrail {
    pub color: LinearRgba,
    pub direction: Vec2,
    pub tiles: VecDeque<Position>,
    pub fade_started_at: Option<Duration>,
}

impl ProjectileTrail {
    pub(crate) const MAX_TILES: usize = 3;

    pub(crate) fn new(color: LinearRgba, origin: &Position, aim: &Position) -> Self {
        let dx = i64::from(aim.x) - i64::from(origin.x);
        let dy = i64::from(aim.y) - i64::from(origin.y);
        Self {
            color,
            direction: Vec2::new(dx as f32, dy as f32).normalize_or_zero(),
            tiles: VecDeque::with_capacity(Self::MAX_TILES),
            fade_started_at: None,
        }
    }

    pub(crate) fn record(&mut self, position: Position) {
        if self.tiles.len() == Self::MAX_TILES {
            self.tiles.pop_back();
        }
        self.tiles.push_front(position);
    }
}

/// A brief tint at the tile from which a shot was launched.
#[derive(Component)]
pub(crate) struct MuzzleFlash {
    pub position: Position,
    pub color: LinearRgba,
    pub started_at: Duration,
}

/// A temporary tile highlight that follows a ship.
#[derive(Component)]
pub(crate) struct TargetHighlight {
    pub target: Entity,
    pub expires_at: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImpactKind {
    Shield,
    Hull,
}

/// Ordered projectile impacts at a tile, displayed until the player spends another turn.
#[derive(Component)]
pub(crate) struct ImpactFlash {
    pub position: Position,
    pub started_at: Duration,
    pub impacts: Vec<ImpactKind>,
}

// struct LeftSidebarText;

/// Component to identify the RightSidebar entity
#[derive(Component)]
pub struct RightSidebar;

/// Component to identify the BottomSidebar entity
#[derive(Component)]
pub struct BottomSidebar;

/// Component to identify the TopSidebar entity
#[derive(Component)]
pub struct TopSidebar;

/// Component to identify individual text lines in the RightSidebar
#[derive(Component)]
pub struct RightSidebarLine {
    pub line_idx: usize,
}

/// Component to identify individual text lines in the BottomSidebar
#[derive(Component)]
pub struct BottomSidebarLine {
    pub line_idx: usize,
}

/// Component that identifies entities that should be rendered to the terminal
/// Not all Renderables have a background color (ex: Player)
#[derive(Component, Reflect)]

pub struct Renderable {
    pub glyph: char,
    pub fg: Color,
    pub bg: Option<Color>,
    pub render_order: i32, // Lower means higher render priority (Player Sprite has 0)
}

/// Component that identifies an Entity as being the tooltip when the mouse hovers over something
/// on the map
#[derive(Component)]
pub struct MouseTooltip;
