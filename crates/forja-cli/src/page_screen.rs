use std::cell::RefCell;

use forja_platform::SurfaceHandle;
use forja_render::{Art, Frame, RenderError, WindowRenderer};
use forja_schema::TouchMark;

/// Draws in a page, which has one thread. The newest picture waits until every tick that is due has
/// been played, so a slow graphics card drops pictures and never ticks.
pub(crate) struct Screen(RefCell<Drawing>);

struct Drawing {
    renderer: WindowRenderer,
    next: Option<Picture>,
    drawn: u64,
    failure: Option<RenderError>,
}

pub(crate) struct Picture {
    pub(crate) frame: Frame,
    /// Drawn over the frame.
    pub(crate) marks: Vec<TouchMark>,
    #[expect(dead_code, reason = "a page never changes its canvas")]
    pub(crate) window: SurfaceHandle,
    /// Of the window, in pixels.
    pub(crate) size: (u32, u32),
}

impl Screen {
    pub(crate) fn start(renderer: WindowRenderer, _: SurfaceHandle) -> Self {
        Self(RefCell::new(Drawing { renderer, next: None, drawn: 0, failure: None }))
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
    pub(crate) fn show(&self, picture: Picture) {
        self.0.borrow_mut().next = Some(picture);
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
            Ok(is_shown) => drawing.drawn = drawing.drawn.saturating_add(u64::from(is_shown)),
            Err(error) => drawing.failure = Some(error),
        }
    }

    pub(crate) fn has_failed(&self) -> bool {
        self.0.borrow().failure.is_some()
    }

    /// How many pictures were shown. The last one stays in the page.
    pub(crate) fn finish(self) -> Result<u64, RenderError> {
        self.draw();
        let Drawing { drawn, failure, .. } = self.0.into_inner();
        failure.map_or(Ok(drawn), Err)
    }
}
