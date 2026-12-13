//! Reading of a line by its outer shape, before anything is parsed.
//!
//! Three questions are answered from the text alone: which name a line
//! sets, whether a line is one call of a drawing word such as `segment`
//! and what its arguments are, and where the signs of a relation cut a
//! line into its sides. All are
//! needed before the session is asked anything, and the first also by the
//! console, which has to know whose name a line is about to change.

/// The name a line sets and what it sets it to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target<'a> {
    pub name: &'a str,
    /// The left side is the bare name; false for a definition with a
    /// parameter list.
    pub plain: bool,
    /// Text behind the equals sign, as it stands in the line.
    pub rhs: &'a str,
}

/// True for a text the calculator reads as one name.
fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_') && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// The name a line assigns, defines or clears: the line has the shape
/// `name = ...` or `name(...) = ...`. A comparison is not such a line.
pub fn target(line: &str) -> Option<Target<'_>> {
    let (left, rhs) = line.split_once('=')?;
    if rhs.starts_with('=') {
        return None;
    }
    let left = left.trim();
    if is_name(left) {
        return Some(Target { name: left, plain: true, rhs });
    }
    let (name, rest) = left.split_once('(')?;
    let name = name.trim_end();
    (is_name(name) && rest.ends_with(')')).then_some(Target { name, plain: false, rhs })
}

/// The name a line sets and the number it sets it to, when the right side
/// is one finite number and nothing else, as in `a = 2.5`.
pub fn setting(line: &str) -> Option<(&str, f64)> {
    let found = target(line).filter(|found| found.plain)?;
    let value = found.rhs.trim().parse::<f64>().ok().filter(|value| value.is_finite())?;
    Some((found.name, value))
}

/// Sign between two sides of a relation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Equal,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

impl Sign {
    /// True for an inequality that leaves its boundary out.
    pub fn strict(self) -> bool {
        matches!(self, Sign::Less | Sign::Greater)
    }

    /// True when the sign stands rightly between two sides whose
    /// difference, left minus right, is `difference`. A difference that is
    /// not a number satisfies no sign.
    pub fn holds(self, difference: f64) -> bool {
        match self {
            Sign::Equal => difference == 0.0,
            Sign::Less => difference < 0.0,
            Sign::LessEqual => difference <= 0.0,
            Sign::Greater => difference > 0.0,
            Sign::GreaterEqual => difference >= 0.0,
        }
    }
}

/// A line cut at its relation signs.
#[derive(Debug, PartialEq)]
pub struct Relation<'a> {
    /// The sides in order, one more than there are signs, as they stand in
    /// the line.
    pub sides: Vec<&'a str>,
    /// Each sign with its byte offset in the line.
    pub signs: Vec<(Sign, usize)>,
}

/// Cuts a line at the signs `=`, `<`, `<=`, `>` and `>=` that stand outside
/// every bracket. `None` when there is no such sign, and when the line
/// holds `==`, `!=` or one of the words `and`, `or` and `not` outside
/// brackets: such a line is a condition and bounds nothing by itself.
pub fn relation(line: &str) -> Option<Relation<'_>> {
    let (mut sides, mut signs) = (Vec::new(), Vec::new());
    let (mut depth, mut start) = (0i32, 0usize);
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ if depth != 0 => {}
            '=' | '<' | '>' | '!' | '\u{2264}' | '\u{2265}' | '\u{2260}' => {
                let doubled = chars.next_if(|(_, next)| *next == '=').is_some();
                let sign = match (c, doubled) {
                    ('=', false) => Sign::Equal,
                    ('<', false) => Sign::Less,
                    ('<', true) | ('\u{2264}', false) => Sign::LessEqual,
                    ('>', false) => Sign::Greater,
                    ('>', true) | ('\u{2265}', false) => Sign::GreaterEqual,
                    // The rest compare two values or mean nothing.
                    _ => return None,
                };
                sides.push(&line[start..at]);
                signs.push((sign, at));
                start = at + c.len_utf8() + doubled as usize;
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut end = at + c.len_utf8();
                while let Some((next, ch)) = chars.next_if(|(_, ch)| ch.is_alphanumeric() || *ch == '_') {
                    end = next + ch.len_utf8();
                }
                if matches!(&line[at..end], "and" | "or" | "not") {
                    return None;
                }
            }
            _ => {}
        }
    }
    sides.push(&line[start..]);
    (!signs.is_empty()).then_some(Relation { sides, signs })
}

/// Parts of a line cut at a word that stands outside every bracket, as they
/// stand in the line. A line without the word there is one part.
pub fn split_at_word<'a>(line: &'a str, word: &str) -> Vec<&'a str> {
    let (mut parts, mut depth, mut start) = (Vec::new(), 0i32, 0usize);
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            c if c.is_alphanumeric() || c == '_' => {
                // A run of letters and digits is taken whole, so the word
                // is not found inside a name.
                let mut end = at + c.len_utf8();
                while let Some((next, ch)) = chars.next_if(|(_, ch)| ch.is_alphanumeric() || *ch == '_') {
                    end = next + ch.len_utf8();
                }
                if depth == 0 && &line[at..end] == word {
                    parts.push(&line[start..at]);
                    start = end;
                }
            }
            _ => {}
        }
    }
    parts.push(&line[start..]);
    parts
}

/// Text behind a word a line opens with. `None` when the line opens with
/// something else, a longer name included.
pub fn after_word<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let rest = line.trim_start().strip_prefix(word)?;
    let joined = rest.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_');
    (!joined).then_some(rest)
}

/// Text between the parentheses when a line is one pair of parentheses
/// around everything else: the closing one is the partner of the opening
/// one.
pub fn enclosed(line: &str) -> Option<&str> {
    let inner = line.trim().strip_prefix('(')?.strip_suffix(')')?;
    let mut depth = 0i32;
    for c in inner.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return None,
            ')' => depth -= 1,
            _ => {}
        }
    }
    (depth == 0).then_some(inner)
}

/// Text between the parentheses when a line is one call of `keyword` and
/// nothing else: the closing parenthesis is the partner of the opening one.
pub fn call_of<'a>(line: &'a str, keyword: &str) -> Option<&'a str> {
    let rest = line.trim().strip_prefix(keyword)?.trim_start();
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?;
    let mut depth = 0i32;
    for c in inner.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return None,
            ')' => depth -= 1,
            _ => {}
        }
    }
    (depth == 0).then_some(inner)
}

/// Parts of an argument list, cut at the commas that stand outside every
/// bracket, as they stand in the list. A list without such a comma is one
/// part.
pub fn arguments(inner: &str) -> Vec<&str> {
    let (mut parts, mut depth, mut start) = (Vec::new(), 0i32, 0usize);
    for (at, c) in inner.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&inner[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[start..]);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_are_the_names_a_line_sets() {
        // A function and not a closure: the result borrows from the argument,
        // and a closure does not tie the two lifetimes together.
        fn name(line: &str) -> Option<(&str, bool)> {
            target(line).map(|found| (found.name, found.plain))
        }
        assert_eq!(name("a = 2"), Some(("a", true)));
        assert_eq!(name(" f (x, y) = x y"), Some(("f", false)));
        assert_eq!(name("a ="), Some(("a", true)));
        assert_eq!(target("y = if(x == 1, 2, 3)").map(|found| found.rhs), Some(" if(x == 1, 2, 3)"));
        for line in ["a == 2", "a <= 2", "a != 2", "g(a) <= h(b)", "(1, 2) = 3", "2 x", "if(x == 1, 2, 3)"] {
            assert!(target(line).is_none(), "{}", line);
        }
    }

    #[test]
    fn settings_are_one_number_behind_a_plain_name() {
        assert_eq!(setting("a = 2.5"), Some(("a", 2.5)));
        assert_eq!(setting(" k=-1e3 "), Some(("k", -1000.0)));
        for line in ["a = 2 pi", "f(x) = 2", "a =", "a = inf", "a == 2"] {
            assert!(setting(line).is_none(), "{}", line);
        }
    }

    #[test]
    fn relations_are_cut_at_the_signs_outside_brackets() {
        fn cut(line: &str) -> Option<(Vec<&str>, Vec<Sign>)> {
            relation(line).map(|found| (found.sides, found.signs.into_iter().map(|(sign, _)| sign).collect()))
        }
        assert_eq!(cut("x^2 + y^2 = 1"), Some((vec!["x^2 + y^2 ", " 1"], vec![Sign::Equal])));
        assert_eq!(cut("0 < y <= f(x)"), Some((vec!["0 ", " y ", " f(x)"], vec![Sign::Less, Sign::LessEqual])));
        let nested = cut("y \u{2265} if(x == 1, 2, 3)");
        assert_eq!(nested, Some((vec!["y ", " if(x == 1, 2, 3)"], vec![Sign::GreaterEqual])));
        assert_eq!(relation("y >= 2").map(|found| found.signs[0].1), Some(2));
        for line in ["x + y", "x == y", "x != y", "x > 0 and y > 0", "not x < y", "{x < 1}"] {
            assert!(relation(line).is_none(), "{}", line);
        }
        assert!(Sign::Less.strict() && !Sign::LessEqual.strict());
        assert!(Sign::LessEqual.holds(0.0) && !Sign::Less.holds(0.0) && !Sign::Greater.holds(f64::NAN));
    }

    #[test]
    fn argument_lists_are_cut_at_the_outer_commas() {
        assert_eq!(arguments("sin(x), 0, pi"), ["sin(x)", " 0", " pi"]);
        assert_eq!(arguments("max(x, 1), {1, 2}[k]"), ["max(x, 1)", " {1, 2}[k]"]);
        assert_eq!(arguments("x"), ["x"]);
        assert_eq!(arguments("x,"), ["x", ""]);
    }

    #[test]
    fn conditions_are_cut_at_their_words() {
        let parts = split_at_word("x > 0 and floor(y) > 0 and (a and b)", "and");
        assert_eq!(parts, ["x > 0 ", " floor(y) > 0 ", " (a and b)"]);
        assert_eq!(split_at_word("for x", "or"), ["for x"]);
        assert_eq!(after_word(" not x < 1", "not"), Some(" x < 1"));
        assert_eq!(after_word("nothing", "not"), None);
        assert_eq!(enclosed(" (x < 1 or y > 2) "), Some("x < 1 or y > 2"));
        assert_eq!(enclosed("(x) < (y)"), None);
        assert_eq!(enclosed("x"), None);
    }

    #[test]
    fn drawing_words_take_the_whole_line() {
        assert_eq!(call_of("segment((0, 0), (1, 1))", "segment"), Some("(0, 0), (1, 1)"));
        assert_eq!(call_of("vector (P)", "vector"), Some("P"));
        assert_eq!(call_of("segment(A, B) + (1, 1)", "segment"), None);
        assert_eq!(call_of("segmentation(A)", "segment"), None);
    }
}