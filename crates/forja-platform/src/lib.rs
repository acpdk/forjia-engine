//! The window, every input device and the speakers, through SDL3. No other crate names
//! SDL, and no other crate contains `unsafe` code.
//!
//! [`Platform`] talks to SDL. [`ControlState`] and [`ControlMap`] turn what the devices say into
//! the actions and axes of a game; they are plain data, tested without any device.

mod application;
mod control;
mod device;
mod haptics;
mod map;
#[cfg(target_os = "android")]
mod native_window;
mod platform;
mod pulse;
mod speakers;
mod state;
mod surface;
mod touch;

pub use application::run_application;
pub use control::Control;
pub use device::{Device, DeviceKind};
pub use map::ControlMap;
pub use platform::{Platform, PlatformError, WindowOptions};
pub use speakers::{Playback, SoundOutput, Speakers};
pub use state::ControlState;
pub use surface::SurfaceHandle;
pub use touch::TouchPad;
