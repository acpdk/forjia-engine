//! The threads that wait for work, so that nobody has to start new ones in every picture.

use std::num::NonZero;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::thread;

use rayon::{ThreadPool, ThreadPoolBuilder};

/// Most threads of the physics, which go in step and wait for each other. It was measured with up to 4.
const MOST_IN_STEP: usize = 6;

/// One for each core but that of who asks, who also works.
static HELPERS: LazyLock<Option<ThreadPool>> = LazyLock::new(|| {
    let count = cores().saturating_sub(1);
    (count > 0).then(|| ThreadPoolBuilder::new().num_threads(count).build().ok()).flatten()
});

/// Only for the physics. One that is busy with something else would stop all of them.
static CREW: LazyLock<Option<Arc<ThreadPool>>> = LazyLock::new(|| {
    // One core is left to the pictures.
    let count = cores().saturating_sub(1).min(MOST_IN_STEP);
    (count > 1).then(|| ThreadPoolBuilder::new().num_threads(count).build().ok().map(Arc::new))?
});

thread_local! {
    /// This thread alone, which wakes nobody.
    static MYSELF: Option<Arc<ThreadPool>> = {
        let myself = ThreadPoolBuilder::new().num_threads(1).use_current_thread();
        myself.build().ok().map(Arc::new)
    };
}

fn cores() -> usize {
    thread::available_parallelism().map_or(1, NonZero::get)
}

/// The threads for the physics: several if `is_large` and the processor has them, or only the one that
/// asks.
pub fn crew(is_large: bool) -> Option<Arc<ThreadPool>> {
    let crew = if is_large { CREW.clone() } else { None };
    crew.or_else(|| MYSELF.with(Clone::clone))
}

/// What `part` gives in this thread and in others, of which no more than `most` are needed in all.
pub(crate) fn by_all<R: Send>(most: usize, part: impl Fn() -> Vec<R> + Sync) -> Vec<R> {
    let Some(helpers) = HELPERS.as_ref().filter(|_| most > 1) else { return part() };
    let found = Mutex::new(Vec::new());
    let keep = |some| found.lock().unwrap_or_else(PoisonError::into_inner).extend(some);
    helpers.in_place_scope(|scope| {
        for _ in 1..most.min(helpers.current_num_threads().saturating_add(1)) {
            scope.spawn(|_| keep(part()));
        }
        keep(part());
    });
    found.into_inner().unwrap_or_else(PoisonError::into_inner)
}
