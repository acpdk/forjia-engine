use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use forja_core::{Game, Levels, Simulation, Surroundings, Vec3, controls_of};
use forja_schema::Controls;
use forja_work::in_parallel;

use crate::apart::messages::{FromClient, Got, Head, News, Number, SURROUNDINGS};
use crate::apart::motion::Motion;
use crate::apart::records::{Cells, Record, Records, only_changes, pack};
use crate::apart::{FAR, LEAVES_AT, allowed_error};
use crate::held::{Held, Tick};
use crate::inputs::{Inputs, Next};
use crate::messages::{BadPacket, MAX_PACKET_BYTES, read, write};
use crate::server::input_of;
use crate::{LONGEST_SILENCE, begins_at, micros, ticks_in};

/// Times each second that each client is told something, at most.
const TELLS: u32 = 30;
/// Most packets for one client at once, and how many bytes each one gets in a second. Only who has just come needs
/// so much.
const MOST_PACKETS: usize = 4;
const BYTES_PER_SECOND: u32 = 96 * 1024;
/// With what goes besides, two parts fit in a packet.
const PART_BYTES: usize = 480;
/// Players whose packets are written by one core at once.
const TOGETHER: usize = 16;
/// What goes in a packet besides the news.
const HEAD_BYTES: usize = 48;
/// Seconds after which the place of what moves, or of what does not, is told again anyway.
const AGAIN: [f32; 2] = [1.0, 8.0];
/// How long what the players did is remembered, to know what arrived too late.
const REMEMBERED: Duration = Duration::from_secs(1);

/// The game that counts, for many players who are far apart. It plays a tick when it is due, whoever is missing,
/// and tells each player only what is near them and they cannot guess.
pub struct ApartServer<'a, G: Game> {
    game: Simulation<'a, G>,
    controls: Controls,
    next: Next,
    seats: Vec<Seat>,
    /// What everybody did in the last ticks.
    past: VecDeque<Tick>,
    records: Records,
    players: Cells<u16>,
    /// As at the start, which every client has.
    start: Surroundings<G::State>,
    surroundings: (u32, String, Vec<u8>),
    /// The tick after which the clients were told something last.
    told_at: Option<u64>,
}

/// What the server knows of one player.
#[derive(Default)]
struct Seat {
    /// When something was last heard; nothing while nobody has this place.
    heard_at: Option<Duration>,
    inputs: Inputs,
    place: Vec3,
    known: BTreeMap<Number, Known>,
    /// What this client was told that the players near it do, and in which packet.
    others: BTreeMap<u16, (Option<Held>, u32)>,
    /// The last tick of which it has heard.
    has: u64,
    /// Number of the last packet.
    number: u32,
    /// What was in each packet of which nothing is known yet.
    flying: VecDeque<(u32, u64, Vec<Sent>)>,
    /// Bytes that it may still get.
    budget: usize,
}

/// What one client has of one thing.
#[derive(Default)]
struct Known {
    version: u32,
    parts: Vec<Part>,
    /// How it was told that it moves, in which tick and in which packet.
    motion: Option<(Motion, u64, u32)>,
    /// The last tick in which it was near.
    near_at: u64,
    /// Whether it must go, and the packet that says so.
    goes: Option<u32>,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Missing,
    Flying(u32),
    There,
}

enum Sent {
    Moves(Number),
    Is(Number, u32, u16),
    Gone(Number),
    Does(u16),
}

impl<'a, G: Game> ApartServer<'a, G> {
    /// Starts a game whose first tick is due `now`, without any player. Without a [`Game::SIGHT`] everybody is
    /// told everything.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>, now: Duration) -> Self {
        let levels = levels.into();
        let sight = G::SIGHT.unwrap_or(f32::INFINITY);
        let game = Simulation::new(game, levels);
        let start = game.world().surroundings();
        Self {
            controls: controls_of::<G>(),
            next: Next { tick: 0, due: micros(now), ticks_per_second: G::TICKS_PER_SECOND },
            seats: (0..G::PLAYERS).map(|_| Seat::default()).collect(),
            past: VecDeque::new(),
            records: Records::new(levels.first, sight),
            players: Cells::new(sight * LEAVES_AT),
            start,
            surroundings: (0, String::new(), Vec::new()),
            told_at: None,
            game,
        }
    }

    /// The game as it is now.
    pub fn game(&self) -> &Simulation<'a, G> {
        &self.game
    }

    /// Ticks played.
    pub fn ticks(&self) -> u64 {
        self.next.tick
    }

    /// When the next tick is due.
    pub fn next_at(&self) -> Duration {
        Duration::from_micros(u64::try_from(self.next.due).unwrap_or_default())
    }

    /// Ticks in which nothing had arrived yet of what `player` did, since the first that arrived.
    pub fn late_ticks(&self, player: usize) -> u64 {
        self.seats.get(player).map_or(0, |seat| seat.inputs.late)
    }

    /// Whether `player` can go on where they were.
    pub(crate) fn remembers(&self, player: usize) -> bool {
        self.seats.get(player).is_some_and(|seat| seat.heard_at.is_some())
    }

    /// Whether `player` has said that they have heard of the last tick.
    pub(crate) fn has_all(&self, player: usize) -> bool {
        self.seats.get(player).is_some_and(|seat| seat.has == self.next.tick)
    }

    /// Gives a place in the game to `player`, a number lower than [`Game::PLAYERS`]. They may come at any time.
    pub fn join(&mut self, player: usize, now: Duration) {
        let inputs = Inputs::since(self.next.tick);
        if let Some(seat) = self.seats.get_mut(player) {
            *seat = Seat { heard_at: Some(now), inputs, ..Seat::default() };
        }
    }

    /// Takes `player` out of the game.
    pub fn leave(&mut self, player: usize) {
        if let Some(seat) = self.seats.get_mut(player) {
            *seat = Seat::default();
        }
    }

    /// Takes a packet that `player` sent. It must be known that it is of that player: nothing in it proves it.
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
        let seat = self.seats.get_mut(player).filter(|seat| seat.heard_at.is_some());
        let seat = seat.ok_or(BadPacket)?;
        if !is_possible || told.got.last > seat.number {
            return Err(BadPacket);
        }
        seat.heard_at = Some(now);
        seat.note(told.got);
        let past = &self.past;
        seat.inputs.receive((told.first, told.holds), self.next, now, |ago| {
            let place = past.len().checked_sub(usize::try_from(ago).ok()?)?;
            past.get(place)?.get(player)?.as_ref()
        });
        Ok(())
    }

    /// Plays the tick that is due, with what has arrived until `now`.
    pub fn play(&mut self, now: Duration) {
        let tick = self.next.tick;
        let take = |seat: &mut Seat| {
            if now.saturating_sub(seat.heard_at?) > LONGEST_SILENCE {
                seat.inputs.rest(tick);
                return None;
            }
            Some(seat.inputs.take(tick))
        };
        let done: Tick = self.seats.iter_mut().map(take).collect();
        self.game.step(&input_of(&done, &self.controls));
        self.past.push_back(done);
        if self.past.len() as u64 > ticks_in(REMEMBERED, G::TICKS_PER_SECOND) {
            self.past.pop_front();
        }
        self.next.tick = tick.saturating_add(1);
        let length = begins_at(self.next.tick, G::TICKS_PER_SECOND)
            .saturating_sub(begins_at(tick, G::TICKS_PER_SECOND));
        self.next.due = self.next.due.saturating_add(length);
    }

    /// Whether the clients are told something now: also again, when there are no more ticks.
    fn tells(&self) -> bool {
        self.told_at == Some(self.next.tick)
            || self.next.tick.is_multiple_of(G::TICKS_PER_SECOND.div_ceil(TELLS).into())
    }

    fn look(&mut self) {
        let world = self.game.world();
        self.records.look(&world.bodies);
        let (rules, seats) = (self.game.rules(), self.seats.iter_mut().enumerate());
        let here =
            seats.filter(|(_, seat)| seat.heard_at.is_some()).filter_map(|(player, seat)| {
                seat.place = rules.place_of(world, player)?;
                Some((u16::try_from(player).ok()?, seat.place, 0.0))
            });
        self.players.fill(here);
        let now = only_changes(&self.start, &world.surroundings()).to_string();
        let (version, before, _) = &self.surroundings;
        if *version == 0 || *before != now {
            self.surroundings = (version.saturating_add(1), now.clone(), pack(&now));
        }
    }

    /// What to send now and to whom: once after each tick, and now and then when there are no more. It may be
    /// nothing.
    pub fn packets(&mut self, now: Duration) -> Vec<(usize, Vec<Vec<u8>>)> {
        let tells = self.tells();
        // The next time, if no tick was played, somebody may not have heard of the last one.
        let told_at = self.told_at.replace(self.next.tick);
        if !tells {
            return Vec::new();
        }
        if told_at != self.told_at {
            self.look();
        }
        let (version, _, surroundings) = &self.surroundings;
        let after = Now {
            tick: self.next.tick,
            tick_seconds: G::TICK_SECONDS,
            sight: G::SIGHT.unwrap_or(f32::INFINITY),
            records: &self.records,
            players: &self.players,
            done: self.past.back(),
            surroundings: (*version, surroundings),
        };
        let seats = self.seats.iter_mut().enumerate();
        // Who comes back is told all that was lost.
        let is_there = |heard_at| now.saturating_sub(heard_at) <= LONGEST_SILENCE;
        let seats = seats.filter(|(_, seat)| seat.heard_at.is_some_and(is_there));
        // Some seats together are worth a visit of another core.
        let seats: Vec<_> = seats.collect();
        let mut groups: Vec<Mutex<Vec<(usize, &mut Seat)>>> = Vec::new();
        for (place, seat) in seats.into_iter().enumerate() {
            if place.is_multiple_of(TOGETHER) {
                groups.push(Mutex::default());
            }
            if let Some(group) = groups.last_mut().and_then(|group| group.get_mut().ok()) {
                group.push(seat);
            }
        }
        let told = in_parallel(&groups, |group| {
            let mut group = group.lock().unwrap_or_else(PoisonError::into_inner);
            let told = group.iter_mut().map(|(player, seat)| (*player, after.tell(*player, seat)));
            told.collect::<Vec<_>>()
        });
        told.into_iter().flatten().collect()
    }
}

/// What may be told to the clients after a tick.
struct Now<'a> {
    tick: u64,
    tick_seconds: f32,
    sight: f32,
    records: &'a Records,
    players: &'a Cells<u16>,
    /// What everybody did.
    done: Option<&'a Tick>,
    surroundings: (u32, &'a [u8]),
}

impl Now<'_> {
    /// The packets for the client of `player`.
    fn tell(&self, player: usize, seat: &mut Seat) -> Vec<Vec<u8>> {
        let most = MAX_PACKET_BYTES.saturating_mul(MOST_PACKETS);
        seat.budget = seat.budget.saturating_add((BYTES_PER_SECOND / TELLS) as usize).min(most);
        let mut news = self.what_others_do(player, seat);
        let (version, bytes) = self.surroundings;
        let known = seat.known.entry(SURROUNDINGS).or_default();
        known.tell_parts(version, bytes, |place, part| {
            news.push((1.0, part_of(SURROUNDINGS, version, place, bytes, part)));
        });
        for (record, far) in self.records.near(seat.place) {
            let number = record.number;
            let known = match seat.known.entry(number) {
                Entry::Occupied(known) => known.into_mut(),
                // Who has scenery from before must know it at once.
                Entry::Vacant(known) if far <= self.sight || record.was_scenery => {
                    known.insert(Known::default())
                }
                Entry::Vacant(_) => continue,
            };
            if known.goes.is_some() {
                continue;
            }
            known.near_at = self.tick;
            if known.lacks(record.version) {
                let bytes = self.records.told(record);
                known.tell_parts(record.version, bytes, |place, part| {
                    let part = part_of(number, record.version, place, bytes, part);
                    news.push((10.0 / (far + FAR), part));
                });
            }
            if let Some(urgency) = known.urgency(record, far, (self.tick, self.tick_seconds)) {
                news.push((urgency, News::Moves(number, record.motion)));
            }
        }
        for (number, known) in seat.known.iter_mut().filter(|(it, _)| **it != SURROUNDINGS) {
            if known.near_at != self.tick {
                if known.goes.unwrap_or_default() == 0 {
                    news.push((0.05, News::Gone(*number)));
                }
                known.goes.get_or_insert(0);
            }
        }
        // What is equally urgent goes in the order of the numbers.
        news.sort_by(|(one, _), (other, _)| other.total_cmp(one));
        seat.pack(news.into_iter().map(|(_, news)| news), self.tick)
    }

    /// What the players near this one do and it does not know.
    fn what_others_do(&self, player: usize, seat: &Seat) -> Vec<(f32, News)> {
        let near = self.players.around(seat.place).map(|(other, _)| other);
        let mut near: Vec<u16> = near.filter(|other| usize::from(*other) != player).collect();
        near.sort_unstable();
        let mut news = Vec::new();
        for other in &near {
            let does = self.done.and_then(|done| done.get(usize::from(*other))?.clone());
            let known = seat.others.get(other).map(|(known, _)| known);
            if known.unwrap_or(&None) != &does {
                news.push((0.8, News::Does(*other, does)));
            }
        }
        for (other, (known, _)) in &seat.others {
            if known.is_some() && near.binary_search(other).is_err() {
                news.push((0.1, News::Does(*other, None)));
            }
        }
        news
    }
}

fn part_of(number: Number, version: u32, place: u16, bytes: &[u8], part: &[u8]) -> News {
    let of = u16::try_from(bytes.len().div_ceil(PART_BYTES)).unwrap_or(u16::MAX);
    News::Is { number, version, place, of, bytes: part.to_vec() }
}

impl Known {
    /// Whether some of what it is must be told.
    fn lacks(&self, version: u32) -> bool {
        self.version != version || self.parts.contains(&Part::Missing)
    }

    /// Gives to `tell` the parts of `bytes` that the client does not have.
    fn tell_parts(&mut self, version: u32, bytes: &[u8], mut tell: impl FnMut(u16, &[u8])) {
        let parts = bytes.chunks(PART_BYTES);
        if self.version != version {
            self.version = version;
            self.parts = vec![Part::Missing; parts.len()];
        }
        for ((place, part), known) in (0..u16::MAX).zip(parts).zip(&self.parts) {
            if *known == Part::Missing {
                tell(place, part);
            }
        }
    }

    /// How much the client needs to know how this moves; nothing when it can guess it.
    fn urgency(&self, record: &Record, far: f32, (tick, seconds): (u64, f32)) -> Option<f32> {
        let Some((told, told_at, _)) = self.motion else { return Some(10.0 / (far + FAR)) };
        let age = tick.saturating_sub(told_at) as f32 * seconds;
        let error = told.error(record.motion, if told.is_still() { 0.0 } else { age });
        // Where it stays is told to the last bit, and where it passes is not.
        let stays = !record.has_moved && told != record.motion;
        let [moving, still] = AGAIN;
        let again = if told.is_still() { still } else { moving };
        let is_due = error > allowed_error(far) || stays || age > again;
        // What waits for long passes before what is only a little wrong.
        is_due.then_some((error + age * 0.1) / (far + FAR))
    }
}

impl Seat {
    /// Notes which packets arrived, and that the others are lost: the client takes none after a later one.
    fn note(&mut self, got: Got) {
        while let Some((number, tick, sent)) = self.flying.pop_front_if(|it| it.0 <= got.last) {
            let arrived = got.has(number);
            if arrived {
                self.has = tick;
            }
            for sent in sent {
                self.settle(number, arrived, sent);
            }
        }
    }

    fn settle(&mut self, packet: u32, arrived: bool, sent: Sent) {
        match sent {
            Sent::Moves(number) => {
                if let Some(known) = self.known.get_mut(&number).filter(|_| !arrived) {
                    known.motion = known.motion.filter(|(.., told_in)| *told_in != packet);
                }
            }
            Sent::Is(number, version, place) => {
                let known = self.known.get_mut(&number).filter(|known| known.version == version);
                let part = known.and_then(|known| known.parts.get_mut(usize::from(place)));
                if let Some(part) = part.filter(|part| **part == Part::Flying(packet)) {
                    *part = if arrived { Part::There } else { Part::Missing };
                }
            }
            Sent::Gone(number) if arrived => drop(self.known.remove(&number)),
            Sent::Gone(number) => {
                if let Some(known) = self.known.get_mut(&number) {
                    known.goes = Some(0);
                }
            }
            Sent::Does(other) => match self.others.get(&other) {
                // It no longer is near, and the client knows it.
                Some((None, told_in)) if arrived && *told_in == packet => {
                    self.others.remove(&other);
                }
                Some((_, told_in)) if !arrived && *told_in == packet => {
                    // Not as anything that it can do, so it is told again.
                    self.others.insert(other, (Some(Held::unknown()), 0));
                }
                _ => {}
            },
        }
    }

    /// Writes as much as the client may get, from the first of `news`.
    fn pack(&mut self, news: impl Iterator<Item = News>, tick: u64) -> Vec<Vec<u8>> {
        let origin = Motion::at(self.place).origin();
        let mut packets = Vec::new();
        let (mut bytes, mut sent) = (Vec::new(), Vec::new());
        self.number = self.number.saturating_add(1);
        for mut news in news {
            if let News::Moves(_, motion) = &mut news {
                *motion = motion.seen_from(origin);
            }
            let more = write(&news);
            if bytes.len().saturating_add(more.len()) > MAX_PACKET_BYTES.saturating_sub(HEAD_BYTES)
            {
                packets.push(self.packet(tick, origin, &mut bytes, &mut sent));
                if self.budget < MAX_PACKET_BYTES {
                    return packets;
                }
                self.number = self.number.saturating_add(1);
            }
            bytes.extend(more);
            sent.push(self.sent(&news, origin, tick));
        }
        // Who has nothing new still hears how early its packets arrive.
        packets.push(self.packet(tick, origin, &mut bytes, &mut sent));
        packets
    }

    fn packet(
        &mut self,
        tick: u64,
        origin: [i32; 3],
        news: &mut Vec<u8>,
        sent: &mut Vec<Sent>,
    ) -> Vec<u8> {
        let arrival = self.inputs.arrival.take();
        let head = Head { number: self.number, tick, arrival, origin };
        // As a list of them is written.
        let mut packet = write(&(head, sent.len()));
        packet.append(news);
        self.flying.push_back((self.number, tick, std::mem::take(sent)));
        self.budget = self.budget.saturating_sub(packet.len());
        packet
    }

    /// Notes that the next packet has `news`.
    fn sent(&mut self, news: &News, origin: [i32; 3], tick: u64) -> Sent {
        let packet = self.number;
        match news {
            News::Moves(number, motion) => {
                let known = self.known.entry(*number).or_default();
                known.motion = Some((motion.back_from(origin), tick, packet));
                Sent::Moves(*number)
            }
            News::Is { number, version, place, .. } => {
                let known = self.known.entry(*number).or_default();
                if let Some(part) = known.parts.get_mut(usize::from(*place)) {
                    *part = Part::Flying(packet);
                }
                Sent::Is(*number, *version, *place)
            }
            News::Gone(number) => {
                self.known.entry(*number).or_default().goes = Some(packet);
                Sent::Gone(*number)
            }
            News::Does(other, held) => {
                self.others.insert(*other, (held.clone(), packet));
                Sent::Does(*other)
            }
        }
    }
}
