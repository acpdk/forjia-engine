#![allow(unsafe_code)]

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, WindowHandle,
};
use sdl3::video::Window;

/// Where to draw: a window that stays open until the program ends. A phone may give it another
/// place to draw after it was hidden; [`Platform::surface`](crate::Platform::surface) says which.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfaceHandle {
    window: RawWindowHandle,
    display: RawDisplayHandle,
    /// Keeps `window` in memory: Android's own window does not live until the program ends.
    #[cfg(target_os = "android")]
    _owner: std::sync::Arc<crate::native_window::NativeWindow>,
}

impl SurfaceHandle {
    /// Asks for a window that is never destroyed, because the handles have no other owner.
    pub(crate) fn new(window: &'static Window) -> Result<Self, HandleError> {
        let display = window.display_handle()?.as_raw();
        #[cfg(target_os = "android")]
        {
            let owner =
                crate::native_window::NativeWindow::of(window).ok_or(HandleError::Unavailable)?;
            let window = raw_window_handle::AndroidNdkWindowHandle::new(owner.address()).into();
            Ok(Self { window, display, _owner: std::sync::Arc::new(owner) })
        }
        #[cfg(not(target_os = "android"))]
        Ok(Self { window: window.window_handle()?.as_raw(), display })
    }
}

// SAFETY: the handles are numbers and addresses this type never reads through. Drawing on them
// from another thread is allowed by every system, and SDL turns on the thread support of X11.
unsafe impl Send for SurfaceHandle {}
// SAFETY: as above; the type is also immutable.
unsafe impl Sync for SurfaceHandle {}

impl HasWindowHandle for SurfaceHandle {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: `new` only accepts a window that lives until the program ends, and on Android
        // `_owner` keeps what the handle names.
        Ok(unsafe { WindowHandle::borrow_raw(self.window) })
    }
}

impl HasDisplayHandle for SurfaceHandle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: the window keeps SDL's connection to the display open, and it is never closed.
        Ok(unsafe { DisplayHandle::borrow_raw(self.display) })
    }
}
