//! Expressions of numbers as programs for a stack of complex numbers.
//!
//! A sampler evaluates one expression at many points. Where the expression
//! is made of numbers alone, the tree is turned into a program once, and a
//! sample runs the program without walking the tree, without lists and
//! without uncertainties.
//!
//! A program covers numbers, the variables of the sampler, exact values the
//! session settled, arithmetic, negation, the built in functions, chains of
//! comparisons, `and`, `or`, `not` and `if`, `sum` and `prod`, and calls of
//! session functions. Conditions are as lazy as the tree makes them.
//!
//! A program gives the value the tree would give, or gives up: on a division
//! by zero, on a result that is not finite, where a function refuses its
//! argument, where a comparison has no answer and where the budget is spent.
//! The caller then evaluates the tree, which states the reason. A program
//! therefore never reports an error of its own.
//!
//! ## Units
//!
//! The unit of every value is found when the program is made, and the
//! program runs on the numbers alone. An expression whose units cannot be
//! told beforehand is not compiled: a sum of two units and a quantity
//! raised to a power that is no constant. Where a function or a power
//! gives another unit than was told, the program gives up.
//!
//! ## Session functions
//!
//! The body of a called function becomes a part of the program, with the
//! arguments kept on the stack. What a name means in the body is settled
//! when the program is made, which is sound because a sampler borrows the
//! session for as long as it lives. An expression whose program would be
//! longer than `MAX_OPS` is not compiled.
//!
//! A function that calls itself, directly or through others, cannot be
//! copied in. Its body becomes a routine: a stretch of the program that is
//! entered with the arguments on top of the stack and left with the result
//! in their place. Inside a routine a place on the stack is counted from
//! the first argument. The arguments and the result of a routine are
//! numbers without a unit; a function that needs more is not compiled.
//! Calls deeper than `MAX_FRAMES` are given up for the tree.
//!
//! ## Budget
//!
//! Every term of a sum or a product and every call of a routine takes one
//! evaluation out of the budget the caller hands in. Nothing else is
//! counted: the length of a program without sums and routines bounds its
//! work. A call that is copied in is not counted, which the tree does.
//!
//! ## What stays with the tree
//!
//! Integrals, derivatives and searches give the error estimate of their
//! method as an uncertainty, which a program does not carry. The tree
//! evaluates them and runs the bodies of integrals and searches as
//! programs; see `compile_in`. A
//! point is no number: a sampler compiles its coordinates one by one.
//! Sequences, lists, indices, data sets and values with an uncertainty are
//! not compiled.

use std::sync::Arc;

use super::analysis::Operator;
use super::builtin::Function;
use super::complex::Complex;
use super::dimension::Dimension;
use super::eval::{MAX_INDEX, MAX_TERMS};
use super::shape::Quantity;
use super::syntax::{BinaryOp, Expr, Node, Relation};
use super::value::{Checked, Value};

/// Most operations of one program. Function bodies are copied into the
/// program at every call, and the bound keeps calls inside calls from
/// multiplying its length without end.
const MAX_OPS: usize = 4096;

/// Deepest nesting of routine calls a program follows.
const MAX_FRAMES: usize = 4096;

/// Units the functions that make a unit of a number are told by.
const METRE: Dimension = Dimension::of([1, 0, 0, 0, 0, 0, 0]);
const WATT: Dimension = Dimension::of([2, 1, -3, 0, 0, 0, 0]);
const SPEED: Dimension = Dimension::of([1, 0, -1, 0, 0, 0, 0]);
const PERMEABILITY: Dimension = Dimension::of([1, 1, -2, -2, 0, 0, 0]);

/// Operation of a program. A place on the stack is counted from its bottom
/// and a target is the index of the operation to go on with.
#[derive(Debug, Clone, Copy)]
enum Op {
    Push(Complex),
    /// Pushes the variable of this place as a real number.
    Load(u32),
    /// Pushes a copy of the value at this place of the stack, counted from
    /// the base of the running frame.
    Copy(u32),
    Neg,
    Add,
    Sub,
    Mul,
    Div,
    /// Power: the unit of the base and the unit of the result.
    Pow(Dimension, Dimension),
    /// Functions of one and of two arguments: the units of the arguments
    /// and the unit of the result.
    Call1(Function, Dimension, Dimension),
    Call2(Function, [Dimension; 2], Dimension),
    /// Link of a chain of comparisons. Takes both sides. Where the link
    /// holds the right side is put back for the next link; where it does
    /// not, nought is pushed and the program goes on at the target.
    Relate(Relation, u32),
    /// Replaces the top by one: the last link of a chain held.
    Hold,
    /// Replaces the top by its truth, one or nought.
    Truth,
    /// Replaces the top by the opposite of its truth.
    Not,
    /// Takes the top. Where its truth is the stated one, pushes it back as
    /// one or nought and goes on at the target.
    Branch(bool, u32),
    /// Takes the top and goes on at the target where it is false.
    Unless(u32),
    Jump(u32),
    /// Removes this many values from under the top.
    Drop(u32),
    /// Opens a sum or, with the first flag, a product: takes the two
    /// limits and pushes the index, the last index and the total. An index
    /// that runs over nothing pushes nought or one instead and goes on at
    /// the target; without the second flag the terms carry a unit, which
    /// such a result has not, and the program gives up.
    Range(bool, bool, u32),
    /// Closes a term: takes it into the total and goes back to the target
    /// for the next index, or leaves the total in place of the three.
    Step(bool, u32),
    /// Enters the routine at the target with this many arguments on top of
    /// the stack, which become the base of its frame.
    Enter(u32, u32),
    /// Leaves a routine: its result takes the place of its frame, and the
    /// program goes on behind the `Enter` that came here.
    Leave,
}

/// Where a bound variable is found while the program runs.
#[derive(Debug, Clone, Copy)]
pub enum Place {
    /// Input of the program, by its place among them, with its unit. The
    /// input is real.
    Variable(u32, Dimension),
    /// Value on the stack, counted from the base of the running frame,
    /// with its unit.
    Slot(u32, Dimension),
    /// Exact number that does not change while the program lives.
    Fixed(Complex, Dimension),
    /// Variable a program cannot read: a point, a list or a number with an
    /// uncertainty. An expression that reads it is not compiled.
    Opaque,
}

#[derive(Debug, Clone)]
pub struct Program {
    ops: Vec<Op>,
    /// Angles are degrees.
    degrees: bool,
    /// Unit of the result.
    dim: Dimension,
}

struct Compiler<'c, 'n> {
    ops: Vec<Op>,
    /// Values on the stack where the next operation runs. Every expression
    /// leaves one value more than it found, whatever path was taken.
    depth: u32,
    /// The bound variables in scope, in the order `syntax::resolve` counts
    /// them, each with its name. A settled tree reads them by place, a tree
    /// that was not settled by name; a variable without a name is read by
    /// place only.
    scope: Vec<(Arc<str>, Place)>,
    fixed: &'c dyn Fn(&str) -> Option<Quantity>,
    functions: &'c dyn Fn(&str) -> Option<(usize, &'n Node)>,
    /// Functions whose bodies are being copied in, outermost first.
    inlining: Vec<String>,
    /// Routines emitted or being emitted, each with its first operation.
    routines: Vec<(String, u32)>,
    /// Name of the variables that have none.
    blank: Arc<str>,
}

/// Compiles a tree whose names are settled; see `syntax::resolve`. `locals`
/// is the number of variables of the sampler and `degrees` tells that
/// angles are degrees. `fixed` states what a name means in the session, for
/// the names in the bodies of functions, and `functions` gives the number
/// of parameters and the settled body of a function of the session. `None`
/// when the tree cannot be a program.
pub fn compile<'n>(
    node: &Node,
    locals: usize,
    degrees: bool,
    fixed: &dyn Fn(&str) -> Option<Quantity>,
    functions: &dyn Fn(&str) -> Option<(usize, &'n Node)>,
) -> Option<Program> {
    let blank: Arc<str> = Arc::from("");
    let scope = (0..locals as u32).map(|k| (Arc::clone(&blank), Place::Variable(k, Dimension::NONE))).collect();
    compile_in(node, scope, degrees, fixed, functions)
}

/// Compiles a tree against a stated scope: every bound variable in sight
/// with its name and the place it is read from, in the order they were
/// bound. The tree may be settled or not; a name that is no variable of
/// the scope is what `fixed` makes of it. The evaluator compiles the body
/// of an integral, a derivative or a search this way, with the variable of
/// the form as the one input and the other variables as fixed numbers.
/// The other arguments are those of `compile`.
pub fn compile_in<'n>(
    node: &Node,
    scope: Vec<(Arc<str>, Place)>,
    degrees: bool,
    fixed: &dyn Fn(&str) -> Option<Quantity>,
    functions: &dyn Fn(&str) -> Option<(usize, &'n Node)>,
) -> Option<Program> {
    let (inlining, routines, blank) = (Vec::new(), Vec::new(), Arc::from(""));
    let mut compiler = Compiler { ops: Vec::new(), depth: 0, scope, fixed, functions, inlining, routines, blank };
    let dim = compiler.emit(node)?;
    Some(Program { ops: compiler.ops, degrees, dim })
}

/// Value of an exponent that is known before the program runs.
fn constant(node: &Node) -> Option<f64> {
    match &node.expr {
        Expr::Number(value) => Some(*value),
        Expr::Negate(inner) => constant(inner).map(|value| 0.0 - value),
        Expr::Fixed(Quantity::Scalar(value)) if value.unc == 0.0 && value.dim.is_none() && value.z.im == 0.0 => {
            Some(value.z.re)
        }
        _ => None,
    }
}

/// Unit a function gives for arguments of the stated units, where that can
/// be told beforehand. The unused place of a function of one argument
/// holds no unit. The table may be narrower than the functions are: the
/// running program compares the unit a function gave with this one.
fn call_dim(function: Function, dims: &[Dimension; 2]) -> Option<Dimension> {
    let plain = dims.iter().all(Dimension::is_none);
    Some(match function {
        Function::Abs | Function::Re | Function::Im | Function::Conj => dims[0],
        Function::Arg | Function::Sign => Dimension::NONE,
        Function::Sqrt => dims[0].powf(0.5)?,
        Function::Min | Function::Max | Function::Mod if dims[0] == dims[1] => dims[0],
        Function::Atan2 | Function::Refl if dims[0] == dims[1] => Dimension::NONE,
        Function::Polar | Function::Eseries if dims[1].is_none() => dims[0],
        Function::Dbm => {
            if dims[0] != WATT {
                return None;
            }
            Dimension::NONE
        }
        Function::FromDbm => {
            if !dims[0].is_none() {
                return None;
            }
            WATT
        }
        Function::Wavelength | Function::SkinDepth => {
            // The speed of light over the frequency times the factor, and
            // the root of one over frequency, permeability and conductivity.
            let made = if function == Function::Wavelength {
                SPEED.over(dims[0])?.times(dims[1])?
            } else {
                Dimension::NONE.over(dims[0].times(PERMEABILITY)?.times(dims[1])?)?.powf(0.5)?
            };
            if made != METRE {
                return None;
            }
            METRE
        }
        _ if plain => Dimension::NONE,
        _ => return None,
    })
}

impl<'c, 'n> Compiler<'c, 'n> {
    /// Appends an operation that changes the number of values on the stack
    /// by `change`, and returns its index.
    fn op(&mut self, op: Op, change: i32) -> Option<usize> {
        if self.ops.len() >= MAX_OPS {
            return None;
        }
        self.ops.push(op);
        self.depth = self.depth.checked_add_signed(change)?;
        Some(self.ops.len() - 1)
    }

    /// Index of the operation that is appended next.
    fn here(&self) -> u32 {
        self.ops.len() as u32
    }

    /// Pushes what a name or a settled value stands for, when that is one
    /// exact number.
    fn exact(&mut self, quantity: Option<Quantity>) -> Option<Dimension> {
        match quantity? {
            Quantity::Scalar(value) if value.unc == 0.0 => {
                self.op(Op::Push(value.z), 1)?;
                Some(value.dim)
            }
            _ => None,
        }
    }

    /// Appends the operations that leave the value of a tree on the stack,
    /// and returns its unit.
    fn emit(&mut self, node: &Node) -> Option<Dimension> {
        match &node.expr {
            Expr::Number(value) => {
                self.op(Op::Push(Complex::real(*value)), 1)?;
                Some(Dimension::NONE)
            }
            Expr::Local(slot) => {
                let place = self.scope.get(*slot as usize)?.1;
                self.read(place)
            }
            Expr::Fixed(quantity) => self.exact(Some(quantity.clone())),
            // A name is a variable of the scope in a tree that was not
            // settled, the innermost of that name. Any other name is left
            // for the session to settle now.
            Expr::Name(name) => {
                let bound = self.scope.iter().rposition(|(known, _)| &**known == name.as_str());
                match bound {
                    Some(at) => {
                        let place = self.scope[at].1;
                        self.read(place)
                    }
                    None => {
                        let found = (self.fixed)(name);
                        self.exact(found)
                    }
                }
            }
            Expr::Negate(inner) => {
                let dim = self.emit(inner)?;
                self.op(Op::Neg, 0)?;
                Some(dim)
            }
            Expr::Binary(op, left, right) => {
                let (a, b) = (self.emit(left)?, self.emit(right)?);
                let (code, dim) = match op {
                    BinaryOp::Add if a == b => (Op::Add, a),
                    BinaryOp::Sub if a == b => (Op::Sub, a),
                    BinaryOp::Mul => (Op::Mul, a.times(b)?),
                    BinaryOp::Div => (Op::Div, a.over(b)?),
                    BinaryOp::Pow if b.is_none() => {
                        let dim = if a.is_none() { a } else { a.powf(constant(right)?)? };
                        (Op::Pow(a, dim), dim)
                    }
                    _ => return None,
                };
                self.op(code, -1)?;
                Some(dim)
            }
            Expr::Call(function, args) => {
                // A function that folds, given one argument, reduces a list.
                if args.len() != function.arity() {
                    return None;
                }
                let mut dims = [Dimension::NONE; 2];
                for (slot, arg) in dims.iter_mut().zip(args) {
                    *slot = self.emit(arg)?;
                }
                let dim = call_dim(*function, &dims)?;
                match args.len() {
                    1 => self.op(Op::Call1(*function, dims[0], dim), 0)?,
                    2 => self.op(Op::Call2(*function, dims, dim), -1)?,
                    _ => return None,
                };
                Some(dim)
            }
            Expr::Apply(name, args) => self.inline(name, args),
            Expr::Relation(operands, links) => {
                let mut left = self.emit(operands.first()?)?;
                let mut pending = Vec::with_capacity(links.len());
                for ((relation, _), operand) in links.iter().zip(&operands[1..]) {
                    let right = self.emit(operand)?;
                    if right != left {
                        return None;
                    }
                    pending.push((self.op(Op::Relate(*relation, 0), -1)?, *relation));
                    left = right;
                }
                self.op(Op::Hold, 0)?;
                let end = self.here();
                for (at, relation) in pending {
                    self.ops[at] = Op::Relate(relation, end);
                }
                Some(Dimension::NONE)
            }
            Expr::And(left, right) => self.joined(left, right, false),
            Expr::Or(left, right) => self.joined(left, right, true),
            Expr::Not(inner) => {
                if !self.emit(inner)?.is_none() {
                    return None;
                }
                self.op(Op::Not, 0)?;
                Some(Dimension::NONE)
            }
            Expr::If(args) if args.len() == 3 => {
                if !self.emit(&args[0])?.is_none() {
                    return None;
                }
                let unless = self.op(Op::Unless(0), -1)?;
                let depth = self.depth;
                let held = self.emit(&args[1])?;
                let jump = self.op(Op::Jump(0), 0)?;
                self.ops[unless] = Op::Unless(self.here());
                // The other value is put where the first one stands.
                self.depth = depth;
                let other = self.emit(&args[2])?;
                self.ops[jump] = Op::Jump(self.here());
                (held == other).then_some(held)
            }
            Expr::Bind(kind @ (Operator::Sum | Operator::Product), variable, args) if args.len() == 3 => {
                let product = *kind == Operator::Product;
                if !self.emit(&args[1])?.is_none() || !self.emit(&args[2])?.is_none() {
                    return None;
                }
                // The index takes the place of the first limit.
                let slot = self.depth - 2;
                let range = self.op(Op::Range(product, true, 0), 1)?;
                let start = self.here();
                self.scope.push((Arc::from(variable.as_str()), Place::Slot(slot, Dimension::NONE)));
                let dim = self.emit(&args[0]);
                self.scope.pop();
                let dim = dim?;
                // The unit of a product depends on the number of factors.
                if product && !dim.is_none() {
                    return None;
                }
                self.op(Op::Step(product, start), -3)?;
                self.ops[range] = Op::Range(product, dim.is_none(), self.here());
                Some(dim)
            }
            _ => None,
        }
    }

    /// Two conditions joined by `and`, or with `either` by `or`. The second
    /// is not evaluated where the first settles the answer.
    fn joined(&mut self, left: &Node, right: &Node, either: bool) -> Option<Dimension> {
        if !self.emit(left)?.is_none() {
            return None;
        }
        let branch = self.op(Op::Branch(either, 0), -1)?;
        if !self.emit(right)?.is_none() {
            return None;
        }
        self.op(Op::Truth, 0)?;
        self.ops[branch] = Op::Branch(either, self.here());
        Some(Dimension::NONE)
    }

    /// Pushes the value a place holds and returns its unit.
    fn read(&mut self, place: Place) -> Option<Dimension> {
        match place {
            Place::Variable(k, dim) => {
                self.op(Op::Load(k), 1)?;
                Some(dim)
            }
            Place::Slot(at, dim) => {
                self.op(Op::Copy(at), 1)?;
                Some(dim)
            }
            Place::Fixed(z, dim) => {
                self.op(Op::Push(z), 1)?;
                Some(dim)
            }
            Place::Opaque => None,
        }
    }

    /// True when a function with this body calls itself, directly or
    /// through the functions it calls.
    fn recursive(&self, name: &str, body: &'n Node) -> bool {
        let mut seen: Vec<String> = Vec::new();
        let mut pending: Vec<&'n Node> = vec![body];
        while let Some(node) = pending.pop() {
            let mut found = false;
            calls(node, &mut |called| {
                if called == name {
                    found = true;
                } else if !seen.iter().any(|known| known == called) {
                    seen.push(called.to_string());
                    if let Some((_, next)) = (self.functions)(called) {
                        pending.push(next);
                    }
                }
            });
            if found {
                return true;
            }
        }
        false
    }

    /// Emits the body of a function as a routine, behind a jump that
    /// carries the program around it, and returns its first operation. The
    /// routine is known by its name before its body is emitted, so the
    /// calls of itself inside find it. Its parameters and its result have
    /// no unit.
    fn routine(&mut self, name: &str, count: usize, body: &Node) -> Option<u32> {
        let jump = self.op(Op::Jump(0), 0)?;
        let start = self.here();
        self.routines.push((name.to_string(), start));
        let places =
            (0..count as u32).map(|k| (Arc::clone(&self.blank), Place::Slot(k, Dimension::NONE))).collect();
        // The body sees its parameters alone, at the base of its frame.
        let outer = std::mem::replace(&mut self.scope, places);
        let depth = std::mem::replace(&mut self.depth, count as u32);
        let dim = self.emit(body);
        (self.scope, self.depth) = (outer, depth);
        if !dim?.is_none() {
            return None;
        }
        self.op(Op::Leave, 0)?;
        self.ops[jump] = Op::Jump(self.here());
        Some(start)
    }

    /// Calls a routine: the arguments are evaluated in the scope of the
    /// caller, and the result takes their place.
    fn invoke(&mut self, start: u32, args: &[Node]) -> Option<Dimension> {
        for arg in args {
            if !self.emit(arg)?.is_none() {
                return None;
            }
        }
        self.op(Op::Enter(start, args.len() as u32), 1 - args.len() as i32)?;
        Some(Dimension::NONE)
    }

    /// Calls a function of the session. A function that calls itself is
    /// entered as a routine. The body of any other is copied in: the
    /// arguments are evaluated in the scope of the caller and stay on the
    /// stack while the body runs, which sees them and nothing else of the
    /// caller.
    fn inline(&mut self, name: &str, args: &[Node]) -> Option<Dimension> {
        let (count, body) = (self.functions)(name)?;
        if count != args.len() {
            return None;
        }
        let known = self.routines.iter().find(|(routine, _)| routine == name).map(|(_, start)| *start);
        if let Some(start) = known {
            return self.invoke(start, args);
        }
        if self.recursive(name, body) {
            let start = self.routine(name, count, body)?;
            return self.invoke(start, args);
        }
        if self.inlining.iter().any(|known| known == name) {
            return None;
        }
        let base = self.depth;
        let mut places = Vec::with_capacity(count);
        for (k, arg) in args.iter().enumerate() {
            let dim = self.emit(arg)?;
            places.push((Arc::clone(&self.blank), Place::Slot(base + k as u32, dim)));
        }
        let outer = std::mem::replace(&mut self.scope, places);
        self.inlining.push(name.to_string());
        let dim = self.emit(body);
        self.inlining.pop();
        self.scope = outer;
        let dim = dim?;
        if count > 0 {
            self.op(Op::Drop(count as u32), -(count as i32))?;
        }
        Some(dim)
    }
}

/// Calls `visit` with the name of every session function a tree calls. A
/// name may be visited more than once.
fn calls(node: &Node, visit: &mut dyn FnMut(&str)) {
    match &node.expr {
        Expr::Number(_) | Expr::Name(_) | Expr::Local(_) | Expr::Fixed(_) => {}
        Expr::Negate(inner) | Expr::Not(inner) | Expr::Column(_, inner) => calls(inner, visit),
        Expr::Binary(_, left, right)
        | Expr::And(left, right)
        | Expr::Or(left, right)
        | Expr::Element(left, right) => {
            calls(left, visit);
            calls(right, visit);
        }
        Expr::Apply(name, args) => {
            visit(name);
            for arg in args {
                calls(arg, visit);
            }
        }
        Expr::Call(_, args)
        | Expr::Index(_, args)
        | Expr::If(args)
        | Expr::List(args)
        | Expr::Point(args)
        | Expr::Whole(_, args)
        | Expr::Integral(_, _, args)
        | Expr::Bind(_, _, args) => {
            for arg in args {
                calls(arg, visit);
            }
        }
        Expr::Relation(operands, _) => {
            for operand in operands {
                calls(operand, visit);
            }
        }
    }
}

/// Exact number without a unit.
fn number(z: Complex) -> Value {
    Value::new(z, Dimension::NONE)
}

/// The number a checked operation gave, when it is exact and has the unit
/// that was told beforehand.
fn exact(result: Checked, dim: Dimension) -> Option<Complex> {
    let value = result.ok()?;
    (value.unc == 0.0 && value.dim == dim).then_some(value.z)
}

/// Truth of a number, when it has one: real, and true unless zero.
fn truth(z: Complex) -> Option<bool> {
    (z.im == 0.0).then_some(z.re != 0.0)
}

/// One for true, nought for false.
fn flag(holds: bool) -> Complex {
    if holds { Complex::ONE } else { Complex::ZERO }
}

impl Program {
    /// Unit of the value the program gives.
    pub fn dimension(&self) -> Dimension {
        self.dim
    }

    /// Value of the program with the variables set to `locals`, in the
    /// coherent SI unit of `dimension`, or `None` where the tree has to be
    /// asked. `stack` is working space that is kept from one run to the
    /// next. Every term of a sum or a product and every call of a routine
    /// takes one out of `budget`, and the program gives up where none is
    /// left.
    pub fn run(&self, locals: &[f64], stack: &mut Vec<Complex>, budget: &mut u32) -> Option<Complex> {
        stack.clear();
        let mut pc = 0usize;
        // Base of the running frame, and where to go on and which base to
        // return to for every routine entered. Nothing is allocated until a
        // routine is.
        let (mut base, mut frames) = (0usize, Vec::<(usize, usize)>::new());
        while let Some(op) = self.ops.get(pc) {
            pc += 1;
            match *op {
                Op::Push(z) => stack.push(z),
                Op::Load(slot) => stack.push(Complex::real(*locals.get(slot as usize)?)),
                Op::Copy(at) => {
                    let z = *stack.get(base + at as usize)?;
                    stack.push(z);
                }
                Op::Neg => {
                    let a = stack.pop()?;
                    stack.push(-a);
                }
                Op::Call1(function, of, dim) => {
                    let a = stack.pop()?;
                    stack.push(exact(function.apply_in(&[Value::new(a, of)], self.degrees), dim)?);
                }
                Op::Call2(function, of, dim) => {
                    let b = stack.pop()?;
                    let a = stack.pop()?;
                    let args = [Value::new(a, of[0]), Value::new(b, of[1])];
                    stack.push(exact(function.apply_in(&args, self.degrees), dim)?);
                }
                Op::Pow(of, dim) => {
                    let b = stack.pop()?;
                    let a = stack.pop()?;
                    // The power has cases of its own at a base of zero.
                    stack.push(exact(Value::new(a, of).pow(number(b)), dim)?);
                }
                Op::Add | Op::Sub | Op::Mul | Op::Div => {
                    let b = stack.pop()?;
                    let a = stack.pop()?;
                    let z = match *op {
                        Op::Add => a + b,
                        Op::Sub => a - b,
                        Op::Mul => a * b,
                        Op::Div if b.re == 0.0 && b.im == 0.0 => return None,
                        _ => a / b,
                    };
                    if !z.is_finite() {
                        return None;
                    }
                    stack.push(z);
                }
                Op::Relate(relation, target) => {
                    let b = stack.pop()?;
                    let a = stack.pop()?;
                    let holds = match relation {
                        Relation::Equal => a == b,
                        Relation::NotEqual => a != b,
                        ordered => {
                            // Complex numbers have no order.
                            if a.im != 0.0 || b.im != 0.0 {
                                return None;
                            }
                            let order = a.re.partial_cmp(&b.re)?;
                            match ordered {
                                Relation::Less => order.is_lt(),
                                Relation::LessEqual => order.is_le(),
                                Relation::Greater => order.is_gt(),
                                _ => order.is_ge(),
                            }
                        }
                    };
                    if holds {
                        stack.push(b);
                    } else {
                        stack.push(Complex::ZERO);
                        pc = target as usize;
                    }
                }
                Op::Hold => {
                    stack.pop()?;
                    stack.push(Complex::ONE);
                }
                Op::Truth => {
                    let holds = truth(stack.pop()?)?;
                    stack.push(flag(holds));
                }
                Op::Not => {
                    let holds = truth(stack.pop()?)?;
                    stack.push(flag(!holds));
                }
                Op::Branch(on, target) => {
                    if truth(stack.pop()?)? == on {
                        stack.push(flag(on));
                        pc = target as usize;
                    }
                }
                Op::Unless(target) => {
                    if !truth(stack.pop()?)? {
                        pc = target as usize;
                    }
                }
                Op::Jump(target) => pc = target as usize,
                Op::Enter(target, count) => {
                    *budget = budget.checked_sub(1)?;
                    if frames.len() >= MAX_FRAMES {
                        return None;
                    }
                    frames.push((pc, base));
                    base = stack.len().checked_sub(count as usize)?;
                    pc = target as usize;
                }
                Op::Leave => {
                    let top = stack.pop()?;
                    stack.truncate(base);
                    stack.push(top);
                    (pc, base) = frames.pop()?;
                }
                Op::Drop(count) => {
                    let top = stack.pop()?;
                    let keep = stack.len().checked_sub(count as usize)?;
                    stack.truncate(keep);
                    stack.push(top);
                }
                Op::Range(product, plain, exit) => {
                    let last = stack.pop()?;
                    let first = stack.pop()?;
                    let whole = |z: Complex| z.im == 0.0 && z.re == z.re.trunc() && z.re.abs() <= MAX_INDEX;
                    if !whole(first) || !whole(last) || last.re - first.re >= MAX_TERMS {
                        return None;
                    }
                    if first.re > last.re {
                        if !plain {
                            return None;
                        }
                        stack.push(flag(product));
                        pc = exit as usize;
                    } else {
                        *budget = budget.checked_sub(1)?;
                        // A total that is no number marks that no term has
                        // been taken: every term is finite.
                        stack.extend([Complex::real(first.re), Complex::real(last.re), Complex::new(f64::NAN, f64::NAN)]);
                    }
                }
                Op::Step(product, back) => {
                    let term = stack.pop()?;
                    let total = stack.pop()?;
                    let next = if total.re.is_nan() {
                        term
                    } else if product {
                        total * term
                    } else {
                        total + term
                    };
                    if !next.is_finite() {
                        return None;
                    }
                    // The index and the last index are on top now.
                    let n = stack.len();
                    let (k, last) = (stack.get(n.checked_sub(2)?)?.re + 1.0, stack[n - 1].re);
                    if k <= last {
                        *budget = budget.checked_sub(1)?;
                        stack[n - 2] = Complex::real(k);
                        stack.push(next);
                        pc = back as usize;
                    } else {
                        stack.truncate(n - 2);
                        stack.push(next);
                    }
                }
            }
        }
        stack.pop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::builtin;
    use crate::calc::syntax::{self, Statement};

    fn compiled(source: &str, names: &[&str], degrees: bool) -> Option<Program> {
        let Ok(Statement::Evaluate(mut node)) = syntax::parse(source) else { panic!("{}", source) };
        let fixed = |name: &str| builtin::constant(name).map(Quantity::Scalar);
        let mut scope: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        syntax::resolve(&mut node, &mut scope, &fixed);
        compile(&node, names.len(), degrees, &fixed, &|_: &str| None)
    }

    /// Value of a program with room for a thousand counted terms.
    fn value(program: &Program, locals: &[f64]) -> Option<Complex> {
        program.run(locals, &mut Vec::new(), &mut 1000)
    }

    #[test]
    fn arithmetic_and_functions_compile_and_others_are_left_to_the_tree() {
        let program = compiled("2 x + sin(pi y)^2 - min(x, 1, 5)", &["x", "y"], false).unwrap();
        let got = value(&program, &[3.0, 0.5]).unwrap();
        assert!((got.re - 6.0).abs() < 1.0e-12 && got.im == 0.0, "{:?}", got);

        // A complex value is carried through.
        let root = compiled("sqrt(x)", &["x"], false).unwrap();
        assert_eq!(value(&root, &[-4.0]), Some(Complex::new(0.0, 2.0)));
        assert_eq!(value(&compiled("x^2", &["x"], false).unwrap(), &[0.0]), Some(Complex::ZERO));

        // What the tree reports as an error is given up.
        let ratio = compiled("x / y", &["x", "y"], false).unwrap();
        assert_eq!(value(&ratio, &[1.0, 4.0]), Some(Complex::real(0.25)));
        assert_eq!(value(&ratio, &[1.0, 0.0]), None);
        assert_eq!(value(&compiled("ln(x)", &["x"], false).unwrap(), &[0.0]), None);
        assert_eq!(value(&compiled("exp(x)", &["x"], false).unwrap(), &[1.0e4]), None);

        for source in ["quad(t x, t, 0, 1)", "diff(x^2, x, 1)", "x q", "{x, 1}", "x +/- 1", "min(x)"] {
            assert!(compiled(source, &["x"], false).is_none(), "{}", source);
        }
    }

    #[test]
    fn conditions_are_lazy_and_terms_are_counted() {
        let safe = compiled("if(x > 0, 1 / x, 7)", &["x"], false).unwrap();
        assert_eq!(value(&safe, &[0.0]), Some(Complex::real(7.0)));
        assert_eq!(value(&safe, &[4.0]), Some(Complex::real(0.25)));
        let chain = compiled("0 < x < 1 or not x >= -1", &["x"], false).unwrap();
        assert_eq!(value(&chain, &[0.5]), Some(Complex::ONE));
        assert_eq!(value(&chain, &[2.0]), Some(Complex::ZERO));
        assert_eq!(value(&chain, &[-2.0]), Some(Complex::ONE));
        let both = compiled("x > 0 and 1 / x > 1", &["x"], false).unwrap();
        assert_eq!(value(&both, &[0.0]), Some(Complex::ZERO));
        // A complex number has no order, which the tree says.
        assert_eq!(value(&compiled("sqrt(x) < 1", &["x"], false).unwrap(), &[-4.0]), None);

        let sum = compiled("sum(k x, k, 1, 4)", &["x"], false).unwrap();
        let (mut stack, mut budget) = (Vec::new(), 10u32);
        assert_eq!(sum.run(&[2.0], &mut stack, &mut budget), Some(Complex::real(20.0)));
        assert_eq!(budget, 6);
        assert_eq!(sum.run(&[2.0], &mut stack, &mut 3), None);
        let mixed = compiled("prod(k, k, 1, 5) + sum(k, k, 3, 2)", &[], false).unwrap();
        assert_eq!(value(&mixed, &[]), Some(Complex::real(120.0)));
        let nested = compiled("sum(sum(n x, n, 1, k), k, 1, 3)", &["x"], false).unwrap();
        assert_eq!(value(&nested, &[1.0]), Some(Complex::real(10.0)));
        // A limit that is no whole number is for the tree to refuse.
        assert_eq!(value(&compiled("sum(k, k, 1, x)", &["x"], false).unwrap(), &[2.5]), None);
    }

    #[test]
    fn functions_that_call_themselves_are_routines() {
        let arity = |name: &str| (name == "fib").then_some(1usize);
        let fixed = |name: &str| builtin::constant(name).map(Quantity::Scalar);
        let defined = syntax::parse_with("fib(n) = if(n < 2, n, fib(n - 1) + fib(n - 2))", &arity);
        let Ok(Statement::Define { mut body, params, .. }) = defined else { panic!("no definition") };
        let mut scope = params;
        syntax::resolve(&mut body, &mut scope, &fixed);
        let Ok(Statement::Evaluate(mut node)) = syntax::parse_with("fib(x) + 1", &arity) else { panic!("no call") };
        syntax::resolve(&mut node, &mut vec!["x".to_string()], &fixed);

        let bodies = |name: &str| (name == "fib").then_some((1usize, &body));
        let program = compile(&node, 1, false, &fixed, &bodies).unwrap();
        assert_eq!(value(&program, &[10.0]), Some(Complex::real(56.0)));
        assert_eq!(value(&program, &[1.0]), Some(Complex::real(2.0)));
        // Every call is counted, and a budget that is spent ends the run.
        assert_eq!(program.run(&[10.0], &mut Vec::new(), &mut 20), None);
    }

    #[test]
    fn degrees_are_settled_when_the_program_is_made() {
        let sine = compiled("sin(x)", &["x"], true).unwrap();
        assert_eq!(value(&sine, &[180.0]), Some(Complex::ZERO));
        let angle = value(&compiled("atan2(x, 1)", &["x"], true).unwrap(), &[1.0]).unwrap();
        assert!((angle.re - 45.0).abs() < 1.0e-12, "{:?}", angle);
        assert_eq!(value(&compiled("tan(x)", &["x"], true).unwrap(), &[90.0]), None);
    }
}