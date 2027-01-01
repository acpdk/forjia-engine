use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::held::{Held, Tick};

/// Largest packet, unless what the players do in a single tick does not fit: every network carries
/// it whole, also inside an encrypted connection and with what a host adds.
pub const MAX_PACKET_BYTES: usize = 1_090;

/// What a client says in each tick. It repeats what the server may not have, so nothing is asked
/// again when a packet is lost.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(crate) struct FromClient {
    /// Ticks of the server that it has.
    pub(crate) heard: u64,
    /// The tick of the first of `holds`.
    pub(crate) first: u64,
    /// What the player does, each with for how many ticks.
    pub(crate) holds: Vec<(u16, Held)>,
}

/// What the server says to each client in each tick.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(crate) struct FromServer {
    /// The first tick that it tells.
    pub(crate) first: u64,
    /// How many it tells.
    pub(crate) count: u16,
    /// What changes since the tick before the first: how many ticks after the first, which player and
    /// what they do since then.
    pub(crate) changes: Vec<(u16, u8, Option<Held>)>,
    /// How long before it was needed a tick of this client arrived, in microseconds; negative when
    /// it was late.
    pub(crate) arrival: Option<(u64, i64)>,
    /// After how many ticks, of those told, everybody [renews](forja_core::Simulation::renewed) the game.
    pub(crate) renewed: Vec<u64>,
    /// The fingerprint of the game after so many ticks.
    pub(crate) check: Option<(u64, u64)>,
}

impl FromServer {
    /// Tells `ticks`, which begin at `first` and come after `before`.
    pub(crate) fn telling<'a>(
        first: u64,
        mut before: &'a Tick,
        ticks: impl Iterator<Item = &'a Tick>,
    ) -> Self {
        let mut told = Self {
            first,
            count: 0,
            changes: Vec::new(),
            arrival: None,
            renewed: Vec::new(),
            check: None,
        };
        for tick in ticks.take(usize::from(u16::MAX)) {
            for ((held, was), player) in tick.iter().zip(before).zip(0..=u8::MAX) {
                if held != was {
                    told.changes.push((told.count, player, held.clone()));
                }
            }
            told.count = told.count.saturating_add(1);
            before = tick;
        }
        told
    }

    /// Every tick told, with its number. `now` is what everybody did before the first.
    pub(crate) fn ticks(&self, mut now: Tick) -> impl Iterator<Item = (u64, Tick)> {
        let mut changes = self.changes.iter().peekable();
        (0..self.count).map(move |later| {
            while let Some((_, player, held)) = changes.next_if(|it| it.0 <= later) {
                if let Some(place) = now.get_mut(usize::from(*player)) {
                    place.clone_from(held);
                }
            }
            (self.first.saturating_add(later.into()), now.clone())
        })
    }
}

/// A packet that is damaged, or that no game like this one sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadPacket;

impl fmt::Display for BadPacket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the packet is damaged or is not of this game")
    }
}

impl std::error::Error for BadPacket {}

pub(crate) fn write(message: &impl Serialize) -> Vec<u8> {
    // Numbers and lists of them always can be written.
    postcard::to_allocvec(message).unwrap_or_default()
}

pub(crate) fn read<M: DeserializeOwned>(packet: &[u8]) -> Result<M, BadPacket> {
    match postcard::take_from_bytes(packet) {
        Ok((message, [])) => Ok(message),
        _ => Err(BadPacket),
    }
}

#[cfg(test)]
mod tests {
    use forja_schema::{Controls, InputFrame};

    use super::*;

    #[test]
    fn ticks_that_hardly_change_take_a_few_bytes_and_come_back_equal() {
        let controls = Controls { actions: vec!["jump"], axes: vec!["x"], players: 3 };
        let held = |x: f32| {
            let axes = [("x".to_string(), x)].into();
            Some(Held::of(&InputFrame { actions: ["jump".to_string()].into(), axes }, &controls))
        };
        let still = vec![held(1.0), None, held(0.0)];
        let moved = vec![held(1.0), held(0.5), None];
        let ticks = [still.clone(), still.clone(), moved.clone(), moved, still];
        let before = vec![None, None, held(1.0)];
        let told = FromServer::telling(7, &before, ticks.iter());
        let packet = write(&told);
        assert!(packet.len() < 60, "{} bytes", packet.len());
        let read: FromServer = read(&packet).unwrap();
        assert_eq!(read, told);
        assert!(read.ticks(before).eq((7..).zip(ticks)));
    }

    #[test]
    fn a_damaged_packet_is_refused() {
        let packet = write(&FromClient { heard: 1, first: 2, holds: vec![(3, Held::default())] });
        for length in 0..packet.len() {
            assert_eq!(read::<FromClient>(&packet[..length]), Err(BadPacket));
        }
        assert_eq!(read::<FromClient>(&[packet, vec![0]].concat()), Err(BadPacket));
    }
}
