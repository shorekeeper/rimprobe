//! Numerical integration of a complex function of one real variable.
//!
//! Three methods, chosen by the operator through the name of the call,
//! because the right one depends on what is known about the integrand and
//! guessing it from samples fails silently.
//!
//! `adaptive` is Gauss-Kronrod quadrature with seven and fifteen points on
//! intervals that are bisected where the two rules disagree most. It suits
//! integrands that are smooth on the closed interval.
//!
//! `double_exponential` is the tanh-sinh rule. Its nodes crowd toward both
//! ends at a doubly exponential rate, which absorbs logarithmic and root
//! singularities there. An end is approached as closely as a double can state
//! a point next to it, so a singular end is resolved far better when it is
//! zero than when it is some other number.
//!
//! `principal` is the Cauchy principal value around one interior point with a
//! simple pole. The largest stretch symmetric about the point is folded into
//! f(c + t) + f(c - t), which is regular, and the rest is integrated as it is.
//!
//! Every method returns what it has when it stops, with an error estimate
//! that says how good it is. The estimate is the disagreement between two
//! approximations of different order and errs on the large side.

use std::f64::consts::FRAC_PI_2;

use super::complex::Complex;

/// Integration method named in an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quadrature {
    Regular,
    Ends,
    Principal,
}

const NAMES: [(&str, Quadrature); 3] = [
    ("quad", Quadrature::Regular),
    ("quad_ends", Quadrature::Ends),
    ("quad_pv", Quadrature::Principal),
];

/// Method a call name stands for.
pub fn quadrature(name: &str) -> Option<Quadrature> {
    NAMES.iter().find(|(known, _)| *known == name).map(|(_, kind)| *kind)
}

impl Quadrature {
    pub fn name(self) -> &'static str {
        NAMES.iter().find(|(_, kind)| *kind == self).map_or("", |(name, _)| *name)
    }

    /// Arguments after the variable: two limits, and for a principal value
    /// the singular point.
    pub fn limits(self) -> usize {
        if self == Quadrature::Principal { 3 } else { 2 }
    }
}

/// Integrand: a point to a value, or the reason there is none.
pub type Integrand<'a, E> = dyn FnMut(f64) -> Result<Complex, E> + 'a;

#[derive(Debug, Clone, Copy)]
pub struct Estimate {
    pub value: Complex,
    /// Estimated modulus of the error of `value`.
    pub error: f64,
    /// Calls of the integrand made by the method.
    pub evaluations: u32,
}

/// Accepted error relative to the modulus of the integral, and relative to
/// the integral of the modulus. The second is what ends the work on an
/// integral that is zero.
const RELATIVE: f64 = 1.0e-10;
const FLOOR: f64 = 1.0e-14;

/// Most intervals the adaptive rule keeps, which bounds it at about eighteen
/// thousand evaluations.
const MAX_PIECES: usize = 600;

/// Halvings of the step of the double exponential rule, the first level whose
/// result is compared with the one before, and the largest abscissa of the
/// transformed variable. Beyond it the weight underflows for every interval.
const MAX_LEVEL: u32 = 10;
const FIRST_CHECK: u32 = 3;
const T_MAX: f64 = 6.5;

/// Positive nodes of the fifteen point Kronrod rule, outermost first, then
/// the centre. Entries one, three and five are the nodes of the seven point
/// Gauss rule.
const XGK: [f64; 8] = [
    0.991455371120812639206854697526329,
    0.949107912342758524526189684047851,
    0.864864423359769072789712788640926,
    0.741531185599394439863864773280788,
    0.586087235467691130294144838258730,
    0.405845151377397166906606412076961,
    0.207784955007898467600689403773245,
    0.0,
];

const WGK: [f64; 8] = [
    0.022935322010529224963732008058970,
    0.063092092629978553290700663189204,
    0.104790010322250183839876322541518,
    0.140653259715525918745189590510238,
    0.169004726639267902826583426598550,
    0.190350578064785409913256402421014,
    0.204432940075298892414161999234649,
    0.209482141084727828012999174891714,
];

/// Gauss weights for Kronrod entries one, three, five and the centre.
const WG: [f64; 4] = [
    0.129484966168869693270611432679082,
    0.279705391489276667901467771423780,
    0.381830050505118944950369775488975,
    0.417959183673469387755102040816327,
];

#[derive(Clone, Copy)]
struct Piece {
    a: f64,
    b: f64,
    value: Complex,
    error: f64,
    /// Integral of the modulus over the piece.
    abs: f64,
}

/// Applies both rules to one interval with fifteen evaluations.
fn kronrod<E>(f: &mut Integrand<'_, E>, a: f64, b: f64) -> Result<Piece, E> {
    let (mid, half) = ((a + b) * 0.5, (b - a) * 0.5);
    let centre = f(mid)?;
    let (mut high, mut low) = (centre * WGK[7], centre * WG[3]);
    let mut abs = centre.abs() * WGK[7];

    for j in 0..7 {
        let offset = half * XGK[j];
        let (left, right) = (f(mid - offset)?, f(mid + offset)?);
        let pair = left + right;
        high = high + pair * WGK[j];
        abs += (left.abs() + right.abs()) * WGK[j];
        if j % 2 == 1 {
            low = low + pair * WG[j / 2];
        }
    }
    Ok(Piece { a, b, value: high * half, error: ((high - low) * half).abs(), abs: abs * half.abs() })
}

/// Integrates a smooth function from `a` to `b`. Limits in descending order
/// give the negated integral.
pub fn adaptive<E>(f: &mut Integrand<'_, E>, a: f64, b: f64) -> Result<Estimate, E> {
    let mut pieces = vec![kronrod(f, a, b)?];
    let mut evaluations = 15u32;
    loop {
        // Summed afresh on every pass: the list is short, and a running sum
        // would carry the rounding of every replaced piece.
        let (mut value, mut error, mut abs, mut worst) = (Complex::ZERO, 0.0f64, 0.0f64, 0usize);
        for (k, piece) in pieces.iter().enumerate() {
            value = value + piece.value;
            error += piece.error;
            abs += piece.abs;
            if piece.error > pieces[worst].error {
                worst = k;
            }
        }

        let done = error <= (RELATIVE * value.abs()).max(FLOOR * abs);
        let piece = pieces[worst];
        let mid = (piece.a + piece.b) * 0.5;
        // A piece that no longer has a point strictly inside cannot be split.
        let stuck = mid == piece.a || mid == piece.b || !error.is_finite();
        if done || stuck || pieces.len() >= MAX_PIECES {
            return Ok(Estimate { value, error, evaluations });
        }
        pieces[worst] = kronrod(f, piece.a, mid)?;
        pieces.push(kronrod(f, mid, piece.b)?);
        evaluations += 30;
    }
}

/// Integrates a function that may be singular at either limit.
///
/// The limits themselves are never evaluated. A node that rounds onto a limit
/// ends the series on that side.
pub fn double_exponential<E>(f: &mut Integrand<'_, E>, a: f64, b: f64) -> Result<Estimate, E> {
    let (mid, half) = ((a + b) * 0.5, (b - a) * 0.5);
    let centre = f(mid)?;
    // Sums over the nodes, without the step and the half length.
    let (mut sum, mut abs) = (centre * FRAC_PI_2, centre.abs() * FRAC_PI_2);
    let mut evaluations = 1u32;
    let (mut value, mut previous, mut error) = (Complex::ZERO, Complex::ZERO, f64::INFINITY);

    for level in 0..=MAX_LEVEL {
        let h = 0.5f64.powi(level as i32);
        let (mut left, mut right) = (true, true);
        let mut k = 1u32;
        loop {
            let t = k as f64 * h;
            if t > T_MAX || !(left || right) {
                break;
            }
            // The first level takes every node; a later one takes the nodes
            // that fall between those already summed.
            if level == 0 || k % 2 == 1 {
                // q is one minus the hyperbolic tangent, formed without the
                // subtraction, so the distance from a limit keeps its digits.
                let u = FRAC_PI_2 * t.sinh();
                let q = 2.0 / (1.0 + (2.0 * u).exp());
                let weight = FRAC_PI_2 * t.cosh() * q * (2.0 - q);
                let offset = half * q;
                let (x_left, x_right) = (a + offset, b - offset);
                left &= x_left != a;
                right &= x_right != b;
                for (active, x) in [(left, x_left), (right, x_right)] {
                    if active {
                        let y = f(x)?;
                        sum = sum + y * weight;
                        abs += y.abs() * weight;
                        evaluations += 1;
                    }
                }
            }
            k += 1;
        }

        value = sum * (h * half);
        if level >= FIRST_CHECK {
            error = (value - previous).abs();
            if error <= (RELATIVE * value.abs()).max(FLOOR * abs * h * half.abs()) {
                break;
            }
        }
        previous = value;
    }
    Ok(Estimate { value, error, evaluations })
}

/// Cauchy principal value from `a` to `b` around a simple pole at `c`, which
/// the caller guarantees to lie strictly between the limits.
pub fn principal<E>(f: &mut Integrand<'_, E>, a: f64, b: f64, c: f64) -> Result<Estimate, E> {
    let reach = (c - a).min(b - c);
    let core = {
        let mut folded = |t: f64| -> Result<Complex, E> { Ok(f(c + t)? + f(c - t)?) };
        adaptive(&mut folded, 0.0, reach)?
    };
    // Whatever lies beyond the symmetric stretch, on the longer side.
    let rest = if c - a > reach {
        adaptive(f, a, c - reach)?
    } else if b - c > reach {
        adaptive(f, c + reach, b)?
    } else {
        Estimate { value: Complex::ZERO, error: 0.0, evaluations: 0 }
    };
    Ok(Estimate {
        value: core.value + rest.value,
        error: core.error + rest.error,
        evaluations: core.evaluations * 2 + rest.evaluations,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{LN_2, PI};

    fn real(f: fn(f64) -> f64) -> impl FnMut(f64) -> Result<Complex, ()> {
        move |x| Ok(Complex::real(f(x)))
    }

    #[test]
    fn both_rules_weigh_the_whole_interval() {
        let kronrod: f64 = WGK[..7].iter().sum::<f64>() * 2.0 + WGK[7];
        let gauss: f64 = WG[..3].iter().sum::<f64>() * 2.0 + WG[3];
        assert!((kronrod - 2.0).abs() < 1.0e-14);
        assert!((gauss - 2.0).abs() < 1.0e-14);
    }

    #[test]
    fn smooth_integrands_converge() {
        let square = adaptive(&mut real(|x| x * x), 0.0, 1.0).unwrap();
        assert!((square.value.re - 1.0 / 3.0).abs() < 1.0e-13);
        assert!(square.error < 1.0e-10 && square.evaluations == 15);

        let reversed = adaptive(&mut real(|x| x * x), 1.0, 0.0).unwrap();
        assert!((reversed.value.re + 1.0 / 3.0).abs() < 1.0e-13);

        let mut phasor = |x: f64| Ok::<Complex, ()>(Complex::new(x.cos(), x.sin()));
        let turn = adaptive(&mut phasor, 0.0, PI).unwrap();
        assert!((turn.value - Complex::new(0.0, 2.0)).abs() < 1.0e-12);
    }

    #[test]
    fn end_singularities_are_absorbed() {
        let root = double_exponential(&mut real(|x| 1.0 / x.sqrt()), 0.0, 1.0).unwrap();
        assert!((root.value.re - 2.0).abs() < 1.0e-9, "{:?}", root);
        let log = double_exponential(&mut real(|x| x.ln()), 0.0, 1.0).unwrap();
        assert!((log.value.re + 1.0).abs() < 1.0e-9, "{:?}", log);
        let empty = double_exponential(&mut real(|x| x), 2.0, 2.0).unwrap();
        assert_eq!(empty.value, Complex::ZERO);
    }

    #[test]
    fn principal_values_fold_the_pole() {
        let pv = principal(&mut real(|x| 1.0 / x), -1.0, 2.0, 0.0).unwrap();
        assert!((pv.value.re - LN_2).abs() < 1.0e-11, "{:?}", pv);
        let balanced = principal(&mut real(|x| 1.0 / x), -1.0, 1.0, 0.0).unwrap();
        assert!(balanced.value.abs() < 1.0e-12);
    }

    #[test]
    fn names_resolve_both_ways() {
        for (name, kind) in NAMES {
            assert_eq!(quadrature(name), Some(kind));
            assert_eq!(kind.name(), name);
        }
        assert_eq!(Quadrature::Principal.limits(), 3);
        assert!(quadrature("sum").is_none());
    }
}