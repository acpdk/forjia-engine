//! How each system starts a program and gives it its command line.

/// Calls `program` with its command line once the system lets it open a window, and returns the exit
/// code it chose. On iOS the process ends with that code instead, because the loop of the system
/// that `program` runs in never returns.
///
/// Call it from `main`, once.
#[cfg(not(target_os = "ios"))]
pub fn run_application(program: impl FnOnce(Vec<std::ffi::OsString>) -> u8) -> u8 {
    program(std::env::args_os().collect())
}

#[cfg(target_os = "ios")]
pub use ios::run_application;

#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
mod ios {
    use std::ffi::{OsString, c_char, c_int};
    use std::path::Path;
    use std::sync::atomic::{AtomicPtr, Ordering};

    /// The folder of the game in its package, which also has its command line, one argument by line.
    const GAME: &str = "game";
    const ARGUMENTS: &str = "arguments.txt";

    /// The `Option` that [`run_application`] keeps, or null.
    static PROGRAM: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

    /// As on the other systems. A person who taps an icon gives no command line, so it comes from
    /// the package, and the paths in it start in the folder of the game.
    pub fn run_application<F: FnOnce(Vec<OsString>) -> u8>(program: F) -> u8 {
        let mut program = Some(program);
        PROGRAM.store((&raw mut program).cast(), Ordering::Release);
        // SAFETY: SDL accepts no arguments and calls `start::<F>` on this thread before it returns,
        // while `program`, whose type is `Option<F>`, is still alive.
        let code = unsafe {
            sdl3_sys::main::SDL_RunApp(
                0,
                std::ptr::null_mut(),
                Some(start::<F>),
                std::ptr::null_mut(),
            )
        };
        u8::try_from(code).unwrap_or(1)
    }

    extern "C" fn start<F: FnOnce(Vec<OsString>) -> u8>(_: c_int, _: *mut *mut c_char) -> c_int {
        let program = PROGRAM.swap(std::ptr::null_mut(), Ordering::Acquire).cast::<Option<F>>();
        // SAFETY: null, or the address that `run_application::<F>` stored, whose value stays alive and
        // unused by it while it waits for SDL. The swap gives it to one call only.
        let program = unsafe { program.as_mut() }.and_then(Option::take);
        let code = program.map_or(1, |program| program(command_line()));
        std::process::exit(code.into())
    }

    /// SDL already works in the folder of the package.
    fn command_line() -> Vec<OsString> {
        let name = std::env::args_os().next().unwrap_or_default();
        let arguments = std::env::set_current_dir(Path::new(GAME))
            .and_then(|()| std::fs::read_to_string(ARGUMENTS))
            .unwrap_or_else(|error| {
                eprintln!("the package has no {GAME}/{ARGUMENTS}: {error}");
                String::new()
            });
        std::iter::once(name).chain(arguments.lines().map(OsString::from)).collect()
    }
}
