//! Turning pixel scroll deltas into whole Cua lines with a remainder.

const PIXELS_PER_LINE: f64 = 40.0;

/// Whole lines to send and the pixels left over.
pub(crate) struct Lines {
    pub(crate) dx: f64,
    pub(crate) dy: f64,
}

/// The scroll remainder kept across events.
#[derive(Default)]
pub(crate) struct ScrollState {
    x: f64,
    y: f64,
}

impl ScrollState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn clear(&mut self) {
        self.x = 0.0;
        self.y = 0.0;
    }

    pub(crate) fn add(&mut self, dx: f64, dy: f64) -> Lines {
        if self.x * dx < 0.0 {
            self.x = 0.0;
        }
        if self.y * dy < 0.0 {
            self.y = 0.0;
        }
        self.x += dx;
        self.y += dy;
        let lines_x = (self.x / PIXELS_PER_LINE).trunc();
        let lines_y = (self.y / PIXELS_PER_LINE).trunc();
        self.x -= lines_x * PIXELS_PER_LINE;
        self.y -= lines_y * PIXELS_PER_LINE;
        Lines {
            dx: lines_x,
            dy: lines_y,
        }
    }
}
