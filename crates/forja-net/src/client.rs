use std::collections::{BTreeSet, VecDeque};
use std::time::Duration;

use forja_core::{Game, HashError, Levels, Simulation, World, controls_of};
use forja_schema::{Controls, InputFrame};

use crate::clock::Clock;
use crate::easing::Easing;
use crate::held::{Held, Tick};
use crate::messages::{BadPacket, FromClient, FromServer, MAX_PACKET_BYTES, read, write};
use crate::server::{input_of, nobody};
use crate::{LONGEST_GUESS, ticks_in};

/// How long what the server said is kept, for a packet that comes late and says what changed since.
const KEPT: Duration = Duration::from_secs(1);

/// The game as one player sees it: a little ahead of the server, so that what this player does shows
/// at once and still arrives in time.
pub struct Client<'a, G: Game> {
    player: usize,
    controls: Controls,
    /// What the server said, played.
    sure: Simulation<'a, G>,
    sure_ticks: u64,
    /// `sure` and then `guesses`, played: what is seen.
    seen: Simulation<'a, G>,
    /// What was played in each tick after `sure_ticks`.
    guesses: VecDeque<Tick>,
    /// The last ticks that the server said, played or not.
    told: VecDeque<Tick>,
    /// How many of them were not played yet.
    unplayed: usize,
    /// What everybody did in the last tick that the server said.
    last: Tick,
    /// After how many ticks the game is renewed, of those not played yet.
    renewed: BTreeSet<u64>,
    clock: Option<Clock>,
    easing: Easing,
    /// The fingerprints of `sure` and of the server at the same tick, when they are known.
    own_check: Option<(u64, u64)>,
    check: Option<(u64, u64)>,
    differs_since: Option<u64>,
}

/// What [`Client::settle`] put right.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settled {
    /// Ticks played again because somebody did not do what was guessed.
    pub replayed: usize,
    /// Whether something that this player did arrived too late, so it happened in another way.
    pub own_was_late: bool,
}

impl<'a, G: Game> Client<'a, G> {
    /// Starts the game of `player`, who has the same rules and levels as the server.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>, player: usize) -> Self {
        Self::from(Simulation::new(game, levels), (0, nobody::<G>()), player)
    }

    /// Goes on from `sure`, the game after `sure_ticks` ticks, in whose last one everybody did `last`.
    pub(crate) fn from(
        sure: Simulation<'a, G>,
        (sure_ticks, last): (u64, Tick),
        player: usize,
    ) -> Self {
        Self {
            player,
            controls: controls_of::<G>(),
            seen: sure.fork(),
            sure,
            sure_ticks,
            guesses: VecDeque::new(),
            told: [last.clone()].into(),
            unplayed: 0,
            last,
            renewed: BTreeSet::new(),
            clock: None,
            easing: Easing::default(),
            own_check: None,
            check: None,
            differs_since: None,
        }
    }

    /// The number of the player.
    pub fn player(&self) -> usize {
        self.player
    }

    /// The game as the rules have it now; [`Client::as_seen`] is the one to show.
    pub fn game(&self) -> &Simulation<'a, G> {
        &self.seen
    }

    /// Shows the game to `show` as this player sees it. What was guessed wrong goes to its place little by little.
    pub fn as_seen<R>(&mut self, show: impl FnOnce(&Simulation<'a, G>) -> R) -> R {
        let mut places = self.easing.places(&self.seen.world().bodies);
        self.seen.as_seen_with(self.player, &mut places, show)
    }

    /// The last that the server said: nothing in it will change.
    pub fn sure(&self) -> &World<G::State> {
        self.sure.world()
    }

    /// Ticks played, those that are guessed included.
    pub fn ticks(&self) -> u64 {
        self.sure_ticks.saturating_add(self.guesses.len() as u64)
    }

    /// Ticks played that the server said.
    pub fn sure_ticks(&self) -> u64 {
        self.sure_ticks
    }

    /// When the next tick is due; nothing until the server says something.
    pub fn next_at(&self) -> Option<Duration> {
        Some(self.clock.as_ref()?.next_at())
    }

    /// The tick by which this game was not the one of the server. It never happens with the same rules
    /// and levels, unless the rules keep something outside [`World`]; `verify` finds that.
    pub fn differs_since(&self) -> Option<u64> {
        self.differs_since
    }

    /// Takes a packet of the server.
    ///
    /// # Errors
    /// When it is not a packet of this game. It then changes nothing.
    pub fn receive(&mut self, packet: &[u8], now: Duration) -> Result<(), BadPacket> {
        let told: FromServer = read(packet)?;
        let held = told.changes.iter().filter_map(|(.., held)| held.as_ref());
        let is_possible = held.clone().all(|held| held.is_possible(&self.controls))
            && told.changes.iter().all(|(_, player, _)| usize::from(*player) < G::PLAYERS);
        if !is_possible {
            return Err(BadPacket);
        }
        let clock = self.clock.get_or_insert_with(|| Clock::new(G::TICKS_PER_SECOND, now));
        if let Some(arrival) = told.arrival {
            clock.note_arrival(now, arrival);
        }
        if told.check > self.check {
            self.check = told.check;
        }
        let next = self.heard();
        let Some(before) = self.told_before(told.first) else { return Ok(()) };
        let count = usize::try_from(next.saturating_sub(told.first)).unwrap_or(usize::MAX);
        for (_, tick) in told.ticks(before).skip(count) {
            self.told.push_back(tick);
            self.unplayed = self.unplayed.saturating_add(1);
        }
        self.renewed.extend(told.renewed.iter().filter(|tick| **tick > self.sure_ticks));
        let kept = ticks_in(KEPT, G::TICKS_PER_SECOND) as usize;
        let old = self.told.len().saturating_sub(self.unplayed.max(kept));
        self.told.drain(..old);
        Ok(())
    }

    /// Ticks that the server said.
    fn heard(&self) -> u64 {
        self.sure_ticks.saturating_add(self.unplayed as u64)
    }

    /// What everybody did in the tick before `first`; nothing if it is not known, or no longer.
    fn told_before(&self, first: u64) -> Option<Tick> {
        if first == 0 {
            return Some(nobody::<G>());
        }
        let ago = usize::try_from(self.heard().checked_sub(first)?).ok()?;
        let place = self.told.len().checked_sub(ago)?.checked_sub(1)?;
        self.told.get(place).cloned()
    }

    /// Plays the tick that is due with what the player holds. Call [`Client::settle`] before, and read
    /// the devices between both: what they say is then as new as it can be. Returns false, and plays
    /// nothing, while nothing is heard of the server.
    pub fn play(&mut self, frame: &InputFrame) -> bool {
        let tick = self.ticks();
        let Some(clock) = &mut self.clock else { return false };
        if self.guesses.len() as u64 >= ticks_in(LONGEST_GUESS, G::TICKS_PER_SECOND) {
            clock.wait();
            return false;
        }
        clock.played(tick);
        let guess = self.guess(Held::of(frame, &self.controls));
        self.seen.step(&input_of(&guess, &self.controls));
        self.easing.pass(&self.seen.world().bodies, G::TICK_SECONDS);
        self.guesses.push_back(guess);
        true
    }

    /// What to send to the server now: once after each tick.
    pub fn packet(&self) -> Vec<u8> {
        let mut holds: Vec<(u16, Held)> = Vec::new();
        for held in self.guesses.iter().filter_map(|tick| tick.get(self.player)?.as_ref()) {
            match holds.last_mut() {
                Some((count, last)) if last == held => *count = count.saturating_add(1),
                _ => holds.push((1, held.clone())),
            }
        }
        let mut message = FromClient { heard: self.heard(), first: self.sure_ticks, holds };
        loop {
            let packet = write(&message);
            if packet.len() <= MAX_PACKET_BYTES || message.holds.len() <= 1 {
                return packet;
            }
            // What is newest is what the server still needs.
            let (count, _) = message.holds.remove(0);
            message.first = message.first.saturating_add(count.into());
        }
    }

    /// Everybody goes on as they were, but this player does `own`.
    fn guess(&self, own: Held) -> Tick {
        let mut guess = self.last.clone();
        if let Some(place) = guess.get_mut(self.player) {
            *place = Some(own);
        }
        guess
    }

    /// Plays what the server said, and then again what comes after it if it was not as guessed.
    ///
    /// # Errors
    /// When the game's own state cannot be serialized.
    pub fn settle(&mut self) -> Result<Settled, HashError> {
        let mut settled = Settled::default();
        let mut is_right = true;
        while let Some(tick) = self.next_told() {
            self.unplayed = self.unplayed.saturating_sub(1);
            self.sure.step(&input_of(&tick, &self.controls));
            self.sure_ticks = self.sure_ticks.saturating_add(1);
            let guess = self.guesses.pop_front();
            is_right &= guess.as_ref() == Some(&tick);
            if let Some(guess) = guess {
                settled.own_was_late |= guess.get(self.player) != tick.get(self.player);
            }
            self.last = tick;
            if self.renewed.remove(&self.sure_ticks) {
                is_right = false;
                match self.sure.renewed() {
                    Ok((sure, _)) => self.sure = sure,
                    // The server could.
                    Err(_) => self.differs_since = self.differs_since.or(Some(self.sure_ticks)),
                }
            }
            self.compare()?;
        }
        if !is_right {
            let before = std::mem::replace(&mut self.seen, self.sure.fork());
            let guesses = std::mem::take(&mut self.guesses);
            settled.replayed = guesses.len();
            for own in guesses.into_iter().map(|mut guess| guess.get_mut(self.player)?.take()) {
                let guess = self.guess(own.unwrap_or_default());
                self.seen.step(&input_of(&guess, &self.controls));
                self.guesses.push_back(guess);
            }
            self.easing.correct(&before.world().bodies, &self.seen.world().bodies);
        }
        Ok(settled)
    }

    fn next_told(&self) -> Option<Tick> {
        let played = self.told.len().checked_sub(self.unplayed)?;
        self.told.get(played).cloned()
    }

    /// Looks whether the game is still the one of the server.
    fn compare(&mut self) -> Result<(), HashError> {
        if self.sure_ticks.is_multiple_of(G::TICKS_PER_SECOND.into()) {
            self.own_check = Some((self.sure_ticks, self.sure.world().hash()?));
        }
        let (Some((tick, own)), Some((other_tick, other))) = (self.own_check, self.check) else {
            return Ok(());
        };
        if tick == other_tick && own != other && self.differs_since.is_none() {
            self.differs_since = Some(tick);
        }
        Ok(())
    }
}
