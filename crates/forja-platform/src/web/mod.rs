//! The same as SDL gives, from the page of a browser. Everything runs on its only thread, so nothing
//! here waits without giving the thread back.

mod events;
mod gamepads;
pub mod page;
mod platform;
mod speakers;
mod surface;
mod time;

pub use platform::Platform;
pub use speakers::{Playback, Speakers};
pub use surface::SurfaceHandle;
pub use time::Instant;

use wasm_bindgen::JsValue;

use crate::PlatformError;

/// The text of whatever JavaScript threw.
fn failure(error: JsValue) -> PlatformError {
    PlatformError(
        error.as_string().unwrap_or_else(|| String::from(js_sys::Object::from(error).to_string())),
    )
}

fn window() -> Result<web_sys::Window, PlatformError> {
    web_sys::window().ok_or_else(|| PlatformError("the game is not in a page".to_string()))
}
