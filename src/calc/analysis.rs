//! Forms that bind a variable besides the integrals, and the numerical
//! methods behind the derivative and the two searches.
//!
//! `sum` and `prod` run a whole index between two limits. `diff` is the
//! derivative at a point, `solve` a root on an interval, `argmin` and
//! `argmax` the place of an extremum on an interval, and `seq` collects the
//! values of an expression into a list. The evaluator binds the variable and
//! supplies the function; the methods here see a closure.
//!
//! Nothing is found symbolically. Each method returns an estimate of its own
//! error, which the evaluator attaches to the result as its uncertainty.
//!
//! `derivative` is Ridders' method: central differences over a shrinking
//! step, extrapolated to a step of nought. The estimate is the smallest
//! disagreement between neighbouring entries of the extrapolation table, so
//! it grows when rounding takes over.
//!
//! `root` and `minimum` first walk a grid of `SCAN` equal steps. `root`
//! refines the first step whose ends differ in sign with Brent's method;
//! roots that do not change the sign, and pairs of roots inside one step,
//! are not seen. `minimum` refines around the lowest grid point by golden
//! section, which finds one local minimum: the lowest one when the grid
//! resolves the function. An extremum is located to about the square root of
//! the machine precision, because the function is flat there.

use super::complex::Complex;
use super::integrate::Integrand;

/// Form named in an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Sum,
    Product,
    Derivative,
    Root,
    Minimum,
    Maximum,
    /// List of the values of an expression over a span of the variable.
    Sequence,
}

const NAMES: [(&str, Operator); 7] = [
    ("sum", Operator::Sum),
    ("prod", Operator::Product),
    ("diff", Operator::Derivative),
    ("solve", Operator::Root),
    ("argmin", Operator::Minimum),
    ("argmax", Operator::Maximum),
    ("seq", Operator::Sequence),
];

/// Form a call name stands for.
pub fn operator(name: &str) -> Option<Operator> {
    NAMES.iter().find(|(known, _)| *known == name).map(|(_, kind)| *kind)
}

impl Operator {
    pub fn name(self) -> &'static str {
        NAMES.iter().find(|(_, kind)| *kind == self).map_or("", |(name, _)| *name)
    }

    /// Fewest and most arguments after the variable: two limits, for a
    /// derivative the point and optionally the first step, for a sequence
    /// two limits and optionally the step.
    pub fn extra(self) -> (usize, usize) {
        match self {
            Operator::Derivative => (1, 2),
            Operator::Sequence => (2, 3),
            _ => (2, 2),
        }
    }
}

/// Real function of a real variable: a point to a value, or the reason there
/// is none.
pub type RealFunction<'a, E> = dyn FnMut(f64) -> Result<f64, E> + 'a;

#[derive(Debug, Clone, Copy)]
pub struct Slope {
    pub value: Complex,
    /// Estimated modulus of the error of `value`.
    pub error: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Located {
    pub at: f64,
    /// Estimated distance of `at` from the true place.
    pub error: f64,
}

/// Factor between consecutive steps of the derivative, the number of steps
/// and the growth of the estimate at which the extrapolation is abandoned.
const SHRINK: f64 = 1.4;
const TABLEAU: usize = 10;
const SAFETY: f64 = 2.0;

/// Steps of the grid both searches start from, and the most refinement steps
/// either makes afterwards.
const SCAN: usize = 64;
const MAX_STEPS: usize = 100;

/// Share of an interval the golden section cuts off at either end.
const GOLDEN: f64 = 0.381_966_011_250_105_1;

fn central<E>(f: &mut Integrand<'_, E>, x: f64, h: f64) -> Result<Complex, E> {
    Ok((f(x + h)? - f(x - h)?) * (0.5 / h))
}

/// Derivative of a complex function of a real variable at `x`.
///
/// `step` is the first and largest step, a positive distance over which the
/// function changes noticeably; the smallest one used is about a twentieth
/// of it. The function is evaluated on both sides of `x`, up to twenty times.
pub fn derivative<E>(f: &mut Integrand<'_, E>, x: f64, step: f64) -> Result<Slope, E> {
    // Two neighbouring columns of the extrapolation table: entry j has had
    // the error terms up to order 2 j removed.
    let mut previous = [Complex::ZERO; TABLEAU];
    let mut current = [Complex::ZERO; TABLEAU];
    let mut h = step;
    previous[0] = central(f, x, h)?;
    let (mut best, mut error) = (previous[0], f64::INFINITY);

    for i in 1..TABLEAU {
        h /= SHRINK;
        current[0] = central(f, x, h)?;
        let mut factor = SHRINK * SHRINK;
        for j in 1..=i {
            current[j] = (current[j - 1] * factor - previous[j - 1]) * (1.0 / (factor - 1.0));
            factor *= SHRINK * SHRINK;
            let spread = (current[j] - current[j - 1]).abs().max((current[j] - previous[j - 1]).abs());
            if spread <= error {
                (best, error) = (current[j], spread);
            }
        }
        // A higher order that is worse than the best so far means rounding
        // has taken over; smaller steps would only add to it.
        if (current[i] - previous[i - 1]).abs() >= SAFETY * error {
            break;
        }
        previous = current;
    }
    Ok(Slope { value: best, error })
}

/// First root of a real function between `a` and `b`, or `None` when no step
/// of the grid has ends of different sign. A grid point where the function is
/// exactly zero is returned as it is.
pub fn root<E>(f: &mut RealFunction<'_, E>, a: f64, b: f64) -> Result<Option<Located>, E> {
    let (mut x0, mut f0) = (a, f(a)?);
    if f0 == 0.0 {
        return Ok(Some(Located { at: a, error: 0.0 }));
    }
    for k in 1..=SCAN {
        let x1 = if k == SCAN { b } else { a + (b - a) * k as f64 / SCAN as f64 };
        let f1 = f(x1)?;
        if f1 == 0.0 {
            return Ok(Some(Located { at: x1, error: 0.0 }));
        }
        if (f0 < 0.0) != (f1 < 0.0) {
            return brent(f, x0, f0, x1, f1).map(Some);
        }
        (x0, f0) = (x1, f1);
    }
    Ok(None)
}

/// Brent's method on a bracket whose ends differ in sign: inverse quadratic
/// interpolation where it behaves, bisection where it does not.
fn brent<E>(f: &mut RealFunction<'_, E>, mut a: f64, mut fa: f64, mut b: f64, mut fb: f64) -> Result<Located, E> {
    // Absolute part of the tolerance, relative to the bracket. It ends the
    // search for a root at zero, where a relative tolerance never would.
    let floor = 0.5 * f64::EPSILON * (b - a).abs();
    // b is the best estimate, c the end on the other side of the root and a
    // the estimate before b. d is the last step, e the one before it.
    let (mut c, mut fc) = (a, fa);
    let (mut d, mut e) = (b - a, b - a);
    let mut steps = 0;

    loop {
        if (fb > 0.0 && fc > 0.0) || (fb < 0.0 && fc < 0.0) {
            (c, fc) = (a, fa);
            d = b - a;
            e = d;
        }
        if fc.abs() < fb.abs() {
            (a, fa) = (b, fb);
            (b, fb) = (c, fc);
            (c, fc) = (a, fa);
        }
        let tolerance = 2.0 * f64::EPSILON * b.abs() + floor;
        let middle = 0.5 * (c - b);
        if middle.abs() <= tolerance || fb == 0.0 || steps == MAX_STEPS {
            // The half width of the bracket bounds the distance to the root.
            // The residual over the slope adds what the value at the
            // estimate says about that distance.
            let slope = (fc - fb) / (c - b);
            let residual = if fb != 0.0 && slope.is_finite() && slope != 0.0 { (fb / slope).abs() } else { 0.0 };
            let width = if fb == 0.0 { 0.0 } else { middle.abs() };
            return Ok(Located { at: b, error: width.max(tolerance) + residual });
        }
        steps += 1;

        if e.abs() >= tolerance && fa.abs() > fb.abs() {
            let s = fb / fa;
            let (mut p, mut q) = if a == c {
                (2.0 * middle * s, 1.0 - s)
            } else {
                let (t, r) = (fa / fc, fb / fc);
                (s * (2.0 * middle * t * (t - r) - (b - a) * (r - 1.0)), (t - 1.0) * (r - 1.0) * (s - 1.0))
            };
            if p > 0.0 {
                q = -q;
            }
            p = p.abs();
            // The interpolated step is taken when it stays inside the
            // bracket and is shorter than half the step before the last.
            let bound = (3.0 * middle * q - (tolerance * q).abs()).min((e * q).abs());
            if 2.0 * p < bound {
                e = d;
                d = p / q;
            } else {
                d = middle;
                e = d;
            }
        } else {
            d = middle;
            e = d;
        }
        (a, fa) = (b, fb);
        b += if d.abs() > tolerance { d } else { tolerance.copysign(middle) };
        fb = f(b)?;
    }
}

/// Place of a minimum of a real function between `a` and `b`. A function that
/// is lowest at a limit yields a place next to that limit.
pub fn minimum<E>(f: &mut RealFunction<'_, E>, a: f64, b: f64) -> Result<Located, E> {
    let grid = |k: usize| if k >= SCAN { b } else { a + (b - a) * k as f64 / SCAN as f64 };
    let (mut lowest, mut value) = (0usize, f(a)?);
    for k in 1..=SCAN {
        let y = f(grid(k))?;
        if y < value {
            (lowest, value) = (k, y);
        }
    }

    // The two grid steps around the lowest point hold a minimum.
    let (mut lo, mut hi) = (grid(lowest.saturating_sub(1)), grid((lowest + 1).min(SCAN)));
    let floor = f64::EPSILON * (hi - lo).abs();
    let mut x1 = lo + GOLDEN * (hi - lo);
    let mut x2 = hi - GOLDEN * (hi - lo);
    let (mut f1, mut f2) = (f(x1)?, f(x2)?);
    for _ in 0..MAX_STEPS {
        if (hi - lo).abs() <= f64::EPSILON.sqrt() * (lo.abs() + hi.abs()) + floor {
            break;
        }
        if f1 < f2 {
            (hi, x2, f2) = (x2, x1, f1);
            x1 = lo + GOLDEN * (hi - lo);
            f1 = f(x1)?;
        } else {
            (lo, x1, f1) = (x1, x2, f2);
            x2 = hi - GOLDEN * (hi - lo);
            f2 = f(x2)?;
        }
    }
    Ok(Located { at: 0.5 * (lo + hi), error: 0.5 * (hi - lo).abs() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    #[test]
    fn names_resolve_both_ways() {
        for (name, kind) in NAMES {
            assert_eq!(operator(name), Some(kind));
            assert_eq!(kind.name(), name);
            let (least, most) = kind.extra();
            assert!(1 <= least && least <= most && most <= 3);
        }
        assert!(operator("quad").is_none());
    }

    #[test]
    fn derivatives_extrapolate_to_a_step_of_nought() {
        let mut cube = |x: f64| Ok::<Complex, ()>(Complex::real(x * x * x));
        let slope = derivative(&mut cube, 2.0, 0.02).unwrap();
        assert!((slope.value.re - 12.0).abs() < 1.0e-9 && slope.error < 1.0e-6, "{:?}", slope);

        let mut phasor = |x: f64| Ok::<Complex, ()>(Complex::new(x.cos(), x.sin()));
        let turn = derivative(&mut phasor, 0.0, 0.1).unwrap();
        assert!((turn.value - Complex::I).abs() < 1.0e-9, "{:?}", turn);

        // A straight line leaves nothing to extrapolate, but x + h and the
        // quotient are rounded, so the table holds rounding noise and the
        // estimate is small without being nought.
        let mut line = |x: f64| Ok::<Complex, ()>(Complex::real(3.0 * x));
        let flat = derivative(&mut line, 1.0, 0.5).unwrap();
        assert!((flat.value.re - 3.0).abs() < 1.0e-11 && flat.error < 1.0e-12, "{:?}", flat);
    }

    #[test]
    fn roots_are_bracketed_by_the_grid_and_refined() {
        let mut cosine = |x: f64| Ok::<f64, ()>(x.cos());
        let found = root(&mut cosine, 0.0, 3.0).unwrap().unwrap();
        assert!((found.at - FRAC_PI_2).abs() < 1.0e-13 && found.error < 1.0e-9, "{:?}", found);

        // Both limits are on one side; the grid finds the crossing between.
        let mut sine = |x: f64| Ok::<f64, ()>(x.sin());
        let inner = root(&mut sine, 1.0, 7.0).unwrap().unwrap();
        assert!((inner.at - PI).abs() < 1.0e-12, "{:?}", inner);

        let mut positive = |x: f64| Ok::<f64, ()>(x * x + 1.0);
        assert!(root(&mut positive, -1.0, 1.0).unwrap().is_none());
        let mut line = |x: f64| Ok::<f64, ()>(x);
        assert_eq!(root(&mut line, -1.0, 1.0).unwrap().unwrap().at, 0.0);
    }

    #[test]
    fn minima_are_found_inside_and_at_a_limit() {
        let mut bowl = |x: f64| Ok::<f64, ()>((x - 1.0) * (x - 1.0) + 3.0);
        let low = minimum(&mut bowl, -4.0, 5.0).unwrap();
        assert!((low.at - 1.0).abs() < 1.0e-6, "{:?}", low);

        let mut ramp = |x: f64| Ok::<f64, ()>(x);
        let edge = minimum(&mut ramp, 2.0, 3.0).unwrap();
        assert!((edge.at - 2.0).abs() < 1.0e-6, "{:?}", edge);
        let reversed = minimum(&mut bowl, 5.0, -4.0).unwrap();
        assert!((reversed.at - 1.0).abs() < 1.0e-6, "{:?}", reversed);
    }
}