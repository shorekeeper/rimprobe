//! Relations between x and y: the curve where two sides are equal and the
//! region where inequalities hold.
//!
//! A relation is a chain of links, each two sides and a sign between them.
//! A link is evaluated as the difference of its sides at the points of a
//! lattice laid over the area. The curve of a link runs through the lattice
//! edges whose ends differ in the sign of that difference, and is joined
//! cell by cell (marching squares). What the lattice is too coarse for, a
//! loop smaller than a cell or two branches inside one, is lost.
//!
//! On an edge with a change of sign the place of the change is closed in on
//! by halving. At a root the differences shrink with the bracket. Where
//! they do not, the sign changes across a jump or a pole, and no curve is
//! drawn there.
//!
//! The region is the part of every cell in which all links hold. A cell is
//! cut by each link in turn, with the difference taken as bilinear inside
//! the cell. The edge of the region therefore follows straight
//! interpolation and may lie a fraction of a cell beside the curve.
//!
//! A condition joined by `and`, `or` and `not` is one link. Its difference
//! is put together from those of its comparisons, the largest of them for
//! `and` and the smallest for `or`, negated for `not`, so that it is below
//! nought where the condition holds. Every comparison is evaluated at every
//! point: where one of them has no real value the condition has none. A
//! corner of such a region is cut within the cell it lies in.
//!
//! ## Order of work
//!
//! A survey is made in one go by a task: a few probes that tell what a
//! sample costs, the lattice points link by link, then the edges with a
//! change of sign. The lattice points of a link are one batch of samples,
//! taken in chunks by the threads that are free; see `batch`. The edges of
//! a link with a change of sign are another batch, in which one edge with
//! all its halvings is a sample. The samples of all links share
//! one evaluation budget, and a costly relation is surveyed on a coarser
//! lattice that still covers the whole area.

use crate::calc::eval::{Sampler, Session, Spending, Tables};
use crate::render::Rect;

use crate::batch::{self, Crew};
use super::object::Sign;
use super::sample::Px;
use super::view::View;
use super::{real, Fault};

/// Side of a lattice cell in pixels where the budget allows it, the most
/// lattice points of all links together and the fewest cells along a side.
const CELL: f64 = 5.0;
const MAX_POINTS: usize = 120_000;
const MIN_SIDE: usize = 8;

/// Samples of every link taken before the lattice is chosen, to learn what
/// one costs.
const PROBES: usize = 8;

/// Halvings of an edge on which the sign changes, and the largest share of
/// the differences at its ends that may be left at the ends of the bracket
/// for the change to count as a root.
const HALVINGS: u32 = 5;
const SETTLED: f64 = 0.5;

/// Mark of a crossing that is not joined to another one.
const NONE: u32 = u32::MAX;

/// Entry that ends a run of joined positions.
const BREAK: Px = (f64::NAN, f64::NAN);

/// One link of a relation: two sides and the sign between them.
#[derive(Debug, Clone)]
pub(super) struct Link {
    pub(super) sign: Sign,
    /// The difference of the sides, left minus right, as one expression.
    pub(super) source: String,
    /// Byte offsets in the row of the left side, the sign and the right
    /// side, and the length of the left side in bytes.
    left_at: usize,
    sign_at: usize,
    right_at: usize,
    left_len: usize,
    /// The difference was put together from several comparisons, so an
    /// offset into `source` stands for the start of the condition.
    composed: bool,
    /// The difference of every comparison such a condition was put together
    /// from; empty for a link of two sides.
    parts: Vec<String>,
}

impl Link {
    /// Link of two sides as they stand in a row, with the byte offsets of
    /// both and of the sign in that row.
    pub(super) fn new(left: &str, left_at: usize, sign: Sign, sign_at: usize, right: &str, right_at: usize) -> Link {
        let source = format!("({}) - ({})", left, right);
        Link { sign, source, left_at, sign_at, right_at, left_len: left.len(), composed: false, parts: Vec::new() }
    }

    /// Link of a condition joined by words: `source` is below nought where
    /// the condition holds, and `at` the byte offset of the condition in
    /// its row. `parts` holds the difference of every comparison in it.
    pub(super) fn composed(sign: Sign, source: String, at: usize, parts: Vec<String>) -> Link {
        Link { sign, source, left_at: at, sign_at: at, right_at: at, left_len: 0, composed: true, parts }
    }

    /// The differences of the comparisons of a condition joined by words.
    /// The boundary of its region runs along their zeros and has its
    /// corners where two of them are nought together. Empty for a link of
    /// two sides.
    pub(super) fn parts(&self) -> &[String] {
        &self.parts
    }

    /// Byte offset in the row that an offset into `source` stands for. What
    /// lies between the sides stands for the sign.
    fn locate(&self, at: usize) -> usize {
        if self.composed {
            return self.left_at;
        }
        // The left side follows one parenthesis; five characters separate
        // the sides.
        let right_from = self.left_len + 6;
        if at >= right_from {
            self.right_at + (at - right_from)
        } else if at > self.left_len {
            self.sign_at
        } else {
            self.left_at + at.saturating_sub(1)
        }
    }
}

/// Lattice of points over an area, in pixels. Points are counted by rows
/// from the top left; point `k` stands in column `k % side`. Edge `2 k`
/// leads from point `k` to its right neighbour and edge `2 k + 1` to the
/// neighbour below it.
#[derive(Debug, Clone, Copy)]
struct Lattice {
    /// Cells along x and along y.
    nx: usize,
    ny: usize,
    /// Position of the first point and the distance between neighbours.
    origin: Px,
    step: Px,
}

impl Lattice {
    /// Points in a row.
    fn side(&self) -> usize {
        self.nx + 1
    }

    fn points(&self) -> usize {
        self.side() * (self.ny + 1)
    }

    /// Pixel position of a place stated in cells from the first point.
    fn at(&self, i: f64, j: f64) -> Px {
        (self.origin.0 + self.step.0 * i, self.origin.1 + self.step.1 * j)
    }

    /// Appends the curves of one link as runs of pixel positions, each
    /// ended by an entry that is not a number. `field` holds the difference
    /// at every point. `crossings` holds, for every edge, the share of the
    /// edge at which the curve crosses it, or no number where it does not.
    fn contours(&self, field: &[f64], crossings: &[f64], out: &mut Vec<Px>) {
        let side = self.side();
        // A crossing is joined to two others at most: one through each of
        // the two cells its edge lies between.
        let mut next = vec![[NONE; 2]; crossings.len()];
        let mut join = |a: usize, b: usize| {
            for (from, to) in [(a, b), (b, a)] {
                if let Some(slot) = next[from].iter_mut().find(|slot| **slot == NONE) {
                    *slot = to as u32;
                }
            }
        };
        for j in 0..self.ny {
            for i in 0..self.nx {
                let k = j * side + i;
                // Top, right, bottom and left edge of the cell.
                let edges = [2 * k, 2 * (k + 1) + 1, 2 * (k + side), 2 * k + 1];
                let on = edges.map(|edge| crossings[edge].is_finite());
                let mut crossed = edges.into_iter().zip(on).filter_map(|(edge, there)| there.then_some(edge));
                match on.iter().filter(|there| **there).count() {
                    2 => {
                        if let (Some(a), Some(b)) = (crossed.next(), crossed.next()) {
                            join(a, b);
                        }
                    }
                    4 => {
                        // Opposite corners agree in sign. The middle tells
                        // which pair hangs together; the other two corners
                        // are cut off, each by a curve of its own.
                        let [top, right, bottom, left] = edges;
                        let middle = 0.25 * (field[k] + field[k + 1] + field[k + side] + field[k + side + 1]);
                        if (middle > 0.0) == (field[k] > 0.0) {
                            join(top, right);
                            join(left, bottom);
                        } else {
                            join(top, left);
                            join(right, bottom);
                        }
                    }
                    // An odd count comes of a crossing that was refused;
                    // nothing certain can be joined.
                    _ => {}
                }
            }
        }

        let place = |edge: usize| -> Px {
            let (k, share) = (edge / 2, crossings[edge]);
            let (i, j) = ((k % side) as f64, (k / side) as f64);
            if edge % 2 == 1 { self.at(i, j + share) } else { self.at(i + share, j) }
        };
        let mut visited = vec![false; crossings.len()];
        // Open curves first, each from one of its ends; what is left then
        // runs in rings.
        for ends in [1usize, 2] {
            for start in 0..next.len() {
                let joined = next[start].iter().filter(|to| **to != NONE).count();
                if visited[start] || joined != ends {
                    continue;
                }
                let (mut before, mut edge) = (NONE, start);
                loop {
                    visited[edge] = true;
                    out.push(place(edge));
                    let onward = next[edge].into_iter().find(|to| *to != NONE && *to != before);
                    match onward {
                        Some(to) if !visited[to as usize] => (before, edge) = (edge as u32, to as usize),
                        // A ring closes on the crossing it began with.
                        Some(to) => {
                            out.push(place(to as usize));
                            break;
                        }
                        None => break,
                    }
                }
                out.push(BREAK);
            }
        }
    }

    /// Appends the region in which every link holds as triangles, three
    /// pixel positions each. `values` holds the differences of the links at
    /// every point, link after link. A cell with a point without a value is
    /// left out.
    fn shade(&self, links: &[Link], values: &[f64], out: &mut Vec<Px>) {
        let (side, points) = (self.side(), self.points());
        // Differences of one link around a cell: top left, top right,
        // bottom right, bottom left.
        let around = |at: usize, k: usize| {
            let field = &values[at * points..];
            [field[k], field[k + 1], field[k + side + 1], field[k + side]]
        };
        let (mut polygon, mut clipped): (Vec<Px>, Vec<Px>) = (Vec::new(), Vec::new());
        for j in 0..self.ny {
            // First cell of a run of cells that lie in the region whole.
            let mut run: Option<usize> = None;
            for i in 0..=self.nx {
                let k = j * side + i;
                // The column behind the last cell holds none and ends a run.
                let (mut whole, mut empty) = (i < self.nx, i == self.nx);
                if i < self.nx {
                    for (at, link) in links.iter().enumerate() {
                        let corners = around(at, k);
                        let held = corners.iter().filter(|v| link.sign.holds(**v)).count();
                        whole &= held == 4;
                        empty |= held == 0 || corners.iter().any(|v| v.is_nan());
                    }
                }
                match (run, whole) {
                    (None, true) => run = Some(i),
                    (Some(first), false) => {
                        let (a, b) = (self.at(first as f64, j as f64), self.at(i as f64, (j + 1) as f64));
                        out.extend_from_slice(&[a, (b.0, a.1), b, a, b, (a.0, b.1)]);
                        run = None;
                    }
                    _ => {}
                }
                if whole || empty {
                    continue;
                }

                // The cell is cut by one link after another, in shares of
                // the cell from its top left corner.
                polygon.clear();
                polygon.extend_from_slice(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
                for (at, link) in links.iter().enumerate() {
                    let [a, b, c, d] = around(at, k);
                    let value = |p: Px| (a * (1.0 - p.0) + b * p.0) * (1.0 - p.1) + (d * (1.0 - p.0) + c * p.0) * p.1;
                    clipped.clear();
                    for n in 0..polygon.len() {
                        let (p, q) = (polygon[n], polygon[(n + 1) % polygon.len()]);
                        let (fp, fq) = (value(p), value(q));
                        let (kept, leaves) = (link.sign.holds(fp), link.sign.holds(fp) != link.sign.holds(fq));
                        if kept {
                            clipped.push(p);
                        }
                        if leaves {
                            // The two differences are unequal where one
                            // holds and the other does not.
                            let share = fp / (fp - fq);
                            clipped.push((p.0 + (q.0 - p.0) * share, p.1 + (q.1 - p.1) * share));
                        }
                    }
                    std::mem::swap(&mut polygon, &mut clipped);
                }
                for n in 1..polygon.len().saturating_sub(1) {
                    for p in [polygon[0], polygon[n], polygon[n + 1]] {
                        out.push(self.at(i as f64 + p.0, j as f64 + p.1));
                    }
                }
            }
        }
    }
}

/// Survey of one relation in progress.
pub(super) struct Survey {
    /// Area and view the relation is surveyed for.
    pub(super) frame: (Rect, View),
    /// Lattice of the survey; without cells until the probes are taken.
    lattice: Lattice,
    /// Evaluation budget, carried from one phase of the survey to the next.
    spending: Spending,
    /// Differences at the lattice points, link after link; no number where
    /// a link has no value.
    values: Vec<f64>,
    /// For every edge of every link, link after link: the share of the edge
    /// at which the curve crosses it, or no number.
    crossings: Vec<f64>,
    /// The lattice is coarser than the area asks for, because of the budget.
    coarse: bool,
    /// First reason a sample had no value, and whether any sample had one.
    problem: Option<Fault>,
    seen: bool,
}

impl Survey {
    /// Begins the survey of a relation for an area and a view.
    pub(super) fn new(frame: (Rect, View)) -> Survey {
        Survey {
            frame,
            lattice: Lattice { nx: 0, ny: 0, origin: (0.0, 0.0), step: (0.0, 0.0) },
            spending: Spending::new(),
            values: Vec::new(),
            crossings: Vec::new(),
            coarse: false,
            problem: None,
            seen: false,
        }
    }

    /// Makes the survey in one go. Returns `None` when `crew.stop` was set
    /// before it was finished. A finished survey writes
    /// the curves into `path`, as runs of positions with an entry that is
    /// not a number behind each, and the region into `fill`, as triangles;
    /// both in pixels of the area and view of the survey. It tells whether
    /// the lattice was coarser than the area asks for.
    ///
    /// Fails when a link cannot be sampled, or when the relation has no
    /// value anywhere for a reason worth stating. The offset of a failure
    /// is one into the row. The session has to be the one the survey was
    /// begun with, unchanged.
    pub(super) fn run(
        &mut self,
        links: &[Link],
        session: &Session,
        tables: &dyn Tables,
        crew: Crew<'_>,
        path: &mut Vec<Px>,
        fill: &mut Vec<Px>,
    ) -> Result<Option<bool>, Fault> {
        // The probes are accounted for before the lattice is chosen by what
        // the budget pays for.
        self.probe(links, session, tables)?;
        self.choose(links.len());
        if !self.sweep(links, session, tables, crew)? || !self.refine(links, session, tables, crew)? {
            return Ok(None);
        }

        let coarse = self.coarse || self.spending.spent_out();
        match (self.problem.take(), self.seen) {
            (Some(fault), false) => Err(fault),
            _ => {
                self.picture(links, path, fill);
                Ok(Some(coarse))
            }
        }
    }

    /// Takes `PROBES` samples of every link, spread over the area, on the
    /// calling thread. Only what they cost is kept: a sample without a
    /// value is met again on the lattice, which reports it. Fails when a
    /// link cannot be sampled at all.
    fn probe(&mut self, links: &[Link], session: &Session, tables: &dyn Tables) -> Result<(), Fault> {
        let (rect, view) = self.frame;
        for link in links {
            let sampler = session
                .sampler(&link.source, &["x", "y"], tables)
                .map_err(|error| (Some(link.locate(error.at)), error.message))?;
            sampler.resume(self.spending);
            for p in 0..PROBES {
                let across = (p as f64 + 0.5) / PROBES as f64;
                let down = (((p * 5 + 2) % PROBES) as f64 + 0.5) / PROBES as f64;
                let px = (rect.x as f64 + rect.w as f64 * across, rect.y as f64 + rect.h as f64 * down);
                let (x, y) = view.data(rect, px.0, px.1);
                let _ = sampler.at(&[x, y]);
            }
            self.spending = sampler.spending();
        }
        Ok(())
    }

    /// Chooses the lattice: cells of `CELL` pixels, or larger ones where
    /// the points of `count` links would be more than `MAX_POINTS` or more
    /// than the budget pays for. A quarter of what the budget pays for is
    /// left to the edges.
    fn choose(&mut self, count: usize) {
        let rect = self.frame.0;
        let (nx, ny) = ((rect.w as f64 / CELL).ceil().max(1.0), (rect.h as f64 / CELL).ceil().max(1.0));
        let full = (nx + 1.0) * (ny + 1.0);
        let wanted = full.min((MAX_POINTS / count) as f64);
        let paid = (self.spending.affordable() / 4 * 3 / count) as f64;
        self.coarse = paid < wanted;
        let shrink = (wanted.min(paid) / full).sqrt();
        let (nx, ny) = (((nx * shrink) as usize).max(MIN_SIDE), ((ny * shrink) as usize).max(MIN_SIDE));
        let (origin, step) = ((rect.x as f64, rect.y as f64), (rect.w as f64 / nx as f64, rect.h as f64 / ny as f64));
        self.lattice = Lattice { nx, ny, origin, step };
        self.values.reserve(self.lattice.points() * count);
        self.crossings.reserve(2 * self.lattice.points() * count);
    }

    /// Closes in on the change of sign on every lattice edge that has one,
    /// link after link. The edges of a link are one batch; an edge with its
    /// `HALVINGS` samples is one sample of it, so the budget is shared by
    /// the edge. An edge whose chunk ran out of budget is refused like one
    /// across a jump, and the survey counts as coarse. Returns false when
    /// `crew.stop` was set before every edge was refined.
    fn refine(
        &mut self,
        links: &[Link],
        session: &Session,
        tables: &dyn Tables,
        crew: Crew<'_>,
    ) -> Result<bool, Fault> {
        let ((rect, view), lattice) = (self.frame, self.lattice);
        let (side, points) = (lattice.side(), lattice.points());
        self.crossings.clear();
        self.crossings.resize(2 * points * links.len(), f64::NAN);
        // Point an edge leads to. The last column has no edges to the
        // right, the last row none downward.
        let beyond = |edge: usize| {
            let k = edge / 2;
            if edge % 2 == 1 { (k / side < lattice.ny).then_some(k + side) } else { (k % side < lattice.nx).then_some(k + 1) }
        };
        let place = |k: usize| lattice.at((k % side) as f64, (k / side) as f64);

        for (at, link) in links.iter().enumerate() {
            let field = &self.values[at * points..(at + 1) * points];
            // The edges on which the sign changes, each with its far point.
            // Finding them takes no sample.
            let changed: Vec<(usize, usize)> = (0..2 * points)
                .filter_map(|edge| {
                    let far = beyond(edge)?;
                    let (a, b) = (field[edge / 2], field[far]);
                    (a.is_finite() && b.is_finite() && (a > 0.0) != (b > 0.0)).then_some((edge, far))
                })
                .collect();

            // Share of the edge at which the curve crosses it, or no number,
            // and whether the account of the chunk is spent.
            let take = |sampler: &Sampler<'_>, n: usize, fault: &mut Option<Fault>| -> (f64, bool) {
                let (edge, far) = changed[n];
                let (from, to) = (place(edge / 2), place(far));
                let (a, b) = (field[edge / 2], field[far]);
                let (mut lo, mut flo, mut hi, mut fhi) = (0.0f64, a, 1.0f64, b);
                for _ in 0..HALVINGS {
                    let middle = 0.5 * (lo + hi);
                    let px = (from.0 + (to.0 - from.0) * middle, from.1 + (to.1 - from.1) * middle);
                    let (x, y) = view.data(rect, px.0, px.1);
                    let found = difference(sampler, link, x, y).unwrap_or_else(|reason| {
                        fault.get_or_insert(reason);
                        None
                    });
                    match found {
                        Some(f) if (f > 0.0) == (flo > 0.0) => (lo, flo) = (middle, f),
                        Some(f) => (hi, fhi) = (middle, f),
                        None => {
                            flo = f64::NAN;
                            break;
                        }
                    }
                }
                // At a root the differences have shrunk with the bracket.
                // Across a jump they stay as they were, and at a pole they
                // grow.
                let settled = flo.abs() + fhi.abs() <= SETTLED * (a.abs() + b.abs());
                let share = if settled { lo + (hi - lo) * flo / (flo - fhi) } else { f64::NAN };
                (share, sampler.spending().spent_out())
            };
            let names = ["x", "y"];
            let count = changed.len();
            let taken = batch::sample(session, tables, &link.source, &names, count, &mut self.spending, crew, &take)?;
            let Some(taken) = taken else { return Ok(false) };
            if self.problem.is_none() {
                self.problem = taken.fault;
            }
            let base = 2 * at * points;
            for ((edge, _), (share, starved)) in changed.iter().zip(taken.values) {
                self.crossings[base + edge] = share;
                self.coarse |= starved;
            }
        }
        Ok(true)
    }

    /// Writes the curves of every link and, for inequalities, the region.
    fn picture(&self, links: &[Link], path: &mut Vec<Px>, fill: &mut Vec<Px>) {
        path.clear();
        fill.clear();
        let points = self.lattice.points();
        for at in 0..links.len() {
            let field = &self.values[at * points..(at + 1) * points];
            let crossings = &self.crossings[2 * at * points..2 * (at + 1) * points];
            self.lattice.contours(field, crossings, path);
        }
        if links.iter().any(|link| link.sign != Sign::Equal) {
            self.lattice.shade(links, &self.values, fill);
        }
    }
}

/// Difference of a link at a data point, when it has a real one. The
/// offset of a failure is one into the row.
fn difference(sampler: &Sampler<'_>, link: &Link, x: f64, y: f64) -> Result<Option<f64>, Fault> {
    match sampler.at(&[x, y]) {
        Ok(number) if !number.dim.is_none() => Err((None, "a relation takes numbers without a unit".to_string())),
        Ok(number) => Ok(real(number)),
        Err(error) => Err((Some(link.locate(error.at)), error.message)),
    }
}

impl Survey {
    /// Takes the differences at the lattice points of every link that has
    /// none yet, link after link, each link as one batch. Returns false
    /// when `crew.stop` was set before all were taken.
    fn sweep(
        &mut self,
        links: &[Link],
        session: &Session,
        tables: &dyn Tables,
        crew: Crew<'_>,
    ) -> Result<bool, Fault> {
        let ((rect, view), lattice) = (self.frame, self.lattice);
        let (side, points) = (lattice.side(), lattice.points());
        for link in &links[self.values.len() / points..] {
            let take = |sampler: &Sampler<'_>, k: usize, fault: &mut Option<Fault>| {
                let (px, py) = lattice.at((k % side) as f64, (k / side) as f64);
                let (x, y) = view.data(rect, px, py);
                difference(sampler, link, x, y).unwrap_or_else(|reason| {
                    fault.get_or_insert(reason);
                    None
                })
            };
            let names = ["x", "y"];
            let taken = batch::sample(session, tables, &link.source, &names, points, &mut self.spending, crew, &take)?;
            let Some(taken) = taken else { return Ok(false) };
            self.seen |= taken.values.iter().any(Option::is_some);
            if self.problem.is_none() {
                self.problem = taken.fault;
            }
            self.values.extend(taken.values.iter().map(|value| value.unwrap_or(f64::NAN)));
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lattice over the square from -2 to 2 with cells of a tenth.
    fn grid() -> Lattice {
        Lattice { nx: 40, ny: 40, origin: (-2.0, -2.0), step: (0.1, 0.1) }
    }

    /// Values of a function of the pixel position at the lattice points.
    fn sampled(grid: &Lattice, f: impl Fn(f64, f64) -> f64) -> Vec<f64> {
        let side = grid.side();
        let at = |k: usize| grid.at((k % side) as f64, (k / side) as f64);
        (0..grid.points()).map(|k| f(at(k).0, at(k).1)).collect()
    }

    /// Crossings of every edge by straight interpolation.
    fn crossed(grid: &Lattice, field: &[f64]) -> Vec<f64> {
        let side = grid.side();
        let share = |edge: usize| {
            let k = edge / 2;
            let (i, j) = (k % side, k / side);
            let far = if edge % 2 == 1 { (j < grid.ny).then_some(k + side) } else { (i < grid.nx).then_some(k + 1) };
            match far {
                Some(far) if (field[k] > 0.0) != (field[far] > 0.0) => field[k] / (field[k] - field[far]),
                _ => f64::NAN,
            }
        };
        (0..2 * field.len()).map(share).collect()
    }

    fn area(triangles: &[Px]) -> f64 {
        let one = |t: &[Px]| ((t[1].0 - t[0].0) * (t[2].1 - t[0].1) - (t[2].0 - t[0].0) * (t[1].1 - t[0].1)).abs() * 0.5;
        triangles.chunks_exact(3).map(one).sum()
    }

    fn breaks(path: &[Px]) -> usize {
        path.iter().filter(|p| p.0.is_nan()).count()
    }

    #[test]
    fn offsets_into_a_link_stand_for_offsets_in_the_row() {
        let link = Link::new("x y ", 0, Sign::Equal, 4, " 1", 5);
        assert_eq!(link.source, "(x y ) - ( 1)");
        assert_eq!((link.locate(0), link.locate(1), link.locate(3)), (0, 0, 2));
        assert_eq!((link.locate(5), link.locate(7), link.locate(9)), (4, 4, 4));
        assert_eq!((link.locate(10), link.locate(11)), (5, 6));
    }

    #[test]
    fn a_closed_curve_is_one_ring_and_an_open_one_ends_at_the_border() {
        let grid = grid();
        let circle = sampled(&grid, |x, y| x * x + y * y - 1.0);
        let mut out = Vec::new();
        grid.contours(&circle, &crossed(&grid, &circle), &mut out);
        assert_eq!(breaks(&out), 1);
        assert!(out.len() > 50);
        assert_eq!(out[0], out[out.len() - 2]);
        assert!(out.iter().filter(|p| !p.0.is_nan()).all(|p| (p.0.hypot(p.1) - 1.0).abs() < 0.01));

        let line = sampled(&grid, |x, y| y - 0.5 * x - 0.03);
        out.clear();
        grid.contours(&line, &crossed(&grid, &line), &mut out);
        assert_eq!(breaks(&out), 1);
        let ends = [out[0], out[out.len() - 2]];
        assert!(ends.iter().all(|p| p.0.abs() > 1.999), "{:?}", ends);
    }

    #[test]
    fn regions_are_cut_by_every_link() {
        let grid = grid();
        let inside = Link::new("x^2 + y^2", 0, Sign::Less, 10, "1", 12);
        let disc = sampled(&grid, |x, y| x * x + y * y - 1.0);
        let mut out = Vec::new();
        grid.shade(std::slice::from_ref(&inside), &disc, &mut out);
        assert!((area(&out) - std::f64::consts::PI).abs() < 0.03, "{}", area(&out));

        // A ring: outside a quarter, inside one.
        let outside = Link::new("0.25", 0, Sign::Less, 5, "x^2 + y^2", 7);
        let mut both = sampled(&grid, |x, y| 0.25 - x * x - y * y);
        both.extend_from_slice(&disc);
        out.clear();
        grid.shade(&[outside, inside], &both, &mut out);
        assert!((area(&out) - 0.75 * std::f64::consts::PI).abs() < 0.05, "{}", area(&out));

        // A point without a value empties the cells around it.
        let mut holed = disc.clone();
        holed[20 * grid.side() + 20] = f64::NAN;
        let whole = area(&out);
        out.clear();
        grid.shade(&[Link::new("x^2 + y^2", 0, Sign::Less, 10, "1", 12)], &holed, &mut out);
        assert!(area(&out) < whole + 1.0 && (area(&out) - (std::f64::consts::PI - 0.04)).abs() < 0.03);
    }
}