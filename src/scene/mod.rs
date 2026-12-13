//! Scene view: a list of rows the operator writes and the box they are
//! drawn in.
//!
//! A row is one line of text. What it draws follows from its shape:
//!
//! - `z = ...`, or an expression that reads `x` or `y`, is the surface
//!   z = f(x, y) over the rectangle of the box.
//! - An expression that reads `t` is a curve and has to give a point of
//!   space, such as `(cos(t), sin(t), t / 5)`. The range of t stands in two
//!   fields under the row; an empty limit is the default, nought and one
//!   turn in the unit of angles of the session.
//! - Any other expression is evaluated once. A point of space or a list of
//!   such points is drawn as marks, or as a chain when the row asks for a
//!   line.
//! - `segment(P, Q)` joins two points. `vector(P, Q)` draws an arrow, and
//!   `vector(P)` one from the origin.
//! - An expression that reads `u` or `v` is a surface over those two
//!   parameters and has to give a point of space, such as
//!   `(cos(u), sin(u), v)`.
//! - `z = ...` that reads `r` or `theta` is a height in cylindrical
//!   coordinates. `r = ...` is a radius: over `theta` and `phi` when it
//!   reads `phi`, the angle from the z axis, and over `theta` and `z`
//!   otherwise.
//! - `plane(P, N)` is the plane through a point with a normal, and
//!   `plane(A, B, C)` the plane through three points, cut to the box.
//! - Any other line with one equals sign that reads `x`, `y` or `z` is the
//!   surface on which its two sides are equal: `x^2 + y^2 + z^2 = 4`. So
//!   is `z = ...` when the right side reads `z` itself. The surface is
//!   found on a lattice laid over the box; see `surface`. With the
//!   automatic z range the lattice reaches, along z, from the lower of the
//!   minima of x and y to the higher of their maxima.
//!
//! A row that is read by a rule its text does not show, a height or a
//! radius in cylindrical or spherical coordinates, says under itself how
//! it was read.
//!
//! A surface over two parameters has the range of each under its row. An
//! empty limit is the default: one turn for `u`, `v` and `theta`, half a
//! turn for `phi`, nought to one for `r` and minus one to one for `z`. In
//! such a row the parameters hide session variables of their names. A
//! triangle of the surface that reaches outside the box is cut at its faces.
//!
//! Rows are drawn objects only. Names are set in the console or on the
//! graph and are read here, with the cells and columns of data sets. The
//! sliders of the graph stand above the rows and move the names from here
//! as well. A name a row reads and nothing sets is offered a slider, which
//! becomes a row of the graph.
//!
//! A curve, marks, a chain, a segment and a vector can be coloured by an
//! expression like a surface is: place by place, by x, y and z, and a curve
//! by its t as well. A piece of a line takes the colour of its first end.
//!
//! A row has a handle that moves it in the list and an opacity, which a
//! button steps through. Objects that are not opaque are drawn after the
//! opaque ones, in the order of the list and unsorted; see `gpu`.
//!
//! Adding, removing and moving a row and changing its colour, visibility,
//! look or opacity are steps of a history of the list. Control Z takes the
//! newest step back, control Y or control shift Z repeats it. A row that
//! is still in the list when a step is restored keeps its text and its
//! range of t; typing has the history of the editable line it happens in,
//! and the chords reach the list when that line makes nothing of them.
//!
//! The scene box shows the rectangle of x and y and the shown z range. It
//! has one of two shapes. Stretched, it is a cube: each of the three
//! stretches of data takes a whole edge, so the axes are scaled on their
//! own and the shape of an object depends on the limits. With equal axes a
//! data unit is as long along every axis: the longest stretch takes an edge
//! of the cube and the other edges are shorter in proportion.
//!
//! The automatic z range covers the heights of every shown object together,
//! so an object that is added, shown or hidden can change the range the
//! others are shown in. A
//! piece of a line is cut at the faces of the box, and a mark outside the
//! box is left out.
//!
//! The samples of a surface or a curve share one evaluation budget. A few
//! probes tell what a sample costs, and a costly expression is sampled more
//! coarsely than asked for, so the budget covers the whole stretch. The row
//! says when that happened.
//!
//! A row is evaluated by one task on the pool the application states. The
//! task owns a snapshot of the session and of the data sets, so it goes on
//! while frames are drawn and the session changes. The samples of the row
//! are taken in chunks, by the thread of the task and by threads of the
//! pool that are free to help. A chunk has its share of the budget of the
//! row to itself, so what a row is evaluated to does not depend on the
//! number of threads. A row that changes calls its task off; the task gives
//! up before its next sample, and inside a sample wherever the evaluator
//! counts its budget. A row that is evaluated once, points or a plane, may
//! spend sixteen times the budget of a console line; see
//! `Limits::background`.
//!
//! Where a plane passes a surface, and where two surfaces z = f(x, y) pass
//! each other, a line is drawn; a setting of the box. Two surfaces of any
//! other kinds are not searched for the line they share.
//!
//! Work is split by how often it changes. A row is evaluated again when
//! its text, a limit it is sampled over or something it reads from the
//! session changed; see `Session::signature`. A frame waits a few
//! milliseconds for the rows that are being evaluated and takes over those
//! that are finished; a costly row shows its previous picture meanwhile.
//! The thread that draws evaluates nothing. The triangles and the
//! lines in box coordinates are put together again when a colour or a look
//! changes as well. Lines and marks are turned into screen aligned quads on
//! every frame, because their width is stated in pixels and depends on the
//! camera. Labels are projected the same way and drawn as interface text
//! over the picture.
//!
//! The picture is a perspective or an orthographic projection; see
//! `camera`. The panel of the box chooses between them and turns the camera
//! to look along an axis. The projection is a setting of the box; where the
//! camera stands is not stored.
//!
//! A surface has one of three looks, which a button of its row steps
//! through: its own colour, a colour by height, and a colour by an
//! expression typed under the row. The expression reads `x`, `y` and `z` of
//! a place on the surface, and for a surface over two parameters those as
//! well. Its values run over the palette from the lowest to the highest,
//! with outliers cut off as for the automatic z range; the row states the
//! stretch. `hue(angle)` takes an angle around the hue circle instead, in
//! the unit of angles of the session, which shows a phase. The colours are
//! evaluated after the samples of the row, in the same budget. A colour
//! that cannot be evaluated leaves the row its own colour and says why.
//! Switching the look to or from the expression evaluates the row again.
//!
//! Level lines are drawn on every surface where its height passes round
//! levels of the shown z range; on a surface painted by an expression they
//! follow the values of that expression instead. A surface coloured around
//! the hue circle is ruled by its height. Their projection can be drawn on
//! the floor of the box, each line in the colour of its level. Both are
//! settings of the box.
//!
//! The pointer reads the surface under it: the place where the ray through
//! the pointer first meets a triangle of the meshes, stated in data
//! coordinates beside the pointer. The place is as exact as the mesh; the
//! expression of the row is not evaluated again. Curves and marks are not
//! read. The reading is taken when the pointer, the meshes or the camera
//! changed, and not while the left button is held.
//!
//! The picture itself is rendered by `gpu` into an off screen target during
//! the prepass of the frame and shown as a texture.

mod camera;
mod gpu;
mod shader;
mod surface;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::batch::{self, Crew};
use crate::calc::eval::{Angles, Limits, Sampler, Session, SharedTables, Spending, Tables};
use crate::calc::format::number;
use crate::calc::shape::{Item, Point, Quantity};
use crate::calc::syntax;
use crate::config::ini::Ini;
use crate::core::Result;
use crate::font::{FontId, FontSystem};
use crate::graph::history::History;
use crate::graph::object;
use crate::graph::{default_span, span, Graph};
use crate::gui::layout::{Align, Style};
use crate::gui::{Frame, Icon, TextAlign, Ui};
use crate::platform::MouseButton;
use crate::plot::{nice_step, PALETTE};
use crate::pool::{Outcome, Pool, Stop, Task};
use crate::render::device::Device;
use crate::render::vk::{VkCommandBuffer, VkExtent2D};
use crate::render::{Color, DrawList, Mode, Rect, Renderer, SceneLayer, TextureId};

use camera::{Camera, Matrix, Standard};
use gpu::{SceneGpu, SceneVertex};
use surface::{Grid, Paint, Patch, Shell};

/// Section of the settings file; rows are kept in `scene.1`, `scene.2`, ...
const SECTION: &str = "scene";

/// Tag of the reserved drawing area.
const VIEW: u32 = 3;

/// Bounds of the width of the list panel and the width of the floating
/// panel of the box, in logical units.
const PANEL_RANGE: (f32, f32) = (220.0, 640.0);
const SETTINGS_WIDTH: f32 = 280.0;

/// Texels of the target per pixel of the area along each axis, and the
/// largest side of a target. Beyond that side the target is not supersampled.
const SUPERSAMPLE: u32 = 2;
const MAX_TARGET: u32 = 8192;

/// Half widths of the lines and half the side of a mark, in logical pixels.
const THIN: f64 = 0.6;
const BOLD: f64 = 1.0;
const WIRE: f64 = 0.45;
const LEVEL: f64 = 0.7;
const DOT: f64 = 2.5;

/// Depth by which the axes, the curves and the mesh lines are drawn nearer
/// than they lie, in normalised depth, so they win against the plane they
/// lie in.
const AXIS_BIAS: f64 = 1.0e-4;
const WIRE_BIAS: f64 = 3.0e-4;

/// Probes along each side of the rectangle that tell what a sample of a
/// surface costs, and the fewest cells a side of the sampling grid has.
const PROBE_SIDE: usize = 8;
const MIN_CELLS: usize = 4;

/// Intervals a curve is sampled in where the budget allows it, the fewest
/// it has, and the probes that tell what a sample costs.
const CURVE_PIECES: usize = 512;
const MIN_PIECES: usize = 16;
const CURVE_PROBES: usize = 8;

/// Length of the barbs of an arrow in box units.
const HEAD: f64 = 0.12;

/// Shortest half edge of the box with equal axes. An axis that shows less
/// than this share of the longest stretch is drawn longer than its scale.
const MIN_EDGE: f64 = 0.02;

/// Opacities in percent the button of a row steps through.
const OPACITIES: [u32; 4] = [100, 75, 50, 25];

/// Virtual key codes of the letters that form the undo and redo chords with
/// control. A letter key has no entry in `Key`.
const KEY_Y: u32 = 0x59;
const KEY_Z: u32 = 0x5A;

const RANGE_NAMES: [&str; 6] = ["X min", "X max", "Y min", "Y max", "Z min", "Z max"];
const RANGE_KEYS: [&str; 6] = ["x_min", "x_max", "y_min", "y_max", "z_min", "z_max"];
const RANGE_DEFAULTS: [&str; 6] = ["-pi", "pi", "-pi", "pi", "-1", "1"];

const AXIS_COLORS: [[u8; 4]; 3] = [[0xE5, 0x77, 0x5A, 255], [0x5D, 0xBE, 0x8B, 255], [0x4A, 0x9E, 0xFF, 255]];
const WIRE_COLOR: [u8; 4] = [0x10, 0x12, 0x16, 255];
/// Colour of the line two objects share.
const CUT_COLOR: [u8; 4] = [0xF2, 0xF2, 0xF2, 255];

/// Text colour of a row that failed; see the same constant of the console.
const ERROR_TEXT: Color = Color::hex(0xE5775A);

const COARSE: &str = "sampled more coarsely than asked for: the expression is costly";
const NOT_A_PATCH: &str = "an expression of u and v has to give a point of space, such as (cos(u), sin(u), v)";
const MIXED: &str = "a height reads x and y, or r and theta, not both";

/// Note of a row whose evaluation left no result.
const LOST: &str = "the evaluation was lost: a thread of the pool stopped";

/// Position of a sample that has none.
const HOLE: [f64; 3] = [f64::NAN; 3];
const NOT_SPACE: &str = "the scene takes points of space without a unit, such as (1, 2, 3)";
const NOT_A_POINT: &str = "an expression of t has to give a point of space, such as (cos(t), sin(t), t)";
const NOTHING: &str = "nothing to draw: a row is a surface over x and y, a curve over t or points of space";

/// Failure with the byte offset in the evaluated source it belongs to, when
/// it has one.
type Fault = (Option<usize>, String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Points on their own, or joined when the row asks for a line.
    Marks,
    Segment,
    Vector,
    /// A point and a normal, or three points, of a plane.
    Plane,
}

/// What the expression of a surface over two parameters gives, and with it
/// the two parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Map {
    /// A point of space over u and v.
    Point,
    /// A height over r and theta.
    Height,
    /// A radius from the z axis over theta and z.
    Radius,
    /// A radius from the origin over theta and phi.
    Sphere,
}

impl Map {
    /// Names of the two parameters, in the order their ranges are shown.
    fn params(self) -> [&'static str; 2] {
        match self {
            Map::Point => ["u", "v"],
            Map::Height => ["r", "theta"],
            Map::Radius => ["theta", "z"],
            Map::Sphere => ["theta", "phi"],
        }
    }

    /// Line that says how the row was read, for a reading the text of the
    /// row does not show. Empty for a point over u and v.
    fn stated(self) -> &'static str {
        match self {
            Map::Point => "",
            Map::Height => "height over r and theta",
            Map::Radius => "radius over theta and z (a cylinder); read phi for spherical coordinates",
            Map::Sphere => "radius over theta and phi (spherical)",
        }
    }
}

/// Limits a parameter runs between where its row states none, as the
/// expressions a row would state.
fn param_span(name: &str, angles: Angles) -> [&'static str; 2] {
    match (name, angles) {
        ("phi", Angles::Radians) => ["0", "pi"],
        ("phi", Angles::Degrees) => ["0", "180"],
        ("r", _) => ["0", "1"],
        ("z", _) => ["-1", "1"],
        _ => default_span(angles),
    }
}

/// Limits of a parameter of a row: two expressions that give real numbers
/// without a unit. A limit left empty is the default of the parameter.
fn limits(session: &Session, name: &str, range: &[String; 2]) -> std::result::Result<(f64, f64), String> {
    let defaults = param_span(name, session.angles());
    let stated: [String; 2] =
        std::array::from_fn(|k| if range[k].trim().is_empty() { defaults[k].to_string() } else { range[k].clone() });
    span(session, &stated)
}

fn cross(p: [f64; 3], q: [f64; 3]) -> [f64; 3] {
    [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]]
}

/// Appends triangles to the opaque part of a mesh, or with an alpha below
/// the full one to the part that is drawn blended.
fn deposit(part: &mut [SceneVertex], alpha: u8, mesh: &mut Vec<SceneVertex>, sheer: &mut Vec<SceneVertex>) {
    for vertex in part.iter_mut() {
        vertex.color[3] = alpha;
    }
    if alpha == 255 { mesh.extend_from_slice(part) } else { sheer.extend_from_slice(part) }
}

/// What the text of a row asks for, before anything is evaluated. Every
/// source comes with its byte offset in the row.
enum Reading {
    Empty,
    Surface { source: String, offset: usize },
    Curve { source: String, offset: usize },
    Fixed { source: String, offset: usize, shape: Shape },
    /// A surface over two parameters.
    Patch { source: String, offset: usize, map: Map },
    /// The surface on which two sides are equal. `source` is their
    /// difference, left minus right, as one expression; the offsets of the
    /// sides in the row and the length of the left one follow.
    Implicit { source: String, left_at: usize, left_len: usize, right_at: usize },
}

/// What a row turned out to be when the rows were last evaluated, in data
/// coordinates.
enum Kind {
    /// Nothing to draw: an empty row or one that failed.
    Plain,
    /// Heights over the rectangle of the box. The range and the tint of the
    /// grid are set when the scene is put together.
    Surface(Grid),
    /// Chain of positions; an entry that is not a number separates two runs.
    Curve(Vec<[f64; 3]>),
    Points { at: Vec<[f64; 3]>, shape: Shape },
    /// Positions over two parameters.
    Patch(Patch),
    /// Plane through a point with a normal.
    Plane { at: [f64; 3], normal: [f64; 3] },
    /// Surface on which the two sides of an equation are equal.
    Implicit(Shell),
}

struct Row {
    /// Stable identity of the widgets of the row.
    id: u32,
    text: String,
    color: Color,
    visible: bool,
    /// Second look of the kind: a surface coloured by height, marks joined
    /// into a line.
    alt: bool,
    /// Opacity in percent; a hundred is opaque.
    opacity: u32,
    /// Third look of a surface: coloured by the expression in `paint`.
    painted: bool,
    /// Expression a surface is coloured by, as typed.
    paint: String,
    /// What `paint` was evaluated to for the kind the row holds, when the
    /// row is painted and the expression has values.
    colors: Option<Paint>,
    /// Limits of t as typed, for a curve. An empty one follows the default.
    range: [String; 2],
    /// Limits of the second parameter as typed, for a surface over two.
    range2: [String; 2],
    /// The row reads as a curve or as a surface over two parameters,
    /// whether or not it could be evaluated.
    ranged: bool,
    /// Names of the parameters `range` and `range2` belong to. The second
    /// is empty for a row with one parameter.
    params: [&'static str; 2],
    kind: Kind,
    /// Line shown under the row: a remark, or why the row failed.
    note: String,
    failed: bool,
    /// Evaluation the row waits for. Until it is finished the row shows
    /// the kind and the note of the evaluation before.
    task: Option<Pending>,
    /// Fingerprint of what the evaluation of the row depends on, as of the
    /// evaluation that was begun last.
    signature: Option<u64>,
    /// Names the row reads that mean nothing in the session and that a
    /// slider could set, as of the last `begin`.
    missing: Vec<String>,
}

/// What a step of the history keeps of one row. The text and the range are
/// there to bring back a row that was removed.
struct Saved {
    id: u32,
    text: String,
    color: Color,
    visible: bool,
    alt: bool,
    opacity: u32,
    range: [String; 2],
    range2: [String; 2],
    painted: bool,
    paint: String,
}

impl Saved {
    fn of(row: &Row) -> Saved {
        Saved {
            id: row.id,
            text: row.text.clone(),
            color: row.color,
            visible: row.visible,
            alt: row.alt,
            opacity: row.opacity,
            range: row.range.clone(),
            range2: row.range2.clone(),
            painted: row.painted,
            paint: row.paint.clone(),
        }
    }
}

/// Opacity the button of a row steps to from another one.
fn next_opacity(current: u32) -> u32 {
    let at = OPACITIES.iter().position(|known| *known == current);
    at.map_or(OPACITIES[0], |k| OPACITIES[(k + 1) % OPACITIES.len()])
}

/// Alpha of a vertex colour for an opacity in percent.
fn alpha_of(opacity: u32) -> u8 {
    ((opacity.min(100) * 255 + 50) / 100) as u8
}

impl Row {
    /// Row that has not been evaluated: shown, opaque, in the first look
    /// of its kind and in the palette colour its identity selects.
    fn new(id: u32, text: String) -> Row {
        Row {
            id,
            text,
            color: PALETTE[(id as usize - 1) % PALETTE.len()],
            visible: true,
            alt: false,
            opacity: 100,
            painted: false,
            paint: String::new(),
            colors: None,
            range: [String::new(), String::new()],
            range2: [String::new(), String::new()],
            ranged: false,
            params: ["t", ""],
            kind: Kind::Plain,
            note: String::new(),
            failed: false,
            task: None,
            signature: None,
            missing: Vec::new(),
        }
    }

    /// Height the row takes in the list in pixels, the gap behind it
    /// included: a control row, one more for the limits of every parameter
    /// and for the colour of a painted surface, and the note.
    fn extent(&self, h: f32, line: f32, gap: f32) -> f32 {
        let ranges = self.ranged as usize + (self.ranged && !self.params[1].is_empty()) as usize;
        let rows = 1 + ranges + self.paints() as usize + !self.missing.is_empty() as usize;
        let note = if self.note.is_empty() { 0.0 } else { line + gap };
        rows as f32 * (h + gap) + note
    }

    /// True when the row holds a surface that is coloured by its expression,
    /// which stands in a field under the row.
    fn paints(&self) -> bool {
        self.painted && colorable(&self.kind)
    }

    /// Steps the row to its next look. A surface goes from its own colour
    /// to the colour by height, on to the colour by its expression and back.
    /// A curve, a segment and a vector switch between their own colour and
    /// the colour by their expression; marks go through points and a line,
    /// each in both. Returns whether the row has to be evaluated again.
    fn next_look(&mut self) -> bool {
        let before = self.painted;
        match &self.kind {
            Kind::Surface(_) | Kind::Patch(_) | Kind::Implicit(_) => {
                (self.alt, self.painted) = match (self.alt, self.painted) {
                    (false, false) => (true, false),
                    (true, false) => (false, true),
                    _ => (false, false),
                };
            }
            Kind::Points { shape: Shape::Marks, .. } => {
                (self.alt, self.painted) = match (self.alt, self.painted) {
                    (false, false) => (true, false),
                    (true, false) => (false, true),
                    (false, true) => (true, true),
                    _ => (false, false),
                };
            }
            Kind::Curve(_) | Kind::Points { .. } => self.painted ^= true,
            _ => self.alt ^= true,
        }
        before != self.painted
    }

    /// Caption of the button that switches the look, for a kind that has
    /// more than one.
    fn look(&self) -> Option<&'static str> {
        match (&self.kind, self.alt) {
            (Kind::Surface(_) | Kind::Patch(_) | Kind::Implicit(_), _) if self.painted => Some("paint"),
            (Kind::Surface(_) | Kind::Patch(_) | Kind::Implicit(_), false) => Some("solid"),
            (Kind::Surface(_) | Kind::Patch(_) | Kind::Implicit(_), true) => Some("height"),
            (Kind::Curve(_) | Kind::Points { shape: Shape::Segment | Shape::Vector, .. }, _) => {
                Some(if self.painted { "paint" } else { "solid" })
            }
            (Kind::Points { shape: Shape::Marks, .. }, false) if self.painted => Some("paint pts"),
            (Kind::Points { shape: Shape::Marks, .. }, true) if self.painted => Some("paint line"),
            (Kind::Points { shape: Shape::Marks, .. }, false) => Some("points"),
            (Kind::Points { shape: Shape::Marks, .. }, true) => Some("line"),
            _ => None,
        }
    }
}

/// Line in box coordinates with its half width in logical pixels.
struct Stroke {
    a: [f64; 3],
    b: [f64; 3],
    half: f64,
    bias: f64,
    color: [u8; 4],
}

/// Text drawn over the picture, centred on a pixel position.
struct Label {
    x: f32,
    y: f32,
    text: String,
    color: Color,
}

pub struct Scene {
    rows: Vec<Row>,
    next_id: u32,
    /// Row whose text takes the keyboard focus when it is declared next.
    focus: Option<u32>,
    /// Lists to return to and to repeat.
    history: History<Vec<Saved>>,
    /// Row a drag in progress has moved. Its further moves belong to the
    /// step the first one recorded.
    dragged: Option<u32>,
    /// Name a row asked a slider for in the frame being declared.
    wanted: Option<String>,
    /// Width of the list panel in logical units.
    panel: f32,
    /// Limits of the box as typed, in the order of `RANGE_NAMES`. Each is an
    /// expression.
    range_text: [String; 6],
    auto_z: bool,
    /// Cells along each side of the sampling grid of a surface.
    resolution: u32,
    wire: bool,
    /// Level lines are drawn on the surfaces, and their projection on the
    /// floor of the box.
    levels: bool,
    floor: bool,
    /// Lines are drawn where planes and surfaces pass each other.
    cuts: bool,
    /// A data unit is as long along every axis of the box.
    equal: bool,
    /// The picture is an orthographic projection instead of a perspective one.
    ortho: bool,
    camera: Camera,
    /// Time a frame waits for the rows that are being evaluated; `SLICE`
    /// until the application states another.
    slice: Duration,
    /// Threads the rows are evaluated on. Without threads a row is
    /// evaluated on the calling thread when it is started.
    pool: Arc<Pool>,
    /// The rows have to be evaluated again.
    dirty: bool,
    /// The triangles and lines have to be put together again.
    remesh: bool,
    /// Revision of the workspace the rows were evaluated at.
    revision: u64,
    /// Unit of angles of the session as of the last frame.
    angles: Angles,
    /// Limits of the box as they were evaluated, and the limits the picture
    /// shows, which differ in z when that is automatic.
    bounds: [f64; 6],
    range: [f64; 6],
    /// Half edges of the box along x, y and z as the picture shows it.
    scale: [f64; 3],
    /// Why the limits of the box could not be used; empty when they could.
    problem: String,
    /// Triangles of the surfaces: the opaque ones, then the others.
    mesh: Vec<SceneVertex>,
    /// Leading vertices of `mesh` that are opaque.
    mesh_opaque: usize,
    /// Counts rebuilds of `mesh`, so a frame slot knows when to take it.
    mesh_generation: u64,
    /// Lines and marks of the objects in box coordinates.
    strokes: Vec<Stroke>,
    dots: Vec<([f64; 3], [u8; 4])>,
    /// Line quads and labels of the frame being prepared. The opaque quads
    /// come first; `lines_opaque` counts their vertices.
    lines: Vec<SceneVertex>,
    lines_opaque: usize,
    labels: Vec<Label>,
    /// What the pointer reads on the surfaces: the pixel it stands at and
    /// the text of the place there.
    probe: Option<((f32, f32), String)>,
    /// Pointer place in shares of the area, mesh generation and matrix the
    /// probe was read for.
    probe_key: Option<(f32, f32, u64, [f32; 16])>,
    matrix: [f32; 16],
    clear: [f32; 4],
    gpu: Option<SceneGpu>,
    /// Failure to create a device object. The view stays empty afterwards.
    gpu_error: Option<String>,
    texture: Option<TextureId>,
    /// `prepare` succeeded for the current frame.
    ready: bool,
}

/// Error text with the one based column of the failure, in characters.
fn describe(text: &str, at: usize, message: &str) -> String {
    let column = text.char_indices().take_while(|(offset, _)| *offset < at).count() + 1;
    format!("column {}: {}", column, message)
}

/// Text of a fault of a source that begins at `offset` in a row.
fn located(text: &str, offset: usize, (at, message): Fault) -> String {
    match at {
        Some(at) => describe(text, offset + at, &message),
        None => message,
    }
}

/// Reads what a row asks for. The session is consulted for the free names
/// of an expression only; nothing is evaluated.
fn read(raw: &str, session: &Session) -> std::result::Result<Reading, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Ok(Reading::Empty);
    }
    // Every part is a slice of the row, so the distance between the two
    // pointers is its byte offset.
    let at = |part: &str| part.as_ptr() as usize - raw.as_ptr() as usize;
    for (keyword, shape) in [("segment", Shape::Segment), ("vector", Shape::Vector), ("plane", Shape::Plane)] {
        if let Some(inner) = object::call_of(text, keyword) {
            // The arguments are read as a list; the brace stands where the
            // parenthesis stood.
            return Ok(Reading::Fixed { source: format!("{{{}}}", inner), offset: at(inner) - 1, shape });
        }
    }
    // A line that sets x or y, a height that reads z itself, a line whose
    // left side is a call of a built in function, and a line that sets no
    // name may each be an equation between x, y and z.
    let target = object::target(text);
    let equation = match &target {
        Some(found) if found.plain => match found.name {
            "x" | "y" => true,
            "z" => session.reads(found.rhs, &["z"]).map_or(false, |mask| mask != 0),
            _ => false,
        },
        Some(found) => syntax::reserved(found.name),
        None => true,
    };
    if equation {
        if let Some(reading) = implicit(raw, text, session)? {
            return Ok(reading);
        }
    }
    match target {
        Some(target) if target.plain && matches!(target.name, "z" | "r") => {
            let rhs = target.rhs;
            if rhs.trim().is_empty() {
                return Err("a value is missing behind the equals sign".to_string());
            }
            let (source, offset) = (rhs.to_string(), at(rhs));
            let mask = session
                .reads(rhs, &["x", "y", "r", "theta", "phi"])
                .map_err(|error| describe(raw, offset + error.at, &error.message))?;
            // A height is one over x and y or over r and theta; a radius
            // is spherical when it reads phi.
            let polar = mask & 12 != 0;
            let map = match target.name {
                "z" if polar && mask & 3 != 0 => return Err(MIXED.to_string()),
                "z" if polar => Map::Height,
                "z" => return Ok(Reading::Surface { source, offset }),
                _ if mask & 16 != 0 => Map::Sphere,
                _ => Map::Radius,
            };
            return Ok(Reading::Patch { source, offset, map });
        }
        Some(target) => {
            return Err(format!("{} is set in the console or on the graph; a row here is drawn", target.name));
        }
        None => {}
    }
    let (source, offset) = (text.to_string(), at(text));
    let mask =
        session.reads(text, &["x", "y", "t", "u", "v"]).map_err(|error| describe(raw, offset + error.at, &error.message))?;
    Ok(if mask & 3 != 0 {
        Reading::Surface { source, offset }
    } else if mask & 24 != 0 {
        Reading::Patch { source, offset, map: Map::Point }
    } else if mask & 4 != 0 {
        Reading::Curve { source, offset }
    } else {
        Reading::Fixed { source, offset, shape: Shape::Marks }
    })
}

/// Coordinates of a point of space without a unit.
fn space(point: &Point) -> std::result::Result<[f64; 3], String> {
    match point.coordinates() {
        [x, y, z] if point.dim.is_none() => Ok([*x, *y, *z]),
        _ => Err(NOT_SPACE.to_string()),
    }
}

/// Fingerprint of everything the evaluation of a row depends on: what its
/// text reads as, its expression and the limits of its parameters, each
/// with what it reads from the session, and of the box and the sampling
/// grid what the kind of the row is sampled over. `volatile` is what
/// `Session::signature` takes; a row that cannot be read follows it.
fn fingerprint(row: &Row, session: &Session, bounds: &[f64; 6], auto_z: bool, wanted: usize, volatile: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    let read_as = |hasher: &mut DefaultHasher, source: &str, locals: &[&str]| {
        session.signature(source, locals, volatile).hash(hasher);
    };
    let stated = |hasher: &mut DefaultHasher, name: &str, range: &[String; 2]| {
        let defaults = param_span(name, session.angles());
        for k in 0..2 {
            let text = if range[k].trim().is_empty() { defaults[k] } else { range[k].as_str() };
            session.signature(text, &[], volatile).hash(hasher);
        }
    };
    let bits = |hasher: &mut DefaultHasher, values: &[f64]| {
        for value in values {
            value.to_bits().hash(hasher);
        }
    };
    let reading = read(&row.text, session);
    // A colour is evaluated with x, y and z bound, and with the parameters
    // of a surface over two.
    if row.painted && !row.paint.trim().is_empty() {
        let own = match &reading {
            Ok(Reading::Patch { map, .. }) => map.params(),
            Ok(Reading::Curve { .. }) => ["t", ""],
            _ => ["", ""],
        };
        true.hash(&mut hasher);
        session.signature(row.paint.trim(), &[own[0], own[1], "x", "y", "z"], volatile).hash(&mut hasher);
    }
    match reading {
        Err(message) => {
            0u8.hash(&mut hasher);
            message.hash(&mut hasher);
            volatile.hash(&mut hasher);
        }
        Ok(Reading::Empty) => 1u8.hash(&mut hasher),
        Ok(Reading::Surface { source, .. }) => {
            2u8.hash(&mut hasher);
            read_as(&mut hasher, &source, &["x", "y"]);
            bits(&mut hasher, &bounds[..4]);
            wanted.hash(&mut hasher);
        }
        Ok(Reading::Curve { source, .. }) => {
            3u8.hash(&mut hasher);
            read_as(&mut hasher, &source, &["t"]);
            stated(&mut hasher, "t", &row.range);
        }
        Ok(Reading::Fixed { source, shape, .. }) => {
            4u8.hash(&mut hasher);
            (shape as u8).hash(&mut hasher);
            read_as(&mut hasher, &source, &[]);
        }
        Ok(Reading::Patch { source, map, .. }) => {
            5u8.hash(&mut hasher);
            (map as u8).hash(&mut hasher);
            let names = map.params();
            read_as(&mut hasher, &source, &names);
            stated(&mut hasher, names[0], &row.range);
            stated(&mut hasher, names[1], &row.range2);
            wanted.hash(&mut hasher);
        }
        Ok(Reading::Implicit { source, .. }) => {
            6u8.hash(&mut hasher);
            read_as(&mut hasher, &source, &["x", "y", "z"]);
            bits(&mut hasher, &bounds[..]);
            auto_z.hash(&mut hasher);
            wanted.hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// Time a frame waits for the rows that are being evaluated, so that a row
/// that is cheap shows in the frame that asked for it.
const SLICE: Duration = Duration::from_millis(6);

/// Sampling of one row in progress: what the phases of its evaluation, the
/// probes, the samples and the colours, hand on to each other. The session
/// and the limits of the box it began with stay as they are throughout.
struct Progress<'p> {
    /// Evaluation budget, carried from one phase to the next.
    spending: Spending,
    /// The pool whose threads help with the samples, and the flag that
    /// calls them off.
    threads: Crew<'p>,
    /// Samples of the phase at work: heights and values of a field, or
    /// positions. A row fills one of the two.
    scalars: Vec<f64>,
    points: Vec<[f64; 3]>,
    /// First reason a sample had no value.
    problem: Option<Fault>,
}

impl<'p> Progress<'p> {
    fn new(threads: Crew<'p>) -> Progress<'p> {
        let (scalars, points) = (Vec::new(), Vec::new());
        Progress { spending: Spending::new(), threads, scalars, points, problem: None }
    }
}

/// What a sampling gives: the kind and the note of the row, or `None` when
/// the work was called off before every sample was taken.
type Sampled = std::result::Result<Option<(Kind, String)>, Fault>;

/// What the samples of a row are taken from. Every thread that takes
/// samples makes a sampler of its own of it.
struct Work<'a> {
    session: &'a Session,
    tables: &'a dyn Tables,
    source: &'a str,
    /// Names of the variables of the sampler, in the order of its values.
    names: &'a [&'a str],
    /// The pool whose threads may help the calling one, and the flag that
    /// ends the work before the next chunk.
    threads: Crew<'a>,
}

/// Takes `total` samples of the expression of `work` into `out`, beside
/// each other; see `batch::sample`, which says how the budget in `spending`
/// is shared among them and what `take` is handed. The earliest reason a
/// sample had no value is left in `problem`, unless one stands there
/// already. Returns false, with `out` as it was, when the work was called
/// off before every sample was taken.
fn fill<'a, T: Send>(
    work: &Work<'a>,
    out: &mut Vec<T>,
    total: usize,
    spending: &mut Spending,
    problem: &mut Option<Fault>,
    take: &(dyn Fn(&Sampler<'a>, usize, &mut Option<Fault>) -> T + Sync),
) -> std::result::Result<bool, Fault> {
    let taken = batch::sample(work.session, work.tables, work.source, work.names, total, spending, work.threads, take)?;
    let Some(taken) = taken else { return Ok(false) };
    *out = taken.values;
    if problem.is_none() {
        *problem = taken.fault;
    }
    Ok(true)
}

/// Samples a surface over the rectangle of the box on a grid of `wanted`
/// cells a side, or fewer where the budget pays for fewer.
fn sample_surface(
    session: &Session,
    tables: &dyn Tables,
    source: &str,
    bounds: &[f64; 6],
    wanted: usize,
    progress: &mut Progress,
) -> Sampled {
    let Progress { spending, threads, scalars, problem, .. } = progress;
    let work = Work { session, tables, source, names: &["x", "y"], threads: *threads };
    let sampler = session.sampler(source, &["x", "y"], tables).map_err(|error| (Some(error.at), error.message))?;
    sampler.resume(*spending);
    // Only the cost of a probe is of interest; a failure is met again on
    // the grid, which reports it.
    let part = |lo: f64, hi: f64, k: usize| lo + (hi - lo) * (k as f64 + 0.5) / PROBE_SIDE as f64;
    for k in 0..PROBE_SIDE * PROBE_SIDE {
        let (x, y) = (part(bounds[0], bounds[1], k % PROBE_SIDE), part(bounds[2], bounds[3], k / PROBE_SIDE));
        let _ = sampler.at(&[x, y]);
    }
    // The probes are accounted for before the samples of the grid, whose
    // chunks keep accounts of their own.
    *spending = sampler.spending();
    let n = grid_cells(wanted, sampler.affordable());
    let total = (n + 1) * (n + 1);
    // Heights by rows of constant y.
    let filled =
        fill(&work, scalars, total, spending, problem, &|sampler: &Sampler<'_>, k: usize, problem: &mut Option<Fault>| {
            let x = bounds[0] + (bounds[1] - bounds[0]) * (k % (n + 1)) as f64 / n as f64;
            let y = bounds[2] + (bounds[3] - bounds[2]) * (k / (n + 1)) as f64 / n as f64;
            match sampler.at(&[x, y]) {
                Ok(value) if !value.dim.is_none() => {
                    problem.get_or_insert_with(|| (None, "a surface takes numbers without a unit".to_string()));
                    f64::NAN
                }
                // A small imaginary part is rounding residue of a result
                // that is real.
                Ok(value) => {
                    let (re, im) = (value.z.re, value.z.im);
                    if re.is_finite() && im.abs() <= 1.0e-9 * re.abs().max(1.0) { re } else { f64::NAN }
                }
                Err(error) => {
                    problem.get_or_insert((Some(error.at), error.message));
                    f64::NAN
                }
            }
        })?;
    if !filled {
        return Ok(None);
    }
    let z = std::mem::take(scalars);
    let real = z.iter().filter(|height| height.is_finite()).count();
    if real == 0 {
        let fallback = || (None, "the expression has no real value on this rectangle".to_string());
        return Err(problem.take().unwrap_or_else(fallback));
    }
    let mut note = String::new();
    if n < wanted {
        note.push_str(COARSE);
    }
    if real < total {
        if !note.is_empty() {
            note.push_str("; ");
        }
        note.push_str(&format!("{} points have no real value", total - real));
    }
    Ok(Some((Kind::Surface(Grid { cells: n, z, range: [0.0; 6], tint: None, scale: [1.0; 3] }), note)))
}

/// Samples a curve at evenly spaced values of t between the limits of its
/// row.
fn sample_curve(
    session: &Session,
    tables: &dyn Tables,
    source: &str,
    range: &[String; 2],
    progress: &mut Progress,
) -> Sampled {
    // The limits are evaluated before the sampler binds t, which they do
    // not see.
    let (from, to) = span(session, range).map_err(|message| (None, message))?;
    let sampler = session.sampler(source, &["t"], tables).map_err(|error| (Some(error.at), error.message))?;
    let Progress { spending, threads, points, problem, .. } = progress;
    sampler.resume(*spending);
    let position = |sampler: &Sampler<'_>, t: f64, problem: &mut Option<Fault>| -> Option<[f64; 3]> {
        match sampler.shaped(&[t]) {
            Ok(Quantity::Point(point)) => match space(&point) {
                Ok(at) => Some(at),
                Err(message) => {
                    problem.get_or_insert((None, message));
                    None
                }
            },
            Ok(_) => {
                problem.get_or_insert_with(|| (None, NOT_A_POINT.to_string()));
                None
            }
            Err(error) => {
                problem.get_or_insert((Some(error.at), error.message));
                None
            }
        }
    };
    // Only the cost of a probe is of interest; a failure is met again along
    // the curve, which reports it.
    for k in 0..CURVE_PROBES {
        let _ = position(&sampler, from + (to - from) * (k as f64 + 0.5) / CURVE_PROBES as f64, &mut None);
    }
    *spending = sampler.spending();
    let pieces = CURVE_PIECES.min(sampler.affordable()).max(MIN_PIECES);
    let work = Work { session, tables, source, names: &["t"], threads: *threads };
    let filled =
        fill(&work, points, pieces + 1, spending, problem, &|sampler: &Sampler<'_>, k: usize, problem: &mut Option<Fault>| {
            let t = if k == pieces { to } else { from + (to - from) * k as f64 / pieces as f64 };
            position(sampler, t, problem).unwrap_or([f64::NAN; 3])
        })?;
    if !filled {
        return Ok(None);
    }
    let at = std::mem::take(points);
    if at.iter().all(|p| p[0].is_nan()) {
        return Err(problem.take().unwrap_or_else(|| (None, NOT_A_POINT.to_string())));
    }
    let note = if pieces < CURVE_PIECES { COARSE.to_string() } else { String::new() };
    Ok(Some((Kind::Curve(at), note)))
}

/// Samples a surface over two parameters on a grid of `wanted` cells a
/// side, or fewer where the budget pays for fewer. `ranges` are the limits
/// of the two parameters as their row states them.
fn sample_patch(
    session: &Session,
    tables: &dyn Tables,
    source: &str,
    map: Map,
    ranges: [&[String; 2]; 2],
    wanted: usize,
    progress: &mut Progress,
) -> Sampled {
    // The limits are evaluated before the sampler binds the parameters,
    // which they do not see.
    let names = map.params();
    let (p0, p1) = limits(session, names[0], ranges[0]).map_err(|message| (None, message))?;
    let (q0, q1) = limits(session, names[1], ranges[1]).map_err(|message| (None, message))?;
    let sampler = session.sampler(source, &names, tables).map_err(|error| (Some(error.at), error.message))?;
    let degrees = session.angles() == Angles::Degrees;
    let turn = |angle: f64| if degrees { angle.to_radians() } else { angle };

    let Progress { spending, threads, points, problem, .. } = progress;
    sampler.resume(*spending);
    let position = |sampler: &Sampler<'_>, p: f64, q: f64, problem: &mut Option<Fault>| -> [f64; 3] {
        if map == Map::Point {
            return match sampler.shaped(&[p, q]) {
                Ok(Quantity::Point(point)) => space(&point).unwrap_or_else(|message| {
                    problem.get_or_insert((None, message));
                    HOLE
                }),
                Ok(_) => {
                    problem.get_or_insert_with(|| (None, NOT_A_PATCH.to_string()));
                    HOLE
                }
                Err(error) => {
                    problem.get_or_insert((Some(error.at), error.message));
                    HOLE
                }
            };
        }
        let f = match sampler.at(&[p, q]) {
            Ok(value) if !value.dim.is_none() => {
                problem.get_or_insert_with(|| (None, "a surface takes numbers without a unit".to_string()));
                return HOLE;
            }
            // A small imaginary part is rounding residue of a result that
            // is real.
            Ok(value) if value.z.re.is_finite() && value.z.im.abs() <= 1.0e-9 * value.z.re.abs().max(1.0) => {
                value.z.re
            }
            Ok(_) => return HOLE,
            Err(error) => {
                problem.get_or_insert((Some(error.at), error.message));
                return HOLE;
            }
        };
        match map {
            Map::Height => {
                let (sin, cos) = turn(q).sin_cos();
                [p * cos, p * sin, f]
            }
            Map::Radius => {
                let (sin, cos) = turn(p).sin_cos();
                [f * cos, f * sin, q]
            }
            _ => {
                let ((st, ct), (sp, cp)) = (turn(p).sin_cos(), turn(q).sin_cos());
                [f * sp * ct, f * sp * st, f * cp]
            }
        }
    };

    // Only the cost of a probe is of interest; a failure is met again on
    // the grid, which reports it.
    let part = |lo: f64, hi: f64, k: usize| lo + (hi - lo) * (k as f64 + 0.5) / PROBE_SIDE as f64;
    for k in 0..PROBE_SIDE * PROBE_SIDE {
        let _ = position(&sampler, part(p0, p1, k % PROBE_SIDE), part(q0, q1, k / PROBE_SIDE), &mut None);
    }
    *spending = sampler.spending();
    let n = grid_cells(wanted, sampler.affordable());
    let stop = |lo: f64, hi: f64, k: usize| if k == n { hi } else { lo + (hi - lo) * k as f64 / n as f64 };
    let total = (n + 1) * (n + 1);
    let work = Work { session, tables, source, names: &names, threads: *threads };
    // Positions by rows of a constant second parameter.
    let filled =
        fill(&work, points, total, spending, problem, &|sampler: &Sampler<'_>, k: usize, problem: &mut Option<Fault>| {
            position(sampler, stop(p0, p1, k % (n + 1)), stop(q0, q1, k / (n + 1)), problem)
        })?;
    if !filled {
        return Ok(None);
    }
    let at = std::mem::take(points);
    let real = at.iter().filter(|p| !p[0].is_nan()).count();
    if real == 0 {
        let fallback = || (None, "the expression has no real value on these ranges".to_string());
        return Err(problem.take().unwrap_or_else(fallback));
    }
    let mut note = String::new();
    if n < wanted {
        note.push_str(COARSE);
    }
    if real < total {
        if !note.is_empty() {
            note.push_str("; ");
        }
        note.push_str(&format!("{} points have no real value", total - real));
    }
    Ok(Some((Kind::Patch(Patch { cells: n, at }), note)))
}

/// Cells along a side of the lattice of an equation: the fewest and the
/// most asked for. The samples grow with the cube of the side.
const LATTICE: (usize, usize) = (8, 48);

/// Reads a row as an equation between x, y and z: one equals sign outside
/// every bracket, two sides, and a side that reads one of the three.
/// `None` for every other row.
fn implicit(raw: &str, text: &str, session: &Session) -> std::result::Result<Option<Reading>, String> {
    let Some(relation) = object::relation(text) else { return Ok(None) };
    if relation.signs.len() != 1 || relation.signs[0].0 != object::Sign::Equal {
        return Ok(None);
    }
    let (left, right) = (relation.sides[0], relation.sides[1]);
    if left.trim().is_empty() || right.trim().is_empty() {
        return Ok(None);
    }
    // A side is a slice of the row, so the distance between the two
    // pointers is its byte offset.
    let at = |part: &str| part.as_ptr() as usize - raw.as_ptr() as usize;
    let mut mask = 0;
    for side in [left, right] {
        mask |= session
            .reads(side, &["x", "y", "z"])
            .map_err(|error| describe(raw, at(side) + error.at, &error.message))?;
    }
    if mask == 0 {
        return Ok(None);
    }
    let source = format!("({}) - ({})", left, right);
    Ok(Some(Reading::Implicit { source, left_at: at(left), left_len: left.len(), right_at: at(right) }))
}

/// Cells along a side of the lattice of an equation for a sampling grid of
/// `wanted` cells a side, and whether the budget, which pays for
/// `affordable` samples, made them fewer than asked for.
fn lattice_cells(wanted: usize, affordable: usize) -> (usize, bool) {
    let asked = (wanted / 2).clamp(LATTICE.0, LATTICE.1);
    let side = (affordable as f64).cbrt() as usize;
    let cells = asked.min(side.saturating_sub(1)).max(MIN_CELLS);
    (cells, cells < asked)
}

/// Samples the difference of the sides of an equation on a lattice over
/// the box and finds the surface on which it is nought. `locate` turns an
/// offset into `source` into one into the row; a fault states the latter.
/// With `auto_z` the box has no z limits yet, and the lattice reaches from
/// the lower of the minima of x and y to the higher of their maxima.
fn sample_implicit(
    session: &Session,
    tables: &dyn Tables,
    source: &str,
    locate: &(dyn Fn(usize) -> usize + Sync),
    bounds: &[f64; 6],
    auto_z: bool,
    wanted: usize,
    progress: &mut Progress,
) -> Sampled {
    let sampler = session
        .sampler(source, &["x", "y", "z"], tables)
        .map_err(|error| (Some(locate(error.at)), error.message))?;
    let (z0, z1) = if auto_z { (bounds[0].min(bounds[2]), bounds[1].max(bounds[3])) } else { (bounds[4], bounds[5]) };
    let (low, high) = ([bounds[0], bounds[2], z0], [bounds[1], bounds[3], z1]);

    let Progress { spending, threads, scalars, problem, .. } = progress;
    sampler.resume(*spending);
    let value = |sampler: &Sampler<'_>, p: [f64; 3], problem: &mut Option<Fault>| -> f64 {
        match sampler.at(&p) {
            Ok(v) if !v.dim.is_none() => {
                problem.get_or_insert_with(|| (None, "an equation takes numbers without a unit".to_string()));
                f64::NAN
            }
            // A small imaginary part is rounding residue of a result that
            // is real.
            Ok(v) if v.z.re.is_finite() && v.z.im.abs() <= 1.0e-9 * v.z.re.abs().max(1.0) => v.z.re,
            Ok(_) => f64::NAN,
            Err(error) => {
                problem.get_or_insert((Some(locate(error.at)), error.message));
                f64::NAN
            }
        }
    };

    // Only the cost of a probe is of interest; a failure is met again on
    // the lattice, which reports it.
    let part = |axis: usize, k: usize| low[axis] + (high[axis] - low[axis]) * (k as f64 + 0.5) / 4.0;
    for k in 0..64 {
        let _ = value(&sampler, [part(0, k % 4), part(1, k / 4 % 4), part(2, k / 16)], &mut None);
    }
    *spending = sampler.spending();
    let (n, coarse) = lattice_cells(wanted, sampler.affordable());
    let side = n + 1;
    let step: [f64; 3] = std::array::from_fn(|axis| (high[axis] - low[axis]) / n as f64);
    // The field with x running fastest and z slowest.
    let work = Work { session, tables, source, names: &["x", "y", "z"], threads: *threads };
    let filled =
        fill(&work, scalars, side * side * side, spending, problem, &|sampler: &Sampler<'_>, m: usize, problem: &mut Option<Fault>| {
            let (i, j, k) = (m % side, m / side % side, m / (side * side));
            let at = [low[0] + step[0] * i as f64, low[1] + step[1] * j as f64, low[2] + step[2] * k as f64];
            value(sampler, at, problem)
        })?;
    if !filled {
        return Ok(None);
    }
    let field = std::mem::take(scalars);
    if field.iter().all(|v| !v.is_finite()) {
        let fallback = || (None, "the equation has no real value in this box".to_string());
        return Err(problem.take().unwrap_or_else(fallback));
    }

    let shell = surface::march(&field, n, low, step);
    let mut note = String::new();
    if shell.at.is_empty() {
        note.push_str("the two sides are equal nowhere on the lattice of this box");
    } else if coarse {
        note.push_str(COARSE);
    }
    Ok(Some((Kind::Implicit(shell), note)))
}

/// True for a kind that can be coloured by an expression: a surface, a
/// curve and points.
fn colorable(kind: &Kind) -> bool {
    matches!(kind, Kind::Surface(_) | Kind::Patch(_) | Kind::Implicit(_) | Kind::Curve(_) | Kind::Points { .. })
}

/// Names of the coordinates and parameters of rows, which no slider sets.
const OWN_NAMES: [&str; 9] = ["x", "y", "z", "t", "u", "v", "r", "theta", "phi"];

/// Names the expression of a row and its colour read that mean nothing in
/// the session and are no coordinate or parameter of a row. Each is listed
/// once, in the order it is met. Nothing is evaluated.
fn missing_names(row: &Row, session: &Session) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    let mut note = |source: &str, locals: &[&str]| {
        for name in session.unknown_names(source, locals) {
            if !OWN_NAMES.contains(&name.as_str()) && !missing.contains(&name) {
                missing.push(name);
            }
        }
    };
    // The parameters the row binds, which its colour sees as well.
    let mut own = ["", ""];
    match read(&row.text, session) {
        Ok(Reading::Surface { source, .. }) => note(&source, &["x", "y"]),
        Ok(Reading::Curve { source, .. }) => {
            own = ["t", ""];
            note(&source, &["t"]);
        }
        Ok(Reading::Patch { source, map, .. }) => {
            own = map.params();
            note(&source, &own);
        }
        Ok(Reading::Implicit { source, .. }) => note(&source, &["x", "y", "z"]),
        Ok(Reading::Fixed { source, .. }) => note(&source, &[]),
        _ => {}
    }
    if row.painted && !row.paint.trim().is_empty() {
        let stated = row.paint.trim();
        let source = object::call_of(stated, "hue").unwrap_or(stated);
        note(source, &[own[0], own[1], "x", "y", "z"]);
    }
    missing
}

/// Two remarks as one line; either may be empty.
fn joined(first: String, second: String) -> String {
    match (first.is_empty(), second.is_empty()) {
        (true, _) => second,
        (_, true) => first,
        _ => format!("{}; {}", first, second),
    }
}

/// Line that states the stretch of values a colour runs over. Empty for a
/// colour around the hue circle and for one without values.
fn color_range(paint: &Paint) -> String {
    if paint.cyclic || paint.values.is_empty() {
        return String::new();
    }
    format!("colour from {} to {}", number(paint.low, 4), number(paint.high, 4))
}

/// What the evaluation of a row is made from, owned so that the evaluation
/// can outlive the frame that asked for it.
struct Request {
    text: String,
    range: [String; 2],
    range2: [String; 2],
    painted: bool,
    paint: String,
    /// Limits of the box, whether its z range is automatic and the cells
    /// asked for along a side of a sampling grid.
    bounds: [f64; 6],
    auto_z: bool,
    wanted: usize,
}

/// What a row was evaluated to.
struct Evaluated {
    kind: Kind,
    note: String,
    colors: Option<Paint>,
    failed: bool,
}

/// Evaluation a row waits for.
enum Pending {
    /// Asked for by `begin` and not started.
    Due,
    /// Started on the pool. The task gives `None` when it was called off.
    Running(Task<Option<Evaluated>>),
}

/// Whether ranges stand under a row and the names of the parameters they
/// belong to, by what the text of the row reads as. Nothing is evaluated.
fn parameters_of(text: &str, session: &Session) -> (bool, [&'static str; 2]) {
    match read(text, session) {
        Ok(Reading::Curve { .. }) => (true, ["t", ""]),
        Ok(Reading::Patch { map, .. }) => (true, map.params()),
        _ => (false, ["t", ""]),
    }
}

/// Evaluates a row from start to end: its samples and then, for a painted
/// row, its colours, in one evaluation budget. `None` when `crew.stop` was
/// set before every sample was taken. A row that cannot be evaluated is
/// returned as failed with the reason as its note; a colour that cannot be
/// evaluated leaves the row its own colour and says why.
fn evaluate_row(request: &Request, session: &Session, tables: &dyn Tables, crew: Crew<'_>) -> Option<Evaluated> {
    let mut progress = Progress::new(crew);
    let (kind, note) = match sample_row(request, &mut progress, session, tables) {
        Ok(Some(sampled)) => sampled,
        Ok(None) => return None,
        Err(message) => return Some(Evaluated { kind: Kind::Plain, note: message, colors: None, failed: true }),
    };
    if !(request.painted && colorable(&kind) && !request.paint.trim().is_empty()) {
        return Some(Evaluated { kind, note, colors: None, failed: false });
    }
    let ranges = [&request.range, &request.range2];
    let painted =
        sample_paint(session, tables, &kind, &request.text, &request.paint, ranges, &request.bounds, &mut progress);
    match painted {
        Ok(None) => None,
        Ok(Some(paint)) => {
            let note = joined(note, color_range(&paint));
            Some(Evaluated { kind, note, colors: Some(paint), failed: false })
        }
        Err(fault) => {
            let reason = format!("colour: {}", located(&request.paint, 0, fault));
            Some(Evaluated { kind, note: joined(note, reason), colors: None, failed: false })
        }
    }
}

/// Takes the samples of a row by what its text reads as. Returns the kind
/// and the note of the row, `None` when the work was called off before
/// every sample was taken, and the reason when the row cannot be evaluated.
fn sample_row(
    row: &Request,
    progress: &mut Progress,
    session: &Session,
    tables: &dyn Tables,
) -> std::result::Result<Option<(Kind, String)>, String> {
    let (bounds, auto_z, wanted) = (&row.bounds, row.auto_z, row.wanted);
    match read(&row.text, session) {
        Err(message) => Err(message),
        Ok(Reading::Empty) => Ok(Some((Kind::Plain, String::new()))),
        Ok(Reading::Surface { source, offset }) => {
            sample_surface(session, tables, &source, bounds, wanted, progress)
                .map_err(|fault| located(&row.text, offset, fault))
        }
        Ok(Reading::Curve { source, offset }) => {
            sample_curve(session, tables, &source, &row.range, progress)
                .map_err(|fault| located(&row.text, offset, fault))
        }
        Ok(Reading::Patch { source, offset, map }) => {
            // How the row was read stands before a remark of the sampling.
            sample_patch(session, tables, &source, map, [&row.range, &row.range2], wanted, progress)
                .map(|done| done.map(|(kind, note)| (kind, joined(map.stated().to_string(), note))))
                .map_err(|fault| located(&row.text, offset, fault))
        }
        Ok(Reading::Implicit { source, left_at, left_len, right_at }) => {
            // The left side follows one parenthesis of the difference; five
            // characters separate the sides.
            let locate = |at: usize| {
                if at >= left_len + 6 {
                    right_at + (at - left_len - 6)
                } else {
                    left_at + at.saturating_sub(1).min(left_len)
                }
            };
            sample_implicit(session, tables, &source, &locate, bounds, auto_z, wanted, progress)
                .map_err(|fault| located(&row.text, 0, fault))
        }
        Ok(Reading::Fixed { source, offset, shape }) => {
            let stop = progress.threads.stop;
            match fixed(session, tables, &source, shape, Limits::background(stop.flag())) {
                Ok(done) => Ok(Some(done)),
                // A failure met with the flag set is that of the flag.
                Err(_) if stop.is_set() => Ok(None),
                Err(fault) => Err(located(&row.text, offset, fault)),
            }
        }
    }
}

/// Names of the coordinates a colour reads.
const AXES: [&str; 3] = ["x", "y", "z"];

/// Evaluates the colour of a surface at its grid points or corners: `None`
/// when the work was called off before every value was taken.
///
/// `paint` is the expression as typed, or one call of `hue` around an
/// angle. It reads x, y and z of a place in data units, and for a surface
/// over two parameters those as well, and for a curve its t; a parameter
/// named like a coordinate stands for both. A curve and points are coloured
/// place by place like a surface. `text` is the row, from which the
/// parameters are read,
/// and `ranges` their limits as the row states them. A place without a
/// position has no colour. The values gather in the scalars of `progress`,
/// which the samples of the row have left empty. The offset of a fault is
/// one into `paint`.
#[allow(clippy::too_many_arguments)]
fn sample_paint(
    session: &Session,
    tables: &dyn Tables,
    kind: &Kind,
    text: &str,
    paint: &str,
    ranges: [&[String; 2]; 2],
    bounds: &[f64; 6],
    progress: &mut Progress,
) -> std::result::Result<Option<Paint>, Fault> {
    let stated = paint.trim();
    let (source, cyclic) = match object::call_of(stated, "hue") {
        Some(inner) => (inner, true),
        None => (stated, false),
    };
    // The source is a slice of the field, so the distance between the two
    // pointers is its byte offset.
    let offset = source.as_ptr() as usize - paint.as_ptr() as usize;
    let count = match kind {
        Kind::Surface(grid) => grid.z.len(),
        Kind::Patch(patch) => patch.at.len(),
        Kind::Implicit(shell) => shell.at.len(),
        Kind::Curve(at) | Kind::Points { at, .. } => at.len(),
        _ => 0,
    };
    // Nothing to colour; stated as a colour that has neither stretch nor
    // level lines.
    if count == 0 {
        return Ok(Some(Paint { values: Vec::new(), low: 0.0, high: 1.0, cyclic: true }));
    }

    // The limits of the parameters are evaluated before the sampler binds
    // them, which they do not see.
    let mut names: Vec<&str> = Vec::with_capacity(5);
    let mut lattice: Option<([f64; 2], [f64; 2], usize)> = None;
    if let (Kind::Patch(patch), Ok(Reading::Patch { map, .. })) = (kind, read(text, session)) {
        let own = map.params();
        let (p0, p1) = limits(session, own[0], ranges[0]).map_err(|message| (None, message))?;
        let (q0, q1) = limits(session, own[1], ranges[1]).map_err(|message| (None, message))?;
        names.extend(own);
        lattice = Some(([p0, q0], [p1, q1], patch.cells));
    }
    // A curve is coloured along its parameter as well: limits and pieces.
    let mut line: Option<(f64, f64, usize)> = None;
    if let (Kind::Curve(at), Ok(Reading::Curve { .. })) = (kind, read(text, session)) {
        let (from, to) = span(session, ranges[0]).map_err(|message| (None, message))?;
        names.push("t");
        line = Some((from, to, at.len().saturating_sub(1).max(1)));
    }
    let kept: Vec<usize> = (0..3).filter(|k| !names.contains(&AXES[*k])).collect();
    names.extend(kept.iter().map(|k| AXES[*k]));

    // Data position of the place a value belongs to.
    let place = |k: usize| -> [f64; 3] {
        match kind {
            Kind::Surface(grid) => {
                let (n, side) = (grid.cells.max(1), grid.cells + 1);
                let part = |lo: f64, hi: f64, c: usize| lo + (hi - lo) * c as f64 / n as f64;
                [part(bounds[0], bounds[1], k % side), part(bounds[2], bounds[3], k / side), grid.z[k]]
            }
            Kind::Patch(patch) => patch.at[k],
            Kind::Implicit(shell) => shell.at[k],
            Kind::Curve(at) | Kind::Points { at, .. } => at[k],
            _ => HOLE,
        }
    };

    let sampler = session
        .sampler(source, &names, tables)
        .map_err(|error| (Some(offset + error.at), error.message))?;
    // The sampler has shown that the expression can be sampled; the colours
    // are taken by the samplers of the threads.
    drop(sampler);
    let Progress { spending, threads, scalars, problem, .. } = progress;
    // A reason the samples of the row left behind is not one of the colour.
    // The colours share what those samples left of the budget.
    *problem = None;
    let work = Work { session, tables, source, names: &names, threads: *threads };
    let filled = fill(&work, scalars, count, spending, problem, &|sampler: &Sampler<'_>, k: usize, problem: &mut Option<Fault>| {
        let p = place(k);
        if p.iter().any(|v| !v.is_finite()) {
            return f64::NAN;
        }
        let (mut values, mut used) = ([0.0f64; 5], 0usize);
        if let Some((from, to, n)) = lattice {
            let stop = |axis: usize, c: usize| {
                if c == n { to[axis] } else { from[axis] + (to[axis] - from[axis]) * c as f64 / n as f64 }
            };
            (values[0], values[1], used) = (stop(0, k % (n + 1)), stop(1, k / (n + 1)), 2);
        }
        if let Some((from, to, n)) = line {
            let t = if k == n { to } else { from + (to - from) * k as f64 / n as f64 };
            (values[0], used) = (t, 1);
        }
        for axis in &kept {
            values[used] = p[*axis];
            used += 1;
        }
        match sampler.at(&values[..used]) {
            Ok(value) if !value.dim.is_none() => {
                problem.get_or_insert_with(|| (None, "a colour takes numbers without a unit".to_string()));
                f64::NAN
            }
            // A small imaginary part is rounding residue of a result that
            // is real.
            Ok(value) if value.z.re.is_finite() && value.z.im.abs() <= 1.0e-9 * value.z.re.abs().max(1.0) => {
                value.z.re
            }
            Ok(_) => f64::NAN,
            Err(error) => {
                problem.get_or_insert((Some(offset + error.at), error.message));
                f64::NAN
            }
        }
    })?;
    if !filled {
        return Ok(None);
    }

    let mut values = std::mem::take(scalars);
    if values.iter().all(|v| !v.is_finite()) {
        let fallback = || (None, "the colour has no real value on this surface".to_string());
        return Err(problem.take().unwrap_or_else(fallback));
    }
    if cyclic {
        // An angle is kept as its share of a turn.
        let turn = if session.angles() == Angles::Degrees { 360.0 } else { std::f64::consts::TAU };
        for value in &mut values {
            *value = (*value / turn).rem_euclid(1.0);
        }
        return Ok(Some(Paint { values, low: 0.0, high: 1.0, cyclic }));
    }
    let (low, high) = surface::auto_range(&values);
    Ok(Some(Paint { values, low, high, cyclic }))
}

/// Appends level lines as strokes, each cut at the faces of the box: on the
/// surface in the dark of the mesh lines, and with `floor` their projection
/// onto the floor of the box in the colour of the level. `scale` holds the
/// half edges of the box.
fn rule_strokes(ruled: &[surface::Ruled], scale: [f64; 3], floor: bool, alpha: u8, out: &mut Vec<Stroke>) {
    let dark = [WIRE_COLOR[0], WIRE_COLOR[1], WIRE_COLOR[2], alpha];
    for line in ruled {
        if let Some([a, b]) = surface::clip_to_cube(line.ends[0], line.ends[1]) {
            out.push(Stroke { a: fit(a, scale), b: fit(b, scale), half: LEVEL, bias: WIRE_BIAS, color: dark });
        }
        if floor {
            let down = |p: [f64; 3]| [p[0], p[1], -1.0];
            if let Some([a, b]) = surface::clip_to_cube(down(line.ends[0]), down(line.ends[1])) {
                let color = surface::ramp(line.share);
                out.push(Stroke { a: fit(a, scale), b: fit(b, scale), half: THIN, bias: AXIS_BIAS, color });
            }
        }
    }
}

/// Data position of grid point `k` of a grid whose range is set.
fn grid_point(grid: &Grid, k: usize) -> [f64; 3] {
    let (n, side) = (grid.cells.max(1) as f64, grid.cells + 1);
    let part = |lo: f64, hi: f64, c: usize| lo + (hi - lo) * c as f64 / n;
    [part(grid.range[0], grid.range[1], k % side), part(grid.range[2], grid.range[3], k / side), grid.z[k]]
}

/// Evaluates a row that is drawn as it stands.
fn fixed(
    session: &Session,
    tables: &dyn Tables,
    source: &str,
    shape: Shape,
    limits: Limits<'_>,
) -> std::result::Result<(Kind, String), Fault> {
    let quantity =
        session.quantity_within(source, tables, limits).map_err(|error| (Some(error.at), error.message))?;
    let mut at = Vec::new();
    match &quantity {
        Quantity::Scalar(_) => {}
        Quantity::Point(point) => at.push(space(point).map_err(|message| (None, message))?),
        Quantity::List(items) => {
            for item in items.iter() {
                match item {
                    Item::Point(point) => at.push(space(point).map_err(|message| (None, message))?),
                    // A list with numbers in it has no picture.
                    Item::Scalar(_) => {
                        at.clear();
                        break;
                    }
                }
            }
        }
    }
    match (shape, at.len()) {
        (Shape::Plane, 2 | 3) => {
            // Two points are a point and the normal; three span the plane.
            let side = |k: usize| -> [f64; 3] { std::array::from_fn(|c| at[k][c] - at[0][c]) };
            let normal = if at.len() == 2 { at[1] } else { cross(side(1), side(2)) };
            if normal.iter().all(|v| *v == 0.0) {
                return Err((None, "the plane has no normal: the points lie on one line".to_string()));
            }
            Ok((Kind::Plane { at: at[0], normal }, String::new()))
        }
        (Shape::Plane, _) => Err((None, "plane takes a point and a normal, or three points of space".to_string())),
        (Shape::Marks, 0) => Err((None, NOTHING.to_string())),
        (Shape::Marks, _) | (Shape::Segment | Shape::Vector, 2) => Ok((Kind::Points { at, shape }, String::new())),
        (Shape::Vector, 1) => {
            at.insert(0, [0.0; 3]);
            Ok((Kind::Points { at, shape }, String::new()))
        }
        (Shape::Segment, _) => Err((None, "segment takes two points of space".to_string())),
        (Shape::Vector, _) => Err((None, "vector takes one or two points of space".to_string())),
    }
}

/// A position of the cube put on the edges of the box, whose half edges
/// `scale` holds.
fn fit(p: [f64; 3], scale: [f64; 3]) -> [f64; 3] {
    [p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]]
}

/// Appends the pieces of a chain of data positions, each cut at the faces
/// of the box. `boxed` states a data position in the cube and `scale` holds
/// the half edges of the box. A piece with an end that has no position is
/// left out. A piece whose first end `paint` has a value for takes its
/// colour from there.
fn chain(
    at: &[[f64; 3]],
    boxed: &dyn Fn(&[f64; 3]) -> [f64; 3],
    scale: [f64; 3],
    color: [u8; 4],
    paint: Option<&Paint>,
    out: &mut Vec<Stroke>,
) {
    for (k, pair) in at.windows(2).enumerate() {
        if let Some([a, b]) = surface::clip_to_cube(boxed(&pair[0]), boxed(&pair[1])) {
            let color = painted(paint, k, color);
            out.push(Stroke { a: fit(a, scale), b: fit(b, scale), half: BOLD, bias: AXIS_BIAS, color });
        }
    }
}

/// Colour of place `k` of a painted row with the opacity of `own`, or `own`
/// where the row is not painted or the place has no value.
fn painted(paint: Option<&Paint>, k: usize, own: [u8; 4]) -> [u8; 4] {
    match paint.and_then(|paint| paint.color(k)) {
        Some(c) => [c[0] as u8, c[1] as u8, c[2] as u8, own[3]],
        None => own,
    }
}

/// Appends the four barbs of an arrow from `a` to `tip`, both in box
/// coordinates. They stand in two planes through the shaft, so the head
/// shows from every side.
fn barbs(a: [f64; 3], tip: [f64; 3], color: [u8; 4], out: &mut Vec<Stroke>) {
    let d: [f64; 3] = std::array::from_fn(|k| tip[k] - a[k]);
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if !(length > 1.0e-9) {
        return;
    }
    let u = d.map(|v| v / length);
    let cross = |p: [f64; 3], q: [f64; 3]| {
        [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]]
    };
    // A direction that is not along the shaft.
    let other = if u[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let side = cross(u, other);
    let norm = (side[0] * side[0] + side[1] * side[1] + side[2] * side[2]).sqrt();
    let side = side.map(|v| v / norm);
    let up = cross(u, side);
    let size = HEAD.min(length * 0.5);
    for (w, sign) in [(side, 1.0), (side, -1.0), (up, 1.0), (up, -1.0)] {
        let b: [f64; 3] = std::array::from_fn(|k| tip[k] - u[k] * size + w[k] * sign * size * 0.35);
        out.push(Stroke { a: tip, b, half: BOLD, bias: AXIS_BIAS, color });
    }
}

impl Scene {
    /// Reads the settings of the box and the rows stored in the settings. A
    /// settings file without a scene starts with one surface.
    pub fn new(ini: &Ini) -> Scene {
        let mut scene = Scene {
            rows: Vec::new(),
            next_id: 1,
            focus: None,
            history: History::new(),
            dragged: None,
            wanted: None,
            panel: ini.get_f32_clamped(SECTION, "panel_width", 320.0, PANEL_RANGE.0, PANEL_RANGE.1),
            range_text: std::array::from_fn(|k| ini.get_string(SECTION, RANGE_KEYS[k], RANGE_DEFAULTS[k])),
            auto_z: ini.get_bool(SECTION, "auto_z", true),
            resolution: ini.get_u32_clamped(SECTION, "resolution", 96, 16, 192),
            wire: ini.get_bool(SECTION, "mesh_lines", true),
            levels: ini.get_bool(SECTION, "level_lines", false),
            floor: ini.get_bool(SECTION, "floor_lines", false),
            cuts: ini.get_bool(SECTION, "intersections", true),
            equal: ini.get_bool(SECTION, "equal_axes", false),
            ortho: ini.get_bool(SECTION, "orthographic", false),
            camera: Camera::new(),
            dirty: true,
            slice: SLICE,
            pool: Arc::new(Pool::new(0)),
            remesh: true,
            revision: 0,
            angles: Angles::Radians,
            bounds: [-1.0, 1.0, -1.0, 1.0, -1.0, 1.0],
            range: [-1.0, 1.0, -1.0, 1.0, -1.0, 1.0],
            scale: [1.0; 3],
            problem: String::new(),
            mesh: Vec::new(),
            mesh_opaque: 0,
            mesh_generation: 0,
            strokes: Vec::new(),
            dots: Vec::new(),
            lines: Vec::new(),
            lines_opaque: 0,
            labels: Vec::new(),
            probe: None,
            probe_key: None,
            matrix: [0.0; 16],
            clear: [0.0, 0.0, 0.0, 1.0],
            gpu: None,
            gpu_error: None,
            texture: None,
            ready: false,
        };
        for n in 1.. {
            let section = format!("{}.{}", SECTION, n);
            if !ini.has_section(&section) {
                break;
            }
            let at = scene.rows.len();
            scene.insert_row(at, ini.get_string(&section, "text", ""));
            let row = &mut scene.rows[at];
            row.visible = ini.get_bool(&section, "visible", true);
            row.alt = ini.get_bool(&section, "alt", false);
            row.opacity = ini.get_u32_clamped(&section, "opacity", 100, 5, 100);
            row.painted = ini.get_bool(&section, "painted", false);
            row.paint = ini.get_string(&section, "paint", "");
            row.range = [ini.get_string(&section, "from", ""), ini.get_string(&section, "to", "")];
            row.range2 = [ini.get_string(&section, "from2", ""), ini.get_string(&section, "to2", "")];
            let color = ini.get_string(&section, "color", "");
            if let Ok(rgb) = u32::from_str_radix(color.trim_start_matches('#'), 16) {
                row.color = Color::hex(rgb & 0xFF_FFFF);
            }
        }
        if scene.rows.is_empty() {
            let fresh = !ini.has_section(SECTION);
            scene.insert_row(0, if fresh { "sin(x) cos(y)".to_string() } else { String::new() });
            scene.rows[0].alt = fresh;
        }
        scene
    }

    /// Writes the settings of the box and the rows that hold text.
    pub fn store(&self, ini: &mut Ini) {
        ini.set_f32(SECTION, "panel_width", self.panel);
        for (key, text) in RANGE_KEYS.iter().zip(&self.range_text) {
            ini.set_string(SECTION, key, text.trim());
        }
        ini.set_bool(SECTION, "auto_z", self.auto_z);
        ini.set_u32(SECTION, "resolution", self.resolution);
        ini.set_bool(SECTION, "mesh_lines", self.wire);
        ini.set_bool(SECTION, "level_lines", self.levels);
        ini.set_bool(SECTION, "floor_lines", self.floor);
        ini.set_bool(SECTION, "intersections", self.cuts);
        ini.set_bool(SECTION, "equal_axes", self.equal);
        ini.set_bool(SECTION, "orthographic", self.ortho);

        ini.remove_sections_with_prefix("scene.");
        let kept = self.rows.iter().filter(|row| !row.text.trim().is_empty());
        for (n, row) in kept.enumerate() {
            let section = format!("{}.{}", SECTION, n + 1);
            let [r, g, b, _] = row.color.0;
            ini.set_string(&section, "text", row.text.trim());
            ini.set_string(&section, "color", &format!("#{:02X}{:02X}{:02X}", r, g, b));
            ini.set_bool(&section, "visible", row.visible);
            ini.set_bool(&section, "alt", row.alt);
            ini.set_u32(&section, "opacity", row.opacity);
            ini.set_bool(&section, "painted", row.painted);
            ini.set_string(&section, "paint", row.paint.trim());
            ini.set_string(&section, "from", row.range[0].trim());
            ini.set_string(&section, "to", row.range[1].trim());
            ini.set_string(&section, "from2", row.range2[0].trim());
            ini.set_string(&section, "to2", row.range2[1].trim());
        }
    }

    /// True when the frame was prepared and the scene may be handed to the
    /// renderer as its layer.
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// States the time a frame waits for the rows that are being evaluated.
    pub fn set_slice(&mut self, slice: Duration) {
        self.slice = slice;
    }

    /// States the pool the rows are evaluated on. What a row is evaluated
    /// to does not depend on the number of its threads. Rows that are being
    /// evaluated on the pool before are finished there.
    pub fn set_pool(&mut self, pool: &Arc<Pool>) {
        if !Arc::ptr_eq(&self.pool, pool) {
            self.pool = Arc::clone(pool);
        }
    }

    /// True while a row is still being evaluated.
    pub fn busy(&self) -> bool {
        self.rows.iter().any(|row| row.task.is_some())
    }

    fn insert_row(&mut self, at: usize, text: String) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.rows.insert(at.min(self.rows.len()), Row::new(id, text));
        self.dirty = true;
        id
    }

    /// Records the list as it stands as a step of the history. Called
    /// before an action on the list is applied.
    fn record(&mut self) {
        let before = self.rows.iter().map(Saved::of).collect();
        self.history.record(before);
    }

    /// Takes the newest action on the list back.
    fn undo(&mut self) {
        let current = self.rows.iter().map(Saved::of).collect();
        if let Some(step) = self.history.undo(current) {
            self.restore(step);
        }
    }

    /// Repeats the action that was taken back last.
    fn redo(&mut self) {
        let current = self.rows.iter().map(Saved::of).collect();
        if let Some(step) = self.history.redo(current) {
            self.restore(step);
        }
    }

    /// Puts the list in the order of a step, with the colour, the
    /// visibility, the look and the opacity the step states. A row that is
    /// still in the list keeps its text, its range and what it was
    /// evaluated to. One that was removed since comes back with the text
    /// and the range of the step and has the rows evaluated again; one the
    /// step does not hold leaves the list.
    fn restore(&mut self, step: Vec<Saved>) {
        let mut present = std::mem::take(&mut self.rows);
        for saved in step {
            let mut row = match present.iter().position(|row| row.id == saved.id) {
                Some(at) => present.swap_remove(at),
                None => {
                    self.dirty = true;
                    let mut row = Row::new(saved.id, saved.text);
                    (row.range, row.range2) = (saved.range, saved.range2);
                    row.paint = saved.paint;
                    row
                }
            };
            (row.color, row.visible, row.alt, row.opacity) = (saved.color, saved.visible, saved.alt, saved.opacity);
            // The colours of a painted row belong to its evaluation.
            self.dirty |= row.painted != saved.painted;
            row.painted = saved.painted;
            self.rows.push(row);
        }
        self.dragged = None;
        self.remesh = true;
    }

    /// Applies the undo and redo chords to the list: control Z steps back,
    /// control Y and control shift Z forward again. `modal` tells that the
    /// panel of the box is open, which keeps the list as it is, and `typed`
    /// that a text of the list changed in this frame.
    fn shortcuts(&mut self, frame: &Frame<'_>, modal: bool, typed: bool) {
        let (press, redo) = match (frame.ui.chord(KEY_Z), frame.ui.chord(KEY_Y)) {
            (Some(press), _) => (press, press.mods.shift),
            (None, Some(press)) => (press, true),
            (None, None) => return,
        };
        // An editable line in focus has the chord first; the press reaches
        // the list when the line made nothing of it.
        let reaches = !frame.ui.wants_keyboard() || (!typed && !press.repeat);
        if modal || !reaches {
            return;
        }
        if redo {
            self.redo();
        } else {
            self.undo();
        }
    }

    /// Declares the view, filling the container it is called in: the list
    /// panel, a handle that sets its width, and the picture. `revision`
    /// changes whenever the session or the data sets may have changed.
    /// Returns true when the button of the unit of angles was pressed; the
    /// unit belongs to the session, which the caller changes.
    pub fn build(&mut self, frame: &mut Frame<'_>, session: &Session, tables: &dyn Tables, revision: u64, params: &mut Graph) -> bool {
        self.angles = session.angles();
        frame.ui.set_panel_width(self.panel);
        let margin = frame.ui.m(frame.ui.theme.panel_margin);
        let gap = frame.ui.m(frame.ui.theme.gap);
        let h = frame.ui.m(frame.ui.theme.row_height);
        let width = frame.ui.m(self.panel);
        let (panel, border) = (frame.ui.theme.panel, frame.ui.theme.border);

        frame.begin(Style::row().grow(1.0).shrink(1.0));
        frame.begin_frame(Style::column().width_px(width).padding(margin).gap(gap), panel, border);
        frame.ui.begin_scope("scene");

        frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
        if frame.icon_button("add", Icon::Add) {
            self.record();
            let at = self.rows.len();
            self.focus = Some(self.insert_row(at, String::new()));
        }
        let settings = self.settings(frame);
        let flipped = frame.button(if self.angles == Angles::Degrees { "deg" } else { "rad" });
        frame.spacer(1.0);
        if frame.button("Reset view") {
            self.camera = Camera::new();
        }
        frame.end();

        frame.begin_scroll("rows", Style::column().grow(1.0).shrink(1.0).gap(gap));
        // The sliders of the names the graph sets stand above the rows. A
        // slider waits while a row is still evaluated for the value before.
        let busy = self.busy();
        let mut slid = params.sliders(frame, busy);
        let typed = self.list(frame);
        frame.end_scroll();
        self.shortcuts(frame, settings, typed);
        if let Some(name) = self.wanted.take() {
            params.add_slider(&name);
            slid = true;
        }
        // The graph runs its rows at the start of the next frame.
        if slid {
            frame.ui.request_frame();
        }
        frame.ui.end_scope();
        frame.end();

        let moved = frame.splitter("scene.split", true);
        if moved != 0.0 {
            let width = self.panel + moved / frame.ui.scale().max(0.1);
            self.panel = width.clamp(PANEL_RANGE.0, PANEL_RANGE.1);
        }

        // An edit of this frame is taken up at once. The rows are evaluated
        // on the threads of the pool, and the frame waits a share of its
        // time for them, so a row that is cheap shows in the picture of
        // this one.
        if self.dirty || self.revision != revision {
            self.begin(session, revision);
            // A change of the session alone shows once a row that reads it
            // is finished.
            self.remesh |= self.dirty;
            (self.dirty, self.revision) = (false, revision);
        }
        if self.advance(session, tables, Some(Instant::now() + self.slice)) {
            frame.ui.request_frame();
        }
        if std::mem::take(&mut self.remesh) {
            self.assemble();
        }

        frame.custom(VIEW, Style::row().grow(1.0).shrink(1.0));
        frame.end();
        self.navigate(frame);
        flipped
    }

    /// Declares the button of the box settings and, while it is open, the
    /// panel that floats under it: the limits, the sampling grid and the
    /// mesh lines. Returns true while the panel is open.
    fn settings(&mut self, frame: &mut Frame<'_>) -> bool {
        let pad = frame.ui.m(frame.ui.theme.group_padding);
        let gap = frame.ui.m(frame.ui.theme.gap);
        let panel = Style::column().width_px(frame.ui.m(SETTINGS_WIDTH)).padding(pad).gap(gap);
        let open = frame.begin_popover("Box", panel);
        if open {
            let mut changed = false;
            for k in 0..4 {
                changed |= frame.text_edit(RANGE_NAMES[k], &mut self.range_text[k]);
            }
            changed |= frame.toggle("Auto Z range", &mut self.auto_z);
            frame.begin_disabled(self.auto_z);
            for k in 4..6 {
                changed |= frame.text_edit(RANGE_NAMES[k], &mut self.range_text[k]);
            }
            frame.end_disabled();
            changed |= frame.slider_u32("Resolution", &mut self.resolution, 16, 192, "");
            changed |= frame.toggle("Mesh lines", &mut self.wire);
            // Level lines are put together from what the rows were
            // evaluated to.
            if frame.toggle("Level lines", &mut self.levels) {
                self.remesh = true;
            }
            frame.begin_disabled(!self.levels);
            if frame.toggle("On the floor", &mut self.floor) {
                self.remesh = true;
            }
            frame.end_disabled();
            if frame.toggle("Intersections", &mut self.cuts) {
                self.remesh = true;
            }
            // The rows keep what they were evaluated to; the box alone
            // takes another shape.
            if frame.toggle("Equal axes", &mut self.equal) {
                self.remesh = true;
            }
            // The lines of the frame are projected anew on every frame, so
            // neither the projection nor a view needs anything put together.
            frame.toggle("Orthographic", &mut self.ortho);
            frame.begin_labelled("View");
            for (name, view) in [("Top", Standard::Top), ("Front", Standard::Front), ("Side", Standard::Side)] {
                if frame.button(name) {
                    self.camera.look(view);
                }
            }
            frame.spacer(1.0);
            frame.end();
            self.dirty |= changed;
            if let Some(error) = &self.gpu_error {
                frame.hint(error);
            }
            frame.hint("Limits are expressions, such as 2 pi.");
            frame.hint("Level lines follow the height of a surface, or the colour of a painted one.");
            frame.hint("Intersections mark where a plane passes a surface and where two surfaces z = f(x, y) meet.");
            frame.hint("Auto Z covers the heights of the shown rows together. Without equal axes every axis fills the cube.");
            frame.hint("With equal axes a unit is as long along x, y and z, and the box is as flat as its limits.");
            frame.hint("Drag with the left button to turn, with the right one to move; the wheel zooms.");
            frame.hint("Top, Front and Side look along an axis. An orthographic picture keeps parallel lines parallel.");
            frame.hint("The pointer reads the place on the surface under it.");
        }
        frame.end_popover();
        open
    }

    /// Declares the rows: a handle, the colour, the visibility, the text,
    /// the look where the kind has two, the opacity of a row that draws
    /// something and a button that removes the row. Under them stand the
    /// limits of t, for a curve, and the note of the row.
    ///
    /// An action on the list is applied behind the rows, after the list as
    /// it stood was recorded as a step of the history. Returns true when a
    /// text of the list changed in this frame.
    fn list(&mut self, frame: &mut Frame<'_>) -> bool {
        let h = frame.ui.m(frame.ui.theme.row_height);
        let gap = frame.ui.m(frame.ui.theme.gap);
        let dim = frame.ui.theme.text_dim;
        let line = frame.fonts.line_height(FontId::Mono, frame.ui.font_px());
        let indent = frame.ui.m(14.0);
        let fill = Style::row().grow(1.0).shrink(1.0).height_px(line);
        let angles = self.angles;
        let focus = self.focus.take();
        // Rows with a range or a note are higher than the others; a handle
        // is told how high every row is.
        let extents: Vec<f32> = self.rows.iter().map(|row| row.extent(h, line, gap)).collect();
        let (mut moved, mut removed, mut added) = (None, None, None);
        let (mut recolored, mut toggled, mut relooked, mut faded) = (None, None, None, None);
        let (mut edited, mut restyled) = (false, false);
        let mut wanted: Option<String> = None;

        if !self.problem.is_empty() {
            frame.begin(Style::row().height_px(line));
            frame.label_mono(&self.problem, ERROR_TEXT, TextAlign::Left, fill);
            frame.end();
        }

        for (index, row) in self.rows.iter_mut().enumerate() {
            frame.ui.begin_scope(&format!("row{}", row.id));
            frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
            if let Some(to) = frame.grip("grip", index, &extents) {
                moved = Some((index, to));
            }
            // The sample works on a copy: the row changes behind the loop.
            let mut color = row.color;
            if frame.swatch("color", &mut color, &PALETTE) {
                recolored = Some((index, color));
            }
            if frame.icon_button("show", if row.visible { Icon::Eye } else { Icon::EyeOff }) {
                toggled = Some(index);
            }
            if focus == Some(row.id) {
                frame.focus_text("text");
            }
            let field = Style::row().grow(1.0).shrink(1.0).min_w(frame.ui.m(48.0)).height_px(h);
            let (changed, submitted) = frame.text_line("text", &mut row.text, "", field);
            edited |= changed;
            if submitted {
                added = Some(index + 1);
            }
            if let Some(look) = row.look() {
                if frame.button_flat(look) {
                    relooked = Some(index);
                }
            }
            if !matches!(row.kind, Kind::Plain) && frame.button_flat(&format!("{}%", row.opacity)) {
                faded = Some(index);
            }
            if frame.icon_button("remove", Icon::Close) {
                removed = Some(index);
            }
            frame.end();

            // An empty limit shows the default it stands for.
            if row.ranged {
                let Row { params, range, range2, .. } = &mut *row;
                let fields = [(params[0], range, ["from", "to"]), (params[1], range2, ["from2", "to2"])];
                for (name, stated, ids) in fields {
                    if name.is_empty() {
                        continue;
                    }
                    let defaults = param_span(name, angles);
                    frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
                    frame.strut(indent);
                    frame.label_dim(name);
                    let limit = Style::row().grow(1.0).shrink(1.0).min_w(frame.ui.m(32.0)).height_px(h);
                    edited |= frame.text_line(ids[0], &mut stated[0], defaults[0], limit).0;
                    frame.label_dim("to");
                    edited |= frame.text_line(ids[1], &mut stated[1], defaults[1], limit).0;
                    frame.end();
                }
            }

            // A name the row reads and nothing sets can be given a slider.
            // The scope keeps the names apart from the widgets of the row.
            if !row.missing.is_empty() {
                frame.ui.begin_scope("offer");
                frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
                frame.strut(indent);
                frame.label_dim("add slider");
                for name in row.missing.iter().take(3) {
                    if frame.button_flat(name) {
                        wanted = Some(name.clone());
                    }
                }
                frame.end();
                frame.ui.end_scope();
            }

            // A painted row states what it is coloured by.
            if row.paints() {
                frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
                frame.strut(indent);
                frame.label_dim("colour");
                let field = Style::row().grow(1.0).shrink(1.0).min_w(frame.ui.m(32.0)).height_px(h);
                // The look button takes its identity from its caption, which
                // reads "paint" here; the field must not share it.
                edited |= frame.text_line("paint.expr", &mut row.paint, "x y, or hue(atan2(y, x))", field).0;
                frame.end();
            }

            if !row.note.is_empty() {
                let color = if row.failed { ERROR_TEXT } else { dim };
                frame.begin(Style::row().height_px(line));
                frame.strut(indent);
                frame.label_mono(&row.note, color, TextAlign::Left, fill);
                frame.end();
            }
            frame.ui.end_scope();
        }

        if wanted.is_some() {
            self.wanted = wanted;
        }

        // A drag is one step however many rows it passes: its first move
        // records the list, the later ones do not.
        if !frame.ui.pointer_held() {
            self.dragged = None;
        }
        let grabbed = moved.map(|(from, _)| self.rows[from].id);
        let begun = grabbed.is_some() && grabbed != self.dragged;
        let acted = recolored.is_some() || toggled.is_some() || relooked.is_some() || faded.is_some();
        if begun || acted || removed.is_some() || added.is_some() {
            self.record();
        }

        if let Some((index, color)) = recolored {
            self.rows[index].color = color;
        }
        if let Some(index) = toggled {
            self.rows[index].visible ^= true;
        }
        if let Some(index) = relooked {
            self.dirty |= self.rows[index].next_look();
        }
        if let Some(index) = faded {
            let row = &mut self.rows[index];
            row.opacity = next_opacity(row.opacity);
        }
        restyled |= acted;
        if let Some((from, to)) = moved {
            // The rows keep what they were evaluated to; the order decides
            // what is drawn over what among objects that are not opaque.
            self.dragged = grabbed;
            let row = self.rows.remove(from);
            self.rows.insert(to.min(self.rows.len()), row);
            restyled = true;
        } else if let Some(index) = removed {
            self.rows.remove(index);
            self.dirty = true;
        }
        // Enter opens a row below the one it was pressed in.
        if let Some(index) = added {
            self.focus = Some(self.insert_row(index, String::new()));
        }
        if self.rows.is_empty() {
            self.insert_row(0, String::new());
        }
        self.dirty |= edited;
        self.remesh |= restyled;

        // A list without a text says what it takes.
        if self.rows.iter().all(|row| row.text.trim().is_empty()) {
            frame.hint("A row is a surface, a curve or points: z = sin(x) cos(y), (cos(t), sin(t), t / 5), (1, 2, 3).");
            frame.hint("segment(P, Q) joins two points; vector(P, Q) draws an arrow.");
            frame.hint("A surface over u and v gives a point: (cos(u), sin(u), v). plane(P, N) is a plane with a normal.");
            frame.hint("z = r^2 is a height over r and theta; r = 1 + 0 phi is a sphere over theta and phi.");
            frame.hint("An equation between x, y and z is the surface where its sides are equal: x^2 + y^2 + z^2 = 4.");
            frame.hint("(col(d, 1), col(d, 2), col(d, 3)) shows three columns of the data set d.");
            frame.hint("Names are set in the console or on the Graph tab; the sliders of the graph stand above the rows.");
            frame.hint("The look of a surface steps through solid, height and paint: a colour by an expression of x, y and z.");
            frame.hint("The percentage of a row is its opacity. Control Z takes back a change of the list.");
        }
        edited
    }

    /// Applies the gestures of this frame to the camera.
    fn navigate(&mut self, frame: &mut Frame<'_>) {
        let Some(rect) = frame.ui.custom_rect(VIEW) else { return };
        let scale = frame.ui.scale().max(0.1) as f64;
        if let Some((dx, dy)) = frame.ui.custom_pan(VIEW, MouseButton::Left) {
            self.camera.orbit(dx as f64 / scale, dy as f64 / scale);
        }
        if let Some((dx, dy)) = frame.ui.custom_pan(VIEW, MouseButton::Right) {
            self.camera.pan(dx as f64, dy as f64, rect.h as f64);
        }
        if let Some((_, notches)) = frame.ui.custom_wheel(VIEW) {
            self.camera.zoom(notches as f64);
        }
    }

    /// Evaluates the limits of the box and every row in one go.
    #[cfg(test)]
    fn evaluate(&mut self, session: &Session, tables: &dyn Tables) {
        self.begin(session, 0);
        self.advance(session, tables, None);
    }

    /// Evaluates the limits of the box and marks the rows to be evaluated
    /// anew whose fingerprint changed; an evaluation in progress of a row
    /// that is unchanged goes on. With limits that cannot be used the rows
    /// stay as they are and the list says what is wrong. `volatile` is what
    /// `Session::signature` takes.
    fn begin(&mut self, session: &Session, volatile: u64) {
        self.problem.clear();
        // Which ranges stand under a row follows from its text alone, so
        // they are there before the row is evaluated and when it fails.
        for row in &mut self.rows {
            row.missing = missing_names(row, session);
            (row.ranged, row.params) = parameters_of(&row.text, session);
        }
        let mut bounds = [0.0f64; 6];
        for (k, text) in self.range_text.iter().enumerate() {
            if k >= 4 && self.auto_z {
                continue;
            }
            match real_value(session, text) {
                Some(value) => bounds[k] = value,
                None => {
                    self.problem = format!("{} is not a real number without a unit.", RANGE_NAMES[k]);
                    return;
                }
            }
        }
        let ordered = bounds[0] < bounds[1] && bounds[2] < bounds[3];
        if !ordered || (!self.auto_z && !(bounds[4] < bounds[5])) {
            self.problem = "Every minimum of the box has to be below its maximum.".to_string();
            return;
        }
        self.bounds = bounds;
        let wanted = (self.resolution as usize).clamp(MIN_CELLS, 512);
        let auto_z = self.auto_z;
        for row in &mut self.rows {
            let signature = Some(fingerprint(row, session, &bounds, auto_z, wanted, volatile));
            if row.signature != signature {
                row.signature = signature;
                // A task that runs for the row as it was is called off.
                row.task = Some(Pending::Due);
            }
        }
    }

    /// Starts the evaluation of the rows that are due, each as a task on
    /// the pool that owns a snapshot of the session and of the data sets,
    /// and takes over the rows whose task has finished. Tasks that still
    /// run are waited for until the moment `until`; without one, until all
    /// are done. A row that is finished takes its new kind and note and has
    /// the scene put together again. Returns true while a row is left. The
    /// session and the limits of the box have to be those `begin` saw.
    fn advance(&mut self, session: &Session, tables: &dyn Tables, until: Option<Instant>) -> bool {
        let bounds = self.bounds;
        let wanted = (self.resolution as usize).clamp(MIN_CELLS, 512);
        let auto_z = self.auto_z;
        // One snapshot serves every row that is started in this call.
        let mut snapshot: Option<(Arc<Session>, SharedTables)> = None;
        for row in &mut self.rows {
            if !matches!(row.task, Some(Pending::Due)) {
                continue;
            }
            let (frozen, shelf) =
                snapshot.get_or_insert_with(|| (Arc::new(Session::clone(session)), tables.snapshot())).clone();
            let request = Request {
                text: row.text.clone(),
                range: row.range.clone(),
                range2: row.range2.clone(),
                painted: row.painted,
                paint: row.paint.clone(),
                bounds,
                auto_z,
                wanted,
            };
            // The task holds the pool it runs on, whose threads help with
            // the chunks of its samples.
            let pool = Arc::clone(&self.pool);
            let task = self.pool.spawn(move |stop: &Stop| {
                evaluate_row(&request, &frozen, &*shelf, Crew { pool: &*pool, stop })
            });
            row.task = Some(Pending::Running(task));
        }

        let mut left = false;
        for row in &mut self.rows {
            let outcome = match &row.task {
                Some(Pending::Running(task)) => task.wait(until),
                _ => continue,
            };
            match outcome {
                Outcome::Pending => {
                    left = true;
                    continue;
                }
                Outcome::Done(Some(done)) => {
                    (row.kind, row.note, row.colors, row.failed) = (done.kind, done.note, done.colors, done.failed);
                }
                // A task is called off only by dropping it, so a task that
                // is still held and has no result was lost.
                Outcome::Done(None) | Outcome::Lost => {
                    (row.kind, row.note, row.colors, row.failed) = (Kind::Plain, LOST.to_string(), None, true);
                }
            }
            row.task = None;
            self.remesh = true;
        }
        left
    }

    /// Puts the triangles, the lines and the marks of the visible rows
    /// together in box coordinates. The automatic z range covers the
    /// heights of the shown rows.
    fn assemble(&mut self) {
        let (z0, z1) = if self.auto_z {
            let mut heights: Vec<f64> = Vec::new();
            for row in self.rows.iter().filter(|row| row.visible) {
                match &row.kind {
                    Kind::Plain => {}
                    Kind::Surface(grid) => heights.extend_from_slice(&grid.z),
                    Kind::Curve(at) | Kind::Points { at, .. } => heights.extend(at.iter().map(|p| p[2])),
                    Kind::Patch(patch) => heights.extend(patch.at.iter().map(|p| p[2])),
                    Kind::Implicit(shell) => heights.extend(shell.at.iter().map(|p| p[2])),
                    // A plane has no extent of its own; its point is shown.
                    Kind::Plane { at, .. } => heights.push(at[2]),
                }
            }
            surface::auto_range(&heights)
        } else {
            (self.bounds[4], self.bounds[5])
        };
        let limits = self.bounds;
        self.range = [limits[0], limits[1], limits[2], limits[3], z0, z1];
        let range = self.range;
        // Half edges of the box. Stretched, it is the cube. With equal axes
        // an edge is as long as the stretch of data it shows, the longest
        // filling the cube.
        let scale: [f64; 3] = if self.equal {
            let spans: [f64; 3] = std::array::from_fn(|k| range[2 * k + 1] - range[2 * k]);
            let longest = spans[0].max(spans[1]).max(spans[2]);
            spans.map(|span| (span / longest).max(MIN_EDGE))
        } else {
            [1.0; 3]
        };
        self.scale = scale;
        // Place of a data position in the box, when it lies inside: found
        // in the cube and put on the edges of the box. A position that is
        // not a number has none.
        let place = |p: &[f64; 3]| -> Option<[f64; 3]> {
            let b: [f64; 3] =
                std::array::from_fn(|k| -1.0 + 2.0 * (p[k] - range[2 * k]) / (range[2 * k + 1] - range[2 * k]));
            b.iter().all(|v| v.abs() <= 1.0 + 1.0e-9).then(|| [b[0] * scale[0], b[1] * scale[1], b[2] * scale[2]])
        };
        // A data position in the cube, inside it or not.
        let boxed = |p: &[f64; 3]| -> [f64; 3] {
            std::array::from_fn(|k| -1.0 + 2.0 * (p[k] - range[2 * k]) / (range[2 * k + 1] - range[2 * k]))
        };

        // Level lines follow the height of a surface, or what it is painted
        // by. A surface coloured around the hue circle is ruled by its
        // height: across the place the circle closes at, every level of the
        // colour would be passed at once.
        let (ruled_on, floor_on, cuts_on) = (self.levels, self.floor, self.cuts);
        let heights = surface::Levels::within(range[4], range[5]);
        let ruling = |paint: Option<&Paint>| match paint {
            _ if !ruled_on => None,
            Some(paint) if paint.cyclic => Some(heights),
            Some(paint) => Some(surface::Levels::within(paint.low, paint.high)),
            None => Some(heights),
        };
        let Scene { rows, mesh, strokes, dots, wire, .. } = self;
        mesh.clear();
        strokes.clear();
        dots.clear();
        let (mut part, mut wires) = (Vec::new(), Vec::new());
        let mut ruled: Vec<surface::Ruled> = Vec::new();
        // Triangles of the surfaces that are not opaque; they follow the
        // opaque ones in the mesh.
        let mut sheer: Vec<SceneVertex> = Vec::new();
        for row in rows.iter_mut().filter(|row| row.visible) {
            let [r, g, b, _] = row.color.0;
            let alpha = alpha_of(row.opacity);
            let color = [r, g, b, alpha];
            let paint = if row.painted { row.colors.as_ref() } else { None };
            match &mut row.kind {
                Kind::Plain => {}
                Kind::Surface(grid) => {
                    (grid.range, grid.scale) = (range, scale);
                    grid.tint = (!row.alt).then_some([r as f64, g as f64, b as f64]);
                    surface::build_mesh(grid, paint, &mut part);
                    if let Some(levels) = ruling(paint) {
                        surface::level_grid(grid, paint, levels, &mut ruled);
                        rule_strokes(&ruled, scale, floor_on, alpha, strokes);
                    }
                    for vertex in &mut part {
                        vertex.color[3] = alpha;
                    }
                    if alpha == 255 {
                        mesh.extend_from_slice(&part);
                    } else {
                        sheer.extend_from_slice(&part);
                    }
                    if *wire {
                        surface::wire(grid, &mut wires);
                        let lines = wires.iter().map(|[a, b]| Stroke {
                            a: *a,
                            b: *b,
                            half: WIRE,
                            bias: WIRE_BIAS,
                            color: [WIRE_COLOR[0], WIRE_COLOR[1], WIRE_COLOR[2], alpha],
                        });
                        strokes.extend(lines);
                    }
                }
                Kind::Curve(at) => chain(&at[..], &boxed, scale, color, paint, strokes),
                Kind::Patch(patch) => {
                    let tint = (!row.alt).then_some([r as f64, g as f64, b as f64]);
                    surface::build_patch(patch, &boxed, scale, tint, paint, &mut part);
                    if let Some(levels) = ruling(paint) {
                        surface::level_patch(patch, &boxed, paint, levels, &mut ruled);
                        rule_strokes(&ruled, scale, floor_on, alpha, strokes);
                    }
                    deposit(&mut part, alpha, mesh, &mut sheer);
                    if *wire {
                        surface::wire_patch(patch, &boxed, scale, &mut wires);
                        let dark = [WIRE_COLOR[0], WIRE_COLOR[1], WIRE_COLOR[2], alpha];
                        let lines = wires.iter().map(|ends| Stroke {
                            a: ends[0],
                            b: ends[1],
                            half: WIRE,
                            bias: WIRE_BIAS,
                            color: dark,
                        });
                        strokes.extend(lines);
                    }
                }
                Kind::Implicit(shell) => {
                    let tint = (!row.alt).then_some([r as f64, g as f64, b as f64]);
                    let spans: [f64; 3] = std::array::from_fn(|k| range[2 * k + 1] - range[2 * k]);
                    surface::build_shell(shell, &boxed, scale, spans, tint, paint, &mut part);
                    if let Some(levels) = ruling(paint) {
                        surface::level_shell(shell, &boxed, paint, levels, &mut ruled);
                        rule_strokes(&ruled, scale, floor_on, alpha, strokes);
                    }
                    deposit(&mut part, alpha, mesh, &mut sheer);
                }
                Kind::Plane { at, normal } => {
                    // The box stretches every axis on its own, which scales
                    // the normal by the edges of the box.
                    let n: [f64; 3] = std::array::from_fn(|k| normal[k] * (range[2 * k + 1] - range[2 * k]));
                    // The section is found in the cube and put on the edges
                    // of the box; a normal goes by their inverse.
                    let mut corners = surface::plane_section(boxed(&*at), n);
                    for corner in &mut corners {
                        let c = *corner;
                        *corner = [c[0] * scale[0], c[1] * scale[1], c[2] * scale[2]];
                    }
                    let lit = [n[0] / scale[0], n[1] / scale[1], n[2] / scale[2]];
                    surface::fill_polygon(&corners, lit, [r as f64, g as f64, b as f64], &mut part);
                    deposit(&mut part, alpha, mesh, &mut sheer);
                    for k in 0..corners.len() {
                        let (from, to) = (corners[k], corners[(k + 1) % corners.len()]);
                        strokes.push(Stroke { a: from, b: to, half: BOLD, bias: AXIS_BIAS, color });
                    }
                }
                Kind::Points { at, shape } => match *shape {
                    Shape::Marks if !row.alt => {
                        let marks = at.iter().enumerate();
                        dots.extend(marks.filter_map(|(k, p)| place(p).map(|p| (p, painted(paint, k, color)))));
                    }
                    Shape::Marks | Shape::Segment => chain(&at[..], &boxed, scale, color, paint, strokes),
                    // A plane is a kind of its own and holds no points.
                    Shape::Plane => {}
                    Shape::Vector => {
                        chain(&at[..], &boxed, scale, color, paint, strokes);
                        // A vector holds its tail and its tip.
                        if let (Some(a), Some(tip)) = (Some(fit(boxed(&at[0]), scale)), place(&at[1])) {
                            barbs(a, tip, color, strokes);
                        }
                    }
                },
            }
        }
        // Where a plane passes a surface, and where two surfaces over the
        // rectangle of the box pass each other, a line is drawn. It is the
        // level nought of a difference taken at the grid points or corners
        // of one mesh, so it is as exact as that mesh.
        if cuts_on {
            let zero = surface::Levels::single(0.0);
            let shown: Vec<&Row> = rows.iter().filter(|row| row.visible).collect();
            let field = |values: Vec<f64>| Paint { values, low: -1.0, high: 1.0, cyclic: false };
            let mut cut = |ruled: &[surface::Ruled]| {
                for line in ruled {
                    if let Some([a, b]) = surface::clip_to_cube(line.ends[0], line.ends[1]) {
                        let (a, b) = (fit(a, scale), fit(b, scale));
                        strokes.push(Stroke { a, b, half: BOLD, bias: WIRE_BIAS, color: CUT_COLOR });
                    }
                }
            };
            for (n, row) in shown.iter().enumerate() {
                match &row.kind {
                    Kind::Plane { at, normal } => {
                        // Distance of a data position from the plane, times
                        // the length of the normal.
                        let side = |p: &[f64; 3]| (0..3).map(|k| normal[k] * (p[k] - at[k])).sum::<f64>();
                        for other in &shown {
                            match &other.kind {
                                Kind::Surface(grid) => {
                                    let paint = field((0..grid.z.len()).map(|k| side(&grid_point(grid, k))).collect());
                                    surface::level_grid(grid, Some(&paint), zero, &mut ruled);
                                }
                                Kind::Patch(patch) => {
                                    let paint = field(patch.at.iter().map(|p| side(p)).collect());
                                    surface::level_patch(patch, &boxed, Some(&paint), zero, &mut ruled);
                                }
                                Kind::Implicit(shell) => {
                                    let paint = field(shell.at.iter().map(|p| side(p)).collect());
                                    surface::level_shell(shell, &boxed, Some(&paint), zero, &mut ruled);
                                }
                                _ => continue,
                            }
                            cut(&ruled);
                        }
                    }
                    Kind::Surface(grid) => {
                        // Two grids over one rectangle share their points.
                        for other in &shown[n + 1..] {
                            let Kind::Surface(under) = &other.kind else { continue };
                            if under.z.len() != grid.z.len() {
                                continue;
                            }
                            let paint = field(grid.z.iter().zip(&under.z).map(|(a, b)| a - b).collect());
                            surface::level_grid(grid, Some(&paint), zero, &mut ruled);
                            cut(&ruled);
                        }
                    }
                    _ => {}
                }
            }
        }
        self.mesh_opaque = self.mesh.len();
        self.mesh.append(&mut sheer);
        self.mesh_generation += 1;
    }

    /// Prepares the frame that is about to be recorded: sizes the target to
    /// the area the last layout reserved and builds the lines and labels for
    /// the camera as it stands. Called after the layout pass and before the
    /// draw lists are filled.
    pub fn prepare(&mut self, ui: &Ui, renderer: &mut Renderer) {
        self.ready = false;
        let Some(rect) = ui.custom_rect(VIEW) else { return };
        if rect.w < 48.0 || rect.h < 48.0 || self.gpu_error.is_some() {
            return;
        }
        if let Err(error) = self.ensure_target(renderer, rect) {
            crate::log_error!("scene", "{}", error);
            self.gpu_error = Some(error.to_string());
            return;
        }
        let Some(extent) = self.gpu.as_ref().and_then(|gpu| gpu.extent()) else { return };

        let size = (extent.width as f64, extent.height as f64);
        let matrix = self.camera.projection(size.0 / size.1, self.ortho);
        self.matrix = camera::column_major(&matrix);
        let background = ui.theme.data_background.0;
        self.clear = [
            background[0] as f32 / 255.0,
            background[1] as f32 / 255.0,
            background[2] as f32 / 255.0,
            1.0,
        ];
        // Texels of the target per logical pixel.
        let px = size.0 / rect.w as f64 * ui.scale() as f64;
        self.build_lines(ui, &matrix, size, px, rect);
        self.read_probe(ui, rect, size.0 / size.1);
        self.ready = true;
    }

    /// Reads the surface under the pointer for the camera as it stands;
    /// `aspect` is the one the matrix of the frame was made with. A reading
    /// that still stands is kept, so a pointer at rest costs nothing. Every
    /// triangle of the meshes is tried, which takes a few milliseconds for
    /// several fine surfaces.
    fn read_probe(&mut self, ui: &Ui, rect: Rect, aspect: f64) {
        let pointer = if ui.pointer_held() { None } else { ui.custom_hover(VIEW) };
        let Some((fx, fy)) = pointer else {
            (self.probe, self.probe_key) = (None, None);
            return;
        };
        let key = (fx, fy, self.mesh_generation, self.matrix);
        if self.probe_key == Some(key) {
            return;
        }
        self.probe_key = Some(key);
        let (nx, ny) = (fx as f64 * 2.0 - 1.0, fy as f64 * 2.0 - 1.0);
        let (origin, direction, least) = self.camera.ray(nx, ny, aspect, self.ortho);
        let (range, scale) = (self.range, self.scale);
        self.probe = surface::pick(&self.mesh, origin, direction, least).map(|hit| {
            // From the box to the cube and on to data. A coordinate is put
            // on a millionth of the stretch its axis shows, which the mesh
            // does not resolve anyway and which keeps residue off a nought.
            let data: [f64; 3] = std::array::from_fn(|k| {
                let span = range[2 * k + 1] - range[2 * k];
                let value = range[2 * k] + (hit[k] / scale[k] + 1.0) * 0.5 * span;
                let step = span * 1.0e-6;
                if step > 0.0 && step.is_finite() { (value / step).round() * step } else { value }
            });
            let text = format!("({}, {}, {})", number(data[0], 5), number(data[1], 5), number(data[2], 5));
            ((rect.x + fx * rect.w, rect.y + fy * rect.h), text)
        });
    }

    /// Creates the device objects on first use and rebuilds the target when
    /// the area changed size.
    fn ensure_target(&mut self, renderer: &mut Renderer, rect: Rect) -> Result<()> {
        if self.gpu.is_none() {
            self.gpu = Some(SceneGpu::new(renderer.device(), renderer.frame_slots())?);
        }
        let Some(gpu) = self.gpu.as_mut() else { return Ok(()) };

        let (w, h) = (rect.w.round().max(1.0) as u32, rect.h.round().max(1.0) as u32);
        let factor = if w.max(h) * SUPERSAMPLE <= MAX_TARGET { SUPERSAMPLE } else { 1 };
        let extent = VkExtent2D { width: w * factor, height: h * factor };
        if gpu.extent() == Some(extent) {
            return Ok(());
        }

        // A frame in flight may still sample the old image and name the old
        // view through the descriptor that is about to be rewritten.
        renderer.device().wait_idle()?;
        let view = gpu.resize(renderer.device(), extent)?;
        match self.texture {
            Some(texture) => renderer.rebind_texture_view(texture, view, false)?,
            None => self.texture = Some(renderer.register_texture_view(view, false)?),
        }
        Ok(())
    }

    /// Fills the line quads and the labels of one frame. `size` is the target
    /// in texels and `px` the number of texels per logical pixel.
    fn build_lines(&mut self, ui: &Ui, m: &Matrix, size: (f64, f64), px: f64, rect: Rect) {
        self.lines.clear();
        self.labels.clear();
        let t = &ui.theme;
        let opaque = |c: Color| [c.0[0], c.0[1], c.0[2], 255];
        let (frame_color, grid_color) = (opaque(t.border_strong), opaque(t.grid_major));
        let range = self.range;

        // Signs of the quadrant the eye stands in. Tick labels go to the two
        // floor edges on that side, and the z grids to the two walls behind.
        let eye = self.camera.eye();
        let sx = if eye[0] >= 0.0 { 1.0 } else { -1.0 };
        let sy = if eye[1] >= 0.0 { 1.0 } else { -1.0 };

        // The frame is laid out in the cube and put on the edges of the box.
        let h = self.scale;
        let fit = |p: [f64; 3]| [p[0] * h[0], p[1] * h[1], p[2] * h[2]];
        let lines = &mut self.lines;
        let mut line = |a: [f64; 3], b: [f64; 3], half: f64, bias: f64, color: [u8; 4]| {
            push_line(lines, m, fit(a), fit(b), size, half * px, bias, color);
        };

        // The twelve edges of the box.
        for axis in 0..3 {
            for u in [-1.0, 1.0] {
                for v in [-1.0, 1.0] {
                    let (mut a, mut b) = ([0.0; 3], [0.0; 3]);
                    (a[axis], b[axis]) = (-1.0, 1.0);
                    (a[(axis + 1) % 3], b[(axis + 1) % 3]) = (u, u);
                    (a[(axis + 2) % 3], b[(axis + 2) % 3]) = (v, v);
                    line(a, b, THIN, 0.0, frame_color);
                }
            }
        }

        let mut marks: Vec<(f64, String)> = Vec::new();
        ticks(range[0], range[1], &mut marks);
        for (x, text) in marks.drain(..) {
            line([x, -1.0, -1.0], [x, 1.0, -1.0], THIN, 0.0, grid_color);
            place(&mut self.labels, m, rect, [x * h[0], sy * (h[1] + 0.12), -h[2]], text, t.text_dim);
        }
        ticks(range[2], range[3], &mut marks);
        for (y, text) in marks.drain(..) {
            line([-1.0, y, -1.0], [1.0, y, -1.0], THIN, 0.0, grid_color);
            place(&mut self.labels, m, rect, [sx * (h[0] + 0.12), y * h[1], -h[2]], text, t.text_dim);
        }
        ticks(range[4], range[5], &mut marks);
        for (z, text) in marks.drain(..) {
            line([-sx, -1.0, z], [-sx, 1.0, z], THIN, 0.0, grid_color);
            line([-1.0, -sy, z], [1.0, -sy, z], THIN, 0.0, grid_color);
            place(&mut self.labels, m, rect, [sx * (h[0] + 0.1), -sy * (h[1] + 0.1), z * h[2]], text, t.text_dim);
        }

        // Axes through the data origin, or along the lower edges of the box
        // where the origin lies outside.
        let zero = |lo: f64, hi: f64| if lo <= 0.0 && 0.0 <= hi { -1.0 - 2.0 * lo / (hi - lo) } else { -1.0 };
        let o = [zero(range[0], range[1]), zero(range[2], range[3]), zero(range[4], range[5])];
        line([-1.0, o[1], o[2]], [1.0, o[1], o[2]], BOLD, AXIS_BIAS, AXIS_COLORS[0]);
        line([o[0], -1.0, o[2]], [o[0], 1.0, o[2]], BOLD, AXIS_BIAS, AXIS_COLORS[1]);
        line([o[0], o[1], -1.0], [o[0], o[1], 1.0], BOLD, AXIS_BIAS, AXIS_COLORS[2]);

        // The lines and marks of the objects, the opaque ones first: the
        // device draws the others blended, after everything opaque.
        let mut opaque = 0;
        for sheer in [false, true] {
            for stroke in self.strokes.iter().filter(|stroke| (stroke.color[3] < 255) == sheer) {
                push_line(lines, m, stroke.a, stroke.b, size, stroke.half * px, stroke.bias, stroke.color);
            }
            for (at, color) in self.dots.iter().filter(|(_, color)| (color[3] < 255) == sheer) {
                push_dot(lines, m, *at, size, DOT * px, AXIS_BIAS, *color);
            }
            if !sheer {
                opaque = lines.len();
            }
        }
        self.lines_opaque = opaque;

        place(&mut self.labels, m, rect, [0.0, sy * (h[1] + 0.3), -h[2]], "x".to_string(), t.text);
        place(&mut self.labels, m, rect, [sx * (h[0] + 0.3), 0.0, -h[2]], "y".to_string(), t.text);
        place(&mut self.labels, m, rect, [sx * (h[0] + 0.25), -sy * (h[1] + 0.25), 0.0], "z".to_string(), t.text);
    }

    /// Draws the picture and its labels into the area reserved by `build`.
    pub fn draw(&self, ui: &Ui, fonts: &mut FontSystem, list: &mut DrawList) {
        let Some(rect) = ui.custom_rect(VIEW) else { return };
        let (true, Some(texture)) = (self.ready, self.texture) else {
            list.fill_rect(rect, ui.theme.data_background);
            return;
        };
        list.image(rect, texture, [0.0, 0.0], [1.0, 1.0], Color::rgb(255, 255, 255), Mode::Rgba);

        let px = ui.font_px();
        list.push_clip(rect);
        for label in &self.labels {
            let width = fonts.measure(&label.text, FontId::Mono, px);
            let (x, y) = ((label.x - width * 0.5).round(), (label.y + px * 0.35).round());
            fonts.draw_text(list, x, y, &label.text, FontId::Mono, px, label.color);
        }
        // The reading of the pointer: a mark around the place and a plate
        // beside it, on the other side where the area ends.
        if let Some(((x, y), text)) = &self.probe {
            let (x, y, t) = (*x, *y, &ui.theme);
            let (hair, side, pad) = (ui.line(1.0), ui.line(7.0), ui.m(4.0));
            list.stroke_rect(Rect::new((x - side * 0.5).round(), (y - side * 0.5).round(), side, side), hair, t.text);
            let width = fonts.measure(text, FontId::Mono, px) + pad * 2.0;
            let height = fonts.line_height(FontId::Mono, px) + pad;
            let mut left = x + side * 2.0;
            if left + width > rect.right() {
                left = x - side * 2.0 - width;
            }
            let mut top = y - side - height;
            if top < rect.y {
                top = y + side;
            }
            let plate = Rect::new(left.max(rect.x).round(), top.round(), width.round(), height.round());
            list.fill_rect(plate, t.surface_dark.with_alpha(0.9));
            list.stroke_rect(plate, hair, t.border_strong);
            let baseline = fonts.baseline_centered(FontId::Mono, px, plate.y, plate.h);
            fonts.draw_text(list, (plate.x + pad).round(), baseline, text, FontId::Mono, px, t.text);
        }
        list.pop_clip();
    }

    /// Destroys the device objects. Called once, before the renderer is
    /// dropped.
    pub fn destroy(&mut self, renderer: &Renderer) {
        if let Some(mut gpu) = self.gpu.take() {
            let device = renderer.device();
            // A failed wait leaves nothing better to do than to go on.
            let _ = device.wait_idle();
            gpu.destroy(device);
        }
        self.ready = false;
    }
}

impl SceneLayer for Scene {
    fn upload(&mut self, device: &Device, slot: usize) -> Result<()> {
        match self.gpu.as_mut() {
            Some(gpu) => {
                let (mesh, lines) = ((&self.mesh[..], self.mesh_opaque), (&self.lines[..], self.lines_opaque));
                gpu.upload(device, slot, mesh, self.mesh_generation, lines)
            }
            None => Ok(()),
        }
    }

    unsafe fn prepass(&self, device: &Device, command_buffer: VkCommandBuffer, slot: usize) {
        if let Some(gpu) = &self.gpu {
            gpu.record(device, command_buffer, slot, &self.matrix, self.clear);
        }
    }

    /// Nothing is drawn inside the interface pass: the picture reaches it as
    /// a texture of the base draw list.
    unsafe fn draw(&self, _: &Device, _: VkCommandBuffer, _: usize, _: VkExtent2D) {}
}

/// Cells along each side of the sampling grid: as many as were asked for,
/// or fewer when the budget pays for `affordable` samples only.
fn grid_cells(wanted: usize, affordable: usize) -> usize {
    let side = (affordable as f64).sqrt() as usize;
    wanted.min(side.saturating_sub(1)).max(MIN_CELLS)
}

/// Value of a limit: an expression that evaluates to a finite, real,
/// dimensionless number.
fn real_value(session: &Session, text: &str) -> Option<f64> {
    let value = session.value_of(text).ok()?;
    (value.dim.is_none() && value.z.im == 0.0 && value.z.re.is_finite()).then_some(value.z.re)
}

/// Fills `out` with the grid values of a data range as positions along an
/// edge of the box and the text of each.
fn ticks(lo: f64, hi: f64, out: &mut Vec<(f64, String)>) {
    out.clear();
    let step = nice_step(hi - lo, 5);
    let first = (lo / step).ceil();
    let count = (hi / step).floor() - first;
    // Also refuses a range that is not a number.
    if !(0.0..=40.0).contains(&count) {
        return;
    }
    for n in 0..=count as usize {
        let value = (first + n as f64) * step;
        out.push((-1.0 + 2.0 * (value - lo) / (hi - lo), number(value, 4)));
    }
}

/// Adds a label at the pixel a scene point projects to. A point behind the
/// near plane gets none.
fn place(labels: &mut Vec<Label>, m: &Matrix, rect: Rect, p: [f64; 3], text: String, color: Color) {
    let c = camera::transform(m, p);
    if c[2] < 0.0 || c[3] <= 0.0 {
        return;
    }
    let x = rect.x as f64 + (c[0] / c[3] + 1.0) * 0.5 * rect.w as f64;
    let y = rect.y as f64 + (c[1] / c[3] + 1.0) * 0.5 * rect.h as f64;
    labels.push(Label { x: x as f32, y: y as f32, text, color });
}

/// Appends a scene segment as a screen aligned quad of two triangles in
/// normalised device coordinates.
///
/// The segment is cut at the near plane in clip space, projected, and
/// widened by `half` texels to either side of its direction on screen.
/// Normalised depth is affine across the screen for a straight line, so the
/// quad carries the true depth of the segment, moved nearer by `bias`.
#[allow(clippy::too_many_arguments)]
fn push_line(
    out: &mut Vec<SceneVertex>,
    m: &Matrix,
    a: [f64; 3],
    b: [f64; 3],
    size: (f64, f64),
    half: f64,
    bias: f64,
    color: [u8; 4],
) {
    let (mut ca, mut cb) = (camera::transform(m, a), camera::transform(m, b));
    // The near plane is where the clip depth is nought. The clip w is above
    // nought there in either projection, so both ends are safe to divide
    // afterwards.
    if ca[2] < 0.0 && cb[2] < 0.0 {
        return;
    }
    let mix = |p: [f64; 4], q: [f64; 4], t: f64| -> [f64; 4] { std::array::from_fn(|k| p[k] + (q[k] - p[k]) * t) };
    if ca[2] < 0.0 {
        ca = mix(ca, cb, ca[2] / (ca[2] - cb[2]));
    } else if cb[2] < 0.0 {
        cb = mix(cb, ca, cb[2] / (cb[2] - ca[2]));
    }
    if !(ca[3] > 0.0 && cb[3] > 0.0) {
        return;
    }
    let na = [ca[0] / ca[3], ca[1] / ca[3], ca[2] / ca[3] - bias];
    let nb = [cb[0] / cb[3], cb[1] / cb[3], cb[2] / cb[3] - bias];

    // Direction in texels, then the offset to one side back in device units.
    let (dx, dy) = ((nb[0] - na[0]) * size.0 * 0.5, (nb[1] - na[1]) * size.1 * 0.5);
    let length = (dx * dx + dy * dy).sqrt();
    if !(length > 1.0e-6) {
        return;
    }
    let (ox, oy) = (-dy / length * half * 2.0 / size.0, dx / length * half * 2.0 / size.1);
    let corner = |p: [f64; 3], side: f64| SceneVertex {
        pos: [(p[0] + ox * side) as f32, (p[1] + oy * side) as f32, p[2] as f32],
        color,
    };
    let quad = [corner(na, 1.0), corner(nb, 1.0), corner(nb, -1.0), corner(na, -1.0)];
    out.extend_from_slice(&[quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]]);
}

/// Appends a mark at a scene point as a screen aligned square of two
/// triangles, `half` texels to every side, at the depth of the point moved
/// nearer by `bias`. A point behind the near plane gets none.
fn push_dot(
    out: &mut Vec<SceneVertex>,
    m: &Matrix,
    p: [f64; 3],
    size: (f64, f64),
    half: f64,
    bias: f64,
    color: [u8; 4],
) {
    let c = camera::transform(m, p);
    if c[2] < 0.0 || !(c[3] > 0.0) {
        return;
    }
    let n = [c[0] / c[3], c[1] / c[3], c[2] / c[3] - bias];
    let (ox, oy) = (half * 2.0 / size.0, half * 2.0 / size.1);
    let corner = |sx: f64, sy: f64| SceneVertex {
        pos: [(n[0] + ox * sx) as f32, (n[1] + oy * sy) as f32, n[2] as f32],
        color,
    };
    let quad = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
    out.extend_from_slice(&[quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::eval::NoTables;

    #[test]
    fn ticks_span_the_edge_of_the_box() {
        let mut marks = Vec::new();
        ticks(-2.0, 2.0, &mut marks);
        let labels: Vec<&str> = marks.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(labels, ["-2", "-1", "0", "1", "2"]);
        assert_eq!((marks[0].0, marks[4].0), (-1.0, 1.0));
        ticks(1.0, 1.0, &mut marks);
        assert!(marks.len() <= 1);
        ticks(f64::NAN, 1.0, &mut marks);
        assert!(marks.is_empty());
    }

    #[test]
    fn grids_shrink_to_what_the_budget_pays_for() {
        assert_eq!(grid_cells(96, usize::MAX), 96);
        // Thirty one points a side are the most that 968 samples pay for.
        assert_eq!(grid_cells(96, 968), 30);
        assert_eq!(grid_cells(96, 0), MIN_CELLS);
    }

    #[test]
    fn lines_become_two_triangles_and_are_cut_at_the_near_plane() {
        let m = Camera::new().matrix(1.0);
        let mut out = Vec::new();
        push_line(&mut out, &m, [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], (800.0, 800.0), 2.0, 0.0, [255; 4]);
        assert_eq!(out.len(), 6);
        assert!(out.iter().all(|v| v.pos[2] > 0.0 && v.pos[2] < 1.0));

        // Both ends behind the eye: nothing is drawn.
        out.clear();
        let eye = Camera::new().eye();
        let behind = |k: f64| [eye[0] * k, eye[1] * k, eye[2] * k];
        push_line(&mut out, &m, behind(1.5), behind(2.0), (800.0, 800.0), 2.0, 0.0, [255; 4]);
        assert!(out.is_empty());
        // One end behind: the visible part is kept.
        push_line(&mut out, &m, [0.0; 3], behind(2.0), (800.0, 600.0), 2.0, 0.0, [255; 4]);
        assert!(out.len() == 6 || out.is_empty());

        out.clear();
        push_dot(&mut out, &m, [0.0; 3], (800.0, 800.0), 3.0, 0.0, [255; 4]);
        assert_eq!(out.len(), 6);
        push_dot(&mut out, &m, behind(2.0), (800.0, 800.0), 3.0, 0.0, [255; 4]);
        assert_eq!(out.len(), 6);
    }

    #[test]
    fn rows_that_are_not_opaque_follow_the_opaque_ones() {
        assert_eq!((alpha_of(100), alpha_of(50), alpha_of(0)), (255, 128, 0));
        assert_eq!((next_opacity(100), next_opacity(25), next_opacity(60)), (75, 100, 100));

        let session = Session::new();
        let mut scene = Scene::new(&Ini::new());
        scene.rows.clear();
        for line in ["z = x", "z = y", "(1, 1, 1)"] {
            let at = scene.rows.len();
            scene.insert_row(at, line.to_string());
        }
        (scene.resolution, scene.wire) = (16, false);
        scene.evaluate(&session, &NoTables);
        scene.assemble();
        let whole = scene.mesh.len();
        assert_eq!((whole, scene.mesh_opaque), (2 * 16 * 16 * 6, whole));

        scene.rows[0].opacity = 50;
        scene.rows[2].opacity = 25;
        scene.assemble();
        assert_eq!((scene.mesh.len(), scene.mesh_opaque), (whole, whole / 2));
        assert!(scene.mesh[..whole / 2].iter().all(|v| v.color[3] == 255));
        assert!(scene.mesh[whole / 2..].iter().all(|v| v.color[3] == 128));
        assert_eq!(scene.dots[0].1[3], alpha_of(25));
    }

    #[test]
    fn surfaces_over_two_parameters_and_planes_are_read_and_built() {
        let session = Session::new();
        let map = |line: &str| match read(line, &session) {
            Ok(Reading::Patch { map, .. }) => Some(map),
            _ => None,
        };
        assert_eq!(map("(cos(u), sin(u), v)"), Some(Map::Point));
        assert_eq!(map("z = r^2"), Some(Map::Height));
        assert_eq!(map("r = 1"), Some(Map::Radius));
        assert_eq!(map("r = 1 + cos(phi)"), Some(Map::Sphere));
        assert!(read("z = x + r", &session).is_err());
        let plane = read("plane((0, 0, 0), (0, 0, 1))", &session);
        assert!(matches!(plane, Ok(Reading::Fixed { shape: Shape::Plane, .. })));
        assert_eq!(param_span("phi", Angles::Degrees), ["0", "180"]);
        assert_eq!(limits(&session, "z", &[String::new(), "3".to_string()]), Ok((-1.0, 3.0)));

        let mut scene = Scene::new(&Ini::new());
        scene.rows.clear();
        let lines = ["r = 1", "plane((0, 0, 0), (0, 0, 1))", "plane((0, 0, 0), (1, 1, 1))", "plane((0, 0, 0))"];
        for line in lines {
            let at = scene.rows.len();
            scene.insert_row(at, line.to_string());
        }
        (scene.resolution, scene.wire, scene.auto_z) = (16, false, false);
        scene.evaluate(&session, &NoTables);
        scene.assemble();
        assert!(scene.rows[0].ranged && scene.rows[0].params == ["theta", "z"]);
        assert!(!scene.rows[2].failed && scene.rows[3].failed);
        // A cylinder of two triangles a cell, a square of two triangles
        // and a hexagon of four; the outlines of the two planes.
        assert_eq!(scene.mesh.len(), 16 * 16 * 6 + 6 + 12);
        // The lines the planes share with the cylinder are no outlines.
        let outlines = scene.strokes.iter().filter(|stroke| stroke.color != CUT_COLOR).count();
        assert_eq!(outlines, 4 + 6);
        // A row with two parameters is two control rows higher, and says
        // under itself how it was read.
        assert!(scene.rows[0].note.starts_with("radius over theta and z"));
        assert_eq!(scene.rows[0].extent(20.0, 14.0, 4.0), 90.0);
    }

    #[test]
    fn equations_are_surfaces_found_on_a_lattice() {
        let session = Session::new();
        let equation = |line: &str| matches!(read(line, &session), Ok(Reading::Implicit { .. }));
        assert!(equation("x^2 + y^2 + z^2 = 4") && equation("x = 1") && equation("sin(x) = z"));
        assert!(equation("z = z^3 + x") && equation("|x| + |y| + |z| = 2"));
        assert!(!equation("z = x y") && !equation("r = 1") && !equation("f(x) = x") && !equation("a = 2"));
        assert_eq!(lattice_cells(96, usize::MAX), (48, false));
        assert_eq!(lattice_cells(96, 1000), (9, true));

        let mut scene = Scene::new(&Ini::new());
        scene.rows.clear();
        scene.insert_row(0, "x^2 + y^2 + z^2 = 4".to_string());
        scene.insert_row(1, "x^2 + q = z".to_string());
        (scene.resolution, scene.wire) = (32, false);
        scene.evaluate(&session, &NoTables);
        scene.assemble();

        let Kind::Implicit(shell) = &scene.rows[0].kind else { panic!("{}", scene.rows[0].note) };
        assert!(!shell.at.is_empty());
        for p in &shell.at {
            let radius = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            assert!((radius - 2.0).abs() < 0.1, "{:?}", p);
        }
        // The automatic range takes the heights of the surface.
        assert!((scene.range[4] + 2.0).abs() < 0.1 && (scene.range[5] - 2.0).abs() < 0.1, "{:?}", scene.range);
        assert!(!scene.mesh.is_empty() && scene.mesh.len() % 3 == 0);
        // A failure is reported at its place in the row.
        assert!(scene.rows[1].failed && scene.rows[1].note.starts_with("column 7:"), "{}", scene.rows[1].note);
    }

    #[test]
    fn surfaces_are_painted_by_an_expression_and_ruled_with_level_lines() {
        let session = Session::new();
        let mut scene = Scene::new(&Ini::new());
        scene.rows.clear();
        scene.insert_row(0, "z = x".to_string());
        scene.insert_row(1, "(u, v, 0)".to_string());
        (scene.resolution, scene.wire, scene.auto_z) = (16, false, false);
        (scene.rows[0].painted, scene.rows[0].paint) = (true, "x + 0 y".to_string());
        (scene.rows[1].painted, scene.rows[1].paint) = (true, "hue(u)".to_string());
        scene.evaluate(&session, &NoTables);
        scene.assemble();

        // The colour of the grid runs over its stretch of x.
        let colors = scene.rows[0].colors.as_ref().unwrap();
        let pi = std::f64::consts::PI;
        assert_eq!((colors.values.len(), colors.cyclic), (17 * 17, false));
        assert!((colors.low + pi).abs() < 1.0e-9 && (colors.high - pi).abs() < 1.0e-9);
        assert_eq!(scene.rows[0].note, "colour from -3.142 to 3.142");
        assert_eq!(scene.rows[0].look(), Some("paint"));
        // A painted row is one control row higher.
        assert_eq!(scene.rows[0].extent(20.0, 14.0, 4.0), 66.0);
        // An angle is kept as its share of a turn and states no stretch.
        let wheel = scene.rows[1].colors.as_ref().unwrap();
        assert!(wheel.cyclic && wheel.values.iter().all(|v| (0.0..1.0).contains(v)));
        assert!(scene.rows[1].note.is_empty(), "{}", scene.rows[1].note);

        // Lines at whole x lie on the grid inside the box; on the floor
        // every level of the stretch is drawn.
        assert!(scene.strokes.is_empty());
        scene.levels = true;
        scene.assemble();
        let on_surface = scene.strokes.len();
        assert!(on_surface > 0);
        scene.floor = true;
        scene.assemble();
        assert!(scene.strokes.len() > 2 * on_surface, "{} {}", scene.strokes.len(), on_surface);

        // A colour that cannot be evaluated leaves the row its own.
        scene.rows[0].paint = "q".to_string();
        scene.evaluate(&session, &NoTables);
        let row = &mut scene.rows[0];
        assert!(!row.failed && row.colors.is_none() && matches!(row.kind, Kind::Surface(_)));
        assert!(row.note.starts_with("colour: column 1:"), "{}", row.note);

        // The look steps through three; to and from the paint the row is
        // evaluated again.
        assert!(row.next_look() && !row.painted && !row.alt);
        assert!(!row.next_look() && row.alt);
        assert!(row.next_look() && row.painted && !row.alt);
    }

    #[test]
    fn samples_taken_on_several_threads_are_those_of_one() {
        let session = Session::new();
        let build = |threads: usize, sliced: bool| {
            let mut scene = Scene::new(&Ini::new());
            scene.rows.clear();
            for line in ["z = sum(sin(k x) cos(y), k, 1, 3)", "(cos(u), sin(u), v)", "x^2 + y^2 + z^2 = 4"] {
                let at = scene.rows.len();
                scene.insert_row(at, line.to_string());
            }
            (scene.resolution, scene.wire) = (32, false);
            (scene.rows[0].painted, scene.rows[0].paint) = (true, "x y".to_string());
            scene.set_pool(&Arc::new(Pool::new(threads)));
            if sliced {
                // Every turn is over when it begins and only looks whether
                // the rows are finished.
                scene.begin(&session, 0);
                while scene.advance(&session, &NoTables, Some(Instant::now())) {
                    std::thread::yield_now();
                }
            } else {
                scene.evaluate(&session, &NoTables);
            }
            scene.assemble();
            assert!(scene.rows.iter().all(|row| !row.failed));
            scene.mesh.iter().map(|vertex| (vertex.pos, vertex.color)).collect::<Vec<_>>()
        };
        let one = build(1, false);
        assert!(!one.is_empty());
        assert!(build(4, false) == one);
        assert!(build(3, true) == one);
    }

    #[test]
    fn planes_and_surfaces_are_ruled_where_they_pass_each_other() {
        let session = Session::new();
        let mut scene = Scene::new(&Ini::new());
        scene.rows.clear();
        for line in ["z = x - 0.1", "z = 0 x", "plane((0, 1, 0), (0, 1, 0))"] {
            let at = scene.rows.len();
            scene.insert_row(at, line.to_string());
        }
        (scene.resolution, scene.wire) = (16, false);
        scene.evaluate(&session, &NoTables);
        scene.assemble();

        // The two slopes meet at x = 0.1, and the plane y = 1 passes both.
        let pi = std::f64::consts::PI;
        let along = |axis: usize, value: f64| {
            let on = |p: [f64; 3]| (p[axis] * pi - value).abs() < 1.0e-9;
            scene.strokes.iter().filter(|s| s.color == CUT_COLOR && on(s.a) && on(s.b)).count()
        };
        let (meeting, across) = (along(0, 0.1), along(1, 1.0));
        assert!(meeting >= 16 && across >= 32, "{} {}", meeting, across);

        scene.cuts = false;
        scene.assemble();
        assert!(scene.strokes.iter().all(|s| s.color != CUT_COLOR));
    }

    #[test]
    fn rows_name_what_a_slider_could_set_and_chains_are_painted() {
        let mut session = Session::new();
        let mut scene = Scene::new(&Ini::new());
        scene.rows.clear();
        for line in ["z = a x + sin(b)", "(cos(t), sin(t), 0)", "{(0, 0, 0), (1, 0, 0), (2, 0, 0)}"] {
            let at = scene.rows.len();
            scene.insert_row(at, line.to_string());
        }
        (scene.rows[1].painted, scene.rows[1].paint) = (true, "t + 0 x".to_string());
        (scene.rows[2].painted, scene.rows[2].paint) = (true, "x + c".to_string());
        (scene.resolution, scene.wire) = (16, false);
        scene.evaluate(&session, &NoTables);
        assert_eq!(scene.rows[0].missing, ["a", "b"]);
        assert!(scene.rows[1].missing.is_empty());
        assert_eq!(scene.rows[2].missing, ["c"]);

        for line in ["a = 1", "b = 2", "c = 0"] {
            session.run(line).unwrap();
        }
        scene.evaluate(&session, &NoTables);
        scene.assemble();
        assert!(scene.rows.iter().all(|row| row.missing.is_empty() && !row.failed));
        assert_eq!((scene.rows[1].look(), scene.rows[2].look()), (Some("paint"), Some("paint pts")));

        // The curve is coloured along t, from the bottom of the palette.
        let along = scene.rows[1].colors.as_ref().unwrap();
        assert_eq!(along.values.len(), 513);
        assert!(along.low.abs() < 1.0e-9 && (along.high - 2.0 * std::f64::consts::PI).abs() < 1.0e-9);
        assert_eq!(scene.strokes.len(), 512);
        assert_eq!(scene.strokes[0].color, [48, 79, 200, 255]);
        assert_ne!(scene.strokes[511].color, scene.strokes[0].color);

        // The marks are coloured by x, the last one beyond the top.
        assert_eq!(scene.dots.len(), 3);
        assert_eq!((scene.dots[0].1, scene.dots[2].1), ([48, 79, 200, 255], [224, 96, 74, 255]));

        // Marks step through four looks; the paint is evaluated anew.
        let row = &mut scene.rows[2];
        assert!(!row.next_look() && row.look() == Some("paint line"));
        assert!(row.next_look() && row.look() == Some("points"));
    }

    #[test]
    fn equal_axes_give_the_box_the_proportions_of_its_limits() {
        let session = Session::new();
        let mut scene = Scene::new(&Ini::new());
        scene.rows.clear();
        scene.insert_row(0, "(3, 0, 1)".to_string());
        // The limits are -pi to pi along x and y and -1 to 1 along z.
        (scene.auto_z, scene.equal) = (false, true);
        scene.evaluate(&session, &NoTables);
        scene.assemble();
        let pi = std::f64::consts::PI;
        assert_eq!(scene.scale[0], 1.0);
        assert!((scene.scale[2] - 1.0 / pi).abs() < 1.0e-12, "{:?}", scene.scale);
        let at = scene.dots[0].0;
        assert!((at[0] - 3.0 / pi).abs() < 1.0e-12 && (at[2] - 1.0 / pi).abs() < 1.0e-12, "{:?}", at);

        // Stretched, the same point stands at the top of the cube.
        scene.equal = false;
        scene.assemble();
        assert_eq!(scene.scale, [1.0; 3]);
        assert_eq!(scene.dots[0].0[2], 1.0);
    }

    #[test]
    fn rows_are_evaluated_again_only_when_something_they_read_changed() {
        let mut session = Session::new();
        session.run("d = 1").unwrap();
        let mut scene = Scene::new(&Ini::new());
        scene.rows.clear();
        for line in ["z = d x", "z = x y", "(d, 0, 0)"] {
            let at = scene.rows.len();
            scene.insert_row(at, line.to_string());
        }
        scene.resolution = 16;
        scene.evaluate(&session, &NoTables);
        assert!(!scene.busy());
        let waiting = |scene: &Scene| scene.rows.iter().map(|row| row.task.is_some()).collect::<Vec<bool>>();

        session.run("d = 2").unwrap();
        scene.begin(&session, 1);
        assert_eq!(waiting(&scene), [true, false, true]);
        scene.advance(&session, &NoTables, None);

        // A limit of the box concerns what is sampled over it.
        scene.range_text[0] = "-1".to_string();
        scene.begin(&session, 1);
        assert_eq!(waiting(&scene), [true, true, false]);
        scene.advance(&session, &NoTables, None);
        scene.begin(&session, 1);
        assert!(!scene.busy());

        // A hidden row is left out of the automatic z range.
        scene.assemble();
        // The heights of z = x y reach pi squared; without that row the
        // highest is z = d x at the right edge, twice pi.
        let pi = std::f64::consts::PI;
        assert!((scene.range[5] - pi * pi).abs() < 1.0e-9, "{:?}", scene.range);
        scene.rows[1].visible = false;
        scene.assemble();
        assert!((scene.range[5] - 2.0 * pi).abs() < 1.0e-9, "{:?}", scene.range);
    }

    #[test]
    fn list_actions_are_taken_back() {
        let mut scene = Scene::new(&Ini::new());
        let first = scene.rows[0].id;
        scene.record();
        scene.insert_row(1, "(1, 2, 3)".to_string());
        scene.record();
        scene.rows[0].opacity = 50;
        scene.record();
        scene.rows.remove(0);

        scene.dirty = false;
        scene.undo();
        assert_eq!((scene.rows.len(), scene.rows[0].id, scene.rows[0].opacity), (2, first, 50));
        assert_eq!(scene.rows[0].text, "sin(x) cos(y)");
        // A row that came back has to be evaluated.
        assert!(scene.dirty);
        scene.dirty = false;
        scene.undo();
        assert_eq!(scene.rows[0].opacity, 100);
        assert!(!scene.dirty && scene.remesh);
        scene.undo();
        assert_eq!(scene.rows.len(), 1);
        scene.redo();
        scene.redo();
        assert_eq!((scene.rows.len(), scene.rows[0].opacity), (2, 50));
    }

    #[test]
    fn rows_are_read_by_their_shape() {
        let session = Session::new();
        assert!(matches!(read("z = x y", &session), Ok(Reading::Surface { offset: 3, .. })));
        assert!(matches!(read("sin(x)", &session), Ok(Reading::Surface { .. })));
        assert!(matches!(read("(cos(t), sin(t), t)", &session), Ok(Reading::Curve { .. })));
        assert!(matches!(read("(1, 2, 3)", &session), Ok(Reading::Fixed { shape: Shape::Marks, .. })));
        assert!(matches!(read("vector((1, 2, 3))", &session), Ok(Reading::Fixed { shape: Shape::Vector, .. })));
        assert!(matches!(read("  ", &session), Ok(Reading::Empty)));
        assert!(read("a = 2", &session).is_err());
        assert!(read("z =", &session).is_err());
        assert!(read("2 +", &session).is_err());
    }

    #[test]
    fn objects_are_evaluated_and_put_together_in_one_box() {
        let session = Session::new();
        let mut scene = Scene::new(&Ini::new());
        assert_eq!(scene.rows[0].text, "sin(x) cos(y)");
        scene.rows.clear();
        let lines =
            ["z = x + y", "(cos(t), sin(t), 0)", "{(0, 0, 0), (1, 1, 1)}", "vector((0, 0, 0), (1, 0, 0))", "(1, 2)"];
        for line in lines {
            let at = scene.rows.len();
            scene.insert_row(at, line.to_string());
        }
        (scene.resolution, scene.wire) = (16, false);
        scene.evaluate(&session, &NoTables);
        scene.assemble();

        assert!(scene.problem.is_empty());
        assert!(matches!(scene.rows[0].kind, Kind::Surface(_)));
        assert!(scene.rows[1].ranged && !scene.rows[1].failed);
        assert!(scene.rows[4].failed);
        // Two triangles a cell, the circle in 512 pieces, the shaft of the
        // vector with four barbs, and two marks.
        assert_eq!(scene.mesh.len(), 16 * 16 * 6);
        assert_eq!(scene.strokes.len(), 512 + 5);
        assert_eq!(scene.dots.len(), 2);
        assert!((scene.range[4] + 2.0 * std::f64::consts::PI).abs() < 1.0e-9);

        // Marks joined into a line, and a hidden row.
        scene.rows[2].alt = true;
        scene.rows[1].visible = false;
        scene.assemble();
        assert_eq!((scene.strokes.len(), scene.dots.len()), (6, 0));

        // Limits that cannot be used leave the rows as they are.
        scene.range_text[0] = "5".to_string();
        scene.evaluate(&session, &NoTables);
        assert!(!scene.problem.is_empty());
        assert!(matches!(scene.rows[0].kind, Kind::Surface(_)));
    }
}