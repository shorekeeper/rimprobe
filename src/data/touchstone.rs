//! Touchstone version 1 network files with one or two ports.
//!
//! The option line `# <frequency unit> <parameter> <format> R <ohms>` may
//! leave out any part; the defaults are GHz, S, MA and 50. Text after `!` is
//! a comment. Every data line holds a frequency and one pair of numbers per
//! parameter, in the order S11 for one port and S11, S21, S12, S22 for two.
//!
//! A pair is real and imaginary part (RI), modulus and angle in degrees (MA)
//! or modulus in decibels and angle in degrees (DB). Z parameters are stored
//! normalised to the reference resistance and are multiplied by it, Y
//! parameters are divided by it, so both arrive in ohms and siemens.
//!
//! The noise parameters that may follow the network data of a two port file
//! are five numbers per line; reading stops at the first such line.
//!
//! Phasors in these files follow exp(+j w t) by definition of the format.

use crate::calc::complex::Complex;
use crate::calc::dimension::Dimension;

use super::import::ImportError;
use super::Column;

const PER_SECOND: Dimension = Dimension::of([0, 0, -1, 0, 0, 0, 0]);
const OHM: Dimension = Dimension::of([2, 1, -3, -2, 0, 0, 0]);
const SIEMENS: Dimension = Dimension::of([-2, -1, 3, 2, 0, 0, 0]);

#[derive(Clone, Copy)]
enum Format {
    RealImaginary,
    MagnitudeAngle,
    DecibelAngle,
}

impl Format {
    fn complex(self, a: f64, b: f64) -> Complex {
        match self {
            Format::RealImaginary => Complex::new(a, b),
            Format::MagnitudeAngle => Complex::from_polar(a, b.to_radians()),
            Format::DecibelAngle => Complex::from_polar(10f64.powf(a / 20.0), b.to_radians()),
        }
    }
}

/// True when the origin of a text names a Touchstone file: an extension of
/// `s`, a port count and `p`, in either case.
pub fn is_touchstone(origin: &str) -> bool {
    let Some((_, extension)) = origin.rsplit_once('.') else { return false };
    let extension = extension.to_ascii_lowercase();
    match extension.strip_prefix('s').and_then(|rest| rest.strip_suffix('p')) {
        Some(ports) => !ports.is_empty() && ports.bytes().all(|b| b.is_ascii_digit()),
        None => false,
    }
}

/// Parses a file into a frequency column and one column per parameter.
pub fn parse(text: &str) -> Result<Vec<Column>, ImportError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let fail = |line: usize, message: String| ImportError { line, message };

    let (mut scale, mut parameter, mut format, mut reference) =
        (1.0e9f64, 'S', Format::MagnitudeAngle, 50.0f64);
    let mut options_read = false;
    let mut frequency: Vec<Complex> = Vec::new();
    let mut parameters: Vec<Vec<Complex>> = Vec::new();
    let mut numbers: Vec<f64> = Vec::new();

    for (index, raw) in text.lines().enumerate() {
        let at = index + 1;
        let line = raw.split('!').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            return Err(fail(at, "Touchstone version 2 keywords are not supported".to_string()));
        }

        if let Some(options) = line.strip_prefix('#') {
            // Only the first option line counts.
            if std::mem::replace(&mut options_read, true) {
                continue;
            }
            let mut tokens = options.split_whitespace();
            while let Some(token) = tokens.next() {
                match token.to_ascii_lowercase().as_str() {
                    "hz" => scale = 1.0,
                    "khz" => scale = 1.0e3,
                    "mhz" => scale = 1.0e6,
                    "ghz" => scale = 1.0e9,
                    "s" => parameter = 'S',
                    "y" => parameter = 'Y',
                    "z" => parameter = 'Z',
                    "h" | "g" => return Err(fail(at, "H and G parameters are not read".to_string())),
                    "ri" => format = Format::RealImaginary,
                    "ma" => format = Format::MagnitudeAngle,
                    "db" => format = Format::DecibelAngle,
                    "r" => {
                        reference = tokens
                            .next()
                            .and_then(|value| value.parse::<f64>().ok())
                            .filter(|r| r.is_finite() && *r > 0.0)
                            .ok_or_else(|| fail(at, "R needs a positive resistance".to_string()))?;
                    }
                    other => return Err(fail(at, format!("unknown option '{}'", other))),
                }
            }
            continue;
        }

        numbers.clear();
        for token in line.split_whitespace() {
            let value = token.parse::<f64>().map_err(|_| fail(at, format!("'{}' is not a number", token)))?;
            numbers.push(value);
        }
        if parameters.is_empty() {
            let ports = match numbers.len() {
                3 => 1,
                9 => 2,
                count => {
                    let message =
                        format!("the line holds {} numbers; one and two port files hold 3 or 9", count);
                    return Err(fail(at, message));
                }
            };
            parameters = vec![Vec::new(); ports * ports];
        } else if numbers.len() != 1 + parameters.len() * 2 {
            if parameters.len() == 4 && numbers.len() == 5 {
                break;
            }
            let message = format!("the line holds {} numbers, earlier lines hold {}", numbers.len(), 1 + parameters.len() * 2);
            return Err(fail(at, message));
        }

        frequency.push(Complex::real(numbers[0] * scale));
        for (column, pair) in parameters.iter_mut().zip(numbers[1..].chunks_exact(2)) {
            column.push(format.complex(pair[0], pair[1]));
        }
    }
    if frequency.is_empty() {
        return Err(fail(0, "the file holds no network data".to_string()));
    }

    let (factor, dim) = match parameter {
        'Z' => (reference, OHM),
        'Y' => (1.0 / reference, SIEMENS),
        _ => (1.0, Dimension::NONE),
    };
    let suffixes: &[&str] = if parameters.len() == 1 { &["11"] } else { &["11", "21", "12", "22"] };
    let mut columns = vec![Column { name: "f".to_string(), dim: PER_SECOND, values: frequency }];
    for (values, suffix) in parameters.into_iter().zip(suffixes) {
        let values = values.into_iter().map(|z| z * factor).collect();
        columns.push(Column { name: format!("{}{}", parameter, suffix), dim, values });
    }
    Ok(columns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_name_the_format() {
        assert!(is_touchstone("C:\\data\\ant.s1p"));
        assert!(is_touchstone("filter.S2P"));
        assert!(!is_touchstone("clipboard"));
        assert!(!is_touchstone("table.sp"));
        assert!(!is_touchstone("notes.sxp"));
    }

    #[test]
    fn one_port_files_read_in_every_format() {
        let columns = parse("! comment\n# MHz S MA R 50\n100 0.5 90 ! tail\n200 1 0\n").unwrap();
        assert_eq!(columns.len(), 2);
        assert_eq!(columns[0].values, [Complex::real(1.0e8), Complex::real(2.0e8)]);
        assert_eq!(columns[1].name, "S11");
        assert!((columns[1].values[0] - Complex::new(0.0, 0.5)).abs() < 1.0e-12);

        let decibel = parse("# Hz S DB\n1 -20 0\n").unwrap();
        assert!((decibel[1].values[0] - Complex::real(0.1)).abs() < 1.0e-12);
        // Without an option line the frequency is in gigahertz.
        let plain = parse("2 1 0\n").unwrap();
        assert_eq!(plain[0].values, [Complex::real(2.0e9)]);
    }

    #[test]
    fn two_port_files_scale_impedances_and_drop_noise_data() {
        let text = "# GHz Z RI R 2\n1 1 0 2 0 3 0 4 0\n1 0.1 0.2 0.3 0.4\n";
        let columns = parse(text).unwrap();
        assert_eq!(columns.len(), 5);
        assert_eq!(columns[0].values.len(), 1);
        assert_eq!((columns[2].name.as_str(), columns[2].dim), ("Z21", OHM));
        assert_eq!(columns[1].values, [Complex::real(2.0)]);
        assert_eq!(columns[4].values, [Complex::real(8.0)]);
    }

    #[test]
    fn unsupported_files_are_refused() {
        assert!(parse("[Version] 2.0\n").is_err());
        assert!(parse("# GHz H MA\n1 1 0\n").is_err());
        assert!(parse("1 2 3 4 5 6 7\n").is_err());
        assert_eq!(parse("1 1 0\n2 1\n").unwrap_err().line, 2);
        assert_eq!(parse("! nothing\n").unwrap_err().line, 0);
    }
}