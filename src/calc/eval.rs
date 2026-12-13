//! Session: named variables and functions, and the evaluation of statements
//! against them.
//!
//! A name is resolved as a variable first, a built in constant second and a
//! unit last. A variable may therefore hide a unit, which is deliberate: `C`,
//! `Zs`, `Ts` and `Gm` are all unit symbols with a prefix, and all of them are
//! names an operator expects to be free. The answer to such an assignment says
//! so, and `name =` removes the variable again. Constants and function names
//! cannot be assigned.
//!
//! The last evaluated value is kept in `ans`.
//!
//! ## Sessions and machines
//!
//! A `Session` holds what lines leave behind: variables, functions and the
//! unit of angles. It has no interior mutability, so it is read from several
//! threads at once. Everything an evaluation changes while it runs, the
//! stack of bound variables, the budget and the measured cancellation, is in
//! a `Machine` that the evaluation owns. A line that is run has one, and so
//! has every sampler, which is why samplers do not disturb each other.
//!
//! A session is cloned to make a snapshot: an evaluation that outlives the
//! frame it was asked in owns one, and the session goes on changing beside
//! it. Lists are shared by the copy, not copied. Data sets are frozen the
//! same way through `Tables::snapshot`.
//!
//! ## Settled names
//!
//! Before an expression is evaluated many times, the names whose meaning
//! cannot change are settled; see `syntax::resolve`. In the expression of a
//! sampler its variables and the variables of forms become places on the
//! stack, and every other name becomes the value it has in the session,
//! which the sampler borrows. In the body of a function the parameters and
//! the variables of forms become places and the constants values. Variables
//! of the session and units stay names there: a variable may be set after
//! the function was defined, and may hide a unit.
//!
//! ## Bodies of forms
//!
//! An integral and a search evaluate their body many times at one setting
//! of everything but their variable. Each time such a form is evaluated
//! its body is compiled into a program with the variable as its one input;
//! see `program::compile_in`. Where the body is not plain, or the program
//! gives up at a point, the tree is evaluated there. The form itself stays
//! with the tree, which attaches the error estimate of the method. A
//! derivative evaluates its body twenty times at most, which does not pay
//! for a program; its body is walked as a tree.
//!
//! ## Functions
//!
//! A function is kept as the line that defined it. Whether `g(x)` in a body
//! is a call or a product depends on whether `g` is a function, so every
//! definition is parsed again when the set of functions changes, and a change
//! that would leave another definition unparsable is refused. A name is a
//! variable or a function, never both: the later statement takes the name.
//!
//! Scope is lexical. A body sees its parameters and the names of the session,
//! and nothing of the expression that called it.
//!
//! Recursion is bounded twice. Every call spends one unit of the budget of
//! the line, and every node compares the depth of the machine stack with a
//! limit, because the size of a frame differs several times between build
//! profiles and a count of calls would not bound the stack.
//!
//! ## Angles
//!
//! In degree mode the angle arguments of `sin`, `cos`, `tan` and `polar` and
//! the results of `asin`, `acos`, `atan`, `atan2` and `arg` are degrees, `deg`
//! is one and `rad` is 180 / pi. Everything else, `exp` included, takes
//! radians in both modes.
//!
//! In degree mode `sin`, `cos`, `tan` and `polar` are exact where the angle
//! is a whole number of quarter turns: `sin(180)` is nought, and `tan(90)`
//! is refused as a pole. Every other angle is converted to radians, which
//! rounds.
//!
//! ## Lists and points
//!
//! An expression evaluates to a number, a point or a list; see `shape`. A
//! variable holds any of the three, and a function takes and returns any of
//! them. Arithmetic and the built in functions go through a list item by
//! item. Limits, conditions, indices and the bodies of integrals, sums,
//! derivatives and searches have to be numbers, and so has every value that
//! leaves through `Sampler::at` and `Session::value_of`.
//!
//! Every item an operation goes through is taken out of the budget of the
//! line, so lists inside lists of work stay bounded like nested integrals
//! do. Lost digits are measured for additions of numbers only.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::f64::consts::PI;
use std::sync::atomic::{self, AtomicBool};
use std::sync::Arc;

use super::analysis::{self, Operator};
use super::builtin::{self, Function};
use super::complex::Complex;
use super::dimension::Dimension;
use super::integrate::{self, Quadrature};
use super::program::{self, Place, Program};
use super::shape::{self, Item, Operation, Quantity};
use super::syntax::{self, BinaryOp, Expr, Node, Relation, Statement, MAX_PARAMS};
use super::unit;
use super::value::{lost_digits, Difference, Value};
use super::CalcError;

/// Evaluations one line may spend: integrand samples, terms of sums, steps of
/// the derivative and the searches, and calls of functions. Nested forms
/// multiply their counts, and the line runs on the thread that draws.
const BUDGET: u32 = 2_000_000;

/// Part of the budget of a sampler one sample may spend. The samples share
/// the budget; this bound keeps one costly point from taking the share of
/// all the others.
const SAMPLE_SHARE: u32 = 32;

/// Budgets of a line an evaluation off the thread that draws may spend.
/// Such an evaluation is called off through a flag, which is what makes a
/// run of that length bearable.
const BACKGROUND: u32 = 16;

/// Message of an evaluation that met its flag set.
const CALLED_OFF: &str = "the evaluation was called off";

/// Deepest machine stack an evaluation may reach below its entry, in bytes.
/// The main thread has one mebibyte in all.
const STACK_LIMIT: usize = 640 * 1024;

/// Most values the index of one sum or product runs over, and the largest
/// modulus of a limit: beyond it adding one no longer changes a double.
pub(super) const MAX_TERMS: f64 = 1.0e6;
pub(super) const MAX_INDEX: f64 = 9.0e15;

/// Variable that receives the value of every evaluated expression.
const LAST_ANSWER: &str = "ans";

/// What one statement produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// An expression was evaluated to a number, a point or a list.
    Value(Quantity),
    /// A variable was set. `hides_unit` is true when the name also reads as a
    /// unit, which the variable now takes precedence over.
    Assigned { name: String, value: Quantity, hides_unit: bool },
    /// A function was defined. `head` is its name with its parameters, such
    /// as `f(x, y)`; `hides_unit` is true when the name also reads as a unit.
    Defined { head: String, hides_unit: bool },
    /// A variable or a function was removed.
    Cleared(String),
    Difference(Difference),
}

/// Unit of the angles the trigonometric functions take and return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Angles {
    #[default]
    Radians,
    Degrees,
}

/// Function of a session.
#[derive(Clone)]
pub struct UserFunction {
    pub name: String,
    /// Name with the parameters, such as `f(x, y)`.
    pub head: String,
    /// Line that defined the function, kept to be parsed again.
    source: String,
    /// Byte offset of the body in `source`.
    body_at: usize,
    params: Vec<Arc<str>>,
    body: Node,
}

impl UserFunction {
    /// Body as it was typed.
    pub fn body_text(&self) -> &str {
        self.source[self.body_at..].trim()
    }
}

/// Source of data set cells for expressions of the form `name[row, column]`.
///
/// The session does not own data sets; whoever does implements this and
/// passes itself to `Session::run_with`. Evaluations on several threads read
/// one implementation at once, and a snapshot of one is handed to a thread
/// to keep, hence `Send` and `Sync`.
pub trait Tables: Send + Sync {
    /// Value of one cell. Both indices count from one, as the operator writes
    /// them. The column is absent when the expression gave a row only; whether
    /// that is acceptable is for the implementation to say.
    fn cell(&self, set: &str, row: usize, column: Option<usize>) -> Result<Value, String>;

    /// Values of one column of a set, top to bottom, for `col(name, column)`.
    /// The column counts from one.
    fn column(&self, set: &str, column: usize) -> Result<Vec<Value>, String>;

    /// The data sets as they stand, for an evaluation that outlives the
    /// borrow of this source. What the source changes afterwards does not
    /// show in the snapshot.
    fn snapshot(&self) -> SharedTables;
}

/// Data sets an evaluation owns a share of.
pub type SharedTables = Arc<dyn Tables>;

/// Tables of a context that has no data sets.
pub struct NoTables;

impl Tables for NoTables {
    fn cell(&self, _set: &str, _row: usize, _column: Option<usize>) -> Result<Value, String> {
        Err("data sets are not available here".to_string())
    }

    fn column(&self, _set: &str, _column: usize) -> Result<Vec<Value>, String> {
        Err("data sets are not available here".to_string())
    }

    fn snapshot(&self) -> SharedTables {
        Arc::new(NoTables)
    }
}

/// Reads an evaluated index: an exact, real, dimensionless whole number of at
/// least one.
fn whole_index(value: Value) -> Result<usize, String> {
    let x = value.z.re;
    let whole = value.dim.is_none() && value.z.im == 0.0 && x == x.trunc();
    if !whole || !(1.0..=4.0e9).contains(&x) {
        return Err("an index must be a positive whole number".to_string());
    }
    Ok(x as usize)
}

/// What an evaluation may spend and the flag that calls it off.
///
/// The flag is looked at wherever the budget is counted: at every integrand
/// sample, term, step of a search, call of a session function and list
/// operation, and before every sample of a sampler. An evaluation that
/// finds it set fails at once. A program of a sampler does not look at it
/// while it runs; its run is bounded by the share of one sample.
#[derive(Debug, Clone, Copy)]
pub struct Limits<'a> {
    budget: u32,
    halt: Option<&'a AtomicBool>,
}

impl<'a> Limits<'a> {
    /// The budget of a line and no flag.
    pub const LINE: Limits<'static> = Limits { budget: BUDGET, halt: None };

    /// The budget of a line, called off by `halt`.
    pub fn line(halt: &'a AtomicBool) -> Limits<'a> {
        Limits { budget: BUDGET, halt: Some(halt) }
    }

    /// The budget of an evaluation off the thread that draws, `BACKGROUND`
    /// times that of a line, called off by `halt`.
    pub fn background(halt: &'a AtomicBool) -> Limits<'a> {
        Limits { budget: BUDGET * BACKGROUND, halt: Some(halt) }
    }
}

/// Evaluation budget of a sampler and what its samples have made of it. A
/// caller that takes the samples of one curve through several samplers, one
/// per frame, carries the account from each to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spending {
    /// Evaluations the samples to come may spend together.
    left: u32,
    /// Evaluations spent and samples taken so far.
    spent: u32,
    taken: u32,
}

impl Spending {
    /// The budget of one line with nothing spent.
    pub fn new() -> Spending {
        Spending { left: BUDGET, spent: 0, taken: 0 }
    }

    /// Samples the rest of the budget pays for, judged by the mean cost of
    /// the samples taken so far. Half of the rest is held back for samples
    /// that cost more than the mean. `usize::MAX` while no sample has spent
    /// anything.
    pub fn affordable(&self) -> usize {
        if self.spent == 0 {
            return usize::MAX;
        }
        (self.left / self.spent.div_ceil(self.taken.max(1)) / 2) as usize
    }

    /// Evaluations the samples to come may spend together.
    pub fn left(&self) -> u32 {
        self.left
    }

    /// Account with `evaluations` to spend and nothing spent, for a part of
    /// the samples that is accounted for on its own.
    pub fn granted(evaluations: u32) -> Spending {
        Spending { left: evaluations, spent: 0, taken: 0 }
    }

    /// Adds what a part of the samples made of an account of its own: what
    /// it spent leaves this one as well.
    pub fn absorb(&mut self, part: Spending) {
        self.left = self.left.saturating_sub(part.spent);
        self.spent = self.spent.saturating_add(part.spent);
        self.taken = self.taken.saturating_add(part.taken);
    }

    /// True when the budget is spent: from here on a sample that needs a
    /// counted evaluation fails.
    pub fn spent_out(&self) -> bool {
        self.left == 0
    }
}

/// Expression parsed once and evaluated at many points.
///
/// The named variables are local to the sampler and hide session variables,
/// constants and units of the same name. They are real and dimensionless.
/// The sampler borrows the session and keeps working state of its own, so
/// several samplers may be alive at once, on one thread or on several. One
/// sampler belongs to one thread.
///
/// The samples share the budget of one line, so a curve or a surface of
/// integrals or sums stalls the thread that draws for no longer than one
/// line could. A sample may spend what is left of that budget, up to
/// one part in `SAMPLE_SHARE` of the whole, and fails alone when it needs
/// more. A sampler made with other limits shares their budget the same way
/// and fails every sample once their flag is set. A caller that takes
/// many samples asks `affordable` after the first few and takes no more
/// than the budget pays for. The account is a `Spending`, which `resume`
/// takes over from another sampler.
pub struct Sampler<'a> {
    /// Working state of the samples. Between two samples its stack holds
    /// the variables of the sampler and nothing else.
    machine: Machine<'a>,
    tables: &'a dyn Tables,
    node: Node,
    /// The expression as a program, when it is plain; see `program`. A
    /// sample the program gives up on is evaluated from the tree.
    program: Option<Program>,
    /// For an expression that is a point written out: one program for
    /// every coordinate, when all of them are plain.
    point: Option<Vec<Program>>,
    /// Values of the variables as the samples left them, for the program,
    /// and its working stack.
    locals: RefCell<Vec<f64>>,
    stack: RefCell<Vec<Complex>>,
    /// Budget of the samples and what they have made of it.
    spending: Cell<Spending>,
    /// Most evaluations one sample may spend.
    cap: u32,
}

impl Sampler<'_> {
    /// Value of the expression with the variables set to `values`, in the
    /// order they were named. A missing value leaves its variable as it was.
    pub fn at(&self, values: &[f64]) -> Result<Value, CalcError> {
        scalar(self.shaped(values)?, self.node.at)
    }

    /// Value of the expression as `at` gives it, for an expression that may
    /// give a point or a list as well as a number.
    pub fn shaped(&self, values: &[f64]) -> Result<Quantity, CalcError> {
        self.machine.halted(self.node.at)?;
        if let Some(found) = self.spot(values) {
            return Ok(Quantity::Point(found));
        }
        if let Some(program) = &self.program {
            let mut locals = self.locals.borrow_mut();
            for (slot, x) in locals.iter_mut().zip(values) {
                *slot = *x;
            }
            // A program counts the terms of its sums and products, as the
            // tree does, and nothing else.
            let mut spending = self.spending.get();
            let grant = spending.left.min(self.cap);
            let mut budget = grant;
            if let Some(z) = program.run(&locals, &mut self.stack.borrow_mut(), &mut budget) {
                let spent = grant - budget;
                spending.left -= spent;
                spending.spent += spent;
                spending.taken += 1;
                self.spending.set(spending);
                return Ok(Quantity::Scalar(Value::new(z, program.dimension())));
            }
            // The tree states why there is no value. Its variables are
            // brought up to those of the program, which earlier samples set.
            let mut bound = self.machine.bound.borrow_mut();
            for (slot, x) in bound.iter_mut().zip(locals.iter()) {
                slot.1 = Quantity::number(*x);
            }
        }
        let mut spending = self.spending.get();
        let grant = spending.left.min(self.cap);
        self.machine.budget.set(grant);
        self.machine.enter();
        {
            let mut bound = self.machine.bound.borrow_mut();
            for (slot, x) in bound.iter_mut().zip(values) {
                slot.1 = Quantity::number(*x);
            }
        }
        let result = self.machine.shaped(&self.node, self.tables);
        // What the sample spent leaves the budget whether it succeeded or not.
        let spent = grant.saturating_sub(self.machine.budget.get());
        spending.left -= spent;
        spending.spent += spent;
        spending.taken += 1;
        self.spending.set(spending);
        result
    }

    /// Samples the rest of the budget pays for, judged by the mean cost of
    /// the samples taken so far. Half of the rest is held back for samples
    /// that cost more than the mean. `usize::MAX` while no sample has spent
    /// anything: an expression without integrals, sums, searches, lists and
    /// calls of session functions is not bounded by the budget.
    pub fn affordable(&self) -> usize {
        self.spending.get().affordable()
    }

    /// The point of a sampler whose coordinates are programs, with the
    /// variables set to `values`. `None` for every other sampler and where
    /// a coordinate has no value, is not real or differs from the others in
    /// unit; the tree then states the reason, with its variables brought up
    /// to those of the programs.
    fn spot(&self, values: &[f64]) -> Option<shape::Point> {
        let parts = self.point.as_ref()?;
        let mut locals = self.locals.borrow_mut();
        for (slot, x) in locals.iter_mut().zip(values) {
            *slot = *x;
        }
        let mut spending = self.spending.get();
        let grant = spending.left.min(self.cap);
        let mut budget = grant;
        let made = {
            let mut stack = self.stack.borrow_mut();
            let mut coordinates = [Value::number(0.0); 3];
            let mut whole = parts.len() <= coordinates.len();
            for (slot, part) in coordinates.iter_mut().zip(parts) {
                match part.run(&locals, &mut stack, &mut budget) {
                    Some(z) => *slot = Value::new(z, part.dimension()),
                    None => {
                        whole = false;
                        break;
                    }
                }
            }
            if whole { shape::Point::new(&coordinates[..parts.len()]).ok() } else { None }
        };
        match made {
            Some(point) => {
                let spent = grant - budget;
                spending.left -= spent;
                spending.spent += spent;
                spending.taken += 1;
                self.spending.set(spending);
                Some(point)
            }
            None => {
                let mut bound = self.machine.bound.borrow_mut();
                for (slot, x) in bound.iter_mut().zip(locals.iter()) {
                    slot.1 = Quantity::number(*x);
                }
                None
            }
        }
    }

    /// The budget and what the samples taken so far have made of it.
    pub fn spending(&self) -> Spending {
        self.spending.get()
    }

    /// Continues the account of another sampler, so the samples of both
    /// share one budget.
    pub fn resume(&self, spending: Spending) {
        self.spending.set(spending);
    }
}

#[derive(Clone)]
pub struct Session {
    /// In order of first assignment, which is the order they are listed in.
    /// The search is linear: a session holds tens of names.
    variables: Vec<(String, Quantity)>,
    /// In order of first definition. No name is in both lists.
    functions: Vec<UserFunction>,
    angles: Angles,
    /// Largest cancellation among the additions and subtractions of the line
    /// run last, in decimal digits, and the integrand evaluations its
    /// integrals made.
    lost: f64,
    evaluations: u32,
}

/// A session is read by evaluations on several threads at once.
const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<Session>();
};

/// Working state of one evaluation against a session.
///
/// A machine belongs to one caller on one thread: a line being run, or a
/// sampler for all its samples. The cells let the evaluation, which recurses
/// through shared references, keep its accounts.
struct Machine<'s> {
    session: &'s Session,
    /// Largest cancellation among the additions and subtractions evaluated
    /// so far, in decimal digits.
    lost: Cell<f64>,
    /// Variables bound by the forms and the calls being evaluated, innermost
    /// last. They hide session variables of the same name.
    bound: RefCell<Vec<(Arc<str>, Quantity)>>,
    /// Position in `bound` where the scope of the body being evaluated
    /// begins; nought outside every call.
    scope: Cell<usize>,
    /// Evaluations that may still be spent, and the number of integrand
    /// evaluations the integrals have reported.
    budget: Cell<u32>,
    evaluations: Cell<u32>,
    /// Address of a local of the entry point of the running evaluation, from
    /// which the depth of the machine stack is measured.
    stack_base: Cell<usize>,
    /// An error of the running evaluation has been named after the function
    /// it arose in.
    attributed: Cell<bool>,
    /// Flag that calls the evaluation off, when it has one.
    halt: Option<&'s AtomicBool>,
}

impl Session {
    pub fn new() -> Session {
        Session {
            variables: Vec::new(),
            functions: Vec::new(),
            angles: Angles::Radians,
            lost: 0.0,
            evaluations: 0,
        }
    }

    /// Integrand evaluations the integrals of the last run line made.
    pub fn evaluations(&self) -> u32 {
        self.evaluations
    }

    /// Digits the worst addition or subtraction of the last run line lost to
    /// cancellation; see `value::lost_digits`. The loss of an intermediate
    /// result counts even when a later operation makes it irrelevant.
    pub fn lost_digits(&self) -> f64 {
        self.lost
    }

    pub fn variables(&self) -> &[(String, Quantity)] {
        &self.variables
    }

    pub fn functions(&self) -> &[UserFunction] {
        &self.functions
    }

    pub fn angles(&self) -> Angles {
        self.angles
    }

    /// Changes the unit of angles for every later evaluation. Stored values
    /// are numbers and stay as they are.
    pub fn set_angles(&mut self, angles: Angles) {
        self.angles = angles;
    }

    /// Parses and runs one line without access to data sets.
    pub fn run(&mut self, source: &str) -> Result<Answer, CalcError> {
        self.run_with(source, &NoTables)
    }

    /// Parses and runs one line. Cell references are resolved through
    /// `tables`.
    pub fn run_with(&mut self, source: &str, tables: &dyn Tables) -> Result<Answer, CalcError> {
        (self.lost, self.evaluations) = (0.0, 0);
        match self.parse(source)? {
            Statement::Evaluate(node) => {
                let value = self.evaluate(&node, tables)?;
                self.store(LAST_ANSWER, value.clone());
                Ok(Answer::Value(value))
            }
            Statement::Assign { at, name, expr } => {
                if syntax::reserved(&name) {
                    let message = format!("{} is built in and cannot be redefined", name);
                    return Err(CalcError::new(at, message));
                }
                let value = self.evaluate(&expr, tables)?;
                // The name stops being a function, which changes how the
                // definitions that called it read.
                if self.is_function(&name) {
                    self.redefine(&name, None).map_err(|message| CalcError::new(at, message))?;
                }
                self.store(&name, value.clone());
                let hides_unit = unit::lookup(&name).is_some();
                Ok(Answer::Assigned { name, value, hides_unit })
            }
            Statement::Define { at, name, params, body_at, body } => {
                if syntax::reserved(&name) {
                    let message = format!("{} is built in and cannot be redefined", name);
                    return Err(CalcError::new(at, message));
                }
                if name == LAST_ANSWER {
                    let message = format!("{} holds the last answer and cannot be a function", name);
                    return Err(CalcError::new(at, message));
                }
                let head = format!("{}({})", name, params.join(", "));
                let body = settled(body, params.clone());
                let function = UserFunction {
                    name: name.clone(),
                    head: head.clone(),
                    source: source.to_string(),
                    body_at,
                    params: params.iter().map(|param| Arc::from(param.as_str())).collect(),
                    body,
                };
                self.redefine(&name, Some(function)).map_err(|message| CalcError::new(at, message))?;
                self.variables.retain(|(known, _)| *known != name);
                let hides_unit = unit::lookup(&name).is_some();
                Ok(Answer::Defined { head, hides_unit })
            }
            Statement::Clear { at, name } => {
                if let Some(index) = self.variables.iter().position(|(known, _)| *known == name) {
                    self.variables.remove(index);
                    return Ok(Answer::Cleared(name));
                }
                if self.is_function(&name) {
                    self.redefine(&name, None).map_err(|message| CalcError::new(at, message))?;
                    return Ok(Answer::Cleared(name));
                }
                Err(CalcError::new(at, format!("{} is not a variable or a function", name)))
            }
            Statement::Compare { at, left, right } => {
                // Each side has the budget of a line.
                let value = scalar(self.evaluate(&left, tables)?, left.at)?;
                let reference = scalar(self.evaluate(&right, tables)?, right.at)?;
                let difference = value.difference(reference);
                difference.map(Answer::Difference).map_err(|message| CalcError::new(at, message))
            }
        }
    }

    /// Evaluates a line that has to be a plain expression and leaves the
    /// session as it is: nothing is assigned and `ans` keeps its value.
    pub fn value_of(&self, source: &str) -> Result<Value, CalcError> {
        match self.parse(source)? {
            Statement::Evaluate(node) => {
                let machine = Machine::new(self, BUDGET);
                machine.enter();
                machine.eval(&node, &NoTables)
            }
            _ => Err(CalcError::new(0, "an expression is expected here")),
        }
    }

    /// Evaluates a line that has to be a plain expression to a number, a
    /// point or a list, with the budget of a line. Cell references are
    /// resolved through `tables`. The session stays as it is: nothing is
    /// assigned and `ans` keeps its value.
    pub fn quantity_of(&self, source: &str, tables: &dyn Tables) -> Result<Quantity, CalcError> {
        self.quantity_within(source, tables, Limits::LINE)
    }

    /// Evaluates as `quantity_of` does, with the budget of `limits`, and
    /// fails once their flag is set.
    pub fn quantity_within(
        &self,
        source: &str,
        tables: &dyn Tables,
        limits: Limits<'_>,
    ) -> Result<Quantity, CalcError> {
        match self.parse(source)? {
            Statement::Evaluate(node) => {
                let machine = Machine::limited(self, limits.budget, limits.halt);
                machine.enter();
                machine.shaped(&node, tables)
            }
            _ => Err(CalcError::new(0, "an expression is expected here")),
        }
    }

    /// Evaluates what a line would give without running it, for a preview
    /// while the line is typed. The session stays as it is. An expression
    /// and the right side of an assignment give their value, a comparison
    /// its difference. `None` for a line that has nothing to show before it
    /// is run, a definition or a removal, and for a line that needs more
    /// than `budget` evaluations: a failure met with the budget spent is
    /// taken for the budget. An assignment to a name the language has taken
    /// is refused as running the line would refuse it; whether a view owns
    /// the name is for the caller to say.
    pub fn preview(&self, source: &str, tables: &dyn Tables, budget: u32) -> Option<Result<Answer, CalcError>> {
        let statement = match self.parse(source) {
            Ok(statement) => statement,
            Err(error) => return Some(Err(error)),
        };
        let machine = Machine::new(self, budget);
        machine.enter();
        let result = match &statement {
            Statement::Assign { at, name, .. } if syntax::reserved(name) => {
                Err(CalcError::new(*at, format!("{} is built in and cannot be redefined", name)))
            }
            Statement::Evaluate(node) | Statement::Assign { expr: node, .. } => {
                machine.shaped(node, tables).map(Answer::Value)
            }
            Statement::Compare { at, left, right } => machine.eval(left, tables).and_then(|value| {
                let reference = machine.eval(right, tables)?;
                value.difference(reference).map(Answer::Difference).map_err(|message| CalcError::new(*at, message))
            }),
            Statement::Define { .. } | Statement::Clear { .. } => return None,
        };
        match result {
            Err(_) if machine.budget.get() == 0 => None,
            other => Some(other),
        }
    }

    /// Parses a plain expression and tells which of `names` it reads from
    /// its surroundings: bit k of the result is set when `names[k]` occurs
    /// outside every form that binds it. At most thirty two names are
    /// looked for. Nothing is evaluated.
    pub fn reads(&self, source: &str, names: &[&str]) -> Result<u32, CalcError> {
        let node = match self.parse(source)? {
            Statement::Evaluate(node) => node,
            _ => return Err(CalcError::new(0, "an expression is expected here")),
        };
        let mut mask = 0u32;
        syntax::free_names(&node, &mut |name| {
            if let Some(k) = names.iter().position(|known| *known == name) {
                mask |= 1u32 << k;
            }
        });
        Ok(mask)
    }

    /// Names a plain expression reads from its surroundings that mean
    /// nothing there: no variable, constant or unit of the session and none
    /// of `locals`. Each is listed once, in the order it is met. A line that
    /// is no plain expression lists none. The name of an indexed data set is
    /// listed as well, because the session does not own data sets.
    pub fn unknown_names(&self, source: &str, locals: &[&str]) -> Vec<String> {
        let Ok(Statement::Evaluate(node)) = self.parse(source) else { return Vec::new() };
        let mut names: Vec<String> = Vec::new();
        syntax::free_names(&node, &mut |name| {
            let known = locals.contains(&name) || self.lookup(name).is_some();
            if !known && names.iter().all(|listed| listed != name) {
                names.push(name.to_string());
            }
        });
        names
    }

    /// Fingerprint of everything the value of a plain expression depends on
    /// besides the names in `locals`: its text, the unit of angles, the
    /// value of every session variable it reads and the definition of every
    /// function it calls, through the bodies of those functions. Equal
    /// fingerprints mean the expression evaluates alike at every value of
    /// the locals, up to a collision of the 64 bit hash.
    ///
    /// Data sets are not the session's to see. An expression that reads a
    /// cell or a column, and a line that is no plain expression, mix
    /// `volatile` in: the caller passes a number that changes whenever
    /// anything may have changed.
    pub fn signature(&self, source: &str, locals: &[&str], volatile: u64) -> u64 {
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        (self.angles == Angles::Degrees).hash(&mut hasher);
        let Ok(Statement::Evaluate(node)) = self.parse(source) else {
            volatile.hash(&mut hasher);
            return hasher.finish();
        };
        let mut bound: Vec<&str> = locals.to_vec();
        let mut visited: Vec<&str> = Vec::new();
        if self.fingerprint(&node, &mut bound, &mut visited, &mut hasher) {
            volatile.hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Fingerprint of everything the preview of a line depends on: its
    /// text, the unit of angles and what the expressions it evaluates read
    /// from the session, as `signature` gathers it. An expression, the
    /// right side of an assignment and both sides of a comparison are gone
    /// through. A line that reads a data set, a line that does not parse
    /// and a line `preview` shows nothing for mix `volatile` in.
    ///
    /// The values of the variables the line reads are hashed, a list item
    /// by item, so the cost grows with the lists it names.
    pub fn preview_signature(&self, source: &str, volatile: u64) -> u64 {
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        (self.angles == Angles::Degrees).hash(&mut hasher);
        let statement = self.parse(source);
        let sides: [Option<&Node>; 2] = match &statement {
            Ok(Statement::Evaluate(node)) | Ok(Statement::Assign { expr: node, .. }) => [Some(node), None],
            Ok(Statement::Compare { left, right, .. }) => [Some(left), Some(right)],
            _ => [None, None],
        };
        let (mut bound, mut visited) = (Vec::new(), Vec::new());
        // Nothing to go through is treated like a data set: the caller
        // decides when to look again.
        let mut unseen = sides[0].is_none();
        for side in sides.into_iter().flatten() {
            unseen |= self.fingerprint(side, &mut bound, &mut visited, &mut hasher);
        }
        if unseen {
            volatile.hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Feeds what a tree reads from the session into a hasher and tells
    /// whether it reads a data set. `bound` holds the names in scope that
    /// are no session names, and `visited` the functions whose bodies have
    /// been gone through.
    fn fingerprint<'a>(
        &'a self,
        node: &'a Node,
        bound: &mut Vec<&'a str>,
        visited: &mut Vec<&'a str>,
        hasher: &mut DefaultHasher,
    ) -> bool {
        let mut tables = false;
        match &node.expr {
            Expr::Number(_) | Expr::Local(_) | Expr::Fixed(_) => {}
            Expr::Name(name) => {
                if !bound.contains(&name.as_str()) {
                    name.hash(hasher);
                    // A name that is no variable is a constant, a unit or
                    // unknown; which of them changes only with the text.
                    match self.variables.iter().find(|(known, _)| known == name) {
                        Some((_, held)) => hash_quantity(held, hasher),
                        None => u8::MAX.hash(hasher),
                    }
                }
            }
            Expr::Negate(inner) | Expr::Not(inner) => tables |= self.fingerprint(inner, bound, visited, hasher),
            Expr::Binary(_, left, right)
            | Expr::And(left, right)
            | Expr::Or(left, right)
            | Expr::Element(left, right) => {
                tables |= self.fingerprint(left, bound, visited, hasher);
                tables |= self.fingerprint(right, bound, visited, hasher);
            }
            Expr::Index(name, args) => {
                // A variable that holds a list or a point is indexed; every
                // other name is that of a data set.
                if !bound.contains(&name.as_str()) {
                    match self.variables.iter().find(|(known, _)| known == name) {
                        Some((_, held)) if !matches!(held, Quantity::Scalar(_)) => hash_quantity(held, hasher),
                        _ => tables = true,
                    }
                }
                for arg in args {
                    tables |= self.fingerprint(arg, bound, visited, hasher);
                }
            }
            Expr::Call(_, args) | Expr::If(args) | Expr::List(args) | Expr::Point(args) | Expr::Whole(_, args) => {
                for arg in args {
                    tables |= self.fingerprint(arg, bound, visited, hasher);
                }
            }
            Expr::Relation(operands, _) => {
                for operand in operands {
                    tables |= self.fingerprint(operand, bound, visited, hasher);
                }
            }
            Expr::Column(_, index) => {
                self.fingerprint(index, bound, visited, hasher);
                tables = true;
            }
            Expr::Integral(_, variable, args) | Expr::Bind(_, variable, args) => {
                // The limits are read outside the form; the body alone
                // sees the variable.
                for arg in &args[1..] {
                    tables |= self.fingerprint(arg, bound, visited, hasher);
                }
                bound.push(variable.as_str());
                tables |= self.fingerprint(&args[0], bound, visited, hasher);
                bound.pop();
            }
            Expr::Apply(name, args) => {
                for arg in args {
                    tables |= self.fingerprint(arg, bound, visited, hasher);
                }
                let called = self.functions.iter().find(|function| function.name == *name);
                if let Some(function) = called.filter(|function| !visited.contains(&function.name.as_str())) {
                    visited.push(function.name.as_str());
                    function.source.hash(hasher);
                    // Scope is lexical: the body sees its parameters and
                    // the session.
                    let mut inner: Vec<&'a str> = function.params.iter().map(|param| &**param).collect();
                    tables |= self.fingerprint(&function.body, &mut inner, visited, hasher);
                }
            }
        }
        tables
    }

    /// Prepares a plain expression for evaluation at many points with the
    /// named local variables.
    ///
    /// The sampler is granted the budget of one line for all its samples
    /// together; see `Sampler` for how it is shared among them.
    pub fn sampler<'a>(
        &'a self,
        source: &str,
        variables: &[&str],
        tables: &'a dyn Tables,
    ) -> Result<Sampler<'a>, CalcError> {
        self.sampler_within(source, variables, tables, Limits::LINE)
    }

    /// Prepares a sampler as `sampler` does, with the budget of `limits`
    /// for all its samples together. Once their flag is set every sample
    /// fails.
    pub fn sampler_within<'a>(
        &'a self,
        source: &str,
        variables: &[&str],
        tables: &'a dyn Tables,
        limits: Limits<'a>,
    ) -> Result<Sampler<'a>, CalcError> {
        let node = match self.parse(source)? {
            Statement::Evaluate(node) => node,
            _ => return Err(CalcError::new(0, "an expression is expected here")),
        };
        // The budget of the machine is granted sample by sample.
        // The session is borrowed for as long as the sampler lives, so what
        // a name means in it is settled once.
        let mut node = node;
        let mut scope: Vec<String> = variables.iter().map(|name| name.to_string()).collect();
        syntax::resolve(&mut node, &mut scope, &|name: &str| self.lookup(name));
        let machine = Machine::limited(self, 0, limits.halt);
        machine.bound.borrow_mut().extend(variables.iter().map(|name| (Arc::from(*name), Quantity::number(0.0))));
        // The bodies of called functions become parts of the program, and
        // the names in them are settled here, where the session is borrowed.
        let bodies = |name: &str| {
            let found = self.functions.iter().find(|function| function.name == name);
            found.map(|function| (function.params.len(), &function.body))
        };
        let degrees = self.angles == Angles::Degrees;
        let compiled = |part: &Node| {
            program::compile(part, variables.len(), degrees, &|name: &str| self.lookup(name), &bodies)
        };
        let program = compiled(&node);
        // A point is no number; its coordinates may each be a program.
        let point = match &node.expr {
            Expr::Point(parts) => parts.iter().map(|part| compiled(part)).collect::<Option<Vec<Program>>>(),
            _ => None,
        };
        let (locals, stack) = (RefCell::new(vec![0.0; variables.len()]), RefCell::new(Vec::new()));
        let spending = Cell::new(Spending::granted(limits.budget));
        let cap = limits.budget / SAMPLE_SHARE;
        Ok(Sampler { machine, tables, node, program, point, locals, stack, spending, cap })
    }

    /// Evaluates a tree with the budget of a line, on a machine of its own,
    /// and adds what the machine measured to the account of the line: the
    /// worst cancellation and the integrand evaluations.
    fn evaluate(&mut self, node: &Node, tables: &dyn Tables) -> Result<Quantity, CalcError> {
        let machine = Machine::new(self, BUDGET);
        machine.enter();
        let result = machine.shaped(node, tables);
        let (lost, evaluations) = (machine.lost.get(), machine.evaluations.get());
        self.lost = self.lost.max(lost);
        self.evaluations = self.evaluations.saturating_add(evaluations);
        result
    }

    fn store(&mut self, name: &str, value: Quantity) {
        match self.variables.iter_mut().find(|(known, _)| known.as_str() == name) {
            Some(slot) => slot.1 = value,
            None => self.variables.push((name.to_string(), value)),
        }
    }

    /// What a name means in the session: a variable first, a built in
    /// constant second and a unit last.
    fn lookup(&self, name: &str) -> Option<Quantity> {
        if let Some((_, value)) = self.variables.iter().find(|(known, _)| known.as_str() == name) {
            return Some(value.clone());
        }
        builtin::constant(name).or_else(|| {
            unit::lookup(name).map(|(scale, dim)| {
                let scale = match (self.angles, name) {
                    (Angles::Degrees, "deg") => 1.0,
                    (Angles::Degrees, "rad") => 180.0 / PI,
                    _ => scale,
                };
                Value::new(Complex::real(scale), dim)
            })
        })
        .map(Quantity::Scalar)
    }

    fn is_function(&self, name: &str) -> bool {
        self.functions.iter().any(|function| function.name == name)
    }

    /// Parses a line with the functions of the session as its context.
    fn parse(&self, source: &str) -> Result<Statement, CalcError> {
        let arity = |name: &str| {
            self.functions.iter().find(|function| function.name == name).map(|function| function.params.len())
        };
        syntax::parse_with(source, &arity)
    }

    /// Replaces or removes the function `name` and parses every other
    /// definition again against the new set of functions. Nothing changes
    /// when one of them no longer parses; the message names it.
    fn redefine(&mut self, name: &str, replacement: Option<UserFunction>) -> Result<(), String> {
        let bodies = {
            let kept: Vec<&UserFunction> =
                self.functions.iter().filter(|function| function.name != name).collect();
            let mut heads: Vec<(&str, usize)> =
                kept.iter().map(|function| (function.name.as_str(), function.params.len())).collect();
            if let Some(function) = &replacement {
                heads.push((function.name.as_str(), function.params.len()));
            }
            let arity = |wanted: &str| {
                heads.iter().find(|(known, _)| *known == wanted).map(|(_, arity)| *arity)
            };

            let mut bodies = Vec::with_capacity(kept.len());
            for function in &kept {
                match syntax::parse_with(&function.source, &arity) {
                    Ok(Statement::Define { body, params, .. }) => bodies.push(settled(body, params)),
                    Ok(_) => return Err(format!("this would break {}", function.head)),
                    Err(error) => {
                        return Err(format!("this would break {}: {}", function.head, error.message))
                    }
                }
            }
            bodies
        };

        let slot = self.functions.iter().position(|function| function.name == name);
        if let Some(index) = slot {
            self.functions.remove(index);
        }
        for (function, body) in self.functions.iter_mut().zip(bodies) {
            function.body = body;
        }
        if let Some(function) = replacement {
            // A redefined function keeps its place in the list.
            let index = slot.unwrap_or(self.functions.len());
            self.functions.insert(index, function);
        }
        Ok(())
    }

}

impl<'s> Machine<'s> {
    /// Machine with an empty stack that may spend `budget` evaluations.
    fn new(session: &'s Session, budget: u32) -> Machine<'s> {
        Machine::limited(session, budget, None)
    }

    /// Machine as `new` makes it, called off once the flag `halt` is set.
    fn limited(session: &'s Session, budget: u32, halt: Option<&'s AtomicBool>) -> Machine<'s> {
        Machine {
            session,
            halt,
            budget: Cell::new(budget),
            evaluations: Cell::new(0),
            lost: Cell::new(0.0),
            bound: RefCell::new(Vec::new()),
            scope: Cell::new(0),
            stack_base: Cell::new(0),
            attributed: Cell::new(false),
        }
    }

    /// What a name means where it is evaluated: a bound variable in scope,
    /// or what the session makes of it.
    fn resolve(&self, name: &str) -> Option<Quantity> {
        // Only the part of the stack that belongs to the body being
        // evaluated is in scope.
        let bound = self.bound.borrow();
        let local = bound[self.scope.get()..].iter().rev().find(|(known, _)| &**known == name);
        match local {
            Some((_, value)) => Some(value.clone()),
            None => self.session.lookup(name),
        }
    }

    /// Marks the start of an evaluation: the depth of the machine stack is
    /// measured from here, and no error has been named after a function yet.
    fn enter(&self) {
        let marker = 0u8;
        self.stack_base.set(std::ptr::addr_of!(marker) as usize);
        self.attributed.set(false);
    }

    /// The body of a form as a program whose one input is the variable of
    /// the form, which stands at `slot` of the bound variables and carries
    /// the unit `dim`. Every other variable in scope is a fixed number of
    /// the program, which therefore holds for one evaluation of the form
    /// and no longer. `None` when the body is not plain.
    fn body_program(&self, body: &Node, slot: usize, dim: Dimension) -> Option<Program> {
        let from = self.scope.get();
        let scope: Vec<(Arc<str>, Place)> = self.bound.borrow()[from..]
            .iter()
            .enumerate()
            .map(|(k, (name, held))| {
                let place = match held {
                    _ if from + k == slot => Place::Variable(0, dim),
                    Quantity::Scalar(value) if value.unc == 0.0 => Place::Fixed(value.z, value.dim),
                    _ => Place::Opaque,
                };
                (Arc::clone(name), place)
            })
            .collect();
        let session = self.session;
        let bodies = |name: &str| {
            let found = session.functions.iter().find(|function| function.name == name);
            found.map(|function| (function.params.len(), &function.body))
        };
        let degrees = session.angles == Angles::Degrees;
        program::compile_in(body, scope, degrees, &|name: &str| session.lookup(name), &bodies)
    }

    /// Value of a body program at a value of its variable. `None` without a
    /// program and where the program gives up; the budget is then as it
    /// was, and the tree is to be asked. What a run spent on the terms of
    /// its sums leaves the budget of the machine.
    fn run_body(&self, program: Option<&Program>, x: f64, stack: &mut Vec<Complex>) -> Option<Value> {
        let program = program?;
        let mut budget = self.budget.get();
        let z = program.run(&[x], stack, &mut budget)?;
        self.budget.set(budget);
        Some(Value::new(z, program.dimension()))
    }

    /// Fails when the flag of the machine is set. The failure is reported
    /// at the offset `at`.
    fn halted(&self, at: usize) -> Result<(), CalcError> {
        match self.halt {
            Some(flag) if flag.load(atomic::Ordering::Relaxed) => Err(CalcError::new(at, CALLED_OFF)),
            _ => Ok(()),
        }
    }

    /// Takes one evaluation out of the budget of the line.
    fn spend(&self, at: usize) -> Result<(), CalcError> {
        self.halted(at)?;
        match self.budget.get() {
            0 => Err(CalcError::new(at, "the line needs more evaluations than are allowed")),
            left => {
                self.budget.set(left - 1);
                Ok(())
            }
        }
    }

    /// Evaluates an integral. `args` holds the integrand and then the limits.
    ///
    /// The limits are real and share one dimension, which the variable takes.
    /// The result has the dimension of the integrand times that of the
    /// variable and carries the error estimate of the method as its
    /// uncertainty. Uncertainties of the limits and of integrand values do
    /// not enter, and cancellation inside the integrand is not reported.
    fn integral(
        &self,
        kind: Quadrature,
        variable: &str,
        args: &[Node],
        tables: &dyn Tables,
        at: usize,
    ) -> Result<Value, CalcError> {
        let mut limits = [0.0f64; 3];
        let mut dim: Option<Dimension> = None;
        for (slot, arg) in limits.iter_mut().zip(&args[1..]) {
            let limit = self.eval(arg, tables)?;
            if limit.z.im != 0.0 {
                return Err(CalcError::new(arg.at, "a limit of integration must be real"));
            }
            if *dim.get_or_insert(limit.dim) != limit.dim {
                return Err(CalcError::new(arg.at, "the limits of integration differ in unit"));
            }
            *slot = limit.z.re;
        }
        let dim = dim.unwrap_or(Dimension::NONE);
        let [a, b, c] = limits;
        if kind == Quadrature::Principal && !(a < c && c < b) {
            return Err(CalcError::new(at, "the singular point must lie strictly between the limits"));
        }

        // The variable occupies one slot of the stack for the whole integral.
        // An inner integral pushes above it and is gone again before the next
        // point of this one is set.
        let body = &args[0];
        let depth = self.bound.borrow().len();
        self.bound.borrow_mut().push((Arc::from(variable), Quantity::number(0.0)));
        let lost = self.lost.get();
        let mut body_dim: Option<Dimension> = None;
        let program = self.body_program(body, depth, dim);
        let mut stack = Vec::new();
        let mut integrand = |x: f64| -> Result<Complex, CalcError> {
            self.spend(at)?;
            // Set for the tree, which is asked where the program gives up.
            self.bound.borrow_mut()[depth].1 = Quantity::Scalar(Value::new(Complex::real(x), dim));
            let value = match self.run_body(program.as_ref(), x, &mut stack) {
                Some(value) => value,
                None => self.eval(body, tables)?,
            };
            if *body_dim.get_or_insert(value.dim) != value.dim {
                return Err(CalcError::new(body.at, "the integrand changes its unit along the interval"));
            }
            Ok(value.z)
        };
        let estimate = match kind {
            Quadrature::Regular => integrate::adaptive(&mut integrand, a, b),
            Quadrature::Ends => integrate::double_exponential(&mut integrand, a, b),
            Quadrature::Principal => integrate::principal(&mut integrand, a, b, c),
        };
        // Restored on the failing path as well, before the error leaves.
        self.bound.borrow_mut().truncate(depth);
        self.lost.set(lost);
        let estimate = estimate?;
        self.evaluations.set(self.evaluations.get().saturating_add(estimate.evaluations));

        let dim = body_dim
            .unwrap_or(Dimension::NONE)
            .times(dim)
            .ok_or_else(|| CalcError::new(at, "a dimension exponent leaves the supported range"))?;
        if !estimate.value.is_finite() || !estimate.error.is_finite() {
            return Err(CalcError::new(at, "the integral is not finite"));
        }
        Ok(Value { z: estimate.value, unc: estimate.error, dim })
    }

    /// Evaluates a tree that has to give a number.
    fn eval(&self, node: &Node, tables: &dyn Tables) -> Result<Value, CalcError> {
        scalar(self.shaped(node, tables)?, node.at)
    }

    /// Evaluates a tree to a number, a point or a list. A call of a function
    /// of the session continues in its body, so the depth of the recursion is
    /// not bounded by the line; it is bounded by the measured depth of the
    /// machine stack.
    fn shaped(&self, node: &Node, tables: &dyn Tables) -> Result<Quantity, CalcError> {
        let marker = 0u8;
        let here = std::ptr::addr_of!(marker) as usize;
        if self.stack_base.get().abs_diff(here) > STACK_LIMIT {
            return Err(CalcError::new(node.at, "the expression recurses too deeply"));
        }
        let fail = |message: String| CalcError::new(node.at, message);
        match &node.expr {
            Expr::Number(value) => Ok(Quantity::number(*value)),
            Expr::Local(slot) => {
                let at = self.scope.get() + *slot as usize;
                let found = self.bound.borrow().get(at).map(|(_, value)| value.clone());
                found.ok_or_else(|| fail("a bound variable has no place on the stack".to_string()))
            }
            Expr::Fixed(value) => Ok(value.clone()),
            Expr::Name(name) => {
                self.resolve(name).ok_or_else(|| fail(format!("unknown name '{}'", name)))
            }
            Expr::Negate(inner) => match self.shaped(inner, tables)? {
                Quantity::Scalar(value) => Ok(Quantity::Scalar(value.neg())),
                other => other.map(|item| Ok(item.neg())).map_err(fail),
            },
            Expr::Binary(op, left, right) => {
                let (a, b) = (self.shaped(left, tables)?, self.shaped(right, tables)?);
                if let (Quantity::Scalar(a), Quantity::Scalar(b)) = (&a, &b) {
                    return self.binary(*op, *a, *b).map(Quantity::Scalar).map_err(fail);
                }
                self.charge(node.at, a.count().max(b.count()))?;
                shape::zip(&a, &b, |x, y| binary_item(*op, x, y)).map_err(fail)
            }
            Expr::Call(function, args) => self.call(*function, args, tables, node.at),
            Expr::Index(name, args) => self.indexed(name, args, tables, node.at),
            Expr::Element(base, index) => {
                let held = self.shaped(base, tables)?;
                held.element(self.position(index, tables)?).map_err(fail)
            }
            Expr::List(nodes) => self.list(nodes, tables),
            Expr::Point(nodes) => self.point(nodes, tables, node.at),
            Expr::Column(set, index) => {
                let column = self.position(index, tables)?;
                let values = tables.column(set, column).map_err(fail)?;
                // The list is charged like one a range makes.
                self.charge(node.at, values.len())?;
                Ok(Quantity::List(values.into_iter().map(Item::Scalar).collect()))
            }
            Expr::Whole(operation, args) => self.operation(*operation, args, tables, node.at),
            Expr::Integral(kind, variable, args) => {
                self.integral(*kind, variable, args, tables, node.at).map(Quantity::Scalar)
            }
            Expr::Bind(Operator::Sequence, variable, args) => self.sequence(variable, args, tables, node.at),
            Expr::Bind(kind, variable, args) => {
                let value = match kind {
                    Operator::Sum | Operator::Product => self.series(*kind, variable, args, tables, node.at),
                    Operator::Derivative => self.derivative(variable, args, tables, node.at),
                    _ => self.search(*kind, variable, args, tables, node.at),
                };
                value.map(Quantity::Scalar)
            }
            Expr::Apply(name, args) => self.apply(name, args, tables, node.at),
            Expr::Relation(operands, links) => self.relation(operands, links, tables).map(Quantity::Scalar),
            Expr::And(left, right) => {
                Ok(truth_value(self.truth(left, tables)? && self.truth(right, tables)?).into())
            }
            Expr::Or(left, right) => {
                Ok(truth_value(self.truth(left, tables)? || self.truth(right, tables)?).into())
            }
            Expr::Not(inner) => Ok(truth_value(!self.truth(inner, tables)?).into()),
            Expr::If(args) => {
                let chosen = if self.truth(&args[0], tables)? { &args[1] } else { &args[2] };
                self.shaped(chosen, tables)
            }
        }
    }

    /// Evaluates a condition: a real, dimensionless number, true unless zero.
    fn truth(&self, node: &Node, tables: &dyn Tables) -> Result<bool, CalcError> {
        self.eval(node, tables)?.truth().map_err(|message| CalcError::new(node.at, message))
    }

    /// Evaluates a chain of comparisons. Operands are evaluated left to
    /// right, each once, and the chain ends at the first link that fails.
    fn relation(
        &self,
        operands: &[Node],
        links: &[(Relation, usize)],
        tables: &dyn Tables,
    ) -> Result<Value, CalcError> {
        let mut left = self.eval(&operands[0], tables)?;
        for ((relation, at), operand) in links.iter().zip(&operands[1..]) {
            let right = self.eval(operand, tables)?;
            let fail = |message: String| CalcError::new(*at, message);
            let holds = match relation {
                Relation::Equal => left.equals(right).map_err(fail)?,
                Relation::NotEqual => !left.equals(right).map_err(fail)?,
                ordered => {
                    let order = left.order(right).map_err(fail)?;
                    match ordered {
                        Relation::Less => order == Ordering::Less,
                        Relation::LessEqual => order != Ordering::Greater,
                        Relation::Greater => order == Ordering::Greater,
                        _ => order != Ordering::Less,
                    }
                }
            };
            if !holds {
                return Ok(truth_value(false));
            }
            left = right;
        }
        Ok(truth_value(true))
    }

    /// Calls a built in function. A list among the arguments gives a list:
    /// the function goes through it item by item, with a number beside it
    /// repeated. `min` and `max` of a single list reduce it.
    fn call(
        &self,
        function: Function,
        args: &[Node],
        tables: &dyn Tables,
        at: usize,
    ) -> Result<Quantity, CalcError> {
        let fail = |message: String| CalcError::new(at, message);
        let first = self.shaped(&args[0], tables)?;
        let Some(arg) = args.get(1) else {
            return match first {
                list if function.folds() => self.reduce(function, &list, at),
                Quantity::Scalar(a) => self.builtin(function, &[a]).map(Quantity::Scalar).map_err(fail),
                other => {
                    self.charge(at, other.count())?;
                    other.map(|item| self.builtin_item(function, item, None)).map_err(fail)
                }
            };
        };
        let second = self.shaped(arg, tables)?;
        if let (Quantity::Scalar(a), Quantity::Scalar(b)) = (&first, &second) {
            return self.builtin(function, &[*a, *b]).map(Quantity::Scalar).map_err(fail);
        }
        self.charge(at, first.count().max(second.count()))?;
        shape::zip(&first, &second, |a, b| self.builtin_item(function, a, Some(b))).map_err(fail)
    }

    /// Smallest or largest item of a list of real numbers of one unit.
    fn reduce(&self, function: Function, list: &Quantity, at: usize) -> Result<Quantity, CalcError> {
        let fail = |message: String| CalcError::new(at, message);
        let Quantity::List(items) = list else {
            return Err(fail(format!("{} of a single argument takes a list", function.name())));
        };
        self.charge(at, items.len())?;
        let mut best: Option<Value> = None;
        for item in items.iter() {
            let Item::Scalar(value) = *item else {
                return Err(fail(format!("{} takes numbers, not points", function.name())));
            };
            // The first item is compared with itself, which checks it like
            // every later one.
            best = Some(function.apply(&[best.unwrap_or(value), value]).map_err(fail)?);
        }
        best.map(Quantity::Scalar).ok_or_else(|| fail(format!("{} of an empty list", function.name())))
    }

    /// Applies a built in function to numbers. In degree mode an angle
    /// argument is taken in degrees and an angle result is given in degrees.
    fn builtin(&self, function: Function, args: &[Value]) -> Result<Value, String> {
        function.apply_in(args, self.session.angles == Angles::Degrees)
    }

    /// Applies a built in function to items. The modulus of a point is its
    /// length; no other function takes a point.
    fn builtin_item(&self, function: Function, a: Item, b: Option<Item>) -> Result<Item, String> {
        match (a, b) {
            (Item::Scalar(a), None) => self.builtin(function, &[a]).map(Item::Scalar),
            (Item::Scalar(a), Some(Item::Scalar(b))) => self.builtin(function, &[a, b]).map(Item::Scalar),
            (Item::Point(point), None) if function == Function::Abs => point.norm().map(Item::Scalar),
            _ => Err(format!("{} takes numbers, not points", function.name())),
        }
    }

    /// Calls a function of the session. Arguments are evaluated in the scope
    /// of the caller; the body sees its parameters and the session. An
    /// argument and the result may each be a number, a point or a list.
    ///
    /// A failure inside the body is reported at the call, because a position
    /// in the body means nothing in the line being run. Its message names the
    /// innermost function it arose in.
    fn apply(
        &self,
        name: &str,
        args: &[Node],
        tables: &dyn Tables,
        at: usize,
    ) -> Result<Quantity, CalcError> {
        let function = self
            .session
            .functions
            .iter()
            .find(|function| function.name == name)
            .ok_or_else(|| CalcError::new(at, format!("{} is not a function", name)))?;
        self.spend(at)?;
        let mut values: [Quantity; MAX_PARAMS] = std::array::from_fn(|_| Quantity::number(0.0));
        for (slot, arg) in values.iter_mut().zip(args) {
            *slot = self.shaped(arg, tables)?;
        }

        let (depth, scope) = (self.bound.borrow().len(), self.scope.get());
        {
            let mut bound = self.bound.borrow_mut();
            for (param, value) in function.params.iter().zip(values) {
                bound.push((Arc::clone(param), value));
            }
        }
        self.scope.set(depth);
        let result = self.shaped(&function.body, tables);
        // Restored on the failing path as well, before the error leaves.
        self.scope.set(scope);
        self.bound.borrow_mut().truncate(depth);

        result.map_err(|error| {
            let innermost = !self.attributed.replace(true);
            let message = if innermost { format!("in {}: {}", name, error.message) } else { error.message };
            CalcError::new(at, message)
        })
    }

    /// Takes `count` evaluations out of the budget of the line at once, for
    /// an operation that goes through that many items.
    fn charge(&self, at: usize, count: usize) -> Result<(), CalcError> {
        self.halted(at)?;
        let left = self.budget.get() as usize;
        if count > left {
            self.budget.set(0);
            return Err(CalcError::new(at, "the line needs more evaluations than are allowed"));
        }
        self.budget.set((left - count) as u32);
        Ok(())
    }

    /// Applies a binary operator to two numbers. An addition or a
    /// subtraction reports the digits it lost to cancellation.
    fn binary(&self, op: BinaryOp, a: Value, b: Value) -> Result<Value, String> {
        let result = match op {
            BinaryOp::Add => a.add(b),
            BinaryOp::Sub => a.sub(b),
            BinaryOp::Mul => a.mul(b),
            BinaryOp::Div => a.div(b),
            BinaryOp::Pow => a.pow(b),
            BinaryOp::Uncertain => a.uncertain(b),
        };
        if let (BinaryOp::Add | BinaryOp::Sub, Ok(sum)) = (op, &result) {
            let lost = lost_digits(a.z.abs().max(b.z.abs()), sum.z.abs());
            self.lost.set(self.lost.get().max(lost));
        }
        result
    }

    /// Evaluates an index: a whole number of at least one.
    fn position(&self, node: &Node, tables: &dyn Tables) -> Result<usize, CalcError> {
        whole_index(self.eval(node, tables)?).map_err(|message| CalcError::new(node.at, message))
    }

    /// Reads `name[...]`: an item of a variable that holds a list or a
    /// point, and a cell of a data set for every other name. A bad index is
    /// reported at the index, everything else at the name.
    fn indexed(
        &self,
        name: &str,
        args: &[Node],
        tables: &dyn Tables,
        at: usize,
    ) -> Result<Quantity, CalcError> {
        let fail = |message: String| CalcError::new(at, message);
        let mut indices: [Option<usize>; 2] = [None; 2];
        for (slot, arg) in indices.iter_mut().zip(args) {
            *slot = Some(self.position(arg, tables)?);
        }
        let Some(first) = indices[0] else {
            return Err(fail("an index is missing".to_string()));
        };
        match self.resolve(name) {
            Some(held) if !matches!(held, Quantity::Scalar(_)) => match indices[1] {
                None => held.element(first).map_err(fail),
                Some(_) => Err(fail(format!("{} holds {} and takes one index", name, held.kind()))),
            },
            _ => tables.cell(name, first, indices[1]).map(Quantity::Scalar).map_err(fail),
        }
    }

    /// Evaluates a tree that has to give one item of a list.
    fn item(&self, node: &Node, tables: &dyn Tables) -> Result<Item, CalcError> {
        match self.shaped(node, tables)? {
            Quantity::Scalar(value) => Ok(Item::Scalar(value)),
            Quantity::Point(point) => Ok(Item::Point(point)),
            Quantity::List(_) => Err(CalcError::new(node.at, "a list cannot hold another list")),
        }
    }

    /// Evaluates a list written out item by item.
    fn list(&self, nodes: &[Node], tables: &dyn Tables) -> Result<Quantity, CalcError> {
        let mut items = Vec::with_capacity(nodes.len());
        for node in nodes {
            items.push(self.item(node, tables)?);
        }
        Ok(Quantity::List(items.into()))
    }

    /// Evaluates the coordinates of a point. A list among them gives a list
    /// of points; see `shape::points`.
    fn point(&self, nodes: &[Node], tables: &dyn Tables, at: usize) -> Result<Quantity, CalcError> {
        let mut parts: [Quantity; 3] = std::array::from_fn(|_| Quantity::number(0.0));
        for (slot, node) in parts.iter_mut().zip(nodes) {
            *slot = self.shaped(node, tables)?;
        }
        let parts = &parts[..nodes.len().min(3)];
        self.charge(at, parts.iter().map(Quantity::count).max().unwrap_or(1))?;
        shape::points(parts).map_err(|message| CalcError::new(at, message))
    }

    /// Applies an operation on whole lists and points. The length of a list
    /// costs nothing; every other operation is charged for the items it goes
    /// through, and a range for the items it makes.
    fn operation(
        &self,
        operation: Operation,
        args: &[Node],
        tables: &dyn Tables,
        at: usize,
    ) -> Result<Quantity, CalcError> {
        let mut values: [Quantity; 3] = std::array::from_fn(|_| Quantity::number(0.0));
        for (slot, arg) in values.iter_mut().zip(args) {
            *slot = self.shaped(arg, tables)?;
        }
        let values = &values[..args.len().min(3)];
        if operation != Operation::Length {
            self.charge(at, values.iter().map(Quantity::count).max().unwrap_or(1))?;
        }
        let result = operation.apply(values).map_err(|message| CalcError::new(at, message))?;
        if operation == Operation::Range {
            self.charge(at, result.count())?;
        }
        Ok(result)
    }

    /// List of the values of the body while the variable runs over a span:
    /// from the first limit to the last in steps of one, or of the stated
    /// step. `args` holds the body, the limits and optionally the step. The
    /// body gives a number or a point for every value of the variable.
    fn sequence(
        &self,
        variable: &str,
        args: &[Node],
        tables: &dyn Tables,
        at: usize,
    ) -> Result<Quantity, CalcError> {
        let (first, last) = (self.eval(&args[1], tables)?, self.eval(&args[2], tables)?);
        let step = match args.get(3) {
            Some(arg) => Some(self.eval(arg, tables)?),
            None => None,
        };
        let span = shape::span(first, last, step).map_err(|message| CalcError::new(at, message))?;
        self.charge(at, span.count)?;
        let items = self.with_variable(variable, |slot| {
            let mut items = Vec::with_capacity(span.count);
            for k in 0..span.count {
                self.set_bound(slot, span.value(k));
                items.push(self.item(&args[0], tables)?);
            }
            Ok(items)
        })?;
        Ok(Quantity::List(items.into()))
    }

    /// Runs `body` with one more variable on the stack and removes it again,
    /// whether the body succeeds or not. The body is handed the slot of the
    /// variable. Cancellation inside the body is not reported.
    fn with_variable<T>(
        &self,
        variable: &str,
        body: impl FnOnce(usize) -> Result<T, CalcError>,
    ) -> Result<T, CalcError> {
        let slot = self.bound.borrow().len();
        self.bound.borrow_mut().push((Arc::from(variable), Quantity::number(0.0)));
        let lost = self.lost.get();
        let result = body(slot);
        self.lost.set(lost);
        self.bound.borrow_mut().truncate(slot);
        result
    }

    fn set_bound(&self, slot: usize, value: Value) {
        self.bound.borrow_mut()[slot].1 = Quantity::Scalar(value);
    }

    /// Evaluates an argument that has to be real, such as a limit, and
    /// returns it with its dimension. `what` opens the message.
    fn real(&self, node: &Node, tables: &dyn Tables, what: &str) -> Result<(f64, Dimension), CalcError> {
        let value = self.eval(node, tables)?;
        if value.z.im != 0.0 {
            return Err(CalcError::new(node.at, format!("{} must be real", what)));
        }
        Ok((value.z.re, value.dim))
    }

    /// Sum or product of the body over a whole index, from the first limit
    /// to the last, both included. A first limit above the last gives nought
    /// for a sum and one for a product. A sum reports the cancellation among
    /// its terms like an addition does.
    fn series(
        &self,
        kind: Operator,
        variable: &str,
        args: &[Node],
        tables: &dyn Tables,
        at: usize,
    ) -> Result<Value, CalcError> {
        let product = kind == Operator::Product;
        let mut limits = [0.0f64; 2];
        for (slot, arg) in limits.iter_mut().zip(&args[1..]) {
            let limit = self.eval(arg, tables)?;
            let x = limit.z.re;
            let whole = limit.dim.is_none() && limit.z.im == 0.0 && x == x.trunc() && x.abs() <= MAX_INDEX;
            if !whole {
                return Err(CalcError::new(arg.at, "a limit of the index must be a whole number"));
            }
            *slot = x;
        }
        let [first, last] = limits;
        if last - first >= MAX_TERMS {
            return Err(CalcError::new(at, "the index runs over more than a million values"));
        }

        let fail = |message: String| CalcError::new(at, message);
        let (total, largest) = self.with_variable(variable, |slot| {
            let (mut total, mut largest) = (None::<Value>, 0.0f64);
            let mut k = first;
            while k <= last {
                self.spend(at)?;
                self.set_bound(slot, Value::number(k));
                let term = self.eval(&args[0], tables)?;
                // The first term starts the total, so the terms may carry a
                // unit.
                let next = match total {
                    None => term,
                    Some(so_far) if product => so_far.mul(term).map_err(fail)?,
                    Some(so_far) => so_far.add(term).map_err(fail)?,
                };
                largest = largest.max(term.z.abs()).max(next.z.abs());
                total = Some(next);
                k += 1.0;
            }
            Ok((total, largest))
        })?;

        let Some(total) = total else {
            return Ok(Value::number(if product { 1.0 } else { 0.0 }));
        };
        if !product {
            let lost = lost_digits(largest, total.z.abs());
            self.lost.set(self.lost.get().max(lost));
        }
        Ok(total)
    }

    /// Derivative of the body with respect to the variable at a real point.
    /// `args` holds the body, the point and optionally the first step.
    ///
    /// The result has the dimension of the body over that of the point and
    /// carries the error estimate of the method as its uncertainty. Without
    /// a stated step the first one is a hundredth of the point, and a
    /// hundredth where a dimensionless point is nearer zero than one. A point
    /// of zero that carries a unit has no scale to take a step from.
    fn derivative(
        &self,
        variable: &str,
        args: &[Node],
        tables: &dyn Tables,
        at: usize,
    ) -> Result<Value, CalcError> {
        let (x, dim) = self.real(&args[1], tables, "the point of a derivative")?;
        let step = match args.get(2) {
            Some(arg) => {
                let (h, step_dim) = self.real(arg, tables, "the step of a derivative")?;
                if step_dim != dim || !(h > 0.0) {
                    return Err(CalcError::new(arg.at, "the step must be positive and in the unit of the point"));
                }
                h
            }
            None if dim.is_none() => 0.01 * x.abs().max(1.0),
            None if x != 0.0 => 0.01 * x.abs(),
            None => {
                return Err(CalcError::new(args[1].at, "state a step: the point is zero and carries a unit"))
            }
        };

        let mut body_dim: Option<Dimension> = None;
        let slope = self.with_variable(variable, |slot| {
            let mut function = |t: f64| -> Result<Complex, CalcError> {
                self.spend(at)?;
                self.set_bound(slot, Value::new(Complex::real(t), dim));
                let value = self.eval(&args[0], tables)?;
                if *body_dim.get_or_insert(value.dim) != value.dim {
                    return Err(CalcError::new(args[0].at, "the expression changes its unit near the point"));
                }
                Ok(value.z)
            };
            analysis::derivative(&mut function, x, step)
        })?;

        let dim = body_dim
            .unwrap_or(Dimension::NONE)
            .over(dim)
            .ok_or_else(|| CalcError::new(at, "a dimension exponent leaves the supported range"))?;
        if !slope.value.is_finite() || !slope.error.is_finite() {
            return Err(CalcError::new(at, "the derivative is not finite"));
        }
        Ok(Value { z: slope.value, unc: slope.error, dim })
    }

    /// Root of the body, or the place of its minimum or maximum, between two
    /// real limits of one dimension. The body has to be real on the interval.
    /// The result has the dimension of the limits and carries the error
    /// estimate of the method as its uncertainty; see `analysis` for what
    /// each search can miss.
    fn search(
        &self,
        kind: Operator,
        variable: &str,
        args: &[Node],
        tables: &dyn Tables,
        at: usize,
    ) -> Result<Value, CalcError> {
        let (a, dim) = self.real(&args[1], tables, "a limit of the interval")?;
        let (b, other) = self.real(&args[2], tables, "a limit of the interval")?;
        if other != dim {
            return Err(CalcError::new(args[2].at, "the limits of the interval differ in unit"));
        }
        if a == b {
            return Err(CalcError::new(at, "the interval is empty"));
        }

        // A maximum is the minimum of the negated body.
        let sign = if kind == Operator::Maximum { -1.0 } else { 1.0 };
        let found = self.with_variable(variable, |slot| {
            let program = self.body_program(&args[0], slot, dim);
            let mut stack = Vec::new();
            let mut function = |t: f64| -> Result<f64, CalcError> {
                self.spend(at)?;
                self.set_bound(slot, Value::new(Complex::real(t), dim));
                let value = match self.run_body(program.as_ref(), t, &mut stack) {
                    Some(value) => value,
                    None => self.eval(&args[0], tables)?,
                };
                if value.z.im != 0.0 {
                    let message = format!("{} needs an expression that is real on the interval", kind.name());
                    return Err(CalcError::new(args[0].at, message));
                }
                Ok(value.z.re * sign)
            };
            match kind {
                Operator::Root => analysis::root(&mut function, a, b)?
                    .ok_or_else(|| CalcError::new(at, "no change of sign was found on the interval")),
                _ => analysis::minimum(&mut function, a, b),
            }
        })?;
        if !found.at.is_finite() || !found.error.is_finite() {
            return Err(CalcError::new(at, "the search did not settle on a finite value"));
        }
        Ok(Value { z: Complex::real(found.at), unc: found.error, dim })
    }
}

/// The body of a function with its parameters, the variables of its forms
/// and the constants settled. Constants cannot be assigned, so their values
/// hold for as long as the body does.
fn settled(mut body: Node, params: Vec<String>) -> Node {
    let mut scope = params;
    syntax::resolve(&mut body, &mut scope, &|name: &str| builtin::constant(name).map(Quantity::Scalar));
    body
}

/// Feeds a number into a hasher, bit for bit.
fn hash_value(value: &Value, hasher: &mut DefaultHasher) {
    for part in [value.z.re, value.z.im, value.unc] {
        part.to_bits().hash(hasher);
    }
    value.dim.hash(hasher);
}

fn hash_point(point: &shape::Point, hasher: &mut DefaultHasher) {
    for coordinate in point.coordinates() {
        coordinate.to_bits().hash(hasher);
    }
    point.dim.hash(hasher);
}

/// Feeds a number, a point or a list into a hasher, with its kind.
fn hash_quantity(quantity: &Quantity, hasher: &mut DefaultHasher) {
    match quantity {
        Quantity::Scalar(value) => {
            0u8.hash(hasher);
            hash_value(value, hasher);
        }
        Quantity::Point(point) => {
            1u8.hash(hasher);
            hash_point(point, hasher);
        }
        Quantity::List(items) => {
            2u8.hash(hasher);
            items.len().hash(hasher);
            for item in items.iter() {
                match item {
                    Item::Scalar(value) => hash_value(value, hasher),
                    Item::Point(point) => hash_point(point, hasher),
                }
            }
        }
    }
}

/// The number a result has to be where neither a point nor a list is
/// accepted. The failure is reported at the offset `at`.
fn scalar(quantity: Quantity, at: usize) -> Result<Value, CalcError> {
    match quantity {
        Quantity::Scalar(value) => Ok(value),
        other => Err(CalcError::new(at, format!("a number is expected here, not {}", other.kind()))),
    }
}

/// One for true, nought for false.
fn truth_value(holds: bool) -> Value {
    Value::number(if holds { 1.0 } else { 0.0 })
}

/// Applies a binary operator to two items, of which at least one is a point
/// or comes out of a list.
fn binary_item(op: BinaryOp, a: Item, b: Item) -> Result<Item, String> {
    match op {
        BinaryOp::Add => a.add(b),
        BinaryOp::Sub => a.sub(b),
        BinaryOp::Mul => a.mul(b),
        BinaryOp::Div => a.div(b),
        BinaryOp::Pow => a.pow(b),
        BinaryOp::Uncertain => a.uncertain(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::dimension::Dimension;

    const OHM: Dimension = Dimension::of([2, 1, -3, -2, 0, 0, 0]);
    const METRE: Dimension = Dimension::of([1, 0, 0, 0, 0, 0, 0]);

    fn value(session: &mut Session, line: &str) -> Value {
        match session.run(line) {
            Ok(Answer::Value(Quantity::Scalar(value))) => value,
            other => panic!("'{}' gave {:?}", line, other),
        }
    }

    #[test]
    fn series_impedance_comes_out_in_ohms() {
        let mut session = Session::new();
        for line in ["R = 50 ohm", "L = 10 nH", "f = 100 MHz"] {
            session.run(line).unwrap();
        }
        let z = value(&mut session, "R + j 2 pi f L");
        assert_eq!(z.dim, OHM);
        assert!((z.z.re - 50.0).abs() < 1.0e-9);
        assert!((z.z.im - 2.0 * std::f64::consts::PI).abs() < 1.0e-9);
    }

    #[test]
    fn dimension_mismatches_are_errors_with_a_position() {
        let mut session = Session::new();
        let error = session.run("1 m + 1 s").unwrap_err();
        assert_eq!(error.at, 4);
        assert!(error.message.contains("cannot add"));
        assert!(session.run("exp(1 m)").is_err());
        assert!(session.run("1 m ~ 1 s").is_err());
    }

    #[test]
    fn units_and_rational_powers_evaluate() {
        let mut session = Session::new();
        let side = value(&mut session, "(4 m^2)^0.5");
        assert_eq!((side.z.re, side.dim), (2.0, METRE));
        let inverse = value(&mut session, "1/2 m");
        assert_eq!(inverse.z.re, 0.5);
        assert_eq!(inverse.dim, Dimension::NONE.over(METRE).unwrap());
        assert_eq!(value(&mut session, "sqrt(-4)").z, Complex::new(0.0, 2.0));
        assert!(session.run("(1 m)^0.3").is_err());
    }

    #[test]
    fn uncertainty_follows_the_value() {
        let mut session = Session::new();
        let r = value(&mut session, "50 +/- 0.5 ohm");
        assert_eq!((r.z.re, r.unc, r.dim), (50.0, 0.5, OHM));
        let doubled = value(&mut session, "ans * 2");
        assert_eq!((doubled.z.re, doubled.unc), (100.0, 1.0));
        assert!(session.run("50 ohm +/- 0.5").is_err());
    }

    #[test]
    fn comparison_reports_a_difference() {
        let mut session = Session::new();
        match session.run("1.01 ~ 1").unwrap() {
            Answer::Difference(d) => {
                assert!((d.percent - 1.0).abs() < 1.0e-9);
                assert_eq!(d.degrees, 0.0);
            }
            other => panic!("{:?}", other),
        }
    }

    #[test]
    fn integrals_evaluate_with_units_and_an_estimate() {
        let mut session = Session::new();
        let third = value(&mut session, "quad(x^2, x, 0, 1)");
        assert!((third.z.re - 1.0 / 3.0).abs() < 1.0e-12 && third.unc < 1.0e-9);
        assert!(session.evaluations() >= 15);

        let area = value(&mut session, "quad(x, x, 0 m, 2 m)");
        assert!((area.z.re - 2.0).abs() < 1.0e-12);
        assert_eq!(area.dim, Dimension::of([2, 0, 0, 0, 0, 0, 0]));

        let root = value(&mut session, "quad_ends(1/sqrt(x), x, 0, 1)");
        assert!((root.z.re - 2.0).abs() < 1.0e-8);
        let pv = value(&mut session, "quad_pv(1/x, x, -1, 2, 0)");
        assert!((pv.z.re - std::f64::consts::LN_2).abs() < 1.0e-10);
        let nested = value(&mut session, "quad(quad(x y, y, 0, 1), x, 0, 2)");
        assert!((nested.z.re - 1.0).abs() < 1.0e-10);
    }

    #[test]
    fn samplers_bind_named_variables() {
        let mut session = Session::new();
        session.run("a = 2").unwrap();
        {
            let sampler = session.sampler("a x + y", &["x", "y"], &NoTables).unwrap();
            assert_eq!(sampler.at(&[3.0, 1.0]).unwrap().z.re, 7.0);
            assert_eq!(sampler.at(&[0.0, -1.0]).unwrap().z.re, -1.0);
            assert!(session.sampler("1 / x", &["x"], &NoTables).unwrap().at(&[0.0]).is_err());
            // The outer sampler still reads its own variables.
            assert_eq!(sampler.at(&[1.0, 1.0]).unwrap().z.re, 3.0);
        }
        assert!(session.run("x").is_err());
        assert!(session.sampler("a = 1", &["x"], &NoTables).is_err());
    }

    #[test]
    fn samplers_share_a_budget_among_their_samples() {
        let session = Session::new();
        let sampler = session.sampler("sum(k x, k, 1, 1000)", &["x"], &NoTables).unwrap();
        assert_eq!(sampler.affordable(), usize::MAX);
        for _ in 0..10 {
            assert_eq!(sampler.at(&[1.0]).unwrap().z.re, 500_500.0);
        }
        // Ten samples of a thousand terms each, and half of the rest held back.
        assert_eq!(sampler.affordable(), (BUDGET - 10_000) as usize / 1000 / 2);

        // A sample that needs more than its share fails alone.
        let heavy = session.sampler("sum(k x, k, 1, if(x > 0, 100000, 10))", &["x"], &NoTables).unwrap();
        assert!(heavy.at(&[1.0]).is_err());
        assert_eq!(heavy.at(&[-1.0]).unwrap().z.re, -55.0);
        assert!(!heavy.spending().spent_out());

        // An expression without counted work is not bounded.
        let plain = session.sampler("sin(x)", &["x"], &NoTables).unwrap();
        assert!(plain.at(&[0.0]).is_ok());
        assert_eq!(plain.affordable(), usize::MAX);

        // An account carried to another sampler continues there.
        let next = session.sampler("sum(k x, k, 1, 1000)", &["x"], &NoTables).unwrap();
        assert_eq!(next.affordable(), usize::MAX);
        next.resume(sampler.spending());
        assert_eq!(next.affordable(), sampler.affordable());
    }

    #[test]
    fn samplers_keep_apart_and_a_session_is_read_from_several_threads() {
        let mut session = Session::new();
        for line in ["a = 2", "f(t) = a t"] {
            session.run(line).unwrap();
        }
        // Two samplers with a variable of one name are alive at once.
        let first = session.sampler("f(x)", &["x"], &NoTables).unwrap();
        let second = session.sampler("x + 1", &["x"], &NoTables).unwrap();
        assert_eq!(first.at(&[3.0]).unwrap().z.re, 6.0);
        assert_eq!(second.at(&[5.0]).unwrap().z.re, 6.0);
        // A missing value leaves the variable of that sampler as it was.
        assert_eq!(first.at(&[]).unwrap().z.re, 6.0);

        let shared = &session;
        let values: Vec<f64> = std::thread::scope(|scope| {
            let workers: Vec<_> = (1..=3)
                .map(|k| {
                    scope.spawn(move || {
                        let sampler = shared.sampler("f(x)", &["x"], &NoTables).unwrap();
                        sampler.at(&[k as f64]).unwrap().z.re
                    })
                })
                .collect();
            workers.into_iter().map(|worker| worker.join().unwrap()).collect()
        });
        assert_eq!(values, [2.0, 4.0, 6.0]);
    }

    #[test]
    fn plain_expressions_run_as_programs() {
        let mut session = Session::new();
        session.run("a = 2").unwrap();
        let fast = session.sampler("sin(a x) + x^2 / 3", &["x"], &NoTables).unwrap();
        assert!(fast.program.is_some());
        let got = fast.at(&[0.5]).unwrap();
        assert!((got.z.re - (1f64.sin() + 0.25 / 3.0)).abs() < 1.0e-15, "{:?}", got);
        assert!(got.unc == 0.0 && got.dim.is_none());
        // A missing value leaves the variable as it was.
        assert_eq!(fast.at(&[]).unwrap(), got);
        assert_eq!(fast.affordable(), usize::MAX);

        // Where the program gives up, the tree states the reason.
        let pole = session.sampler("1 / x", &["x"], &NoTables).unwrap();
        assert_eq!(pole.at(&[4.0]).unwrap().z.re, 0.25);
        let error = pole.at(&[0.0]).unwrap_err();
        assert!(error.message.contains("division by zero") && error.at == 2, "{:?}", error);
        assert_eq!(pole.at(&[4.0]).unwrap().z.re, 0.25);

        // Sums, conditions, units and functions of the session are programs
        // as well.
        session.run("g(t) = if(t > 0, t^2, 0) + a").unwrap();
        session.run("fact(n) = if(n <= 1, 1, n fact(n - 1))").unwrap();
        let wide = session.sampler("sum(g(k x), k, 1, 3) + abs(x m + 1 m) / m", &["x"], &NoTables).unwrap();
        assert!(wide.program.is_some());
        assert_eq!(wide.at(&[2.0]).unwrap().z.re, 4.0 + 16.0 + 36.0 + 6.0 + 3.0);
        let length = session.sampler("x m", &["x"], &NoTables).unwrap();
        assert!(length.program.is_some() && length.at(&[2.0]).unwrap().dim == METRE);

        // An integral stays with the tree, which runs its body as a program
        // and attaches the estimate of the method.
        let integral = session.sampler("quad(t x + g(t), t, 0, 1)", &["x"], &NoTables).unwrap();
        assert!(integral.program.is_none());
        let found = integral.at(&[3.0]).unwrap();
        assert!((found.z.re - (1.5 + 1.0 / 3.0 + 2.0)).abs() < 1.0e-12 && found.unc < 1.0e-9, "{:?}", found);

        // A function that calls itself is a routine of the program.
        let recursive = session.sampler("fact(x)", &["x"], &NoTables).unwrap();
        assert!(recursive.program.is_some() && recursive.at(&[4.0]).unwrap().z.re == 24.0);
        assert!(recursive.affordable() < usize::MAX);

        // A point written out runs as one program for every coordinate.
        let circle = session.sampler("(cos(x), sin(x) + a)", &["x"], &NoTables).unwrap();
        assert!(circle.point.is_some());
        match circle.shaped(&[0.0]) {
            Ok(Quantity::Point(point)) => assert_eq!(point.coordinates(), &[1.0, 2.0][..]),
            other => panic!("{:?}", other),
        }
        // Coordinates that differ in unit are for the tree to refuse.
        let mixed = session.sampler("(x, x m)", &["x"], &NoTables).unwrap();
        assert!(mixed.point.is_some() && mixed.shaped(&[1.0]).is_err());

        // The functions that make a unit of a number are told their unit.
        let level = session.sampler("dbm(x W)", &["x"], &NoTables).unwrap();
        assert!(level.program.is_some() && (level.at(&[1.0]).unwrap().z.re - 30.0).abs() < 1.0e-9);
        let length = session.sampler("wavelength(x MHz, 1)", &["x"], &NoTables).unwrap();
        assert!(length.program.is_some() && length.at(&[100.0]).unwrap().dim == METRE);
    }

    #[test]
    fn names_are_settled_before_evaluation() {
        let mut session = Session::new();
        session.run("a = 3").unwrap();
        session.run("g(x, y) = sum(k x, k, 1, 2) + y + a + 0 pi").unwrap();
        assert_eq!(value(&mut session, "g(2, 10)").z.re, 19.0);
        // A variable of the session is read when the body runs.
        session.run("a = 4").unwrap();
        assert_eq!(value(&mut session, "g(2, 10)").z.re, 20.0);
        // The variable of a form hides a parameter of its name inside the
        // form and nowhere else.
        session.run("h(k) = sum(k, k, 1, 3) + k").unwrap();
        assert_eq!(value(&mut session, "h(10)").z.re, 16.0);

        // A unit in a body stays a name, so a variable may hide it later.
        session.run("w(x) = x m").unwrap();
        assert_eq!(value(&mut session, "w(2)").dim, METRE);
        session.run("m = 5").unwrap();
        let hidden = value(&mut session, "w(2)");
        assert!(hidden.z.re == 10.0 && hidden.dim.is_none());

        // In a sampler the variable of a form stands above its own.
        let sampler = session.sampler("quad(t x, t, 0, 2) + a + g(x, 0)", &["x"], &NoTables).unwrap();
        assert!((sampler.at(&[3.0]).unwrap().z.re - (6.0 + 4.0 + 13.0)).abs() < 1.0e-9);
        assert!((sampler.at(&[1.0]).unwrap().z.re - (2.0 + 4.0 + 7.0)).abs() < 1.0e-9);
    }

    #[test]
    fn signatures_follow_what_an_expression_reads() {
        let mut session = Session::new();
        for line in ["a = 2", "b = 3", "g(t) = a t"] {
            session.run(line).unwrap();
        }
        let of = |session: &Session, source: &str| session.signature(source, &["x"], 0);
        let (direct, through, apart) = (of(&session, "a x"), of(&session, "g(x)"), of(&session, "b x"));
        session.run("a = 5").unwrap();
        assert_ne!(of(&session, "a x"), direct);
        assert_ne!(of(&session, "g(x)"), through);
        assert_eq!(of(&session, "b x"), apart);
        // A local hides a session variable of its name.
        session.run("x = 1").unwrap();
        assert_eq!(of(&session, "b x"), apart);
        assert_ne!(session.signature("b x", &[], 0), apart);

        // A data set and a line that does not parse follow the caller.
        assert_ne!(session.signature("col(d, 1)", &[], 1), session.signature("col(d, 1)", &[], 2));
        assert_ne!(session.signature("2 +", &[], 1), session.signature("2 +", &[], 2));
        assert_eq!(session.signature("b + 1", &[], 1), session.signature("b + 1", &[], 2));
        session.set_angles(Angles::Degrees);
        assert_ne!(of(&session, "b x"), apart);
    }

    #[test]
    fn evaluations_are_called_off_and_background_ones_may_spend_more() {
        let session = Session::new();
        let flag = AtomicBool::new(false);
        // A little over two million terms: more than a line may spend.
        let costly = "sum(sum(k, k, 1, 1000), n, 1, 2100)";
        assert!(session.quantity_of(costly, &NoTables).is_err());
        assert!(session.quantity_within(costly, &NoTables, Limits::background(&flag)).is_ok());

        flag.store(true, atomic::Ordering::Relaxed);
        let error = session.quantity_within("sum(k, k, 1, 10)", &NoTables, Limits::line(&flag)).unwrap_err();
        assert_eq!(error.message, CALLED_OFF);
        let sampler = session.sampler_within("x + 1", &["x"], &NoTables, Limits::line(&flag)).unwrap();
        assert_eq!(sampler.at(&[1.0]).unwrap_err().message, CALLED_OFF);
        // Without a flag nothing is called off.
        assert!(session.quantity_of("sum(k, k, 1, 10)", &NoTables).is_ok());
    }

    #[test]
    fn the_variable_of_integration_is_local() {
        let mut session = Session::new();
        session.run("x = 5").unwrap();
        let hidden = value(&mut session, "quad(x, x, 0, 2)");
        assert!((hidden.z.re - 2.0).abs() < 1.0e-12);
        assert_eq!(value(&mut session, "x").z.re, 5.0);
        assert!(session.run("quad(t, t, 0, 1) + t").is_err());
        assert!(session.run("quad(1/x, x, -1, 1)").is_err());
        assert!(session.run("quad(x, x, 0 m, 1 s)").is_err());
        assert!(session.run("quad_pv(1/x, x, 1, 2, 0)").is_err());
        assert!(session.run("quad = 3").is_err());
        // A failed integral leaves no variable behind.
        assert_eq!(value(&mut session, "x").z.re, 5.0);
    }

    #[test]
    fn cancellation_is_measured_in_digits() {
        let mut session = Session::new();
        session.run("1 + 1e-7 - 1").unwrap();
        assert!((session.lost_digits() - 7.0).abs() < 0.1);
        session.run("2 + 3").unwrap();
        assert_eq!(session.lost_digits(), 0.0);
        session.run("2 - 2").unwrap();
        assert_eq!(session.lost_digits(), 0.0);
    }

    /// Tables with one set `d` whose only cell is row two, column one.
    struct OneCell;

    impl Tables for OneCell {
        fn cell(&self, set: &str, row: usize, column: Option<usize>) -> Result<Value, String> {
            if set == "d" && row == 2 && column == Some(1) {
                Ok(Value::number(7.0))
            } else {
                Err("no such cell".to_string())
            }
        }

        fn column(&self, set: &str, column: usize) -> Result<Vec<Value>, String> {
            if set == "d" && column == 1 {
                Ok(vec![Value::number(1.0), Value::number(7.0)])
            } else {
                Err("no such column".to_string())
            }
        }

        fn snapshot(&self) -> SharedTables {
            Arc::new(OneCell)
        }
    }

    #[test]
    fn cell_references_go_through_the_tables() {
        let mut session = Session::new();
        let answer = session.run_with("d[1 + 1, 1] * 2", &OneCell).unwrap();
        assert_eq!(answer, Answer::Value(Quantity::number(14.0)));
        assert!(session.run_with("d[1.5, 1]", &OneCell).is_err());
        assert!(session.run_with("d[3, 1]", &OneCell).is_err());
        assert!(session.run_with("d[1 m, 1]", &OneCell).is_err());
        assert!(session.run("d[2, 1]").is_err());

        let column = session.run_with("total(col(d, 1)) + len(col(d, 1))", &OneCell).unwrap();
        assert_eq!(column, Answer::Value(Quantity::number(10.0)));
        assert!(session.run_with("col(d, 2)", &OneCell).is_err());
        assert!(session.run("col(d, 1)").is_err());
        assert!(session.run("col = 1").is_err());
    }

    #[test]
    fn variables_may_hide_units_but_not_constants() {
        let mut session = Session::new();
        let hidden = session.run("C = 1 pF").unwrap();
        assert!(matches!(hidden, Answer::Assigned { hides_unit: true, .. }));
        let plain = session.run("zin = 75 ohm").unwrap();
        assert!(matches!(plain, Answer::Assigned { hides_unit: false, .. }));
        assert!(session.run("pi = 3").is_err());
        assert!(session.run("sin = 3").is_err());

        // With the variable gone the name reads as the coulomb again.
        assert_eq!(session.run("C =").unwrap(), Answer::Cleared("C".to_string()));
        assert_eq!(value(&mut session, "C").dim, Dimension::of([0, 0, 1, 1, 0, 0, 0]));
        assert!(session.run("C =").is_err());
    }

    #[test]
    fn functions_call_each_other_in_any_order_of_definition() {
        let mut session = Session::new();
        assert!(matches!(session.run("f(x) = g(x) + 1"), Ok(Answer::Defined { .. })));
        // g is no function yet, so the body is a product with an unknown name.
        assert!(session.run("f(2)").is_err());
        session.run("g(t) = t^2").unwrap();
        assert_eq!(value(&mut session, "f(3)").z.re, 10.0);
        let area = value(&mut session, "quad(f(x), x, 0, 1)");
        assert!((area.z.re - 4.0 / 3.0).abs() < 1.0e-12);

        // Another parameter count would leave the call in f unparsable.
        let refused = session.run("g(a, b) = a b").unwrap_err();
        assert!(refused.message.contains("f(x)"), "{}", refused.message);
        assert_eq!(value(&mut session, "g(3)").z.re, 9.0);
        assert_eq!(session.functions()[0].body_text(), "g(x) + 1");
    }

    #[test]
    fn function_scope_is_lexical() {
        let mut session = Session::new();
        session.run("a = 10").unwrap();
        session.run("h(x) = x + a").unwrap();
        assert_eq!(value(&mut session, "h(1)").z.re, 11.0);

        // The variable of the integral around the call does not reach the body.
        session.run("leak(x) = x + t").unwrap();
        let error = session.run("quad(leak(t), t, 0, 1)").unwrap_err();
        assert!(error.message.starts_with("in leak:"), "{}", error.message);
        assert_eq!(error.at, 5);

        // A parameter hides a session variable of its name.
        session.run("shade(a) = 2 a").unwrap();
        assert_eq!(value(&mut session, "shade(4)").z.re, 8.0);
        assert_eq!(value(&mut session, "a").z.re, 10.0);
    }

    #[test]
    fn a_name_is_a_variable_or_a_function() {
        let mut session = Session::new();
        session.run("f(x) = x").unwrap();
        session.run("f = 3").unwrap();
        assert_eq!(value(&mut session, "f").z.re, 3.0);
        assert!(session.functions().is_empty());

        session.run("f(x) = 2 x").unwrap();
        assert!(session.variables().iter().all(|(name, _)| name != "f"));
        assert_eq!(value(&mut session, "f(4)").z.re, 8.0);
        assert_eq!(session.run("f =").unwrap(), Answer::Cleared("f".to_string()));
        assert!(session.run("f(4)").is_err());
        assert!(session.run("sum(x) = x").is_err());
        assert!(session.run("ans(x) = x").is_err());
    }

    #[test]
    fn recursion_ends_by_a_condition_or_by_a_bound() {
        let mut session = Session::new();
        session.run("fact(n) = if(n <= 1, 1, n fact(n - 1))").unwrap();
        assert_eq!(value(&mut session, "fact(10)").z.re, 3_628_800.0);

        session.run("spin(x) = spin(x + 1)").unwrap();
        let error = session.run("spin(0)").unwrap_err();
        let bounded = error.message.contains("too deeply") || error.message.contains("more evaluations");
        assert!(bounded, "{}", error.message);
        assert_eq!(error.at, 0);
        // The session is usable afterwards.
        assert_eq!(value(&mut session, "fact(3)").z.re, 6.0);
    }

    #[test]
    fn conditions_compare_choose_and_stay_lazy() {
        let mut session = Session::new();
        assert_eq!(value(&mut session, "2 < 3").z.re, 1.0);
        assert_eq!(value(&mut session, "1 < 2 < 2").z.re, 0.0);
        assert_eq!(value(&mut session, "1 m < 2 m and not 3 == 4").z.re, 1.0);
        assert_eq!(value(&mut session, "if(0, 1/0, 7)").z.re, 7.0);
        assert_eq!(value(&mut session, "0 and 1/0").z.re, 0.0);
        assert_eq!(value(&mut session, "1 or 1/0").z.re, 1.0);
        assert_eq!(value(&mut session, "max(1, 5, 3) + min(4, 2 + 0, 9)").z.re, 7.0);
        assert!(session.run("1 m < 2 s").is_err());
        assert!(session.run("j < 1").is_err());
        assert!(session.run("if(1 m, 1, 2)").is_err());
    }

    #[test]
    fn sums_derivatives_and_searches_bind_a_variable() {
        let mut session = Session::new();
        assert_eq!(value(&mut session, "sum(k^2, k, 1, 10)").z.re, 385.0);
        assert_eq!(value(&mut session, "prod(k, k, 1, 5)").z.re, 120.0);
        assert_eq!(value(&mut session, "sum(k, k, 3, 2)").z.re, 0.0);
        let length = value(&mut session, "sum(k m, k, 1, 3)");
        assert_eq!((length.z.re, length.dim), (6.0, METRE));

        let slope = value(&mut session, "diff(x^3, x, 2)");
        assert!((slope.z.re - 12.0).abs() < 1.0e-8 && slope.unc < 1.0e-6, "{:?}", slope);
        let speed = value(&mut session, "diff(5 m t / s, t, 2 s)");
        assert!((speed.z.re - 5.0).abs() < 1.0e-9);
        assert_eq!(speed.dim, Dimension::of([1, 0, -1, 0, 0, 0, 0]));

        let root = value(&mut session, "solve(cos(x), x, 0, 3)");
        assert!((root.z.re - std::f64::consts::FRAC_PI_2).abs() < 1.0e-12);
        let low = value(&mut session, "argmin((x - 1)^2, x, -4, 5)");
        assert!((low.z.re - 1.0).abs() < 1.0e-6 && low.unc > 0.0);
        let high = value(&mut session, "argmax(sin(x), x, 0, 3)");
        assert!((high.z.re - std::f64::consts::FRAC_PI_2).abs() < 1.0e-6);

        assert!(session.run("solve(x^2 + 1, x, -1, 1)").is_err());
        assert!(session.run("sum(k, k, 1, 2.5)").is_err());
        assert!(session.run("sum(k, k, 1, 1e9)").is_err());
        assert!(session.run("diff(x, x, 0 m)").is_err());
        assert!(session.run("k").is_err());
    }

    #[test]
    fn degree_mode_converts_angles_at_the_functions() {
        let mut session = Session::new();
        session.set_angles(Angles::Degrees);
        assert!((value(&mut session, "sin(30)").z.re - 0.5).abs() < 1.0e-12);
        assert!((value(&mut session, "sin(30 deg)").z.re - 0.5).abs() < 1.0e-12);
        assert!((value(&mut session, "cos((pi / 3) rad)").z.re - 0.5).abs() < 1.0e-12);
        assert!((value(&mut session, "atan2(1, 1)").z.re - 45.0).abs() < 1.0e-12);
        assert!((value(&mut session, "arg(j)").z.re - 90.0).abs() < 1.0e-12);
        assert!((value(&mut session, "polar(2, 90)").z.im - 2.0).abs() < 1.0e-12);

        // Whole quarter turns are exact.
        assert_eq!(value(&mut session, "sin(180)").z.re, 0.0);
        assert_eq!(value(&mut session, "cos(-270 deg)").z.re, 0.0);
        assert_eq!(value(&mut session, "tan(540)").z.re, 0.0);
        assert_eq!(value(&mut session, "polar(2, 90)").z, Complex::new(0.0, 2.0));
        assert!(session.run("tan(90)").is_err());

        session.set_angles(Angles::Radians);
        assert!((value(&mut session, "sin(30 deg)").z.re - 0.5).abs() < 1.0e-12);
    }

    #[test]
    fn lists_go_through_arithmetic_and_functions_item_by_item() {
        let mut session = Session::new();
        session.run("L = {1, 2, 3}").unwrap();
        assert_eq!(value(&mut session, "total(2 L + 1)").z.re, 15.0);
        assert_eq!(value(&mut session, "total(L^2)").z.re, 14.0);
        assert_eq!(value(&mut session, "total(L * {1, 10, 100})").z.re, 321.0);
        assert_eq!(value(&mut session, "L[2] + len(L)").z.re, 5.0);
        assert_eq!(value(&mut session, "max(L) - min(L)").z.re, 2.0);
        assert_eq!(value(&mut session, "total(sqrt({4, 9}))").z.re, 5.0);
        assert_eq!(value(&mut session, "total(max(L, 2))").z.re, 7.0);
        assert_eq!(value(&mut session, "total(range(0, 1, 0.25))").z.re, 2.5);
        assert_eq!(value(&mut session, "len(range(5, 1))").z.re, 0.0);
        assert_eq!(value(&mut session, "total(seq(k^2, k, 1, 4))").z.re, 30.0);
        assert_eq!(value(&mut session, "seq(k, k, 0, 1, 0.5)[2]").z.re, 0.5);
        assert_eq!(value(&mut session, "total(-L)").z.re, -6.0);

        // A function of the session takes a list like a built in one does.
        session.run("sq(x) = x^2").unwrap();
        assert_eq!(value(&mut session, "total(sq(L))").z.re, 14.0);
        assert!(matches!(session.run("{1, 2}"), Ok(Answer::Value(Quantity::List(_)))));
        assert_eq!(value(&mut session, "len(ans)").z.re, 2.0);

        assert!(session.run("L + {1, 2}").is_err());
        assert!(session.run("L[4]").is_err());
        assert!(session.run("L[1, 2]").is_err());
        assert!(session.run("{L}").is_err());
        assert!(session.run("quad(L, x, 0, 1)").is_err());
        assert!(session.run("if(L, 1, 2)").is_err());
        assert!(session.run("len = 3").is_err());
        assert!(session.run("min(3)").is_err());
        assert!(session.run("min({})").is_err());
        assert!(session.run("len(range(0, 1, 1e-9))").is_err());
    }

    #[test]
    fn points_add_scale_and_measure() {
        let mut session = Session::new();
        session.run("P = (3, 4)").unwrap();
        assert_eq!(value(&mut session, "abs(P)").z.re, 5.0);
        assert_eq!(value(&mut session, "(2 P - (1, 1))[2]").z.re, 7.0);
        assert_eq!(value(&mut session, "dot((1, 2, 3), (4, 5, 6))").z.re, 32.0);
        assert_eq!(value(&mut session, "cross((1, 0, 0), (0, 1, 0))[3]").z.re, 1.0);
        let side = value(&mut session, "abs((3 m, 4 m))");
        assert_eq!((side.z.re, side.dim), (5.0, METRE));

        // A list among the coordinates gives a list of points.
        session.run("C = (cos({0, pi}), sin({0, pi}))").unwrap();
        assert_eq!(value(&mut session, "len(C)").z.re, 2.0);
        assert!((value(&mut session, "C[2][1]").z.re + 1.0).abs() < 1.0e-12);
        assert_eq!(value(&mut session, "total(abs(seq((k, 0), k, 1, 3)))").z.re, 6.0);
        session.run("along(t) = (t, t^2)").unwrap();
        assert_eq!(value(&mut session, "along({1, 2, 3})[3][2]").z.re, 9.0);

        assert!(session.run("P + 1").is_err());
        assert!(session.run("P * P").is_err());
        assert!(session.run("(1, 2) + (1, 2, 3)").is_err());
        assert!(session.run("(1 m, 2 s)").is_err());
        assert!(session.run("(1, j)").is_err());
        assert!(session.run("sin(P)").is_err());
        assert!(session.run("P[3]").is_err());
        assert!(session.run("P < 1").is_err());
    }
}