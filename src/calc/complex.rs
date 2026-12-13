//! Complex arithmetic in double precision.
//!
//! Branch cuts follow the principal value conventions: `sqrt`, `ln` and the
//! powers built on them cut along the negative real axis, and the angle lies in
//! (-pi, pi]. A negative zero imaginary part is read as positive zero, so a
//! negative real number always sits on the upper side of the cut: sqrt(-4) is
//! 2i whichever way the -4 was produced. Negation and conjugation subtract from
//! zero instead of flipping the sign bit for the same reason.
//!
//! Functions return whatever IEEE arithmetic yields, including infinities and
//! NaN at poles. Rejecting those is left to the value layer, which knows what
//! to tell the operator.

use std::f64::consts::FRAC_PI_2;
use std::ops::{Add, Div, Mul, Neg, Sub};

/// Distance from the real axis beyond which tan has saturated to +-i within
/// double precision, and the same for tanh along the real axis: the correction
/// term is 2 exp(-2 x), below 2^-53 from here on.
const SATURATION: f64 = 20.0;

/// Largest whole exponent raised by repeated multiplication. Within it a whole
/// power of a number with small integer parts is exact, so i^2 is -1 and not
/// -1 + 1.2e-16i.
const EXACT_POWER: f64 = 1024.0;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const ZERO: Complex = Complex { re: 0.0, im: 0.0 };
    pub const ONE: Complex = Complex { re: 1.0, im: 0.0 };
    pub const I: Complex = Complex { re: 0.0, im: 1.0 };

    pub const fn new(re: f64, im: f64) -> Complex {
        Complex { re, im }
    }

    pub const fn real(re: f64) -> Complex {
        Complex { re, im: 0.0 }
    }

    /// Value of a modulus and an angle in radians.
    pub fn from_polar(modulus: f64, angle: f64) -> Complex {
        Complex::new(modulus * angle.cos(), modulus * angle.sin())
    }

    pub fn is_finite(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }

    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }

    /// Angle in radians, in (-pi, pi]. Adding zero turns a negative zero
    /// imaginary part into a positive one before the quadrant is chosen.
    pub fn arg(self) -> f64 {
        (self.im + 0.0).atan2(self.re)
    }

    pub fn conj(self) -> Complex {
        Complex::new(self.re, 0.0 - self.im)
    }

    /// Principal square root, with a non negative real part.
    pub fn sqrt(self) -> Complex {
        if self.re == 0.0 && self.im == 0.0 {
            return Complex::ZERO;
        }
        // The larger part of the root is formed by an addition and the other
        // follows from im = 2 * root.re * root.im, so nothing cancels.
        let t = ((self.abs() + self.re.abs()) * 0.5).sqrt();
        if self.re >= 0.0 {
            Complex::new(t, self.im / (2.0 * t))
        } else {
            Complex::new(self.im.abs() / (2.0 * t), if self.im < 0.0 { -t } else { t })
        }
    }

    pub fn exp(self) -> Complex {
        // A real argument must not meet inf * sin(0), which is NaN.
        if self.im == 0.0 {
            return Complex::real(self.re.exp());
        }
        Complex::from_polar(self.re.exp(), self.im)
    }

    /// Principal natural logarithm.
    pub fn ln(self) -> Complex {
        Complex::new(self.abs().ln(), self.arg())
    }

    /// Whole power by repeated squaring.
    pub fn powi(self, exponent: i32) -> Complex {
        let (mut base, mut left, mut product) = (self, exponent.unsigned_abs(), Complex::ONE);
        while left > 0 {
            if left & 1 == 1 {
                product = product * base;
            }
            base = base * base;
            left >>= 1;
        }
        if exponent < 0 { Complex::ONE / product } else { product }
    }

    /// Principal power. Whole exponents and positive real bases with real
    /// exponents avoid the logarithm; zero to a non positive power is NaN.
    pub fn pow(self, exponent: Complex) -> Complex {
        if exponent.im == 0.0 {
            let whole = exponent.re == exponent.re.trunc() && exponent.re.abs() <= EXACT_POWER;
            if whole {
                return self.powi(exponent.re as i32);
            }
            if self.im == 0.0 && self.re > 0.0 {
                return Complex::real(self.re.powf(exponent.re));
            }
        }
        if self.re == 0.0 && self.im == 0.0 {
            return if exponent.re > 0.0 { Complex::ZERO } else { Complex::new(f64::NAN, f64::NAN) };
        }
        (exponent * self.ln()).exp()
    }

    pub fn sin(self) -> Complex {
        Complex::new(self.re.sin() * self.im.cosh(), self.re.cos() * self.im.sinh())
    }

    pub fn cos(self) -> Complex {
        Complex::new(self.re.cos() * self.im.cosh(), 0.0 - self.re.sin() * self.im.sinh())
    }

    pub fn tan(self) -> Complex {
        if self.im == 0.0 {
            return Complex::real(self.re.tan());
        }
        // Past saturation both sin and cos overflow and their quotient is NaN.
        if self.im.abs() > SATURATION {
            return Complex::new(0.0, self.im.signum());
        }
        self.sin() / self.cos()
    }

    pub fn sinh(self) -> Complex {
        Complex::new(self.re.sinh() * self.im.cos(), self.re.cosh() * self.im.sin())
    }

    pub fn cosh(self) -> Complex {
        Complex::new(self.re.cosh() * self.im.cos(), self.re.sinh() * self.im.sin())
    }

    pub fn tanh(self) -> Complex {
        if self.im == 0.0 {
            return Complex::real(self.re.tanh());
        }
        if self.re.abs() > SATURATION {
            return Complex::new(self.re.signum(), 0.0);
        }
        self.sinh() / self.cosh()
    }

    /// Principal inverse sine, -i ln(i z + sqrt(1 - z^2)).
    pub fn asin(self) -> Complex {
        if self.im == 0.0 && self.re.abs() <= 1.0 {
            return Complex::real(self.re.asin());
        }
        let root = (Complex::ONE - self * self).sqrt();
        let log = (Complex::new(0.0 - self.im, self.re) + root).ln();
        Complex::new(log.im, 0.0 - log.re)
    }

    /// Principal inverse cosine, pi / 2 - asin z.
    pub fn acos(self) -> Complex {
        if self.im == 0.0 && self.re.abs() <= 1.0 {
            return Complex::real(self.re.acos());
        }
        Complex::real(FRAC_PI_2) - self.asin()
    }

    /// Principal inverse tangent, (i / 2) (ln(1 - i z) - ln(1 + i z)). The
    /// poles at +-i come out as infinities.
    pub fn atan(self) -> Complex {
        if self.im == 0.0 {
            return Complex::real(self.re.atan());
        }
        let iz = Complex::new(0.0 - self.im, self.re);
        let log = (Complex::ONE - iz).ln() - (Complex::ONE + iz).ln();
        Complex::new(0.0 - log.im * 0.5, log.re * 0.5)
    }
}

impl Add for Complex {
    type Output = Complex;
    fn add(self, rhs: Complex) -> Complex {
        Complex::new(self.re + rhs.re, self.im + rhs.im)
    }
}

impl Sub for Complex {
    type Output = Complex;
    fn sub(self, rhs: Complex) -> Complex {
        Complex::new(self.re - rhs.re, self.im - rhs.im)
    }
}

impl Mul for Complex {
    type Output = Complex;
    fn mul(self, rhs: Complex) -> Complex {
        Complex::new(
            self.re * rhs.re - self.im * rhs.im,
            self.re * rhs.im + self.im * rhs.re,
        )
    }
}

impl Mul<f64> for Complex {
    type Output = Complex;
    fn mul(self, rhs: f64) -> Complex {
        Complex::new(self.re * rhs, self.im * rhs)
    }
}

impl Div for Complex {
    type Output = Complex;

    /// Smith's method: the divisor is scaled by its larger part first, so the
    /// squared modulus is never formed and cannot overflow or underflow on its
    /// own. A zero divisor yields NaN.
    fn div(self, rhs: Complex) -> Complex {
        if rhs.re.abs() >= rhs.im.abs() {
            let ratio = rhs.im / rhs.re;
            let scale = rhs.re + rhs.im * ratio;
            Complex::new((self.re + self.im * ratio) / scale, (self.im - self.re * ratio) / scale)
        } else {
            let ratio = rhs.re / rhs.im;
            let scale = rhs.re * ratio + rhs.im;
            Complex::new((self.re * ratio + self.im) / scale, (self.im * ratio - self.re) / scale)
        }
    }
}

impl Neg for Complex {
    type Output = Complex;
    fn neg(self) -> Complex {
        Complex::new(0.0 - self.re, 0.0 - self.im)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn close(a: Complex, b: Complex) -> bool {
        (a - b).abs() < 1.0e-12
    }

    #[test]
    fn imaginary_unit_squares_to_minus_one_exactly() {
        assert_eq!(Complex::I * Complex::I, Complex::real(-1.0));
        assert_eq!(Complex::I.pow(Complex::real(2.0)), Complex::real(-1.0));
    }

    #[test]
    fn negative_reals_sit_above_the_cut() {
        let minus_four = -Complex::real(4.0);
        assert_eq!(minus_four.sqrt(), Complex::new(0.0, 2.0));
        assert_eq!(minus_four.arg(), PI);
        assert!(close(Complex::real(-1.0).ln(), Complex::new(0.0, PI)));
    }

    #[test]
    fn division_inverts_multiplication() {
        let (a, b) = (Complex::new(3.0, -4.0), Complex::new(-1.5, 2.25));
        assert!(close(a * b / b, a));
        assert!(!(a / Complex::ZERO).is_finite());
    }

    #[test]
    fn powers_cover_whole_real_and_complex_exponents() {
        assert_eq!(Complex::real(-2.0).pow(Complex::real(3.0)), Complex::real(-8.0));
        assert_eq!(Complex::real(2.0).pow(Complex::real(-2.0)), Complex::real(0.25));
        assert!(close(Complex::real(2.0).pow(Complex::real(0.5)), Complex::real(2f64.sqrt())));
        let cube_root = Complex::real(-8.0).pow(Complex::real(1.0 / 3.0));
        assert!(close(cube_root, Complex::new(1.0, 3f64.sqrt())));
    }

    #[test]
    fn inverse_functions_round_trip() {
        let z = Complex::new(0.3, -0.7);
        assert!(close(z.asin().sin(), z));
        assert!(close(z.acos().cos(), z));
        assert!(close(z.atan().tan(), z));
        assert!((Complex::real(2.0).asin().re - FRAC_PI_2).abs() < 1.0e-12);
    }

    #[test]
    fn hyperbolic_tangent_saturates_instead_of_overflowing() {
        assert_eq!(Complex::new(800.0, 1.0).tanh(), Complex::real(1.0));
        assert_eq!(Complex::new(1.0, -800.0).tan(), Complex::new(0.0, -1.0));
    }
}