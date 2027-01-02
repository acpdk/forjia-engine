use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{Array, Reflect, Uint8Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AudioContext, AudioContextOptions, AudioContextState, AudioWorkletNode,
    AudioWorkletNodeOptions, MessageEvent, MessagePort,
};

use super::events::Inbox;
use super::failure;
use crate::{PlatformError, SoundOutput};

const CHANNELS: u32 = 2;
/// Frames that a browser mixes at once.
const BLOCK_FRAMES: f64 = 128.0;
/// The thread of the speakers and the program that mixes there, beside the page.
const THREAD: &str = "speakers.js";
const PROGRAM: &str = "station_bg.wasm";

/// The sound of the page, not playing yet.
pub struct Speakers {
    inbox: Rc<RefCell<Inbox>>,
    buffer_frames: Option<u32>,
}

/// Sound going out. It stops when this is dropped.
pub struct Playback {
    inbox: Rc<RefCell<Inbox>>,
    context: AudioContext,
    line: Rc<RefCell<Line>>,
}

/// What joins the game and the thread of the speakers.
#[derive(Default)]
struct Line {
    /// `None` until that thread has all it needs.
    port: Option<MessagePort>,
    report: Option<Vec<u8>>,
}

impl Speakers {
    pub(crate) fn new(inbox: Rc<RefCell<Inbox>>, buffer_frames: Option<u32>) -> Self {
        Self { inbox, buffer_frames }
    }

    /// Starts the program that mixes `rate` samples of 32 bits per second for each side, and tells it
    /// all of `orders`. A browser stays silent until the player presses something.
    ///
    /// # Errors
    /// When the browser has no sound.
    pub fn play(
        self,
        rate: u32,
        orders: impl Iterator<Item = Vec<u8>> + 'static,
    ) -> Result<(Playback, SoundOutput), PlatformError> {
        let options = AudioContextOptions::new();
        options.set_sample_rate(rate as f32);
        // Chrome obeys a number also when the sound is then cut.
        let hint = match self.buffer_frames {
            Some(frames) => (f64::from(frames) / f64::from(rate)).into(),
            None => "interactive".into(),
        };
        options.set_latency_hint(&hint);
        let context = AudioContext::new_with_context_options(&options).map_err(failure)?;
        self.inbox.borrow_mut().wishes.sound = Some(context.clone());
        let line = Rc::new(RefCell::new(Line::default()));
        let (listener, speakers) = (Rc::clone(&line), context.clone());
        spawn_local(async move {
            if let Err(error) = connect(&speakers, &listener, orders).await {
                super::page::warn(&format!("the game has no sound: {error}"));
            }
        });
        let device_rate = f64::from(context.sample_rate());
        let output = SoundOutput {
            driver: "web_audio",
            device_rate: device_rate as i32,
            buffer_frames: (base_latency(&context) * device_rate).max(BLOCK_FRAMES).round() as i32,
        };
        Ok((Playback { inbox: self.inbox, context, line }, output))
    }
}

/// Starts the program on the thread of the speakers, tells it `orders` and listens to its reports.
async fn connect(
    context: &AudioContext,
    line: &Rc<RefCell<Line>>,
    orders: impl Iterator<Item = Vec<u8>>,
) -> Result<(), PlatformError> {
    let thread = context.audio_worklet().and_then(|it| it.add_module(THREAD)).map_err(failure)?;
    let program = super::page::bring(PROGRAM).await?;
    JsFuture::from(thread).await.map_err(failure)?;
    let options = AudioWorkletNodeOptions::new();
    options.set_number_of_inputs(0);
    options.set_output_channel_count(&Array::of1(&CHANNELS.into()));
    let node =
        AudioWorkletNode::new_with_options(context, "speakers", &options).map_err(failure)?;
    let port = node.port().map_err(failure)?;
    let listener = Rc::clone(line);
    let hear = Closure::<dyn Fn(MessageEvent)>::new(move |event: MessageEvent| {
        listener.borrow_mut().report = Some(Uint8Array::new(&event.data()).to_vec());
    });
    port.set_onmessage(Some(hear.as_ref().unchecked_ref()));
    hear.forget();
    for message in std::iter::once(program).chain(orders) {
        tell(&port, &message)?;
    }
    node.connect_with_audio_node(&context.destination()).map_err(failure)?;
    line.borrow_mut().port = Some(port);
    Ok(())
}

/// Gives the bytes away instead of copying them again.
fn tell(port: &MessagePort, bytes: &[u8]) -> Result<(), PlatformError> {
    let bytes = Uint8Array::from(bytes);
    port.post_message_with_transferable(&bytes, &Array::of1(&bytes.buffer())).map_err(failure)
}

impl Playback {
    /// Tells the program that mixes something for now. It is lost while the browser is silent, or all
    /// of it would be heard together at the first press.
    pub fn tell(&self, orders: &[u8]) {
        let is_heard = self.context.state() == AudioContextState::Running;
        if let Some(port) = self.line.borrow().port.as_ref().filter(|_| is_heard) {
            // It only fails when the page is closing.
            drop(tell(port, orders));
        }
    }

    /// The last thing that the program that mixes said about itself, or nothing before it mixes.
    pub fn report(&self) -> Option<Vec<u8>> {
        self.line.borrow().report.clone()
    }

    /// Seconds from the mix of a sound until it is heard, as far as the browser knows.
    pub fn delay(&self) -> f64 {
        let block = BLOCK_FRAMES / f64::from(self.context.sample_rate());
        // Safari has no `outputLatency`.
        let output = get(&self.context, "outputLatency").as_f64().unwrap_or_default();
        block + base_latency(&self.context) + output
    }

    /// How many times the speakers had nothing to play, in the browsers that say so.
    pub fn cuts(&self) -> Option<u64> {
        let events = get(&get(&self.context, "playbackStats"), "underrunEvents");
        events.as_f64().map(|it| it as u64)
    }

    /// Stops the sound where it is, or goes on from there.
    ///
    /// # Errors
    /// When the browser refuses.
    pub fn set_paused(&self, is_paused: bool) -> Result<(), PlatformError> {
        let sound = (!is_paused).then(|| self.context.clone());
        self.inbox.borrow_mut().wishes.sound = sound;
        let asked = if is_paused { self.context.suspend() } else { self.context.resume() };
        asked.map(drop).map_err(failure)
    }
}

/// Seconds of sound that the browser prepares each time.
fn base_latency(context: &AudioContext) -> f64 {
    get(context, "baseLatency").as_f64().unwrap_or_default()
}

/// A property that some browsers, or `web-sys`, lack.
fn get(of: &JsValue, name: &str) -> JsValue {
    Reflect::get(of, &name.into()).unwrap_or(JsValue::UNDEFINED)
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.inbox.borrow_mut().wishes.sound = None;
        drop::<Result<_, JsValue>>(self.context.close());
    }
}
