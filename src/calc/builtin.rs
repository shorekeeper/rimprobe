//! Built in constants and functions.
//!
//! Both sets are fixed, which lets the parser tell a call from a product when
//! a name is followed by a parenthesis, and lets an assignment refuse a name
//! that already means something.

use std::f64::consts::{E, LN_10, PI};

use super::complex::Complex;
use super::dimension::Dimension;
use super::unit;
use super::value::{Checked, Value};

/// Largest argument count of any function.
pub const MAX_ARITY: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    Sqrt,
    Exp,
    Ln,
    Log10,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Abs,
    Arg,
    Re,
    Im,
    Conj,
    Polar,
    /// Level of a field quantity in decibels, 20 log10 |x|.
    Db,
    /// Return loss of a reflection coefficient in decibels, -20 log10 |g|.
    Rl,
    /// Standing wave ratio of a reflection coefficient, (1 + |g|) / (1 - |g|).
    Vswr,
    /// Reflection coefficient of an impedance against a reference,
    /// (z - z0) / (z + z0).
    Refl,
    /// Largest whole number at or below a real, dimensionless argument.
    Floor,
    /// Smallest whole number at or above a real, dimensionless argument.
    Ceil,
    /// Nearest whole number; a half is rounded away from zero.
    Round,
    /// -1, 0 or 1 by the sign of a real quantity.
    Sign,
    /// Remainder of a floored division, which has the sign of the divisor.
    Mod,
    /// Smaller of two real quantities of one dimension.
    Min,
    /// Larger of two real quantities of one dimension.
    Max,
    /// Angle of the point (x, y), for the arguments y and x.
    Atan2,
    /// Root of the first argument, of the degree the second one states.
    Root,
    /// Logarithm of the first argument to the base of the second.
    Log,
    /// Level of a power quantity in decibels, 10 log10 |x|.
    Db10,
    /// Field ratio of a level in decibels, 10^(x / 20).
    Undb,
    /// Level of a power against one milliwatt, in decibels.
    Dbm,
    /// Power of a level in decibels against one milliwatt.
    FromDbm,
    /// Wavelength at a frequency in a medium with a velocity factor.
    Wavelength,
    /// Skin depth at a frequency in a conductor of a stated conductivity.
    SkinDepth,
    /// Nearest nominal value of an E series: 6, 12, 24, 48, 96 or 192.
    Eseries,
}

const FUNCTIONS: &[(&str, Function)] = &[
    ("sqrt", Function::Sqrt),
    ("exp", Function::Exp),
    ("ln", Function::Ln),
    ("log10", Function::Log10),
    ("sin", Function::Sin),
    ("cos", Function::Cos),
    ("tan", Function::Tan),
    ("asin", Function::Asin),
    ("acos", Function::Acos),
    ("atan", Function::Atan),
    ("sinh", Function::Sinh),
    ("cosh", Function::Cosh),
    ("tanh", Function::Tanh),
    ("abs", Function::Abs),
    ("arg", Function::Arg),
    ("re", Function::Re),
    ("im", Function::Im),
    ("conj", Function::Conj),
    ("polar", Function::Polar),
    ("db", Function::Db),
    ("rl", Function::Rl),
    ("vswr", Function::Vswr),
    ("refl", Function::Refl),
    ("floor", Function::Floor),
    ("ceil", Function::Ceil),
    ("round", Function::Round),
    ("sign", Function::Sign),
    ("mod", Function::Mod),
    ("min", Function::Min),
    ("max", Function::Max),
    ("atan2", Function::Atan2),
    ("root", Function::Root),
    ("log", Function::Log),
    ("db10", Function::Db10),
    ("undb", Function::Undb),
    ("dbm", Function::Dbm),
    ("fromdbm", Function::FromDbm),
    ("wavelength", Function::Wavelength),
    ("skin_depth", Function::SkinDepth),
    ("eseries", Function::Eseries),
];

pub fn function(name: &str) -> Option<Function> {
    FUNCTIONS.iter().find(|(known, _)| *known == name).map(|(_, function)| *function)
}

impl Function {
    pub fn name(self) -> &'static str {
        FUNCTIONS.iter().find(|(_, function)| *function == self).map_or("", |(name, _)| *name)
    }

    /// Arguments `apply` takes. A function that folds accepts more in an
    /// expression; see `folds`.
    pub fn arity(self) -> usize {
        match self {
            Function::Polar | Function::Refl | Function::Mod | Function::Min | Function::Max => 2,
            Function::Atan2 | Function::Root | Function::Log => 2,
            Function::Wavelength | Function::SkinDepth | Function::Eseries => 2,
            _ => 1,
        }
    }

    /// True when a longer argument list is read as a chain of calls:
    /// min(a, b, c) is min(min(a, b), c).
    pub fn folds(self) -> bool {
        matches!(self, Function::Min | Function::Max)
    }

    /// Position of the argument that is an angle, when there is one.
    pub fn angle_argument(self) -> Option<usize> {
        match self {
            Function::Sin | Function::Cos | Function::Tan => Some(0),
            Function::Polar => Some(1),
            _ => None,
        }
    }

    /// True when the result is an angle.
    pub fn gives_angle(self) -> bool {
        matches!(self, Function::Asin | Function::Acos | Function::Atan | Function::Atan2 | Function::Arg)
    }

    /// Exact value of `sin`, `cos`, `tan` or `polar` for an angle stated in
    /// degrees that is a whole number of quarter turns. The sine and the
    /// cosine are 0, 1 or -1 there, which the angle converted to radians
    /// misses by the rounding of pi. `tan` is refused at its poles. `None`
    /// for every other function and angle; those go through `apply` with the
    /// angle converted.
    ///
    /// `args` is the slice `apply` would take. The uncertainty of the angle
    /// enters through the exact slope per radian.
    pub fn quadrant(self, args: &[Value]) -> Option<Checked> {
        // Sine and cosine after nought to three quarter turns.
        const TURNS: [(f64, f64); 4] = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)];

        let angle = *args.get(self.angle_argument()?)?;
        if !angle.dim.is_none() || angle.z.im != 0.0 || angle.z.re % 90.0 != 0.0 {
            return None;
        }
        // The remainder is exact, so the quotient is a whole number from -3 to 3.
        let turns = ((angle.z.re % 360.0) / 90.0) as i32;
        let (sin, cos) = TURNS[turns.rem_euclid(4) as usize];
        let unc = angle.unc * (PI / 180.0);
        let real = |x: f64, slope: f64| -> Checked {
            Ok(Value { z: Complex::real(x), unc: unc * slope, dim: Dimension::NONE })
        };
        Some(match self {
            Function::Sin => real(sin, cos.abs()),
            Function::Cos => real(cos, sin.abs()),
            Function::Tan if cos == 0.0 => Err("tan has a pole at this angle".to_string()),
            Function::Tan => real(0.0, 1.0),
            Function::Polar => {
                let base = args[0];
                let spread = base.unc.hypot(unc * base.z.abs());
                if !spread.is_finite() {
                    return Some(Err("the result is not finite".to_string()));
                }
                // A product with 0, 1 and -1 is exact; adding zero leaves no
                // negative zero behind.
                Ok(Value { z: base.z * Complex::new(cos, sin) + Complex::ZERO, unc: spread, dim: base.dim })
            }
            _ => return None,
        })
    }

    /// Applies the function. The slice holds exactly `arity` values; the
    /// parser guarantees it.
    pub fn apply(self, args: &[Value]) -> Checked {
        let (a, name) = (args[0], self.name());
        match self {
            Function::Sqrt => a.sqrt(),
            Function::Exp => a.analytic(name, Complex::exp, Complex::exp),
            Function::Ln => a.analytic(name, Complex::ln, |z| Complex::ONE / z),
            Function::Log10 => {
                a.analytic(name, |z| z.ln() * (1.0 / LN_10), |z| Complex::real(1.0 / LN_10) / z)
            }
            // The modulus of the slope is all that is used, so signs are dropped.
            Function::Sin => a.analytic(name, Complex::sin, Complex::cos),
            Function::Cos => a.analytic(name, Complex::cos, Complex::sin),
            Function::Tan => a.analytic(name, Complex::tan, |z| {
                let c = z.cos();
                Complex::ONE / (c * c)
            }),
            Function::Sinh => a.analytic(name, Complex::sinh, Complex::cosh),
            Function::Cosh => a.analytic(name, Complex::cosh, Complex::sinh),
            Function::Tanh => a.analytic(name, Complex::tanh, |z| {
                let c = z.cosh();
                Complex::ONE / (c * c)
            }),
            Function::Asin => {
                a.analytic(name, Complex::asin, |z| Complex::ONE / (Complex::ONE - z * z).sqrt())
            }
            Function::Acos => {
                a.analytic(name, Complex::acos, |z| Complex::ONE / (Complex::ONE - z * z).sqrt())
            }
            Function::Atan => a.analytic(name, Complex::atan, |z| Complex::ONE / (Complex::ONE + z * z)),
            Function::Abs => Ok(a.abs()),
            Function::Arg => Ok(a.arg()),
            Function::Re => Ok(a.re()),
            Function::Im => Ok(a.im()),
            Function::Conj => Ok(a.conj()),
            Function::Polar => a.polar(args[1]),
            Function::Db => of_modulus(a, name, |m| 20.0 * m.log10(), |m| 20.0 / (LN_10 * m)),
            Function::Rl => of_modulus(a, name, |m| -20.0 * m.log10(), |m| 20.0 / (LN_10 * m)),
            // A coefficient of one or more has no standing wave ratio; the
            // infinity is reported as a result that is not finite.
            Function::Vswr => of_modulus(
                a,
                name,
                |m| if m < 1.0 { (1.0 + m) / (1.0 - m) } else { f64::INFINITY },
                |m| 2.0 / ((1.0 - m) * (1.0 - m)),
            ),
            // Numerator and denominator share both operands, which the
            // uncorrelated propagation overstates.
            Function::Refl => {
                let (difference, sum) = (a.sub(args[1])?, a.add(args[1])?);
                difference.div(sum)
            }
            Function::Floor => rounded(a, name, f64::floor),
            Function::Ceil => rounded(a, name, f64::ceil),
            Function::Round => rounded(a, name, f64::round),
            Function::Sign => {
                let x = real_of(a, name)?;
                Ok(Value::number(if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 }))
            }
            Function::Mod => modulo(a, args[1]),
            Function::Min => extreme(a, args[1], name, false),
            Function::Max => extreme(a, args[1], name, true),
            Function::Atan2 => atan2(a, args[1]),
            Function::Root => root(a, args[1]),
            Function::Log => {
                let ln = |v: Value| v.analytic(name, Complex::ln, |z| Complex::ONE / z);
                ln(a)?.div(ln(args[1])?)
            }
            Function::Db10 => of_modulus(a, name, |m| 10.0 * m.log10(), |m| 10.0 / (LN_10 * m)),
            Function::Undb => a.analytic(
                name,
                |z| (z * (LN_10 / 20.0)).exp(),
                |z| (z * (LN_10 / 20.0)).exp() * (LN_10 / 20.0),
            ),
            Function::Dbm => {
                if a.dim != WATT {
                    return Err(format!("dbm needs a power, got {}", unit::label(a.dim)));
                }
                let ratio = a.div(Value::new(Complex::real(1.0e-3), WATT))?;
                of_modulus(ratio, name, |m| 10.0 * m.log10(), |m| 10.0 / (LN_10 * m))
            }
            Function::FromDbm => {
                let ratio = a.analytic(
                    name,
                    |z| (z * (LN_10 / 10.0)).exp(),
                    |z| (z * (LN_10 / 10.0)).exp() * (LN_10 / 10.0),
                )?;
                ratio.mul(Value::new(Complex::real(1.0e-3), WATT))
            }
            Function::Wavelength => wavelength(a, args[1]),
            Function::SkinDepth => skin_depth(a, args[1]),
            Function::Eseries => e_series(a, args[1]),
        }
    }
}

/// Applies a real function of the modulus of a dimensionless argument.
/// `slope` is its derivative, which scales the uncertainty: the modulus of a
/// point in the disc differs from that of the centre by the radius at most.
fn of_modulus(a: Value, name: &str, function: fn(f64) -> f64, slope: fn(f64) -> f64) -> Checked {
    if !a.dim.is_none() {
        return Err(format!("{} needs a dimensionless argument", name));
    }
    let modulus = a.z.abs();
    let result = function(modulus);
    let unc = if a.unc == 0.0 { 0.0 } else { a.unc * slope(modulus).abs() };
    if !result.is_finite() || !unc.is_finite() {
        return Err("the result is not finite".to_string());
    }
    Ok(Value { z: Complex::real(result), unc, dim: Dimension::NONE })
}

/// Real part of an argument that has to be real.
fn real_of(a: Value, name: &str) -> Result<f64, String> {
    if a.z.im != 0.0 {
        return Err(format!("{} needs a real argument", name));
    }
    Ok(a.z.re)
}

/// Real parts of two arguments that have to be real and share a dimension.
fn real_pair(a: Value, b: Value, name: &str) -> Result<(f64, f64), String> {
    let pair = (real_of(a, name)?, real_of(b, name)?);
    if a.dim != b.dim {
        let (first, second) = (unit::label(a.dim), unit::label(b.dim));
        return Err(format!("{} needs both arguments in one unit, got {} and {}", name, first, second));
    }
    Ok(pair)
}

/// Applies a rounding to a real, dimensionless argument. A quantity is
/// refused, because its whole part depends on the unit it is stated in. The
/// result is exact: an uncertainty has no first order image under a step.
fn rounded(a: Value, name: &str, function: fn(f64) -> f64) -> Checked {
    if !a.dim.is_none() {
        return Err(format!("{} needs a dimensionless argument", name));
    }
    Ok(Value::number(function(real_of(a, name)?)))
}

/// Remainder of a floored division: mod(-1, 3) is 2 and mod(7.5, -2) is -0.5.
fn modulo(a: Value, b: Value) -> Checked {
    let (x, y) = real_pair(a, b, "mod")?;
    if y == 0.0 {
        return Err("mod by zero".to_string());
    }
    // The truncated remainder is exact; it is moved by one divisor where its
    // sign differs from that of the divisor.
    let rest = x % y;
    let rest = if rest != 0.0 && (rest < 0.0) != (y < 0.0) { rest + y } else { rest };
    // The whole quotient scales the uncertainty of the divisor.
    let unc = if b.unc == 0.0 { a.unc } else { a.unc.hypot(b.unc * ((x - rest) / y).round().abs()) };
    if !unc.is_finite() {
        return Err("the result is not finite".to_string());
    }
    Ok(Value { z: Complex::real(rest), unc, dim: a.dim })
}

/// The smaller or the larger of two real quantities, returned whole, with
/// its own uncertainty.
fn extreme(a: Value, b: Value, name: &str, larger: bool) -> Checked {
    let (x, y) = real_pair(a, b, name)?;
    Ok(if (y > x) == larger { b } else { a })
}

/// Angle of the point (x, y) in radians, in (-pi, pi]. The origin has the
/// angle nought.
fn atan2(y: Value, x: Value) -> Checked {
    let (b, a) = real_pair(y, x, "atan2")?;
    // d atan2 = (x dy - y dx) / (x^2 + y^2)
    let radius = a.hypot(b);
    let unc = if radius > 0.0 { (a / radius * y.unc).hypot(b / radius * x.unc) / radius } else { 0.0 };
    if !unc.is_finite() {
        return Err("the result is not finite".to_string());
    }
    Ok(Value { z: Complex::real(b.atan2(a)), unc, dim: Dimension::NONE })
}

/// Root of a stated degree. A negative real under an odd whole degree has a
/// real root, which is the one returned; every other case is the principal
/// value of a^(1 / n).
fn root(a: Value, n: Value) -> Checked {
    let exponent = Value::number(1.0).div(n)?;
    let degree = n.z.re;
    let odd = n.z.im == 0.0 && degree == degree.trunc() && (degree % 2.0).abs() == 1.0;
    if odd && a.z.im == 0.0 && a.z.re < 0.0 {
        return Ok(a.neg().pow(exponent)?.neg());
    }
    a.pow(exponent)
}

impl Function {
    /// Applies the function with angles in radians or, with `degrees`, in
    /// degrees: an angle argument is then taken in degrees and an angle
    /// result given in degrees. A whole number of quarter turns has its
    /// exact value, which the conversion to radians would miss; see
    /// `quadrant`. The slice holds exactly `arity` values.
    pub fn apply_in(self, args: &[Value], degrees: bool) -> Checked {
        if !degrees {
            return self.apply(args);
        }
        let mut values = [Value::number(0.0); MAX_ARITY];
        values[..args.len()].copy_from_slice(args);
        let values = &mut values[..args.len()];
        if let Some(k) = self.angle_argument() {
            if let Some(exact) = self.quadrant(values) {
                return exact;
            }
            values[k] = turned(values[k], PI / 180.0);
        }
        let result = self.apply(values)?;
        Ok(if self.gives_angle() { turned(result, 180.0 / PI) } else { result })
    }
}

/// A value and its uncertainty times a real factor.
fn turned(value: Value, factor: f64) -> Value {
    Value { z: value.z * factor, unc: value.unc * factor, dim: value.dim }
}

const METRE: Dimension = Dimension::of([1, 0, 0, 0, 0, 0, 0]);
const WATT: Dimension = Dimension::of([2, 1, -3, 0, 0, 0, 0]);

/// Wavelength of a frequency: the speed of light over the frequency, times
/// the velocity factor of the medium, which is one in vacuum.
fn wavelength(f: Value, factor: Value) -> Checked {
    let c0 = Value::new(Complex::real(299_792_458.0), Dimension::of([1, 0, -1, 0, 0, 0, 0]));
    let length = c0.div(f)?.mul(factor)?;
    if length.dim != METRE {
        return Err("wavelength takes a frequency and a velocity factor, as in wavelength(100 MHz, 0.66)".to_string());
    }
    Ok(length)
}

/// Skin depth sqrt(1 / (pi f mu0 sigma)) of a conductor that is not
/// magnetic. A relative permeability is stated as a factor of the
/// conductivity.
fn skin_depth(f: Value, sigma: Value) -> Checked {
    let mu0 = Value::new(Complex::real(1.256_637_061_27e-6), Dimension::of([1, 1, -2, -2, 0, 0, 0]));
    let product = Value::number(PI).mul(f)?.mul(mu0)?.mul(sigma)?;
    let depth = Value::number(1.0).div(product)?.sqrt()?;
    if depth.dim != METRE {
        return Err("skin_depth takes a frequency and a conductivity, as in skin_depth(1 MHz, 58 MS / m)".to_string());
    }
    Ok(depth)
}

/// Nominal values of the series E24 within one decade. E12 is every second
/// of them and E6 every fourth.
const E24: [f64; 24] = [
    1.0, 1.1, 1.2, 1.3, 1.5, 1.6, 1.8, 2.0, 2.2, 2.4, 2.7, 3.0, 3.3, 3.6, 3.9, 4.3, 4.7, 5.1, 5.6, 6.2, 6.8, 7.5,
    8.2, 9.1,
];

/// Nominal value of an E series nearest to a positive real quantity, by
/// ratio. The unit is kept and the result is exact. The series above E24
/// are powers of ten rounded to three digits, with the one value the
/// standard states otherwise.
fn e_series(a: Value, n: Value) -> Checked {
    let x = real_of(a, "eseries")?;
    if !(x > 0.0) || !x.is_finite() {
        return Err("eseries needs a positive real quantity".to_string());
    }
    let known = n.dim.is_none() && n.z.im == 0.0 && [6.0, 12.0, 24.0, 48.0, 96.0, 192.0].contains(&n.z.re);
    if !known {
        return Err("the series is one of 6, 12, 24, 48, 96 and 192".to_string());
    }
    let steps = n.z.re as usize;
    let nominal = |k: usize| -> f64 {
        if steps <= 24 {
            return E24[k * (24 / steps)];
        }
        let value = (10f64.powf(k as f64 / steps as f64) * 100.0).round() / 100.0;
        // E192 lists 9.20 where the rounded power gives 9.19.
        if steps == 192 && k == 185 { 9.2 } else { value }
    };
    let decade = 10f64.powf(x.log10().floor());
    let mantissa = x / decade;
    // The first value of the next decade is a candidate as well.
    let mut best = 10.0f64;
    for k in 0..steps {
        let value = nominal(k);
        if (value / mantissa).ln().abs() < (best / mantissa).ln().abs() {
            best = value;
        }
    }
    let nearest = best * decade;
    if !nearest.is_finite() {
        return Err("the result is not finite".to_string());
    }
    Ok(Value { z: Complex::real(nearest), unc: 0.0, dim: a.dim })
}

/// Value of a built in constant.
///
/// The electromagnetic constants are the CODATA 2022 recommended values and
/// are carried as exact. Their relative uncertainty is 1.6e-10, far below
/// anything displayed, and they are fully correlated with each other, which
/// the uncorrelated propagation of the value layer would misstate.
pub fn constant(name: &str) -> Option<Value> {
    let quantity = |x: f64, dim: [i8; 7]| Value::new(Complex::real(x), Dimension::of(dim));
    Some(match name {
        "pi" => Value::number(PI),
        "e" => Value::number(E),
        "i" | "j" => Value::new(Complex::I, Dimension::NONE),
        // Speed of light in vacuum, m / s, exact by definition.
        "c0" => quantity(299_792_458.0, [1, 0, -1, 0, 0, 0, 0]),
        // Vacuum magnetic permeability, H / m.
        "mu0" => quantity(1.256_637_061_27e-6, [1, 1, -2, -2, 0, 0, 0]),
        // Vacuum electric permittivity, F / m.
        "eps0" => quantity(8.854_187_8188e-12, [-3, -1, 4, 2, 0, 0, 0]),
        // Characteristic impedance of vacuum, ohm.
        "eta0" => quantity(376.730_313_412, [2, 1, -3, -2, 0, 0, 0]),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_resolve_both_ways() {
        for (name, function) in FUNCTIONS {
            assert_eq!(super::function(name), Some(*function));
            assert_eq!(function.name(), *name);
            assert!(function.arity() <= MAX_ARITY);
        }
        assert!(super::function("nothing").is_none());
        assert!(Function::Min.folds() && !Function::Mod.folds());
    }

    #[test]
    fn vacuum_constants_are_consistent() {
        let (c0, mu0) = (constant("c0").unwrap(), constant("mu0").unwrap());
        let (eps0, eta0) = (constant("eps0").unwrap(), constant("eta0").unwrap());
        let impedance = mu0.mul(c0).unwrap();
        assert_eq!(impedance.dim, eta0.dim);
        assert!((impedance.z.re / eta0.z.re - 1.0).abs() < 1.0e-9);
        let unity = mu0.mul(eps0).unwrap().mul(c0).unwrap().mul(c0).unwrap();
        assert!(unity.dim.is_none());
        assert!((unity.z.re - 1.0).abs() < 1.0e-9);
    }

    #[test]
    fn rf_functions_convert_reflection_coefficients() {
        let real = |function: Function, x: f64| function.apply(&[Value::number(x)]).unwrap().z.re;
        assert!((real(Function::Db, 0.1) + 20.0).abs() < 1.0e-12);
        assert!((real(Function::Rl, 0.1) - 20.0).abs() < 1.0e-12);
        assert!((real(Function::Vswr, 0.5) - 3.0).abs() < 1.0e-12);
        assert!(Function::Vswr.apply(&[Value::number(1.0)]).is_err());
        assert!(Function::Db.apply(&[Value::number(0.0)]).is_err());

        let ohm = Dimension::of([2, 1, -3, -2, 0, 0, 0]);
        let (z, z0) = (Value::new(Complex::real(100.0), ohm), Value::new(Complex::real(50.0), ohm));
        let gamma = Function::Refl.apply(&[z, z0]).unwrap();
        assert!(gamma.dim.is_none() && (gamma.z.re - 1.0 / 3.0).abs() < 1.0e-12);
        assert!(Function::Refl.apply(&[z, Value::number(50.0)]).is_err());
    }

    #[test]
    fn real_functions_round_order_and_wrap() {
        let call = |function: Function, args: &[f64]| {
            let values: Vec<Value> = args.iter().map(|x| Value::number(*x)).collect();
            function.apply(&values).unwrap().z.re
        };
        assert_eq!(call(Function::Floor, &[-2.5]), -3.0);
        assert_eq!(call(Function::Ceil, &[-2.5]), -2.0);
        assert_eq!(call(Function::Round, &[2.5]), 3.0);
        assert_eq!(call(Function::Sign, &[-0.1]), -1.0);
        assert_eq!(call(Function::Mod, &[-1.0, 3.0]), 2.0);
        assert_eq!(call(Function::Mod, &[7.5, -2.0]), -0.5);
        assert_eq!(call(Function::Min, &[2.0, -3.0]), -3.0);
        assert_eq!(call(Function::Max, &[2.0, -3.0]), 2.0);
        assert!((call(Function::Atan2, &[1.0, -1.0]) - 0.75 * PI).abs() < 1.0e-12);
        assert!((call(Function::Root, &[-8.0, 3.0]) + 2.0).abs() < 1.0e-12);
        assert!((call(Function::Log, &[8.0, 2.0]) - 3.0).abs() < 1.0e-12);

        // An even root of a negative number is the principal, complex one.
        let even = Function::Root.apply(&[Value::number(-4.0), Value::number(2.0)]).unwrap();
        assert!((even.z - Complex::new(0.0, 2.0)).abs() < 1.0e-12);

        let length = Value::new(Complex::real(1.0), Dimension::of([1, 0, 0, 0, 0, 0, 0]));
        let imaginary = Value::new(Complex::I, Dimension::NONE);
        assert!(Function::Floor.apply(&[length]).is_err());
        assert!(Function::Min.apply(&[length, Value::number(1.0)]).is_err());
        assert!(Function::Max.apply(&[imaginary, Value::number(1.0)]).is_err());
        assert!(Function::Mod.apply(&[Value::number(1.0), Value::number(0.0)]).is_err());
        assert!(Function::Root.apply(&[Value::number(2.0), Value::number(0.0)]).is_err());
        assert_eq!(Function::Sign.apply(&[length]).unwrap(), Value::number(1.0));
    }

    #[test]
    fn rf_utilities_convert_levels_and_lengths() {
        let hertz = Dimension::of([0, 0, -1, 0, 0, 0, 0]);
        let level = Function::Dbm.apply(&[Value::new(Complex::real(1.0), WATT)]).unwrap();
        assert!((level.z.re - 30.0).abs() < 1.0e-9 && level.dim.is_none());
        let power = Function::FromDbm.apply(&[Value::number(30.0)]).unwrap();
        assert!((power.z.re - 1.0).abs() < 1.0e-9 && power.dim == WATT);
        assert!(Function::Dbm.apply(&[Value::number(1.0)]).is_err());
        assert!((Function::Db10.apply(&[Value::number(100.0)]).unwrap().z.re - 20.0).abs() < 1.0e-9);
        assert!((Function::Undb.apply(&[Value::number(20.0)]).unwrap().z.re - 10.0).abs() < 1.0e-9);

        let f = Value::new(Complex::real(1.0e8), hertz);
        let length = Function::Wavelength.apply(&[f, Value::number(0.66)]).unwrap();
        assert!((length.z.re - 2.997_924_58 * 0.66).abs() < 1.0e-9 && length.dim == METRE);
        assert!(Function::Wavelength.apply(&[Value::number(1.0), Value::number(1.0)]).is_err());

        // Copper at one megahertz: about 66 micrometres.
        let sigma = Value::new(Complex::real(5.8e7), Dimension::of([-3, -1, 3, 2, 0, 0, 0]));
        let depth = Function::SkinDepth.apply(&[Value::new(Complex::real(1.0e6), hertz), sigma]).unwrap();
        assert!((depth.z.re - 6.6e-5).abs() < 1.0e-6 && depth.dim == METRE);
        assert!(Function::SkinDepth.apply(&[f, Value::number(1.0)]).is_err());

        let nearest = |x: f64, n: f64| Function::Eseries.apply(&[Value::number(x), Value::number(n)]).unwrap().z.re;
        assert!((nearest(4600.0, 24.0) - 4700.0).abs() < 1.0e-6);
        assert!((nearest(5.0, 6.0) - 4.7).abs() < 1.0e-9);
        assert!((nearest(9.8, 12.0) - 10.0).abs() < 1.0e-9);
        assert!((nearest(9.2, 192.0) - 9.2).abs() < 1.0e-9);
        assert!(Function::Eseries.apply(&[Value::number(1.0), Value::number(7.0)]).is_err());
        assert!(Function::Eseries.apply(&[Value::number(-1.0), Value::number(6.0)]).is_err());
    }

    #[test]
    fn quarter_turns_in_degrees_are_exact() {
        let at = |function: Function, degrees: f64| {
            function.quadrant(&[Value::number(degrees)]).map(|result| result.map(|value| value.z.re))
        };
        assert_eq!(at(Function::Sin, 180.0), Some(Ok(0.0)));
        assert_eq!(at(Function::Sin, -90.0), Some(Ok(-1.0)));
        assert_eq!(at(Function::Cos, 270.0), Some(Ok(0.0)));
        assert_eq!(at(Function::Cos, -540.0), Some(Ok(-1.0)));
        assert_eq!(at(Function::Tan, 360.0), Some(Ok(0.0)));
        assert!(matches!(at(Function::Tan, 90.0), Some(Err(_))));
        assert_eq!(at(Function::Sin, 45.0), None);
        assert_eq!(at(Function::Exp, 90.0), None);

        let turned = Function::Polar.quadrant(&[Value::number(-2.0), Value::number(90.0)]).unwrap().unwrap();
        assert_eq!(turned.z, Complex::new(0.0, -2.0));
        assert!(turned.z.re.is_sign_positive());

        // The slope of the sine is one per radian at its zeros.
        let spread = Value { z: Complex::real(180.0), unc: 1.0, dim: Dimension::NONE };
        let zero = Function::Sin.quadrant(&[spread]).unwrap().unwrap();
        assert!((zero.unc - PI / 180.0).abs() < 1.0e-15);
    }

    #[test]
    fn transcendental_functions_refuse_dimensions() {
        let length = Value::new(Complex::real(1.0), Dimension::of([1, 0, 0, 0, 0, 0, 0]));
        assert!(Function::Sin.apply(&[length]).is_err());
        assert!(Function::Abs.apply(&[length]).is_ok());
        assert!(Function::Arg.apply(&[length]).unwrap().dim.is_none());
    }
}