use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use forja_core::{Body, Game, Levels, Simulation, Surroundings, Vec3, World, controls_of};
use forja_schema::{Controls, InputFrame};
use miniz_oxide::inflate::decompress_to_vec_with_limit;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::apart::messages::{FromClient, FromServer, Got, News, Number, SURROUNDINGS, Told};
use crate::apart::motion::Motion;
use crate::apart::{LEAVES_AT, allowed_error, distance, is_scenery};
use crate::clock::Clock;
use crate::easing::Easing;
use crate::held::{Held, Tick, runs};
use crate::messages::{BadPacket, MAX_PACKET_BYTES, read, write};
use crate::server::input_of;
use crate::{LONGEST_GUESS, ticks_in};

/// What the rules put in the game and the server does not know is taken away after this long.
const STRANGE: Duration = Duration::from_millis(500);
/// After a longer silence the game goes on from what the server says, without playing what was missed.
const LONGEST_GAP: Duration = Duration::from_secs(1);
/// Times each second that the scenery around the player is looked for.
const LOOKS: u32 = 4;
/// What the server says that is still is put back when it is this many times farther away than it may be.
const LOST: f32 = 3.0;
/// More than what any entity or state of a game for many should take.
const MOST_BYTES: usize = 4 * 1024 * 1024;

/// What is near one player of a game for many, a little ahead of the server, so that what this player does shows at
/// once and still arrives in time.
pub struct ApartClient<'a, G: Game> {
    player: usize,
    controls: Controls,
    /// What the server said, played with the same rules as far as it goes.
    sure: Simulation<'a, G>,
    sure_ticks: u64,
    /// `sure` and then `guesses`, played: what is seen.
    seen: Simulation<'a, G>,
    /// What this player did in each tick after `sure_ticks`.
    guesses: VecDeque<Held>,
    /// What each player near this one does.
    others: Tick,
    things: BTreeMap<Number, Thing>,
    numbers: BTreeMap<String, Number>,
    /// As in the scene.
    start: (BTreeMap<String, Body>, Surroundings<G::State>),
    surroundings: Surroundings<G::State>,
    /// What only the rules of this computer put there, and since when.
    strange: BTreeMap<String, u64>,
    looked_at: Option<u64>,
    unread: Vec<FromServer>,
    got: Got,
    clock: Option<Clock>,
    easing: Easing,
}

/// What is known of one thing.
#[derive(Default)]
struct Thing {
    version: u32,
    parts: Vec<Option<Vec<u8>>>,
    id: Option<String>,
    /// Nothing when the rules removed it from the scene.
    body: Option<Body>,
    /// The last that was told.
    motion: Option<Motion>,
    /// Whether that was told after the last that was played.
    is_new: bool,
}

impl<'a, G: Game> ApartClient<'a, G> {
    /// Joins as `player`, with the same rules and levels as the server.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>, player: usize) -> Self {
        let levels = levels.into();
        let sure = Simulation::empty(game, levels);
        let start = levels.first.entities.iter().map(|it| (it.id.clone(), Body::from(it)));
        let surroundings = sure.world().surroundings();
        Self {
            player,
            controls: controls_of::<G>(),
            seen: sure.fork(),
            sure,
            sure_ticks: 0,
            guesses: VecDeque::new(),
            others: (0..G::PLAYERS).map(|_| None).collect(),
            things: BTreeMap::new(),
            numbers: BTreeMap::new(),
            start: (start.collect(), surroundings.clone()),
            surroundings,
            strange: BTreeMap::new(),
            looked_at: None,
            unread: Vec::new(),
            got: Got::default(),
            clock: None,
            easing: Easing::default(),
        }
    }

    /// The number of the player.
    pub fn player(&self) -> usize {
        self.player
    }

    /// The game as the rules have it now; [`ApartClient::as_seen`] is the one to show.
    pub fn game(&self) -> &Simulation<'a, G> {
        &self.seen
    }

    /// Shows the game to `show` as this player sees it. What was guessed wrong goes to its place little by little.
    pub fn as_seen<R>(&mut self, show: impl FnOnce(&Simulation<'a, G>) -> R) -> R {
        let mut places = self.easing.places(&self.seen.world().bodies);
        self.seen.as_seen_with(self.player, &mut places, show)
    }

    /// Ticks played, those that are guessed included.
    pub fn ticks(&self) -> u64 {
        self.sure_ticks.saturating_add(self.guesses.len() as u64)
    }

    /// The last that the server said, as well as it is known here.
    pub(crate) fn sure(&self) -> &Simulation<'a, G> {
        &self.sure
    }

    /// Ticks played of which the server said something.
    pub fn sure_ticks(&self) -> u64 {
        self.sure_ticks
    }

    /// When the next tick is due; nothing until the server says something.
    pub fn next_at(&self) -> Option<Duration> {
        Some(self.clock.as_ref()?.next_at())
    }

    /// Takes a packet of the server.
    ///
    /// # Errors
    /// When it is not a packet of this game. It then changes nothing.
    pub fn receive(&mut self, packet: &[u8], now: Duration) -> Result<(), BadPacket> {
        let told: FromServer = read(packet)?;
        let is_possible = told.news.iter().all(|news| match news {
            News::Does(player, held) => {
                let held = held.as_ref();
                usize::from(*player) < G::PLAYERS
                    && held.is_none_or(|held| held.is_possible(&self.controls))
            }
            _ => true,
        });
        if !is_possible {
            return Err(BadPacket);
        }
        // What comes after a later one is as if it were lost: the server says it again.
        if !self.got.take(told.head.number) {
            return Ok(());
        }
        let clock = self.clock.get_or_insert_with(|| Clock::new(G::TICKS_PER_SECOND, now));
        if let Some(arrival) = told.head.arrival {
            clock.note_arrival(now, arrival);
        }
        self.unread.push(told);
        Ok(())
    }

    /// Plays the tick that is due with what the player holds. Call [`ApartClient::settle`] before, and read the
    /// devices between both: what they say is then as new as it can be. Returns false, and plays nothing, while
    /// nothing is heard of the server.
    pub fn play(&mut self, frame: &InputFrame) -> bool {
        let tick = self.ticks();
        let Some(clock) = &mut self.clock else { return false };
        if self.guesses.len() as u64 >= ticks_in(LONGEST_GUESS, G::TICKS_PER_SECOND) {
            clock.wait();
            return false;
        }
        clock.played(tick);
        let own = Held::of(frame, &self.controls);
        self.others.iter_mut().skip(self.player).take(1).for_each(|it| *it = Some(own.clone()));
        self.seen.step(&input_of(&self.others, &self.controls));
        self.easing.pass(&self.seen.world().bodies, G::TICK_SECONDS);
        self.guesses.push_back(own);
        true
    }

    /// What to send to the server now: once after each tick.
    pub fn packet(&self) -> Vec<u8> {
        let holds = runs(self.guesses.iter());
        let mut message = FromClient { got: self.got, first: self.sure_ticks, holds };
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

    /// Takes what the server said, and plays again what comes after it. Returns how many ticks that was.
    pub fn settle(&mut self) -> usize {
        if self.unread.is_empty() {
            return 0;
        }
        for told in std::mem::take(&mut self.unread) {
            self.advance(told.head.tick);
            for news in told.news {
                self.take(news, told.head.origin);
            }
            self.correct(Motion::from(told.head.origin).place());
        }
        let before = std::mem::replace(&mut self.seen, self.sure.fork());
        for own in &self.guesses {
            self.others.iter_mut().skip(self.player).take(1).for_each(|it| *it = Some(own.clone()));
            self.seen.step(&input_of(&self.others, &self.controls));
        }
        self.easing.correct(&before.world().bodies, &self.seen.world().bodies);
        self.guesses.len()
    }

    /// Plays what the server has played, as well as it is known here.
    fn advance(&mut self, tick: u64) {
        let missed = tick.saturating_sub(self.sure_ticks);
        if missed > ticks_in(LONGEST_GAP, G::TICKS_PER_SECOND) {
            let missed = usize::try_from(missed).unwrap_or(usize::MAX).min(self.guesses.len());
            self.guesses.drain(..missed);
        } else {
            for _ in 0..missed {
                let own = self.guesses.pop_front();
                if let Some(place) = self.others.get_mut(self.player) {
                    // Who played less than the server went on as they were.
                    *place = own.or(place.take());
                }
                self.sure.step(&input_of(&self.others, &self.controls));
            }
        }
        self.sure_ticks = tick;
    }

    fn take(&mut self, news: News, origin: [i32; 3]) {
        match news {
            News::Moves(number, motion) => {
                let thing = self.things.entry(number).or_default();
                thing.motion = Some(motion.back_from(origin));
                thing.is_new = true;
            }
            News::Is { number, version, place, of, bytes } => {
                let thing = self.things.entry(number).or_default();
                let Some(whole) = thing.part((version, place, of), bytes) else { return };
                if number == SURROUNDINGS {
                    let text: Option<String> = unpack(&whole);
                    let read = text.and_then(|text| with_changes(&self.start.1, &text));
                    self.surroundings = read.unwrap_or_else(|| self.surroundings.clone());
                } else if let Some(Told { id, changes }) = unpack(&whole) {
                    let base = self.start.0.get(&id).cloned().unwrap_or_default();
                    thing.body = changes.and_then(|changes| with_changes(&base, &changes));
                    thing.is_new = true;
                    self.numbers.insert(id.clone(), number);
                    thing.id = Some(id);
                }
            }
            News::Gone(number) => {
                let Some(id) = self.things.remove(&number).and_then(|thing| thing.id) else {
                    return;
                };
                if self.numbers.get(&id) == Some(&number) {
                    self.numbers.remove(&id);
                    self.sure.correct(self.sure_ticks, |world| drop(world.bodies.remove(&id)));
                }
            }
            News::Does(player, held) => {
                if let Some(place) = self.others.get_mut(usize::from(player)) {
                    *place = held;
                }
            }
        }
    }

    /// Makes `sure` as the server said that it is.
    fn correct(&mut self, place: Vec3) {
        let tick = self.sure_ticks;
        let looks_for_scenery = self.looked_at.is_none_or(|at| {
            tick.saturating_sub(at) >= u64::from(G::TICKS_PER_SECOND.div_ceil(LOOKS))
        });
        let (things, numbers, strange) = (&mut self.things, &self.numbers, &mut self.strange);
        let (scenery, surroundings) = (&self.start.0, self.surroundings.clone());
        self.sure.correct(tick, |world| {
            world.surround(surroundings);
            for thing in things.values_mut() {
                thing.put(world, place);
            }
            let is_strange =
                |id: &String| !numbers.contains_key(id) && !scenery.get(id).is_some_and(is_scenery);
            strange.retain(|id, _| world.bodies.contains_key(id) && is_strange(id));
            for id in world.bodies.keys().filter(|id| is_strange(id)) {
                strange.entry(id.clone()).or_insert(tick);
            }
            let longest = ticks_in(STRANGE, G::TICKS_PER_SECOND);
            world.bodies.retain(|id, _| {
                strange.get(id).is_none_or(|since| tick.saturating_sub(*since) < longest)
            });
        });
        if looks_for_scenery {
            self.looked_at = Some(tick);
            self.look(place);
        }
    }

    /// Takes from the scene what stands around `place` and the server has nothing to say of.
    fn look(&mut self, place: Vec3) {
        let sight = G::SIGHT.unwrap_or(f32::INFINITY);
        let (numbers, scenery) = (&self.numbers, &self.start.0);
        self.sure.correct(self.sure_ticks, |world| {
            let scenery =
                scenery.iter().filter(|(id, body)| is_scenery(body) && !numbers.contains_key(*id));
            for (id, body) in scenery {
                let far = distance(body, place);
                if far > sight * LEAVES_AT {
                    world.bodies.remove(id);
                } else if far <= sight && !world.bodies.contains_key(id) {
                    world.bodies.insert(id.clone(), body.clone());
                }
            }
        });
    }
}

impl Thing {
    /// Takes one part, and gives the whole when none is missing.
    fn part(&mut self, (version, place, of): (u32, u16, u16), bytes: Vec<u8>) -> Option<Vec<u8>> {
        if version > self.version {
            self.version = version;
            self.parts = vec![None; of.into()];
        }
        if version == self.version
            && let Some(part) = self.parts.get_mut(usize::from(place))
        {
            *part = Some(bytes);
        }
        let whole: Option<Vec<Vec<u8>>> = self.parts.iter().cloned().collect();
        let whole = whole.filter(|_| version == self.version && !self.parts.is_empty())?;
        self.parts.clear();
        Some(whole.concat())
    }

    /// Puts it in `world` as it was told, and where it was told if that is new. The player is at `place`.
    fn put<S>(&mut self, world: &mut World<S>, place: Vec3) {
        let Some(id) = &self.id else { return };
        let Some(body) = &self.body else {
            world.bodies.remove(id);
            return;
        };
        let is_new = std::mem::take(&mut self.is_new);
        let there = world.bodies.get_mut(id);
        // The rules here may have removed it, but the server did not.
        let Some(motion) = self.motion else { return };
        let mut body = body.clone();
        match there {
            Some(there) => {
                // The server would have said that it moved.
                let is_lost = || {
                    let error = there.position.distance(motion.place());
                    motion.is_still() && error > allowed_error(distance(there, place)) * LOST
                };
                if is_new || is_lost() {
                    motion.put(there);
                }
                body.position = there.position;
                body.rotation = there.rotation;
                body.velocity = there.velocity;
                body.spin = there.spin;
                *there = body;
            }
            None => {
                motion.put(&mut body);
                world.bodies.insert(id.clone(), body);
            }
        }
    }
}

fn unpack<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    read(&decompress_to_vec_with_limit(bytes, MOST_BYTES).ok()?).ok()
}

/// `base` with the fields that `changes`, which is JSON, says.
fn with_changes<T: Serialize + DeserializeOwned>(base: &T, changes: &str) -> Option<T> {
    let Ok(Value::Object(changes)) = serde_json::from_str(changes) else { return None };
    let mut whole = serde_json::to_value(base).ok()?;
    let fields = whole.as_object_mut()?;
    for (name, value) in changes {
        match value {
            Value::Null => drop(fields.remove(&name)),
            value => drop(fields.insert(name, value)),
        }
    }
    serde_json::from_value(whole).ok()
}
