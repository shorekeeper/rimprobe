//! Text to columns.
//!
//! Two layouts are recognised from the text itself.
//!
//! A log holds values printed as `Complex[real=1.0, imaginary=-2.0]`. Every
//! line with at least one such value is a row, the values on it are its cells
//! in order, and everything else on the line is ignored. Columns are named
//! `c1`, `c2` and so on and carry no unit.
//!
//! Anything else is a delimited table. The delimiter is the first of tab,
//! semicolon and comma that the first line contains, or blank space when it
//! contains none. Blank lines and lines that start with `#` are skipped.
//!
//! The first line is a heading when its first cell does not start like a
//! number. A heading cell is a name, optionally followed by a unit in square
//! brackets, or in parentheses after a space: `f [MHz]`, `Z (ohm)`. A unit the
//! calculator does not know stays part of the name. In a table separated by
//! blank space a heading word that opens a bracket belongs to the name before
//! it, and so does every word up to the closing bracket.
//!
//! A data cell is a number or any expression the calculator evaluates, such as
//! `50+5j` or `10 nH`. Under a heading with a unit a cell is a pure number in
//! that unit. Without one, the first row fixes the dimension of the column and
//! every later cell has to match it. With a tab or a semicolon as delimiter a
//! lone comma in a cell is read as a decimal point, which is what a spreadsheet
//! in many locales puts on the clipboard.
//!
//! Quoting of delimiters inside a cell is not supported.

use std::fmt;

use crate::calc::complex::Complex;
use crate::calc::dimension::Dimension;
use crate::calc::eval::Session;

use super::Column;

/// Text that opens one value of a log.
const LOG_OPEN: &str = "Complex[real=";

/// Failure of an import.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportError {
    /// One based line the failure belongs to, nought when it concerns the
    /// text as a whole.
    pub line: usize,
    pub message: String,
}

impl ImportError {
    fn new(line: usize, message: impl Into<String>) -> ImportError {
        ImportError { line, message: message.into() }
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            0 => f.write_str(&self.message),
            line => write!(f, "line {}: {}", line, self.message),
        }
    }
}

/// Parses a text into columns of equal, non zero length.
pub fn parse(text: &str) -> Result<Vec<Column>, ImportError> {
    // A byte order mark would otherwise become part of the first cell.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let columns = if text.contains(LOG_OPEN) { parse_log(text)? } else { parse_table(text)? };
    if columns.first().map_or(true, |column| column.values.is_empty()) {
        return Err(ImportError::new(0, "the text holds no data rows"));
    }
    Ok(columns)
}

fn parse_log(text: &str) -> Result<Vec<Column>, ImportError> {
    let mut columns: Vec<Column> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let row = log_row(line).map_err(|message| ImportError::new(index + 1, message))?;
        if row.is_empty() {
            continue;
        }
        if columns.is_empty() {
            columns = (1..=row.len()).map(|n| unnamed(n, Dimension::NONE)).collect();
        } else if row.len() != columns.len() {
            let message =
                format!("the line holds {} values, earlier lines hold {}", row.len(), columns.len());
            return Err(ImportError::new(index + 1, message));
        }
        for (column, z) in columns.iter_mut().zip(row) {
            column.values.push(z);
        }
    }
    Ok(columns)
}

/// Every logged value on one line, in order. Not-a-number and infinities are
/// kept: a log records them on purpose.
fn log_row(line: &str) -> Result<Vec<Complex>, String> {
    let float = |text: &str| {
        let text = text.trim();
        text.parse::<f64>().map_err(|_| format!("'{}' is not a number", text))
    };

    let mut values = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find(LOG_OPEN) {
        let body = &rest[at + LOG_OPEN.len()..];
        let end = body.find(']').ok_or("a logged value is not closed")?;
        let (re, im) = body[..end].split_once(',').ok_or("a logged value has no imaginary part")?;
        let im = im.trim().strip_prefix("imaginary=").ok_or("a logged value has no imaginary part")?;
        values.push(Complex::new(float(re)?, float(im)?));
        rest = &body[end + 1..];
    }
    Ok(values)
}

#[derive(Clone, Copy)]
enum Delimiter {
    Char(char),
    Blank,
}

/// Column under construction.
struct Draft {
    column: Column,
    /// Factor from the heading unit to the coherent SI unit. `None` when the
    /// heading names no unit and the cells state their own.
    scale: Option<f64>,
}

fn unnamed(number: usize, dim: Dimension) -> Column {
    Column { name: format!("c{}", number), dim, values: Vec::new() }
}

fn parse_table(text: &str) -> Result<Vec<Column>, ImportError> {
    // An empty session resolves constants and units, which is all a cell or a
    // heading unit may refer to.
    let session = Session::new();
    let mut drafts: Vec<Draft> = Vec::new();
    let mut cells: Vec<&str> = Vec::new();
    let mut detected: Option<Delimiter> = None;

    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fail = |message: String| ImportError::new(index + 1, message);

        let delimiter = *detected.get_or_insert_with(|| {
            ['\t', ';', ','].into_iter().find(|c| line.contains(*c)).map_or(Delimiter::Blank, Delimiter::Char)
        });
        let decimal_comma = matches!(delimiter, Delimiter::Char('\t' | ';'));
        split(line, delimiter, &mut cells);

        if drafts.is_empty() {
            let numeric = |c: char| c.is_ascii_digit() || "+-.(".contains(c);
            let headed = !cells[0].starts_with(numeric);
            if headed && matches!(delimiter, Delimiter::Blank) {
                split_heading(line, &mut cells);
            }
            drafts = cells
                .iter()
                .enumerate()
                .map(|(k, cell)| match headed {
                    true => heading(&session, cell, k + 1),
                    false => Draft { column: unnamed(k + 1, Dimension::NONE), scale: None },
                })
                .collect();
            if headed {
                continue;
            }
        }

        if cells.len() != drafts.len() {
            let message =
                format!("the row holds {} cells, the table has {} columns", cells.len(), drafts.len());
            return Err(fail(message));
        }
        for (draft, cell) in drafts.iter_mut().zip(&cells) {
            let (z, dim) = read_cell(&session, cell, decimal_comma).map_err(&fail)?;
            let column = &mut draft.column;
            match draft.scale {
                Some(scale) => {
                    if !dim.is_none() {
                        let message = format!(
                            "'{}' carries a unit, but the heading of {} names one already",
                            cell, column.name
                        );
                        return Err(fail(message));
                    }
                    column.values.push(z * scale);
                }
                None => {
                    if column.values.is_empty() {
                        column.dim = dim;
                    } else if column.dim != dim {
                        let message =
                            format!("'{}' does not match the unit of column {}", cell, column.name);
                        return Err(fail(message));
                    }
                    column.values.push(z);
                }
            }
        }
    }

    Ok(drafts.into_iter().map(|draft| draft.column).collect())
}

/// Splits a non empty line into trimmed cells. A trailing delimiter, which
/// some exporters write, does not open another cell.
fn split<'a>(line: &'a str, delimiter: Delimiter, cells: &mut Vec<&'a str>) {
    cells.clear();
    match delimiter {
        Delimiter::Char(c) => cells.extend(line.split(c).map(str::trim)),
        Delimiter::Blank => cells.extend(line.split_whitespace()),
    }
    if cells.len() > 1 && cells.last().is_some_and(|cell| cell.is_empty()) {
        cells.pop();
    }
}

/// Splits a blank separated heading line into cells, keeping a bracketed unit
/// with the name it follows: a word joins the cell before it when it opens a
/// bracket or when that cell has a bracket still open.
fn split_heading<'a>(line: &'a str, cells: &mut Vec<&'a str>) {
    let unclosed = |text: &str| {
        let count = |set: [char; 2]| text.chars().filter(|c| set.contains(c)).count();
        count(['[', '(']) > count([']', ')'])
    };

    cells.clear();
    // Byte range of the cell being collected.
    let mut span: Option<(usize, usize)> = None;
    for token in line.split_whitespace() {
        // The token is a slice of the line, so the distance between the two
        // pointers is its byte offset.
        let at = token.as_ptr() as usize - line.as_ptr() as usize;
        let end = at + token.len();
        match span {
            Some((start, stop)) if token.starts_with(['[', '(']) || unclosed(&line[start..stop]) => {
                span = Some((start, end));
            }
            _ => {
                if let Some((start, stop)) = span {
                    cells.push(&line[start..stop]);
                }
                span = Some((at, end));
            }
        }
    }
    if let Some((start, stop)) = span {
        cells.push(&line[start..stop]);
    }
}

/// Reads a heading cell into an empty column. `number` is the one based
/// position, used when the cell gives no name.
fn heading(session: &Session, cell: &str, number: usize) -> Draft {
    let cell = cell.trim_matches('"').trim();
    let (mut name, mut scale, mut dim) = (cell, None, Dimension::NONE);

    if let Some(open) = cell.find(['[', '(']) {
        // Parentheses count only after a space: `Z (ohm)` gives a unit, while
        // `im(S)` is a name and not a column of siemens.
        let bracket = cell.as_bytes()[open] == b'[';
        let spaced = cell[..open].ends_with(char::is_whitespace);
        let inner = cell[open + 1..].strip_suffix(if bracket { ']' } else { ')' });

        if let (true, Some(inner)) = (bracket || spaced, inner) {
            if let Ok(unit) = session.value_of(inner) {
                if unit.z.im == 0.0 && unit.z.re > 0.0 && unit.unc == 0.0 {
                    (name, scale, dim) = (cell[..open].trim_end(), Some(unit.z.re), unit.dim);
                }
            }
        }
    }

    let mut column = unnamed(number, dim);
    if !name.is_empty() {
        column.name = name.to_string();
    }
    Draft { column, scale }
}

/// Reads a data cell: a plain number on the fast path, an expression
/// otherwise. An uncertainty stated in the cell is dropped.
fn read_cell(
    session: &Session,
    cell: &str,
    decimal_comma: bool,
) -> Result<(Complex, Dimension), String> {
    if let Ok(x) = cell.parse::<f64>() {
        return Ok((Complex::real(x), Dimension::NONE));
    }
    if decimal_comma && !cell.contains('.') && cell.matches(',').count() == 1 {
        if let Ok(x) = cell.replace(',', ".").parse::<f64>() {
            return Ok((Complex::real(x), Dimension::NONE));
        }
    }
    match session.value_of(cell) {
        Ok(value) => Ok((value.z, value.dim)),
        Err(error) => Err(format!("'{}': {}", cell, error.message)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OHM: Dimension = Dimension::of([2, 1, -3, -2, 0, 0, 0]);
    const HENRY: Dimension = Dimension::of([2, 1, -2, -2, 0, 0, 0]);
    const PER_SECOND: Dimension = Dimension::of([0, 0, -1, 0, 0, 0, 0]);

    #[test]
    fn headings_give_names_and_units() {
        let columns = parse("f [MHz], Z [ohm]\n100, 50+5j\n200, 75\n").unwrap();
        assert_eq!(columns.len(), 2);
        assert_eq!((columns[0].name.as_str(), columns[0].dim), ("f", PER_SECOND));
        assert_eq!(columns[0].values, [Complex::real(1.0e8), Complex::real(2.0e8)]);
        assert_eq!((columns[1].name.as_str(), columns[1].dim), ("Z", OHM));
        assert_eq!(columns[1].values, [Complex::new(50.0, 5.0), Complex::real(75.0)]);
    }

    #[test]
    fn unknown_heading_units_stay_in_the_name() {
        let columns = parse("S11 (dB)\tim(S)\n-20\t1\n").unwrap();
        assert_eq!(columns[0].name, "S11 (dB)");
        assert_eq!(columns[1].name, "im(S)");
        assert!(columns[0].dim.is_none() && columns[1].dim.is_none());
    }

    #[test]
    fn cells_may_state_their_own_units() {
        let columns = parse("10 nH; 5 ohm\n20 nH; 1 kohm\n").unwrap();
        assert_eq!((columns[0].dim, columns[1].dim), (HENRY, OHM));
        assert_eq!(columns[1].values[1], Complex::real(1000.0));
        let error = parse("1 m;\n1 s;\n").unwrap_err();
        assert_eq!(error.line, 2);
    }

    #[test]
    fn spreadsheet_rows_use_decimal_commas() {
        let columns = parse("1,5\t2,5\r\n3\t4\r\n").unwrap();
        assert_eq!(columns[0].values, [Complex::real(1.5), Complex::real(3.0)]);
        assert_eq!(columns[1].values, [Complex::real(2.5), Complex::real(4.0)]);
    }

    #[test]
    fn blank_separated_headings_keep_their_units() {
        let ampere = Dimension::of([0, 0, 0, 1, 0, 0, 0]);
        let columns = parse("I [A]\n1\n0.5+0.5j\n").unwrap();
        assert_eq!(columns.len(), 1);
        assert_eq!((columns[0].name.as_str(), columns[0].dim), ("I", ampere));
        assert_eq!(columns[0].values[1], Complex::new(0.5, 0.5));

        let columns = parse("f (MHz)  v [m / s]\n1 2\n").unwrap();
        assert_eq!(columns.len(), 2);
        assert_eq!((columns[0].name.as_str(), columns[0].dim), ("f", PER_SECOND));
        assert_eq!(columns[1].name, "v");
        assert_eq!(columns[1].values, [Complex::real(2.0)]);
    }

    #[test]
    fn ragged_and_empty_tables_are_refused() {
        assert_eq!(parse("1, 2\n3\n").unwrap_err().line, 2);
        assert_eq!(parse("# only a comment\n\n").unwrap_err().line, 0);
        assert_eq!(parse("a, b\n").unwrap_err().line, 0);
    }

    #[test]
    fn logs_yield_one_row_per_line_with_values() {
        let text = "t=0 Complex[real=1.0, imaginary=-2.0E-3] Complex[real=3, imaginary=4]\n\
                    noise without values\n\
                    Complex[real=NaN, imaginary=0.0] Complex[real=5, imaginary=6]\n";
        let columns = parse(text).unwrap();
        assert_eq!(columns.len(), 2);
        assert_eq!(columns[0].values[0], Complex::new(1.0, -0.002));
        assert!(columns[0].values[1].re.is_nan());
        assert_eq!(columns[1].values, [Complex::new(3.0, 4.0), Complex::new(5.0, 6.0)]);

        let ragged = "Complex[real=1, imaginary=2]\nComplex[real=1, imaginary=2] Complex[real=3, imaginary=4]\n";
        assert_eq!(parse(ragged).unwrap_err().line, 2);
        assert!(parse("Complex[real=1, imaginary=2").is_err());
    }
}