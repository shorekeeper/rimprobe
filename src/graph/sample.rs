//! Adaptive tracing of a curve given as a function of one parameter.
//!
//! The function maps the parameter to a position in pixels, or to nothing
//! where the curve is undefined. A first pass takes evenly spaced samples.
//! Each interval between two of them is then halved for as long as the
//! sample in its middle lies off the middle of its chord, so samples gather
//! where the curve bends and a straight stretch costs one extra sample.
//!
//! An interval that is still not flat when it can be halved no further holds
//! a jump or a pole, and the line is broken there instead of drawn across.
//! Between a defined and an undefined sample the edge of the domain is found
//! by the same halving, and the line ends at the last defined position.
//!
//! An interval whose ends both lie beyond one edge of the window is joined
//! without a closer look: nothing of it can be seen.
//!
//! ## Order of work
//!
//! A trace is a value that is advanced one sample at a time, so the caller
//! decides how long it works before it hands the thread back. The first
//! pass is taken whole, and the intervals are then halved level by level:
//! every interval of one level is looked at before any of its halves.
//!
//! The caller states how many samples the curve may take. When that
//! allowance is spent, the intervals still waiting are joined as they
//! stand. What is lost is the deepest refinement along the whole stretch,
//! not all refinement behind some point of it.
//!
//! Positions are collected with their parameters in the order they are
//! found and put in the order of travel when the trace is finished.

use std::collections::VecDeque;

/// Position in pixels.
pub type Px = (f64, f64);

/// Entry that ends a run of joined positions.
const BREAK: Px = (f64::NAN, f64::NAN);

/// Deepest halving of an interval of the first pass, and the largest
/// allowance of samples a caller can grant one curve.
const MAX_DEPTH: u32 = 10;
const MAX_SAMPLES: usize = 20_000;

/// Largest distance in pixels between the middle sample of an interval and
/// the middle of its chord at which the interval counts as straight.
const FLATNESS: f64 = 0.25;

/// Interval between two samples that has not been looked at.
struct Span {
    sa: f64,
    pa: Option<Px>,
    sb: f64,
    pb: Option<Px>,
    /// Halvings between the interval and the first pass.
    depth: u32,
}

/// Position of the curve at a parameter, or without a position a break of
/// the line just before that parameter.
struct Mark {
    s: f64,
    at: Option<Px>,
}

/// Trace of one curve in progress.
pub struct Trace {
    from: f64,
    to: f64,
    /// Intervals of the first pass.
    pieces: usize,
    /// x low, x high, y low, y high of what can be seen, in pixels.
    window: [f64; 4],
    /// Samples the curve may still take.
    left: usize,
    /// Samples of the first pass taken so far, and the last of them.
    taken: usize,
    last: (f64, Option<Px>),
    /// Intervals waiting, those of a lower level first.
    queue: VecDeque<Span>,
    marks: Vec<Mark>,
}

impl Trace {
    /// Trace of a curve over the parameter from `from` to `to`.
    ///
    /// `pieces` is the number of intervals of the first pass and `samples`
    /// the allowance of samples, of which the first pass takes `pieces` and
    /// one whether they are allowed or not. `window` is the stretch of
    /// pixels that can be seen, as x low, x high, y low, y high.
    pub fn new(from: f64, to: f64, pieces: usize, samples: usize, window: [f64; 4]) -> Trace {
        let usable = from.is_finite() && to.is_finite() && pieces > 0;
        Trace {
            from,
            to,
            pieces,
            window,
            left: samples.min(MAX_SAMPLES),
            // A stretch that cannot be traced has its first pass behind it.
            taken: if usable { 0 } else { usize::MAX },
            last: (from, None),
            queue: VecDeque::new(),
            marks: Vec::new(),
        }
    }

    /// Takes at most one sample. Returns false when nothing is left to do
    /// and `finish` gives the whole curve.
    pub fn step(&mut self, f: &mut impl FnMut(f64) -> Option<Px>) -> bool {
        if self.taken <= self.pieces {
            let k = self.taken;
            let s = if k == self.pieces {
                self.to
            } else {
                self.from + (self.to - self.from) * k as f64 / self.pieces as f64
            };
            let p = self.sample(s, f);
            if k == 0 {
                if let Some(p) = p {
                    self.point(s, p);
                }
            } else {
                let (sa, pa) = self.last;
                self.queue.push_back(Span { sa, pa, sb: s, pb: p, depth: 0 });
            }
            (self.last, self.taken) = ((s, p), k + 1);
            return true;
        }
        // Intervals that are settled without a sample cost nothing and are
        // passed over.
        while let Some(span) = self.queue.pop_front() {
            if self.settle(span, f) {
                return true;
            }
        }
        false
    }

    /// Writes the positions found so far in the order of travel. An entry
    /// that is not a number separates two runs that are not to be joined.
    pub fn finish(&mut self, out: &mut Vec<Px>) {
        self.finish_with(out, &mut Vec::new());
    }

    /// Writes the positions as `finish` does, and beside every entry the
    /// parameter it was found at; no number beside an entry that separates
    /// two runs.
    pub fn finish_with(&mut self, out: &mut Vec<Px>, params: &mut Vec<f64>) {
        params.clear();
        // A break stands before the position that shares its parameter.
        let direction = if self.to < self.from { -1.0 } else { 1.0 };
        self.marks.sort_by(|a, b| {
            (a.s * direction).total_cmp(&(b.s * direction)).then(a.at.is_some().cmp(&b.at.is_some()))
        });
        out.clear();
        for mark in &self.marks {
            match mark.at {
                Some(p) => {
                    out.push(p);
                    params.push(mark.s);
                }
                // A break ends an open run; it neither opens the curve nor
                // follows another break.
                None => {
                    if out.last().is_some_and(|p| !p.0.is_nan()) {
                        out.push(BREAK);
                        params.push(f64::NAN);
                    }
                }
            }
        }
    }

    /// Fills `out` with the parameters the next samples are taken at, in
    /// the order `feed` takes their positions: what is left of the first
    /// pass, or the middles of the intervals that wait, as many as the
    /// allowance pays for. These samples do not depend on each other.
    /// Empty when no sample is left to take; `drain` then settles the
    /// intervals that need none.
    pub fn wants(&self, out: &mut Vec<f64>) {
        out.clear();
        if self.taken <= self.pieces {
            // The parameters as `step` forms them.
            let at = |k: usize| {
                if k == self.pieces { self.to } else { self.from + (self.to - self.from) * k as f64 / self.pieces as f64 }
            };
            out.extend((self.taken..=self.pieces).map(at));
            return;
        }
        // The conditions under which `settle` takes a sample.
        let mut left = self.left;
        for span in &self.queue {
            let open = match (span.pa, span.pb) {
                (None, None) => false,
                (Some(a), Some(b)) => !self.hidden(a, b),
                _ => span.depth < MAX_DEPTH,
            };
            if open && left > 0 {
                out.push(0.5 * (span.sa + span.sb));
                left -= 1;
            }
        }
    }

    /// Takes the positions at the parameters `wants` listed, in that order.
    pub fn feed(&mut self, positions: &[Option<Px>]) {
        let mut next = positions.iter();
        for _ in 0..positions.len() {
            self.step(&mut |_| next.next().copied().flatten());
        }
    }

    /// Settles the intervals that wait and need no sample. Called once
    /// `wants` lists nothing.
    pub fn drain(&mut self) {
        while self.step(&mut |_| None) {}
    }

    fn sample(&mut self, s: f64, f: &mut impl FnMut(f64) -> Option<Px>) -> Option<Px> {
        self.left = self.left.saturating_sub(1);
        f(s)
    }

    fn point(&mut self, s: f64, p: Px) {
        self.marks.push(Mark { s, at: Some(p) });
    }

    /// Breaks the line just before the parameter `s`.
    fn cut(&mut self, s: f64) {
        self.marks.push(Mark { s, at: None });
    }

    /// True when both positions lie beyond one edge of the window.
    fn hidden(&self, a: Px, b: Px) -> bool {
        let w = self.window;
        (a.0 < w[0] && b.0 < w[0]) || (a.0 > w[1] && b.0 > w[1]) || (a.1 < w[2] && b.1 < w[2]) || (a.1 > w[3] && b.1 > w[3])
    }

    /// Settles one interval: marks what lies behind its first end, up to
    /// and including its second end, or puts its halves in the queue. The
    /// first end is marked by the interval before it. Returns whether a
    /// sample was taken.
    fn settle(&mut self, span: Span, f: &mut impl FnMut(f64) -> Option<Px>) -> bool {
        let Span { sa, pa, sb, pb, depth } = span;
        let deepest = depth >= MAX_DEPTH;
        let middle = 0.5 * (sa + sb);
        let half = |sa: f64, pa: Option<Px>, sb: f64, pb: Option<Px>| Span { sa, pa, sb, pb, depth: depth + 1 };
        match (pa, pb) {
            (None, None) => false,
            (Some(a), Some(b)) => {
                if self.hidden(a, b) {
                    self.point(sb, b);
                    return false;
                }
                if self.left == 0 {
                    // No sample is left to look closer with. Above the
                    // deepest level the ends are joined; at it the interval
                    // comes from one that was not flat, and the line breaks.
                    if deepest {
                        self.cut(sb);
                    }
                    self.point(sb, b);
                    return false;
                }
                // The middle is sampled at the deepest level as well: the
                // straight half of an interval that holds a jump arrives
                // there beside the half with the jump and has to be joined.
                let pm = self.sample(middle, f);
                let flat = pm.is_some_and(|m| (m.0 - 0.5 * (a.0 + b.0)).hypot(m.1 - 0.5 * (a.1 + b.1)) <= FLATNESS);
                match pm {
                    Some(m) if flat => {
                        self.point(middle, m);
                        self.point(sb, b);
                    }
                    _ if deepest => {
                        self.cut(sb);
                        self.point(sb, b);
                    }
                    _ => {
                        self.queue.push_back(half(sa, pa, middle, pm));
                        self.queue.push_back(half(middle, pm, sb, pb));
                    }
                }
                true
            }
            (Some(_), None) => {
                if deepest || self.left == 0 {
                    self.cut(sb);
                    return false;
                }
                let pm = self.sample(middle, f);
                self.queue.push_back(half(sa, pa, middle, pm));
                if pm.is_some() {
                    self.queue.push_back(half(middle, pm, sb, None));
                }
                true
            }
            (None, Some(b)) => {
                if deepest || self.left == 0 {
                    self.cut(sb);
                    self.point(sb, b);
                    return false;
                }
                let pm = self.sample(middle, f);
                if pm.is_some() {
                    self.queue.push_back(half(sa, None, middle, pm));
                }
                self.queue.push_back(half(middle, pm, sb, pb));
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Traces y(x) for x from 0 to 100 with one pixel per unit and an
    /// allowance of samples.
    fn bounded(f: impl Fn(f64) -> Option<f64>, samples: usize) -> Vec<Px> {
        let mut trace = Trace::new(0.0, 100.0, 25, samples, [-64.0, 164.0, -64.0, 164.0]);
        let mut at = |x: f64| f(x).map(|y| (x, y));
        while trace.step(&mut at) {}
        let mut out = Vec::new();
        trace.finish(&mut out);
        out
    }

    fn run(f: impl Fn(f64) -> Option<f64>) -> Vec<Px> {
        bounded(f, usize::MAX)
    }

    fn breaks(path: &[Px]) -> usize {
        path.iter().filter(|p| p.0.is_nan()).count()
    }

    #[test]
    fn straight_lines_take_one_sample_per_interval() {
        let line = run(|x| Some(x));
        assert_eq!((line.len(), breaks(&line)), (51, 0));
        assert_eq!((line[0], line[50]), ((0.0, 0.0), (100.0, 100.0)));
    }

    #[test]
    fn jumps_and_poles_break_the_line() {
        let step = run(|x| Some(if x < 50.5 { 10.0 } else { 60.0 }));
        assert_eq!(breaks(&step), 1);

        let pole = run(|x| Some(100.0 / (x - 50.3)));
        assert!(breaks(&pole) >= 1);
        // No joined pair leads from below the window to above it.
        let across = pole.windows(2).any(|pair| pair[0].1 < -64.0 && pair[1].1 > 164.0);
        assert!(!across);
    }

    #[test]
    fn the_edge_of_the_domain_is_located() {
        let root = run(|x| (x >= 30.2).then(|| (x - 30.2).sqrt()));
        assert!(root[0].0 >= 30.2 && root[0].0 - 30.2 < 0.01, "{:?}", root[0]);
        assert_eq!(breaks(&root), 0);
        assert!(run(|_| None).is_empty());
    }

    #[test]
    fn a_spent_allowance_is_shared_along_the_stretch() {
        let wave = |x: f64| Some(50.0 + 40.0 * (x / 5.0).sin());
        let whole = run(wave);

        // The first pass of twenty six samples is taken in full; the four
        // samples left go to the first intervals of the first level.
        let scarce = bounded(wave, 30);
        assert_eq!((scarce.len(), breaks(&scarce)), (30, 0));
        assert_eq!(scarce.last().map(|p| p.0), Some(100.0));

        // One sample for every interval of the first pass halves them all,
        // and none is halved twice.
        let even = bounded(wave, 51);
        assert_eq!((even.len(), breaks(&even)), (51, 0));
        assert!(even.windows(2).all(|pair| (pair[1].0 - pair[0].0 - 2.0).abs() < 1.0e-9));
        assert!(even.len() < whole.len());
    }

    #[test]
    fn batches_take_the_samples_of_single_steps() {
        let wave = |x: f64| Some((x, 50.0 + 40.0 * (x / 5.0).sin()));
        for samples in [30, 51, usize::MAX] {
            let mut trace = Trace::new(0.0, 100.0, 25, samples, [-64.0, 164.0, -64.0, 164.0]);
            let (mut params, mut out) = (Vec::new(), Vec::new());
            loop {
                trace.wants(&mut params);
                if params.is_empty() {
                    break;
                }
                let positions: Vec<Option<Px>> = params.iter().map(|x| wave(*x)).collect();
                trace.feed(&positions);
            }
            trace.drain();
            trace.finish(&mut out);
            assert!(out == bounded(|x| wave(x).map(|p| p.1), samples), "{}", samples);
        }
    }

    #[test]
    fn a_descending_parameter_keeps_the_order_of_travel() {
        let mut trace = Trace::new(100.0, 0.0, 25, usize::MAX, [-64.0, 164.0, -64.0, 164.0]);
        let mut at = |x: f64| Some((x, if x < 50.5 { 10.0 } else { 60.0 }));
        while trace.step(&mut at) {}
        let mut out = Vec::new();
        trace.finish(&mut out);
        assert_eq!((out[0], out.last().copied()), ((100.0, 60.0), Some((0.0, 10.0))));
        // The break stands between the two levels.
        let at_break = out.iter().position(|p| p.0.is_nan()).unwrap();
        assert_eq!((out[at_break - 1].1, out[at_break + 1].1), (60.0, 10.0));
    }
}