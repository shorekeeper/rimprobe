//! Calculator number: a complex value with a dimension and an uncertainty.
//!
//! The complex part is stored in the coherent SI unit of its dimension, so a
//! quantity entered as 10 nH and one entered as 1e-8 H are the same value.
//! Every operation checks dimensions before it computes, and reports a result
//! that is not finite instead of returning it.
//!
//! ## Uncertainty
//!
//! The uncertainty is one non negative real: the radius of a disc around the
//! value in the complex plane, in the unit of the value. Propagation is first
//! order and treats operands as uncorrelated, combining their contributions in
//! quadrature. An expression that uses one uncertain quantity twice is
//! therefore misjudged: x - x reports sqrt(2) times the radius of x rather
//! than nought.
//!
//! One radius suffices because an analytic function maps a small disc onto a
//! disc scaled by the modulus of its derivative.

use std::f64::consts::PI;

use super::complex::Complex;
use super::dimension::Dimension;
use super::unit;

/// Result of an operation; the error is a message without a position.
pub type Checked = Result<Value, String>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Value {
    /// Value in the coherent SI unit of `dim`.
    pub z: Complex,
    /// Radius of the uncertainty disc, in the same unit. Nought when exact.
    pub unc: f64,
    pub dim: Dimension,
}

/// Relative complex difference of a value against a reference.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Difference {
    /// |a - b| / |b| in percent.
    pub percent: f64,
    /// arg(a / b) in degrees, in (-180, 180].
    pub degrees: f64,
}

/// Lost digits from which a result is marked as affected by cancellation. A
/// double carries just under sixteen, so the mark appears once fewer than ten
/// are left.
pub const LOSS_THRESHOLD: f64 = 6.0;

/// Decimal digits lost to cancellation when operands of modulus up to
/// `largest` combine into a result of modulus `result`: the logarithm of
/// their ratio, between nought and sixteen.
///
/// A result of exactly zero reports no loss. Its relative error is undefined,
/// and equal operands cancelling exactly is the common and harmless case.
pub fn lost_digits(largest: f64, result: f64) -> f64 {
    if !(largest > 0.0) || !(result > 0.0) || !largest.is_finite() {
        return 0.0;
    }
    (largest / result).log10().clamp(0.0, 16.0)
}

fn out_of_range() -> String {
    "a dimension exponent leaves the supported range".to_string()
}

impl Value {
    /// Exact value of a dimension.
    pub fn new(z: Complex, dim: Dimension) -> Value {
        Value { z, unc: 0.0, dim }
    }

    /// Exact dimensionless real.
    pub fn number(x: f64) -> Value {
        Value::new(Complex::real(x), Dimension::NONE)
    }

    fn checked(z: Complex, unc: f64, dim: Dimension) -> Checked {
        if z.is_finite() && unc.is_finite() {
            Ok(Value { z, unc, dim })
        } else {
            Err("the result is not finite".to_string())
        }
    }

    fn same_dimension(self, rhs: Value, action: &str) -> Result<(), String> {
        if self.dim == rhs.dim {
            return Ok(());
        }
        Err(format!("cannot {} {} and {}", action, unit::label(self.dim), unit::label(rhs.dim)))
    }

    pub fn add(self, rhs: Value) -> Checked {
        self.same_dimension(rhs, "add")?;
        Value::checked(self.z + rhs.z, self.unc.hypot(rhs.unc), self.dim)
    }

    pub fn sub(self, rhs: Value) -> Checked {
        self.same_dimension(rhs, "subtract")?;
        Value::checked(self.z - rhs.z, self.unc.hypot(rhs.unc), self.dim)
    }

    pub fn mul(self, rhs: Value) -> Checked {
        let dim = self.dim.times(rhs.dim).ok_or_else(out_of_range)?;
        // Exact factors leave an exact product. The moduli are not formed
        // for them: one may overflow where the product is finite.
        let exact = self.unc == 0.0 && rhs.unc == 0.0;
        let unc = if exact { 0.0 } else { (self.unc * rhs.z.abs()).hypot(rhs.unc * self.z.abs()) };
        Value::checked(self.z * rhs.z, unc, dim)
    }

    pub fn div(self, rhs: Value) -> Checked {
        let divisor = rhs.z.abs();
        if divisor == 0.0 {
            return Err("division by zero".to_string());
        }
        let dim = self.dim.over(rhs.dim).ok_or_else(out_of_range)?;
        // Two separate quotients: the squared divisor may underflow to zero
        // where each quotient is still representable.
        // The modulus of an exact dividend is not formed; see `mul`.
        let exact = self.unc == 0.0 && rhs.unc == 0.0;
        let unc =
            if exact { 0.0 } else { (self.unc / divisor).hypot((rhs.unc / divisor) * (self.z.abs() / divisor)) };
        Value::checked(self.z / rhs.z, unc, dim)
    }

    pub fn neg(self) -> Value {
        Value { z: -self.z, ..self }
    }

    /// Principal power.
    ///
    /// The exponent is dimensionless. A base that carries a dimension accepts
    /// only an exact real exponent that leaves every dimension exponent
    /// rational, because m^0.3 or m^i names no unit.
    pub fn pow(self, exponent: Value) -> Checked {
        if !exponent.dim.is_none() {
            let got = unit::label(exponent.dim);
            return Err(format!("an exponent must be dimensionless, got {}", got));
        }
        let (z, w) = (self.z, exponent.z);
        let dim = if self.dim.is_none() {
            self.dim
        } else {
            let base = unit::label(self.dim);
            if w.im != 0.0 || exponent.unc != 0.0 {
                return Err(format!("{} cannot be raised to a complex or uncertain power", base));
            }
            self.dim
                .powf(w.re)
                .ok_or_else(|| format!("{} cannot be raised to the power {}", base, w.re))?
        };

        if z == Complex::ZERO {
            if w == Complex::ZERO {
                return Ok(Value::new(Complex::ONE, dim));
            }
            if w.re <= 0.0 {
                return Err("zero cannot be raised to a non-positive power".to_string());
            }
            // The derivative at zero is finite only for the first power.
            let unc = if w == Complex::ONE { self.unc } else { 0.0 };
            return Value::checked(Complex::ZERO, unc, dim);
        }

        // d(z^w) = w z^(w - 1) dz + z^w ln z dw
        let result = z.pow(w);
        let size = result.abs();
        let from_base = self.unc * w.abs() * (size / z.abs());
        let from_exponent = exponent.unc * size * z.ln().abs();
        Value::checked(result, from_base.hypot(from_exponent), dim)
    }

    /// Attaches an uncertainty: the modulus of `radius` is combined with any
    /// uncertainty the value already has. An uncertainty of the radius itself
    /// is ignored.
    pub fn uncertain(self, radius: Value) -> Checked {
        if self.dim != radius.dim {
            return Err(format!(
                "the uncertainty is {} but the value is {}",
                unit::label(radius.dim),
                unit::label(self.dim)
            ));
        }
        Value::checked(self.z, self.unc.hypot(radius.z.abs()), self.dim)
    }

    /// Principal square root, halving every dimension exponent.
    pub fn sqrt(self) -> Checked {
        let dim = self.dim.powf(0.5).ok_or_else(|| {
            format!("the square root of {} has no representable dimension", unit::label(self.dim))
        })?;
        let root = self.z.sqrt();
        // At zero the derivative is unbounded, but the image of the disc is
        // known exactly: a disc of radius sqrt(unc).
        let unc = if self.unc == 0.0 {
            0.0
        } else if root == Complex::ZERO {
            self.unc.sqrt()
        } else {
            self.unc / (2.0 * root.abs())
        };
        Value::checked(root, unc, dim)
    }

    /// Applies an analytic function of a dimensionless argument. `slope` is
    /// its derivative; only the modulus is used.
    pub fn analytic(
        self,
        name: &str,
        function: fn(Complex) -> Complex,
        slope: fn(Complex) -> Complex,
    ) -> Checked {
        if !self.dim.is_none() {
            let got = unit::label(self.dim);
            return Err(format!("{} needs a dimensionless argument, got {}", name, got));
        }
        // Skipped for an exact argument, so a pole of the derivative next to a
        // regular point of the function does not turn nought into NaN.
        let unc = if self.unc == 0.0 { 0.0 } else { self.unc * slope(self.z).abs() };
        Value::checked(function(self.z), unc, Dimension::NONE)
    }

    /// Modulus. Every point of the disc lies within its radius of the centre,
    /// so the radius bounds the change of the modulus.
    pub fn abs(self) -> Value {
        Value { z: Complex::real(self.z.abs()), ..self }
    }

    /// Angle in radians, dimensionless whatever the argument is. The disc
    /// subtends about unc / |z|; one that reaches the origin spans every angle.
    pub fn arg(self) -> Value {
        let modulus = self.z.abs();
        let unc = if self.unc == 0.0 {
            0.0
        } else if modulus > self.unc {
            (self.unc / modulus).min(PI)
        } else {
            PI
        };
        Value { z: Complex::real(self.z.arg()), unc, dim: Dimension::NONE }
    }

    pub fn re(self) -> Value {
        Value { z: Complex::real(self.z.re), ..self }
    }

    pub fn im(self) -> Value {
        Value { z: Complex::real(self.z.im), ..self }
    }

    pub fn conj(self) -> Value {
        Value { z: self.z.conj(), ..self }
    }

    /// Rotates the value by a real angle in radians: with a real first
    /// argument this is the phasor of that modulus and angle.
    pub fn polar(self, angle: Value) -> Checked {
        if !angle.dim.is_none() || angle.z.im != 0.0 {
            return Err("the angle of polar must be a real dimensionless number".to_string());
        }
        let unc = self.unc.hypot(angle.unc * self.z.abs());
        Value::checked(self.z * Complex::from_polar(1.0, angle.z.re), unc, self.dim)
    }

    /// Order of two real quantities of one dimension. Uncertainties do not
    /// enter: the centres are compared.
    pub fn order(self, rhs: Value) -> Result<std::cmp::Ordering, String> {
        self.same_dimension(rhs, "compare")?;
        if self.z.im != 0.0 || rhs.z.im != 0.0 {
            return Err("complex numbers have no order".to_string());
        }
        self.z.re.partial_cmp(&rhs.z.re).ok_or_else(|| "the comparison is undefined".to_string())
    }

    /// Exact equality of two values of one dimension, complex ones included.
    pub fn equals(self, rhs: Value) -> Result<bool, String> {
        self.same_dimension(rhs, "compare")?;
        Ok(self.z == rhs.z)
    }

    /// Reads a truth value: a real, dimensionless number, true unless zero.
    pub fn truth(self) -> Result<bool, String> {
        if !self.dim.is_none() || self.z.im != 0.0 {
            return Err("a condition must be a real dimensionless number".to_string());
        }
        Ok(self.z.re != 0.0)
    }

    /// Relative complex difference against a reference of the same dimension.
    /// Uncertainties do not enter the result.
    pub fn difference(self, reference: Value) -> Result<Difference, String> {
        self.same_dimension(reference, "compare")?;
        let scale = reference.z.abs();
        if scale == 0.0 {
            return Err("the reference of a comparison is zero".to_string());
        }
        let percent = (self.z - reference.z).abs() / scale * 100.0;
        let degrees = (self.z / reference.z).arg().to_degrees();
        if percent.is_finite() && degrees.is_finite() {
            Ok(Difference { percent, degrees })
        } else {
            Err("the result is not finite".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OHM: Dimension = Dimension::of([2, 1, -3, -2, 0, 0, 0]);
    const VOLT: Dimension = Dimension::of([2, 1, -3, -1, 0, 0, 0]);

    fn uncertain(x: f64, unc: f64) -> Value {
        Value { z: Complex::real(x), unc, dim: Dimension::NONE }
    }

    #[test]
    fn sums_need_equal_dimensions() {
        let (r, v) = (Value::new(Complex::real(50.0), OHM), Value::new(Complex::real(1.0), VOLT));
        assert!(r.add(r).is_ok());
        assert!(r.add(v).unwrap_err().contains("cannot add"));
        assert!(r.sub(Value::number(1.0)).is_err());
        assert!(r.difference(v).is_err());
    }

    #[test]
    fn products_combine_dimensions() {
        let (r, v) = (Value::new(Complex::real(50.0), OHM), Value::new(Complex::real(10.0), VOLT));
        let current = v.div(r).unwrap();
        assert_eq!(current.dim, Dimension::of([0, 0, 0, 1, 0, 0, 0]));
        assert_eq!(current.mul(r).unwrap().dim, VOLT);
        assert!(v.div(Value::number(0.0)).is_err());
    }

    #[test]
    fn uncertainty_propagates_in_quadrature() {
        let (a, b) = (uncertain(10.0, 0.3), uncertain(5.0, 0.4));
        assert!((a.add(b).unwrap().unc - 0.5).abs() < 1.0e-12);
        // Relative radii 3 % and 8 % combine to sqrt(73) % of the product.
        assert!((a.mul(b).unwrap().unc - 50.0 * 0.0073f64.sqrt()).abs() < 1.0e-12);
        assert!((a.sqrt().unwrap().unc - 0.3 / (2.0 * 10f64.sqrt())).abs() < 1.0e-12);
        let squared = a.pow(Value::number(2.0)).unwrap();
        assert!((squared.unc - 6.0).abs() < 1.0e-12);
    }

    #[test]
    fn dimensioned_powers_need_rational_exponents() {
        let area = Value::new(Complex::real(4.0), Dimension::of([2, 0, 0, 0, 0, 0, 0]));
        let side = area.pow(Value::number(0.5)).unwrap();
        assert_eq!(side.dim, Dimension::of([1, 0, 0, 0, 0, 0, 0]));
        assert_eq!(side.z, Complex::real(2.0));
        assert!(area.pow(Value::number(0.3)).is_err());
        assert!(area.pow(Value::new(Complex::I, Dimension::NONE)).is_err());
        assert!(Value::number(2.0).pow(area).is_err());
    }

    #[test]
    fn difference_reports_percent_and_degrees() {
        let reference = Value::number(2.0);
        let rotated = Value::new(Complex::new(0.0, 2.0), Dimension::NONE);
        let d = rotated.difference(reference).unwrap();
        assert!((d.percent - 100.0 * 2f64.sqrt()).abs() < 1.0e-9);
        assert!((d.degrees - 90.0).abs() < 1.0e-9);
        assert!(reference.difference(Value::number(0.0)).is_err());
    }
}