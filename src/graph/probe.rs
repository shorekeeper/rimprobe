//! Probes: abscissae the operator pinned and what the rows read there.
//!
//! A probe belongs to an abscissa and not to a row or a sample. It is kept
//! as a data value, so it stays in place when the view moves and when an
//! axis changes its scale.
//!
//! Two kinds of rows are read. A curve y over x is evaluated at the
//! abscissa. A chain of points that is drawn joined, which is a list of
//! points shown as a line, a segment or a vector, is read on the first of
//! its pieces that spans the abscissa, along the straight line the graph
//! draws there. On a logarithmic axis that line is straight in the
//! coordinate of the axis and not in the value, and the reading follows it,
//! so the number is the height of the line on screen.
//!
//! A list of points shown as marks has no line between its points and is
//! not read. Parametric and polar curves, curves x over y and relations may
//! pass an abscissa several times and are not read either.
//!
//! A probe is set and removed by a right press on the plane and moved by a
//! left drag that begins on it. The panel lists the probes with their
//! abscissae as numbers that can be typed over, and under each probe what
//! the rows read there. The first probe is the reference: every other one
//! states its distance from it, and every reading its difference from the
//! reading of the same row there.
//!
//! A probe set or moved with the pointer stands on a decimal step no larger
//! than a pixel. A typed abscissa is taken as it is.
//!
//! Readings are taken when the rows were run, a picture was finished or the
//! probes changed, never per frame. Probes are not stored in the settings
//! and are no part of the undo history.

use crate::calc::eval::{Session, Tables};
use crate::calc::format::number;
use crate::font::{FontId, FontSystem};
use crate::gui::layout::{Align, Style};
use crate::gui::{Frame, Icon, TextAlign, Ui};
use crate::render::{DrawList, Rect};

use super::marks::height;
use super::view::{forward, inverse, View};
use super::{Form, Graph, Kind, LineStyle, Row, Shape, VIEW};

/// Width of the panel of probes and the largest height of its list, in
/// logical units. A longer list scrolls.
const PANEL_WIDTH: f32 = 340.0;
const LIST_HEIGHT: f32 = 320.0;

/// Most probes at a time.
const MAX_PROBES: usize = 8;

/// Distance from a probe in logical pixels within which a right press
/// removes it instead of setting another one.
pub(super) const GRAB: f32 = 6.0;

/// What one row reads at one probe.
#[derive(Debug, Clone, Copy)]
pub(super) struct Reading {
    /// Index of the probe.
    probe: usize,
    /// Identity of the row.
    row: u32,
    /// Ordinate read, a data value.
    y: f64,
}

/// Height of a chain of data points at an abscissa: on the first piece that
/// spans it, along the straight line between the ends of that piece in the
/// coordinates of the axes. `None` when no piece spans the abscissa, or the
/// first one that does has an end the y axis cannot show.
fn chain_height(points: &[(f64, f64)], x: f64, log: [bool; 2]) -> Option<f64> {
    let u = forward(log[0], x);
    for pair in points.windows(2) {
        let (a, b) = (forward(log[0], pair[0].0), forward(log[0], pair[1].0));
        // A comparison with no number fails, so an end the x axis cannot
        // show spans nothing.
        if !((a <= u && u <= b) || (b <= u && u <= a)) {
            continue;
        }
        let (wa, wb) = (forward(log[1], pair[0].1), forward(log[1], pair[1].1));
        let t = if b != a { (u - a) / (b - a) } else { 0.0 };
        let y = inverse(log[1], wa + (wb - wa) * t);
        return y.is_finite().then_some(y);
    }
    None
}

/// Abscissa under a horizontal pixel position, put on the decimal step that
/// is no larger than a pixel there. The step is applied through a whole
/// power of ten, so the value is the double nearest to a short decimal.
/// No number where the position has no abscissa.
fn pinned(rect: Rect, view: View, px: f64) -> f64 {
    let under = view.data(rect, px, rect.y as f64).0;
    let step = (1.0 / view.density(under, 0.0).0).log10().floor();
    if !step.is_finite() || step.abs() > 300.0 {
        return under;
    }
    let power = 10f64.powi(step.abs() as i32);
    if step < 0.0 { (under * power).round() / power } else { (under / power).round() * power }
}

/// True when the points of a row are drawn joined by lines.
fn joined(row: &Row, count: usize, shape: Shape) -> bool {
    shape != Shape::Marks || (count >= 2 && row.effective_style() != LineStyle::Dots)
}

impl Graph {
    /// Index of the first probe within `grab` pixels of a horizontal pixel
    /// position.
    pub(super) fn probe_near(&self, rect: Rect, view: View, px: f64, grab: f64) -> Option<usize> {
        self.probes.iter().position(|x| (view.px(rect, *x, 0.0).0 - px).abs() <= grab)
    }

    /// Moves a probe to the abscissa under a horizontal pixel position.
    /// A position without an abscissa leaves it where it is.
    pub(super) fn move_probe(&mut self, rect: Rect, view: View, index: usize, px: f64) {
        let x = pinned(rect, view, px);
        if let Some(slot) = self.probes.get_mut(index).filter(|slot| x.is_finite() && **slot != x) {
            *slot = x;
            self.probed = false;
        }
    }

    /// Declares the button of the probes and, while it is open, the panel
    /// that floats under it: every probe with its abscissa as an editable
    /// number and a button that removes it, the readings of the rows under
    /// it, and the buttons that add a probe at the centre of the view and
    /// remove all of them. Returns true while the panel is open.
    pub(super) fn probe_panel(&mut self, frame: &mut Frame<'_>) -> bool {
        let pad = frame.ui.m(frame.ui.theme.group_padding);
        let gap = frame.ui.m(frame.ui.theme.gap);
        let h = frame.ui.m(frame.ui.theme.row_height);
        let panel = Style::column().width_px(frame.ui.m(PANEL_WIDTH)).padding(pad).gap(gap);
        let open = frame.begin_popover("Probes", panel);
        if open {
            let (dim, mark) = (frame.ui.theme.text_dim, frame.ui.theme.monitor);
            let number_width = frame.ui.m(16.0);
            let fill = Style::row().grow(1.0).shrink(1.0).height_px(h);
            let fixed = Style::row().height_px(h);
            let (mut removed, mut changed) = (None, false);

            if !self.probes.is_empty() {
                // One line for a probe and one for each of its readings.
                let lines = (self.probes.len() + self.readings.len()) as f32;
                let height = (lines * (h + gap)).min(frame.ui.m(LIST_HEIGHT));
                let Graph { rows, probes, readings, .. } = self;
                let reference = probes[0];
                frame.begin_scroll("list", Style::column().height_px(height).gap(gap));
                for (index, x) in probes.iter_mut().enumerate() {
                    frame.ui.begin_scope(&format!("p{}", index));
                    frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
                    let number_style = Style::row().width_px(number_width).height_px(h);
                    frame.label_mono(&(index + 1).to_string(), mark, TextAlign::Right, number_style);
                    frame.label_dim("x");
                    let cell = Style::row().grow(1.0).shrink(1.0).min_w(frame.ui.m(60.0)).height_px(h);
                    changed |= frame.number_cell("x", x, cell);
                    if index > 0 {
                        let distance = format!("dx {}", number(*x - reference, 6));
                        frame.label_mono(&distance, dim, TextAlign::Right, fixed);
                    }
                    if frame.icon_button("remove", Icon::Close) {
                        removed = Some(index);
                    }
                    frame.end();

                    // The readings are those of the last pass; after an
                    // edit they follow on the next frame.
                    for reading in readings.iter().filter(|reading| reading.probe == index) {
                        let Some(row) = rows.iter().find(|row| row.id == reading.row) else { continue };
                        let mut value = number(reading.y, 8);
                        let base = readings.iter().find(|base| base.probe == 0 && base.row == reading.row);
                        if let (true, Some(base)) = (index > 0, base) {
                            value.push_str(&format!("   dy {}", number(reading.y - base.y, 6)));
                        }
                        // The text of the row gives way; the numbers keep
                        // their width.
                        frame.begin(Style::row().height_px(h).gap(gap));
                        frame.strut(number_width);
                        frame.label_mono(row.text.trim(), row.color, TextAlign::Left, fill);
                        frame.label_mono(&value, row.color, TextAlign::Right, fixed);
                        frame.end();
                    }
                    frame.ui.end_scope();
                }
                frame.end_scroll();
            }

            frame.begin(Style::row().height_px(h).gap(gap).align(Align::Center));
            frame.begin_disabled(self.probes.len() >= MAX_PROBES);
            if frame.button("Add probe") {
                // The area of the previous frame is the one on screen.
                if let Some(rect) = frame.ui.custom_rect(VIEW) {
                    let x = pinned(rect, self.view_in(rect), rect.x as f64 + rect.w as f64 * 0.5);
                    if x.is_finite() {
                        self.probes.push(x);
                        changed = true;
                    }
                }
            }
            frame.end_disabled();
            frame.begin_disabled(self.probes.is_empty());
            if frame.button("Clear probes") {
                self.probes.clear();
                (removed, changed) = (None, true);
            }
            frame.end_disabled();
            frame.end();

            if let Some(index) = removed.filter(|index| *index < self.probes.len()) {
                self.probes.remove(index);
                changed = true;
            }
            if changed {
                (self.probed, self.held) = (false, None);
            }

            frame.hint("Press a number to type an abscissa. The first probe is the reference of dx and dy.");
            frame.hint("On the plane a right press pins a probe or removes one, and a left drag moves one.");
            frame.hint("A probe reads the curves y = f(x) and the lists of points that are joined into a line.");
        }
        frame.end_popover();
        open
    }

    /// Removes the probe within `grab` pixels of a horizontal pixel
    /// position, or pins one there when none is that near and room is left.
    /// A new probe stands at a value rounded to what a pixel resolves.
    pub(super) fn toggle_probe(&mut self, rect: Rect, view: View, px: f64, grab: f64) {
        match self.probe_near(rect, view, px, grab) {
            Some(index) => {
                self.probes.remove(index);
            }
            None if self.probes.len() < MAX_PROBES => {
                let x = pinned(rect, view, px);
                if x.is_finite() {
                    self.probes.push(x);
                }
            }
            None => {}
        }
        self.probed = false;
    }

    /// Abscissa of the newest probe, and of the ordinates read there the one
    /// nearest to `near`, a coordinate of the y axis, which is logarithmic
    /// with `log`. The ordinate is absent when no row is read there or the
    /// axis shows none of the readings. `None` without a probe.
    pub(super) fn focus(&self, near: f64, log: bool) -> Option<(f64, Option<f64>)> {
        let x = *self.probes.last()?;
        let newest = self.probes.len() - 1;
        let off = |y: f64| (forward(log, y) - near).abs();
        let read = self.readings.iter().filter(|reading| reading.probe == newest).map(|reading| reading.y);
        let y = read.filter(|y| off(*y).is_finite()).min_by(|a, b| off(*a).total_cmp(&off(*b)));
        Some((x, y))
    }

    /// Takes the readings of every probe on the visible rows as they stand.
    /// A curve costs one evaluation for each probe.
    pub(super) fn read_probes(&mut self, session: &Session, tables: &dyn Tables) {
        self.probed = true;
        let Graph { rows, probes, readings, log, .. } = self;
        readings.clear();
        for (probe, x) in probes.iter().enumerate() {
            for row in rows.iter().filter(|row| row.visible && !row.failed) {
                let y = match &row.kind {
                    Kind::Curve { form: Form::Explicit, source, .. } => height(session, tables, source, *x),
                    Kind::Points { at, shape } if joined(row, at.len(), *shape) => chain_height(at, *x, *log),
                    _ => None,
                };
                if let Some(y) = y {
                    readings.push(Reading { probe, row: row.id, y });
                }
            }
        }
    }

    /// Draws the probes inside the area: a vertical line with its abscissa
    /// at the top, and a hollow square with the ordinate on every row the
    /// probe reads, in the colour of the row. The caller has the clip of
    /// the area in place.
    pub(super) fn draw_probes(&self, ui: &Ui, fonts: &mut FontSystem, list: &mut DrawList, rect: Rect, view: View) {
        let t = &ui.theme;
        let px = ui.font_px();
        let (hair, side, pad) = (ui.line(1.0), ui.line(7.0), ui.m(4.0));
        // Text stands to the right of the line, and to the left of it where
        // the area ends.
        let beside = |at: f32, width: f32| {
            let x = if at + side + width > rect.right() { at - side - width } else { at + side };
            x.round()
        };

        for (probe, x) in self.probes.iter().enumerate() {
            let at = view.px(rect, *x, 0.0).0;
            // Also skips a position that is not a number.
            if !(at >= rect.x as f64 && at <= rect.right() as f64) {
                continue;
            }
            let at = at as f32;
            list.vline(at, rect.y, rect.bottom(), hair, t.monitor.with_alpha(0.8));
            let label = format!("{}  x = {}", probe + 1, number(*x, 10));
            let width = fonts.measure(&label, FontId::Mono, px);
            // Every probe has a line of its own, so the labels of probes
            // that stand close together do not cover each other.
            let top = (rect.y + px * 1.2 * (probe + 1) as f32).round();
            fonts.draw_text(list, beside(at, width), top, &label, FontId::Mono, px, t.monitor);

            for reading in self.readings.iter().filter(|reading| reading.probe == probe) {
                let Some(row) = self.rows.iter().find(|row| row.id == reading.row && row.visible) else {
                    continue;
                };
                let y = view.px(rect, *x, reading.y).1;
                if !(y >= rect.y as f64 && y <= rect.bottom() as f64) {
                    continue;
                }
                let y = y as f32;
                let mark = Rect::new((at - side * 0.5).round(), (y - side * 0.5).round(), side, side);
                list.fill_rect(mark, t.data_background);
                list.stroke_rect(mark, hair, row.color);
                let text = number(reading.y, 6);
                let width = fonts.measure(&text, FontId::Mono, px);
                fonts.draw_text(list, beside(at, width), (y - pad).round(), &text, FontId::Mono, px, row.color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ini::Ini;

    #[test]
    fn chains_are_read_on_the_piece_that_spans_the_abscissa() {
        let chain = [(0.0, 0.0), (1.0, 10.0), (2.0, 30.0)];
        assert_eq!(chain_height(&chain, 1.5, [false; 2]), Some(20.0));
        assert_eq!(chain_height(&chain, 2.0, [false; 2]), Some(30.0));
        assert_eq!(chain_height(&chain, 2.5, [false; 2]), None);
        assert_eq!(chain_height(&chain, f64::NAN, [false; 2]), None);

        // On logarithmic axes the reading follows the line drawn there.
        let decades = [(1.0, 1.0), (100.0, 100.0)];
        let read = chain_height(&decades, 10.0, [true; 2]).unwrap();
        assert!((read - 10.0).abs() < 1.0e-9, "{}", read);
        // An end the axis cannot show leaves no line to read.
        assert_eq!(chain_height(&[(1.0, 0.0), (100.0, 100.0)], 10.0, [true; 2]), None);
        assert_eq!(chain_height(&[(-1.0, 1.0), (100.0, 100.0)], 10.0, [true; 2]), None);
    }

    #[test]
    fn probes_are_moved_onto_short_decimals() {
        let mut graph = Graph::new(&Ini::new());
        let rect = Rect::new(0.0, 0.0, 100.0, 100.0);
        let view = View::new((5.0, 0.0), (10.0, 10.0));
        graph.toggle_probe(rect, view, 50.0, 6.0);
        graph.probed = true;
        assert_eq!(graph.probe_near(rect, view, 53.0, 6.0), Some(0));
        assert_eq!(graph.probe_near(rect, view, 70.0, 6.0), None);
        graph.move_probe(rect, view, 0, 30.0);
        assert_eq!(graph.probes, [3.0]);
        assert!(!graph.probed);
        // A probe that does not exist is not moved.
        graph.move_probe(rect, view, 4, 30.0);
        assert_eq!(graph.probes.len(), 1);

        // Forty five pixels to a unit resolve hundredths.
        let wide = Rect::new(0.0, 0.0, 900.0, 100.0);
        let fine = View::new((0.0, 0.0), (45.0, 45.0));
        assert_eq!(pinned(wide, fine, 450.0 + 0.3 * 45.0), 0.3);
        assert_eq!(pinned(wide, fine, 450.0 - 1.004 * 45.0), -1.0);
    }

    #[test]
    fn a_right_press_sets_and_removes_a_probe() {
        let mut graph = Graph::new(&Ini::new());
        let rect = Rect::new(0.0, 0.0, 100.0, 100.0);
        // The area shows x from nought to ten, ten pixels to a unit.
        let view = View::new((5.0, 0.0), (10.0, 10.0));
        graph.toggle_probe(rect, view, 50.0, 6.0);
        graph.toggle_probe(rect, view, 80.0, 6.0);
        assert_eq!(graph.probes.len(), 2);
        assert!((graph.probes[0] - 5.0).abs() < 1.0e-9 && (graph.probes[1] - 8.0).abs() < 1.0e-9);
        // Four pixels beside the first probe is within the grab distance.
        graph.toggle_probe(rect, view, 54.0, 6.0);
        assert_eq!(graph.probes.len(), 1);
        assert!((graph.probes[0] - 8.0).abs() < 1.0e-9);
        assert!(!graph.probed);
    }
}