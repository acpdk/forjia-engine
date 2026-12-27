use std::mem::ManuallyDrop;

use sdl3::AudioSubsystem;
use sdl3::audio::{AudioCallback, AudioFormat, AudioSpec, AudioStream, AudioStreamWithCallback};
use serde::Serialize;

use crate::platform::{PlatformError, failure};

const CHANNELS: usize = 2;
/// Rates that sound good and that a computer mixes with ease.
const GOOD_RATES: std::ops::RangeInclusive<i32> = 44_100..=192_000;
const USUAL_RATE: i32 = 48_000;
/// Frames mixed at once; a device that asks for more gets several blocks.
const BLOCK_FRAMES: usize = 1_024;

/// The system's default speakers or headphones, not playing yet.
pub struct Speakers {
    audio: AudioSubsystem,
    rate: i32,
}

/// Sound going out. It stops when this is dropped.
pub struct Playback(ManuallyDrop<AudioStreamWithCallback<Feeder>>);

/// How sound reaches the speakers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SoundOutput {
    /// SDL's name of the sound system, such as `pipewire`, `wasapi` or `coreaudio`.
    pub driver: &'static str,
    /// Samples per second of the device; when it is not that of the mix, SDL converts it.
    pub device_rate: i32,
    /// Frames the device asks for each time; the system may not grant what was requested.
    pub buffer_frames: i32,
}

impl Speakers {
    /// Looks for the speakers. `buffer_frames` is how much sound is prepared each time: less is
    /// heard sooner and leaves less time to mix it.
    pub(crate) fn find(sdl: &sdl3::Sdl, buffer_frames: u32) -> Result<Self, PlatformError> {
        sdl3::hint::set("SDL_AUDIO_DEVICE_SAMPLE_FRAMES", &buffer_frames.to_string());
        let audio = sdl.audio().map_err(failure)?;
        let (format, _) = audio.default_playback_device().format().map_err(failure)?;
        let rate = format.freq.filter(|rate| GOOD_RATES.contains(rate)).unwrap_or(USUAL_RATE);
        Ok(Self { audio, rate })
    }

    /// Samples per second to mix at: those of the device, so that nothing is converted.
    pub fn rate(&self) -> u32 {
        self.rate.unsigned_abs()
    }

    /// Starts to play what `fill` writes: 32-bit samples, left and right in turns. SDL calls it on
    /// a thread of high priority, so it must not wait. The sound moves to the new device when the
    /// player changes the default one.
    ///
    /// # Errors
    /// When the device cannot be opened.
    pub fn play(
        self,
        fill: impl FnMut(&mut [f32]) + Send + 'static,
    ) -> Result<(Playback, SoundOutput), PlatformError> {
        let wanted = AudioSpec {
            freq: Some(self.rate),
            channels: Some(CHANNELS as i32),
            format: Some(AudioFormat::f32_sys()),
        };
        let feeder = Feeder { fill: Box::new(fill), block: [0.0; BLOCK_FRAMES * CHANNELS] };
        let device = self.audio.default_playback_device();
        let stream = device.open_playback_stream_with_callback(&wanted, feeder).map_err(failure)?;
        let playback = Playback(ManuallyDrop::new(stream));
        let (format, frames) = device.format().map_err(failure)?;
        playback.0.resume().map_err(failure)?;
        let output = SoundOutput {
            driver: self.audio.current_audio_driver(),
            device_rate: format.freq.unwrap_or(self.rate),
            buffer_frames: frames.unwrap_or(0),
        };
        Ok((playback, output))
    }
}

impl Drop for Playback {
    /// The sdl3 crate frees the callback before it closes the stream, so the sound thread could
    /// still be using it. Pausing waits for that thread and keeps it out; if it fails, the stream
    /// is left to the end of the program.
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        if self.0.pause().is_ok() {
            // SAFETY: this is the only place that drops the stream, and it runs once.
            unsafe { ManuallyDrop::drop(&mut self.0) }
        }
    }
}

type Fill = dyn FnMut(&mut [f32]) + Send;

struct Feeder {
    fill: Box<Fill>,
    block: [f32; BLOCK_FRAMES * CHANNELS],
}

impl AudioCallback<f32> for Feeder {
    fn callback(&mut self, stream: &mut AudioStream, requested: i32) {
        let mut left = usize::try_from(requested).unwrap_or(0).next_multiple_of(CHANNELS);
        while left > 0 {
            let length = left.min(self.block.len());
            let Some(block) = self.block.get_mut(..length) else { return };
            (self.fill)(block);
            // It only fails without memory; the device then plays silence.
            if stream.put_data_f32(block).is_err() {
                return;
            }
            left = left.saturating_sub(length);
        }
    }
}
