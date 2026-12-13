//! Drawing words that take an expression of x: the tangent of a curve at a
//! place and the area between a curve and the x axis.
//!
//! `tangent(f, a)` is the line through (a, f(a)) with the slope of f there.
//! `area(f, a, b)` is the region between the curve y = f and the x axis
//! from a to b, and the integral of f over that stretch. The places are
//! expressions and may read the names of the session, so a slider moves
//! them.
//!
//! Both are evaluated when the rows are run. The slope is the numerical
//! derivative of the calculator and the integral its adaptive quadrature;
//! each is shown under the row with the error estimate of its method.
//!
//! The region is outlined by samples of the expression at evenly spaced
//! places, fewer when the expression is costly. Deep inside a small part of
//! the stretch the edge of the fill is therefore a chain of straight pieces
//! beside the curve itself.
//!
//! On a logarithmic axis a tangent is drawn as a chain of short pieces,
//! because a straight line of the data is bent there. An area has the x
//! axis as one of its sides, which a logarithmic y axis cannot show, so on
//! such an axis the region is not drawn and the integral alone is stated.

use crate::calc::eval::{Limits, Session, Tables};
use crate::calc::format::{number, Notation};
use crate::calc::shape::Quantity;
use crate::calc::value::Value;
use crate::render::{Color, DrawList, Rect};

use super::object;
use super::view::View;
use super::{fill_region, real, stroke, Fault, FILL_ALPHA};

/// Strips a region is outlined with where the budget allows it, the fewest
/// it has, and the samples taken before to learn what one costs.
const STRIPS: usize = 512;
const MIN_STRIPS: usize = 16;
const PROBES: usize = 8;

/// Pieces a tangent is drawn in where an axis is logarithmic.
const LINE_PIECES: usize = 96;

const NOT_REAL: &str = "the expression has no real value without a unit here";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Word {
    Tangent,
    Area,
}

/// A row that is one call of a drawing word of this module.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Request {
    word: Word,
    /// The arguments as they stand in the row, each with its byte offset
    /// there. The first is the expression of x, the rest are places.
    args: Vec<(String, usize)>,
}

impl Request {
    pub(super) fn args(&self) -> &[(String, usize)] {
        &self.args
    }
}

/// What a request evaluates to, in data coordinates.
#[derive(Debug)]
pub(super) enum Figure {
    /// Line through a point with a slope.
    Line { at: (f64, f64), slope: f64 },
    /// Region as triangles, three corners each, and the points of the
    /// curve at the two limits.
    Region { fill: Vec<(f64, f64)>, ends: [(f64, f64); 2] },
}

/// Reads a row that is one call of `tangent` or `area`. `text` is the row
/// without the blanks around it and a slice of `raw`. `None` for every
/// other row; a call with a wrong argument list is an error.
pub(super) fn request(raw: &str, text: &str) -> Option<Result<Request, String>> {
    let words = [("tangent", Word::Tangent, 2usize), ("area", Word::Area, 3)];
    let (inner, word, count) =
        words.into_iter().find_map(|(name, word, count)| Some((object::call_of(text, name)?, word, count)))?;
    let parts = object::arguments(inner);
    if parts.len() != count || parts.iter().any(|part| part.trim().is_empty()) {
        let usage = match word {
            Word::Tangent => "tangent takes an expression of x and a place, as in tangent(sin(x), 1)",
            Word::Area => "area takes an expression of x and two limits, as in area(sin(x), 0, pi)",
        };
        return Some(Err(usage.to_string()));
    }
    // Every part is a slice of the row, so the distance between the two
    // pointers is its byte offset.
    let at = |part: &str| part.as_ptr() as usize - raw.as_ptr() as usize;
    Some(Ok(Request { word, args: parts.into_iter().map(|part| (part.to_string(), at(part))).collect() }))
}

/// Evaluates a request. Returns the figure and the line shown under the
/// row. The offset of a failure is one into the row. Each evaluation it
/// makes, of a place, the slope, the integral and the outline, has the
/// budget of `limits` to itself and fails once their flag is set.
pub(super) fn build(
    request: &Request,
    session: &Session,
    tables: &dyn Tables,
    notation: &Notation,
    limits: Limits<'_>,
) -> Result<(Figure, String), Fault> {
    // The places are evaluated before a sampler binds x, which they do not
    // see.
    let mut places = [0.0f64; 2];
    for (slot, arg) in places.iter_mut().zip(&request.args[1..]) {
        *slot = place(session, tables, arg, limits)?;
    }
    match request.word {
        Word::Tangent => tangent(&request.args[0], places[0], session, tables, notation, limits),
        Word::Area => area(&request.args, places, session, tables, notation, limits),
    }
}

/// A place: an expression that gives a real number without a unit.
fn place(session: &Session, tables: &dyn Tables, arg: &(String, usize), limits: Limits<'_>) -> Result<f64, Fault> {
    let quantity =
        session.quantity_within(&arg.0, tables, limits).map_err(|error| (Some(arg.1 + error.at), error.message))?;
    match quantity {
        Quantity::Scalar(value) if value.dim.is_none() && value.z.im == 0.0 => Ok(value.z.re),
        _ => Err((Some(arg.1), "a real number without a unit is expected here".to_string())),
    }
}

/// Real part of a value without a unit that is real up to rounding residue.
fn plain(value: Value) -> Option<f64> {
    if value.dim.is_none() { real(value) } else { None }
}

fn tangent(
    expr: &(String, usize),
    x: f64,
    session: &Session,
    tables: &dyn Tables,
    notation: &Notation,
    limits: Limits<'_>,
) -> Result<(Figure, String), Fault> {
    let direct = |error: crate::calc::CalcError| (Some(expr.1 + error.at), error.message);
    let y = {
        let sampler = session.sampler_within(&expr.0, &["x"], tables, limits).map_err(direct)?;
        plain(sampler.at(&[x]).map_err(direct)?).ok_or_else(|| (Some(expr.1), NOT_REAL.to_string()))?
    };

    // The point of the derivative is the x of the sampler; the body of the
    // derivative binds an x of its own.
    let source = format!("diff({}, x, x)", expr.0);
    let within = |error: crate::calc::CalcError| {
        (Some(expr.1 + error.at.saturating_sub(5).min(expr.0.len())), error.message)
    };
    let sampler = session.sampler_within(&source, &["x"], tables, limits).map_err(within)?;
    let slope = sampler.at(&[x]).map_err(within)?;
    let Some(m) = plain(slope) else { return Err((Some(expr.1), "the slope is not real here".to_string())) };

    let digits = notation.digits as usize;
    let note = format!("slope {} at ({}, {})", notation.value(&slope), number(x, digits), number(y, digits));
    Ok((Figure::Line { at: (x, y), slope: m }, note))
}

fn area(
    args: &[(String, usize)],
    [a, b]: [f64; 2],
    session: &Session,
    tables: &dyn Tables,
    notation: &Notation,
    limits: Limits<'_>,
) -> Result<(Figure, String), Fault> {
    let expr = &args[0];
    let source = format!("quad({}, x, {}, {})", expr.0, args[1].0, args[2].0);
    // Where each argument begins in the composed line.
    let from = 5 + expr.0.len() + 5;
    let to = from + args[1].0.len() + 2;
    let within = |at: usize| {
        let starts = [(to, &args[2]), (from, &args[1]), (5, expr)];
        starts.into_iter().find(|(start, _)| at >= *start).map(|(start, arg)| arg.1 + (at - start).min(arg.0.len()))
    };
    let integral = session.quantity_within(&source, tables, limits);
    let total = match integral.map_err(|error| (within(error.at), error.message))? {
        Quantity::Scalar(value) => value,
        _ => return Err((Some(expr.1), "the integral is not a number".to_string())),
    };

    let sampler = session
        .sampler_within(&expr.0, &["x"], tables, limits)
        .map_err(|error| (Some(expr.1 + error.at), error.message))?;
    let height = |x: f64| sampler.at(&[x]).ok().and_then(plain);
    // Only the cost of a probe is of interest.
    for k in 0..PROBES {
        let _ = height(a + (b - a) * (k as f64 + 0.5) / PROBES as f64);
    }
    let strips = STRIPS.min(sampler.affordable()).max(MIN_STRIPS);
    let at = |k: usize| if k == strips { b } else { a + (b - a) * k as f64 / strips as f64 };
    let points: Vec<(f64, Option<f64>)> = (0..=strips).map(|k| (at(k), height(at(k)))).collect();

    // A strip without a height at either side is left out.
    let mut fill = Vec::with_capacity(strips * 6);
    for pair in points.windows(2) {
        let ((x0, Some(y0)), (x1, Some(y1))) = (pair[0], pair[1]) else { continue };
        if (y0 > 0.0 && y1 < 0.0) || (y0 < 0.0 && y1 > 0.0) {
            // The curve passes the axis inside the strip, which is two
            // triangles that meet there.
            let cut = x0 + (x1 - x0) * y0 / (y0 - y1);
            fill.extend_from_slice(&[(x0, 0.0), (x0, y0), (cut, 0.0), (cut, 0.0), (x1, y1), (x1, 0.0)]);
        } else {
            fill.extend_from_slice(&[(x0, 0.0), (x0, y0), (x1, y1), (x0, 0.0), (x1, y1), (x1, 0.0)]);
        }
    }
    let end = |k: usize| (points[k].0, points[k].1.unwrap_or(0.0));
    Ok((Figure::Region { fill, ends: [end(0), end(strips)] }, format!("= {}", notation.value(&total))))
}

impl Figure {
    /// Draws the figure through a view. The caller has the clip of the
    /// area in place. `pattern` is that of `stroke`.
    pub(super) fn draw(
        &self,
        list: &mut DrawList,
        rect: Rect,
        view: View,
        thickness: f32,
        color: Color,
        pattern: Option<(f32, f32)>,
    ) {
        match self {
            Figure::Line { at, slope } => {
                let s = view.span(rect);
                let pieces = if view.log() == [false; 2] { 1 } else { LINE_PIECES };
                let chain: Vec<(f64, f64)> = (0..=pieces)
                    .map(|k| {
                        let x = view.value(0, s[0] + (s[1] - s[0]) * k as f64 / pieces as f64);
                        view.px(rect, x, at.1 + slope * (x - at.0))
                    })
                    .collect();
                stroke(list, rect, &chain, thickness, color, pattern);
                // The point the line touches the curve at.
                let p = view.px(rect, at.0, at.1);
                let side = (thickness * 3.0).round();
                if p.0.is_finite() && p.1.is_finite() && rect.contains(p.0 as f32, p.1 as f32) {
                    let corner = ((p.0 as f32 - side * 0.5).round(), (p.1 as f32 - side * 0.5).round());
                    list.fill_rect(Rect::new(corner.0, corner.1, side, side), color);
                }
            }
            Figure::Region { fill, ends } => {
                let px: Vec<(f64, f64)> = fill.iter().map(|p| view.px(rect, p.0, p.1)).collect();
                fill_region(list, rect, &px, None, view, color.with_alpha(FILL_ALPHA));
                for end in ends {
                    let side = [view.px(rect, end.0, 0.0), view.px(rect, end.0, end.1)];
                    stroke(list, rect, &side, thickness, color, pattern);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::eval::NoTables;

    fn figure(line: &str) -> Result<(Figure, String), Fault> {
        let request = request(line, line).unwrap().unwrap();
        build(&request, &Session::new(), &NoTables, &Notation::default(), Limits::LINE)
    }

    fn area_of(triangles: &[(f64, f64)]) -> f64 {
        let one = |t: &[(f64, f64)]| {
            ((t[1].0 - t[0].0) * (t[2].1 - t[0].1) - (t[2].0 - t[0].0) * (t[1].1 - t[0].1)).abs() * 0.5
        };
        triangles.chunks_exact(3).map(one).sum()
    }

    #[test]
    fn requests_are_calls_of_a_drawing_word() {
        let line = "  tangent(sin(x), 1) ";
        let read = request(line, line.trim()).unwrap().unwrap();
        assert_eq!(read.word, Word::Tangent);
        assert_eq!(read.args(), [("sin(x)".to_string(), 10), (" 1".to_string(), 17)]);
        assert!(matches!(request("area(x, 0, pi)", "area(x, 0, pi)"), Some(Ok(Request { word: Word::Area, .. }))));
        assert!(matches!(request("area(x, 0)", "area(x, 0)"), Some(Err(_))));
        assert!(matches!(request("tangent(x, )", "tangent(x, )"), Some(Err(_))));
        assert!(request("y = 2 x", "y = 2 x").is_none());
        assert!(request("area(x, 0, 1) + 1", "area(x, 0, 1) + 1").is_none());
    }

    #[test]
    fn tangents_touch_the_curve_with_its_slope() {
        let Ok((Figure::Line { at, slope }, note)) = figure("tangent(x^2, 1)") else { panic!("no line") };
        assert_eq!(at, (1.0, 1.0));
        assert!((slope - 2.0).abs() < 1.0e-8, "{}", slope);
        assert!(note.starts_with("slope 2"), "{}", note);

        assert!(figure("tangent(1/x, 0)").is_err());
        // The name stands behind the comma and one blank.
        assert_eq!(figure("tangent(x, t0)").unwrap_err().0, Some(11));
        assert!(figure("tangent(x, 1 m)").is_err());
    }

    #[test]
    fn areas_are_filled_and_integrated() {
        let Ok((Figure::Region { fill, ends }, note)) = figure("area(x, 0, 2)") else { panic!("no region") };
        assert!((area_of(&fill) - 2.0).abs() < 1.0e-9);
        assert_eq!(ends, [(0.0, 0.0), (2.0, 2.0)]);
        assert!(note.starts_with("= 2"), "{}", note);

        // A strip in which the curve passes the axis is cut there.
        let Ok((Figure::Region { fill, .. }, _)) = figure("area(x - 0.001, -1, 1)") else { panic!("no region") };
        assert!((area_of(&fill) - 1.000_001).abs() < 1.0e-9, "{}", area_of(&fill));

        assert!(figure("area(x, 0 m, 1)").is_err());
        assert!(figure("area(q x, 0, 1)").is_err());
    }
}