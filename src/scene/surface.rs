//! Height field to triangles.
//!
//! A surface is a square grid of heights over a rectangle of the xy plane.
//! Geometry is laid out in the cube from -1 to 1 on every axis: the
//! rectangle and the shown z range are each stretched onto one edge of it.
//! Positions leave multiplied, axis by axis, by the half edges of the scene
//! box. Those are one for a box that stretches every axis on its own, and
//! shorter along an axis that shows less where the axes share one scale.
//!
//! A grid point without a height is a hole: every triangle that touches it is
//! left out. A triangle that lies wholly above or below the shown range is
//! left out as well. One that crosses a limit is cut there. The colour along
//! the cut is mixed from the corners, and a corner beyond a limit is lit as
//! if it lay on the limit.
//!
//! Colour and lighting are baked into the vertices. The colour is that of
//! the surface, follows the height, or follows values handed in for every
//! grid point or corner; see `Paint`. Level lines are the places where the
//! height, or those values, pass round levels; they are found triangle by
//! triangle with the quantity taken as linear inside one. The light is a fixed direction in the
//! scene, applied to both sides
//! of the surface alike, so turning the camera never changes the mesh.
//!
//! A patch is a surface over two parameters: a square grid of positions in
//! space. A triangle of it with a corner without a position is left out
//! whole; one that reaches outside the box is cut at its faces. A plane is cut to the box exactly: its part
//! inside is a polygon of three to six corners.
//!
//! A shell is the surface on which a field over a lattice is nought. Every
//! cell of the lattice is cut into six tetrahedra, and a tetrahedron whose
//! corners differ in sign holds one or two triangles, with corners where
//! the field, taken as linear along an edge, passes nought. What is smaller
//! than a cell is lost, and a change of sign across a pole gives a sheet
//! like one across a root does. The normal at a corner is the gradient of
//! the field there, from differences over the lattice.

use super::gpu::SceneVertex;
use crate::plot::nice_step;

/// Share of the brightness that does not depend on the light.
const AMBIENT: f64 = 0.38;

/// Unit vector toward the light.
const LIGHT: [f64; 3] = [0.371_390_676, -0.464_238_345, 0.804_679_799];

/// Colours from the bottom of the shown range to its top.
const PALETTE: [[f64; 3]; 5] = [
    [48.0, 79.0, 200.0],
    [46.0, 168.0, 194.0],
    [79.0, 192.0, 106.0],
    [224.0, 200.0, 74.0],
    [224.0, 96.0, 74.0],
];

/// Mesh lines the wire draws along each direction, edges included.
const WIRE_LINES: usize = 12;

pub struct Grid {
    /// Cells along each side; the grid has one more point than that.
    pub cells: usize,
    /// Heights by rows of constant y, `NaN` where there is none.
    pub z: Vec<f64>,
    /// x low, x high, y low, y high, z low, z high of the scene box in data
    /// units.
    pub range: [f64; 6],
    /// Colour of the surface as red, green and blue up to 255. `None`
    /// colours it by height.
    pub tint: Option<[f64; 3]>,
    /// Half edges of the scene box along x, y and z, each above nought.
    pub scale: [f64; 3],
}

/// Shown z range for a set of heights: their extent, with outliers cut off.
///
/// The range reaches half the spread between the second and the ninety
/// eighth percentile beyond those two, and never beyond the extremes. A pole
/// therefore does not flatten the rest of the surface, while a well behaved
/// surface is shown whole. Heights that do not differ get a range around
/// them; with no finite height the range is -1 to 1.
pub fn auto_range(z: &[f64]) -> (f64, f64) {
    let mut finite: Vec<f64> = z.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return (-1.0, 1.0);
    }
    finite.sort_by(f64::total_cmp);
    let last = finite.len() - 1;
    let (low, high) = (finite[last * 2 / 100], finite[last * 98 / 100]);
    let spread = high - low;
    let (mut lo, mut hi) = (finite[0].max(low - spread * 0.5), finite[last].min(high + spread * 0.5));
    if !(hi > lo) {
        let pad = lo.abs().max(1.0) * 0.5;
        (lo, hi) = (lo - pad, hi + pad);
    }
    (lo, hi)
}

/// Colour of a position between the bottom, nought, and the top, one, of the
/// shown range.
fn palette(t: f64) -> [f64; 3] {
    let x = t.clamp(0.0, 1.0) * (PALETTE.len() - 1) as f64;
    let k = (x.floor() as usize).min(PALETTE.len() - 2);
    let f = x - k as f64;
    std::array::from_fn(|c| PALETTE[k][c] + (PALETTE[k + 1][c] - PALETTE[k][c]) * f)
}

/// Share of full saturation the hue circle is drawn at.
const SATURATION: f64 = 0.72;

/// Most intervals a round step splits a stretch of levels into.
const LEVELS: usize = 12;

/// Colour of a place on the hue circle, stated in turns: red at nought,
/// green at a third and blue at two thirds.
fn hue(turn: f64) -> [f64; 3] {
    let h = turn.rem_euclid(1.0) * 6.0;
    let channel = |n: f64| {
        let k = (n + h).rem_euclid(6.0);
        255.0 * (1.0 - SATURATION * k.min(4.0 - k).clamp(0.0, 1.0))
    };
    [channel(5.0), channel(3.0), channel(1.0)]
}

/// Opaque colour of the height palette at a share between its bottom,
/// nought, and its top, one.
pub fn ramp(share: f64) -> [u8; 4] {
    let c = palette(share);
    [c[0] as u8, c[1] as u8, c[2] as u8, 255]
}

/// Values a surface is coloured by: one for every grid point of a grid or
/// a patch, one for every corner of a shell.
pub struct Paint {
    /// `NaN` where the colour has no value.
    pub values: Vec<f64>,
    /// Values the bottom and the top of the palette stand for, `high` above
    /// `low`.
    pub low: f64,
    pub high: f64,
    /// The values are turns around the hue circle, from nought to one, and
    /// the two limits are not used.
    pub cyclic: bool,
}

impl Paint {
    /// Value of entry `k`; no number where there is none.
    pub fn value(&self, k: usize) -> f64 {
        self.values.get(k).copied().unwrap_or(f64::NAN)
    }

    /// Colour of entry `k` as red, green and blue up to 255, or `None`
    /// where the entry has no value.
    pub fn color(&self, k: usize) -> Option<[f64; 3]> {
        let v = self.value(k);
        v.is_finite().then(|| if self.cyclic { hue(v) } else { palette((v - self.low) / (self.high - self.low)) })
    }
}

/// Round levels inside a stretch of a quantity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    /// The lowest level, the distance between neighbours and their number.
    first: f64,
    step: f64,
    count: usize,
    /// The stretch the levels lie in.
    low: f64,
    high: f64,
}

impl Levels {
    /// Levels at the multiples of a round step strictly between two limits.
    /// Limits that are no numbers, or not in ascending order, give none.
    pub fn within(low: f64, high: f64) -> Levels {
        let step = nice_step(high - low, LEVELS);
        let (first, last) = ((low / step).floor() + 1.0, (high / step).ceil() - 1.0);
        let count = last - first + 1.0;
        // Also refuses a count that is not a number.
        let count = if (1.0..=4.0 * LEVELS as f64).contains(&count) { count as usize } else { 0 };
        Levels { first: first * step, step, count, low, high }
    }

    /// The one level `level`.
    pub fn single(level: f64) -> Levels {
        Levels { first: level, step: 1.0, count: 1, low: level - 1.0, high: level + 1.0 }
    }
}

/// The values level lines follow, of those a surface is painted by: none
/// for a colour around the hue circle, whose levels would all be passed at
/// once where the circle closes. Such a surface is ruled by its height.
fn ruled_by(paint: Option<&Paint>) -> Option<&Paint> {
    paint.filter(|paint| !paint.cyclic)
}

/// Piece of a level line in the cube, not cut to it.
pub struct Ruled {
    pub ends: [[f64; 3]; 2],
    /// Place of the level between the lowest value of its stretch, nought,
    /// and the highest, one.
    pub share: f64,
}

/// Appends the pieces of the level lines that cross one triangle. `corners`
/// are positions in the cube and `values` the quantity at them, which is
/// taken as linear inside the triangle. A triangle with a corner or a value
/// that is not finite has none.
fn rule(corners: [[f64; 3]; 3], values: [f64; 3], levels: Levels, out: &mut Vec<Ruled>) {
    let finite = values.iter().all(|v| v.is_finite()) && corners.iter().flatten().all(|v| v.is_finite());
    let low = values[0].min(values[1]).min(values[2]);
    let high = values[0].max(values[1]).max(values[2]);
    if !finite || levels.count == 0 || !(high > low) {
        return;
    }
    // Only the levels between the lowest and the highest corner are tried,
    // so a triangle next to a pole costs no more than another.
    let from = ((low - levels.first) / levels.step).ceil().max(0.0);
    let to = ((high - levels.first) / levels.step).floor().min(levels.count as f64 - 1.0);
    if !(from <= to) {
        return;
    }
    for n in from as usize..=to as usize {
        let level = levels.first + levels.step * n as f64;
        let (mut ends, mut found) = ([[0.0f64; 3]; 2], 0usize);
        for a in 0..3 {
            let b = (a + 1) % 3;
            let (da, db) = (values[a] - level, values[b] - level);
            if (da < 0.0) != (db < 0.0) && found < 2 {
                // The two differences are unequal where their signs differ.
                let t = da / (da - db);
                ends[found] = std::array::from_fn(|k| corners[a][k] + (corners[b][k] - corners[a][k]) * t);
                found += 1;
            }
        }
        // A level that touches the triangle at one corner leaves no piece.
        if found == 2 && ends[0] != ends[1] {
            out.push(Ruled { ends, share: (level - levels.low) / (levels.high - levels.low) });
        }
    }
}

/// Appends the level lines of a square lattice of `cells` cells a side,
/// cut into the triangles the meshes are built from. `corner` gives the
/// position in the cube and the value of a lattice point.
fn rule_lattice(cells: usize, corner: &dyn Fn(usize) -> ([f64; 3], f64), levels: Levels, out: &mut Vec<Ruled>) {
    let side = cells + 1;
    for j in 0..cells {
        for i in 0..cells {
            let quad = [j * side + i, j * side + i + 1, (j + 1) * side + i + 1, (j + 1) * side + i].map(|k| corner(k));
            for t in [[0usize, 1, 2], [0, 2, 3]] {
                rule(t.map(|c| quad[c].0), t.map(|c| quad[c].1), levels, out);
            }
        }
    }
}

/// Fills `out` with the level lines of a grid: of its heights in data
/// units, or of what it is painted by.
pub fn level_grid(grid: &Grid, paint: Option<&Paint>, levels: Levels, out: &mut Vec<Ruled>) {
    out.clear();
    let (n, side) = (grid.cells, grid.cells + 1);
    if n == 0 || grid.z.len() != side * side {
        return;
    }
    let heights = box_heights(grid);
    let step = 2.0 / n as f64;
    let corner = |k: usize| {
        let place = [-1.0 + (k % side) as f64 * step, -1.0 + (k / side) as f64 * step, heights[k]];
        (place, ruled_by(paint).map_or(grid.z[k], |paint| paint.value(k)))
    };
    rule_lattice(n, &corner, levels, out);
}

/// Fills `out` with the level lines of a patch: of its heights in data
/// units, or of what it is painted by. `to_box` states a data position in
/// the cube.
pub fn level_patch(
    patch: &Patch,
    to_box: &dyn Fn(&[f64; 3]) -> [f64; 3],
    paint: Option<&Paint>,
    levels: Levels,
    out: &mut Vec<Ruled>,
) {
    out.clear();
    let (n, side) = (patch.cells, patch.cells + 1);
    if n == 0 || patch.at.len() != side * side {
        return;
    }
    let corner = |k: usize| (to_box(&patch.at[k]), ruled_by(paint).map_or(patch.at[k][2], |paint| paint.value(k)));
    rule_lattice(n, &corner, levels, out);
}

/// Fills `out` with the level lines of a shell: of its heights in data
/// units, or of what it is painted by. `to_box` states a data position in
/// the cube.
pub fn level_shell(
    shell: &Shell,
    to_box: &dyn Fn(&[f64; 3]) -> [f64; 3],
    paint: Option<&Paint>,
    levels: Levels,
    out: &mut Vec<Ruled>,
) {
    out.clear();
    for (n, corners) in shell.at.chunks_exact(3).enumerate() {
        let places = [to_box(&corners[0]), to_box(&corners[1]), to_box(&corners[2])];
        let values: [f64; 3] = std::array::from_fn(|c| ruled_by(paint).map_or(corners[c][2], |paint| paint.value(3 * n + c)));
        rule(places, values, levels, out);
    }
}

/// Heights in box coordinates, not limited to the box; `NaN` for holes.
fn box_heights(grid: &Grid) -> Vec<f64> {
    let (z0, z1) = (grid.range[4], grid.range[5]);
    grid.z.iter().map(|z| -1.0 + 2.0 * (z - z0) / (z1 - z0)).collect()
}

/// Fills `out` with the triangles of a grid, three vertices each. A grid
/// point `paint` has a value for takes its colour from there.
pub fn build_mesh(grid: &Grid, paint: Option<&Paint>, out: &mut Vec<SceneVertex>) {
    out.clear();
    let (n, side) = (grid.cells, grid.cells + 1);
    if n == 0 || grid.z.len() != side * side {
        return;
    }
    let heights = box_heights(grid);
    let step = 2.0 / n as f64;
    let at = |i: usize, j: usize| heights[j * side + i];
    let limited = |i: usize, j: usize| at(i, j).clamp(-1.0, 1.0);

    // One colour per grid point: the palette at its height times the light on
    // the slope there. A slope across a hole counts as level.
    let slope = |a: f64, b: f64, gap: f64| if a.is_nan() || b.is_nan() { 0.0 } else { (b - a) / gap };
    let mut colors: Vec<[u8; 4]> = Vec::with_capacity(side * side);
    for j in 0..side {
        for i in 0..side {
            let h = limited(i, j);
            if h.is_nan() {
                colors.push([0; 4]);
                continue;
            }
            let (i0, i1) = (i.saturating_sub(1), (i + 1).min(n));
            let (j0, j1) = (j.saturating_sub(1), (j + 1).min(n));
            let dx = slope(limited(i0, j), limited(i1, j), (i1 - i0) as f64 * step);
            let dy = slope(limited(i, j0), limited(i, j1), (j1 - j0) as f64 * step);
            // The light falls on the box as it is drawn.
            let (dx, dy) = (dx * grid.scale[2] / grid.scale[0], dy * grid.scale[2] / grid.scale[1]);
            let length = (dx * dx + dy * dy + 1.0).sqrt();
            let facing = ((-dx * LIGHT[0] - dy * LIGHT[1] + LIGHT[2]) / length).abs();
            let shade = AMBIENT + (1.0 - AMBIENT) * facing;
            let own = paint.and_then(|paint| paint.color(j * side + i)).or(grid.tint);
            let rgb = own.unwrap_or_else(|| palette((h + 1.0) * 0.5));
            colors.push([(rgb[0] * shade) as u8, (rgb[1] * shade) as u8, (rgb[2] * shade) as u8, 255]);
        }
    }

    let mut cutter = Cutter::default();
    for j in 0..n {
        for i in 0..n {
            let quad = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            for triangle in [[0usize, 1, 2], [0, 2, 3]] {
                let h = triangle.map(|k| at(quad[k].0, quad[k].1));
                let hole = h.iter().any(|v| !v.is_finite());
                let outside = h.iter().all(|v| *v > 1.0) || h.iter().all(|v| *v < -1.0);
                if hole || outside {
                    continue;
                }
                let corners = triangle.map(|k| {
                    let (ci, cj) = quad[k];
                    let [r, g, b, _] = colors[cj * side + ci];
                    // Along x and y the grid ends on the faces of the cube.
                    let edge = |c: usize| (-1.0 + c as f64 * step).clamp(-1.0, 1.0);
                    ([edge(ci), edge(cj), at(ci, cj)], [r as f64, g as f64, b as f64])
                });
                cutter.triangle(corners, grid.scale, out);
            }
        }
    }
}

/// Fills `out` with the segments of the mesh lines: grid lines of constant x
/// and of constant y at regular intervals, lying on the surface. Segments
/// follow the same rules as triangles at holes and at the limits.
pub fn wire(grid: &Grid, out: &mut Vec<[[f64; 3]; 2]>) {
    out.clear();
    let (n, side) = (grid.cells, grid.cells + 1);
    if n == 0 || grid.z.len() != side * side {
        return;
    }
    let heights = box_heights(grid);
    let step = 2.0 / n as f64;
    let stride = (n / WIRE_LINES).max(1);
    let point = |i: usize, j: usize| {
        let h = heights[j * side + i];
        h.is_finite().then(|| [-1.0 + i as f64 * step, -1.0 + j as f64 * step, h])
    };

    let mut segment = |a: Option<[f64; 3]>, b: Option<[f64; 3]>| {
        let (Some(a), Some(b)) = (a, b) else { return };
        let Some(ends) = clip_to_cube(a, b) else { return };
        let s = grid.scale;
        out.push(ends.map(|p| [p[0] * s[0], p[1] * s[1], p[2] * s[2]]));
    };
    for line in (0..=n).filter(|k| k % stride == 0 || *k == n) {
        for s in 0..n {
            segment(point(line, s), point(line, s + 1));
            segment(point(s, line), point(s + 1, line));
        }
    }
}

/// Surface over two parameters.
pub struct Patch {
    /// Cells along each parameter; the grid has one more point than that.
    pub cells: usize,
    /// Positions in data units by rows of a constant second parameter,
    /// `NaN` in every coordinate where there is none.
    pub at: Vec<[f64; 3]>,
}

fn dot(p: [f64; 3], q: [f64; 3]) -> f64 {
    p[0] * q[0] + p[1] * q[1] + p[2] * q[2]
}

fn cross(p: [f64; 3], q: [f64; 3]) -> [f64; 3] {
    [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]]
}

/// True for a position inside the scene box. One that is not a number is
/// outside.
fn inside(p: &[f64; 3]) -> bool {
    p.iter().all(|v| v.abs() <= 1.0 + 1.0e-9)
}

/// Corner of a polygon being cut: a position in the cube and a colour as
/// red, green and blue up to 255.
type Corner = ([f64; 3], [f64; 3]);

/// Largest difference in a coordinate between two corners that count as
/// one, in the cube.
const SAME: f64 = 1.0e-9;

/// Half edge of the cube a segment is cut to. The margin keeps a segment
/// that lies in a face of the cube up to rounding.
const LIMIT: f64 = 1.0 + 1.0e-9;

/// Shortest part a cut may leave of a segment for the part to be kept.
const SLIVER: f64 = 1.0e-8;

/// Cuts triangles to the cube. The two buffers are kept from one triangle
/// to the next.
#[derive(Default)]
struct Cutter {
    polygon: Vec<Corner>,
    scratch: Vec<Corner>,
}

impl Cutter {
    /// Appends the part of a triangle inside the cube as triangles, three
    /// vertices each, with positions multiplied by `scale`. The corners have
    /// to be finite. Along a cut edge colours are mixed as positions are. A
    /// triangle that lies inside whole is passed on as it is.
    fn triangle(&mut self, corners: [Corner; 3], scale: [f64; 3], out: &mut Vec<SceneVertex>) {
        let vertex = |c: &Corner| SceneVertex {
            pos: std::array::from_fn(|k| (c.0[k] * scale[k]) as f32),
            color: [c.1[0] as u8, c.1[1] as u8, c.1[2] as u8, 255],
        };
        if corners.iter().all(|c| inside(&c.0)) {
            out.extend(corners.iter().map(&vertex));
            return;
        }
        let Cutter { polygon, scratch } = self;
        polygon.clear();
        polygon.extend_from_slice(&corners);
        // One face of the cube after another keeps what lies on its inner
        // side. A corner that falls on the one before it is kept once.
        for axis in 0..3 {
            for sign in [1.0, -1.0] {
                scratch.clear();
                let mut keep = |c: Corner| {
                    let twice = scratch.last().is_some_and(|last| (0..3).all(|k| (last.0[k] - c.0[k]).abs() <= SAME));
                    if !twice {
                        scratch.push(c);
                    }
                };
                for n in 0..polygon.len() {
                    let (p, q) = (polygon[n], polygon[(n + 1) % polygon.len()]);
                    let (dp, dq) = (sign * p.0[axis] - 1.0, sign * q.0[axis] - 1.0);
                    if dp <= 0.0 {
                        keep(p);
                    }
                    if (dp <= 0.0) != (dq <= 0.0) {
                        // The two distances differ in sign, so they are unequal.
                        let t = dp / (dp - dq);
                        let mix = |a: [f64; 3], b: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t) };
                        keep((mix(p.0, q.0), mix(p.1, q.1)));
                    }
                }
                if scratch.len() > 1 {
                    let (first, last) = (scratch[0], scratch[scratch.len() - 1]);
                    if (0..3).all(|k| (first.0[k] - last.0[k]).abs() <= SAME) {
                        scratch.pop();
                    }
                }
                std::mem::swap(polygon, scratch);
                if polygon.len() < 3 {
                    return;
                }
            }
        }
        // What is left of a triangle is convex.
        for n in 1..polygon.len() - 1 {
            out.extend([polygon[0], polygon[n], polygon[n + 1]].iter().map(&vertex));
        }
    }
}

/// Part of a segment inside the cube, as its two ends in the order of the
/// segment. `None` when no part is inside, when an end is not finite, and
/// when a cut leaves a part too short to see.
pub fn clip_to_cube(a: [f64; 3], b: [f64; 3]) -> Option<[[f64; 3]; 2]> {
    if a.iter().chain(&b).any(|v| !v.is_finite()) {
        return None;
    }
    // Liang and Barsky: each face narrows the parameter range in which the
    // segment is inside.
    let d: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for axis in 0..3 {
        for (p, q) in [(-d[axis], a[axis] + LIMIT), (d[axis], LIMIT - a[axis])] {
            if p == 0.0 {
                if q < 0.0 {
                    return None;
                }
            } else if p < 0.0 {
                t0 = t0.max(q / p);
            } else {
                t1 = t1.min(q / p);
            }
        }
    }
    let cut = t0 > 0.0 || t1 < 1.0;
    if t0 > t1 || (cut && (t1 - t0) * dot(d, d).sqrt() <= SLIVER) {
        return None;
    }
    let at = |t: f64| -> [f64; 3] { std::array::from_fn(|k| a[k] + d[k] * t) };
    Some([at(t0), at(t1)])
}

/// Brightness of a face with the given normal, lit from both sides. A
/// normal without a length is lit in full.
fn shade(normal: [f64; 3]) -> f64 {
    let length = dot(normal, normal).sqrt();
    let facing = if length > 0.0 && length.is_finite() { (dot(normal, LIGHT) / length).abs() } else { 1.0 };
    AMBIENT + (1.0 - AMBIENT) * facing
}

/// Fills `out` with the triangles of a patch, three vertices each. `to_box`
/// states a data position in the cube, inside it or not, and `scale` holds
/// the half edges of the box, which positions leave multiplied by. The
/// colour is `tint`, as red, green and blue up to 255, or follows the
/// height in the box without one. A grid point `paint` has a value for
/// takes its colour from there.
pub fn build_patch(
    patch: &Patch,
    to_box: &dyn Fn(&[f64; 3]) -> [f64; 3],
    scale: [f64; 3],
    tint: Option<[f64; 3]>,
    paint: Option<&Paint>,
    out: &mut Vec<SceneVertex>,
) {
    out.clear();
    let (n, side) = (patch.cells, patch.cells + 1);
    if n == 0 || patch.at.len() != side * side {
        return;
    }
    let b: Vec<[f64; 3]> = patch.at.iter().map(|p| to_box(p)).collect();
    // Travel across a point along one parameter. A neighbour without a
    // position is stood in for by the point itself.
    let across = |lo: usize, mid: usize, hi: usize| -> [f64; 3] {
        let from = if b[lo][0].is_nan() { b[mid] } else { b[lo] };
        let to = if b[hi][0].is_nan() { b[mid] } else { b[hi] };
        std::array::from_fn(|k| to[k] - from[k])
    };

    let mut colors: Vec<[u8; 4]> = Vec::with_capacity(side * side);
    for j in 0..side {
        for i in 0..side {
            let k = j * side + i;
            // A point outside the box is a corner of triangles that are cut.
            if b[k].iter().any(|v| !v.is_finite()) {
                colors.push([0; 4]);
                continue;
            }
            let du = across(j * side + i.saturating_sub(1), k, j * side + (i + 1).min(n));
            let dv = across(j.saturating_sub(1) * side + i, k, (j + 1).min(n) * side + i);
            // The light falls on the box as it is drawn.
            let stretch = |d: [f64; 3]| [d[0] * scale[0], d[1] * scale[1], d[2] * scale[2]];
            let light = shade(cross(stretch(du), stretch(dv)));
            let own = paint.and_then(|paint| paint.color(k)).or(tint);
            let rgb = own.unwrap_or_else(|| palette((b[k][2] + 1.0) * 0.5));
            colors.push([(rgb[0] * light) as u8, (rgb[1] * light) as u8, (rgb[2] * light) as u8, 255]);
        }
    }

    let mut cutter = Cutter::default();
    for j in 0..n {
        for i in 0..n {
            let quad = [j * side + i, j * side + i + 1, (j + 1) * side + i + 1, (j + 1) * side + i];
            for triangle in [[0usize, 1, 2], [0, 2, 3]] {
                if triangle.iter().any(|c| b[quad[*c]].iter().any(|v| !v.is_finite())) {
                    continue;
                }
                let corners = triangle.map(|c| {
                    let [r, g, blue, _] = colors[quad[c]];
                    (b[quad[c]], [r as f64, g as f64, blue as f64])
                });
                cutter.triangle(corners, scale, out);
            }
        }
    }
}

/// Fills `out` with the segments of the mesh lines of a patch: lines of a
/// constant parameter at regular intervals. A segment is cut at the faces
/// of the box; one with an end without a position is left out.
pub fn wire_patch(
    patch: &Patch,
    to_box: &dyn Fn(&[f64; 3]) -> [f64; 3],
    scale: [f64; 3],
    out: &mut Vec<[[f64; 3]; 2]>,
) {
    out.clear();
    let (n, side) = (patch.cells, patch.cells + 1);
    if n == 0 || patch.at.len() != side * side {
        return;
    }
    let b: Vec<[f64; 3]> = patch.at.iter().map(|p| to_box(p)).collect();
    let stride = (n / WIRE_LINES).max(1);
    let mut segment = |from: usize, to: usize| {
        if let Some(ends) = clip_to_cube(b[from], b[to]) {
            out.push(ends.map(|p| [p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]]));
        }
    };
    for line in (0..=n).filter(|k| k % stride == 0 || *k == n) {
        for s in 0..n {
            segment(s * side + line, (s + 1) * side + line);
            segment(line * side + s, line * side + s + 1);
        }
    }
}

/// Corners of the part of a plane inside the scene box, in order around it.
/// The plane passes through `at` with the normal `normal`, both in box
/// coordinates. Empty when the plane misses the box or has no normal.
pub fn plane_section(at: [f64; 3], normal: [f64; 3]) -> Vec<[f64; 3]> {
    let mut corners: Vec<[f64; 3]> = Vec::with_capacity(6);
    let length = dot(normal, normal).sqrt();
    if !(length > 0.0) || !length.is_finite() || at.iter().any(|v| !v.is_finite()) {
        return corners;
    }
    let n = normal.map(|v| v / length);
    let distance = |p: [f64; 3]| dot(n, [p[0] - at[0], p[1] - at[1], p[2] - at[2]]);

    // The plane meets each of the twelve edges of the box in one point at
    // most. A corner of the box it passes through is met by three edges
    // and kept once.
    for axis in 0..3 {
        for u in [-1.0, 1.0] {
            for v in [-1.0, 1.0] {
                let (mut a, mut b) = ([0.0; 3], [0.0; 3]);
                (a[axis], b[axis]) = (-1.0, 1.0);
                (a[(axis + 1) % 3], b[(axis + 1) % 3]) = (u, u);
                (a[(axis + 2) % 3], b[(axis + 2) % 3]) = (v, v);
                let (da, db) = (distance(a), distance(b));
                if da == db || da * db > 0.0 {
                    continue;
                }
                let t = da / (da - db);
                let p: [f64; 3] = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
                if corners.iter().all(|c| (0..3).any(|k| (c[k] - p[k]).abs() > 1.0e-9)) {
                    corners.push(p);
                }
            }
        }
    }
    if corners.len() < 3 {
        corners.clear();
        return corners;
    }

    // Ordered by the angle around their centre, seen along the normal.
    let count = corners.len() as f64;
    let centre: [f64; 3] = std::array::from_fn(|k| corners.iter().map(|c| c[k]).sum::<f64>() / count);
    let other = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let e1 = cross(n, other);
    let e2 = cross(n, e1);
    let angle = |p: &[f64; 3]| {
        let d = [p[0] - centre[0], p[1] - centre[1], p[2] - centre[2]];
        dot(d, e2).atan2(dot(d, e1))
    };
    corners.sort_by(|p, q| angle(p).total_cmp(&angle(q)));
    corners
}

/// Fills `out` with the triangles of a flat convex polygon in box
/// coordinates, in one colour lit by its normal. `tint` is red, green and
/// blue up to 255.
pub fn fill_polygon(corners: &[[f64; 3]], normal: [f64; 3], tint: [f64; 3], out: &mut Vec<SceneVertex>) {
    out.clear();
    if corners.len() < 3 {
        return;
    }
    let light = shade(normal);
    let color = [(tint[0] * light) as u8, (tint[1] * light) as u8, (tint[2] * light) as u8, 255];
    for k in 1..corners.len() - 1 {
        for p in [corners[0], corners[k], corners[k + 1]] {
            out.push(SceneVertex { pos: [p[0] as f32, p[1] as f32, p[2] as f32], color });
        }
    }
}

/// Place where a ray first meets a mesh, three vertices to a triangle, at a
/// parameter of at least `least` along the ray. Both sides of a triangle
/// are met. The place is as exact as the mesh: its triangles are flat and
/// their corners are held in single precision.
pub fn pick(vertices: &[SceneVertex], origin: [f64; 3], direction: [f64; 3], least: f64) -> Option<[f64; 3]> {
    let sub = |p: [f64; 3], q: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| p[k] - q[k]) };
    let mut nearest: Option<f64> = None;
    for triangle in vertices.chunks_exact(3) {
        let corner = |k: usize| -> [f64; 3] { triangle[k].pos.map(|v| v as f64) };
        // Moller and Trumbore: the place is solved for as shares u and v of
        // the two edges from the first corner.
        let (a, e1, e2) = (corner(0), sub(corner(1), corner(0)), sub(corner(2), corner(0)));
        let p = cross(direction, e2);
        let det = dot(e1, p);
        // A ray along the triangle, and a triangle without an area.
        if det == 0.0 || !det.is_finite() {
            continue;
        }
        let s = sub(origin, a);
        let u = dot(s, p) / det;
        // A share that is not a number fails the test as well.
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = cross(s, e1);
        let v = dot(direction, q) / det;
        if !(v >= 0.0 && u + v <= 1.0) {
            continue;
        }
        let t = dot(e2, q) / det;
        if t >= least && nearest.map_or(true, |best| t < best) {
            nearest = Some(t);
        }
    }
    nearest.map(|t| std::array::from_fn(|k| origin[k] + direction[k] * t))
}

/// Triangles of a surface found on a lattice.
pub struct Shell {
    /// Corners in data units, three to a triangle.
    pub at: Vec<[f64; 3]>,
    /// Gradient of the field at every corner, per data unit. Its direction
    /// is the normal of the surface there.
    pub normal: Vec<[f32; 3]>,
}

/// Corners of the six tetrahedra a cell is cut into. Corner `c` of a cell
/// stands one step along x for bit nought of `c`, along y for bit one and
/// along z for bit two. All six share the diagonal from corner 0 to 7, and
/// neighbouring cells agree on the faces between them.
const TETRAHEDRA: [[usize; 4]; 6] =
    [[0, 1, 3, 7], [0, 1, 5, 7], [0, 2, 3, 7], [0, 2, 6, 7], [0, 4, 5, 7], [0, 4, 6, 7]];

/// Finds the surface on which a field is nought. `field` holds its values
/// at the points of a lattice of `cells` cells a side, x running fastest
/// and z slowest; point nought stands at `low` and neighbours are `step`
/// apart. A cell with a point that has no finite value is left out.
pub fn march(field: &[f64], cells: usize, low: [f64; 3], step: [f64; 3]) -> Shell {
    let mut shell = Shell { at: Vec::new(), normal: Vec::new() };
    let side = cells + 1;
    if cells == 0 || field.len() != side * side * side {
        return shell;
    }
    let value = |p: [usize; 3]| field[(p[2] * side + p[1]) * side + p[0]];
    // One sided at the faces of the lattice.
    let gradient = |p: [usize; 3]| -> [f64; 3] {
        std::array::from_fn(|axis| {
            let (mut lo, mut hi) = (p, p);
            lo[axis] = p[axis].saturating_sub(1);
            hi[axis] = (p[axis] + 1).min(cells);
            (value(hi) - value(lo)) / ((hi[axis] - lo[axis]) as f64 * step[axis])
        })
    };

    for k in 0..cells {
        for j in 0..cells {
            for i in 0..cells {
                let corner = |c: usize| [i + (c & 1), j + ((c >> 1) & 1), k + ((c >> 2) & 1)];
                let values: [f64; 8] = std::array::from_fn(|c| value(corner(c)));
                let below = values.iter().filter(|v| **v < 0.0).count();
                if below == 0 || below == 8 || values.iter().any(|v| !v.is_finite()) {
                    continue;
                }
                // Place and normal where the field passes nought between
                // two corners of different sign.
                let vertex = |a: usize, b: usize| -> ([f64; 3], [f32; 3]) {
                    let (pa, pb) = (corner(a), corner(b));
                    let t = values[a] / (values[a] - values[b]);
                    let (ga, gb) = (gradient(pa), gradient(pb));
                    let at: [f64; 3] = std::array::from_fn(|axis| {
                        let along = pa[axis] as f64 + (pb[axis] as f64 - pa[axis] as f64) * t;
                        low[axis] + step[axis] * along
                    });
                    let normal: [f32; 3] = std::array::from_fn(|axis| (ga[axis] + (gb[axis] - ga[axis]) * t) as f32);
                    (at, normal)
                };

                for tetrahedron in TETRAHEDRA {
                    let (mut neg, mut pos, mut nn, mut np) = ([0usize; 4], [0usize; 4], 0usize, 0usize);
                    for c in tetrahedron {
                        if values[c] < 0.0 {
                            neg[nn] = c;
                            nn += 1;
                        } else {
                            pos[np] = c;
                            np += 1;
                        }
                    }
                    let mut cuts = [([0.0f64; 3], [0.0f32; 3]); 6];
                    let count = match nn {
                        // A lone corner is cut off by one triangle.
                        1 | 3 => {
                            let (lone, rest) = if nn == 1 { (neg[0], pos) } else { (pos[0], neg) };
                            for (slot, other) in cuts.iter_mut().zip(&rest[..3]) {
                                *slot = vertex(lone, *other);
                            }
                            3
                        }
                        // Two corners against two: a quadrangle.
                        2 => {
                            let (a, b, c, d) = (neg[0], neg[1], pos[0], pos[1]);
                            let (ac, ad, bd, bc) = (vertex(a, c), vertex(a, d), vertex(b, d), vertex(b, c));
                            cuts = [ac, ad, bd, ac, bd, bc];
                            6
                        }
                        _ => 0,
                    };
                    for (at, normal) in &cuts[..count] {
                        shell.at.push(*at);
                        shell.normal.push(*normal);
                    }
                }
            }
        }
    }
    shell
}

/// Fills `out` with the triangles of a shell, three vertices each. A
/// triangle that reaches outside the box is cut at its faces. `to_box`
/// states a data position in the cube, `scale` holds the half edges of the
/// box and `spans` the stretches of data its axes show. The colour is
/// `tint`, or follows the height in the box without one. A corner `paint`
/// has a value for takes its colour from there.
pub fn build_shell(
    shell: &Shell,
    to_box: &dyn Fn(&[f64; 3]) -> [f64; 3],
    scale: [f64; 3],
    spans: [f64; 3],
    tint: Option<[f64; 3]>,
    paint: Option<&Paint>,
    out: &mut Vec<SceneVertex>,
) {
    out.clear();
    let mut cutter = Cutter::default();
    for (n, (corners, normals)) in shell.at.chunks_exact(3).zip(shell.normal.chunks_exact(3)).enumerate() {
        let lit: [Corner; 3] = std::array::from_fn(|c| {
            let (p, g) = (to_box(&corners[c]), normals[c]);
            // A gradient per data unit, stated per unit of the drawn box.
            let light = shade(std::array::from_fn(|k| g[k] as f64 * spans[k] / scale[k]));
            let own = paint.and_then(|paint| paint.color(3 * n + c)).or(tint);
            let rgb = own.unwrap_or_else(|| palette((p[2] + 1.0) * 0.5));
            (p, [rgb[0] * light, rgb[1] * light, rgb[2] * light])
        });
        if lit.iter().all(|c| c.0.iter().all(|v| v.is_finite())) {
            cutter.triangle(lit, scale, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values of a function at the points of a lattice of `n` cells a side.
    fn lattice(n: usize, low: f64, step: f64, f: impl Fn(f64, f64, f64) -> f64) -> Vec<f64> {
        let at = |i: usize| low + step * i as f64;
        let mut field = Vec::new();
        for k in 0..=n {
            for j in 0..=n {
                for i in 0..=n {
                    field.push(f(at(i), at(j), at(k)));
                }
            }
        }
        field
    }

    fn flat(z: Vec<f64>) -> Grid {
        Grid { cells: 2, z, range: [-1.0, 1.0, -1.0, 1.0, 0.0, 1.0], tint: None, scale: [1.0; 3] }
    }

    #[test]
    fn automatic_ranges_keep_tame_data_and_cut_poles() {
        let ramp: Vec<f64> = (0..=100).map(|k| k as f64).collect();
        assert_eq!(auto_range(&ramp), (0.0, 100.0));

        let mut spiked = ramp.clone();
        spiked[100] = 1.0e9;
        let (lo, hi) = auto_range(&spiked);
        assert!(lo == 0.0 && hi < 200.0);

        assert_eq!(auto_range(&[3.0, 3.0, f64::NAN]), (1.5, 4.5));
        assert_eq!(auto_range(&[f64::NAN]), (-1.0, 1.0));
    }

    #[test]
    fn meshes_cover_every_cell_with_two_triangles() {
        let mut mesh = Vec::new();
        build_mesh(&flat(vec![0.5; 9]), None, &mut mesh);
        assert_eq!(mesh.len(), 4 * 6);
        assert!(mesh.iter().all(|v| v.pos[2] == 0.0 && v.color[3] == 255));
        assert_eq!(mesh[0].pos, [-1.0, -1.0, 0.0]);
    }

    #[test]
    fn holes_and_outside_triangles_are_left_out() {
        let mut heights = vec![0.5; 9];
        heights[4] = f64::NAN;
        let mut mesh = Vec::new();
        build_mesh(&flat(heights), None, &mut mesh);
        // The centre point belongs to six of the eight triangles.
        assert_eq!(mesh.len(), 2 * 3);

        build_mesh(&flat(vec![5.0; 9]), None, &mut mesh);
        assert!(mesh.is_empty());
        // A triangle that crosses the top is cut there: of the eight, the
        // two at the high corner lose it and become two triangles each.
        let mut crossing = vec![0.5; 9];
        crossing[0] = 5.0;
        build_mesh(&flat(crossing), None, &mut mesh);
        assert_eq!(mesh.len(), 6 * 3 + 2 * 6);
        assert!(mesh.iter().all(|v| v.pos[2] <= 1.0));
    }

    #[test]
    fn planes_are_cut_to_the_box_and_patches_keep_their_inside_triangles() {
        let square = plane_section([0.0; 3], [0.0, 0.0, 2.0]);
        assert_eq!(square.len(), 4);
        assert!(square.iter().all(|c| c[2] == 0.0));
        // Neighbours in the order share an edge of the square.
        for k in 0..4 {
            let (a, b) = (square[k], square[(k + 1) % 4]);
            assert!((a[0] == b[0]) != (a[1] == b[1]), "{:?}", square);
        }
        assert_eq!(plane_section([0.0; 3], [1.0, 1.0, 1.0]).len(), 6);
        assert!(plane_section([0.0, 0.0, 5.0], [0.0, 0.0, 1.0]).is_empty());
        assert!(plane_section([0.0; 3], [0.0; 3]).is_empty());
        let mut mesh = Vec::new();
        fill_polygon(&square, [0.0, 0.0, 1.0], [200.0; 3], &mut mesh);
        assert_eq!(mesh.len(), 6);

        let identity = |p: &[f64; 3]| *p;
        let at = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]];
        let mut patch = Patch { cells: 1, at };
        build_patch(&patch, &identity, [1.0; 3], None, None, &mut mesh);
        assert_eq!(mesh.len(), 6);
        // A triangle with a corner outside the box is cut at the face it
        // passes; here a triangle is left of it. The mesh stands on a box
        // half as long along x.
        patch.at[1] = [2.0, 0.0, 0.0];
        build_patch(&patch, &identity, [0.5, 1.0, 1.0], Some([255.0; 3]), None, &mut mesh);
        assert_eq!(mesh.len(), 6);
        assert_eq!((mesh[1].pos, mesh[2].pos), ([0.5, 0.0, 0.0], [0.5, 1.0, 0.0]));
        // Of the four mesh lines one is cut short, and one touches the box
        // with its end alone and is left out.
        let mut lines = Vec::new();
        wire_patch(&patch, &identity, [1.0; 3], &mut lines);
        assert_eq!(lines.len(), 3);
        assert!(clip_to_cube([0.0, 0.0, 3.0], [0.0, 0.0, -3.0]).is_some_and(|ends| ends[0][2] > 0.99 && ends[1][2] < -0.99));
        assert!(clip_to_cube([2.0, 0.0, 0.0], [3.0, 0.0, 0.0]).is_none());
        assert!(clip_to_cube([f64::NAN, 0.0, 0.0], [0.0; 3]).is_none());
    }

    #[test]
    fn shells_are_cut_out_of_a_lattice() {
        let ball = lattice(8, -2.0, 0.5, |x, y, z| x * x + y * y + z * z - 1.0);
        let shell = march(&ball, 8, [-2.0; 3], [0.5; 3]);
        assert!(!shell.at.is_empty() && shell.at.len() % 3 == 0 && shell.normal.len() == shell.at.len());
        for (p, g) in shell.at.iter().zip(&shell.normal) {
            let radius = dot(*p, *p).sqrt();
            assert!((radius - 1.0).abs() < 0.12, "{:?}", p);
            // The gradient points away from the centre.
            let outward = p[0] * g[0] as f64 + p[1] * g[1] as f64 + p[2] * g[2] as f64;
            assert!(outward > 0.0, "{:?} {:?}", p, g);
        }

        let level = lattice(4, -1.0, 0.5, |_, _, z| z - 0.25);
        let sheet = march(&level, 4, [-1.0; 3], [0.5; 3]);
        assert!(!sheet.at.is_empty());
        assert!(sheet.at.iter().all(|p| (p[2] - 0.25).abs() < 1.0e-12));
        assert!(sheet.normal.iter().all(|g| g[0] == 0.0 && (g[2] - 1.0).abs() < 1.0e-6));

        assert!(march(&lattice(4, -1.0, 0.5, |_, _, _| 1.0), 4, [-1.0; 3], [0.5; 3]).at.is_empty());
        assert!(march(&level, 3, [-1.0; 3], [0.5; 3]).at.is_empty());

        let identity = |p: &[f64; 3]| *p;
        let mut mesh = Vec::new();
        build_shell(&sheet, &identity, [1.0, 1.0, 0.5], [2.0; 3], Some([200.0; 3]), None, &mut mesh);
        assert_eq!(mesh.len(), sheet.at.len());
        assert!(mesh.iter().all(|v| (v.pos[2] - 0.125).abs() < 1.0e-6));
    }

    #[test]
    fn level_lines_rule_a_slope_and_paints_colour_by_value() {
        // A grid of two cells a side that rises along x from 0 to 10.
        let z = vec![0.0, 5.0, 10.0, 0.0, 5.0, 10.0, 0.0, 5.0, 10.0];
        let slope = Grid { cells: 2, z, range: [-1.0, 1.0, -1.0, 1.0, 0.0, 10.0], tint: None, scale: [1.0; 3] };
        let levels = Levels::within(0.0, 10.0);
        assert_eq!((levels.first, levels.step, levels.count), (1.0, 1.0, 9));
        assert_eq!(Levels::within(f64::NAN, 1.0).count, 0);
        let mut ruled = Vec::new();
        level_grid(&slope, None, levels, &mut ruled);
        // Eight of the nine levels pass both triangles of two cells.
        assert!(ruled.len() >= 8 * 4, "{}", ruled.len());
        for piece in &ruled {
            let at = 2.0 * piece.share - 1.0;
            for end in piece.ends {
                assert!((end[0] - at).abs() < 1.0e-9 && (end[2] - at).abs() < 1.0e-9, "{:?}", end);
            }
        }

        // Painted by y, the lines run along x.
        let across = Paint { values: vec![0.0, 0.0, 0.0, 5.0, 5.0, 5.0, 10.0, 10.0, 10.0], low: 0.0, high: 10.0, cyclic: false };
        level_grid(&slope, Some(&across), levels, &mut ruled);
        assert!(!ruled.is_empty() && ruled.iter().all(|piece| (piece.ends[0][1] - piece.ends[1][1]).abs() < 1.0e-9));

        let paint = Paint { values: vec![0.0, 1.0, f64::NAN], low: 0.0, high: 1.0, cyclic: false };
        assert_eq!(paint.color(0), Some(PALETTE[0]));
        assert_eq!(paint.color(1), Some(PALETTE[4]));
        assert_eq!((paint.color(2), paint.color(9)), (None, None));
        let wheel = Paint { values: vec![0.0], low: 0.0, high: 1.0, cyclic: true };
        let red = wheel.color(0).unwrap();
        assert!(red[0] == 255.0 && red[1] == red[2] && red[1] < 255.0, "{:?}", red);

        // A painted point takes the colour of its value, here the blue end.
        let low = Paint { values: vec![0.0; 9], low: 0.0, high: 1.0, cyclic: false };
        let mut mesh = Vec::new();
        build_mesh(&flat(vec![0.5; 9]), Some(&low), &mut mesh);
        assert!(mesh.len() == 24 && mesh.iter().all(|v| v.color[2] > v.color[0]));
    }

    #[test]
    fn rays_pick_the_nearest_triangle() {
        let at = |x: f32, y: f32, z: f32| SceneVertex { pos: [x, y, z], color: [255; 4] };
        let sheet = |z: f32| [at(0.0, 0.0, z), at(1.0, 0.0, z), at(0.0, 1.0, z)];
        let mut mesh = Vec::new();
        mesh.extend_from_slice(&sheet(0.0));
        mesh.extend_from_slice(&sheet(0.5));
        let down = [0.0, 0.0, -1.0];
        assert_eq!(pick(&mesh, [0.25, 0.25, 5.0], down, 0.0), Some([0.25, 0.25, 0.5]));
        // What lies before the least parameter is passed over.
        assert_eq!(pick(&mesh, [0.25, 0.25, 5.0], down, 4.75), Some([0.25, 0.25, 0.0]));
        assert_eq!(pick(&mesh, [0.25, 0.25, 5.0], down, 6.0), None);
        // Beside the triangles, and along them.
        assert_eq!(pick(&mesh, [0.75, 0.75, 5.0], down, 0.0), None);
        assert_eq!(pick(&mesh, [-1.0, 0.25, 0.0], [1.0, 0.0, 0.0], 0.0), None);
        // From below the lower sheet is the first.
        assert_eq!(pick(&mesh, [0.25, 0.25, -5.0], [0.0, 0.0, 1.0], 0.0), Some([0.25, 0.25, 0.0]));
    }

    #[test]
    fn wires_run_along_both_directions() {
        let mut segments = Vec::new();
        wire(&flat(vec![0.5; 9]), &mut segments);
        // Three lines each way, two segments per line.
        assert_eq!(segments.len(), 12);
    }
}