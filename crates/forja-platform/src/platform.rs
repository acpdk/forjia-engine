use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use forja_schema::{Forces, TouchMark};
use sdl3::event::{Event, WindowEvent};
use sdl3::joystick::{HatState, JoystickId};
use sdl3::keyboard::Scancode;
use sdl3::mouse::{MouseButton, MouseWheelDirection};
use sdl3::rect::Rect;
use sdl3::video::{Window, WindowFlags};
use sdl3::{EventPump, Sdl};

use crate::choices::{Choices, Pointed, WindowBox};
use crate::device::{Device, OpenDevice, Subsystems};
use crate::state::KEYBOARD_AND_MOUSE;
use crate::touch::Screen;
use crate::{Control, ControlState, Speakers, SurfaceHandle, TouchPad};

/// Set before SDL starts. The user can still change any of SDL's settings with an environment
/// variable of the same name, such as `SDL_JOYSTICK_WHEEL_DEVICES`.
const SETTINGS: [(&str, &str); 2] = [
    // Windows gives keys straight from the keyboard instead of through its message queue.
    ("SDL_WINDOWS_RAW_KEYBOARD", "1"),
    // Otherwise SDL stops the program inside a wait until the phone shows it again, and the game
    // never learns that it was hidden.
    ("SDL_ANDROID_BLOCK_ON_PAUSE", "0"),
];

/// SDL refused to start or to open something.
#[derive(Debug)]
pub struct PlatformError(String);

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PlatformError {}

/// How to open the window.
#[derive(Clone, Debug)]
pub struct WindowOptions {
    /// Text of the title bar.
    pub title: String,
    /// Width and height, in the units of the desktop.
    pub size: (u32, u32),
    /// Cover the whole screen, which also skips the desktop's own delay on most systems.
    pub fullscreen: bool,
    /// Hide the pointer and report how far the mouse travels instead of where it is.
    pub capture_mouse: bool,
    /// Close the window with the Escape key.
    pub close_on_escape: bool,
}

/// SDL with every device open. It must stay on the thread that starts the program.
pub struct Platform {
    sdl: Sdl,
    events: EventPump,
    devices: BTreeMap<u32, OpenDevice>,
    subsystems: Subsystems,
    controls: ControlState,
    touch: TouchPad,
    choices: Choices,
    /// Whether the player seems to use a touch screen.
    has_touch: bool,
    window: Option<&'static Window>,
    captures_mouse: bool,
    close_on_escape: bool,
    is_closing: bool,
    has_focus: bool,
}

/// The mouse that SDL moves with the fingers, `SDL_TOUCH_MOUSEID`.
const MOUSE_OF_FINGERS: u32 = u32::MAX;

/// SDL's name for the screen system of each platform.
const DRIVERS_WITH_WINDOWS: &[&str] = if cfg!(target_os = "windows") {
    &["windows"]
} else if cfg!(target_os = "macos") {
    &["cocoa"]
} else if cfg!(target_os = "ios") {
    &["uikit"]
} else if cfg!(target_os = "android") {
    &["android"]
} else {
    &["x11", "wayland"]
};

impl Platform {
    /// Starts SDL and opens every device already connected. It needs no screen.
    ///
    /// # Errors
    /// When SDL cannot start, or when another thread started it.
    pub fn new() -> Result<Self, PlatformError> {
        for (name, value) in SETTINGS {
            sdl3::hint::set(name, value);
        }
        let sdl = sdl3::init().map_err(failure)?;
        let mut platform = Self {
            subsystems: Subsystems {
                joysticks: sdl.joystick().map_err(failure)?,
                gamepads: sdl.gamepad().map_err(failure)?,
                haptics: sdl.haptic().ok(),
            },
            has_focus: true,
            events: sdl.event_pump().map_err(failure)?,
            sdl,
            devices: BTreeMap::new(),
            controls: ControlState::default(),
            touch: TouchPad::default(),
            choices: Choices::default(),
            has_touch: cfg!(any(target_os = "android", target_os = "ios")),
            window: None,
            captures_mouse: false,
            close_on_escape: false,
            is_closing: false,
        };
        platform.poll();
        Ok(platform)
    }

    /// Opens the window. It stays open until the program ends, so call this once. Nobody sees it
    /// until [`show_window`](Self::show_window), except on a phone.
    ///
    /// # Errors
    /// Without a screen, or when the window is already open.
    pub fn open_window(&mut self, options: &WindowOptions) -> Result<SurfaceHandle, PlatformError> {
        if self.window.is_some() {
            return Err(PlatformError("the window is already open".to_string()));
        }
        let video = self.sdl.video().map_err(failure)?;
        // Asked for the handles of any other driver, sdl3 panics or makes one from a null address.
        let driver = video.current_video_driver();
        if !DRIVERS_WITH_WINDOWS.contains(&driver) {
            return Err(PlatformError(format!("SDL's `{driver}` driver has no window to draw in")));
        }
        let mut builder = video.window(&options.title, options.size.0, options.size.1);
        builder.resizable().high_pixel_density();
        if options.fullscreen {
            builder.fullscreen();
        }
        if !cfg!(target_os = "android") {
            builder.hidden();
        }
        let window: &'static Window = Box::leak(Box::new(builder.build().map_err(failure)?));
        self.sdl.mouse().set_relative_mouse_mode(window, options.capture_mouse);
        self.captures_mouse = options.capture_mouse;
        self.close_on_escape = options.close_on_escape;
        self.has_focus = window.has_input_focus();
        self.window = Some(window);
        SurfaceHandle::new(window).map_err(failure)
    }

    /// Shows the window, when the game is ready to play. So nothing that the player does is lost in
    /// a window that does not answer yet.
    ///
    /// # Errors
    /// Without a window, or when the system refuses.
    pub fn show_window(&self) -> Result<(), PlatformError> {
        let window =
            self.window.ok_or_else(|| PlatformError("the window is not open".to_string()))?;
        if window.clone().show() { Ok(()) } else { Err(failure(sdl3::get_error())) }
    }

    /// Where to draw now. Only a phone changes it, after the game was hidden.
    ///
    /// # Errors
    /// Without a window, or while the system does not let it draw.
    pub fn surface(&self) -> Result<SurfaceHandle, PlatformError> {
        let none = || PlatformError("the window is not open".to_string());
        SurfaceHandle::new(self.window.ok_or_else(none)?).map_err(failure)
    }

    /// Puts these buttons and sticks on the touch screens. Until then a finger does nothing.
    pub fn use_touch(&mut self, touch: TouchPad) {
        // SDL also makes a finger move the mouse. A game with its own areas would then press
        // `mouse:left` with every stick; one without them can still be tapped.
        sdl3::hint::set("SDL_TOUCH_MOUSE_EVENTS", if touch.is_empty() { "1" } else { "0" });
        self.touch.lift_all(&mut self.controls);
        self.touch = touch;
    }

    /// Lets the player choose one of `boxes` with the mouse or a finger, until there are none. Where
    /// two overlap, the first one counts. Meanwhile the window does not capture the mouse, its left
    /// button does nothing else, and a finger on a box is not on the touch buttons under it.
    pub fn use_choices(&mut self, boxes: Vec<WindowBox>) {
        let was_empty = self.choices.is_empty();
        self.choices.offer(boxes);
        let is_empty = self.choices.is_empty();
        if was_empty != is_empty
            && let Some(window) = self.window
        {
            self.sdl.mouse().set_relative_mouse_mode(window, self.captures_mouse && is_empty);
        }
    }

    /// What the player did in the boxes of [`use_choices`](Self::use_choices) since the last time.
    pub fn take_pointed(&mut self) -> Pointed {
        self.choices.take()
    }

    /// Starts the sound system. The default speakers will prepare `buffer_frames` of sound at a time if the system
    /// allows it.
    ///
    /// # Errors
    /// When the computer has no sound system.
    pub fn speakers(&self, buffer_frames: u32) -> Result<Speakers, PlatformError> {
        Speakers::find(&self.sdl, buffer_frames)
    }

    /// Width and height of the window in pixels, or 0 without one.
    pub fn window_pixels(&self) -> (u32, u32) {
        self.window.map_or((0, 0), Window::size_in_pixels)
    }

    /// The touch buttons and sticks to draw in the window. A phone always shows them; a computer,
    /// since the first finger.
    pub fn touch_marks(&self) -> Vec<TouchMark> {
        match self.window {
            Some(window) if self.has_touch => {
                self.touch.marks(touch_screen(window), window.pixel_density(), &self.controls)
            }
            _ => Vec::new(),
        }
    }

    /// Whether the player asked to close the window.
    pub fn is_closing(&self) -> bool {
        self.is_closing
    }

    /// Whether the player cannot see the game: its window is minimized, or a phone shows another
    /// application. A window behind another one only counts where Wayland says so.
    pub fn is_hidden(&self) -> bool {
        // SDL's own record, because which event ends it depends on the system.
        let mut hidden = WindowFlags::MINIMIZED | WindowFlags::HIDDEN;
        // Wayland never says that a window is minimized, only that nobody sees it. macOS also says
        // it of a window behind another one.
        if !cfg!(target_os = "macos") {
            hidden |= WindowFlags::OCCLUDED;
        }
        self.window.is_some_and(|it| WindowFlags::from(it.window_flags()).intersects(hidden))
    }

    /// Every device that is connected, apart from the keyboard and the mouse.
    pub fn devices(&self) -> Vec<Device> {
        self.devices.values().map(OpenDevice::describe).collect()
    }

    /// What the devices have said until the last [`poll`](Self::poll) or [`wait`](Self::wait).
    pub fn controls(&mut self) -> &mut ControlState {
        &mut self.controls
    }

    /// Makes the player feel `forces` on every device that can, until the next call. Without one
    /// a wheel stops by itself in half a second. They also stop while another window is in use.
    pub fn feel(&mut self, forces: &Forces) {
        let forces = if self.has_focus { forces.scaled(1.0) } else { Forces::default() };
        let now_ms = sdl3::timer::ticks();
        for device in self.devices.values_mut() {
            device.feel(&forces, now_ms);
        }
    }

    /// Reads everything the devices have said, without waiting.
    pub fn poll(&mut self) {
        while let Some(event) = self.events.poll_event() {
            self.handle(event);
        }
    }

    /// Sleeps until a device says something or `limit` passes, and reads it.
    pub fn wait(&mut self, limit: Duration) {
        if let Some(event) = self.events.wait_event_timeout(limit) {
            self.handle(event);
        }
        self.poll();
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Window { win_event: WindowEvent::FocusLost, .. } => {
                self.has_focus = false;
                // SDL releases the keys, but not the mouse buttons let go over another window.
                self.controls.remove_device(KEYBOARD_AND_MOUSE);
                self.touch.lift_all(&mut self.controls);
                self.choices.cancel_all();
            }
            Event::Window { win_event: WindowEvent::FocusGained, .. } => self.has_focus = true,
            Event::Quit { .. } => self.is_closing = true,
            Event::JoyDeviceAdded { which, .. } => self.add_device(which),
            Event::JoyDeviceRemoved { which, .. } => {
                self.devices.remove(&which.raw());
                self.controls.remove_device(which.raw());
            }
            Event::KeyDown { scancode: Some(key), repeat: false, .. } => {
                self.is_closing |= self.close_on_escape && key == Scancode::Escape;
                self.controls.press(KEYBOARD_AND_MOUSE, Control::key(key), true);
            }
            Event::KeyUp { scancode: Some(key), .. } => {
                self.controls.press(KEYBOARD_AND_MOUSE, Control::key(key), false);
            }
            Event::GamepadButtonDown { which, button, .. } => {
                self.controls.press(which.raw(), Control::gamepad_button(button), true);
            }
            Event::GamepadButtonUp { which, button, .. } => {
                self.controls.press(which.raw(), Control::gamepad_button(button), false);
            }
            Event::GamepadAxisMotion { which, axis, value, .. } => {
                self.controls.place(which.raw(), Control::gamepad_axis(axis), unit(value));
            }
            Event::FingerDown { .. }
            | Event::FingerMotion { .. }
            | Event::FingerUp { .. }
            | Event::FingerCanceled { .. } => self.handle_finger(&event),
            other => {
                if !self.handle_choice(&other) {
                    self.handle_mouse_or_joystick(&other);
                }
            }
        }
    }

    fn handle_finger(&mut self, event: &Event) {
        let screen = self.window.map_or(Screen::WHOLE, touch_screen);
        match *event {
            Event::FingerDown { touch_id, finger_id, x, y, .. } => {
                self.has_touch = true;
                let finger = (touch_id, finger_id);
                if !self.choices.press(Some(finger), [x, y]) {
                    self.touch.land(finger, [x, y], screen, &mut self.controls);
                }
            }
            Event::FingerMotion { touch_id, finger_id, x, y, .. } => {
                self.touch.slide((touch_id, finger_id), [x, y], screen, &mut self.controls);
            }
            Event::FingerUp { touch_id, finger_id, x, y, .. } => {
                self.choices.lift(Some((touch_id, finger_id)), [x, y]);
                self.touch.lift((touch_id, finger_id), &mut self.controls);
            }
            Event::FingerCanceled { touch_id, finger_id, .. } => {
                self.choices.cancel(Some((touch_id, finger_id)));
                self.touch.lift((touch_id, finger_id), &mut self.controls);
            }
            _ => {}
        }
    }

    /// Whether the mouse did something in the boxes of [`Self::use_choices`] that is nothing else.
    fn handle_choice(&mut self, event: &Event) -> bool {
        let Some(window) = self.window.filter(|_| !self.choices.is_empty()) else { return false };
        let (width, height) = window.size();
        let share = |x: f32, y: f32| [x / width as f32, y / height as f32];
        match *event {
            // SDL also makes a finger move the mouse; it already did what it had to.
            Event::MouseButtonDown { which: MOUSE_OF_FINGERS, .. } => true,
            Event::MouseMotion { which, x, y, .. } if which != MOUSE_OF_FINGERS => {
                self.choices.hover(share(x, y));
                false
            }
            Event::MouseButtonDown { mouse_btn: MouseButton::Left, x, y, .. } => {
                self.choices.press(None, share(x, y));
                true
            }
            Event::MouseButtonUp { mouse_btn: MouseButton::Left, which, x, y, .. }
                if which != MOUSE_OF_FINGERS =>
            {
                self.choices.lift(None, share(x, y));
                false
            }
            _ => false,
        }
    }

    fn handle_mouse_or_joystick(&mut self, event: &Event) {
        let [mouse_x, mouse_y, scroll] = Control::mouse_axes();
        match *event {
            Event::MouseMotion { xrel, yrel, .. } => {
                self.controls.push(mouse_x, xrel);
                self.controls.push(mouse_y, yrel);
            }
            Event::MouseWheel { integer_y, direction, .. } => {
                // Whole notches: SDL adds up the fractions that fine wheels send.
                let is_flipped = direction == MouseWheelDirection::Flipped;
                let notches = integer_y as f32;
                self.controls.push(scroll, if is_flipped { -notches } else { notches });
            }
            Event::MouseButtonDown { mouse_btn, .. } => self.press_mouse(mouse_btn as u8, true),
            Event::MouseButtonUp { mouse_btn, .. } => self.press_mouse(mouse_btn as u8, false),
            Event::JoyAxisMotion { which, axis_idx, value, .. } => {
                if let Some(device) = self.numbered_device(which) {
                    let control = Control::numbered(device, "axis", axis_idx);
                    self.controls.place(which.raw(), control, unit(value));
                }
            }
            Event::JoyButtonDown { which, button_idx, .. } => {
                self.press_numbered(which, button_idx, true);
            }
            Event::JoyButtonUp { which, button_idx, .. } => {
                self.press_numbered(which, button_idx, false);
            }
            Event::JoyHatMotion { which, hat_idx, state, .. } => {
                if let Some(device) = self.numbered_device(which) {
                    for (control, is_down) in
                        Control::hat(device, hat_idx).into_iter().zip(sides(state))
                    {
                        self.controls.press(which.raw(), control, is_down);
                    }
                }
            }
            _ => {}
        }
    }

    fn add_device(&mut self, id: JoystickId) {
        let device = OpenDevice::open(&self.subsystems, id);
        self.devices.insert(id.raw(), device);
    }

    /// `wheel` or `joystick`; nothing for a gamepad, whose buttons have names instead of numbers.
    fn numbered_device(&self, id: JoystickId) -> Option<&'static str> {
        self.devices.get(&id.raw())?.numbered_name()
    }

    fn press_numbered(&mut self, id: JoystickId, index: u8, is_down: bool) {
        if let Some(device) = self.numbered_device(id) {
            let control = Control::numbered(device, "button", index);
            self.controls.press(id.raw(), control, is_down);
        }
    }

    fn press_mouse(&mut self, number: u8, is_down: bool) {
        if let Some(control) = Control::mouse_button(number) {
            self.controls.press(KEYBOARD_AND_MOUSE, control, is_down);
        }
    }
}

/// The whole window when the system does not say which part is free.
fn touch_screen(window: &'static Window) -> Screen {
    let (width, height) = window.size();
    let safe = window.safe_area().unwrap_or_else(|_| Rect::new(0, 0, width, height));
    Screen {
        size: [width as f32, height as f32],
        safe_from: [safe.x() as f32, safe.y() as f32],
        safe_size: [safe.width() as f32, safe.height() as f32],
    }
}

/// SDL counts axes from -32768 to 32767; both ends must reach 1.
fn unit(value: i16) -> f32 {
    (f32::from(value) / f32::from(i16::MAX)).max(-1.0)
}

/// Whether a hat points up, right, down and left.
fn sides(state: HatState) -> [bool; 4] {
    let bits = state.to_raw();
    [1, 2, 4, 8].map(|side| bits & side != 0)
}

pub(crate) fn failure(error: impl fmt::Display) -> PlatformError {
    PlatformError(error.to_string())
}
