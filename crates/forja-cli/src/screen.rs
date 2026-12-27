use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use forja_platform::SurfaceHandle;
use forja_render::{Frame, RenderError, WindowRenderer};

/// Draws on its own thread, so that a slow graphics card never delays the input or the rules.
pub(crate) struct Screen {
    next: Arc<Next>,
    thread: JoinHandle<Result<u64, RenderError>>,
}

/// The newest picture to draw. An older one that was not drawn in time is replaced.
#[derive(Default)]
struct Next {
    slot: Mutex<Slot>,
    changed: Condvar,
}

struct Picture {
    frame: Frame,
    window: SurfaceHandle,
    size: (u32, u32),
}

#[derive(Default)]
struct Slot {
    picture: Option<Picture>,
    is_closed: bool,
}

impl Screen {
    /// `renderer` draws in `window`.
    pub(crate) fn start(mut renderer: WindowRenderer, mut window: SurfaceHandle) -> Self {
        let next = Arc::new(Next::default());
        let source = Arc::clone(&next);
        let thread = thread::spawn(move || {
            let mut drawn = 0_u64;
            while let Some(picture) = source.take() {
                if picture.window != window {
                    window = picture.window;
                    renderer.move_to(window.clone());
                }
                let is_shown = renderer.show(&picture.frame, picture.size)?;
                drawn = drawn.saturating_add(u64::from(is_shown));
            }
            Ok(drawn)
        });
        Self { next, thread }
    }

    /// Shows `frame` as soon as possible in `window`, of `size` pixels.
    pub(crate) fn show(&self, frame: Frame, window: SurfaceHandle, size: (u32, u32)) {
        self.next.lock().picture = Some(Picture { frame, window, size });
        self.next.changed.notify_one();
    }

    /// Whether drawing failed; [`finish`](Self::finish) says why.
    pub(crate) fn has_failed(&self) -> bool {
        self.thread.is_finished()
    }

    /// Stops drawing and returns how many pictures were shown.
    pub(crate) fn finish(self) -> Result<u64, RenderError> {
        self.next.lock().is_closed = true;
        self.next.changed.notify_one();
        let stopped = |_| RenderError::Gpu("the drawing thread stopped".to_string());
        self.thread.join().map_err(stopped)?
    }
}

impl Next {
    /// Waits for a picture; nothing once the screen is closed.
    fn take(&self) -> Option<Picture> {
        let mut slot = self.lock();
        while slot.picture.is_none() && !slot.is_closed {
            slot = self.changed.wait(slot).unwrap_or_else(PoisonError::into_inner);
        }
        slot.picture.take()
    }

    /// A slot is always whole, so a thread that panicked cannot have left it half written.
    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
