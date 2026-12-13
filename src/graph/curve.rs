//! Trace of one curve from start to end.
//!
//! The samples of a curve share one evaluation budget. A few probes spread
//! over the stretch tell what a sample costs, and the first pass and the
//! refinement are cut down to what the budget pays for at that cost. A
//! costly expression therefore gives a coarse curve over the whole stretch
//! and not a fine one that ends where the budget did.
//!
//! The probes are taken one after another. The first pass, and then every
//! level of the refinement, is one batch of samples that do not depend on
//! each other; see `batch` and `sample::Trace::wants`.

use crate::calc::eval::{Angles, Sampler, Session, Tables};
use crate::calc::shape::Quantity;
use crate::render::Rect;

use crate::batch::{self, Crew};
use super::sample::{Px, Trace};
use super::view::View;
use super::{real, span, Fault, Form, MARGIN, NOT_A_POINT, PARAMETER_PIECES, PIECES, PIXELS_PER_PIECE, PROBES};

/// Pixel position of a curve at a parameter, for an area and a view; none
/// where the curve has no real value or the view cannot place it. A curve
/// over an axis takes the parameter as a coordinate of that axis. The
/// offset of a failure is one into the expression.
fn position(
    sampler: &Sampler<'_>,
    form: Form,
    s: f64,
    (rect, view): (Rect, View),
    degrees: bool,
) -> Result<Option<Px>, Fault> {
    let s = match form {
        Form::Explicit => view.value(0, s),
        Form::Inverse => view.value(1, s),
        Form::Parametric | Form::Polar => s,
    };
    let Some((x, y)) = point(sampler, form, s, degrees)? else { return Ok(None) };
    let p = view.px(rect, x, y);
    Ok((p.0.is_finite() && p.1.is_finite()).then_some(p))
}

/// Data point of a curve at a value of its variable; none where the curve
/// has no real value. With `degrees` the angle of a polar curve is stated
/// in degrees. The offset of a failure is one into the expression.
pub(super) fn point(
    sampler: &Sampler<'_>,
    form: Form,
    s: f64,
    degrees: bool,
) -> Result<Option<(f64, f64)>, Fault> {
    let point = if form == Form::Parametric {
        match sampler.shaped(&[s]) {
            Ok(Quantity::Point(p)) if p.coordinates().len() == 2 && p.dim.is_none() => {
                Some((p.coordinates()[0], p.coordinates()[1]))
            }
            Ok(_) => return Err((None, NOT_A_POINT.to_string())),
            Err(error) => return Err((Some(error.at), error.message)),
        }
    } else {
        match sampler.at(&[s]) {
            Ok(value) if !value.dim.is_none() => {
                return Err((None, "a curve takes numbers without a unit".to_string()));
            }
            Ok(value) => real(value).map(|v| match form {
                Form::Explicit => (s, v),
                Form::Inverse => (v, s),
                _ => {
                    let angle = if degrees { s.to_radians() } else { s };
                    (v * angle.cos(), v * angle.sin())
                }
            }),
            Err(error) => return Err((Some(error.at), error.message)),
        }
    };
    Ok(point)
}

/// Traces a curve for an area and a view. Returns the curve in pixels of
/// both, with an entry that is not a number between two runs, beside every
/// entry the parameter it was found at, and whether the trace took fewer
/// samples than the area asks for; `None` when `crew.stop` was set before
/// the trace was finished. The parameter of a curve over an axis is a
/// coordinate of that axis.
///
/// Fails when the limits of the parameter or the expression cannot be
/// evaluated, or when the expression has no value anywhere for a reason
/// worth stating; a curve that merely lies outside its domain in this view
/// is empty and no failure.
pub(super) fn trace(
    form: Form,
    source: &str,
    range: &[String; 2],
    session: &Session,
    tables: &dyn Tables,
    frame: (Rect, View),
    crew: Crew<'_>,
) -> Result<Option<(Vec<Px>, Vec<f64>, bool)>, Fault> {
    let (rect, view) = frame;
    // A curve over an axis runs in the coordinate of that axis, so its
    // samples stand evenly on a logarithmic one as well. The limits of a
    // parameter are evaluated before a sampler binds the variable, which
    // they must not see.
    let e = view.span(rect);
    let (from, to, wanted) = match form {
        Form::Explicit => (e[0], e[1], (rect.w / PIXELS_PER_PIECE) as usize),
        Form::Inverse => (e[2], e[3], (rect.h / PIXELS_PER_PIECE) as usize),
        Form::Parametric | Form::Polar => {
            let (from, to) = span(session, range).map_err(|message| (None, message))?;
            (from, to, PARAMETER_PIECES)
        }
    };
    let wanted = wanted.clamp(PIECES.0, PIECES.1);
    let variable = [form.variable()];
    let degrees = session.angles() == Angles::Degrees;

    // A probe tells what a sample costs. A failure is met again by the
    // trace, which reports it.
    let probe = session.sampler(source, &variable, tables).map_err(|error| (Some(error.at), error.message))?;
    for k in 0..PROBES {
        let _ = position(&probe, form, from + (to - from) * (k as f64 + 0.5) / PROBES as f64, frame, degrees);
    }
    let mut spending = probe.spending();
    drop(probe);

    // Half of the allowance goes to the first pass, the rest to refinement.
    let affordable = spending.affordable();
    let pieces = wanted.min((affordable / 2).max(PIECES.0));
    let window =
        [rect.x as f64 - MARGIN, rect.right() as f64 + MARGIN, rect.y as f64 - MARGIN, rect.bottom() as f64 + MARGIN];
    let mut trace = Trace::new(from, to, pieces, affordable, window);

    // First reason a sample had no value, and whether any sample had one.
    let (mut problem, mut seen) = (None::<Fault>, false);
    let mut params: Vec<f64> = Vec::new();
    loop {
        trace.wants(&mut params);
        if params.is_empty() {
            break;
        }
        let take = |sampler: &Sampler<'_>, k: usize, fault: &mut Option<Fault>| {
            position(sampler, form, params[k], frame, degrees).unwrap_or_else(|reason| {
                fault.get_or_insert(reason);
                None
            })
        };
        let taken = batch::sample(session, tables, source, &variable, params.len(), &mut spending, crew, &take)?;
        let Some(taken) = taken else { return Ok(None) };
        seen |= taken.values.iter().any(Option::is_some);
        if problem.is_none() {
            problem = taken.fault;
        }
        trace.feed(&taken.values);
    }
    trace.drain();

    let coarse = pieces < wanted || spending.spent_out();
    match (problem, seen) {
        (Some(fault), false) => Err(fault),
        _ => {
            let (mut path, mut params) = (Vec::new(), Vec::new());
            trace.finish_with(&mut path, &mut params);
            Ok(Some((path, params, coarse)))
        }
    }
}