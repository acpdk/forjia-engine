use std::mem::ManuallyDrop;

use sdl3::AudioSubsystem;
use sdl3::audio::{
    AudioCallback, AudioDevice, AudioFormat, AudioSpec, AudioStream, AudioStreamWithCallback,
};
use serde::Serialize;

use crate::platform::{PlatformError, failure};

const CHANNELS: usize = 2;
/// Frames mixed at once; a device that asks for more gets several blocks.
const BLOCK_FRAMES: usize = 1_024;

/// The system's default speakers or headphones, not playing yet.
pub struct Speakers(AudioSubsystem);

/// Sound going out. It stops when this is dropped.
pub struct Playback {
    stream: ManuallyDrop<AudioStreamWithCallback<Feeder>>,
    _device: AudioDevice,
}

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
    /// Starts the sound system. `buffer_frames` is how much sound is prepared each time: less is
    /// heard sooner and leaves less time to mix it.
    pub(crate) fn find(sdl: &sdl3::Sdl, buffer_frames: u32) -> Result<Self, PlatformError> {
        sdl3::hint::set("SDL_AUDIO_DEVICE_SAMPLE_FRAMES", &buffer_frames.to_string());
        sdl.audio().map(Self).map_err(failure)
    }

    /// Starts to play what `fill` writes: `rate` samples of 32 bits per second for each side, left
    /// and right in turns. SDL calls it on a thread of high priority, so it must not wait. The
    /// sound moves to the new device when the player changes the default one.
    ///
    /// # Errors
    /// When the device cannot be opened.
    pub fn play(
        self,
        rate: u32,
        fill: impl FnMut(&mut [f32]) + Send + 'static,
    ) -> Result<(Playback, SoundOutput), PlatformError> {
        let speakers = self.0.default_playback_device();
        let (own, _) = speakers.format().map_err(failure)?;
        let spec = |freq| AudioSpec {
            freq,
            channels: Some(CHANNELS as i32),
            format: Some(AudioFormat::f32_sys()),
        };
        // Opened first at its own rate. If it is not `rate`, SDL converts the mix; Windows would
        // give up its short buffers to do it.
        let device = self.0.open_playback_device(&spec(own.freq)).map_err(failure)?;
        let feeder = Feeder { fill: Box::new(fill), block: [0.0; BLOCK_FRAMES * CHANNELS] };
        let mix = spec(i32::try_from(rate).ok());
        let stream = speakers.open_playback_stream_with_callback(&mix, feeder).map_err(failure)?;
        let playback = Playback { stream: ManuallyDrop::new(stream), _device: device };
        let (format, frames) = speakers.format().map_err(failure)?;
        playback.stream.resume().map_err(failure)?;
        let output = SoundOutput {
            driver: self.0.current_audio_driver(),
            device_rate: format.freq.unwrap_or(0),
            buffer_frames: frames.unwrap_or(0),
        };
        Ok((playback, output))
    }
}

impl Playback {
    /// Stops the sound where it is, or goes on from there.
    ///
    /// # Errors
    /// When the device refuses.
    pub fn set_paused(&self, is_paused: bool) -> Result<(), PlatformError> {
        if is_paused { self.stream.pause() } else { self.stream.resume() }.map_err(failure)
    }
}

impl Drop for Playback {
    /// The sdl3 crate frees the callback before it closes the stream, so the sound thread could
    /// still be using it. Pausing waits for that thread and keeps it out; if it fails, the stream
    /// is left to the end of the program.
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        if self.stream.pause().is_ok() {
            // SAFETY: this is the only place that drops the stream, and it runs once.
            unsafe { ManuallyDrop::drop(&mut self.stream) }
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
