//! A whole game for who comes when it has begun, in parts that may be lost.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use miniz_oxide::deflate::compress_to_vec;
use miniz_oxide::inflate::decompress_to_vec_with_limit;
use serde::{Deserialize, Serialize};

use crate::held::Tick;
use crate::messages::{read, write};

/// With what goes besides, it fits in a packet.
const PART_BYTES: usize = 1_000;
/// Parts after the first that is missing that may be on their way.
const WINDOW: u16 = 64;
/// Parts that leave at once. With 120 ticks per second this is 360 KB each second.
const AT_ONCE: usize = 3;
/// A part that is not known to have arrived is sent again after this long.
const AGAIN: Duration = Duration::from_millis(250);
/// More than any save.
const MOST_BYTES: usize = 32 * 1024 * 1024;
/// Little is gained by looking longer for what repeats.
const EFFORT: u8 = 4;

/// What a copy holds: what everybody did in its last tick, which those after it only change, and the game as
/// [`Simulation::renewed`](forja_core::Simulation::renewed) gives it.
pub(crate) type Whole = (Tick, String);

/// The game after `tick` ticks.
#[derive(Clone)]
pub(crate) struct Copy {
    pub(crate) tick: u64,
    bytes: Arc<[u8]>,
}

/// One part of a [`Copy`].
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(crate) struct Part {
    tick: u64,
    number: u16,
    /// How many there are.
    of: u16,
    bytes: Vec<u8>,
}

/// What somebody has of a copy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub(crate) struct Got {
    tick: u64,
    /// The first part that is missing.
    missing: u16,
    /// Which of the next ones are there, the nearest in the lowest bit.
    after: u64,
}

impl Copy {
    /// Nothing when it is too large to send.
    pub(crate) fn of(tick: u64, whole: &Whole) -> Option<Self> {
        let bytes: Arc<[u8]> = compress_to_vec(&write(whole), EFFORT).into();
        u16::try_from(bytes.len().div_ceil(PART_BYTES)).ok().map(|_| Self { tick, bytes })
    }

    fn part(&self, number: u16) -> Option<Part> {
        let of = u16::try_from(self.bytes.len().div_ceil(PART_BYTES)).ok()?;
        let bytes = self.bytes.chunks(PART_BYTES).nth(number.into())?.to_vec();
        Some(Part { tick: self.tick, number, of, bytes })
    }
}

/// A copy on its way to somebody.
pub(crate) struct Sending {
    pub(crate) copy: Copy,
    got: Got,
    /// When each part that may not have arrived was sent.
    sent: BTreeMap<u16, Duration>,
}

impl Sending {
    pub(crate) fn new(copy: Copy) -> Self {
        let got = Got { tick: copy.tick, ..Got::default() };
        Self { copy, got, sent: BTreeMap::new() }
    }

    /// The other side says what it has.
    pub(crate) fn note(&mut self, got: Got) {
        // One that was late on its way says less.
        if got.tick == self.copy.tick && got.missing >= self.got.missing {
            self.got = got;
            self.sent = self.sent.split_off(&got.missing);
        }
    }

    /// What to send now.
    pub(crate) fn parts(&mut self, now: Duration) -> Vec<Part> {
        let Got { missing, after, .. } = self.got;
        let is_missing = |ahead: &u16| {
            let bit = ahead.checked_sub(1).and_then(|bit| after.checked_shr(bit.into()));
            bit.is_none_or(|bits| bits & 1 == 0)
        };
        let mut parts = Vec::new();
        for number in (0..=WINDOW).filter(is_missing).map(|ahead| missing.saturating_add(ahead)) {
            let is_late = |at: &Duration| now.saturating_sub(*at) >= AGAIN;
            if self.sent.get(&number).is_none_or(is_late) {
                let Some(part) = self.copy.part(number) else { break };
                self.sent.insert(number, now);
                parts.push(part);
            }
            if parts.len() >= AT_ONCE {
                break;
            }
        }
        parts
    }
}

/// A copy that is arriving.
#[derive(Default)]
pub(crate) struct Receiving {
    tick: u64,
    parts: Vec<Option<Vec<u8>>>,
}

impl Receiving {
    /// Takes a part. When it was the last that was missing, gives the copy and after how many ticks it is.
    pub(crate) fn take(&mut self, part: Part) -> Option<(u64, Whole)> {
        if self.parts.len() != usize::from(part.of) || self.tick != part.tick {
            if part.tick < self.tick {
                return None;
            }
            // The server made a newer one.
            self.tick = part.tick;
            self.parts = vec![None; part.of.into()];
        }
        *self.parts.get_mut(usize::from(part.number))? = Some(part.bytes);
        let whole: Option<Vec<&[u8]>> = self.parts.iter().map(Option::as_deref).collect();
        let whole = decompress_to_vec_with_limit(&whole?.concat(), MOST_BYTES).ok()?;
        Some((self.tick, read(&whole).ok()?))
    }

    pub(crate) fn got(&self) -> Got {
        let missing = self.parts.iter().position(Option::is_none).unwrap_or(self.parts.len());
        let next = self.parts.iter().skip(missing).skip(1).take(WINDOW.into());
        let after = next.zip(0_u32..).filter(|(part, _)| part.is_some());
        Got {
            tick: self.tick,
            missing: u16::try_from(missing).unwrap_or(u16::MAX),
            after: after.fold(0, |bits, (_, place)| bits | 1_u64.checked_shl(place).unwrap_or(0)),
        }
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_arrives_whole_however_many_parts_are_lost() {
        // Nothing repeats in it, so it takes many parts.
        let mut dice = 1_u64;
        let mut number = || {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
            dice >> 20
        };
        let save: String = (0..20_000).map(|_| format!("{:x},", number())).collect();
        let mut sending = Sending::new(Copy::of(7, &(vec![None], save.clone())).unwrap());
        let (mut receiving, mut now, mut sent) = (Receiving::default(), Duration::ZERO, 0);
        let (tick, arrived) = 'all: loop {
            now += Duration::from_millis(8);
            for part in sending.parts(now) {
                sent += 1;
                if number() % 4 != 0
                    && let Some(whole) = receiving.take(part)
                {
                    break 'all whole;
                }
            }
            if number() % 4 != 0 {
                sending.note(receiving.got());
            }
        };
        assert!(tick == 7 && arrived == (vec![None], save));
        let parts = receiving.parts.len();
        assert!(parts > 64 && sent < parts * 2, "{sent} sent for {parts}");
        assert!(now < Duration::from_secs(5), "{now:?}");
    }
}
