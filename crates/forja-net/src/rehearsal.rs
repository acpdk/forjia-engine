//! A whole game over an invented bad network, to know how it would feel before anybody plays it.
//!
//! Time is invented too, so it takes what the rules take and always gives the same answer.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use forja_core::{Game, HashError, Levels, Vec3, World};
use forja_schema::InputLog;

use crate::{BadPacket, Client, Link, Server, Weather, begins_at};

/// How finely time is cut.
const STEP: Duration = Duration::from_micros(250);
/// Time after the last tick for everything to arrive.
const REST: Duration = Duration::from_secs(2);
/// The clocks of two computers differ by about this much: one part in so many.
const CLOCK_ERROR: f64 = 10_000.0;

/// What the game was for one player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// Ticks in which what the player did had not arrived, so the server guessed.
    pub late_ticks: u64,
    /// Times that something was guessed wrong and put right.
    pub corrections: u64,
    /// Ticks played again, in the whole game.
    pub replayed: u64,
    /// Most ticks played again before one picture.
    pub most_replayed: usize,
    /// Ticks in which the game stood still, waiting for the server.
    pub stopped: u64,
    /// How much later the server says that something happened than the player saw it, in ticks: the
    /// middle one of all ticks.
    pub ahead: u64,
    /// How far each thing that moved was seen from where it was, in metres: what 50, 95 and 100 of
    /// every 100 did not pass.
    pub error: [f32; 3],
    /// The same for the things of this player alone.
    pub own_error: [f32; 3],
    /// How much farther than it really did each thing that moved seemed to go in one tick, in metres, with the same
    /// shares: a jump, when it is much.
    pub jump: [f32; 3],
    /// Bytes each second to the server and from it.
    pub bytes_per_second: [u64; 2],
    /// Whether the game ended as the one of the server, and was the same all along.
    pub is_same: bool,
}

/// What became of a game.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// The fingerprint of the server's game at the end. Without late ticks it is the one of the same
    /// input log played in one computer.
    pub hash: u64,
    /// Each player's.
    pub players: Vec<Seen>,
}

/// Where everything is after a tick.
type Places = BTreeMap<String, Vec3>;

struct Seat<'a, G: Game> {
    client: Client<'a, G>,
    up: Link,
    down: Link,
    seen: Seen,
    /// What was seen after each tick, the first time.
    shown: BTreeMap<u64, Places>,
    ahead: Vec<u64>,
    /// How wrong its clock is, in parts of [`CLOCK_ERROR`].
    drift: u32,
}

/// Plays `inputs` with one computer for each player and a server, whose connections are as `weather`
/// says of each. `owner` says which player an entity is of.
///
/// # Errors
/// When the game's own state cannot be serialized.
pub fn rehearse<'a, G: Game>(
    game: &'a G,
    levels: impl Into<Levels<'a>>,
    inputs: &InputLog,
    (weather, seed): (&[Weather], u64),
    owner: impl Fn(&str) -> Option<usize>,
) -> Result<Outcome, HashError> {
    let levels = levels.into();
    let mut server = Server::new(game, levels, Duration::ZERO);
    let mut seats: Vec<Seat<G>> = Vec::new();
    for (player, weather) in weather.iter().enumerate().take(G::PLAYERS) {
        server.join(player, Duration::ZERO);
        let link = |way| Link::new(weather.clone(), seed ^ (player as u64) << 32 ^ way);
        seats.push(Seat {
            client: Client::new(game, levels, player),
            up: link(1),
            down: link(2),
            seen: Seen::default(),
            shown: BTreeMap::new(),
            ahead: Vec::new(),
            drift: player as u32 % 3,
        });
    }
    let mut truth: VecDeque<Places> = VecDeque::new();
    let length = begins_at(inputs.ticks, G::TICKS_PER_SECOND);
    let end = Duration::from_micros(u64::try_from(length).unwrap_or_default()).saturating_add(REST);
    let mut now = Duration::ZERO;
    while now < end {
        for (player, seat) in seats.iter_mut().enumerate() {
            while let Some(packet) = seat.up.arrived(now) {
                ignore_bad(server.receive(player, &packet, now));
            }
        }
        while server.next_at() <= now && server.ticks() < inputs.ticks {
            server.play(now)?;
            truth.push_back(places(server.game().world()));
            for (player, seat) in seats.iter_mut().enumerate() {
                if let Some(packet) = server.packet_for(player) {
                    seat.down.send(now, packet);
                }
            }
        }
        if server.ticks() == inputs.ticks && now.subsec_millis().is_multiple_of(20) {
            // The last ticks may be lost too.
            for (player, seat) in seats.iter_mut().enumerate() {
                let packet = server.packet_for(player);
                packet.into_iter().for_each(|packet| seat.down.send(now, packet));
            }
        }
        for seat in &mut seats {
            seat.pass(now, inputs)?;
        }
        now = now.saturating_add(STEP);
    }
    let hash = server.game().world().hash()?;
    let seconds = inputs.ticks.checked_div(G::TICKS_PER_SECOND.into()).unwrap_or_default().max(1);
    let mut players = Vec::new();
    for (player, seat) in seats.into_iter().enumerate() {
        let late_ticks = server.late_ticks(player);
        players.push(
            seat.finish(&truth, (hash, seconds), late_ticks, |id| owner(id) == Some(player))?,
        );
    }
    Ok(Outcome { hash, players })
}

fn ignore_bad(received: Result<(), BadPacket>) {
    // The invented network loses packets and never damages them.
    debug_assert_eq!(received, Ok(()));
}

impl<G: Game> Seat<'_, G> {
    /// Does what the computer of this player does at `now`.
    fn pass(&mut self, now: Duration, inputs: &InputLog) -> Result<(), HashError> {
        // Its clock goes a little faster.
        let own_now = now.saturating_add(now.saturating_mul(self.drift).div_f64(CLOCK_ERROR));
        while let Some(packet) = self.down.arrived(now) {
            ignore_bad(self.client.receive(&packet, own_now));
        }
        while self.client.next_at().is_some_and(|at| at <= own_now) {
            let replayed = self.client.settle()?.replayed;
            let tick = self.client.ticks();
            if tick >= inputs.ticks {
                // Only what the server says is left.
                break;
            }
            let seen = &mut self.seen;
            seen.corrections = seen.corrections.saturating_add(u64::from(replayed > 0));
            seen.replayed = seen.replayed.saturating_add(replayed as u64);
            seen.most_replayed = seen.most_replayed.max(replayed);
            if !self.client.play(&inputs.of_player(self.client.player(), tick)) {
                seen.stopped = seen.stopped.saturating_add(1);
                continue;
            }
            let ticks = self.client.ticks();
            self.ahead.push(ticks.saturating_sub(self.client.sure_ticks()));
            let shown = self.client.as_seen(|seen| places(seen.world()));
            self.shown.insert(ticks, shown);
            self.up.send(now, self.client.packet());
        }
        Ok(())
    }

    fn finish(
        mut self,
        truth: &VecDeque<Places>,
        (hash, seconds): (u64, u64),
        late_ticks: u64,
        is_own: impl Fn(&str) -> bool,
    ) -> Result<Seen, HashError> {
        let (mut own, mut others, mut jumps) = (Vec::new(), Vec::new(), Vec::new());
        for (tick, shown) in &self.shown {
            let place = usize::try_from(tick.saturating_sub(1)).unwrap_or(usize::MAX);
            let Some(real) = truth.get(place) else { continue };
            let before = place.checked_sub(1).and_then(|place| truth.get(place));
            let last = tick.checked_sub(1).and_then(|tick| self.shown.get(&tick));
            for (id, real) in real {
                let has_moved = before.and_then(|it| it.get(id)) != Some(real);
                if let Some(shown) = shown.get(id).filter(|shown| has_moved || *shown != real) {
                    let error = shown.distance(*real);
                    if is_own(id) {
                        own.push(error)
                    } else {
                        others.push(error)
                    }
                    let steps =
                        before.and_then(|it| it.get(id)).zip(last.and_then(|it| it.get(id)));
                    if let Some((real_before, shown_before)) = steps {
                        jumps.push((*shown - *shown_before).distance(*real - *real_before));
                    }
                }
            }
        }
        self.ahead.sort_unstable();
        let ahead = self.ahead.get(self.ahead.len() / 2).copied().unwrap_or_default();
        let is_same = self.client.sure().hash()? == hash && self.client.differs_since().is_none();
        let per_second = |bytes: u64| bytes.checked_div(seconds).unwrap_or_default();
        Ok(Seen {
            late_ticks,
            ahead,
            error: shares(others),
            own_error: shares(own),
            jump: shares(jumps),
            bytes_per_second: [per_second(self.up.bytes), per_second(self.down.bytes)],
            is_same,
            ..self.seen
        })
    }
}

fn places<S>(world: &World<S>) -> Places {
    world.bodies.iter().map(|(id, body)| (id.clone(), body.position)).collect()
}

/// What 50, 95 and 100 of every 100 do not pass.
fn shares(mut all: Vec<f32>) -> [f32; 3] {
    all.sort_unstable_by(f32::total_cmp);
    let last = all.len().saturating_sub(1);
    [50, 95, 100]
        .map(|share| all.get(last.saturating_mul(share) / 100).copied().unwrap_or_default())
}
