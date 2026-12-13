//! View of the graph: the mapping between data coordinates and pixels, with
//! a scale of its own on each axis, and the grid drawn behind the curves.
//!
//! Positions are computed in double precision and narrowed last, as in
//! `plot`. The centre and the scales are held inside the range in which
//! neighbouring pixels still stand for different doubles.
//!
//! Either axis can be logarithmic. The centre and the scale of such an axis
//! are stated in decades, so panning and zooming behave as on a linear one.
//! A value that is not positive has no place on it: its pixel position is
//! not a number, which every consumer of positions already leaves out.

use std::f64::consts::{LN_10, PI};

use crate::calc::format::number;
use crate::font::{FontId, FontSystem};
use crate::plot::{nice_step, GridStyle};
use crate::render::{Color, DrawList, Rect};

/// Bounds of a scale in pixels per unit and of a centre coordinate, and the
/// largest product of a scale and the distance of the centre from zero.
const SCALE_RANGE: (f64, f64) = (1.0e-290, 1.0e290);
const CENTER_LIMIT: f64 = 1.0e290;
const RESOLUTION: f64 = 1.0e13;

/// Most grid lines drawn along one axis in one pass.
const MAX_LINES: f64 = 2000.0;

/// Largest modulus of the centre of a logarithmic axis in decades. Beyond it
/// a power of ten leaves the range of a double.
const LOG_CENTER_LIMIT: f64 = 300.0;

/// Fewest pixels a decade takes for the lines at its multiples two to nine
/// to be drawn.
const MINOR_DECADE_PX: f64 = 60.0;

/// Denominators of the fractions of pi an axis may be ruled in, finest
/// first.
const PI_DENOMINATORS: [i64; 8] = [96, 48, 24, 12, 6, 4, 2, 1];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Axis coordinates shown at the centre of the area: data values, or
    /// their decimal logarithms on a logarithmic axis.
    center: (f64, f64),
    /// Pixels per unit of the axis coordinate along x and along y.
    scale: (f64, f64),
    /// The x and the y axis are logarithmic.
    log: [bool; 2],
}

/// Coordinate of a data value on an axis: the value itself, or its decimal
/// logarithm on a logarithmic axis. A value that is not positive has no
/// coordinate there and gives no number.
pub(super) fn forward(log: bool, v: f64) -> f64 {
    if !log {
        v
    } else if v > 0.0 {
        v.log10()
    } else {
        f64::NAN
    }
}

/// Data value at a coordinate of an axis.
pub(super) fn inverse(log: bool, u: f64) -> f64 {
    if log { 10f64.powf(u) } else { u }
}

/// Ticks of one axis.
struct Ruler {
    /// Distance between labelled lines.
    step: f64,
    /// Intervals a step is split into by unlabelled lines; below two there
    /// are none.
    minor: u32,
    /// For an axis ruled in fractions of pi: the step is this numerator over
    /// this denominator times pi.
    pi: Option<(i64, i64)>,
}

/// Chooses the ticks of an axis that shows `span` units and has room for
/// `target` labelled lines. An axis asked to be ruled in pi falls back to
/// decimal steps where the view is too close for the fractions on offer.
fn ruler(span: f64, target: usize, pi: bool) -> Ruler {
    let raw = span / PI / target.max(1) as f64;
    if pi && raw > 1.0 {
        let whole = nice_step(span / PI, target);
        if whole <= 1.0e9 {
            return Ruler { step: whole * PI, minor: 1, pi: Some((whole as i64, 1)) };
        }
    } else if pi && raw >= 1.0 / PI_DENOMINATORS[0] as f64 {
        // The finest fraction that is still at least the wanted step.
        if let Some(d) = PI_DENOMINATORS.into_iter().find(|d| 1.0 / *d as f64 >= raw) {
            return Ruler { step: PI / d as f64, minor: 1, pi: Some((1, d)) };
        }
    }
    Ruler { step: nice_step(span, target), minor: 5, pi: None }
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Text of a fraction times pi in lowest terms, such as `3pi/4` with the
/// Greek letter in place of the word.
fn pi_label(numerator: i64, denominator: i64) -> String {
    if numerator == 0 {
        return "0".to_string();
    }
    let divisor = gcd(numerator.unsigned_abs(), denominator.unsigned_abs()).max(1) as i64;
    let (n, d) = (numerator / divisor, denominator / divisor);
    let head = match n {
        1 => String::new(),
        -1 => "-".to_string(),
        other => other.to_string(),
    };
    if d == 1 { format!("{}\u{3c0}", head) } else { format!("{}\u{3c0}/{}", head, d) }
}

/// Fills `out` with the labelled ticks of a logarithmic axis that shows the
/// decades from `low` to `high`, aiming at `target` of them: the coordinate
/// of each and its text. Whole decades are marked, every n-th where many
/// are in view, and the multiples two and five once few decades are.
fn decade_ticks(low: f64, high: f64, target: usize, out: &mut Vec<(f64, String)>) {
    out.clear();
    let span = high - low;
    if !(span > 0.0) || !span.is_finite() {
        return;
    }
    let stride = (span / target.clamp(2, 64) as f64).ceil().max(1.0);
    let mut decade = (low / stride).ceil() * stride;
    while decade <= high && out.len() < 256 {
        out.push((decade, number(10f64.powf(decade), 3)));
        decade += stride;
    }
    if span < 2.5 {
        let mut decade = low.floor();
        while decade <= high {
            for multiple in [2.0f64, 5.0] {
                let at = decade + multiple.log10();
                if at >= low && at <= high {
                    out.push((at, number(multiple * 10f64.powf(decade), 3)));
                }
            }
            decade += 1.0;
        }
    }
}

fn middle(rect: Rect) -> (f64, f64) {
    (rect.x as f64 + rect.w as f64 * 0.5, rect.y as f64 + rect.h as f64 * 0.5)
}

impl View {
    /// View with a stated centre and scales. Values outside the supported
    /// range are pulled into it.
    pub fn new(center: (f64, f64), scale: (f64, f64)) -> View {
        View::on_axes(center, scale, [false; 2])
    }

    /// The view with its axes made logarithmic or linear. The centre and the
    /// scales keep their numbers and are read in the coordinates of the new
    /// axes, so the picture is another one.
    pub fn with_log(self, log: [bool; 2]) -> View {
        View::on_axes(self.center, self.scale, log)
    }

    /// Whether the x and the y axis are logarithmic.
    pub fn log(&self) -> [bool; 2] {
        self.log
    }

    fn on_axes(center: (f64, f64), scale: (f64, f64), log: [bool; 2]) -> View {
        let tame = |v: f64, log: bool| {
            let limit = if log { LOG_CENTER_LIMIT } else { CENTER_LIMIT };
            if v.is_finite() { v.clamp(-limit, limit) } else { 0.0 }
        };
        let limit = |s: f64, reach: f64| {
            let finest = if reach > 0.0 { (RESOLUTION / reach).min(SCALE_RANGE.1) } else { SCALE_RANGE.1 };
            let s = if s.is_finite() && s > 0.0 { s } else { 1.0 };
            s.clamp(SCALE_RANGE.0, finest.max(SCALE_RANGE.0))
        };
        let center = (tame(center.0, log[0]), tame(center.1, log[1]));
        View { center, scale: (limit(scale.0, center.0.abs()), limit(scale.1, center.1.abs())), log }
    }

    pub fn center(&self) -> (f64, f64) {
        self.center
    }

    pub fn scale(&self) -> (f64, f64) {
        self.scale
    }

    /// Pixel position of a data point in an area, y up.
    pub fn px(&self, rect: Rect, x: f64, y: f64) -> (f64, f64) {
        let (cx, cy) = middle(rect);
        let (u, w) = (forward(self.log[0], x), forward(self.log[1], y));
        (cx + (u - self.center.0) * self.scale.0, cy - (w - self.center.1) * self.scale.1)
    }

    /// Data point shown at a pixel position.
    pub fn data(&self, rect: Rect, px: f64, py: f64) -> (f64, f64) {
        let (u, w) = self.coordinate(rect, px, py);
        (inverse(self.log[0], u), inverse(self.log[1], w))
    }

    /// Axis coordinates shown at a pixel position.
    fn coordinate(&self, rect: Rect, px: f64, py: f64) -> (f64, f64) {
        let c = middle(rect);
        (self.center.0 + (px - c.0) / self.scale.0, self.center.1 - (py - c.1) / self.scale.1)
    }

    /// Shown stretch of the axis coordinates as x low, x high, y low,
    /// y high. On a linear axis these are data values, on a logarithmic one
    /// decades.
    pub fn span(&self, rect: Rect) -> [f64; 4] {
        let (hx, hy) = (rect.w as f64 * 0.5 / self.scale.0, rect.h as f64 * 0.5 / self.scale.1);
        [self.center.0 - hx, self.center.0 + hx, self.center.1 - hy, self.center.1 + hy]
    }

    /// Shown stretch of data as x low, x high, y low, y high.
    pub fn extent(&self, rect: Rect) -> [f64; 4] {
        let s = self.span(rect);
        let (x, y) = (self.log[0], self.log[1]);
        [inverse(x, s[0]), inverse(x, s[1]), inverse(y, s[2]), inverse(y, s[3])]
    }

    /// Data value at a coordinate of the x axis, for `axis` nought, or of
    /// the y axis.
    pub fn value(&self, axis: usize, u: f64) -> f64 {
        inverse(self.log[axis.min(1)], u)
    }

    /// Pixels per data unit along x and along y at a data point. On a linear
    /// axis that is its scale everywhere; on a logarithmic one it falls with
    /// the value.
    pub fn density(&self, x: f64, y: f64) -> (f64, f64) {
        let per = |log: bool, scale: f64, v: f64| if log { scale / (v.abs() * LN_10) } else { scale };
        (per(self.log[0], self.scale.0, x), per(self.log[1], self.scale.1, y))
    }

    /// View moved so its content travels by a pixel offset.
    pub fn panned(&self, dx: f32, dy: f32) -> View {
        let center = (self.center.0 - dx as f64 / self.scale.0, self.center.1 + dy as f64 / self.scale.1);
        View::on_axes(center, self.scale, self.log)
    }

    /// View scaled by a factor per axis with the data point under a pixel
    /// position kept under it.
    pub fn zoomed(&self, rect: Rect, about: (f32, f32), factor: (f64, f64)) -> View {
        let about = (about.0 as f64, about.1 as f64);
        let anchor = self.coordinate(rect, about.0, about.1);
        // The scales are bounded first, so the centre is solved for the
        // scales that will be used.
        let scale = View::on_axes(self.center, (self.scale.0 * factor.0, self.scale.1 * factor.1), self.log).scale;
        let (cx, cy) = middle(rect);
        let center = (anchor.0 - (about.0 - cx) / scale.0, anchor.1 + (about.1 - cy) / scale.1);
        View::on_axes(center, scale, self.log)
    }

    /// Draws one grid line across the area at a coordinate of an axis, and
    /// its label when it has one: along the bottom edge for the x axis,
    /// along the left edge for the y axis.
    #[allow(clippy::too_many_arguments)]
    fn rule(
        &self,
        rect: Rect,
        list: &mut DrawList,
        fonts: &mut FontSystem,
        style: &GridStyle,
        axis: usize,
        at: f64,
        color: Color,
        label: Option<&str>,
    ) {
        let pad = (style.font_px * 0.4).round();
        let c = middle(rect);
        let (x, y) = if axis == 0 {
            let x = (c.0 + (at - self.center.0) * self.scale.0) as f32;
            list.vline(x, rect.y, rect.bottom(), style.hair, color);
            (x + pad, rect.bottom() - pad)
        } else {
            let y = (c.1 - (at - self.center.1) * self.scale.1) as f32;
            list.hline(rect.x, rect.right(), y, style.hair, color);
            (rect.x + pad, y - pad)
        };
        if let Some(label) = label {
            fonts.draw_text(list, x.round(), y.round(), label, FontId::Mono, style.font_px, style.text);
        }
    }

    /// Draws the grid: labelled lines at the ticks of each axis, unlabelled
    /// ones between them, and the axis labels in two corners. Tick labels
    /// run along the bottom and the left edge. With `pi_x` the x axis is
    /// ruled in fractions of pi. The caller has the clip of the area in
    /// place.
    pub fn grid(
        &self,
        rect: Rect,
        list: &mut DrawList,
        fonts: &mut FontSystem,
        style: &GridStyle,
        pi_x: bool,
        labels: [&str; 2],
    ) {
        let e = self.span(rect);
        let wanted = |length: f32| (length / style.spacing.max(1.0)) as usize;
        let rulers = [ruler(e[1] - e[0], wanted(rect.w), pi_x), ruler(e[3] - e[2], wanted(rect.h), false)];
        let pad = (style.font_px * 0.4).round();

        // Unlabelled lines first, so a labelled one is never covered.
        for labelled in [false, true] {
            for (axis, ruler) in rulers.iter().enumerate() {
                if self.log[axis] || (!labelled && ruler.minor < 2) {
                    continue;
                }
                let (low, high) = (e[axis * 2], e[axis * 2 + 1]);
                let step = if labelled { ruler.step } else { ruler.step / ruler.minor as f64 };
                let first = (low / step).ceil();
                let count = (high / step).floor() - first;
                // Also refuses a range that is not a number.
                if !(0.0..=MAX_LINES).contains(&count) {
                    continue;
                }
                let reach = low.abs().max(high.abs());
                let digits = ((reach / step).log10().ceil() + 1.0).clamp(3.0, 15.0) as usize;

                for n in 0..=count as usize {
                    let index = first + n as f64;
                    if !labelled && index % ruler.minor as f64 == 0.0 {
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
                    let label = labelled.then(|| match ruler.pi {
                        Some((num, den)) if index.abs() < 1.0e12 => pi_label(index as i64 * num, den),
                        _ => number(value, digits),
                    });
                    self.rule(rect, list, fonts, style, axis, value, color, label.as_deref());
                }
            }
        }

        // A logarithmic axis is ruled at its decades, and at the multiples
        // of every decade while a decade is wide enough to tell them apart.
        let mut ticks: Vec<(f64, String)> = Vec::new();
        for axis in (0..2).filter(|axis| self.log[*axis]) {
            let (low, high) = (e[axis * 2], e[axis * 2 + 1]);
            let (length, per_decade) = if axis == 0 { (rect.w, self.scale.0) } else { (rect.h, self.scale.1) };
            if per_decade >= MINOR_DECADE_PX && (high - low).is_finite() {
                let mut decade = low.floor();
                while decade <= high {
                    for multiple in 2..10 {
                        let at = decade + (multiple as f64).log10();
                        if at >= low && at <= high {
                            self.rule(rect, list, fonts, style, axis, at, style.minor, None);
                        }
                    }
                    decade += 1.0;
                }
            }
            decade_ticks(low, high, wanted(length), &mut ticks);
            for (at, label) in &ticks {
                self.rule(rect, list, fonts, style, axis, *at, style.line, Some(label.as_str()));
            }
        }

        // The x label sits above the tick labels at the right end of the
        // axis, the y label beside them at the top.
        let line = fonts.line_height(FontId::Ui, style.font_px);
        if !labels[0].is_empty() {
            let width = fonts.measure(labels[0], FontId::Ui, style.font_px);
            let (x, y) = (rect.right() - width - pad * 2.0, rect.bottom() - pad - line);
            fonts.draw_text(list, x.round(), y.round(), labels[0], FontId::Ui, style.font_px, style.text);
        }
        if !labels[1].is_empty() {
            let (x, y) = (rect.x + pad + style.font_px * 4.0, rect.y + line);
            fonts.draw_text(list, x.round(), y.round(), labels[1], FontId::Ui, style.font_px, style.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_map_both_ways_with_two_scales() {
        let rect = Rect::new(0.0, 0.0, 200.0, 100.0);
        let view = View::new((1.0, 2.0), (50.0, 25.0));
        assert_eq!(view.px(rect, 1.0, 2.0), (100.0, 50.0));
        assert_eq!(view.px(rect, 2.0, 4.0), (150.0, 0.0));
        assert_eq!(view.data(rect, 150.0, 0.0), (2.0, 4.0));
        assert_eq!(view.extent(rect), [-1.0, 3.0, 0.0, 4.0]);

        let zoomed = view.zoomed(rect, (150.0, 0.0), (2.0, 1.0));
        assert_eq!(zoomed.scale(), (100.0, 25.0));
        assert_eq!(zoomed.px(rect, 2.0, 4.0), (150.0, 0.0));
        assert_eq!(view.panned(50.0, -25.0).px(rect, 1.0, 2.0), (150.0, 25.0));
        assert_eq!(View::new((f64::NAN, 0.0), (0.0, -1.0)), View::new((0.0, 0.0), (1.0, 1.0)));
    }

    #[test]
    fn logarithmic_axes_map_decades_evenly() {
        let rect = Rect::new(0.0, 0.0, 200.0, 100.0);
        // The centre of the x axis stands at ten; a decade takes fifty pixels.
        let view = View::new((1.0, 0.0), (50.0, 25.0)).with_log([true, false]);
        let ten = view.px(rect, 10.0, 0.0);
        assert!((ten.0 - 100.0).abs() < 1.0e-9 && ten.1 == 50.0);
        assert!((view.px(rect, 100.0, 0.0).0 - 150.0).abs() < 1.0e-9);
        assert!(view.px(rect, 0.0, 0.0).0.is_nan());
        assert!((view.data(rect, 150.0, 50.0).0 - 100.0).abs() < 1.0e-9);
        assert_eq!(&view.span(rect)[..2], &[-1.0, 3.0][..]);
        let e = view.extent(rect);
        assert!((e[0] - 0.1).abs() < 1.0e-12 && (e[1] - 1000.0).abs() < 1.0e-9);
        assert!((view.density(10.0, 0.0).0 - 50.0 / (10.0 * LN_10)).abs() < 1.0e-12);
        assert_eq!(view.density(10.0, 0.0).1, 25.0);
        // Zooming keeps the value under the pointer.
        let zoomed = view.zoomed(rect, (150.0, 50.0), (2.0, 2.0));
        assert!((zoomed.px(rect, 100.0, 0.0).0 - 150.0).abs() < 1.0e-9);
        assert_eq!(zoomed.log(), [true, false]);
    }

    #[test]
    fn logarithmic_axes_are_ruled_at_decades() {
        let mut ticks = Vec::new();
        decade_ticks(-0.5, 3.5, 8, &mut ticks);
        let labels: Vec<&str> = ticks.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(labels, ["1", "10", "100", "1000"]);
        // Few decades in view: the multiples two and five are marked too.
        decade_ticks(0.0, 2.0, 8, &mut ticks);
        assert_eq!(ticks.len(), 7);
        assert_eq!(ticks[3].1, "2");
        decade_ticks(1.0, 1.0, 8, &mut ticks);
        assert!(ticks.is_empty());
    }

    #[test]
    fn axes_are_ruled_in_decimal_steps_or_fractions_of_pi() {
        assert_eq!(ruler(10.0, 10, false).step, 1.0);
        assert_eq!(ruler(2.0 * PI, 8, true).pi, Some((1, 4)));
        assert_eq!(ruler(30.0 * PI, 10, true).pi, Some((5, 1)));
        assert!(ruler(0.001, 8, true).pi.is_none());

        assert_eq!(pi_label(3, 4), "3\u{3c0}/4");
        assert_eq!(pi_label(-2, 4), "-\u{3c0}/2");
        assert_eq!(pi_label(4, 4), "\u{3c0}");
        assert_eq!(pi_label(-6, 2), "-3\u{3c0}");
        assert_eq!(pi_label(0, 4), "0");
    }
}