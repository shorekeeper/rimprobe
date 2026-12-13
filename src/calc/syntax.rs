//! Expression grammar: text to syntax tree.
//!
//! ```text
//! statement  := name '=' [expr] | name '(' name (',' name)* ')' '=' expr
//!             | expr ['~' expr]
//! expr       := both ('or' both)*
//! both       := negation ('and' negation)*
//! negation   := 'not' negation | relation
//! relation   := sum (('<' | '<=' | '>' | '>=' | '==' | '!=') sum)*
//! sum        := product (('+' | '-') product)*
//! product    := signed (('*' | '/') signed)*
//! signed     := ('+' | '-')* juxtaposed
//! juxtaposed := uncertain uncertain*
//! uncertain  := power ['+/-' power]
//! power      := primary ['^' ('+' | '-')* power]
//! primary    := atom ('[' expr ']')*
//! atom       := number | name | function '(' expr (',' expr)* ')' | '(' expr ')'
//!             | '(' expr ',' expr [',' expr] ')' | '{' [expr (',' expr)*] '}'
//!             | name '[' expr [',' expr] ']'
//!             | binder '(' expr ',' name (',' expr)* ')'
//!             | 'if' '(' expr ',' expr ',' expr ')'
//!             | 'col' '(' name ',' expr ')'
//!             | '|' expr '|'
//! ```
//!
//! Writing two operands side by side multiplies them, and binds tighter than
//! `*` and `/`. That is what makes units read naturally: `10 m / 2 s` is five
//! metres per second and `1 / 2 pi` is one over two pi. The uncertainty
//! operator binds tighter still, so `50 +/- 0.5 ohm` is the resistance and not
//! a number with an uncertainty in ohms. An exponent takes no juxtaposition,
//! so `m^2 kg s^-3` is three factors.
//!
//! Two number literals side by side are refused: that is a missing operator
//! far more often than a product.
//!
//! `name =` with nothing after it removes a variable or a function. `a ~ b`
//! compares two values and is only valid as a whole statement, because its
//! result is a pair and not a number.
//!
//! A relation yields one for true and nought for false. A chain such as
//! `0 < x < 1` holds when every link does; each operand is evaluated once.
//! `and`, `or`, `not` and `if` are words of the language and not names.
//!
//! A name followed by a parenthesis is a call when it names a built in
//! function or a function of the context the line is parsed in, and a product
//! otherwise. A line of the shape `name(parameters) = ...` is a definition
//! whatever the name was before; inside its body the name is already a
//! function, so a definition may call itself.
//!
//! `min` is both a function and the minute: followed by a parenthesis it is
//! the call, anywhere else the unit.
//!
//! Braces enclose a list, and parentheses around two or three expressions a
//! point. An index in brackets counts from one. Behind a name it reads an
//! item of a variable or a cell of a data set, which only the evaluator can
//! tell apart; behind any other operand it reads an item of its value.
//!
//! Two bars around an expression are `abs` of it and nothing else: `|x|` is
//! `abs(x)`, with every rule and message of that function. The opening and
//! the closing bar are one character, so directly inside a pair a bar behind
//! a complete operand closes the pair: `|a| b |c|` is three factors. A pair
//! inside another one is written in parentheses, `|a (|b|) c|`.
//!
//! The length of a line and the nesting of parentheses and exponents are
//! bounded. Both the parser and the evaluator recurse over the tree, and the
//! bounds keep that recursion well inside the stack of the main thread.

use super::analysis::{self, Operator};
use super::builtin::{self, Function};
use super::integrate::{self, Quadrature};
use super::shape::{self, Operation, Quantity};
use super::unit;
use super::CalcError;

/// Longest accepted line in bytes. A chain of that many operators is the
/// deepest tree a line can produce.
const MAX_INPUT: usize = 1024;

/// Deepest nesting of parentheses, argument lists and exponents.
const MAX_DEPTH: u32 = 48;

/// Most parameters a defined function takes.
pub const MAX_PARAMS: usize = 8;

/// Comparison of two values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
}

/// True for a name the language has taken: constants, functions, binding
/// forms and the words of conditions. Such a name cannot be assigned, defined
/// or bound.
pub fn reserved(name: &str) -> bool {
    builtin::constant(name).is_some()
        || builtin::function(name).is_some()
        || integrate::quadrature(name).is_some()
        || analysis::operator(name).is_some()
        || shape::operation(name).is_some()
        || matches!(name, "if" | "and" | "or" | "not" | "col")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    /// Left operand with the right one as its uncertainty.
    Uncertain,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Name(String),
    /// Bound variable as its place on the stack of bound variables, counted
    /// from the start of the scope it is evaluated in. Made by `resolve`,
    /// never by the parser.
    Local(u32),
    /// What a name stood for when the expression was settled. Made by
    /// `resolve`, never by the parser.
    Fixed(Quantity),
    Negate(Box<Node>),
    Binary(BinaryOp, Box<Node>, Box<Node>),
    /// The argument count equals the arity of the function. A function that
    /// folds may also have a single argument, which has to give a list.
    Call(Function, Vec<Node>),
    /// Name with one or two indices: an item of a variable that holds a list
    /// or a point, or a cell of a data set by row and optionally column.
    Index(String, Vec<Node>),
    /// Integral: the method, the variable of integration, then the integrand
    /// followed by as many limits as the method takes.
    Integral(Quadrature, String, Vec<Node>),
    /// Other form that binds a variable: the variable, then the body followed
    /// by two limits, or by the point of a derivative and optionally its
    /// first step.
    Bind(Operator, String, Vec<Node>),
    /// Call of a function of the context. The argument count equals the
    /// number of parameters the context stated.
    Apply(String, Vec<Node>),
    /// Chain of comparisons: the operands, one more than there are links, and
    /// each link with the offset of its operator.
    Relation(Vec<Node>, Vec<(Relation, usize)>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    Not(Box<Node>),
    /// The condition, the value where it holds and the value where it does
    /// not.
    If(Vec<Node>),
    /// List written out item by item.
    List(Vec<Node>),
    /// Point of two or three coordinates.
    Point(Vec<Node>),
    /// Operation on whole lists and points, with as many arguments as it
    /// accepts.
    Whole(Operation, Vec<Node>),
    /// Item of a list or coordinate of a point: the operand and the index.
    Element(Box<Node>, Box<Node>),
    /// Values of one column of a data set as a list: the bare name of the
    /// set, which is not evaluated, and the column, counted from one.
    Column(String, Box<Node>),
}

/// Expression with the byte offset an evaluation failure is reported at: the
/// operator of a binary node, the start of anything else.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub at: usize,
    pub expr: Expr,
}

impl Node {
    fn binary(at: usize, op: BinaryOp, left: Node, right: Node) -> Node {
        Node { at, expr: Expr::Binary(op, Box::new(left), Box::new(right)) }
    }

    fn negated(at: Option<usize>, operand: Node) -> Node {
        match at {
            Some(at) => Node { at, expr: Expr::Negate(Box::new(operand)) },
            None => operand,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    Evaluate(Node),
    Assign { at: usize, name: String, expr: Node },
    Clear { at: usize, name: String },
    Compare { at: usize, left: Node, right: Node },
    /// Definition of a function. `body_at` is the byte offset of the body in
    /// the line.
    Define { at: usize, name: String, params: Vec<String>, body_at: usize, body: Node },
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Name(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Open,
    Close,
    Comma,
    Equals,
    PlusMinus,
    Tilde,
    Bar,
    BracketOpen,
    BracketClose,
    BraceOpen,
    BraceClose,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    EqualEqual,
    NotEqual,
    End,
}

fn describe(token: &Token) -> String {
    let fixed = match token {
        Token::Number(_) => "a number",
        Token::Name(name) => return format!("'{}'", name),
        Token::Plus => "'+'",
        Token::Minus => "'-'",
        Token::Star => "'*'",
        Token::Slash => "'/'",
        Token::Caret => "'^'",
        Token::Open => "'('",
        Token::Close => "')'",
        Token::Comma => "','",
        Token::Equals => "'='",
        Token::PlusMinus => "'+/-'",
        Token::Tilde => "'~'",
        Token::Bar => "'|'",
        Token::BracketOpen => "'['",
        Token::BracketClose => "']'",
        Token::BraceOpen => "'{'",
        Token::BraceClose => "'}'",
        Token::Less => "'<'",
        Token::LessEqual => "'<='",
        Token::Greater => "'>'",
        Token::GreaterEqual => "'>='",
        Token::EqualEqual => "'=='",
        Token::NotEqual => "'!='",
        Token::End => "the end of the line",
    };
    fixed.to_string()
}

/// End of the number literal that starts at `at`: digits, an optional
/// fraction and an optional exponent. An `e` that is not followed by a digit
/// is left alone, so `2 eV` and `2e` keep their name.
fn number_end(bytes: &[u8], at: usize) -> usize {
    let digits = |mut k: usize| {
        while bytes.get(k).is_some_and(u8::is_ascii_digit) {
            k += 1;
        }
        k
    };
    let mut end = digits(at);
    if bytes.get(end) == Some(&b'.') {
        end = digits(end + 1);
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = matches!(bytes.get(end + 1), Some(b'+' | b'-')) as usize;
        if bytes.get(end + 1 + sign).is_some_and(u8::is_ascii_digit) {
            end = digits(end + 1 + sign);
        }
    }
    end
}

/// Splits a line into tokens with their byte offsets, ending with `End`.
///
/// Pasted text is met halfway: the typographic minus, multiplication dot and
/// cross, the plus-minus sign and the signs for at most, at least and not
/// equal are read as their ASCII spellings.
fn lex(source: &str) -> Result<Vec<(usize, Token)>, CalcError> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::with_capacity(source.len() / 2 + 1);
    let mut at = 0;

    while let Some(ch) = source[at..].chars().next() {
        let start = at;
        if ch.is_whitespace() {
            at += ch.len_utf8();
            continue;
        }

        let fraction = ch == '.' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit);
        let token = if ch.is_ascii_digit() || fraction {
            at = number_end(bytes, at);
            let text = &source[start..at];
            match text.parse::<f64>() {
                Ok(value) if value.is_finite() => Token::Number(value),
                Ok(_) => return Err(CalcError::new(start, format!("{} is out of range", text))),
                Err(_) => return Err(CalcError::new(start, format!("'{}' is not a number", text))),
            }
        } else if ch.is_alphabetic() || ch == '_' {
            let rest = &source[at..];
            at += rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
            Token::Name(source[start..at].to_string())
        } else {
            at += ch.len_utf8();
            match ch {
                '+' if source[at..].starts_with("/-") => {
                    at += 2;
                    Token::PlusMinus
                }
                '+' => Token::Plus,
                '-' | '\u{2212}' => Token::Minus,
                '*' | '\u{b7}' | '\u{d7}' => Token::Star,
                '/' => Token::Slash,
                '^' => Token::Caret,
                '(' => Token::Open,
                ')' => Token::Close,
                ',' => Token::Comma,
                '=' | '<' | '>' | '!' if source[at..].starts_with('=') => {
                    at += 1;
                    match ch {
                        '=' => Token::EqualEqual,
                        '<' => Token::LessEqual,
                        '>' => Token::GreaterEqual,
                        _ => Token::NotEqual,
                    }
                }
                '=' => Token::Equals,
                '<' => Token::Less,
                '>' => Token::Greater,
                '\u{2264}' => Token::LessEqual,
                '\u{2265}' => Token::GreaterEqual,
                '\u{2260}' => Token::NotEqual,
                '~' => Token::Tilde,
                '|' => Token::Bar,
                '[' => Token::BracketOpen,
                ']' => Token::BracketClose,
                '{' => Token::BraceOpen,
                '}' => Token::BraceClose,
                '\u{b1}' => Token::PlusMinus,
                other => {
                    let message = format!("unexpected character '{}'", other);
                    return Err(CalcError::new(start, message));
                }
            }
        };
        tokens.push((start, token));
    }

    tokens.push((source.len(), Token::End));
    Ok(tokens)
}

type Parsed = Result<Node, CalcError>;

/// Recursive descent over the token list. The cursor never moves past the
/// closing `End`, because only a token that was matched is taken.
struct Parser<'a> {
    tokens: &'a [(usize, Token)],
    next: usize,
    depth: u32,
    /// Number of parameters of a function of the context, by name.
    functions: &'a dyn Fn(&str) -> Option<usize>,
    /// Name and parameter count of the definition being parsed, which its
    /// body may call.
    own: Option<(&'a str, usize)>,
    /// Nesting depth of the content of the innermost open pair of bars. A
    /// bar met at that depth behind an operand closes the pair.
    bar: Option<u32>,
}

impl<'a> Parser<'a> {
    /// Number of parameters of a function a call may name here.
    fn arity(&self, name: &str) -> Option<usize> {
        match self.own {
            Some((own, arity)) if own == name => Some(arity),
            _ => (self.functions)(name),
        }
    }

    /// True when the current token is the given word.
    fn word(&self, word: &str) -> bool {
        matches!(self.peek(), Token::Name(name) if name == word)
    }

    /// Takes a name that a form or a definition binds. `role` completes the
    /// messages: "the variable", "a parameter".
    fn local_name(&mut self, role: &str) -> Result<String, CalcError> {
        let name = match self.peek() {
            Token::Name(name) => name.clone(),
            other => {
                let message = format!("expected the name of {}, found {}", role, describe(other));
                return Err(CalcError::new(self.at(), message));
            }
        };
        if reserved(&name) {
            let message = format!("{} is built in and cannot be {}", name, role);
            return Err(CalcError::new(self.at(), message));
        }
        if self.arity(&name).is_some() {
            let message = format!("{} is a function and cannot be {}", name, role);
            return Err(CalcError::new(self.at(), message));
        }
        self.take();
        Ok(name)
    }
    fn peek(&self) -> &Token {
        &self.tokens[self.next].1
    }

    fn at(&self) -> usize {
        self.tokens[self.next].0
    }

    /// Consumes the current token and returns its offset.
    fn take(&mut self) -> usize {
        let at = self.at();
        self.next += 1;
        at
    }

    /// Enters one level of nesting. A failed parse is abandoned as a whole, so
    /// only the successful paths step back out.
    fn descend(&mut self) -> Result<(), CalcError> {
        if self.depth == MAX_DEPTH {
            return Err(CalcError::new(self.at(), "the expression is nested too deeply"));
        }
        self.depth += 1;
        Ok(())
    }

    fn expect_close(&mut self) -> Result<(), CalcError> {
        if *self.peek() == Token::Close {
            self.take();
            return Ok(());
        }
        let message = format!("expected ')', found {}", describe(self.peek()));
        Err(CalcError::new(self.at(), message))
    }

    /// Consumes a run of signs. Returns the offset of the last minus when the
    /// run negates.
    fn signs(&mut self) -> Option<usize> {
        let (mut negative, mut last) = (false, 0);
        loop {
            match self.peek() {
                Token::Minus => {
                    negative = !negative;
                    last = self.take();
                }
                Token::Plus => {
                    self.take();
                }
                _ => return negative.then_some(last),
            }
        }
    }

    fn expr(&mut self) -> Parsed {
        let mut left = self.both()?;
        while self.word("or") {
            let at = self.take();
            left = Node { at, expr: Expr::Or(Box::new(left), Box::new(self.both()?)) };
        }
        Ok(left)
    }

    fn both(&mut self) -> Parsed {
        let mut left = self.negation()?;
        while self.word("and") {
            let at = self.take();
            left = Node { at, expr: Expr::And(Box::new(left), Box::new(self.negation()?)) };
        }
        Ok(left)
    }

    /// A run of `not` is collected first and wrapped around the relation
    /// afterwards, so the parser does not recurse once per word.
    fn negation(&mut self) -> Parsed {
        let mut marks = Vec::new();
        while self.word("not") {
            marks.push(self.take());
        }
        let mut node = self.relation()?;
        for at in marks.into_iter().rev() {
            node = Node { at, expr: Expr::Not(Box::new(node)) };
        }
        Ok(node)
    }

    fn relation(&mut self) -> Parsed {
        let first = self.sum()?;
        if relation_of(self.peek()).is_none() {
            return Ok(first);
        }
        let (mut operands, mut links) = (vec![first], Vec::new());
        while let Some(relation) = relation_of(self.peek()) {
            links.push((relation, self.take()));
            operands.push(self.sum()?);
        }
        let at = links[0].1;
        Ok(Node { at, expr: Expr::Relation(operands, links) })
    }

    fn sum(&mut self) -> Parsed {
        let mut left = self.product()?;
        loop {
            let op = match self.peek() {
                Token::Plus => BinaryOp::Add,
                Token::Minus => BinaryOp::Sub,
                _ => return Ok(left),
            };
            let at = self.take();
            left = Node::binary(at, op, left, self.product()?);
        }
    }

    fn product(&mut self) -> Parsed {
        let mut left = self.signed()?;
        loop {
            let op = match self.peek() {
                Token::Star => BinaryOp::Mul,
                Token::Slash => BinaryOp::Div,
                _ => return Ok(left),
            };
            let at = self.take();
            left = Node::binary(at, op, left, self.signed()?);
        }
    }

    fn signed(&mut self) -> Parsed {
        let sign = self.signs();
        Ok(Node::negated(sign, self.juxtaposed()?))
    }

    fn juxtaposed(&mut self) -> Parsed {
        let mut left = self.uncertain()?;
        let mut literal = matches!(left.expr, Expr::Number(_));
        loop {
            match self.peek() {
                Token::Number(_) if literal => {
                    let message = "an operator is missing between two numbers";
                    return Err(CalcError::new(self.at(), message));
                }
                Token::Name(word) if matches!(word.as_str(), "and" | "or") => return Ok(left),
                Token::Bar if self.bar == Some(self.depth) => return Ok(left),
                Token::Number(_) | Token::Name(_) | Token::Open | Token::BraceOpen | Token::Bar => {
                    let at = self.at();
                    let right = self.uncertain()?;
                    literal = matches!(right.expr, Expr::Number(_));
                    left = Node::binary(at, BinaryOp::Mul, left, right);
                }
                _ => return Ok(left),
            }
        }
    }

    fn uncertain(&mut self) -> Parsed {
        let left = self.power()?;
        if *self.peek() != Token::PlusMinus {
            return Ok(left);
        }
        let at = self.take();
        Ok(Node::binary(at, BinaryOp::Uncertain, left, self.power()?))
    }

    fn power(&mut self) -> Parsed {
        let base = self.primary()?;
        if *self.peek() != Token::Caret {
            return Ok(base);
        }
        let at = self.take();
        let sign = self.signs();
        // Right associative: the exponent is itself a power.
        self.descend()?;
        let exponent = self.power()?;
        self.depth -= 1;
        Ok(Node::binary(at, BinaryOp::Pow, base, Node::negated(sign, exponent)))
    }

    /// An operand with any number of indices behind it. The node of an index
    /// carries the offset of its opening bracket.
    fn primary(&mut self) -> Parsed {
        let mut node = self.atom()?;
        while *self.peek() == Token::BracketOpen {
            let at = self.take();
            self.descend()?;
            let index = self.expr()?;
            self.depth -= 1;
            if *self.peek() != Token::BracketClose {
                let message = format!("expected ']', found {}", describe(self.peek()));
                return Err(CalcError::new(self.at(), message));
            }
            self.take();
            node = Node { at, expr: Expr::Element(Box::new(node), Box::new(index)) };
        }
        Ok(node)
    }

    fn atom(&mut self) -> Parsed {
        let at = self.at();
        match self.peek().clone() {
            Token::Number(value) => {
                self.take();
                Ok(Node { at, expr: Expr::Number(value) })
            }
            Token::Name(name) => {
                self.take();
                if let Some(kind) = integrate::quadrature(&name) {
                    return self.integral(at, kind);
                }
                if let Some(kind) = analysis::operator(&name) {
                    return self.bound_form(at, kind);
                }
                if let Some(operation) = shape::operation(&name) {
                    return self.whole(at, operation);
                }
                if name == "if" {
                    return self.conditional(at);
                }
                if name == "col" {
                    return self.column(at);
                }
                if matches!(name.as_str(), "and" | "or" | "not") {
                    let message = format!("'{}' joins whole comparisons; use parentheses here", name);
                    return Err(CalcError::new(at, message));
                }
                let (open, known) = (*self.peek() == Token::Open, self.arity(&name).is_some());
                match builtin::function(&name) {
                    Some(function) if open => self.call(at, function),
                    None if known && open => self.apply(at, name),
                    None if !known && *self.peek() == Token::BracketOpen => self.index(at, name),
                    // A function name that is also a unit, such as min, is
                    // the unit where no argument list follows.
                    Some(_) if unit::lookup(&name).is_some() => Ok(Node { at, expr: Expr::Name(name) }),
                    None if !known => Ok(Node { at, expr: Expr::Name(name) }),
                    _ => {
                        let message = format!("{} is a function and needs an argument list", name);
                        Err(CalcError::new(at, message))
                    }
                }
            }
            Token::Open => {
                self.take();
                self.descend()?;
                let first = self.expr()?;
                if *self.peek() != Token::Comma {
                    self.depth -= 1;
                    self.expect_close()?;
                    return Ok(first);
                }
                // Two or three expressions in parentheses are a point.
                let mut parts = vec![first];
                while *self.peek() == Token::Comma {
                    self.take();
                    parts.push(self.expr()?);
                }
                self.depth -= 1;
                self.expect_close()?;
                if parts.len() > 3 {
                    return Err(CalcError::new(at, "a point has two or three coordinates"));
                }
                Ok(Node { at, expr: Expr::Point(parts) })
            }
            Token::BraceOpen => {
                self.take();
                self.descend()?;
                let mut items = Vec::new();
                if *self.peek() != Token::BraceClose {
                    loop {
                        items.push(self.expr()?);
                        if *self.peek() != Token::Comma {
                            break;
                        }
                        self.take();
                    }
                }
                self.depth -= 1;
                if *self.peek() != Token::BraceClose {
                    let message = format!("expected '}}', found {}", describe(self.peek()));
                    return Err(CalcError::new(self.at(), message));
                }
                self.take();
                Ok(Node { at, expr: Expr::List(items) })
            }
            Token::Bar => {
                self.take();
                let outer = self.bar;
                self.descend()?;
                self.bar = Some(self.depth);
                let inner = self.expr()?;
                self.depth -= 1;
                self.bar = outer;
                if *self.peek() != Token::Bar {
                    let message = format!("expected '|' to close abs, found {}", describe(self.peek()));
                    return Err(CalcError::new(self.at(), message));
                }
                self.take();
                Ok(Node { at, expr: Expr::Call(Function::Abs, vec![inner]) })
            }
            other => {
                let message = format!("expected a value, found {}", describe(&other));
                Err(CalcError::new(at, message))
            }
        }
    }

    /// Parses the argument list of a form that binds a variable; the cursor
    /// stands behind the name of the form. The second argument is the bare
    /// name of the variable, which is not evaluated. Returns the variable and
    /// the other arguments in order.
    fn binder(&mut self, at: usize, form: &str) -> Result<(String, Vec<Node>), CalcError> {
        if *self.peek() != Token::Open {
            let message = format!("{} needs an argument list", form);
            return Err(CalcError::new(at, message));
        }
        self.take();
        self.descend()?;
        let mut args = vec![self.expr()?];

        if *self.peek() != Token::Comma {
            let message = format!("expected ',', found {}", describe(self.peek()));
            return Err(CalcError::new(self.at(), message));
        }
        self.take();
        let variable = self.local_name("the variable")?;

        while *self.peek() == Token::Comma {
            self.take();
            args.push(self.expr()?);
        }
        self.depth -= 1;
        self.expect_close()?;
        Ok((variable, args))
    }

    fn integral(&mut self, at: usize, kind: Quadrature) -> Parsed {
        let (variable, args) = self.binder(at, kind.name())?;
        if args.len() != 1 + kind.limits() {
            let message = format!(
                "{} takes an integrand, a variable and {} more arguments",
                kind.name(),
                kind.limits()
            );
            return Err(CalcError::new(at, message));
        }
        Ok(Node { at, expr: Expr::Integral(kind, variable, args) })
    }

    fn bound_form(&mut self, at: usize, kind: Operator) -> Parsed {
        let (variable, args) = self.binder(at, kind.name())?;
        let (least, most) = kind.extra();
        if args.len() < 1 + least || args.len() > 1 + most {
            let count = if least == most { least.to_string() } else { format!("{} or {}", least, most) };
            let message =
                format!("{} takes an expression, a variable and {} more arguments", kind.name(), count);
            return Err(CalcError::new(at, message));
        }
        Ok(Node { at, expr: Expr::Bind(kind, variable, args) })
    }

    /// Parses the index list of a data set cell; the cursor stands on its
    /// opening bracket. One or two indices are accepted.
    fn index(&mut self, at: usize, name: String) -> Parsed {
        self.take();
        self.descend()?;
        let mut args = Vec::with_capacity(2);
        loop {
            args.push(self.expr()?);
            if *self.peek() != Token::Comma {
                break;
            }
            self.take();
        }
        self.depth -= 1;

        if *self.peek() != Token::BracketClose {
            let message = format!("expected ']', found {}", describe(self.peek()));
            return Err(CalcError::new(self.at(), message));
        }
        self.take();
        if args.len() > 2 {
            return Err(CalcError::new(at, "a cell takes a row and at most a column"));
        }
        Ok(Node { at, expr: Expr::Index(name, args) })
    }

    /// Parses a parenthesised list of one or more expressions; the cursor
    /// stands on the opening parenthesis.
    fn arguments(&mut self) -> Result<Vec<Node>, CalcError> {
        self.take();
        self.descend()?;
        let mut list = Vec::with_capacity(3);
        loop {
            list.push(self.expr()?);
            if *self.peek() != Token::Comma {
                break;
            }
            self.take();
        }
        self.depth -= 1;
        self.expect_close()?;
        Ok(list)
    }

    /// Parses the argument list of a built in function; the cursor stands on
    /// its opening parenthesis. A function that folds takes any number of
    /// arguments: one is a list to reduce, more become a chain of calls.
    fn call(&mut self, at: usize, function: Function) -> Parsed {
        let mut args = self.arguments()?;
        let arity = function.arity();
        if !function.folds() && args.len() != arity {
            let message = format!("{} takes {} argument(s), got {}", function.name(), arity, args.len());
            return Err(CalcError::new(at, message));
        }
        let rest = args.split_off(arity.min(args.len()));
        let mut node = Node { at, expr: Expr::Call(function, args) };
        for arg in rest {
            node = Node { at, expr: Expr::Call(function, vec![node, arg]) };
        }
        Ok(node)
    }

    /// Parses the argument list of a function of the context; the cursor
    /// stands on its opening parenthesis.
    fn apply(&mut self, at: usize, name: String) -> Parsed {
        let args = self.arguments()?;
        let arity = self.arity(&name).unwrap_or(0);
        if args.len() != arity {
            let message = format!("{} takes {} argument(s), got {}", name, arity, args.len());
            return Err(CalcError::new(at, message));
        }
        Ok(Node { at, expr: Expr::Apply(name, args) })
    }

    /// Parses the argument list of an operation on whole lists and points;
    /// the cursor stands behind its name.
    fn whole(&mut self, at: usize, operation: Operation) -> Parsed {
        if *self.peek() != Token::Open {
            let message = format!("{} needs an argument list", operation.name());
            return Err(CalcError::new(at, message));
        }
        let args = self.arguments()?;
        let (least, most) = operation.arity();
        if args.len() < least || args.len() > most {
            let count = if least == most { least.to_string() } else { format!("{} or {}", least, most) };
            let message = format!("{} takes {} argument(s), got {}", operation.name(), count, args.len());
            return Err(CalcError::new(at, message));
        }
        Ok(Node { at, expr: Expr::Whole(operation, args) })
    }

    /// Parses `( name , expr )` behind the word `col`; the cursor stands
    /// behind the word.
    fn column(&mut self, at: usize) -> Parsed {
        if *self.peek() != Token::Open {
            return Err(CalcError::new(at, "col needs an argument list"));
        }
        self.take();
        let set = match self.peek() {
            Token::Name(name) => name.clone(),
            other => {
                let message = format!("expected the name of a data set, found {}", describe(other));
                return Err(CalcError::new(self.at(), message));
            }
        };
        self.take();
        if *self.peek() != Token::Comma {
            let message = format!("expected ',', found {}", describe(self.peek()));
            return Err(CalcError::new(self.at(), message));
        }
        self.take();
        self.descend()?;
        let index = self.expr()?;
        self.depth -= 1;
        self.expect_close()?;
        Ok(Node { at, expr: Expr::Column(set, Box::new(index)) })
    }

    /// Parses the three arguments of `if`; the cursor stands behind the word.
    fn conditional(&mut self, at: usize) -> Parsed {
        if *self.peek() != Token::Open {
            return Err(CalcError::new(at, "if needs an argument list"));
        }
        let args = self.arguments()?;
        if args.len() != 3 {
            return Err(CalcError::new(at, "if takes a condition and two values"));
        }
        Ok(Node { at, expr: Expr::If(args) })
    }

    /// Parses `name ( parameters ) = body`; the cursor stands on the name,
    /// and `definition_arity` has confirmed the shape up to the equals sign.
    fn definition(&mut self, name: &'a str, arity: usize) -> Result<Statement, CalcError> {
        let at = self.take();
        self.take();
        if arity > MAX_PARAMS {
            let message = format!("a function takes at most {} parameters", MAX_PARAMS);
            return Err(CalcError::new(at, message));
        }
        self.own = Some((name, arity));

        let mut params: Vec<String> = Vec::with_capacity(arity);
        for _ in 0..arity {
            let offset = self.at();
            let param = self.local_name("a parameter")?;
            if params.contains(&param) {
                let message = format!("the parameter {} is named twice", param);
                return Err(CalcError::new(offset, message));
            }
            params.push(param);
            // The comma or the closing parenthesis behind the parameter.
            self.take();
        }
        self.take();

        let body_at = self.at();
        if *self.peek() == Token::End {
            return Err(CalcError::new(body_at, "a function needs a body"));
        }
        let body = self.expr()?;
        Ok(Statement::Define { at, name: name.to_string(), params, body_at, body })
    }
}

/// Calls `visit` for every name an expression reads from its surroundings:
/// the names that no form inside it binds. A name may be visited more than
/// once. The name of an indexed variable or data set counts; the name of a
/// called function and the name of the data set of `col` do not.
pub fn free_names<'a>(node: &'a Node, visit: &mut dyn FnMut(&'a str)) {
    walk(node, &mut Vec::new(), visit);
}

fn walk<'a>(node: &'a Node, bound: &mut Vec<&'a str>, visit: &mut dyn FnMut(&'a str)) {
    match &node.expr {
        Expr::Number(_) | Expr::Local(_) | Expr::Fixed(_) => {}
        Expr::Name(name) => {
            if !bound.contains(&name.as_str()) {
                visit(name.as_str());
            }
        }
        Expr::Negate(inner) | Expr::Not(inner) => walk(inner, bound, visit),
        Expr::Binary(_, left, right)
        | Expr::And(left, right)
        | Expr::Or(left, right)
        | Expr::Element(left, right) => {
            walk(left, bound, visit);
            walk(right, bound, visit);
        }
        Expr::Index(name, args) => {
            if !bound.contains(&name.as_str()) {
                visit(name.as_str());
            }
            for arg in args {
                walk(arg, bound, visit);
            }
        }
        Expr::Call(_, args)
        | Expr::Apply(_, args)
        | Expr::If(args)
        | Expr::List(args)
        | Expr::Point(args)
        | Expr::Whole(_, args) => {
            for arg in args {
                walk(arg, bound, visit);
            }
        }
        Expr::Column(_, index) => walk(index, bound, visit),
        Expr::Relation(operands, _) => {
            for operand in operands {
                walk(operand, bound, visit);
            }
        }
        Expr::Integral(_, variable, args) | Expr::Bind(_, variable, args) => {
            // The limits are read outside the form; the body alone sees the
            // variable.
            for arg in &args[1..] {
                walk(arg, bound, visit);
            }
            bound.push(variable.as_str());
            walk(&args[0], bound, visit);
            bound.pop();
        }
    }
}

/// Settles the names of an expression whose meaning is known before it is
/// evaluated, in place.
///
/// `scope` lists the variables that are on the stack of bound variables
/// when the expression is evaluated, in the order they were pushed: the
/// parameters of a function, or the variables of a sampler. A name bound by
/// a form inside the expression, or listed in `scope`, becomes its place on
/// that stack; the innermost binding of a name wins. Any other name becomes
/// what `fixed` makes of it, and stays a name where `fixed` has no answer.
/// The name of an indexed variable or data set stays as it is.
///
/// The places are right because every form pushes its one variable above
/// what stood there when it was entered, after its limits are evaluated,
/// and removes it again before it returns.
pub fn resolve(node: &mut Node, scope: &mut Vec<String>, fixed: &dyn Fn(&str) -> Option<Quantity>) {
    let settled = match &node.expr {
        Expr::Name(name) => match scope.iter().rposition(|known| known == name) {
            Some(slot) => Some(Expr::Local(slot as u32)),
            None => fixed(name).map(Expr::Fixed),
        },
        _ => None,
    };
    if let Some(expr) = settled {
        node.expr = expr;
        return;
    }
    match &mut node.expr {
        Expr::Number(_) | Expr::Name(_) | Expr::Local(_) | Expr::Fixed(_) => {}
        Expr::Negate(inner) | Expr::Not(inner) => resolve(inner, scope, fixed),
        Expr::Binary(_, left, right)
        | Expr::And(left, right)
        | Expr::Or(left, right)
        | Expr::Element(left, right) => {
            resolve(left, scope, fixed);
            resolve(right, scope, fixed);
        }
        Expr::Index(_, args)
        | Expr::Call(_, args)
        | Expr::Apply(_, args)
        | Expr::If(args)
        | Expr::List(args)
        | Expr::Point(args)
        | Expr::Whole(_, args) => {
            for arg in args.iter_mut() {
                resolve(arg, scope, fixed);
            }
        }
        Expr::Column(_, index) => resolve(index, scope, fixed),
        Expr::Relation(operands, _) => {
            for operand in operands.iter_mut() {
                resolve(operand, scope, fixed);
            }
        }
        Expr::Integral(_, variable, args) | Expr::Bind(_, variable, args) => {
            // The limits are read outside the form; the body alone sees the
            // variable.
            if let Some((body, rest)) = args.split_first_mut() {
                for arg in rest.iter_mut() {
                    resolve(arg, scope, fixed);
                }
                scope.push(variable.clone());
                resolve(body, scope, fixed);
                scope.pop();
            }
        }
    }
}

/// Comparison a token stands for.
fn relation_of(token: &Token) -> Option<Relation> {
    Some(match token {
        Token::Less => Relation::Less,
        Token::LessEqual => Relation::LessEqual,
        Token::Greater => Relation::Greater,
        Token::GreaterEqual => Relation::GreaterEqual,
        Token::EqualEqual => Relation::Equal,
        Token::NotEqual => Relation::NotEqual,
        _ => return None,
    })
}

/// Number of parameters of the definition a line opens with: the line has
/// the shape `name ( name , ... ) =`. `None` for every other line.
fn definition_arity(tokens: &[(usize, Token)]) -> Option<usize> {
    let token = |index: usize| tokens.get(index).map(|(_, token)| token);
    if !matches!((token(0), token(1)), (Some(Token::Name(_)), Some(Token::Open))) {
        return None;
    }
    // Parameter k stands at 2 + 2 k and the comma or parenthesis behind it
    // one further.
    let mut count = 0;
    loop {
        if !matches!(token(2 + 2 * count), Some(Token::Name(_))) {
            return None;
        }
        count += 1;
        match token(1 + 2 * count) {
            Some(Token::Comma) => {}
            Some(Token::Close) => break,
            _ => return None,
        }
    }
    matches!(token(2 + 2 * count), Some(Token::Equals)).then_some(count)
}

/// Parses one line into a statement, in a context without functions.
pub fn parse(source: &str) -> Result<Statement, CalcError> {
    parse_with(source, &|_: &str| None)
}

/// Parses one line into a statement. `functions` states the number of
/// parameters of every function of the context; a name it does not know is
/// never a call.
pub fn parse_with(source: &str, functions: &dyn Fn(&str) -> Option<usize>) -> Result<Statement, CalcError> {
    if source.len() > MAX_INPUT {
        let message = format!("the line is longer than {} bytes", MAX_INPUT);
        return Err(CalcError::new(0, message));
    }
    let tokens = lex(source)?;
    let mut parser = Parser { tokens: &tokens, next: 0, depth: 0, functions, own: None, bar: None };

    let defined = definition_arity(&tokens);
    let statement = match (&tokens[0].1, tokens.get(1).map(|token| &token.1), defined) {
        (Token::Name(name), _, Some(arity)) => parser.definition(name.as_str(), arity)?,
        (Token::Name(name), Some(Token::Equals), None) => {
            let (at, name) = (tokens[0].0, name.clone());
            parser.next = 2;
            if *parser.peek() == Token::End {
                Statement::Clear { at, name }
            } else {
                Statement::Assign { at, name, expr: parser.expr()? }
            }
        }
        (Token::End, ..) => return Err(CalcError::new(0, "there is nothing to evaluate")),
        _ => {
            let left = parser.expr()?;
            if *parser.peek() == Token::Tilde {
                let at = parser.take();
                Statement::Compare { at, left, right: parser.expr()? }
            } else {
                Statement::Evaluate(left)
            }
        }
    };

    match parser.peek() {
        Token::End => Ok(statement),
        other => Err(CalcError::new(parser.at(), format!("unexpected {}", describe(other)))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expression(source: &str) -> Node {
        match parse(source).unwrap() {
            Statement::Evaluate(node) => node,
            other => panic!("not an expression: {:?}", other),
        }
    }

    /// Fully parenthesised rendering, so a test states the tree in one line.
    fn shape(node: &Node) -> String {
        match &node.expr {
            Expr::Number(value) => value.to_string(),
            Expr::Local(slot) => format!("#{}", slot),
            Expr::Fixed(_) => "<fixed>".to_string(),
            Expr::Name(name) => name.clone(),
            Expr::Negate(inner) => format!("(-{})", shape(inner)),
            Expr::Binary(op, left, right) => {
                let symbol = match op {
                    BinaryOp::Add => "+",
                    BinaryOp::Sub => "-",
                    BinaryOp::Mul => "*",
                    BinaryOp::Div => "/",
                    BinaryOp::Pow => "^",
                    BinaryOp::Uncertain => "+/-",
                };
                format!("({} {} {})", shape(left), symbol, shape(right))
            }
            Expr::Call(function, args) => {
                let args: Vec<String> = args.iter().map(shape).collect();
                format!("{}({})", function.name(), args.join(", "))
            }
            Expr::Index(name, args) => {
                let args: Vec<String> = args.iter().map(shape).collect();
                format!("{}[{}]", name, args.join(", "))
            }
            Expr::Integral(kind, variable, args) => {
                let args: Vec<String> = args.iter().map(shape).collect();
                format!("{}[{}]({})", kind.name(), variable, args.join(", "))
            }
            Expr::Bind(kind, variable, args) => {
                let args: Vec<String> = args.iter().map(shape).collect();
                format!("{}[{}]({})", kind.name(), variable, args.join(", "))
            }
            Expr::Apply(name, args) => {
                let args: Vec<String> = args.iter().map(shape).collect();
                format!("{}({})", name, args.join(", "))
            }
            Expr::Relation(operands, links) => {
                let mut text = shape(&operands[0]);
                for ((relation, _), operand) in links.iter().zip(&operands[1..]) {
                    let symbol = match relation {
                        Relation::Less => "<",
                        Relation::LessEqual => "<=",
                        Relation::Greater => ">",
                        Relation::GreaterEqual => ">=",
                        Relation::Equal => "==",
                        Relation::NotEqual => "!=",
                    };
                    text = format!("{} {} {}", text, symbol, shape(operand));
                }
                format!("({})", text)
            }
            Expr::And(left, right) => format!("({} and {})", shape(left), shape(right)),
            Expr::Or(left, right) => format!("({} or {})", shape(left), shape(right)),
            Expr::Not(inner) => format!("(not {})", shape(inner)),
            Expr::If(args) => {
                let args: Vec<String> = args.iter().map(shape).collect();
                format!("if({})", args.join(", "))
            }
            Expr::List(items) => {
                let items: Vec<String> = items.iter().map(shape).collect();
                format!("{{{}}}", items.join(", "))
            }
            Expr::Point(parts) => {
                let parts: Vec<String> = parts.iter().map(shape).collect();
                format!("<{}>", parts.join(", "))
            }
            Expr::Whole(operation, args) => {
                let args: Vec<String> = args.iter().map(shape).collect();
                format!("{}({})", operation.name(), args.join(", "))
            }
            Expr::Element(base, index) => format!("{}[{}]", shape(base), shape(index)),
            Expr::Column(set, index) => format!("col({}, {})", set, shape(index)),
        }
    }

    #[test]
    fn juxtaposition_binds_tighter_than_division() {
        assert_eq!(shape(&expression("1/2 m")), "(1 / (2 * m))");
        assert_eq!(shape(&expression("10 m/2 s")), "((10 * m) / (2 * s))");
        assert_eq!(shape(&expression("R + j 2 pi f L")), "(R + ((((j * 2) * pi) * f) * L))");
    }

    #[test]
    fn exponents_take_signs_but_no_juxtaposition() {
        assert_eq!(shape(&expression("m^2 kg s^-3")), "(((m ^ 2) * kg) * (s ^ (-3)))");
        assert_eq!(shape(&expression("-2^2")), "(-(2 ^ 2))");
        assert_eq!(shape(&expression("2^3^2")), "(2 ^ (3 ^ 2))");
    }

    #[test]
    fn uncertainty_binds_tighter_than_units() {
        assert_eq!(shape(&expression("50 +/- 0.5 ohm")), "((50 +/- 0.5) * ohm)");
        assert_eq!(shape(&expression("2 + -3")), "(2 + (-3))");
    }

    #[test]
    fn numbers_keep_names_that_start_with_e() {
        assert_eq!(shape(&expression("2e3")), "2000");
        assert_eq!(shape(&expression("2 eV")), "(2 * eV)");
        assert_eq!(shape(&expression("2e")), "(2 * e)");
        assert_eq!(shape(&expression(".5e-1x")), "(0.05 * x)");
    }

    #[test]
    fn calls_are_told_from_products_by_the_name() {
        assert_eq!(shape(&expression("sin(x) cos(x)")), "(sin(x) * cos(x))");
        assert_eq!(shape(&expression("x(y)")), "(x * y)");
        assert_eq!(shape(&expression("polar(5, 30 deg)")), "polar(5, (30 * deg))");
        assert!(parse("polar(5)").is_err());
        assert!(parse("sin x").is_err());
    }

    #[test]
    fn integrals_name_their_variable() {
        assert_eq!(shape(&expression("quad(x^2, x, 0, 1)")), "quad[x]((x ^ 2), 0, 1)");
        assert_eq!(shape(&expression("2 quad_pv(1/t, t, -1, 1, 0)")), "(2 * quad_pv[t]((1 / t), (-1), 1, 0))");
        assert!(parse("quad(x, 2, 0, 1)").is_err());
        assert!(parse("quad(x, x, 0)").is_err());
        assert!(parse("quad_pv(1/x, x, -1, 1)").is_err());
        assert!(parse("quad(x, pi, 0, 1)").is_err());
        assert!(parse("quad").is_err());
    }

    #[test]
    fn statements_are_recognised() {
        assert!(matches!(parse("Zs = 50 ohm"), Ok(Statement::Assign { .. })));
        assert!(matches!(parse("Zs ="), Ok(Statement::Clear { .. })));
        assert!(matches!(parse("a ~ b"), Ok(Statement::Compare { .. })));
        assert!(parse("a ~ b ~ c").is_err());
        assert!(parse("a = b = c").is_err());
        assert!(parse("   ").is_err());
    }

    #[test]
    fn errors_carry_the_offending_position() {
        assert_eq!(parse("2 3").unwrap_err().at, 2);
        assert_eq!(parse("(1 + 2").unwrap_err().at, 6);
        assert_eq!(parse("1 + $").unwrap_err().at, 4);
        let deep = "(".repeat(MAX_DEPTH as usize + 1);
        assert!(parse(&deep).unwrap_err().message.contains("nested"));
    }

    #[test]
    fn conditions_sit_below_arithmetic() {
        assert_eq!(
            shape(&expression("a + 1 < b and not c or d")),
            "((((a + 1) < b) and (not c)) or d)"
        );
        assert_eq!(shape(&expression("0 < x <= 1")), "(0 < x <= 1)");
        assert_eq!(shape(&expression("a == b != c")), "(a == b != c)");
        assert_eq!(shape(&expression("if(x > 0, x, -x)")), "if((x > 0), x, (-x))");
        assert!(parse("if(1, 2)").is_err());
        assert!(parse("a and").is_err());
        assert!(parse("2 + not a").is_err());
        assert!(parse("a ! b").is_err());
    }

    #[test]
    fn folding_calls_and_binding_forms() {
        assert_eq!(shape(&expression("max(a, b, c)")), "max(max(a, b), c)");
        assert_eq!(shape(&expression("5 min")), "(5 * min)");
        assert_eq!(shape(&expression("sum(k^2, k, 1, 10)")), "sum[k]((k ^ 2), 1, 10)");
        assert_eq!(shape(&expression("diff(sin(x), x, 0)")), "diff[x](sin(x), 0)");
        assert!(parse("diff(x, x)").is_err());
        assert!(parse("solve(x, x, 0)").is_err());
        assert_eq!(shape(&expression("max(a)")), "max(a)");
        assert!(parse("sum(k, if, 1, 2)").is_err());
    }

    #[test]
    fn functions_of_the_context_are_calls() {
        let known = |name: &str| (name == "g").then_some(2usize);
        let with = |source: &str| parse_with(source, &known);
        match with("g(1, x) g(2, 3)").unwrap() {
            Statement::Evaluate(node) => assert_eq!(shape(&node), "(g(1, x) * g(2, 3))"),
            other => panic!("{:?}", other),
        }
        assert!(with("g(1)").is_err());
        assert!(with("g + 1").is_err());
        assert!(with("quad(x, g, 0, 1)").is_err());
        assert!(with("h(g) = 1").is_err());

        match with("f(x, y) = x g(y, 1) + f(y, x)").unwrap() {
            Statement::Define { name, params, body_at, body, .. } => {
                assert_eq!((name.as_str(), params.len(), body_at), ("f", 2, 10));
                assert_eq!(shape(&body), "((x * g(y, 1)) + f(y, x))");
            }
            other => panic!("{:?}", other),
        }
        assert!(matches!(parse("f(x) == 2"), Ok(Statement::Evaluate(_))));
        assert!(parse("f(x, x) = x").is_err());
        assert!(parse("f(pi) = 1").is_err());
        assert!(parse("f(x) =").is_err());
    }

    #[test]
    fn bars_are_abs_and_close_behind_an_operand() {
        assert_eq!(shape(&expression("|x|")), "abs(x)");
        assert_eq!(shape(&expression("|a| b |c|")), "((abs(a) * b) * abs(c))");
        assert_eq!(shape(&expression("2 |x - 1|")), "(2 * abs((x - 1)))");
        assert_eq!(shape(&expression("|a (|b|) c|")), "abs(((a * abs(b)) * c))");
        assert_eq!(shape(&expression("|x|^2")), "(abs(x) ^ 2)");
        assert_eq!(shape(&expression("-|-x|")), "(-abs((-x)))");
        assert_eq!(shape(&expression("||x||")), "abs(abs(x))");
        assert_eq!(shape(&expression("|x| < 3")), "(abs(x) < 3)");
        assert_eq!(shape(&expression("max(|a|, |b|)")), "max(abs(a), abs(b))");
        assert_eq!(parse("|x").unwrap_err().at, 2);
        assert!(parse("|").is_err());
        assert!(parse("x|").is_err());
    }

    #[test]
    fn braces_make_lists_and_parentheses_points() {
        assert_eq!(shape(&expression("{1, a + 1, (2, 3)}")), "{1, (a + 1), <2, 3>}");
        assert_eq!(shape(&expression("{}")), "{}");
        assert_eq!(shape(&expression("2 (x, y, z)")), "(2 * <x, y, z>)");
        assert_eq!(shape(&expression("2 {1, 2}")), "(2 * {1, 2})");
        assert_eq!(shape(&expression("L[2][1]")), "L[2][1]");
        assert_eq!(shape(&expression("{4, 5}[k + 1]")), "{4, 5}[(k + 1)]");
        assert_eq!(shape(&expression("seq((k, k^2), k, 1, 3)")), "seq[k](<k, (k ^ 2)>, 1, 3)");
        assert_eq!(shape(&expression("total(range(1, 10, 2))")), "total(range(1, 10, 2))");
        assert!(parse("(1, 2, 3, 4)").is_err());
        assert!(parse("{1, 2").is_err());
        assert!(parse("{1, 2)").is_err());
        assert!(parse("L[1").is_err());
        assert!(parse("dot(a)").is_err());
        assert!(parse("len").is_err());
        assert!(parse("seq(k, k, 1)").is_err());
        assert_eq!(shape(&expression("2 col(d, k + 1)[3]")), "(2 * col(d, (k + 1))[3])");
        assert!(parse("col(1, 2)").is_err());
        assert!(parse("col(d)").is_err());
        // An assignment to the word parses; the session refuses it as reserved.
        assert!(reserved("col"));
    }
}