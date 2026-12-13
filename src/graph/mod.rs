//! Graph view: a list of rows the operator writes and the plane they are
//! drawn on.
//!
//! A row is one line of text. What it is follows from its shape:
//!
//! - `f(x) = ...` and `name = ...` are lines of the session. They define the
//!   function or set the variable there, so every other row, the console and
//!   the other views see it.
//! - `y = ...` is a curve over x and `x = ...` a curve over y. `r = ...` is a
//!   polar curve when its right side reads `theta`, and sets r otherwise.
//! - An expression that reads `x` is the curve y = expression; one that
//!   reads `t` is a parametric curve and has to give a point; one that reads
//!   `theta` is a polar radius.
//! - A line with an equals sign that is none of these and reads `x` or `y`
//!   is the curve on which its two sides are equal: `x^2 + y^2 = 4`. So is
//!   `y = ...` when the right side reads `y` itself.
//! - A line of inequalities that reads `x` or `y` is the region in which
//!   all of them hold, filled, with its boundaries drawn: `y < sin(x)`,
//!   `1 <= x^2 + y^2 < 4`. The boundary of a strict inequality is dashed.
//! - Inequalities joined by `and`, `or` and `not`, with parentheses around
//!   parts where needed, are the region in which the condition holds:
//!   `x > 0 and y > 0`, `not (x^2 + y^2 < 1)`. An equation is not joined
//!   that way.
//! - Any other expression is evaluated once. A point or a list of points is
//!   drawn, and the value is shown under the row.
//! - `segment(P, Q)` joins two points. `vector(P, Q)` draws an arrow, and
//!   `vector(P)` one from the origin.
//! - `tangent(f, a)` draws the tangent of the curve y = f at x = a, and
//!   `area(f, a, b)` fills the area between that curve and the x axis and
//!   states the integral; see `figure`.
//!
//! In a row `x`, `y`, `t` and `theta` are the variables of curves and hide
//! session variables of those names.
//!
//! A curve over `t` or `theta` runs over a range of its own, stated in two
//! fields under the row. Each limit is an expression; one left empty is the
//! default, nought and one turn in the unit of angles of the session.
//!
//! A row that sets a name to one number, `a = 2`, has a slider under it.
//! The slider rewrites the number in the row, and its play button moves the
//! value back and forth between the limits. While curves are still being
//! traced the value waits for them, so a costly picture follows the slider
//! in larger steps. A name a row reads and nothing sets is offered such a
//! row.
//!
//! The sliders are shown by the scene as well, above its own rows; see
//! `Graph::sliders`. A name a row of the scene reads and nothing sets is
//! given a row here by `Graph::add_slider`.
//!
//! Relations are found on a lattice laid over the area; see `implicit`.
//! They share the time and the budget of the curves described below.
//!
//! The rows that are lines of the session are run again, top to bottom,
//! whenever a row or the session changed, because an assignment stores a
//! value and not the expression it came from. A name such a row sets belongs
//! to the row: the console is refused a change to it, and the name leaves
//! the session when the row gives it up or fails.
//!
//! Curves are traced in pixel coordinates after the layout pass, and again
//! only when the view, the area or something the curve reads from the
//! session changed; see `Session::signature`. A curve whose
//! expression is costly, such as a sum of many terms, is traced with fewer
//! samples, so the evaluation budget of its sampler covers the whole
//! stretch; the row says so.
//!
//! Every picture is traced by a task on the pool the application states,
//! from a snapshot of the session and the data sets. The samples of one
//! curve and the lattice points of one relation are taken in chunks by the
//! threads that are free; what is traced does not depend on their number.
//!
//! A frame waits a few milliseconds for the pictures and evaluates nothing
//! itself. Until a picture is finished the row
//! shows its previous picture, moved and scaled to the view as it stands.
//! A view that moves meanwhile does not start the trace afresh: the trace
//! is finished for the view it began with, shown, and begun again.
//!
//! The scales, the ticks and the labels of the axes are set in a panel that
//! opens at a button above the list.
//!
//! Either axis can be logarithmic; see `view`. A curve over such an axis is
//! sampled evenly along the axis and has no picture where a coordinate is
//! not positive. Switching an axis returns the view to the home view, which
//! shows a few decades around one.
//!
//! ## Probes
//!
//! A right press on the plane pins a probe to the abscissa under the
//! pointer, and a right press on a probe removes it. A left drag that
//! begins on a probe moves it. The panel at the Probes button states every
//! probe as a number that can be typed over. A probe reads every
//! curve y over x and every joined chain of points there; see `probe`.
//!
//! ## Inset
//!
//! The inset repeats the picture around the newest probe, or around the
//! centre of the view, at a stated magnification; see `inset`.
//!
//! ## Points and readout
//!
//! Where curves pass the axes, turn and meet each other, a small mark is
//! drawn, and the pointer reads a mark or the curve under it; see `marks`.
//! The marks are a setting of the panel of the axes. A click on a point
//! the pointer names pins its label.
//!
//! A row that is evaluated once, a value, a tangent or an area, is
//! evaluated again only when something it reads changed. It is evaluated on
//! a thread of the pool, from a snapshot of the session and the data sets,
//! and shows what it was evaluated to before until that is finished. Off
//! the thread that draws it may spend sixteen times the budget of a console
//! line; see `Limits::background`. A row that changes meanwhile calls its
//! evaluation off, which then ends at its next counted step.
//!
//! ## Undo
//!
//! Adding, removing and moving a row and changing its colour, visibility or
//! style are steps of a history of the list; see `history`. So are an edit
//! of the range of a parameter, of the limits of a slider and of a label of
//! an axis; a run of edits of one such field is one step. Control Z takes
//! the newest step back, control Y or control shift Z repeats it. The text
//! of a row has the history of the editable line it is typed into. While
//! such a line holds the focus the chords are its own, and reach the list
//! when the line has nothing left to take back or to repeat.

mod curve;
mod figure;
pub mod history;
mod implicit;
mod inset;
mod marks;
pub mod object;
mod probe;
mod sample;
mod view;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::batch::Crew;
use crate::calc::eval::{Angles, Answer, Limits, Session, SharedTables, Tables};
use crate::calc::format::{self, number, Notation};
use crate::calc::shape::{Item, Point, Quantity};
use crate::calc::syntax;
use crate::calc::value::Value;
use crate::calc::CalcError;
use crate::config::ini::Ini;
use crate::font::{FontId, FontSystem};
use crate::gui::layout::{Align, Style};
use crate::gui::widgets::SliderRange;
use crate::gui::{Frame, Icon, TextAlign, Ui};
use crate::platform::MouseButton;
use crate::plot::{clip_segment, GridStyle, PALETTE};
use crate::pool::{Outcome, Pool, Stop, Task};
use crate::render::{Color, DrawList, Rect};

use history::{History, Saved, Step};
use figure::{Figure, Request};
use implicit::{Link, Survey};
use inset::Detail;
use marks::{Click, Mark, Pin, Readout};
use object::Sign;
use view::View;

/// Section of the settings file; rows are kept in `graph.1`, `graph.2`, ...
const SECTION: &str = "graph";

/// Tag of the reserved drawing area.
const VIEW: u32 = 4;

/// Scale factor of one wheel notch, and the units the width of the area
/// shows before the operator moves the view.
const ZOOM_STEP: f64 = 1.2;
const HOME_SPAN: f64 = 20.0;

/// Decades the width of the area shows along a logarithmic axis before the
/// operator moves the view.
const HOME_DECADES: f64 = 6.0;

/// Bounds of the width of the list panel in logical units.
const PANEL_RANGE: (f32, f32) = (220.0, 640.0);

/// Width of the floating panel of view settings in logical units.
const SETTINGS_WIDTH: f32 = 280.0;

/// Virtual key codes of the letters that form the undo and redo chords with
/// control. A letter key has no entry in `Key`.
const KEY_Y: u32 = 0x59;
const KEY_Z: u32 = 0x5A;

/// Pixels of the area per interval of the first tracing pass, the bounds of
/// the number of intervals, and that number for a curve over a parameter.
const PIXELS_PER_PIECE: f32 = 3.0;
const PIECES: (usize, usize) = (64, 2048);
const PARAMETER_PIECES: usize = 512;

/// Samples taken along a curve before it is traced, to learn what one costs.
const PROBES: usize = 16;

/// Time a frame waits for the pictures that are being traced, and the
/// longest wait for one of them while others are waited for as well.
const SLICE: Duration = Duration::from_millis(6);
const TURN: Duration = Duration::from_millis(1);

/// Pixels beyond the area within which a curve is still traced closely.
const MARGIN: f64 = 64.0;

/// Text colour of a row that failed; see the same constant of the console.
const ERROR_TEXT: Color = Color::hex(0xE5775A);

/// Opacity of the fill of a region, and the distance from the area in
/// pixels beyond which a corner of the fill is not handed to the renderer.
const FILL_ALPHA: f32 = 0.22;
const FAR: f32 = 1.0e7;

/// Most marks drawn for one list of points; a longer list shows every n-th.
const MAX_SHOWN: usize = 20_000;

/// Limits and step a slider begins with.
const SLIDER: SliderRange = SliderRange { min: -10.0, max: 10.0, step: 0.0 };

/// Seconds a playing parameter takes from one limit to the other, and the
/// most names one row is offered a slider for.
const SWEEP: f64 = 4.0;
const OFFERED: usize = 3;

const NOT_A_RELATION: &str = "an expression that reads y is drawn as a relation, such as x^2 + y^2 = 4 or y < x";

const NOT_A_POINT: &str = "an expression of t has to give a point of the plane, such as (cos(t), sin(t))";

/// Note of a row whose evaluation left no result.
const LOST: &str = "the evaluation was lost: a thread of the pool stopped";

/// Note of a curve that was traced with fewer samples than its area asks for.
const COARSE: &str = "drawn with fewer points: the expression is costly to evaluate";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// y over x.
    Explicit,
    /// x over y.
    Inverse,
    /// A point over t.
    Parametric,
    /// A radius over theta.
    Polar,
}

impl Form {
    /// Name of the variable a curve of this form runs over.
    fn variable(self) -> &'static str {
        match self {
            Form::Explicit => "x",
            Form::Inverse => "y",
            Form::Parametric => "t",
            Form::Polar => "theta",
        }
    }

    /// True when the variable runs over a range of the row and not over the
    /// shown stretch of an axis.
    fn ranged(self) -> bool {
        matches!(self, Form::Parametric | Form::Polar)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Points on their own, or joined when the row asks for a line.
    Marks,
    Segment,
    Vector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineStyle {
    Line,
    Dash,
    Dots,
}

impl LineStyle {
    /// Caption of the button and stored spelling.
    fn name(self) -> &'static str {
        match self {
            LineStyle::Line => "line",
            LineStyle::Dash => "dash",
            LineStyle::Dots => "dots",
        }
    }

    fn parse(text: &str) -> Option<LineStyle> {
        [LineStyle::Line, LineStyle::Dash, LineStyle::Dots].into_iter().find(|style| style.name() == text)
    }

    fn next(self) -> LineStyle {
        match self {
            LineStyle::Line => LineStyle::Dash,
            LineStyle::Dash => LineStyle::Dots,
            LineStyle::Dots => LineStyle::Line,
        }
    }
}

/// What the text of a row asks for, before anything is run.
enum Reading {
    Empty,
    /// A line of the session that sets this name.
    Statement(String),
    /// A curve: the expression and its byte offset in the row.
    Curve { form: Form, source: String, offset: usize },
    /// A relation between x and y: one link with an equals sign, or links
    /// with inequalities.
    Relation { links: Vec<Link> },
    /// A tangent or an area, evaluated once.
    Figure(Request),
    /// An expression evaluated once, with its byte offset in the row.
    Fixed { source: String, offset: usize, shape: Shape },
}

/// What a row turned out to be when the rows were last run.
enum Kind {
    /// Nothing to draw: an empty row, a value or a row that failed.
    Plain,
    /// The row is a line of the session and owns this name.
    Statement(String),
    Curve { form: Form, source: String, offset: usize },
    Relation { links: Vec<Link> },
    /// Fixed points in data coordinates.
    Points { at: Vec<(f64, f64)>, shape: Shape },
    /// A tangent or an area in data coordinates.
    Figure(Figure),
}

struct Row {
    /// Stable identity of the widgets of the row, kept when rows move.
    id: u32,
    text: String,
    color: Color,
    visible: bool,
    /// Style the operator chose; `None` follows the kind of the row.
    style: Option<LineStyle>,
    /// Limits of the parameter as typed, for a curve over t or theta. Each
    /// is an expression; an empty one follows the default.
    range: [String; 2],
    kind: Kind,
    /// Line shown under the row: a value, or why the row failed.
    note: String,
    failed: bool,
    /// Traced curve in pixels of the area and the view in `frame`; an entry
    /// that is not a number separates two runs.
    path: Vec<(f64, f64)>,
    /// For a curve, the parameter every entry of `path` was found at; see
    /// `curve::trace`. Empty for a relation.
    params: Vec<f64>,
    /// Area and view the path was traced for, once the row has been traced.
    frame: Option<(Rect, View)>,
    /// The path shows the row and the session as they stand.
    fresh: bool,
    /// Picture of a curve or a relation being traced on the pool.
    job: Option<Job>,
    /// Threads the pictures of the row are traced on.
    pool: Arc<Pool>,
    /// Region of a relation as triangles, three corners each, in pixels of
    /// the area and the view in `frame`.
    fill: Vec<(f64, f64)>,
    /// The number the row set its name to when the rows were last run, for
    /// a row whose right side is one number.
    param: Option<f64>,
    /// Limits and step of the slider of such a row.
    slider: SliderRange,
    /// The slider moves by itself.
    playing: bool,
    /// Value the slider shows. It differs from `param` while `ahead`.
    knob: f64,
    /// Place of a playing parameter between the limits, before it is put on
    /// a step, and the direction it moves in: one or minus one.
    phase: f64,
    heading: f64,
    /// The slider shows a value the row does not state yet, because curves
    /// were still being traced when it was set.
    ahead: bool,
    /// Names the row reads that nothing sets and a slider could.
    missing: Vec<String>,
    /// Picture of a curve as the inset shows it.
    detail: Detail,
    /// Fingerprint of what the picture of a curve or a relation depends on
    /// besides the view, as of the last run of the rows.
    signature: Option<u64>,
    /// Fingerprint of what a row that is evaluated once, a value or a
    /// figure, was evaluated from.
    evaluated: Option<u64>,
    /// Kind, note and failure of such a row, set aside while the rows are
    /// run and taken back when nothing the row reads changed.
    stash: Option<(Kind, String, bool)>,
    /// Evaluation of such a row in progress.
    once: Option<Task<Once>>,
}

/// What a row that is evaluated once comes to: its kind, its note and
/// whether it failed.
type Once = (Kind, String, bool);

impl Row {
    /// Row that has not been run: shown, in the style of its kind and in
    /// the palette colour its identity selects.
    fn new(id: u32, text: String, pool: &Arc<Pool>) -> Row {
        Row {
            id,
            text,
            color: PALETTE[(id as usize - 1) % PALETTE.len()],
            visible: true,
            style: None,
            range: [String::new(), String::new()],
            kind: Kind::Plain,
            note: String::new(),
            failed: false,
            path: Vec::new(),
            params: Vec::new(),
            frame: None,
            fresh: false,
            job: None,
            pool: Arc::clone(pool),
            fill: Vec::new(),
            param: None,
            slider: SLIDER,
            playing: false,
            knob: 0.0,
            phase: 0.0,
            heading: 1.0,
            ahead: false,
            missing: Vec::new(),
            detail: Detail::new(),
            signature: None,
            evaluated: None,
            stash: None,
            once: None,
        }
    }

    /// Height the row takes in the list in pixels, the gap behind it
    /// included. `h` is the height of a control row, `line` that of a note
    /// and `gap` the distance between two lines of the list. The slider,
    /// the range of a parameter and the offer of sliders are a control row
    /// each.
    fn extent(&self, h: f32, line: f32, gap: f32) -> f32 {
        let below = [self.slides(), self.parameter().is_some(), !self.missing.is_empty()];
        let rows = 1 + below.iter().filter(|shown| **shown).count();
        let note = if self.note.is_empty() { 0.0 } else { line + gap };
        rows as f32 * (h + gap) + note
    }

    /// True when the row sets a name to one number, which a slider under
    /// the row moves.
    fn slides(&self) -> bool {
        self.param.is_some() && !self.failed && matches!(self.kind, Kind::Statement(_))
    }

    /// Name of the parameter when the row is a curve over a range of its
    /// own.
    fn parameter(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Curve { form, .. } if form.ranged() => Some(form.variable()),
            _ => None,
        }
    }

    /// True when the row is a visible curve whose path was not traced for
    /// this area and view, or not since the row or the session changed.
    fn stale(&self, target: (Rect, View)) -> bool {
        let drawn = matches!(self.kind, Kind::Curve { .. } | Kind::Relation { .. });
        self.visible && drawn && !(self.fresh && self.frame == Some(target))
    }

    /// Works on the trace of the row until the moment `until`: begins one
    /// for `target` when none is running, and takes over the curve of one
    /// that finishes. A trace that fails empties the path and leaves its
    /// reason under the row.
    fn advance(&mut self, target: (Rect, View), snapshot: &mut Snapshot<'_>, until: Instant) {
        if self.job.is_none() {
            let subject = match &self.kind {
                Kind::Curve { form, source, .. } => {
                    Subject::Curve { form: *form, source: source.clone(), range: self.range.clone() }
                }
                Kind::Relation { links } => Subject::Relation { links: links.clone() },
                _ => return,
            };
            self.job = Some(Job::start(&self.pool, subject, target, snapshot.share()));
        }
        let Some(running) = &self.job else { return };
        let Some(done) = running.wait(until) else { return };
        // The picture belongs to the view its trace began with, which may
        // no longer be the one on screen.
        let traced = running.frame;
        // A curve states the offset of a failure in its expression, a
        // relation in the row.
        let offset = match &self.kind {
            Kind::Curve { offset, .. } => *offset,
            _ => 0,
        };
        match done.outcome {
            Ok(coarse) => {
                (self.path, self.params, self.fill) = (done.path, done.params, done.fill);
                self.note.clear();
                if coarse {
                    self.note.push_str(COARSE);
                }
                self.failed = false;
            }
            Err((at, message)) => {
                self.path.clear();
                self.params.clear();
                self.fill.clear();
                self.note = match at {
                    Some(at) => describe(&self.text, offset + at, &message),
                    None => message,
                };
                self.failed = true;
            }
        }
        (self.job, self.frame, self.fresh) = (None, Some(traced), true);
    }

    fn effective_style(&self) -> LineStyle {
        self.style.unwrap_or(match &self.kind {
            Kind::Points { shape: Shape::Marks, .. } => LineStyle::Dots,
            // The boundary of a strict inequality is not part of its region.
            Kind::Relation { links } if links.iter().any(|link| link.sign.strict()) => LineStyle::Dash,
            _ => LineStyle::Line,
        })
    }
}

/// Field of the list whose edits join into one step of the history: a limit
/// of the parameter of a row, the limits of the slider of a row, or the
/// label of an axis. Rows are named by their identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Range(u32, usize),
    Slider(u32),
    Label(usize),
}

/// Slider limits as the slider itself puts them: in ascending order, with a
/// step that is not negative. Limits typed out of order are compared in
/// this form, so the swap the slider makes is no edit.
fn ordered(range: SliderRange) -> SliderRange {
    let (min, max) = if range.min > range.max { (range.max, range.min) } else { (range.min, range.max) };
    SliderRange { min, max, step: range.step.abs() }
}

pub struct Graph {
    rows: Vec<Row>,
    next_id: u32,
    /// Row whose text takes the keyboard focus when it is declared next.
    focus: Option<u32>,
    /// Width of the list panel in logical units.
    panel: f32,
    /// Both axes share one scale.
    equal: bool,
    /// The x axis is ruled in fractions of pi.
    pi_ticks: bool,
    /// The x and the y axis are logarithmic.
    log: [bool; 2],
    /// Whether the inset is drawn, and how many times it magnifies the view.
    inset: bool,
    inset_zoom: u32,
    /// Labels of the x and the y axis.
    labels: [String; 2],
    /// Unit of angles of the session as of the last `sync`. It selects the
    /// limits an empty range field shows.
    angles: Angles,
    /// View the operator chose. `None` shows the home view.
    view: Option<View>,
    /// A row changed since the rows were run.
    dirty: bool,
    /// Revision of the workspace the rows were run at.
    revision: u64,
    /// Names the statement rows set when they were run.
    owned: Vec<String>,
    /// A curve was still being traced when the last frame was prepared.
    pending: bool,
    /// Time the pictures are worked on in one frame; `SLICE` until the
    /// application states another.
    slice: Duration,
    /// Threads the rows that wait for a picture are dealt out among, and
    /// the values and figures are evaluated on.
    pool: Arc<Pool>,
    /// A value or a figure was still being evaluated when the rows were
    /// looked at last.
    awaited: bool,
    /// Steps of the actions on the list that can be taken back.
    history: History<Step>,
    /// Field the newest step was recorded for, while further edits of it
    /// belong to that step.
    touched: Option<Field>,
    /// Row a drag in progress has moved. Its further moves belong to the
    /// step the first one recorded.
    dragged: Option<u32>,
    /// Special points of the curves are marked.
    points: bool,
    /// Special points of the pictures on screen, and whether they were read
    /// off since the rows were run or shown last.
    marks: Vec<Mark>,
    marked: bool,
    /// Counts the times the special points were read off.
    generation: u64,
    /// Point named under the pointer.
    readout: Option<Readout>,
    /// Points the operator pinned, and the left press in progress that may
    /// turn out to be a click.
    pins: Vec<Pin>,
    click: Option<Click>,
    /// Abscissae of the probes as data values, in the order they were set.
    probes: Vec<f64>,
    /// What the rows read at the probes, and whether that was read since
    /// the probes, the rows or the session changed.
    readings: Vec<probe::Reading>,
    probed: bool,
    /// Probe a left drag in progress has hold of.
    held: Option<usize>,
}

/// Error text with the one based column of the failure, in characters.
fn describe(text: &str, at: usize, message: &str) -> String {
    let column = text.char_indices().take_while(|(offset, _)| *offset < at).count() + 1;
    format!("column {}: {}", column, message)
}

/// Reads what a row asks for. The session is consulted for the free names
/// of an expression only; nothing is evaluated.
fn read(raw: &str, session: &Session) -> Result<Reading, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Ok(Reading::Empty);
    }
    // Every part is a slice of the row, so the distance between the two
    // pointers is its byte offset.
    let at = |part: &str| part.as_ptr() as usize - raw.as_ptr() as usize;
    let unread = |part: &str, error: CalcError| describe(raw, at(part) + error.at, &error.message);

    if let Some(request) = figure::request(raw, text) {
        return request.map(Reading::Figure);
    }
    for (keyword, shape) in [("segment", Shape::Segment), ("vector", Shape::Vector)] {
        if let Some(inner) = object::call_of(text, keyword) {
            // The arguments are read as a list; the brace stands where the
            // parenthesis stood.
            return Ok(Reading::Fixed { source: format!("{{{}}}", inner), offset: at(inner) - 1, shape });
        }
    }

    // The links of the row when it is a relation that reads x or y.
    let relate = || -> Result<Option<Vec<Link>>, String> {
        let Some(relation) = object::relation(text) else { return Ok(None) };
        let mut mask = 0;
        for side in relation.sides.iter().copied() {
            if side.trim().is_empty() {
                return Err("a side of the relation is missing".to_string());
            }
            mask |= session.reads(side, &["x", "y"]).map_err(|error| unread(side, error))?;
        }
        if mask == 0 {
            return Ok(None);
        }
        let equals = relation.signs.iter().filter(|(sign, _)| *sign == Sign::Equal).count();
        if equals > 0 && relation.signs.len() > 1 {
            return Err("an equation has one equals sign and no inequality beside it".to_string());
        }
        let link = |(k, (sign, sign_at)): (usize, &(Sign, usize))| {
            let (left, right) = (relation.sides[k], relation.sides[k + 1]);
            Link::new(left, at(left), *sign, at(text) + sign_at, right, at(right))
        };
        Ok(Some(relation.signs.iter().enumerate().map(link).collect()))
    };

    if let Some(target) = object::target(text) {
        let rhs = target.rhs;
        if rhs.trim().is_empty() {
            return Err("a value is missing behind the equals sign".to_string());
        }
        let curve = |form: Form| Reading::Curve { form, source: rhs.to_string(), offset: at(rhs) };
        let reads = |name: &str| session.reads(rhs, &[name]).map_err(|error| unread(rhs, error));
        let polar = target.plain && target.name == "r" && reads("theta")? != 0;
        // What the line is by its left side, and whether it may be a
        // relation instead: a curve whose right side reads the name it is
        // solved for, and a name the language has taken, as in
        // sin(x) = cos(y).
        let (plainly, related) = match target.name {
            "y" if target.plain => (curve(Form::Explicit), reads("y")? != 0),
            "x" if target.plain => (curve(Form::Inverse), reads("x")? != 0),
            "t" | "theta" if target.plain => {
                return Err(format!("{} is the parameter of curves and cannot be set", target.name));
            }
            "r" if polar => (curve(Form::Polar), false),
            name => (Reading::Statement(name.to_string()), syntax::reserved(name)),
        };
        if related {
            if let Some(links) = relate()? {
                return Ok(Reading::Relation { links });
            }
        }
        return Ok(plainly);
    }
    if let Some(links) = relate()? {
        return Ok(Reading::Relation { links });
    }
    if let Some(links) = condition(raw, text, session)? {
        return Ok(Reading::Relation { links });
    }

    let mask = session.reads(text, &["x", "t", "theta", "y"]).map_err(|error| unread(text, error))?;
    if mask & 8 != 0 {
        return Err(NOT_A_RELATION.to_string());
    }
    let (source, offset) = (text.to_string(), at(text));
    Ok(match mask {
        m if m & 1 != 0 => Reading::Curve { form: Form::Explicit, source, offset },
        m if m & 2 != 0 => Reading::Curve { form: Form::Parametric, source, offset },
        m if m & 4 != 0 => Reading::Curve { form: Form::Polar, source, offset },
        _ => Reading::Fixed { source, offset, shape: Shape::Marks },
    })
}

/// Deepest nesting of words and parentheses in a condition.
const CONDITION_DEPTH: usize = 24;

/// Reads a row as a condition that reads x or y: inequalities joined by
/// `and`, `or` and `not`. Gives the one link whose difference is below
/// nought where the condition holds; `None` for every other row.
fn condition(raw: &str, text: &str, session: &Session) -> Result<Option<Vec<Link>>, String> {
    let (mut mask, mut parts) = (0, Vec::new());
    let Some((source, strict)) = compose(raw, text, session, &mut mask, &mut parts, 0)? else { return Ok(None) };
    if mask == 0 {
        return Ok(None);
    }
    let sign = if strict { Sign::Less } else { Sign::LessEqual };
    let at = text.as_ptr() as usize - raw.as_ptr() as usize;
    Ok(Some(vec![Link::composed(sign, source, at, parts)]))
}

/// Puts the expression of a part of a condition together: one that is
/// below nought where the part holds. `or` binds loosest, then `and`, then
/// `not`; a part in parentheses is a condition of its own. Returns the
/// expression and whether the part leaves its boundary out, or `None` when
/// the part is no condition. `part` is a slice of the row `raw`; `mask`
/// gathers which of x and y the sides read, and `parts` the difference of
/// every comparison met.
fn compose(
    raw: &str,
    part: &str,
    session: &Session,
    mask: &mut u32,
    parts: &mut Vec<String>,
    depth: usize,
) -> Result<Option<(String, bool)>, String> {
    if depth > CONDITION_DEPTH {
        return Err("the condition is nested too deeply".to_string());
    }
    // The condition holds where the smallest of the parts of an `or`, or
    // the largest of the parts of an `and`, is below nought.
    for (word, function) in [("or", "min"), ("and", "max")] {
        let pieces = object::split_at_word(part, word);
        if pieces.len() < 2 {
            continue;
        }
        let (mut fields, mut strict) = (Vec::with_capacity(pieces.len()), false);
        for piece in pieces {
            let Some((field, open)) = compose(raw, piece, session, mask, parts, depth + 1)? else { return Ok(None) };
            fields.push(field);
            strict |= open;
        }
        return Ok(Some((format!("{}({})", function, fields.join(", ")), strict)));
    }
    let text = part.trim();
    if let Some(rest) = object::after_word(text, "not") {
        let inner = compose(raw, rest, session, mask, parts, depth + 1)?;
        return Ok(inner.map(|(field, strict)| (format!("-({})", field), !strict)));
    }
    if let Some(inner) = object::enclosed(text) {
        return compose(raw, inner, session, mask, parts, depth + 1);
    }

    // A chain of inequalities holds where every link does.
    let Some(relation) = object::relation(text) else { return Ok(None) };
    let at = |side: &str| side.as_ptr() as usize - raw.as_ptr() as usize;
    let (mut fields, mut strict) = (Vec::with_capacity(relation.signs.len()), false);
    for (k, (sign, _)) in relation.signs.iter().enumerate() {
        let (left, right) = (relation.sides[k], relation.sides[k + 1]);
        for side in [left, right] {
            if side.trim().is_empty() {
                return Err("a side of a comparison is missing".to_string());
            }
            *mask |= session
                .reads(side, &["x", "y"])
                .map_err(|error| describe(raw, at(side) + error.at, &error.message))?;
        }
        let field = match sign {
            // A line that is one equation is no condition; a part of a
            // condition cannot be one.
            Sign::Equal if depth == 0 => return Ok(None),
            Sign::Equal => {
                return Err("an equation is not joined by and, or and not; a condition takes inequalities".to_string())
            }
            Sign::Less | Sign::LessEqual => format!("({}) - ({})", left.trim(), right.trim()),
            Sign::Greater | Sign::GreaterEqual => format!("({}) - ({})", right.trim(), left.trim()),
        };
        strict |= sign.strict();
        parts.push(field.clone());
        fields.push(field);
    }
    let field = if fields.len() == 1 { fields.remove(0) } else { format!("max({})", fields.join(", ")) };
    Ok(Some((field, strict)))
}

/// Failure with the byte offset in the evaluated source it belongs to, when
/// it has one.
type Fault = (Option<usize>, String);

/// Evaluates a row that is drawn as it stands. Returns the points to draw
/// and the line shown under the row.
fn fixed(
    session: &Session,
    tables: &dyn Tables,
    notation: &Notation,
    source: &str,
    shape: Shape,
    limits: Limits<'_>,
) -> Result<(Vec<(f64, f64)>, String), Fault> {
    let quantity =
        session.quantity_within(source, tables, limits).map_err(|error| (Some(error.at), error.message))?;
    let plane = |point: &Point| match point.coordinates() {
        [x, y] if point.dim.is_none() => Ok((*x, *y)),
        _ => Err((None, "the graph takes points of the plane without a unit".to_string())),
    };

    let mut points = Vec::new();
    match &quantity {
        Quantity::Scalar(_) => {}
        Quantity::Point(point) => points.push(plane(point)?),
        Quantity::List(items) => {
            for item in items.iter() {
                match item {
                    Item::Point(point) => points.push(plane(point)?),
                    // A list with numbers in it has a value and no picture.
                    Item::Scalar(_) if shape == Shape::Marks => {
                        points.clear();
                        break;
                    }
                    Item::Scalar(_) => return Err((None, "a point is expected here".to_string())),
                }
            }
        }
    }
    match (shape, points.len()) {
        (Shape::Marks, _) => Ok((points, format!("= {}", notation.quantity(&quantity)))),
        (Shape::Segment | Shape::Vector, 2) => Ok((points, String::new())),
        (Shape::Vector, 1) => {
            points.insert(0, (0.0, 0.0));
            Ok((points, String::new()))
        }
        (Shape::Segment, _) => Err((None, "segment takes two points".to_string())),
        (Shape::Vector, _) => Err((None, "vector takes one or two points".to_string())),
    }
}

/// Real part of a value that is real up to rounding residue.
fn real(value: Value) -> Option<f64> {
    let (re, im) = (value.z.re, value.z.im);
    (re.is_finite() && im.abs() <= 1.0e-9 * re.abs().max(1.0)).then_some(re)
}

/// Limits a parameter runs between where its row states none: nought and
/// one turn in a unit of angles, as the expressions a row would state.
pub fn default_span(angles: Angles) -> [&'static str; 2] {
    match angles {
        Angles::Radians => ["0", "2 pi"],
        Angles::Degrees => ["0", "360"],
    }
}

/// Limits of the parameter of a row: two expressions that give real numbers
/// without a unit. A limit left empty is the default of the session.
pub fn span(session: &Session, range: &[String; 2]) -> Result<(f64, f64), String> {
    let defaults = default_span(session.angles());
    let limit = |k: usize| -> Result<f64, String> {
        let text = if range[k].trim().is_empty() { defaults[k] } else { range[k].as_str() };
        let value = session.value_of(text).map_err(|error| format!("parameter range: {}", error.message))?;
        if !value.dim.is_none() || value.z.im != 0.0 {
            return Err("the parameter range takes real numbers without a unit".to_string());
        }
        Ok(value.z.re)
    };
    Ok((limit(0)?, limit(1)?))
}

/// The session and the data sets as one pass over the rows sees them,
/// frozen for the tasks the pass starts. The copy is made when the first
/// task asks for its share and is shared by the tasks that follow, so a
/// pass that starts none copies nothing.
struct Snapshot<'a> {
    session: &'a Session,
    tables: &'a dyn Tables,
    held: Option<(Arc<Session>, SharedTables)>,
}

impl<'a> Snapshot<'a> {
    fn of(session: &'a Session, tables: &'a dyn Tables) -> Snapshot<'a> {
        Snapshot { session, tables, held: None }
    }

    /// A share of the copy for one task.
    fn share(&mut self) -> (Arc<Session>, SharedTables) {
        let (session, tables) = (self.session, self.tables);
        self.held.get_or_insert_with(|| (Arc::new(Session::clone(session)), tables.snapshot())).clone()
    }
}

/// What a picture is traced from, owned so that the trace can outlive the
/// frame that asked for it.
enum Subject {
    /// The form, the expression and the limits of the parameter as typed.
    Curve { form: Form, source: String, range: [String; 2] },
    Relation { links: Vec<Link> },
}

/// What a trace comes to.
struct Traced {
    /// Curves as runs of pixel positions with an entry that is not a
    /// number between two runs, and the region of a relation as triangles,
    /// both in pixels of the area and view of the trace.
    path: Vec<(f64, f64)>,
    fill: Vec<(f64, f64)>,
    /// Parameters of the entries of `path`, for a curve.
    params: Vec<f64>,
    /// Whether fewer samples were taken than the area asks for, or why
    /// there is no picture. The offset of a failure is one into the
    /// expression of a curve and one into the row of a relation.
    outcome: Result<bool, Fault>,
}

/// Picture being traced by a task on the pool; see `curve` and `implicit`
/// for how. Dropping the job calls the task off.
struct Job {
    /// Area and view the picture is traced for.
    frame: (Rect, View),
    /// Gives `None` when the task was called off.
    task: Task<Option<Traced>>,
}

impl Job {
    /// Starts the trace of a picture for an area and a view on a pool. The
    /// task owns its share of a snapshot of the session and of the data
    /// sets, and holds the pool, whose threads help with its samples.
    fn start(pool: &Arc<Pool>, subject: Subject, frame: (Rect, View), snapshot: (Arc<Session>, SharedTables)) -> Job {
        let (frozen, shelf) = snapshot;
        let theirs = Arc::clone(pool);
        let lost =
            |fault: Fault| Traced { path: Vec::new(), fill: Vec::new(), params: Vec::new(), outcome: Err(fault) };
        let task = pool.spawn(move |stop: &Stop| {
            let crew = Crew { pool: &*theirs, stop };
            match subject {
                Subject::Curve { form, source, range } => {
                    match curve::trace(form, &source, &range, &frozen, &*shelf, frame, crew) {
                        Ok(None) => None,
                        Ok(Some((path, params, coarse))) => {
                            Some(Traced { path, fill: Vec::new(), params, outcome: Ok(coarse) })
                        }
                        Err(fault) => Some(lost(fault)),
                    }
                }
                Subject::Relation { links } => {
                    let (mut path, mut fill) = (Vec::new(), Vec::new());
                    match Survey::new(frame).run(&links, &frozen, &*shelf, crew, &mut path, &mut fill) {
                        Ok(None) => None,
                        Ok(Some(coarse)) => Some(Traced { path, fill, params: Vec::new(), outcome: Ok(coarse) }),
                        Err(fault) => Some(lost(fault)),
                    }
                }
            }
        });
        Job { frame, task }
    }

    /// Waits for the picture until the moment `until`. `None` while it is
    /// not finished. A task that left no picture gives the reason as the
    /// failure of an empty one.
    fn wait(&self, until: Instant) -> Option<Traced> {
        match self.task.wait(Some(until)) {
            Outcome::Pending => None,
            Outcome::Done(Some(traced)) => Some(traced),
            // A task is called off only by dropping the job, so one that is
            // still held and has no picture was lost.
            Outcome::Done(None) | Outcome::Lost => {
                let outcome = Err((None, LOST.to_string()));
                Some(Traced { path: Vec::new(), fill: Vec::new(), params: Vec::new(), outcome })
            }
        }
    }
}

/// Moves a playing parameter on by `dt` seconds and returns the value its
/// slider stops at there. `phase` is the place between the limits before it
/// is put on a step and `heading` the direction, one or minus one; the
/// parameter turns at either limit. Limits without a stretch between them
/// leave the place as it is.
fn sweep(range: &SliderRange, phase: &mut f64, heading: &mut f64, dt: f64) -> f64 {
    let span = range.max - range.min;
    if !(span > 0.0 && span.is_finite()) {
        return *phase;
    }
    let mut at = *phase + *heading * span * dt / SWEEP;
    if at >= range.max {
        (at, *heading) = (range.max, -1.0);
    } else if at <= range.min {
        (at, *heading) = (range.min, 1.0);
    }
    *phase = at;
    range.snap(at)
}

/// Fingerprint of what the picture of a curve or a relation depends on
/// besides the area and the view: its form, its expressions and the limits
/// of its parameter, each with what it reads from the session. `None` for
/// every other kind. `volatile` is what `Session::signature` takes.
fn picture_signature(session: &Session, kind: &Kind, range: &[String; 2], volatile: u64) -> Option<u64> {
    let mut hasher = DefaultHasher::new();
    match kind {
        Kind::Curve { form, source, .. } => {
            (*form as u8).hash(&mut hasher);
            session.signature(source, &[form.variable()], volatile).hash(&mut hasher);
            if form.ranged() {
                let defaults = default_span(session.angles());
                for k in 0..2 {
                    let text = if range[k].trim().is_empty() { defaults[k] } else { range[k].as_str() };
                    session.signature(text, &[], volatile).hash(&mut hasher);
                }
            }
        }
        Kind::Relation { links } => {
            for link in links {
                (link.sign as u8).hash(&mut hasher);
                session.signature(&link.source, &["x", "y"], volatile).hash(&mut hasher);
            }
        }
        _ => return None,
    }
    Some(hasher.finish())
}

/// What of a notation the text of a value depends on.
fn notation_bits(notation: &Notation) -> (u8, u8, u32) {
    (notation.form as u8, notation.imaginary as u8, notation.digits)
}

/// Fingerprint of what a tangent or an area and its note depend on: its
/// arguments, each with what it reads from the session, and the notation.
/// `volatile` is what `Session::signature` takes.
fn figure_signature(session: &Session, notation: &Notation, request: &Request, volatile: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    0u8.hash(&mut hasher);
    for (k, (source, _)) in request.args().iter().enumerate() {
        // The first argument is an expression of x; the rest are places.
        let locals: &[&str] = if k == 0 { &["x"] } else { &[] };
        session.signature(source, locals, volatile).hash(&mut hasher);
    }
    notation_bits(notation).hash(&mut hasher);
    hasher.finish()
}

/// Fingerprint of what a row that is evaluated once and its note depend on.
fn fixed_signature(session: &Session, notation: &Notation, source: &str, shape: Shape, volatile: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    1u8.hash(&mut hasher);
    (shape as u8).hash(&mut hasher);
    session.signature(source, &[], volatile).hash(&mut hasher);
    notation_bits(notation).hash(&mut hasher);
    hasher.finish()
}

/// Adds to `missing` the names an expression reads that mean nothing in the
/// session and that a row could set. The variables of curves are not such
/// names, whatever the row is.
fn note_missing(session: &Session, source: &str, locals: &[&str], missing: &mut Vec<String>) {
    for name in session.unknown_names(source, locals) {
        let own = matches!(name.as_str(), "x" | "y" | "t" | "theta");
        if !own && !missing.contains(&name) {
            missing.push(name);
        }
    }
}

impl Graph {
    /// Reads the view settings and the rows stored in the settings.
    pub fn new(ini: &Ini) -> Graph {
        let text = |key: &str, default: &str| ini.get_string(SECTION, key, default);
        let mut graph = Graph {
            rows: Vec::new(),
            next_id: 1,
            focus: None,
            panel: ini.get_f32_clamped(SECTION, "panel_width", 320.0, PANEL_RANGE.0, PANEL_RANGE.1),
            equal: ini.get_bool(SECTION, "equal_scale", true),
            pi_ticks: ini.get_bool(SECTION, "pi_ticks", false),
            log: [ini.get_bool(SECTION, "log_x", false), ini.get_bool(SECTION, "log_y", false)],
            inset: ini.get_bool(SECTION, "inset", false),
            inset_zoom: ini.get_u32_clamped(SECTION, "inset_zoom", 8, 2, 100),
            labels: [text("x_label", ""), text("y_label", "")],
            angles: Angles::Radians,
            view: None,
            dirty: true,
            revision: 0,
            owned: Vec::new(),
            pending: false,
            slice: SLICE,
            pool: Arc::new(Pool::new(0)),
            awaited: false,
            history: History::new(),
            touched: None,
            dragged: None,
            points: ini.get_bool(SECTION, "special_points", true),
            marks: Vec::new(),
            marked: false,
            generation: 0,
            readout: None,
            pins: Vec::new(),
            click: None,
            probes: Vec::new(),
            readings: Vec::new(),
            probed: false,
            held: None,
        };
        for n in 1.. {
            let section = format!("{}.{}", SECTION, n);
            if !ini.has_section(&section) {
                break;
            }
            let at = graph.rows.len();
            graph.insert_row(at, ini.get_string(&section, "text", ""));
            let row = &mut graph.rows[at];
            row.visible = ini.get_bool(&section, "visible", true);
            row.style = LineStyle::parse(&ini.get_string(&section, "style", ""));
            row.range = [ini.get_string(&section, "from", ""), ini.get_string(&section, "to", "")];
            row.slider = SliderRange {
                min: ini.get_f64(&section, "slider_min", SLIDER.min),
                max: ini.get_f64(&section, "slider_max", SLIDER.max),
                step: ini.get_f64(&section, "slider_step", SLIDER.step),
            };
            let color = ini.get_string(&section, "color", "");
            if let Ok(rgb) = u32::from_str_radix(color.trim_start_matches('#'), 16) {
                row.color = Color::hex(rgb & 0xFF_FFFF);
            }
        }
        if graph.rows.is_empty() {
            graph.insert_row(0, String::new());
        }
        graph
    }

    /// Writes the view settings and the rows that hold text.
    pub fn store(&self, ini: &mut Ini) {
        ini.set_f32(SECTION, "panel_width", self.panel);
        ini.set_bool(SECTION, "equal_scale", self.equal);
        ini.set_bool(SECTION, "pi_ticks", self.pi_ticks);
        ini.set_bool(SECTION, "log_x", self.log[0]);
        ini.set_bool(SECTION, "log_y", self.log[1]);
        ini.set_bool(SECTION, "inset", self.inset);
        ini.set_u32(SECTION, "inset_zoom", self.inset_zoom);
        ini.set_bool(SECTION, "special_points", self.points);
        ini.set_string(SECTION, "x_label", &self.labels[0]);
        ini.set_string(SECTION, "y_label", &self.labels[1]);

        ini.remove_sections_with_prefix("graph.");
        let kept = self.rows.iter().filter(|row| !row.text.trim().is_empty());
        for (n, row) in kept.enumerate() {
            let section = format!("{}.{}", SECTION, n + 1);
            let [r, g, b, _] = row.color.0;
            ini.set_string(&section, "text", row.text.trim());
            ini.set_string(&section, "color", &format!("#{:02X}{:02X}{:02X}", r, g, b));
            ini.set_bool(&section, "visible", row.visible);
            ini.set_string(&section, "style", row.style.map_or("auto", LineStyle::name));
            ini.set_string(&section, "from", row.range[0].trim());
            ini.set_string(&section, "to", row.range[1].trim());
            // A slider that was never set up is the default again when the
            // row is read back.
            if row.slider != SLIDER {
                ini.set_string(&section, "slider_min", &row.slider.min.to_string());
                ini.set_string(&section, "slider_max", &row.slider.max.to_string());
                ini.set_string(&section, "slider_step", &row.slider.step.to_string());
            }
        }
    }

    /// One based row that owns the name a line would set, when a row does.
    pub fn owner(&self, line: &str) -> Option<usize> {
        let name = object::target(line)?.name;
        let owns = |row: &Row| matches!(&row.kind, Kind::Statement(owned) if owned == name);
        self.rows.iter().position(owns).map(|index| index + 1)
    }

    /// States the time a frame waits for the pictures that are being traced.
    pub fn set_slice(&mut self, slice: Duration) {
        self.slice = slice;
    }

    /// States the pool the pictures are worked on and the values and
    /// figures are evaluated on. Work that runs on the pool before is
    /// finished there.
    pub fn set_pool(&mut self, pool: &Arc<Pool>) {
        if !Arc::ptr_eq(&self.pool, pool) {
            self.pool = Arc::clone(pool);
            for row in &mut self.rows {
                row.pool = Arc::clone(pool);
            }
        }
    }

    /// Takes over the values and figures whose evaluation has finished, and
    /// notes whether one is still awaited.
    fn collect(&mut self) {
        let mut awaited = false;
        for row in &mut self.rows {
            let Some(task) = &row.once else { continue };
            match task.poll() {
                Outcome::Pending => {
                    awaited = true;
                    continue;
                }
                Outcome::Done((kind, note, failed)) => (row.kind, row.note, row.failed) = (kind, note, failed),
                Outcome::Lost => (row.kind, row.note, row.failed) = (Kind::Plain, LOST.to_string(), true),
            }
            row.once = None;
            // A probe reads a chain of points.
            self.probed = false;
        }
        self.awaited = awaited;
    }

    /// Asks for the rows to be run again, after a change they cannot see,
    /// such as a change of notation.
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    /// Moves the playing sliders on by `dt` seconds while the list is not
    /// declared, which is where they move otherwise. A row takes its new
    /// value unless `busy` tells that a view is still working on the value
    /// before; the slider is ahead of the row meanwhile. Returns true while
    /// a slider plays.
    pub fn animate(&mut self, dt: f64, busy: bool) -> bool {
        // A value or a figure of the graph that reads the name is evaluated
        // on the pool. A slider that did not wait for it would call that
        // evaluation off and start another in every frame, and a costly row
        // would show nothing while the slider moves.
        let busy = busy || self.awaited;
        let (mut playing, mut edited) = (false, false);
        for row in &mut self.rows {
            let (Kind::Statement(name), Some(value), false, true) = (&row.kind, row.param, row.failed, row.playing)
            else {
                continue;
            };
            playing = true;
            row.knob = sweep(&row.slider, &mut row.phase, &mut row.heading, dt);
            row.ahead = row.knob != value;
            if row.ahead && !busy {
                row.text = format!("{} = {}", name, number(row.knob, 12));
                row.ahead = false;
                edited = true;
            }
        }
        self.dirty |= edited;
        playing
    }

    /// Declares the sliders of the rows that set a number, for a view that
    /// shows them outside the list: the row as it stands and the slider
    /// under it. A slider that is moved rewrites the number in its row;
    /// with `busy` the number waits and the slider is ahead of it. Playing
    /// sliders are moved on by `animate`, not here. Returns true when a row
    /// was rewritten; the rows are run by the next `sync`.
    ///
    /// Each slider has a button that removes its row, as a step of the
    /// history of the list; the name then leaves the session with the next
    /// `sync`. A removal returns true as well.
    pub fn sliders(&mut self, frame: &mut Frame<'_>, busy: bool) -> bool {
        let h = frame.ui.m(frame.ui.theme.row_height);
        let dim = frame.ui.theme.text_dim;
        let mut edited = false;
        let mut relimited: Option<(usize, SliderRange)> = None;
        let gap = frame.ui.m(frame.ui.theme.gap);
        let mut removed: Option<usize> = None;
        // As in `animate`: the values of the graph are waited for as well.
        let busy = busy || self.awaited;
        frame.ui.begin_scope("params");
        for (index, row) in self.rows.iter_mut().enumerate() {
            let (Kind::Statement(name), Some(value), false) = (&row.kind, row.param, row.failed) else { continue };
            frame.ui.begin_scope(&format!("p{}", row.id));
            if !row.ahead {
                row.knob = value;
                if !row.playing {
                    row.phase = value;
                }
            }
            // The row as it stands, and the button that removes it.
            frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
            frame.label_mono(row.text.trim(), dim, TextAlign::Left, Style::row().grow(1.0).shrink(1.0).height_px(h));
            if frame.icon_button("remove", Icon::Close) {
                removed = Some(index);
            }
            frame.end();
            let (mut knob, limits) = (row.knob, row.slider);
            if frame.param_slider("slider", &mut knob, &mut row.slider, &mut row.playing) {
                row.phase = knob;
            }
            if relimited.is_none() && ordered(row.slider) != ordered(limits) {
                relimited = Some((index, limits));
            }
            (row.knob, row.ahead) = (knob, knob != value);
            if row.ahead && !busy {
                row.text = format!("{} = {}", name, number(knob, 12));
                row.ahead = false;
                edited = true;
            }
            frame.ui.end_scope();
        }
        frame.ui.end_scope();
        self.dirty |= edited;
        // The button of a slider removes its row, as a step of the list. A
        // limit edited in the same frame is not recorded: its index is one
        // into the list as it stood before the removal.
        if let Some(index) = removed {
            self.record();
            self.rows.remove(index);
            if self.rows.is_empty() {
                self.insert_row(0, String::new());
            }
            (self.dirty, edited, relimited) = (true, true, None);
        }
        // An edit of slider limits is a step of the list, as in the list.
        if let Some((index, before)) = relimited {
            let id = self.rows[index].id;
            self.record_edit(Field::Slider(id), |step| step.rows[index].slider = before);
        }
        edited
    }

    /// Adds a row that sets `name` to one, and with it a slider, at the end
    /// of the list, as a step of the history. Does nothing when a row sets
    /// the name already.
    pub fn add_slider(&mut self, name: &str) {
        if self.owned.iter().any(|owned| owned == name) {
            return;
        }
        self.record();
        let at = self.rows.len();
        self.insert_row(at, format!("{} = 1", name));
    }

    fn insert_row(&mut self, at: usize, text: String) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.rows.insert(at.min(self.rows.len()), Row::new(id, text, &self.pool));
        self.dirty = true;
        id
    }

    /// Records the list as it stands as a step of the history. Called
    /// before an action on the list is applied.
    fn record(&mut self) {
        let before = self.snapshot();
        self.history.record(before);
        self.touched = None;
    }

    /// The list and the labels as they stand.
    fn snapshot(&self) -> Step {
        Step { rows: self.rows.iter().map(Saved::of).collect(), labels: self.labels.clone() }
    }

    /// Records a step for an edit of a field, unless the edit continues the
    /// one the newest step was recorded for. The field already holds the
    /// edit when this is called, so `amend` puts the value it had before
    /// into the step.
    fn record_edit(&mut self, field: Field, amend: impl FnOnce(&mut Step)) {
        if self.touched == Some(field) {
            return;
        }
        let mut step = self.snapshot();
        amend(&mut step);
        self.history.record(step);
        self.touched = Some(field);
    }

    /// Takes the newest action on the list back. A step that would change
    /// nothing is passed over: an edit that was already taken back inside
    /// its own editable line leaves such a step behind.
    fn undo(&mut self) {
        loop {
            let current = self.snapshot();
            let Some(step) = self.history.undo(current) else { break };
            if !step.matches(&self.snapshot()) {
                self.restore(step);
                break;
            }
        }
        self.touched = None;
    }

    /// Repeats the action that was taken back last, passing over steps that
    /// would change nothing.
    fn redo(&mut self) {
        loop {
            let current = self.snapshot();
            let Some(step) = self.history.redo(current) else { break };
            if !step.matches(&self.snapshot()) {
                self.restore(step);
                break;
            }
        }
        self.touched = None;
    }

    /// Puts the list in the order of a step, with the colour, the
    /// visibility, the style, the parameter range and the slider limits the
    /// step states, and the labels of the axes it states. A row that is
    /// still in the list keeps its text and, until the rows are run, its
    /// picture. One that was removed since comes back with the text of the
    /// step, and one the step does not hold leaves the list.
    fn restore(&mut self, step: Step) {
        self.labels = step.labels;
        let mut present = std::mem::take(&mut self.rows);
        for saved in step.rows {
            let mut row = match present.iter().position(|row| row.id == saved.id) {
                Some(at) => present.swap_remove(at),
                None => Row::new(saved.id, saved.text, &self.pool),
            };
            (row.range, row.slider) = (saved.range, saved.slider);
            (row.color, row.visible, row.style) = (saved.color, saved.visible, saved.style);
            self.rows.push(row);
        }
        (self.dragged, self.touched) = (None, None);
        self.dirty = true;
    }

    /// Runs the rows when one of them or the session changed: `revision`
    /// counts the changes of the session. Returns true, and counts one more
    /// change, when the session was changed by the rows.
    pub fn sync(
        &mut self,
        session: &mut Session,
        tables: &dyn Tables,
        notation: &Notation,
        revision: &mut u64,
    ) -> bool {
        self.angles = session.angles();
        self.collect();
        if !self.dirty && self.revision == *revision {
            return false;
        }
        self.dirty = false;
        self.marked = false;
        let readings: Vec<Result<Reading, String>> = self.rows.iter().map(|row| read(&row.text, session)).collect();

        // A name no row sets any more leaves the session.
        let mut ran = false;
        for name in std::mem::take(&mut self.owned) {
            let kept = readings.iter().any(|reading| matches!(reading, Ok(Reading::Statement(known)) if *known == name));
            if !kept {
                ran |= session.run_with(&format!("{} =", name), tables).is_ok();
            }
        }

        for (row, reading) in self.rows.iter_mut().zip(&readings) {
            // A curve that stays one keeps its picture and its note until
            // it has been traced again, which may take several frames.
            let kept = match (&row.kind, reading) {
                (Kind::Curve { .. }, Ok(Reading::Curve { .. }))
                | (Kind::Relation { .. }, Ok(Reading::Relation { .. })) => {
                    Some((std::mem::take(&mut row.note), row.failed))
                }
                _ => None,
            };
            if kept.is_none() {
                row.path.clear();
                row.params.clear();
                row.fill.clear();
                row.frame = None;
                row.detail.clear();
                (row.job, row.fresh, row.signature) = (None, false, None);
            }
            // Whether a picture that was kept still stands is decided once
            // every statement has run.
            row.param = None;
            // What a value or a figure was evaluated to is set aside until
            // the statements have run and it is known whether it stands.
            let once = matches!(reading, Ok(Reading::Fixed { .. } | Reading::Figure(_))) && row.evaluated.is_some();
            row.stash = once.then(|| {
                (std::mem::replace(&mut row.kind, Kind::Plain), std::mem::take(&mut row.note), row.failed)
            });
            if !once {
                (row.evaluated, row.once) = (None, None);
            }
            row.note.clear();
            (row.kind, row.failed) = (Kind::Plain, false);
            match reading {
                Err(message) => (row.note, row.failed) = (message.clone(), true),
                Ok(Reading::Statement(name)) => {
                    row.kind = Kind::Statement(name.clone());
                    if self.owned.contains(name) {
                        (row.note, row.failed) = (format!("{} is set in a row above", name), true);
                        continue;
                    }
                    self.owned.push(name.clone());
                    ran = true;
                    row.param = object::setting(&row.text).map(|(_, value)| value);
                    match session.run_with(&row.text, tables) {
                        Ok(Answer::Assigned { hides_unit: true, .. } | Answer::Defined { hides_unit: true, .. }) => {
                            row.note = format!("hides the unit {}", name);
                        }
                        Ok(_) => {}
                        Err(error) => {
                            // A row that failed leaves no value of an
                            // earlier run behind.
                            let _ = session.run_with(&format!("{} =", name), tables);
                            (row.note, row.failed) = (describe(&row.text, error.at, &error.message), true);
                        }
                    }
                }
                Ok(Reading::Curve { form, source, offset }) => {
                    row.kind = Kind::Curve { form: *form, source: source.clone(), offset: *offset };
                    if let Some(kept) = kept {
                        (row.note, row.failed) = kept;
                    }
                }
                Ok(Reading::Relation { links }) => {
                    row.kind = Kind::Relation { links: links.clone() };
                    if let Some(kept) = kept {
                        (row.note, row.failed) = kept;
                    }
                }
                Ok(Reading::Empty | Reading::Fixed { .. } | Reading::Figure(_)) => {}
            }
        }

        // Rows drawn as they stand come last, so they see every statement
        // whatever its place in the list. Such a row is evaluated again
        // only when something it reads changed. That is done on a thread of
        // the pool, from a snapshot of the session and the data sets, so a
        // costly row does not hold the frame; until it is finished the row
        // takes back what was set aside.
        let volatile = *revision;
        let pool = Arc::clone(&self.pool);
        // One snapshot serves every row that is started in this run.
        let mut snapshot: Option<(Arc<Session>, SharedTables)> = None;
        for (row, reading) in self.rows.iter_mut().zip(&readings) {
            let Ok(Reading::Figure(request)) = reading else { continue };
            let signature = figure_signature(session, notation, request, volatile);
            if let Some(held) = row.stash.take() {
                (row.kind, row.note, row.failed) = held;
            }
            if row.evaluated == Some(signature) {
                continue;
            }
            row.evaluated = Some(signature);
            let (frozen, shelf) =
                snapshot.get_or_insert_with(|| (Arc::new(Session::clone(session)), tables.snapshot())).clone();
            let (request, text, shown) = (request.clone(), row.text.clone(), *notation);
            row.once = Some(pool.spawn(move |stop: &Stop| -> Once {
                match figure::build(&request, &frozen, &*shelf, &shown, Limits::background(stop.flag())) {
                    Ok((figure, note)) => (Kind::Figure(figure), note, false),
                    // A figure states the offset of a failure in the row.
                    Err((Some(at), message)) => (Kind::Plain, describe(&text, at, &message), true),
                    Err((None, message)) => (Kind::Plain, message, true),
                }
            }));
        }
        for (row, reading) in self.rows.iter_mut().zip(&readings) {
            let Ok(Reading::Fixed { source, offset, shape }) = reading else { continue };
            let signature = fixed_signature(session, notation, source, *shape, volatile);
            if let Some(held) = row.stash.take() {
                (row.kind, row.note, row.failed) = held;
            }
            if row.evaluated == Some(signature) {
                continue;
            }
            row.evaluated = Some(signature);
            let (frozen, shelf) =
                snapshot.get_or_insert_with(|| (Arc::new(Session::clone(session)), tables.snapshot())).clone();
            let (source, offset, shape) = (source.clone(), *offset, *shape);
            let (text, shown) = (row.text.clone(), *notation);
            row.once = Some(pool.spawn(move |stop: &Stop| -> Once {
                match fixed(&frozen, &*shelf, &shown, &source, shape, Limits::background(stop.flag())) {
                    // A value without points has a note and no picture.
                    Ok((at, note)) if at.is_empty() => (Kind::Plain, note, false),
                    Ok((at, note)) => (Kind::Points { at, shape }, note, false),
                    Err((Some(at), message)) => (Kind::Plain, describe(&text, offset + at, &message), true),
                    Err((None, message)) => (Kind::Plain, message, true),
                }
            }));
        }

        // With every statement run, the names a row reads and nothing sets
        // are known.
        for (row, reading) in self.rows.iter_mut().zip(&readings) {
            let mut missing = Vec::new();
            match reading {
                Ok(Reading::Curve { form, source, .. }) => {
                    note_missing(session, source, &[form.variable()], &mut missing);
                }
                Ok(Reading::Relation { links }) => {
                    for link in links {
                        note_missing(session, &link.source, &["x", "y"], &mut missing);
                    }
                }
                Ok(Reading::Fixed { source, .. }) => note_missing(session, source, &[], &mut missing),
                Ok(Reading::Figure(request)) => {
                    // The first argument is an expression of x; the rest
                    // are places.
                    for (k, (source, _)) in request.args().iter().enumerate() {
                        let locals: &[&str] = if k == 0 { &["x"] } else { &[] };
                        note_missing(session, source, locals, &mut missing);
                    }
                }
                Ok(Reading::Statement(_)) => {
                    // The body of a function is read when it is called.
                    if let Some(target) = object::target(&row.text).filter(|target| target.plain) {
                        note_missing(session, target.rhs, &[], &mut missing);
                    }
                }
                _ => {}
            }
            row.missing = missing;
        }

        // A curve or a relation is traced again only when something it
        // reads changed. A trace in progress for an unchanged row goes on.
        let stamp = *revision;
        for row in &mut self.rows {
            let signature = picture_signature(session, &row.kind, &row.range, stamp);
            if signature != row.signature {
                (row.job, row.fresh) = (None, false);
                row.detail.expire();
                row.signature = signature;
            }
        }

        // A row that was evaluated before this line is reached shows its
        // result in the frame that asked for it.
        self.collect();
        if ran {
            *revision += 1;
        }
        self.revision = *revision;
        ran
    }

    /// Declares the view, filling the container it is called in: the list
    /// panel, a handle that sets its width, and the drawing area. The panel
    /// of the axes edits `notation`. Returns true when the button of the
    /// unit of angles was pressed; the unit belongs to the session, which
    /// the caller changes.
    pub fn build(&mut self, frame: &mut Frame<'_>, notation: &mut Notation) -> bool {
        frame.ui.set_panel_width(self.panel);
        // A trace in progress is continued on the next frame, whether or
        // not input arrives, and a value that is awaited is looked for.
        if self.pending || self.awaited {
            frame.ui.request_frame();
        }
        let margin = frame.ui.m(frame.ui.theme.panel_margin);
        let gap = frame.ui.m(frame.ui.theme.gap);
        let h = frame.ui.m(frame.ui.theme.row_height);
        let (panel, border) = (frame.ui.theme.panel, frame.ui.theme.border);

        frame.begin(Style::row().grow(1.0).shrink(1.0));
        frame.begin_frame(Style::column().width_px(frame.ui.m(self.panel)).padding(margin).gap(gap), panel, border);
        frame.ui.begin_scope("graph");

        frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
        if frame.icon_button("add", Icon::Add) {
            self.record();
            let at = self.rows.len();
            self.focus = Some(self.insert_row(at, String::new()));
        }
        let settings = self.settings(frame, notation);
        let probing = self.probe_panel(frame);
        // Shows the unit of angles of the session as of the last run.
        let flipped = frame.button(if self.angles == Angles::Degrees { "deg" } else { "rad" });
        frame.spacer(1.0);
        frame.begin_disabled(self.view.is_none());
        if frame.button("Home view") {
            self.view = None;
        }
        frame.end_disabled();
        frame.end();

        frame.begin_scroll("rows", Style::column().grow(1.0).shrink(1.0).gap(gap));
        let typed = self.list(frame);
        frame.end_scroll();
        self.shortcuts(frame, settings || probing, typed);
        frame.ui.end_scope();
        frame.end();

        let moved = frame.splitter("graph.split", true);
        if moved != 0.0 {
            let width = self.panel + moved / frame.ui.scale().max(0.1);
            self.panel = width.clamp(PANEL_RANGE.0, PANEL_RANGE.1);
        }
        frame.custom(VIEW, Style::row().grow(1.0).shrink(1.0));
        frame.end();
        self.navigate(frame);
        flipped
    }

    /// Declares the rows: a handle, the colour, the visibility, the text,
    /// the line style and a button that removes the row. Under them stand,
    /// each where the row has it: the slider of a row that sets a number,
    /// the two limits of the parameter of a curve over t or theta, the
    /// offer of sliders for names nothing sets, and the note of the row.
    ///
    /// A slider that is moved rewrites the number in its row. While curves
    /// are still being traced the number waits and the slider is ahead of
    /// it.
    ///
    /// An action on the list is applied behind the rows, after the list as
    /// it stood was recorded as a step of the history. Returns true when a
    /// text of the list changed in this frame.
    fn list(&mut self, frame: &mut Frame<'_>) -> bool {
        let h = frame.ui.m(frame.ui.theme.row_height);
        let gap = frame.ui.m(frame.ui.theme.gap);
        let dim = frame.ui.theme.text_dim;
        let line = frame.fonts.line_height(FontId::Mono, frame.ui.font_px());
        let indent = frame.ui.m(14.0) + gap;

        // Rows with a range or a note are higher than the others; a handle
        // is told how high every row is.
        let extents: Vec<f32> = self.rows.iter().map(|row| row.extent(h, line, gap)).collect();
        let defaults = default_span(self.angles);
        // Curves were still being traced when the last frame was prepared,
        // or a value was still being evaluated.
        let busy = self.pending || self.awaited;
        let dt = frame.ui.frame_dt() as f64;
        let focus = self.focus.take();
        let (mut moved, mut removed, mut added) = (None, None, None);
        let (mut recolored, mut toggled, mut styled) = (None, None, None);
        let (mut edited, mut bounded) = (false, false);
        let mut offered: Option<(usize, String)> = None;
        // A limit of a parameter and the limits of a slider that were edited
        // in this frame, each with the value it had before.
        let mut reranged: Option<(usize, usize, String)> = None;
        let mut relimited: Option<(usize, SliderRange)> = None;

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
            let style = row.effective_style();
            if frame.button_flat(style.name()) {
                styled = Some((index, style.next()));
            }
            if frame.icon_button("remove", Icon::Close) {
                removed = Some(index);
            }
            frame.end();

            // A row that sets a name to one number has a slider for it.
            if let (Kind::Statement(name), Some(value), false) = (&row.kind, row.param, row.failed) {
                // A number typed into the row wins over a slider that waits.
                if changed {
                    row.ahead = false;
                }
                if !row.ahead {
                    row.knob = value;
                    if !row.playing {
                        row.phase = value;
                    }
                }
                let mut knob = row.knob;
                let limits = row.slider;
                let slid = frame.param_slider("slider", &mut knob, &mut row.slider, &mut row.playing);
                if ordered(row.slider) != ordered(limits) {
                    relimited = Some((index, limits));
                }
                if slid {
                    row.phase = knob;
                } else if row.playing {
                    knob = sweep(&row.slider, &mut row.phase, &mut row.heading, dt);
                }
                (row.knob, row.ahead) = (knob, knob != value);
                // The row takes the value once the curves of the value
                // before are traced, so a costly picture is finished and
                // shown before the next one is begun.
                if row.ahead && !busy {
                    row.text = format!("{} = {}", name, number(knob, 12));
                    row.ahead = false;
                    edited = true;
                }
            }

            // An empty limit shows the default it stands for.
            if let Some(variable) = row.parameter() {
                frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
                frame.strut(indent - gap);
                frame.label_dim(variable);
                let limit = Style::row().grow(1.0).shrink(1.0).min_w(frame.ui.m(32.0)).height_px(h);
                let before = row.range.clone();
                let from = frame.text_line("from", &mut row.range[0], defaults[0], limit).0;
                frame.label_dim("to");
                let to = frame.text_line("to", &mut row.range[1], defaults[1], limit).0;
                frame.end();
                let limited = from || to;
                let which = [from, to].iter().position(|changed| *changed);
                if let (true, Some(k)) = (reranged.is_none(), which) {
                    reranged = Some((index, k, before[k].clone()));
                }
                // The session is as it was, so the rows are not run again;
                // the curve alone is traced for its new range.
                if limited {
                    (row.job, row.fresh) = (None, false);
                    row.detail.expire();
                    bounded = true;
                }
            }

            // A name the row reads and nothing sets can be given a slider.
            // The scope keeps the names apart from the widgets of the row.
            if !row.missing.is_empty() {
                frame.ui.begin_scope("offer");
                frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
                frame.strut(indent - gap);
                frame.label_dim("add slider");
                for name in row.missing.iter().take(OFFERED) {
                    if frame.button_flat(name) {
                        offered = Some((index, name.clone()));
                    }
                }
                frame.end();
                frame.ui.end_scope();
            }

            if !row.note.is_empty() {
                let color = if row.failed { ERROR_TEXT } else { dim };
                frame.begin(Style::row().height_px(line));
                frame.strut(indent);
                let fill = Style::row().grow(1.0).shrink(1.0).height_px(line);
                frame.label_mono(&row.note, color, TextAlign::Left, fill);
                frame.end();
            }
            frame.ui.end_scope();
        }

        // An edit of a range or of slider limits is a step of the list. The
        // rows hold the edit already; the step is given the value before.
        if let Some((index, k, before)) = reranged {
            let id = self.rows[index].id;
            self.record_edit(Field::Range(id, k), |step| step.rows[index].range[k] = before);
        }
        if let Some((index, before)) = relimited {
            let id = self.rows[index].id;
            self.record_edit(Field::Slider(id), |step| step.rows[index].slider = before);
        }

        // A drag is one step however many rows it passes: its first move
        // records the list, the later ones do not.
        if !frame.ui.pointer_held() {
            self.dragged = None;
        }
        let grabbed = moved.map(|(from, _)| self.rows[from].id);
        let begun = grabbed.is_some() && grabbed != self.dragged;
        let acted = recolored.is_some() || toggled.is_some() || styled.is_some() || removed.is_some();
        if begun || acted || added.is_some() || offered.is_some() {
            self.record();
        }

        if let Some((index, color)) = recolored {
            self.rows[index].color = color;
        }
        if let Some(index) = toggled {
            self.rows[index].visible ^= true;
            self.marked = false;
        }
        if let Some((index, style)) = styled {
            self.rows[index].style = Some(style);
            // A probe reads a list of points only while it is joined.
            self.probed = false;
        }
        if let Some((from, to)) = moved {
            self.dragged = grabbed;
            let row = self.rows.remove(from);
            self.rows.insert(to.min(self.rows.len()), row);
            self.dirty = true;
        } else if let Some(index) = removed {
            self.rows.remove(index);
            self.dirty = true;
        }
        // Enter opens a row below the one it was pressed in.
        if let Some(index) = added {
            self.focus = Some(self.insert_row(index, String::new()));
        }
        // A slider is a row of its own, below the row that asked for it.
        if let Some((index, name)) = offered {
            self.insert_row(index + 1, format!("{} = 1", name));
        }
        if self.rows.is_empty() {
            self.insert_row(0, String::new());
        }
        self.dirty |= edited;

        // A list without a text says what it takes.
        if self.rows.iter().all(|row| row.text.trim().is_empty()) {
            frame.hint("A row is a curve, a point or a line of the session: y = sin(a x), (cos(t), sin(t)), a = 2.");
            frame.hint("A relation between x and y is a curve or a filled region: x^2 + y^2 = 4, y < sin(x).");
            frame.hint("Inequalities are joined by and, or and not: x > 0 and y > 0, not (x^2 + y^2 < 1).");
            frame.hint("A row that sets a number has a slider; its play button moves the value back and forth.");
            frame.hint("tangent(sin(x), 1) draws a tangent; area(sin(x), 0, pi) fills an area and states its integral.");
            frame.hint("(col(d, 1), col(d, 2)) shows two columns of the data set d as points; the style button joins them.");
            frame.hint("A curve over t or theta has its range under the row. An empty limit is the default: 0 and one turn.");
            frame.hint("Control Z takes back a change of the list and Control Y repeats it.");
        }
        edited || bounded
    }

    /// Declares the button of the view settings and, while it is open, the
    /// panel that floats under it: the scales, the ticks and the labels of
    /// the axes, and the notation values are written in. Returns true while
    /// the panel is open.
    fn settings(&mut self, frame: &mut Frame<'_>, notation: &mut Notation) -> bool {
        let pad = frame.ui.m(frame.ui.theme.group_padding);
        let gap = frame.ui.m(frame.ui.theme.gap);
        let panel = Style::column().width_px(frame.ui.m(SETTINGS_WIDTH)).padding(pad).gap(gap);
        let open = frame.begin_popover("Axes", panel);
        if open {
            if frame.toggle("Equal scale", &mut self.equal) && self.equal {
                if let Some(view) = self.view {
                    let scale = view.scale().0;
                    self.view = Some(View::new(view.center(), (scale, scale)).with_log(self.log));
                }
            }
            frame.toggle("X ticks in pi", &mut self.pi_ticks);
            let mut log = self.log;
            frame.toggle("Log X axis", &mut log[0]);
            frame.toggle("Log Y axis", &mut log[1]);
            if log != self.log {
                // The view is stated in the coordinates of the axes as they
                // were, so it is given up for the home view.
                (self.log, self.view, self.marked) = (log, None, false);
            }
            if frame.toggle("Special points", &mut self.points) {
                self.marked = false;
            }
            frame.begin_disabled(self.pins.is_empty());
            if frame.button("Clear pins") {
                self.pins.clear();
            }
            frame.end_disabled();
            frame.hint("A click on a point the pointer names pins its label; a click on a pinned point removes it.");
            let before = self.labels.clone();
            let edits = [
                frame.text_edit("X label", &mut self.labels[0]),
                frame.text_edit("Y label", &mut self.labels[1]),
            ];
            if let Some(k) = edits.iter().position(|changed| *changed) {
                self.record_edit(Field::Label(k), |step| step.labels[k] = before[k].clone());
            }
            frame.toggle("Inset", &mut self.inset);
            frame.begin_disabled(!self.inset);
            frame.slider_u32("Inset zoom", &mut self.inset_zoom, 2, 100, "x");
            frame.end_disabled();
            // The notation of the workspace, as the console panel states it.
            let mut polar = notation.form == format::Form::Polar;
            if frame.toggle("Polar form", &mut polar) {
                notation.form = if polar { format::Form::Polar } else { format::Form::Cartesian };
            }
            let mut j = notation.imaginary == format::ImaginaryUnit::J;
            if frame.toggle("Imaginary unit j", &mut j) {
                notation.imaginary = if j { format::ImaginaryUnit::J } else { format::ImaginaryUnit::I };
            }
            frame.slider_u32("Digits", &mut notation.digits, format::DIGITS_RANGE.0, format::DIGITS_RANGE.1, "");
            frame.hint("With independent axes Shift with the wheel zooms x alone and Control y alone.");
            frame.hint("The inset shows the surroundings of the newest probe, or the centre of the view.");
        }
        frame.end_popover();
        open
    }

    /// Applies the undo and redo chords to the list: control Z steps back,
    /// control Y and control shift Z forward again. `modal` tells that the
    /// panel of view settings is open, which keeps the list as it is, and
    /// `typed` that a text of the list changed in this frame.
    fn shortcuts(&mut self, frame: &Frame<'_>, modal: bool, typed: bool) {
        let (press, redo) = match (frame.ui.chord(KEY_Z), frame.ui.chord(KEY_Y)) {
            (Some(press), _) => (press, press.mods.shift),
            (None, Some(press)) => (press, true),
            (None, None) => return,
        };
        // An editable line in focus has the chord first. The press reaches
        // the list when the line made nothing of it, and a key held down
        // does not carry on from the text into the list.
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

    /// View the area is shown through: that of the operator when there is
    /// one, the home view otherwise.
    fn view_in(&self, rect: Rect) -> View {
        self.view.unwrap_or_else(|| {
            // A logarithmic axis is centred on one and shows a few decades.
            let width = rect.w.max(1.0) as f64;
            let scale = |log: bool| width / if log { HOME_DECADES } else { HOME_SPAN };
            View::new((0.0, 0.0), (scale(self.log[0]), scale(self.log[1]))).with_log(self.log)
        })
    }

    /// Applies the pan and zoom gestures of this frame, read against the
    /// area of the previous one.
    fn navigate(&mut self, frame: &mut Frame<'_>) {
        let Some(rect) = frame.ui.custom_rect(VIEW) else { return };
        if rect.w < 1.0 || rect.h < 1.0 {
            return;
        }
        let start = self.view_in(rect);
        let mut view = start;
        // A left press on a probe takes hold of it; anywhere else it pans.
        // What was grabbed is decided at the press and held for the drag.
        match frame.ui.custom_drag(VIEW, MouseButton::Left) {
            Some(drag) => {
                let at = rect.x as f64 + (drag.x * rect.w) as f64;
                if drag.started {
                    self.held = self.probe_near(rect, start, at, frame.ui.m(probe::GRAB) as f64);
                    // A press beside every probe may turn out to be a click.
                    if self.held.is_none() {
                        self.begin_click((at, rect.y as f64 + (drag.y * rect.h) as f64));
                    }
                }
                match self.held {
                    Some(index) => self.move_probe(rect, start, index, at),
                    None => {
                        if let Some((dx, dy)) = frame.ui.custom_pan(VIEW, MouseButton::Left) {
                            view = view.panned(dx, dy);
                            self.note_travel(dx.abs() + dy.abs());
                        }
                    }
                }
            }
            None => {
                self.held = None;
                self.end_click(&*frame.ui, rect, start);
            }
        }
        // The position and the modifiers are read before the wheel, which
        // is consumed.
        let (pointer, mods) = (frame.ui.custom_hover(VIEW), frame.ui.mods());
        let wheel = frame.ui.custom_wheel(VIEW);
        if let (Some((fx, fy)), Some((_, notches))) = (pointer, wheel) {
            let factor = ZOOM_STEP.powf(notches as f64);
            let factors = match (self.equal, mods.shift, mods.ctrl) {
                (false, true, _) => (factor, 1.0),
                (false, false, true) => (1.0, factor),
                _ => (factor, factor),
            };
            view = view.zoomed(rect, (rect.x + fx * rect.w, rect.y + fy * rect.h), factors);
        }
        if view != start {
            self.view = Some(view);
        }

        // A right press pins a probe to the abscissa under the pointer, or
        // removes the probe it lands on. The button holds a drag of its own
        // until it is released, so the call is made on every frame; only
        // the press itself acts.
        if let Some(press) = frame.ui.custom_drag(VIEW, MouseButton::Right) {
            if press.started {
                let at = rect.x as f64 + (press.x * rect.w) as f64;
                let grab = frame.ui.m(probe::GRAB) as f64;
                self.toggle_probe(rect, start, at, grab);
            }
        }
    }

    /// Starts a task for every curve and relation that was not traced for
    /// the area the last layout reserved and the view, or not since the
    /// session changed, and waits a few milliseconds for the tasks that
    /// run; see `SLICE`. Called after the layout pass and before `draw`.
    pub fn prepare(&mut self, ui: &Ui, session: &Session, tables: &dyn Tables) {
        self.pending = false;
        let Some(rect) = ui.custom_rect(VIEW) else { return };
        if rect.w < 8.0 || rect.h < 8.0 || self.dirty {
            return;
        }
        let target = (rect, self.view_in(rect));
        let deadline = Instant::now() + self.slice;
        // Every row that waits is looked at once without waiting, which
        // starts its task, so the pictures are traced beside each other.
        // The share of the frame is then spent waiting for them in turns.
        // The tasks started in this pass share one snapshot of the session
        // and of the data sets, taken when the first of them is started.
        let mut snapshot = Snapshot::of(session, tables);
        let mut finished = false;
        let mut until = Instant::now();
        let waiting = loop {
            let mut waiting = false;
            for row in self.rows.iter_mut().filter(|row| row.stale(target)) {
                row.advance(target, &mut snapshot, until.min(deadline));
                let left = row.stale(target);
                (waiting, finished) = (waiting | left, finished | !left);
            }
            if !waiting || Instant::now() >= deadline {
                break waiting;
            }
            until = Instant::now() + TURN;
        };
        self.pending = waiting;
        // The special points belong to the pictures, and are read off again
        // when one of those changed.
        if finished || !self.marked {
            self.find_marks(target, session, tables);
            self.probed = false;
        }
        if !self.probed {
            self.read_probes(session, tables);
        }
        // The inset is traced in what the pictures of the plane left of the
        // share of the frame, and waits while one of those is unfinished.
        if !self.pending {
            self.pending = self.trace_detail(ui, target, &mut snapshot, deadline);
        }
        self.read_out(ui, target, session, tables);
    }

    /// Draws the grid and the visible rows into the area reserved by
    /// `build`. Does nothing when the last declared frame reserved none.
    pub fn draw(&self, ui: &Ui, fonts: &mut FontSystem, list: &mut DrawList) {
        let Some(rect) = ui.custom_rect(VIEW) else { return };
        if rect.w < 8.0 || rect.h < 8.0 {
            return;
        }
        let t = &ui.theme;
        let view = self.view_in(rect);
        list.fill_rect(rect, t.data_background);
        list.push_clip(rect);
        let style = GridStyle {
            font_px: ui.font_px(),
            spacing: ui.m(80.0),
            hair: ui.line(1.0),
            minor: t.grid_minor,
            line: t.grid_major,
            axis: t.border_strong,
            text: t.text_dim,
        };
        view.grid(rect, list, fonts, &style, self.pi_ticks, [self.labels[0].as_str(), self.labels[1].as_str()]);

        self.draw_rows(ui, list, rect, view, false);
        self.draw_probes(ui, fonts, list, rect, view);
        self.draw_marks(ui, fonts, list, rect, view);
        self.draw_inset(ui, fonts, list, rect, view);
        list.pop_clip();
    }

    /// Draws the visible rows through a view into an area. The caller has
    /// the clip of the area in place. With `detail` the area is the inset:
    /// a curve then shows the picture traced for the inset.
    fn draw_rows(&self, ui: &Ui, list: &mut DrawList, rect: Rect, view: View, detail: bool) {
        // Slanted lines are not snapped to pixels, so the thickness is left
        // fractional.
        let k = ui.scale().max(0.5);
        let thickness = (2.0 * k).max(1.0);
        for row in self.rows.iter().filter(|row| row.visible) {
            let line_style = row.effective_style();
            // A stroke is drawn longer than stated by its thickness, which
            // the gaps make room for and which turns a short one into a dot.
            let pattern = match line_style {
                LineStyle::Line => None,
                LineStyle::Dash => Some((7.0 * k, 5.0 * k + thickness)),
                LineStyle::Dots => Some((0.5, 3.0 * thickness)),
            };
            if !row.fill.is_empty() {
                fill_region(list, rect, &row.fill, row.frame, view, row.color.with_alpha(FILL_ALPHA));
            }
            // A relation has one picture, which the inset shows moved.
            let (path, frame) = match (&row.kind, detail) {
                (Kind::Curve { .. }, true) => row.detail.picture(),
                _ => (&row.path, row.frame),
            };
            match &row.kind {
                Kind::Curve { .. } | Kind::Relation { .. } => match frame {
                    // A path traced for another area or view is moved to
                    // this one until its trace is finished.
                    Some((area, traced)) if (area, traced) != (rect, view) => {
                        let moved: Vec<(f64, f64)> = path
                            .iter()
                            .map(|p| {
                                let (x, y) = traced.data(area, p.0, p.1);
                                view.px(rect, x, y)
                            })
                            .collect();
                        stroke(list, rect, &moved, thickness, row.color, pattern)
                    }
                    _ => stroke(list, rect, path, thickness, row.color, pattern),
                },
                Kind::Points { at, shape } => {
                    let px: Vec<(f64, f64)> = at.iter().map(|p| view.px(rect, p.0, p.1)).collect();
                    if *shape == Shape::Marks && (px.len() < 2 || line_style == LineStyle::Dots) {
                        let side = (6.0 * k).round();
                        let inside = |p: &&(f64, f64)| p.0.is_finite() && p.1.is_finite() && rect.contains(p.0 as f32, p.1 as f32);
                        let stride = px.len().div_ceil(MAX_SHOWN).max(1);
                        for p in px.iter().step_by(stride).filter(inside) {
                            let corner = ((p.0 as f32 - side * 0.5).round(), (p.1 as f32 - side * 0.5).round());
                            list.fill_rect(Rect::new(corner.0, corner.1, side, side), row.color);
                        }
                        continue;
                    }
                    stroke(list, rect, &px, thickness, row.color, pattern);
                    if *shape == Shape::Vector {
                        head(list, rect, px[0], px[1], thickness, 9.0 * k, row.color);
                    }
                }
                Kind::Figure(figure) => figure.draw(list, rect, view, thickness, row.color, pattern),
                _ => {}
            }
        }
    }
}

/// Fills the triangles of a region. `corners` holds three pixel positions
/// for each, in pixels of the area and view `traced`; where that is not the
/// area and view on screen they are moved to it. A triangle that lies
/// outside the area, or reaches so far beyond it that single precision
/// could not place it, is left out.
fn fill_region(
    list: &mut DrawList,
    rect: Rect,
    corners: &[(f64, f64)],
    traced: Option<(Rect, View)>,
    view: View,
    color: Color,
) {
    let moved = traced.filter(|frame| *frame != (rect, view));
    let mut shown: Vec<(f32, f32)> = Vec::with_capacity(corners.len());
    for triangle in corners.chunks_exact(3) {
        let mut px = [(0.0f32, 0.0f32); 3];
        for (slot, corner) in px.iter_mut().zip(triangle) {
            let p = match moved {
                Some((area, old)) => {
                    let (x, y) = old.data(area, corner.0, corner.1);
                    view.px(rect, x, y)
                }
                None => *corner,
            };
            *slot = (p.0 as f32, p.1 as f32);
        }
        let (xs, ys) = (px.map(|p| p.0), px.map(|p| p.1));
        let low = |v: [f32; 3]| v[0].min(v[1]).min(v[2]);
        let high = |v: [f32; 3]| v[0].max(v[1]).max(v[2]);
        // A position that is not a number fails both tests.
        let seen = high(xs) >= rect.x && low(xs) <= rect.right() && high(ys) >= rect.y && low(ys) <= rect.bottom();
        let near = px.iter().all(|p| p.0.abs() < FAR && p.1.abs() < FAR);
        if seen && near {
            shown.extend_from_slice(&px);
        }
    }
    list.fill_triangles(&shown, color);
}

/// Draws a chain of pixel positions, broken where an entry is not a number.
/// `pattern` is the drawn and the skipped length of a dashed line in pixels.
fn stroke(
    list: &mut DrawList,
    rect: Rect,
    points: &[(f64, f64)],
    thickness: f32,
    color: Color,
    pattern: Option<(f32, f32)>,
) {
    // Distance into the period of the pattern, carried along a run.
    let mut phase = 0.0f32;
    for pair in points.windows(2) {
        if pair[0].0.is_nan() || pair[1].0.is_nan() {
            phase = 0.0;
            continue;
        }
        let Some((from, to, _)) = clip_segment(rect, pair[0], pair[1]) else { continue };
        let Some((on, off)) = pattern else {
            list.line_aa(from.0, from.1, to.0, to.1, thickness, color);
            continue;
        };
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = (dx * dx + dy * dy).sqrt();
        if !(length > 0.0) {
            continue;
        }
        let (ux, uy) = (dx / length, dy / length);
        let (period, mut t) = (on + off, 0.0f32);
        // The segment is clipped, so its length is bounded; the count bounds
        // the loop where a step is lost to rounding.
        for _ in 0..20_000 {
            if t >= length {
                break;
            }
            let drawn = phase < on;
            let step = (if drawn { on - phase } else { period - phase }).min(length - t).max(1.0e-3);
            if drawn {
                let (a, b) = ((from.0 + ux * t, from.1 + uy * t), (from.0 + ux * (t + step), from.1 + uy * (t + step)));
                list.line_aa(a.0, a.1, b.0, b.1, thickness, color);
            }
            t += step;
            phase = (phase + step) % period;
        }
    }
}

/// Draws the two barbs of an arrow at the end of a segment, when that end
/// is inside the area and the segment is longer than a barb.
fn head(list: &mut DrawList, rect: Rect, a: (f64, f64), b: (f64, f64), thickness: f32, size: f32, color: Color) {
    let Some((from, to, true)) = clip_segment(rect, a, b) else { return };
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = (dx * dx + dy * dy).sqrt();
    if length < size {
        return;
    }
    // Each barb is the reversed direction turned by twenty five degrees.
    let (ux, uy) = (dx / length, dy / length);
    for side in [1.0f32, -1.0] {
        let bx = -ux * 0.906 + side * uy * 0.423;
        let by = -side * ux * 0.423 - uy * 0.906;
        list.line_aa(to.0, to.1, to.0 + bx * size, to.1 + by * size, thickness, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::eval::NoTables;

    fn with_rows(lines: &[&str]) -> Graph {
        let mut graph = Graph::new(&Ini::new());
        graph.rows.clear();
        for line in lines {
            let at = graph.rows.len();
            graph.insert_row(at, line.to_string());
        }
        graph
    }

    #[test]
    fn rows_are_read_by_their_shape() {
        let session = Session::new();
        let form = |line: &str| match read(line, &session) {
            Ok(Reading::Curve { form, .. }) => Some(form),
            _ => None,
        };
        assert_eq!(form("y = sin(x)"), Some(Form::Explicit));
        assert_eq!(form("x = y^2"), Some(Form::Inverse));
        assert_eq!(form("2 x + 1"), Some(Form::Explicit));
        assert_eq!(form("(cos(t), sin(t))"), Some(Form::Parametric));
        assert_eq!(form("r = 1 + cos(theta)"), Some(Form::Polar));
        assert_eq!(form("sum(x^k, k, 0, 3)"), Some(Form::Explicit));
        // The variable of a sum is its own and makes no curve.
        assert_eq!(form("sum(t^2, t, 0, 3)"), None);

        assert!(matches!(read("r = 2", &session), Ok(Reading::Statement(name)) if name == "r"));
        assert!(matches!(read("f(x) = x^2", &session), Ok(Reading::Statement(name)) if name == "f"));
        assert!(matches!(read("(1, 2)", &session), Ok(Reading::Fixed { shape: Shape::Marks, .. })));
        assert!(matches!(read("vector((1, 2))", &session), Ok(Reading::Fixed { shape: Shape::Vector, .. })));
        assert!(matches!(read("  ", &session), Ok(Reading::Empty)));
        assert!(read("t = 3", &session).is_err());
        assert!(read("a =", &session).is_err());
        assert!(read("2 +", &session).is_err());
    }

    #[test]
    fn statement_rows_run_in_the_session_top_to_bottom() {
        let (mut session, mut revision) = (Session::new(), 0u64);
        let notation = Notation::default();
        let mut graph = with_rows(&["a = 2", "b = a + 1", "b", "(a, b)", "vector((1, 2))"]);
        assert!(graph.sync(&mut session, &NoTables, &notation, &mut revision));
        assert_eq!(revision, 1);
        assert_eq!(graph.rows[2].note, "= 3");
        assert!(matches!(&graph.rows[3].kind, Kind::Points { at, .. } if at[..] == [(2.0, 3.0)]));
        assert!(matches!(&graph.rows[4].kind, Kind::Points { at, .. } if at[..] == [(0.0, 0.0), (1.0, 2.0)]));
        // Nothing changed, so nothing runs.
        assert!(!graph.sync(&mut session, &NoTables, &notation, &mut revision));

        graph.rows[0].text = "a = 5".to_string();
        graph.invalidate();
        graph.sync(&mut session, &NoTables, &notation, &mut revision);
        assert_eq!(graph.rows[2].note, "= 6");
        assert_eq!(graph.owner("a = 1"), Some(1));
        assert_eq!(graph.owner("c = 1"), None);

        // A removed row gives its name up, and the row that read it fails.
        graph.rows.remove(0);
        graph.invalidate();
        graph.sync(&mut session, &NoTables, &notation, &mut revision);
        assert!(session.variables().iter().all(|(name, _)| name != "a" && name != "b"));
        assert!(graph.rows[0].failed);
    }

    #[test]
    fn relations_are_read_by_their_signs() {
        let session = Session::new();
        let signs = |line: &str| match read(line, &session) {
            Ok(Reading::Relation { links }) => Some(links.iter().map(|link| link.sign).collect::<Vec<Sign>>()),
            _ => None,
        };
        assert_eq!(signs("x^2 + y^2 = 4"), Some(vec![Sign::Equal]));
        assert_eq!(signs("y < sin(x)"), Some(vec![Sign::Less]));
        assert_eq!(signs("1 <= x^2 + y^2 < 4"), Some(vec![Sign::LessEqual, Sign::Less]));
        assert_eq!(signs("y = x y"), Some(vec![Sign::Equal]));
        assert_eq!(signs("sin(x) = cos(y)"), Some(vec![Sign::Equal]));
        assert_eq!(signs("x > 2"), Some(vec![Sign::Greater]));
        // Without x and y a comparison is a value, and an explicit curve
        // stays one.
        assert!(matches!(read("2 < 3", &session), Ok(Reading::Fixed { .. })));
        assert!(matches!(read("y = 2 x", &session), Ok(Reading::Curve { form: Form::Explicit, .. })));
        assert!(matches!(read("pi = 3", &session), Ok(Reading::Statement(name)) if name == "pi"));
        assert!(read("x < y = 2", &session).is_err());
        assert!(read("x^2 + y^2", &session).is_err());
        assert!(read("y <", &session).is_err());
    }

    #[test]
    fn relations_are_surveyed_into_curves_and_regions() {
        let (mut session, mut revision) = (Session::new(), 0u64);
        let mut graph = with_rows(&["x^2 + y^2 = 4", "y < x", "y - 1/x = 0"]);
        graph.sync(&mut session, &NoTables, &Notation::default(), &mut revision);
        let rect = Rect::new(0.0, 0.0, 400.0, 400.0);
        let far = Instant::now() + Duration::from_secs(3600);
        let mut survey = |row: &mut Row, view: View| {
            while row.stale((rect, view)) {
                row.advance((rect, view), &mut Snapshot::of(&session, &NoTables), far);
            }
            assert!(!row.failed, "{}", row.note);
        };
        let centred = View::new((0.0, 0.0), (40.0, 40.0));

        let circle = &mut graph.rows[0];
        survey(circle, centred);
        assert!(circle.fill.is_empty() && circle.path.len() > 80, "{}", circle.path.len());
        for p in circle.path.iter().filter(|p| !p.0.is_nan()) {
            let (x, y) = centred.data(rect, p.0, p.1);
            assert!((x.hypot(y) - 2.0).abs() < 1.0e-3, "{:?}", (x, y));
        }

        // Half of the area lies under the diagonal.
        let half = &mut graph.rows[1];
        survey(half, centred);
        let corner = |t: &[(f64, f64)]| (t[1].0 - t[0].0) * (t[2].1 - t[0].1) - (t[2].0 - t[0].0) * (t[1].1 - t[0].1);
        let area: f64 = half.fill.chunks_exact(3).map(|t| corner(t).abs() * 0.5).sum();
        assert!((area - 80_000.0).abs() < 400.0, "{}", area);
        assert_eq!(half.effective_style(), LineStyle::Dash);

        // The sign changes across the pole as well; no curve is drawn there.
        let shifted = View::new((0.03, 0.0), (40.0, 40.0));
        let hyperbola = &mut graph.rows[2];
        survey(hyperbola, shifted);
        assert!(hyperbola.path.len() > 40);
        for p in hyperbola.path.iter().filter(|p| !p.0.is_nan()) {
            let (x, y) = shifted.data(rect, p.0, p.1);
            assert!((x * y - 1.0).abs() < 0.05, "{:?}", (x, y));
        }
    }

    #[test]
    fn rows_that_set_a_number_slide_and_unset_names_are_offered_a_slider() {
        let (mut session, mut revision) = (Session::new(), 0u64);
        let mut graph = with_rows(&["a = 2.5", "b = a + 1", "y = a x + c", "x^2 + y^2 = d", "pi = 3", "(c, t0)"]);
        graph.sync(&mut session, &NoTables, &Notation::default(), &mut revision);
        assert_eq!(graph.rows[0].param, Some(2.5));
        assert!(graph.rows[0].slides() && !graph.rows[1].slides() && !graph.rows[4].slides());
        assert!(graph.rows[0].missing.is_empty() && graph.rows[1].missing.is_empty());
        assert_eq!(graph.rows[2].missing, ["c"]);
        assert_eq!(graph.rows[3].missing, ["d"]);
        assert_eq!(graph.rows[5].missing, ["c", "t0"]);
        // A row with a slider is one control row higher.
        assert_eq!(graph.rows[0].extent(20.0, 14.0, 4.0), 48.0);

        // A playing parameter stops at the steps and turns at the limits.
        let range = SliderRange { min: 0.0, max: 1.0, step: 0.25 };
        let (mut phase, mut heading) = (0.9, 1.0);
        assert_eq!(sweep(&range, &mut phase, &mut heading, SWEEP * 0.05), 1.0);
        assert_eq!(heading, 1.0);
        assert_eq!(sweep(&range, &mut phase, &mut heading, SWEEP * 0.1), 1.0);
        assert_eq!((phase, heading), (1.0, -1.0));
        assert_eq!(sweep(&range, &mut phase, &mut heading, SWEEP * 0.5), 0.5);
        let still = SliderRange { min: 1.0, max: 1.0, step: 0.0 };
        assert_eq!(sweep(&still, &mut phase, &mut heading, 1.0), 0.5);

        // Another view asks for a slider by name; a name that is set has one.
        let count = graph.rows.len();
        graph.add_slider("a");
        assert_eq!(graph.rows.len(), count);
        graph.add_slider("c");
        assert_eq!(graph.rows.last().map(|row| row.text.as_str()), Some("c = 1"));
    }

    #[test]
    fn list_actions_are_taken_back_and_typing_is_kept() {
        let mut graph = with_rows(&["a = 2", "y = a x"]);
        let ids: Vec<u32> = graph.rows.iter().map(|row| row.id).collect();

        graph.record();
        graph.rows.remove(0);
        graph.rows[0].text = "y = 3 x".to_string();
        graph.record();
        graph.rows[0].visible = false;

        graph.undo();
        assert!(graph.rows[0].visible);
        // The removed row is back as it was; the other keeps what was typed
        // since.
        graph.undo();
        assert_eq!(graph.rows.iter().map(|row| row.id).collect::<Vec<u32>>(), ids);
        assert_eq!((graph.rows[0].text.as_str(), graph.rows[1].text.as_str()), ("a = 2", "y = 3 x"));
        graph.undo();
        assert_eq!(graph.rows.len(), 2);

        graph.redo();
        assert_eq!(graph.rows.len(), 1);
        graph.redo();
        assert!(!graph.rows[0].visible);

        // A new action drops what could be repeated.
        graph.undo();
        graph.record();
        graph.rows[0].style = Some(LineStyle::Dash);
        graph.redo();
        assert!(graph.rows[0].visible && graph.rows[0].style == Some(LineStyle::Dash));

        // A move is taken back to the order before it.
        let mut graph = with_rows(&["1", "2", "3"]);
        graph.record();
        let row = graph.rows.remove(0);
        graph.rows.push(row);
        graph.undo();
        let texts: Vec<&str> = graph.rows.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts, ["1", "2", "3"]);
        assert!(graph.dirty);
    }

    #[test]
    fn edits_of_ranges_limits_and_labels_are_steps() {
        let mut graph = with_rows(&["(cos(t), sin(t))", "a = 2"]);
        let (curve, slider) = (graph.rows[0].id, graph.rows[1].id);
        // A field holds its edit when the step is recorded.
        graph.rows[0].range[1] = "6 pi".to_string();
        graph.record_edit(Field::Range(curve, 1), |step| step.rows[0].range[1] = String::new());
        // More typing in the same field joins the step.
        graph.rows[0].range[1] = "6 pi + 1".to_string();
        graph.record_edit(Field::Range(curve, 1), |step| step.rows[0].range[1] = "6 pi".to_string());
        graph.labels[0] = "f".to_string();
        graph.record_edit(Field::Label(0), |step| step.labels[0] = String::new());
        let limits = graph.rows[1].slider;
        graph.rows[1].slider.max = 50.0;
        graph.record_edit(Field::Slider(slider), |step| step.rows[1].slider = limits);

        graph.undo();
        assert_eq!(graph.rows[1].slider, limits);
        graph.undo();
        assert_eq!(graph.labels[0], "");
        graph.undo();
        assert_eq!(graph.rows[0].range[1], "");
        graph.redo();
        assert_eq!(graph.rows[0].range[1], "6 pi + 1");
        graph.redo();
        graph.redo();
        assert_eq!((graph.labels[0].as_str(), graph.rows[1].slider.max), ("f", 50.0));

        // A step that would change nothing is passed over.
        let mut graph = with_rows(&["y = x"]);
        graph.record();
        graph.rows[0].visible = false;
        graph.record_edit(Field::Label(1), |_| {});
        graph.undo();
        assert!(graph.rows[0].visible);

        // Limits out of order are the limits the slider makes of them.
        let swapped = SliderRange { min: 3.0, max: -1.0, step: -0.5 };
        assert_eq!(ordered(swapped), SliderRange { min: -1.0, max: 3.0, step: 0.5 });
    }

    #[test]
    fn curves_are_traced_again_only_when_something_they_read_changed() {
        let (mut session, mut revision) = (Session::new(), 0u64);
        let notation = Notation::default();
        let mut graph = with_rows(&["a = 2", "y = a x", "y = sin(x)", "(cos(t), sin(t))"]);
        graph.sync(&mut session, &NoTables, &notation, &mut revision);
        let mark = |graph: &mut Graph| graph.rows.iter_mut().for_each(|row| row.fresh = true);
        let fresh = |graph: &Graph| graph.rows[1..].iter().map(|row| row.fresh).collect::<Vec<bool>>();

        mark(&mut graph);
        graph.rows[0].text = "a = 3".to_string();
        graph.invalidate();
        graph.sync(&mut session, &NoTables, &notation, &mut revision);
        assert_eq!(fresh(&graph), [false, true, true]);

        // A limit of a parameter that reads the name counts as well.
        graph.rows[3].range[1] = "a".to_string();
        mark(&mut graph);
        graph.invalidate();
        graph.sync(&mut session, &NoTables, &notation, &mut revision);
        assert_eq!(fresh(&graph), [true, true, false]);
        mark(&mut graph);
        graph.rows[0].text = "a = 4".to_string();
        graph.invalidate();
        graph.sync(&mut session, &NoTables, &notation, &mut revision);
        assert_eq!(fresh(&graph), [false, true, false]);

        // A playing slider moves while the list is not declared, and the
        // row takes the value once nothing waits for the one before.
        graph.rows[0].playing = true;
        assert!(graph.animate(0.1, true));
        assert!(graph.rows[0].ahead && graph.rows[0].text == "a = 4" && !graph.dirty);
        assert!(graph.animate(0.1, false));
        assert!(!graph.rows[0].ahead && graph.rows[0].text != "a = 4" && graph.dirty);
        graph.rows[0].playing = false;
        assert!(!graph.animate(0.1, false));
    }

    #[test]
    fn conditions_joined_by_words_are_regions() {
        let (mut session, mut revision) = (Session::new(), 0u64);
        let source = |line: &str| match read(line, &session) {
            Ok(Reading::Relation { links }) => Some((links[0].source.clone(), links[0].sign)),
            _ => None,
        };
        assert_eq!(source("x > 0 and y > 0"), Some(("max((0) - (x), (0) - (y))".to_string(), Sign::Less)));
        let negated = source("not (x < 1 or y >= 2)");
        assert_eq!(negated, Some(("-(min((x) - (1), (2) - (y)))".to_string(), Sign::LessEqual)));
        assert_eq!(source("0 < x < 1 or y > 2").map(|found| found.0), Some("min(max((0) - (x), (x) - (1)), (2) - (y))".to_string()));
        assert!(read("x^2 + y^2 = 1 and x > 0", &session).is_err());
        assert!(matches!(read("1 < 2 and 3 < 4", &session), Ok(Reading::Fixed { .. })));

        // A quarter of the area lies in the first quadrant.
        let mut graph = with_rows(&["x > 0 and y > 0"]);
        graph.sync(&mut session, &NoTables, &Notation::default(), &mut revision);
        let target = (Rect::new(0.0, 0.0, 400.0, 400.0), View::new((0.0, 0.0), (40.0, 40.0)));
        let far = Instant::now() + Duration::from_secs(3600);
        let row = &mut graph.rows[0];
        while row.stale(target) {
            row.advance(target, &mut Snapshot::of(&session, &NoTables), far);
        }
        assert!(!row.failed, "{}", row.note);
        let corner = |t: &[(f64, f64)]| (t[1].0 - t[0].0) * (t[2].1 - t[0].1) - (t[2].0 - t[0].0) * (t[1].1 - t[0].1);
        let area: f64 = row.fill.chunks_exact(3).map(|t| corner(t).abs() * 0.5).sum();
        assert!((area - 40_000.0).abs() < 400.0, "{}", area);
        assert_eq!(row.effective_style(), LineStyle::Dash);
    }

    #[test]
    fn values_and_figures_are_evaluated_again_only_when_something_they_read_changed() {
        let (mut session, mut revision) = (Session::new(), 0u64);
        let notation = Notation::default();
        let mut graph = with_rows(&["a = 2", "b = 3", "a + 1", "area(a x, 0, 1)"]);
        graph.sync(&mut session, &NoTables, &notation, &mut revision);
        assert_eq!(graph.rows[2].note, "= 3");
        assert!(matches!(graph.rows[3].kind, Kind::Figure(_)));

        // A note written over stays while nothing the row reads changes.
        graph.rows[2].note = "kept".to_string();
        graph.rows[3].note = "kept".to_string();
        graph.rows[1].text = "b = 4".to_string();
        graph.invalidate();
        graph.sync(&mut session, &NoTables, &notation, &mut revision);
        assert_eq!((graph.rows[2].note.as_str(), graph.rows[3].note.as_str()), ("kept", "kept"));
        assert!(matches!(graph.rows[3].kind, Kind::Figure(_)));

        graph.rows[0].text = "a = 5".to_string();
        graph.invalidate();
        graph.sync(&mut session, &NoTables, &notation, &mut revision);
        assert_eq!(graph.rows[2].note, "= 6");
        assert!(graph.rows[3].note.starts_with("= 2.5"), "{}", graph.rows[3].note);

        // The notation is a part of the note.
        let wide = Notation { digits: 9, ..notation };
        graph.rows[2].note = "kept".to_string();
        graph.invalidate();
        graph.sync(&mut session, &NoTables, &wide, &mut revision);
        assert_eq!(graph.rows[2].note, "= 6");
    }

    #[test]
    fn rows_with_a_range_or_a_note_are_higher() {
        let (mut session, mut revision) = (Session::new(), 0u64);
        let mut graph = with_rows(&["y = x", "(cos(t), sin(t))"]);
        graph.sync(&mut session, &NoTables, &Notation::default(), &mut revision);
        assert_eq!(graph.rows[0].extent(20.0, 14.0, 4.0), 24.0);
        assert_eq!(graph.rows[1].extent(20.0, 14.0, 4.0), 48.0);
        graph.rows[0].note = "a note".to_string();
        assert_eq!(graph.rows[0].extent(20.0, 14.0, 4.0), 42.0);
    }

    #[test]
    fn empty_limits_are_one_turn_in_the_unit_of_angles() {
        let mut session = Session::new();
        let blank = [String::new(), "  ".to_string()];
        assert_eq!(span(&session, &blank), Ok((0.0, 2.0 * std::f64::consts::PI)));
        session.set_angles(Angles::Degrees);
        assert_eq!(span(&session, &blank), Ok((0.0, 360.0)));
        assert_eq!(span(&session, &["-1".to_string(), "2 + 2".to_string()]), Ok((-1.0, 4.0)));
        assert!(span(&session, &["1 m".to_string(), String::new()]).is_err());
        assert!(span(&session, &["t".to_string(), String::new()]).is_err());
    }

    #[test]
    fn costly_curves_are_traced_coarsely_over_the_whole_stretch() {
        let session = Session::new();
        let rect = Rect::new(0.0, 0.0, 900.0, 300.0);
        let view = View::new((0.0, 0.0), (45.0, 45.0));
        let range = [String::new(), String::new()];
        let far = Instant::now() + Duration::from_secs(3600);
        // Traces y over x on a pool of some threads; gives the curve and
        // whether it came out coarse.
        let whole = |source: &str, threads: usize| -> (Vec<(f64, f64)>, Result<bool, Fault>) {
            let pool = Arc::new(Pool::new(threads));
            let subject = Subject::Curve { form: Form::Explicit, source: source.to_string(), range: range.clone() };
            let share = Snapshot::of(&session, &NoTables).share();
            let done = Job::start(&pool, subject, (rect, view), share).wait(far).unwrap();
            (done.path, done.outcome)
        };
        let (plain, outcome) = whole("sin(x)", 0);
        assert_eq!(outcome, Ok(false));
        // The curve does not depend on the number of threads.
        assert!(whole("sin(x)", 3).0 == plain);

        let (path, costly) = whole("sum(k x, k, 1, 2000)", 2);
        assert_eq!(costly, Ok(true));
        // The last position stands at the right edge of the area.
        let last = path.iter().rev().find(|p| !p.0.is_nan()).unwrap();
        assert!((last.0 - 900.0).abs() < 1.0e-6, "{:?}", last);
    }
}