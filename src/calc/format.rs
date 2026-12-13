//! Notation: answers back into text.
//!
//! Cartesian output can be typed back in and gives the same value to the shown
//! precision. Polar output is for reading: `5 ohm < 53.13 deg` uses the angle
//! sign of engineering texts, which the grammar reads as a comparison.
//!
//! A value with a named unit is scaled to an engineering prefix so its
//! mantissa lies between one and a thousand. A dimension without a named unit
//! is written as a product of base units.
//!
//! A point is written as its coordinates in parentheses and a list as its
//! items in braces, both in the form the grammar reads. A history line cuts
//! a long list short and states its length instead.
//!
//! The two parts of a complex number are rounded to the same decimal place,
//! the one the larger part needs for the requested digits. A part that rounds
//! to nought there is rounding residue and is not printed: exp(i pi) reads -1.

use super::complex::Complex;
use super::dimension::Dimension;
use super::eval::Answer;
use super::shape::{Item, Point, Quantity};
use super::unit::{self, ENGINEERING, ENGINEERING_FLOOR};
use super::value::Value;

/// Significant digits an uncertainty is printed with.
const UNCERTAINTY_DIGITS: usize = 2;

/// Most items of a list a history line writes out.
const MAX_LISTED: usize = 8;

/// Fewest and most significant digits a notation is set to. Fifteen is what
/// a double holds.
pub const DIGITS_RANGE: (u32, u32) = (3, 15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Cartesian,
    Polar,
}

/// Letter of the imaginary unit in output. Input accepts both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImaginaryUnit {
    I,
    J,
}

impl ImaginaryUnit {
    pub fn symbol(self) -> &'static str {
        match self {
            ImaginaryUnit::I => "i",
            ImaginaryUnit::J => "j",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notation {
    pub form: Form,
    pub imaginary: ImaginaryUnit,
    /// Significant digits of a printed value.
    pub digits: u32,
}

impl Default for Notation {
    fn default() -> Notation {
        Notation { form: Form::Cartesian, imaginary: ImaginaryUnit::J, digits: 6 }
    }
}

impl Notation {
    pub fn answer(&self, answer: &Answer) -> String {
        match answer {
            Answer::Value(value) => self.quantity(value),
            Answer::Assigned { name, value, hides_unit } => {
                let note = if *hides_unit { format!("   (hides the unit {})", name) } else { String::new() };
                format!("{} = {}{}", name, self.quantity(value), note)
            }
            Answer::Defined { head, hides_unit } => {
                let note = if *hides_unit { "   (hides a unit of that name)" } else { "" };
                format!("{} defined{}", head, note)
            }
            Answer::Cleared(name) => format!("{} cleared", name),
            Answer::Difference(difference) => format!(
                "{} %, {} deg",
                number(difference.percent, self.digits as usize),
                self.angle(difference.degrees)
            ),
        }
    }

    /// Text of a number, a point or a list as a history line shows it.
    pub fn quantity(&self, quantity: &Quantity) -> String {
        self.listed(quantity, MAX_LISTED)
    }

    /// Text of a number, a point or a list with at most `most` items of a
    /// list written out. A longer list ends in a mark and states its length;
    /// with every item written the text can be typed back in.
    pub fn listed(&self, quantity: &Quantity, most: usize) -> String {
        match quantity {
            Quantity::Scalar(value) => self.value(value),
            Quantity::Point(point) => self.point(point),
            Quantity::List(items) => {
                let shown: Vec<String> = items.iter().take(most).map(|item| self.item(item)).collect();
                if items.len() > most {
                    format!("{{{}, ...}}   ({} items)", shown.join(", "), items.len())
                } else {
                    format!("{{{}}}", shown.join(", "))
                }
            }
        }
    }

    fn item(&self, item: &Item) -> String {
        match item {
            Item::Scalar(value) => self.value(value),
            Item::Point(point) => self.point(point),
        }
    }

    /// A point as its coordinates in parentheses, each with the unit.
    fn point(&self, point: &Point) -> String {
        let count = point.coordinates().len();
        let parts: Vec<String> = (0..count).map(|k| self.value(&point.coordinate(k))).collect();
        format!("({})", parts.join(", "))
    }

    pub fn value(&self, value: &Value) -> String {
        let (factor, unit) = self.unit_for(value.dim, value.z.abs());
        let z = Complex::new(value.z.re / factor, value.z.im / factor);
        let digits = self.digits as usize;

        let spread = if value.unc > 0.0 {
            format!(" +/- {}", number(value.unc / factor, UNCERTAINTY_DIGITS))
        } else {
            String::new()
        };
        let suffix = if unit.is_empty() { String::new() } else { format!(" {}", unit) };

        let (re, im) = self.aligned(z);
        if self.form == Form::Polar && im != 0.0 {
            // The radius is an absolute quantity and repeats the unit.
            let tail = if spread.is_empty() { String::new() } else { format!("{}{}", spread, suffix) };
            let angle = self.angle(z.arg().to_degrees());
            return format!("{}{} < {} deg{}", number(z.abs(), digits), suffix, angle, tail);
        }

        let symbol = self.imaginary.symbol();
        let body = match (re != 0.0, im != 0.0) {
            (_, false) => number(re, digits),
            (false, true) => format!("{}{}", number(im, digits), symbol),
            (true, true) => {
                let sign = if im < 0.0 { '-' } else { '+' };
                let sum = format!("{} {} {}{}", number(re, digits), sign, number(im.abs(), digits), symbol);
                // A sum followed by a unit or an uncertainty needs grouping to
                // mean what it says.
                if suffix.is_empty() && spread.is_empty() { sum } else { format!("({})", sum) }
            }
        };
        format!("{}{}{}", body, spread, suffix)
    }

    /// Rounds both parts to the decimal place of the last shown digit of the
    /// larger one.
    fn aligned(&self, z: Complex) -> (f64, f64) {
        let largest = z.re.abs().max(z.im.abs());
        if largest == 0.0 || !largest.is_finite() {
            return (z.re, z.im);
        }
        let quantum = 10f64.powi(largest.log10().floor() as i32 - self.digits as i32 + 1);
        // Next to the smallest representable numbers the quantum underflows.
        if quantum == 0.0 {
            return (z.re, z.im);
        }
        ((z.re / quantum).round() * quantum, (z.im / quantum).round() * quantum)
    }

    /// Degrees with a fixed number of decimals. An angle is bounded by 180, so
    /// three of the requested digits stand before the point.
    fn angle(&self, degrees: f64) -> String {
        let decimals = (self.digits as usize).saturating_sub(3).max(1);
        tidy(&format!("{:.*}", decimals, degrees))
    }

    /// Divisor and unit text a value of this dimension and modulus is printed
    /// with. The text is empty for a pure number.
    fn unit_for(&self, dim: Dimension, modulus: f64) -> (f64, String) {
        if dim.is_none() {
            return (1.0, String::new());
        }
        let Some(unit) = unit::shown(dim) else { return (1.0, dim.to_string()) };
        if !unit.prefixable() || modulus == 0.0 || !modulus.is_finite() {
            return (1.0, unit.symbol.to_string());
        }

        let ceiling = ENGINEERING_FLOOR + ENGINEERING.len() as i32 - 1;
        let mut step = (modulus.log10() / 3.0).floor() as i32;
        // A mantissa that prints as one thousand belongs to the next prefix.
        // The test also absorbs a logarithm that lands just under a whole.
        let rounds_up = 1000.0 - 0.5 * 10f64.powi(3 - self.digits as i32);
        if modulus / 1000f64.powi(step) >= rounds_up {
            step += 1;
        }
        let step = step.clamp(ENGINEERING_FLOOR, ceiling);
        let prefix = ENGINEERING[(step - ENGINEERING_FLOOR) as usize];
        (1000f64.powi(step), format!("{}{}", prefix, unit.symbol))
    }
}

/// Formats a real with the given significant digits and no trailing zeros.
///
/// Fixed notation covers 1e-4 up to 1e9; outside it the exponent form is used.
/// A fixed number never drops digits before the point, so it may show more
/// than requested.
pub fn number(x: f64, digits: usize) -> String {
    if x == 0.0 {
        return "0".to_string();
    }
    let digits = digits.max(1);
    let exponent = x.abs().log10().floor() as i32;
    if !(-4..9).contains(&exponent) {
        let text = format!("{:.*e}", digits - 1, x);
        return match text.split_once('e') {
            Some((mantissa, power)) => format!("{}e{}", tidy(mantissa), power),
            None => text,
        };
    }
    let decimals = (digits as i32 - 1 - exponent).max(0) as usize;
    tidy(&format!("{:.*}", decimals, x))
}

/// Drops trailing fraction zeros and the sign of a value that printed as zero.
fn tidy(text: &str) -> String {
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    };
    if text == "-0" { "0".to_string() } else { text.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::value::Difference;

    const OHM: Dimension = Dimension::of([2, 1, -3, -2, 0, 0, 0]);
    const FARAD: Dimension = Dimension::of([-2, -1, 4, 2, 0, 0, 0]);

    fn plain(re: f64, im: f64) -> Value {
        Value::new(Complex::new(re, im), Dimension::NONE)
    }

    #[test]
    fn numbers_keep_significant_digits_only() {
        assert_eq!(number(1234.5678, 6), "1234.57");
        assert_eq!(number(50.0, 6), "50");
        assert_eq!(number(0.000123456, 6), "0.000123456");
        assert_eq!(number(1.5e-7, 6), "1.5e-7");
        assert_eq!(number(-2.5e12, 6), "-2.5e12");
        assert_eq!(number(0.5, 2), "0.5");
    }

    #[test]
    fn cartesian_parts_share_a_decimal_place() {
        let n = Notation::default();
        assert_eq!(n.value(&plain(3.0, -4.0)), "3 - 4j");
        assert_eq!(n.value(&plain(-1.0, 1.2e-16)), "-1");
        assert_eq!(n.value(&plain(0.0, 2.5)), "2.5j");
        let i = Notation { imaginary: ImaginaryUnit::I, ..n };
        assert_eq!(i.value(&plain(3.0, 4.0)), "3 + 4i");
    }

    #[test]
    fn named_units_take_engineering_prefixes() {
        let n = Notation::default();
        let z = Value::new(Complex::new(50.0, 6.283185307), OHM);
        assert_eq!(n.value(&z), "(50 + 6.2832j) ohm");
        assert_eq!(n.value(&Value::new(Complex::real(1.5e-12), FARAD)), "1.5 pF");
        assert_eq!(n.value(&Value::new(Complex::real(4700.0), OHM)), "4.7 kohm");
        assert_eq!(n.value(&Value::new(Complex::real(999.9996), OHM)), "1 kohm");
        let mass = Value::new(Complex::real(2.0), Dimension::of([0, 1, 0, 0, 0, 0, 0]));
        assert_eq!(n.value(&mass), "2 kg");
        let rate = Value::new(Complex::real(6.5e6), Dimension::of([0, 0, -1, 0, 0, 0, 0]));
        assert_eq!(n.value(&rate), "6500000 s^-1");
    }

    #[test]
    fn uncertainty_and_polar_forms() {
        let n = Notation::default();
        let r = Value { z: Complex::real(50.0), unc: 0.5, dim: OHM };
        assert_eq!(n.value(&r), "50 +/- 0.5 ohm");
        let z = Value { z: Complex::new(3.0, 4.0), unc: 0.1, dim: OHM };
        assert_eq!(n.value(&z), "(3 + 4j) +/- 0.1 ohm");

        let polar = Notation { form: Form::Polar, ..n };
        assert_eq!(polar.value(&plain(3.0, 4.0)), "5 < 53.13 deg");
        assert_eq!(polar.value(&z), "5 ohm < 53.13 deg +/- 0.1 ohm");
        assert_eq!(polar.value(&plain(-2.0, 0.0)), "-2");
    }

    #[test]
    fn differences_print_percent_and_degrees() {
        let n = Notation::default();
        let answer = Answer::Difference(Difference { percent: 1.0, degrees: -0.00001 });
        assert_eq!(n.answer(&answer), "1 %, 0 deg");
    }

    #[test]
    fn points_and_lists_print_their_items() {
        let n = Notation::default();
        let metre = |x: f64| Value::new(Complex::real(x), Dimension::of([1, 0, 0, 0, 0, 0, 0]));
        let point = Point::new(&[metre(1.0), metre(-2.5)]).unwrap();
        assert_eq!(n.quantity(&Quantity::Point(point)), "(1 m, -2.5 m)");

        let items: Vec<Item> = (1..=10).map(|k| Item::Scalar(Value::number(k as f64))).collect();
        let list = Quantity::List(items.into());
        assert_eq!(n.listed(&list, 3), "{1, 2, 3, ...}   (10 items)");
        assert_eq!(n.listed(&list, usize::MAX), "{1, 2, 3, 4, 5, 6, 7, 8, 9, 10}");
        assert_eq!(n.quantity(&Quantity::List(Vec::<Item>::new().into())), "{}");

        let answer = Answer::Assigned { name: "P".to_string(), value: Quantity::Point(point), hides_unit: false };
        assert_eq!(n.answer(&answer), "P = (1 m, -2.5 m)");
    }
}