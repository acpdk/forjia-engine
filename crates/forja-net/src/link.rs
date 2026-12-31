use std::collections::BTreeMap;
use std::time::Duration;

use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;

/// How bad a connection is, in each way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weather {
    /// Time that every packet takes.
    pub delay: Duration,
    /// Most that a packet takes besides. Few take nearly so much, and one may overtake another.
    pub jitter: Duration,
    /// Share of the packets that never arrive, from 0 to 1.
    pub loss: f64,
    /// When nothing arrives at all, from the first to the second.
    pub cut: Option<(Duration, Duration)>,
}

/// One way of an invented connection, which does the same for the same seed.
pub struct Link {
    weather: Weather,
    random: Pcg32,
    /// By when they arrive, and then in the order they were sent.
    flying: BTreeMap<(Duration, u64), Vec<u8>>,
    /// Packets sent, those lost included.
    pub packets: u64,
    /// Their bytes.
    pub bytes: u64,
}

impl Link {
    /// A connection on which nothing was sent yet.
    pub fn new(weather: Weather, seed: u64) -> Self {
        let random = Pcg32::seed_from_u64(seed);
        Self { weather, random, flying: BTreeMap::new(), packets: 0, bytes: 0 }
    }

    /// Sends a packet at `now`.
    pub fn send(&mut self, now: Duration, packet: Vec<u8>) {
        self.packets = self.packets.saturating_add(1);
        self.bytes = self.bytes.saturating_add(packet.len() as u64);
        let (luck, share) = (self.share(), self.share());
        let is_cut = self.weather.cut.is_some_and(|(from, to)| (from..to).contains(&now));
        if luck < self.weather.loss || is_cut {
            return;
        }
        let more = self.weather.jitter.mul_f64(share * share * share);
        let at = now.saturating_add(self.weather.delay).saturating_add(more);
        self.flying.insert((at, self.packets), packet);
    }

    /// The next packet that has arrived by `now`.
    pub fn arrived(&mut self, now: Duration) -> Option<Vec<u8>> {
        let first = self.flying.first_entry().filter(|it| it.key().0 <= now)?;
        Some(first.remove())
    }

    /// From 0 to nearly 1.
    fn share(&mut self) -> f64 {
        f64::from(self.random.next_u32()) / (f64::from(u32::MAX) + 1.0)
    }
}
