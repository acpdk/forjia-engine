use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{Array, Float32Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AudioContext, AudioContextOptions, AudioContextState, AudioWorkletNode,
    AudioWorkletNodeOptions, MessageEvent, MessagePort,
};

use super::events::Inbox;
use super::{Instant, failure};
use crate::{PlatformError, SoundOutput};

const CHANNELS: u32 = 2;
/// Frames mixed at once.
const BLOCK_FRAMES: u32 = 256;
/// The least sound prepared. The game mixes between two pictures, so it must last for more than one.
const LEAST_AHEAD: u32 = 1_536;
/// The most, however often the sound was cut.
const MOST_AHEAD: u32 = 9_600;
/// The program of the thread of the speakers, beside the page. It has the queue of what is mixed.
const PROGRAM: &str = "speakers.js";
/// Longest silence that is skipped at once.
const LONGEST_SKIP: f64 = 0.1;

type Fill = dyn FnMut(&mut [f32]);
type Current = Rc<RefCell<Option<Rc<RefCell<Feed>>>>>;

/// The sound of the page, not playing yet.
pub struct Speakers {
    inbox: Rc<RefCell<Inbox>>,
    current: Current,
    buffer_frames: u32,
}

/// Sound going out. It stops when this is dropped.
pub struct Playback {
    inbox: Rc<RefCell<Inbox>>,
    current: Current,
    context: AudioContext,
}

/// Mixes on the thread of the game and gives it to the one of the speakers in time.
pub(crate) struct Feed {
    context: AudioContext,
    fill: Box<Fill>,
    /// `None` until its program is ready.
    port: Option<MessagePort>,
    is_paused: bool,
    /// Frames given, and those that were already heard.
    given: f64,
    heard: f64,
    /// Frames to have ready.
    ahead: u32,
    cuts: f64,
    /// When silence was last skipped.
    skipped: Instant,
}

impl Speakers {
    pub(crate) fn new(inbox: Rc<RefCell<Inbox>>, current: Current, buffer_frames: u32) -> Self {
        Self { inbox, current, buffer_frames }
    }

    /// Starts to play what `fill` writes: `rate` samples of 32 bits per second for each side, left
    /// and right in turns. A browser stays silent until the player presses something; the sound goes
    /// on meanwhile, without being heard.
    ///
    /// # Errors
    /// When the browser has no sound.
    pub fn play(
        self,
        rate: u32,
        fill: impl FnMut(&mut [f32]) + Send + 'static,
    ) -> Result<(Playback, SoundOutput), PlatformError> {
        let options = AudioContextOptions::new();
        options.set_sample_rate(rate as f32);
        options.set_latency_hint(&"interactive".into());
        let context = AudioContext::new_with_context_options(&options).map_err(failure)?;
        let ahead = self.buffer_frames.max(LEAST_AHEAD).next_multiple_of(BLOCK_FRAMES);
        let feed = Rc::new(RefCell::new(Feed {
            context: context.clone(),
            fill: Box::new(fill),
            port: None,
            is_paused: false,
            given: 0.0,
            heard: 0.0,
            ahead,
            cuts: 0.0,
            skipped: Instant::now(),
        }));
        *self.current.borrow_mut() = Some(Rc::clone(&feed));
        self.inbox.borrow_mut().wishes.sound = Some(context.clone());
        spawn_local(async move {
            if let Err(error) = connect(&feed).await {
                super::page::warn(&format!("the game has no sound: {error}"));
            }
        });
        let output = SoundOutput {
            driver: "web_audio",
            device_rate: context.sample_rate() as i32,
            buffer_frames: i32::try_from(ahead).unwrap_or(i32::MAX),
        };
        Ok((Playback { inbox: self.inbox, current: self.current, context }, output))
    }
}

/// Starts the program of the speakers and listens to how much it has played.
async fn connect(feed: &Rc<RefCell<Feed>>) -> Result<(), PlatformError> {
    let context = feed.borrow().context.clone();
    let program = context.audio_worklet().and_then(|it| it.add_module(PROGRAM)).map_err(failure)?;
    JsFuture::from(program).await.map_err(failure)?;
    let options = AudioWorkletNodeOptions::new();
    options.set_number_of_inputs(0);
    options.set_output_channel_count(&Array::of1(&CHANNELS.into()));
    let node =
        AudioWorkletNode::new_with_options(&context, "speakers", &options).map_err(failure)?;
    node.connect_with_audio_node(&context.destination()).map_err(failure)?;
    let port = node.port().map_err(failure)?;
    let owner = Rc::clone(feed);
    let hear = Closure::<dyn Fn(MessageEvent)>::new(move |event: MessageEvent| {
        let numbers = Array::from(&event.data());
        let number = |at| numbers.get(at).as_f64().unwrap_or_default();
        owner.borrow_mut().note(number(0), number(1));
    });
    port.set_onmessage(Some(hear.as_ref().unchecked_ref()));
    hear.forget();
    feed.borrow_mut().port = Some(port);
    Ok(())
}

impl Feed {
    /// The speakers have played `heard` frames in all and had nothing to play `cuts` times.
    fn note(&mut self, heard: f64, cuts: f64) {
        self.heard = heard;
        if cuts > self.cuts {
            self.cuts = cuts;
            let longer = self.ahead.saturating_add(self.ahead / 2);
            self.ahead = longer.next_multiple_of(BLOCK_FRAMES).min(MOST_AHEAD);
        }
        self.keep_up();
    }

    /// Mixes what the speakers need. While the browser keeps them silent, the sound passes as if it
    /// was heard, or all of it would start together at the first press.
    pub(crate) fn keep_up(&mut self) {
        let silence = self.skipped.elapsed().as_secs_f64().min(LONGEST_SKIP);
        self.skipped = Instant::now();
        if self.is_paused {
            return;
        }
        let is_heard = self.context.state() == AudioContextState::Running;
        let Some(port) = self.port.clone().filter(|_| is_heard) else {
            let frames = silence * f64::from(self.context.sample_rate());
            let mut skipped = vec![0.0; (frames as usize).saturating_mul(CHANNELS as usize)];
            return (self.fill)(&mut skipped);
        };
        while self.given - self.heard < f64::from(self.ahead) {
            let mut block = [0.0; (BLOCK_FRAMES * CHANNELS) as usize];
            (self.fill)(&mut block);
            // It only fails when the page is closing.
            drop(port.post_message(&Float32Array::from(&block[..])));
            self.given += f64::from(BLOCK_FRAMES);
        }
    }
}

impl Playback {
    /// Stops the sound where it is, or goes on from there.
    ///
    /// # Errors
    /// When the browser refuses.
    pub fn set_paused(&self, is_paused: bool) -> Result<(), PlatformError> {
        if let Some(feed) = &*self.current.borrow() {
            feed.borrow_mut().is_paused = is_paused;
        }
        let sound = (!is_paused).then(|| self.context.clone());
        self.inbox.borrow_mut().wishes.sound = sound;
        let asked = if is_paused { self.context.suspend() } else { self.context.resume() };
        asked.map(drop).map_err(failure)
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.inbox.borrow_mut().wishes.sound = None;
        *self.current.borrow_mut() = None;
        drop::<Result<_, JsValue>>(self.context.close());
    }
}
