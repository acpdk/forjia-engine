#![allow(unsafe_code)]

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, WindowHandle,
};
use sdl3::video::Window;

/// Where to draw: a window that stays open until the program ends.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceHandle {
    window: RawWindowHandle,
    display: RawDisplayHandle,
}

impl SurfaceHandle {
    /// Asks for a window that is never destroyed, because the handles have no other owner.
    pub(crate) fn new(window: &'static Window) -> Result<Self, HandleError> {
        Ok(Self {
            window: window.window_handle()?.as_raw(),
            display: window.display_handle()?.as_raw(),
        })
    }
}

// SAFETY: the handles are numbers and addresses this type never reads through. Drawing on them
// from another thread is allowed by every system, and SDL turns on the thread support of X11.
unsafe impl Send for SurfaceHandle {}
// SAFETY: as above; the type is also immutable.
unsafe impl Sync for SurfaceHandle {}

impl HasWindowHandle for SurfaceHandle {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: `new` only accepts a window that lives until the program ends.
        Ok(unsafe { WindowHandle::borrow_raw(self.window) })
    }
}

impl HasDisplayHandle for SurfaceHandle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: the window keeps SDL's connection to the display open, and it is never closed.
        Ok(unsafe { DisplayHandle::borrow_raw(self.display) })
    }
}
