//! Special points of the pictures on screen and the readout under the
//! pointer.
//!
//! ## Special points
//!
//! Candidates are read off the traced pictures, which costs no evaluation:
//! where a curve or the boundary of a relation passes an axis, where a
//! picture turns in y or in x, and where two pictures cross. A curve y over
//! x turns in y alone and a curve x over y in x alone. What the picture
//! does not show is not found.
//!
//! Three sorts of candidates are kept only when a search confirms them, and
//! are searched for when the points are read off:
//!
//! - A turn of a relation. Its contour comes off a lattice, which leaves
//!   turns on a level stretch that are not there. Newton's method is run on
//!   F = 0 together with a vanishing slope of F along the stretch, and the
//!   turn is kept where it settles, the curve is bent there and has a
//!   tangent. A condition joined by words also turns at the corners of its
//!   region: where the search fails, the turn is looked for on each of its
//!   comparisons and where two of them are nought together.
//! - A place a curve over a parameter crosses itself. Newton's method is
//!   run on the two parameters, and the place is kept where it settles on
//!   two different parameters with tangents that are not parallel. The
//!   closure of a ring and a curve that runs over itself are no crossings.
//!
//! - A place a relation crosses itself. The lattice draws two branches
//!   that pass each other by there, so the candidates are the places the
//!   contour comes within a few pixels of itself. Newton's method is run
//!   on the two slopes of F, and the place is kept where it settles on a
//!   saddle of F at which F is nought. A condition joined by words is not
//!   searched, and a lattice coarser than those few pixels shows no
//!   candidate.
//!
//! ## Refinement
//!
//! A special point near the pointer is named with its coordinates, refined
//! by a search first. A curve keeps the parameter of every entry of its
//! picture, so a point of it is searched for between the parameters of the
//! entries it was read from: a passage of an axis by Brent's method, a turn
//! by golden section. The crossing of two curves y over x is a root of
//! their difference; that of two other curves is found by Newton's method
//! on both parameters; that of a curve and a relation is a root of the
//! relation along the curve; that of two relations is found by Newton's
//! method on x and y. A relation passes an axis at a root along the axis.
//!
//! The error estimate of a search is stated when it shows at the printed
//! digits. Where a search finds nothing the coordinates are those of the
//! picture, rounded to what a pixel resolves. That is so where two
//! relations touch.
//!
//! Two curves that touch without passing each other, and a curve that
//! touches a relation, are named `touching`. The place is where the
//! difference of two curves y over x is least, where the tangents of two
//! other curves are parallel with the gap between them across both, or
//! where the relation is least in size along the curve; it is kept when
//! the two pictures are within a ten thousandth of a pixel there. A turn
//! on the closure of a ring is searched for on the last and on the first
//! stretch of the ring.
//!
//! A turn that lies on an axis within a ten thousandth of a pixel is named
//! a point of that axis as well: the picture touches the axis there.
//!
//! ## Pins
//!
//! A click on the plane, a press that travels nowhere, pins the point that
//! was named under the pointer: its label stays. A click on a pinned point
//! removes it. A pin is a note of a place as it was named; it does not
//! follow its curve, is not stored and is no part of the undo history.
//!
//! ## Readout
//!
//! Away from the special points the pointer reads the picture it is nearest
//! to. On a curve y over x the abscissa is that of the pointer, rounded to
//! a decimal step no larger than a pixel, and the ordinate is evaluated
//! there. On every other picture the nearest point of the picture is read.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::calc::analysis::{self, Located};
use crate::calc::eval::{Angles, Sampler, Session, Tables};
use crate::calc::format::number;
use crate::font::{FontId, FontSystem};
use crate::gui::Ui;
use crate::render::{DrawList, Rect};

use super::curve;
use super::implicit::Link;
use super::sample::Px;
use super::view::View;
use super::{real, Form, Graph, Kind, Row, VIEW};

/// Most points of one sort kept on one picture, or between two.
const MAX_MARKS: usize = 64;

/// Smallest difference in pixels by which a vertex has to stand off both
/// its neighbours to count as a turn. Below it the difference is rounding.
const NOISE: f64 = 1.0e-9;

/// Distances from the pointer in logical pixels within which a special
/// point and a curve are read.
const SNAP: f32 = 8.0;
const REACH: f32 = 10.0;

/// Share of a step the slopes of Newton's method are taken over, the most
/// rounds it makes, the move in steps at which it has settled, and the
/// last move at which a search that ran out of rounds is still accepted:
/// rounding in the slopes can keep the moves above the first bound.
const DIFF: f64 = 1.0 / 32.0;
const ROUNDS: usize = 16;
const SETTLED: f64 = 1.0e-7;
const LOOSE: f64 = 1.0e-3;

/// Smallest determinant of the slopes, relative to their sizes, with which
/// Newton's method goes on.
const SINGULAR: f64 = 1.0e-9;

/// Pixels a turn or a crossing of relations may lie from where the picture
/// shows it. A contour follows its lattice to within a cell.
const DRIFT: f64 = 8.0;

/// Smallest change of slope along a pixel, relative to the slope across,
/// with which a relation counts as bent at a turn.
const BENT: f64 = 1.0e-6;

/// Smallest sine of the angle between two tangents at a crossing.
const SLANT: f64 = 1.0e-3;

/// Largest size of a relation at a place it crosses itself, relative to
/// its second slopes over a pixel. Two branches that pass each other at
/// more than a few thousandths of a pixel are beyond it.
const LEVEL: f64 = 1.0e-6;

/// Pixels a place may lie off the boundary of a condition, by the slope of
/// a comparison, to count as on it.
const EDGE: f64 = 1.0e-3;

/// Most comparisons of one condition the corners are looked for among.
const MAX_PARTS: usize = 8;

/// Distance along a polyline a break between two runs counts as.
const APART: f64 = 1.0e9;

/// Pixels a refined coordinate may be from nought to be rounding residue,
/// and to lie on the axis.
const RESIDUE: f64 = 1.0e-9;
const TOUCH: f64 = 1.0e-4;

/// Turns of y and of x: whether pixel x is the coordinate that turns, and
/// the sorts of the turn with the least and with the greatest pixel
/// coordinate. Pixel y grows downward.
const Y_TURNS: (bool, Sort, Sort) = (false, Sort::Maximum, Sort::Minimum);
const X_TURNS: (bool, Sort, Sort) = (true, Sort::Left, Sort::Right);

/// Place read off a picture, in pixels, with the entries of the picture it
/// was read from: the two ends of a piece that passes a line, the two
/// neighbours of a turning entry, or the first entries of the two pieces
/// that cross, one in each picture.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Found {
    at: Px,
    a: usize,
    b: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sort {
    /// The picture passes the x axis.
    Root,
    /// The picture passes the y axis.
    Intercept,
    Minimum,
    Maximum,
    /// The picture turns at its least x, and at its greatest.
    Left,
    Right,
    /// Two pictures cross.
    Meeting,
    /// A curve crosses itself.
    Knot,
}

impl Sort {
    /// Word the readout opens with. `plain` tells a curve y over x.
    fn name(self, plain: bool) -> &'static str {
        match self {
            Sort::Root if plain => "root",
            Sort::Root => "x-axis",
            Sort::Intercept => "y-axis",
            Sort::Minimum if plain => "minimum",
            Sort::Minimum => "y minimum",
            Sort::Maximum if plain => "maximum",
            Sort::Maximum => "y maximum",
            Sort::Left => "x minimum",
            Sort::Right => "x maximum",
            Sort::Meeting => "crossing",
            Sort::Knot => "self-crossing",
        }
    }
}

/// Special point in data coordinates.
#[derive(Debug, Clone, Copy)]
pub(super) struct Mark {
    sort: Sort,
    at: (f64, f64),
    /// Identity of the row, and of the second row of a crossing. A curve
    /// that crosses itself is both.
    row: u32,
    other: Option<u32>,
    /// The rows are curves y over x.
    plain: bool,
    /// Stretch of the variable of the row the point was read from, and of
    /// the second row, in ascending order; none for a relation and where
    /// the picture states no stretch. A turn on the closure of a ring has
    /// the last stretch of the ring first and its first stretch second.
    span: Option<(f64, f64)>,
    span_other: Option<(f64, f64)>,
}

impl Mark {
    /// Mark of one row without a stretch.
    fn on(sort: Sort, at: (f64, f64), row: &Row) -> Mark {
        Mark { sort, at, row: row.id, other: None, plain: explicit(row), span: None, span_other: None }
    }
}

/// What the readout was made for. A readout is kept while this stands.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Key {
    Mark { index: usize, generation: u64 },
    /// A place on a curve: the row and the bits of the coordinates read.
    Curve { row: u32, x: u64, y: u64, generation: u64 },
}

/// Point named under the pointer.
pub(super) struct Readout {
    key: Key,
    /// Data coordinates of the point.
    at: (f64, f64),
    text: String,
}

/// Most pinned points and the travel in logical pixels up to which a press
/// is a click.
const MAX_PINS: usize = 32;
const CLICK_SLACK: f32 = 3.0;

/// Point the operator pinned, in data coordinates, with the text it was
/// named with.
pub(super) struct Pin {
    at: (f64, f64),
    text: String,
}

/// Left press on the plane that has not been released.
pub(super) struct Click {
    /// Pixel position of the press.
    at: Px,
    /// Pointer travel since the press, in pixels.
    travel: f32,
    /// Point named under the pointer when the button went down.
    named: Option<((f64, f64), String)>,
}

/// Appends a place unless the last one stands at the same spot.
fn push(out: &mut Vec<Found>, found: Found) {
    let twice = out.last().is_some_and(|last| (last.at.0 - found.at.0).hypot(last.at.1 - found.at.1) < 1.0e-6);
    if !twice {
        out.push(found);
    }
}

/// Appends the places where a polyline passes a line parallel to an axis:
/// the horizontal y = `level`, or with `upright` the vertical x = `level`.
/// An entry of the polyline that is not a number separates two runs.
fn crossings(path: &[Px], level: f64, upright: bool, out: &mut Vec<Found>) {
    let along = |p: Px| if upright { p.0 } else { p.1 };
    for (i, pair) in path.windows(2).enumerate() {
        if out.len() >= MAX_MARKS {
            return;
        }
        let (a, b) = (pair[0], pair[1]);
        if a.0.is_nan() || b.0.is_nan() {
            continue;
        }
        let (da, db) = (along(a) - level, along(b) - level);
        if (da < 0.0) == (db < 0.0) {
            continue;
        }
        // The signs differ, so the two distances are unequal.
        let t = da / (da - db);
        push(out, Found { at: (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), a: i, b: i + 1 });
    }
}

/// Appends the turns of one coordinate along a polyline: of pixel y, or
/// with `upright` of pixel x, each with whether the coordinate is least
/// there. The place is the vertex of the parabola the coordinate follows
/// through the turning entry and its two neighbours, over the lengths of
/// the pieces between them. A run that ends on the position it began with
/// is a ring and may turn there as well; the first neighbour then stands
/// behind the second in the polyline.
fn bends(path: &[Px], upright: bool, out: &mut Vec<(Found, bool)>) {
    let along = |p: Px| if upright { p.0 } else { p.1 };
    let across = |p: Px| if upright { p.1 } else { p.0 };
    let trio = |a: usize, at: usize, b: usize, out: &mut Vec<(Found, bool)>| {
        let (l, m, r) = (path[a], path[at], path[b]);
        let (dl, dr) = (along(l) - along(m), along(r) - along(m));
        let least = dl > NOISE && dr > NOISE;
        // Signed lengths of the two pieces, counted from the middle entry.
        let (hl, hr) = (-(l.0 - m.0).hypot(l.1 - m.1), (r.0 - m.0).hypot(r.1 - m.1));
        if !(least || (dl < -NOISE && dr < -NOISE)) || !(hl < 0.0 && hr > 0.0) {
            return;
        }
        // c - m.c = b h + q h h through both neighbours, for either
        // coordinate. Along the turning one the slopes to the two sides
        // differ in sign, so q is not nought.
        let fit = |cl: f64, cr: f64| {
            let q = (cr / hr - cl / hl) / (hr - hl);
            (cl / hl - q * hl, q)
        };
        let (s, q) = fit(dl, dr);
        let h = (-s / (2.0 * q)).clamp(hl, hr);
        let (so, qo) = fit(across(l) - across(m), across(r) - across(m));
        let (c, o) = (along(m) + s * h + q * h * h, across(m) + so * h + qo * h * h);
        out.push((Found { at: if upright { (c, o) } else { (o, c) }, a, b }, least));
    };
    // Entries of a run that stand apart from the entry before them. The
    // contour of a relation passes a lattice point its curve runs through
    // once for every edge that ends there, and a turn at such a point has
    // to be read across the repeats.
    let mut kept: Vec<usize> = Vec::new();
    let mut start = 0;
    while start < path.len() {
        let end = path[start..].iter().position(|p| p.0.is_nan()).map_or(path.len(), |n| start + n);
        kept.clear();
        for at in start..end {
            let twice = kept.last().is_some_and(|last| (path[*last].0 - path[at].0).hypot(path[*last].1 - path[at].1) < 1.0e-6);
            if !twice {
                kept.push(at);
            }
        }
        if kept.len() >= 3 {
            for w in kept.windows(3) {
                if out.len() >= MAX_MARKS {
                    return;
                }
                trio(w[0], w[1], w[2], out);
            }
            let (first, last) = (path[start], path[end - 1]);
            let ring = (first.0 - last.0).hypot(first.1 - last.1) < 1.0e-6;
            if ring && out.len() < MAX_MARKS {
                trio(kept[kept.len() - 2], kept[0], kept[1], out);
            }
        }
        start = end + 1;
    }
}

/// Point two segments share, when they are not parallel and have one.
fn meet(a0: Px, a1: Px, b0: Px, b1: Px) -> Option<Px> {
    let (r, s) = ((a1.0 - a0.0, a1.1 - a0.1), (b1.0 - b0.0, b1.1 - b0.1));
    let cross = r.0 * s.1 - r.1 * s.0;
    if cross == 0.0 {
        return None;
    }
    let d = (b0.0 - a0.0, b0.1 - a0.1);
    let (t, u) = ((d.0 * s.1 - d.1 * s.0) / cross, (d.0 * r.1 - d.1 * r.0) / cross);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| (a0.0 + r.0 * t, a0.1 + r.1 * t))
}

/// Side of the cells the pieces of a polyline are sorted into where two
/// polylines are searched for the places they cross, in pixels.
const BUCKET: f64 = 16.0;

/// Appends the places where two polylines cross inside an area, `most` of
/// them at the most. The pieces of the second are sorted into the cells of
/// a lattice over the area, and a piece of the first is tried against
/// those that share a cell with it. With `own` both are one polyline, and
/// a piece is tried against the pieces behind its neighbour alone. Pieces
/// that run along each other do not cross.
fn between(a: &[Px], b: &[Px], rect: Rect, own: bool, most: usize, out: &mut Vec<Found>) {
    let (x0, y0, w, h) = (rect.x as f64, rect.y as f64, rect.w as f64, rect.h as f64);
    let (nx, ny) = (((w / BUCKET).ceil() as usize).max(1), ((h / BUCKET).ceil() as usize).max(1));
    // First and last column and row of the cells the box around a piece
    // overlaps; none for a piece outside the area or next to a break.
    let cells = |p: Px, q: Px| -> Option<[usize; 4]> {
        if !(p.0.is_finite() && p.1.is_finite() && q.0.is_finite() && q.1.is_finite()) {
            return None;
        }
        let (lx, hx, ly, hy) = (p.0.min(q.0) - x0, p.0.max(q.0) - x0, p.1.min(q.1) - y0, p.1.max(q.1) - y0);
        if hx < 0.0 || lx > w || hy < 0.0 || ly > h {
            return None;
        }
        let cell = |v: f64, n: usize| ((v.max(0.0) / BUCKET) as usize).min(n - 1);
        Some([cell(lx, nx), cell(hx, nx), cell(ly, ny), cell(hy, ny)])
    };
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); nx * ny];
    for (j, pair) in b.windows(2).enumerate() {
        if let Some([c0, c1, r0, r1]) = cells(pair[0], pair[1]) {
            for r in r0..=r1 {
                for c in c0..=c1 {
                    buckets[r * nx + c].push(j as u32);
                }
            }
        }
    }
    // Piece of the first polyline every piece of the second was tried
    // against last, so a pair that shares several cells is tried once.
    let mut tried = vec![u32::MAX; b.len()];
    for (i, pair) in a.windows(2).enumerate() {
        let Some([c0, c1, r0, r1]) = cells(pair[0], pair[1]) else { continue };
        for r in r0..=r1 {
            for c in c0..=c1 {
                for &j in &buckets[r * nx + c] {
                    let j = j as usize;
                    if own && j <= i + 1 {
                        continue;
                    }
                    if std::mem::replace(&mut tried[j], i as u32) == i as u32 {
                        continue;
                    }
                    if out.len() >= most {
                        return;
                    }
                    if let Some(at) = meet(pair[0], pair[1], b[j], b[j + 1]) {
                        push(out, Found { at, a: i, b: j });
                    }
                }
            }
        }
    }
}

/// Appends the places a polyline comes near itself without being its own
/// neighbour there: the middles between two of its entries that stand no
/// more than `reach` pixels apart inside the area and more than four times
/// as far from each other along the polyline, or in different runs. A
/// place within `reach` of one already listed is left out, and `most` are
/// listed at the most.
fn approaches(path: &[Px], rect: Rect, reach: f64, most: usize, out: &mut Vec<Px>) {
    // Distance along the polyline to every entry.
    let mut along = Vec::with_capacity(path.len());
    let mut total = 0.0f64;
    for (i, p) in path.iter().enumerate() {
        if i > 0 {
            let step = (p.0 - path[i - 1].0).hypot(p.1 - path[i - 1].1);
            total += if step.is_finite() { step } else { APART };
        }
        along.push(total);
    }
    // Entries by the cell of side `reach` they stand in; an entry within
    // reach of another stands in its cell or in one beside it.
    let cell = |p: Px| ((p.0 / reach).floor() as i64, (p.1 / reach).floor() as i64);
    let inside = |p: Px| p.0.is_finite() && p.1.is_finite() && rect.contains(p.0 as f32, p.1 as f32);
    let mut cells: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
    for (i, p) in path.iter().enumerate().filter(|(_, p)| inside(**p)) {
        cells.entry(cell(*p)).or_default().push(i as u32);
    }
    for (i, p) in path.iter().enumerate().filter(|(_, p)| inside(**p)) {
        let (cx, cy) = cell(*p);
        for (dx, dy) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy))) {
            let Some(held) = cells.get(&(cx + dx, cy + dy)) else { continue };
            for &j in held {
                let (j, q) = (j as usize, path[j as usize]);
                let far = j > i && along[j] - along[i] > 4.0 * reach;
                if !far || (p.0 - q.0).hypot(p.1 - q.1) > reach {
                    continue;
                }
                let middle = (0.5 * (p.0 + q.0), 0.5 * (p.1 + q.1));
                if out.iter().all(|known| (known.0 - middle.0).hypot(known.1 - middle.1) > reach) {
                    out.push(middle);
                    if out.len() >= most {
                        return;
                    }
                }
            }
        }
    }
}

/// Point of a polyline nearest to a position, and its distance.
fn nearest(path: &[Px], q: Px) -> Option<(Px, f64)> {
    let mut best: Option<(Px, f64)> = None;
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a.0.is_nan() || b.0.is_nan() {
            continue;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 { (((q.0 - a.0) * dx + (q.1 - a.1) * dy) / length).clamp(0.0, 1.0) } else { 0.0 };
        let p = (a.0 + dx * t, a.1 + dy * t);
        let distance = (p.0 - q.0).hypot(p.1 - q.1);
        // A distance that is not a number is below nothing.
        if distance < best.map_or(f64::INFINITY, |(_, least)| least) {
            best = Some((p, distance));
        }
    }
    best
}

/// The picture of a row in pixels of an area and a view. A picture traced
/// for another area or view is moved; its entries keep their places.
fn in_frame(row: &Row, target: (Rect, View)) -> Cow<'_, [Px]> {
    match row.frame {
        Some((area, traced)) if (area, traced) != target => Cow::Owned(
            row.path
                .iter()
                .map(|p| {
                    let (x, y) = traced.data(area, p.0, p.1);
                    target.1.px(target.0, x, y)
                })
                .collect(),
        ),
        _ => Cow::Borrowed(&row.path),
    }
}

/// True for a curve y over x.
fn explicit(row: &Row) -> bool {
    matches!(row.kind, Kind::Curve { form: Form::Explicit, .. })
}

/// Stretch of the variable of a curve between two entries of its picture,
/// in ascending order. None for a relation, for entries the picture has no
/// parameters for, and for a first entry that does not stand before the
/// second, as at the closure of a ring.
fn span_of(row: &Row, a: usize, b: usize) -> Option<(f64, f64)> {
    let Kind::Curve { form, .. } = &row.kind else { return None };
    if row.params.len() != row.path.len() || a >= b {
        return None;
    }
    let (_, traced) = row.frame?;
    // The parameter of a curve over an axis is a coordinate of that axis.
    let value = |k: usize| -> Option<f64> {
        let s = *row.params.get(k)?;
        Some(match form {
            Form::Explicit => traced.value(0, s),
            Form::Inverse => traced.value(1, s),
            Form::Parametric | Form::Polar => s,
        })
    };
    let (lo, hi) = (value(a)?, value(b)?);
    (lo.is_finite() && hi.is_finite() && lo != hi).then(|| (lo.min(hi), lo.max(hi)))
}

/// The two stretches of the variable of a closed curve a turn on its
/// closure was read from: from the entry `a` to the end of its run, and
/// from the start of the run to the entry `b`. `path` is the picture the
/// entries were counted in.
fn ring_spans(row: &Row, path: &[Px], a: usize, b: usize) -> (Option<(f64, f64)>, Option<(f64, f64)>) {
    let start = path[..b.min(path.len())].iter().rposition(|p| p.0.is_nan()).map_or(0, |n| n + 1);
    let end = path.iter().skip(a).position(|p| p.0.is_nan()).map_or(path.len(), |n| a + n).saturating_sub(1);
    (span_of(row, a, end), span_of(row, start, b))
}

/// A stretch with its own width added at either end.
fn widened(span: (f64, f64)) -> (f64, f64) {
    let width = span.1 - span.0;
    (span.0 - width, span.1 + width)
}

/// A value rounded to the decimal step that is no larger than a pixel of
/// an axis with `scale` pixels per unit.
pub(super) fn rounded(v: f64, scale: f64) -> f64 {
    let quantum = 10f64.powf((1.0 / scale).log10().floor());
    if quantum > 0.0 && quantum.is_finite() { (v / quantum).round() * quantum } else { v }
}

/// Text of a refined coordinate. The error estimate of the search is added
/// when it shows at the six printed digits; `floor` stands for the size of
/// a coordinate at nought.
fn with_error(v: f64, error: f64, floor: f64) -> String {
    let text = number(v, 6);
    let size = v.abs().max(floor);
    if size > 0.0 && size.is_finite() && error > 0.5e-5 * 10f64.powf(size.log10().floor()) {
        format!("{} +/- {}", text, number(error, 2))
    } else {
        text
    }
}

/// Real value without a unit of a sampler at a place of its variables.
fn value(sampler: &Sampler<'_>, at: &[f64]) -> Option<f64> {
    sampler.at(at).ok().filter(|v| v.dim.is_none()).and_then(real)
}

/// Value of an expression of x at a place, when it has a real one.
pub(super) fn height(session: &Session, tables: &dyn Tables, source: &str, x: f64) -> Option<f64> {
    let sampler = session.sampler(source, &["x"], tables).ok()?;
    value(&sampler, &[x])
}

/// Root of a function on a stretch, by the search of the calculator.
fn zero(f: &dyn Fn(f64) -> Option<f64>, span: (f64, f64)) -> Option<Located> {
    if !(span.0 < span.1) {
        return None;
    }
    analysis::root(&mut |t: f64| f(t).ok_or(()), span.0, span.1).ok().flatten()
}

/// Place of a minimum of a function on a stretch.
fn lowest(f: &dyn Fn(f64) -> Option<f64>, span: (f64, f64)) -> Option<Located> {
    if !(span.0 < span.1) {
        return None;
    }
    analysis::minimum(&mut |t: f64| f(t).ok_or(()), span.0, span.1).ok()
}

/// What Newton's method settled on.
struct Solved {
    at: [f64; 2],
    /// Slope of each residual along each unknown, per step of that unknown.
    slopes: [[f64; 2]; 2],
    /// Last move, in steps.
    moved: f64,
}

/// Solves two equations in two unknowns by Newton's method, with slopes
/// from central differences. `g` gives both residuals at a place, or none
/// where it has no value. `step` is the size of one step of each unknown:
/// the slopes are taken over a share of it, and the search fails when it
/// leaves `reach` steps around `start`, when the slopes do not tell the
/// two unknowns apart, and when it does not settle.
fn newton(g: &dyn Fn([f64; 2]) -> Option<[f64; 2]>, start: [f64; 2], step: [f64; 2], reach: f64) -> Option<Solved> {
    let mut held: Option<Solved> = None;
    let mut p = start;
    for _ in 0..ROUNDS {
        let r = g(p)?;
        let mut j = [[0.0f64; 2]; 2];
        for k in 0..2 {
            let (mut hi, mut lo) = (p, p);
            hi[k] += step[k] * DIFF;
            lo[k] -= step[k] * DIFF;
            let (a, b) = (g(hi)?, g(lo)?);
            for e in 0..2 {
                j[e][k] = (a[e] - b[e]) / (2.0 * DIFF);
            }
        }
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        let size = (j[0][0].abs() + j[0][1].abs()) * (j[1][0].abs() + j[1][1].abs());
        // Also refuses slopes that are no numbers.
        if !(det.abs() > SINGULAR * size) {
            return None;
        }
        let d = [(r[1] * j[0][1] - r[0] * j[1][1]) / det, (r[0] * j[1][0] - r[1] * j[0][0]) / det];
        for k in 0..2 {
            p[k] += d[k] * step[k];
        }
        let away = ((p[0] - start[0]) / step[0]).abs().max(((p[1] - start[1]) / step[1]).abs());
        if !(away <= reach) {
            return None;
        }
        let moved = d[0].abs().max(d[1].abs());
        let solved = Solved { at: p, slopes: j, moved };
        if moved <= SETTLED {
            return Some(solved);
        }
        held = Some(solved);
    }
    held.filter(|solved| solved.moved <= LOOSE)
}

/// Settles a turn of a relation near a data point: the place on the curve
/// F = 0 where F has no slope along x, or with `upright` along y. `pixel`
/// is the size of a pixel in data units along both axes. None where the
/// search does not settle within `DRIFT` pixels, where the curve is not
/// bent there, which is so along a level stretch, and where the slope
/// across vanishes as well: the curve has no tangent there, as where it
/// crosses itself.
fn settle_turn(sampler: &Sampler<'_>, at: (f64, f64), pixel: (f64, f64), upright: bool) -> Option<Solved> {
    let (step, along) = ([pixel.0, pixel.1], upright as usize);
    let g = |p: [f64; 2]| -> Option<[f64; 2]> {
        let (mut hi, mut lo) = (p, p);
        hi[along] += step[along] * DIFF;
        lo[along] -= step[along] * DIFF;
        Some([value(sampler, &p)?, (value(sampler, &hi)? - value(sampler, &lo)?) / (2.0 * DIFF)])
    };
    let solved = newton(&g, [at.0, at.1], step, DRIFT)?;
    let j = solved.slopes;
    let bent = j[1][along].abs() > BENT * (j[0][0].abs() + j[0][1].abs());
    let regular = j[0][1 - along].abs() > BENT * j[1][along].abs();
    (bent && regular).then_some(solved)
}

/// Slopes of a relation along x and along y at a data point, per step of
/// each.
fn gradient(sampler: &Sampler<'_>, p: [f64; 2], step: [f64; 2]) -> Option<[f64; 2]> {
    let mut slopes = [0.0f64; 2];
    for k in 0..2 {
        let (mut hi, mut lo) = (p, p);
        hi[k] += step[k] * DIFF;
        lo[k] -= step[k] * DIFF;
        slopes[k] = (value(sampler, &hi)? - value(sampler, &lo)?) / (2.0 * DIFF);
    }
    Some(slopes)
}

/// Settles a place a relation crosses itself near a data point: where both
/// slopes of F vanish. None where the search does not settle within twice
/// `DRIFT` pixels, where the place is no saddle of F, and where F is not
/// nought there within `LEVEL`: the branches then pass each other by.
fn settle_knot(sampler: &Sampler<'_>, at: (f64, f64), pixel: (f64, f64)) -> Option<Solved> {
    let step = [pixel.0, pixel.1];
    let g = |p: [f64; 2]| gradient(sampler, p, step);
    let solved = newton(&g, [at.0, at.1], step, 2.0 * DRIFT)?;
    let j = solved.slopes;
    let saddle = j[0][0] * j[1][1] - j[0][1] * j[1][0] < 0.0;
    let bend = j[0][0].abs() + j[0][1].abs() + j[1][0].abs() + j[1][1].abs();
    let level = value(sampler, &solved.at)?;
    (saddle && level.abs() <= LEVEL * bend).then_some(solved)
}

/// Samplers of one link: of its difference and, for a condition joined by
/// words, of the comparisons it was put together from.
struct Field<'a> {
    whole: Sampler<'a>,
    parts: Vec<Sampler<'a>>,
}

impl<'a> Field<'a> {
    /// None when the difference of the link cannot be sampled. A comparison
    /// that cannot be is left out, as are those beyond `MAX_PARTS`.
    fn of(link: &Link, session: &'a Session, tables: &'a dyn Tables) -> Option<Field<'a>> {
        let sampler = |source: &str| session.sampler(source, &["x", "y"], tables).ok();
        let whole = sampler(&link.source)?;
        let parts = link.parts().iter().take(MAX_PARTS).filter_map(|part| sampler(part.as_str())).collect();
        Some(Field { whole, parts })
    }
}

/// True when the boundary of a condition turns at a corner in pixel x, or
/// without `upright` in y. `solved` holds the corner and the slopes of the
/// two comparisons that are nought there. The boundary leaves the corner
/// along one half of the curve of each, the half on which the condition
/// stays nought; it turns where both halves lead to one side.
fn corner_turns(whole: &Sampler<'_>, solved: &Solved, step: [f64; 2], upright: bool) -> bool {
    let turning = if upright { 0 } else { 1 };
    let mut sides = [0.0f64; 2];
    for (side, slopes) in sides.iter_mut().zip(&solved.slopes) {
        // Tangent of the comparison, in pixels.
        let (tx, ty) = (-slopes[1], slopes[0]);
        let length = tx.hypot(ty);
        if !(length > 0.0) {
            return false;
        }
        let t = [tx / length, ty / length];
        // Size of the condition one pixel along the tangent.
        let off = |sign: f64| {
            let p = [solved.at[0] + sign * t[0] * step[0], solved.at[1] + sign * t[1] * step[1]];
            value(whole, &p).map(f64::abs)
        };
        let (Some(ahead), Some(behind)) = (off(1.0), off(-1.0)) else { return false };
        if ahead == behind {
            return false;
        }
        *side = if ahead < behind { t[turning] } else { -t[turning] };
    }
    sides[0] * sides[1] > 0.0
}

/// Settles a turn of a link near a data point as `settle_turn` does. Where
/// that fails for a condition joined by words, which is not smooth where
/// two of its comparisons meet, the turn is looked for on each comparison
/// and then at the corners, the places two comparisons are nought
/// together. Either is kept when it lies on the boundary of the condition,
/// and a corner when the boundary turns there.
fn settle_on(field: &Field<'_>, at: (f64, f64), pixel: (f64, f64), upright: bool) -> Option<Solved> {
    if let Some(solved) = settle_turn(&field.whole, at, pixel, upright) {
        return Some(solved);
    }
    let step = [pixel.0, pixel.1];
    let on_edge = |solved: &Solved| {
        let slope = solved.slopes[0][0].abs() + solved.slopes[0][1].abs();
        value(&field.whole, &solved.at).is_some_and(|v| v.abs() <= EDGE * slope)
    };
    for part in &field.parts {
        if let Some(solved) = settle_turn(part, at, pixel, upright).filter(|solved| on_edge(solved)) {
            return Some(solved);
        }
    }
    for (n, first) in field.parts.iter().enumerate() {
        for second in &field.parts[n + 1..] {
            let g = |p: [f64; 2]| -> Option<[f64; 2]> { Some([value(first, &p)?, value(second, &p)?]) };
            let corner = newton(&g, [at.0, at.1], step, DRIFT);
            let turns = |solved: &Solved| on_edge(solved) && corner_turns(&field.whole, solved, step, upright);
            if let Some(solved) = corner.filter(|solved| turns(solved)) {
                return Some(solved);
            }
        }
    }
    None
}

/// The value of the variable of one curve at which it touches another
/// near the stretches `a` and `b` of their variables: where the tangents
/// are parallel and the gap between the curves stands across them. None
/// where the search does not settle and where the curves are more than
/// `TOUCH` pixels apart there.
fn touch_of(
    p: &dyn Fn(f64) -> Option<(f64, f64)>,
    q: &dyn Fn(f64) -> Option<(f64, f64)>,
    a: (f64, f64),
    b: (f64, f64),
    pixel: (f64, f64),
) -> Option<Located> {
    let step = [a.1 - a.0, b.1 - b.0];
    // Travel of a curve per step of its variable, in pixels.
    let travel = |curve: &dyn Fn(f64) -> Option<(f64, f64)>, v: f64, h: f64| -> Option<(f64, f64)> {
        let (hi, lo) = (curve(v + h * DIFF)?, curve(v - h * DIFF)?);
        Some(((hi.0 - lo.0) / (2.0 * DIFF * pixel.0), (hi.1 - lo.1) / (2.0 * DIFF * pixel.1)))
    };
    // Gap between the curves, in pixels.
    let gap = |v: [f64; 2]| -> Option<(f64, f64)> {
        let (u, w) = (p(v[0])?, q(v[1])?);
        Some(((u.0 - w.0) / pixel.0, (u.1 - w.1) / pixel.1))
    };
    let g = |v: [f64; 2]| -> Option<[f64; 2]> {
        let (dp, dq, off) = (travel(p, v[0], step[0])?, travel(q, v[1], step[1])?, gap(v)?);
        Some([dp.0 * dq.1 - dp.1 * dq.0, off.0 * dq.0 + off.1 * dq.1])
    };
    let solved = newton(&g, [0.5 * (a.0 + a.1), 0.5 * (b.0 + b.1)], step, 2.0)?;
    let off = gap(solved.at)?;
    (off.0.hypot(off.1) <= TOUCH).then_some(Located { at: solved.at[0], error: solved.moved * step[0] })
}

/// Settles the crossing of two curves on the stretches `a` and `b` of
/// their variables: the two values at which the curves are at one place.
/// None where the search does not settle near the stretches and where the
/// tangents are parallel there. With `own` both are one curve, and the two
/// values have to be apart.
fn tie(
    p: &dyn Fn(f64) -> Option<(f64, f64)>,
    q: &dyn Fn(f64) -> Option<(f64, f64)>,
    a: (f64, f64),
    b: (f64, f64),
    own: bool,
) -> Option<Solved> {
    let g = |t: [f64; 2]| -> Option<[f64; 2]> {
        let (u, v) = (p(t[0])?, q(t[1])?);
        Some([u.0 - v.0, u.1 - v.1])
    };
    let step = [a.1 - a.0, b.1 - b.0];
    let solved = newton(&g, [0.5 * (a.0 + a.1), 0.5 * (b.0 + b.1)], step, 2.0)?;
    // The columns of the slopes are the two tangents.
    let j = solved.slopes;
    let cross = j[0][0] * j[1][1] - j[0][1] * j[1][0];
    let sizes = j[0][0].hypot(j[1][0]) * j[0][1].hypot(j[1][1]);
    let apart = !own || (solved.at[0] - solved.at[1]).abs() > step[0].max(step[1]);
    (cross.abs() > SLANT * sizes && apart).then_some(solved)
}

/// A refined point with the estimated error of each coordinate.
struct Refined {
    at: (f64, f64),
    error: (f64, f64),
    /// The pictures touch at the point without passing each other.
    touch: bool,
}

/// The point of a curve at a located value of its variable. The errors of
/// the coordinates are what the error of the value moves them by.
fn on_curve(point: &dyn Fn(f64) -> Option<(f64, f64)>, found: Located) -> Option<Refined> {
    let at = point(found.at)?;
    let beside = point(found.at + found.error).or_else(|| point(found.at - found.error));
    let error = beside.map_or((0.0, 0.0), |p| ((p.0 - at.0).abs(), (p.1 - at.1).abs()));
    Some(Refined { at, error, touch: false })
}

/// Keeps of two refined points the one nearer to a place, in pixels.
fn nearer(best: &mut Option<Refined>, found: Refined, at: (f64, f64), pixel: (f64, f64)) {
    let off = |p: (f64, f64)| ((p.0 - at.0) / pixel.0).hypot((p.1 - at.1) / pixel.1);
    if best.as_ref().map_or(true, |held| off(found.at) < off(held.at)) {
        *best = Some(found);
    }
}

/// Refines the crossing of a curve and a relation: a root of a link of the
/// relation along the curve, on the stretch of the variable of the curve.
fn curve_on_relation(
    curve: &Row,
    span: Option<(f64, f64)>,
    links: &[Link],
    at: (f64, f64),
    pixel: (f64, f64),
    session: &Session,
    tables: &dyn Tables,
) -> Option<Refined> {
    let Kind::Curve { form, source, .. } = &curve.kind else { return None };
    let (span, degrees) = (span?, session.angles() == Angles::Degrees);
    let sampler = session.sampler(source, &[form.variable()], tables).ok()?;
    let point = |t: f64| curve::point(&sampler, *form, t, degrees).ok().flatten();
    let mut best = None;
    for link in links {
        let Ok(field) = session.sampler(&link.source, &["x", "y"], tables) else { continue };
        let along = |t: f64| point(t).and_then(|p| value(&field, &[p.0, p.1]));
        let crossed = zero(&along, span).or_else(|| zero(&along, widened(span)));
        let found = match crossed {
            Some(found) => on_curve(&point, found),
            // Without a change of sign the curve may touch the relation,
            // which is then least in size along it at the place, and
            // nought within `TOUCH` pixels by its slope.
            None => lowest(&|t: f64| along(t).map(f64::abs), widened(span)).and_then(|found| {
                let p = point(found.at)?;
                let slopes = gradient(&field, [p.0, p.1], [pixel.0, pixel.1])?;
                let refined = on_curve(&point, found)?;
                let near = along(found.at)?.abs() <= TOUCH * slopes[0].hypot(slopes[1]);
                near.then_some(Refined { touch: true, ..refined })
            }),
        };
        if let Some(found) = found {
            nearer(&mut best, found, at, pixel);
        }
    }
    best
}

/// Refines a crossing of two pictures, or of a curve with itself.
fn refine_crossing(
    mark: &Mark,
    own: &Row,
    other: &Row,
    pixel: (f64, f64),
    session: &Session,
    tables: &dyn Tables,
) -> Option<Refined> {
    let degrees = session.angles() == Angles::Degrees;
    // A relation crosses itself at a saddle of one of its links.
    if let (Sort::Knot, Kind::Relation { links }) = (mark.sort, &own.kind) {
        return links.iter().filter(|link| link.parts().is_empty()).find_map(|link| {
            let sampler = session.sampler(&link.source, &["x", "y"], tables).ok()?;
            let solved = settle_knot(&sampler, mark.at, pixel)?;
            let error = (solved.moved * pixel.0, solved.moved * pixel.1);
            Some(Refined { at: (solved.at[0], solved.at[1]), error, touch: false })
        });
    }
    match (&own.kind, &other.kind) {
        // Two curves y over x cross at a root of their difference, which
        // is one expression and one search.
        (Kind::Curve { form: Form::Explicit, source: f, .. }, Kind::Curve { form: Form::Explicit, source: g, .. })
            if mark.sort == Sort::Meeting =>
        {
            let (a, b) = (mark.span?, mark.span_other?);
            let span = (a.0.min(b.0), a.1.max(b.1));
            let sampler = session.sampler(&format!("({}) - ({})", f, g), &["x"], tables).ok()?;
            let gap = |x: f64| value(&sampler, &[x]);
            let (found, touch) = match zero(&gap, span).or_else(|| zero(&gap, widened(span))) {
                Some(found) => (found, false),
                // Without a change of sign the curves may touch: their
                // difference is then least in size, and nought, there.
                None => {
                    let found = lowest(&|x: f64| gap(x).map(f64::abs), widened(span))?;
                    if !(gap(found.at)?.abs() <= TOUCH * pixel.1) {
                        return None;
                    }
                    (found, true)
                }
            };
            let at = (found.at, height(session, tables, f, found.at)?);
            Some(Refined { at, error: (found.error, 0.0), touch })
        }
        (Kind::Curve { form: f, source: s, .. }, Kind::Curve { form: g, source: r, .. }) => {
            let (a, b) = (mark.span?, mark.span_other?);
            let first = session.sampler(s, &[f.variable()], tables).ok()?;
            let second = session.sampler(r, &[g.variable()], tables).ok()?;
            let p = |t: f64| curve::point(&first, *f, t, degrees).ok().flatten();
            let q = |t: f64| curve::point(&second, *g, t, degrees).ok().flatten();
            if let Some(solved) = tie(&p, &q, a, b, mark.sort == Sort::Knot) {
                return on_curve(&p, Located { at: solved.at[0], error: solved.moved * (a.1 - a.0) });
            }
            // With parallel tangents the curves may touch. A curve that
            // touches itself is not searched for.
            if mark.sort == Sort::Knot {
                return None;
            }
            let found = touch_of(&p, &q, a, b, pixel)?;
            on_curve(&p, found).map(|refined| Refined { touch: true, ..refined })
        }
        (Kind::Curve { .. }, Kind::Relation { links }) => {
            curve_on_relation(own, mark.span, links, mark.at, pixel, session, tables)
        }
        (Kind::Relation { links }, Kind::Curve { .. }) => {
            curve_on_relation(other, mark.span_other, links, mark.at, pixel, session, tables)
        }
        (Kind::Relation { links: ours }, Kind::Relation { links: theirs }) => {
            let mut best = None;
            for (first, second) in ours.iter().flat_map(|first| theirs.iter().map(move |second| (first, second))) {
                let Ok(fa) = session.sampler(&first.source, &["x", "y"], tables) else { continue };
                let Ok(fb) = session.sampler(&second.source, &["x", "y"], tables) else { continue };
                let g = |p: [f64; 2]| -> Option<[f64; 2]> { Some([value(&fa, &p)?, value(&fb, &p)?]) };
                if let Some(solved) = newton(&g, [mark.at.0, mark.at.1], [pixel.0, pixel.1], DRIFT) {
                    let error = (solved.moved * pixel.0, solved.moved * pixel.1);
                    nearer(&mut best, Refined { at: (solved.at[0], solved.at[1]), error, touch: false }, mark.at, pixel);
                }
            }
            best
        }
        _ => None,
    }
}

/// A located minimum with the error its flatness allows. Around a minimum
/// a function does not change within rounding over a stretch that follows
/// from how far it rises to the farther end of `span`, taken as a parabola.
/// The bracket of the search may close further than that, next to nought
/// in particular, and its half width then understates the error.
fn flat(f: &dyn Fn(f64) -> Option<f64>, found: Located, span: (f64, f64)) -> Located {
    let far = if (span.1 - found.at).abs() > (found.at - span.0).abs() { span.1 } else { span.0 };
    match (f(far), f(found.at)) {
        (Some(high), Some(low)) if high > low => {
            let rise = high - low;
            let floor = (far - found.at).abs() * (f64::EPSILON * low.abs().max(rise) / rise).sqrt();
            Located { at: found.at, error: found.error.max(floor) }
        }
        _ => found,
    }
}

/// Refines a special point by the search of its sort; see the module note.
/// `own` is the row of the point and `other` the second row of a crossing;
/// `pixel` is the size of a pixel at the point in data units. None where
/// the search finds nothing.
fn refine(
    mark: &Mark,
    own: &Row,
    other: Option<&Row>,
    pixel: (f64, f64),
    session: &Session,
    tables: &dyn Tables,
) -> Option<Refined> {
    let degrees = session.angles() == Angles::Degrees;
    match (mark.sort, &own.kind) {
        (Sort::Meeting | Sort::Knot, _) => refine_crossing(mark, own, other?, pixel, session, tables),
        (sort, Kind::Curve { form, source, .. }) => {
            let span = mark.span?;
            let sampler = session.sampler(source, &[form.variable()], tables).ok()?;
            let point = |t: f64| curve::point(&sampler, *form, t, degrees).ok().flatten();
            let x = |t: f64| point(t).map(|p| p.0);
            let y = |t: f64| point(t).map(|p| p.1);
            // A greatest value is the least of the negated coordinate.
            let found = match sort {
                Sort::Root => zero(&y, span)?,
                Sort::Intercept => zero(&x, span)?,
                turn => {
                    let sign = if matches!(turn, Sort::Maximum | Sort::Right) { -1.0 } else { 1.0 };
                    let level = matches!(turn, Sort::Left | Sort::Right);
                    let coordinate = |t: f64| point(t).map(|p| sign * if level { p.0 } else { p.1 });
                    let found = flat(&coordinate, lowest(&coordinate, span)?, span);
                    // A turn on the closure of a ring lies on one of two
                    // stretches; the lower of the two places is the turn.
                    let second = mark
                        .span_other
                        .and_then(|rest| lowest(&coordinate, rest).map(|second| flat(&coordinate, second, rest)));
                    match second {
                        Some(second)
                            if matches!((coordinate(second.at), coordinate(found.at)), (Some(a), Some(b)) if a < b) =>
                        {
                            second
                        }
                        _ => found,
                    }
                }
            };
            let mut refined = on_curve(&point, found)?;
            match sort {
                Sort::Root => refined.at.1 = 0.0,
                Sort::Intercept => refined.at.0 = 0.0,
                _ => {}
            }
            Some(refined)
        }
        (sort, Kind::Relation { links }) => {
            let at = mark.at;
            let mut best = None;
            for link in links {
                let Some(field) = Field::of(link, session, tables) else { continue };
                let sampler = &field.whole;
                // An axis is passed within two pixels of where the picture
                // passes it.
                let found = match sort {
                    Sort::Root => zero(&|x: f64| value(&sampler, &[x, 0.0]), (at.0 - 2.0 * pixel.0, at.0 + 2.0 * pixel.0))
                        .map(|found| Refined { at: (found.at, 0.0), error: (found.error, 0.0), touch: false }),
                    Sort::Intercept => {
                        zero(&|y: f64| value(&sampler, &[0.0, y]), (at.1 - 2.0 * pixel.1, at.1 + 2.0 * pixel.1))
                            .map(|found| Refined { at: (0.0, found.at), error: (0.0, found.error), touch: false })
                    }
                    turn => settle_on(&field, at, pixel, matches!(turn, Sort::Left | Sort::Right)).map(|solved| {
                        let error = (solved.moved * pixel.0, solved.moved * pixel.1);
                        Refined { at: (solved.at[0], solved.at[1]), error, touch: false }
                    }),
                };
                if let Some(found) = found {
                    nearer(&mut best, found, at, pixel);
                }
            }
            best
        }
        _ => None,
    }
}

/// The point a mark is read out as and the text of the readout.
fn describe(mark: &Mark, rows: &[Row], view: View, session: &Session, tables: &dyn Tables) -> ((f64, f64), String) {
    let row = |id: u32| rows.iter().find(|row| row.id == id);
    let scale = view.density(mark.at.0, mark.at.1);
    let pixel = (1.0 / scale.0, 1.0 / scale.1);
    let name = mark.sort.name(mark.plain);
    let refined = row(mark.row).and_then(|own| refine(mark, own, mark.other.and_then(row), pixel, session, tables));
    let Some(found) = refined else {
        let (x, y) = (rounded(mark.at.0, scale.0), rounded(mark.at.1, scale.1));
        return (mark.at, format!("{} ({}, {})", name, number(x, 10), number(y, 10)));
    };

    // What is left of nought after a search is rounding residue.
    let scale = view.density(found.at.0, found.at.1);
    // So is a coordinate smaller than twice the estimated error it was
    // found with: a turn is located to about the square root of the machine
    // precision, which the other coordinate carries over.
    let settle = |v: f64, per: f64, error: f64| if v.abs() * per <= RESIDUE || v.abs() <= 2.0 * error { 0.0 } else { v };
    let mut at = (settle(found.at.0, scale.0, found.error.0), settle(found.at.1, scale.1, found.error.1));
    // A turn that lies on an axis is a place the picture touches it.
    let mut head = if found.touch { "touching".to_string() } else { name.to_string() };
    match mark.sort {
        Sort::Minimum | Sort::Maximum if at.1.abs() * scale.1 <= TOUCH => {
            at.1 = 0.0;
            head = format!("{}, {}", Sort::Root.name(mark.plain), name);
        }
        Sort::Left | Sort::Right if at.0.abs() * scale.0 <= TOUCH => {
            at.0 = 0.0;
            head = format!("{}, {}", Sort::Intercept.name(mark.plain), name);
        }
        _ => {}
    }
    let x = with_error(at.0, found.error.0, 8.0 * pixel.0);
    let y = with_error(at.1, found.error.1, 8.0 * pixel.1);
    (at, format!("{} ({}, {})", head, x, y))
}

impl Graph {
    /// Reads the special points off the pictures of the visible rows, as
    /// they stand, for an area and a view, and confirms by a search those
    /// that need it; see the module note. Without the setting none are
    /// kept. Every call makes the readout out of date.
    pub(super) fn find_marks(&mut self, target: (Rect, View), session: &Session, tables: &dyn Tables) {
        self.marked = true;
        self.generation = self.generation.wrapping_add(1);
        self.marks.clear();
        if !self.points {
            return;
        }
        let (rect, view) = target;
        let degrees = session.angles() == Angles::Degrees;
        let Graph { rows, marks, .. } = self;
        let origin = view.px(rect, 0.0, 0.0);
        let drawn = |row: &&Row| {
            row.visible && !row.path.is_empty() && matches!(row.kind, Kind::Curve { .. } | Kind::Relation { .. })
        };
        let shown: Vec<(&Row, Cow<'_, [Px]>)> =
            rows.iter().filter(drawn).map(|row| (row, in_frame(row, target))).collect();
        let data = |p: Px| view.data(rect, p.0, p.1);
        let pixel = |at: (f64, f64)| {
            let per = view.density(at.0, at.1);
            (1.0 / per.0, 1.0 / per.1)
        };
        // A point of one sort on the same rows is kept once: two pieces may
        // show one place.
        let mut note = |mark: Mark| {
            let p = view.px(rect, mark.at.0, mark.at.1);
            let twice = marks.iter().any(|held: &Mark| {
                let q = view.px(rect, held.at.0, held.at.1);
                held.sort == mark.sort && held.row == mark.row && held.other == mark.other && (p.0 - q.0).hypot(p.1 - q.1) < 0.5
            });
            if !twice {
                marks.push(mark);
            }
        };

        let (mut found, mut turns) = (Vec::new(), Vec::new());
        let mut close: Vec<Px> = Vec::new();
        for (row, path) in &shown {
            for (sort, level, upright) in [(Sort::Root, origin.1, false), (Sort::Intercept, origin.0, true)] {
                found.clear();
                crossings(path, level, upright, &mut found);
                for place in &found {
                    note(Mark { span: span_of(row, place.a, place.b), ..Mark::on(sort, data(place.at), row) });
                }
            }
            match &row.kind {
                Kind::Curve { form, source, .. } => {
                    // The variable of a curve over an axis does not turn.
                    let sides: &[(bool, Sort, Sort)] = match form {
                        Form::Explicit => &[Y_TURNS],
                        Form::Inverse => &[X_TURNS],
                        Form::Parametric | Form::Polar => &[Y_TURNS, X_TURNS],
                    };
                    for (upright, least, greatest) in sides.iter().copied() {
                        turns.clear();
                        bends(path, upright, &mut turns);
                        for (place, low) in &turns {
                            let sort = if *low { least } else { greatest };
                            // A turn on the closure of a ring is read from
                            // the last and the first piece of its run.
                            let (span, span_other) = if place.a > place.b {
                                ring_spans(row, path, place.a, place.b)
                            } else {
                                (span_of(row, place.a, place.b), None)
                            };
                            note(Mark { span, span_other, ..Mark::on(sort, data(place.at), row) });
                        }
                    }
                    if !form.ranged() {
                        continue;
                    }
                    // A curve over a parameter may cross itself. A place
                    // is kept where the search confirms it.
                    found.clear();
                    between(path, path, rect, true, 4 * MAX_MARKS, &mut found);
                    if found.is_empty() {
                        continue;
                    }
                    let Ok(sampler) = session.sampler(source, &[form.variable()], tables) else { continue };
                    let point = |t: f64| curve::point(&sampler, *form, t, degrees).ok().flatten();
                    let mut kept = 0;
                    for place in &found {
                        let spans = (span_of(row, place.a, place.a + 1), span_of(row, place.b, place.b + 1));
                        let (Some(a), Some(b)) = spans else { continue };
                        let Some(at) = tie(&point, &point, a, b, true).and_then(|solved| point(solved.at[0])) else {
                            continue;
                        };
                        note(Mark { span: Some(a), other: Some(row.id), span_other: Some(b), ..Mark::on(Sort::Knot, at, row) });
                        kept += 1;
                        if kept == MAX_MARKS {
                            break;
                        }
                    }
                }
                Kind::Relation { links } => {
                    // The contour comes off a lattice; a turn is kept where
                    // the search confirms it.
                    let fields: Vec<Field<'_>> =
                        links.iter().filter_map(|link| Field::of(link, session, tables)).collect();
                    for (upright, least, greatest) in [Y_TURNS, X_TURNS] {
                        turns.clear();
                        bends(path, upright, &mut turns);
                        for (place, low) in &turns {
                            let at = data(place.at);
                            let settled = fields.iter().find_map(|field| settle_on(field, at, pixel(at), upright));
                            if let Some(solved) = settled {
                                let sort = if *low { least } else { greatest };
                                note(Mark::on(sort, (solved.at[0], solved.at[1]), row));
                            }
                        }
                    }
                    // Where the contour comes near itself its curve may
                    // cross itself; the lattice draws two branches that pass
                    // each other by there. A condition joined by words is
                    // not smooth and is not searched.
                    close.clear();
                    approaches(path, rect, DRIFT, MAX_MARKS, &mut close);
                    for place in &close {
                        let at = data(*place);
                        let smooth = fields.iter().filter(|field| field.parts.is_empty());
                        let settled = smooth.filter_map(|field| settle_knot(&field.whole, at, pixel(at))).next();
                        if let Some(solved) = settled {
                            let knot = Mark::on(Sort::Knot, (solved.at[0], solved.at[1]), row);
                            note(Mark { other: Some(row.id), ..knot });
                        }
                    }
                }
                _ => {}
            }
        }
        for (k, (row, path)) in shown.iter().enumerate() {
            for (other, theirs) in &shown[k + 1..] {
                found.clear();
                between(path, theirs, rect, false, MAX_MARKS, &mut found);
                for place in &found {
                    note(Mark {
                        span: span_of(row, place.a, place.a + 1),
                        other: Some(other.id),
                        span_other: span_of(other, place.b, place.b + 1),
                        plain: explicit(row) && explicit(other),
                        ..Mark::on(Sort::Meeting, data(place.at), row)
                    });
                }
            }
        }
    }

    /// Makes the readout for the pointer: a special point within reach, a
    /// place on the nearest curve otherwise, and none while the pointer is
    /// away from both, outside the area or holds a drag. A readout that
    /// still stands is kept, so a pointer at rest costs no evaluation.
    pub(super) fn read_out(&mut self, ui: &Ui, target: (Rect, View), session: &Session, tables: &dyn Tables) {
        let (rect, view) = target;
        let pointer = match ui.custom_hover(VIEW) {
            Some((fx, fy)) if !ui.pointer_held() => {
                (rect.x as f64 + (fx * rect.w) as f64, rect.y as f64 + (fy * rect.h) as f64)
            }
            _ => {
                self.readout = None;
                return;
            }
        };
        let Graph { rows, marks, readout, generation, .. } = self;
        let generation = *generation;
        let kept = |readout: &Option<Readout>, key: Key| readout.as_ref().is_some_and(|held| held.key == key);

        // A special point near the pointer wins over the curve it lies on.
        let snap = ui.m(SNAP) as f64;
        let distance = |mark: &Mark| {
            let p = view.px(rect, mark.at.0, mark.at.1);
            (p.0 - pointer.0).hypot(p.1 - pointer.1)
        };
        let near = marks.iter().enumerate().map(|(index, mark)| (index, distance(mark)));
        if let Some((index, _)) = near.filter(|(_, d)| *d <= snap).min_by(|a, b| a.1.total_cmp(&b.1)) {
            let key = Key::Mark { index, generation };
            if !kept(readout, key) {
                let (at, text) = describe(&marks[index], rows, view, session, tables);
                *readout = Some(Readout { key, at, text });
            }
            return;
        }

        // The nearest curve, with the point of its picture in data
        // coordinates. A picture of another view is asked in its own pixels.
        let reach = ui.m(REACH) as f64;
        let mut best: Option<(&Row, (f64, f64), f64)> = None;
        let drawn = |row: &&Row| row.visible && matches!(row.kind, Kind::Curve { .. } | Kind::Relation { .. });
        for row in rows.iter().filter(drawn) {
            let (area, traced) = row.frame.unwrap_or(target);
            let q = if (area, traced) == target {
                pointer
            } else {
                let (x, y) = view.data(rect, pointer.0, pointer.1);
                traced.px(area, x, y)
            };
            if let Some((p, d)) = nearest(&row.path, q) {
                if d <= reach && d < best.map_or(f64::INFINITY, |held| held.2) {
                    best = Some((row, traced.data(area, p.0, p.1), d));
                }
            }
        }
        let Some((row, on_path, _)) = best else {
            *readout = None;
            return;
        };

        if let Kind::Curve { form: Form::Explicit, source, .. } = &row.kind {
            let under = view.data(rect, pointer.0, pointer.1);
            let x = rounded(under.0, view.density(under.0, under.1).0);
            let key = Key::Curve { row: row.id, x: x.to_bits(), y: 0, generation };
            if kept(readout, key) {
                return;
            }
            if let Some(y) = height(session, tables, source, x) {
                let text = format!("({}, {})", number(x, 10), number(y, 6));
                *readout = Some(Readout { key, at: (x, y), text });
                return;
            }
        }
        let scale = view.density(on_path.0, on_path.1);
        let (x, y) = (rounded(on_path.0, scale.0), rounded(on_path.1, scale.1));
        let key = Key::Curve { row: row.id, x: x.to_bits(), y: y.to_bits(), generation };
        if !kept(readout, key) {
            let text = format!("({}, {})", number(x, 10), number(y, 10));
            *readout = Some(Readout { key, at: on_path, text });
        }
    }

    /// Notes a left press on the plane at a pixel position, with the point
    /// named under the pointer at that moment.
    pub(super) fn begin_click(&mut self, at: Px) {
        let named = self.readout.as_ref().map(|held| (held.at, held.text.clone()));
        self.click = Some(Click { at, travel: 0.0, named });
    }

    /// Adds pointer travel in pixels to the press in progress.
    pub(super) fn note_travel(&mut self, distance: f32) {
        if let Some(click) = self.click.as_mut() {
            click.travel += distance;
        }
    }

    /// Ends the press in progress. One that travelled nowhere is a click.
    pub(super) fn end_click(&mut self, ui: &Ui, rect: Rect, view: View) {
        let Some(click) = self.click.take() else { return };
        if click.travel <= ui.m(CLICK_SLACK) {
            self.toggle_pin(rect, view, click, ui.m(SNAP) as f64);
        }
    }

    /// Removes the pinned point within `snap` pixels of a click, or pins
    /// the point that was named when the button went down.
    fn toggle_pin(&mut self, rect: Rect, view: View, click: Click, snap: f64) {
        let down = click.at;
        let near = |at: (f64, f64)| {
            let p = view.px(rect, at.0, at.1);
            (p.0 - down.0).hypot(p.1 - down.1) <= snap
        };
        if let Some(index) = self.pins.iter().position(|pin| near(pin.at)) {
            self.pins.remove(index);
            return;
        }
        if let (Some((at, text)), true) = (click.named, self.pins.len() < MAX_PINS) {
            self.pins.push(Pin { at, text });
        }
    }

    /// Draws the special points and the readout through a view. The caller
    /// has the clip of the area in place.
    pub(super) fn draw_marks(&self, ui: &Ui, fonts: &mut FontSystem, list: &mut DrawList, rect: Rect, view: View) {
        let t = &ui.theme;
        let (hair, side) = (ui.line(1.0), ui.line(7.0));
        let square =
            |p: (f64, f64)| Rect::new((p.0 as f32 - side * 0.5).round(), (p.1 as f32 - side * 0.5).round(), side, side);
        let inside = |p: (f64, f64)| p.0.is_finite() && p.1.is_finite() && rect.contains(p.0 as f32, p.1 as f32);
        for mark in &self.marks {
            let p = view.px(rect, mark.at.0, mark.at.1);
            if inside(p) {
                list.fill_rect(square(p), t.data_background);
                list.stroke_rect(square(p), hair, t.text_dim);
            }
        }

        // The pinned points, then the point under the pointer on top.
        let pinned = self.pins.iter().map(|pin| (pin.at, pin.text.as_str()));
        let named = pinned.chain(self.readout.iter().map(|held| (held.at, held.text.as_str())));
        let px = ui.font_px();
        let pad = ui.m(4.0);
        for (at, text) in named {
            let p = view.px(rect, at.0, at.1);
            if !inside(p) {
                continue;
            }
            list.fill_rect(square(p), t.text);

            // The label stands above and to the right of the point, and on
            // the other side where the area ends.
            let width = fonts.measure(text, FontId::Mono, px) + pad * 2.0;
            let height = fonts.line_height(FontId::Mono, px) + pad;
            let (mut x, mut y) = (p.0 as f32 + side, p.1 as f32 - side - height);
            if x + width > rect.right() {
                x = p.0 as f32 - side - width;
            }
            if y < rect.y {
                y = p.1 as f32 + side;
            }
            let plate = Rect::new(x.max(rect.x).round(), y.round(), width.round(), height.round());
            list.fill_rect(plate, t.surface_dark.with_alpha(0.9));
            list.stroke_rect(plate, hair, t.border_strong);
            let baseline = fonts.baseline_centered(FontId::Mono, px, plate.y, plate.h);
            fonts.draw_text(list, (plate.x + pad).round(), baseline, text, FontId::Mono, px, t.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::eval::NoTables;
    use crate::calc::format::Notation;
    use crate::config::ini::Ini;
    use std::f64::consts::{FRAC_PI_2, PI};
    use std::time::{Duration, Instant};

    /// A graph with the stated rows, traced for a square area of four
    /// hundred pixels that shows five units to every side of the origin,
    /// with its special points read off.
    fn traced(lines: &[&str]) -> (Graph, Session, (Rect, View)) {
        let (mut session, mut revision) = (Session::new(), 0u64);
        let mut graph = Graph::new(&Ini::new());
        graph.rows.clear();
        for line in lines {
            let at = graph.rows.len();
            graph.insert_row(at, line.to_string());
        }
        graph.sync(&mut session, &NoTables, &Notation::default(), &mut revision);
        let target = (Rect::new(0.0, 0.0, 400.0, 400.0), View::new((0.0, 0.0), (40.0, 40.0)));
        let far = Instant::now() + Duration::from_secs(3600);
        for row in &mut graph.rows {
            while row.stale(target) {
                row.advance(target, &mut crate::graph::Snapshot::of(&session, &NoTables), far);
            }
        }
        graph.find_marks(target, &session, &NoTables);
        (graph, session, target)
    }

    /// The mark of a sort within a fiftieth of a unit of a place.
    fn near(graph: &Graph, sort: Sort, plain: bool, x: f64, y: f64) -> Option<Mark> {
        let fits = |m: &&Mark| m.sort == sort && m.plain == plain && (m.at.0 - x).abs() < 0.02 && (m.at.1 - y).abs() < 0.02;
        graph.marks.iter().find(fits).copied()
    }

    #[test]
    fn axis_passages_are_read_off_a_polyline() {
        // y = (x - 5)^2 - 4 at whole x: nought at the vertices 3 and 7.
        let path: Vec<Px> = (0..=10).map(|k| (k as f64, (k as f64 - 5.0).powi(2) - 4.0)).collect();
        let mut found = Vec::new();
        crossings(&path, 0.0, false, &mut found);
        assert_eq!(found.iter().map(|f| f.at).collect::<Vec<Px>>(), [(3.0, 0.0), (7.0, 0.0)]);

        found.clear();
        crossings(&path, 4.5, true, &mut found);
        assert_eq!(found, [Found { at: (4.5, -3.5), a: 4, b: 5 }]);

        // A break is not passed across.
        let broken = [(0.0, -1.0), (f64::NAN, f64::NAN), (1.0, 1.0)];
        found.clear();
        crossings(&broken, 0.0, false, &mut found);
        assert!(found.is_empty());
    }

    #[test]
    fn pictures_turn_and_cross() {
        // A square ring that stands on a corner turns at all four.
        let ring = [(10.0, 0.0), (20.0, 10.0), (10.0, 20.0), (0.0, 10.0), (10.0, 0.0)];
        let close = |p: Px, x: f64, y: f64| (p.0 - x).abs() < 1.0e-9 && (p.1 - y).abs() < 1.0e-9;
        let mut turns = Vec::new();
        bends(&ring, false, &mut turns);
        assert_eq!(turns.len(), 2);
        assert!(close(turns[0].0.at, 10.0, 20.0) && !turns[0].1 && (turns[0].0.a, turns[0].0.b) == (1, 3));
        // The ring closes on its first corner, where pixel y is least; the
        // first neighbour stands behind the second there.
        assert!(close(turns[1].0.at, 10.0, 0.0) && turns[1].1 && (turns[1].0.a, turns[1].0.b) == (3, 1));
        turns.clear();
        bends(&ring, true, &mut turns);
        assert!(turns.len() == 2 && close(turns[0].0.at, 20.0, 10.0) && close(turns[1].0.at, 0.0, 10.0));
        // A level stretch and rounding residue are no turns.
        turns.clear();
        bends(&[(0.0, 1.0), (1.0, 0.0), (2.0, 0.0), (3.0, 1.0)], false, &mut turns);
        bends(&[(0.0, 0.0), (1.0, 1.0e-12), (2.0, 0.0)], false, &mut turns);
        assert!(turns.is_empty());

        // A polyline that turns back meets a level line twice.
        let area = Rect::new(0.0, 0.0, 20.0, 20.0);
        let bridge = [(5.0, 0.0), (5.0, 10.0), (15.0, 10.0), (15.0, 0.0)];
        let level = [(0.0, 4.0), (20.0, 4.0)];
        let mut found = Vec::new();
        between(&bridge, &level, area, false, MAX_MARKS, &mut found);
        assert_eq!(found, [Found { at: (5.0, 4.0), a: 0, b: 0 }, Found { at: (15.0, 4.0), a: 2, b: 0 }]);
        // Outside the area nothing is looked for.
        found.clear();
        between(&bridge, &level, Rect::new(100.0, 100.0, 20.0, 20.0), false, MAX_MARKS, &mut found);
        assert!(found.is_empty());
        // A polyline crosses itself where pieces that are no neighbours do.
        let knot = [(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)];
        between(&knot, &knot, area, true, MAX_MARKS, &mut found);
        assert_eq!(found, [Found { at: (5.0, 5.0), a: 0, b: 2 }]);
    }

    #[test]
    fn two_equations_are_solved_from_a_place_nearby() {
        let root = 2f64.sqrt();
        let g = |p: [f64; 2]| Some([p[0] * p[0] + p[1] * p[1] - 4.0, p[1] - p[0]]);
        let solved = newton(&g, [1.5, 1.3], [0.1, 0.1], 5.0).unwrap();
        assert!((solved.at[0] - root).abs() < 1.0e-7 && (solved.at[1] - root).abs() < 1.0e-7, "{:?}", solved.at);
        // The search may not leave its reach, and needs slopes that tell
        // the unknowns apart.
        assert!(newton(&g, [1.5, 1.3], [0.1, 0.1], 0.5).is_none());
        assert!(newton(&|p: [f64; 2]| Some([p[0] + p[1], 2.0 * (p[0] + p[1])]), [1.0, 1.0], [0.1, 0.1], 5.0).is_none());
    }

    #[test]
    fn readings_are_rounded_to_what_a_pixel_resolves() {
        assert_eq!(number(rounded(3.14159, 45.0), 10), "3.14");
        assert_eq!(number(rounded(0.001, 45.0), 10), "0");
        assert_eq!(number(rounded(1234.5678, 0.02), 10), "1230");
        assert_eq!(with_error(3.14159265, 1.0e-12, 0.2), "3.14159");
        assert_eq!(with_error(3.14159265, 1.0e-3, 0.2), "3.14159 +/- 0.001");
        assert_eq!(with_error(0.0, 1.0e-17, 0.1), "0");
        assert_eq!(nearest(&[(0.0, 0.0), (10.0, 0.0)], (4.0, 3.0)), Some(((4.0, 0.0), 3.0)));
    }

    #[test]
    fn a_turn_on_the_axis_is_named_a_root_and_clicks_pin_points() {
        let (mut graph, session, target) = traced(&["y = (x - 1)^2"]);
        let turn = near(&graph, Sort::Minimum, true, 1.0, 0.0).unwrap();
        let text = describe(&turn, &graph.rows, target.1, &session, &NoTables).1;
        assert_eq!(text, "root, minimum (1, 0)");

        // The point (1, 0) stands at the pixel (240, 200).
        let click = |named| Click { at: (240.0, 200.0), travel: 0.0, named };
        graph.toggle_pin(target.0, target.1, click(Some(((1.0, 0.0), text))), 8.0);
        assert_eq!(graph.pins.len(), 1);
        graph.toggle_pin(target.0, target.1, click(None), 8.0);
        assert!(graph.pins.is_empty());
        graph.toggle_pin(target.0, target.1, click(None), 8.0);
        assert!(graph.pins.is_empty());
    }

    #[test]
    fn a_polyline_that_comes_near_itself_is_noticed() {
        let area = Rect::new(0.0, 0.0, 200.0, 200.0);
        let nan = (f64::NAN, f64::NAN);
        // Two runs that turn four pixels from each other.
        let pair = [(0.0, 0.0), (50.0, 50.0), (100.0, 0.0), nan, (0.0, 104.0), (50.0, 54.0), (100.0, 104.0)];
        let mut out = Vec::new();
        approaches(&pair, area, 8.0, MAX_MARKS, &mut out);
        assert_eq!(out, [(50.0, 52.0)]);
        // Neighbours along one run are not near in that sense.
        out.clear();
        approaches(&[(0.0, 0.0), (3.0, 0.0), (6.0, 0.0), (9.0, 0.0)], area, 8.0, MAX_MARKS, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn relations_cross_themselves_and_conditions_turn_at_their_corners() {
        let (graph, session, target) = traced(&["x^2 = y^2"]);
        let knots: Vec<&Mark> = graph.marks.iter().filter(|mark| mark.sort == Sort::Knot).collect();
        assert_eq!(knots.len(), 1);
        let text = describe(knots[0], &graph.rows, target.1, &session, &NoTables).1;
        assert_eq!(text, "self-crossing (0, 0)");
        // The branches the lattice draws do not turn there.
        let turned = |mark: &Mark| matches!(mark.sort, Sort::Minimum | Sort::Maximum | Sort::Left | Sort::Right);
        assert!(!graph.marks.iter().any(turned));

        // The region above two lines has its lowest place where they meet.
        // Neither line passes a lattice point: a boundary that does has its
        // corner cut level by the contour, which shows no turn to refine.
        let (graph, session, target) = traced(&["y > x - 0.3 and y > -x + 0.1"]);
        let corner = near(&graph, Sort::Minimum, false, 0.2, -0.1).unwrap();
        let text = describe(&corner, &graph.rows, target.1, &session, &NoTables).1;
        assert_eq!(text, "y minimum (0.2, -0.1)");
    }

    #[test]
    fn turns_on_the_closure_of_a_ring_and_touching_curves_are_refined() {
        // The circle closes at its greatest x.
        let (graph, session, target) = traced(&["(2 cos(t), 2 sin(t))"]);
        let seam = near(&graph, Sort::Right, false, 2.0, 0.0).unwrap();
        assert!(seam.span.is_some() && seam.span_other.is_some());
        let text = describe(&seam, &graph.rows, target.1, &session, &NoTables).1;
        assert_eq!(text, "x maximum (2, 0)");

        // A parabola and a circle that stand on the x axis. The marks are
        // stated here: whether the pictures show such a place depends on
        // where their samples fall.
        let (graph, session, target) = traced(&["y = x^2", "y = 0 x", "(cos(t), 1 + sin(t))"]);
        let ids: Vec<u32> = graph.rows.iter().map(|row| row.id).collect();
        let touch = |row: usize, plain: bool, span: (f64, f64), span_other: (f64, f64)| {
            let mark = Mark {
                sort: Sort::Meeting,
                at: (0.0, 0.0),
                row: ids[row],
                other: Some(ids[1]),
                plain,
                span: Some(span),
                span_other: Some(span_other),
            };
            describe(&mark, &graph.rows, target.1, &session, &NoTables).1
        };
        assert_eq!(touch(0, true, (-0.1, 0.03), (-0.02, 0.07)), "touching (0, 0)");
        assert_eq!(touch(2, false, (4.6, 4.75), (-0.04, 0.05)), "touching (0, 0)");
    }

    #[test]
    fn special_points_are_found_and_refined() {
        let (mut graph, session, target) = traced(&["y = sin(x)", "y = 0.5 x", "x^2 + y^2 = 4"]);
        let text = |mark: Mark| describe(&mark, &graph.rows, target.1, &session, &NoTables).1;

        assert_eq!(text(near(&graph, Sort::Root, true, PI, 0.0).unwrap()), "root (3.14159, 0)");
        assert_eq!(text(near(&graph, Sort::Maximum, true, FRAC_PI_2, 1.0).unwrap()), "maximum (1.5708, 1)");
        assert_eq!(text(near(&graph, Sort::Minimum, true, -FRAC_PI_2, -1.0).unwrap()), "minimum (-1.5708, -1)");
        let crossing = text(near(&graph, Sort::Meeting, true, 1.8955, 0.9477).unwrap());
        assert!(crossing.starts_with("crossing (1.89549, 0.94774"), "{}", crossing);

        // The circle passes the axes and turns at four places, each found
        // by a search.
        assert_eq!(text(near(&graph, Sort::Root, false, 2.0, 0.0).unwrap()), "x-axis (2, 0)");
        assert_eq!(text(near(&graph, Sort::Intercept, false, 0.0, -2.0).unwrap()), "y-axis (0, -2)");
        assert_eq!(text(near(&graph, Sort::Maximum, false, 0.0, 2.0).unwrap()), "y maximum (0, 2)");
        // A turn in x on the x axis passes that axis and does not touch it.
        assert_eq!(text(near(&graph, Sort::Left, false, -2.0, 0.0).unwrap()), "x minimum (-2, 0)");
        // The line meets the circle at 4 / sqrt(5) along x.
        let meeting = text(near(&graph, Sort::Meeting, false, 1.7889, 0.8944).unwrap());
        assert!(meeting.starts_with("crossing (1.78885, 0.894427"), "{}", meeting);

        // Without the setting no point is kept.
        graph.points = false;
        graph.find_marks(target, &session, &NoTables);
        assert!(graph.marks.is_empty());
    }

    #[test]
    fn curves_over_a_parameter_cross_themselves_and_level_relations_do_not_turn() {
        // A figure of eight passes the origin twice and closes there.
        let (graph, session, target) = traced(&["(sin(t), sin(2 t))", "y + 0 x = 1.03"]);
        let knots: Vec<&Mark> = graph.marks.iter().filter(|mark| mark.sort == Sort::Knot).collect();
        assert_eq!(knots.len(), 1);
        let text = describe(knots[0], &graph.rows, target.1, &session, &NoTables).1;
        assert_eq!(text, "self-crossing (0, 0)");
        // Its right loop turns at x = 1, where t is a quarter turn.
        let right = near(&graph, Sort::Right, false, 1.0, 0.0).unwrap();
        let text = describe(&right, &graph.rows, target.1, &session, &NoTables).1;
        assert_eq!(text, "x maximum (1, 0)");

        // The level line is a relation; its contour has no turn.
        let level = graph.rows[1].id;
        assert!(matches!(graph.rows[1].kind, Kind::Relation { .. }));
        let turned = |mark: &&Mark| mark.row == level && matches!(mark.sort, Sort::Minimum | Sort::Maximum);
        assert_eq!(graph.marks.iter().filter(turned).count(), 0);
    }
}