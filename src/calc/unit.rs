//! Unit table and SI prefixes.
//!
//! A unit is a scale factor to the coherent SI unit of its dimension. Lookup
//! tries the exact symbol first and a prefix plus a prefixable symbol second,
//! so `min` is the minute and not a milli inch, and `cd` is the candela.
//!
//! Symbols are ASCII so they can be typed; the omega and micro signs are
//! accepted as aliases because pasted text contains them.

use std::f64::consts::PI;

use super::dimension::Dimension;

/// The symbol accepts an SI prefix.
const PREFIX: u8 = 1;
/// The symbol is used when a result of this dimension is printed.
const SHOW: u8 = 2;

pub struct Unit {
    pub symbol: &'static str,
    /// Value of one unit in the coherent SI unit of its dimension.
    pub scale: f64,
    pub dim: Dimension,
    flags: u8,
}

impl Unit {
    const fn new(symbol: &'static str, scale: f64, dim: Dimension, flags: u8) -> Unit {
        Unit { symbol, scale, dim, flags }
    }

    pub fn prefixable(&self) -> bool {
        self.flags & PREFIX != 0
    }
}

/// Dimension from the exponents of length, mass, time and current.
const fn si(length: i8, mass: i8, time: i8, current: i8) -> Dimension {
    Dimension::of([length, mass, time, current, 0, 0, 0])
}

const OHM: Dimension = si(2, 1, -3, -2);
const JOULE: Dimension = si(2, 1, -2, 0);

/// Where several printable units share a dimension the first one is printed.
/// The gram is not printable: mass falls through to the base unit product,
/// which writes `kg`. The hertz is not printable either, because an angular
/// frequency has the same dimension and printing it in hertz would misstate
/// it by a factor of two pi.
static UNITS: &[Unit] = &[
    Unit::new("m", 1.0, si(1, 0, 0, 0), PREFIX | SHOW),
    Unit::new("g", 1.0e-3, si(0, 1, 0, 0), PREFIX),
    Unit::new("s", 1.0, si(0, 0, 1, 0), PREFIX | SHOW),
    Unit::new("A", 1.0, si(0, 0, 0, 1), PREFIX | SHOW),
    Unit::new("K", 1.0, Dimension::of([0, 0, 0, 0, 1, 0, 0]), PREFIX | SHOW),
    Unit::new("mol", 1.0, Dimension::of([0, 0, 0, 0, 0, 1, 0]), PREFIX | SHOW),
    Unit::new("cd", 1.0, Dimension::of([0, 0, 0, 0, 0, 0, 1]), PREFIX | SHOW),
    Unit::new("Hz", 1.0, si(0, 0, -1, 0), PREFIX),
    Unit::new("N", 1.0, si(1, 1, -2, 0), PREFIX | SHOW),
    Unit::new("Pa", 1.0, si(-1, 1, -2, 0), PREFIX | SHOW),
    Unit::new("J", 1.0, JOULE, PREFIX | SHOW),
    Unit::new("W", 1.0, si(2, 1, -3, 0), PREFIX | SHOW),
    Unit::new("C", 1.0, si(0, 0, 1, 1), PREFIX | SHOW),
    Unit::new("V", 1.0, si(2, 1, -3, -1), PREFIX | SHOW),
    Unit::new("F", 1.0, si(-2, -1, 4, 2), PREFIX | SHOW),
    Unit::new("ohm", 1.0, OHM, PREFIX | SHOW),
    Unit::new("\u{3a9}", 1.0, OHM, PREFIX),
    Unit::new("\u{2126}", 1.0, OHM, PREFIX),
    Unit::new("S", 1.0, si(-2, -1, 3, 2), PREFIX | SHOW),
    Unit::new("Wb", 1.0, si(2, 1, -2, -1), PREFIX | SHOW),
    Unit::new("T", 1.0, si(0, 1, -2, -1), PREFIX | SHOW),
    Unit::new("H", 1.0, si(2, 1, -2, -2), PREFIX | SHOW),
    Unit::new("eV", 1.602_176_634e-19, JOULE, PREFIX),
    Unit::new("rad", 1.0, Dimension::NONE, 0),
    Unit::new("deg", PI / 180.0, Dimension::NONE, 0),
    Unit::new("min", 60.0, si(0, 0, 1, 0), 0),
    Unit::new("h", 3600.0, si(0, 0, 1, 0), 0),
    Unit::new("in", 0.0254, si(1, 0, 0, 0), 0),
    Unit::new("ft", 0.3048, si(1, 0, 0, 0), 0),
    Unit::new("mil", 2.54e-5, si(1, 0, 0, 0), 0),
];

/// Accepted prefixes. `da` stands before `d` so the longer one is tried first.
const PREFIXES: [(&str, f64); 22] = [
    ("Y", 1e24), ("Z", 1e21), ("E", 1e18), ("P", 1e15), ("T", 1e12), ("G", 1e9), ("M", 1e6),
    ("k", 1e3), ("h", 1e2), ("da", 1e1), ("d", 1e-1), ("c", 1e-2), ("m", 1e-3), ("u", 1e-6),
    ("\u{b5}", 1e-6), ("\u{3bc}", 1e-6), ("n", 1e-9), ("p", 1e-12), ("f", 1e-15), ("a", 1e-18),
    ("z", 1e-21), ("y", 1e-24),
];

/// Printed prefix per power of one thousand, starting at `ENGINEERING_FLOOR`.
pub const ENGINEERING: [&str; 11] = ["a", "f", "p", "n", "u", "m", "", "k", "M", "G", "T"];

/// Power of one thousand the first entry of `ENGINEERING` stands for.
pub const ENGINEERING_FLOOR: i32 = -6;

/// Scale and dimension of a unit name, with or without a prefix.
pub fn lookup(name: &str) -> Option<(f64, Dimension)> {
    if let Some(unit) = UNITS.iter().find(|unit| unit.symbol == name) {
        return Some((unit.scale, unit.dim));
    }
    for &(prefix, factor) in PREFIXES.iter() {
        let Some(rest) = name.strip_prefix(prefix) else { continue };
        if let Some(unit) = UNITS.iter().find(|unit| unit.prefixable() && unit.symbol == rest) {
            return Some((unit.scale * factor, unit.dim));
        }
    }
    None
}

/// Named unit a result of this dimension is printed in, when there is one.
pub fn shown(dim: Dimension) -> Option<&'static Unit> {
    UNITS.iter().find(|unit| unit.flags & SHOW != 0 && unit.dim == dim)
}

/// Phrase naming a dimension in an error message.
pub fn label(dim: Dimension) -> String {
    if dim.is_none() {
        return "a dimensionless number".to_string();
    }
    match shown(dim) {
        Some(unit) => format!("a quantity in {}", unit.symbol),
        None => format!("a quantity in {}", dim),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_symbols_win_over_prefixed_readings() {
        assert_eq!(lookup("min").unwrap().0, 60.0);
        assert_eq!(lookup("h").unwrap().0, 3600.0);
        assert_eq!(lookup("cd").unwrap().0, 1.0);
    }

    #[test]
    fn prefixes_scale_prefixable_units_only() {
        assert_eq!(lookup("MHz").unwrap().0, 1.0e6);
        assert_eq!(lookup("kg").unwrap().0, 1.0);
        assert_eq!(lookup("mm").unwrap().0, 1.0e-3);
        assert_eq!(lookup("k\u{3a9}").unwrap(), (1.0e3, OHM));
        assert!(lookup("kft").is_none());
        assert!(lookup("dB").is_none());
    }

    #[test]
    fn labels_prefer_named_units() {
        assert_eq!(label(OHM), "a quantity in ohm");
        assert_eq!(label(si(0, 0, -1, 0)), "a quantity in s^-1");
        assert_eq!(label(Dimension::NONE), "a dimensionless number");
    }
}