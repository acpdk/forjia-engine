//! EXPERIMENT. Results of pure functions, kept by their inputs. A wrong guess of the future leaves
//! something here that nobody asks for; it can never change an answer.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

/// The bits of a [`Cut`](crate::Cut).
pub type Key = [u32; 10];

/// Most results of one kind; all are forgotten when there are more.
const MAX: usize = 8_192;

static IS_ON: AtomicBool = AtomicBool::new(false);
static AGE: AtomicU64 = AtomicU64::new(0);
static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);

thread_local! { static IS_ORACLE: Cell<bool> = const { Cell::new(false) }; }

/// Results by what they were computed from.
pub struct Memo<K, V>(Mutex<(u64, BTreeMap<K, V>)>);

impl<K: Ord, V: Clone> Memo<K, V> {
    /// An empty one.
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self(Mutex::new((0, BTreeMap::new())))
    }

    /// The result kept for `key`, or that of `make`, which runs without the lock.
    pub fn get(&self, key: K, make: impl FnOnce() -> V) -> V {
        if !IS_ON.load(Relaxed) {
            return make();
        }
        let is_real = IS_ORACLE.with(|it| !it.get());
        let age = AGE.load(Relaxed);
        let lock = || {
            let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if kept.0 != age {
                *kept = (age, BTreeMap::new());
            }
            kept
        };
        let found = lock().1.get(&key).cloned();
        if is_real {
            if found.is_some() { &HITS } else { &MISSES }.fetch_add(1, Relaxed);
        }
        found.unwrap_or_else(|| {
            let made = make();
            let mut kept = lock();
            if kept.1.len() >= MAX {
                kept.1.clear();
            }
            kept.1.insert(key, made.clone());
            made
        })
    }
}

static IS_SHARED_OUT: AtomicBool = AtomicBool::new(false);

/// Whether the pieces of one thing are computed by four threads together.
pub fn set_shared_out(is_on: bool) {
    IS_SHARED_OUT.store(is_on, Relaxed);
}

/// `make` for each number up to `count`, in order, in four threads if [`set_shared_out`] says so.
pub fn for_each_piece<T: Send>(count: usize, make: impl Fn(usize) -> T + Sync) -> Vec<T> {
    if !IS_SHARED_OUT.load(Relaxed) || IS_ORACLE.with(Cell::get) {
        return (0..count).map(make).collect();
    }
    let make = &make;
    let mut parts: Vec<Vec<T>> = std::thread::scope(|scope| {
        let work = |first: usize| move || (first..count).step_by(4).map(make).collect::<Vec<T>>();
        let others: Vec<_> = (1..4).map(|first| scope.spawn(work(first))).collect();
        let own = work(0)();
        std::iter::once(own).chain(others.into_iter().map(|it| it.join().expect("no panic"))).collect()
    });
    let mut rest: Vec<_> = parts.drain(..).map(Vec::into_iter).collect();
    (0..count).filter_map(|number| rest.get_mut(number % 4)?.next()).collect()
}

/// Whether results are kept.
pub fn set_memo(is_on: bool) {
    IS_ON.store(is_on, Relaxed);
}

/// Whether they are now.
pub fn is_memo_on() -> bool {
    IS_ON.load(Relaxed)
}

/// Forgets every result and count.
pub fn forget_all() {
    AGE.fetch_add(1, Relaxed);
    HITS.store(0, Relaxed);
    MISSES.store(0, Relaxed);
}

/// Says that this thread only guesses, so that it does not count in [`stats`].
pub fn set_oracle_thread() {
    IS_ORACLE.with(|it| it.set(true));
}

/// How often the real game found what it asked for, and how often not.
pub fn stats() -> (u64, u64) {
    (HITS.load(Relaxed), MISSES.load(Relaxed))
}
