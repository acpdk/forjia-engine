use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use forja_schema::{Forces, TouchMark};
use js_sys::Promise;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::HtmlCanvasElement;

use super::events::{Inbox, Moment, Said, listen};
use super::gamepads::Gamepads;
use super::speakers::{Feed, Speakers};
use super::surface::{CANVAS_NUMBER, SurfaceHandle};
use super::{failure, window};
use crate::choices::{Choices, Pointed, WindowBox};
use crate::names::KEYS;
use crate::state::KEYBOARD_AND_MOUSE;
use crate::touch::{FingerId, Screen};
use crate::{Control, ControlState, PlatformError, TouchPad, WindowOptions};

/// The number of the only touch screen.
const TOUCH_SCREEN: u64 = 1;

/// SDL's number of the left button of the mouse.
const LEFT: u8 = 1;

/// The page and every device that it tells about.
pub struct Platform {
    window: web_sys::Window,
    canvas: Option<HtmlCanvasElement>,
    inbox: Rc<RefCell<Inbox>>,
    gamepads: Gamepads,
    controls: ControlState,
    touch: TouchPad,
    choices: Choices,
    /// Whether the player seems to use a touch screen.
    has_touch: bool,
    /// The part of a notch that the wheel turned already.
    scrolled: f32,
    speakers: Rc<RefCell<Option<Rc<RefCell<Feed>>>>>,
}

impl Platform {
    /// Finds the page.
    ///
    /// # Errors
    /// Outside of a page.
    pub fn new() -> Result<Self, PlatformError> {
        let window = window()?;
        // A phone or a tablet, whose first pointer is a finger.
        let coarse = window.match_media("(pointer: coarse)").ok().flatten();
        Ok(Self {
            has_touch: coarse.is_some_and(|it| it.matches()),
            window,
            canvas: None,
            inbox: Rc::default(),
            gamepads: Gamepads::default(),
            controls: ControlState::default(),
            touch: TouchPad::default(),
            choices: Choices::default(),
            scrolled: 0.0,
            speakers: Rc::default(),
        })
    }

    /// Starts to use the canvas of the page. Its size is the one that the page gives it.
    ///
    /// # Errors
    /// When the page has no canvas, or when it is already in use.
    pub fn open_window(&mut self, options: &WindowOptions) -> Result<SurfaceHandle, PlatformError> {
        if self.canvas.is_some() {
            return Err(PlatformError("the window is already open".to_string()));
        }
        let document = self.window.document();
        let canvas = document.as_ref().and_then(|it| it.query_selector("canvas").ok().flatten());
        let canvas = canvas.and_then(|it| it.dyn_into::<HtmlCanvasElement>().ok());
        let canvas = canvas.ok_or_else(|| PlatformError("the page has no canvas".to_string()))?;
        canvas.set_attribute("data-raw-handle", &CANVAS_NUMBER.to_string()).map_err(failure)?;
        if let Some(document) = document {
            document.set_title(&options.title);
        }
        listen(&self.window, &canvas, &self.inbox);
        let wishes = &mut self.inbox.borrow_mut().wishes;
        wishes.capture_mouse = options.capture_mouse;
        wishes.fullscreen = options.fullscreen;
        self.canvas = Some(canvas);
        Ok(SurfaceHandle(()))
    }

    /// Shows the canvas, when the game is ready to play.
    ///
    /// # Errors
    /// Without a canvas.
    pub fn show_window(&self) -> Result<(), PlatformError> {
        let none = || PlatformError("the window is not open".to_string());
        let canvas = self.canvas.as_ref().ok_or_else(none)?;
        canvas.set_attribute("data-ready", "").map_err(failure)?;
        // What was pressed while the game loaded is not for the game.
        self.inbox.borrow_mut().said.clear();
        Ok(())
    }

    /// Where to draw, which never changes.
    ///
    /// # Errors
    /// Without a canvas.
    pub fn surface(&self) -> Result<SurfaceHandle, PlatformError> {
        let none = || PlatformError("the window is not open".to_string());
        self.canvas.as_ref().map(|_| SurfaceHandle(())).ok_or_else(none)
    }

    /// Puts these buttons and sticks on the touch screens. Until then a finger is a mouse.
    pub fn use_touch(&mut self, touch: TouchPad) {
        self.inbox.borrow_mut().wishes.has_touch_areas = !touch.is_empty();
        self.touch.lift_all(&mut self.controls);
        self.touch = touch;
    }

    /// Lets the player choose one of `boxes` with the mouse or a finger, until there are none. Where
    /// two overlap, the first one counts. Meanwhile the page does not capture the mouse, its left
    /// button does nothing else, and a finger on a box is not on the touch buttons under it.
    pub fn use_choices(&mut self, boxes: Vec<WindowBox>) {
        self.choices.offer(boxes);
        let has_choices = !self.choices.is_empty();
        let wishes = &mut self.inbox.borrow_mut().wishes;
        if has_choices
            && !wishes.has_choices
            && let Some(document) = self.window.document()
        {
            document.exit_pointer_lock();
        }
        wishes.has_choices = has_choices;
    }

    /// What the player did in the boxes of [`use_choices`](Self::use_choices) since the last time.
    pub fn take_pointed(&mut self) -> Pointed {
        self.choices.take()
    }

    /// The sound of the page, prepared at least `buffer_frames` before it is heard.
    ///
    /// # Errors
    /// When the browser has no sound.
    pub fn speakers(&self, buffer_frames: u32) -> Result<Speakers, PlatformError> {
        Ok(Speakers::new(Rc::clone(&self.inbox), Rc::clone(&self.speakers), buffer_frames))
    }

    /// Width and height of the canvas in pixels, or 0 without one.
    pub fn window_pixels(&self) -> (u32, u32) {
        let pixels = |side: i32| (f64::from(side) * f64::from(self.density())).round() as u32;
        self.canvas.as_ref().map_or((0, 0), |canvas| {
            (pixels(canvas.client_width()), pixels(canvas.client_height()))
        })
    }

    /// The touch buttons and sticks to draw. A phone always shows them; a computer, since the first
    /// finger.
    pub fn touch_marks(&self) -> Vec<TouchMark> {
        if !self.has_touch {
            return Vec::new();
        }
        self.touch.marks(self.screen(), self.density(), &self.controls)
    }

    /// Never: closing the page ends the game without asking.
    pub fn is_closing(&self) -> bool {
        false
    }

    /// Whether the player looks at another tab or the browser is minimized.
    pub fn is_hidden(&self) -> bool {
        self.window.document().is_some_and(|it| it.hidden())
    }

    /// What the devices have said until the last [`poll`](Self::poll) or [`wait`](Self::wait).
    pub fn controls(&mut self) -> &mut ControlState {
        &mut self.controls
    }

    /// Makes the player feel the rumble of `forces`. A browser has no other force.
    pub fn feel(&mut self, forces: &Forces) {
        let now = super::Instant::now().since_the_page_opened();
        self.gamepads.feel(&forces.scaled(1.0), now);
    }

    /// Reads everything the page has said, without waiting, and gives sound to the speakers.
    pub fn poll(&mut self) {
        let said = std::mem::take(&mut self.inbox.borrow_mut().said);
        for said in said {
            self.handle(said);
        }
        self.gamepads.poll(&mut self.controls);
        if let Some(feed) = &*self.speakers.borrow() {
            feed.borrow_mut().keep_up();
        }
    }

    /// Gives the thread back until the next picture of the screen, and then reads the devices. A
    /// hidden page has no pictures, so there it lasts up to `limit`.
    pub async fn wait(&mut self, limit: Duration) {
        let is_hidden = self.is_hidden();
        let next = Promise::new(&mut |resolve, _| {
            let limit = i32::try_from(limit.as_millis()).unwrap_or(i32::MAX);
            let asked = if is_hidden {
                self.window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, limit)
            } else {
                self.window.request_animation_frame(&resolve)
            };
            if asked.is_ok() {
                self.inbox.borrow_mut().wake = Some(resolve);
            }
        });
        // The promise is only ever fulfilled.
        drop(JsFuture::from(next).await);
        self.poll();
    }

    fn handle(&mut self, said: Said) {
        let [mouse_x, mouse_y, scroll] = Control::mouse_axes();
        match said {
            Said::Key { code, is_down } => {
                // macOS does not say that a key was let go while the command key was held.
                if !is_down && code.starts_with("Meta") {
                    self.controls.remove_device(KEYBOARD_AND_MOUSE);
                }
                let key = KEYS.iter().find(|it| it.1 == code && !code.is_empty());
                if let Some((name, _)) = key {
                    self.controls.press(KEYBOARD_AND_MOUSE, Control::key(name), is_down);
                }
            }
            Said::MouseButton { number: LEFT, is_down: true, at } if !self.choices.is_empty() => {
                self.choices.press(None, at);
            }
            Said::MouseButton { number, is_down, at } => {
                if number == LEFT && !is_down {
                    self.choices.lift(None, at);
                }
                if let Some(control) = Control::mouse_button(number) {
                    self.controls.press(KEYBOARD_AND_MOUSE, control, is_down);
                }
            }
            Said::MouseMoved { travel: [x, y], at } => {
                self.choices.hover(at);
                self.controls.push(mouse_x, x);
                self.controls.push(mouse_y, y);
            }
            Said::Scrolled(notches) => {
                self.scrolled += notches;
                let whole = self.scrolled.trunc();
                self.scrolled -= whole;
                if whole != 0.0 {
                    self.controls.push(scroll, whole);
                }
            }
            Said::Finger { id, at, moment } => self.handle_finger((TOUCH_SCREEN, id), at, moment),
            Said::FocusLost => {
                self.controls.remove_device(KEYBOARD_AND_MOUSE);
                self.touch.lift_all(&mut self.controls);
                self.choices.cancel_all();
            }
        }
    }

    fn handle_finger(&mut self, finger: FingerId, at: [f32; 2], moment: Moment) {
        self.has_touch = true;
        let screen = self.screen();
        match moment {
            Moment::Landed => {
                if !self.choices.press(Some(finger), at) {
                    self.touch.land(finger, at, screen, &mut self.controls);
                }
            }
            Moment::Slid => self.touch.slide(finger, at, screen, &mut self.controls),
            Moment::Lifted => {
                self.choices.lift(Some(finger), at);
                self.touch.lift(finger, &mut self.controls);
            }
            Moment::Cancelled => {
                self.choices.cancel(Some(finger));
                self.touch.lift(finger, &mut self.controls);
            }
        }
    }

    /// Pixels in each unit of the page.
    fn density(&self) -> f32 {
        self.window.device_pixel_ratio() as f32
    }

    /// The browser keeps the page away from the notches.
    fn screen(&self) -> Screen {
        let size = self.canvas.as_ref().map(|it| [it.client_width(), it.client_height()]);
        let size = size.unwrap_or([1; 2]).map(|it| it as f32);
        Screen { size, safe_from: [0.0; 2], safe_size: size }
    }
}
