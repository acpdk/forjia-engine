//! Shares work out among the cores of the processor, with the same result whatever their number.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

thread_local! {
    /// Whether this thread works alone, and what tells it that somebody waits for the result.
    static ALONE: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Does `work` in this thread alone, to leave the other cores of the processor to the game. Once
/// `is_urgent`, what is left of it uses all of them.
pub fn in_the_background<R>(is_urgent: &Arc<AtomicBool>, work: impl FnOnce() -> R) -> R {
    let before = ALONE.replace(Some(Arc::clone(is_urgent)));
    let done = work();
    ALONE.replace(before);
    done
}

/// What `work` gives for each of `items`, in their order, with every core of the processor. It
/// does one after another where a program cannot have threads, such as in a browser.
pub fn in_parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let take = || {
        let index = next.fetch_add(1, Ordering::Relaxed);
        items.get(index).map(|item| (index, work(item)))
    };
    let mut done = Vec::with_capacity(items.len());
    if let Some(is_urgent) = ALONE.with_borrow(Clone::clone) {
        while !is_urgent.load(Ordering::Relaxed) {
            let Some(one) = take() else { break };
            done.push(one);
        }
    }
    let cores = thread::available_parallelism().map_or(1, NonZero::get);
    let left = items.len().saturating_sub(done.len());
    thread::scope(|scope| {
        let all = || std::iter::from_fn(take).collect::<Vec<_>>();
        let others = 1..cores.min(left);
        // Without a thread the others do its part.
        let others = others.map_while(|_| thread::Builder::new().spawn_scoped(scope, all).ok());
        let others: Vec<_> = others.collect();
        done.extend(all());
        for other in others {
            match other.join() {
                Ok(more) => done.extend(more),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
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
    fn work_in_the_background_has_one_thread_until_it_is_urgent() {
        let is_urgent = Arc::new(AtomicBool::new(false));
        let me = thread::current().id();
        let items: Vec<u32> = (0..100).collect();
        let (first, last) = in_the_background(&is_urgent, || {
            let first = in_parallel(&items, |it| (*it, thread::current().id()));
            let last = in_parallel(&items, |it| {
                is_urgent.store(*it >= 50, Ordering::Relaxed);
                *it
            });
            (first, last)
        });
        assert!(first.into_iter().eq(items.iter().map(|it| (*it, me))));
        assert_eq!(last, items);
        assert!(ALONE.with_borrow(Option::is_none));
    }

    #[test]
    #[should_panic(expected = "the seventh")]
    fn a_panic_in_parallel_goes_on() {
        in_parallel(&[1, 7, 3], |it| assert!(*it != 7, "the seventh"));
    }
}
