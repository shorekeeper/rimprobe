//! Cell by cell comparison of a data set against a reference.
//!
//! Rows are matched by position, columns likewise. Both sets are read in one
//! time convention, so a difference that is only a difference of convention
//! does not show.
//!
//! A cell whose reference is not zero is judged relatively: its deviation is
//! |a - b| / |b| in percent and is measured against the relative tolerance. A
//! cell whose reference is exactly zero has no relative deviation; it is
//! judged absolutely, |a - b| against the absolute tolerance, and flagged so
//! the two kinds are not mistaken for each other. The absolute tolerance is a
//! number in the coherent SI unit of whichever column the cell is in.
//!
//! Every cell is reduced to one ratio, deviation over tolerance. A ratio above
//! one fails. A cell with a value that is not finite on either side has an
//! infinite ratio: two logs that both record a NaN in one place are still
//! reported, because nothing can be said about their agreement.

use crate::calc::complex::Complex;

use super::{Convention, Dataset};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tolerance {
    /// Allowed |a - b| / |b| in percent.
    pub relative_percent: f64,
    /// Allowed |a - b| where the reference is zero.
    pub absolute: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    /// Percent for a relative cell, the coherent SI unit of the column for an
    /// absolute one. NaN when either side is not finite.
    pub deviation: f64,
    /// arg(a / b) in degrees; nought for an absolute cell.
    pub degrees: f64,
    /// Deviation over the tolerance that applies to the cell.
    pub ratio: f64,
    /// The reference is zero and the absolute tolerance was applied.
    pub absolute: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    pub columns: usize,
    /// Row major, `columns` cells per row.
    pub cells: Vec<Cell>,
    /// Index into `cells` of the largest ratio; the first one on a tie.
    pub worst: Option<usize>,
    /// Cells whose ratio exceeds one.
    pub failing: usize,
    /// Cells judged absolutely.
    pub absolute: usize,
}

/// Compares `set` against `reference`, both read in the convention `reading`.
///
/// Fails when the two differ in row count, column count or the dimension of a
/// column.
pub fn compare(
    set: &Dataset,
    reference: &Dataset,
    reading: Convention,
    tolerance: Tolerance,
) -> Result<Comparison, String> {
    let (rows, columns) = (set.rows(), set.columns().len());
    if rows != reference.rows() || columns != reference.columns().len() {
        return Err(format!(
            "{} is {} x {} but {} is {} x {}",
            set.name,
            rows,
            columns,
            reference.name,
            reference.rows(),
            reference.columns().len()
        ));
    }
    for (a, b) in set.columns().iter().zip(reference.columns()) {
        if a.dim != b.dim {
            return Err(format!("column {} has another unit than column {} of the reference", a.name, b.name));
        }
    }

    let mut result =
        Comparison { columns, cells: Vec::with_capacity(rows * columns), worst: None, failing: 0, absolute: 0 };
    let mut largest = f64::NEG_INFINITY;
    for row in 0..rows {
        for column in 0..columns {
            let a = set.value(row, column, reading).z;
            let b = reference.value(row, column, reading).z;
            let cell = judge(a, b, tolerance);

            if cell.ratio > largest {
                (largest, result.worst) = (cell.ratio, Some(result.cells.len()));
            }
            result.failing += (cell.ratio > 1.0) as usize;
            result.absolute += cell.absolute as usize;
            result.cells.push(cell);
        }
    }
    Ok(result)
}

fn judge(a: Complex, b: Complex, tolerance: Tolerance) -> Cell {
    let (distance, scale) = ((a - b).abs(), b.abs());
    let absolute = scale == 0.0;
    let (deviation, limit) = if absolute {
        (distance, tolerance.absolute)
    } else {
        (distance / scale * 100.0, tolerance.relative_percent)
    };

    let degrees = if absolute { 0.0 } else { (a / b).arg().to_degrees() };
    // A zero tolerance admits an exact match and nothing else.
    let ratio = if !deviation.is_finite() {
        f64::INFINITY
    } else if limit > 0.0 {
        deviation / limit
    } else if deviation == 0.0 {
        0.0
    } else {
        f64::INFINITY
    };
    Cell { deviation, degrees: if degrees.is_finite() { degrees } else { 0.0 }, ratio, absolute }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOLERANCE: Tolerance = Tolerance { relative_percent: 2.0, absolute: 1.0 };

    fn set(text: &str) -> Dataset {
        Dataset::import("d".to_string(), text, "test".to_string(), Convention::Engineering).unwrap()
    }

    #[test]
    fn cells_are_judged_relatively_or_absolutely() {
        let reference = set("a, b\n100, 0\n200, 2\n");
        let value = set("a, b\n101, 0.5\n200, 2+2j\n");
        let c = compare(&value, &reference, Convention::Engineering, TOLERANCE).unwrap();

        assert_eq!((c.columns, c.cells.len()), (2, 4));
        assert!((c.cells[0].deviation - 1.0).abs() < 1.0e-9 && !c.cells[0].absolute);
        assert!((c.cells[0].ratio - 0.5).abs() < 1.0e-9);
        assert!(c.cells[1].absolute && (c.cells[1].ratio - 0.5).abs() < 1.0e-9);
        assert_eq!(c.cells[2].ratio, 0.0);
        assert!((c.cells[3].deviation - 100.0).abs() < 1.0e-9);
        assert!((c.cells[3].degrees - 45.0).abs() < 1.0e-9);
        assert_eq!((c.worst, c.failing, c.absolute), (Some(3), 1, 1));
    }

    #[test]
    fn shapes_and_units_have_to_match() {
        let reference = set("1, 2\n3, 4\n");
        assert!(compare(&set("1, 2\n"), &reference, Convention::Engineering, TOLERANCE).is_err());
        assert!(compare(&set("1\n3\n"), &reference, Convention::Engineering, TOLERANCE).is_err());
        let ohms = set("1 ohm, 2\n3 ohm, 4\n");
        assert!(compare(&ohms, &reference, Convention::Engineering, TOLERANCE).is_err());
    }

    #[test]
    fn a_zero_tolerance_admits_exact_matches_only() {
        let exact = Tolerance { relative_percent: 0.0, absolute: 0.0 };
        let reference = set("1, 0\n");
        let same = compare(&reference, &reference, Convention::Engineering, exact).unwrap();
        assert_eq!(same.failing, 0);
        let off = compare(&set("1, 1e-30\n"), &reference, Convention::Engineering, exact).unwrap();
        assert_eq!(off.failing, 1);
    }
}