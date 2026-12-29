#![allow(unsafe_code)]

use sdl3_sys::thread::{SDL_SetCurrentThreadPriority, SDL_THREAD_PRIORITY_LOW};

/// Asks the system to run this thread, and those that it starts, when others leave it time. A
/// system that refuses runs it as any other.
pub fn yield_to_other_threads() {
    // SAFETY: SDL says that any thread may call it at any time.
    let _ = unsafe { SDL_SetCurrentThreadPriority(SDL_THREAD_PRIORITY_LOW) };
}
