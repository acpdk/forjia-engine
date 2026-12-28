#![allow(unsafe_code)]

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    WebWindowHandle, WindowHandle,
};

/// The canvas has it in its attribute `data-raw-handle`, by which others find it.
pub(crate) const CANVAS_NUMBER: u32 = 1;

/// Where to draw: the canvas of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfaceHandle(pub(crate) ());

impl HasWindowHandle for SurfaceHandle {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = RawWindowHandle::Web(WebWindowHandle::new(CANVAS_NUMBER));
        // SAFETY: the handle is a number, not an address. The canvas stays in the page.
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

impl HasDisplayHandle for SurfaceHandle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::web())
    }
}
