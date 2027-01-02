//! Reads the files of a game. A computer or a phone has them on its disk. A browser has no disk, so
//! the page brings them all before the game starts, and they are read from memory.

#![forbid(unsafe_code)]

#[cfg(not(target_arch = "wasm32"))]
mod disk;
#[cfg(not(target_arch = "wasm32"))]
mod kept;
#[cfg(any(target_arch = "wasm32", test))]
mod memory;

#[cfg(not(target_arch = "wasm32"))]
pub use disk::{is_inside, read};
#[cfg(not(target_arch = "wasm32"))]
pub use kept::{folder as kept_folder, keep, read_kept};
#[cfg(target_arch = "wasm32")]
pub use memory::{is_inside, keep, read};

fn too_large(limit: u64) -> std::io::Error {
    let reason = format!("larger than the limit of {limit} bytes");
    std::io::Error::new(std::io::ErrorKind::FileTooLarge, reason)
}
