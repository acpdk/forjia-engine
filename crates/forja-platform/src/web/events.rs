use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{
    AudioContext, Event, EventTarget, HtmlCanvasElement, KeyboardEvent, MouseEvent, TouchEvent,
    WheelEvent,
};

/// Pixels that a browser scrolls for one notch of a wheel, and lines when it counts them.
const PIXELS_PER_NOTCH: f64 = 100.0;
const LINES_PER_NOTCH: f64 = 3.0;

/// What the page said and the game has not read yet.
#[derive(Default)]
pub(crate) struct Inbox {
    pub(crate) said: Vec<Said>,
    /// When the oldest press that nobody asked for yet happened, in milliseconds of the page.
    pub(crate) pressed_at: Option<f64>,
    /// Ends the wait of the game.
    pub(crate) wake: Option<js_sys::Function>,
    pub(crate) wishes: Wishes,
}

pub(crate) enum Said {
    /// `KeyboardEvent.code`.
    Key {
        code: String,
        is_down: bool,
    },
    /// SDL's number of the button.
    MouseButton {
        number: u8,
        is_down: bool,
    },
    MouseMoved([f32; 2]),
    /// Where the mouse is, in shares of the canvas.
    PointerAt([f32; 2]),
    /// Notches away from the player, whole or not.
    Scrolled(f32),
    /// `at` is in shares of the canvas.
    Finger {
        id: u64,
        at: [f32; 2],
        moment: Moment,
    },
    /// Another window or part of the page has the keyboard now.
    FocusLost,
}

#[derive(Clone, Copy)]
pub(crate) enum Moment {
    Landed,
    Slid,
    Lifted,
}

/// What a browser only gives while the player presses something.
#[derive(Default)]
pub(crate) struct Wishes {
    pub(crate) capture_mouse: bool,
    pub(crate) fullscreen: bool,
    /// The sound, unless the game paused it.
    pub(crate) sound: Option<AudioContext>,
    /// A finger that works a button or a stick must not move the page nor become a mouse.
    pub(crate) has_touch_areas: bool,
}

type Shared = Rc<RefCell<Inbox>>;

/// Starts to write down what the page says. It goes on until the page closes.
pub(crate) fn listen(window: &web_sys::Window, canvas: &HtmlCanvasElement, inbox: &Shared) {
    for (name, is_down) in [("keydown", true), ("keyup", false)] {
        on::<KeyboardEvent>(window, name, inbox, canvas, move |event, inbox, canvas| {
            if !belongs_to_the_browser(event) {
                event.prevent_default();
            }
            if is_down {
                grant(inbox, canvas);
            }
            if !event.repeat() {
                if is_down {
                    note_press(event, inbox);
                }
                inbox.borrow_mut().said.push(Said::Key { code: event.code(), is_down });
            }
        });
    }
    on::<MouseEvent>(canvas, "mousedown", inbox, canvas, |event, inbox, canvas| {
        grant(inbox, canvas);
        note_press(event, inbox);
        push_place(event, inbox, canvas);
        push_button(event, inbox, true);
    });
    // Over the whole window, so that a button let go outside the canvas is not left held.
    on::<MouseEvent>(window, "mouseup", inbox, canvas, |event, inbox, canvas| {
        grant(inbox, canvas);
        push_button(event, inbox, false);
    });
    on::<MouseEvent>(window, "mousemove", inbox, canvas, |event, inbox, canvas| {
        push_place(event, inbox, canvas);
        let travel = [event.movement_x(), event.movement_y()].map(|it| it as f32);
        inbox.borrow_mut().said.push(Said::MouseMoved(travel));
    });
    on::<WheelEvent>(canvas, "wheel", inbox, canvas, |event, inbox, _| {
        event.prevent_default();
        let per_notch = match event.delta_mode() {
            WheelEvent::DOM_DELTA_PIXEL => PIXELS_PER_NOTCH,
            WheelEvent::DOM_DELTA_LINE => LINES_PER_NOTCH,
            _ => 1.0,
        };
        inbox.borrow_mut().said.push(Said::Scrolled((-event.delta_y() / per_notch) as f32));
    });
    on::<Event>(canvas, "contextmenu", inbox, canvas, |event, _, _| event.prevent_default());
    let fingers = [
        ("touchstart", Moment::Landed),
        ("touchmove", Moment::Slid),
        ("touchend", Moment::Lifted),
        ("touchcancel", Moment::Lifted),
    ];
    for (name, moment) in fingers {
        on::<TouchEvent>(canvas, name, inbox, canvas, move |event, inbox, canvas| {
            if inbox.borrow().wishes.has_touch_areas && event.cancelable() {
                event.prevent_default();
            }
            if matches!(moment, Moment::Lifted) {
                grant(inbox, canvas);
            }
            if matches!(moment, Moment::Landed) {
                note_press(event, inbox);
            }
            push_fingers(event, inbox, canvas, moment);
        });
    }
    on::<Event>(window, "blur", inbox, canvas, |_, inbox, _| {
        inbox.borrow_mut().said.push(Said::FocusLost);
    });
    // A hidden page draws no more pictures, and the game would wait for the next one.
    if let Some(document) = window.document() {
        on::<Event>(&document, "visibilitychange", inbox, canvas, |_, inbox, _| {
            let wake = inbox.borrow_mut().wake.take();
            if let Some(wake) = wake {
                drop(wake.call0(&wasm_bindgen::JsValue::NULL));
            }
        });
    }
}

/// Calls `act` at each event called `name`, which are of the type `E`.
fn on<E: JsCast + 'static>(
    target: &EventTarget,
    name: &str,
    inbox: &Shared,
    canvas: &HtmlCanvasElement,
    act: impl Fn(&E, &Shared, &HtmlCanvasElement) + 'static,
) {
    let (inbox, canvas) = (Rc::clone(inbox), canvas.clone());
    let act = Closure::<dyn Fn(Event)>::new(move |event: Event| {
        if let Some(event) = event.dyn_ref::<E>() {
            act(event, &inbox, &canvas);
        }
    });
    // It only fails for an event target that is no longer there.
    drop(target.add_event_listener_with_callback(name, act.as_ref().unchecked_ref()));
    act.forget();
}

/// Asks for what the browser only gives now. Without it the game goes on, so no answer is read.
fn grant(inbox: &Shared, canvas: &HtmlCanvasElement) {
    let inbox = inbox.borrow();
    let wishes = &inbox.wishes;
    if let Some(sound) = &wishes.sound {
        drop(sound.resume());
    }
    let Some(document) = web_sys::window().and_then(|it| it.document()) else { return };
    if wishes.capture_mouse && document.pointer_lock_element().is_none() {
        canvas.request_pointer_lock();
    }
    if wishes.fullscreen && document.fullscreen_element().is_none() {
        drop(canvas.request_fullscreen());
    }
}

fn note_press(event: &Event, inbox: &Shared) {
    inbox.borrow_mut().pressed_at.get_or_insert(event.time_stamp());
}

/// Reloading, the tools of the browser and its shortcuts still work.
fn belongs_to_the_browser(event: &KeyboardEvent) -> bool {
    event.ctrl_key() || event.meta_key() || ["F5", "F11", "F12"].contains(&event.code().as_str())
}

/// A captured mouse has no place.
fn push_place(event: &MouseEvent, inbox: &Shared, canvas: &HtmlCanvasElement) {
    let document = web_sys::window().and_then(|it| it.document());
    if document.is_some_and(|it| it.pointer_lock_element().is_some()) {
        return;
    }
    let at = share_of(canvas, [event.client_x(), event.client_y()]);
    inbox.borrow_mut().said.push(Said::PointerAt(at));
}

/// The canvas starts at the corner of the page.
fn share_of(canvas: &HtmlCanvasElement, [x, y]: [i32; 2]) -> [f32; 2] {
    let side = |it: i32| it.max(1) as f32;
    [x as f32 / side(canvas.client_width()), y as f32 / side(canvas.client_height())]
}

fn push_button(event: &MouseEvent, inbox: &Shared, is_down: bool) {
    // A browser counts from 0 in the same order: left, middle, right, back and forward.
    let number = u8::try_from(event.button()).ok().and_then(|it| it.checked_add(1));
    if let Some(number) = number {
        inbox.borrow_mut().said.push(Said::MouseButton { number, is_down });
    }
}

fn push_fingers(event: &TouchEvent, inbox: &Shared, canvas: &HtmlCanvasElement, moment: Moment) {
    let touches = event.changed_touches();
    for touch in (0..touches.length()).filter_map(|index| touches.get(index)) {
        let at = share_of(canvas, [touch.client_x(), touch.client_y()]);
        let id = u64::from(touch.identifier().cast_unsigned());
        inbox.borrow_mut().said.push(Said::Finger { id, at, moment });
    }
}
