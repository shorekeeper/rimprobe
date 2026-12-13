//! Vector sum view: complex terms drawn tail to head on the complex plane.
//!
//! The terms come from the selected data set, either the rows of one column
//! or the cells of one row. The chain starts at the origin; the closing vector
//! from the origin to the end of the chain is the sum, so a set of terms that
//! ought to cancel shows its remainder as that vector.
//!
//! A row usually mixes quantities: a frequency beside the impedances that are
//! to be added. In row mode the terms are therefore the columns that share the
//! dimension of the last column, and the others are skipped.
//!
//! The terms are gathered while the frame is declared and drawn after the
//! layout pass into the rectangle the declaration reserved, like every
//! application drawn area.
//!
//! The diagram is a free canvas. Until the operator touches it the view fits
//! the chain and follows the size of the window; a drag or a wheel notch
//! freezes it at a centre and a scale of the operator's choosing, and a
//! change of the term selection or the fit button releases it again.

use crate::calc::complex::Complex;
use crate::calc::dimension::Dimension;
use crate::calc::format::{number, Notation};
use crate::calc::unit;
use crate::calc::value::{lost_digits, Value, LOSS_THRESHOLD};
use crate::data::{Convention, Dataset};
use crate::font::{FontId, FontSystem};
use crate::gui::layout::Style;
use crate::gui::{Frame, Ui};
use crate::plot::{GridStyle, Plane, PALETTE};
use crate::platform::MouseButton;
use crate::render::{Color, DrawList, Rect};

/// Scale factor of one wheel notch.
const ZOOM_STEP: f64 = 1.2;

/// Tag of the reserved drawing area.
const VIEW: u32 = 1;

/// Most terms that are labelled, and most that get an arrow head. Beyond
/// these the marks would cover the chain they describe.
const MAX_LABELS: usize = 16;
const MAX_HEADS: usize = 64;

/// Most segments drawn for one chain. A longer chain is drawn through every
/// n-th partial sum, which keeps its shape and its end point.
const MAX_SEGMENTS: usize = 4096;

pub struct VectorSum {
    /// Terms are the cells of one row instead of the rows of one column.
    by_row: bool,
    /// One based row or column, whichever the mode selects.
    index: u32,
    /// Terms of the current frame in the reading convention, in the coherent
    /// SI unit of `dim`.
    terms: Vec<Complex>,
    /// One label per term, or empty when there are too many to label.
    labels: Vec<String>,
    dim: Dimension,
    /// Line above the diagram.
    caption: String,
    /// Sum of the terms, and the corners of the box around every partial sum
    /// with the origin included. Valid after a successful gather.
    sum: Complex,
    bounds: ((f64, f64), (f64, f64)),
    /// Centre and scale chosen by the operator. `None` fits the chain.
    view: Option<((f64, f64), f64)>,
}

impl VectorSum {
    pub fn new() -> VectorSum {
        VectorSum {
            by_row: false,
            index: 1,
            terms: Vec::new(),
            labels: Vec::new(),
            dim: Dimension::NONE,
            caption: String::new(),
            sum: Complex::ZERO,
            bounds: ((0.0, 0.0), (0.0, 0.0)),
            view: None,
        }
    }

    /// Declares the side panel group that selects the terms.
    pub fn panel(&mut self, frame: &mut Frame<'_>, set: Option<&Dataset>) {
        if frame.begin_group("VECTOR SUM") {
            let mut mode = self.by_row as usize;
            if frame.combo("Terms from", &mut mode, &["Column", "Row"]) {
                self.by_row = mode == 1;
                self.view = None;
            }

            let limit = match set {
                Some(set) if self.by_row => set.rows(),
                Some(set) => set.columns().len(),
                None => 1,
            };
            let limit = limit.clamp(1, u32::MAX as usize) as u32;
            self.index = self.index.clamp(1, limit);
            frame.begin_disabled(limit < 2);
            let label = if self.by_row { "Row" } else { "Column" };
            if frame.slider_u32(label, &mut self.index, 1, limit, "") {
                self.view = None;
            }
            frame.end_disabled();

            frame.begin_disabled(self.view.is_none());
            if frame.button("Fit view") {
                self.view = None;
            }
            frame.end_disabled();
            frame.hint("A row adds the columns that share the unit of the last column.");
            frame.hint("Drag the diagram to move it, turn the wheel to zoom about the pointer.");
        }
        frame.end_group();
    }

    /// Declares the view, filling the container it is called in, and gathers
    /// the terms the drawing pass uses.
    pub fn build(
        &mut self,
        frame: &mut Frame<'_>,
        set: Option<&Dataset>,
        reading: Convention,
        notation: &Notation,
    ) {
        let pad = frame.ui.m(frame.ui.theme.padding);
        let problem = match set {
            Some(set) => self.gather(set, reading, notation).err(),
            None => Some("No data set is loaded. Its rows or columns are the terms of the sum.".to_string()),
        };

        if let Some(problem) = problem {
            frame.begin(Style::column().grow(1.0).shrink(1.0).padding(pad));
            frame.label_dim(&problem);
            frame.end();
            return;
        }
        frame.begin(Style::column().padding(pad));
        frame.label(&self.caption);
        frame.end();
        frame.ui.add_separator_row();
        frame.custom(VIEW, Style::row().grow(1.0).shrink(1.0));
        self.navigate(frame);
    }

    /// Plane the diagram is shown through: the view of the operator when
    /// there is one, the fitted chain otherwise.
    fn plane(&self, ui: &Ui, rect: Rect) -> Plane {
        match self.view {
            Some((center, scale)) => Plane::at(rect, center, scale),
            None => Plane::fit(rect, ui.m(36.0), self.bounds.0, self.bounds.1),
        }
    }

    /// Applies the pan and zoom gestures of this frame. They are read against
    /// the rectangle of the previous frame, which is the one on screen while
    /// the pointer moves.
    fn navigate(&mut self, frame: &mut Frame<'_>) {
        let Some(rect) = frame.ui.custom_rect(VIEW) else { return };
        let start = self.plane(&*frame.ui, rect);
        let mut plane = start;

        if let Some((dx, dy)) = frame.ui.custom_pan(VIEW, MouseButton::Left) {
            plane = plane.panned(dx, dy);
        }
        // The position has to be read before the wheel, which is consumed.
        let pointer = frame.ui.custom_hover(VIEW);
        let wheel = frame.ui.custom_wheel(VIEW);
        if let (Some((x, y)), Some((_, notches))) = (pointer, wheel) {
            let about = (rect.x + x * rect.w, rect.y + y * rect.h);
            plane = plane.zoomed(about, ZOOM_STEP.powf(notches as f64));
        }

        // A press without travel leaves the fitted view in place.
        if plane.center() != start.center() || plane.scale() != start.scale() {
            self.view = Some((plane.center(), plane.scale()));
        }
    }

    /// Reads the selected terms out of a set and writes the caption. Fails
    /// when a term or a partial sum is not finite, because such a chain has
    /// no extent to scale the plane by.
    fn gather(&mut self, set: &Dataset, reading: Convention, notation: &Notation) -> Result<(), String> {
        self.terms.clear();
        self.labels.clear();
        let columns = set.columns();

        let origin = if self.by_row {
            let row = (self.index as usize).clamp(1, set.rows()) - 1;
            let dim = columns.last().map_or(Dimension::NONE, |column| column.dim);
            for (c, column) in columns.iter().enumerate().filter(|(_, column)| column.dim == dim) {
                self.terms.push(set.value(row, c, reading).z);
                self.labels.push(column.name.clone());
            }
            self.dim = dim;
            format!("row {} of {}", row + 1, set.name)
        } else {
            let c = (self.index as usize).clamp(1, columns.len()) - 1;
            self.terms.extend((0..set.rows()).map(|row| set.value(row, c, reading).z));
            self.dim = columns[c].dim;
            if self.terms.len() <= MAX_LABELS {
                self.labels.extend((1..=self.terms.len()).map(|n| n.to_string()));
            }
            format!("column {} of {}", columns[c].name, set.name)
        };
        if self.labels.len() > MAX_LABELS {
            self.labels.clear();
        }

        // One pass yields the sum, the box around every partial sum and the
        // largest modulus met on the way, which measures the cancellation.
        let (mut sum, mut largest) = (Complex::ZERO, 0.0f64);
        let (mut min, mut max) = ((0.0f64, 0.0f64), (0.0f64, 0.0f64));
        for term in &self.terms {
            sum = sum + *term;
            if !sum.is_finite() {
                return Err(format!("{} holds values that are not finite", origin));
            }
            largest = largest.max(term.abs()).max(sum.abs());
            min = (min.0.min(sum.re), min.1.min(sum.im));
            max = (max.0.max(sum.re), max.1.max(sum.im));
        }
        (self.sum, self.bounds) = (sum, (min, max));

        let axes = if self.dim.is_none() {
            String::new()
        } else {
            let symbol = unit::shown(self.dim).map_or_else(|| self.dim.to_string(), |u| u.symbol.to_string());
            format!(", axes in {}", symbol)
        };
        let lost = lost_digits(largest, sum.abs());
        let note = if lost >= LOSS_THRESHOLD {
            format!(", cancellation lost {} digits", number(lost, 2))
        } else {
            String::new()
        };
        self.caption = format!(
            "{}: {} terms, sum {}{}{}",
            origin,
            self.terms.len(),
            notation.value(&Value::new(sum, self.dim)),
            axes,
            note
        );
        Ok(())
    }

    /// Draws the diagram into the area reserved by `build`. Does nothing when
    /// the last declared frame reserved none.
    pub fn draw(&self, ui: &Ui, fonts: &mut FontSystem, list: &mut DrawList) {
        let Some(rect) = ui.custom_rect(VIEW) else { return };
        if rect.w < 80.0 || rect.h < 80.0 || self.terms.is_empty() {
            return;
        }
        let t = &ui.theme;
        let font_px = ui.font_px();
        list.fill_rect(rect, t.data_background);
        list.push_clip(rect);

        let (plane, sum) = (self.plane(ui, rect), self.sum);
        plane.grid(list, fonts, &GridStyle {
            font_px,
            spacing: ui.m(72.0),
            hair: ui.line(1.0),
            minor: t.grid_minor,
            line: t.grid_major,
            axis: t.border_strong,
            text: t.text_dim,
        });

        // Diagonal lines are not snapped to pixels, so their thickness is
        // left fractional.
        let count = self.terms.len();
        let stride = count.div_ceil(MAX_SEGMENTS);
        let (thin, head) = ((1.5 * ui.scale()).max(1.0), ui.m(7.0));
        // Each segment is cut to the view before it is drawn. The label sits
        // beside the visible part, and the head is drawn only when the end of
        // the segment is in view.
        let (mut partial, mut tail) = (Complex::ZERO, (0.0f64, 0.0f64));
        for (k, term) in self.terms.iter().enumerate() {
            partial = partial + *term;
            if (k + 1) % stride != 0 && k + 1 != count {
                continue;
            }
            let tip = (partial.re, partial.im);
            let color = if stride == 1 { PALETTE[k % PALETTE.len()] } else { t.accent };
            if let Some((from, to, whole)) = plane.segment(tail, tip) {
                arrow(list, from, to, thin, head, color, whole && count <= MAX_HEADS);
                if let Some(label) = self.labels.get(k) {
                    label_beside(list, fonts, from, to, ui.m(9.0), label, font_px, color);
                }
            }
            tail = tip;
        }

        // The closing vector, drawn last so the remainder of a sum that
        // nearly cancels is not buried under the chain.
        if let Some((from, to, whole)) = plane.segment((0.0, 0.0), (sum.re, sum.im)) {
            arrow(list, from, to, (2.0 * ui.scale()).max(1.0), head * 1.3, t.monitor, whole);
            label_beside(list, fonts, from, to, -ui.m(9.0), "sum", font_px, t.monitor);
        }

        let origin = plane.to_px(0.0, 0.0);
        if rect.contains(origin.0, origin.1) {
            let dot = ui.line(4.0);
            list.fill_rect(Rect::new(origin.0 - dot * 0.5, origin.1 - dot * 0.5, dot, dot), t.text);
        }
        list.pop_clip();
    }
}

/// Draws a line with an optional two barbed head at its end. A segment
/// shorter than the head gets none: the barbs would be longer than the shaft.
fn arrow(
    list: &mut DrawList,
    from: (f32, f32),
    to: (f32, f32),
    thickness: f32,
    head: f32,
    color: Color,
    with_head: bool,
) {
    list.line_aa(from.0, from.1, to.0, to.1, thickness, color);
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = (dx * dx + dy * dy).sqrt();
    if !with_head || length < head * 1.5 {
        return;
    }

    // Each barb is the reversed direction turned by twenty five degrees.
    let (ux, uy) = (dx / length, dy / length);
    let (cosine, sine) = (0.906f32, 0.423f32);
    for side in [1.0f32, -1.0] {
        let bx = -ux * cosine + side * uy * sine;
        let by = -side * ux * sine - uy * cosine;
        list.line_aa(to.0, to.1, to.0 + bx * head, to.1 + by * head, thickness, color);
    }
}

/// Writes a label beside the middle of a segment, `offset` pixels along its
/// left normal; a negative offset selects the other side. Segments too short
/// to tell a side are left without one.
#[allow(clippy::too_many_arguments)]
fn label_beside(
    list: &mut DrawList,
    fonts: &mut FontSystem,
    from: (f32, f32),
    to: (f32, f32),
    offset: f32,
    text: &str,
    font_px: f32,
    color: Color,
) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = (dx * dx + dy * dy).sqrt();
    if length < 1.0 {
        return;
    }
    // Screen y points down, so the left normal of (dx, dy) is (dy, -dx).
    let x = (from.0 + to.0) * 0.5 + dy / length * offset;
    let y = (from.1 + to.1) * 0.5 - dx / length * offset;
    let width = fonts.measure(text, FontId::Ui, font_px);
    fonts.draw_text(
        list,
        (x - width * 0.5).round(),
        (y + font_px * 0.35).round(),
        text,
        FontId::Ui,
        font_px,
        color,
    );
}