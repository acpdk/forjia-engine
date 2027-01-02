//! The window, every input device and the speakers: through SDL3, or in a browser through its page.
//! No other crate names SDL or the page, and no other crate contains `unsafe` code.
//!
//! [`Platform`] talks to the system. [`ControlState`] and [`ControlMap`] turn what the devices say
//! into the actions and axes of a game; they are plain data, tested without any device.

#[cfg(not(target_arch = "wasm32"))]
mod application;
mod common;
mod control;
#[cfg(not(target_arch = "wasm32"))]
mod device;
#[cfg(not(target_arch = "wasm32"))]
mod haptics;
mod map;
#[cfg(not(target_arch = "wasm32"))]
mod memory;
mod names;
#[cfg(target_os = "android")]
mod native_window;
#[cfg(not(target_arch = "wasm32"))]
mod platform;
mod pulse;
#[cfg(not(target_arch = "wasm32"))]
mod speakers;
mod state;
#[cfg(not(target_arch = "wasm32"))]
mod surface;
#[cfg(not(target_arch = "wasm32"))]
mod threads;
#[cfg(not(target_arch = "wasm32"))]
mod time;
mod touch;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
pub use application::run_application;
pub use common::{PlatformError, SoundOutput, WindowOptions};
pub use control::Control;
#[cfg(not(target_arch = "wasm32"))]
pub use device::{Device, DeviceKind};
pub use map::ControlMap;
#[cfg(not(target_arch = "wasm32"))]
pub use memory::give_back_memory;
#[cfg(not(target_arch = "wasm32"))]
pub use platform::Platform;
#[cfg(not(target_arch = "wasm32"))]
pub use speakers::{Playback, Speakers};
pub use state::ControlState;
#[cfg(not(target_arch = "wasm32"))]
pub use surface::SurfaceHandle;
#[cfg(not(target_arch = "wasm32"))]
pub use threads::yield_to_other_threads;
pub use touch::TouchPad;
#[cfg(target_arch = "wasm32")]
pub use web::{Instant, Platform, Playback, Speakers, SurfaceHandle, page};
