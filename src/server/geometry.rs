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

impl Rect {
    /// Whether `other` lies entirely inside `self`.
    pub fn contains_rect(&self, other: &Rect) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.x + other.width <= self.x + self.width
            && other.y + other.height <= self.y + self.height
    }

    fn area(&self) -> i64 {
        i64::from(self.width.max(0)) * i64::from(self.height.max(0))
    }
}

/// Selects the work area a request is clamped against:
/// 1. an output whose work area already holds the whole request (the clamp
///    is then a no-op, so fitting requests pass through);
/// 2. otherwise the primary output, so a restored geometry that does not fit
///    any single output lands on the main display rather than on whichever
///    output its top-left corner happens to touch;
/// 3. without a primary output, the output containing the requested
///    position, else the window's current output, else the output
///    overlapping the request the most, else the first output.
pub(crate) fn select_work_area(
    req: Rect,
    current: Option<Rect>,
    primary: Option<Rect>,
    outputs: &[Rect],
) -> Option<Rect> {
    outputs
        .iter()
        .find(|o| o.contains_rect(&req))
        .copied()
        .or(primary)
        .or_else(|| {
            outputs
                .iter()
                .find(|o| o.contains_point(req.x, req.y))
                .copied()
        })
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

/// The fullscreen heuristic for a newly mapped window that sets no
/// `_NET_WM_STATE`: games often just create a window the size of an output.
/// `req` and `outputs` are in X11 root coordinates. The window must be exactly
/// an output's size and sit either on that output's origin or at the root
/// origin (clients that never position their window). A restored floating
/// geometry that merely happens to be output-sized but lies elsewhere, such
/// as Resolve's 5160x2160+0+1103, stays a normal window.
pub(crate) fn looks_fullscreen(req: Rect, outputs: &[Rect]) -> bool {
    outputs.iter().any(|o| {
        (o.width, o.height) == (req.width, req.height)
            && ((o.x, o.y) == (req.x, req.y) || (req.x, req.y) == (0, 0))
    })
}

/// Picks the primary output among `outputs` (name, rect): the one named
/// `configured` if given and present, else the largest one (the first in
/// order on ties).
pub(crate) fn select_primary<'a>(
    configured: Option<&str>,
    outputs: impl IntoIterator<Item = (Option<&'a str>, Rect)>,
) -> Option<Rect> {
    let outputs = outputs.into_iter().collect::<Vec<_>>();
    if let Some(name) = configured
        && let Some((_, rect)) = outputs.iter().find(|(n, _)| *n == Some(name))
    {
        return Some(*rect);
    }
    // max_by_key keeps the last maximum; reverse so the first one wins ties.
    outputs
        .iter()
        .rev()
        .max_by_key(|(_, r)| r.area())
        .map(|(_, r)| *r)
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

    // The live gebuntu layout in X11 root coordinates (xrandr, base scale 1.5):
    // DP-4 is the main display, HDMI-A-3 sits above it, DP-2 to its right.
    const DP4: Rect = rect(0, 1080, 5160, 2160);
    const DP2: Rect = rect(5160, 1080, 3840, 2160);
    const HDMI: Rect = rect(3240, 0, 1920, 1080);
    const LIVE: [Rect; 3] = [HDMI, DP4, DP2];

    #[test]
    fn fitting_request_keeps_its_output() {
        // (a) Requests inside a single output stay there, even when it is not
        // the primary one, and are not changed by the clamp.
        for (req, output) in [
            (rect(3300, 100, 800, 600), HDMI),
            (rect(6000, 1500, 800, 600), DP2),
            (rect(100, 1200, 800, 600), DP4),
            (HDMI, HDMI),
        ] {
            let work = select_work_area(req, Some(DP4), Some(DP4), &LIVE).unwrap();
            assert_eq!(work, output, "{req:?}");
            assert_eq!(clamp_to_work_area(req, work), req);
        }
    }

    #[test]
    fn non_fitting_request_goes_to_primary() {
        // (b) Requests that fit no single output land fully inside the
        // primary, whatever output their position or the window is on.
        for req in [
            // Resolve's restored geometry, overflowing DP-4's bottom edge.
            rect(0, 1103, 5160, 2160),
            // Top-left on the upper display.
            rect(3300, 100, 1920, 1200),
            // Spanning the whole X root.
            rect(0, 0, 9000, 3240),
            // Top-left on the right display, too large for it.
            rect(5200, 1100, 4000, 2000),
            // Off every output.
            rect(-9000, -9000, 100, 100),
        ] {
            for current in [None, Some(HDMI), Some(DP2)] {
                let work = select_work_area(req, current, Some(DP4), &LIVE).unwrap();
                assert_eq!(work, DP4, "{req:?} {current:?}");
                let out = clamp_to_work_area(req, work);
                assert!(DP4.contains_rect(&out), "{req:?} -> {out:?}");
            }
        }
        assert_eq!(
            clamp_to_work_area(rect(0, 1103, 5160, 2160), DP4),
            rect(0, 1080, 5160, 2160)
        );
        assert_eq!(
            clamp_to_work_area(rect(3300, 100, 1920, 1200), DP4),
            rect(3240, 1080, 1920, 1200)
        );
    }

    #[test]
    fn fallbacks_without_primary() {
        let outputs = [SIDE, MAIN];
        // Output containing the position.
        assert_eq!(
            select_work_area(rect(0, 1103, 5160, 2160), Some(SIDE), None, &outputs),
            Some(MAIN)
        );
        // Current output beats overlap.
        assert_eq!(
            select_work_area(rect(-100, 1200, 500, 500), Some(SIDE), None, &outputs),
            Some(SIDE)
        );
        // Otherwise the most overlapped output.
        assert_eq!(
            select_work_area(rect(-100, 1200, 500, 500), None, None, &outputs),
            Some(MAIN)
        );
        // Otherwise the first output.
        assert_eq!(
            select_work_area(rect(-9000, -9000, 10, 10), None, None, &outputs),
            Some(SIDE)
        );
        assert_eq!(select_work_area(rect(0, 0, 10, 10), None, None, &[]), None);
    }

    #[test]
    fn primary_selection() {
        let named = [
            (Some("HDMI-A-3"), HDMI),
            (Some("DP-4"), DP4),
            (Some("DP-2"), DP2),
        ];
        assert_eq!(select_primary(Some("DP-4"), named), Some(DP4));
        assert_eq!(select_primary(Some("HDMI-A-3"), named), Some(HDMI));
        // Unset or unknown name: the largest output.
        assert_eq!(select_primary(None, named), Some(DP4));
        assert_eq!(select_primary(Some("eDP-1"), named), Some(DP4));
        // Ties go to the first output; unnamed outputs are still candidates.
        let a = rect(0, 0, 100, 100);
        let b = rect(100, 0, 100, 100);
        assert_eq!(select_primary(None, [(None, a), (None, b)]), Some(a));
        assert_eq!(select_primary(Some("DP-4"), []), None);
    }

    #[test]
    fn fullscreen_heuristic_uses_x11_rects() {
        // Output-sized windows on the output's origin or the root origin.
        assert!(looks_fullscreen(DP4, &LIVE));
        assert!(looks_fullscreen(DP2, &LIVE));
        assert!(looks_fullscreen(HDMI, &LIVE));
        assert!(looks_fullscreen(rect(0, 0, 5160, 2160), &LIVE));
        assert!(looks_fullscreen(rect(0, 0, 3840, 2160), &LIVE));
        // DP-4's raw mode size (3440x1440, scale 1 under base scale 1.5) is
        // not an output size in X11 coordinates.
        assert!(!looks_fullscreen(rect(0, 1080, 3440, 1440), &LIVE));
        assert!(!looks_fullscreen(rect(0, 0, 3440, 1440), &LIVE));
        // Output-sized but placed elsewhere: Resolve's restored geometry, and
        // a 1920x1080 window on DP-4.
        assert!(!looks_fullscreen(rect(0, 1103, 5160, 2160), &LIVE));
        assert!(!looks_fullscreen(rect(100, 1200, 1920, 1080), &LIVE));
        // Ordinary windows.
        assert!(!looks_fullscreen(rect(100, 100, 800, 600), &LIVE));
        assert!(!looks_fullscreen(rect(100, 100, 4804, 7804), &LIVE));
        assert!(!looks_fullscreen(DP4, &[]));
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
