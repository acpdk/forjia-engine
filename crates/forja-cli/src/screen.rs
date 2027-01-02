use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use forja_platform::SurfaceHandle;
use forja_render::{Art, Frame, RenderError, WindowRenderer};
use forja_schema::TouchMark;

use crate::pace::{PicturePace, Rate};
use crate::quality::{QualityMode, Regulator};
use crate::times::{Clock, PictureTimes, Press, Shown};

/// Draws on its own thread, so that a slow graphics card never delays the input or the rules.
pub(crate) struct Screen {
    next: Arc<Next>,
    thread: JoinHandle<Result<PictureTimes, RenderError>>,
}

/// Where pictures are drawn and shown.
pub(crate) trait Easel: Send + 'static {
    fn load(&mut self, art: &Art) -> Result<(), RenderError>;
    fn move_to(&mut self, window: SurfaceHandle);
    /// The share of the width and height at which `frame` asks to be drawn, if it may change.
    fn resolution(&self, frame: &Frame) -> Option<f32>;
    fn limit_resolution(&mut self, most: f32);
    /// Whether the last picture had work that can be shared out.
    fn had_shared_work(&self) -> bool;
    /// Draws `picture` and waits for it. False if it cannot be shown now.
    fn draw(&mut self, picture: &Picture) -> Result<bool, RenderError>;
    /// Gives the last picture to the screen.
    fn present(&mut self) -> Result<(), RenderError>;
    /// Waits until the screen can take another picture.
    fn begin(&mut self) -> Result<(), RenderError>;
}

impl Easel for WindowRenderer {
    fn load(&mut self, art: &Art) -> Result<(), RenderError> {
        self.load(art)
    }

    fn move_to(&mut self, window: SurfaceHandle) {
        self.move_to(window);
    }

    fn resolution(&self, frame: &Frame) -> Option<f32> {
        self.resolution(frame)
    }

    fn limit_resolution(&mut self, most: f32) {
        self.limit_resolution(most);
    }

    fn had_shared_work(&self) -> bool {
        self.had_shared_work()
    }

    fn draw(&mut self, picture: &Picture) -> Result<bool, RenderError> {
        let is_drawn = self.draw(&picture.frame, &picture.marks, picture.size)?;
        self.wait()?;
        Ok(is_drawn)
    }

    fn present(&mut self) -> Result<(), RenderError> {
        self.present()
    }

    fn begin(&mut self) -> Result<(), RenderError> {
        self.begin()
    }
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
    /// None without a window.
    pub(crate) window: Option<SurfaceHandle>,
    /// Of the window, in pixels.
    pub(crate) size: (u32, u32),
    /// When the devices were read for it.
    pub(crate) input_at: Duration,
    /// Those that the devices had said since the picture before.
    pub(crate) presses: Vec<Press>,
    pub(crate) rate: Rate,
}

#[derive(Default)]
struct Slot {
    /// What to load before the next picture.
    art: Option<Art>,
    picture: Option<Picture>,
    /// Those of pictures that were not drawn, which the next one shows.
    presses: Vec<Press>,
    /// Whether the player could not see the game before the next picture.
    was_hidden: bool,
    is_closed: bool,
    /// Whether no picture was drawn since the last art came.
    is_loading: bool,
    /// When the last picture began, if nobody has asked yet.
    begun: Option<Duration>,
}

impl Screen {
    /// `easel` draws in `window`, if there is one, as `mode` says.
    pub(crate) fn start(
        mut easel: impl Easel,
        mut window: Option<SurfaceHandle>,
        clock: Clock,
        mode: QualityMode,
    ) -> Self {
        let next = Arc::new(Next::default());
        let source = Arc::clone(&next);
        let thread = thread::spawn(move || {
            let (mut times, mut pace) = (PictureTimes::default(), PicturePace::default());
            let mut regulator = Regulator::new(mode);
            loop {
                let asked = clock.now();
                let Some((art, mut picture, was_hidden)) = source.take(asked) else { break };
                let rate = regulator.rate(picture.rate);
                pace.begun(clock.now(), rate);
                if was_hidden {
                    times.stopped();
                }
                let has_loaded = art.is_some();
                if let Some(art) = art {
                    easel.load(&art)?;
                    drop(art);
                    forja_platform::give_back_memory();
                    regulator.start_level();
                }
                if picture.window != window {
                    window.clone_from(&picture.window);
                    if let Some(window) = window.clone() {
                        easel.move_to(window);
                    }
                }
                let most = easel.resolution(&picture.frame);
                let share = most.map(|most| regulator.share(most));
                easel.limit_resolution(share.unwrap_or(1.0));
                picture.frame.quality.spread = regulator.spread();
                let begun = clock.now();
                let is_drawn = easel.draw(&picture)?;
                let ended = clock.now();
                easel.present()?;
                if has_loaded {
                    source.lock().is_loading = false;
                }
                let given_at = clock.now();
                // The next picture is chosen as late as possible, so that its input is new.
                easel.begin()?;
                let at = clock.now();
                pace.drawn(ended, at);
                if is_drawn {
                    let had_work = easel.had_shared_work();
                    regulator.note((ended.saturating_sub(begun), had_work), picture.rate, most);
                    let (tick, input_at) = (picture.frame.tick, picture.input_at);
                    times.note(&Shown {
                        tick,
                        input_at,
                        presses: picture.presses,
                        apart: rate.apart(),
                        wanted: Some(rate.wanted),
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
        self.next.show(picture);
    }

    /// When the last picture began, once.
    pub(crate) fn last_begun(&self) -> Option<Duration> {
        self.next.lock().begun.take()
    }

    /// Loads the art of another level before the next picture. Those not drawn yet are forgotten.
    pub(crate) fn load(&self, art: Art) {
        let mut slot = self.next.lock();
        (slot.art, slot.picture) = (Some(art), None);
        slot.is_loading = true;
    }

    /// Whether the level that came last was not drawn yet.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn is_loading(&self) -> bool {
        self.next.lock().is_loading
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
    fn show(&self, mut picture: Picture) {
        let mut slot = self.lock();
        slot.presses.append(&mut picture.presses);
        slot.picture = Some(picture);
        drop(slot);
        self.changed.notify_one();
    }

    /// Waits for a picture to begin with it `now`; nothing once the screen is closed.
    fn take(&self, now: Duration) -> Option<(Option<Art>, Picture, bool)> {
        let mut slot = self.lock();
        slot.begun = Some(now);
        while slot.picture.is_none() && !slot.is_closed {
            slot = self.changed.wait(slot).unwrap_or_else(PoisonError::into_inner);
        }
        let mut picture = slot.picture.take()?;
        picture.presses = std::mem::take(&mut slot.presses);
        Some((slot.art.take(), picture, std::mem::take(&mut slot.was_hidden)))
    }

    /// A slot is always whole, so a thread that panicked cannot have left it half written.
    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_schema::{Camera, Projection};

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_press_is_not_lost_with_a_picture_that_is_not_drawn() {
        let screen = Next::default();
        let projection = Projection::Orthographic { height: 4.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        let show = |tick: u32, presses: Vec<Press>| {
            screen.show(Picture {
                frame: Frame { tick: tick.into(), ..Frame::new(camera.clone(), [0.0; 3]) },
                marks: Vec::new(),
                window: None,
                size: (1, 1),
                input_at: tick * MS,
                presses,
                rate: Rate { wanted: 60, screen: None, tears: false },
            });
        };
        let press = |at: u32| Press { at: at * MS, read_at: at * MS };
        show(1, vec![press(1)]);
        show(2, Vec::new());
        show(3, vec![press(3)]);
        let shown = screen.take(4 * MS).map(|(_, it, _)| (it.frame.tick, it.presses));
        assert_eq!(shown, Some((3, vec![press(1), press(3)])));
        show(5, Vec::new());
        assert_eq!(screen.take(6 * MS).map(|(_, it, _)| it.presses), Some(Vec::new()), "only once");
    }
}
