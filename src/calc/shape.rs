//! Points and lists: the values that hold more than one number.
//!
//! A `Value` stays a single number. An expression evaluates to a `Quantity`,
//! which is a number, a point or a list, and a list holds `Item`s, each a
//! number or a point. Lists do not nest.
//!
//! ## Points
//!
//! A point is two or three real coordinates in one unit: a place or a
//! direction in the plane or in space. It carries no uncertainty; the
//! uncertainties of the numbers it is built from are dropped. Points of the
//! plane and of space do not combine. A complex vector is not a point; its
//! components are kept as separate numbers.
//!
//! Points add and subtract, and are scaled by a real number. Two points are
//! multiplied through `dot` or `cross` only, because a bare product would
//! have to pick one of the two.
//!
//! ## Lists
//!
//! An operation on a list is done item by item and gives a list. Beside a
//! list a number or a point is repeated for every item; two lists have to be
//! of one length. Items are not checked against each other when a list is
//! made, so a list may mix units and kinds, and the operation that cannot
//! take an item says so.
//!
//! A list is shared, not copied, when it is assigned or passed to a
//! function, and it is never changed in place.

use std::sync::Arc;

use super::complex::Complex;
use super::dimension::Dimension;
use super::value::Value;

/// Most items a span, and with it a list made by `range` or `seq`, holds.
/// An item takes forty bytes, and a list is built on the thread that draws.
pub const MAX_ITEMS: usize = 100_000;

const NOT_FINITE: &str = "the result is not finite";
const OUT_OF_RANGE: &str = "a dimension exponent leaves the supported range";

/// Result of an operation; the error is a message without a position.
pub type Shaped = Result<Quantity, String>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Coordinates in the coherent SI unit of `dim`. The third is nought for
    /// a point of the plane.
    c: [f64; 3],
    /// Number of coordinates, two or three.
    n: u8,
    pub dim: Dimension,
}

/// What a list holds in one place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Item {
    Scalar(Value),
    Point(Point),
}

/// What an expression evaluates to.
#[derive(Debug, Clone, PartialEq)]
pub enum Quantity {
    Scalar(Value),
    Point(Point),
    List(Arc<[Item]>),
}

/// Operation on whole lists and points, as opposed to the functions of
/// numbers, which go through a list item by item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// Number of items of a list.
    Length,
    /// Sum of the items of a list; nought for an empty one.
    Total,
    /// List of the numbers from a start to an end, in steps of one or of a
    /// stated step.
    Range,
    /// Sum of the products of the matching coordinates of two points.
    Dot,
    /// Vector product of two points of space.
    Cross,
}

const NAMES: [(&str, Operation); 5] = [
    ("len", Operation::Length),
    ("total", Operation::Total),
    ("range", Operation::Range),
    ("dot", Operation::Dot),
    ("cross", Operation::Cross),
];

/// Operation a call name stands for.
pub fn operation(name: &str) -> Option<Operation> {
    NAMES.iter().find(|(known, _)| *known == name).map(|(_, kind)| *kind)
}

/// Exact real number of a dimension, refused when it is not finite.
fn real(x: f64, dim: Dimension) -> Result<Value, String> {
    if x.is_finite() { Ok(Value::new(Complex::real(x), dim)) } else { Err(NOT_FINITE.to_string()) }
}

impl Point {
    /// Point of two or three real numbers of one dimension. Their
    /// uncertainties are dropped.
    pub fn new(parts: &[Value]) -> Result<Point, String> {
        if parts.len() < 2 || parts.len() > 3 {
            return Err("a point has two or three coordinates".to_string());
        }
        let dim = parts[0].dim;
        let mut c = [0.0f64; 3];
        for (slot, part) in c.iter_mut().zip(parts) {
            if part.z.im != 0.0 {
                return Err("a coordinate of a point must be real".to_string());
            }
            if part.dim != dim {
                return Err("the coordinates of a point differ in unit".to_string());
            }
            *slot = part.z.re;
        }
        Ok(Point { c, n: parts.len() as u8, dim })
    }

    fn built(c: [f64; 3], n: u8, dim: Dimension) -> Result<Point, String> {
        if c.iter().all(|x| x.is_finite()) { Ok(Point { c, n, dim }) } else { Err(NOT_FINITE.to_string()) }
    }

    /// The coordinates, two or three of them.
    pub fn coordinates(&self) -> &[f64] {
        &self.c[..self.n as usize]
    }

    /// Coordinate `k`, counted from nought and below three, as an exact
    /// number in the unit of the point.
    pub fn coordinate(&self, k: usize) -> Value {
        Value::new(Complex::real(self.c[k]), self.dim)
    }

    /// Length of the vector from the origin, in the unit of the point.
    pub fn norm(&self) -> Result<Value, String> {
        real(self.c[0].hypot(self.c[1]).hypot(self.c[2]), self.dim)
    }

    /// Subtracts from zero instead of flipping the sign, like the complex
    /// negation does, so no coordinate becomes a negative zero.
    fn neg(self) -> Point {
        Point { c: self.c.map(|x| 0.0 - x), ..self }
    }

    /// Combines the matching coordinates of two points of one kind and unit.
    fn pairwise(self, rhs: Point, action: &str, op: fn(f64, f64) -> f64) -> Result<Point, String> {
        if self.n != rhs.n {
            return Err(format!("cannot {} a point of the plane and a point of space", action));
        }
        if self.dim != rhs.dim {
            return Err(format!("cannot {} points that differ in unit", action));
        }
        Point::built(std::array::from_fn(|k| op(self.c[k], rhs.c[k])), self.n, self.dim)
    }

    fn scaled(self, factor: Value) -> Result<Point, String> {
        if factor.z.im != 0.0 {
            return Err("a point is scaled by a real number".to_string());
        }
        let dim = self.dim.times(factor.dim).ok_or(OUT_OF_RANGE)?;
        Point::built(self.c.map(|x| x * factor.z.re), self.n, dim)
    }

    fn divided(self, divisor: Value) -> Result<Point, String> {
        if divisor.z.im != 0.0 {
            return Err("a point is divided by a real number".to_string());
        }
        if divisor.z.re == 0.0 {
            return Err("division by zero".to_string());
        }
        let dim = self.dim.over(divisor.dim).ok_or(OUT_OF_RANGE)?;
        Point::built(self.c.map(|x| x / divisor.z.re), self.n, dim)
    }

    /// Sum of the products of matching coordinates. The units multiply.
    pub fn dot(self, rhs: Point) -> Result<Value, String> {
        if self.n != rhs.n {
            return Err("dot takes two points of the plane or two of space".to_string());
        }
        let dim = self.dim.times(rhs.dim).ok_or(OUT_OF_RANGE)?;
        real(self.c[0] * rhs.c[0] + self.c[1] * rhs.c[1] + self.c[2] * rhs.c[2], dim)
    }

    /// Vector product, right handed. The units multiply.
    pub fn cross(self, rhs: Point) -> Result<Point, String> {
        if self.n != 3 || rhs.n != 3 {
            return Err("cross takes two points of space".to_string());
        }
        let dim = self.dim.times(rhs.dim).ok_or(OUT_OF_RANGE)?;
        let (a, b) = (self.c, rhs.c);
        let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        Point::built(c, 3, dim)
    }
}

impl Item {
    fn kind(self) -> &'static str {
        match self {
            Item::Scalar(_) => "a number",
            Item::Point(_) => "a point",
        }
    }

    pub fn neg(self) -> Item {
        match self {
            Item::Scalar(value) => Item::Scalar(value.neg()),
            Item::Point(point) => Item::Point(point.neg()),
        }
    }

    pub fn add(self, rhs: Item) -> Result<Item, String> {
        match (self, rhs) {
            (Item::Scalar(a), Item::Scalar(b)) => a.add(b).map(Item::Scalar),
            (Item::Point(a), Item::Point(b)) => a.pairwise(b, "add", |x, y| x + y).map(Item::Point),
            (a, b) => Err(format!("cannot add {} and {}", a.kind(), b.kind())),
        }
    }

    pub fn sub(self, rhs: Item) -> Result<Item, String> {
        match (self, rhs) {
            (Item::Scalar(a), Item::Scalar(b)) => a.sub(b).map(Item::Scalar),
            (Item::Point(a), Item::Point(b)) => a.pairwise(b, "subtract", |x, y| x - y).map(Item::Point),
            (a, b) => Err(format!("cannot subtract {} and {}", a.kind(), b.kind())),
        }
    }

    pub fn mul(self, rhs: Item) -> Result<Item, String> {
        match (self, rhs) {
            (Item::Scalar(a), Item::Scalar(b)) => a.mul(b).map(Item::Scalar),
            (Item::Scalar(factor), Item::Point(point)) | (Item::Point(point), Item::Scalar(factor)) => {
                point.scaled(factor).map(Item::Point)
            }
            (Item::Point(_), Item::Point(_)) => Err("two points are multiplied with dot or cross".to_string()),
        }
    }

    pub fn div(self, rhs: Item) -> Result<Item, String> {
        match (self, rhs) {
            (Item::Scalar(a), Item::Scalar(b)) => a.div(b).map(Item::Scalar),
            (Item::Point(point), Item::Scalar(divisor)) => point.divided(divisor).map(Item::Point),
            (_, Item::Point(_)) => Err("cannot divide by a point".to_string()),
        }
    }

    pub fn pow(self, exponent: Item) -> Result<Item, String> {
        match (self, exponent) {
            (Item::Scalar(a), Item::Scalar(b)) => a.pow(b).map(Item::Scalar),
            _ => Err("a point is neither a base nor an exponent".to_string()),
        }
    }

    pub fn uncertain(self, radius: Item) -> Result<Item, String> {
        match (self, radius) {
            (Item::Scalar(a), Item::Scalar(b)) => a.uncertain(b).map(Item::Scalar),
            _ => Err("a point carries no uncertainty".to_string()),
        }
    }
}

impl From<Item> for Quantity {
    fn from(item: Item) -> Quantity {
        match item {
            Item::Scalar(value) => Quantity::Scalar(value),
            Item::Point(point) => Quantity::Point(point),
        }
    }
}

impl From<Value> for Quantity {
    fn from(value: Value) -> Quantity {
        Quantity::Scalar(value)
    }
}

/// Collects the items of a result into a list, or returns the first failure.
fn gather(items: impl Iterator<Item = Result<Item, String>>) -> Shaped {
    items.collect::<Result<Vec<Item>, String>>().map(|items| Quantity::List(items.into()))
}

impl Quantity {
    /// Exact dimensionless real.
    pub fn number(x: f64) -> Quantity {
        Quantity::Scalar(Value::number(x))
    }

    /// Phrase naming the kind in an error message.
    pub fn kind(&self) -> &'static str {
        match self {
            Quantity::Scalar(_) => "a number",
            Quantity::Point(_) => "a point",
            Quantity::List(_) => "a list",
        }
    }

    /// Items an operation over the quantity goes through: the length of a
    /// list, one for a number or a point.
    pub fn count(&self) -> usize {
        match self {
            Quantity::List(items) => items.len(),
            _ => 1,
        }
    }

    /// The number or the point as an item; `None` for a list.
    fn single(&self) -> Option<Item> {
        match self {
            Quantity::Scalar(value) => Some(Item::Scalar(*value)),
            Quantity::Point(point) => Some(Item::Point(*point)),
            Quantity::List(_) => None,
        }
    }

    /// The items of a list; none for a number or a point.
    fn items(&self) -> &[Item] {
        match self {
            Quantity::List(items) => &items[..],
            _ => &[],
        }
    }

    /// Applies a function to the number, the point or every item of the
    /// list, keeping the shape.
    pub fn map(&self, mut f: impl FnMut(Item) -> Result<Item, String>) -> Shaped {
        match self.single() {
            Some(item) => f(item).map(Quantity::from),
            None => gather(self.items().iter().map(|item| f(*item))),
        }
    }

    /// Item of a list or coordinate of a point, counted from one.
    pub fn element(&self, index: usize) -> Shaped {
        let at = index.wrapping_sub(1);
        match self {
            Quantity::Scalar(_) => Err("a number has no items".to_string()),
            Quantity::Point(point) => match point.coordinates().get(at) {
                Some(_) => Ok(Quantity::Scalar(point.coordinate(at))),
                None => Err(format!("the point has coordinates 1 to {}", point.coordinates().len())),
            },
            Quantity::List(items) => match items.get(at) {
                Some(item) => Ok(Quantity::from(*item)),
                None if items.is_empty() => Err("the list is empty".to_string()),
                None => Err(format!("the list has items 1 to {}", items.len())),
            },
        }
    }
}

/// Applies a function of two items to two quantities. A number or a point
/// beside a list is repeated for every item; two lists are gone through side
/// by side and have to be of one length.
pub fn zip(a: &Quantity, b: &Quantity, mut f: impl FnMut(Item, Item) -> Result<Item, String>) -> Shaped {
    match (a.single(), b.single()) {
        (Some(x), Some(y)) => f(x, y).map(Quantity::from),
        (Some(x), None) => gather(b.items().iter().map(|y| f(x, *y))),
        (None, Some(y)) => gather(a.items().iter().map(|x| f(*x, y))),
        (None, None) => {
            let (xs, ys) = (a.items(), b.items());
            if xs.len() != ys.len() {
                return Err(format!("the lists hold {} and {} items", xs.len(), ys.len()));
            }
            gather(xs.iter().zip(ys).map(|(x, y)| f(*x, *y)))
        }
    }
}

/// Builds a point from two or three coordinates. A list of numbers among
/// them gives a list of points, with the plain numbers repeated; several
/// lists have to be of one length.
pub fn points(parts: &[Quantity]) -> Shaped {
    let mut count: Option<usize> = None;
    for part in parts {
        if let Quantity::List(items) = part {
            if *count.get_or_insert(items.len()) != items.len() {
                return Err("the coordinate lists differ in length".to_string());
            }
        }
    }

    let number = |part: &Quantity, k: usize| -> Result<Value, String> {
        match part {
            Quantity::Scalar(value) => Ok(*value),
            // Every list has `count` items, and k stays below it.
            Quantity::List(items) => match items[k] {
                Item::Scalar(value) => Ok(value),
                Item::Point(_) => Err("a coordinate of a point must be a number".to_string()),
            },
            Quantity::Point(_) => Err("a coordinate of a point must be a number".to_string()),
        }
    };
    let build = |k: usize| -> Result<Point, String> {
        let mut values = [Value::number(0.0); 3];
        for (slot, part) in values.iter_mut().zip(parts) {
            *slot = number(part, k)?;
        }
        Point::new(&values[..parts.len().min(3)])
    };
    match count {
        None => build(0).map(Quantity::Point),
        Some(count) => gather((0..count).map(|k| build(k).map(Item::Point))),
    }
}

/// Evenly spaced real numbers of one unit: `count` of them from `first` in
/// steps of `step`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub first: f64,
    pub step: f64,
    pub count: usize,
    pub dim: Dimension,
}

impl Span {
    /// Number `k` of the span, counted from nought. Each is formed from the
    /// first one, so rounding does not add up along the span.
    pub fn value(&self, k: usize) -> Value {
        Value::new(Complex::real(self.first + self.step * k as f64), self.dim)
    }
}

/// Span from one real limit to another of the same unit.
///
/// Without a stated step the step is one, which needs dimensionless limits.
/// A step that leads away from the end gives an empty span. The end is
/// included when it lies a whole number of steps from the start, within a
/// tolerance that absorbs the rounding of a step such as 0.1. Uncertainties
/// of the limits do not enter.
pub fn span(first: Value, last: Value, step: Option<Value>) -> Result<Span, String> {
    let dim = first.dim;
    if first.z.im != 0.0 || last.z.im != 0.0 {
        return Err("the limits must be real".to_string());
    }
    if last.dim != dim {
        return Err("the limits differ in unit".to_string());
    }
    let step = match step {
        Some(step) if step.dim != dim || step.z.im != 0.0 => {
            return Err("the step must be real and in the unit of the limits".to_string());
        }
        Some(step) => step.z.re,
        None if dim.is_none() => 1.0,
        None => return Err("state a step: the limits carry a unit".to_string()),
    };
    if step == 0.0 {
        return Err("the step must not be zero".to_string());
    }

    let steps = (last.z.re - first.z.re) / step;
    let count = if steps >= 0.0 { (steps + 1.0e-9 * steps.max(1.0)).floor() + 1.0 } else { 0.0 };
    // Also refuses a count that is not a number.
    if !(count <= MAX_ITEMS as f64) {
        return Err(format!("a list holds at most {} items", MAX_ITEMS));
    }
    Ok(Span { first: first.z.re, step, count: count as usize, dim })
}

impl Operation {
    pub fn name(self) -> &'static str {
        NAMES.iter().find(|(_, kind)| *kind == self).map_or("", |(name, _)| *name)
    }

    /// Fewest and most arguments.
    pub fn arity(self) -> (usize, usize) {
        match self {
            Operation::Length | Operation::Total => (1, 1),
            Operation::Range => (2, 3),
            Operation::Dot | Operation::Cross => (2, 2),
        }
    }

    /// Applies the operation. `dot` and `cross` go through lists of points
    /// item by item like the functions of numbers do.
    pub fn apply(self, args: &[Quantity]) -> Shaped {
        match (self, args) {
            (Operation::Length, [Quantity::List(items)]) => Ok(Quantity::number(items.len() as f64)),
            (Operation::Total, [Quantity::List(items)]) => {
                let mut total: Option<Item> = None;
                for item in items.iter() {
                    total = Some(match total {
                        Some(so_far) => so_far.add(*item)?,
                        None => *item,
                    });
                }
                Ok(total.map_or_else(|| Quantity::number(0.0), Quantity::from))
            }
            (Operation::Length | Operation::Total, _) => Err(format!("{} takes a list", self.name())),
            (Operation::Range, [first, last, rest @ ..]) => {
                let number = |arg: &Quantity| match arg {
                    Quantity::Scalar(value) => Ok(*value),
                    other => Err(format!("range takes numbers, not {}", other.kind())),
                };
                let step = match rest.first() {
                    Some(arg) => Some(number(arg)?),
                    None => None,
                };
                let run = span(number(first)?, number(last)?, step)?;
                Ok(Quantity::List((0..run.count).map(|k| Item::Scalar(run.value(k))).collect()))
            }
            (Operation::Dot, [a, b]) => zip(a, b, |x, y| match (x, y) {
                (Item::Point(p), Item::Point(q)) => p.dot(q).map(Item::Scalar),
                _ => Err("dot takes two points".to_string()),
            }),
            (Operation::Cross, [a, b]) => zip(a, b, |x, y| match (x, y) {
                (Item::Point(p), Item::Point(q)) => p.cross(q).map(Item::Point),
                _ => Err("cross takes two points of space".to_string()),
            }),
            _ => Err(format!("{} got a wrong number of arguments", self.name())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const METRE: Dimension = Dimension::of([1, 0, 0, 0, 0, 0, 0]);

    fn numbers(values: &[f64]) -> Quantity {
        Quantity::List(values.iter().map(|x| Item::Scalar(Value::number(*x))).collect())
    }

    fn point(coordinates: &[f64]) -> Point {
        let values: Vec<Value> = coordinates.iter().map(|x| Value::number(*x)).collect();
        Point::new(&values).unwrap()
    }

    #[test]
    fn names_resolve_both_ways() {
        for (name, kind) in NAMES {
            assert_eq!(operation(name), Some(kind));
            assert_eq!(kind.name(), name);
            let (least, most) = kind.arity();
            assert!(1 <= least && least <= most && most <= 3);
        }
        assert!(operation("sum").is_none());
    }

    #[test]
    fn points_are_real_and_of_one_unit() {
        let metre = |x: f64| Value::new(Complex::real(x), METRE);
        let p = Point::new(&[metre(3.0), metre(4.0)]).unwrap();
        assert_eq!((p.coordinates(), p.dim), (&[3.0, 4.0][..], METRE));
        assert_eq!(p.norm().unwrap(), metre(5.0));
        assert!(Point::new(&[metre(1.0), Value::number(2.0)]).is_err());
        assert!(Point::new(&[Value::number(1.0), Value::new(Complex::I, Dimension::NONE)]).is_err());
        assert!(Point::new(&[Value::number(1.0)]).is_err());

        let (a, b) = (Item::Point(point(&[1.0, 2.0, 3.0])), Item::Point(point(&[4.0, 5.0, 6.0])));
        let two = Item::Scalar(Value::number(2.0));
        assert_eq!(a.add(b), Ok(Item::Point(point(&[5.0, 7.0, 9.0]))));
        assert_eq!(b.sub(a), Ok(Item::Point(point(&[3.0, 3.0, 3.0]))));
        assert_eq!(a.mul(two), Ok(Item::Point(point(&[2.0, 4.0, 6.0]))));
        assert_eq!(two.mul(a), Ok(Item::Point(point(&[2.0, 4.0, 6.0]))));
        assert_eq!(b.div(two), Ok(Item::Point(point(&[2.0, 2.5, 3.0]))));
        assert!(a.mul(b).is_err());
        assert!(a.add(Item::Point(point(&[1.0, 2.0]))).is_err());
        assert!(a.add(two).is_err());
        assert!(a.div(Item::Scalar(Value::number(0.0))).is_err());
        assert!(two.div(a).is_err());
        assert!(a.pow(two).is_err());
    }

    #[test]
    fn a_single_item_is_repeated_beside_a_list() {
        let add = |a: Item, b: Item| a.add(b);
        let (list, ten) = (numbers(&[1.0, 2.0, 3.0]), Quantity::number(10.0));
        assert_eq!(zip(&list, &ten, add), Ok(numbers(&[11.0, 12.0, 13.0])));
        assert_eq!(zip(&ten, &list, add), Ok(numbers(&[11.0, 12.0, 13.0])));
        assert_eq!(zip(&list, &list, add), Ok(numbers(&[2.0, 4.0, 6.0])));
        assert_eq!(zip(&ten, &ten, add), Ok(Quantity::number(20.0)));
        assert!(zip(&list, &numbers(&[1.0]), add).is_err());
        assert_eq!(list.map(|item| Ok(item.neg())), Ok(numbers(&[-1.0, -2.0, -3.0])));
        assert_eq!((list.count(), ten.count()), (3, 1));
    }

    #[test]
    fn items_and_coordinates_are_counted_from_one() {
        let list = numbers(&[4.0, 5.0]);
        assert_eq!(list.element(2), Ok(Quantity::number(5.0)));
        assert!(list.element(3).is_err());
        assert!(numbers(&[]).element(1).is_err());
        let p = Quantity::Point(point(&[7.0, 8.0]));
        assert_eq!(p.element(1), Ok(Quantity::number(7.0)));
        assert!(p.element(3).is_err());
        assert!(Quantity::number(1.0).element(1).is_err());
    }

    #[test]
    fn coordinate_lists_give_a_list_of_points() {
        let made = points(&[numbers(&[1.0, 2.0]), Quantity::number(5.0)]);
        let expected = vec![Item::Point(point(&[1.0, 5.0])), Item::Point(point(&[2.0, 5.0]))];
        assert_eq!(made, Ok(Quantity::List(expected.into())));
        let single = points(&[Quantity::number(1.0), Quantity::number(2.0)]);
        assert_eq!(single, Ok(Quantity::Point(point(&[1.0, 2.0]))));
        assert!(points(&[numbers(&[1.0, 2.0]), numbers(&[1.0])]).is_err());
        assert!(points(&[Quantity::Point(point(&[1.0, 2.0])), Quantity::number(1.0)]).is_err());
    }

    #[test]
    fn spans_reach_their_end_despite_rounding() {
        let number = Value::number;
        let tenths = span(number(0.0), number(1.0), Some(number(0.1))).unwrap();
        assert_eq!(tenths.count, 11);
        assert!((tenths.value(10).z.re - 1.0).abs() < 1.0e-12);
        assert_eq!(span(number(1.0), number(4.0), None).unwrap().count, 4);
        assert_eq!(span(number(1.0), number(2.5), None).unwrap().count, 2);
        assert_eq!(span(number(5.0), number(1.0), Some(number(-2.0))).unwrap().count, 3);
        assert_eq!(span(number(5.0), number(1.0), None).unwrap().count, 0);
        assert!(span(number(0.0), number(1.0), Some(number(0.0))).is_err());
        assert!(span(number(0.0), number(1.0), Some(number(1.0e-9))).is_err());

        let metre = Value::new(Complex::real(1.0), METRE);
        assert!(span(number(0.0), metre, None).is_err());
        assert!(span(metre, metre, None).is_err());
        assert_eq!(span(metre, metre, Some(metre)).unwrap().count, 1);
    }

    #[test]
    fn whole_operations_measure_add_and_multiply() {
        let list = numbers(&[1.0, 2.0, 3.0]);
        assert_eq!(Operation::Length.apply(&[list.clone()]), Ok(Quantity::number(3.0)));
        assert_eq!(Operation::Total.apply(&[list]), Ok(Quantity::number(6.0)));
        assert_eq!(Operation::Total.apply(&[numbers(&[])]), Ok(Quantity::number(0.0)));
        assert!(Operation::Length.apply(&[Quantity::number(1.0)]).is_err());
        let range = Operation::Range.apply(&[Quantity::number(2.0), Quantity::number(4.0)]);
        assert_eq!(range, Ok(numbers(&[2.0, 3.0, 4.0])));

        let a = Quantity::Point(point(&[1.0, 2.0, 3.0]));
        let b = Quantity::Point(point(&[4.0, 5.0, 6.0]));
        assert_eq!(Operation::Dot.apply(&[a.clone(), b.clone()]), Ok(Quantity::number(32.0)));
        let normal = Operation::Cross.apply(&[a.clone(), b]);
        assert_eq!(normal, Ok(Quantity::Point(point(&[-3.0, 6.0, -3.0]))));
        assert!(Operation::Cross.apply(&[a.clone(), Quantity::Point(point(&[1.0, 2.0]))]).is_err());
        assert!(Operation::Dot.apply(&[a, Quantity::number(1.0)]).is_err());
    }
}