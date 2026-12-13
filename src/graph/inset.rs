//! Inset of the graph: the surroundings of one point, magnified, in a
//! corner of the plane.
//!
//! The inset is centred on the newest probe, at the ordinate that probe
//! reads nearest to the centre of the view, or on the centre of the view
//! when no probe is set. One of
//! its pixels stands for one pixel of the plane divided by the
//! magnification, on both axes, and its axes are those of the plane. The
//! region it shows is outlined on the plane.
//!
//! A curve is traced for the inset on its own, with the tracer and the
//! evaluation budget of the plane, so its picture there is as fine as the
//! one on the plane. Points, segments, vectors, tangents and areas are
//! drawn from their data. A relation has one picture, found on the lattice
//! of the plane; the inset shows it moved, with the cells of that lattice
//! magnified.
//!
//! The traces of the inset take what the pictures of the plane leave of the
//! share of a frame, and wait while one of those is unfinished. Until a
//! trace is finished the inset shows the previous picture of the curve,
//! moved.
//!
//! Gestures over the inset act on the plane under it. Special points are
//! not marked in it. A plane too small to spare the room has no inset.

use std::time::Instant;

use crate::font::{FontId, FontSystem};
use crate::gui::Ui;
use crate::plot::GridStyle;
use crate::render::{DrawList, Rect};

use super::view::{forward, View};
use super::{Graph, Job, Kind, Row, Snapshot, Subject, FAR, TURN};

/// Smallest plane that has an inset, the distance of the inset from the
/// edges of the plane and the wanted distance of its grid lines, in logical
/// units; and the share of the width and the height of the plane it takes.
const MIN_PLANE: (f32, f32) = (360.0, 260.0);
const MARGIN: f32 = 14.0;
const GRID_SPACING: f32 = 60.0;
const SHARE: (f32, f32) = (0.36, 0.40);

/// Picture of one curve for the inset.
pub(super) struct Detail {
    /// Traced curve in pixels of the area and the view in `frame`; an entry
    /// that is not a number separates two runs.
    path: Vec<(f64, f64)>,
    /// Area and view the path was traced for, once it has been.
    frame: Option<(Rect, View)>,
    /// The path shows the row and the session as they stand.
    fresh: bool,
    /// Trace in progress.
    job: Option<Job>,
}

impl Detail {
    pub(super) fn new() -> Detail {
        Detail { path: Vec::new(), frame: None, fresh: false, job: None }
    }

    /// Marks the picture as out of date and gives up a trace in progress.
    /// The picture stays, to be shown until the next one is finished.
    pub(super) fn expire(&mut self) {
        (self.job, self.fresh) = (None, false);
    }

    /// Drops the picture.
    pub(super) fn clear(&mut self) {
        self.path.clear();
        self.frame = None;
        self.expire();
    }

    /// The path and the area and view it was traced for.
    pub(super) fn picture(&self) -> (&Vec<(f64, f64)>, Option<(Rect, View)>) {
        (&self.path, self.frame)
    }
}

impl Row {
    /// True when the row is a visible curve whose picture for the inset was
    /// not traced for this area and view, or not since the row or the
    /// session changed. A row that failed on the plane is not traced.
    fn detail_stale(&self, frame: (Rect, View)) -> bool {
        let curve = matches!(self.kind, Kind::Curve { .. });
        self.visible && !self.failed && curve && !(self.detail.fresh && self.detail.frame == Some(frame))
    }

    /// Works on the trace of the row for the inset until the moment
    /// `until`: begins one for `frame` when none is running, and takes over
    /// the curve of one that finishes. A trace that fails leaves the inset
    /// without the curve; the note of the row is that of the plane.
    fn advance_detail(&mut self, frame: (Rect, View), snapshot: &mut Snapshot<'_>, until: Instant) {
        let Row { kind, range, detail, pool, .. } = self;
        let Kind::Curve { form, source, .. } = kind else { return };
        if detail.job.is_none() {
            let subject = Subject::Curve { form: *form, source: source.clone(), range: range.clone() };
            detail.job = Some(Job::start(pool, subject, frame, snapshot.share()));
        }
        let Some(running) = &detail.job else { return };
        let Some(done) = running.wait(until) else { return };
        // The curve belongs to the frame its trace began with.
        let traced = running.frame;
        match done.outcome {
            Ok(_) => detail.path = done.path,
            Err(_) => detail.path.clear(),
        }
        (detail.job, detail.frame, detail.fresh) = (None, Some(traced), true);
    }
}

impl Graph {
    /// Area of the inset inside the plane `rect` and the view it shows,
    /// for the plane seen through `view`. `None` while the inset is off or
    /// the plane is too small for one.
    fn detail_frame(&self, ui: &Ui, rect: Rect, view: View) -> Option<(Rect, View)> {
        if !self.inset || rect.w < ui.m(MIN_PLANE.0) || rect.h < ui.m(MIN_PLANE.1) {
            return None;
        }
        let margin = ui.m(MARGIN);
        let (w, h) = ((rect.w * SHARE.0).round(), (rect.h * SHARE.1).round());
        // Raised by a second margin, so the tick labels of the plane stay
        // readable under it.
        let area = Rect::new((rect.right() - w - margin).round(), (rect.bottom() - h - margin * 2.0).round(), w, h);

        // The centre is stated in the coordinates of the axes. A probe an
        // axis cannot show leaves the centre of the view in place.
        let log = view.log();
        let mut centre = view.center();
        if let Some((x, y)) = self.focus(centre.1, log[1]) {
            let u = forward(log[0], x);
            if u.is_finite() {
                centre.0 = u;
                if let Some(w) = y.map(|y| forward(log[1], y)).filter(|w| w.is_finite()) {
                    centre.1 = w;
                }
            }
        }
        let (scale, zoom) = (view.scale(), self.inset_zoom.max(1) as f64);
        Some((area, View::new(centre, (scale.0 * zoom, scale.1 * zoom)).with_log(log)))
    }

    /// Works on the pictures of the curves for the inset until `deadline`;
    /// every curve that waits takes one sample at least. `target` is the
    /// plane and its view. Returns true while a picture is unfinished.
    pub(super) fn trace_detail(
        &mut self,
        ui: &Ui,
        target: (Rect, View),
        snapshot: &mut Snapshot<'_>,
        deadline: Instant,
    ) -> bool {
        let Some(frame) = self.detail_frame(ui, target.0, target.1) else { return false };
        loop {
            let mut waiting = false;
            for row in &mut self.rows {
                if row.detail_stale(frame) {
                    row.advance_detail(frame, snapshot, deadline.min(Instant::now() + TURN));
                    waiting |= row.detail_stale(frame);
                }
            }
            if !waiting {
                return false;
            }
            if Instant::now() >= deadline {
                return true;
            }
        }
    }

    /// Draws the inset over the plane `rect` seen through `view`, and the
    /// outline of the region it magnifies. The caller has the clip of the
    /// plane in place.
    pub(super) fn draw_inset(&self, ui: &Ui, fonts: &mut FontSystem, list: &mut DrawList, rect: Rect, view: View) {
        let Some((area, detail)) = self.detail_frame(ui, rect, view) else { return };
        let t = &ui.theme;
        let (px, hair) = (ui.font_px(), ui.line(1.0));

        // Corners of the magnified region on the plane. A region too far
        // off for single precision to place is not outlined.
        let s = detail.span(area);
        let a = view.px(rect, detail.value(0, s[0]), detail.value(1, s[3]));
        let b = view.px(rect, detail.value(0, s[1]), detail.value(1, s[2]));
        if [a.0, a.1, b.0, b.1].iter().all(|v| v.abs() < FAR as f64) {
            let source = Rect::from_min_max(a.0 as f32, a.1 as f32, b.0 as f32, b.1 as f32);
            list.stroke_rect(source, hair, t.text_dim);
        }

        list.fill_rect(area, t.surface_dark);
        list.push_clip(area);
        let style = GridStyle {
            font_px: px,
            spacing: ui.m(GRID_SPACING),
            hair,
            minor: t.grid_minor,
            line: t.grid_major,
            axis: t.border_strong,
            text: t.text_dim,
        };
        detail.grid(area, list, fonts, &style, self.pi_ticks, ["", ""]);
        self.draw_rows(ui, list, area, detail, true);
        self.draw_probes(ui, fonts, list, area, detail);

        // Under the line the label of a probe stands on.
        let label = format!("x{}", self.inset_zoom);
        let width = fonts.measure(&label, FontId::Mono, px);
        let pad = (px * 0.4).round();
        let (x, y) = ((area.right() - width - pad * 2.0).round(), (area.y + px * 2.6).round());
        fonts.draw_text(list, x, y, &label, FontId::Mono, px, t.text);
        list.pop_clip();
        list.stroke_rect(area, hair, t.border_strong);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::eval::{NoTables, Session};
    use crate::calc::format::Notation;
    use crate::config::ini::Ini;
    use std::time::Duration;

    #[test]
    fn curves_are_traced_for_the_frame_of_the_inset() {
        let (mut session, mut revision) = (Session::new(), 0u64);
        let mut graph = Graph::new(&Ini::new());
        graph.rows.clear();
        graph.insert_row(0, "y = x^2".to_string());
        graph.sync(&mut session, &NoTables, &Notation::default(), &mut revision);

        let frame = (Rect::new(200.0, 100.0, 150.0, 100.0), View::new((1.0, 1.0), (400.0, 400.0)));
        let far = Instant::now() + Duration::from_secs(3600);
        let row = &mut graph.rows[0];
        assert!(row.detail_stale(frame));
        while row.detail_stale(frame) {
            row.advance_detail(frame, &mut Snapshot::of(&session, &NoTables), far);
        }
        let (path, traced) = row.detail.picture();
        assert_eq!(traced, Some(frame));
        assert!(path.len() > 10, "{}", path.len());
        for p in path.iter().filter(|p| !p.0.is_nan()) {
            let (x, y) = frame.1.data(frame.0, p.0, p.1);
            assert!((y - x * x).abs() < 1.0e-9, "{:?}", (x, y));
        }

        // An expired picture is traced again and is kept meanwhile.
        row.detail.expire();
        assert!(row.detail_stale(frame));
        assert!(!row.detail.picture().0.is_empty());
        row.detail.clear();
        assert!(row.detail.picture().0.is_empty());
    }
}