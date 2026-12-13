//! Threads that outlive a frame, for the evaluation the views ask for.
//!
//! A pool is made once and kept; its threads sleep between jobs. It is used
//! in two ways.
//!
//! `spawn` hands over a job that owns everything it reads and returns a
//! `Task`, through which the result is asked for later. The job may run for
//! longer than the frame that asked for it. Dropping the task tells the job
//! to stop: one that has not begun is never run, and one that has begun
//! sees the `Stop` it was handed and decides for itself where to give up.
//!
//! `assist` lets threads of the pool join work that borrows from the
//! caller. The caller does the work as well, so it is done whether or not a
//! thread is free, and `assist` returns once nobody is left inside it. The
//! work is one function that every thread calls once; how the threads share
//! it out among themselves is for that function to say.
//!
//! A pool without threads runs a spawned job on the thread that spawns it,
//! before `spawn` returns, and `assist` on the caller alone.
//!
//! Jobs are taken in the order they were handed over. A job that panics
//! takes neither its thread nor the pool down: a task reports it as lost
//! and `assist` returns false.
//!
//! Dropping the pool lets its threads finish the jobs handed over so far and
//! leave. They are not waited for, because the last owner of a pool may be a
//! job that runs on one of them.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

/// Stack of a thread of the pool in bytes. The evaluator bounds its own
/// recursion at 640 KiB below the entry of an evaluation, which has to fit
/// with room to spare.
const WORKER_STACK: usize = 2 * 1024 * 1024;

type Job = Box<dyn FnOnce() + Send + 'static>;

/// Locks a mutex whether or not a thread panicked while it held the lock.
/// Every state kept under a lock here is valid between any two statements.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Jobs that wait for a thread, and whether the pool was dropped.
struct Queue {
    state: Mutex<(VecDeque<Job>, bool)>,
    ready: Condvar,
}

/// Body of a thread of the pool: runs jobs until the pool is dropped and no
/// job is left.
fn serve(queue: &Queue) {
    loop {
        let job = {
            let mut state = lock(&queue.state);
            loop {
                if let Some(job) = state.0.pop_front() {
                    break Some(job);
                }
                if state.1 {
                    break None;
                }
                state = queue.ready.wait(state).unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        match job {
            // The jobs made here catch their own panics; this guards the
            // thread against one that does not.
            Some(job) => drop(catch_unwind(AssertUnwindSafe(job))),
            None => return,
        }
    }
}

/// Flag that tells a job its result is no longer wanted.
pub struct Stop(AtomicBool);

impl Stop {
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// The flag itself, for code that is called off without knowing the
    /// pool, such as the evaluator.
    pub fn flag(&self) -> &AtomicBool {
        &self.0
    }
}

/// What a task has come to.
pub enum Outcome<T> {
    /// The job has not finished.
    Pending,
    Done(T),
    /// There is no result: the job panicked, was stopped before it began,
    /// or its result was handed out before.
    Lost,
}

struct Slot<T> {
    state: Mutex<Outcome<T>>,
    done: Condvar,
    stop: Stop,
}

/// Handle of a spawned job. The result is handed out once. Dropping the
/// handle sets the `Stop` of the job.
pub struct Task<T> {
    slot: Arc<Slot<T>>,
}

impl<T> Task<T> {
    /// The result when the job has finished, without waiting.
    pub fn poll(&self) -> Outcome<T> {
        let mut state = lock(&self.slot.state);
        match *state {
            Outcome::Pending => Outcome::Pending,
            _ => std::mem::replace(&mut *state, Outcome::Lost),
        }
    }

    /// Waits for the job until the moment `until`; without one, until it
    /// has finished.
    pub fn wait(&self, until: Option<Instant>) -> Outcome<T> {
        let mut state = lock(&self.slot.state);
        while matches!(*state, Outcome::Pending) {
            state = match until {
                None => self.slot.done.wait(state).unwrap_or_else(|poisoned| poisoned.into_inner()),
                Some(at) => {
                    let left = at.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Outcome::Pending;
                    }
                    self.slot.done.wait_timeout(state, left).unwrap_or_else(|poisoned| poisoned.into_inner()).0
                }
            };
        }
        std::mem::replace(&mut *state, Outcome::Lost)
    }
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.slot.stop.0.store(true, Ordering::Relaxed);
    }
}

/// Who is inside the work of one `assist` call.
struct Gate {
    /// The caller has left its own share of the work; no helper may begin.
    closed: bool,
    /// Helpers inside the work.
    active: usize,
    /// A helper panicked.
    broken: bool,
}

/// What the helpers of one `assist` call share with the caller.
///
/// `work` points at a function that lives on the stack of the caller, with
/// its lifetime erased so that a queued job can hold it. The pointer is
/// read only by a helper that counted itself in under the lock while the
/// gate was open, and the caller does not leave `assist` while a helper is
/// counted in. A helper that comes later finds the gate closed and never
/// touches the pointer. That is what makes handing the structure to other
/// threads sound although a raw pointer is in it; the function behind the
/// pointer is `Sync` by its type.
struct Shared {
    gate: Mutex<Gate>,
    idle: Condvar,
    work: *const (dyn Fn() + Sync + 'static),
}

unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Shared {
    /// Body of a helper job.
    fn help(&self) {
        {
            let mut gate = lock(&self.gate);
            if gate.closed {
                return;
            }
            gate.active += 1;
        }
        // Counted in: the caller is held in `assist` until the count below
        // is taken back, so the function is alive.
        let work = unsafe { &*self.work };
        let whole = catch_unwind(AssertUnwindSafe(|| work())).is_ok();
        let mut gate = lock(&self.gate);
        gate.active -= 1;
        gate.broken |= !whole;
        self.idle.notify_all();
    }
}

/// Closes the gate and waits for the helpers inside when it is dropped,
/// which happens when the caller returns from its share of the work and
/// when it unwinds out of it.
struct Closing<'a>(&'a Shared);

impl Drop for Closing<'_> {
    fn drop(&mut self) {
        let mut gate = lock(&self.0.gate);
        gate.closed = true;
        while gate.active > 0 {
            gate = self.0.idle.wait(gate).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

/// The pointer `Shared` holds for a borrowed function. Only the lifetime
/// bound of the pointer type changes; see `Shared` for when it is read.
fn erase<'a>(work: &'a (dyn Fn() + Sync + 'a)) -> *const (dyn Fn() + Sync + 'static) {
    let raw: *const (dyn Fn() + Sync + 'a) = work;
    unsafe { std::mem::transmute::<*const (dyn Fn() + Sync + 'a), *const (dyn Fn() + Sync + 'static)>(raw) }
}

pub struct Pool {
    queue: Arc<Queue>,
    /// Threads that were started.
    threads: usize,
}

impl Pool {
    /// Pool of `threads` threads. A thread the system refuses to start is
    /// done without; `threads` tells how many there are.
    pub fn new(threads: usize) -> Pool {
        let queue = Arc::new(Queue { state: Mutex::new((VecDeque::new(), false)), ready: Condvar::new() });
        let mut started = 0;
        for n in 0..threads {
            let theirs = Arc::clone(&queue);
            let builder = std::thread::Builder::new().name(format!("compute {}", n + 1)).stack_size(WORKER_STACK);
            started += builder.spawn(move || serve(&theirs)).is_ok() as usize;
        }
        Pool { queue, threads: started }
    }

    /// Threads of the pool.
    pub fn threads(&self) -> usize {
        self.threads
    }

    fn push(&self, job: Job) {
        lock(&self.queue.state).0.push_back(job);
        self.queue.ready.notify_one();
    }

    /// Hands a job over and returns the handle of its result. The job is
    /// given the flag that is set when the handle is dropped.
    pub fn spawn<T, F>(&self, work: F) -> Task<T>
    where
        T: Send + 'static,
        F: FnOnce(&Stop) -> T + Send + 'static,
    {
        let slot = Arc::new(Slot {
            state: Mutex::new(Outcome::Pending),
            done: Condvar::new(),
            stop: Stop(AtomicBool::new(false)),
        });
        let theirs = Arc::clone(&slot);
        let job = move || {
            let outcome = if theirs.stop.is_set() {
                Outcome::Lost
            } else {
                match catch_unwind(AssertUnwindSafe(|| work(&theirs.stop))) {
                    Ok(value) => Outcome::Done(value),
                    Err(_) => Outcome::Lost,
                }
            };
            *lock(&theirs.state) = outcome;
            theirs.done.notify_all();
        };
        if self.threads == 0 {
            job();
        } else {
            self.push(Box::new(job));
        }
        Task { slot }
    }

    /// Calls `work` on the calling thread and on up to `helpers` threads of
    /// the pool, and returns when none of them is inside it any more. A
    /// helper that finds no thread free before the caller has returned from
    /// its own call is not run. Returns false when a helper panicked; a
    /// panic of the caller goes on once the helpers have left.
    pub fn assist(&self, helpers: usize, work: &(dyn Fn() + Sync)) -> bool {
        let helpers = helpers.min(self.threads);
        if helpers == 0 {
            work();
            return true;
        }
        let shared = Arc::new(Shared {
            gate: Mutex::new(Gate { closed: false, active: 0, broken: false }),
            idle: Condvar::new(),
            work: erase(work),
        });
        for _ in 0..helpers {
            let theirs = Arc::clone(&shared);
            self.push(Box::new(move || theirs.help()));
        }
        let guard = Closing(&*shared);
        work();
        drop(guard);
        let whole = !lock(&shared.gate).broken;
        whole
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        lock(&self.queue.state).1 = true;
        self.queue.ready.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn tasks_hand_their_result_out_once() {
        let pool = Pool::new(2);
        let task = pool.spawn(|_| 6 * 7);
        assert!(matches!(task.wait(None), Outcome::Done(42)));
        assert!(matches!(task.poll(), Outcome::Lost));

        // Without threads the job has run when `spawn` returns.
        let inline = Pool::new(0);
        assert_eq!(inline.threads(), 0);
        assert!(matches!(inline.spawn(|_| 1).poll(), Outcome::Done(1)));
    }

    #[test]
    fn a_dropped_task_that_has_not_begun_is_not_run() {
        let pool = Pool::new(1);
        let (release, held) = std::sync::mpsc::channel::<()>();
        let first = pool.spawn(move |_| {
            let _ = held.recv();
        });
        let ran = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&ran);
        drop(pool.spawn(move |_| flag.store(true, Ordering::SeqCst)));
        release.send(()).unwrap();
        assert!(matches!(first.wait(None), Outcome::Done(())));
        // The one thread passes the dropped job over before it takes this one.
        assert!(matches!(pool.spawn(|_| ()).wait(None), Outcome::Done(())));
        assert!(!ran.load(Ordering::SeqCst));
    }

    #[test]
    fn helpers_join_work_that_borrows_from_the_caller() {
        let pool = Pool::new(3);
        let (next, sum) = (AtomicUsize::new(0), AtomicUsize::new(0));
        // Every thread takes numbers until none is left.
        let work = || loop {
            let k = next.fetch_add(1, Ordering::SeqCst);
            if k >= 1000 {
                break;
            }
            sum.fetch_add(k, Ordering::SeqCst);
        };
        assert!(pool.assist(2, &work));
        assert_eq!(sum.load(Ordering::SeqCst), 499_500);

        // Without threads the caller does all of it.
        let calls = AtomicUsize::new(0);
        assert!(Pool::new(0).assist(4, &|| {
            calls.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}