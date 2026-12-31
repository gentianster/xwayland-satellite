//! Clamping of client-requested X11 toplevel geometry to an output's work area.
//!
//! X11 clients may restore a saved geometry that no longer fits the current
//! output layout (e.g. a window spanning the whole X root), leaving its title
//! bar off screen where it cannot be grabbed. Requests that already fit are
//! passed through untouched; maximize/fullscreen go through `_NET_WM_STATE`
//! and the compositor, never through this clamp.

use crate::xstate::WindowDims;

/// A rectangle in X11 root coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn contains_point(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }

    fn overlap_area(&self, other: &Rect) -> i64 {
        let w = (self.x + self.width).min(other.x + other.width) - self.x.max(other.x);
        let h = (self.y + self.height).min(other.y + other.height) - self.y.max(other.y);
        if w <= 0 || h <= 0 {
            0
        } else {
            i64::from(w) * i64::from(h)
        }
    }
}

impl From<WindowDims> for Rect {
    fn from(d: WindowDims) -> Self {
        Self {
            x: d.x.into(),
            y: d.y.into(),
            width: d.width.into(),
            height: d.height.into(),
        }
    }
}

impl From<Rect> for WindowDims {
    fn from(r: Rect) -> Self {
        let clamp_i16 = |v: i32| v.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
        let clamp_u16 = |v: i32| v.clamp(1, u16::MAX.into()) as u16;
        Self {
            x: clamp_i16(r.x),
            y: clamp_i16(r.y),
            width: clamp_u16(r.width),
            height: clamp_u16(r.height),
        }
    }
}

/// Shrinks `req` to fit `work` and then translates it so it lies entirely
/// inside `work` (in particular its top edge, where the title bar is).
/// A request that already fits is returned unchanged.
pub(crate) fn clamp_to_work_area(req: Rect, work: Rect) -> Rect {
    if work.width <= 0 || work.height <= 0 {
        return req;
    }
    let width = req.width.min(work.width);
    let height = req.height.min(work.height);
    let axis = |pos: i32, len: i32, start: i32, work_len: i32| {
        if pos + len > start + work_len {
            start + work_len - len
        } else if pos < start {
            start
        } else {
            pos
        }
    };
    Rect {
        x: axis(req.x, width, work.x, work.width),
        y: axis(req.y, height, work.y, work.height),
        width,
        height,
    }
}

/// Selects the work area a request is clamped against: the output containing
/// the requested position, else the window's current output, else the output
/// overlapping the request the most, else the first output.
pub(crate) fn select_work_area(req: Rect, current: Option<Rect>, outputs: &[Rect]) -> Option<Rect> {
    outputs
        .iter()
        .find(|o| o.contains_point(req.x, req.y))
        .copied()
        .or(current)
        .or_else(|| {
            outputs
                .iter()
                .copied()
                .filter(|o| o.overlap_area(&req) > 0)
                .max_by_key(|o| o.overlap_area(&req))
        })
        .or_else(|| outputs.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    // A layout like the one Resolve was restored into: a 5160 wide X root,
    // with the main display below a smaller one.
    const MAIN: Rect = rect(0, 1103, 3840, 2160);
    const SIDE: Rect = rect(3840, 0, 1320, 1103);

    #[test]
    fn oversized_request_is_shrunk() {
        let out = clamp_to_work_area(rect(0, 1103, 5160, 2160), MAIN);
        assert_eq!(out, rect(0, 1103, 3840, 2160));
        let out = clamp_to_work_area(rect(100, 1200, 8000, 5000), MAIN);
        assert_eq!(out, MAIN);
    }

    #[test]
    fn overflowing_position_is_translated() {
        // Top edge above the work area: moved down so the title bar is inside.
        let out = clamp_to_work_area(rect(200, 900, 800, 600), MAIN);
        assert_eq!(out, rect(200, 1103, 800, 600));
        // Past the bottom-right corner.
        let out = clamp_to_work_area(rect(3500, 3000, 800, 600), MAIN);
        assert_eq!(out, rect(3040, 2663, 800, 600));
        // Past the left edge.
        let out = clamp_to_work_area(rect(-300, 1500, 800, 600), MAIN);
        assert_eq!(out, rect(0, 1500, 800, 600));
        // Oversized and offset: shrunk, then fully inside.
        let out = clamp_to_work_area(rect(500, 500, 5160, 2160), MAIN);
        assert_eq!(out, MAIN);
    }

    #[test]
    fn fitting_request_passes_through() {
        for req in [
            rect(10, 1200, 800, 600),
            MAIN,
            rect(0, 1103, 1, 1),
            rect(3040, 2663, 800, 600),
        ] {
            assert_eq!(clamp_to_work_area(req, MAIN), req);
        }
    }

    #[test]
    fn empty_work_area_is_ignored() {
        let req = rect(0, 0, 5160, 2160);
        assert_eq!(clamp_to_work_area(req, rect(0, 0, 0, 0)), req);
    }

    #[test]
    fn output_containing_position_wins() {
        let outputs = [SIDE, MAIN];
        assert_eq!(
            select_work_area(rect(0, 1103, 5160, 2160), Some(SIDE), &outputs),
            Some(MAIN)
        );
        assert_eq!(
            select_work_area(rect(4000, 10, 500, 500), None, &outputs),
            Some(SIDE)
        );
    }

    #[test]
    fn fallbacks_when_position_is_off_every_output() {
        let outputs = [SIDE, MAIN];
        // Current output beats overlap.
        assert_eq!(
            select_work_area(rect(-100, 1200, 500, 500), Some(SIDE), &outputs),
            Some(SIDE)
        );
        // Otherwise the most overlapped output.
        assert_eq!(
            select_work_area(rect(-100, 1200, 500, 500), None, &outputs),
            Some(MAIN)
        );
        // Otherwise the first output.
        assert_eq!(
            select_work_area(rect(-9000, -9000, 10, 10), None, &outputs),
            Some(SIDE)
        );
        assert_eq!(select_work_area(rect(0, 0, 10, 10), None, &[]), None);
    }

    #[test]
    fn window_dims_round_trip() {
        let dims = WindowDims {
            x: -5,
            y: 1103,
            width: 5160,
            height: 2160,
        };
        assert_eq!(WindowDims::from(Rect::from(dims)), dims);
    }
}
