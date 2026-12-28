//! How each system starts a program.

/// Calls `program` once the system lets it open a window, and returns the exit code it chose. On iOS
/// the process ends with that code instead, because the loop of the system that `program` runs in
/// never returns.
///
/// Call it from `main`, once.
#[cfg(not(target_os = "ios"))]
pub fn run_application(program: impl FnOnce() -> u8) -> u8 {
    program()
}

#[cfg(target_os = "ios")]
pub use ios::run_application;

#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
mod ios {
    use std::ffi::{c_char, c_int};
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicPtr, Ordering};

    /// The `Option` that [`run_application`] keeps, or null.
    static PROGRAM: AtomicPtr<()> = AtomicPtr::new(null_mut());

    /// As on the other systems.
    pub fn run_application<F: FnOnce() -> u8>(program: F) -> u8 {
        let mut program = Some(program);
        PROGRAM.store((&raw mut program).cast(), Ordering::Release);
        // SAFETY: SDL accepts no arguments and calls `start::<F>` on this thread before it returns,
        // while `program`, whose type is `Option<F>`, is still alive.
        let code =
            unsafe { sdl3_sys::main::SDL_RunApp(0, null_mut(), Some(start::<F>), null_mut()) };
        u8::try_from(code).unwrap_or(1)
    }

    extern "C" fn start<F: FnOnce() -> u8>(_: c_int, _: *mut *mut c_char) -> c_int {
        let program = PROGRAM.swap(null_mut(), Ordering::Acquire).cast::<Option<F>>();
        // SAFETY: null, or the address that `run_application::<F>` stored, whose value stays alive and
        // unused by it while it waits for SDL. The swap gives it to one call only.
        let program = unsafe { program.as_mut() }.and_then(Option::take);
        std::process::exit(program.map_or(1, |program| program()).into())
    }
}
