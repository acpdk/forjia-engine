//! Shares work out among the cores of the processor, with the same result whatever their number.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

#[cfg(not(target_arch = "wasm32"))]
mod threads;

#[cfg(not(target_arch = "wasm32"))]
pub use threads::crew;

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
    each_in_parallel(items.iter().collect(), work)
}

/// The same as [`in_parallel`] with items that `work` keeps or changes.
pub fn each_in_parallel<T: Send, R: Send>(items: Vec<T>, work: impl Fn(T) -> R + Sync) -> Vec<R> {
    let count = items.len();
    let next = Mutex::new(items.into_iter().enumerate());
    let take = || {
        // The lock ends here, before the work.
        let (index, item) = next.lock().unwrap_or_else(PoisonError::into_inner).next()?;
        Some((index, work(item)))
    };
    let mut done = Vec::with_capacity(count);
    if let Some(is_urgent) = ALONE.with_borrow(Clone::clone) {
        while !is_urgent.load(Ordering::Relaxed) {
            let Some(one) = take() else { break };
            done.push(one);
        }
    }
    let left = count.saturating_sub(done.len());
    let all = || std::iter::from_fn(take).collect::<Vec<_>>();
    #[cfg(not(target_arch = "wasm32"))]
    done.extend(threads::by_all(left, all));
    #[cfg(target_arch = "wasm32")]
    done.extend(all());
    done.sort_unstable_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    #[test]
    fn work_in_parallel_keeps_its_order() {
        let items: Vec<u32> = (0..1000).collect();
        let doubled = in_parallel(&items, |it| it * 2);
        assert!(doubled.into_iter().eq((0..1000).map(|it| it * 2)));
        assert!(in_parallel(&[0; 0], |it| *it).is_empty());
    }

    #[test]
    fn work_in_parallel_changes_each_item_once() {
        let mut numbers: Vec<u32> = (0..1000).collect();
        let before = each_in_parallel(numbers.iter_mut().collect(), |it| {
            *it += 1;
            *it - 1
        });
        assert!(before.into_iter().eq(0..1000));
        assert!(numbers.into_iter().eq(1..1001));
    }

    #[test]
    fn work_in_parallel_inside_other_work_ends() {
        let rows: Vec<u32> = (0..64).collect();
        let sums = in_parallel(&rows, |row| {
            in_parallel(&rows, |column| row * column).into_iter().sum::<u32>()
        });
        assert!(sums.into_iter().eq((0..64).map(|row| row * 2016)));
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
