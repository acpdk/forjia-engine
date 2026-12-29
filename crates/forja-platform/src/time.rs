/// The clock that SDL gives to its events. The one of `sdl3` only has milliseconds.
#[allow(unsafe_code)]
pub(crate) fn nanoseconds() -> u64 {
    // SAFETY: it takes nothing and only reads a clock, from any thread.
    unsafe { sdl3_sys::timer::SDL_GetTicksNS() }
}
