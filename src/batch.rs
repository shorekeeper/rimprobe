//! Samples of one expression that do not depend on each other, taken beside
//! each other on the threads of a pool.
//!
//! A batch is cut into chunks whose length follows from the number of its
//! samples alone. A chunk is taken by one thread in order, with a sampler
//! of that thread, and may spend its share of what the budget holds when
//! the batch begins. What a batch comes to therefore does not depend on the
//! number of threads that took it.
//!
//! The calling thread takes chunks itself, and threads of the pool join in
//! when they are free, so a batch is taken whether or not one is.
//!
//! The flag that calls a batch off is looked at before every chunk and
//! every sample, and inside a sample wherever the evaluator counts its
//! budget; see `calc::eval::Limits`.
//!
//! The graph and the scene both sample through here: the points of a curve,
//! the lattice of a relation, the grid of a surface and the colours of a
//! row.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::calc::eval::{Limits, Sampler, Session, Spending, Tables};
use crate::pool::{Pool, Stop};

/// Failure with the byte offset in the sampled source it belongs to, when
/// it has one.
pub type Fault = (Option<usize>, String);

/// Who takes samples besides the calling thread, and the flag that calls
/// the work off.
#[derive(Clone, Copy)]
pub struct Crew<'a> {
    pub pool: &'a Pool,
    pub stop: &'a Stop,
}

/// The samples of a batch in order, and the first reason one of them had
/// no value.
pub struct Batch<T> {
    pub values: Vec<T>,
    pub fault: Option<Fault>,
}

/// Samples of one chunk with what taking them made of its account.
struct Part<T> {
    chunk: usize,
    values: Vec<T>,
    spending: Spending,
    fault: Option<Fault>,
}

/// Takes `count` samples of an expression with the variables `names`.
///
/// `take` is handed the sampler of its thread, the index of a sample and
/// the place the first reason a sample of its chunk had no value is kept
/// at; it returns what stands for a sample without a value itself. Of the
/// reasons the one of the earliest chunk is returned beside the samples.
/// What the chunks spent leaves `spending`. Returns `None` when
/// `crew.stop` was set before every chunk was claimed. Fails when a thread
/// cannot make a sampler or stopped.
#[allow(clippy::too_many_arguments)]
pub fn sample<'a, T: Send>(
    session: &'a Session,
    tables: &'a dyn Tables,
    source: &str,
    names: &[&str],
    count: usize,
    spending: &mut Spending,
    crew: Crew<'a>,
    take: &(dyn Fn(&Sampler<'a>, usize, &mut Option<Fault>) -> T + Sync),
) -> Result<Option<Batch<T>>, Fault> {
    if count == 0 {
        return Ok(Some(Batch { values: Vec::new(), fault: None }));
    }
    // Small enough for the threads to share a batch evenly, large enough
    // for a cheap expression not to be all bookkeeping.
    let size = (count / 64).clamp(1, 256);
    let chunks = count.div_ceil(size);
    let held = spending.left() as u64;
    let next = AtomicUsize::new(0);
    let gathered: Mutex<Result<Vec<Part<T>>, Fault>> = Mutex::new(Ok(Vec::new()));

    // Every thread that joins in claims chunks until none is left.
    let run = || {
        let claim = || -> Result<Vec<Part<T>>, Fault> {
            // The budget stated here is replaced chunk by chunk below; the
            // flag is what the limits are for.
            let limits = Limits::line(crew.stop.flag());
            let sampler =
                session.sampler_within(source, names, tables, limits).map_err(|error| (None, error.message))?;
            let mut parts = Vec::new();
            while !crew.stop.is_set() {
                let chunk = next.fetch_add(1, Ordering::Relaxed);
                if chunk >= chunks {
                    break;
                }
                let (from, to) = (chunk * size, ((chunk + 1) * size).min(count));
                sampler.resume(Spending::granted((held * (to - from) as u64 / count as u64) as u32));
                let mut fault = None;
                let values: Vec<T> = (from..to).map(|k| take(&sampler, k, &mut fault)).collect();
                parts.push(Part { chunk, values, spending: sampler.spending(), fault });
            }
            Ok(parts)
        };
        let outcome = claim();
        let mut all = gathered.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match outcome {
            Ok(mut theirs) => {
                if let Ok(ours) = all.as_mut() {
                    ours.append(&mut theirs);
                }
            }
            Err(fault) => {
                if all.is_ok() {
                    *all = Err(fault);
                }
            }
        }
    };
    // The calling thread is one of the pool when the batch is taken by a
    // task, so one thread fewer is asked to help.
    let helpers = crew.pool.threads().saturating_sub(1).min(chunks - 1);
    if !crew.pool.assist(helpers, &run) {
        return Err((None, "a sampling thread stopped".to_string()));
    }
    let mut parts = gathered.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner())?;
    if parts.len() < chunks {
        return Ok(None);
    }

    parts.sort_by_key(|part| part.chunk);
    let mut batch = Batch { values: Vec::with_capacity(count), fault: None };
    for part in parts {
        batch.values.extend(part.values);
        spending.absorb(part.spending);
        if batch.fault.is_none() {
            batch.fault = part.fault;
        }
    }
    Ok(Some(batch))
}