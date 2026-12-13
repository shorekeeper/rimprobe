//! Calculator core: the number type, units, the expression language and its
//! evaluation.
//!
//! Nothing here depends on the shell. A line of text goes through `syntax` into
//! a statement, `eval::Session` runs the statement against its variables, and
//! `format::Notation` turns the answer back into text.
//!
//! Every quantity is held in coherent SI units with its dimension beside it, so
//! a dimension mismatch is found where the operation happens rather than read
//! off a wrong result.

pub mod analysis;
pub mod builtin;
pub mod complex;
pub mod dimension;
pub mod eval;
pub mod format;
pub mod integrate;
pub mod program;
pub mod shape;
pub mod syntax;
pub mod unit;
pub mod value;

/// Failure of one input line.
#[derive(Debug, Clone, PartialEq)]
pub struct CalcError {
    /// Byte offset into the line of the token the failure belongs to.
    pub at: usize,
    pub message: String,
}

impl CalcError {
    pub fn new(at: usize, message: impl Into<String>) -> CalcError {
        CalcError { at, message: message.into() }
    }
}