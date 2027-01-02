use std::collections::BTreeMap;
use std::fmt::Display;
use std::time::Duration;

use forja_schema::{Forces, TouchMark};
use sdl3::event::{Event, WindowEvent};
use sdl3::joystick::{HatState, JoystickId};
use sdl3::keyboard::Scancode;
use sdl3::mouse::{MouseButton, MouseWheelDirection};
use sdl3::rect::Rect;
use sdl3::video::{Window, WindowFlags};
use sdl3::{EventPump, Sdl};

use crate::device::{Device, OpenDevice, Subsystems};
use crate::state::KEYBOARD_AND_MOUSE;
use crate::touch::Screen;
use crate::{
    Control, ControlState, PlatformError, Speakers, SurfaceHandle, TouchPad, WindowOptions,
};

/// Set before SDL starts. The user can still change any of SDL's settings with an environment
/// variable of the same name, such as `SDL_JOYSTICK_WHEEL_DEVICES`.
const SETTINGS: [(&str, &str); 2] = [
    // Windows gives keys straight from the keyboard instead of through its message queue.
    ("SDL_WINDOWS_RAW_KEYBOARD", "1"),
    // Otherwise SDL stops the program inside a wait until the phone shows it again, and the game
    // never learns that it was hidden.
    ("SDL_ANDROID_BLOCK_ON_PAUSE", "0"),
];

/// SDL with every device open. It must stay on the thread that starts the program.
pub struct Platform {
    sdl: Sdl,
    events: EventPump,
    devices: BTreeMap<u32, OpenDevice>,
    subsystems: Subsystems,
    controls: ControlState,
    touch: TouchPad,
    /// Whether the player seems to use a touch screen.
    has_touch: bool,
    window: Option<&'static Window>,
    /// The share of the window that the picture covers.
    picture: [f32; 2],
    close_on_escape: bool,
    is_closing: bool,
    has_focus: bool,
    /// When SDL knew of the oldest press that nobody asked for yet, by its own clock.
    pressed_at: Option<u64>,
    captures_mouse: bool,
    hides_mouse: bool,
    /// Whether clicks point at something instead of playing.
    can_point: bool,
    /// Where the last of those clicks was, in shares of the window.
    pointed_at: Option<[f32; 2]>,
}

/// Frames that the speakers ask for each time unless somebody chooses: 2.7 ms. On Android SDL chooses,
/// 20 ms: the system takes many short buffers at once, 882 frames in an emulated phone, and SDL only has
/// three ready, so the rest would be silence every time.
const BUFFER_FRAMES: Option<u32> = if cfg!(target_os = "android") { None } else { Some(128) };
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
            has_touch: cfg!(any(target_os = "android", target_os = "ios")),
            window: None,
            picture: [1.0; 2],
            close_on_escape: false,
            is_closing: false,
            pressed_at: None,
            captures_mouse: false,
            hides_mouse: false,
            can_point: false,
            pointed_at: None,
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
        // Without it iOS draws its clock over the game.
        if options.fullscreen || cfg!(target_os = "ios") {
            builder.fullscreen();
        }
        if !cfg!(target_os = "android") {
            builder.hidden();
        }
        let window: &'static Window = Box::leak(Box::new(builder.build().map_err(failure)?));
        self.sdl.mouse().set_relative_mouse_mode(window, options.capture_mouse);
        self.captures_mouse = options.capture_mouse;
        self.sdl.mouse().show_cursor(!options.hide_mouse);
        self.hides_mouse = options.hide_mouse;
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

    /// Says which share of the width and height of the window the picture covers, in its middle, so that
    /// the pointer has a place in it. All of it until then.
    pub fn place_picture(&mut self, share: [f32; 2]) {
        self.picture = share;
    }

    /// Starts the sound system. The default speakers will prepare `buffer_frames` of sound at a time, or 128,
    /// if the system allows it. On Android they prepare 20 ms unless told.
    ///
    /// # Errors
    /// When the computer has no sound system.
    pub fn speakers(&self, buffer_frames: Option<u32>) -> Result<Speakers, PlatformError> {
        Speakers::find(&self.sdl, buffer_frames.or(BUFFER_FRAMES))
    }

    /// Width and height of the window in pixels, or 0 without one.
    pub fn window_pixels(&self) -> (u32, u32) {
        self.window.map_or((0, 0), Window::size_in_pixels)
    }

    /// How many pictures the screen of the window shows in a second, if the system knows.
    pub fn screen_rate(&self) -> Option<f64> {
        let mode = self.window?.get_display().ok()?.get_mode().ok()?;
        let [above, below] =
            [mode.refresh_rate_numerator, mode.refresh_rate_denominator].map(f64::from);
        // The exact number, such as 60000 / 1001, or else the rounded one.
        let rate = if below > 0.0 { above / below } else { mode.refresh_rate.into() };
        (rate > 0.0).then_some(rate)
    }

    /// The touch buttons and sticks to draw in the window. A phone always shows them; a computer,
    /// since the first finger.
    pub fn touch_marks(&self) -> Vec<TouchMark> {
        match self.window {
            Some(window) if self.has_touch => {
                self.touch.marks(self.screen(window), window.pixel_density(), &self.controls)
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

    /// How long ago the oldest key, button or finger was pressed of those since the last call.
    pub fn take_press(&mut self) -> Option<Duration> {
        let pressed_at = self.pressed_at.take()?;
        Some(Duration::from_nanos(crate::time::nanoseconds().saturating_sub(pressed_at)))
    }

    /// Lets the player point at something with a click, or ends it. Meanwhile the mouse is free, and the
    /// click that brings the window to the front counts too.
    pub fn let_point(&mut self, can_point: bool) {
        let Some(window) = self.window.filter(|_| can_point != self.can_point) else { return };
        self.can_point = can_point;
        self.pointed_at = None;
        sdl3::hint::set("SDL_MOUSE_FOCUS_CLICKTHROUGH", if can_point { "1" } else { "0" });
        self.sdl.mouse().set_relative_mouse_mode(window, self.captures_mouse && !can_point);
        self.sdl.mouse().show_cursor(can_point || !self.hides_mouse);
    }

    /// Where the player pointed at since the last call, in shares of the width and height of the window.
    pub fn take_point(&mut self) -> Option<[f32; 2]> {
        self.pointed_at.take()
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

    /// Sleeps until a device says something or `limit` passes, and reads it. It holds the thread; it
    /// is only `async` because a browser cannot.
    pub async fn wait(&mut self, limit: Duration) {
        if let Some(event) = self.events.wait_event_timeout(limit) {
            self.handle(event);
        }
        self.poll();
    }

    fn handle(&mut self, event: Event) {
        if is_press(&event) {
            self.pressed_at.get_or_insert(event.get_timestamp());
        }
        match event {
            Event::Window { win_event: WindowEvent::FocusLost, .. } => {
                self.has_focus = false;
                // SDL releases the keys, but not the mouse buttons let go over another window.
                self.controls.remove_device(KEYBOARD_AND_MOUSE);
                self.touch.lift_all(&mut self.controls);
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
                self.controls.press(KEYBOARD_AND_MOUSE, Control::key(&key_name(key)), true);
            }
            Event::KeyUp { scancode: Some(key), .. } => {
                self.controls.press(KEYBOARD_AND_MOUSE, Control::key(&key_name(key)), false);
            }
            Event::GamepadButtonDown { which, button, .. } => {
                self.controls.press(which.raw(), Control::gamepad(&button.string()), true);
            }
            Event::GamepadButtonUp { which, button, .. } => {
                self.controls.press(which.raw(), Control::gamepad(&button.string()), false);
            }
            Event::GamepadAxisMotion { which, axis, value, .. } => {
                self.controls.place(which.raw(), Control::gamepad(&axis.string()), unit(value));
            }
            Event::FingerDown { .. }
            | Event::FingerMotion { .. }
            | Event::FingerUp { .. }
            | Event::FingerCanceled { .. } => self.handle_finger(&event),
            other => self.handle_mouse_or_joystick(&other),
        }
    }

    fn handle_finger(&mut self, event: &Event) {
        let screen = self.window.map_or(Screen::WHOLE, |window| self.screen(window));
        match *event {
            Event::FingerDown { touch_id, finger_id, x, y, .. } => {
                self.has_touch = true;
                self.touch.land((touch_id, finger_id), [x, y], screen, &mut self.controls);
            }
            Event::FingerMotion { touch_id, finger_id, x, y, .. } => {
                self.touch.slide((touch_id, finger_id), [x, y], screen, &mut self.controls);
            }
            Event::FingerUp { touch_id, finger_id, .. }
            | Event::FingerCanceled { touch_id, finger_id, .. } => {
                self.touch.lift((touch_id, finger_id), &mut self.controls);
            }
            _ => {}
        }
    }

    fn handle_mouse_or_joystick(&mut self, event: &Event) {
        let [mouse_x, mouse_y, scroll] = Control::mouse_axes();
        match *event {
            Event::MouseMotion { x, y, xrel, yrel, .. } => {
                self.point_at([x, y]);
                self.controls.push(mouse_x, xrel);
                self.controls.push(mouse_y, yrel);
            }
            Event::MouseWheel { integer_y, direction, .. } => {
                // Whole notches: SDL adds up the fractions that fine wheels send.
                let is_flipped = direction == MouseWheelDirection::Flipped;
                let notches = integer_y as f32;
                self.controls.push(scroll, if is_flipped { -notches } else { notches });
            }
            Event::MouseButtonDown { mouse_btn, x, y, .. } => {
                self.point_at([x, y]);
                if self.can_point && mouse_btn == MouseButton::Left {
                    self.pointed_at = self.window.map(|window| share_of(window.size(), [x, y]));
                }
                self.press_mouse(mouse_btn as u8, true);
            }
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
        if number == MouseButton::Left as u8 {
            self.controls.press(KEYBOARD_AND_MOUSE, Control::pointer_down(), is_down);
        }
    }

    /// The mouse is at a place of the window, unless the game captured it.
    fn point_at(&mut self, [x, y]: [f32; 2]) {
        let Some(window) = self.window.filter(|_| !self.captures_mouse) else { return };
        let at = share_of(window.size(), [x, y]);
        self.controls.point_at(self.screen(window).in_picture(at));
    }

    /// The whole window when the system does not say which part is free.
    fn screen(&self, window: &Window) -> Screen {
        let (width, height) = window.size();
        let safe = window.safe_area().unwrap_or_else(|_| Rect::new(0, 0, width, height));
        Screen {
            size: [width as f32, height as f32],
            safe_from: [safe.x() as f32, safe.y() as f32],
            safe_size: [safe.width() as f32, safe.height() as f32],
            picture: self.picture,
        }
    }
}

fn is_press(event: &Event) -> bool {
    match event {
        Event::KeyDown { repeat, .. } => !repeat,
        Event::JoyHatMotion { state, .. } => *state != HatState::Centered,
        Event::GamepadButtonDown { .. }
        | Event::JoyButtonDown { .. }
        | Event::MouseButtonDown { .. }
        | Event::FingerDown { .. } => true,
        _ => false,
    }
}

fn share_of((width, height): (u32, u32), [x, y]: [f32; 2]) -> [f32; 2] {
    [x / width.max(1) as f32, y / height.max(1) as f32]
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

/// The name of a key, as [`KEYS`](crate::names::KEYS) has it.
pub(crate) fn key_name(scancode: Scancode) -> String {
    scancode.name().to_lowercase().replace(' ', "_")
}

pub(crate) fn failure(error: impl Display) -> PlatformError {
    PlatformError(error.to_string())
}
