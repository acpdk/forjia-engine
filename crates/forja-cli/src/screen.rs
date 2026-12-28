use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use forja_platform::SurfaceHandle;
use forja_render::{Art, Frame, RenderError, WindowRenderer};
use forja_schema::TouchMark;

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

pub(crate) struct Picture {
    pub(crate) frame: Frame,
    /// Drawn over the frame.
    pub(crate) marks: Vec<TouchMark>,
    pub(crate) window: SurfaceHandle,
    /// Of the window, in pixels.
    pub(crate) size: (u32, u32),
}

#[derive(Default)]
struct Slot {
    /// What to load before the next picture.
    art: Option<Art>,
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
            while let Some((art, picture)) = source.take() {
                if let Some(art) = art {
                    renderer.load(&art)?;
                }
                if picture.window != window {
                    window = picture.window;
                    renderer.move_to(window.clone());
                }
                let is_shown = renderer.show(&picture.frame, &picture.marks, picture.size)?;
                drawn = drawn.saturating_add(u64::from(is_shown));
            }
            Ok(drawn)
        });
        Self { next, thread }
    }

    /// Shows `picture` as soon as possible.
    pub(crate) fn show(&self, picture: Picture) {
        self.next.lock().picture = Some(picture);
        self.next.changed.notify_one();
    }

    /// Loads the art of another level before the next picture. Those not drawn yet are forgotten.
    pub(crate) fn load(&self, art: Art) {
        let mut slot = self.next.lock();
        (slot.art, slot.picture) = (Some(art), None);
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
    fn take(&self) -> Option<(Option<Art>, Picture)> {
        let mut slot = self.lock();
        while slot.picture.is_none() && !slot.is_closed {
            slot = self.changed.wait(slot).unwrap_or_else(PoisonError::into_inner);
        }
        let picture = slot.picture.take()?;
        Some((slot.art.take(), picture))
    }

    /// A slot is always whole, so a thread that panicked cannot have left it half written.
    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
