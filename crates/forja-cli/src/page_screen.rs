use std::cell::RefCell;
use std::time::Duration;

use forja_platform::SurfaceHandle;
use forja_render::{Art, Frame, RenderError, WindowRenderer};
use forja_schema::TouchMark;

use crate::quality::QualityMode;
use crate::times::{Clock, PictureTimes, Press, Shown};

/// Time between two pictures of the slowest usual screen. A browser does not say how fast its screen is.
const APART: Duration = Duration::from_micros(16_667);

/// Draws in a page, which has one thread. The newest picture waits until every tick that is due has
/// been played, so a slow graphics card drops pictures and never ticks.
pub(crate) struct Screen(RefCell<Drawing>);

struct Drawing {
    renderer: WindowRenderer,
    next: Option<Picture>,
    /// Those that no picture showed yet.
    presses: Vec<Press>,
    times: PictureTimes,
    clock: Clock,
    failure: Option<RenderError>,
}

pub(crate) struct Picture {
    pub(crate) frame: Frame,
    /// Drawn over the frame.
    pub(crate) marks: Vec<TouchMark>,
    #[expect(dead_code, reason = "a page never changes its canvas")]
    pub(crate) window: Option<SurfaceHandle>,
    /// Of the window, in pixels.
    pub(crate) size: (u32, u32),
    /// When the devices were read for it.
    pub(crate) input_at: Duration,
    /// Those that the devices had said since the picture before.
    pub(crate) presses: Vec<Press>,
}

impl Screen {
    pub(crate) fn start(
        renderer: WindowRenderer,
        _: Option<SurfaceHandle>,
        clock: Clock,
        _: (QualityMode, bool),
    ) -> Self {
        let times = PictureTimes::default();
        Self(RefCell::new(Drawing {
            renderer,
            next: None,
            presses: Vec::new(),
            times,
            clock,
            failure: None,
        }))
    }

    /// Draws `picture` once and waits for it. The first picture of a scene may take seconds, while the
    /// browser prepares its shaders, and the game must not go on without being seen.
    pub(crate) async fn warm_up(&self, picture: &Picture) {
        let shown = {
            let drawing = &mut *self.0.borrow_mut();
            let shown = drawing.renderer.show(&picture.frame, &picture.marks, picture.size);
            drawing.failure = shown.err();
            drawing.renderer.all_shown()
        };
        shown.await;
    }

    /// Shows `picture` at the next [`Self::draw`], instead of one that was not drawn yet.
    pub(crate) fn show(&self, mut picture: Picture) {
        let drawing = &mut *self.0.borrow_mut();
        drawing.presses.append(&mut picture.presses);
        drawing.next = Some(picture);
    }

    /// Loads the art of another level. The picture not drawn yet is forgotten.
    pub(crate) fn load(&self, art: &Art) {
        let drawing = &mut *self.0.borrow_mut();
        drawing.next = None;
        if let Err(error) = drawing.renderer.load(art) {
            drawing.failure = Some(error);
        }
    }

    /// Draws the newest picture, if there is one that was not drawn.
    pub(crate) fn draw(&self) {
        let drawing = &mut *self.0.borrow_mut();
        let Some(picture) = drawing.next.take() else { return };
        match drawing.renderer.show(&picture.frame, &picture.marks, picture.size) {
            Ok(true) => {
                let (tick, at) = (picture.frame.tick, drawing.clock.now());
                drawing.times.note(&Shown {
                    tick,
                    input_at: picture.input_at,
                    presses: std::mem::take(&mut drawing.presses),
                    apart: APART,
                    drawn: None,
                    wanted: None,
                    resolution: None,
                    given_at: at,
                    at,
                });
            }
            Ok(false) => {}
            Err(error) => drawing.failure = Some(error),
        }
    }

    /// Notes that the player could not see the game until now.
    pub(crate) fn note_hidden(&self) {
        self.0.borrow_mut().times.stopped();
    }

    pub(crate) fn has_failed(&self) -> bool {
        self.0.borrow().failure.is_some()
    }

    /// The times of the pictures that were shown. The last one stays in the page.
    pub(crate) fn finish(self) -> Result<PictureTimes, RenderError> {
        self.draw();
        let Drawing { times, failure, .. } = self.0.into_inner();
        failure.map_or(Ok(times), Err)
    }
}
