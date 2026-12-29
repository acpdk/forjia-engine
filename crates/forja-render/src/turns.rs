//! The software graphics device of Windows ends the program with an access violation when several
//! threads use one each at the same time (<https://github.com/gfx-rs/wgpu/issues/11159>), so there
//! they take turns.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};

/// The thread whose turn it is, and how many times it has taken it.
type Holder = Option<(ThreadId, u32)>;

static HOLDER: Mutex<Holder> = Mutex::new(None);
static IS_FREE: Condvar = Condvar::new();

/// While it lives, the other threads wait for their turn. The same thread may take it again.
pub(crate) struct Turn {
    is_taken: bool,
}

impl Turn {
    /// Looking for a device also opens the software one, so on Windows this always waits.
    pub(crate) fn to_open() -> Self {
        Self::take(cfg!(windows))
    }

    pub(crate) fn take(is_needed: bool) -> Self {
        if is_needed {
            enter();
        }
        Self { is_taken: is_needed }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if self.is_taken {
            leave();
        }
    }
}

/// Whether the device of `adapter` fails when others work at the same time.
pub(crate) fn are_needed(adapter: &wgpu::AdapterInfo) -> bool {
    adapter.backend == wgpu::Backend::Dx12 && adapter.device_type == wgpu::DeviceType::Cpu
}

/// The first field of what closes a device: it waits for the turn, and [`Closed`] ends it.
pub(crate) struct Closing(pub(crate) bool);

impl Drop for Closing {
    fn drop(&mut self) {
        if self.0 {
            enter();
        }
    }
}

/// The last field of what has a [`Closing`], with the same value.
pub(crate) struct Closed(pub(crate) bool);

impl Drop for Closed {
    fn drop(&mut self) {
        if self.0 {
            leave();
        }
    }
}

fn holder() -> MutexGuard<'static, Holder> {
    HOLDER.lock().unwrap_or_else(PoisonError::into_inner)
}

fn enter() {
    let me = thread::current().id();
    let is_of_another = |holder: &mut Holder| holder.is_some_and(|(thread, _)| thread != me);
    let waited = IS_FREE.wait_while(holder(), is_of_another);
    let mut holder = waited.unwrap_or_else(PoisonError::into_inner);
    let times = holder.map_or(0, |(_, times)| times);
    *holder = Some((me, times.saturating_add(1)));
}

fn leave() {
    let mut holder = holder();
    *holder = holder.and_then(|(thread, times)| Some((thread, times.checked_sub(1)?)));
    if holder.is_some_and(|(_, times)| times == 0) {
        *holder = None;
        IS_FREE.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn only_one_thread_has_the_turn_and_it_may_take_it_again() {
        let inside = AtomicU32::new(0);
        let work = || {
            for _ in 0..50 {
                let closing = Closing(true);
                let closed = Closed(true);
                {
                    let _turn = Turn::take(true);
                    let _again = Turn::take(true);
                    assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0);
                    thread::yield_now();
                    inside.fetch_sub(1, Ordering::SeqCst);
                }
                drop(closing);
                assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0);
                thread::yield_now();
                inside.fetch_sub(1, Ordering::SeqCst);
                drop(closed);
            }
        };
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(work);
            }
        });
        assert_eq!(*holder(), None);
    }
}
