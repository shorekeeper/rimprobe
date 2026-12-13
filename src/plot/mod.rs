//! Shared pieces of the 2D plots: the mapping from data coordinates to pixels,
//! its navigation and the grid drawn behind the data.
//!
//! Data coordinates are doubles; pixel positions are computed in double
//! precision and narrowed last, so a view far from the origin with a small
//! span does not lose its resolution in the subtraction.
//!
//! A plane can be moved and scaled without bound in practice. The bounds that
//! exist come from the number format: the scale stays inside the range of a
//! double, and one pixel never stands for less than a fixed fraction of the
//! distance between the view and the origin, below which neighbouring pixels
//! would map to the same double.

use crate::calc::format::number;
use crate::font::{FontId, FontSystem};
use crate::render::{Color, DrawList, Rect};

/// Most grid lines drawn along one axis in one pass. A guard against a
/// degenerate plane, not a layout parameter.
const MAX_GRID_LINES: f64 = 2000.0;

/// Minor intervals per major one.
const MINOR_PER_MAJOR: f64 = 5.0;

/// Bounds of the scale in pixels per data unit, and of a centre coordinate.
const SCALE_RANGE: (f64, f64) = (1.0e-290, 1.0e290);
const CENTER_LIMIT: f64 = 1.0e290;

/// Largest product of the scale and the distance of the centre from the
/// origin. Keeps about four hundred distinct doubles per pixel.
const RESOLUTION: f64 = 1.0e13;

/// Pixels beyond the rectangle that a clipped segment may still reach, so the
/// cut is hidden by the clip of the caller whatever the line thickness.
const GUARD: f64 = 16.0;

/// Grid step for a span: the smallest of 1, 2, 5 times a power of ten that
/// splits the span into at most `target` intervals. One for a span that is
/// not positive and finite.
pub fn nice_step(span: f64, target: usize) -> f64 {
    let raw = span / target.max(1) as f64;
    if !(raw > 0.0) || !raw.is_finite() {
        return 1.0;
    }
    let power = 10f64.powi(raw.log10().floor() as i32);
    let mantissa = raw / power;
    let nice = if mantissa <= 1.0 {
        1.0
    } else if mantissa <= 2.0 {
        2.0
    } else if mantissa <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * power
}

/// Colours of consecutive series of one plot.
pub const PALETTE: [Color; 6] = [
    Color::hex(0x4A9EFF),
    Color::hex(0x5DBE8B),
    Color::hex(0xE5775A),
    Color::hex(0xB48EDE),
    Color::hex(0x4FC1C9),
    Color::hex(0xD7C46A),
];

/// Cuts a segment given in pixel coordinates to a rectangle widened by a
/// small guard band. Returns the end points of the part inside, and whether
/// the second one is the true end of the segment; `None` when no part is
/// inside or a coordinate is not finite.
///
/// The cut is made in double precision before the positions are narrowed, so
/// a segment that leaves the view at a deep zoom keeps its direction.
pub fn clip_segment(
    rect: Rect,
    pa: (f64, f64),
    pb: (f64, f64),
) -> Option<((f32, f32), (f32, f32), bool)> {
    let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
    if !(pa.0.is_finite() && pa.1.is_finite() && dx.is_finite() && dy.is_finite()) {
        return None;
    }
    let (x_min, x_max) = (rect.x as f64 - GUARD, rect.right() as f64 + GUARD);
    let (y_min, y_max) = (rect.y as f64 - GUARD, rect.bottom() as f64 + GUARD);

    // Liang and Barsky: each edge narrows the parameter range in which the
    // segment is inside.
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-dx, pa.0 - x_min), (dx, x_max - pa.0), (-dy, pa.1 - y_min), (dy, y_max - pa.1)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
        if t0 > t1 {
            return None;
        }
    }
    let at = |t: f64| ((pa.0 + dx * t) as f32, (pa.1 + dy * t) as f32);
    Some((at(t0), at(t1), t1 == 1.0))
}

/// Appearance of a grid. Lengths are pixels.
#[derive(Debug, Clone, Copy)]
pub struct GridStyle {
    /// Size of the tick labels.
    pub font_px: f32,
    /// Wanted distance between neighbouring major lines; the actual one is
    /// the nice step at or above it.
    pub spacing: f32,
    /// Thickness of a grid line.
    pub hair: f32,
    /// Colour of the unlabelled lines between two major ones.
    pub minor: Color,
    /// Colour of a labelled line.
    pub line: Color,
    /// Colour of the two lines through zero.
    pub axis: Color,
    pub text: Color,
}

/// Mapping of a plane with one scale on both axes onto a rectangle, y up.
///
/// The equal scale is what a complex plane needs: an angle on screen is the
/// angle of the number.
#[derive(Debug, Clone, Copy)]
pub struct Plane {
    rect: Rect,
    /// Data coordinates shown at the centre of the rectangle.
    center: (f64, f64),
    /// Pixels per data unit.
    scale: f64,
}

impl Plane {
    /// Plane with a stated centre and scale. Values outside the supported
    /// range are pulled into it; see the module note for what the range is.
    pub fn at(rect: Rect, center: (f64, f64), scale: f64) -> Plane {
        let tame = |v: f64| if v.is_finite() { v.clamp(-CENTER_LIMIT, CENTER_LIMIT) } else { 0.0 };
        let center = (tame(center.0), tame(center.1));
        let reach = center.0.abs().max(center.1.abs());
        let finest = if reach > 0.0 { (RESOLUTION / reach).min(SCALE_RANGE.1) } else { SCALE_RANGE.1 };
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        Plane { rect, center, scale: scale.clamp(SCALE_RANGE.0, finest.max(SCALE_RANGE.0)) }
    }

    /// Plane that shows the box from `min` to `max` centred in `rect`, clear
    /// of its edges by `margin` pixels. A box without extent is shown as if it
    /// were one unit wide.
    pub fn fit(rect: Rect, margin: f32, min: (f64, f64), max: (f64, f64)) -> Plane {
        let (dx, dy) = (max.0 - min.0, max.1 - min.1);
        let extent = dx.max(dy);
        // The flat direction of a chain along one axis must not set the scale.
        let (dx, dy) = if extent > 0.0 && extent.is_finite() {
            (dx.max(extent * 1.0e-6), dy.max(extent * 1.0e-6))
        } else {
            (1.0, 1.0)
        };
        let w = (rect.w - 2.0 * margin).max(1.0) as f64;
        let h = (rect.h - 2.0 * margin).max(1.0) as f64;
        let center = ((min.0 + max.0) * 0.5, (min.1 + max.1) * 0.5);
        Plane::at(rect, center, (w / dx).min(h / dy))
    }

    pub fn center(&self) -> (f64, f64) {
        self.center
    }

    /// Pixels per data unit.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Pixel position of the centre of the rectangle.
    fn middle(&self) -> (f64, f64) {
        (self.rect.x as f64 + self.rect.w as f64 * 0.5, self.rect.y as f64 + self.rect.h as f64 * 0.5)
    }

    /// Pixel position of a data point in double precision.
    fn px(&self, x: f64, y: f64) -> (f64, f64) {
        let (cx, cy) = self.middle();
        (cx + (x - self.center.0) * self.scale, cy - (y - self.center.1) * self.scale)
    }

    /// Pixel position of a data point. A point far outside the rectangle
    /// yields a huge or infinite coordinate; lines go through `segment`.
    pub fn to_px(&self, x: f64, y: f64) -> (f32, f32) {
        let (px, py) = self.px(x, y);
        (px as f32, py as f32)
    }

    /// Data point shown at a pixel position.
    pub fn from_px(&self, x: f32, y: f32) -> (f64, f64) {
        let (cx, cy) = self.middle();
        (self.center.0 + (x as f64 - cx) / self.scale, self.center.1 - (y as f64 - cy) / self.scale)
    }

    /// Plane moved so its content travels by a pixel offset.
    pub fn panned(&self, dx: f32, dy: f32) -> Plane {
        let center = (self.center.0 - dx as f64 / self.scale, self.center.1 + dy as f64 / self.scale);
        Plane::at(self.rect, center, self.scale)
    }

    /// Plane scaled by a factor with the data point under a pixel position
    /// kept under it.
    pub fn zoomed(&self, about: (f32, f32), factor: f64) -> Plane {
        let anchor = self.from_px(about.0, about.1);
        // The scale is bounded first, so the centre is solved for the scale
        // that will actually be used.
        let scale = Plane::at(self.rect, self.center, self.scale * factor).scale;
        let (cx, cy) = self.middle();
        let center =
            (anchor.0 - (about.0 as f64 - cx) / scale, anchor.1 + (about.1 as f64 - cy) / scale);
        Plane::at(self.rect, center, scale)
    }

    /// Pixel end points of the part of a data segment that lies inside the
    /// rectangle, widened by a small guard band, or `None` when no part does.
    /// The flag tells whether the second end point is the true end of the
    /// segment, which is what an arrow head needs to know.
    ///
    /// Clipping happens in double precision before the positions are
    /// narrowed, so a segment that leaves the view at a deep zoom keeps its
    /// direction. A segment whose pixel positions overflow a double is
    /// dropped.
    pub fn segment(&self, a: (f64, f64), b: (f64, f64)) -> Option<((f32, f32), (f32, f32), bool)> {
        clip_segment(self.rect, self.px(a.0, a.1), self.px(b.0, b.1))
    }

    /// Draws the grid: major lines at multiples of one nice step on both
    /// axes, each with its value written beside it, and unlabelled minor
    /// lines between them. Labels run along the bottom edge for the
    /// horizontal axis and along the left edge for the vertical one. The
    /// caller has the clip of the rectangle in place.
    pub fn grid(&self, list: &mut DrawList, fonts: &mut FontSystem, style: &GridStyle) {
        let r = self.rect;
        let half = (r.w as f64 * 0.5 / self.scale, r.h as f64 * 0.5 / self.scale);
        let major = nice_step(half.0 * 2.0, (r.w / style.spacing.max(1.0)) as usize);
        let pad = (style.font_px * 0.4).round();
        let ranges = [
            (self.center.0 - half.0, self.center.0 + half.0),
            (self.center.1 - half.1, self.center.1 + half.1),
        ];

        // Minor lines first, so a major line is never covered by one.
        for labelled in [false, true] {
            let step = if labelled { major } else { major / MINOR_PER_MAJOR };
            for (axis, &(low, high)) in ranges.iter().enumerate() {
                let first = (low / step).ceil();
                let count = (high / step).floor() - first;
                // Also refuses a range that is not a number.
                if !(0.0..=MAX_GRID_LINES).contains(&count) {
                    continue;
                }
                // Enough digits to tell neighbouring lines apart when the
                // view is far from zero compared with its span.
                let reach = low.abs().max(high.abs());
                let digits = ((reach / step).log10().ceil() + 1.0).clamp(3.0, 15.0) as usize;

                for n in 0..=count as usize {
                    let index = first + n as f64;
                    if !labelled && index % MINOR_PER_MAJOR == 0.0 {
                        continue;
                    }
                    let value = index * step;
                    let color = if !labelled {
                        style.minor
                    } else if index == 0.0 {
                        style.axis
                    } else {
                        style.line
                    };
                    let (x, y) = if axis == 0 {
                        let (x, _) = self.to_px(value, self.center.1);
                        list.vline(x, r.y, r.bottom(), style.hair, color);
                        (x + pad, r.bottom() - pad)
                    } else {
                        let (_, y) = self.to_px(self.center.0, value);
                        list.hline(r.x, r.right(), y, style.hair, color);
                        (r.x + pad, y - pad)
                    };
                    if labelled {
                        let label = number(value, digits);
                        fonts.draw_text(list, x.round(), y.round(), &label, FontId::Mono, style.font_px, style.text);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_one_two_five_times_a_power_of_ten() {
        assert_eq!(nice_step(10.0, 10), 1.0);
        assert_eq!(nice_step(10.0, 8), 2.0);
        assert_eq!(nice_step(10.0, 3), 5.0);
        assert!((nice_step(0.03, 4) - 0.01).abs() < 1.0e-12);
        assert_eq!(nice_step(0.0, 8), 1.0);
        assert_eq!(nice_step(f64::NAN, 8), 1.0);
    }

    #[test]
    fn planes_keep_one_scale_and_point_y_up() {
        let rect = Rect::new(0.0, 0.0, 200.0, 100.0);
        let plane = Plane::fit(rect, 0.0, (-1.0, -1.0), (1.0, 1.0));
        // The height is the binding side: fifty pixels per unit.
        assert_eq!(plane.to_px(0.0, 0.0), (100.0, 50.0));
        assert_eq!(plane.to_px(1.0, 1.0), (150.0, 0.0));
        assert_eq!(plane.to_px(-1.0, -1.0), (50.0, 100.0));
        assert_eq!(plane.from_px(150.0, 0.0), (1.0, 1.0));
    }

    #[test]
    fn degenerate_boxes_get_a_unit_extent() {
        let rect = Rect::new(0.0, 0.0, 100.0, 100.0);
        let point = Plane::fit(rect, 0.0, (2.0, 2.0), (2.0, 2.0));
        assert_eq!(point.to_px(2.0, 2.0), (50.0, 50.0));
        assert_eq!(point.to_px(2.5, 2.0), (100.0, 50.0));
        // A horizontal chain is scaled by its length alone.
        let flat = Plane::fit(rect, 0.0, (0.0, 0.0), (4.0, 0.0));
        assert_eq!(flat.to_px(4.0, 0.0), (100.0, 50.0));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let rect = Rect::new(0.0, 0.0, 200.0, 100.0);
        let plane = Plane::at(rect, (0.0, 0.0), 50.0);
        let zoomed = plane.zoomed((150.0, 0.0), 2.0);
        assert_eq!(zoomed.scale(), 100.0);
        assert_eq!(zoomed.to_px(1.0, 1.0), (150.0, 0.0));

        let panned = plane.panned(50.0, -50.0);
        assert_eq!(panned.to_px(0.0, 0.0), (150.0, 0.0));
    }

    #[test]
    fn the_scale_is_bounded_by_the_resolution_of_a_double() {
        let rect = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(Plane::at(rect, (1.0e3, 0.0), 1.0e200).scale(), 1.0e10);
        assert_eq!(Plane::at(rect, (0.0, 0.0), f64::NAN).scale(), 1.0);
        assert_eq!(Plane::at(rect, (f64::INFINITY, 0.0), 1.0).center(), (0.0, 0.0));
    }

    #[test]
    fn segments_are_clipped_to_the_view() {
        let rect = Rect::new(0.0, 0.0, 200.0, 100.0);
        let plane = Plane::at(rect, (0.0, 0.0), 50.0);
        assert_eq!(plane.segment((0.0, 0.0), (1.0, 0.0)), Some(((100.0, 50.0), (150.0, 50.0), true)));
        // Leaves through the right edge and is cut at the guard band.
        assert_eq!(plane.segment((0.0, 0.0), (100.0, 0.0)), Some(((100.0, 50.0), (216.0, 50.0), false)));
        assert_eq!(plane.segment((10.0, 10.0), (20.0, 20.0)), None);
        assert_eq!(plane.segment((0.0, 0.0), (f64::MAX, 0.0)), None);
    }
}