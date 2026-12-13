//! Physical dimension as exponents of the seven SI base quantities.
//!
//! Exponents are rational: the square root of a power spectral density has half
//! integer ones. They are stored in twelfths, which holds halves, thirds,
//! quarters and sixths exactly in one signed byte per base quantity and leaves
//! room for whole exponents up to ten in magnitude.

use std::fmt;

/// Stored units per whole exponent.
const PARTS: i8 = 12;

/// Base unit symbols in storage order.
const BASE_SYMBOLS: [&str; 7] = ["m", "kg", "s", "A", "K", "mol", "cd"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Dimension {
    parts: [i8; 7],
}

impl Dimension {
    /// Dimension of a pure number.
    pub const NONE: Dimension = Dimension { parts: [0; 7] };

    /// Builds a dimension from whole exponents, in the order length, mass,
    /// time, current, temperature, amount of substance, luminous intensity.
    pub const fn of(whole: [i8; 7]) -> Dimension {
        let mut parts = [0i8; 7];
        let mut k = 0;
        while k < 7 {
            parts[k] = whole[k] * PARTS;
            k += 1;
        }
        Dimension { parts }
    }

    pub fn is_none(&self) -> bool {
        self.parts == [0; 7]
    }

    /// Dimension of a product, or `None` when an exponent leaves the range.
    pub fn times(self, other: Dimension) -> Option<Dimension> {
        self.combine(other, i8::checked_add)
    }

    /// Dimension of a quotient, or `None` when an exponent leaves the range.
    pub fn over(self, other: Dimension) -> Option<Dimension> {
        self.combine(other, i8::checked_sub)
    }

    fn combine(self, other: Dimension, op: fn(i8, i8) -> Option<i8>) -> Option<Dimension> {
        let mut parts = [0i8; 7];
        for k in 0..7 {
            parts[k] = op(self.parts[k], other.parts[k])?;
        }
        Some(Dimension { parts })
    }

    /// Dimension raised to a real power.
    ///
    /// `None` when a resulting exponent is not a whole number of twelfths or
    /// leaves the range. The tolerance admits exponents such as 1 / 3 that have
    /// no exact binary form.
    pub fn powf(self, exponent: f64) -> Option<Dimension> {
        if self.is_none() {
            return Some(self);
        }
        if !exponent.is_finite() {
            return None;
        }
        let mut parts = [0i8; 7];
        for k in 0..7 {
            let exact = self.parts[k] as f64 * exponent;
            let nearest = exact.round();
            if (exact - nearest).abs() > 1.0e-9 || nearest.abs() > i8::MAX as f64 {
                return None;
            }
            parts[k] = nearest as i8;
        }
        Some(Dimension { parts })
    }
}

/// Writes the product of base units, such as `m^2 kg s^-3` or `m^(1/2)`. The
/// form is accepted back by the expression parser. A pure number writes
/// nothing.
impl fmt::Display for Dimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for (symbol, &parts) in BASE_SYMBOLS.iter().zip(&self.parts) {
            if parts == 0 {
                continue;
            }
            if !first {
                f.write_str(" ")?;
            }
            first = false;
            f.write_str(symbol)?;

            if parts % PARTS == 0 {
                if parts != PARTS {
                    write!(f, "^{}", parts / PARTS)?;
                }
            } else {
                let divisor = gcd(parts.unsigned_abs(), PARTS as u8) as i8;
                write!(f, "^({}/{})", parts / divisor, PARTS / divisor)?;
            }
        }
        Ok(())
    }
}

fn gcd(mut a: u8, mut b: u8) -> u8 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    const METRE: Dimension = Dimension::of([1, 0, 0, 0, 0, 0, 0]);
    const OHM: Dimension = Dimension::of([2, 1, -3, -2, 0, 0, 0]);

    #[test]
    fn products_and_quotients_add_exponents() {
        let second = Dimension::of([0, 0, 1, 0, 0, 0, 0]);
        let speed = METRE.over(second).unwrap();
        assert_eq!(speed.times(second).unwrap(), METRE);
        assert_eq!(OHM.over(OHM).unwrap(), Dimension::NONE);
    }

    #[test]
    fn rational_powers_are_exact_or_refused() {
        assert_eq!(METRE.powf(2.0).unwrap().powf(0.5).unwrap(), METRE);
        assert_eq!(METRE.powf(1.0 / 3.0).unwrap().to_string(), "m^(1/3)");
        assert!(METRE.powf(0.3).is_none());
        assert!(METRE.powf(11.0).is_none());
    }

    #[test]
    fn display_lists_base_units() {
        assert_eq!(OHM.to_string(), "m^2 kg s^-3 A^-2");
        assert_eq!(METRE.powf(-0.5).unwrap().to_string(), "m^(-1/2)");
        assert_eq!(Dimension::NONE.to_string(), "");
    }
}