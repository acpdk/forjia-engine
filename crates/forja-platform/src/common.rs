//! What is said to and by a platform, with SDL or in a browser.

use std::fmt;

use serde::Serialize;

/// The system refused to start or to open something.
#[derive(Debug)]
pub struct PlatformError(pub(crate) String);

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PlatformError {}

/// How to open the window.
#[derive(Clone, Debug)]
pub struct WindowOptions {
    /// Text of the title bar.
    pub title: String,
    /// Width and height, in the units of the desktop.
    pub size: (u32, u32),
    /// Cover the whole screen, which also skips the desktop's own delay on most systems.
    pub fullscreen: bool,
    /// Hide the pointer and report how far the mouse travels instead of where it is.
    pub capture_mouse: bool,
    /// Hide the pointer and still report where it is, for a game that draws its own.
    pub hide_mouse: bool,
    /// Close the window with the Escape key.
    pub close_on_escape: bool,
}

/// How sound reaches the speakers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SoundOutput {
    /// The sound system, such as `pipewire`, `wasapi`, `coreaudio` or `web_audio`.
    pub driver: &'static str,
    /// Samples per second of the device; when it is not that of the mix, the system converts it.
    pub device_rate: i32,
    /// Frames the device asks for each time; the system may not grant what was requested.
    pub buffer_frames: i32,
}
