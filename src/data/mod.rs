//! Data sets: named tables of complex quantities.
//!
//! A set is a list of columns of equal length. Every column has a name and one
//! dimension, and holds its values in the coherent SI unit of that dimension,
//! exactly as the calculator holds a single value.
//!
//! ## Time convention
//!
//! A phasor stands for a signal through either exp(-i w t) or exp(+j w t), and
//! the two readings of one signal are complex conjugates. A set records which
//! convention its values were written in. Values are stored as imported and
//! conjugated on the way out when the set and the reader disagree, so changing
//! either side never alters the stored data. Real columns pass unchanged.
//!
//! ## Source
//!
//! A set remembers where its text came from and a hash of that text, so two
//! sets can be told to stem from the same run without comparing their values.

pub mod compare;
pub mod import;
pub mod touchstone;

use crate::calc::complex::Complex;
use crate::calc::dimension::Dimension;
use crate::calc::value::Value;

pub use import::ImportError;

/// Sign of the time dependence phasors are written with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Convention {
    /// exp(-i w t): an inductance has a negative imaginary impedance.
    Physics,
    /// exp(+j w t): an inductance has a positive imaginary impedance.
    Engineering,
}

impl Convention {
    /// Display labels in discriminant order.
    pub const LABELS: [&'static str; 2] = ["exp(-i w t)", "exp(+j w t)"];

    pub const fn from_index(index: usize) -> Convention {
        if index == 0 { Convention::Physics } else { Convention::Engineering }
    }
}

#[derive(Debug, Clone)]
pub struct Column {
    pub name: String,
    pub dim: Dimension,
    /// Values in the coherent SI unit of `dim`, in the convention of the set.
    pub values: Vec<Complex>,
}

#[derive(Debug, Clone)]
pub struct Source {
    /// Path of the file, or a word naming another origin such as the
    /// clipboard.
    pub origin: String,
    /// FNV-1a hash of the imported text as decoded.
    pub hash: u64,
}

#[derive(Clone)]
pub struct Dataset {
    pub name: String,
    pub convention: Convention,
    pub source: Source,
    columns: Vec<Column>,
    rows: usize,
}

impl Dataset {
    /// Builds a set from text. `convention` states how the phasors in the
    /// text were written.
    pub fn import(
        name: String,
        text: &str,
        origin: String,
        convention: Convention,
    ) -> Result<Dataset, ImportError> {
        // A Touchstone file is told by the extension of its origin, and its
        // phasors are written in the engineering convention whatever the
        // caller assumes for other texts.
        let network = touchstone::is_touchstone(&origin);
        let columns = if network { touchstone::parse(text)? } else { import::parse(text)? };
        let convention = if network { Convention::Engineering } else { convention };
        let rows = columns.first().map_or(0, |column| column.values.len());
        let source = Source { origin, hash: fnv1a(text.as_bytes()) };
        Ok(Dataset { name, convention, source, columns, rows })
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// One cell as a calculator value, read in the given convention.
    ///
    /// Panics when the row or the column is out of range.
    pub fn value(&self, row: usize, column: usize, convention: Convention) -> Value {
        let column = &self.columns[column];
        let stored = column.values[row];
        let z = if self.convention == convention { stored } else { stored.conj() };
        Value::new(z, column.dim)
    }
}

/// Fowler Noll Vo hash, 64 bit, variant 1a. Identifies a text; it is not a
/// defence against deliberate collisions.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(text: &str, convention: Convention) -> Dataset {
        Dataset::import("d".to_string(), text, "test".to_string(), convention).unwrap()
    }

    #[test]
    fn values_are_conjugated_across_conventions() {
        let data = set("1+2j\n3\n", Convention::Physics);
        assert_eq!(data.rows(), 2);
        assert_eq!(data.value(0, 0, Convention::Physics).z, Complex::new(1.0, 2.0));
        assert_eq!(data.value(0, 0, Convention::Engineering).z, Complex::new(1.0, -2.0));
        assert_eq!(data.value(1, 0, Convention::Engineering).z, Complex::real(3.0));
    }

    #[test]
    fn hash_identifies_the_text() {
        let (a, b) = (set("1\n2\n", Convention::Physics), set("1\n2\n", Convention::Engineering));
        assert_eq!(a.source.hash, b.source.hash);
        assert_ne!(a.source.hash, set("1\n3\n", Convention::Physics).source.hash);
    }
}