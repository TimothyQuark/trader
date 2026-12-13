//! Rectangle and line geometry for the tile grid.

use crate::components::map::Position;

/// An axis-aligned rectangle on the tile grid.
#[derive(PartialEq, Copy, Clone)]
pub struct Rect {
    pub x1: i32,
    pub x2: i32,
    pub y1: i32,
    pub y2: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect {
            x1: x,
            y1: y,
            x2: x + w,
            y2: y + h,
        }
    }

    // Returns true if this overlaps with other
    #[allow(dead_code)]
    pub fn intersect(&self, other: &Rect) -> bool {
        self.x1 <= other.x2 && self.x2 >= other.x1 && self.y1 <= other.y2 && self.y2 >= other.y1
    }

    #[allow(dead_code)]
    pub fn center(&self) -> (i32, i32) {
        // Dividing an odd i32 by 2 will result in fraction, which will be cut off
        // So add 1 to get the true center of rooms.
        ((self.x1 + self.x2 + 1) / 2, (self.y1 + self.y2 + 1) / 2)
    }
}

/// A Bresenham line that keeps stepping in the same direction past its aim tile.
pub(crate) struct GridRay {
    dx: i64,
    dy: i64,
    step_x: i32,
    step_y: i32,
    error: i64,
}

impl GridRay {
    pub(crate) fn toward(origin: &Position, aim: &Position) -> Self {
        debug_assert_ne!(origin, aim);
        let delta_x = i64::from(aim.x) - i64::from(origin.x);
        let delta_y = i64::from(aim.y) - i64::from(origin.y);
        let dx = delta_x.abs();
        let dy = -delta_y.abs();
        Self {
            dx,
            dy,
            step_x: delta_x.signum() as i32,
            step_y: delta_y.signum() as i32,
            error: dx + dy,
        }
    }

    pub(crate) fn next_tile(&mut self, current: &Position) -> Position {
        let mut next = current.clone();
        let error = 2 * self.error;
        if error >= self.dy {
            self.error += self.dy;
            next.x += self.step_x;
        }
        if error <= self.dx {
            self.error += self.dx;
            next.y += self.step_y;
        }
        next
    }
}
