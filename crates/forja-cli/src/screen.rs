use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use forja_platform::SurfaceHandle;
use forja_render::{Art, Frame, RenderError, WindowRenderer};
use forja_schema::TouchMark;

use crate::pace::{PicturePace, budget};
use crate::resolution::Resolution;
use crate::times::{Clock, PictureTimes, Shown};

/// Draws on its own thread, so that a slow graphics card never delays the input or the rules.
pub(crate) struct Screen {
    next: Arc<Next>,
    thread: JoinHandle<Result<PictureTimes, RenderError>>,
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
    /// When the devices were read for it.
    pub(crate) input_at: Duration,
    /// Pictures that its screen shows in a second, if it is known.
    pub(crate) screen_rate: Option<f64>,
}

#[derive(Default)]
struct Slot {
    /// What to load before the next picture.
    art: Option<Art>,
    picture: Option<Picture>,
    /// Whether the player could not see the game before the next picture.
    was_hidden: bool,
    is_closed: bool,
    /// When the last picture began, if nobody has asked yet.
    begun: Option<Duration>,
}

impl Screen {
    /// `renderer` draws in `window`, always every pixel if it `keeps_resolution`.
    pub(crate) fn start(
        mut renderer: WindowRenderer,
        mut window: SurfaceHandle,
        clock: Clock,
        keeps_resolution: bool,
    ) -> Self {
        let next = Arc::new(Next::default());
        let source = Arc::clone(&next);
        let thread = thread::spawn(move || {
            let (mut times, mut pace) = (PictureTimes::default(), PicturePace::default());
            let mut resolution = Resolution::default();
            loop {
                let asked = clock.now();
                let Some((art, picture, was_hidden)) = source.take(asked) else { break };
                pace.begun(clock.now(), picture.screen_rate);
                if was_hidden {
                    times.stopped();
                }
                if let Some(art) = art {
                    renderer.load(&art)?;
                    resolution.start_level();
                }
                if picture.window != window {
                    window = picture.window;
                    renderer.move_to(window.clone());
                }
                let most = renderer.resolution(&picture.frame).filter(|_| !keeps_resolution);
                let share = most.map(|most| resolution.share(most));
                renderer.limit_resolution(share.unwrap_or(1.0));
                let begun = clock.now();
                let is_drawn = renderer.draw(&picture.frame, &picture.marks, picture.size)?;
                renderer.wait()?;
                let ended = clock.now();
                renderer.present()?;
                let given_at = clock.now();
                // The next picture is chosen as late as possible, so that its input is new.
                renderer.begin()?;
                let at = clock.now();
                pace.drawn(ended, at);
                if is_drawn {
                    if let Some(most) = most {
                        let time = ended.saturating_sub(begun);
                        resolution.note(time, budget(picture.screen_rate), most);
                    }
                    let (tick, input_at) = (picture.frame.tick, picture.input_at);
                    times.note(&Shown {
                        tick,
                        input_at,
                        drawn: Some((begun, ended)),
                        resolution: share,
                        given_at,
                        at,
                    });
                }
                thread::sleep(pace.left(clock.now()));
            }
            Ok(times)
        });
        Self { next, thread }
    }

    /// Shows `picture` as soon as possible.
    pub(crate) fn show(&self, picture: Picture) {
        self.next.lock().picture = Some(picture);
        self.next.changed.notify_one();
    }

    /// When the last picture began, once.
    pub(crate) fn last_begun(&self) -> Option<Duration> {
        self.next.lock().begun.take()
    }

    /// Loads the art of another level before the next picture. Those not drawn yet are forgotten.
    pub(crate) fn load(&self, art: Art) {
        let mut slot = self.next.lock();
        (slot.art, slot.picture) = (Some(art), None);
    }

    /// Notes that the player could not see the game until now.
    pub(crate) fn note_hidden(&self) {
        self.next.lock().was_hidden = true;
    }

    /// Whether drawing failed; [`finish`](Self::finish) says why.
    pub(crate) fn has_failed(&self) -> bool {
        self.thread.is_finished()
    }

    /// Stops drawing and returns the times of the pictures that were shown.
    pub(crate) fn finish(self) -> Result<PictureTimes, RenderError> {
        self.next.lock().is_closed = true;
        self.next.changed.notify_one();
        let stopped = |_| RenderError::Gpu("the drawing thread stopped".to_string());
        self.thread.join().map_err(stopped)?
    }
}

impl Next {
    /// Waits for a picture to begin with it `now`; nothing once the screen is closed.
    fn take(&self, now: Duration) -> Option<(Option<Art>, Picture, bool)> {
        let mut slot = self.lock();
        slot.begun = Some(now);
        while slot.picture.is_none() && !slot.is_closed {
            slot = self.changed.wait(slot).unwrap_or_else(PoisonError::into_inner);
        }
        let picture = slot.picture.take()?;
        Some((slot.art.take(), picture, std::mem::take(&mut slot.was_hidden)))
    }

    /// A slot is always whole, so a thread that panicked cannot have left it half written.
    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
