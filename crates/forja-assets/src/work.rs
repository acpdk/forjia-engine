use std::num::NonZero;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// What `work` gives for each of `items`, in their order, with every core of the processor. It
/// does one after another where a program cannot have threads, such as in a browser.
pub fn in_parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let cores = thread::available_parallelism().map_or(1, NonZero::get);
    let next = AtomicUsize::new(0);
    let take = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else { return done };
            done.push((index, work(item)));
        }
    };
    let mut done = thread::scope(|scope| {
        let others = 1..cores.min(items.len());
        // Without a thread the others do its part.
        let others = others.map_while(|_| thread::Builder::new().spawn_scoped(scope, take).ok());
        let others: Vec<_> = others.collect();
        let mut done = take();
        for other in others {
            match other.join() {
                Ok(more) => done.extend(more),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        done
    });
    done.sort_unstable_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_in_parallel_keeps_its_order() {
        let items: Vec<u32> = (0..1000).collect();
        let doubled = in_parallel(&items, |it| it * 2);
        assert!(doubled.into_iter().eq((0..1000).map(|it| it * 2)));
        assert!(in_parallel(&[0; 0], |it| *it).is_empty());
    }

    #[test]
    #[should_panic(expected = "the seventh")]
    fn a_panic_in_parallel_goes_on() {
        in_parallel(&[1, 7, 3], |it| assert!(*it != 7, "the seventh"));
    }
}
