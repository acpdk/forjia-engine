//! The mix as a program of its own, for the thread of a browser that feeds the speakers. That thread
//! shares no memory with the game, and `web/speakers.js` is the only one that uses this.

use forja_audio::CHANNELS;
use wasm_bindgen::prelude::wasm_bindgen;

/// [`forja_audio::Station`], for JavaScript.
#[wasm_bindgen]
#[derive(Default)]
pub struct Station {
    station: forja_audio::Station,
    samples: Vec<f32>,
}

#[wasm_bindgen]
impl Station {
    /// Silent until it is told what to play.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Does what the game says.
    pub fn obey(&mut self, orders: &[u8]) {
        self.station.obey(orders);
    }

    /// Mixes the next `frames`. Gives where they are in the memory of this program, left and right in
    /// turns, until the next call.
    pub fn mix(&mut self, frames: usize) -> *const f32 {
        self.samples.resize(frames.saturating_mul(CHANNELS), 0.0);
        self.station.fill(&mut self.samples);
        self.samples.as_ptr()
    }

    /// How the mix goes, for the game; nothing until it starts.
    pub fn report(&self) -> Option<Vec<u8>> {
        self.station.report()
    }
}
