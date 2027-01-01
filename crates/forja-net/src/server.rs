use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use forja_core::{Game, HashError, Input, Levels, Simulation, controls_of};
use forja_schema::Controls;

use crate::copy::{Copy, Got, Part, Sending};
use crate::held::{Held, Tick};
use crate::messages::{BadPacket, FromClient, FromServer, MAX_PACKET_BYTES, read, write};
use crate::{LONGEST_GUESS, LONGEST_SILENCE, REMEMBERED, begins_at, micros, ticks_in};

/// A copy of the game serves those who come so long after it was made.
const COPY_LASTS: Duration = Duration::from_secs(5);

/// The game that counts. It plays a tick when it is due with what has arrived, whoever is missing, so
/// a bad connection is only felt by who has it.
pub struct Server<'a, G: Game> {
    game: Simulation<'a, G>,
    controls: Controls,
    /// The next tick to play.
    tick: u64,
    /// When it is due, in microseconds.
    due: i64,
    seats: Vec<Seat>,
    /// What everybody did in the last ticks.
    past: VecDeque<Tick>,
    check: Option<(u64, u64)>,
    /// The last copy made for somebody who came.
    copy: Option<Copy>,
    /// After how many ticks the game was renewed, as far as `past` goes.
    renewed: VecDeque<u64>,
}

/// What the server knows of one player.
#[derive(Default)]
struct Seat {
    /// When something was last heard; nothing while nobody has this place.
    heard_at: Option<Duration>,
    /// Ticks that the client has.
    has: u64,
    /// What arrived for ticks not played yet.
    waiting: BTreeMap<u64, Held>,
    /// The tick after the last that arrived.
    arrived: u64,
    /// Whether anything did.
    has_begun: bool,
    last: Held,
    /// Actions that arrived too late and still have to count.
    owed: Held,
    /// The worst arrival since the last packet to the client.
    arrival: Option<(u64, i64)>,
    late: u64,
    /// The game on its way to who comes when it has begun.
    entry: Option<Entry>,
}

/// How far somebody who comes late is.
enum Entry {
    /// The copy is made after the next tick.
    Asked,
    Sending(Sending),
    /// The game cannot be copied.
    Impossible,
}

impl<'a, G: Game> Server<'a, G> {
    /// Starts a game whose first tick is due `now`, without any player.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>, now: Duration) -> Self {
        Self {
            game: Simulation::new(game, levels),
            controls: controls_of::<G>(),
            tick: 0,
            due: micros(now),
            seats: (0..G::PLAYERS).map(|_| Seat::default()).collect(),
            past: VecDeque::new(),
            check: None,
            copy: None,
            renewed: VecDeque::new(),
        }
    }

    /// The game as it is now.
    pub fn game(&self) -> &Simulation<'a, G> {
        &self.game
    }

    /// Ticks played.
    pub fn ticks(&self) -> u64 {
        self.tick
    }

    /// When the next tick is due.
    pub fn next_at(&self) -> Duration {
        Duration::from_micros(u64::try_from(self.due).unwrap_or_default())
    }

    /// Ticks in which nothing had arrived yet of what `player` did, since the first that arrived.
    pub fn late_ticks(&self, player: usize) -> u64 {
        self.seats.get(player).map_or(0, |seat| seat.late)
    }

    /// Whether `player` can go on where they were.
    pub(crate) fn remembers(&self, player: usize) -> bool {
        let oldest = self.tick.saturating_sub(self.past.len() as u64);
        self.seats
            .get(player)
            .is_some_and(|seat| seat.heard_at.is_some() && (oldest == 0 || seat.has > oldest))
    }

    /// Whether the game goes to `player` as a copy.
    pub(crate) fn copies_for(&self, player: usize) -> bool {
        self.seats.get(player).is_some_and(|seat| seat.entry.is_some())
    }

    /// Whether `player` has said that they have every tick.
    pub(crate) fn has_all(&self, player: usize) -> bool {
        self.seats.get(player).is_some_and(|seat| seat.has == self.tick)
    }

    /// Gives a place in the game to `player`, a number lower than [`Game::PLAYERS`].
    pub fn join(&mut self, player: usize, now: Duration) {
        let arrived = self.tick;
        if let Some(seat) = self.seats.get_mut(player) {
            *seat = Seat { heard_at: Some(now), arrived, ..Seat::default() };
        }
    }

    /// Gives a place to `player`, who has nothing of the game yet. They are in it when they have a copy.
    pub(crate) fn enter(&mut self, player: usize) {
        if let Some(seat) = self.seats.get_mut(player) {
            *seat = Seat { entry: Some(Entry::Asked), ..Seat::default() };
        }
    }

    /// What to send now of the copy for `player`; nothing when they have it. Fails when there cannot be one.
    pub(crate) fn parts_for(
        &mut self,
        player: usize,
        now: Duration,
    ) -> Option<Result<Vec<Part>, BadPacket>> {
        Some(match self.seats.get_mut(player)?.entry.as_mut()? {
            Entry::Asked => Ok(Vec::new()),
            Entry::Sending(sending) => Ok(sending.parts(now)),
            Entry::Impossible => Err(BadPacket),
        })
    }

    /// `player` says what they have of their copy.
    pub(crate) fn note_got(&mut self, player: usize, got: Got) {
        let seat = self.seats.get_mut(player);
        if let Some(Entry::Sending(sending)) = seat.and_then(|seat| seat.entry.as_mut()) {
            sending.note(got);
        }
    }

    /// Copies the game for those who ask. Everybody goes on from the copy, because what the physics keep besides
    /// is in no copy.
    fn copy(&mut self) {
        let oldest = self.tick.saturating_sub(self.past.len() as u64);
        for seat in &mut self.seats {
            // What came after it was forgotten before it arrived.
            if matches!(&seat.entry, Some(Entry::Sending(it)) if it.copy.tick <= oldest) {
                seat.entry = Some(Entry::Asked);
            }
        }
        let is_asked = |seat: &Seat| matches!(seat.entry, Some(Entry::Asked));
        if !self.seats.iter().any(is_asked) {
            return;
        }
        let newest = self.tick.saturating_sub(ticks_in(COPY_LASTS, G::TICKS_PER_SECOND));
        if self.copy.as_ref().is_none_or(|copy| copy.tick < newest) {
            self.copy = self.game.renewed().ok().and_then(|(game, save)| {
                let copy = Copy::of(self.tick, &(self.past.back()?.clone(), save))?;
                self.game = game;
                self.renewed.push_back(self.tick);
                Some(copy)
            });
        }
        for seat in self.seats.iter_mut().filter(|seat| is_asked(seat)) {
            seat.entry = Some(match &self.copy {
                Some(copy) => Entry::Sending(Sending::new(copy.clone())),
                None => Entry::Impossible,
            });
        }
    }

    /// Takes `player` out of the game.
    pub fn leave(&mut self, player: usize) {
        if let Some(seat) = self.seats.get_mut(player) {
            *seat = Seat::default();
        }
    }

    /// Takes a packet that `player` sent. It must be known that it is of that player: nothing in it
    /// proves it.
    ///
    /// # Errors
    /// When it is not a packet of this game. It then changes nothing.
    pub fn receive(
        &mut self,
        player: usize,
        packet: &[u8],
        now: Duration,
    ) -> Result<(), BadPacket> {
        let told: FromClient = read(packet)?;
        let is_possible = told.holds.iter().all(|(_, held)| held.is_possible(&self.controls));
        let seat = self.seats.get_mut(player).ok_or(BadPacket)?;
        let is_in = match &seat.entry {
            Some(Entry::Sending(sending)) => told.heard >= sending.copy.tick,
            Some(_) => false,
            None => seat.heard_at.is_some(),
        };
        if !is_in || !is_possible || told.heard > self.tick {
            return Err(BadPacket);
        }
        if seat.entry.take().is_some() {
            seat.arrived = self.tick;
        }
        seat.heard_at = Some(now);
        seat.has = seat.has.max(told.heard);
        // Nobody can play so far ahead, nor choose again what they did.
        let end = self.tick.saturating_add(ticks_in(LONGEST_GUESS, G::TICKS_PER_SECOND));
        let mut first = told.first;
        for (count, held) in told.holds {
            let after = first.saturating_add(count.into());
            for tick in first.max(seat.arrived)..after.min(end) {
                let rest = begins_at(tick, G::TICKS_PER_SECOND)
                    .saturating_sub(begins_at(self.tick, G::TICKS_PER_SECOND));
                let early = self.due.saturating_add(rest).saturating_sub(micros(now));
                if seat.arrival.is_none_or(|(_, worst)| early < worst) {
                    seat.arrival = Some((tick, early));
                }
                seat.has_begun = true;
                seat.arrived = tick.saturating_add(1);
                if tick >= self.tick {
                    seat.waiting.insert(tick, held.clone());
                } else {
                    seat.owe(&held, player, &self.past, self.tick.saturating_sub(tick));
                }
            }
            first = after;
        }
        Ok(())
    }

    /// Plays the tick that is due, with what has arrived until `now`.
    ///
    /// # Errors
    /// When the game's own state cannot be serialized.
    pub fn play(&mut self, now: Duration) -> Result<(), HashError> {
        let tick = self.tick;
        let done: Tick = self.seats.iter_mut().map(|seat| seat.take(tick, now)).collect();
        self.game.step(&input_of(&done, &self.controls));
        self.past.push_back(done);
        if self.past.len() as u64 > ticks_in(REMEMBERED, G::TICKS_PER_SECOND) {
            self.past.pop_front();
        }
        self.tick = tick.saturating_add(1);
        let oldest = self.tick.saturating_sub(self.past.len() as u64);
        self.renewed.retain(|renewed| *renewed > oldest);
        self.copy();
        let length = begins_at(self.tick, G::TICKS_PER_SECOND)
            .saturating_sub(begins_at(tick, G::TICKS_PER_SECOND));
        self.due = self.due.saturating_add(length);
        if self.tick.is_multiple_of(G::TICKS_PER_SECOND.into()) {
            self.check = Some((self.tick, self.game.world().hash()?));
        }
        Ok(())
    }

    /// What to send to `player` now: once after each tick. Nothing to who is not in the game, or
    /// has been away for so long that the server no longer remembers what they missed.
    pub fn packet_for(&mut self, player: usize) -> Option<Vec<u8>> {
        let oldest = self.tick.saturating_sub(self.past.len() as u64);
        let nobody = nobody::<G>();
        let seat = self.seats.get_mut(player).filter(|seat| seat.heard_at.is_some())?;
        let skipped = usize::try_from(seat.has.checked_sub(oldest)?).ok()?;
        // The client has the tick before the first it is told, and only hears what changed since then.
        let before = match skipped.checked_sub(1) {
            Some(place) => self.past.get(place)?,
            None if oldest == 0 => &nobody,
            None => return None,
        };
        let mut count = self.past.len().saturating_sub(skipped);
        let check = self.check.filter(|(tick, _)| *tick > seat.has);
        let arrival = seat.arrival.take();
        loop {
            let ticks = self.past.iter().skip(skipped).take(count);
            let end = seat.has.saturating_add(count as u64);
            let is_told = |tick: &&u64| **tick > seat.has && **tick <= end;
            let packet = write(&FromServer {
                arrival,
                check,
                renewed: self.renewed.iter().filter(is_told).copied().collect(),
                ..FromServer::telling(seat.has, before, ticks)
            });
            if packet.len() <= MAX_PACKET_BYTES || count <= 1 {
                return Some(packet);
            }
            // The rest goes when these have arrived.
            count /= 2;
        }
    }
}

impl Seat {
    /// What the player does in `tick`. If nothing arrived they go on as they were, which is also what
    /// the others guessed, so nobody has to play anything again for it.
    fn take(&mut self, tick: u64, now: Duration) -> Option<Held> {
        let heard_at = self.heard_at?;
        self.waiting = self.waiting.split_off(&tick);
        if now.saturating_sub(heard_at) > LONGEST_SILENCE {
            self.last = Held::default();
            return None;
        }
        match self.waiting.remove(&tick) {
            Some(held) => self.last = held,
            None => self.late = self.late.saturating_add(self.has_begun.into()),
        }
        let mut done = self.last.clone();
        done.add_actions(&std::mem::take(&mut self.owed));
        Some(done)
    }

    /// Something that the player pressed in a tick played `ago` ticks ago, and that nobody saw, counts
    /// in the next one: a shot is late instead of lost.
    fn owe(&mut self, held: &Held, player: usize, past: &VecDeque<Tick>, ago: u64) {
        let played = usize::try_from(ago).ok().and_then(|ago| past.len().checked_sub(ago));
        let done = played.and_then(|place| past.get(place)?.get(player)?.as_ref());
        if let Some(done) = done {
            self.owed.add_actions(&held.actions_without(done));
        }
        self.last = held.clone();
    }
}

/// The tick before the first one.
pub(crate) fn nobody<G: Game>() -> Tick {
    (0..G::PLAYERS).map(|_| None).collect()
}

/// What the rules see of a tick.
pub(crate) fn input_of<G: Game>(tick: &Tick, controls: &Controls) -> Input<G> {
    let frames: Vec<_> =
        tick.iter().map(|held| held.as_ref().map(|held| held.frame(controls))).collect();
    Input::of_players(&frames)
}
