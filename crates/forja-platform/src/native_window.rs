#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr::{self, NonNull};

use sdl3::video::Window;
use sdl3_sys::properties::{SDL_GetPointerProperty, SDL_LockProperties, SDL_UnlockProperties};
use sdl3_sys::video::{SDL_GetWindowProperties, SDL_PROP_WINDOW_ANDROID_WINDOW_POINTER};

#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_acquire(window: *mut c_void);
    fn ANativeWindow_release(window: *mut c_void);
}

/// Where Android lets the game draw. It stays in memory while this exists, even after the system
/// takes it off the screen.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NativeWindow(NonNull<c_void>);

impl NativeWindow {
    /// Nothing while the game is hidden.
    pub(crate) fn of(window: &Window) -> Option<Self> {
        // SAFETY: the window is open. SDL removes the property, under the same lock, before it
        // lets go of what the property names, so that is still in memory when it is acquired.
        unsafe {
            let properties = SDL_GetWindowProperties(window.raw());
            if !SDL_LockProperties(properties) {
                return None;
            }
            let name = SDL_PROP_WINDOW_ANDROID_WINDOW_POINTER;
            let address = NonNull::new(SDL_GetPointerProperty(properties, name, ptr::null_mut()));
            if let Some(address) = address {
                ANativeWindow_acquire(address.as_ptr());
            }
            SDL_UnlockProperties(properties);
            address.map(Self)
        }
    }

    pub(crate) fn address(&self) -> NonNull<c_void> {
        self.0
    }
}

// SAFETY: Android counts who uses it, from any thread, and this type never reads through it.
unsafe impl Send for NativeWindow {}
// SAFETY: as above; the type is also immutable.
unsafe impl Sync for NativeWindow {}

impl Drop for NativeWindow {
    fn drop(&mut self) {
        // SAFETY: `of` acquired it, and nothing else releases it.
        unsafe { ANativeWindow_release(self.0.as_ptr()) }
    }
}
